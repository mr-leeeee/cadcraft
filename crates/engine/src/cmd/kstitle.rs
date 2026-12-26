//! KS 표제란 자동 기입 (`KSTITLE`, Util ▸ KS Title Block...).
//!
//! Draws the full KS title block in the bottom-right corner of the inner drawing border of a KS
//! paper frame (the `KSPAPER` sheet): the drawing title and company, the drawing scale taken
//! from the sheet's scale, the projection method (제3각법 / 제1각법), the author, an optional
//! checker, the date (today when left empty), the paper size, the material and the drawing number
//! with its revision, plus an optional revision table (REV | 일자 | 개정 내용 | 작성) stacked
//! above it.
//!
//! Every value is a separate plain `TEXT` entity on layer [`LAYER_TITLE`] (`KSP_TITLE`, white),
//! so it can be selected, inspected and edited (TEXTEDIT) one field at a time and never looks
//! like a KS part block to the BOM scan (which only reads `INSERT`s carrying a `KS_STD`
//! attribute). All title-block entities carry the xdata application [`XDATA_APP`] (`KS_TITLE`),
//! so running `kstitle` again (or `kspaper` with `replace_existing`) removes only what it made
//! earlier and never the user's own geometry.
//!
//! With no `size` / `scale` / `orientation` / `origin` the sheet is read from the KS paper trim
//! frame already in the drawing (the most recently added one), so the block lands exactly on
//! the existing frame. When the frame still carries the simpler one-box title block from
//! `kspaper(title_block: true)`, `kstitle` removes that box first and draws the full block in
//! its place (and `kspaper` removes the full block when it redraws the frame).
//!
//! `kspaper` also takes the same field object as `title_fields`, which draws this full block
//! instead of the simple one as part of the frame call.

use std::time::{SystemTime, UNIX_EPOCH};

use cadcraft_color::Color;
use cadcraft_doc::{Common, Drawing, EntityKind, HAlign, Handle, Line, Lineweight, RawTag, Space, VAlign, entity_bounds, xdata_of};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::kspaper::{self, KsSize};
use super::{CommandSpec, bad};
use crate::cmd::draw::make_text;
use crate::{Result, Session};

const CMD: &str = "kstitle";
const XDATA_TAG: &str = "kstitle";

/// Xdata application name on every title-block entity this command inserts.
pub const XDATA_APP: &str = "KS_TITLE";
/// Layer the whole title block (lines and text) is drawn on.
pub const LAYER_TITLE: &str = "KSP_TITLE";

// Row heights and text heights in paper mm before the sheet's text factor `k` and drawing scale.
const ROW_TOP: f64 = 19.0;
const ROW_MID: f64 = 11.5;
const ROW_BOTTOM: f64 = 11.5;
const REV_HEADER: f64 = 6.5;
const REV_ROW: f64 = 7.5;
const LABEL_H: f64 = 2.0;
const VALUE_H: f64 = 3.0;
const TITLE_H: f64 = 4.5;
const COMPANY_H: f64 = 3.6;
const REV_H: f64 = 2.2;

/// Title block column fractions: top row (품명 | 회사명), middle row without / with 검토,
/// bottom row (용지 | 재질 | 도면번호) and the revision table (REV | 일자 | 개정 내용 | 작성).
const TOP_FRACS: [f64; 2] = [0.55, 0.45];
const MID_FRACS: [f64; 4] = [0.20, 0.27, 0.25, 0.28];
const MID_CHECKED_FRACS: [f64; 5] = [0.17, 0.22, 0.20, 0.19, 0.22];
const BOTTOM_FRACS: [f64; 3] = [0.22, 0.31, 0.47];
const REV_FRACS: [f64; 4] = [0.12, 0.20, 0.48, 0.20];

/// Projection method (KS B 0001): third-angle (default) or first-angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Third,
    First,
}

impl Projection {
    /// The Korean label drawn in the 투상법 cell.
    pub fn label(self) -> &'static str {
        match self {
            Projection::Third => "제3각법",
            Projection::First => "제1각법",
        }
    }

    /// The JSON / UI key (`"third"` or `"first"`).
    pub fn key(self) -> &'static str {
        match self {
            Projection::Third => "third",
            Projection::First => "first",
        }
    }

    /// Parse `"third"` (3, 제3각법) or `"first"` (1, 제1각법).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "third" | "3" | "3rd" | "제3각법" => Some(Projection::Third),
            "first" | "1" | "1st" | "제1각법" => Some(Projection::First),
            _ => None,
        }
    }
}

/// One row of the revision table (위에서 아래로: 오래된 것 → 최근 것).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RevisionRow {
    pub rev: String,
    pub date: String,
    pub description: String,
    pub by: String,
}

/// The title block fields (the same object `kstitle` takes and `kspaper` takes as `title_fields`).
#[derive(Clone, Debug, PartialEq)]
pub struct TitleFields {
    pub company: String,
    pub drawing_title: String,
    pub drawing_no: String,
    pub author: String,
    pub checked: String,
    /// Empty = today (`YYYY-MM-DD`).
    pub date: String,
    pub revision: String,
    pub material: String,
    pub projection: Projection,
    /// Overrides the 척도 text; empty = the sheet's own scale label (`1:2`, …).
    pub scale_text: Option<String>,
    pub revisions: Vec<RevisionRow>,
    pub revision_table: bool,
}

impl Default for TitleFields {
    fn default() -> Self {
        TitleFields {
            company: String::new(),
            drawing_title: String::new(),
            drawing_no: String::new(),
            author: String::new(),
            checked: String::new(),
            date: String::new(),
            revision: "A".into(),
            material: String::new(),
            projection: Projection::Third,
            scale_text: None,
            revisions: Vec::new(),
            revision_table: true,
        }
    }
}

/// A sheet the title block is placed on: size, drawing scale, orientation and bottom-left corner
/// (in drawing units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub size: KsSize,
    pub scale: f64,
    pub portrait: bool,
    pub origin: Vec2,
}

impl Sheet {
    /// Paper width and height in mm after orientation.
    pub fn paper_mm(&self) -> (f64, f64) {
        let (w, h) = self.size.mm();
        if self.portrait { (h, w) } else { (w, h) }
    }

    /// Inner drawing border `[x0, y0, x1, y1]` in drawing units for a binding margin (mm on paper).
    pub fn inner(&self, binding_margin: f64) -> [f64; 4] {
        let (pw, ph) = self.paper_mm();
        let s = self.scale;
        let other = kspaper::OTHER_MARGIN * s;
        [self.origin.x + binding_margin * s, self.origin.y + other, self.origin.x + pw * s - other, self.origin.y + ph * s - other]
    }

    /// The sheet label shown in the 용지 cell: `A3 (420×297)`.
    pub fn paper_label(&self) -> String {
        let (pw, ph) = self.paper_mm();
        format!("{} ({}×{})", self.size.label(), pw.round() as i64, ph.round() as i64)
    }
}

