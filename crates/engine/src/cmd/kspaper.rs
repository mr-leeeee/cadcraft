//! KS standard paper setup (`KSPAPER`, Util ▸ KS Paper...).
//!
//! One call configures a drawing for KS mechanical drafting on an A1–A4 sheet: paper limits and
//! drawing scales (`LIMMIN`/`LIMMAX`, `DIMSCALE`, `LTSCALE`, `TEXTSIZE`), a dedicated KS
//! dimension style per sheet size and scale (`KS_DIM_A4_1_1`, `KS_DIM_A3_1_2`, …) with the KS
//! A 0005 / KS B 0001 values, made current so new dimensions take that sheet's settings, the five
//! KS layer names (`01_외형선` … `05_문자`) with their colours and linetypes, the sheet trim
//! line, the KS B 0001:2025 drawing border (0.70 mm outline, 5.2 b)) with its 20 mm binding
//! margin (5.2 그림 4) and 10 mm other margins,
//! four edge centre marks and an optional title block (`도명`, `척도`, `용지`, `날짜`, `작성`).
//!
//! Everything this command inserts carries the xdata application [`XDATA_APP`], so a later call
//! with `replace_existing` removes only what an earlier call made — never the user's own geometry
//! on the KS layers. The paper trim rectangle is the one closed four-corner lightweight polyline
//! and goes on layer `paper` (Multi-Plot's default frame layer), sized exactly to the sheet, so
//! Multi-Plot's Find Frames lists the KS sheet at once with the right paper and a 1:1 sheet
//! window. The inner drawing border is four open lines, so it is not counted as a second frame.
//!
//! With `replace_existing: false` the earlier KS frames stay untouched and the new frame is added
//! beside them: to the right of the rightmost existing KS frame (bottom-aligned, with a gap of at
//! least 20 mm on paper), unless `at: [x, y]` names the new sheet's bottom-left corner. Each frame
//! is its own closed `paper` rectangle, so Multi-Plot finds every added sheet, and `LIMMIN`/
//! `LIMMAX` expand to cover them all.
//!
//! With `draw_frame: false` nothing is drawn and nothing is removed (even with `replace_existing`):
//! the call only creates the KS layers and linetypes, creates or updates the `KS_DIM_<size>_<scale>`
//! dimension style and makes it current, and sets `DIMSCALE`, `LTSCALE` and `TEXTSIZE`. Existing
//! `KS_PAPER` frames, the user's geometry and `LIMMIN`/`LIMMAX` stay exactly as they were, so a
//! drawing that already has its own border can take the KS dimension style and layers alone.

use cadcraft_color::Color;
use cadcraft_doc::{
    Common, DimStyle, EntityKind, HAlign, HVal, Handle, Line, Lineweight, LwPolyline, RawTag, Space, VAlign, entity_bounds, xdata_of,
};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2};
use serde_json::{Value, json};

use super::{CommandSpec, bad};
use crate::cmd::draw::make_text;
use crate::cmd::kstitle::{self, TitleFields};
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
/// Sheet border, centre marks and title-block lines (white, Continuous). The border outline is
/// 0.70 mm (KS B 0001:2025 5.2 b)); centre marks and title-block lines are drawn 0.25 mm thin.
pub const LAYER_BORDER: &str = "KS_BORDER";
/// Multi-Plot's default frame layer: the closed paper-trim rectangle goes here so Multi-Plot's
/// "Find Frames" (which starts on layer `paper`) lists the KS sheet straight away.
pub const LAYER_PAPER: &str = "paper";

/// Lineweight of the drawing border outline in hundredths of mm: 0.70 mm (KS B 0001:2025 5.2 b)).
pub const BORDER_LINEWEIGHT: u16 = 70;
/// Lineweight of centre marks and title-block lines in hundredths of mm: 0.25 mm.
const THIN_LINEWEIGHT: u16 = 25;
/// Width of the binding margin at the left edge (mm, KS B 0001:2025 5.2 그림 4: 20 mm; still a
/// parameter of `kspaper` so it can be changed).
pub const DEFAULT_BINDING_MARGIN: f64 = 20.0;
/// Width of the top, right and bottom drawing margins (mm, KS A 0005/0106).
pub const OTHER_MARGIN: f64 = 10.0;
/// Gap left between side-by-side KS frames when one is added to the right of existing ones
/// (mm on paper; the drawing gap is this times the frame's scale).
pub const MULTI_FRAME_GAP_MM: f64 = 20.0;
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

    /// KS A 0005 / KS B 0001 dimension values on paper (mm), before `DIMSCALE`: text height,
    /// arrow size, baseline spacing (`DIMDLI`), extension beyond the dimension line (`DIMEXE`),
    /// extension line offset from the origin (`DIMEXO`) and the gap around the text (`DIMGAP`).
    /// A2 and A1 take the larger 3.5 mm lettering; A3 and A4 take 2.5 mm.
    pub fn dim_metrics(self) -> (f64, f64, f64, f64, f64, f64) {
        if self.large_title_block() { (3.5, 3.5, 10.0, 1.75, 0.875, 0.875) } else { (2.5, 2.5, 7.0, 1.25, 0.625, 0.625) }
    }

    /// Standard lettering height on paper (mm): 2.5 for A3 and A4, 3.5 for A2 and A1.
    pub fn text_height_mm(self) -> f64 {
        self.dim_metrics().0
    }
}

