//! KS BOM(부품표) 자동 집계 (3차 패치).
//!
//! 도면의 KS 부품 `INSERT` 블록에서 `ATTRIB` 값(`KS_STD`, `CATEGORY`, `PART_NAME`, `SPEC`, `LENGTH`,
//! `MATERIAL`, `UNIT_MASS`, `MASS`)을 읽어 `(KS_STD, PART_NAME, SPEC, LENGTH, MATERIAL)` 로 묶고
//! 품목별 수량·개당 중량·총중량과 전체 합계를 계산한다. `홀·탭` 블록은 가공 형상이므로 부품표에서 뺀다.
//!
//! 기능 두 가지: [`insert_bom_table`] 은 도면에 선+문자 표를 넣고, [`bom_csv`] 는 UTF-8 BOM 을 붙인
//! CSV 문자열(Excel 한글 호환)을 만든다. 명령은 `ksbom` 이다.

use std::collections::BTreeMap;

use cadcraft_doc::{Drawing, EntityKind, HAlign, Handle, VAlign};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map, Value, json};

use super::{LAYER_OUTLINE, LAYER_TEXT};
use crate::cmd::draw::make_text;
use crate::cmd::{bad, point_param};

use crate::cmd::sheetmetal::text_width;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// One aggregated BOM row.
#[derive(Clone, Debug, PartialEq)]
pub struct BomRow {
    /// `KS_STD` attribute value.
    pub ks_std: String,
    /// `CATEGORY` attribute value.
    pub category: String,
    /// `PART_NAME` attribute value.
    pub part_name: String,
    /// `SPEC` attribute value.
    pub spec: String,
    /// `LENGTH` attribute value.
    pub length: String,
    /// `MATERIAL` attribute value.
    pub material: String,
    /// Number of inserts.
    pub qty: u32,
    /// Unit mass (kg/m or kg per piece) from `UNIT_MASS`.
    pub unit_mass: f64,
    /// Mass of one piece (kg) from `MASS`.
    pub mass: f64,
}

impl BomRow {
    /// Total mass of this row: `qty × mass` (kg).
    pub fn total_mass(&self) -> f64 {
        self.mass * f64::from(self.qty)
    }
}

/// The scanned BOM.
#[derive(Clone, Debug, PartialEq)]
pub struct BomTable {
    /// Aggregated rows, sorted by part name, spec, length, material, standard.
    pub rows: Vec<BomRow>,
    /// Total number of parts (sum of quantities).
    pub total_qty: u32,
    /// Total mass (kg).
    pub total_mass: f64,
    /// Number of KS part inserts scanned.
    pub scanned: u32,
    /// Inserts left out because they are hole/tap features.
    pub excluded_holes: u32,
}

fn attrib_value<'a>(ins: &'a cadcraft_doc::Insert, tag: &str) -> Option<&'a str> {
    ins.attribs.iter().find(|a| a.tag.eq_ignore_ascii_case(tag)).map(|a| a.text.value.as_str())
}

fn parse_mass(s: &str) -> f64 {
    // The UI/tests write plain decimals; accept a leading-decimal and skip units if any.
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0)
}

