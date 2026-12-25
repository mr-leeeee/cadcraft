//! KS 부품의 DXF 호환 `BLOCK` / `INSERT` + `ATTDEF` / `ATTRIB` 삽입 (3차 패치).
//!
//! 3차 패치부터 `ksparts` 는 부품 지오메트리를 그대로 모델 공간에 흩뿌리지 않고,
//! 블록 정의(`KSP_<분류>_<규격>_<해시>`) 하나에 지오메트리와 속성 정의(`ATTDEF` 8개,
//! 보이지 않음)를 넣고, 삽입점에 `INSERT` 하나(+ 값이 채워진 `ATTRIB`)를 놓는다.
//! 그래서 한 번 클릭으로 통째 이동·삭제되고, 더블클릭(ATTEDIT)이나 특성에서 정보를 볼 수 있으며,
//! `ksbom` 이 도면의 `INSERT` 를 스캔해 부품표를 자동 집계한다.
//!
//! 속성 태그(고정 순서): `KS_STD`, `CATEGORY`, `PART_NAME`, `SPEC`, `LENGTH`, `MATERIAL`,
//! `UNIT_MASS`, `MASS`.

use std::sync::Arc;

use cadcraft_doc::{Attrib, AttribModes, Block, Common, Entity, EntityKind, HAlign, Handle, Insert, VAlign};
use cadcraft_geom::{Vec2, Vec3};

use super::{KsDrawing, LAYER_TEXT, drawing_entities, ensure_layers};
use crate::{Result, Session};

/// 레이어 이름: 부품 `INSERT` 가 놓이는 레이어.
pub const LAYER_PART: &str = "KSP_PART";

/// The eight attribute tags, in definition order.
pub const ATTR_TAGS: [&str; 8] = ["KS_STD", "CATEGORY", "PART_NAME", "SPEC", "LENGTH", "MATERIAL", "UNIT_MASS", "MASS"];

/// Korean prompts shown in the Edit Attributes dialog for each tag.
pub const ATTR_PROMPTS: [&str; 8] = ["KS 규격", "분류", "품명", "규격/호칭", "길이 (mm)", "재질", "단위중량 (kg/m 또는 개당 kg)", "개당 중량 (kg)"];

/// Attribute values of one inserted KS part.
#[derive(Clone, Debug, PartialEq)]
pub struct KsAttribs {
    values: [String; 8],
}

impl KsAttribs {
    /// Build from the eight values, in [`ATTR_TAGS`] order.
    pub fn new(values: [String; 8]) -> Self {
        KsAttribs { values }
    }

    /// Value for `tag` (case-insensitive); empty when unknown.
    pub fn get(&self, tag: &str) -> &str {
        ATTR_TAGS.iter().position(|t| t.eq_ignore_ascii_case(tag)).map(|i| self.values[i].as_str()).unwrap_or("")
    }

    /// `(tag, value)` pairs in definition order.
    pub fn pairs(&self) -> impl Iterator<Item = (&'static str, &str)> {
        ATTR_TAGS.iter().copied().zip(self.values.iter().map(String::as_str))
    }
}

/// FNV-1a 64-bit hash of a byte string.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A stable text signature of a drawing and its attributes (for the block name hash).
fn signature(draw: &KsDrawing, attribs: &KsAttribs) -> String {
    let mut s = String::with_capacity(4096);
    let pts = |s: &mut String, lines: &[Vec<Vec2>]| {
        for l in lines {
            s.push('[');
            for p in l {
                s.push_str(&format!("{:.4},{:.4};", p.x, p.y));
            }
            s.push(']');
        }
    };
    pts(&mut s, &draw.outline);
    s.push('|');
    pts(&mut s, &draw.thin);
    s.push('|');
    pts(&mut s, &draw.center);
    s.push('|');
    pts(&mut s, &draw.dims);
    s.push('|');
    for t in &draw.labels {
        s.push_str(&format!("{}@{:.4},{:.4},{:.4},{:.4};", t.text, t.at.x, t.at.y, t.height, t.rotation));
    }
    s.push('|');
    for (k, v) in attribs.pairs() {
        s.push_str(k);
        s.push('=');
        s.push_str(v);
        s.push(';');
    }
    s
}

/// ASCII-safe fragment of a block name (`M12×50` → `M12X50`, Korean → `_`).
fn name_fragment(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
            out.push(c.to_ascii_uppercase());
        } else if c == '×' || c == 'X' || c == 'x' || c == '*' {
            out.push('X');
        } else if c == 'Ø' || c == 'φ' || c == 'Φ' {
            out.push('D');
        } else if out.chars().last().is_some_and(|p| p != '_') {
            out.push('_');
        }
        if out.len() >= 20 {
            break;
        }
    }
    out.trim_matches('_').to_string()
}