/// Title block width on paper (mm) and the text / row factor.
fn metrics(size: KsSize) -> (f64, f64) {
    match size {
        KsSize::A1 => (190.0, 1.4),
        KsSize::A2 => (170.0, 1.25),
        KsSize::A3 => (150.0, 1.0),
        KsSize::A4 => (130.0, 0.9),
    }
}

/// Today's local date as `YYYY-MM-DD`; the web build has no clock, so it returns an empty string
/// there and the caller passes `date`.
pub fn today() -> String {
    if cfg!(target_arch = "wasm32") {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        return chrono::DateTime::from_timestamp_millis(ms).map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    }
    #[cfg(target_arch = "wasm32")]
    {
        String::new()
    }
}

/// Width estimate of `text` at height `h`: full width for Hangul / CJK / full-width characters,
/// 0.62·h for Latin letters, digits and punctuation.
fn text_width(text: &str, h: f64) -> f64 {
    text.chars().map(|c| if is_wide_char(c) { h } else { 0.62 * h }).sum()
}

fn is_wide_char(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
    )
}

/// `want` shrunk so `text` fits `max_w` (never below `min_h`, nor above `want`).
fn fit_height(text: &str, want: f64, max_w: f64, min_h: f64) -> f64 {
    let w = text_width(text, want);
    if w <= max_w || w <= 0.0 { want } else { (want * max_w / w).max(min_h.min(want)) }
}

/// One text to place: where, what, height and justification.
#[derive(Clone, Debug, PartialEq)]
struct TextSpec {
    at: Vec2,
    text: String,
    height: f64,
    halign: HAlign,
    valign: VAlign,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Cell {
    fn cx(self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
    fn cy(self) -> f64 {
        (self.y0 + self.y1) / 2.0
    }
    fn w(self) -> f64 {
        self.x1 - self.x0
    }
}

/// The laid-out title block, in drawing units (before any entity is created).
#[derive(Clone, Debug, PartialEq)]
struct TitleLayout {
    /// Main block `[x0, y0, x1, y1]`.
    block: [f64; 4],
    /// Revision table `[x0, y0, x1, y1]` when drawn (`y0` is the title block's top).
    revisions: Option<[f64; 4]>,
    lines: Vec<(Vec2, Vec2)>,
    texts: Vec<TextSpec>,
}

/// Split `[x0, x1]` into column cells of row `[y0, y1]` by `fracs`; the last cell ends exactly at `x1`.
fn row_cells(x0: f64, x1: f64, y0: f64, y1: f64, fracs: &[f64]) -> Vec<Cell> {
    let w = x1 - x0;
    let mut x = x0;
    let mut out = Vec::with_capacity(fracs.len());
    for f in fracs {
        let nx = x + f * w;
        out.push(Cell { x0: x, y0, x1: nx, y1 });
        x = nx;
    }
    if let Some(last) = out.last_mut() {
        last.x1 = x1;
    }
    out
}

/// A small label at the top-left of `cell` (e.g. `회사명 / COMPANY`).
fn push_label(texts: &mut Vec<TextSpec>, cell: Cell, label: &str, u: f64) {
    texts.push(TextSpec {
        at: Vec2::new(cell.x0 + 1.1 * u, cell.y1 - 1.0 * u),
        text: label.to_string(),
        height: LABEL_H * u,
        halign: HAlign::Left,
        valign: VAlign::Top,
    });
}

/// A value centered in `cell` below its label, shrunk to fit the cell width.
fn push_value(texts: &mut Vec<TextSpec>, cell: Cell, value: &str, want: f64, u: f64, s: f64) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let top = cell.y1 - (1.0 + LABEL_H + 0.6) * u;
    let bottom = cell.y0;
    let max_w = (cell.w() - 2.2 * u).max(1.0);
    let h = fit_height(value, want * u, max_w, 1.0 * s);
    texts.push(TextSpec {
        at: Vec2::new(cell.cx(), (top + bottom) / 2.0),
        text: value.to_string(),
        height: h,
        halign: HAlign::Center,
        valign: VAlign::Middle,
    });
}

/// A centered line of text without a label (revision table header and cells).
fn push_centered(texts: &mut Vec<TextSpec>, cell: Cell, text: &str, want: f64, u: f64, s: f64) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let max_w = (cell.w() - 1.6 * u).max(1.0);
    let h = fit_height(text, want * u, max_w, 1.0 * s);
    texts.push(TextSpec { at: Vec2::new(cell.cx(), cell.cy()), text: text.to_string(), height: h, halign: HAlign::Center, valign: VAlign::Middle });
}

