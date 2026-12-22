//! Sheet metal and pipe-fitting flat patterns (SHEETMETAL, Util ▸ Sheet Metal Patterns...).
//!
//! Nine developments worked out from first principles — 3D analytic geometry and standard
//! triangulation (clean-room; no code or pictures from any other program):
//!
//! 1. `elbow` — mitred pipe elbow: end gores (one half template) and middle gores (2× the end
//!    heights), laid side by side.
//! 2. `cone` — truncated cone: circular sector with radii R1, R2 and included angle `deg`.
//! 3. `square_to_round` — square-to-round transition: two symmetric halves split along the
//!    M_R–P0 / M_L–P180 seams, triangulated with the circle division chords.
//! 4. `rect_hopper` — rectangular hopper: four trapezoid faces unfolded in a chain.
//! 5. `eccentric_cone` — off-centre cone: exact 3D triangulation development.
//! 6. `screw` — screw flight: the standard annular sector from the inner and outer helix lengths.
//! 7. `sscrew` — screw flight laid out by half-step staggered triangulation (d1, d2 as real
//!    `f64` lengths).
//! 8. `sloped_hopper` — hopper with a tilted opening: four faces triangulated and unfolded.
//! 9. `pipe_insert` — 90° branch pipe in a main pipe: the branch cut curve and the hole in the
//!    main pipe (cumulative chords of the main-pipe arc).
//!
//! Everything is in millimetres and degrees. The thickness `t ≥ 0` is applied to the diameters
//! and plan lengths through the neutral (mean) surface `D_eff = D − t` when `neutral` is on
//! (the default); all verified reference numbers use `t = 0`.
//!
//! [`ShapeInput::compute`] is a pure function: input structs → a [`Pattern2D`] of outline
//! polylines/arcs, bend and division lines, labels and the dimension summary. The `sheetmetal`
//! command inserts the pattern at `at` (1:1, on layers `SM_OUTLINE`, `SM_BEND`, `SM_TEXT`);
//! [`Session::start_sheetmetal_placement`] places a prepared pattern at a picked point.

use cadcraft_color::Color;
use cadcraft_doc::{EntityKind, HAlign, Handle, VAlign};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::{CommandSpec, bad, point_param};
use crate::cmd::draw::make_text;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// Outline layer (continuous).
pub const LAYER_OUTLINE: &str = "SM_OUTLINE";
/// Bend / division line layer (cyan, dashed when the drawing has a DASHED linetype).
pub const LAYER_BEND: &str = "SM_BEND";
/// Title and dimension label layer (yellow).
pub const LAYER_TEXT: &str = "SM_TEXT";
/// Automatic mark-out dimension and table line layer (green).
pub const LAYER_DIM: &str = "SM_DIM";

/// The division counts the dialog offers for round shapes.
pub const DIVISION_CHOICES: [u32; 3] = [12, 24, 36];

// ---------------------------------------------------------------------------------------------
// Shape kinds
// ---------------------------------------------------------------------------------------------

/// One of the nine sheet metal shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Elbow,
    Cone,
    SquareToRound,
    RectHopper,
    EccentricCone,
    Screw,
    Sscrew,
    SlopedHopper,
    PipeInsert,
}

/// Every shape, in dialog order.
pub const SHAPES: [Shape; 9] = [
    Shape::Elbow,
    Shape::Cone,
    Shape::SquareToRound,
    Shape::RectHopper,
    Shape::EccentricCone,
    Shape::Screw,
    Shape::Sscrew,
    Shape::SlopedHopper,
    Shape::PipeInsert,
];

