//! KS standard paper setup (`KSPAPER`, Util ▸ KS Paper...).
//!
//! One call configures a drawing for KS mechanical drafting on an A1–A4 sheet: paper limits and
//! drawing scales (`LIMMIN`/`LIMMAX`, `DIMSCALE`, `LTSCALE`, `TEXTSIZE`), the five KS layer
//! names (`01_외형선` … `05_문자`) with their colours and linetypes, the sheet trim line, the KS
//! A 0005/0106 drawing border with its 25 mm binding margin and 10 mm other margins, four edge
//! centre marks and an optional title block (`도명`, `척도`, `용지`, `날짜`, `작성`).
//!
//! Everything this command inserts carries the xdata application [`XDATA_APP`], so a later call
//! with `replace_existing` removes only what an earlier call made — never the user's own geometry
//! on the KS layers. The paper trim rectangle is the one closed four-corner lightweight polyline
//! and goes on layer `paper` (Multi-Plot's default frame layer), sized exactly to the sheet, so
//! Multi-Plot's Find Frames lists the KS sheet at once with the right paper and a 1:1 sheet
//! window. The inner drawing border is four open lines, so it is not counted as a second frame.

use cadcraft_color::Color;
use cadcraft_doc::{Common, EntityKind, HAlign, HVal, Handle, Line, Lineweight, LwPolyline, RawTag, Space, VAlign, xdata_of};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use super::{CommandSpec, bad};
use crate::cmd::draw::make_text;
use crate::{Result, Session};

const CMD: &str = "kspaper";

/// Xdata application name on every entity this command inserts.
pub const XDATA_APP: &str = "KS_PAPER";
const XDATA_TAG: &str = "kspaper";

/// Visible outline layer (white, Continuous, thick 0.50 mm).
pub const LAYER_OUTLINE: &str = "01_외형선";
/// Hidden-line layer (yellow, HIDDEN when the drawing has it, 0.25 mm).
pub const LAYER_HIDDEN: &str = "02_숨은선";
/// Centre-line layer (red, CENTER when the drawing has it, 0.25 mm).
pub const LAYER_CENTER: &str = "03_중심선";
/// Dimension layer (green, Continuous, 0.25 mm).
pub const LAYER_DIM: &str = "04_치수선";
/// Text layer (yellow, Continuous, 0.25 mm).
pub const LAYER_TEXT: &str = "05_문자";
/// Sheet border, centre marks and title-block lines (white, Continuous, thick 0.50 mm).
pub const LAYER_BORDER: &str = "KS_BORDER";
/// Multi-Plot's default frame layer: the closed paper-trim rectangle goes here so Multi-Plot's
/// "Find Frames" (which starts on layer `paper`) lists the KS sheet straight away.
pub const LAYER_PAPER: &str = "paper";

/// Width of the binding margin at the left edge (mm, KS A 0005/0106).
pub const DEFAULT_BINDING_MARGIN: f64 = 25.0;
/// Width of the top, right and bottom drawing margins (mm, KS A 0005/0106).
pub const OTHER_MARGIN: f64 = 10.0;
/// Default text height on paper (mm); the drawing variable is this times the scale.
pub const TEXT_HEIGHT_MM: f64 = 3.5;
/// Length of each edge centre mark on either side of the border (mm on paper).
const CENTER_MARK_HALF: f64 = 5.0;

/// A KS paper size, in landscape orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KsSize {
    A1,
    A2,
    A3,
    A4,
}

impl KsSize {
    /// Every size, largest first.
    pub const ALL: [KsSize; 4] = [KsSize::A1, KsSize::A2, KsSize::A3, KsSize::A4];

    /// Parse `"a1"` … `"a4"` (any case).
    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "a1" => Some(KsSize::A1),
            "a2" => Some(KsSize::A2),
            "a3" => Some(KsSize::A3),
            "a4" => Some(KsSize::A4),
            _ => None,
        }
    }

    /// The JSON key (`"a4"`).
    pub fn key(self) -> &'static str {
        match self {
            KsSize::A1 => "a1",
            KsSize::A2 => "a2",
            KsSize::A3 => "a3",
            KsSize::A4 => "a4",
        }
    }

    /// The sheet name shown in the title block (`"A4"`).
    pub fn label(self) -> &'static str {
        match self {
            KsSize::A1 => "A1",
            KsSize::A2 => "A2",
            KsSize::A3 => "A3",
            KsSize::A4 => "A4",
        }
    }

    /// Landscape sheet width and height in mm.
    pub fn mm(self) -> (f64, f64) {
        match self {
            KsSize::A1 => (841.0, 594.0),
            KsSize::A2 => (594.0, 420.0),
            KsSize::A3 => (420.0, 297.0),
            KsSize::A4 => (297.0, 210.0),
        }
    }

    /// Whether the sheet takes the larger 120×28 mm title block (A2 and A1).
    pub fn large_title_block(self) -> bool {
        matches!(self, KsSize::A1 | KsSize::A2)
    }
}