/// The parsed parameters of one `KSPAPER` call.
#[derive(Clone, Debug, PartialEq)]
pub struct KsPaperParams {
    pub size: KsSize,
    pub scale: f64,
    pub portrait: bool,
    pub title_block: bool,
    pub binding_margin: f64,
    pub replace_existing: bool,
    /// Draw the sheet frame (paper trim, inner border, centre marks and title block). When false,
    /// only the KS dimension style, layers and scale variables are applied.
    pub draw_frame: bool,
    /// Bottom-left corner of the new sheet in drawing units; `None` places it at the origin when
    /// replacing or automatically to the right of existing KS frames when adding.
    pub at: Option<[f64; 2]>,
    /// When given (with `title_block: true`), the full KS title block (`kstitle`) is drawn in
    /// place of the simple one-box title block.
    pub title_fields: Option<TitleFields>,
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
            draw_frame: true,
            at: None,
            title_fields: None,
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
        out.scale = parse_scale(v)?;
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
    if let Some(v) = p.get("draw_frame").filter(|v| !v.is_null()) {
        out.draw_frame = v.as_bool().ok_or_else(|| "`draw_frame`은(는) true 또는 false여야 합니다".to_string())?;
    }
    if let Some(v) = p.get("at").filter(|v| !v.is_null()) {
        let arr = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| "`at`은(는) [x, y] 숫자 배열이어야 합니다".to_string())?;
        let xy = |i: usize| arr[i].as_f64().filter(|x| x.is_finite()).ok_or_else(|| "`at` 좌표는 유한한 숫자여야 합니다".to_string());
        out.at = Some([xy(0)?, xy(1)?]);
    }
    if let Some(v) = p.get("title_fields").filter(|v| !v.is_null()) {
        out.title_fields = Some(kstitle::parse_fields(v).map_err(|m| format!("`title_fields`: {m}"))?);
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

/// The `scale` parameter as a drawing scale: a positive number (`2`, `0.5`) or a ratio / number
/// string (`"1:2"` → 2, `"2:1"` → 0.5, `"1:1.5"` → 1.5, `"1"` → 1) — the inverse of
/// [`scale_label`]. Zero, negative, NaN, infinite and malformed values are refused.
fn parse_scale(v: &Value) -> std::result::Result<f64, String> {
    if let Some(n) = v.as_f64() {
        return if n.is_finite() && n > 0.0 {
            Ok(n)
        } else {
            Err("`scale`은(는) 0보다 큰 숫자 또는 비율 문자열(예: \"1:2\", \"2:1\", \"1:1.5\")이어야 합니다".to_string())
        };
    }
    match v.as_str() {
        Some(text) => parse_scale_text(text).ok_or_else(|| {
            format!("`scale` {text:?}을(를) 해석할 수 없습니다 — 0보다 큰 숫자 또는 비율(예: \"1:2\", \"2:1\", \"1:1.5\")여야 합니다")
        }),
        None => Err("`scale`은(는) 0보다 큰 숫자 또는 비율 문자열(예: \"1:2\", \"2:1\", \"1:1.5\")이어야 합니다".to_string()),
    }
}

/// Parse a scale text: `"1:2"` (paper : drawing) is scale 2, `"2:1"` is 0.5, `"1"` is 1. `None`
/// for anything that is not a positive finite scale.
fn parse_scale_text(text: &str) -> Option<f64> {
    let positive = |part: &str| -> Option<f64> {
        let v = part.trim().parse::<f64>().ok()?;
        (v.is_finite() && v > 0.0).then_some(v)
    };
    let t = text.trim();
    match t.split_once(':') {
        None => positive(t),
        Some((paper, drawing)) => {
            if drawing.contains(':') {
                return None;
            }
            let scale = positive(drawing)? / positive(paper)?;
            (scale.is_finite() && scale > 0.0).then_some(scale)
        }
    }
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
    /// Bottom-left corner of the sheet in drawing units.
    origin: Vec2,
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
    fn new(p: &KsPaperParams, origin: Vec2) -> std::result::Result<Self, String> {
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
        let left = origin.x + p.binding_margin * s;
        let other = OTHER_MARGIN * s;
        let inner = [left, origin.y + other, origin.x + drawing_w - other, origin.y + drawing_h - other];
        // With title_fields the full title block (kstitle) replaces the simple one-box block.
        let title = (p.title_block && p.title_fields.is_none()).then(|| build_title_block(p, inner));
        Ok(KsLayout { size: p.size, portrait: p.portrait, scale: s, origin, paper_w, paper_h, drawing_w, drawing_h, inner, title })
    }
}

/// The simple title block's paper mm sizes: width, row heights (bottom → top) and column widths.
/// 100×24 mm for A4/A3 (rows 10/7/7, columns 12/36/14/38) and 120×28 mm for A2/A1 (rows 12/8/8,
/// columns 14.4/43.2/16.8/45.6).
pub fn title_block_mm(size: KsSize) -> (f64, [f64; 3], [f64; 4]) {
    if size.large_title_block() { (120.0, [12.0, 8.0, 8.0], [14.4, 43.2, 16.8, 45.6]) } else { (100.0, [10.0, 7.0, 7.0], [12.0, 36.0, 14.0, 38.0]) }
}

/// The rectangle `[x0, y0, x1, y1]` (drawing units) of the simple one-box title block inside the
/// inner border `inner` for a sheet — what `kstitle` clears before drawing the full title block.
pub fn simple_title_block_rect(inner: [f64; 4], size: KsSize, scale: f64) -> [f64; 4] {
    let (tw_mm, rows_mm, _) = title_block_mm(size);
    let th_mm: f64 = rows_mm.iter().sum();
    [inner[2] - tw_mm * scale, inner[1], inner[2], inner[1] + th_mm * scale]
}

/// A title block anchored inside the bottom-right corner of the inner border. Base sizes:
/// 100×24 mm for A4/A3 (rows 10/7/7, columns 12/36/14/38) and 120×28 mm for A2/A1 (rows 12/8/8,
/// columns 14.4/43.2/16.8/45.6), all multiplied by the drawing scale.
fn build_title_block(p: &KsPaperParams, inner: [f64; 4]) -> TitleBlock {
    let s = p.scale;
    let (tw_mm, rows_mm, cols_mm): (f64, [f64; 3], [f64; 4]) = title_block_mm(p.size);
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

/// The paper trim as a closed four-corner rectangle from the sheet origin to the origin plus
/// (W·s, H·s): the one closed polyline `KSPAPER` draws per sheet, so CADCraft's Multi-Plot frame
/// search finds one frame per KS sheet. Its size is the exact sheet (A4 = 297×210 at 1:1), so the
/// frame's plot window is the whole sheet at 1:1 and Multi-Plot matches the paper exactly
/// (`paper_for`).
fn trim_frame(l: &KsLayout) -> EntityKind {
    let (w, h) = (l.drawing_w, l.drawing_h);
    let (ox, oy) = (l.origin.x, l.origin.y);
    let corners = [Vec2::new(ox, oy), Vec2::new(ox + w, oy), Vec2::new(ox + w, oy + h), Vec2::new(ox, oy + h)];
    let vertices = corners.iter().map(|p| PolyVertex::new(*p)).collect();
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
    // Own 0.70 mm on the four border lines so the outline keeps KS B 0001:2025 5.2 b) even when an
    // older drawing already has a KS_BORDER layer made at the former 0.50 mm.
    let border_lw = Some(Lineweight::Mm100(BORDER_LINEWEIGHT));
    for (a, b) in inner_border_lines(layout) {
        specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: border_lw });
    }
    let mid = Some(Lineweight::Mm100(THIN_LINEWEIGHT));
    for (a, b) in center_marks(layout) {
        specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: mid });
    }
    if let Some(tb) = &layout.title {
        for (a, b) in title_lines(tb) {
            specs.push(KsEntity { layer: LAYER_BORDER, kind: line_entity(a, b), lineweight: mid });
        }
        let height = layout.size.text_height_mm() * layout.scale;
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

/// The sheet descriptor stored on the trim frame's `KS_PAPER` xdata:
/// `sheet=a3;scale=2;portrait=0;margin=25`.
fn sheet_tag(size: KsSize, scale: f64, portrait: bool, margin: f64) -> String {
    format!("sheet={};scale={};portrait={};margin={}", size.key(), scale, u8::from(portrait), margin)
}

/// Read the sheet descriptor from a trim frame's `KS_PAPER` xdata (size, scale, portrait, binding
/// margin); `None` for frames made before the descriptor was written.
pub fn read_sheet_tag(e: &cadcraft_doc::Entity) -> Option<(KsSize, f64, bool, f64)> {
    let group = xdata_of(&e.common.xdata, XDATA_APP)?;
    let tag = group.iter().find(|t| t.code == 1000 && t.value.starts_with("sheet="))?;
    let (mut size, mut scale, mut portrait) = (None, None, None);
    let mut margin = DEFAULT_BINDING_MARGIN;
    for part in tag.value.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "sheet" => size = KsSize::from_key(v),
            "scale" => scale = v.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0),
            "portrait" => {
                portrait = match v {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                }
            }
            "margin" => margin = v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0)?,
            _ => {}
        }
    }
    Some((size?, scale?, portrait?, margin))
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
        (LAYER_BORDER, 7, "Continuous", BORDER_LINEWEIGHT),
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