/// Scan `d`'s model space for KS `INSERT` blocks and aggregate them.
pub fn scan_bom(d: &Drawing) -> BomTable {
    struct Acc {
        category: String,
        qty: u32,
        unit_mass: f64,
        mass: f64,
    }
    let mut map: BTreeMap<(String, String, String, String, String), Acc> = BTreeMap::new();
    let mut scanned = 0u32;
    let mut excluded = 0u32;
    for e in d.model.iter() {
        let EntityKind::Insert(ins) = &e.kind else { continue };
        let Some(ks_std) = attrib_value(ins, "KS_STD").map(str::trim).filter(|s| !s.is_empty()) else { continue };
        let part_name = attrib_value(ins, "PART_NAME").unwrap_or("").trim().to_string();
        if part_name.is_empty() {
            continue;
        }
        let category = attrib_value(ins, "CATEGORY").unwrap_or("").trim().to_string();
        if category == "홀·탭" {
            excluded += 1;
            continue;
        }
        scanned += 1;
        let spec = attrib_value(ins, "SPEC").unwrap_or("").trim().to_string();
        let length = attrib_value(ins, "LENGTH").unwrap_or("").trim().to_string();
        let material = attrib_value(ins, "MATERIAL").unwrap_or("").trim().to_string();
        let unit_mass = parse_mass(attrib_value(ins, "UNIT_MASS").unwrap_or(""));
        let mass = parse_mass(attrib_value(ins, "MASS").unwrap_or(""));
        let key = (part_name, spec, length, material, ks_std.to_string());
        let entry = map.entry(key).or_insert(Acc { category, qty: 0, unit_mass, mass });
        entry.qty += 1;
        if entry.mass == 0.0 {
            entry.mass = mass;
        }
        if entry.unit_mass == 0.0 {
            entry.unit_mass = unit_mass;
        }
    }
    let mut rows: Vec<BomRow> = map
        .into_iter()
        .map(|((part_name, spec, length, material, ks_std), acc)| BomRow {
            ks_std,
            category: acc.category,
            part_name,
            spec,
            length,
            material,
            qty: acc.qty,
            unit_mass: acc.unit_mass,
            mass: acc.mass,
        })
        .collect();
    rows.sort_by(|a, b| (&a.part_name, &a.spec, &a.length, &a.material, &a.ks_std).cmp(&(&b.part_name, &b.spec, &b.length, &b.material, &b.ks_std)));
    let total_qty = rows.iter().map(|r| r.qty).sum();
    let total_mass = rows.iter().map(BomRow::total_mass).sum();
    BomTable { rows, total_qty, total_mass, scanned, excluded_holes: excluded }
}

/// Format a mass with 3 decimals (kg).
fn mass_s(v: f64) -> String {
    format!("{v:.3}")
}

fn unit_mass_s(v: f64) -> String {
    if v >= 1.0 { format!("{v:.2}") } else { format!("{v:.4}") }
}