/// The parsed parameters of one `KSPAPER` call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KsPaperParams {
    pub size: KsSize,
    pub scale: f64,
    pub portrait: bool,
    pub title_block: bool,
    pub binding_margin: f64,
    pub replace_existing: bool,
}

impl Default for KsPaperParams {
    fn default() -> Self {
        KsPaperParams {
            size: KsSize::A4,
            scale: 1.0,
            portrait: false,
            title_block: true,
            binding_margin: DEFAULT_BINDING_MARGIN,
            replace_existing: true,
        }
    }
}

/// Parse the `kspaper` JSON parameters (no arguments gives A4 1:1 landscape with a title block).
pub fn parse_params(p: &Value) -> std::result::Result<KsPaperParams, String> {
    let mut out = KsPaperParams::default();
    if let Some(v) = p.get("size").filter(|v| !v.is_null()) {
        let key = v.as_str().ok_or_else(|| "`size`은(는) 문자열(a1|a2|a3|a4)이어야 합니다".to_string())?;
        out.size = KsSize::from_key(key).ok_or_else(|| format!("알 수 없는 용지 크기 `{key}`: a1, a2, a3, a4"))?;
    }
    if let Some(v) = p.get("scale").filter(|v| !v.is_null()) {
        let s = v.as_f64().filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| "`scale`은(는) 0보다 큰 숫자여야 합니다".to_string())?;
        out.scale = s;
    }
    if let Some(v) = p.get("orientation").filter(|v| !v.is_null()) {
        let o = v.as_str().ok_or_else(|| "`orientation`은(는) landscape 또는 portrait여야 합니다".to_string())?;
        out.portrait = match o.trim().to_ascii_lowercase().as_str() {
            "landscape" | "가로" => false,
            "portrait" | "세로" => true,
            _ => return Err(format!("알 수 없는 방향 `{o}`: landscape, portrait")),
        };
    }
    if let Some(v) = p.get("title_block").filter(|v| !v.is_null()) {
        out.title_block = v.as_bool().ok_or_else(|| "`title_block`은(는) true 또는 false여야 합니다".to_string())?;
    }
    if let Some(v) = p.get("binding_margin").filter(|v| !v.is_null()) {
        let m = v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| "`binding_margin`은(는) 0 이상의 숫자여야 합니다".to_string())?;
        out.binding_margin = m;
    }
    if let Some(v) = p.get("replace_existing").filter(|v| !v.is_null()) {
        out.replace_existing = v.as_bool().ok_or_else(|| "`replace_existing`은(는) true 또는 false여야 합니다".to_string())?;
    }
    Ok(out)
}