fn build_layout(sheet: &Sheet, inner: [f64; 4], fields: &TitleFields) -> TitleLayout {
    let s = sheet.scale;
    let (w_mm, k) = metrics(sheet.size);
    let u = k * s;
    let w = w_mm * s;
    let x1 = inner[2];
    let y0 = inner[1];
    let x0 = x1 - w;
    let hb = ROW_BOTTOM * u;
    let hm = ROW_MID * u;
    let ht = ROW_TOP * u;
    let yb = y0 + hb;
    let ym = yb + hm;
    let y1 = ym + ht;
    let mut lines: Vec<(Vec2, Vec2)> = Vec::new();
    let mut texts: Vec<TextSpec> = Vec::new();

    // Outline (the right and bottom edges coincide with the inner drawing border) and row separators.
    for (a, b) in [
        (Vec2::new(x0, y1), Vec2::new(x1, y1)),
        (Vec2::new(x0, y0), Vec2::new(x0, y1)),
        (Vec2::new(x0, y0), Vec2::new(x1, y0)),
        (Vec2::new(x1, y0), Vec2::new(x1, y1)),
        (Vec2::new(x0, yb), Vec2::new(x1, yb)),
        (Vec2::new(x0, ym), Vec2::new(x1, ym)),
    ] {
        lines.push((a, b));
    }

    let checked = fields.checked.trim();
    let mid_fracs: &[f64] = if checked.is_empty() { &MID_FRACS } else { &MID_CHECKED_FRACS };
    let top = row_cells(x0, x1, ym, y1, &TOP_FRACS);
    let mid = row_cells(x0, x1, yb, ym, mid_fracs);
    let bottom = row_cells(x0, x1, y0, yb, &BOTTOM_FRACS);
    for cells in [&top, &mid, &bottom] {
        for c in cells.iter().skip(1) {
            lines.push((Vec2::new(c.x0, c.y0), Vec2::new(c.x0, c.y1)));
        }
    }

    let scale_text = fields
        .scale_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| kspaper::scale_label(sheet.scale));
    let date = if fields.date.trim().is_empty() { today() } else { fields.date.trim().to_string() };
    let drawing_no = fields.drawing_no.trim();
    let revision = fields.revision.trim();
    let drawing_no_text = if drawing_no.is_empty() {
        String::new()
    } else if revision.is_empty() {
        drawing_no.to_string()
    } else {
        format!("{drawing_no} (REV {revision})")
    };

    // Top row: drawing title and company.
    push_label(&mut texts, top[0], "품명 / TITLE", u);
    push_value(&mut texts, top[0], &fields.drawing_title, TITLE_H, u, s);
    push_label(&mut texts, top[1], "회사명 / COMPANY", u);
    push_value(&mut texts, top[1], &fields.company, COMPANY_H, u, s);

    // Middle row: scale, projection, author, optional checker, date.
    let (mid_labels, mid_values): (Vec<&str>, Vec<String>) = if checked.is_empty() {
        (vec!["척도", "투상법", "작성자", "일자"], vec![scale_text, fields.projection.label().to_string(), fields.author.trim().to_string(), date])
    } else {
        (
            vec!["척도", "투상법", "작성자", "검토", "일자"],
            vec![scale_text, fields.projection.label().to_string(), fields.author.trim().to_string(), checked.to_string(), date],
        )
    };
    for (cell, label) in mid.iter().zip(mid_labels) {
        push_label(&mut texts, *cell, label, u);
    }
    for (cell, value) in mid.iter().zip(mid_values) {
        push_value(&mut texts, *cell, &value, VALUE_H, u, s);
    }

    // Bottom row: paper, material, drawing number.
    push_label(&mut texts, bottom[0], "용지", u);
    push_value(&mut texts, bottom[0], &sheet.paper_label(), VALUE_H, u, s);
    push_label(&mut texts, bottom[1], "재질", u);
    push_value(&mut texts, bottom[1], &fields.material, VALUE_H, u, s);
    push_label(&mut texts, bottom[2], "도면번호 / DWG NO.", u);
    push_value(&mut texts, bottom[2], &drawing_no_text, VALUE_H, u, s);

    // Revision table, stacked above the title block's top line.
    let mut revisions = None;
    let n = fields.revisions.len();
    if fields.revision_table && n > 0 {
        let hh = REV_HEADER * u;
        let rh = REV_ROW * u;
        let rev_top = y1 + hh + rh * n as f64;
        revisions = Some([x0, y1, x1, rev_top]);
        for (a, b) in [
            (Vec2::new(x0, y1), Vec2::new(x0, rev_top)),
            (Vec2::new(x0, rev_top), Vec2::new(x1, rev_top)),
            (Vec2::new(x1, y1), Vec2::new(x1, rev_top)),
        ] {
            lines.push((a, b));
        }
        let cols = row_cells(x0, x1, y1, rev_top, &REV_FRACS);
        for c in cols.iter().skip(1) {
            lines.push((Vec2::new(c.x0, y1), Vec2::new(c.x0, rev_top)));
        }
        // Header row sits on top; row 0 (oldest) is the first below the header.
        let header_bottom = y1 + rh * n as f64;
        lines.push((Vec2::new(x0, header_bottom), Vec2::new(x1, header_bottom)));
        for i in 1..n {
            let y = y1 + rh * i as f64;
            lines.push((Vec2::new(x0, y), Vec2::new(x1, y)));
        }
        let header = row_cells(x0, x1, header_bottom, rev_top, &REV_FRACS);
        for (cell, label) in header.iter().zip(["REV", "일자", "개정 내용", "작성"]) {
            push_centered(&mut texts, *cell, label, LABEL_H, u, s);
        }
        for (i, row) in fields.revisions.iter().enumerate() {
            let lo = y1 + rh * (n - 1 - i) as f64;
            let cells = row_cells(x0, x1, lo, lo + rh, &REV_FRACS);
            push_centered(&mut texts, cells[0], &row.rev, REV_H, u, s);
            push_centered(&mut texts, cells[1], &row.date, REV_H, u, s);
            // The description is left-aligned inside its cell.
            let desc = row.description.trim();
            if !desc.is_empty() {
                let max_w = (cells[2].w() - 2.2 * u).max(1.0);
                let h = fit_height(desc, REV_H * u, max_w, 1.0 * s);
                texts.push(TextSpec {
                    at: Vec2::new(cells[2].x0 + 1.1 * u, cells[2].cy()),
                    text: desc.to_string(),
                    height: h,
                    halign: HAlign::Left,
                    valign: VAlign::Middle,
                });
            }
            push_centered(&mut texts, cells[3], &row.by, REV_H, u, s);
        }
    }

    TitleLayout { block: [x0, y0, x1, y1], revisions, lines, texts }
}

/// One entity the title block needs: its layer, geometry and optional own lineweight.
pub struct TitleEntity {
    pub layer: &'static str,
    pub kind: EntityKind,
    pub lineweight: Option<Lineweight>,
}

/// Build the title block's lines and text entities for `sheet` inside the border `inner`.
pub fn build_title_entities(s: &Session, sheet: &Sheet, inner: [f64; 4], fields: &TitleFields) -> Result<Vec<TitleEntity>> {
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let layout = build_layout(sheet, inner, fields);
    let mut out = Vec::with_capacity(layout.lines.len() + layout.texts.len());
    for (a, b) in &layout.lines {
        out.push(TitleEntity { layer: LAYER_TITLE, kind: EntityKind::Line(Line { a: a.to3(0.0), b: b.to3(0.0) }), lineweight: None });
    }
    for t in &layout.texts {
        let kind = make_text(s, &style, t.at, &t.text, t.height, 0.0, (t.halign, t.valign));
        out.push(TitleEntity { layer: LAYER_TITLE, kind, lineweight: None });
    }
    Ok(out)
}

/// Whether `e` is a title-block entity made by `kstitle` (it carries the [`XDATA_APP`] xdata).
pub fn is_title_entity(e: &cadcraft_doc::Entity) -> bool {
    xdata_of(&e.common.xdata, XDATA_APP).is_some()
}

/// The common properties of a title-block entity (layer, lineweight and the `KS_TITLE` xdata).
pub fn title_common(layer: &str, lineweight: Option<Lineweight>) -> Common {
    let mut common = Common { layer: layer.to_string(), ..Common::default() };
    if let Some(lw) = lineweight {
        common.lineweight = lw;
    }
    common.xdata = vec![RawTag { code: 1001, value: XDATA_APP.to_string() }, RawTag { code: 1000, value: XDATA_TAG.to_string() }];
    common
}

/// Create the `KSP_TITLE` layer when it is missing (white, Continuous, 0.35 mm).
pub fn ensure_title_layer(s: &mut Session) -> Result<()> {
    let d = s.doc_mut()?;
    if d.layer(LAYER_TITLE).is_some() {
        return Ok(());
    }
    d.ensure_layer(LAYER_TITLE);
    if let Some(l) = d.layer_mut(LAYER_TITLE) {
        l.color = Color::Index(7);
        l.linetype = "Continuous".into();
        l.lineweight = Lineweight::Mm100(35);
    }
    Ok(())
}