/// Remove every entity an earlier `KSPAPER` call inserted, and any full title block (`kstitle`,
/// `KS_TITLE` xdata) drawn on the frame; returns how many were removed.
fn remove_ks_entities(d: &mut cadcraft_doc::Drawing) -> usize {
    let old: Vec<Handle> = d.model.iter().filter(|e| is_ks_entity(e) || kstitle::is_title_entity(e)).map(|e| e.handle).collect();
    let mut removed = 0;
    for h in old {
        if d.remove_entity(h).is_some() {
            removed += 1;
        }
    }
    removed
}

/// The KS dimension style name for a sheet size and drawing scale: `KS_DIM_A4_1_1` (A4, 1:1),
/// `KS_DIM_A3_1_2` (A3, 1:2), `KS_DIM_A4_1_1_5` (A4, 1:1.5), `KS_DIM_A4_2_1` (A4, 2:1).
pub fn dim_style_name(size: KsSize, scale: f64) -> String {
    format!("KS_DIM_{}_{}", size.label(), scale_label(scale).replace(['.', ':'], "_"))
}

/// The KS A 0005 / KS B 0001 dimension variables of a sheet size at a drawing scale, keyed by
/// their DIM* system variable names: paper-space mm sizes for A1/A2 (3.5) or A3/A4 (2.5) with
/// `DIMSCALE = scale`, text above the line (DIMTAD 1), aligned text (DIMTIH/DIMTOH 0), green
/// dimension and extension lines (DIMCLRD/DIMCLRE 3), yellow text (DIMCLRT 2), one decimal
/// place (DIMDEC 1) and trailing zero suppression (DIMZIN 8).
pub fn ks_dim_fields(size: KsSize, scale: f64) -> serde_json::Map<String, Value> {
    let (txt, asz, dli, exe, exo, gap) = size.dim_metrics();
    let mut fields = serde_json::Map::new();
    for (var, value) in [("DIMTXT", txt), ("DIMASZ", asz), ("DIMDLI", dli), ("DIMEXE", exe), ("DIMEXO", exo), ("DIMGAP", gap), ("DIMSCALE", scale)] {
        fields.insert(var.into(), json!(value));
    }
    for (var, value) in [("DIMTAD", 1), ("DIMTIH", 0), ("DIMTOH", 0), ("DIMCLRD", 3), ("DIMCLRE", 3), ("DIMCLRT", 2), ("DIMDEC", 1), ("DIMZIN", 8)] {
        fields.insert(var.into(), json!(value));
    }
    fields
}

/// Create or update the KS dimension style for `layout` and make it current (`DIMSTYLE`), so
/// dimensions drawn afterwards take the exact KS settings for that sheet; dimensions already
/// drawn for another frame keep their own `KS_DIM_*` style. Editing an existing style clears the
/// cached geometry of the dimensions that use it, so they are redrawn with the new values.
fn apply_ks_dim_style(d: &mut cadcraft_doc::Drawing, size: KsSize, scale: f64) -> Result<String> {
    let name = dim_style_name(size, scale);
    let mut style = DimStyle { name: name.clone(), ..DimStyle::default() };
    let rejected = style.apply_fields(&ks_dim_fields(size, scale));
    if !rejected.is_empty() {
        return Err(bad(CMD, format!("KS 치수 스타일 변수를 적용하지 못했습니다: {}", rejected.join(", "))));
    }
    let before = d.dim_style(&name).cloned();
    match d.dim_styles.by_name_mut(&name) {
        Some(existing) => *existing = style,
        None => d.dim_styles.push(style),
    }
    if before.as_ref() != d.dim_style(&name) {
        super::props::regen_dims(d, |dm| dm.style.eq_ignore_ascii_case(&name))?;
    }
    d.header.set_str("DIMSTYLE", &name);
    d.sync_dim_vars();
    Ok(name)
}

/// Bounding boxes of the KS paper trim frames (closed `paper` polylines carrying the KS xdata)
/// currently in model space.
fn ks_frame_bounds(d: &cadcraft_doc::Drawing) -> Vec<Bounds2> {
    d.model
        .iter()
        .filter(|e| is_ks_entity(e) && e.common.layer.eq_ignore_ascii_case(LAYER_PAPER) && matches!(&e.kind, EntityKind::LwPolyline(pl) if pl.closed))
        .map(|e| entity_bounds(d, e, 0))
        .filter(|b| !b.is_empty() && b.width().is_finite() && b.height().is_finite())
        .collect()
}

/// Where a frame added with `replace_existing: false` goes when `at` is not given: to the right of
/// the rightmost existing KS frame, bottom-aligned with it, leaving a gap of at least 20 mm on
/// paper (`20 * scale` drawing units) or the wider gap already between two frames on the same row.
fn auto_origin(d: &cadcraft_doc::Drawing, scale: f64) -> Vec2 {
    let mut frames = ks_frame_bounds(d);
    if frames.is_empty() {
        return Vec2::ZERO;
    }
    frames.sort_by(|a, b| a.min.x.total_cmp(&b.min.x).then(a.min.y.total_cmp(&b.min.y)));
    let same_row = |a: &Bounds2, b: &Bounds2| (a.min.y - b.min.y).abs() <= 1e-6 * (1.0 + a.height().abs().max(b.height().abs()));
    let existing_gap = frames
        .windows(2)
        .filter(|w| same_row(&w[0], &w[1]))
        .map(|w| w[1].min.x - w[0].max.x)
        .filter(|g| g.is_finite() && *g > 0.0)
        .fold(0.0_f64, f64::max);
    let gap = (MULTI_FRAME_GAP_MM * scale).max(existing_gap);
    let mut rightmost = frames[0];
    for frame in &frames[1..] {
        if frame.max.x > rightmost.max.x {
            rightmost = *frame;
        }
    }
    Vec2::new(rightmost.max.x + gap, rightmost.min.y)
}

/// The drawing limits (`LIMMIN`/`LIMMAX`) currently in the header.
fn current_limits(d: &cadcraft_doc::Drawing) -> (Vec2, Vec2) {
    let lo = d.header.point("LIMMIN").map(|p| p.xy()).unwrap_or(Vec2::ZERO);
    let hi = d.header.point("LIMMAX").map(|p| p.xy()).unwrap_or(Vec2::new(12.0, 9.0));
    (lo, hi)
}