/// `1:2` for a drawing scale of 2, `2:1` for 0.5, `1:1` for 1.
pub fn scale_label(scale: f64) -> String {
    let trim = |v: f64| {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if scale >= 1.0 { format!("1:{}", trim(scale)) } else { format!("{}:1", trim(1.0 / scale)) }
}

/// The title block's line positions and labels, in drawing units.
#[derive(Clone, Debug)]
struct TitleBlock {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    /// Right edges of the first three columns (label, value, label; then value to `x1`).
    xa: f64,
    xb: f64,
    xc: f64,
    /// Top of the bottom row and top of the middle row.
    yb1: f64,
    yb2: f64,
    /// Text placement: anchor, text, horizontal and vertical alignment.
    labels: Vec<(Vec2, String, HAlign, VAlign)>,
}

/// Everything one call lays out, computed before touching the drawing.
#[derive(Clone, Debug)]
struct KsLayout {
    size: KsSize,
    portrait: bool,
    scale: f64,
    /// Oriented paper width and height in mm (the sheet size, unscaled).
    paper_w: f64,
    paper_h: f64,
    /// Drawing extent in drawing units (the paper size times the scale).
    drawing_w: f64,
    drawing_h: f64,
    /// Inner drawing border `[x0, y0, x1, y1]` in drawing units.
    inner: [f64; 4],
    title: Option<TitleBlock>,
}

impl KsLayout {
    fn new(p: &KsPaperParams) -> std::result::Result<Self, String> {
        let (w, h) = p.size.mm();
        let (paper_w, paper_h) = if p.portrait { (h, w) } else { (w, h) };
        if p.binding_margin + OTHER_MARGIN >= paper_w || 2.0 * OTHER_MARGIN >= paper_h {
            return Err(format!(
                "`binding_margin` {:.1} mm is too large for a {} sheet ({:.0}×{:.0} mm)",
                p.binding_margin,
                p.size.label(),
                paper_w,
                paper_h
            ));
        }
        let s = p.scale;
        let drawing_w = paper_w * s;
        let drawing_h = paper_h * s;
        let left = p.binding_margin * s;
        let other = OTHER_MARGIN * s;
        let inner = [left, other, drawing_w - other, drawing_h - other];
        let title = p.title_block.then(|| build_title_block(p, inner));
        Ok(KsLayout { size: p.size, portrait: p.portrait, scale: s, paper_w, paper_h, drawing_w, drawing_h, inner, title })
    }
}

/// A title block anchored inside the bottom-right corner of the inner border. Base sizes:
/// 100×24 mm for A4/A3 (rows 10/7/7, columns 12/36/14/38) and 120×28 mm for A2/A1 (rows 12/8/8,
/// columns 14.4/43.2/16.8/45.6), all multiplied by the drawing scale.
fn build_title_block(p: &KsPaperParams, inner: [f64; 4]) -> TitleBlock {
    let s = p.scale;
    let large = p.size.large_title_block();
    let (tw_mm, rows_mm, cols_mm): (f64, [f64; 3], [f64; 4]) =
        if large { (120.0, [12.0, 8.0, 8.0], [14.4, 43.2, 16.8, 45.6]) } else { (100.0, [10.0, 7.0, 7.0], [12.0, 36.0, 14.0, 38.0]) };
    let th_mm: f64 = rows_mm.iter().sum();
    let x1 = inner[2];
    let y0 = inner[1];
    let x0 = x1 - tw_mm * s;
    let y0b = y0;
    let yb1 = y0b + rows_mm[0] * s;
    let yb2 = yb1 + rows_mm[1] * s;
    let y1 = y0b + th_mm * s;
    let xa = x0 + cols_mm[0] * s;
    let xb = xa + cols_mm[1] * s;
    let xc = xb + cols_mm[2] * s;
    let pad = 1.0 * s;
    let mid0 = (y0b + yb1) / 2.0;
    let mid1 = (yb1 + yb2) / 2.0;
    let mid2 = (yb2 + y1) / 2.0;
    let labels = vec![
        (Vec2::new(x0 + pad, mid2), "도명".to_string(), HAlign::Left, VAlign::Middle),
        (Vec2::new(x0 + pad, mid1), "척도".to_string(), HAlign::Left, VAlign::Middle),
        (Vec2::new((xa + xb) / 2.0, mid1), scale_label(s), HAlign::Center, VAlign::Middle),
        (Vec2::new(xb + pad, mid1), "용지".to_string(), HAlign::Left, VAlign::Middle),
        (Vec2::new((xc + x1) / 2.0, mid1), p.size.label().to_string(), HAlign::Center, VAlign::Middle),
        (Vec2::new(x0 + pad, mid0), "날짜".to_string(), HAlign::Left, VAlign::Middle),
        (Vec2::new(xb + pad, mid0), "작성".to_string(), HAlign::Left, VAlign::Middle),
    ];
    TitleBlock { x0, y0: y0b, x1, y1, xa, xb, xc, yb1, yb2, labels }
}

/// The paper trim as a closed four-corner rectangle from (0, 0) to (W·s, H·s): the one closed
/// polyline `KSPAPER` draws, so CADCraft's Multi-Plot frame search finds exactly one sheet frame
/// per drawing. Its size is the exact sheet (A4 = 297×210 at 1:1), so the frame's plot window is
/// the whole sheet at 1:1 and Multi-Plot matches the paper exactly (`paper_for`).
fn trim_frame(l: &KsLayout) -> EntityKind {
    let (w, h) = (l.drawing_w, l.drawing_h);
    let vertices = [Vec2::new(0.0, 0.0), Vec2::new(w, 0.0), Vec2::new(w, h), Vec2::new(0.0, h)].iter().map(|p| PolyVertex::new(*p)).collect();
    EntityKind::LwPolyline(LwPolyline { vertices, closed: true, const_width: 0.0, elevation: 0.0, plinegen: false })
}

/// The inner drawing border as four separate lines (not a closed polyline, so Multi-Plot does not
/// list it as a second frame). `[x0, y0, x1, y1]` is the border rectangle.
fn inner_border_lines(l: &KsLayout) -> [(Vec2, Vec2); 4] {
    let [x0, y0, x1, y1] = l.inner;
    [
        (Vec2::new(x0, y0), Vec2::new(x1, y0)),
        (Vec2::new(x1, y0), Vec2::new(x1, y1)),
        (Vec2::new(x1, y1), Vec2::new(x0, y1)),
        (Vec2::new(x0, y1), Vec2::new(x0, y0)),
    ]
}

/// Four centre marks, 5 mm inside and outside the inner border at each edge's midpoint.
fn center_marks(l: &KsLayout) -> [(Vec2, Vec2); 4] {
    let [x0, y0, x1, y1] = l.inner;
    let k = CENTER_MARK_HALF * l.scale;
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    [
        (Vec2::new(cx, y1 - k), Vec2::new(cx, y1 + k)),
        (Vec2::new(cx, y0 - k), Vec2::new(cx, y0 + k)),
        (Vec2::new(x0 - k, cy), Vec2::new(x0 + k, cy)),
        (Vec2::new(x1 - k, cy), Vec2::new(x1 + k, cy)),
    ]
}

/// Title block lines: top and left edges, two row separators, and the column dividers. The right
/// and bottom edges are the inner border itself.
fn title_lines(tb: &TitleBlock) -> Vec<(Vec2, Vec2)> {
    vec![
        (Vec2::new(tb.x0, tb.y1), Vec2::new(tb.x1, tb.y1)),
        (Vec2::new(tb.x0, tb.y0), Vec2::new(tb.x0, tb.y1)),
        (Vec2::new(tb.x0, tb.yb1), Vec2::new(tb.x1, tb.yb1)),
        (Vec2::new(tb.x0, tb.yb2), Vec2::new(tb.x1, tb.yb2)),
        (Vec2::new(tb.xa, tb.y0), Vec2::new(tb.xa, tb.y1)),
        (Vec2::new(tb.xb, tb.y0), Vec2::new(tb.xb, tb.yb2)),
        (Vec2::new(tb.xc, tb.y0), Vec2::new(tb.xc, tb.yb2)),
    ]
}

/// One entity to add: its layer, its geometry, and an optional own lineweight.
struct KsEntity {
    layer: &'static str,
    kind: EntityKind,
    lineweight: Option<Lineweight>,
}

fn line_entity(a: Vec2, b: Vec2) -> EntityKind {
    EntityKind::Line(Line { a: a.to3(0.0), b: b.to3(0.0) })
}

fn build_entities(s: &Session, layout: &KsLayout) -> Result<Vec<KsEntity>> {
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let mut specs: Vec<KsEntity> = Vec::new();
    let thin = Some(Lineweight::Mm100(13));
    specs.push(KsEntity { layer: LAYER_PAPER, kind: trim_frame(layout), lineweight: thin });
    for (a, b) in inner_border_lines(layout) {
        specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: None });
    }
    let mid = Some(Lineweight::Mm100(25));
    for (a, b) in center_marks(layout) {
        specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: mid });
    }
    if let Some(tb) = &layout.title {
        for (a, b) in title_lines(tb) {
            specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: mid });
        }
        let height = TEXT_HEIGHT_MM * layout.scale;
        for (at, text, h, v) in &tb.labels {
            let kind = make_text(s, &style, *at, text, height, 0.0, (*h, *v));
            specs.push(KsEntity { layer: LAYER_TEXT, kind, lineweight: None });
        }
    }
    Ok(specs)
}

