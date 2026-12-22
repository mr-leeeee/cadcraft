//! Compression coil spring design calculator (SPRING, Util ▸ Compression Spring...).
//!
//! A clean-room implementation of the standard compression-spring design formulas (KS B 2402
//! material presets, Wahl stress correction factor, spring index, spring rate, solid height,
//! pitch, load/deflection/stress at up to five compression lengths, buckling and allowable-stress
//! checks). No code or picture from any spreadsheet or other program was copied.
//!
//! Three errors found in reference spreadsheets are corrected here:
//! 1. phosphor bronze (`PBW`) shear modulus is 42.2 GPa (≈ 4,303 kgf/mm²), not 450;
//! 2. stainless spring wire (`STS304` in the old sheet = `SUS304-WPB`) uses G = 68.5 GPa
//!    (≈ 6,985 kgf/mm²), not 8,000 kgf/mm²;
//! 3. the Wahl stress correction factor `K`, the corrected torsional shear stress `τ`, the
//!    allowable-stress OK/NG verdict and the `L/D` buckling check are all computed here.
//!
//! Units: the calculation is done in SI (mm, N, MPa, GPa); `kgf`, `kgf/mm` and `kgf/mm²` are
//! shown alongside every value (`1 kgf = 9.80665 N`). [`SpringInput::compute`] is a pure
//! function returning a [`SpringResult`] with the numbers, verdict checks, summary rows and a
//! 1:1 side-view drawing (`SPRING_OUTLINE`, `SPRING_CENTER`, `SPRING_TEXT`).
//! [`Session::start_spring_placement`] places a computed drawing at a picked point.

use cadcraft_color::Color;
use cadcraft_doc::{EntityKind, HAlign, Handle, VAlign};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use super::sheetmetal::{Bounds2, format_number};
use super::{CommandSpec, bad, point_param};
use crate::cmd::draw::make_text;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// Spring side-view outline layer (continuous).
pub const LAYER_OUTLINE: &str = "SPRING_OUTLINE";
/// Centre line layer (red, CENTER linetype when the drawing has it).
pub const LAYER_CENTER: &str = "SPRING_CENTER";
/// Dimension and summary-table text layer (yellow).
pub const LAYER_TEXT: &str = "SPRING_TEXT";

/// Newtons in one kilogram-force.
pub const KGF_TO_N: f64 = 9.80665;
/// Most compression-length load steps the calculator accepts.
pub const MAX_STAGES: usize = 5;
/// Default load-step deflection fractions of the usable travel (L − Hs).
pub const DEFAULT_LEVELS: [f64; 5] = [0.15, 0.30, 0.45, 0.60, 0.75];
/// Largest effective / total turn count accepted (keeps the drawn coil list bounded).
pub const MAX_TURNS: f64 = 1000.0;

// ---------------------------------------------------------------------------------------------
// Material presets (KS B 2402 / KS D 3698 spring wire)
// ---------------------------------------------------------------------------------------------

/// Spring wire materials offered as presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// Piano wire class B (KS B 2402 SWP-B).
    SwpB,
    /// Piano wire class A (KS B 2402 SWP-A).
    SwpA,
    /// Hard-drawn spring steel wire (SWC).
    Swc,
    /// Stainless spring wire (SUS304-WPB; the old sheet's `STS304`).
    Sus304Wpb,
    /// Alloy spring steel SUP9 (heat treated).
    Sup9,
    /// Alloy spring steel SUP10 (heat treated).
    Sup10,
    /// Phosphor bronze wire (PBW).
    Pbw,
    /// User-entered shear modulus and tensile strength.
    Custom,
}

/// Every material, in dialog order.
pub const MATERIALS: [Material; 8] =
    [Material::SwpB, Material::SwpA, Material::Swc, Material::Sus304Wpb, Material::Sup9, Material::Sup10, Material::Pbw, Material::Custom];

/// SWP-B tensile strength by wire diameter (mm, MPa): Ø0.5→2550 … Ø6.0→1670, interpolated.
const SWPB_SIGMA_B: &[(f64, f64)] = &[(0.5, 2550.0), (1.0, 2250.0), (2.0, 2010.0), (3.2, 1860.0), (4.0, 1810.0), (5.0, 1760.0), (6.0, 1670.0)];

/// SUS304-WPB representative tensile strength by wire diameter (mm, MPa), interpolated.
const SUS304_SIGMA_B: &[(f64, f64)] = &[(0.5, 2150.0), (1.0, 1980.0), (2.0, 1850.0), (3.2, 1720.0), (4.0, 1660.0), (5.0, 1600.0), (6.0, 1540.0)];

/// Linear interpolation in a `(diameter, value)` table, clamped at both ends.
fn interp(table: &[(f64, f64)], d: f64) -> f64 {
    if !d.is_finite() {
        return f64::NAN;
    }
    let (first, last) = (table[0], table[table.len() - 1]);
    if d <= first.0 {
        return first.1;
    }
    if d >= last.0 {
        return last.1;
    }
    for w in table.windows(2) {
        if d >= w[0].0 && d <= w[1].0 {
            let t = (d - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    last.1
}

impl Material {
    /// The JSON `material` key.
    pub fn key(self) -> &'static str {
        match self {
            Material::SwpB => "swp_b",
            Material::SwpA => "swp_a",
            Material::Swc => "swc",
            Material::Sus304Wpb => "sus304_wpb",
            Material::Sup9 => "sup9",
            Material::Sup10 => "sup10",
            Material::Pbw => "pbw",
            Material::Custom => "custom",
        }
    }

    /// Parse a material key (common spellings and the old sheet's `STS304` included).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '\t'], "_");
        Some(match k.as_str() {
            "swp_b" | "swpb" | "swp" | "piano_b" | "피아노선" => Material::SwpB,
            "swp_a" | "swpa" | "piano_a" => Material::SwpA,
            "swc" | "hard_drawn" | "경강선" => Material::Swc,
            "sus304_wpb" | "sus304wpb" | "sus304" | "sts304" | "sts304_wpb" | "sts304wpb" | "스테인리스" => Material::Sus304Wpb,
            "sup9" => Material::Sup9,
            "sup10" => Material::Sup10,
            "pbw" | "phosphor_bronze" | "인청동" | "인청동선" => Material::Pbw,
            "custom" | "user" | "사용자지정" | "사용자_지정" => Material::Custom,
            _ => return None,
        })
    }

    /// The dialog label (Korean with the standard grade name).
    pub fn label(self) -> &'static str {
        match self {
            Material::SwpB => "SWP-B (피아노선 B종)",
            Material::SwpA => "SWP-A (피아노선 A종)",
            Material::Swc => "SWC (경강선)",
            Material::Sus304Wpb => "SUS304-WPB (스테인리스 스프링강선)",
            Material::Sup9 => "SUP9 (스프링강)",
            Material::Sup10 => "SUP10 (스프링강)",
            Material::Pbw => "PBW (인청동선)",
            Material::Custom => "사용자 지정",
        }
    }

    /// Preset shear modulus `G` in MPa (`None` for [`Material::Custom`]).
    pub fn g_mpa(self) -> Option<f64> {
        Some(match self {
            Material::SwpB | Material::SwpA | Material::Swc | Material::Sup9 | Material::Sup10 => 78_500.0,
            Material::Sus304Wpb => 68_500.0,
            Material::Pbw => 42_200.0,
            Material::Custom => return None,
        })
    }

    /// Preset tensile strength `σb` in MPa for wire diameter `d` (`None` for custom).
    pub fn sigma_b_mpa(self, d: f64) -> Option<f64> {
        Some(match self {
            Material::SwpB => interp(SWPB_SIGMA_B, d),
            Material::SwpA => 0.92 * interp(SWPB_SIGMA_B, d),
            Material::Swc => 0.88 * 0.92 * interp(SWPB_SIGMA_B, d),
            Material::Sus304Wpb => interp(SUS304_SIGMA_B, d),
            Material::Sup9 | Material::Sup10 => 1500.0,
            Material::Pbw => 750.0,
            Material::Custom => return None,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Stress condition and verdict
// ---------------------------------------------------------------------------------------------

/// Which allowable-stress rule applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StressMode {
    /// Static load: τ_allow = 0.45 σb.
    Static,
    /// Dynamic / repeated load: τ_allow = 0.30 σb.
    Dynamic,
    /// User-entered τ_allow.
    Custom,
}

impl StressMode {
    /// The JSON `stress_mode` key.
    pub fn key(self) -> &'static str {
        match self {
            StressMode::Static => "static",
            StressMode::Dynamic => "dynamic",
            StressMode::Custom => "custom",
        }
    }

    /// Parse a stress mode key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match k.as_str() {
            "static" | "정적" => StressMode::Static,
            "dynamic" | "repeated" | "cyclic" | "fatigue" | "동적" | "반복" => StressMode::Dynamic,
            "custom" | "manual" | "direct" | "직접" => StressMode::Custom,
            _ => return None,
        })
    }

    /// The dialog label.
    pub fn label(self) -> &'static str {
        match self {
            StressMode::Static => "정적 (τ_allow = 0.45 σb)",
            StressMode::Dynamic => "동적·반복 (τ_allow = 0.30 σb)",
            StressMode::Custom => "직접 입력 (τ_allow)",
        }
    }

    /// The default allowable-stress ratio of this mode (`None` for custom).
    pub fn default_ratio(self) -> Option<f64> {
        match self {
            StressMode::Static => Some(0.45),
            StressMode::Dynamic => Some(0.30),
            StressMode::Custom => None,
        }
    }
}