/// `draw_frame: false`: apply the KS layers, dimension style and scale variables only. No entity
/// is added or removed (even with `replace_existing`), and `LIMMIN`/`LIMMAX` stay as they were.
fn run_without_frame(s: &mut Session, params: &KsPaperParams) -> Result<Value> {
    ensure_ks_layers(s)?;
    let d = s.doc_mut()?;
    d.header.set_f64("DIMSCALE", params.scale);
    let dim_style = apply_ks_dim_style(d, params.size, params.scale)?;
    d.header.set_f64("LTSCALE", params.scale);
    d.header.set_f64("TEXTSIZE", params.size.text_height_mm() * params.scale);
    let (lo, hi) = current_limits(d);
    let (w, h) = params.size.mm();
    let (pw, ph) = if params.portrait { (h, w) } else { (w, h) };
    let message = format!("{} {} KS 치수 스타일 및 도면층이 적용되었습니다. (도면 제외)", params.size.label(), scale_label(params.scale));
    Ok(json!({
        "size": params.size.label(),
        "sizeKey": params.size.key(),
        "orientation": if params.portrait { "portrait" } else { "landscape" },
        "scale": params.scale,
        "scaleLabel": scale_label(params.scale),
        "paperMm": [pw, ph],
        "origin": null,
        "limits": [[lo.x, lo.y], [hi.x, hi.y]],
        "innerBorder": null,
        "margins": [params.binding_margin, OTHER_MARGIN, OTHER_MARGIN, OTHER_MARGIN],
        "titleBlock": false,
        "replaceExisting": false,
        "drawFrame": false,
        "dimStyle": dim_style,
        "removed": 0,
        "handles": [],
        "layers": [LAYER_OUTLINE, LAYER_HIDDEN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT, LAYER_BORDER, LAYER_PAPER],
        "message": message,
    }))
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let params = parse_params(p).map_err(|m| bad(CMD, m))?;
    // Refused before the drawing is touched: an invalid sheet or margin leaves it as it was.
    let _ = KsLayout::new(&params, Vec2::ZERO).map_err(|m| bad(CMD, m))?;
    if !params.draw_frame {
        return run_without_frame(s, &params);
    }
    let origin = if let Some([x, y]) = params.at {
        Vec2::new(x, y)
    } else if params.replace_existing {
        Vec2::ZERO
    } else {
        auto_origin(s.doc()?, params.scale)
    };
    let layout = KsLayout::new(&params, origin).map_err(|m| bad(CMD, m))?;
    let mut specs = build_entities(s, &layout)?;
    // With title_fields the full KS title block is drawn on the new frame (owned by KS_TITLE).
    let title_start = specs.len();
    if let Some(fields) = params.title_fields.as_ref().filter(|_| params.title_block) {
        let sheet = kstitle::Sheet { size: layout.size, scale: layout.scale, portrait: layout.portrait, origin: layout.origin };
        for sp in kstitle::build_title_entities(s, &sheet, layout.inner, fields)? {
            specs.push(KsEntity { layer: sp.layer, kind: sp.kind, lineweight: sp.lineweight });
        }
    }
    let has_full_title = specs.len() > title_start;
    ensure_ks_layers(s)?;
    if has_full_title {
        kstitle::ensure_title_layer(s)?;
    }
    let d = s.doc_mut()?;
    let removed = if params.replace_existing { remove_ks_entities(d) } else { 0 };
    let mut handles = Vec::with_capacity(specs.len());
    for (i, sp) in specs.into_iter().enumerate() {
        let common = if i >= title_start { kstitle::title_common(sp.layer, sp.lineweight) } else { ks_common(sp.layer, sp.lineweight) };
        handles.push(d.add(&Space::Model, common, sp.kind)?);
    }
    // The trim frame (added first) also records the sheet it was made for, so `kstitle` can find
    // the exact size, scale, orientation and margin even where a size at one scale equals another
    // size at another (A4 1:1 = A2 1:2).
    if let Some(&frame) = handles.first() {
        let tag = sheet_tag(layout.size, layout.scale, layout.portrait, params.binding_margin);
        d.modify_entity(frame, |e| e.common.xdata.push(RawTag { code: 1000, value: tag }))?;
    }
    d.header.set_f64("DIMSCALE", layout.scale);
    let dim_style = apply_ks_dim_style(d, layout.size, layout.scale)?;
    d.header.set_f64("LTSCALE", layout.scale);
    d.header.set_f64("TEXTSIZE", layout.size.text_height_mm() * layout.scale);
    // LIMMIN/LIMMAX cover every KS frame in model space (the new one alone when replacing).
    let single = Bounds2::new(origin, Vec2::new(origin.x + layout.drawing_w, origin.y + layout.drawing_h));
    let bounds = ks_frame_bounds(d).into_iter().reduce(|a, b| a.union(&b)).unwrap_or(single);
    d.header.set("LIMMIN", HVal::Point(bounds.min.to3(0.0)));
    d.header.set("LIMMAX", HVal::Point(bounds.max.to3(0.0)));
    let [x0, y0, x1, y1] = layout.inner;
    let orient = if layout.portrait { "세로" } else { "가로" };
    let title = layout.size.label();
    let (pw, ph) = (layout.paper_w, layout.paper_h);
    let message = if params.replace_existing {
        if params.title_block {
            format!("{title} ({pw:.0}×{ph:.0}) {orient} 용지 및 KS 표제란이 적용되었습니다.")
        } else {
            format!("{title} ({pw:.0}×{ph:.0}) {orient} 용지가 적용되었습니다.")
        }
    } else if params.title_block {
        format!("{title} ({pw:.0}×{ph:.0}) {orient} 용지 및 KS 표제란을 ({:.1}, {:.1})에 추가했습니다.", origin.x, origin.y)
    } else {
        format!("{title} ({pw:.0}×{ph:.0}) {orient} 용지를 ({:.1}, {:.1})에 추가했습니다.", origin.x, origin.y)
    };
    Ok(json!({
        "size": layout.size.label(),
        "sizeKey": layout.size.key(),
        "orientation": if layout.portrait { "portrait" } else { "landscape" },
        "scale": layout.scale,
        "scaleLabel": scale_label(layout.scale),
        "paperMm": [layout.paper_w, layout.paper_h],
        "origin": [origin.x, origin.y],
        "limits": [[bounds.min.x, bounds.min.y], [bounds.max.x, bounds.max.y]],
        "innerBorder": [[x0, y0], [x1, y1]],
        "margins": [params.binding_margin, OTHER_MARGIN, OTHER_MARGIN, OTHER_MARGIN],
        "titleBlock": params.title_block,
        "replaceExisting": params.replace_existing,
        "drawFrame": true,
        "dimStyle": dim_style,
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
                "{size?: a1|a2|a3|a4 (default a4), scale?: number > 0 (drawing scale, default 1), orientation?: landscape|portrait (default landscape), title_block?: bool (default true), title_fields?: object (the kstitle fields — company, drawingTitle, drawingNo, author, checked, date, revision, material, projection, revisions, … — when given, the full KS title block (kstitle) is drawn instead of the simple one-box title block; its entities are owned by KS_TITLE and removed when the frame is redrawn), binding_margin?: mm (default 20, other sides 10), replace_existing?: bool (default true; false keeps existing KS frames and adds the new one beside them), draw_frame?: bool (default true; false applies only the KS dimension style, layers and DIMSCALE/LTSCALE/TEXTSIZE and draws or removes nothing), at?: [x, y] (new sheet's bottom-left corner; default origin when replacing, to the right of existing KS frames when adding)} → {size, sizeKey, orientation, scale, scaleLabel, paperMm, origin, limits, innerBorder, margins, titleBlock, replaceExisting, drawFrame, dimStyle, removed, handles, layers, message}: sets the KS paper limits and drawing scales, creates the KS_DIM_<size>_<scale> dimension style (KS A 0005 / KS B 0001) and makes it current, creates the KS layers and inserts the KS border, centre marks and title block on KS_BORDER / 05_문자 (or the full title block on KSP_TITLE with title_fields), and the paper trim frame on layer paper; with draw_frame: false only the layers, dimension style and scale variables are applied (origin/innerBorder are null, limits are unchanged)",
            ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::{FrameFindOptions, frame_books_with_options};
    use cadcraft_geom::Vec3;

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
        assert_eq!(r["drawFrame"], true, "drawing the frame is the default");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [297.0, 210.0]]));
        assert_eq!(r["innerBorder"], json!([[20.0, 10.0], [287.0, 200.0]]));
        let d = s.doc().unwrap();
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 1.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 1.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 2.5);
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A4_1_1");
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
        assert_eq!(r["dimStyle"], "KS_DIM_A3_1_2");
        let d = s.doc().unwrap();
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 5.0);
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
        // 297×420 portrait (297 wide, 420 high) at scale 2; margins scale by 2 (20 mm × 2 = 40).
        assert_eq!(r["innerBorder"], json!([[40.0, 20.0], [574.0, 820.0]]));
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
        assert!(labels.iter().all(|(_, _, h)| (*h - 2.5).abs() < 1e-9));
        // Every label sits inside the inner border (20,10)-(287,200) and the title block (187..287, 10..34).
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
        // Auto-placed to the right of the A4 frame: 297 + 20 mm gap = 317.
        assert_eq!(second["origin"], json!([317.0, 0.0]));
        assert_eq!(second["innerBorder"], json!([[337.0, 10.0], [727.0, 287.0]]));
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
            json!({ "scale": true }),
            json!({ "scale": "" }),
            json!({ "scale": "abc" }),
            json!({ "scale": "0" }),
            json!({ "scale": "-2" }),
            json!({ "scale": "1:0" }),
            json!({ "scale": "0:1" }),
            json!({ "scale": "-1:2" }),
            json!({ "scale": "1:-2" }),
            json!({ "scale": "1:2:3" }),
            json!({ "scale": "1:" }),
            json!({ "scale": ":2" }),
            json!({ "scale": "1:inf" }),
            json!({ "scale": "1:NaN" }),
            json!({ "scale": "1e-320:1" }),
            json!({ "orientation": "up" }),
            json!({ "title_block": "yes" }),
            json!({ "binding_margin": -1.0 }),
            json!({ "binding_margin": 290.0 }),
            json!({ "replace_existing": 1 }),
            json!({ "draw_frame": "no" }),
            json!({ "draw_frame": 0 }),
            json!({ "at": [1.0] }),
            json!({ "at": "0,0" }),
            json!({ "at": [0.0, "x"] }),
            json!({ "at": [0.0, null] }),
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
        // Left margin is 20 mm (KS B 0001:2025 5.2 그림 4) and the other three are 10 mm.
        assert_eq!(r["margins"], json!([20.0, 10.0, 10.0, 10.0]));
        assert_eq!(r["message"], "A4 (297×210) 가로 용지 및 KS 표제란이 적용되었습니다.");
    }

    #[test]
    fn default_binding_margin_is_20_mm_per_ks_b_0001_2025_and_the_override_stays_available() {
        assert_eq!(DEFAULT_BINDING_MARGIN, 20.0, "KS B 0001:2025 5.2 그림 4 left binding margin");
        let mut s = session();
        let r = run_ks(&mut s, json!({ "size": "a4" }));
        assert_eq!(r["margins"], json!([20.0, 10.0, 10.0, 10.0]));
        assert_eq!(r["innerBorder"], json!([[20.0, 10.0], [287.0, 200.0]]));
        // The left margin is still a parameter: 25 mm is accepted when explicitly asked for.
        let r = run_ks(&mut s, json!({ "size": "a4", "binding_margin": 25.0 }));
        assert_eq!(r["margins"], json!([25.0, 10.0, 10.0, 10.0]));
        assert_eq!(r["innerBorder"], json!([[25.0, 10.0], [287.0, 200.0]]));
        // The sheet tag stored on the redrawn trim frame keeps the margin in use.
        let d = s.doc().unwrap();
        let frame = d.model.iter().find(|e| e.common.layer == LAYER_PAPER && is_ks_entity(e)).expect("trim frame");
        let (_, _, _, margin) = read_sheet_tag(frame).expect("sheet tag");
        assert_eq!(margin, 25.0);
    }

    #[test]
    fn ks_border_outline_is_070_mm_while_center_marks_and_title_lines_stay_025_mm() {
        let mut s = session();
        run_ks(&mut s, json!({ "size": "a4" }));
        let d = s.doc().unwrap();
        // KS B 0001:2025 5.2 b): the drawing border outline is a 0.70 mm solid line.
        assert_eq!(d.layer(LAYER_BORDER).unwrap().lineweight, Lineweight::Mm100(BORDER_LINEWEIGHT));
        assert_eq!(BORDER_LINEWEIGHT, 70);
        // The visible outline layer keeps its 0.50 mm line (7.1~7.2).
        assert_eq!(d.layer(LAYER_OUTLINE).unwrap().lineweight, Lineweight::Mm100(50));
        let border: Vec<_> = d.model.iter().filter(|e| e.common.layer == LAYER_BORDER && matches!(&e.kind, EntityKind::Line(_))).collect();
        assert_eq!(border.len(), 4 + 4 + 7, "inner border (4) + centre marks (4) + simple title block lines (7)");
        let outline: Vec<_> = border.iter().filter(|e| e.common.lineweight == Lineweight::Mm100(70)).collect();
        assert_eq!(outline.len(), 4, "only the four inner border lines are 0.70 mm");
        assert_eq!(
            border.iter().filter(|e| e.common.lineweight == Lineweight::Mm100(25)).count(),
            11,
            "centre marks and title-block lines stay 0.25 mm"
        );
        // Those four lines are the inner border at the 20 mm binding margin: [20,10]-[287,200].
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for e in &outline {
            if let EntityKind::Line(l) = &e.kind {
                for p in [l.a, l.b] {
                    x0 = x0.min(p.x);
                    y0 = y0.min(p.y);
                    x1 = x1.max(p.x);
                    y1 = y1.max(p.y);
                }
            }
        }
        assert_eq!((x0, y0, x1, y1), (20.0, 10.0, 287.0, 200.0));
        // A redrawn frame keeps 0.70 mm even when the drawing already has an old 0.50 mm KS_BORDER layer.
        let _ = s.doc_mut().unwrap().layer_mut(LAYER_BORDER).map(|l| l.lineweight = Lineweight::Mm100(50));
        run_ks(&mut s, json!({ "size": "a4" }));
        let d = s.doc().unwrap();
        let outline = d.model.iter().filter(|e| e.common.layer == LAYER_BORDER && e.common.lineweight == Lineweight::Mm100(70)).count();
        assert_eq!(outline, 4, "the border entities carry their own 0.70 mm");
        assert_eq!(d.layer(LAYER_BORDER).unwrap().lineweight, Lineweight::Mm100(50), "an existing layer is left as the user set it");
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
    fn ratio_scale_strings_parse_as_the_inverse_of_scale_label() {
        for (text, scale, label, dim_style) in [
            ("1:1", 1.0, "1:1", "KS_DIM_A4_1_1"),
            ("1:2", 2.0, "1:2", "KS_DIM_A4_1_2"),
            ("2:1", 0.5, "2:1", "KS_DIM_A4_2_1"),
            ("1:1.5", 1.5, "1:1.5", "KS_DIM_A4_1_1_5"),
            ("2.5:1", 0.4, "2.5:1", "KS_DIM_A4_2_5_1"),
            ("1", 1.0, "1:1", "KS_DIM_A4_1_1"),
            (" 1 : 2 ", 2.0, "1:2", "KS_DIM_A4_1_2"),
        ] {
            let mut s = session();
            let r = run_ks(&mut s, json!({ "scale": text }));
            assert!((r["scale"].as_f64().unwrap() - scale).abs() < 1e-12, "{text}: scale {}", r["scale"]);
            assert_eq!(r["scaleLabel"], label, "{text}");
            assert_eq!(r["dimStyle"], dim_style, "{text}");
            let d = s.doc().unwrap();
            assert_eq!(d.header.f64("DIMSCALE", 0.0), scale, "{text} DIMSCALE");
            assert_eq!(scale_label(scale), label);
        }
        // Every label `scale_label` prints reads back as the same scale.
        for scale in [1.0, 2.0, 0.5, 1.5, 2.5, 5.0, 10.0, 100.0, 0.4, 0.25, 0.2] {
            let label = scale_label(scale);
            let back = parse_scale(&json!(label)).unwrap_or_else(|e| panic!("{scale} → {label}: {e}"));
            assert!((back - scale).abs() < 1e-12, "{scale} → {label} → {back}");
        }
        assert_eq!(parse_scale(&json!("1")), Ok(1.0));
        assert_eq!(parse_scale(&json!(2)), Ok(2.0));
    }

    #[test]
    fn scale_parameter_accepts_whole_ratios_and_tiny_or_huge_scales() {
        let mut s = session();
        let r = run_ks(&mut s, json!({ "scale": 0.5 }));
        assert_eq!(r["scaleLabel"], "2:1");
        assert_eq!(r["dimStyle"], "KS_DIM_A4_2_1");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [148.5, 105.0]]));
        let r = run_ks(&mut s, json!({ "scale": 100.0 }));
        assert_eq!(r["scaleLabel"], "1:100");
        assert_eq!(r["dimStyle"], "KS_DIM_A4_1_100");
        assert_eq!(r["limits"], json!([[0.0, 0.0], [29700.0, 21000.0]]));
        let r = run_ks(&mut s, json!({ "scale": 2.5 }));
        assert_eq!(r["scaleLabel"], "1:2.5");
        assert_eq!(r["dimStyle"], "KS_DIM_A4_1_2_5");
    }

    fn dim_of(s: &Session, handle: &str) -> cadcraft_doc::Dimension {
        let h = Handle::parse_hex(handle).unwrap();
        match &s.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Dimension(dm) => dm.clone(),
            _ => panic!("not a dimension"),
        }
    }

    #[test]
    fn ks_dim_style_is_created_with_exact_ks_values_for_a4_and_a3() {
        for (size, name) in [("a4", "KS_DIM_A4_1_1"), ("a3", "KS_DIM_A3_1_1")] {
            let mut s = session();
            let r = run_ks(&mut s, json!({ "size": size }));
            assert_eq!(r["dimStyle"], name);
            let d = s.doc().unwrap();
            assert_eq!(d.header.str("DIMSTYLE", ""), name);
            let st = d.dim_style(name).expect("KS dimension style");
            assert_eq!(st.scale, 1.0, "{size} DIMSCALE");
            assert_eq!(st.text_height, 2.5, "{size} DIMTXT");
            assert_eq!(st.arrow_size, 2.5, "{size} DIMASZ");
            assert_eq!(st.baseline_spacing, 7.0, "{size} DIMDLI");
            assert_eq!(st.ext_extend, 1.25, "{size} DIMEXE");
            assert_eq!(st.ext_offset, 0.625, "{size} DIMEXO");
            assert_eq!(st.text_gap, 0.625, "{size} DIMGAP");
            assert_eq!(st.text_above, 1, "{size} DIMTAD");
            assert!(!st.text_inside_horizontal, "{size} DIMTIH");
            assert!(!st.text_outside_horizontal, "{size} DIMTOH");
            assert_eq!(st.dim_line_color, Color::Index(3), "{size} DIMCLRD");
            assert_eq!(st.ext_line_color, Color::Index(3), "{size} DIMCLRE");
            assert_eq!(st.text_color, Color::Index(2), "{size} DIMCLRT");
            assert_eq!(st.decimals, 1, "{size} DIMDEC");
            assert_eq!(st.zero_suppression, 8, "{size} DIMZIN");
            assert_eq!(d.header.f64("TEXTSIZE", 0.0), 2.5, "{size} TEXTSIZE");
            assert!(d.dim_overrides().is_empty(), "{size}: newly current style must not leave header overrides");
        }
    }

    #[test]
    fn a1_a2_use_larger_ks_dimension_values_and_text_height() {
        for (size, name) in [("a1", "KS_DIM_A1_1_1"), ("a2", "KS_DIM_A2_1_1")] {
            let mut s = session();
            let r = run_ks(&mut s, json!({ "size": size }));
            assert_eq!(r["dimStyle"], name);
            let d = s.doc().unwrap();
            let st = d.dim_style(name).unwrap();
            assert_eq!(st.scale, 1.0, "{size} DIMSCALE");
            assert_eq!(st.text_height, 3.5, "{size} DIMTXT");
            assert_eq!(st.arrow_size, 3.5, "{size} DIMASZ");
            assert_eq!(st.baseline_spacing, 10.0, "{size} DIMDLI");
            assert_eq!(st.ext_extend, 1.75, "{size} DIMEXE");
            assert_eq!(st.ext_offset, 0.875, "{size} DIMEXO");
            assert_eq!(st.text_gap, 0.875, "{size} DIMGAP");
            assert_eq!(st.text_above, 1);
            assert_eq!(st.decimals, 1);
            assert_eq!(st.zero_suppression, 8);
            assert_eq!(d.header.f64("TEXTSIZE", 0.0), 3.5, "{size} TEXTSIZE");
            // Title-block labels use the same 3.5 mm lettering.
            let heights: Vec<f64> = d
                .model
                .iter()
                .filter_map(|e| match &e.kind {
                    EntityKind::Text(t) if e.common.layer == LAYER_TEXT => Some(t.height),
                    _ => None,
                })
                .collect();
            assert_eq!(heights.len(), 7);
            assert!(heights.iter().all(|h| (*h - 3.5).abs() < 1e-9), "{size}: {heights:?}");
        }
    }

    #[test]
    fn dim_style_name_sanitizes_scales_and_sets_dimscale() {
        for (size, scale, name, dimscale, text) in [
            ("a4", 1.5, "KS_DIM_A4_1_1_5", 1.5, 2.5),
            ("a4", 0.5, "KS_DIM_A4_2_1", 0.5, 2.5),
            ("a3", 2.0, "KS_DIM_A3_1_2", 2.0, 2.5),
            ("a4", 2.5, "KS_DIM_A4_1_2_5", 2.5, 2.5),
            ("a2", 5.0, "KS_DIM_A2_1_5", 5.0, 3.5),
        ] {
            let mut s = session();
            let r = run_ks(&mut s, json!({ "size": size, "scale": scale }));
            assert_eq!(r["dimStyle"], name);
            let d = s.doc().unwrap();
            let st = d.dim_style(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(st.scale, dimscale, "{name} DIMSCALE");
            // Sizes stay paper-space mm; DIMSCALE does the scaling.
            assert_eq!(st.text_height, text, "{name} DIMTXT");
            assert_eq!(st.arrow_size, text, "{name} DIMASZ");
            assert_eq!(d.header.f64("DIMSCALE", 0.0), dimscale);
            assert_eq!(d.header.str("DIMSTYLE", ""), name);
        }
    }

    #[test]
    fn new_dimensions_take_the_ks_style_and_other_frames_keep_theirs() {
        let mut s = session();
        run_ks(&mut s, json!({ "size": "a4", "scale": 1.0 }));
        let first = s.execute("dimlinear", &json!({ "p1": [50.0, 50.0], "p2": [150.0, 50.0], "at": [100.0, 70.0] })).unwrap();
        let first_handle = first["handle"].as_str().unwrap().to_string();
        {
            let d = s.doc().unwrap();
            let dm = dim_of(&s, &first_handle);
            assert_eq!(dm.style, "KS_DIM_A4_1_1");
            assert!(dm.overrides.is_empty(), "new dimension carries no overrides");
            assert!(d.dim_overrides().is_empty());
            // Rendered text height is DIMTXT x DIMSCALE = 2.5 x 1.
            let st = d.dim_style(&dm.style).unwrap();
            let geo = cadcraft_render::dimension_geometry(&dm, st, d.header.f64("DIMSCALE", 1.0));
            assert!((geo.text_height - 2.5).abs() < 1e-9, "got {}", geo.text_height);
        }

        // Add an A3 1:2 frame beside it: DIMSTYLE switches to that frame's KS style.
        run_ks(&mut s, json!({ "size": "a3", "scale": 2.0, "replace_existing": false }));
        {
            let d = s.doc().unwrap();
            assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
            let dm = dim_of(&s, &first_handle);
            assert_eq!(dm.style, "KS_DIM_A4_1_1", "the earlier dimension keeps its own KS style");
            assert!(dm.overrides.is_empty());
            let st = d.dim_style(&dm.style).unwrap();
            assert_eq!((st.scale, st.text_height), (1.0, 2.5));
        }

        // A dimension drawn now takes the A3 1:2 KS style (text height 2.5 x 2 = 5).
        let second = s.execute("dimlinear", &json!({ "p1": [350.0, 50.0], "p2": [450.0, 50.0], "at": [400.0, 70.0] })).unwrap();
        let dm2 = dim_of(&s, second["handle"].as_str().unwrap());
        assert_eq!(dm2.style, "KS_DIM_A3_1_2");
        let d = s.doc().unwrap();
        let st2 = d.dim_style(&dm2.style).unwrap();
        let geo = cadcraft_render::dimension_geometry(&dm2, st2, d.header.f64("DIMSCALE", 1.0));
        assert!((geo.text_height - 5.0).abs() < 1e-9, "got {}", geo.text_height);
    }

    #[test]
    fn add_mode_places_frames_side_by_side_and_multiplot_finds_both() {
        let mut s = session();
        let a4 = run_ks(&mut s, json!({ "size": "a4" }));
        let a3 = run_ks(&mut s, json!({ "size": "a3", "replace_existing": false }));
        assert_eq!(a4["origin"], json!([0.0, 0.0]));
        assert_eq!(a3["origin"], json!([317.0, 0.0]));
        assert_eq!(a3["replaceExisting"], false);
        assert_eq!(a3["limits"], json!([[0.0, 0.0], [737.0, 297.0]]));
        let d = s.doc().unwrap();
        assert_eq!(d.header.point("LIMMIN").unwrap().xy(), Vec2::new(0.0, 0.0));
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(737.0, 297.0));
        // Multi-Plot's default "Find Frames" filter (layer `paper`) lists both sheets in one row.
        let opts = FrameFindOptions { layer_filter: Some("paper".into()), ..FrameFindOptions::flexible(1.0) };
        let (books, skipped) = frame_books_with_options(d, opts);
        assert_eq!(skipped, 0);
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].len(), 2);
        assert!(books[0][0].paper.starts_with("ISO A4"), "got {}", books[0][0].paper);
        let b4 = &books[0][0].window;
        assert!(b4.min.x.abs() < 1e-9 && b4.min.y.abs() < 1e-9 && (b4.max.x - 297.0).abs() < 1e-9 && (b4.max.y - 210.0).abs() < 1e-9, "{b4:?}");
        assert!(books[0][1].paper.starts_with("ISO A3"), "got {}", books[0][1].paper);
        let b3 = &books[0][1].window;
        assert!(
            (b3.min.x - 317.0).abs() < 1e-9 && b3.min.y.abs() < 1e-9 && (b3.max.x - 737.0).abs() < 1e-9 && (b3.max.y - 297.0).abs() < 1e-9,
            "{b3:?}"
        );
        // The frames do not overlap: the gap is 20 mm (20 drawing units at 1:1).
        assert!((b3.min.x - b4.max.x - 20.0).abs() < 1e-9, "gap {}", b3.min.x - b4.max.x);
        // Without the layer filter still exactly the two frames (the border is four open lines).
        let (all, _) = frame_books_with_options(d, FrameFindOptions::flexible(1.0));
        assert_eq!(all.iter().flatten().count(), 2);
    }

    #[test]
    fn add_mode_keeps_existing_gap_and_honours_explicit_at() {
        let mut s = session();
        run_ks(&mut s, json!({ "size": "a4" }));
        // Place an A3 at an explicit position: the wider gap already between frames is kept.
        let a3 = run_ks(&mut s, json!({ "size": "a3", "replace_existing": false, "at": [1000.0, 0.0] }));
        assert_eq!(a3["origin"], json!([1000.0, 0.0]));
        assert_eq!(a3["innerBorder"], json!([[1020.0, 10.0], [1410.0, 287.0]]));
        let third = run_ks(&mut s, json!({ "size": "a4", "replace_existing": false }));
        // Existing gap 1000 - 297 = 703 > 20: the new A4 goes 703 past the A3's right edge (1420).
        assert_eq!(third["origin"], json!([2123.0, 0.0]));
        {
            let d = s.doc().unwrap();
            assert_eq!(d.header.point("LIMMIN").unwrap().xy(), Vec2::new(0.0, 0.0));
            assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(2420.0, 297.0));
            let opts = FrameFindOptions { layer_filter: Some("paper".into()), ..FrameFindOptions::flexible(1.0) };
            let (books, skipped) = frame_books_with_options(d, opts);
            assert_eq!(skipped, 0);
            assert_eq!(books.iter().flatten().count(), 3);
            // Ordered left to right and never overlapping.
            let xs: Vec<(f64, f64)> = books[0].iter().map(|f| (f.window.min.x, f.window.max.x)).collect();
            assert_eq!(xs.len(), 3);
            for (got, want) in xs.iter().zip([(0.0, 297.0), (1000.0, 1420.0), (2123.0, 2420.0)]) {
                assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9, "got {xs:?}");
            }
        }

        // With replace_existing (the default) `at` places the single replacement frame there.
        let moved = run_ks(&mut s, json!({ "size": "a4", "at": [500.0, 100.0] }));
        assert_eq!(moved["origin"], json!([500.0, 100.0]));
        assert_eq!(moved["limits"], json!([[500.0, 100.0], [797.0, 310.0]]));
        assert_eq!(moved["innerBorder"], json!([[520.0, 110.0], [787.0, 300.0]]));
        let d = s.doc().unwrap();
        let (books, _) = frame_books_with_options(d, FrameFindOptions::flexible(1.0));
        assert_eq!(books.iter().flatten().count(), 1);
        let w = &books[0][0].window;
        assert!(
            (w.min.x - 500.0).abs() < 1e-9 && (w.min.y - 100.0).abs() < 1e-9 && (w.max.x - 797.0).abs() < 1e-9 && (w.max.y - 310.0).abs() < 1e-9,
            "{w:?}"
        );
        assert!(books[0][0].paper.starts_with("ISO A4"));
        assert_eq!(d.header.point("LIMMIN").unwrap().xy(), Vec2::new(500.0, 100.0));
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(797.0, 310.0));
    }

    #[test]
    fn draw_frame_false_applies_style_layers_and_scales_without_drawing_or_removing() {
        let mut s = session();
        // User geometry and custom drawing limits must survive untouched.
        s.execute("line", &json!({ "points": [[40.0, 40.0], [90.0, 40.0]] })).unwrap();
        {
            let d = s.doc_mut().unwrap();
            d.header.set("LIMMIN", HVal::Point(Vec3::new(-5.0, -5.0, 0.0)));
            d.header.set("LIMMAX", HVal::Point(Vec3::new(310.0, 220.0, 0.0)));
        }
        let r = run_ks(&mut s, json!({ "size": "a3", "scale": 2.0, "draw_frame": false }));
        assert_eq!(r["drawFrame"], false);
        assert_eq!(r["removed"], 0);
        assert_eq!(r["handles"], json!([]));
        assert_eq!(r["dimStyle"], "KS_DIM_A3_1_2");
        assert_eq!(r["titleBlock"], false, "no title block is drawn without the frame");
        assert_eq!(r["replaceExisting"], false, "nothing is replaced without the frame");
        assert_eq!(r["message"], "A3 1:2 KS 치수 스타일 및 도면층이 적용되었습니다. (도면 제외)");
        assert_eq!(r["limits"], json!([[-5.0, -5.0], [310.0, 220.0]]), "limits are left as they were");
        assert!(r["origin"].is_null() && r["innerBorder"].is_null(), "no frame was placed");
        let d = s.doc().unwrap();
        assert_eq!(d.model.iter().count(), 1, "no frame entity is added and the user line stays");
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 5.0);
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
        let st = d.dim_style("KS_DIM_A3_1_2").expect("KS dimension style is created");
        assert_eq!((st.scale, st.text_height, st.arrow_size), (2.0, 2.5, 2.5));
        assert!(d.dim_overrides().is_empty());
        // Every KS layer and the HIDDEN/CENTER linetypes are in place as for a framed sheet.
        for name in [LAYER_OUTLINE, LAYER_HIDDEN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT, LAYER_BORDER, LAYER_PAPER] {
            assert!(d.layer(name).is_some(), "missing layer {name}");
        }
        assert!(d.linetype("HIDDEN").is_some());
        assert!(d.linetype("CENTER").is_some());
        assert_eq!(d.header.point("LIMMIN").unwrap().xy(), Vec2::new(-5.0, -5.0));
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(310.0, 220.0));
        assert!(d.model.iter().all(|e| !is_ks_entity(e)), "no KS entity is inserted");
    }

    #[test]
    fn draw_frame_false_keeps_existing_ks_frames_even_with_title_block_and_replace_existing() {
        let mut s = session();
        let first = run_ks(&mut s, json!({ "size": "a4" }));
        let drawn = first["handles"].as_array().unwrap().len();
        let r = run_ks(&mut s, json!({ "size": "a3", "scale": 2.0, "draw_frame": false, "title_block": true, "replace_existing": true }));
        assert_eq!(r["drawFrame"], false);
        assert_eq!(r["removed"], 0);
        assert_eq!(r["handles"], json!([]));
        let d = s.doc().unwrap();
        assert_eq!(d.model.iter().filter(|e| is_ks_entity(e)).count(), drawn, "the existing KS frame stays untouched");
        assert_eq!(d.model.iter().count(), drawn, "no entity is added or removed");
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 5.0);
        // Limits stay on the A4 frame drawn earlier.
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), Vec2::new(297.0, 210.0));
        let (books, skipped) = frame_books_with_options(d, FrameFindOptions::flexible(1.0));
        assert_eq!(skipped, 0);
        assert_eq!(books.iter().flatten().count(), 1);
        assert!(books[0][0].paper.starts_with("ISO A4"));
    }

    #[test]
    fn draw_frame_false_on_a_new_drawing_keeps_the_default_limits() {
        let mut s = session();
        let before = {
            let d = s.doc().unwrap();
            (d.header.point("LIMMIN").unwrap().xy(), d.header.point("LIMMAX").unwrap().xy())
        };
        let r = run_ks(&mut s, json!({ "size": "a4", "draw_frame": false }));
        assert_eq!(r["limits"], json!([[before.0.x, before.0.y], [before.1.x, before.1.y]]));
        let d = s.doc().unwrap();
        assert_eq!(d.header.point("LIMMIN").unwrap().xy(), before.0);
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), before.1);
        assert_eq!(d.model.iter().count(), 0);
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A4_1_1");
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 1.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 2.5);
    }

    #[test]
    fn add_mode_on_an_empty_drawing_starts_at_the_origin() {
        let mut s = session();
        let r = run_ks(&mut s, json!({ "size": "a4", "replace_existing": false }));
        assert_eq!(r["origin"], json!([0.0, 0.0]));
        assert_eq!(r["limits"], json!([[0.0, 0.0], [297.0, 210.0]]));
        assert_eq!(r["message"], "A4 (297×210) 가로 용지 및 KS 표제란을 (0.0, 0.0)에 추가했습니다.");
        // A4 at 1:2 beside it: the gap scales with the new frame (20 mm on paper = 40 units).
        let r = run_ks(&mut s, json!({ "size": "a4", "scale": 2.0, "replace_existing": false }));
        assert_eq!(r["origin"], json!([337.0, 0.0]));
        assert_eq!(r["limits"], json!([[0.0, 0.0], [931.0, 420.0]]));
    }
}