/// Whether `e` was inserted by an earlier `KSPAPER` call (it carries the [`XDATA_APP`] xdata).
pub fn is_ks_entity(e: &cadcraft_doc::Entity) -> bool {
    xdata_of(&e.common.xdata, XDATA_APP).is_some()
}

/// Create the KS layers that are missing (existing layers are left as the user set them) and
/// load the HIDDEN and CENTER linetypes from the standard library when the drawing lacks them.
fn ensure_ks_layers(s: &mut Session) -> Result<()> {
    let loaded = {
        let d = s.doc()?;
        let mut missing: Vec<cadcraft_doc::Linetype> = Vec::new();
        let want = |name: &str| d.linetype(name).is_none();
        if want("HIDDEN") || want("CENTER") {
            let lib = cadcraft_doc::library::standard_linetypes_for(d);
            for lt in lib {
                let needed = (lt.name.eq_ignore_ascii_case("HIDDEN") && want("HIDDEN")) || (lt.name.eq_ignore_ascii_case("CENTER") && want("CENTER"));
                if needed {
                    missing.push(lt);
                }
            }
        }
        missing
    };
    if !loaded.is_empty() {
        let d = s.doc_mut()?;
        for lt in loaded {
            d.linetypes.push(lt);
        }
    }
    let d = s.doc_mut()?;
    let hidden = d.linetype("HIDDEN").is_some();
    let center = d.linetype("CENTER").is_some();
    let wanted: [(&str, u8, &str, u16); 7] = [
        (LAYER_OUTLINE, 7, "Continuous", 50),
        (LAYER_HIDDEN, 2, if hidden { "HIDDEN" } else { "Continuous" }, 25),
        (LAYER_CENTER, 1, if center { "CENTER" } else { "Continuous" }, 25),
        (LAYER_DIM, 3, "Continuous", 25),
        (LAYER_TEXT, 2, "Continuous", 25),
        (LAYER_BORDER, 7, "Continuous", 50),
        (LAYER_PAPER, 7, "Continuous", 13),
    ];
    for (name, color, ltype, lw) in wanted {
        if d.layer(name).is_some() {
            continue;
        }
        d.ensure_layer(name);
        if let Some(l) = d.layer_mut(name) {
            l.color = Color::Index(color);
            l.linetype = ltype.into();
            l.lineweight = Lineweight::Mm100(lw);
        }
    }
    Ok(())
}