/// Design check verdict. Ordered `Ok < Warn < Ng` so `max` combines them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Within the recommended limits.
    Ok,
    /// Outside a recommended range or near a limit — review the message.
    Warn,
    /// Does not meet the limit (stress above the allowable stress).
    Ng,
}

impl Verdict {
    /// The JSON key (`ok`, `warn`, `ng`).
    pub fn key(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::Warn => "warn",
            Verdict::Ng => "ng",
        }
    }

    /// The badge label.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Ok => "OK",
            Verdict::Warn => "주의",
            Verdict::Ng => "NG",
        }
    }

    /// Parse a verdict key.
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "ok" => Verdict::Ok,
            "warn" | "warning" => Verdict::Warn,
            "ng" | "fail" | "error" => Verdict::Ng,
            _ => return None,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------------------------

/// Every input of one compression spring design.
#[derive(Clone, Debug, PartialEq)]
pub struct SpringInput {
    /// Selected material preset (reported; G and σb are the values below).
    pub material: Material,
    /// Wire diameter `d` (mm).
    pub d: f64,
    /// Mean coil diameter `D` (mm) — `D = D2 − d = D1 + d`.
    pub d_mean: f64,
    /// Effective (active) turns `Na` (> 0).
    pub n_active: f64,
    /// Total turns `Nt` (>= Na).
    pub n_total: f64,
    /// Free length `L` (mm).
    pub free_length: f64,
    /// Ground (flattened) ends.
    pub ground_ends: bool,
    /// Allowable-stress condition.
    pub stress_mode: StressMode,
    /// Allowable-stress ratio overriding the mode default (when `tau_allow_mpa` is `None`).
    pub stress_ratio: Option<f64>,
    /// Direct allowable shear stress in MPa (overrides the ratio when present).
    pub tau_allow_mpa: Option<f64>,
    /// Shear modulus `G` (MPa) — preset value or a user edit.
    pub g_mpa: f64,
    /// Tensile strength `σb` (MPa) — preset value or a user edit.
    pub sigma_b_mpa: f64,
    /// Compression lengths `B1..Bn` (mm), at most [`MAX_STAGES`]; empty = default steps.
    pub stages: Vec<f64>,
}

impl SpringInput {
    /// Input with the material's preset `G` and `σb(d)`, static condition and default load steps.
    pub fn with_preset(material: Material, d: f64, d_mean: f64, n_active: f64, n_total: f64, free_length: f64) -> Self {
        let g_mpa = material.g_mpa().unwrap_or(78_500.0);
        let sigma_b_mpa = material.sigma_b_mpa(d).unwrap_or(1500.0);
        SpringInput {
            material,
            d,
            d_mean,
            n_active,
            n_total,
            free_length,
            ground_ends: true,
            stress_mode: StressMode::Static,
            stress_ratio: None,
            tau_allow_mpa: None,
            g_mpa,
            sigma_b_mpa,
            stages: Vec::new(),
        }
    }

    /// The allowable torsional shear stress τ_allow in MPa: the direct value when given, else
    /// the ratio (or the mode's default ratio) times `σb`.
    pub fn allowable_tau(&self) -> f64 {
        if let Some(t) = self.tau_allow_mpa {
            return t;
        }
        let ratio = self.stress_ratio.or_else(|| self.stress_mode.default_ratio()).unwrap_or(0.45);
        ratio * self.sigma_b_mpa
    }
}

/// Default compression lengths `B1..B5` from the usable travel `L − Hs`: the deflection at
/// 15, 30, 45, 60 and 75 % of `L − Hs`. `None` when the geometry is not usable.
pub fn default_stage_lengths(d: f64, n_total: f64, free_length: f64) -> Option<Vec<f64>> {
    let solid = (n_total + 1.0) * d;
    let usable = free_length - solid;
    if !(d.is_finite() && n_total.is_finite() && free_length.is_finite()) || d <= 0.0 || n_total <= 0.0 || free_length <= 0.0 || usable <= 0.0 {
        return None;
    }
    Some(DEFAULT_LEVELS.iter().map(|f| free_length - f * usable).collect())
}

// ---------------------------------------------------------------------------------------------
// Result
// ---------------------------------------------------------------------------------------------

/// One compression-length load step's results.
#[derive(Clone, Debug, PartialEq)]
pub struct StageResult {
    /// 1-based stage number.
    pub index: usize,
    /// Compression length `B` (mm).
    pub length: f64,
    /// Deflection `δ = L − B` (mm).
    pub deflection: f64,
    /// Load `P` (N).
    pub load_n: f64,
    /// Load `P` (kgf).
    pub load_kgf: f64,
    /// Upper load tolerance +5 % (N).
    pub load_high_n: f64,
    /// Lower load tolerance −5 % (N).
    pub load_low_n: f64,
    /// Upper load tolerance +5 % (kgf).
    pub load_high_kgf: f64,
    /// Lower load tolerance −5 % (kgf).
    pub load_low_kgf: f64,
    /// Wahl-corrected torsional shear stress `τ` (MPa).
    pub shear_mpa: f64,
    /// The same stress in kgf/mm².
    pub shear_kgf_mm2: f64,
    /// `τ / τ_allow`.
    pub tau_over_allow: f64,
    /// `τ / σb`.
    pub tau_over_sigma: f64,
    /// Verdict of this stage.
    pub verdict: Verdict,
    /// Check messages of this stage.
    pub messages: Vec<String>,
}

