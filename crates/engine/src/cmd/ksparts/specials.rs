//! KS 특수 볼트·너트 (3차 패치): 접시머리볼트, 둥근머리볼트, 무두볼트, 전산볼트, 아이볼트,
//! 앵커볼트, 플랜지너트, 캡너트, 나비너트.
//!
//! 내장 데이터(모두 `include_str!`, 런타임 네트워크 없음 — 출처는 `data/README.md`):
//! - `data/special_countersunk.tsv` — ISO 10642 / JIS B 1194 (구 DIN 7991) 접시머리볼트 10종
//! - `data/special_roundhead.tsv` — DIN 603 (ISO 8677) 둥근머리볼트 7종
//! - `data/special_setscrew.tsv` — KS B 1028 / ISO 4026~4029 (구 DIN 913~916) 무두볼트 10종
//! - `data/special_threadedrod.tsv` — DIN 975 / DIN 976-1 전산볼트 16종
//! - `data/special_eyebolt.tsv` — DIN 580 아이볼트 10종
//! - `data/special_anchor.tsv` — 웨지 앵커 5종 (제조사 공개 자료)
//! - `data/special_flangenut.tsv` — ISO 4161 (DIN 6923 / EN 1661) 플랜지너트 8종
//! - `data/special_capnut.tsv` — DIN 917 캡너트 9종
//! - `data/special_wingnut.tsv` — DIN 315 나비너트 9종
//!
//! 개당 중량은 표에 카탈로그 값이 있으면(아이볼트·전산볼트) 그 값을, 없으면 공식 치수로 계산한
//! 근사값(7.85 g/cm³, 모서리·모따기·나사산 제외)을 씁니다.

use std::f64::consts::PI;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::{DrawOptions, KsCheck, KsDrawing, Verdict, draw_options_params, fmt, fopt, opt_f, show, str_param};

/// 접시머리볼트 TSV (10행).
pub const COUNTERSUNK_TSV: &str = include_str!("data/special_countersunk.tsv");
/// 둥근머리볼트 TSV (7행).
pub const ROUNDHEAD_TSV: &str = include_str!("data/special_roundhead.tsv");
/// 무두볼트 TSV (10행).
pub const SETSCREW_TSV: &str = include_str!("data/special_setscrew.tsv");
/// 전산볼트 TSV (16행).
pub const THREADEDROD_TSV: &str = include_str!("data/special_threadedrod.tsv");
/// 아이볼트 TSV (10행).
pub const EYEBOLT_TSV: &str = include_str!("data/special_eyebolt.tsv");
/// 앵커볼트 TSV (5행).
pub const ANCHOR_TSV: &str = include_str!("data/special_anchor.tsv");
/// 플랜지너트 TSV (8행).
pub const FLANGENUT_TSV: &str = include_str!("data/special_flangenut.tsv");
/// 캡너트 TSV (9행).
pub const CAPNUT_TSV: &str = include_str!("data/special_capnut.tsv");
/// 나비너트 TSV (9행).
pub const WINGNUT_TSV: &str = include_str!("data/special_wingnut.tsv");

/// 강의 밀도 (kg/mm³) = 7.85 g/cm³.
const STEEL_KG_MM3: f64 = 7.85e-6;

/// 특수 볼트·너트 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpecialKind {
    /// 접시머리볼트 (육각구멍붙이, 90°).
    Countersunk,
    /// 둥근머리볼트 (사각목, 캐리지 볼트).
    RoundHead,
    /// 무두볼트 (세트스크류 / 육각구멍붙이 멈춤나사).
    SetScrew,
    /// 전산볼트 (전나사 봉).
    ThreadedRod,
    /// 아이볼트 (링 볼트).
    EyeBolt,
    /// 앵커볼트 (웨지 앵커).
    AnchorBolt,
    /// 플랜지너트.
    FlangeNut,
    /// 캡너트.
    CapNut,
    /// 나비너트.
    WingNut,
}

impl SpecialKind {
    /// Every kind, in dialog order.
    pub const ALL: [SpecialKind; 9] = [
        SpecialKind::Countersunk,
        SpecialKind::RoundHead,
        SpecialKind::SetScrew,
        SpecialKind::ThreadedRod,
        SpecialKind::EyeBolt,
        SpecialKind::AnchorBolt,
        SpecialKind::FlangeNut,
        SpecialKind::CapNut,
        SpecialKind::WingNut,
    ];