/// CSV column headers.
pub const CSV_HEADERS: [&str; 11] =
    ["번호", "분류", "품명", "규격", "길이(mm)", "재질", "수량", "단위중량(kg)", "개당중량(kg)", "총중량(kg)", "KS 규격"];

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// Build the BOM CSV text with a UTF-8 BOM (so Excel reads Korean correctly) and CRLF endings.
pub fn bom_csv(t: &BomTable) -> String {
    let mut out = String::new();
    out.push('\u{FEFF}');
    out.push_str(&CSV_HEADERS.iter().map(|s| csv_field(s)).collect::<Vec<_>>().join(","));
    out.push_str("\r\n");
    for (i, r) in t.rows.iter().enumerate() {
        let fields = [
            (i + 1).to_string(),
            r.category.clone(),
            r.part_name.clone(),
            r.spec.clone(),
            r.length.clone(),
            r.material.clone(),
            r.qty.to_string(),
            unit_mass_s(r.unit_mass),
            mass_s(r.mass),
            mass_s(r.total_mass()),
            r.ks_std.clone(),
        ];
        out.push_str(&fields.iter().map(|s| csv_field(s)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    // Total row.
    let total = ["", "", "합계", "", "", "", &t.total_qty.to_string(), "", "", &mass_s(t.total_mass), ""];
    out.push_str(&total.iter().map(|s| csv_field(s)).collect::<Vec<_>>().join(","));
    out.push_str("\r\n");
    out
}

/// Insert a clean BOM table (lines + text) with its top-left corner at `at`; the table grows to the
/// right (+x) and down (−y). Returns the handles of every entity inserted.
pub fn insert_bom_table(s: &mut Session, t: &BomTable, at: Vec2, text_h: f64) -> Result<Vec<Handle>> {
    if t.rows.is_empty() {
        return Err(crate::EngineError::Other("도면에서 KS 부품 블록(INSERT)을 찾지 못해 BOM 표를 만들 수 없습니다".into()));
    }
    if !text_h.is_finite() || !(1.0..=20.0).contains(&text_h) {
        return Err(crate::EngineError::Other(format!("textHeight은(는) 1~20 mm여야 합니다 (입력: {text_h})")));
    }
    super::ensure_layers(s)?;
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let headers = ["NO", "분류", "품명", "규격", "길이(mm)", "재질", "수량", "단위중량(kg)", "개당중량(kg)", "총중량(kg)", "KS 규격"];
    let rows: Vec<[(String, f64); 11]> = t
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            [
                ((i + 1).to_string(), 1.0),
                (r.category.clone(), 1.0),
                (r.part_name.clone(), 1.0),
                (r.spec.clone(), 1.0),
                (r.length.clone(), 0.0),
                (r.material.clone(), 0.0),
                (r.qty.to_string(), 0.0),
                (unit_mass_s(r.unit_mass), 0.0),
                (mass_s(r.mass), 0.0),
                (mass_s(r.total_mass()), 0.0),
                (r.ks_std.clone(), 1.0),
            ]
        })
        .collect();
    // Column widths from text widths (right-aligned numeric columns get the same padding).
    let mut widths = [0.0_f64; 11];
    for (c, h) in headers.iter().enumerate() {
        widths[c] = text_width(h, text_h);
    }
    for row in &rows {
        for (c, (cell, _)) in row.iter().enumerate() {
            widths[c] = widths[c].max(text_width(cell, text_h));
        }
    }
    let total_label = "합계";
    let qty_s = t.total_qty.to_string();
    let mass_s_total = mass_s(t.total_mass);
    widths[2] = widths[2].max(text_width(total_label, text_h));
    widths[6] = widths[6].max(text_width(&qty_s, text_h));
    widths[9] = widths[9].max(text_width(&mass_s_total, text_h));
    let pad = 0.8 * text_h;
    // Hangul and symbols (□, Ø, ×) are wider than the 0.62·h ASCII estimate: leave 18% slack.
    let widths: Vec<f64> = widths.iter().map(|w| w * 1.18 + 2.0 * pad).collect();
    let row_h = 2.3 * text_h;
    let n_rows = rows.len() as f64;
    let total_h = row_h * (n_rows + 2.0); // header + rows + total row
    let table_w: f64 = widths.iter().sum();
    let mut xs = Vec::with_capacity(12);
    xs.push(at.x);
    for w in &widths {
        let next = xs.last().copied().unwrap_or(at.x) + w;
        xs.push(next);
    }
    let mut handles: Vec<Handle> = Vec::new();
    // Grid: horizontal lines (top, header bottom, each row bottom, total top, bottom).
    let mut ys = Vec::with_capacity(rows.len() + 4);
    ys.push(at.y);
    ys.push(at.y - row_h);
    for i in 0..rows.len() {
        ys.push(at.y - row_h * (i as f64 + 2.0));
    }
    ys.push(at.y - row_h * (n_rows + 1.0)); // above the total row (= last row bottom)
    ys.push(at.y - total_h); // bottom = below the total row
    // The row lines already include the line above total (last row bottom), so only add the bottom.
    let mut line_ys: Vec<f64> = ys.clone();
    line_ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    for &y in &line_ys {
        let a = Vec2::new(at.x, y);
        let b = Vec2::new(at.x + table_w, y);
        let vs: Vec<PolyVertex> = vec![PolyVertex::new(a), PolyVertex::new(b)];
        let kind =
            EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vs, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false });
        handles.push(s.add_entity_on(kind, Some(LAYER_OUTLINE))?);
    }
    for &x in &xs {
        let vs = vec![PolyVertex::new(Vec2::new(x, at.y)), PolyVertex::new(Vec2::new(x, at.y - total_h))];
        let kind =
            EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vs, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false });
        handles.push(s.add_entity_on(kind, Some(LAYER_OUTLINE))?);
    }
    // Text: header, rows, total.
    let mut add_text = |handles: &mut Vec<Handle>, x: f64, y: f64, value: &str, right: bool| -> Result<()> {
        let j = if right { (HAlign::Right, VAlign::Baseline) } else { (HAlign::Left, VAlign::Baseline) };
        let px = if right { x - pad } else { x + pad };
        let kind = make_text(s, &style, Vec2::new(px, y), value, text_h, 0.0, j);
        handles.push(s.add_entity_on(kind, Some(LAYER_TEXT))?);
        Ok(())
    };
    let right_cols = [0usize, 4, 6, 7, 8, 9];
    let baseline = |row_top: f64| row_top - row_h + (row_h - text_h) * 0.5;
    let header_base = baseline(at.y);
    for (c, h) in headers.iter().enumerate() {
        let right = right_cols.contains(&c);
        // Right-aligned cells anchor on the cell's right edge (xs[c + 1]); left-aligned on xs[c].
        let x = if right { xs[c + 1] } else { xs[c] };
        add_text(&mut handles, x, header_base, h, right)?;
    }
    for (i, row) in rows.iter().enumerate() {
        let top = at.y - row_h * (i as f64 + 1.0);
        let base = baseline(top);
        for (c, (cell, _)) in row.iter().enumerate() {
            let right = right_cols.contains(&c);
            let x = if right { xs[c + 1] } else { xs[c] };
            add_text(&mut handles, x, base, cell, right)?;
        }
    }
    let total_top = at.y - row_h * (n_rows + 1.0);
    let total_base = baseline(total_top);
    add_text(&mut handles, xs[2], total_base, total_label, false)?;
    // Total qty belongs to column 6 and total mass to column 9: anchor at their right edges.
    add_text(&mut handles, xs[7], total_base, &qty_s, true)?;
    add_text(&mut handles, xs[10], total_base, &mass_s_total, true)?;
    Ok(handles)
}