/// One design check line (index, slenderness, each stage, solid height).
#[derive(Clone, Debug, PartialEq)]
pub struct SpringCheck {
    /// Stable key, e.g. `index`, `slenderness`, `stage1`, `solid`.
    pub id: String,
    /// Short label.
    pub label: String,
    /// Verdict.
    pub verdict: Verdict,
    /// Explanation with the numbers.
    pub message: String,
}

/// One row of the dialog's results table.
#[derive(Clone, Debug, PartialEq)]
pub struct SpringRow {
    /// Symbol, e.g. `k`.
    pub symbol: String,
    /// Label, e.g. `스프링 상수`.
    pub label: String,
    /// Value text with both units, e.g. `1.9625 N/mm (0.20012 kgf/mm)`.
    pub text: String,
}

/// A text placed on the spring drawing (height in mm).
#[derive(Clone, Debug, PartialEq)]
pub struct SpringText {
    /// Baseline-left point.
    pub at: Vec2,
    /// Text.
    pub text: String,
    /// Text height (mm).
    pub height: f64,
}

/// The 1:1 spring side view, its dimension helper lines and the summary text block.
#[derive(Clone, Debug, PartialEq)]
pub struct SpringDrawing {
    /// Polylines on `SPRING_OUTLINE`: silhouette, flat ends, coil strokes, dimension helpers.
    pub outline: Vec<Vec<Vec2>>,
    /// Polylines on `SPRING_CENTER`: the coil axis.
    pub centerlines: Vec<Vec<Vec2>>,
    /// Dimension labels beside the spring (`L`, `Hs`).
    pub labels: Vec<SpringText>,
    /// The summary table text block to the right of the spring.
    pub table: Vec<SpringText>,
    /// Bounding box of everything (spring, labels and table).
    pub bounds: Bounds2,
    /// Bounding box of the spring and its dimension labels (the dialog preview).
    pub preview_bounds: Bounds2,
}

impl SpringDrawing {
    /// Whether every coordinate, text height and bound is finite.
    pub fn check_finite(&self) -> std::result::Result<(), String> {
        let ok = |p: Vec2| p.is_finite();
        let pts_ok = self.outline.iter().chain(self.centerlines.iter()).all(|l| l.iter().all(|p| ok(*p)));
        let text_ok = self.labels.iter().chain(self.table.iter()).all(|t| ok(t.at) && t.height.is_finite() && t.height > 0.0);
        if pts_ok && text_ok && ok(self.bounds.min) && ok(self.bounds.max) && ok(self.preview_bounds.min) && ok(self.preview_bounds.max) {
            Ok(())
        } else {
            Err("계산 결과에 유효하지 않은 수치가 있습니다 (입력값을 확인하세요)".into())
        }
    }
}

/// The complete result of one compression spring calculation.
#[derive(Clone, Debug)]
pub struct SpringResult {
    /// Korean title.
    pub title: String,
    /// Selected material preset.
    pub material: Material,
    /// Material label.
    pub material_label: String,
    /// Wire diameter `d` (mm).
    pub d: f64,
    /// Outer diameter `D2 = D + d` (mm).
    pub d_outer: f64,
    /// Mean diameter `D` (mm).
    pub d_mean: f64,
    /// Inner diameter `D1 = D − d` (mm).
    pub d_inner: f64,
    /// Effective turns `Na`.
    pub n_active: f64,
    /// Total turns `Nt`.
    pub n_total: f64,
    /// Free length `L` (mm).
    pub free_length: f64,
    /// Ground ends.
    pub ground_ends: bool,
    /// Solid height `Hs = (Nt + 1) d` (mm).
    pub solid_height: f64,
    /// Solid height with ground ends `Nt · d` (mm), shown alongside.
    pub solid_height_ground: f64,
    /// Spring index `C = D / d`.
    pub index: f64,
    /// Wahl stress correction factor `K = (4C − 1)/(4C − 4) + 0.615/C`.
    pub wahl_k: f64,
    /// Spring rate `k` (N/mm).
    pub rate_n_mm: f64,
    /// Spring rate `k` (kgf/mm).
    pub rate_kgf_mm: f64,
    /// Pitch `p = (L − (Nt − Na) d) / Na` (mm).
    pub pitch: f64,
    /// Simple pitch `L / Na` (mm), for reference.
    pub pitch_simple: f64,
    /// Slenderness `L / D` (buckling check ≤ 4.0).
    pub slenderness: f64,
    /// Shear modulus `G` (MPa).
    pub g_mpa: f64,
    /// Tensile strength `σb` (MPa).
    pub sigma_b_mpa: f64,
    /// Allowable torsional shear stress `τ_allow` (MPa).
    pub tau_allow_mpa: f64,
    /// `τ_allow / σb`.
    pub stress_ratio: f64,
    /// Stress condition used.
    pub stress_mode: StressMode,
    /// Stress at the solid height `Hs` (MPa).
    pub tau_solid_mpa: f64,
    /// Load at the solid height (N).
    pub solid_load_n: f64,
    /// Deflection at the solid height (mm).
    pub solid_deflection: f64,
    /// Load steps.
    pub stages: Vec<StageResult>,
    /// Every design check.
    pub checks: Vec<SpringCheck>,
    /// Overall verdict (the worst check).
    pub verdict: Verdict,
    /// Remarks.
    pub notes: Vec<String>,
    /// Dialog result rows.
    pub rows: Vec<SpringRow>,
    /// The 1:1 drawing geometry and summary text block.
    pub drawing: SpringDrawing,
}

impl SpringResult {
    /// Stress at the solid height in kgf/mm².
    pub fn tau_solid_kgf_mm2(&self) -> f64 {
        self.tau_solid_mpa / KGF_TO_N
    }

    /// The dialog row named `symbol`.
    pub fn row(&self, symbol: &str) -> Option<&SpringRow> {
        self.rows.iter().find(|r| r.symbol == symbol)
    }
}

// ---------------------------------------------------------------------------------------------
// Calculation
// ---------------------------------------------------------------------------------------------

/// A finite number for an error message.
fn show(v: f64) -> String {
    if v.is_finite() { format_number(v) } else { format!("{v}") }
}

fn need_pos(v: f64, name: &str) -> std::result::Result<(), String> {
    if v.is_finite() && v > 0.0 { Ok(()) } else { Err(format!("{name}은(는) 0보다 큰 유한한 수여야 합니다 (입력: {})", show(v))) }
}