/// Read the KS paper trim frame already in the drawing (the most recently added closed `paper`
/// polyline carrying the `KS_PAPER` xdata) as a [`Sheet`] plus the binding margin it was drawn
/// with. A frame drawn with the sheet descriptor (`kspaper` since KS v5.5) is read exactly; an
/// older frame falls back to its size, preferring the smallest paper size where two sizes at
/// different scales share one size (A4 1:1 = A2 1:2).
pub fn detect_sheet(d: &Drawing) -> Option<(Sheet, f64)> {
    let frame = d
        .model
        .iter()
        .filter(|e| {
            kspaper::is_ks_entity(e)
                && e.common.layer.eq_ignore_ascii_case(kspaper::LAYER_PAPER)
                && matches!(&e.kind, EntityKind::LwPolyline(pl) if pl.closed)
        })
        .last()?;
    let b = entity_bounds(d, frame, 0);
    let (w, h) = (b.width(), b.height());
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    if let Some((size, scale, portrait, margin)) = kspaper::read_sheet_tag(frame) {
        return Some((Sheet { size, scale, portrait, origin: b.min }, margin));
    }
    let mut best: Option<(f64, Sheet)> = None;
    for size in [KsSize::A4, KsSize::A3, KsSize::A2, KsSize::A1] {
        for portrait in [false, true] {
            let (pw, ph) = if portrait {
                let (uw, uh) = size.mm();
                (uh, uw)
            } else {
                size.mm()
            };
            let scale = w / pw;
            if !(scale.is_finite() && scale > 0.0) {
                continue;
            }
            let err = ((ph * scale - h) / h).abs();
            if err <= 1e-4 && best.as_ref().is_none_or(|(e, _)| err < *e) {
                best = Some((err, Sheet { size, scale, portrait, origin: b.min }));
            }
        }
    }
    best.map(|(_, s)| (s, kspaper::DEFAULT_BINDING_MARGIN))
}

/// Read `title_fields` / kstitle JSON: string fields, projection, revision rows and flags.
/// Unknown keys are ignored; a wrong type is an error.
pub fn parse_fields(p: &Value) -> std::result::Result<TitleFields, String> {
    let mut out = TitleFields::default();
    if !p.is_object() && !p.is_null() {
        return Err("표제란 항목은 JSON 객체여야 합니다".to_string());
    }
    let get = |keys: &[&str]| keys.iter().find_map(|k| p.get(*k).filter(|v| !v.is_null()));
    let text = |keys: &[&str], name: &str| -> std::result::Result<Option<String>, String> {
        match get(keys) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
            Some(_) => Err(format!("`{name}`은(는) 문자열이어야 합니다")),
        }
    };
    let flag = |keys: &[&str], name: &str| -> std::result::Result<Option<bool>, String> {
        match get(keys) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(format!("`{name}`은(는) true 또는 false여야 합니다")),
        }
    };
    if let Some(v) = text(&["company", "회사명"], "company")? {
        out.company = v;
    }
    if let Some(v) = text(&["drawingTitle", "drawing_title", "title", "품명"], "drawingTitle")? {
        out.drawing_title = v;
    }
    if let Some(v) = text(&["drawingNo", "drawing_no"], "drawingNo")? {
        out.drawing_no = v;
    }
    if let Some(v) = text(&["author", "작성자"], "author")? {
        out.author = v;
    }
    if let Some(v) = text(&["checked", "검토"], "checked")? {
        out.checked = v;
    }
    if let Some(v) = text(&["date", "일자"], "date")? {
        out.date = v;
    }
    // A revision letter may also be given as a number (`"revision": 1` → `1`).
    match get(&["revision", "리비전"]) {
        None => {}
        Some(Value::String(s)) => out.revision = s.trim().to_string(),
        Some(Value::Number(n)) => out.revision = n.to_string(),
        Some(_) => return Err("`revision`은(는) 문자열이어야 합니다".to_string()),
    }
    if let Some(v) = text(&["material", "재질"], "material")? {
        out.material = v;
    }
    if let Some(v) = text(&["scaleText", "scale_text"], "scaleText")? {
        out.scale_text = Some(v);
    }
    if let Some(v) = text(&["projection", "투상법"], "projection")? {
        out.projection = Projection::parse(&v).ok_or_else(|| format!("알 수 없는 투상법 `{v}`: third, first (제3각법, 제1각법)"))?;
    }
    if let Some(b) = flag(&["revisionTable", "revision_table"], "revisionTable")? {
        out.revision_table = b;
    }
    if let Some(v) = get(&["revisions", "개정"]) {
        let arr = v.as_array().ok_or_else(|| "`revisions`은(는) 배열이어야 합니다".to_string())?;
        out.revisions.clear();
        for (i, item) in arr.iter().enumerate() {
            let obj = item.as_object().ok_or_else(|| format!("`revisions[{i}]`은(는) 객체여야 합니다"))?;
            let part = |keys: &[&str]| -> std::result::Result<String, String> {
                match keys.iter().find_map(|k| obj.get(*k).filter(|v| !v.is_null())) {
                    None => Ok(String::new()),
                    Some(Value::String(s)) => Ok(s.trim().to_string()),
                    Some(Value::Number(n)) => Ok(n.to_string()),
                    Some(_) => Err(format!("`revisions[{i}]`의 {}은(는) 문자열이어야 합니다", keys[0])),
                }
            };
            out.revisions.push(RevisionRow {
                rev: part(&["rev", "리비전"])?,
                date: part(&["date", "일자"])?,
                description: part(&["description", "desc", "text", "내용"])?,
                by: part(&["by", "author", "작성"])?,
            });
        }
    }
    Ok(out)
}

/// Remove every entity an earlier `kstitle` call inserted; returns how many were removed.
fn remove_title_entities(d: &mut Drawing) -> usize {
    let old: Vec<Handle> = d.model.iter().filter(|e| is_title_entity(e)).map(|e| e.handle).collect();
    let mut removed = 0;
    for h in old {
        if d.remove_entity(h).is_some() {
            removed += 1;
        }
    }
    removed
}

/// Remove the simple one-box title block `kspaper(title_block: true)` drew (its lines and text
/// inside the bottom-right title-block rectangle on `KS_PAPER` xdata), leaving the rest of the
/// frame alone; returns how many entities were removed.
fn remove_simple_title_block(d: &mut Drawing, inner: [f64; 4], size: KsSize, scale: f64) -> usize {
    let r = kspaper::simple_title_block_rect(inner, size, scale);
    let eps = 1e-6 * (1.0 + scale);
    let inside = |p: Vec2| p.x >= r[0] - eps && p.x <= r[2] + eps && p.y >= r[1] - eps && p.y <= r[3] + eps;
    let old: Vec<Handle> = d
        .model
        .iter()
        .filter(|e| {
            kspaper::is_ks_entity(e)
                && match &e.kind {
                    EntityKind::Line(l) => inside(l.a.xy()) && inside(l.b.xy()),
                    EntityKind::Text(t) => inside(t.align_pt.unwrap_or(t.insert).xy()),
                    _ => false,
                }
        })
        .map(|e| e.handle)
        .collect();
    let mut removed = 0;
    for h in old {
        if d.remove_entity(h).is_some() {
            removed += 1;
        }
    }
    removed
}