/// JSON summary of the BOM (rows, totals, optional table handles / csv path / table bounds).
pub fn bom_json(t: &BomTable, handles: &[Handle], csv_path: Option<&str>) -> Value {
    let rows: Vec<Value> = t
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "no": i + 1,
                "category": r.category,
                "partName": r.part_name,
                "spec": r.spec,
                "length": r.length,
                "material": r.material,
                "qty": r.qty,
                "unitMass": r.unit_mass,
                "mass": r.mass,
                "totalMass": r.total_mass(),
                "ksStd": r.ks_std,
            })
        })
        .collect();
    let mut m = Map::new();
    m.insert("rows".into(), json!(rows));
    m.insert("rowCount".into(), json!(t.rows.len()));
    m.insert("totalQty".into(), json!(t.total_qty));
    m.insert("totalMassKg".into(), json!(t.total_mass));
    m.insert("scanned".into(), json!(t.scanned));
    m.insert("excludedHoles".into(), json!(t.excluded_holes));
    if !handles.is_empty() {
        m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    }
    if let Some(p) = csv_path {
        m.insert("csv".into(), json!(p));
        m.insert("csvBytes".into(), json!(bom_csv(t).len()));
    }
    Value::Object(m)
}

fn csv_param(p: &Value) -> Option<&str> {
    p.get("csv").or_else(|| p.get("csvPath")).or_else(|| p.get("path")).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn text_height_param(p: &Value) -> std::result::Result<f64, String> {
    match p.get("textHeight").or_else(|| p.get("height")) {
        None | Some(Value::Null) => Ok(3.0),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| "`textHeight`은(는) 숫자여야 합니다".to_string()),
    }
}