/// Compute the spring design. Every input is validated first; an invalid input returns `Err`
/// with a Korean message and no result is produced.
pub fn compute(inp: &SpringInput) -> std::result::Result<SpringResult, String> {
    need_pos(inp.d, "선경 d")?;
    need_pos(inp.d_mean, "평균지름 D")?;
    if inp.d_mean <= inp.d {
        return Err(format!("평균지름 D({})는 선경 d({})보다 커야 합니다 (스프링 지수 C > 1)", show(inp.d_mean), show(inp.d)));
    }
    need_pos(inp.n_active, "유효권수 Na")?;
    need_pos(inp.n_total, "총권수 Nt")?;
    if inp.n_total + 1e-9 < inp.n_active {
        return Err(format!("총권수 Nt({})는 유효권수 Na({}) 이상이어야 합니다", show(inp.n_total), show(inp.n_active)));
    }
    if inp.n_active > MAX_TURNS || inp.n_total > MAX_TURNS {
        return Err(format!("권수는 {MAX_TURNS} 이하여야 합니다 (Na={}, Nt={})", show(inp.n_active), show(inp.n_total)));
    }
    need_pos(inp.free_length, "자유장 L")?;
    need_pos(inp.g_mpa, "횡탄성계수 G")?;
    need_pos(inp.sigma_b_mpa, "인장강도 σb")?;
    let tau_allow = inp.allowable_tau();
    need_pos(tau_allow, "허용응력 τ_allow")?;

    let d = inp.d;
    let dm = inp.d_mean;
    let na = inp.n_active;
    let nt = inp.n_total;
    let l = inp.free_length;
    // Solid height: the calculation and primary display use the conservative (Nt+1)·d value
    // (the verified reference convention). For ground (flattened) ends the theoretical solid
    // height is Nt·d; it is carried alongside as `solid_height_ground` whenever `ground_ends`
    // is set, so the checked state and the shown values always agree.
    let solid = (nt + 1.0) * d;
    let solid_ground = nt * d;
    if l <= solid {
        return Err(format!("자유장 L({})은 밀착장 Hs({})보다 커야 합니다", show(l), show(solid)));
    }

    // Load steps: validate the given ones or generate the default steps.
    let stages_in: Vec<f64> = if inp.stages.is_empty() { default_stage_lengths(d, nt, l).unwrap_or_default() } else { inp.stages.clone() };
    if stages_in.len() > MAX_STAGES {
        return Err(format!("하중 단계는 최대 {MAX_STAGES}개까지입니다 (입력: {})", stages_in.len()));
    }
    for (i, b) in stages_in.iter().enumerate() {
        let k = i + 1;
        if !b.is_finite() {
            return Err(format!("{k}차 압축길이 B{k}이(가) 숫자가 아닙니다"));
        }
        if *b <= 0.0 {
            return Err(format!("{k}차 압축길이 B{k}은(는) 0보다 커야 합니다 (입력: {})", show(*b)));
        }
        if *b >= l {
            return Err(format!("{k}차 압축길이 B{k}({})는 자유장 L({})보다 작아야 합니다", show(*b), show(l)));
        }
    }

    let d_outer = dm + d;
    let d_inner = dm - d;
    let c = dm / d;
    let kw = (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c;
    let rate_n = inp.g_mpa * d.powi(4) / (8.0 * na * dm.powi(3));
    let rate_kgf = rate_n / KGF_TO_N;
    let pitch = (l - (nt - na) * d) / na;
    let pitch_simple = l / na;
    let slenderness = l / dm;
    let stress_ratio = tau_allow / inp.sigma_b_mpa;

    // Stress at the solid height.
    let solid_deflection = l - solid;
    let solid_load = rate_n * solid_deflection;
    let tau_solid = kw * 8.0 * dm * solid_load / (std::f64::consts::PI * d.powi(3));

    let shear = |p: f64| kw * 8.0 * dm * p / (std::f64::consts::PI * d.powi(3));

    let mut stages = Vec::with_capacity(stages_in.len());
    for (i, b) in stages_in.iter().enumerate() {
        let idx = i + 1;
        let deflection = l - b;
        let load_n = rate_n * deflection;
        let load_kgf = load_n / KGF_TO_N;
        let tau = shear(load_n);
        let tau_kgf = tau / KGF_TO_N;
        let over_allow = tau / tau_allow;
        let over_sigma = tau / inp.sigma_b_mpa;
        let mut verdict = Verdict::Ok;
        let mut messages = Vec::new();
        if *b < solid - 1e-9 {
            verdict = verdict.max(Verdict::Warn);
            messages.push(format!("B{idx}({})가 밀착장 Hs({})보다 작아 밀착 간섭", show(*b), show(solid)));
        }
        if tau > tau_allow * (1.0 + 1e-12) {
            verdict = Verdict::Ng;
            messages.push(format!("τ{idx} = {} MPa > 허용응력 {} MPa", show(tau), show(tau_allow)));
        }
        if over_sigma >= 0.3 {
            verdict = verdict.max(Verdict::Warn);
            messages.push(format!("τ{idx}/σb = {} (권장 < 0.3)", show(over_sigma)));
        }
        stages.push(StageResult {
            index: idx,
            length: *b,
            deflection,
            load_n,
            load_kgf,
            load_high_n: load_n * 1.05,
            load_low_n: load_n * 0.95,
            load_high_kgf: load_kgf * 1.05,
            load_low_kgf: load_kgf * 0.95,
            shear_mpa: tau,
            shear_kgf_mm2: tau_kgf,
            tau_over_allow: over_allow,
            tau_over_sigma: over_sigma,
            verdict,
            messages,
        });
    }

    // Design checks.
    let mut checks: Vec<SpringCheck> = Vec::new();
    let index_v = if (4.0..=22.0).contains(&c) { Verdict::Ok } else { Verdict::Warn };
    checks.push(SpringCheck {
        id: "index".into(),
        label: "스프링 지수 C".into(),
        verdict: index_v,
        message: if index_v == Verdict::Ok {
            format!("C = {} (권장 4~22) — OK", show(c))
        } else {
            format!("C = {} (권장 4~22 벗어남)", show(c))
        },
    });
    let slender_v = if slenderness <= 4.0 { Verdict::Ok } else { Verdict::Warn };
    checks.push(SpringCheck {
        id: "slenderness".into(),
        label: "세장비 L/D".into(),
        verdict: slender_v,
        message: if slender_v == Verdict::Ok {
            format!("L/D = {} (권장 ≤ 4.0) — OK", show(slenderness))
        } else {
            format!("L/D = {} > 4.0 — 좌굴 주의", show(slenderness))
        },
    });
    for st in &stages {
        let mut msg = format!(
            "B={} δ={} P={} N ({} kgf) τ={} MPa / 허용 {} MPa ({}%)",
            show(st.length),
            show(st.deflection),
            show(st.load_n),
            show(st.load_kgf),
            show(st.shear_mpa),
            show(tau_allow),
            show(st.tau_over_allow * 100.0)
        );
        if !st.messages.is_empty() {
            msg.push_str(" · ");
            msg.push_str(&st.messages.join(" · "));
        }
        checks.push(SpringCheck { id: format!("stage{}", st.index), label: format!("{}차 하중", st.index), verdict: st.verdict, message: msg });
    }
    let solid_v = if tau_solid > tau_allow * (1.0 + 1e-12) { Verdict::Warn } else { Verdict::Ok };
    checks.push(SpringCheck {
        id: "solid".into(),
        label: "밀착 시 응력".into(),
        verdict: solid_v,
        message: if solid_v == Verdict::Ok {
            format!("Hs={} τ_solid={} MPa ≤ 허용 {} MPa — OK", show(solid), show(tau_solid), show(tau_allow))
        } else {
            format!("Hs={} τ_solid={} MPa > 허용 {} MPa — 밀착 사용 주의", show(solid), show(tau_solid), show(tau_allow))
        },
    });
    let verdict = checks.iter().map(|c| c.verdict).max().unwrap_or(Verdict::Ok);

    let notes = vec![
        "허용응력은 재질 프리셋의 σb에 정적 0.45 / 동적·반복 0.30을 적용한 참고값입니다. 실제 설계에서는 재료 규격·열처리·사용 조건을 확인하세요."
            .into(),
        "밀착장 Hs는 보수적으로 (Nt+1)·d 기준으로 계산·표시하며, 양단 연마(ground) 시 이론 밀착장은 Nt·d입니다(참고값을 함께 표시).".into(),
        "하중 공차는 ±5%입니다. τ는 Wahl 응력수정계수 K를 적용한 비틀림 전단응력입니다.".into(),
    ];

    let rows = build_rows(
        inp,
        d,
        d_outer,
        dm,
        d_inner,
        na,
        nt,
        l,
        solid,
        solid_ground,
        c,
        kw,
        rate_n,
        rate_kgf,
        pitch,
        pitch_simple,
        slenderness,
        tau_allow,
        stress_ratio,
        tau_solid,
    );

    let mut res = SpringResult {
        title: "압축코일스프링 설계·계산".into(),
        material: inp.material,
        material_label: inp.material.label().into(),
        d,
        d_outer,
        d_mean: dm,
        d_inner,
        n_active: na,
        n_total: nt,
        free_length: l,
        ground_ends: inp.ground_ends,
        solid_height: solid,
        solid_height_ground: solid_ground,
        index: c,
        wahl_k: kw,
        rate_n_mm: rate_n,
        rate_kgf_mm: rate_kgf,
        pitch,
        pitch_simple,
        slenderness,
        g_mpa: inp.g_mpa,
        sigma_b_mpa: inp.sigma_b_mpa,
        tau_allow_mpa: tau_allow,
        stress_ratio,
        stress_mode: inp.stress_mode,
        tau_solid_mpa: tau_solid,
        solid_load_n: solid_load,
        solid_deflection,
        stages,
        checks,
        verdict,
        notes,
        rows,
        drawing: SpringDrawing {
            outline: Vec::new(),
            centerlines: Vec::new(),
            labels: Vec::new(),
            table: Vec::new(),
            bounds: Bounds2 { min: Vec2::ZERO, max: Vec2::ZERO },
            preview_bounds: Bounds2 { min: Vec2::ZERO, max: Vec2::ZERO },
        },
    };

    // Reject any non-finite result before it reaches the drawing.
    let all_finite = [
        res.d,
        res.d_outer,
        res.d_mean,
        res.d_inner,
        res.solid_height,
        res.solid_height_ground,
        res.index,
        res.wahl_k,
        res.rate_n_mm,
        res.pitch,
        res.pitch_simple,
        res.slenderness,
        res.tau_allow_mpa,
        res.tau_solid_mpa,
        res.solid_load_n,
    ]
    .iter()
    .all(|v| v.is_finite())
        && res.stages.iter().all(|s| {
            [s.deflection, s.load_n, s.load_kgf, s.shear_mpa, s.shear_kgf_mm2, s.tau_over_allow, s.tau_over_sigma].iter().all(|v| v.is_finite())
        });
    if !all_finite {
        return Err("계산 결과에 유효하지 않은 수치가 있습니다 (입력값을 확인하세요)".into());
    }

    res.drawing = build_drawing(&res);
    res.drawing.check_finite()?;
    Ok(res)
}

#[allow(clippy::too_many_arguments)]
fn build_rows(
    inp: &SpringInput,
    d: f64,
    d_outer: f64,
    d_mean: f64,
    d_inner: f64,
    n_active: f64,
    n_total: f64,
    free_length: f64,
    solid: f64,
    solid_ground: f64,
    index: f64,
    wahl_k: f64,
    rate_n: f64,
    rate_kgf: f64,
    pitch: f64,
    pitch_simple: f64,
    slenderness: f64,
    tau_allow: f64,
    stress_ratio: f64,
    tau_solid: f64,
) -> Vec<SpringRow> {
    let row = |symbol: &str, label: &str, text: String| SpringRow { symbol: symbol.into(), label: label.into(), text };
    vec![
        row("material", "재질", inp.material.label().to_string()),
        row("d", "선경 d", format!("{} mm", format_number(d))),
        row("D2", "외경 D2", format!("{} mm", format_number(d_outer))),
        row("D", "평균지름 D", format!("{} mm", format_number(d_mean))),
        row("D1", "내경 D1", format!("{} mm", format_number(d_inner))),
        row("Na", "유효권수 Na", format_number(n_active)),
        row("Nt", "총권수 Nt", format_number(n_total)),
        row("L", "자유장 L", format!("{} mm", format_number(free_length))),
        row("Hs", "밀착장 Hs (보수적 (Nt+1)·d)", format!("{} mm  (연마 Nt·d = {} mm)", format_number(solid), format_number(solid_ground))),
        row("p", "피치 p", format!("{} mm  (L/Na = {} mm)", format_number(pitch), format_number(pitch_simple))),
        row("C", "스프링 지수 C", format!("{}  (권장 4~22)", format_number(index))),
        row("K", "Wahl 응력수정계수 K", format_number(wahl_k)),
        row("LD", "세장비 L/D", format!("{}  (권장 ≤ 4.0)", format_number(slenderness))),
        row("k", "스프링 상수 k", format!("{} N/mm  ({} kgf/mm)", format_number(rate_n), format_number(rate_kgf))),
        row("G", "횡탄성계수 G", format!("{} GPa  ({} kgf/mm²)", format_number(inp.g_mpa / 1000.0), format_number(inp.g_mpa / KGF_TO_N))),
        row("sb", "인장강도 σb", format!("{} MPa  ({} kgf/mm²)", format_number(inp.sigma_b_mpa), format_number(inp.sigma_b_mpa / KGF_TO_N))),
        row(
            "tau_allow",
            "허용응력 τ_allow",
            format!("{} MPa  ({} kgf/mm², {} σb)", format_number(tau_allow), format_number(tau_allow / KGF_TO_N), format_number(stress_ratio)),
        ),
        row("tau_solid", "밀착 시 응력 τ_solid", format!("{} MPa  ({} kgf/mm²)", format_number(tau_solid), format_number(tau_solid / KGF_TO_N))),
    ]
}

// ---------------------------------------------------------------------------------------------
// 1:1 side-view drawing
// ---------------------------------------------------------------------------------------------

/// Estimated text width in mm for left-aligned CAD text of height `h`.
fn text_width(text: &str, h: f64) -> f64 {
    text.chars().map(|c| if c.is_ascii() { 0.62 } else { 1.0 }).sum::<f64>() * h
}

/// Bounding box accumulator.
struct Bb {
    min: Vec2,
    max: Vec2,
    any: bool,
}

impl Bb {
    fn new() -> Self {
        Bb { min: Vec2::new(f64::INFINITY, f64::INFINITY), max: Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY), any: false }
    }

    fn add(&mut self, p: Vec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
        self.any = true;
    }

    fn add_line(&mut self, line: &[Vec2]) {
        for p in line {
            self.add(*p);
        }
    }

    fn add_text(&mut self, t: &SpringText) {
        let w = text_width(&t.text, t.height);
        self.add(t.at);
        self.add(t.at + Vec2::new(w, t.height));
    }

    fn bounds(&self) -> Bounds2 {
        Bounds2 { min: self.min, max: self.max }
    }
}