    /// JSON `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            SpecialKind::Countersunk => "countersunk",
            SpecialKind::RoundHead => "roundhead",
            SpecialKind::SetScrew => "setscrew",
            SpecialKind::ThreadedRod => "threadedrod",
            SpecialKind::EyeBolt => "eyebolt",
            SpecialKind::AnchorBolt => "anchor",
            SpecialKind::FlangeNut => "flangenut",
            SpecialKind::CapNut => "capnut",
            SpecialKind::WingNut => "wingnut",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "countersunk" | "countersunkbolt" | "flathead" | "접시머리" | "접시머리볼트" | "접시볼트" => SpecialKind::Countersunk,
            "roundhead" | "roundheadbolt" | "carriage" | "coachbolt" | "둥근머리" | "둥근머리볼트" | "반원머리볼트" | "캐리지볼트" => {
                SpecialKind::RoundHead
            }
            "setscrew" | "grubscrew" | "무두볼트" | "무두볼트세트스크류" | "세트스크류" | "세트스크루" | "멈춤나사" => {
                SpecialKind::SetScrew
            }
            "threadedrod" | "threadedbar" | "rod" | "전산볼트" | "전산봉" | "나사봉" | "전나사봉" => SpecialKind::ThreadedRod,
            "eyebolt" | "liftingeyebolt" | "아이볼트" | "링볼트" | "아이" => SpecialKind::EyeBolt,
            "anchor" | "anchorbolt" | "wedgeanchor" | "앵커볼트" | "앵커" | "웨지앵커" | "앙카" | "앙카볼트" => {
                SpecialKind::AnchorBolt
            }
            "flangenut" | "플랜지너트" | "플랜지넛" => SpecialKind::FlangeNut,
            "capnut" | "acornnut" | "캡너트" | "캡넛" | "돔너트" => SpecialKind::CapNut,
            "wingnut" | "butterflynut" | "나비너트" | "나비넛" => SpecialKind::WingNut,
            _ => return None,
        })
    }

    /// Korean dialog label.
    pub fn label(self) -> &'static str {
        match self {
            SpecialKind::Countersunk => "접시머리볼트",
            SpecialKind::RoundHead => "둥근머리볼트",
            SpecialKind::SetScrew => "무두볼트 (세트스크류)",
            SpecialKind::ThreadedRod => "전산볼트",
            SpecialKind::EyeBolt => "아이볼트",
            SpecialKind::AnchorBolt => "앵커볼트 (웨지)",
            SpecialKind::FlangeNut => "플랜지너트",
            SpecialKind::CapNut => "캡너트",
            SpecialKind::WingNut => "나비너트",
        }
    }

    /// Standard name cited in the title and the `KS_STD` attribute.
    pub fn standard(self) -> &'static str {
        match self {
            SpecialKind::Countersunk => "ISO 10642 (JIS B 1194)",
            SpecialKind::RoundHead => "DIN 603 (ISO 8677)",
            SpecialKind::SetScrew => "KS B 1028 (ISO 4026~4029)",
            SpecialKind::ThreadedRod => "DIN 975 (DIN 976-1)",
            SpecialKind::EyeBolt => "DIN 580",
            SpecialKind::AnchorBolt => "웨지 앵커 (제조사 자료)",
            SpecialKind::FlangeNut => "ISO 4161 (DIN 6923)",
            SpecialKind::CapNut => "DIN 917",
            SpecialKind::WingNut => "DIN 315",
        }
    }

    /// Whether the part has a user-chosen length `L` (bolt, screw, rod, anchor).
    pub fn has_length(self) -> bool {
        matches!(self, SpecialKind::Countersunk | SpecialKind::RoundHead | SpecialKind::SetScrew | SpecialKind::ThreadedRod | SpecialKind::AnchorBolt)
    }

    /// Data file of this kind.
    fn tsv(self) -> &'static str {
        match self {
            SpecialKind::Countersunk => COUNTERSUNK_TSV,
            SpecialKind::RoundHead => ROUNDHEAD_TSV,
            SpecialKind::SetScrew => SETSCREW_TSV,
            SpecialKind::ThreadedRod => THREADEDROD_TSV,
            SpecialKind::EyeBolt => EYEBOLT_TSV,
            SpecialKind::AnchorBolt => ANCHOR_TSV,
            SpecialKind::FlangeNut => FLANGENUT_TSV,
            SpecialKind::CapNut => CAPNUT_TSV,
            SpecialKind::WingNut => WINGNUT_TSV,
        }
    }
}