fn ks_common(layer: &str, lineweight: Option<Lineweight>) -> Common {
    let mut common = Common { layer: layer.to_string(), ..Common::default() };
    if let Some(lw) = lineweight {
        common.lineweight = lw;
    }
    common.xdata = vec![RawTag { code: 1001, value: XDATA_APP.to_string() }, RawTag { code: 1000, value: XDATA_TAG.to_string() }];
    common
}

/// Remove every entity an earlier `KSPAPER` call inserted; returns how many were removed.
fn remove_ks_entities(d: &mut cadcraft_doc::Drawing) -> usize {
    let old: Vec<Handle> = d.model.iter().filter(|e| is_ks_entity(e)).map(|e| e.handle).collect();
    let mut removed = 0;
    for h in old {
        if d.remove_entity(h).is_some() {
            removed += 1;
        }
    }
    removed
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let params = parse_params(p).map_err(|m| bad(CMD, m))?;
    let layout = KsLayout::new(&params).map_err(|m| bad(CMD, m))?;
    let specs = build_entities(s, &layout)?;
    ensure_ks_layers(s)?;
    let d = s.doc_mut()?;
    let removed = if params.replace_existing { remove_ks_entities(d) } else { 0 };
    let mut handles = Vec::with_capacity(specs.len());
    for sp in specs {
        handles.push(d.add(&Space::Model, ks_common(sp.layer, sp.lineweight), sp.kind)?);
    }
    let [x0, y0, x1, y1] = layout.inner;
    d.header.set("LIMMIN", HVal::Point(Vec2::ZERO.to3(0.0)));
    d.header.set("LIMMAX", HVal::Point(Vec2::new(layout.drawing_w, layout.drawing_h).to3(0.0)));
    d.header.set_f64("DIMSCALE", layout.scale);
    d.header.set_f64("LTSCALE", layout.scale);
    d.header.set_f64("TEXTSIZE", TEXT_HEIGHT_MM * layout.scale);
    let orient = if layout.portrait { "세로" } else { "가로" };
    let message = if params.title_block {
        format!("{} ({:.0}×{:.0}) {} 용지 및 KS 표제란이 적용되었습니다.", layout.size.label(), layout.paper_w, layout.paper_h, orient)
    } else {
        format!("{} ({:.0}×{:.0}) {} 용지가 적용되었습니다.", layout.size.label(), layout.paper_w, layout.paper_h, orient)
    };
    Ok(json!({
        "size": layout.size.label(),
        "sizeKey": layout.size.key(),
        "orientation": if layout.portrait { "portrait" } else { "landscape" },
        "scale": layout.scale,
        "scaleLabel": scale_label(layout.scale),
        "paperMm": [layout.paper_w, layout.paper_h],
        "limits": [[0.0, 0.0], [layout.drawing_w, layout.drawing_h]],
        "innerBorder": [[x0, y0], [x1, y1]],
        "margins": [params.binding_margin, OTHER_MARGIN, OTHER_MARGIN, OTHER_MARGIN],
        "titleBlock": params.title_block,
        "removed": removed,
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "layers": [LAYER_OUTLINE, LAYER_HIDDEN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT, LAYER_BORDER, LAYER_PAPER],
        "message": message,
    }))
}