/// Build the 1:1 side view: outer silhouette with slanted coil strokes and flat ends, the
/// centre line, `L` and `Hs` dimension helpers, and the summary table to the right.
fn build_drawing(res: &SpringResult) -> SpringDrawing {
    let d = res.d;
    let d2 = res.d_outer;
    let dm = res.d_mean;
    let l = res.free_length;
    let hs = res.solid_height;
    let half = d2 / 2.0;
    let gap = (0.08 * d2).max(3.0);
    let text_h = (0.032 * l).clamp(1.8, 4.0);
    let title_h = text_h * 1.3;
    let dead = d;
    let y_bot = dead;
    let y_top = l - dead;

    let mut outline: Vec<Vec<Vec2>> = Vec::new();
    let mut centerlines: Vec<Vec<Vec2>> = Vec::new();
    let mut labels: Vec<SpringText> = Vec::new();
    let mut table: Vec<SpringText> = Vec::new();

    // Silhouette.
    outline.push(vec![Vec2::new(-half, 0.0), Vec2::new(-half, l)]);
    outline.push(vec![Vec2::new(half, 0.0), Vec2::new(half, l)]);
    outline.push(vec![Vec2::new(-half, 0.0), Vec2::new(half, 0.0)]);
    outline.push(vec![Vec2::new(-half, l), Vec2::new(half, l)]);
    if res.ground_ends {
        outline.push(vec![Vec2::new(-half, dead), Vec2::new(half, dead)]);
        outline.push(vec![Vec2::new(-half, l - dead), Vec2::new(half, l - dead)]);
    }

    // Slanted coil strokes: a zigzag between the mean-radius sides with its wire-thickness
    // edge d below (two parallel strokes per half turn).
    if y_top > y_bot {
        let segs = (2.0 * res.n_active).round().clamp(2.0, 2.0 * MAX_TURNS) as usize;
        let rise = (y_top - y_bot) / segs as f64;
        let mut upper = Vec::with_capacity(segs + 1);
        let mut lower = Vec::with_capacity(segs + 1);
        for k in 0..=segs {
            let x = if k % 2 == 0 { -dm / 2.0 } else { dm / 2.0 };
            let y = y_bot + rise * k as f64;
            upper.push(Vec2::new(x, y));
            lower.push(Vec2::new(x, (y - d).max(0.0)));
        }
        outline.push(upper);
        outline.push(lower);
    }

    // Centre axis.
    let ext = (0.08 * l).clamp(2.5, 8.0);
    centerlines.push(vec![Vec2::new(0.0, -ext), Vec2::new(0.0, l + ext)]);

    // Free length L dimension on the left.
    let x_l = -half - gap;
    outline.push(vec![Vec2::new(-half, 0.0), Vec2::new(x_l - 0.8, 0.0)]);
    outline.push(vec![Vec2::new(-half, l), Vec2::new(x_l - 0.8, l)]);
    outline.push(vec![Vec2::new(x_l, 0.0), Vec2::new(x_l, l)]);
    outline.push(vec![Vec2::new(x_l - 0.7, -0.7), Vec2::new(x_l + 0.7, 0.7)]);
    outline.push(vec![Vec2::new(x_l - 0.7, l - 0.7), Vec2::new(x_l + 0.7, l + 0.7)]);
    let l_text = format!("L={}", format_number(l));
    let w_l = text_width(&l_text, text_h);
    labels.push(SpringText { at: Vec2::new(x_l - 0.8 - w_l, l * 0.5 - text_h * 0.4), text: l_text, height: text_h });

    // Solid height Hs dimension on the right.
    let x_h = half + gap;
    outline.push(vec![Vec2::new(half, 0.0), Vec2::new(x_h + 0.8, 0.0)]);
    outline.push(vec![Vec2::new(half, hs), Vec2::new(x_h + 0.8, hs)]);
    outline.push(vec![Vec2::new(x_h, 0.0), Vec2::new(x_h, hs)]);
    outline.push(vec![Vec2::new(x_h - 0.7, -0.7), Vec2::new(x_h + 0.7, 0.7)]);
    outline.push(vec![Vec2::new(x_h - 0.7, hs - 0.7), Vec2::new(x_h + 0.7, hs + 0.7)]);
    let hs_text = if res.ground_ends {
        format!("Hs={} (연마 {})", format_number(hs), format_number(res.solid_height_ground))
    } else {
        format!("Hs={}", format_number(hs))
    };
    let w_hs = text_width(&hs_text, text_h);
    labels.push(SpringText { at: Vec2::new(x_h + 0.8, hs * 0.5 - text_h * 0.4), text: hs_text, height: text_h });

    // Summary table to the right of the dimensions.
    let x0 = x_h + 0.8 + w_hs + text_h * 2.0;
    let mut y = l;
    let mut line = |text: String, h: f64| {
        table.push(SpringText { at: Vec2::new(x0, y), text, height: h });
        y -= h * 1.7;
    };
    line("압축코일스프링 설계 (KS B 2402 / Wahl)".into(), title_h);
    line(
        format!("재질: {}  G={} GPa ({} kgf/mm²)", res.material_label, format_number(res.g_mpa / 1000.0), format_number(res.g_mpa / KGF_TO_N)),
        text_h,
    );
    line(
        format!("선경 d={}  외경 D2={}  평균 D={}  내경 D1={}", format_number(d), format_number(d2), format_number(dm), format_number(res.d_inner)),
        text_h,
    );
    line(format!("유효권수 Na={}  총권수 Nt={}  자유장 L={}", format_number(res.n_active), format_number(res.n_total), format_number(l)), text_h);
    line(
        format!(
            "밀착장 Hs={} (보수적 (Nt+1)·d; 연마 Nt·d={})  피치 p={} (L/Na={})",
            format_number(hs),
            format_number(res.solid_height_ground),
            format_number(res.pitch),
            format_number(res.pitch_simple)
        ),
        text_h,
    );
    line(format!("스프링 지수 C={}  Wahl K={}  L/D={}", format_number(res.index), format_number(res.wahl_k), format_number(res.slenderness)), text_h);
    line(format!("스프링상수 k={} N/mm ({} kgf/mm)", format_number(res.rate_n_mm), format_number(res.rate_kgf_mm)), text_h);
    line(
        format!(
            "σb={} MPa ({} kgf/mm²)  τ_allow={} MPa ({} σb)",
            format_number(res.sigma_b_mpa),
            format_number(res.sigma_b_mpa / KGF_TO_N),
            format_number(res.tau_allow_mpa),
            format_number(res.stress_ratio)
        ),
        text_h,
    );
    line("---- 하중 단계 (±5%) ----".into(), text_h);
    for st in &res.stages {
        line(
            format!(
                "{}차: B={} δ={} P={} N ({} kgf) τ={} MPa {}",
                st.index,
                format_number(st.length),
                format_number(st.deflection),
                format_number(st.load_n),
                format_number(st.load_kgf),
                format_number(st.shear_mpa),
                st.verdict.label()
            ),
            text_h,
        );
    }
    line(
        format!(
            "밀착: Hs={} δ={} P={} N  τ_solid={} MPa {}",
            format_number(hs),
            format_number(res.solid_deflection),
            format_number(res.solid_load_n),
            format_number(res.tau_solid_mpa),
            res.checks.iter().find(|c| c.id == "solid").map_or("OK", |c| c.verdict.label())
        ),
        text_h,
    );
    line(format!("종합 판정: {}", res.verdict.label()), title_h * 0.9);

    // Bounds: preview covers the spring and its dimension labels; the full bounds add the table.
    let mut pb = Bb::new();
    for line in &outline {
        pb.add_line(line);
    }
    for line in &centerlines {
        pb.add_line(line);
    }
    for t in &labels {
        pb.add_text(t);
    }
    let mut bb = Bb::new();
    for line in &outline {
        bb.add_line(line);
    }
    for line in &centerlines {
        bb.add_line(line);
    }
    for t in labels.iter().chain(table.iter()) {
        bb.add_text(t);
    }
    SpringDrawing { outline, centerlines, labels, table, bounds: bb.bounds(), preview_bounds: pb.bounds() }
}