fn at_param(p: &Value) -> Result<Option<Vec2>> {
    match p.get("at") {
        None | Some(Value::Null) => Ok(None),
        Some(_) => point_param(p, "at").map(Some).ok_or_else(|| bad("ksbom", "`at`은(는) [x, y] 좌표여야 합니다")),
    }
}

/// Run the `ksbom` command: scan, then (optionally) insert the table at `at` and/or write CSV to `csv`.
pub fn run_bom(s: &mut Session, p: &Value) -> Result<Value> {
    let csv = csv_param(p).map(str::to_string);
    let text_h = text_height_param(p).map_err(|m| bad("ksbom", m))?;
    let at = at_param(p)?;
    let table = scan_bom(s.doc()?);
    let mut handles = Vec::new();
    if let Some(at) = at {
        handles = insert_bom_table(s, &table, at, text_h).map_err(|e| match e {
            crate::EngineError::Other(m) if m.starts_with("도면에서") => bad("ksbom", m),
            other => other,
        })?;
    }
    if let Some(path) = &csv {
        crate::file_access::check_write(path).map_err(|e| bad("ksbom", e))?;
        let text = bom_csv(&table);
        std::fs::write(path, text.as_bytes()).map_err(|e| bad("ksbom", format!("CSV를 쓰지 못했습니다 ({path}): {e}")))?;
    }
    s.echo(format!(
        "KS BOM: {}품목 {}개 · 총중량 {} kg{}",
        table.rows.len(),
        table.total_qty,
        mass_s(table.total_mass),
        if handles.is_empty() { String::new() } else { format!(" · 표 객체 {}개 삽입", handles.len()) }
    ));
    Ok(bom_json(&table, &handles, csv.as_deref()))
}

/// Command specification of `ksbom`.
pub fn specs() -> Vec<crate::cmd::CommandSpec> {
    vec![crate::cmd::CommandSpec::new("ksbom", "KS BOM (parts list from KS blocks)...", run_bom)
        .alias(&["ks-bom"])
        .params(
            "{at?: [x, y] (insert the BOM table with its top-left corner here), csv?: file path (write UTF-8 BOM CSV for Excel), textHeight?: mm (default 3.0)} → {rows: [{no, category, partName, spec, length, material, qty, unitMass, mass, totalMass, ksStd}], rowCount, totalQty, totalMassKg, scanned, excludedHoles, handles?, csv?, csvBytes?}. Scans the model-space INSERT blocks whose ATTRIB carries KS_STD/PART_NAME (KS parts from `ksparts`), groups by (KS_STD, PART_NAME, SPEC, LENGTH, MATERIAL); hole/tap blocks (CATEGORY=홀·탭) are left out. Without parameters the app opens the KS parts palette on its BOM view",
        )]
}

/// Interactive placement of the BOM table: one click inserts it at the picked point.
struct KsBomM {
    table: BomTable,
    text_h: f64,
}

impl Interactive for KsBomM {
    fn name(&self) -> &'static str {
        "KSBOM"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify BOM table top-left corner (Esc to cancel)", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            Input::Point(p) => {
                let handles = insert_bom_table(s, &self.table, p, self.text_h)?;
                s.echo(format!("KS BOM 표: 객체 {}개를 삽입했습니다.", handles.len()));
                Ok(Step::Cancel)
            }
            _ => Ok(Step::Continue),
        }
    }
}

impl Session {
    /// Start interactive placement of the KS BOM table (the table is scanned now and placed at the
    /// clicked point).
    pub fn start_ksbom_placement(&mut self, params: &Value) -> Result<()> {
        let text_h = text_height_param(params).map_err(|m| bad("ksbom", m))?;
        let table = scan_bom(self.doc()?);
        if table.rows.is_empty() {
            return Err(bad("ksbom", "도면에서 KS 부품 블록(INSERT)을 찾지 못해 BOM 표를 만들 수 없습니다"));
        }
        let enabled = crate::find_command("ksbom").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("ksbom", enabled, Box::new(KsBomM { table, text_h }))
    }
}