/// One row of a `special_*.tsv` table (mm, kg). Fields not used by a kind stay `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Special {
    /// Kind.
    pub kind: SpecialKind,
    /// Call size, e.g. `M12`.
    pub size: String,
    /// Nominal thread diameter (mm).
    pub d: f64,
    /// Pitch (mm).
    pub p: f64,
    /// Across flats `s` / hex key (countersunk, setscrew, flange nut, cap nut) or square neck width (round head).
    pub s: Option<f64>,
    /// Across corners `e` / wing span / eye outer diameter (eyebolt).
    pub e: Option<f64>,
    /// Head / flange / boss diameter: dk, dc, d2 or point diameter.
    pub dk: Option<f64>,
    /// Head height `k` / sink depth / point cup diameter / ring section diameter (eyebolt).
    pub k: Option<f64>,
    /// Nut height `m` / body height (wing nut).
    pub m: Option<f64>,
    /// Flange / collar diameter `dc` (flange nut) or eye inner diameter `d4` (eyebolt).
    pub dc: Option<f64>,
    /// Bearing face diameter `dw`.
    pub dw: Option<f64>,
    /// Secondary depth: engagement depth (setscrew), square neck height (round head), flange edge (flange nut), thread depth (cap nut), wing thickness (wing nut), insert depth (anchor), collar thickness (eyebolt).
    pub t: Option<f64>,
    /// Cap `w`, wing-nut clearance, hole depth (anchor) or collar thickness (eyebolt).
    pub w: Option<f64>,
    /// Overall height `h` (cap nut, eye bolt, wing nut).
    pub h: Option<f64>,
    /// Thread length `l` (eye bolt).
    pub l: Option<f64>,
    /// Unit mass kg/m (threaded rod).
    pub mass_kg_m: Option<f64>,
    /// Catalogue mass per piece kg (eye bolt).
    pub mass_pc: Option<f64>,
}

enum Col {
    Size,
    D,
    P,
    S,
    E,
    Dk,
    K,
    M,
    Dc,
    Dw,
    T,
    W,
    H,
    L,
    MassKgM,
    MassPc,
}

fn parse_special_line(kind: SpecialKind, cols: &[Col], line: &str) -> Option<Special> {
    let c: Vec<&str> = line.split('\t').collect();
    if c.len() < cols.len() {
        return None;
    }
    let mut sp = Special {
        kind,
        size: String::new(),
        d: 0.0,
        p: 0.0,
        s: None,
        e: None,
        dk: None,
        k: None,
        m: None,
        dc: None,
        dw: None,
        t: None,
        w: None,
        h: None,
        l: None,
        mass_kg_m: None,
        mass_pc: None,
    };
    for (col, val) in cols.iter().zip(c.iter()) {
        match col {
            Col::Size => sp.size = val.trim().to_string(),
            Col::D => sp.d = opt_f(val)?,
            Col::P => sp.p = opt_f(val)?,
            Col::S => sp.s = opt_f(val),
            Col::E => sp.e = opt_f(val),
            Col::Dk => sp.dk = opt_f(val),
            Col::K => sp.k = opt_f(val),
            Col::M => sp.m = opt_f(val),
            Col::Dc => sp.dc = opt_f(val),
            Col::Dw => sp.dw = opt_f(val),
            Col::T => sp.t = opt_f(val),
            Col::W => sp.w = opt_f(val),
            Col::H => sp.h = opt_f(val),
            Col::L => sp.l = opt_f(val),
            Col::MassKgM => sp.mass_kg_m = opt_f(val),
            Col::MassPc => sp.mass_pc = opt_f(val),
        }
    }
    Some(sp)
}

fn kind_columns(kind: SpecialKind) -> &'static [Col] {
    use Col::*;
    match kind {
        SpecialKind::Countersunk => &[Size, D, P, Dk, K, S],
        SpecialKind::RoundHead => &[Size, D, P, Dk, K, S, T],
        SpecialKind::SetScrew => &[Size, D, P, S, T, Dk, K],
        SpecialKind::ThreadedRod => &[Size, D, P, MassKgM],
        SpecialKind::EyeBolt => &[Size, D, P, Dk, E, Dc, W, H, K, L, MassPc],
        SpecialKind::AnchorBolt => &[Size, D, S, T, W],
        SpecialKind::FlangeNut => &[Size, D, P, S, E, Dc, Dw, M, T],
        SpecialKind::CapNut => &[Size, D, P, S, E, Dw, H, T, W],
        SpecialKind::WingNut => &[Size, D, P, Dk, Dc, E, T, M, H],
    }
}