// ---------------------------------------------------------------------------------------------
// Drawing insertion
// ---------------------------------------------------------------------------------------------

/// Create the three Spring layers when the drawing has none of them: `SPRING_OUTLINE`
/// (continuous), `SPRING_CENTER` (red, CENTER when available) and `SPRING_TEXT` (yellow).
fn ensure_layers(s: &mut Session) -> Result<()> {
    let d = s.doc()?;
    let need_center = d.linetype("CENTER").is_none();
    if need_center {
        let scaled = cadcraft_doc::library::standard_linetypes_for(d).into_iter().find(|lt| lt.name.eq_ignore_ascii_case("CENTER"));
        if let Some(lt) = scaled {
            let d = s.doc_mut()?;
            d.linetypes.push(lt);
        }
    }
    let d = s.doc_mut()?;
    let center = d.linetype("CENTER").is_some();
    if d.layer(LAYER_OUTLINE).is_none() {
        d.ensure_layer(LAYER_OUTLINE);
        if let Some(l) = d.layer_mut(LAYER_OUTLINE) {
            l.color = Color::Index(7);
            l.linetype = "Continuous".into();
        }
    }
    if d.layer(LAYER_CENTER).is_none() {
        d.ensure_layer(LAYER_CENTER);
        if let Some(l) = d.layer_mut(LAYER_CENTER) {
            l.color = Color::Index(1);
            l.linetype = if center { "CENTER".into() } else { "Continuous".into() };
        }
    }
    if d.layer(LAYER_TEXT).is_none() {
        d.ensure_layer(LAYER_TEXT);
        if let Some(l) = d.layer_mut(LAYER_TEXT) {
            l.color = Color::Index(2);
            l.linetype = "Continuous".into();
        }
    }
    Ok(())
}