/// The sheet and binding margin from the kstitle parameters, falling back to the KS frame in the
/// drawing (or an A4 landscape sheet at the origin when there is none).
fn resolve_sheet(s: &Session, p: &Value) -> std::result::Result<(Sheet, f64), String> {
    let mut size = None;
    let mut scale = None;
    let mut portrait = None;
    let mut origin = None;
    let mut margin: Option<f64> = None;
    if let Some(v) = p.get("size").filter(|v| !v.is_null()) {
        let key = v.as_str().ok_or_else(|| "`size`은(는) 문자열(a1|a2|a3|a4)이어야 합니다".to_string())?;
        size = Some(KsSize::from_key(key).ok_or_else(|| format!("알 수 없는 용지 크기 `{key}`: a1, a2, a3, a4"))?);
    }
    if let Some(v) = p.get("scale").filter(|v| !v.is_null()) {
        scale = Some(v.as_f64().filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| "`scale`은(는) 0보다 큰 숫자여야 합니다".to_string())?);
    }
    if let Some(v) = p.get("orientation").filter(|v| !v.is_null()) {
        let o = v.as_str().ok_or_else(|| "`orientation`은(는) landscape 또는 portrait여야 합니다".to_string())?;
        portrait = Some(match o.trim().to_ascii_lowercase().as_str() {
            "landscape" | "가로" => false,
            "portrait" | "세로" => true,
            _ => return Err(format!("알 수 없는 방향 `{o}`: landscape, portrait")),
        });
    }
    if let Some(v) = p.get("origin").or_else(|| p.get("at")).filter(|v| !v.is_null()) {
        let arr = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| "`origin`은(는) [x, y] 숫자 배열이어야 합니다".to_string())?;
        let xy = |i: usize| arr[i].as_f64().filter(|x| x.is_finite()).ok_or_else(|| "`origin` 좌표는 유한한 숫자여야 합니다".to_string());
        origin = Some(Vec2::new(xy(0)?, xy(1)?));
    }
    if let Some(v) = p.get("bindingMargin").or_else(|| p.get("binding_margin")).filter(|v| !v.is_null()) {
        margin = Some(v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| "`bindingMargin`은(는) 0 이상의 숫자여야 합니다".to_string())?);
    }
    let detected = s.doc().ok().and_then(detect_sheet);
    let sheet = Sheet {
        size: size.or(detected.map(|(d, _)| d.size)).unwrap_or(KsSize::A4),
        portrait: portrait.or(detected.map(|(d, _)| d.portrait)).unwrap_or(false),
        scale: scale.or(detected.map(|(d, _)| d.scale)).unwrap_or(1.0),
        origin: origin.or(detected.map(|(d, _)| d.origin)).unwrap_or(Vec2::ZERO),
    };
    let margin = margin.or(detected.map(|(_, m)| m)).unwrap_or(kspaper::DEFAULT_BINDING_MARGIN);
    let inner = sheet.inner(margin);
    if inner[2] - inner[0] <= 1.0 || inner[3] - inner[1] <= 1.0 {
        return Err(format!("`bindingMargin` {margin:.1} mm is too large for a {} sheet", sheet.size.label()));
    }
    Ok((sheet, margin))
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let fields = parse_fields(p).map_err(|m| bad(CMD, m))?;
    let (sheet, margin) = resolve_sheet(s, p).map_err(|m| bad(CMD, m))?;
    let inner = sheet.inner(margin);
    let replace_existing = p.get("replaceExisting").or_else(|| p.get("replace_existing")).and_then(Value::as_bool).unwrap_or(true);
    let specs = build_title_entities(s, &sheet, inner, &fields)?;
    ensure_title_layer(s)?;
    let d = s.doc_mut()?;
    let mut removed = 0;
    if replace_existing {
        removed += remove_title_entities(d);
        removed += remove_simple_title_block(d, inner, sheet.size, sheet.scale);
    }
    let layout = build_layout(&sheet, inner, &fields);
    let mut handles = Vec::with_capacity(specs.len());
    for sp in specs {
        handles.push(d.add(&Space::Model, title_common(sp.layer, sp.lineweight), sp.kind)?);
    }
    let scale_label = kspaper::scale_label(sheet.scale);
    let date = if fields.date.trim().is_empty() { today() } else { fields.date.trim().to_string() };
    let numbering = if fields.drawing_no.trim().is_empty() {
        String::new()
    } else if fields.revision.trim().is_empty() {
        format!(" ({})", fields.drawing_no.trim())
    } else {
        format!(" ({} REV {})", fields.drawing_no.trim(), fields.revision.trim())
    };
    let message = format!("{} {} KS 표제란이 기입되었습니다.{numbering}", sheet.size.label(), scale_label);
    Ok(json!({
        "size": sheet.size.label(),
        "sizeKey": sheet.size.key(),
        "orientation": if sheet.portrait { "portrait" } else { "landscape" },
        "scale": sheet.scale,
        "scaleLabel": scale_label,
        "origin": [sheet.origin.x, sheet.origin.y],
        "innerBorder": [[inner[0], inner[1]], [inner[2], inner[3]]],
        "block": [[layout.block[0], layout.block[1]], [layout.block[2], layout.block[3]]],
        "revisionTable": layout.revisions.is_some(),
        "revisionRows": if fields.revision_table { fields.revisions.len() } else { 0 },
        "fields": {
            "company": fields.company,
            "drawingTitle": fields.drawing_title,
            "drawingNo": fields.drawing_no,
            "scale": fields.scale_text.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| scale_label.clone()),
            "author": fields.author,
            "checked": fields.checked,
            "date": date,
            "revision": fields.revision,
            "material": fields.material,
            "projection": fields.projection.label(),
            "projectionKey": fields.projection.key(),
        },
        "replaceExisting": replace_existing,
        "removed": removed,
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "layer": LAYER_TITLE,
        "layers": [kspaper::LAYER_BORDER, kspaper::LAYER_TEXT, kspaper::LAYER_PAPER, LAYER_TITLE],
        "message": message,
    }))
}