impl Shape {
    /// The JSON `shape` key.
    pub fn key(self) -> &'static str {
        match self {
            Shape::Elbow => "elbow",
            Shape::Cone => "cone",
            Shape::SquareToRound => "square_to_round",
            Shape::RectHopper => "rect_hopper",
            Shape::EccentricCone => "eccentric_cone",
            Shape::Screw => "screw",
            Shape::Sscrew => "sscrew",
            Shape::SlopedHopper => "sloped_hopper",
            Shape::PipeInsert => "pipe_insert",
        }
    }

    /// Parse a `shape` key (a few common spellings included).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match k.as_str() {
            "elbow" | "elbows" => Shape::Elbow,
            "cone" | "frustum" | "cone_frustum" => Shape::Cone,
            "square_to_round" | "squareround" | "square2round" => Shape::SquareToRound,
            "rect_hopper" | "rectangular_hopper" | "hopper" => Shape::RectHopper,
            "eccentric_cone" | "eccentric" => Shape::EccentricCone,
            "screw" | "screw_flight" | "flight" => Shape::Screw,
            "sscrew" | "screw_division" | "screw_staggered" => Shape::Sscrew,
            "sloped_hopper" | "slope_hopper" | "inclined_hopper" => Shape::SlopedHopper,
            "pipe_insert" | "pipe_in_pipe" | "branch" | "tee" => Shape::PipeInsert,
            _ => return None,
        })
    }

    /// The Korean title shown in the dialog and on the drawing.
    pub fn title(self) -> &'static str {
        match self {
            Shape::Elbow => "엘보 (Elbow)",
            Shape::Cone => "원뿔 콘 (Cone)",
            Shape::SquareToRound => "각마루 (Square to Round)",
            Shape::RectHopper => "사각호퍼 (Rectangular Hopper)",
            Shape::EccentricCone => "편심콘 (Eccentric Cone)",
            Shape::Screw => "스크류 일반 (Screw)",
            Shape::Sscrew => "스크류 등분 (Screw Divisions)",
            Shape::SlopedHopper => "경사호퍼 (Sloped Hopper)",
            Shape::PipeInsert => "파이프삽입 (Pipe Insert)",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Input structs
// ---------------------------------------------------------------------------------------------

/// Pipe elbow: `n` pieces, diameter `d`, centre radius `x`.
#[derive(Clone, Debug, PartialEq)]
pub struct ElbowInput {
    pub n: u32,
    pub d: f64,
    pub x: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Truncated cone: small diameter `d1`, large diameter `d2`, height `h`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConeInput {
    pub d1: f64,
    pub d2: f64,
    pub h: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Square-to-round transition: base `h1 × v1`, circle centre `(h2, v2)`, diameter `d`, height `h`.
#[derive(Clone, Debug, PartialEq)]
pub struct SquareToRoundInput {
    pub h: f64,
    pub h1: f64,
    pub v1: f64,
    pub h2: f64,
    pub v2: f64,
    pub d: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Rectangular hopper: base `h1 × v1`, top `x × y` centred at `(h2, v2)`, height `h`.
#[derive(Clone, Debug, PartialEq)]
pub struct RectHopperInput {
    pub h: f64,
    pub h1: f64,
    pub v1: f64,
    pub h2: f64,
    pub v2: f64,
    pub x: f64,
    pub y: f64,
    pub t: f64,
    pub neutral: bool,
}

/// Eccentric cone: small diameter `d1`, large diameter `d2`, height `h`, offset `(x, y)`.
#[derive(Clone, Debug, PartialEq)]
pub struct EccentricConeInput {
    pub d1: f64,
    pub d2: f64,
    pub h: f64,
    pub x: f64,
    pub y: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Screw flight (standard annular sector): shaft diameter `id`, outside diameter `od`, pitch `p`,
/// length `l`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrewInput {
    pub id: f64,
    pub od: f64,
    pub p: f64,
    pub l: f64,
    pub t: f64,
    pub neutral: bool,
}

/// Screw flight laid out by staggered triangulation: `id`, `od`, `p`, `l`.
#[derive(Clone, Debug, PartialEq)]
pub struct SscrewInput {
    pub id: f64,
    pub od: f64,
    pub p: f64,
    pub l: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Sloped hopper: base `h1 × v1`, opening `x × y` centred at `(h2, v2)`, left height `hh1`, right
/// height `hh2`.
#[derive(Clone, Debug, PartialEq)]
pub struct SlopedHopperInput {
    pub h1: f64,
    pub v1: f64,
    pub h2: f64,
    pub v2: f64,
    pub hh1: f64,
    pub hh2: f64,
    pub x: f64,
    pub y: f64,
    pub t: f64,
    pub neutral: bool,
}

/// Pipe insert (90° branch): branch diameter `d` in main pipe diameter `big_d`.
#[derive(Clone, Debug, PartialEq)]
pub struct PipeInsertInput {
    pub d: f64,
    pub big_d: f64,
    pub t: f64,
    pub divisions: u32,
    pub neutral: bool,
}

/// Typed input of any shape.
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeInput {
    Elbow(ElbowInput),
    Cone(ConeInput),
    SquareToRound(SquareToRoundInput),
    RectHopper(RectHopperInput),
    EccentricCone(EccentricConeInput),
    Screw(ScrewInput),
    Sscrew(SscrewInput),
    SlopedHopper(SlopedHopperInput),
    PipeInsert(PipeInsertInput),
}

impl ShapeInput {
    /// Which shape this is.
    pub fn shape(&self) -> Shape {
        match self {
            ShapeInput::Elbow(_) => Shape::Elbow,
            ShapeInput::Cone(_) => Shape::Cone,
            ShapeInput::SquareToRound(_) => Shape::SquareToRound,
            ShapeInput::RectHopper(_) => Shape::RectHopper,
            ShapeInput::EccentricCone(_) => Shape::EccentricCone,
            ShapeInput::Screw(_) => Shape::Screw,
            ShapeInput::Sscrew(_) => Shape::Sscrew,
            ShapeInput::SlopedHopper(_) => Shape::SlopedHopper,
            ShapeInput::PipeInsert(_) => Shape::PipeInsert,
        }
    }

    /// The flat pattern (pure calculation, with input validation) including the automatic
    /// mark-out dimensions and coordinate table.
    pub fn compute(&self) -> std::result::Result<Pattern2D, String> {
        match self {
            ShapeInput::Elbow(i) => i.compute(),
            ShapeInput::Cone(i) => i.compute(),
            ShapeInput::SquareToRound(i) => i.compute(),
            ShapeInput::RectHopper(i) => i.compute(),
            ShapeInput::EccentricCone(i) => i.compute(),
            ShapeInput::Screw(i) => i.compute(),
            ShapeInput::Sscrew(i) => i.compute(),
            ShapeInput::SlopedHopper(i) => i.compute(),
            ShapeInput::PipeInsert(i) => i.compute(),
        }
    }

    /// The flat pattern with or without the automatic mark-out dimensions and coordinate table
    /// (`include_dims`, default `true`). Without them the pattern is the plain geometry and
    /// labels, and the bounds shrink to the geometry and title labels.
    pub fn compute_opts(&self, include_dims: bool) -> std::result::Result<Pattern2D, String> {
        let pat = self.compute()?;
        Ok(if include_dims { pat } else { pat.without_dims() })
    }
}

/// Finish a computed pattern: reject an empty outline and any non-finite number.
fn checked(r: std::result::Result<Pattern2D, String>) -> std::result::Result<Pattern2D, String> {
    let pat = r?;
    if pat.outline.is_empty() {
        return Err("전개도가 비어 있습니다".into());
    }
    pat.check_finite()?;
    Ok(pat)
}

macro_rules! input_compute {
    ($($ty:ident => $f:ident),* $(,)?) => {$(
        impl $ty {
            /// The flat pattern (pure calculation, with input validation).
            pub fn compute(&self) -> std::result::Result<Pattern2D, String> {
                checked($f(self))
            }
        }
    )*};
}

input_compute!(
    ElbowInput => elbow,
    ConeInput => cone,
    SquareToRoundInput => square_to_round,
    RectHopperInput => rect_hopper,
    EccentricConeInput => eccentric_cone,
    ScrewInput => screw,
    SscrewInput => sscrew,
    SlopedHopperInput => sloped_hopper,
    PipeInsertInput => pipe_insert,
);

// ---------------------------------------------------------------------------------------------
// Pattern geometry
// ---------------------------------------------------------------------------------------------

/// One outline piece: a polyline or a circular arc (radians, counter-clockwise from `start` to
/// `end`).
#[derive(Clone, Debug, PartialEq)]
pub enum OutlinePrim {
    Polyline { points: Vec<Vec2>, closed: bool },
    Arc { center: Vec2, radius: f64, start: f64, end: f64 },
}

/// A bend or division line: an open polyline (two points for a straight line).
#[derive(Clone, Debug, PartialEq)]
pub struct BendLine {
    pub points: Vec<Vec2>,
}

/// A text label on the pattern. `height` is the text height in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Label2D {
    pub at: Vec2,
    pub text: String,
    pub height: f64,
    pub rotation: f64,
}

/// One row of the dimension summary.
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryRow {
    pub symbol: String,
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
}

impl SummaryRow {
    /// The value formatted for display with its unit (e.g. `"316.2278 mm"`, `"113.84°"`).
    pub fn text(&self) -> String {
        let v = format_number(self.value);
        if self.unit.is_empty() { v } else { format!("{v} {}", self.unit) }
    }
}

/// A number with up to 4 decimals and no trailing zeros.
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let s = format!("{v:.4}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds2 {
    pub min: Vec2,
    pub max: Vec2,
}

impl Bounds2 {
    pub fn width(self) -> f64 {
        self.max.x - self.min.x
    }
    pub fn height(self) -> f64 {
        self.max.y - self.min.y
    }
    pub fn center(self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    pub fn diagonal(self) -> f64 {
        (self.max - self.min).len()
    }
}

/// Estimated text width in millimetres of left-aligned CAD text of height `height`
/// (ASCII glyphs about 0.62 of the height, CJK glyphs about 1.0).
pub fn text_width(text: &str, height: f64) -> f64 {
    text.chars().map(|c| if c.is_ascii() { 0.62 } else { 1.0 }).sum::<f64>() * height
}

/// A mark-out coordinate table placed beside the flat pattern (drawing only; the preview
/// stays uncluttered without it).
#[derive(Clone, Debug, PartialEq)]
pub struct DimTable {
    /// Top-left corner.
    pub origin: Vec2,
    /// Cell text height (mm).
    pub text_height: f64,
    /// Row height (mm).
    pub row_height: f64,
    /// Column widths (mm).
    pub col_widths: Vec<f64>,
    /// Table rows; the first row is the header.
    pub rows: Vec<Vec<String>>,
    /// Grid rule lines (drawn on `SM_DIM`).
    pub lines: Vec<BendLine>,
    /// Cell texts (drawn on `SM_TEXT`).
    pub labels: Vec<Label2D>,
    /// Bounds of the table.
    pub bounds: Bounds2,
}

/// The complete 2D flat pattern of one shape.
#[derive(Clone, Debug)]
pub struct Pattern2D {
    /// Korean title, e.g. `"원뿔 콘 (Cone)"`.
    pub title: String,
    /// Outer boundary: polylines and arcs.
    pub outline: Vec<OutlinePrim>,
    /// Bend, division and triangulation lines.
    pub bend_lines: Vec<BendLine>,
    /// Title and piece labels.
    pub labels: Vec<Label2D>,
    /// Automatic mark-out dimension lines: extension lines, dimension lines, ticks and angle
    /// arcs (drawn on `SM_DIM`; shown in the preview too).
    pub dim_lines: Vec<BendLine>,
    /// Automatic dimension labels: overall length/height, pitch and station numbers
    /// (drawn on `SM_TEXT`; shown in the preview).
    pub dim_labels: Vec<Label2D>,
    /// Dense per-station ordinate height labels (drawn on `SM_TEXT`; drawing only — left out
    /// of the preview so it stays readable).
    pub ordinate_labels: Vec<Label2D>,
    /// Mark-out coordinate tables placed beside the pattern (drawn on `SM_DIM` / `SM_TEXT`;
    /// drawing only).
    pub tables: Vec<DimTable>,
    /// Dimension summary rows (the dialog's results table).
    pub summary_rows: Vec<SummaryRow>,
    /// Remarks such as empirical thickness notes.
    pub notes: Vec<String>,
    /// Bounding box of everything: geometry, labels, dimensions and tables.
    pub bounds: Bounds2,
    /// Bounding box the preview fits: geometry, labels and dimensions without the dense
    /// ordinate labels and tables.
    pub preview_bounds: Bounds2,
}

impl Pattern2D {
    /// Whether every coordinate and radius is finite.
    pub fn check_finite(&self) -> std::result::Result<(), String> {
        let ok = |p: Vec2| p.is_finite();
        let outline_ok = self.outline.iter().all(|o| match o {
            OutlinePrim::Polyline { points, .. } => points.iter().all(|p| ok(*p)),
            OutlinePrim::Arc { center, radius, start, end } => ok(*center) && radius.is_finite() && start.is_finite() && end.is_finite(),
        });
        let bends_ok = self.bend_lines.iter().all(|b| b.points.iter().all(|p| ok(*p)));
        let lines_ok = self.dim_lines.iter().all(|b| b.points.iter().all(|p| ok(*p)));
        let labels_ok = self
            .labels
            .iter()
            .chain(self.dim_labels.iter())
            .chain(self.ordinate_labels.iter())
            .all(|l| ok(l.at) && l.height.is_finite() && l.rotation.is_finite());
        let tables_ok = self.tables.iter().all(|t| {
            ok(t.origin)
                && ok(t.bounds.min)
                && ok(t.bounds.max)
                && t.lines.iter().all(|b| b.points.iter().all(|p| ok(*p)))
                && t.labels.iter().all(|l| ok(l.at) && l.height.is_finite())
        });
        if outline_ok
            && bends_ok
            && lines_ok
            && labels_ok
            && tables_ok
            && ok(self.bounds.min)
            && ok(self.bounds.max)
            && ok(self.preview_bounds.min)
            && ok(self.preview_bounds.max)
        {
            Ok(())
        } else {
            Err("계산 결과에 유효하지 않은 수치가 있습니다 (입력값을 확인하세요)".into())
        }
    }

    /// The value of the summary row named `symbol`.
    pub fn row(&self, symbol: &str) -> Option<f64> {
        self.summary_rows.iter().find(|r| r.symbol == symbol).map(|r| r.value)
    }

    /// The same pattern without the automatic mark-out dimensions and coordinate table;
    /// the bounds shrink to the geometry and title labels.
    pub fn without_dims(mut self) -> Self {
        self.dim_lines.clear();
        self.dim_labels.clear();
        self.ordinate_labels.clear();
        self.tables.clear();
        let mut acc = Bounds::new();
        add_outline_bounds(&mut acc, &self.outline);
        for b in &self.bend_lines {
            for p in &b.points {
                acc.add(*p);
            }
        }
        let geo = acc.bounds();
        let mut base = Bounds::new();
        if let Some(g) = geo {
            add_bounds(&mut base, g);
        }
        for l in &self.labels {
            add_label_bounds(&mut base, l);
        }
        let bounds = base.bounds().or(geo).unwrap_or(self.bounds);
        self.bounds = bounds;
        self.preview_bounds = bounds;
        self
    }
}

/// Builder for a pattern: outline, bend lines, labels, dimensions, tables, rows and notes;
/// [`Builder::finish`] computes the bounds and the label text height.
struct Builder {
    title: String,
    outline: Vec<OutlinePrim>,
    bend_lines: Vec<BendLine>,
    labels: Vec<Label2D>,
    rows: Vec<SummaryRow>,
    notes: Vec<String>,
    dim_lines: Vec<BendLine>,
    dim_labels: Vec<Label2D>,
    ordinate_labels: Vec<Label2D>,
    table_specs: Vec<Vec<Vec<String>>>,
}

impl Builder {
    fn new(title: &str) -> Self {
        Builder {
            title: title.into(),
            outline: Vec::new(),
            bend_lines: Vec::new(),
            labels: Vec::new(),
            rows: Vec::new(),
            notes: Vec::new(),
            dim_lines: Vec::new(),
            dim_labels: Vec::new(),
            ordinate_labels: Vec::new(),
            table_specs: Vec::new(),
        }
    }

    fn polyline(&mut self, points: Vec<Vec2>, closed: bool) {
        self.outline.push(OutlinePrim::Polyline { points, closed });
    }

    fn arc(&mut self, center: Vec2, radius: f64, start: f64, end: f64) {
        self.outline.push(OutlinePrim::Arc { center, radius, start, end });
    }

    fn bend_seg(&mut self, a: Vec2, b: Vec2) {
        self.bend_lines.push(BendLine { points: vec![a, b] });
    }

    fn label(&mut self, at: Vec2, text: impl Into<String>) {
        self.labels.push(Label2D { at, text: text.into(), height: 0.0, rotation: 0.0 });
    }

    fn row(&mut self, symbol: &str, label: &str, value: f64, unit: &'static str) {
        self.rows.push(SummaryRow { symbol: symbol.into(), label: label.into(), value, unit });
    }

    fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// A dimension / mark-out line segment (drawn on `SM_DIM`).
    fn dim_seg(&mut self, a: Vec2, b: Vec2) {
        self.dim_lines.push(BendLine { points: vec![a, b] });
    }

    /// A dimension / mark-out polyline (an angle arc, a table rule).
    fn dim_poly(&mut self, points: Vec<Vec2>) {
        if points.len() >= 2 {
            self.dim_lines.push(BendLine { points });
        }
    }

    /// A dimension label shown in the preview as well (text height 0 → the pattern text height).
    fn dim_label(&mut self, at: Vec2, text: impl Into<String>, height: f64) {
        self.dim_labels.push(Label2D { at, text: text.into(), height, rotation: 0.0 });
    }

    /// A per-station ordinate height label (drawing only).
    fn ordinate_label(&mut self, at: Vec2, text: impl Into<String>, height: f64, rotation: f64) {
        self.ordinate_labels.push(Label2D { at, text: text.into(), height, rotation });
    }

    /// Queue a mark-out coordinate table (the first row is the header).
    fn table(&mut self, rows: Vec<Vec<String>>) {
        self.table_specs.push(rows);
    }

    /// The text height the finished pattern will use, from the geometry outline and bend
    /// lines. Lets a shape space its dimension lines and labels before [`Builder::finish`].
    fn text_height(&self) -> f64 {
        let mut bb = Bounds::new();
        add_outline_bounds(&mut bb, &self.outline);
        for b in &self.bend_lines {
            for p in &b.points {
                bb.add(*p);
            }
        }
        let diag = bb.bounds().map_or(100.0, |b| b.diagonal());
        (diag * 0.022).clamp(1.0, 10.0)
    }

    /// Compute the geometry bounds, set the label height from the drawing size, build the
    /// mark-out tables and the preview/full bounds.
    fn finish(mut self) -> std::result::Result<Pattern2D, String> {
        let mut bb = Bounds::new();
        add_outline_bounds(&mut bb, &self.outline);
        for b in &self.bend_lines {
            for p in &b.points {
                bb.add(*p);
            }
        }
        let geo_bounds = bb.bounds().ok_or_else(|| "전개도가 비어 있습니다".to_string())?;
        let text_h = (geo_bounds.diagonal() * 0.022).clamp(1.0, 10.0);
        for l in self.labels.iter_mut().chain(self.dim_labels.iter_mut()).chain(self.ordinate_labels.iter_mut()) {
            if l.height <= 0.0 {
                l.height = text_h;
            }
        }
        // Base bounds: geometry and title labels.
        let mut base = Bounds::new();
        add_bounds(&mut base, geo_bounds);
        for l in &self.labels {
            add_label_bounds(&mut base, l);
        }
        let base_bounds = base.bounds().unwrap_or(geo_bounds);
        // Preview bounds add the dimension lines and labels (no dense ordinates or tables).
        let mut preview = Bounds::new();
        add_bounds(&mut preview, base_bounds);
        for b in &self.dim_lines {
            for p in &b.points {
                preview.add(*p);
            }
        }
        for l in &self.dim_labels {
            add_label_bounds(&mut preview, l);
        }
        let preview_bounds = preview.bounds().unwrap_or(base_bounds);
        // Full bounds add the ordinate labels and the tables placed to the right.
        let mut full = Bounds::new();
        add_bounds(&mut full, preview_bounds);
        for l in &self.ordinate_labels {
            add_label_bounds(&mut full, l);
        }
        let before_tables = full.bounds().unwrap_or(preview_bounds);
        let mut tables = Vec::with_capacity(self.table_specs.len());
        let mut x_cursor = before_tables.max.x + text_h * 1.6;
        for rows in self.table_specs {
            let table = build_table(&rows, x_cursor, geo_bounds.max.y, text_h);
            x_cursor = table.bounds.max.x + text_h * 1.2;
            add_bounds(&mut full, table.bounds);
            tables.push(table);
        }
        let bounds = full.bounds().unwrap_or(base_bounds);
        Ok(Pattern2D {
            title: self.title,
            outline: self.outline,
            bend_lines: self.bend_lines,
            labels: self.labels,
            dim_lines: self.dim_lines,
            dim_labels: self.dim_labels,
            ordinate_labels: self.ordinate_labels,
            tables,
            summary_rows: self.rows,
            notes: self.notes,
            bounds,
            preview_bounds,
        })
    }
}

fn add_outline_bounds(acc: &mut Bounds, outline: &[OutlinePrim]) {
    for o in outline {
        match o {
            OutlinePrim::Polyline { points, .. } => {
                for p in points {
                    acc.add(*p);
                }
            }
            OutlinePrim::Arc { center, radius, start, end } => acc.add_arc(*center, *radius, *start, *end),
        }
    }
}

fn add_bounds(acc: &mut Bounds, b: Bounds2) {
    acc.add(b.min);
    acc.add(b.max);
}

/// Extend `acc` to the rotated extent of a label (baseline direction and glyph height).
fn add_label_bounds(acc: &mut Bounds, l: &Label2D) {
    let w = text_width(&l.text, l.height);
    let dir = Vec2::new(l.rotation.cos(), l.rotation.sin()) * w;
    let up = Vec2::new(-l.rotation.sin(), l.rotation.cos()) * l.height;
    acc.add(l.at);
    acc.add(l.at + dir);
    acc.add(l.at + up);
    acc.add(l.at + dir + up);
}

/// Build one mark-out table with its top-left corner at `(x0, top_y)`.
fn build_table(rows: &[Vec<String>], x0: f64, top_y: f64, text_h: f64) -> DimTable {
    let cell_h = text_h * 0.82;
    let row_h = text_h * 1.45;
    let pad_x = text_h * 0.45;
    let ncols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut col_widths = vec![0.0_f64; ncols];
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            if c < ncols {
                col_widths[c] = col_widths[c].max(text_width(cell, cell_h));
            }
        }
    }
    for w in &mut col_widths {
        *w = (*w + 2.0 * pad_x).max(text_h * 2.2);
    }
    let table_w: f64 = col_widths.iter().sum();
    let table_h = row_h * rows.len() as f64;
    let mut lines = Vec::new();
    for r in 0..=rows.len() {
        let y = top_y - r as f64 * row_h;
        lines.push(BendLine { points: vec![Vec2::new(x0, y), Vec2::new(x0 + table_w, y)] });
    }
    let mut x = x0;
    lines.push(BendLine { points: vec![Vec2::new(x, top_y), Vec2::new(x, top_y - table_h)] });
    for w in &col_widths {
        x += *w;
        lines.push(BendLine { points: vec![Vec2::new(x, top_y), Vec2::new(x, top_y - table_h)] });
    }
    let mut labels = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut cx = x0;
        let baseline = top_y - (r + 1) as f64 * row_h + (row_h - cell_h) * 0.5;
        for (c, cell) in row.iter().enumerate() {
            if !cell.is_empty() {
                labels.push(Label2D { at: Vec2::new(cx + pad_x, baseline), text: cell.clone(), height: cell_h, rotation: 0.0 });
            }
            if c < col_widths.len() {
                cx += col_widths[c];
            }
        }
    }
    let bounds = Bounds2 { min: Vec2::new(x0, top_y - table_h), max: Vec2::new(x0 + table_w, top_y) };
    DimTable { origin: Vec2::new(x0, top_y), text_height: cell_h, row_height: row_h, col_widths, rows: rows.to_vec(), lines, labels, bounds }
}

/// Mutable bounding box accumulator.
struct Bounds {
    min: Vec2,
    max: Vec2,
    any: bool,
}

impl Bounds {
    fn new() -> Self {
        Bounds { min: Vec2::new(f64::INFINITY, f64::INFINITY), max: Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY), any: false }
    }
    fn add(&mut self, p: Vec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
        self.any = true;
    }
    fn add_arc(&mut self, center: Vec2, radius: f64, start: f64, end: f64) {
        self.add(Vec2::polar(center, radius, start));
        self.add(Vec2::polar(center, radius, end));
        let sweep = (end - start).max(0.0);
        for k in 0..4 {
            let a = k as f64 * std::f64::consts::FRAC_PI_2;
            if (a - start).rem_euclid(std::f64::consts::TAU) <= sweep {
                self.add(Vec2::polar(center, radius, a));
            }
        }
    }
    fn bounds(&self) -> Option<Bounds2> {
        self.any.then_some(Bounds2 { min: self.min, max: self.max })
    }
}

// ---------------------------------------------------------------------------------------------
// Mark-out dimension helpers
// ---------------------------------------------------------------------------------------------

/// Architectural tick (45° slash) at `p` with half-length `t`.
fn dim_tick(b: &mut Builder, p: Vec2, t: f64) {
    b.dim_seg(p + Vec2::new(-t, -t), p + Vec2::new(t, t));
}

/// Horizontal dimension line from `x0` to `x1` at height `y`; extension lines start at
/// `y_ref` (the geometry) and run past the dimension line by a small overshoot; ticks at both
/// ends and the label centred above the line (below it when the line sits under the geometry).
fn dim_h(b: &mut Builder, x0: f64, x1: f64, y: f64, y_ref: f64, th: f64, label: &str) {
    let (lo, hi) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let over = th * 0.4;
    let out = if y < y_ref { -1.0 } else { 1.0 };
    b.dim_seg(Vec2::new(lo, y_ref), Vec2::new(lo, y + out * over));
    b.dim_seg(Vec2::new(hi, y_ref), Vec2::new(hi, y + out * over));
    b.dim_seg(Vec2::new(lo, y), Vec2::new(hi, y));
    dim_tick(b, Vec2::new(lo, y), th * 0.45);
    dim_tick(b, Vec2::new(hi, y), th * 0.45);
    let lh = th * 0.85;
    let w = text_width(label, lh);
    let ly = if out < 0.0 { y - lh - th * 0.3 } else { y + th * 0.3 };
    b.dim_label(Vec2::new((lo + hi) * 0.5 - w * 0.5, ly), label, lh);
}

/// Vertical dimension line from `y0` to `y1` at `x`; the lower and upper extension lines start
/// at `x_refs.0` and `x_refs.1`; ticks at both ends; the label sits on the side away from the
/// geometry, centred on the line.
fn dim_v(b: &mut Builder, y0: f64, y1: f64, x: f64, x_refs: (f64, f64), th: f64, label: &str) {
    let (lo, hi, r0, r1) = if y0 <= y1 { (y0, y1, x_refs.0, x_refs.1) } else { (y1, y0, x_refs.1, x_refs.0) };
    let over = th * 0.4;
    let out = if x >= (r0 + r1) * 0.5 { 1.0 } else { -1.0 };
    b.dim_seg(Vec2::new(r0, lo), Vec2::new(x + out * over, lo));
    b.dim_seg(Vec2::new(r1, hi), Vec2::new(x + out * over, hi));
    b.dim_seg(Vec2::new(x, lo), Vec2::new(x, hi));
    dim_tick(b, Vec2::new(x, lo), th * 0.45);
    dim_tick(b, Vec2::new(x, hi), th * 0.45);
    let lh = th * 0.85;
    let w = text_width(label, lh);
    let lx = if out > 0.0 { x + th * 0.4 } else { x - th * 0.4 - w };
    b.dim_label(Vec2::new(lx, (lo + hi) * 0.5 - lh * 0.5), label, lh);
}

/// Division station numbers `0..=n` at `x0 + i·step` with a short tick from the baseline at
/// `y_ref`; `above` puts the numbers above the baseline (for a baseline at the top edge).
fn station_numbers_x(b: &mut Builder, x0: f64, step: f64, n: usize, y_ref: f64, th: f64, above: bool) {
    let lh = th * 0.68;
    let s = if above { 1.0 } else { -1.0 };
    for i in 0..=n {
        let x = x0 + i as f64 * step;
        b.dim_seg(Vec2::new(x, y_ref), Vec2::new(x, y_ref + s * th * 0.28));
        let txt = i.to_string();
        let w = text_width(&txt, lh);
        let tx = if i == 0 {
            x + th * 0.15
        } else if i == n {
            x - w - th * 0.15
        } else {
            x - w * 0.5
        };
        let ty = if above { y_ref + th * 0.34 } else { y_ref - th * 0.34 - lh };
        b.dim_label(Vec2::new(tx, ty), txt, lh);
    }
}

/// Per-station ordinate height labels (rotated 90°, drawing only) above `heights[i]` at each
/// station line `x0 + i·step`.
fn ordinate_labels_x(b: &mut Builder, x0: f64, step: f64, heights: &[f64], base_y: f64, th: f64) {
    let lh = th * 0.62;
    for (i, h) in heights.iter().enumerate() {
        let x = x0 + i as f64 * step;
        b.ordinate_label(Vec2::new(x + th * 0.22, base_y + *h + th * 0.3), format_number(*h), lh, std::f64::consts::FRAC_PI_2);
    }
}

/// Bounding box of an open or closed point list.
fn polyline_bounds(points: &[Vec2]) -> Option<Bounds2> {
    let mut bb = Bounds::new();
    for p in points {
        bb.add(*p);
    }
    bb.bounds()
}

/// Overall width and height dimensions around a point set: the width below the lowest point
/// and the height on its right side.
fn overall_dims(b: &mut Builder, bb: Bounds2, th: f64) {
    dim_h(b, bb.min.x, bb.max.x, bb.min.y - th * 2.8, bb.min.y, th, &format!("폭={}", format_number(bb.width())));
    dim_v(b, bb.min.y, bb.max.y, bb.max.x + th * 2.2, (bb.max.x, bb.max.x), th, &format!("높이={}", format_number(bb.height())));
}

/// Station numbers near a point set's outer chain, pushed slightly away from the set centroid.
fn station_numbers_radial(b: &mut Builder, points: &[(usize, Vec2)], centroid: Vec2, th: f64) {
    let lh = th * 0.66;
    for (i, p) in points {
        let d = *p - centroid;
        let n = d.len();
        let dir = if n > 1e-9 { d * (th * 0.65 / n) } else { Vec2::new(0.0, th * 0.65) };
        let at = *p + dir;
        let txt = i.to_string();
        let w = text_width(&txt, lh);
        b.dim_label(Vec2::new(at.x - w * 0.5, at.y - lh * 0.5), txt, lh);
    }
}

/// Face lengths table and edge labels for the four-face quad chains (rectangular and sloped
/// hopper).
fn quad_chain_dims(b: &mut Builder, qs: &[[Vec2; 4]]) -> Option<Bounds2> {
    let th = b.text_height();
    let mut acc = Bounds::new();
    for q in qs {
        for p in q {
            acc.add(*p);
        }
    }
    let bb = acc.bounds()?;
    overall_dims(b, bb, th);
    let lh = th * 0.72;
    let mut rows = vec![vec!["면".into(), "밑변".into(), "윗변".into(), "왼다리".into(), "오른다리".into(), "대각".into()]];
    for (i, q) in qs.iter().enumerate() {
        let bottom = (q[1] - q[0]).len();
        let top = (q[2] - q[3]).len();
        let left = (q[3] - q[0]).len();
        let right = (q[2] - q[1]).len();
        let diag = (q[2] - q[0]).len();
        rows.push(vec![
            format!("{}", i + 1),
            format_number(bottom),
            format_number(top),
            format_number(left),
            format_number(right),
            format_number(diag),
        ]);
        // Face number at the quad centre.
        let c = (q[0] + q[1] + q[2] + q[3]) * 0.25;
        let face = format!("면{}", i + 1);
        let fw = text_width(&face, lh);
        b.dim_label(Vec2::new(c.x - fw * 0.5, c.y - lh * 0.5), face, lh);
        // Bottom and top edge lengths beside their midpoints.
        let mb = (q[0] + q[1]) * 0.5;
        let tb = format_number(bottom);
        let bw = text_width(&tb, lh);
        b.dim_label(Vec2::new(mb.x - bw * 0.5, mb.y - th * 0.45 - lh), tb, lh);
        let mt = (q[2] + q[3]) * 0.5;
        let tt = format_number(top);
        let tw = text_width(&tt, lh);
        b.dim_label(Vec2::new(mt.x - tw * 0.5, mt.y + th * 0.35), tt, lh);
    }
    b.table(rows);
    Some(bb)
}

// ---------------------------------------------------------------------------------------------
// Small math helpers
// ---------------------------------------------------------------------------------------------

fn dist3(a: Vec3, b: Vec3) -> f64 {
    (a - b).len()
}

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Two solutions of |a − c| = `lac`, |b − c| = `lbc`; `None` when the triangle cannot close.
fn sss(a: Vec2, b: Vec2, lac: f64, lbc: f64) -> Option<(Vec2, Vec2)> {
    let ab = b - a;
    let d = ab.len();
    if !(d.is_finite() && d > 1e-12 && lac.is_finite() && lbc.is_finite() && lac >= 0.0 && lbc >= 0.0) {
        return None;
    }
    let u = ab * (1.0 / d);
    let x = (d * d + lac * lac - lbc * lbc) / (2.0 * d);
    let h2 = lac * lac - x * x;
    let h = if h2 > 0.0 { h2.sqrt() } else { 0.0 };
    let base = a + u * x;
    let perp = Vec2::new(-u.y * h, u.x * h);
    Some((base + perp, base - perp))
}

/// A 3D vertex set paired with its 2D development positions.
struct Mesh {
    p3: Vec<Vec3>,
    p2: Vec<Option<Vec2>>,
}

impl Mesh {
    fn new() -> Self {
        Mesh { p3: Vec::new(), p2: Vec::new() }
    }

    /// Add a vertex and return its index.
    fn v(&mut self, p: Vec3) -> usize {
        self.p3.push(p);
        self.p2.push(None);
        self.p3.len() - 1
    }

    fn set(&mut self, i: usize, p: Vec2) {
        self.p2[i] = Some(p);
    }

    fn pos(&self, i: usize) -> Vec2 {
        self.p2[i].unwrap_or(Vec2::ZERO)
    }

    /// Place vertex `c` from the placed `a`, `b` on the side given by `side` (+1 left of a→b).
    fn place_side(&mut self, a: usize, b: usize, c: usize, side: f64) -> std::result::Result<(), String> {
        let (pa, pb) = (self.pos(a), self.pos(b));
        let (s1, s2) = sss(pa, pb, dist3(self.p3[a], self.p3[c]), dist3(self.p3[b], self.p3[c]))
            .ok_or_else(|| "전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let s = (pb - pa).cross(s1 - pa);
        self.p2[c] = Some(if s * side >= 0.0 { s1 } else { s2 });
        Ok(())
    }

    /// Place vertex `c` from the placed `a`, `b`, on the side opposite to the placed reference
    /// vertex `reference` across the line a→b — the usual way a new triangle unfolds outward.
    fn place(&mut self, a: usize, b: usize, c: usize, reference: usize) -> std::result::Result<(), String> {
        let (pa, pb) = (self.pos(a), self.pos(b));
        let r = self.p2[reference].ok_or_else(|| "전개 기준점이 없습니다".to_string())?;
        let (s1, s2) = sss(pa, pb, dist3(self.p3[a], self.p3[c]), dist3(self.p3[b], self.p3[c]))
            .ok_or_else(|| "전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let sref = (pb - pa).cross(r - pa);
        let s1s = (pb - pa).cross(s1 - pa);
        self.p2[c] = Some(if s1s * sref < 0.0 { s1 } else { s2 });
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------------------------

fn need_positive(name: &str, v: f64) -> std::result::Result<(), String> {
    if v.is_finite() && v > 0.0 { Ok(()) } else { Err(format!("{name}은(는) 0보다 큰 수여야 합니다")) }
}

fn need_non_negative(name: &str, v: f64) -> std::result::Result<(), String> {
    if v.is_finite() && v >= 0.0 { Ok(()) } else { Err(format!("{name}은(는) 0 이상이어야 합니다")) }
}

fn need_finite(name: &str, v: f64) -> std::result::Result<(), String> {
    if v.is_finite() { Ok(()) } else { Err(format!("{name}이(가) 숫자가 아닙니다")) }
}

fn need_divisions(d: u32) -> std::result::Result<(), String> {
    if DIVISION_CHOICES.contains(&d) { Ok(()) } else { Err(format!("등분 수는 12, 24, 36 중 하나여야 합니다 (입력: {d})")) }
}

/// Check `t ≥ 0` and that the neutral diameter stays positive.
fn need_thickness(name: &str, d: f64, t: f64) -> std::result::Result<f64, String> {
    need_non_negative("판두께 t", t)?;
    if t >= 0.0 && d - t <= 0.0 { Err(format!("판두께 t가 {name}보다 커서 유효 지름이 0 이하가 됩니다")) } else { Ok(d - t) }
}

fn check_all_finite(b: &Builder) -> std::result::Result<(), String> {
    for row in &b.rows {
        if !row.value.is_finite() {
            return Err("계산 결과가 유효하지 않습니다 (입력값을 확인하세요)".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// 1. Elbow
// ---------------------------------------------------------------------------------------------

fn elbow(inp: &ElbowInput) -> std::result::Result<Pattern2D, String> {
    if inp.n < 2 {
        return Err("엘보 편수 n은 2 이상이어야 합니다".into());
    }
    if inp.n > 1000 {
        return Err("엘보 편수 n이 너무 큽니다 (최대 1000)".into());
    }
    need_positive("직경 D", inp.d)?;
    need_positive("중심 반경 X", inp.x)?;
    need_divisions(inp.divisions)?;
    let de = if inp.neutral {
        need_thickness("직경 D", inp.d, inp.t)?
    } else {
        need_non_negative("판두께 t", inp.t)?;
        inp.d
    };
    let r = de / 2.0;
    if inp.x <= r {
        return Err(format!("중심 반경 X({})는 유효 반지름 D_eff/2({})보다 커야 합니다", inp.x, r));
    }
    let div = inp.divisions as usize;
    let deg = 90.0 / (2.0 * inp.n as f64 - 2.0);
    let tan = deg.to_radians().tan();
    let l = std::f64::consts::PI * de;
    let step = l / div as f64;

    // Template heights at the 7 classic angles (θ = 180° inner side … 0° outer side).
    let angle = |i: usize| 180.0 - i as f64 * (360.0 / div as f64);
    let h_at = |theta_deg: f64| tan * (inp.x + r * theta_deg.to_radians().cos());
    let heights: Vec<f64> = (0..=div).map(|i| h_at(angle(i))).collect();
    let h_min = heights.iter().copied().fold(f64::INFINITY, f64::min);
    let h_max = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    let mut b = Builder::new(Shape::Elbow.title());

    // --- End gore (half template): bottom edge straight, top edge the height curve.
    // The top is walked from the right end back to the left so the closed outline never crosses
    // itself (appending it left-to-right made a bow-tie X across the end gore).
    let top: Vec<Vec2> = (0..=div).map(|i| Vec2::new(i as f64 * step, heights[i])).collect();
    let mut end_pts = vec![Vec2::new(0.0, 0.0), Vec2::new(l, 0.0)];
    end_pts.extend(top.iter().rev().copied());
    b.polyline(end_pts, true);
    for (i, h) in heights.iter().enumerate().take(div).skip(1) {
        b.bend_seg(Vec2::new(i as f64 * step, 0.0), Vec2::new(i as f64 * step, *h));
    }

    // --- Middle gore (2× the end heights): a wavy band bounded by two opposite-phase curves.
    let k = tan * r;
    let mid_min = 2.0 * h_min;
    let mid_max = 2.0 * h_max;
    let has_mid = inp.n > 2;
    let mut mid_x0 = 0.0;
    let mut lower: Vec<Vec2> = Vec::new();
    let mut upper: Vec<Vec2> = Vec::new();
    if has_mid {
        let gap = (l * 0.12).max(10.0);
        mid_x0 = l + gap;
        lower = (0..=div)
            .map(|i| {
                let c = angle(i).to_radians().cos();
                Vec2::new(mid_x0 + i as f64 * step, k * (1.0 - c))
            })
            .collect();
        upper = (0..=div)
            .map(|i| {
                let c = angle(i).to_radians().cos();
                Vec2::new(mid_x0 + i as f64 * step, 2.0 * tan * inp.x + k * (1.0 + c))
            })
            .collect();
        let mut pts = lower.clone();
        pts.extend(upper.iter().rev().copied());
        b.polyline(pts, true);
        for i in 1..div {
            b.bend_seg(lower[i], upper[i]);
        }
    }

    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    // End gore: station numbers under the baseline, pitch, overall L, h_max and h_min.
    station_numbers_x(&mut b, 0.0, step, div, 0.0, th, false);
    dim_h(&mut b, 0.0, step, -th * 1.35, 0.0, th, &format!("s={}", format_number(step)));
    dim_h(&mut b, 0.0, l, -th * 3.0, 0.0, th, &format!("L={}", format_number(l)));
    dim_v(&mut b, 0.0, h_max, l + th * 2.2, (l, l * 0.5), th, &format!("hmax={}", format_number(h_max)));
    dim_v(&mut b, 0.0, h_min, -th * 2.2, (0.0, 0.0), th, &format!("hmin={}", format_number(h_min)));
    ordinate_labels_x(&mut b, 0.0, step, &heights, 0.0, th);
    if has_mid {
        station_numbers_x(&mut b, mid_x0, step, div, 0.0, th, false);
        dim_h(&mut b, mid_x0, mid_x0 + step, -th * 1.35, 0.0, th, &format!("s={}", format_number(step)));
        dim_h(&mut b, mid_x0, mid_x0 + l, -th * 3.0, 0.0, th, &format!("L={}", format_number(l)));
        dim_v(&mut b, 0.0, mid_max, mid_x0 + l + th * 2.2, (mid_x0 + l, mid_x0 + l * 0.5), th, &format!("midHmax={}", format_number(mid_max)));
        let lows: Vec<f64> = lower.iter().map(|p| p.y).collect();
        let ups: Vec<f64> = upper.iter().map(|p| p.y).collect();
        ordinate_labels_x(&mut b, mid_x0, step, &lows, 0.0, th);
        ordinate_labels_x(&mut b, mid_x0, step, &ups, 0.0, th);
        let mut rows = vec![vec!["i".into(), "x (mm)".into(), "끝편 h (mm)".into(), "중간 아래 (mm)".into(), "중간 위 (mm)".into()]];
        for (i, ((h, lo), up)) in heights.iter().zip(lower.iter()).zip(upper.iter()).enumerate() {
            rows.push(vec![i.to_string(), format_number(i as f64 * step), format_number(*h), format_number(lo.y), format_number(up.y)]);
        }
        b.table(rows);
    } else {
        let mut rows = vec![vec!["i".into(), "x (mm)".into(), "끝편 h (mm)".into()]];
        for (i, h) in heights.iter().enumerate() {
            rows.push(vec![i.to_string(), format_number(i as f64 * step), format_number(*h)]);
        }
        b.table(rows);
    }

    // Labels above each piece — spaced by the text height so the two lines never overlap.
    let title_y = h_max + th * 1.2;
    b.label(Vec2::new(0.0, title_y), format!("{} — 끝편 2개", inp.n));
    b.label(Vec2::new(0.0, title_y + th * 1.4), format!("L={} / deg={:.4}°", format_number(l), deg));
    if has_mid {
        let top_y = 2.0 * tan * inp.x + 2.0 * k;
        b.label(Vec2::new(mid_x0, top_y + th * 1.2), format!("중간편 {}개 (2×끝편)", inp.n - 2));
    }

    b.row("n", "편수", inp.n as f64, "개");
    b.row("D", "유효 직경 D", de, "mm");
    b.row("X", "중심 반경", inp.x, "mm");
    b.row("deg", "마이터 꼭지각", deg, "°");
    b.row("L", "원주 길이", l, "mm");
    b.row("step", "원주 1등분 폭", step, "mm");
    b.row("hmin", "끝편 최소 높이 (내측)", h_min, "mm");
    b.row("hmax", "끝편 최대 높이 (외측)", h_max, "mm");
    b.row("midHmin", "중간편 최소 높이", mid_min, "mm");
    b.row("midHmax", "중간편 최대 높이 (2×)", mid_max, "mm");
    b.row("endCount", "끝편 수량", 2.0, "개");
    b.row("midCount", "중간편 수량", (inp.n - 2) as f64, "개");
    let names = ["aa", "bb", "cc", "DD", "ee", "ff", "gg"];
    let thetas = [180.0, 150.0, 120.0, 90.0, 60.0, 30.0, 0.0];
    for (name, theta_deg) in names.iter().zip(thetas) {
        b.row(name, &format!("끝편 높이 (θ={theta_deg:.0}°)"), h_at(theta_deg), "mm");
    }
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: D_eff = D − t");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 2. Cone
// ---------------------------------------------------------------------------------------------

fn cone(inp: &ConeInput) -> std::result::Result<Pattern2D, String> {
    need_non_negative("작은 지름 D1", inp.d1)?;
    need_positive("큰 지름 D2", inp.d2)?;
    need_positive("높이 H", inp.h)?;
    need_divisions(inp.divisions)?;
    if inp.d1 >= inp.d2 {
        return Err(format!("작은 지름 D1({})은 큰 지름 D2({})보다 작아야 합니다", inp.d1, inp.d2));
    }
    let (d1, d2) = if inp.neutral {
        let d2e = need_thickness("큰 지름 D2", inp.d2, inp.t)?;
        let d1e = if inp.d1 > 0.0 {
            if inp.d1 - inp.t <= 0.0 {
                return Err("판두께 t가 작은 지름 D1보다 커서 유효 지름이 0 이하가 됩니다".into());
            }
            inp.d1 - inp.t
        } else {
            0.0
        };
        (d1e, d2e)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.d1, inp.d2)
    };
    let a = (d2 - d1) / 2.0;
    let s = a.hypot(inp.h);
    let r2 = (d2 / 2.0) * s / a;
    let r1 = (d1 / 2.0) * s / a;
    let deg = 180.0 * d2 / r2;
    let deg_rad = deg.to_radians();
    let f = 2.0 * r2 * (deg_rad / 12.0).sin();
    let l = 2.0 * r2 * (deg_rad / 2.0).sin();

    let mut b = Builder::new(Shape::Cone.title());
    let a0 = std::f64::consts::FRAC_PI_2 - deg_rad / 2.0;
    let a1 = std::f64::consts::FRAC_PI_2 + deg_rad / 2.0;
    let c = Vec2::ZERO;
    let p_out0 = Vec2::polar(c, r2, a0);
    let p_out1 = Vec2::polar(c, r2, a1);
    b.arc(c, r2, a0, a1);
    if r1 > 1e-9 {
        let p_in0 = Vec2::polar(c, r1, a0);
        let p_in1 = Vec2::polar(c, r1, a1);
        b.polyline(vec![p_out1, p_in1], false);
        b.arc(c, r1, a0, a1);
        b.polyline(vec![p_in0, p_out0], false);
    } else {
        // Full cone: the two radial edges meet at the apex.
        b.polyline(vec![p_out1, c, p_out0], false);
    }
    // Generator (division) lines.
    let div = inp.divisions as usize;
    for i in 1..inp.divisions {
        let ang = a0 + (a1 - a0) * (i as f64 / inp.divisions as f64);
        let inner = if r1 > 1e-9 { Vec2::polar(c, r1, ang) } else { c };
        b.bend_seg(inner, Vec2::polar(c, r2, ang));
    }

    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    let lh = th * 0.85;
    // Chained radial dimension along the middle generator (90°): R1 then the slant out to R2.
    b.dim_seg(Vec2::new(0.0, 0.0), Vec2::new(0.0, r2));
    dim_tick(&mut b, Vec2::new(0.0, 0.0), th * 0.45);
    if r1 > 1e-9 {
        dim_tick(&mut b, Vec2::new(0.0, r1), th * 0.45);
    }
    dim_tick(&mut b, Vec2::new(0.0, r2), th * 0.45);
    if r1 > 1e-9 {
        b.dim_label(Vec2::new(th * 0.5, r1 * 0.5 - lh * 0.5), format!("R1={}", format_number(r1)), lh);
        b.dim_label(Vec2::new(th * 0.5, (r1 + r2) * 0.5 - lh * 0.5), format!("R2={}", format_number(r2)), lh);
    } else {
        b.dim_label(Vec2::new(th * 0.5, r2 * 0.5 - lh * 0.5), format!("R2={}", format_number(r2)), lh);
    }
    // Included-angle arc dimension near the vertex.
    let r_ang = if r1 > 1e-9 { (r1 * 0.32).min(r2 * 0.18).max(th * 1.2) } else { (r2 * 0.12).max(th * 1.2) };
    let steps = 24;
    let arc_pts: Vec<Vec2> = (0..=steps).map(|k| Vec2::polar(c, r_ang, a0 + (a1 - a0) * k as f64 / steps as f64)).collect();
    b.dim_poly(arc_pts);
    dim_tick(&mut b, Vec2::polar(c, r_ang, a0), th * 0.35);
    dim_tick(&mut b, Vec2::polar(c, r_ang, a1), th * 0.35);
    let deg_txt = format!("deg={:.4}°", deg);
    let dw = text_width(&deg_txt, lh);
    b.dim_label(Vec2::new(-dw * 0.5, r_ang + th * 0.35), deg_txt, lh);
    // Outer / inner arc lengths at the middle generator.
    let out_txt = format!("외호={}", format_number(std::f64::consts::PI * d2));
    let ow = text_width(&out_txt, lh);
    b.dim_label(Vec2::new(-ow * 0.5, r2 + th * 0.35), out_txt, lh);
    if r1 > 1e-9 {
        let in_txt = format!("내호={}", format_number(std::f64::consts::PI * d1));
        let iw = text_width(&in_txt, lh);
        b.dim_label(Vec2::new(-iw * 0.5, r1 - th * 1.25), in_txt, lh);
    }
    // Station numbers along the outer arc.
    let slh = th * 0.68;
    for i in 0..=div {
        let a = a0 + (a1 - a0) * (i as f64 / div as f64);
        let p = Vec2::polar(c, r2 + th * 0.5, a);
        let txt = i.to_string();
        let w = text_width(&txt, slh);
        b.dim_label(Vec2::new(p.x - w * 0.5, p.y), txt, slh);
    }
    // Mark-out coordinate table: cumulative arc lengths along the outer and inner arcs.
    let circ_out = std::f64::consts::PI * d2;
    let circ_in = std::f64::consts::PI * d1;
    let mut rows = vec![vec!["i".into(), "외호 x (mm)".into(), "내호 x (mm)".into(), "각도 (°)".into()]];
    for i in 0..=div {
        let frac = i as f64 / div as f64;
        rows.push(vec![i.to_string(), format_number(circ_out * frac), format_number(circ_in * frac), format_number(deg * frac)]);
    }
    b.table(rows);
    let tw = text_width(Shape::Cone.title(), th);
    b.label(Vec2::new(-tw * 0.5, r2 + th * 2.1), Shape::Cone.title());

    b.row("D1", "유효 작은 지름", d1, "mm");
    b.row("D2", "유효 큰 지름", d2, "mm");
    b.row("H", "높이", inp.h, "mm");
    b.row("S", "사선장", s, "mm");
    b.row("R1", "전개 작은 반지름", r1, "mm");
    b.row("R2", "전개 큰 반지름", r2, "mm");
    b.row("deg", "전개각", deg, "°");
    b.row("f", "1/6등분 현", f, "mm");
    b.row("L", "양끝 현", l, "mm");
    b.row("arcIn", "내호 길이", std::f64::consts::PI * d1, "mm");
    b.row("arcOut", "외호 길이", std::f64::consts::PI * d2, "mm");
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: D_eff = D − t");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 3. Square to round
// ---------------------------------------------------------------------------------------------

/// Classic 12-division names of the 18 triangulation lines (the verified reference table).
fn sq_classic_name(corner: &str, k: usize) -> Option<&'static str> {
    Some(match (corner, k) {
        ("TR", 0) => "b",
        ("TR", 1) => "c",
        ("TR", 2) => "DD",
        ("TR", 3) => "e",
        ("TL", 3) => "f",
        ("TL", 4) => "g",
        ("TL", 5) => "hh",
        ("TL", 6) => "i",
        ("BL", 6) => "j",
        ("BL", 7) => "k",
        ("BL", 8) => "L",
        ("BL", 9) => "m",
        ("BR", 9) => "n",
        ("BR", 10) => "o",
        ("BR", 11) => "p",
        ("BR", 0) => "q",
        _ => return None,
    })
}

/// Automatic mark-out dimensions, station numbers and fan-line coordinate tables for the two
/// unfolded halves of the square-to-round transition.
#[allow(clippy::too_many_arguments)]
fn sq_markout(
    b: &mut Builder,
    back_bb: Option<Bounds2>,
    front_bb: Option<Bounds2>,
    back_arc: &[(usize, Vec2)],
    front_arc: &[(usize, Vec2)],
    circle: &[Vec3],
    h1: f64,
    v1: f64,
    chord: f64,
    th: f64,
) {
    let div = circle.len();
    let two_q = back_arc.len().saturating_sub(1);
    let q = two_q / 2;
    let deg_of = |k: usize| 360.0 * k as f64 / div as f64;
    let c3 = |k: usize| circle[k % div];
    if let Some(bb) = back_bb {
        dim_h(b, bb.min.x, bb.max.x, bb.min.y - th * 2.8, bb.min.y, th, &format!("폭={}", format_number(bb.width())));
        dim_v(b, bb.min.y, bb.max.y, bb.min.x - th * 2.2, (bb.min.x, bb.min.x), th, &format!("높이={}", format_number(bb.height())));
    }
    if let Some(bb) = front_bb {
        dim_h(b, bb.min.x, bb.max.x, bb.min.y - th * 2.8, bb.min.y, th, &format!("폭={}", format_number(bb.width())));
        dim_v(b, bb.min.y, bb.max.y, bb.max.x + th * 2.2, (bb.max.x, bb.max.x), th, &format!("높이={}", format_number(bb.height())));
    }
    // Station numbers around each half's circle arc.
    let mean = |pts: &[(usize, Vec2)]| {
        let mut acc = Vec2::ZERO;
        for (_, p) in pts {
            acc += *p;
        }
        acc * (1.0 / pts.len() as f64)
    };
    station_numbers_radial(b, back_arc, mean(back_arc), th);
    station_numbers_radial(b, front_arc, mean(front_arc), th);
    // Mark-out coordinate tables for the back (TR/TL) and front (BR/BL) halves.
    let mut back_rows = vec![vec!["k".into(), "각도(°)".into(), "호 위치 (mm)".into(), "TR–P (mm)".into(), "TL–P (mm)".into()]];
    let mut front_rows = vec![vec!["k".into(), "각도(°)".into(), "호 위치 (mm)".into(), "BR–P (mm)".into(), "BL–P (mm)".into()]];
    for k in 0..=two_q {
        let pos = format_number(k as f64 * chord);
        let tr = if k <= q { format_number(dist3(v3(h1, v1, 0.0), c3(k))) } else { String::new() };
        let tl = if k >= q { format_number(dist3(v3(0.0, v1, 0.0), c3(k))) } else { String::new() };
        back_rows.push(vec![k.to_string(), format_number(deg_of(k)), pos.clone(), tr, tl]);
        let front_ang = (360.0 - deg_of(k)).rem_euclid(360.0);
        let kk = (div - k) % div;
        let br = if k <= q { format_number(dist3(v3(h1, 0.0, 0.0), c3(kk))) } else { String::new() };
        let bl = if k >= q { format_number(dist3(v3(0.0, 0.0, 0.0), c3(kk))) } else { String::new() };
        front_rows.push(vec![k.to_string(), format_number(front_ang), pos, br, bl]);
    }
    b.table(back_rows);
    b.table(front_rows);
}

fn square_to_round(inp: &SquareToRoundInput) -> std::result::Result<Pattern2D, String> {
    need_positive("높이 H", inp.h)?;
    need_positive("밑면 가로 H1", inp.h1)?;
    need_positive("밑면 세로 V1", inp.v1)?;
    need_positive("원 지름 d", inp.d)?;
    need_finite("원 중심 H2", inp.h2)?;
    need_finite("원 중심 V2", inp.v2)?;
    need_divisions(inp.divisions)?;
    let (h1, v1, d, h2, v2) = if inp.neutral {
        let de = need_thickness("원 지름 d", inp.d, inp.t)?;
        let h1e = inp.h1 - inp.t;
        let v1e = inp.v1 - inp.t;
        if h1e <= 0.0 || v1e <= 0.0 {
            return Err("판두께 t가 밑면 치수보다 커서 밑면이 0 이하가 됩니다".into());
        }
        (h1e, v1e, de, inp.h2 - inp.t / 2.0, inp.v2 - inp.t / 2.0)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.h1, inp.v1, inp.d, inp.h2, inp.v2)
    };
    let r = d / 2.0;
    if h2 - r < -1e-9 || h2 + r > h1 + 1e-9 || v2 - r < -1e-9 || v2 + r > v1 + 1e-9 {
        return Err(format!("원(중심 {h2}, {v2}, 지름 {d})이 밑면 사각형({h1}×{v1}) 안에 들어가지 않습니다"));
    }
    let div = inp.divisions as usize;
    let q = div / 4;
    let tau = std::f64::consts::TAU;
    let chord = 2.0 * r * (std::f64::consts::PI / div as f64).sin();

    let mut m = Mesh::new();
    // Shared 3D points (one per half, since the two halves are cut apart).
    let circle3 = |k: usize| -> Vec3 { v3(h2 + r * (tau * k as f64 / div as f64).cos(), v2 + r * (tau * k as f64 / div as f64).sin(), inp.h) };
    let mr3 = v3(h1, v2, 0.0);
    let ml3 = v3(0.0, v2, 0.0);
    let a_len = dist3(mr3, circle3(0));

    // ---------------- Back half (left of the vertical seam M_R–P0)
    let b_mr = m.v(mr3);
    let b_p: Vec<usize> = (0..=2 * q).map(|k| m.v(circle3(k))).collect();
    let b_tr = m.v(v3(h1, v1, 0.0));
    let b_tl = m.v(v3(0.0, v1, 0.0));
    let b_ml = m.v(ml3);
    m.set(b_mr, Vec2::new(0.0, 0.0));
    m.set(b_p[0], Vec2::new(0.0, a_len));
    // TR across (MR, P0) on the left of the upward direction.
    m.place_side(b_mr, b_p[0], b_tr, 1.0)?;
    for k in 0..q {
        let reference = if k == 0 { b_mr } else { b_p[k - 1] };
        m.place(b_tr, b_p[k], b_p[k + 1], reference)?;
    }
    m.place(b_tr, b_p[q], b_tl, b_p[q - 1])?;
    for k in q..2 * q {
        m.place(b_tl, b_p[k], b_p[k + 1], b_p[k - 1])?;
    }
    m.place(b_tl, b_p[2 * q], b_ml, b_p[2 * q - 1])?;

    // ---------------- Front half (right of the seam, arc going clockwise from P0)
    let f_mr = m.v(mr3);
    let mut f_arc: Vec<usize> = Vec::with_capacity(2 * q + 1);
    f_arc.push(m.v(circle3(0)));
    for i in 1..=2 * q {
        f_arc.push(m.v(circle3((div - i) % div)));
    }
    let f_br = m.v(v3(h1, 0.0, 0.0));
    let f_bl = m.v(v3(0.0, 0.0, 0.0));
    let f_ml = m.v(ml3);
    m.set(f_mr, Vec2::new(0.0, 0.0));
    m.set(f_arc[0], Vec2::new(0.0, a_len));
    m.place_side(f_mr, f_arc[0], f_br, -1.0)?;
    for i in 1..=q {
        let reference = if i == 1 { f_mr } else { f_arc[i - 2] };
        m.place(f_br, f_arc[i - 1], f_arc[i], reference)?;
    }
    m.place(f_br, f_arc[q], f_bl, f_arc[q - 1])?;
    for i in q + 1..=2 * q {
        m.place(f_bl, f_arc[i - 1], f_arc[i], f_arc[i - 2])?;
    }
    m.place(f_bl, f_arc[2 * q], f_ml, f_arc[2 * q - 1])?;

    let mut b = Builder::new(Shape::SquareToRound.title());

    // Outline: back half.
    let mut back: Vec<Vec2> = vec![m.pos(b_mr), m.pos(b_tr), m.pos(b_tl), m.pos(b_ml), m.pos(b_p[2 * q])];
    for k in (0..2 * q).rev() {
        back.push(m.pos(b_p[k]));
    }
    let back_bb = polyline_bounds(&back);
    b.polyline(back, true);
    // Outline: front half.
    let mut front: Vec<Vec2> = vec![m.pos(f_mr), m.pos(f_br), m.pos(f_bl), m.pos(f_ml)];
    for i in (0..=2 * q).rev() {
        front.push(m.pos(f_arc[i]));
    }
    let front_bb = polyline_bounds(&front);
    b.polyline(front, true);

    // Bend / triangulation lines.
    for &pk in b_p.iter().take(q + 1) {
        b.bend_seg(m.pos(b_tr), m.pos(pk));
    }
    for &pk in b_p.iter().skip(q) {
        b.bend_seg(m.pos(b_tl), m.pos(pk));
    }
    for &fi in f_arc.iter().take(q + 1) {
        b.bend_seg(m.pos(f_br), m.pos(fi));
    }
    for &fi in f_arc.iter().skip(q) {
        b.bend_seg(m.pos(f_bl), m.pos(fi));
    }

    // Summary rows.
    b.row("H", "높이", inp.h, "mm");
    b.row("H1", "유효 밑면 가로", h1, "mm");
    b.row("V1", "유효 밑면 세로", v1, "mm");
    b.row("d", "유효 원 지름", d, "mm");
    b.row("H3", "밑면 가로 여유 (H1−H2)", h1 - h2, "mm");
    b.row("V3", "밑면 세로 여유 (V1−V2)", v1 - v2, "mm");
    b.row("chord", "등분 현", chord, "mm");
    b.row("A", "절단선 M_R–P0°", a_len, "mm");
    b.row("z", "절단선 M_L–P180°", dist3(ml3, circle3(2 * q)), "mm");
    // Fan lines of both halves.
    let deg_of = |k: usize| 360.0 * k as f64 / div as f64;
    for k in 0..=q {
        let name = if div == 12 { sq_classic_name("TR", k).map(str::to_string).unwrap_or_default() } else { format!("TR–P{:.0}°", deg_of(k)) };
        b.row(&name, &format!("TR–P{:.0}°", deg_of(k)), dist3(v3(h1, v1, 0.0), circle3(k)), "mm");
    }
    for k in q..=2 * q {
        let name = if div == 12 { sq_classic_name("TL", k).map(str::to_string).unwrap_or_default() } else { format!("TL–P{:.0}°", deg_of(k)) };
        b.row(&name, &format!("TL–P{:.0}°", deg_of(k)), dist3(v3(0.0, v1, 0.0), circle3(k)), "mm");
    }
    for k in 2 * q..=3 * q {
        let name = if div == 12 { sq_classic_name("BL", k).map(str::to_string).unwrap_or_default() } else { format!("BL–P{:.0}°", deg_of(k)) };
        b.row(&name, &format!("BL–P{:.0}°", deg_of(k)), dist3(v3(0.0, 0.0, 0.0), circle3(k)), "mm");
    }
    for k in 3 * q..=4 * q {
        let kk = k % div;
        let name = if div == 12 { sq_classic_name("BR", kk).map(str::to_string).unwrap_or_default() } else { format!("BR–P{:.0}°", deg_of(kk)) };
        b.row(&name, &format!("BR–P{:.0}°", deg_of(kk)), dist3(v3(h1, 0.0, 0.0), circle3(kk)), "mm");
    }

    // --- Automatic mark-out dimensions and coordinate tables.
    let th = b.text_height();
    let top_y = back_bb.map(|bb| bb.max.y).unwrap_or(0.0).max(front_bb.map(|bb| bb.max.y).unwrap_or(0.0));
    let back_arc: Vec<(usize, Vec2)> = (0..=2 * q).map(|k| (k, m.pos(b_p[k]))).collect();
    let front_arc: Vec<(usize, Vec2)> = (0..=2 * q).map(|k| (k, m.pos(f_arc[k]))).collect();
    let circle_pts: Vec<Vec3> = (0..div).map(circle3).collect();
    sq_markout(&mut b, back_bb, front_bb, &back_arc, &front_arc, &circle_pts, h1, v1, chord, th);

    b.label(Vec2::new(-r * 0.9, top_y + th * 2.5), Shape::SquareToRound.title());
    b.label(Vec2::new(m.pos(b_p[0]).x + r * 0.35, m.pos(b_p[0]).y), format!("등분 현={}", format_number(chord)));
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: 지름은 D−t, 밑면 길이는 −t, 중심 좌표는 −t/2");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// Quad-chain unfolding (rectangular hopper, sloped hopper)
// ---------------------------------------------------------------------------------------------

/// Unfold a chain of four quads sharing edges: quad `i` has corners `[v0, v1, v2, v3]` (bottom
/// start, bottom end, top end, top start) and shares edge v1–v2 with quad `i+1`'s v0–v3. Each
/// quad is triangulated along its diagonal v0–v2.
fn unfold_quad_chain(quads: &[[Vec3; 4]]) -> std::result::Result<Vec<[Vec2; 4]>, String> {
    let mut out: Vec<[Vec2; 4]> = Vec::with_capacity(quads.len());
    let q0 = &quads[0];
    let v0 = Vec2::ZERO;
    let v1 = Vec2::new(dist3(q0[0], q0[1]), 0.0);
    let (s1, s2) = sss(v0, v1, dist3(q0[0], q0[2]), dist3(q0[1], q0[2]))
        .ok_or_else(|| "사각형 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
    let v2 = if s1.y >= 0.0 { s1 } else { s2 };
    let v3 = sss(v0, v2, dist3(q0[0], q0[3]), dist3(q0[2], q0[3]))
        .map(|(a, b)| {
            let side_v1 = (v2 - v0).cross(v1 - v0);
            if (v2 - v0).cross(a - v0) * side_v1 >= 0.0 { a } else { b }
        })
        .ok_or_else(|| "사각형 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
    out.push([v0, v1, v2, v3]);
    for q in &quads[1..] {
        let prev = *out.last().unwrap_or(&[v0; 4]);
        let (pv0, pv1, pv2) = (prev[0], prev[1], prev[2]);
        let a = pv1;
        let b_pt = pv2;
        // v2 across the shared edge a–b, opposite the previous quad's interior (pv0).
        let (t1, t2) = sss(a, b_pt, dist3(q[0], q[2]), dist3(q[3], q[2]))
            .ok_or_else(|| "사각형 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let sref = (b_pt - a).cross(pv0 - a);
        let nv2 = if (b_pt - a).cross(t1 - a) * sref < 0.0 { t1 } else { t2 };
        // v1 from triangle (a, nv2, v1): bottom edge a–v1, right leg v2–v1, opposite b.
        let (u1, u2) = sss(a, nv2, dist3(q[0], q[1]), dist3(q[2], q[1]))
            .ok_or_else(|| "사각형 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let sref2 = (nv2 - a).cross(b_pt - a);
        let nv1 = if (nv2 - a).cross(u1 - a) * sref2 < 0.0 { u1 } else { u2 };
        out.push([a, nv1, nv2, b_pt]);
    }
    Ok(out)
}

/// The outline polyline of a quad chain: bottom chain, right edge, top chain back, left edge.
fn quad_chain_outline(qs: &[[Vec2; 4]]) -> Vec<Vec2> {
    let n = qs.len();
    let mut pts: Vec<Vec2> = Vec::with_capacity(2 * n + 2);
    for q in qs {
        pts.push(q[1]);
    }
    // Start at the first quad's v0, then every bottom-end corner, then the top chain back.
    pts.insert(0, qs[0][0]);
    for q in qs.iter().rev() {
        pts.push(q[2]);
    }
    pts.push(qs[0][3]);
    pts
}

/// Add the fold and triangulation lines of a quad chain to `b`.
fn quad_chain_bends(b: &mut Builder, qs: &[[Vec2; 4]]) {
    for (i, q) in qs.iter().enumerate() {
        b.bend_seg(q[0], q[2]); // diagonal v0–v2 (triangulation / face construction line)
        if i + 1 < qs.len() {
            b.bend_seg(q[1], q[2]); // shared leg between this face and the next (fold line)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 4. Rectangular hopper
// ---------------------------------------------------------------------------------------------

fn rect_hopper(inp: &RectHopperInput) -> std::result::Result<Pattern2D, String> {
    need_positive("높이 H", inp.h)?;
    need_positive("하부 가로 H1", inp.h1)?;
    need_positive("하부 세로 V1", inp.v1)?;
    need_positive("상부 가로 X", inp.x)?;
    need_positive("상부 세로 Y", inp.y)?;
    need_finite("중심 H2", inp.h2)?;
    need_finite("중심 V2", inp.v2)?;
    let (h1, v1, x, y, h2, v2) = if inp.neutral {
        need_non_negative("판두께 t", inp.t)?;
        let (h1e, v1e, xe, ye) = (inp.h1 - inp.t, inp.v1 - inp.t, inp.x - inp.t, inp.y - inp.t);
        if h1e <= 0.0 || v1e <= 0.0 || xe <= 0.0 || ye <= 0.0 {
            return Err("판두께 t가 하부/상부 치수보다 커서 단면이 0 이하가 됩니다".into());
        }
        (h1e, v1e, xe, ye, inp.h2 - inp.t / 2.0, inp.v2 - inp.t / 2.0)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.h1, inp.v1, inp.x, inp.y, inp.h2, inp.v2)
    };
    let xl = h2 - x / 2.0;
    let xr = h2 + x / 2.0;
    let yb = v2 - y / 2.0;
    let yt = v2 + y / 2.0;
    if xl < -1e-9 || xr > h1 + 1e-9 || yb < -1e-9 || yt > v1 + 1e-9 {
        return Err(format!("상부 개구부({x}×{y}, 중심 {h2}, {v2})가 하부({h1}×{v1}) 밖으로 벗어납니다"));
    }
    let bl = v3(0.0, 0.0, 0.0);
    let br = v3(h1, 0.0, 0.0);
    let tr = v3(h1, v1, 0.0);
    let tl = v3(0.0, v1, 0.0);
    let tbl = v3(xl, yb, inp.h);
    let tbr = v3(xr, yb, inp.h);
    let ttr = v3(xr, yt, inp.h);
    let ttl = v3(xl, yt, inp.h);
    let quads3 = [[bl, br, tbr, tbl], [br, tr, ttr, tbr], [tr, tl, ttl, ttr], [tl, bl, tbl, ttl]];
    let qs = unfold_quad_chain(&quads3)?;

    let mut b = Builder::new(Shape::RectHopper.title());
    b.polyline(quad_chain_outline(&qs), true);
    quad_chain_bends(&mut b, &qs);
    let qbb = quad_chain_dims(&mut b, &qs);

    // Verified reference lengths and face heights.
    let a_len = dist3(br, tbr);
    let b_len = dist3(tr, ttr);
    let c_len = dist3(tl, ttl);
    let d_len = dist3(bl, tbl);
    let r_len = dist3(br, ttr);
    let s_len = dist3(tr, ttl);
    let t_len = dist3(tl, tbl);
    let u_len = dist3(bl, tbr);
    let face_h = |l1: f64, l2: f64, leg1: f64, leg2: f64| -> std::result::Result<f64, String> {
        let dd = l1 - l2;
        if dd.abs() < 1e-12 {
            return Ok(leg1);
        }
        let a = (dd * dd - (leg2 * leg2 - leg1 * leg1)) / (2.0 * dd);
        let h2v = leg1 * leg1 - a * a;
        if h2v < -1e-6 {
            return Err("사다리꼴 면 높이를 계산할 수 없습니다 (입력 치수를 확인하세요)".into());
        }
        Ok(h2v.max(0.0).sqrt())
    };
    let ah = face_h(v1, y, a_len, b_len)?;
    let bh = face_h(h1, x, b_len, c_len)?;
    let ch = face_h(v1, y, c_len, d_len)?;
    let dh = face_h(h1, x, d_len, a_len)?;

    b.row("H", "높이", inp.h, "mm");
    b.row("H1", "유효 하부 가로", h1, "mm");
    b.row("V1", "유효 하부 세로", v1, "mm");
    b.row("X", "유효 상부 가로", x, "mm");
    b.row("Y", "유효 상부 세로", y, "mm");
    b.row("A", "앞면 오른쪽 다리 (BR–TBR)", a_len, "mm");
    b.row("B", "뒷면 오른쪽 다리 (TR–TTR)", b_len, "mm");
    b.row("c", "뒷면 왼쪽 다리 (TL–TTL)", c_len, "mm");
    b.row("d", "앞면 왼쪽 다리 (BL–TBL)", d_len, "mm");
    b.row("r", "오른쪽 면 대각 (BR–TTR)", r_len, "mm");
    b.row("s", "뒷면 대각 (TR–TTL)", s_len, "mm");
    b.row("t", "왼쪽 면 대각 (TL–TBL)", t_len, "mm");
    b.row("u", "앞면 대각 (BL–TBR)", u_len, "mm");
    b.row("ah", "오른쪽 면 사다리꼴 높이", ah, "mm");
    b.row("bh", "뒷면 사다리꼴 높이", bh, "mm");
    b.row("ch", "왼쪽 면 사다리꼴 높이", ch, "mm");
    b.row("dh", "앞면 사다리꼴 높이", dh, "mm");

    let th = b.text_height();
    let top = qbb.map_or_else(|| qs.iter().map(|q| q[2].y.max(q[3].y)).fold(f64::NEG_INFINITY, f64::max), |bb| bb.max.y);
    b.label(Vec2::new(qs[0][0].x, top + th * 2.7), Shape::RectHopper.title());
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: 가로·세로 −t, 중심 좌표 −t/2");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 5. Eccentric cone
// ---------------------------------------------------------------------------------------------

fn eccentric_cone(inp: &EccentricConeInput) -> std::result::Result<Pattern2D, String> {
    need_positive("작은 지름 D1", inp.d1)?;
    need_positive("큰 지름 D2", inp.d2)?;
    need_positive("높이 H", inp.h)?;
    need_finite("편심 x", inp.x)?;
    need_finite("편심 y", inp.y)?;
    if inp.d1 >= inp.d2 {
        return Err(format!("작은 지름 D1({})은 큰 지름 D2({})보다 작아야 합니다", inp.d1, inp.d2));
    }
    need_divisions(inp.divisions)?;
    let (d1, d2) = if inp.neutral {
        let d2e = need_thickness("큰 지름 D2", inp.d2, inp.t)?;
        if inp.d1 - inp.t <= 0.0 {
            return Err("판두께 t가 작은 지름 D1보다 커서 유효 지름이 0 이하가 됩니다".into());
        }
        (inp.d1 - inp.t, d2e)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.d1, inp.d2)
    };
    let div = inp.divisions as usize;
    let r = d2 / 2.0;
    let rr = d1 / 2.0;
    let tau = std::f64::consts::TAU;
    let big = |k: usize| -> Vec3 {
        let a = tau * (k % div) as f64 / div as f64;
        v3(r * a.cos(), r * a.sin(), 0.0)
    };
    let small = |k: usize| -> Vec3 {
        let a = tau * (k % div) as f64 / div as f64;
        v3(inp.x + rr * a.cos(), inp.y + rr * a.sin(), inp.h)
    };
    let real = |k: usize| dist3(big(k), small(k));
    let virt = |k: usize| dist3(big(k), small(k + 1));
    let chord_b = 2.0 * r * (std::f64::consts::PI / div as f64).sin();
    let chord_t = 2.0 * rr * (std::f64::consts::PI / div as f64).sin();

    let mut m = Mesh::new();
    let mut t_idx = Vec::with_capacity(div + 1);
    for k in 0..=div {
        t_idx.push(m.v(small(k)));
    }
    let mut b_idx = Vec::with_capacity(div + 1);
    for k in 0..=div {
        b_idx.push(m.v(big(k)));
    }
    m.set(t_idx[0], Vec2::new(0.0, 0.0));
    m.set(b_idx[0], Vec2::new(real(0), 0.0));
    for k in 0..div {
        // B_{k+1} from (T_k, B_k): |T_k−B_{k+1}| = virt(k), |B_k−B_{k+1}| = chord_b, left side.
        let (s1, s2) = sss(m.pos(t_idx[k]), m.pos(b_idx[k]), virt(k), chord_b)
            .ok_or_else(|| "편심콘 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let side = (m.pos(b_idx[k]) - m.pos(t_idx[k])).cross(s1 - m.pos(t_idx[k]));
        m.set(b_idx[k + 1], if side > 0.0 { s1 } else { s2 });
        // T_{k+1} from (T_k, B_{k+1}): |T_k−T_{k+1}| = chord_t, |B_{k+1}−T_{k+1}| = real(k+1), left.
        let (u1, u2) = sss(m.pos(t_idx[k]), m.pos(b_idx[k + 1]), chord_t, real(k + 1))
            .ok_or_else(|| "편심콘 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let side2 = (m.pos(b_idx[k + 1]) - m.pos(t_idx[k])).cross(u1 - m.pos(t_idx[k]));
        m.set(t_idx[k + 1], if side2 > 0.0 { u1 } else { u2 });
    }

    let mut b = Builder::new(Shape::EccentricCone.title());
    // Outline: B_0 → … → B_div → T_div → … → T_0 → close.
    let mut outline: Vec<Vec2> = (0..=div).map(|k| m.pos(b_idx[k])).collect();
    for k in (0..=div).rev() {
        outline.push(m.pos(t_idx[k]));
    }
    let obb = polyline_bounds(&outline);
    b.polyline(outline, true);
    // Bend lines: real generatrices (k = 1..div) and virtual diagonals (k = 0..div-1).
    for k in 1..div {
        b.bend_seg(m.pos(b_idx[k]), m.pos(t_idx[k]));
    }
    for k in 0..div {
        b.bend_seg(m.pos(t_idx[k]), m.pos(b_idx[k + 1]));
    }
    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    if let Some(obb) = obb {
        overall_dims(&mut b, obb, th);
    }
    let mut centroid = Vec2::ZERO;
    for k in 0..=div {
        centroid = centroid + m.pos(b_idx[k]) + m.pos(t_idx[k]);
    }
    centroid = centroid * (1.0 / (2 * (div + 1)) as f64);
    let big_pts: Vec<(usize, Vec2)> = (0..=div).map(|k| (k, m.pos(b_idx[k]))).collect();
    station_numbers_radial(&mut b, &big_pts, centroid, th);
    // Coordinate table: the developed positions of B_k (big arc) and T_k (small arc).
    let mut rows = vec![vec!["k".into(), "θ(°)".into(), "B_x".into(), "B_y".into(), "T_x".into(), "T_y".into()]];
    for k in 0..=div {
        let bp = m.pos(b_idx[k]);
        let tp = m.pos(t_idx[k]);
        rows.push(vec![
            k.to_string(),
            format_number(360.0 * k as f64 / div as f64),
            format_number(bp.x),
            format_number(bp.y),
            format_number(tp.x),
            format_number(tp.y),
        ]);
    }
    b.table(rows);

    let real_names = ["A", "B", "c", "d", "e", "f", "g", "hh", "i", "j", "k", "L"];
    let virt_names = ["a1", "b1", "cc1", "dd1", "e1", "f1", "g1", "h1", "i1", "j1", "k1", "L1"];
    let deg_of = |k: usize| 360.0 * k as f64 / div as f64;
    for k in 0..div {
        let (rn, vn) = if div == 12 {
            (real_names[k].to_string(), virt_names[k].to_string())
        } else {
            (format!("B{k}–T{k}"), format!("B{k}–T{}", (k + 1) % div))
        };
        b.row(&rn, &format!("실장 B{:.0}°–T{:.0}°", deg_of(k), deg_of(k)), real(k), "mm");
        b.row(&vn, &format!("가상 B{:.0}°–T{:.0}°", deg_of(k), deg_of(k + 1)), virt(k), "mm");
    }
    b.row("chordBig", "큰 원 등분 현", chord_b, "mm");
    b.row("chordSmall", "작은 원 등분 현", chord_t, "mm");
    b.row("D1", "유효 작은 지름", d1, "mm");
    b.row("D2", "유효 큰 지름", d2, "mm");
    b.row("H", "높이", inp.h, "mm");
    b.row("x", "편심 x", inp.x, "mm");
    b.row("y", "편심 y", inp.y, "mm");
    if let Some(obb) = obb {
        b.label(Vec2::new(obb.min.x, obb.max.y + th * 2.4), Shape::EccentricCone.title());
    }
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: D_eff = D − t");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 6. Screw (standard annular sector)
// ---------------------------------------------------------------------------------------------

fn screw(inp: &ScrewInput) -> std::result::Result<Pattern2D, String> {
    need_positive("축 지름 id", inp.id)?;
    need_positive("외경 od", inp.od)?;
    need_positive("피치 p", inp.p)?;
    need_positive("길이 L", inp.l)?;
    if inp.od <= inp.id {
        return Err(format!("외경 od({})는 축 지름 id({})보다 커야 합니다", inp.od, inp.id));
    }
    let (id, od) = if inp.neutral {
        need_non_negative("판두께 t", inp.t)?;
        let ide = inp.id - inp.t;
        let ode = inp.od - inp.t;
        if ide <= 0.0 || ode <= ide {
            return Err("판두께 t가 너무 커서 유효 지름(od−t > id−t > 0)이 성립하지 않습니다".into());
        }
        (ide, ode)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.id, inp.od)
    };
    let li = (std::f64::consts::PI * id).hypot(inp.p);
    let lo = (std::f64::consts::PI * od).hypot(inp.p);
    let wing = (od - id) / 2.0;
    let dl = lo - li;
    if !(dl.is_finite() && dl > 1e-9) {
        return Err("피치가 너무 커서 내·외 나선 길이 차가 0이 됩니다 (전개 반지름을 계산할 수 없음)".into());
    }
    let r = wing * li / dl;
    let rr = r + wing;
    let theta = dl / wing;
    let deg = theta.to_degrees();
    let count = (inp.l / inp.p).ceil();
    if !(r.is_finite() && rr.is_finite() && deg.is_finite() && count.is_finite()) {
        return Err("스크류 전개 값을 계산할 수 없습니다 (입력값을 확인하세요)".into());
    }
    if deg > 360.0 + 1e-6 {
        return Err("전개각이 360°를 넘습니다 (입력값을 확인하세요)".into());
    }

    let mut b = Builder::new(Shape::Screw.title());
    let sweep = theta.min(std::f64::consts::TAU - 1e-9);
    let a0 = std::f64::consts::FRAC_PI_2 - sweep / 2.0;
    let a1 = a0 + sweep;
    let c = Vec2::ZERO;
    b.arc(c, rr, a0, a1);
    b.polyline(vec![Vec2::polar(c, rr, a1), Vec2::polar(c, r, a1)], false);
    b.arc(c, r, a0, a1);
    b.polyline(vec![Vec2::polar(c, r, a0), Vec2::polar(c, rr, a0)], false);
    for i in 1..12 {
        let ang = a0 + sweep * (i as f64 / 12.0);
        b.bend_seg(Vec2::polar(c, r, ang), Vec2::polar(c, rr, ang));
    }
    let mid = Vec2::polar(c, (r + rr) / 2.0, std::f64::consts::FRAC_PI_2);
    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    let lh = th * 0.85;
    // Radial chained dimension along the middle generator (90°): r then R.
    b.dim_seg(Vec2::new(0.0, 0.0), Vec2::new(0.0, rr));
    dim_tick(&mut b, Vec2::new(0.0, 0.0), th * 0.45);
    dim_tick(&mut b, Vec2::new(0.0, r), th * 0.45);
    dim_tick(&mut b, Vec2::new(0.0, rr), th * 0.45);
    b.dim_label(Vec2::new(th * 0.5, r * 0.5 - lh * 0.5), format!("r={}", format_number(r)), lh);
    b.dim_label(Vec2::new(th * 0.5, (r + rr) * 0.5 - lh * 0.5), format!("R={}", format_number(rr)), lh);
    // Included-angle arc dimension near the centre.
    let r_ang = (r * 0.28).max(th * 1.2);
    let steps = 36;
    let arc_pts: Vec<Vec2> = (0..=steps).map(|k| Vec2::polar(c, r_ang, a0 + sweep * k as f64 / steps as f64)).collect();
    b.dim_poly(arc_pts);
    dim_tick(&mut b, Vec2::polar(c, r_ang, a0), th * 0.35);
    dim_tick(&mut b, Vec2::polar(c, r_ang, a1), th * 0.35);
    let deg_txt = format!("deg={:.2}°", deg);
    let dw = text_width(&deg_txt, lh);
    b.dim_label(Vec2::new(-dw * 0.5 + th * 0.3, r_ang + th * 0.45), deg_txt, lh);
    // Station numbers along the outer arc (12 divisions plus the two edges).
    let slh = th * 0.68;
    for i in 0..=12 {
        let ang = a0 + sweep * (i as f64 / 12.0);
        let p = Vec2::polar(c, rr + th * 0.5, ang);
        let txt = i.to_string();
        let w = text_width(&txt, slh);
        b.dim_label(Vec2::new(p.x - w * 0.5, p.y - slh * 0.5), txt, slh);
    }
    // Mark-out coordinate table: cumulative inner/outer arc lengths at the 12 divisions.
    let mut rows = vec![vec!["i".into(), "각도(°)".into(), "내호 길이 (mm)".into(), "외호 길이 (mm)".into()]];
    for i in 0..=12 {
        let f = i as f64 / 12.0;
        rows.push(vec![i.to_string(), format_number(deg * f), format_number(r * theta * f), format_number(rr * theta * f)]);
    }
    b.table(rows);
    let title_w = text_width(Shape::Screw.title(), th);
    b.label(Vec2::new(-title_w * 0.5, mid.y + th * 0.6), Shape::Screw.title());
    let sub = format!("deg={:.2}°  ×{}", deg, count);
    let sub_w = text_width(&sub, th);
    b.label(Vec2::new(-sub_w * 0.5, mid.y - th * 1.6), sub);

    b.row("Li", "내측 나선 길이", li, "mm");
    b.row("Lo", "외측 나선 길이", lo, "mm");
    b.row("b", "날개 폭", wing, "mm");
    b.row("r", "전개 안쪽 반지름", r, "mm");
    b.row("R", "전개 바깥 반지름", rr, "mm");
    b.row("din", "전개 안쪽 지름 (2r)", 2.0 * r, "mm");
    b.row("dout", "전개 바깥 지름 (2R)", 2.0 * rr, "mm");
    b.row("deg", "전개각", deg, "°");
    b.row("count", "수량 Ceil(L/p)", count, "개");
    b.row("id", "유효 축 지름", id, "mm");
    b.row("od", "유효 외경", od, "mm");
    b.note("스크류 판두께 보정은 근사적입니다(중립경 D−t). 시험 성형으로 맞춤을 확인하세요.");
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 7. Screw by staggered triangulation (sscrew)
// ---------------------------------------------------------------------------------------------

fn sscrew(inp: &SscrewInput) -> std::result::Result<Pattern2D, String> {
    need_positive("축 지름 id", inp.id)?;
    need_positive("외경 od", inp.od)?;
    need_positive("피치 p", inp.p)?;
    need_positive("길이 L", inp.l)?;
    if inp.od <= inp.id {
        return Err(format!("외경 od({})는 축 지름 id({})보다 커야 합니다", inp.od, inp.id));
    }
    need_divisions(inp.divisions)?;
    let (id, od) = if inp.neutral {
        need_non_negative("판두께 t", inp.t)?;
        let ide = inp.id - inp.t;
        let ode = inp.od - inp.t;
        if ide <= 0.0 || ode <= ide {
            return Err("판두께 t가 너무 커서 유효 지름(od−t > id−t > 0)이 성립하지 않습니다".into());
        }
        (ide, ode)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.id, inp.od)
    };
    let div = inp.divisions as usize;
    let r1 = od / 2.0;
    let r2 = id / 2.0;
    let step_angle = std::f64::consts::PI / div as f64;
    let d1 = (r1 * r1 + r2 * r2 - 2.0 * r1 * r2 * step_angle.cos() + (inp.p / (2.0 * div as f64)).powi(2)).max(0.0).sqrt();
    let d2 = (r1 * r1 + r2 * r2 - 2.0 * r1 * r2 * (3.0 * step_angle).cos() + (3.0 * inp.p / (2.0 * div as f64)).powi(2)).max(0.0).sqrt();
    let p1 = (inp.p * inp.p + (std::f64::consts::PI * od).powi(2)).sqrt() / div as f64;
    let p2 = (inp.p * inp.p + (std::f64::consts::PI * id).powi(2)).sqrt() / div as f64;
    let count = (inp.l / inp.p).ceil();

    // Strip development: O_k (outer) and I_k (inner, half a division staggered).
    let mut m = Mesh::new();
    let o: Vec<usize> = (0..=div).map(|_| m.v(Vec3::ZERO)).collect();
    let ii: Vec<usize> = (0..=div).map(|_| m.v(Vec3::ZERO)).collect();
    m.set(o[0], Vec2::new(0.0, 0.0));
    m.set(ii[0], Vec2::new(0.0, -d1));
    for k in 0..div {
        // I_{k+1} from (O_k, I_k): |O_k−I_{k+1}| = d2, |I_k−I_{k+1}| = p2, left of O_k→I_k.
        let (s1, s2) = sss(m.pos(o[k]), m.pos(ii[k]), d2, p2)
            .ok_or_else(|| "스크류 등분 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let side = (m.pos(ii[k]) - m.pos(o[k])).cross(s1 - m.pos(o[k]));
        m.set(ii[k + 1], if side > 0.0 { s1 } else { s2 });
        // O_{k+1} from (O_k, I_{k+1}): |O_k−O_{k+1}| = p1, |I_{k+1}−O_{k+1}| = d1, opposite I_k.
        let (u1, u2) = sss(m.pos(o[k]), m.pos(ii[k + 1]), p1, d1)
            .ok_or_else(|| "스크류 등분 전개 삼각형을 만들 수 없습니다 (입력 치수를 확인하세요)".to_string())?;
        let sref = (m.pos(ii[k + 1]) - m.pos(o[k])).cross(m.pos(ii[k]) - m.pos(o[k]));
        let su = (m.pos(ii[k + 1]) - m.pos(o[k])).cross(u1 - m.pos(o[k]));
        m.set(o[k + 1], if su * sref < 0.0 { u1 } else { u2 });
    }

    let mut b = Builder::new(Shape::Sscrew.title());
    let mut outline: Vec<Vec2> = (0..=div).map(|k| m.pos(o[k])).collect();
    for k in (0..=div).rev() {
        outline.push(m.pos(ii[k]));
    }
    let obb = polyline_bounds(&outline);
    b.polyline(outline, true);
    for k in 0..div {
        b.bend_seg(m.pos(o[k]), m.pos(ii[k + 1]));
    }
    for k in 1..div {
        b.bend_seg(m.pos(o[k]), m.pos(ii[k]));
    }
    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    if let Some(obb) = obb {
        overall_dims(&mut b, obb, th);
    }
    let mut centroid = Vec2::ZERO;
    for k in 0..=div {
        centroid = centroid + m.pos(o[k]) + m.pos(ii[k]);
    }
    centroid = centroid * (1.0 / (2 * (div + 1)) as f64);
    let outer_pts: Vec<(usize, Vec2)> = (0..=div).map(|k| (k, m.pos(o[k]))).collect();
    station_numbers_radial(&mut b, &outer_pts, centroid, th);
    // Coordinate table: the staggered outer (O_k) and inner (I_k) stations.
    let mut rows = vec![vec!["k".into(), "O_x".into(), "O_y".into(), "I_x".into(), "I_y".into()]];
    for k in 0..=div {
        let op = m.pos(o[k]);
        let ip = m.pos(ii[k]);
        rows.push(vec![k.to_string(), format_number(op.x), format_number(op.y), format_number(ip.x), format_number(ip.y)]);
    }
    b.table(rows);

    b.row("p1", "외측 등분 헬릭스 길이", p1, "mm");
    b.row("p2", "내측 등분 헬릭스 길이", p2, "mm");
    b.row("d1", "실장1 (반칸 엇갈림)", d1, "mm");
    b.row("d2", "실장2 (1.5칸 엇갈림)", d2, "mm");
    b.row("count", "수량 Ceil(L/p)", count, "개");
    b.row("id", "유효 축 지름", id, "mm");
    b.row("od", "유효 외경", od, "mm");
    b.row("p", "피치", inp.p, "mm");
    b.row("L", "길이", inp.l, "mm");
    b.row("divisions", "등분 수", div as f64, "등분");
    b.note("스크류 판두께 보정은 근사적입니다(중립경 D−t). 시험 성형으로 맞춤을 확인하세요.");
    if let Some(obb) = obb {
        b.label(Vec2::new(obb.min.x, obb.max.y + th * 2.4), Shape::Sscrew.title());
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 8. Sloped hopper
// ---------------------------------------------------------------------------------------------

fn sloped_hopper(inp: &SlopedHopperInput) -> std::result::Result<Pattern2D, String> {
    need_positive("하부 가로 H1", inp.h1)?;
    need_positive("하부 세로 V1", inp.v1)?;
    need_positive("상부 가로 x", inp.x)?;
    need_positive("상부 세로 y", inp.y)?;
    need_positive("좌측 높이 h1", inp.hh1)?;
    need_positive("우측 높이 h2", inp.hh2)?;
    need_finite("중심 H2", inp.h2)?;
    need_finite("중심 V2", inp.v2)?;
    let (h1b, v1b, x, y, h2, v2) = if inp.neutral {
        need_non_negative("판두께 t", inp.t)?;
        let (h1e, v1e, xe, ye) = (inp.h1 - inp.t, inp.v1 - inp.t, inp.x - inp.t, inp.y - inp.t);
        if h1e <= 0.0 || v1e <= 0.0 || xe <= 0.0 || ye <= 0.0 {
            return Err("판두께 t가 하부/상부 치수보다 커서 단면이 0 이하가 됩니다".into());
        }
        (h1e, v1e, xe, ye, inp.h2 - inp.t / 2.0, inp.v2 - inp.t / 2.0)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.h1, inp.v1, inp.x, inp.y, inp.h2, inp.v2)
    };
    let xl = h2 - x / 2.0;
    let xr = h2 + x / 2.0;
    let yb = v2 - y / 2.0;
    let yt = v2 + y / 2.0;
    if xl < -1e-9 || xr > h1b + 1e-9 || yb < -1e-9 || yt > v1b + 1e-9 {
        return Err(format!("상부 개구부({x}×{y}, 중심 {h2}, {v2})가 하부({h1b}×{v1b}) 밖으로 벗어납니다"));
    }
    let bl = v3(0.0, 0.0, 0.0);
    let br = v3(h1b, 0.0, 0.0);
    let tr = v3(h1b, v1b, 0.0);
    let tl = v3(0.0, v1b, 0.0);
    let blp = v3(xl, yb, inp.hh1);
    let brp = v3(xr, yb, inp.hh2);
    let trp = v3(xr, yt, inp.hh2);
    let tlp = v3(xl, yt, inp.hh1);
    let quads3 = [[bl, br, brp, blp], [br, tr, trp, brp], [tr, tl, tlp, trp], [tl, bl, blp, tlp]];
    let qs = unfold_quad_chain(&quads3)?;

    let mut b = Builder::new(Shape::SlopedHopper.title());
    b.polyline(quad_chain_outline(&qs), true);
    quad_chain_bends(&mut b, &qs);
    let qbb = quad_chain_dims(&mut b, &qs);

    // The 12 verified lines: 4 corner ridges + 8 face diagonals, each with its plan distance.
    let plan = |p: Vec3, q: Vec3| (p.x - q.x).hypot(p.y - q.y);
    let lines: [(&str, &str, Vec3, Vec3); 12] = [
        ("F3", "BR–TR′", br, trp),
        ("F4", "TR–TL′", tr, tlp),
        ("F5", "TL–BL′", tl, blp),
        ("F6", "BL–BR′", bl, brp),
        ("F8", "TR–BR′", tr, brp),
        ("F9", "TL–TR′", tl, trp),
        ("F10", "BL–TL′", bl, tlp),
        ("F11", "BR–BL′", br, blp),
        ("F13", "BR–BR′", br, brp),
        ("F14", "TR–TR′", tr, trp),
        ("F15", "TL–TL′", tl, tlp),
        ("F16", "BL–BL′", bl, blp),
    ];
    b.row("H1", "유효 하부 가로", h1b, "mm");
    b.row("V1", "유효 하부 세로", v1b, "mm");
    b.row("H2", "중심 가로", h2, "mm");
    b.row("V2", "중심 세로", v2, "mm");
    for (name, desc, p, q) in lines {
        let i_name = format!("I{}", &name[1..]);
        b.row(&i_name, &format!("실장 {desc}"), dist3(p, q), "mm");
        b.row(name, &format!("평면거리 {desc}"), plan(p, q), "mm");
    }
    b.row("h1", "좌측 개구부 높이", inp.hh1, "mm");
    b.row("h2", "우측 개구부 높이", inp.hh2, "mm");
    let th = b.text_height();
    let top = qbb.map_or_else(|| qs.iter().map(|q| q[2].y.max(q[3].y)).fold(f64::NEG_INFINITY, f64::max), |bb| bb.max.y);
    b.label(Vec2::new(qs[0][0].x, top + th * 2.7), Shape::SlopedHopper.title());
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: 가로·세로 −t, 중심 좌표 −t/2");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// 9. Pipe insert
// ---------------------------------------------------------------------------------------------

fn pipe_insert(inp: &PipeInsertInput) -> std::result::Result<Pattern2D, String> {
    need_positive("작은관 지름 d", inp.d)?;
    need_positive("큰관 지름 D", inp.big_d)?;
    need_divisions(inp.divisions)?;
    if inp.big_d <= inp.d {
        return Err(format!("작은관 지름 d({})는 큰관 지름 D({})보다 작아야 합니다", inp.d, inp.big_d));
    }
    let (d, big_d) = if inp.neutral {
        let de = need_thickness("작은관 지름 d", inp.d, inp.t)?;
        let big_e = inp.big_d - inp.t;
        if big_e <= de {
            return Err("판두께 t를 적용하면 큰관 지름이 작은관 지름 이하가 됩니다".into());
        }
        (de, big_e)
    } else {
        need_non_negative("판두께 t", inp.t)?;
        (inp.d, inp.big_d)
    };
    let div = inp.divisions as usize;
    let r = d / 2.0;
    let big_r = big_d / 2.0;
    let tau = std::f64::consts::TAU;
    let drop = |theta: f64| -> f64 {
        let y = r * theta.sin();
        let v = big_r * big_r - y * y;
        big_r - v.max(0.0).sqrt()
    };
    let deg30 = 30.0_f64.to_radians();
    let deg60 = 60.0_f64.to_radians();
    let deg90 = std::f64::consts::FRAC_PI_2;
    let a = r * deg30.cos();
    let bv = r * deg60.cos();
    let x = big_r - (big_r * big_r - bv * bv).max(0.0).sqrt();
    let y1 = (big_r * big_r - a * a).max(0.0).sqrt();
    let y = (big_r - x) - y1;
    let z1 = (big_r * big_r - r * r).max(0.0).sqrt();
    let z = big_r - (x + y + z1);
    let e = std::f64::consts::PI * d / div as f64;
    let f = drop(deg30);
    let g = drop(deg60);
    let h = drop(deg90);

    // Quarter cumulative chords of the main-pipe arc (θ = 0…90°).
    let quarter = div / 4;
    let mut phi = Vec::with_capacity(quarter + 1);
    let mut cum = Vec::with_capacity(quarter + 1);
    phi.push(0.0_f64);
    cum.push(0.0_f64);
    for j in 1..=quarter {
        let theta = (90.0 * j as f64 / quarter as f64).to_radians();
        let arg = (r * theta.sin() / big_r).clamp(-1.0, 1.0);
        let sj = arg.asin();
        phi.push(sj);
        let inc = 2.0 * big_r * ((sj - phi[j - 1]) / 2.0).sin();
        cum.push(cum[j - 1] + inc);
    }
    let p = cum[quarter / 3];
    let qv = cum[2 * quarter / 3];
    let s = cum[quarter];

    let mut b = Builder::new(Shape::PipeInsert.title());

    // --- Branch pipe development: width πd, saddle cut at the lower edge.
    let w = std::f64::consts::PI * d;
    let step_w = w / div as f64;
    let hmax = h;
    let hb = hmax + (w * 0.5).max(hmax);
    let cut_y: Vec<f64> = (0..=div)
        .map(|i| {
            let theta = tau * i as f64 / div as f64;
            hmax - drop(theta)
        })
        .collect();
    let mut branch: Vec<Vec2> = vec![Vec2::new(0.0, hb), Vec2::new(w, hb)];
    for i in (0..=div).rev() {
        branch.push(Vec2::new(i as f64 * step_w, cut_y[i]));
    }
    b.polyline(branch, true);
    for (i, cy) in cut_y.iter().enumerate().take(div).skip(1) {
        b.bend_seg(Vec2::new(i as f64 * step_w, hb), Vec2::new(i as f64 * step_w, *cy));
    }
    b.label(Vec2::new(0.0, hb + hmax * 0.1 + 1.0), Shape::PipeInsert.title());
    b.label(Vec2::new(0.0, hb + hmax * 0.1 + 1.0 + hmax * 0.15), format!("지관: 폭 πd={}, h={}", format_number(w), format_number(h)));

    // --- Main pipe hole development: cumulative-chord coordinates (u, v).
    let y_center = -(w * 0.25).max(5.0) - r;
    let mut hole_uv: Vec<(f64, f64, f64)> = Vec::with_capacity(div + 1);
    for i in 0..=div {
        let theta_deg = 360.0 * i as f64 / div as f64;
        let folded = {
            let t = theta_deg.rem_euclid(360.0);
            if t <= 180.0 { t.min(180.0 - t) } else { 360.0 - t }
        };
        let idx = ((folded / 90.0) * quarter as f64).round() as usize;
        let sign = if theta_deg.rem_euclid(360.0) > 180.0 { -1.0 } else { 1.0 };
        let u = sign * cum[idx.min(quarter)];
        let v = r * theta_deg.to_radians().cos();
        hole_uv.push((theta_deg, u, v));
    }
    // The closed outline uses the div distinct points: i = div repeats i = 0, so leaving it out
    // avoids a zero-length closing edge.
    let hole: Vec<Vec2> = hole_uv.iter().take(div).map(|&(_, u, v)| Vec2::new(w / 2.0 + u, y_center + v)).collect();
    b.polyline(hole, true);
    b.bend_seg(Vec2::new(w / 2.0 - s - s * 0.08, y_center), Vec2::new(w / 2.0 + s + s * 0.08, y_center));
    b.bend_seg(Vec2::new(w / 2.0, y_center - r - r * 0.15), Vec2::new(w / 2.0, y_center + r + r * 0.15));

    // --- Automatic mark-out dimensions and coordinate table.
    let th = b.text_height();
    // Branch: station numbers, pitch and overall width above the top edge; overall height right.
    station_numbers_x(&mut b, 0.0, step_w, div, hb, th, true);
    dim_h(&mut b, 0.0, step_w, hb + th * 1.35, hb, th, &format!("e={}", format_number(step_w)));
    dim_h(&mut b, 0.0, w, hb + th * 3.0, hb, th, &format!("πd={}", format_number(w)));
    dim_v(&mut b, 0.0, hb, w + th * 2.2, (w / 2.0, w), th, &format!("높이={}", format_number(hb)));
    // Ordinate cut lengths (top edge down to the saddle cut) at each station, rotated 90°.
    let cut_h: Vec<f64> = cut_y.iter().map(|y| hb - *y).collect();
    let ord_h = th * 0.62;
    for i in 0..=div {
        let x = i as f64 * step_w;
        b.ordinate_label(Vec2::new(x + th * 0.22, cut_y[i] + th * 0.3), format_number(cut_h[i]), ord_h, std::f64::consts::FRAC_PI_2);
    }
    // Hole: overall width (2s) below and height (2r) on the right.
    dim_h(&mut b, w / 2.0 - s, w / 2.0 + s, y_center - r - th * 2.0, y_center, th, &format!("2s={}", format_number(2.0 * s)));
    dim_v(&mut b, y_center - r, y_center + r, w / 2.0 + s + th * 2.2, (w / 2.0, w / 2.0), th, &format!("2r={}", format_number(2.0 * r)));
    // Combined mark-out coordinate table for the branch stations and the main-pipe hole.
    let mut rows = vec![vec!["i".into(), "θ(°)".into(), "지관 x (mm)".into(), "절단 y (mm)".into(), "모관 u (mm)".into(), "모관 v (mm)".into()]];
    for i in 0..=div {
        let (theta_deg, u, v) = hole_uv[i];
        rows.push(vec![
            i.to_string(),
            format_number(theta_deg),
            format_number(i as f64 * step_w),
            format_number(cut_y[i]),
            format_number(u),
            format_number(v),
        ]);
    }
    b.table(rows);
    let y_label = hb + th * 4.7;
    b.label(Vec2::new(0.0, y_label), Shape::PipeInsert.title());
    b.label(Vec2::new(0.0, y_label + th * 1.4), format!("지관: 폭 πd={}, h={}", format_number(w), format_number(h)));
    b.label(Vec2::new(w / 2.0 - s, y_center - r - th * 3.3), "모관 구멍");

    b.row("r", "작은관 반지름", r, "mm");
    b.row("R", "큰관 반지름", big_r, "mm");
    b.row("a", "r·cos30°", a, "mm");
    b.row("b", "r·cos60°", bv, "mm");
    b.row("x", "낙차 증분 x (δ30)", x, "mm");
    b.row("y", "낙차 증분 y", y, "mm");
    b.row("z", "낙차 증분 z", z, "mm");
    b.row("e", "작은관 등분 간격", e, "mm");
    b.row("f", "낙차 δ30°", f, "mm");
    b.row("g", "낙차 δ60°", g, "mm");
    b.row("h", "낙차 δ90° (최대)", h, "mm");
    b.row("p", "모관 누적 현 (30°)", p, "mm");
    b.row("q", "모관 누적 현 (60°)", qv, "mm");
    b.row("s", "모관 누적 현 (90°)", s, "mm");
    b.row("holeW", "구멍 너비 (2s)", 2.0 * s, "mm");
    b.row("holeH", "구멍 높이 (2r)", 2.0 * r, "mm");
    b.note("90° 수직 삽입 전용입니다. 모관 구멍은 큰관 원호의 누적 현으로 전개했습니다.");
    if inp.t > 0.0 && inp.neutral {
        b.note("평균지름(중립축) 보정 적용: D_eff = D − t");
    }
    check_all_finite(&b)?;
    b.finish()
}

// ---------------------------------------------------------------------------------------------
// JSON parameters → typed input
// ---------------------------------------------------------------------------------------------

/// Look up `keys` in `p`: exact names first (in order), then case-insensitively.
fn get<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let obj = p.as_object()?;
    for k in keys {
        if let Some(v) = obj.get(*k) {
            return Some(v);
        }
    }
    for k in keys {
        for (ok, v) in obj {
            if ok.eq_ignore_ascii_case(k) {
                return Some(v);
            }
        }
    }
    None
}

fn as_num(v: &Value, name: &str) -> std::result::Result<f64, String> {
    v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("`{name}`은(는) 숫자여야 합니다"))
}

fn fnum(p: &Value, keys: &[&str], name: &str) -> std::result::Result<f64, String> {
    match get(p, keys) {
        None | Some(Value::Null) => Err(format!("`{name}` 값이 필요합니다")),
        Some(v) => as_num(v, name),
    }
}

fn fnum_or(p: &Value, keys: &[&str], name: &str, default: f64) -> std::result::Result<f64, String> {
    match get(p, keys) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => as_num(v, name),
    }
}

fn funit(p: &Value, keys: &[&str], name: &str, default: u32) -> std::result::Result<u32, String> {
    match get(p, keys) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() && x >= 0.0 && x.fract() == 0.0 && x <= u32::MAX as f64 => Ok(x as u32),
            Some(_) => Err(format!("`{name}`은(는) 음수가 아닌 정수여야 합니다")),
            None => Err(format!("`{name}`은(는) 숫자여야 합니다")),
        },
    }
}

fn fbool(p: &Value, keys: &[&str], default: bool) -> std::result::Result<bool, String> {
    fbool_named(p, keys, "neutral", default)
}

fn fbool_named(p: &Value, keys: &[&str], name: &str, default: bool) -> std::result::Result<bool, String> {
    match get(p, keys) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| format!("`{name}`은(는) true/false여야 합니다")),
    }
}

/// Whether the automatic mark-out dimensions and coordinate table are included (default `true`).
fn finclude_dims(p: &Value) -> std::result::Result<bool, String> {
    fbool_named(p, &["include_dims", "includeDims", "dims", "dimensions"], "include_dims", true)
}

fn fdivisions(p: &Value, default: u32) -> std::result::Result<u32, String> {
    let d = funit(p, &["divisions", "div", "divisionCount"], "divisions", default)?;
    need_divisions(d)?;
    Ok(d)
}

fn fneutral(p: &Value) -> std::result::Result<bool, String> {
    fbool(p, &["neutral", "meanDiameter", "neutralAxis"], true)
}

/// Parse the JSON form of the `sheetmetal` command into a typed input.
pub fn parse_input(shape: Shape, p: &Value) -> std::result::Result<ShapeInput, String> {
    let t = fnum_or(p, &["t", "thickness"], "t", 0.0)?;
    let neutral = fneutral(p)?;
    Ok(match shape {
        Shape::Elbow => {
            let n = funit(p, &["n", "pieces"], "n", 0)?;
            let d = fnum(p, &["D", "d", "diameter"], "D")?;
            let x = fnum(p, &["X", "x", "centerRadius"], "X")?;
            let divisions = fdivisions(p, 24)?;
            ShapeInput::Elbow(ElbowInput { n, d, x, t, divisions, neutral })
        }
        Shape::Cone => {
            let d1 = fnum(p, &["D1", "d1"], "D1")?;
            let d2 = fnum(p, &["D2", "d2"], "D2")?;
            let h = fnum(p, &["H", "h", "height"], "H")?;
            let divisions = fdivisions(p, 12)?;
            ShapeInput::Cone(ConeInput { d1, d2, h, t, divisions, neutral })
        }
        Shape::SquareToRound => {
            let h = fnum(p, &["H", "h", "height"], "H")?;
            let h1 = fnum(p, &["H1", "h1"], "H1")?;
            let v1 = fnum(p, &["V1", "v1"], "V1")?;
            let h2 = fnum(p, &["H2", "h2"], "H2")?;
            let v2 = fnum(p, &["V2", "v2"], "V2")?;
            let d = fnum(p, &["d", "D", "dia"], "d")?;
            let divisions = fdivisions(p, 24)?;
            ShapeInput::SquareToRound(SquareToRoundInput { h, h1, v1, h2, v2, d, t, divisions, neutral })
        }
        Shape::RectHopper => {
            let h = fnum(p, &["H", "h", "height"], "H")?;
            let h1 = fnum(p, &["H1", "h1"], "H1")?;
            let v1 = fnum(p, &["V1", "v1"], "V1")?;
            let h2 = fnum(p, &["H2", "h2"], "H2")?;
            let v2 = fnum(p, &["V2", "v2"], "V2")?;
            let x = fnum(p, &["X", "x", "topX"], "X")?;
            let y = fnum(p, &["Y", "y", "topY"], "Y")?;
            ShapeInput::RectHopper(RectHopperInput { h, h1, v1, h2, v2, x, y, t, neutral })
        }
        Shape::EccentricCone => {
            let d1 = fnum(p, &["D1", "d1"], "D1")?;
            let d2 = fnum(p, &["D2", "d2"], "D2")?;
            let h = fnum(p, &["H", "h", "height"], "H")?;
            let x = fnum(p, &["x", "offsetX", "ex"], "x")?;
            let y = fnum(p, &["y", "offsetY", "ey"], "y")?;
            let divisions = fdivisions(p, 24)?;
            ShapeInput::EccentricCone(EccentricConeInput { d1, d2, h, x, y, t, divisions, neutral })
        }
        Shape::Screw => {
            let id = fnum(p, &["id", "shaft", "innerDiameter"], "id")?;
            let od = fnum(p, &["od", "outerDiameter"], "od")?;
            let pp = fnum(p, &["p", "pitch"], "p")?;
            let l = fnum(p, &["L", "l", "length"], "L")?;
            ShapeInput::Screw(ScrewInput { id, od, p: pp, l, t, neutral })
        }
        Shape::Sscrew => {
            let id = fnum(p, &["id", "shaft", "innerDiameter"], "id")?;
            let od = fnum(p, &["od", "outerDiameter"], "od")?;
            let pp = fnum(p, &["p", "pitch"], "p")?;
            let l = fnum(p, &["L", "l", "length"], "L")?;
            let divisions = fdivisions(p, 12)?;
            ShapeInput::Sscrew(SscrewInput { id, od, p: pp, l, t, divisions, neutral })
        }
        Shape::SlopedHopper => {
            let h1 = fnum(p, &["H1"], "H1")?;
            let v1 = fnum(p, &["V1", "v1"], "V1")?;
            let h2 = fnum(p, &["H2"], "H2")?;
            let v2 = fnum(p, &["V2", "v2"], "V2")?;
            let hh1 = fnum(p, &["h1"], "h1")?;
            let hh2 = fnum(p, &["h2"], "h2")?;
            let x = fnum(p, &["x"], "x")?;
            let y = fnum(p, &["y"], "y")?;
            ShapeInput::SlopedHopper(SlopedHopperInput { h1, v1, h2, v2, hh1, hh2, x, y, t, neutral })
        }
        Shape::PipeInsert => {
            let d = fnum(p, &["d", "small", "branch"], "d")?;
            let big_d = fnum(p, &["D", "big", "main"], "D")?;
            let divisions = fdivisions(p, 24)?;
            ShapeInput::PipeInsert(PipeInsertInput { d, big_d, t, divisions, neutral })
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Drawing insertion
// ---------------------------------------------------------------------------------------------

/// Create the Sheet Metal layers when the drawing has none of them: `SM_OUTLINE`
/// (continuous), `SM_BEND` (cyan, DASHED when available), `SM_TEXT` (yellow) and, when the
/// pattern carries automatic dimensions, `SM_DIM` (green, mark-out dimension lines).
fn ensure_layers(s: &mut Session, with_dims: bool) -> Result<()> {
    // Load the standard DASHED linetype when the drawing lacks it (metric-scaled).
    let d = s.doc()?;
    let need_dashed = d.linetype("DASHED").is_none();
    if need_dashed {
        let scaled = cadcraft_doc::library::standard_linetypes_for(d).into_iter().find(|l| l.name.eq_ignore_ascii_case("DASHED"));
        if let Some(lt) = scaled {
            let d = s.doc_mut()?;
            d.linetypes.push(lt);
        }
    }
    let d = s.doc_mut()?;
    let dashed = d.linetype("DASHED").is_some();
    if d.layer(LAYER_OUTLINE).is_none() {
        d.ensure_layer(LAYER_OUTLINE);
        if let Some(l) = d.layer_mut(LAYER_OUTLINE) {
            l.color = Color::Index(7);
            l.linetype = "Continuous".into();
        }
    }
    if d.layer(LAYER_BEND).is_none() {
        d.ensure_layer(LAYER_BEND);
        if let Some(l) = d.layer_mut(LAYER_BEND) {
            l.color = Color::Index(4);
            l.linetype = if dashed { "DASHED".into() } else { "Continuous".into() };
        }
    }
    if d.layer(LAYER_TEXT).is_none() {
        d.ensure_layer(LAYER_TEXT);
        if let Some(l) = d.layer_mut(LAYER_TEXT) {
            l.color = Color::Index(2);
            l.linetype = "Continuous".into();
        }
    }
    if with_dims && d.layer(LAYER_DIM).is_none() {
        d.ensure_layer(LAYER_DIM);
        if let Some(l) = d.layer_mut(LAYER_DIM) {
            l.color = Color::Index(3);
            l.linetype = "Continuous".into();
        }
    }
    Ok(())
}

fn poly_kind(points: &[Vec2], closed: bool, at: Vec2) -> EntityKind {
    let vs: Vec<PolyVertex> = points.iter().map(|p| PolyVertex::new(*p + at)).collect();
    EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vs, closed, const_width: 0.0, elevation: 0.0, plinegen: false })
}

/// A label translated to a drawing text entity on the text layer.
fn text_entity(s: &Session, style: &str, l: &Label2D, at: Vec2) -> (EntityKind, &'static str) {
    let t = make_text(s, style, l.at + at, &l.text, l.height, l.rotation, (HAlign::Left, VAlign::Baseline));
    (t, LAYER_TEXT)
}

/// Translate a pattern into entities tagged with the layer each one goes on.
fn pattern_entities(s: &Session, pat: &Pattern2D, at: Vec2) -> Vec<(EntityKind, &'static str)> {
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let mut out: Vec<(EntityKind, &'static str)> = Vec::new();
    for l in &pat.labels {
        out.push(text_entity(s, &style, l, at));
    }
    for l in &pat.dim_labels {
        out.push(text_entity(s, &style, l, at));
    }
    for l in &pat.ordinate_labels {
        out.push(text_entity(s, &style, l, at));
    }
    for o in &pat.outline {
        let kind = match o {
            OutlinePrim::Polyline { points, closed } => poly_kind(points, *closed, at),
            OutlinePrim::Arc { center, radius, start, end } => {
                EntityKind::Arc(cadcraft_doc::Arc { center: (*center + at).to3(0.0), radius: *radius, start: *start, end: *end })
            }
        };
        out.push((kind, LAYER_OUTLINE));
    }
    for bend_line in &pat.bend_lines {
        out.push((poly_kind(&bend_line.points, false, at), LAYER_BEND));
    }
    for dim_line in &pat.dim_lines {
        out.push((poly_kind(&dim_line.points, false, at), LAYER_DIM));
    }
    for table in &pat.tables {
        for line in &table.lines {
            out.push((poly_kind(&line.points, false, at), LAYER_DIM));
        }
        for l in &table.labels {
            out.push(text_entity(s, &style, l, at));
        }
    }
    out
}

/// Insert the pattern's entities on the Sheet Metal layers, translated by `at`.
pub fn insert_pattern(s: &mut Session, pat: &Pattern2D, at: Vec2) -> Result<Vec<Handle>> {
    let with_dims = !pat.dim_lines.is_empty() || pat.tables.iter().any(|t| !t.lines.is_empty());
    ensure_layers(s, with_dims)?;
    let entities = pattern_entities(s, pat, at);
    let mut handles = Vec::with_capacity(entities.len());
    for (kind, layer) in entities {
        handles.push(s.add_entity_on(kind, Some(layer))?);
    }
    Ok(handles)
}

// ---------------------------------------------------------------------------------------------
// Command
// ---------------------------------------------------------------------------------------------

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sheetmetal", "Sheet Metal Patterns...", run)
            .menu(&["Util", "Sheet Metal Patterns..."])
            .alias(&["sm"])
            .params(
                "{shape: elbow|cone|square_to_round|rect_hopper|eccentric_cone|screw|sscrew|sloped_hopper|pipe_insert, …shape parameters, t?: thickness (default 0), neutral?: true (mean diameter D−t, default true), divisions?: 12|24|36, include_dims?: true (automatic mark-out dimensions and coordinate table, default true), at?: [x, y]} → {shape, title, counts: {outline, bendLines, labels, dimLines, dimLabels, ordinateLabels, tables, tableRows}, summary: [{symbol, label, value, unit, text}], notes, bounds: [minX, minY, maxX, maxY], handles}: inserts the 1:1 flat pattern on SM_OUTLINE, SM_BEND, SM_TEXT and SM_DIM; without parameters the app opens the Sheet Metal Patterns dialog",
            ),
    ]
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let shape_key = get(p, &["shape", "type", "kind"]).and_then(Value::as_str).ok_or_else(|| {
        bad(
            "sheetmetal",
            "`shape`가 필요합니다 (elbow, cone, square_to_round, rect_hopper, eccentric_cone, screw, sscrew, sloped_hopper, pipe_insert)",
        )
    })?;
    let shape = Shape::from_key(shape_key).ok_or_else(|| {
        bad("sheetmetal", format!("알 수 없는 형상 `{shape_key}`: elbow, cone, square_to_round, rect_hopper, eccentric_cone, screw, sscrew, sloped_hopper, pipe_insert 중 하나"))
    })?;
    let input = parse_input(shape, p).map_err(|m| bad("sheetmetal", m))?;
    let include_dims = finclude_dims(p).map_err(|m| bad("sheetmetal", m))?;
    let pat = input.compute_opts(include_dims).map_err(|m| bad("sheetmetal", m))?;
    let at = match p.get("at") {
        None | Some(Value::Null) => Vec2::ZERO,
        Some(_) => point_param(p, "at").ok_or_else(|| bad("sheetmetal", "`at`은(는) [x, y] 좌표여야 합니다"))?,
    };
    let handles = insert_pattern(s, &pat, at)?;
    s.echo(format!("{}: 전개도 객체 {}개를 삽입했습니다.", pat.title, handles.len()));
    let rows: Vec<Value> = pat
        .summary_rows
        .iter()
        .map(|r| json!({ "symbol": r.symbol, "label": r.label, "value": r.value, "unit": r.unit, "text": r.text() }))
        .collect();
    let table_rows: usize = pat.tables.iter().map(|t| t.rows.len()).sum();
    Ok(json!({
        "shape": shape.key(),
        "title": pat.title,
        "includeDims": include_dims,
        "counts": {
            "outline": pat.outline.len(),
            "bendLines": pat.bend_lines.len(),
            "labels": pat.labels.len(),
            "dimLines": pat.dim_lines.len(),
            "dimLabels": pat.dim_labels.len(),
            "ordinateLabels": pat.ordinate_labels.len(),
            "tables": pat.tables.len(),
            "tableRows": table_rows,
        },
        "summary": rows,
        "notes": pat.notes,
        "bounds": [pat.bounds.min.x, pat.bounds.min.y, pat.bounds.max.x, pat.bounds.max.y],
        "previewBounds": [pat.preview_bounds.min.x, pat.preview_bounds.min.y, pat.preview_bounds.max.x, pat.preview_bounds.max.y],
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------------------------
// Interactive placement (dialog's "Pick Point on Canvas")
// ---------------------------------------------------------------------------------------------

/// Interactive placement of a prepared pattern: the pattern follows the cursor and is inserted on
/// the next click (Esc cancels).
struct SheetMetalM {
    pat: Pattern2D,
}

impl Interactive for SheetMetalM {
    fn name(&self) -> &'static str {
        "SHEETMETAL"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify insertion point", Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            Input::Point(p) => {
                let handles = insert_pattern(s, &self.pat, p)?;
                s.echo(format!("{}: 전개도 객체 {}개를 삽입했습니다.", self.pat.title, handles.len()));
                Ok(Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        pattern_entities(s, &self.pat, cursor).into_iter().map(|(k, _)| k).collect()
    }
}

impl Session {
    /// Start interactive placement of the pattern described by `params` (the `sheetmetal` JSON
    /// parameters without `at`): the pattern is computed now, follows the cursor and is inserted
    /// at the clicked point.
    pub fn start_sheetmetal_placement(&mut self, params: &Value) -> Result<()> {
        let shape_key =
            get(params, &["shape", "type", "kind"]).and_then(Value::as_str).ok_or_else(|| bad("sheetmetal", "`shape` 값이 필요합니다"))?;
        let shape = Shape::from_key(shape_key).ok_or_else(|| bad("sheetmetal", format!("알 수 없는 형상 `{shape_key}`")))?;
        let input = parse_input(shape, params).map_err(|m| bad("sheetmetal", m))?;
        let include_dims = finclude_dims(params).map_err(|m| bad("sheetmetal", m))?;
        let pat = input.compute_opts(include_dims).map_err(|m| bad("sheetmetal", m))?;
        let enabled = crate::find_command("sheetmetal").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("sheetmetal", enabled, Box::new(SheetMetalM { pat }))
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