fn poly_kind(points: &[Vec2], at: Vec2) -> EntityKind {
    let vs: Vec<PolyVertex> = points.iter().map(|p| PolyVertex::new(*p + at)).collect();
    EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vs, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false })
}

/// Translate the spring drawing into entities tagged with the layer each one goes on.
fn spring_entities(s: &Session, draw: &SpringDrawing, at: Vec2) -> Vec<(EntityKind, &'static str)> {
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let mut out: Vec<(EntityKind, &'static str)> = Vec::new();
    for t in draw.labels.iter().chain(draw.table.iter()) {
        let text = make_text(s, &style, t.at + at, &t.text, t.height, 0.0, (HAlign::Left, VAlign::Baseline));
        out.push((text, LAYER_TEXT));
    }
    for line in &draw.outline {
        if line.len() >= 2 {
            out.push((poly_kind(line, at), LAYER_OUTLINE));
        }
    }
    for line in &draw.centerlines {
        if line.len() >= 2 {
            out.push((poly_kind(line, at), LAYER_CENTER));
        }
    }
    out
}

/// Insert the spring side view on the three Spring layers, translated by `at`.
pub fn insert_spring(s: &mut Session, res: &SpringResult, at: Vec2) -> Result<Vec<Handle>> {
    ensure_layers(s)?;
    let entities = spring_entities(s, &res.drawing, at);
    let mut handles = Vec::with_capacity(entities.len());
    for (kind, layer) in entities {
        handles.push(s.add_entity_on(kind, Some(layer))?);
    }
    Ok(handles)
}

// ---------------------------------------------------------------------------------------------
// JSON parameters
// ---------------------------------------------------------------------------------------------

fn get<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| p.get(*k)).filter(|v| !v.is_null())
}

fn fopt(p: &Value, keys: &[&str], name: &str) -> std::result::Result<Option<f64>, String> {
    match get(p, keys) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| format!("`{name}`은(는) 숫자여야 합니다")),
    }
}

fn freq(p: &Value, keys: &[&str], name: &str) -> std::result::Result<f64, String> {
    fopt(p, keys, name)?.ok_or_else(|| format!("`{name}` 값이 필요합니다"))
}

/// Parse the `spring` command's JSON parameters into a [`SpringInput`].
pub fn parse_input(p: &Value) -> std::result::Result<SpringInput, String> {
    let material = match get(p, &["material", "mat"]) {
        None => Material::SwpB,
        Some(v) => v
            .as_str()
            .and_then(Material::from_key)
            .ok_or_else(|| format!("알 수 없는 재질 `{v}`: swp_b, swp_a, swc, sus304_wpb, sup9, sup10, pbw, custom"))?,
    };
    let d = freq(p, &["d", "wire", "wire_d", "wire_diameter"], "d")?;
    let d_mean = if let Some(dm) = fopt(p, &["D", "d_mean", "mean_d", "mean", "dm"], "D")? {
        dm
    } else if let Some(d2) = fopt(p, &["D2", "outer_d", "outer", "od"], "D2")? {
        d2 - d
    } else if let Some(d1) = fopt(p, &["D1", "inner_d", "inner", "id"], "D1")? {
        d1 + d
    } else {
        return Err("`D` (평균지름) 또는 `D2` (외경), `D1` (내경) 중 하나가 필요합니다".into());
    };
    let na = freq(p, &["Na", "na", "n_active", "active"], "Na")?;
    let nt = fopt(p, &["Nt", "nt", "n_total", "total"], "Nt")?.unwrap_or(na);
    let free_length = freq(p, &["L", "l", "free_length", "free", "length"], "L")?;
    let ground_ends = match get(p, &["ground_ends", "ground", "grounded"]) {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| "`ground_ends`은(는) true/false여야 합니다".to_string())?,
    };
    let stress_mode = match get(p, &["stress_mode", "mode"]) {
        None => StressMode::Static,
        Some(v) => v.as_str().and_then(StressMode::from_key).ok_or_else(|| format!("알 수 없는 허용응력 조건 `{v}`: static, dynamic, custom"))?,
    };
    let stress_ratio = fopt(p, &["stress_ratio", "ratio"], "stress_ratio")?;
    let tau_allow = match fopt(p, &["tau_allow_mpa", "tau_allow", "allow_mpa"], "tau_allow")? {
        Some(t) => Some(t),
        None => fopt(p, &["tau_allow_kgf", "allow_kgf"], "tau_allow_kgf")?.map(|t| t * KGF_TO_N),
    };
    let g_mpa = if let Some(g) = fopt(p, &["G", "g", "g_gpa"], "G")? {
        g * 1000.0
    } else if let Some(g) = fopt(p, &["G_mpa", "g_mpa"], "G_mpa")? {
        g
    } else {
        material.g_mpa().ok_or_else(|| "사용자 지정 재질에는 `G` (GPa) 또는 `G_mpa` (MPa)가 필요합니다".to_string())?
    };
    let sigma_b = if let Some(sb) = fopt(p, &["sigma_b", "sigma_b_mpa", "sigb", "sigmaB", "sb"], "sigma_b")? {
        sb
    } else if let Some(sb_kgf) = fopt(p, &["sigma_b_kgf", "sigb_kgf"], "sigma_b_kgf")? {
        sb_kgf * KGF_TO_N
    } else {
        material.sigma_b_mpa(d).ok_or_else(|| "사용자 지정 재질에는 `sigma_b` (MPa)가 필요합니다".to_string())?
    };

    // Load steps: an array (`B`, `stages`) or individual keys B1..B5.
    let mut stages: Vec<f64> = Vec::new();
    if let Some(v) = get(p, &["B", "stages", "compression", "compression_lengths"]) {
        let arr = v.as_array().ok_or_else(|| "`B`은(는) 숫자 배열이어야 합니다".to_string())?;
        for (i, item) in arr.iter().enumerate() {
            let x = item.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("`B`의 {}번째 값이 숫자가 아닙니다", i + 1))?;
            stages.push(x);
        }
    } else {
        for i in 1..=MAX_STAGES {
            let hi = format!("B{i}");
            let lo = format!("b{i}");
            if let Some(x) = fopt(p, &[hi.as_str(), lo.as_str()], &hi)? {
                stages.push(x);
            } else {
                break;
            }
        }
    }

    Ok(SpringInput {
        material,
        d,
        d_mean,
        n_active: na,
        n_total: nt,
        free_length,
        ground_ends,
        stress_mode,
        stress_ratio,
        tau_allow_mpa: tau_allow,
        g_mpa,
        sigma_b_mpa: sigma_b,
        stages,
    })
}