fn parse_kind(kind: SpecialKind) -> Vec<Special> {
    let cols = kind_columns(kind);
    kind.tsv().lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| parse_special_line(kind, cols, l)).collect()
}

/// All embedded special rows (84), parsed once.
pub fn specials() -> &'static [Special] {
    static LIST: OnceLock<Vec<Special>> = OnceLock::new();
    LIST.get_or_init(|| SpecialKind::ALL.iter().flat_map(|k| parse_kind(*k)).collect())
}

/// Sizes offered for `kind`, in table order.
pub fn special_sizes(kind: SpecialKind) -> Vec<&'static str> {
    specials().iter().filter(|s| s.kind == kind).map(|s| s.size.as_str()).collect()
}

/// Normalise a call size (`"12"` → `"M12"`).
pub fn normalize_special_size(s: &str) -> String {
    let t = s.trim().to_ascii_uppercase();
    if t.starts_with('M') { t } else { format!("M{t}") }
}

/// Look up one special row.
pub fn find_special(kind: SpecialKind, size: &str) -> Option<&'static Special> {
    let size = normalize_special_size(size);
    specials().iter().find(|s| s.kind == kind && s.size == size)
}

/// Default length for each kind (mm): bolts 5 mm steps of ≥ 2.5d (min 20), set screw 10, rod 1000, anchor 100.
pub fn default_special_length(kind: SpecialKind, d: f64) -> f64 {
    match kind {
        SpecialKind::Countersunk | SpecialKind::RoundHead => ((2.5 * d).max(20.0) / 5.0).ceil() * 5.0,
        SpecialKind::SetScrew => 10.0,
        SpecialKind::ThreadedRod => 1000.0,
        SpecialKind::AnchorBolt => 100.0,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------------------------
// Mass (kg per piece)
// ---------------------------------------------------------------------------------------------

fn cyl(d: f64, h: f64) -> f64 {
    PI / 4.0 * d * d * h
}

fn frustum(d_big: f64, d_small: f64, h: f64) -> f64 {
    PI * h * (d_big * d_big + d_big * d_small + d_small * d_small) / 12.0
}

fn cap(d: f64, h: f64) -> f64 {
    let r = d / 2.0;
    PI * h * (3.0 * r * r + h * h) / 6.0
}

fn hex_prism(s: f64, h: f64) -> f64 {
    (3.0_f64.sqrt() / 2.0) * s * s * h
}

/// Approximate mass per piece (kg) of `part` cut to `length` (mm).
pub fn special_mass(part: &Special, length: f64) -> f64 {
    let d = part.d;
    let l = if length > 0.0 { length } else { 0.0 };
    match part.kind {
        SpecialKind::Countersunk => {
            let dk = part.dk.unwrap_or(2.0 * d);
            let k = part.k.unwrap_or(0.5 * d);
            let head = frustum(dk, d, k);
            let shank = cyl(d, (l - k).max(0.0));
            (head + shank) * STEEL_KG_MM3
        }
        SpecialKind::RoundHead => {
            let dk = part.dk.unwrap_or(2.4 * d);
            let k = part.k.unwrap_or(0.6 * d);
            let v = part.s.unwrap_or(d);
            let f = part.t.unwrap_or(0.6 * d);
            let head = cap(dk, k);
            let neck = v * v * f;
            let shank = cyl(d, (l - k - f).max(0.0));
            (head + neck + shank) * STEEL_KG_MM3
        }
        SpecialKind::SetScrew => cyl(d, l) * STEEL_KG_MM3,
        SpecialKind::ThreadedRod => part.mass_kg_m.unwrap_or_else(|| cyl(d * 0.9, 1000.0) * STEEL_KG_MM3) * l / 1000.0,
        SpecialKind::EyeBolt => {
            if let Some(m) = part.mass_pc {
                return m;
            }
            let d3 = part.e.unwrap_or(6.0 * d);
            let kr = part.k.unwrap_or(1.4 * d);
            let dk = part.dk.unwrap_or(3.5 * d);
            let h = part.h.unwrap_or(6.0 * d);
            let e = part.w.unwrap_or(1.0 * d);
            let ll = part.l.unwrap_or(2.2 * d);
            let ring_r = ((d3 - kr) / 2.0).max(0.0);
            let torus = 2.0 * PI * PI * ring_r * (kr / 2.0) * (kr / 2.0);
            let boss_h = (h - d3).max(e);
            let boss = cyl(dk, boss_h);
            let shank = cyl(d, ll);
            (torus + boss + shank) * STEEL_KG_MM3
        }
        SpecialKind::AnchorBolt => {
            let s = part.s.unwrap_or(1.8 * d);
            let shank = cyl(d, l);
            let nut = (hex_prism(s, 0.8 * d) - cyl(d, 0.8 * d)).max(0.0);
            (shank + nut) * STEEL_KG_MM3
        }
        SpecialKind::FlangeNut => {
            let s = part.s.unwrap_or(1.6 * d);
            let e = part.e.unwrap_or(2.0 * d);
            let dc = part.dk.unwrap_or(2.2 * d);
            let m = part.m.unwrap_or(d);
            let c = part.t.unwrap_or(0.15 * d);
            let hex = hex_prism(s, (m - c).max(0.0));
            let flange = cyl(dc, c);
            let bore = cyl(d * e / (2.0 * d), m);
            (hex + flange - bore) * STEEL_KG_MM3
        }
        SpecialKind::CapNut => {
            let s = part.s.unwrap_or(1.6 * d);
            let dw = part.dw.unwrap_or(1.4 * d);
            let h = part.h.unwrap_or(1.5 * d);
            let t = part.t.unwrap_or(d);
            let body_h = (h - (h - t).max(0.0) * 0.0).min(t.max(d));
            let dome = cap(dw, (h - body_h).max(0.0));
            let bore = cyl(d, body_h);
            (hex_prism(s, body_h) + dome - bore) * STEEL_KG_MM3
        }
        SpecialKind::WingNut => {
            let dk = part.dk.unwrap_or(2.0 * d);
            let e = part.e.unwrap_or(5.0 * d);
            let g1 = part.t.unwrap_or(0.3 * d);
            let m = part.m.unwrap_or(d);
            let body = cyl(dk, m);
            let wing_len = ((e - dk) / 2.0).max(0.0);
            let wings = 2.0 * wing_len * (0.75 * m) * g1 * 0.6;
            (body + wings) * STEEL_KG_MM3
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Inputs, results
// ---------------------------------------------------------------------------------------------

/// Input of a special-part drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct SpecialInput {
    /// Kind.
    pub kind: SpecialKind,
    /// Call size (`M12`).
    pub size: String,
    /// Length `L` (mm) for kinds with [`SpecialKind::has_length`]; ignored otherwise.
    pub length: f64,
    /// Optional annotation layers.
    pub options: DrawOptions,
    /// Rotation about the insertion point, degrees CCW.
    pub rotation_deg: f64,
}

/// Complete result of one special-part drawing.
#[derive(Clone, Debug)]
pub struct SpecialResult {
    /// Input.
    pub input: SpecialInput,
    /// Selected data row.
    pub part: Special,
    /// Title line.
    pub title: String,
    /// Second line (key dimensions).
    pub subtitle: String,
    /// Length used for mass (mm); 0 for kinds without a length.
    pub length: f64,
    /// Mass of one piece (kg).
    pub mass_kg: f64,
    /// Verdict (always `Ok`; length guards return `Err`).
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines.
    pub summary: Vec<String>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

/// Compute a special bolt/nut drawing and its piece mass.
pub fn compute_special(inp: &SpecialInput) -> std::result::Result<SpecialResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let part = find_special(inp.kind, &inp.size)
        .ok_or_else(|| {
            let sizes = special_sizes(inp.kind);
            let range = match (sizes.first(), sizes.last()) {
                (Some(a), Some(b)) if a == b => (*a).to_string(),
                (Some(a), Some(b)) => format!("{a}~{b}"),
                _ => "없음".to_string(),
            };
            format!("`{}`은(는) {} 규격에 없습니다 (지원 호칭: {range}, {}종)", normalize_special_size(&inp.size), inp.kind.label(), sizes.len())
        })?
        .clone();
    let length = if inp.kind.has_length() {
        let l = inp.length;
        let max = if inp.kind == SpecialKind::ThreadedRod { 12000.0 } else { 3000.0 };
        if !l.is_finite() || l <= 0.0 || l > max {
            return Err(format!("길이 L은(는) 0보다 크고 {} mm 이하여야 합니다 (입력: {})", fmt(max), show(l)));
        }
        l
    } else {
        0.0
    };
    let mass_kg = special_mass(&part, length);
    let title = special_title(&part, length);
    let subtitle = special_subtitle(&part);
    let mut summary = vec![format!("{} — {}", part.kind.label(), part.kind.standard())];
    summary.push(subtitle.clone());
    let mut checks = vec![KsCheck {
        id: "part",
        label: "치수",
        verdict: Verdict::Ok,
        message: format!("{} · {} {}", part.kind.label(), part.kind.standard(), part.size),
    }];
    if inp.kind.has_length() {
        summary.push(format!("길이 L {} mm · 개당 중량 ≈ {} kg (계산값, 7.85 g/cm³)", fmt(length), fmt_mass(mass_kg)));
        checks.push(KsCheck {
            id: "mass",
            label: "개당 중량",
            verdict: Verdict::Ok,
            message: format!("L={} mm → ≈ {} kg (공식 치수 계산값)", fmt(length), fmt_mass(mass_kg)),
        });
    } else {
        summary.push(format!("개당 중량 ≈ {} kg (계산값, 7.85 g/cm³)", fmt_mass(mass_kg)));
    }
    let mut res = SpecialResult {
        input: SpecialInput { length, ..inp.clone() },
        part,
        title,
        subtitle,
        length,
        mass_kg,
        verdict: Verdict::Ok,
        checks,
        summary,
        drawing: KsDrawing::empty(),
    };
    res.drawing = super::drawing_special::build_special(&res);
    res.drawing = super::drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

fn fmt_mass(v: f64) -> String {
    if v >= 1.0 { format!("{v:.3}") } else { format!("{v:.4}") }
}

fn special_title(part: &Special, length: f64) -> String {
    let spec = if part.kind.has_length() { format!("{}×{}", part.size, fmt(length)) } else { part.size.clone() };
    format!("{spec} {} · {}", part.kind.label(), part.kind.standard())
}

fn opt(v: Option<f64>) -> String {
    v.map(fmt).unwrap_or_else(|| "-".to_string())
}

fn special_subtitle(part: &Special) -> String {
    match part.kind {
        SpecialKind::Countersunk => {
            format!("d={} P={} dk={} k={} s={} · 90° 접시머리", fmt(part.d), fmt(part.p), opt(part.dk), opt(part.k), opt(part.s))
        }
        SpecialKind::RoundHead => {
            format!("d={} P={} dk={} k={} 사각목 v={} f={}", fmt(part.d), fmt(part.p), opt(part.dk), opt(part.k), opt(part.s), opt(part.t))
        }
        SpecialKind::SetScrew => {
            format!(
                "d={} P={} 육각렌치 s={} 깊이 t={} 끝지름 dp={} dz={}",
                fmt(part.d),
                fmt(part.p),
                opt(part.s),
                opt(part.t),
                opt(part.dk),
                opt(part.k)
            )
        }
        SpecialKind::ThreadedRod => format!("d={} P={} 전나사 · {} kg/m", fmt(part.d), fmt(part.p), opt(part.mass_kg_m)),
        SpecialKind::EyeBolt => format!(
            "d={} P={} d2={} d3={} d4={} e={} h={} k={} l={}",
            fmt(part.d),
            fmt(part.p),
            opt(part.dk),
            opt(part.e),
            opt(part.dc),
            opt(part.w),
            opt(part.h),
            opt(part.k),
            opt(part.l)
        ),
        SpecialKind::AnchorBolt => {
            format!("d={} 너트 맞변 s={} 삽입 깊이 {} 최소 드릴 깊이 {}", fmt(part.d), opt(part.s), opt(part.t), opt(part.w))
        }
        SpecialKind::FlangeNut => format!(
            "d={} P={} s={} e={} dc={} dw={} m={} c={}",
            fmt(part.d),
            fmt(part.p),
            opt(part.s),
            opt(part.e),
            opt(part.dk),
            opt(part.dw),
            opt(part.m),
            opt(part.t)
        ),
        SpecialKind::CapNut => format!(
            "d={} P={} s={} e={} dw={} h={} t={} w={}",
            fmt(part.d),
            fmt(part.p),
            opt(part.s),
            opt(part.e),
            opt(part.dw),
            opt(part.h),
            opt(part.t),
            opt(part.w)
        ),
        SpecialKind::WingNut => format!(
            "d={} P={} d2={} d3={} 날개 폭 e={} 두께 g1={} 몸체 m={} 전체 h={}",
            fmt(part.d),
            fmt(part.p),
            opt(part.dk),
            opt(part.dc),
            opt(part.e),
            opt(part.t),
            opt(part.m),
            opt(part.h)
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// JSON parameters and result
// ---------------------------------------------------------------------------------------------

/// Parse the `ksparts` special-part parameters.
pub fn parse_special_params(p: &Value) -> std::result::Result<SpecialInput, String> {
    let kind_s = str_param(p, &["kind", "part"]).ok_or_else(|| {
        "`kind` (특수 부품 종류)가 필요합니다 (예: countersunk, roundhead, setscrew, threadedrod, eyebolt, anchor, flangenut, capnut, wingnut)"
            .to_string()
    })?;
    let kind = SpecialKind::from_key(kind_s).ok_or_else(|| {
        format!("알 수 없는 특수 부품 종류 `{kind_s}`: countersunk, roundhead, setscrew, threadedrod, eyebolt, anchor, flangenut, capnut, wingnut")
    })?;
    let size_raw = str_param(p, &["size", "call"]).ok_or_else(|| "`size` (호칭, 예: M12)가 필요합니다".to_string())?;
    let size = normalize_special_size(size_raw);
    let default_l = find_special(kind, &size).map(|s| default_special_length(kind, s.d)).unwrap_or(20.0);
    let length = fopt(p, &["L", "length", "l"], "L")?.unwrap_or(default_l);
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(SpecialInput { kind, size, length, options, rotation_deg })
}

/// JSON info for one special-part result (without `at`/handles).
pub(super) fn special_json(res: &SpecialResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let s = &res.part;
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("category".into(), json!("special"));
    m.insert("kind".into(), json!(s.kind.key()));
    m.insert("label".into(), json!(s.kind.label()));
    m.insert("standard".into(), json!(s.kind.standard()));
    m.insert("size".into(), json!(s.size));
    m.insert("L".into(), json!(res.length));
    m.insert("d".into(), json!(s.d));
    m.insert("p".into(), json!(s.p));
    for (k, v) in [
        ("s", s.s),
        ("e", s.e),
        ("dk", s.dk),
        ("k", s.k),
        ("m", s.m),
        ("dc", s.dc),
        ("dw", s.dw),
        ("t", s.t),
        ("w", s.w),
        ("h", s.h),
        ("l", s.l),
        ("massKgM", s.mass_kg_m),
        ("catalogMassPc", s.mass_pc),
    ] {
        if let Some(v) = v {
            m.insert(k.into(), json!(v));
        }
    }
    m.insert("massKg".into(), json!(res.mass_kg));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert(
        "checks".into(),
        json!(
            res.checks.iter().map(|c| json!({ "id": c.id, "label": c.label, "verdict": c.verdict.key(), "message": c.message })).collect::<Vec<_>>()
        ),
    );
    m.insert("summary".into(), json!(res.summary));
    m.insert("counts".into(), super::drawing_counts(&res.drawing));
    m.insert("bounds".into(), super::bounds_json(&res.drawing));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_tables_have_expected_rows_and_all_sizes_lookup() {
        assert_eq!(specials().len(), 84, "10+7+10+16+10+5+8+9+9");
        let count = |k: SpecialKind| special_sizes(k).len();
        assert_eq!(
            (
                count(SpecialKind::Countersunk),
                count(SpecialKind::RoundHead),
                count(SpecialKind::SetScrew),
                count(SpecialKind::ThreadedRod),
                count(SpecialKind::EyeBolt),
                count(SpecialKind::AnchorBolt),
                count(SpecialKind::FlangeNut),
                count(SpecialKind::CapNut),
                count(SpecialKind::WingNut),
            ),
            (10, 7, 10, 16, 10, 5, 8, 9, 9)
        );
        for kind in SpecialKind::ALL {
            for size in special_sizes(kind) {
                let row = find_special(kind, size).unwrap();
                assert!(row.d > 0.0 && (kind == SpecialKind::AnchorBolt || row.p > 0.0), "{kind:?} {size}");
            }
        }
        assert_eq!(find_special(SpecialKind::Countersunk, "m6").unwrap().dk, Some(13.44));
        assert_eq!(find_special(SpecialKind::FlangeNut, "M10").unwrap().s, Some(15.0));
    }
}