/// Block name for a drawing + attributes: `KSP_<CATEGORY>_<SPEC>_<16 hex>`.
pub fn block_name_for(draw: &KsDrawing, attribs: &KsAttribs) -> String {
    let hash = fnv1a64(signature(draw, attribs).as_bytes());
    let cat = match attribs.get("CATEGORY").trim() {
        "체결류" => "FAST".to_string(),
        "형강" => "STEEL".to_string(),
        "홀·탭" => "HOLE".to_string(),
        "기계요소" => "MECH".to_string(),
        other => name_fragment(other),
    };
    let spec = name_fragment(attribs.get("SPEC"));
    let cat = if cat.is_empty() { "PART".to_string() } else { cat };
    let spec = if spec.is_empty() { "X".to_string() } else { spec };
    format!("KSP_{cat}_{spec}_{hash:016X}")
}

/// Text placement of the invisible attribute definitions in block coordinates (a small stack below
/// the insertion point so the values can be read where the block sits when shown).
fn attr_text_pos(i: usize) -> Vec2 {
    Vec2::new(0.0, -1.5 - 3.0 * i as f64)
}

/// Insert a KSPARTS drawing as one block reference (`INSERT`) carrying its `ATTRIB` values.
/// Reuses an existing block of the same name, otherwise defines it from the drawing + `ATTDEF`s.
pub fn insert_ksparts_block(s: &mut Session, draw: &KsDrawing, attribs: &KsAttribs, at: Vec2) -> Result<Vec<Handle>> {
    ensure_layers(s)?;
    let name = block_name_for(draw, attribs);
    let exists = s.doc().map(|d| d.block(&name).is_some()).unwrap_or(false);
    if !exists {
        let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
        let mut block = Block::new(&name);
        block.base = Vec3::ZERO;
        block.description = format!("KS 부품 {} · {} — @mr-leeeee · 딱지 (Pickle AI)", attribs.get("PART_NAME"), attribs.get("SPEC"));
        // Geometry, in block coordinates (insertion point at the origin).
        for (kind, layer) in drawing_entities(s, draw, Vec2::ZERO) {
            let h = s.doc_mut()?.new_handle();
            block.entities.push(Entity { handle: h, common: Common { layer: layer.to_string(), ..Default::default() }, kind });
        }
        // Invisible ATTDEF for each of the eight tags (default value = the attribute value).
        for (i, (tag, value)) in attribs.pairs().enumerate() {
            let EntityKind::Text(text) = crate::cmd::draw::make_text(s, &style, attr_text_pos(i), value, 2.5, 0.0, (HAlign::Left, VAlign::Baseline))
            else {
                return Err(crate::EngineError::Other("make_text did not produce a Text entity".into()));
            };
            let h = s.doc_mut()?.new_handle();
            block.entities.push(Entity {
                handle: h,
                common: Common { layer: LAYER_TEXT.to_string(), ..Default::default() },
                kind: EntityKind::AttDef(Attrib {
                    tag: tag.to_string(),
                    text,
                    invisible: true,
                    constant: false,
                    prompt: ATTR_PROMPTS[i].to_string(),
                    props: Default::default(),
                    multiline: None,
                    modes: AttribModes::default(),
                }),
            });
        }
        s.doc_mut()?.blocks.insert(name.clone(), Arc::new(block));
    }
    // The reference: attributes filled from the values, invisible like their definitions.
    let blk = s.doc()?.block(&name).cloned().ok_or_else(|| crate::EngineError::Other(format!("Block \"{name}\" not found.")))?;
    let mut ins = Insert {
        block: name.clone(),
        insert: Vec3::new(at.x, at.y, 0.0),
        scale: Vec3::new(1.0, 1.0, 1.0),
        rotation: 0.0,
        attribs: Vec::new(),
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
        clip: None,
    };
    let m = ins.transform(blk.base.xy());
    for e in blk.entities.iter() {
        if let EntityKind::AttDef(ad) = &e.kind
            && !ad.constant
        {
            let value = attribs.get(&ad.tag);
            let mut t = ad.text.clone();
            let mut k = EntityKind::Text(t.clone());
            k.transform(&m);
            if let EntityKind::Text(tt) = k {
                t = tt;
            }
            t.value = value.to_string();
            ins.attribs.push(Attrib {
                tag: ad.tag.clone(),
                text: t,
                invisible: true,
                constant: false,
                prompt: String::new(),
                props: Default::default(),
                multiline: None,
                modes: ad.modes.for_reference(),
            });
        }
    }
    let h = s.add_entity_on(EntityKind::Insert(ins), Some(LAYER_PART))?;
    Ok(vec![h])
}