// ---------------------------------------------------------------------------------------------
// Command
// ---------------------------------------------------------------------------------------------

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("spring", "Compression Spring...", run)
            .menu(&["Util", "Compression Spring..."])
            .alias(&["cspring"])
            .params(
                "{material?: swp_b|swp_a|swc|sus304_wpb|sup9|sup10|pbw|custom (default swp_b), d: wire diameter (mm), D?: mean diameter (mm) or D2?: outer / D1?: inner, Na: effective turns, Nt?: total turns (default Na), L: free length (mm), ground_ends?: true, stress_mode?: static|dynamic|custom, stress_ratio?: ratio, tau_allow?: MPa, G?: GPa, sigma_b?: MPa, B?: [B1..B5] compression lengths (mm), at?: [x, y]} → {title, material, d, D, D2, D1, Na, Nt, L, Hs, p, C, wahlK, k_Nmm, k_kgfmm, verdict: ok|warn|ng, checks: [{id, label, verdict, message}], stages: [{index, B, delta, P_N, P_kgf, P_high_N, P_low_N, tau_MPa, tau_kgfmm2, verdict}], tauSolid_MPa, summary: [{symbol, label, text}], notes, bounds, handles}: inserts the 1:1 spring side view with its summary table on SPRING_OUTLINE, SPRING_CENTER and SPRING_TEXT; without parameters the app opens the Compression Spring dialog",
            ),
    ]
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let input = parse_input(p).map_err(|m| bad("spring", m))?;
    let res = compute(&input).map_err(|m| bad("spring", m))?;
    let at = match p.get("at") {
        None | Some(Value::Null) => Vec2::ZERO,
        Some(_) => point_param(p, "at").ok_or_else(|| bad("spring", "`at`은(는) [x, y] 좌표여야 합니다"))?,
    };
    let handles = insert_spring(s, &res, at)?;
    s.echo(format!("{}: 객체 {}개를 삽입했습니다 (종합 판정 {}).", res.title, handles.len(), res.verdict.label()));
    Ok(result_json(&res, &handles))
}

fn result_json(res: &SpringResult, handles: &[Handle]) -> Value {
    let stages: Vec<Value> = res
        .stages
        .iter()
        .map(|st| {
            json!({
                "index": st.index,
                "B": st.length,
                "delta": st.deflection,
                "P_N": st.load_n,
                "P_kgf": st.load_kgf,
                "P_high_N": st.load_high_n,
                "P_low_N": st.load_low_n,
                "P_high_kgf": st.load_high_kgf,
                "P_low_kgf": st.load_low_kgf,
                "tau_MPa": st.shear_mpa,
                "tau_kgfmm2": st.shear_kgf_mm2,
                "tauOverAllow": st.tau_over_allow,
                "tauOverSigma": st.tau_over_sigma,
                "verdict": st.verdict.key(),
                "messages": st.messages,
            })
        })
        .collect();
    let checks: Vec<Value> =
        res.checks.iter().map(|c| json!({ "id": c.id, "label": c.label, "verdict": c.verdict.key(), "message": c.message })).collect();
    let summary: Vec<Value> = res.rows.iter().map(|r| json!({ "symbol": r.symbol, "label": r.label, "text": r.text })).collect();
    let mut obj = serde_json::Map::new();
    let mut put = |k: &str, v: Value| {
        obj.insert(k.into(), v);
    };
    put("title", json!(res.title));
    put("material", json!(res.material.key()));
    put("materialLabel", json!(res.material_label));
    put("d", json!(res.d));
    put("D", json!(res.d_mean));
    put("D2", json!(res.d_outer));
    put("D1", json!(res.d_inner));
    put("Na", json!(res.n_active));
    put("Nt", json!(res.n_total));
    put("L", json!(res.free_length));
    put("groundEnds", json!(res.ground_ends));
    put("Hs", json!(res.solid_height));
    put("HsGround", json!(res.solid_height_ground));
    put("p", json!(res.pitch));
    put("pSimple", json!(res.pitch_simple));
    put("C", json!(res.index));
    put("wahlK", json!(res.wahl_k));
    put("slenderness", json!(res.slenderness));
    put("k_Nmm", json!(res.rate_n_mm));
    put("k_kgfmm", json!(res.rate_kgf_mm));
    put("G_MPa", json!(res.g_mpa));
    put("G_GPa", json!(res.g_mpa / 1000.0));
    put("G_kgfmm2", json!(res.g_mpa / KGF_TO_N));
    put("sigmaB_MPa", json!(res.sigma_b_mpa));
    put("sigmaB_kgfmm2", json!(res.sigma_b_mpa / KGF_TO_N));
    put("tauAllow_MPa", json!(res.tau_allow_mpa));
    put("tauAllow_kgfmm2", json!(res.tau_allow_mpa / KGF_TO_N));
    put("stressMode", json!(res.stress_mode.key()));
    put("stressRatio", json!(res.stress_ratio));
    put("tauSolid_MPa", json!(res.tau_solid_mpa));
    put("tauSolid_kgfmm2", json!(res.tau_solid_kgf_mm2()));
    put("solidLoad_N", json!(res.solid_load_n));
    put("solidDeflection", json!(res.solid_deflection));
    put("stages", json!(stages));
    put("verdict", json!(res.verdict.key()));
    put("verdictLabel", json!(res.verdict.label()));
    put("checks", json!(checks));
    put("summary", json!(summary));
    put("notes", json!(res.notes));
    put(
        "counts",
        json!({
            "outline": res.drawing.outline.len(),
            "center": res.drawing.centerlines.len(),
            "text": res.drawing.labels.len() + res.drawing.table.len(),
        }),
    );
    put("bounds", json!([res.drawing.bounds.min.x, res.drawing.bounds.min.y, res.drawing.bounds.max.x, res.drawing.bounds.max.y]));
    put("handles", json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(obj)
}

// ---------------------------------------------------------------------------------------------
// Interactive placement (dialog's "Pick Point on Canvas")
// ---------------------------------------------------------------------------------------------

/// Interactive placement of a computed spring: the drawing follows the cursor and is inserted
/// on the next click (Esc cancels).
struct SpringM {
    res: SpringResult,
}

impl Interactive for SpringM {
    fn name(&self) -> &'static str {
        "SPRING"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify insertion point", Accept::POINT)
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            Input::Point(p) => {
                let handles = insert_spring(s, &self.res, p)?;
                s.echo(format!("{}: 객체 {}개를 삽입했습니다 (종합 판정 {}).", self.res.title, handles.len(), self.res.verdict.label()));
                Ok(Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        spring_entities(s, &self.res.drawing, cursor).into_iter().map(|(k, _)| k).collect()
    }
}

impl Session {
    /// Start interactive placement of the spring described by `params` (the `spring` JSON
    /// parameters without `at`): the drawing is computed now, follows the cursor and is placed
    /// at the clicked point.
    pub fn start_spring_placement(&mut self, params: &Value) -> Result<()> {
        let input = parse_input(params).map_err(|m| bad("spring", m))?;
        let res = compute(&input).map_err(|m| bad("spring", m))?;
        let enabled = crate::find_command("spring").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("spring", enabled, Box::new(SpringM { res }))
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