/// The `KSPAPER` command description.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("kspaper", "KS Paper...", run)
            .menu(&["Util", "KS Paper..."])
            .alias(&["ksp"])
            .params(
                "{size?: a1|a2|a3|a4 (default a4), scale?: number > 0 (drawing scale, default 1), orientation?: landscape|portrait (default landscape), title_block?: bool (default true), binding_margin?: mm (default 25, other sides 10), replace_existing?: bool (default true)} → {size, sizeKey, orientation, scale, scaleLabel, paperMm, limits, innerBorder, margins, titleBlock, removed, handles, layers, message}: sets the KS paper limits and drawing scales, creates the KS layers and inserts the KS border, centre marks and title block on KS_BORDER / 05_문자, and the paper trim frame on layer paper",
            ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::{FrameFindOptions, frame_books_with_options};

    fn session() -> Session {
        Session::new()
    }

    fn run_ks(s: &mut Session, p: Value) -> Value {
        s.execute("kspaper", &p).unwrap()
    }

    fn entity_count_on(s: &Session, layer: &str) -> usize {
        s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count()
    }

    #[test]
    fn default_call_applies_a4_landscape_with_every_ks_layer_and_variables() {
        let mut s = session();
        let r = run_ks(&mut s, json!({}));
        assert_eq!(r["size"], "A4");
        assert_eq!(r["orientation"], "landscape");
        assert_eq!(r["scale"], 1.0);
        assert_eq!(r["limits"], json!([[0.0, 0.0], [297.0, 210.0]]));
        assert_eq!(r["innerBorder"], json!([[25.0, 10.0], [287.0, 200.0]]));
        let d = s.doc().unwrap();
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 1.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 1.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 3.5);
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(297.0, 210.0));
        for name in [LAYER_OUTLINE, LAYER_HIDDEN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT, LAYER_BORDER, LAYER_PAPER] {
            assert!(d.layer(name).is_some(), "missing layer {name}");
        }
        assert_eq!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7));
        assert_eq!(d.layer(LAYER_HIDDEN).unwrap().color, Color::Index(2));
        assert!(d.linetype("HIDDEN").is_some());
        assert_eq!(d.layer(LAYER_CENTER).unwrap().color, Color::Index(1));
        assert!(d.linetype("CENTER").is_some());
        assert_eq!(d.layer(LAYER_DIM).unwrap().color, Color::Index(3));
        assert_eq!(d.layer(LAYER_TEXT).unwrap().color, Color::Index(2));
        assert_eq!(d.layer(LAYER_HIDDEN).unwrap().linetype, "HIDDEN");
        assert_eq!(d.layer(LAYER_CENTER).unwrap().linetype, "CENTER");
        assert_eq!(d.layer(LAYER_BORDER).unwrap().color, Color::Index(7));
    }

    #[test]
    fn trim_frame_is_the_one_closed_rectangle_multiplot_finds_as_a4_landscape() {
        let mut s = session();
        run_ks(&mut s, json!({ "size": "a4" }));
        let d = s.doc().unwrap();
        let frames: Vec<_> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::LwPolyline(pl) if pl.closed => Some((e, pl)),
                _ => None,
            })
            .collect();
        assert_eq!(frames.len(), 1, "only the paper trim is a closed polyline; the inner border is four lines");
        assert_eq!(frames[0].0.common.layer, LAYER_PAPER);
        assert_eq!(frames[0].1.vertices.len(), 4);
        // Multi-Plot's default "Find Frames" filter (layer `paper`) finds the KS sheet.
        let opts = FrameFindOptions { layer_filter: Some("paper".into()), ..FrameFindOptions::flexible(1.0) };
        let (books, skipped) = frame_books_with_options(d, opts);
        assert_eq!(skipped, 0);
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].len(), 1);
        assert!(books[0][0].paper.starts_with("ISO A4"), "got {}", books[0][0].paper);
        assert!(books[0][0].landscape);
        let b = &books[0][0].window;
        assert!((b.min.x).abs() < 1e-9 && (b.min.y).abs() < 1e-9);
        assert!((b.max.x - 297.0).abs() < 1e-9 && (b.max.y - 210.0).abs() < 1e-9);
        // The exact-height search matches the same frame.
        let exact = FrameFindOptions { layer_filter: Some("paper".into()), ..FrameFindOptions::exact(297.0, 1.0) };
        let (books, _) = frame_books_with_options(d, exact);
        assert_eq!(books.iter().flatten().count(), 1);
        assert!(books[0][0].paper.starts_with("ISO A4"));
        // Clearing the layer filter still lists just the one sheet (no second frame from the border).
        let (books, _) = frame_books_with_options(d, FrameFindOptions::flexible(1.0));
        assert_eq!(books.iter().flatten().count(), 1);
    }

    #[test]
    fn a3_portrait_scale_swaps_dimensions_and_scales_variables() {
        let mut s = session();
        let r = run_ks(&mut s, json!({ "size": "A3", "scale": 2.0, "orientation": "portrait", "title_block": false }));
        assert_eq!(r["size"], "A3");
        assert_eq!(r["orientation"], "portrait");
        assert_eq!(r["scaleLabel"], "1:2");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [594.0, 840.0]]));
        let d = s.doc().unwrap();
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 7.0);
        // 297×420 portrait (297 wide, 420 high) at scale 2; margins scale by 2.
        assert_eq!(r["innerBorder"], json!([[50.0, 20.0], [574.0, 820.0]]));
        assert!(!r["handles"].as_array().unwrap().is_empty());
        // No title block labels without the title block.
        let texts: Vec<_> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.is_empty());
    }

    #[test]
    fn title_block_labels_are_placed_and_scaled() {
        let mut s = session();
        run_ks(&mut s, json!({ "size": "a4", "scale": 1.0 }));
        let d = s.doc().unwrap();
        let labels: Vec<(String, Vec2, f64)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) if e.common.layer == LAYER_TEXT => Some((t.value.clone(), t.align_pt.unwrap_or(t.insert).xy(), t.height)),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = labels.iter().map(|(s, _, _)| s.as_str()).collect();
        assert_eq!(names, ["도명", "척도", "1:1", "용지", "A4", "날짜", "작성"]);
        assert!(labels.iter().all(|(_, _, h)| (*h - 3.5).abs() < 1e-9));
        // Every label sits inside the inner border (25,10)-(287,200) and the title block (187..287, 10..34).
        for (text, at, _) in &labels {
            assert!(at.x > 187.0 && at.x < 287.0 && at.y > 10.0 && at.y < 34.0, "label {text} at {at:?} leaves the title block");
        }
        // The title block text is on 05_문자; the frame is on KS_BORDER.
        assert_eq!(entity_count_on(&s, LAYER_TEXT), 7);
    }

    #[test]
    fn replacing_the_border_keeps_user_geometry_on_ks_layers_and_drops_the_old_border() {
        let mut s = session();
        // A user outline and text on the KS layers, plus one on KS_BORDER itself.
        let user = s.execute("line", &json!({ "points": [[50, 50], [100, 50]] })).unwrap();
        let user_text = s.execute("text", &json!({ "at": [60, 120], "text": "PART", "height": 3.5 })).unwrap();
        let user_border = s.execute("line", &json!({ "points": [[200, 100], [250, 100]] })).unwrap();
        let uh = user["handles"][0].as_str().unwrap();
        let uth = user_text["handle"].as_str().unwrap();
        let ubh = user_border["handles"][0].as_str().unwrap();
        s.execute("properties.set", &json!({ "handles": [uh], "layer": "01_외형선" })).unwrap();
        s.execute("properties.set", &json!({ "handles": [uth], "layer": "05_문자" })).unwrap();
        s.execute("properties.set", &json!({ "handles": [ubh], "layer": "KS_BORDER" })).unwrap();
        let first = run_ks(&mut s, json!({ "size": "a4" }));
        let second = run_ks(&mut s, json!({ "size": "a3" }));
        assert_eq!(second["removed"], first["handles"].as_array().unwrap().len());
        let d = s.doc().unwrap();
        // The user's three objects are still there.
        let handles: Vec<String> = d.model.iter().map(|e| e.handle.hex()).collect();
        assert!(handles.contains(&uh.to_string()));
        assert!(handles.contains(&uth.to_string()));
        assert!(handles.contains(&ubh.to_string()));
        assert_eq!(d.model.iter().filter(|e| !is_ks_entity(e)).count(), 3);
        // Same number of KS entities as after one run (not doubled), and the new border is A3.
        let ks_count = d.model.iter().filter(|e| is_ks_entity(e)).count();
        assert_eq!(ks_count, second["handles"].as_array().unwrap().len());
        let frames = frame_books_with_options(d, FrameFindOptions::flexible(1.0));
        assert!(frames.0[0][0].paper.starts_with("ISO A3"));
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(420.0, 297.0));
    }

    #[test]
    fn replace_existing_false_keeps_the_older_border_entities() {
        let mut s = session();
        let first = run_ks(&mut s, json!({ "size": "a4" }));
        let second = run_ks(&mut s, json!({ "size": "a3", "replace_existing": false }));
        assert_eq!(second["removed"], 0);
        let d = s.doc().unwrap();
        let count = first["handles"].as_array().unwrap().len() + second["handles"].as_array().unwrap().len();
        assert_eq!(d.model.iter().count(), count);
    }

    #[test]
    fn invalid_parameters_are_refused_without_touching_the_drawing() {
        let mut s = session();
        for p in [
            json!({ "size": "a0" }),
            json!({ "size": 4 }),
            json!({ "scale": 0.0 }),
            json!({ "scale": -1.0 }),
            json!({ "scale": "1:2" }),
            json!({ "orientation": "up" }),
            json!({ "title_block": "yes" }),
            json!({ "binding_margin": -1.0 }),
            json!({ "binding_margin": 290.0 }),
            json!({ "replace_existing": 1 }),
        ] {
            assert!(s.execute("kspaper", &p).is_err(), "{p} should be refused");
        }
        assert_eq!(s.doc().unwrap().model.iter().count(), 0);
    }

    #[test]
    fn command_is_registered_with_alias_and_its_entities_carry_xdata() {
        let spec = crate::cmd::find_command("kspaper").expect("kspaper registered");
        assert_eq!(spec.id, "kspaper");
        assert_eq!(crate::cmd::resolve_alias("ksp"), "kspaper");
        let mut s = session();
        let r = run_ks(&mut s, json!({}));
        let d = s.doc().unwrap();
        for h in r["handles"].as_array().unwrap() {
            let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
            let e = d.entity(h).unwrap();
            assert!(is_ks_entity(e));
        }
        // Left margin is 25 mm and the other three are 10 mm, as KS A 0005/0106.
        assert_eq!(r["margins"], json!([25.0, 10.0, 10.0, 10.0]));
        assert_eq!(r["message"], "A4 (297×210) 가로 용지 및 KS 표제란이 적용되었습니다.");
    }

    #[test]
    fn a1_and_a2_use_the_large_title_block() {
        for (size, w, h, tbw) in [("a1", 841.0, 594.0, 120.0), ("a2", 594.0, 420.0, 120.0), ("a3", 420.0, 297.0, 100.0), ("a4", 297.0, 210.0, 100.0)]
        {
            let mut s = session();
            let r = run_ks(&mut s, json!({ "size": size }));
            assert_eq!(r["limits"], json!([[0.0, 0.0], [w, h]]));
            let d = s.doc().unwrap();
            // The left edge of the title block top line is the inner border right minus tbw.
            let lefts: Vec<f64> = d
                .model
                .iter()
                .filter_map(|e| match &e.kind {
                    EntityKind::Line(l) if e.common.layer == LAYER_BORDER => Some(l.a.x.min(l.b.x)),
                    _ => None,
                })
                .filter(|x| *x > 100.0)
                .collect();
            let expect = w - OTHER_MARGIN - tbw;
            assert!(lefts.iter().any(|x| (x - expect).abs() < 1e-9), "{size}: expected a title block line at x={expect}, got {lefts:?}");
        }
    }

    #[test]
    fn scale_parameter_accepts_whole_ratios_and_tiny_or_huge_scales() {
        let mut s = session();
        let r = run_ks(&mut s, json!({ "scale": 0.5 }));
        assert_eq!(r["scaleLabel"], "2:1");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [148.5, 105.0]]));
        let r = run_ks(&mut s, json!({ "scale": 100.0 }));
        assert_eq!(r["scaleLabel"], "1:100");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [29700.0, 21000.0]]));
        let r = run_ks(&mut s, json!({ "scale": 2.5 }));
        assert_eq!(r["scaleLabel"], "1:2.5");
    }
}