/// The `KSTITLE` command description.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("kstitle", "KS Title Block...", run)
            .menu(&["Util", "KS Title Block..."])
            .alias(&["kstb", "kstitleblock"])
            .params(
                "{size?: a1|a2|a3|a4 (default: the KS frame in the drawing, else a4), scale?: number > 0 (drawing scale; default: the frame's scale, else 1), orientation?: landscape|portrait (default: the frame's), origin?: [x, y] (sheet bottom-left; default: the frame's), bindingMargin?: mm (default 25), company? (회사명), drawingTitle? (품명/도면 제목), drawingNo? (도면번호), author? (작성자), checked? (검토/승인, optional column), date? (작성일, YYYY-MM-DD; empty = today), revision? (리비전, default A; shown as 도면번호 (REV A)), material? (재질), projection?: third|first (제3각법 default / 제1각법), scaleText? (척도 글자 덮어쓰기; default the sheet's scale label), revisions?: [{rev, date, description, by}] (revision table rows, top to bottom), revisionTable?: bool (default true; the table is drawn when revisions has rows), replaceExisting?: bool (default true; removes the earlier title block and the simple kspaper title box)} → {size, sizeKey, orientation, scale, scaleLabel, origin, innerBorder, block, revisionTable, revisionRows, fields: {company, drawingTitle, drawingNo, scale, author, checked, date, revision, material, projection, projectionKey}, replaceExisting, removed, handles, layer, layers, message}: draws the full KS title block in the bottom-right corner of the KS paper frame's inner border (품명·회사명·척도·투상법·작성자·검토·일자·용지·재질·도면번호 and the optional revision table) as plain TEXT and lines on layer KSP_TITLE (xdata KS_TITLE) so every field can be edited with TEXTEDIT and the BOM scan ignores it",
            ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> Session {
        Session::new()
    }

    fn texts_on(d: &Drawing, layer: &str) -> Vec<String> {
        d.model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) if e.common.layer.eq_ignore_ascii_case(layer) => Some(t.value.clone()),
                _ => None,
            })
            .collect()
    }

    fn full_fields() -> Value {
        json!({
            "company": "경민테크(주)",
            "drawingTitle": "집진기 플랜지 하우징",
            "drawingNo": "KM-2612-004",
            "author": "이해광",
            "date": "2026-12-25",
            "revision": "B",
            "material": "SS400",
            "projection": "third",
            "revisions": [
                { "rev": "A", "date": "2026-12-20", "description": "초안작성", "by": "이해광" },
                { "rev": "B", "date": "2026-12-25", "description": "볼트 홀 PCD 수정", "by": "이해광" },
            ],
        })
    }

    #[test]
    fn fills_the_full_title_block_inside_an_a3_frame() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a3", "scale": 2.0, "title_block": false })).unwrap();
        let r = s.execute("kstitle", &full_fields()).unwrap();
        assert_eq!(r["size"], "A3");
        assert_eq!(r["scale"], 2.0);
        assert_eq!(r["scaleLabel"], "1:2");
        assert_eq!(r["origin"], json!([0.0, 0.0]));
        assert_eq!(r["innerBorder"], json!([[50.0, 20.0], [820.0, 574.0]]));
        assert_eq!(r["layer"], "KSP_TITLE");
        assert_eq!(r["revisionTable"], true);
        assert_eq!(r["revisionRows"], 2);
        assert_eq!(r["fields"]["date"], "2026-12-25");
        assert_eq!(r["fields"]["projection"], "제3각법");
        assert_eq!(r["fields"]["scale"], "1:2");
        assert_eq!(r["message"], "A3 1:2 KS 표제란이 기입되었습니다. (KM-2612-004 REV B)");

        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        // Labels (Korean drafting terms) and the filled values, in layout order.
        for want in [
            "품명 / TITLE",
            "집진기 플랜지 하우징",
            "회사명 / COMPANY",
            "경민테크(주)",
            "척도",
            "1:2",
            "투상법",
            "제3각법",
            "작성자",
            "이해광",
            "일자",
            "2026-12-25",
            "용지",
            "A3 (420×297)",
            "재질",
            "SS400",
            "도면번호 / DWG NO.",
            "KM-2612-004 (REV B)",
            "REV",
            "개정 내용",
            "초안작성",
            "볼트 홀 PCD 수정",
            "2026-12-20",
        ] {
            assert!(texts.iter().any(|t| t == want), "missing text {want:?} in {texts:?}");
        }
        // No checker column when checked is empty.
        assert!(!texts.iter().any(|t| t == "검토"));
        // Every title-block entity carries the KS_TITLE xdata and lives on KSP_TITLE.
        let handles = r["handles"].as_array().unwrap();
        assert!(!handles.is_empty());
        for h in handles {
            let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
            let e = d.entity(h).unwrap();
            assert!(is_title_entity(e));
            assert_eq!(e.common.layer, LAYER_TITLE);
        }
        assert_eq!(d.model.iter().filter(|e| is_title_entity(e)).count(), handles.len());
        // Layer KSP_TITLE is white Continuous 0.35 mm.
        let layer = d.layer(LAYER_TITLE).unwrap();
        assert_eq!(layer.color, Color::Index(7));
        assert_eq!(layer.lineweight, Lineweight::Mm100(35));
    }

    #[test]
    fn scale_and_date_default_to_the_sheet_scale_and_today() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a4", "scale": 1.0, "title_block": false })).unwrap();
        let r = s.execute("kstitle", &json!({ "drawingTitle": "브래킷" })).unwrap();
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        assert!(texts.iter().any(|t| t == "1:1"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "A4 (297×210)"), "{texts:?}");
        let today_text = today();
        assert_eq!(r["fields"]["date"], today_text);
        assert!(texts.iter().any(|t| *t == today_text), "{texts:?}");
        // Empty drawing number draws no number and no "(REV A)" suffix.
        assert!(!texts.iter().any(|t| t.contains("REV A")), "{texts:?}");
        assert_eq!(r["message"], "A4 1:1 KS 표제란이 기입되었습니다.");
    }

    #[test]
    fn detects_the_existing_frame_placement_orientation_and_scale() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a2", "scale": 2.0, "orientation": "portrait", "at": [100.0, 50.0], "title_block": false })).unwrap();
        let r = s.execute("kstitle", &json!({ "company": "경민테크(주)" })).unwrap();
        assert_eq!(r["size"], "A2");
        assert_eq!(r["orientation"], "portrait");
        assert_eq!(r["scale"], 2.0);
        assert_eq!(r["origin"], json!([100.0, 50.0]));
        assert_eq!(r["scaleLabel"], "1:2");
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        assert!(texts.iter().any(|t| t == "A2 (420×594)"), "{texts:?}");
        // The block ends at the inner border's right edge and starts at its bottom edge.
        let inner = [100.0 + 50.0, 50.0 + 20.0, 100.0 + 840.0 - 20.0, 50.0 + 1188.0 - 20.0];
        let block = r["block"].as_array().unwrap();
        assert_eq!(block[1][0].as_f64().unwrap(), inner[2]);
        assert_eq!(block[0][1].as_f64().unwrap(), inner[1]);
    }

    #[test]
    fn replaces_the_previous_title_block_and_the_simple_kspaper_box() {
        let mut s = session();
        // The frame with the simple title box (kspaper's default).
        s.execute("kspaper", &json!({ "size": "a4" })).unwrap();
        let user = s.execute("line", &json!({ "points": [[40.0, 60.0], [120.0, 60.0]] })).unwrap();
        let uh = user["handles"][0].as_str().unwrap().to_string();
        {
            let d = s.doc().unwrap();
            let simple = texts_on(d, kspaper::LAYER_TEXT);
            assert_eq!(simple, ["도명", "척도", "1:1", "용지", "A4", "날짜", "작성"]);
        }
        let r = s.execute("kstitle", &full_fields()).unwrap();
        {
            let d = s.doc().unwrap();
            // The simple box (7 texts and its 7 lines) is gone; the frame, centre marks and border stay.
            assert!(texts_on(d, kspaper::LAYER_TEXT).is_empty(), "simple box text must be removed");
            let border_now = d.model.iter().filter(|e| e.common.layer == kspaper::LAYER_BORDER).count();
            assert_eq!(border_now, 4 + 4, "inner border (4 lines) and centre marks (4 lines) remain");
            // The user's own line is untouched.
            let handles: Vec<String> = d.model.iter().map(|e| e.handle.hex()).collect();
            assert!(handles.contains(&uh));
            // One closed frame is still the only Multi-Plot frame.
            let (books, _) = crate::cmd::frame_books_with_options(d, crate::cmd::FrameFindOptions::flexible(1.0));
            assert_eq!(books.iter().flatten().count(), 1);
        }
        // Running again with another company replaces the earlier block instead of stacking it.
        let first = r["handles"].as_array().unwrap().len();
        let r2 = s.execute("kstitle", &json!({ "company": "다른회사", "drawingTitle": "새 도면" })).unwrap();
        assert_eq!(r2["removed"], first);
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        assert!(texts.iter().any(|t| t == "다른회사"));
        assert!(!texts.iter().any(|t| t == "경민테크(주)"));
        assert_eq!(d.model.iter().filter(|e| is_title_entity(e)).count(), r2["handles"].as_array().unwrap().len());
    }

    #[test]
    fn kspaper_with_title_fields_draws_the_full_block_and_redrawing_removes_it() {
        let mut s = session();
        let r = s.execute("kspaper", &json!({ "size": "a3", "title_fields": full_fields() })).unwrap();
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        assert!(texts.iter().any(|t| t == "KM-2612-004 (REV B)"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "도명"), "the simple box is not drawn when title_fields is given");
        assert!(texts_on(d, kspaper::LAYER_TEXT).is_empty());
        let hs = r["handles"].as_array().unwrap();
        // Every handle the call returned exists and is owned (KS_PAPER or KS_TITLE).
        for h in hs {
            let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
            let e = d.entity(h).unwrap();
            assert!(kspaper::is_ks_entity(e) || is_title_entity(e));
        }
        // Redrawing the frame (replace_existing) removes the full title block with it.
        let r2 = s.execute("kspaper", &json!({ "size": "a4", "title_block": false })).unwrap();
        assert_eq!(r2["removed"], hs.len());
        let d = s.doc().unwrap();
        assert!(texts_on(d, LAYER_TITLE).is_empty());
        assert_eq!(d.model.iter().filter(|e| is_title_entity(e)).count(), 0);
    }

    #[test]
    fn first_angle_and_a_checker_add_the_column() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a4", "title_block": false })).unwrap();
        let r = s.execute("kstitle", &json!({ "projection": "first", "checked": "김검토", "author": "이해광", "date": "2026-12-26" })).unwrap();
        assert_eq!(r["fields"]["projection"], "제1각법");
        assert_eq!(r["fields"]["projectionKey"], "first");
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        for want in ["제1각법", "검토", "김검토"] {
            assert!(texts.iter().any(|t| t == want), "missing {want:?} in {texts:?}");
        }
        // 검토 sits between 작성자 and 일자 (left to right).
        let xs = |v: &str| {
            d.model
                .iter()
                .find_map(|e| match &e.kind {
                    EntityKind::Text(t) if t.value == v => Some(t.align_pt.unwrap_or(t.insert).x),
                    _ => None,
                })
                .unwrap()
        };
        assert!(xs("작성자") < xs("검토") && xs("검토") < xs("일자"));
    }

    #[test]
    fn a_long_title_shrinks_to_fit_its_cell_instead_of_overflowing() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a4", "title_block": false })).unwrap();
        let long = "아주 긴 이름을 가진 집진기 프레임 상부 플랜지 하우징 조립체 도면";
        let r = s.execute("kstitle", &json!({ "drawingTitle": long, "company": "경민테크(주)" })).unwrap();
        let block = r["block"].as_array().unwrap();
        let (bx0, bx1) = (block[0][0].as_f64().unwrap(), block[1][0].as_f64().unwrap());
        let mid_x = bx0 + 0.55 * (bx1 - bx0);
        let d = s.doc().unwrap();
        let t = d
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Text(t) if t.value == long => Some(t),
                _ => None,
            })
            .expect("long title text");
        assert!(t.height < TITLE_H, "title height {} should shrink below {}", t.height, TITLE_H);
        let w = text_width(long, t.height);
        assert!(w <= mid_x - bx0, "estimated width {w} must fit the title cell {}", mid_x - bx0);
        // All other texts stay inside the block too.
        for e in d.model.iter() {
            if let EntityKind::Text(t) = &e.kind
                && e.common.layer == LAYER_TITLE
            {
                let at = t.align_pt.unwrap_or(t.insert).xy();
                assert!(at.x >= bx0 - 1e-9 && at.x <= bx1 + 1e-9, "{:?} at {at:?} leaves the block", t.value);
            }
        }
    }

    #[test]
    fn revision_table_is_optional_and_sits_above_the_title_block() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a3", "title_block": false })).unwrap();
        let with_table = s.execute("kstitle", &full_fields()).unwrap();
        let block_top = with_table["block"][1][1].as_f64().unwrap();
        let d = s.doc().unwrap();
        let rev_y = |v: &str| {
            d.model
                .iter()
                .find_map(|e| match &e.kind {
                    EntityKind::Text(t) if t.value == v => Some(t.align_pt.unwrap_or(t.insert).y),
                    _ => None,
                })
                .unwrap()
        };
        // Header on top, then A, then B (nearest the block); all above the title block's top edge.
        assert!(rev_y("REV") > rev_y("초안작성"));
        assert!(rev_y("초안작성") > rev_y("볼트 홀 PCD 수정"));
        assert!(rev_y("볼트 홀 PCD 수정") > block_top + 1.0);
        // Turned off: no revision rows are drawn.
        let r = s.execute("kstitle", &json!({ "revisions": full_fields()["revisions"], "revisionTable": false })).unwrap();
        assert_eq!(r["revisionTable"], false);
        let d = s.doc().unwrap();
        assert!(!texts_on(d, LAYER_TITLE).iter().any(|t| t == "초안작성"));
        // Without revisions there is no table either.
        let r = s.execute("kstitle", &json!({ "drawingTitle": "도면" })).unwrap();
        assert_eq!(r["revisionTable"], false);
    }

    #[test]
    fn invalid_parameters_are_refused_without_touching_the_drawing() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a4", "title_block": false })).unwrap();
        let before = s.doc().unwrap().model.iter().count();
        for p in [
            json!({ "size": "a0" }),
            json!({ "size": 4 }),
            json!({ "scale": 0.0 }),
            json!({ "scale": -1.0 }),
            json!({ "orientation": "up" }),
            json!({ "origin": [1.0] }),
            json!({ "origin": [0.0, "x"] }),
            json!({ "bindingMargin": -1.0 }),
            json!({ "bindingMargin": 290.0 }),
            json!({ "company": 5.5 }),
            json!({ "projection": "second" }),
            json!({ "revisionTable": "yes" }),
            json!({ "revisions": "A" }),
            json!({ "revisions": [{ "rev": ["A"] }] }),
            json!({ "revisions": [4] }),
            json!([]),
        ] {
            assert!(s.execute("kstitle", &p).is_err(), "{p} should be refused");
        }
        assert_eq!(s.doc().unwrap().model.iter().count(), before, "a refused call changes nothing");
        let names: Vec<String> = s.doc().unwrap().layers.iter().map(|l| l.name.clone()).collect();
        assert!(s.doc().unwrap().layer(LAYER_TITLE).is_none(), "no title layer is created by a refused call: {names:?}");
    }

    #[test]
    fn command_is_registered_with_aliases_and_reports_its_parameters() {
        let spec = crate::cmd::find_command("kstitle").expect("kstitle registered");
        assert_eq!(spec.id, "kstitle");
        assert_eq!(crate::cmd::resolve_alias("kstb"), "kstitle");
        assert_eq!(crate::cmd::resolve_alias("kstitleblock"), "kstitle");
        assert!(spec.params.contains("revisions"), "params document the revision rows");
    }

    #[test]
    fn standalone_on_an_empty_drawing_uses_a4_landscape_at_the_origin() {
        let mut s = session();
        let r = s.execute("kstitle", &json!({ "drawingTitle": "단독" })).unwrap();
        assert_eq!(r["size"], "A4");
        assert_eq!(r["orientation"], "landscape");
        assert_eq!(r["scale"], 1.0);
        assert_eq!(r["origin"], json!([0.0, 0.0]));
        assert_eq!(r["innerBorder"], json!([[25.0, 10.0], [287.0, 200.0]]));
        let d = s.doc().unwrap();
        // The block is 130 mm wide and ends at the inner border's right edge.
        let block = r["block"].as_array().unwrap();
        assert_eq!(block[1][0].as_f64().unwrap(), 287.0);
        assert_eq!(block[0][0].as_f64().unwrap(), 287.0 - 130.0);
        assert!(texts_on(d, LAYER_TITLE).iter().any(|t| t == "A4 (297×210)"));
    }

    /// Writes the A3 1:2 sheet with the filled title block to `$KSTITLE_DUMP_DIR/titleblock_a3.json`
    /// for the review PNG (skipped when the variable is unset).
    #[test]
    fn dump_title_block_geometry_for_review_images_when_requested() {
        let Ok(dir) = std::env::var("KSTITLE_DUMP_DIR") else { return };
        let _ = std::fs::create_dir_all(&dir);
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a3", "scale": 2.0, "title_block": false })).unwrap();
        // A flange plate so the sheet reads like a real drawing (at 1:2 one paper mm is two units).
        s.execute("circle", &json!({ "center": [280.0, 330.0], "radius": 110.0 })).unwrap();
        s.execute("circle", &json!({ "center": [280.0, 330.0], "radius": 45.0 })).unwrap();
        s.execute("line", &json!({ "points": [[140.0, 330.0], [420.0, 330.0]] })).unwrap();
        s.execute("line", &json!({ "points": [[280.0, 190.0], [280.0, 470.0]] })).unwrap();
        for i in 0..6 {
            let a = std::f64::consts::TAU * i as f64 / 6.0;
            s.execute("circle", &json!({ "center": [280.0 + 80.0 * a.cos(), 330.0 + 80.0 * a.sin()], "radius": 9.0 })).unwrap();
        }
        s.execute("kstitle", &full_fields()).unwrap();
        let d = s.doc().unwrap();
        let mut lines = Vec::new();
        let mut circles = Vec::new();
        let mut texts = Vec::new();
        for e in d.model.iter() {
            match &e.kind {
                EntityKind::Line(l) => lines.push(json!([l.a.x, l.a.y, l.b.x, l.b.y])),
                EntityKind::Circle(c) => circles.push(json!({ "center": [c.center.x, c.center.y], "radius": c.radius })),
                EntityKind::LwPolyline(pl) => {
                    for w in pl.vertices.windows(2) {
                        lines.push(json!([w[0].p.x, w[0].p.y, w[1].p.x, w[1].p.y]));
                    }
                    if pl.closed && pl.vertices.len() > 2 {
                        let (a, b) = (pl.vertices[pl.vertices.len() - 1].p, pl.vertices[0].p);
                        lines.push(json!([a.x, a.y, b.x, b.y]));
                    }
                }
                EntityKind::Text(t) => {
                    let at = t.align_pt.unwrap_or(t.insert);
                    let halign = match t.halign {
                        HAlign::Left | HAlign::Aligned | HAlign::Fit => "left",
                        HAlign::Center | HAlign::Middle => "center",
                        HAlign::Right => "right",
                    };
                    let valign = match t.valign {
                        VAlign::Top => "top",
                        VAlign::Middle => "middle",
                        VAlign::Bottom => "bottom",
                        VAlign::Baseline => "baseline",
                    };
                    texts.push(json!({ "at": [at.x, at.y], "text": t.value, "height": t.height, "halign": halign, "valign": valign, "layer": e.common.layer }));
                }
                _ => {}
            }
        }
        let v = json!({ "lines": lines, "circles": circles, "texts": texts, "limits": [[0.0, 0.0], [840.0, 594.0]] });
        std::fs::write(std::path::Path::new(&dir).join("titleblock_a3.json"), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    }

    #[test]
    fn scale_text_overrides_the_scale_cell_and_replace_existing_false_keeps_the_old_block() {
        let mut s = session();
        s.execute("kspaper", &json!({ "size": "a4", "title_block": false })).unwrap();
        let first = s.execute("kstitle", &json!({ "scaleText": "2 : 1", "company": "가" })).unwrap();
        let r = s.execute("kstitle", &json!({ "company": "나", "replaceExisting": false })).unwrap();
        assert_eq!(r["removed"], 0);
        let d = s.doc().unwrap();
        let texts = texts_on(d, LAYER_TITLE);
        assert!(texts.iter().any(|t| t == "2 : 1"));
        assert!(texts.iter().any(|t| t == "가") && texts.iter().any(|t| t == "나"));
        assert_eq!(
            d.model.iter().filter(|e| is_title_entity(e)).count(),
            first["handles"].as_array().unwrap().len() + r["handles"].as_array().unwrap().len()
        );
    }
}
