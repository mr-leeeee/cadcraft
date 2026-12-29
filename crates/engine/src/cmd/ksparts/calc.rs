//! KS 기계요소 설계 계산기 (`kscalc`) — 6탭(볼트 체결력 · 축 설계 · 평행 키 · 베어링 수명 · 평기어 · V벨트).
//!
//! 모든 계산은 순수 함수([`compute_calc`])이고, 이 파일은 입력 파싱([`parse_calc_params`]),
//! 결과 행(입력·결과·판정), 도면 삽입용 요약표 지오메트리([`calc_table_drawing`])를 만든다.
//!
//! 공식(교과서·KS 기준, 각 탭의 `subtitle` 에 함께 표시):
//! - 볼트: `As = π/4·((d2+d3)/2)²`, `T = K·F·d`, `σt = F/As`, `τ = V/(m·As)`, `σvm = √(σt²+3τ²)`, `n = Re/σvm`.
//!   강도등급은 ISO 898-1 탄소강·합금강 4.8/8.8/10.9/12.9 와 ISO 3506-1 스텐 A2-70/A4-80(참고값)이며,
//!   8.8 은 M16 초과에서 ISO 898-1 최소값 Re 660 / Rm 830 MPa 로 자동 전환된다(M16 이하는 640/800).
//! - 축: `T = 9550·P/N` (N·m), `Te = √(T²+M²)`, `d_min = ∛(16·Te·1000/(π·τa))` (mm), `τ = 16·Te·1000/(π·d³)`.
//! - 평행 키: `Ft = 2T/d`, `τ = 2T/(d·b·L)`, `σb = 4T/(d·h·L)` (접촉 높이 h/2), 필요 길이 `L ≥ max(2T/(d·b·τa), 4T/(d·h·σa))`.
//! - 베어링: 깊은 홈 볼 베어링 `P = Fr` (Fa/Fr ≤ e) 또는 `0.56·Fr + Y·Fa`, 설계하중 `Pd = fd·P`,
//!   `L10 = (C/Pd)³` (백만 회전), `L10h = 10⁶/(60·N)·L10` (h). e·Y 는 Fa/C0 표(NSK/ISO 281) 보간.
//! - 평기어: `d = m·z`, `da = m(z+2)`, `df = m(z−2.5)`, `a = m(z1+z2)/2`, `i = z2/z1`,
//!   모듈 계열은 KS B ISO 54(제1계열 1~50 18종 + 소형 관용 0.5·0.8), 표준 기준 래크는 KS B ISO 53
//!   (압력각 20°, 이끝 1m, 이뿌리 1.25m, 틈새 0.25m),
//!   Lewis 굽힘 `σ = Ft/(b·m·Y)`, `Y = 0.484 − 2.87/z` (20° 표준 치형 근사).
//! - V벨트: `L = 2C + π(D1+D2)/2 + (D2−D1)²/(4C)`, `C = (b + √(b²−2(D2−D1)²))/4` (b = L − π(D1+D2)/2),
//!   `θ1 = 180° − 2·asin((D2−D1)/(2C))`, `v = π·D1·N1/60000` (m/s), `i = D2/D1`.
//!
//! 판정 기준은 공통으로 **안전율 n ≥ 1.2 → OK, 1.0 ≤ n < 1.2 → 주의, n < 1.0 → NG** 다.
//! 허용응력·정격하중은 설계 기준·제조사 카탈로그에 따라 달라지므로 입력으로 덮어쓸 수 있다.

use std::f64::consts::PI;
use std::sync::OnceLock;

use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::super::sheetmetal::Bounds2;
use super::{KsCheck, KsDrawing, KsText, PartKind, Series, Verdict, bearings, default_key_length, find_bearing, find_fastener, find_key, keyways};

// ---------------------------------------------------------------------------------------------
// Presets / data
// ---------------------------------------------------------------------------------------------

/// 6개 탭.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CalcTab {
    /// 볼트 체결력 (토크·강도).
    Bolt,
    /// 축 설계 (동력·회전수 → 토크·축경).
    Shaft,
    /// 평행 키 검토.
    Key,
    /// 베어링 수명 (L10/L10h).
    Bearing,
    /// 평기어 (KS B ISO 54 모듈 · KS B ISO 53 표준 기준 래크).
    Gear,
    /// V벨트 (M/A/B/C).
    Vbelt,
}

impl CalcTab {
    /// Every tab, in tab order.
    pub const ALL: [CalcTab; 6] = [CalcTab::Bolt, CalcTab::Shaft, CalcTab::Key, CalcTab::Bearing, CalcTab::Gear, CalcTab::Vbelt];

    /// JSON `tab` key.
    pub fn key(self) -> &'static str {
        match self {
            CalcTab::Bolt => "bolt",
            CalcTab::Shaft => "shaft",
            CalcTab::Key => "key",
            CalcTab::Bearing => "bearing",
            CalcTab::Gear => "gear",
            CalcTab::Vbelt => "vbelt",
        }
    }

    /// Parse a `tab` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "bolt" | "bolttorque" | "볼트" | "볼트체결력" | "체결력" => CalcTab::Bolt,
            "shaft" | "shaftdesign" | "축" | "축설계" | "축경" => CalcTab::Shaft,
            "key" | "parallelkey" | "키" | "평행키" | "평키" => CalcTab::Key,
            "bearing" | "bearinglife" | "베어링" | "베어링수명" | "수명" => CalcTab::Bearing,
            "gear" | "spurgear" | "spur" | "기어" | "평기어" => CalcTab::Gear,
            "vbelt" | "v벨트" | "벨트" => CalcTab::Vbelt,
            _ => return None,
        })
    }

    /// Short Korean tab label (UI).
    pub fn label(self) -> &'static str {
        match self {
            CalcTab::Bolt => "볼트 체결력",
            CalcTab::Shaft => "축 설계",
            CalcTab::Key => "평행 키",
            CalcTab::Bearing => "베어링 수명",
            CalcTab::Gear => "평기어",
            CalcTab::Vbelt => "V벨트",
        }
    }

    /// Short tab label for the 6-tab button strip.
    pub fn short_label(self) -> &'static str {
        match self {
            CalcTab::Bolt => "볼트",
            CalcTab::Shaft => "축",
            CalcTab::Key => "키",
            CalcTab::Bearing => "베어링",
            CalcTab::Gear => "기어",
            CalcTab::Vbelt => "V벨트",
        }
    }
}

/// Bolt property class preset: key, minimum yield (proof) strength `Re` (MPa), nominal tensile
/// strength `Rm` (MPa) and the short standard/reference the values come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltGrade {
    /// `"4.8"`, `"8.8"`, `"10.9"`, `"12.9"`, `"A2-70"`, `"A4-80"`.
    pub key: &'static str,
    /// 최소 항복(보증)강도 Re (MPa).
    pub re: f64,
    /// 공칭 인장강도 Rm (MPa).
    pub rm: f64,
    /// 근거 기준(짧은 문구). 예: `"ISO 898-1"`, `"ISO 898-1 · M16 초과"`, `"ISO 3506-1 · M20 이하 최소값"`.
    pub standard: &'static str,
}

/// Property classes offered for the bolt tab.
/// - ISO 898-1: 4.8 / 8.8 (M16 이하 640·800) / 10.9 / 12.9.
/// - ISO 3506-1 스테인리스(참고값 — 제조사 카탈로그 확인 권장): A2-70(SUS304, M20 이하 최소
///   Re 450 · Rm 700 MPa), A4-80(SUS316, M20 이하 최소 Re 600 · Rm 800 MPa).
/// - 8.8 은 M16 초과에서 [`BOLT_88_OVER_M16`] (Re 660 · Rm 830 MPa) 로 바뀐다 — [`bolt_grade_for_size`].
pub const BOLT_GRADES: [BoltGrade; 6] = [
    BoltGrade { key: "4.8", re: 320.0, rm: 400.0, standard: "ISO 898-1" },
    BoltGrade { key: "8.8", re: 640.0, rm: 800.0, standard: "ISO 898-1 · M16 이하" },
    BoltGrade { key: "10.9", re: 900.0, rm: 1000.0, standard: "ISO 898-1" },
    BoltGrade { key: "12.9", re: 1080.0, rm: 1200.0, standard: "ISO 898-1" },
    BoltGrade { key: "A2-70", re: 450.0, rm: 700.0, standard: "ISO 3506-1 · M20 이하 최소값(참고)" },
    BoltGrade { key: "A4-80", re: 600.0, rm: 800.0, standard: "ISO 3506-1 · M20 이하 최소값(참고)" },
];

/// Grade 8.8 above M16: ISO 898-1 minimum values for 16 < d ≤ 72 mm (Re 660 · Rm 830 MPa).
const BOLT_88_OVER_M16: BoltGrade = BoltGrade { key: "8.8", re: 660.0, rm: 830.0, standard: "ISO 898-1 · M16 초과" };

/// Alphanumeric-only upper-case token: `"A2-70"` and `"a2_70"` both give `A270`, `"8.8"` gives `88`.
fn grade_token(s: &str) -> String {
    s.trim().chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

/// Look up a bolt property class (`8.8`, `10.9`, `A2-70`, `a2_70`, …).
pub fn bolt_grade(key: &str) -> Option<&'static BoltGrade> {
    let k = grade_token(key);
    if k.is_empty() {
        return None;
    }
    BOLT_GRADES.iter().find(|g| grade_token(g.key) == k)
}

/// Nominal diameter (mm) of a bolt call size like `M20` (or a plain `20`).
fn bolt_nominal_diameter(size: &str) -> Option<f64> {
    let t = size.trim().to_ascii_uppercase();
    let d = t.strip_prefix('M').unwrap_or(&t).parse::<f64>().ok()?;
    (d.is_finite() && d > 0.0).then_some(d)
}

/// The property class values actually applied to a bolt call size: 8.8 above M16 takes the ISO
/// 898-1 values Re 660 / Rm 830 MPa; M16 and below keep the 640 / 800 MPa preset values.
pub fn bolt_grade_for_size(key: &str, size: &str) -> Option<BoltGrade> {
    let g = *bolt_grade(key)?;
    if g.key == "8.8" && bolt_nominal_diameter(size).is_some_and(|d| d > 16.0) {
        return Some(BOLT_88_OVER_M16);
    }
    Some(g)
}

/// Lower-case lookup token for material keys and labels: spaces, hyphens, parentheses and dots
/// become `_` and repeated underscores collapse (`"SUS304 (정하중)"` → `"sus304_정하중"`).
fn material_token(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| match c {
            ' ' | '-' | '(' | ')' | '.' => '_',
            c => c,
        })
        .collect::<String>()
        .split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Friction coefficient presets for the nut factor `K` (`T = K·F·d`).
pub const FRICTION_PRESETS: [(&str, f64); 2] = [("밑면 건조", 0.20), ("윤활", 0.12)];

/// Shaft material preset: key, label, allowable shear stress τa (MPa).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaftMaterial {
    /// Stable key.
    pub key: &'static str,
    /// Display name.
    pub label: &'static str,
    /// Allowable shear stress (MPa).
    pub tau_a: f64,
}

/// Shaft material presets (참고: Re/3 정하중 · Re/4.5 반복, 0.577×허용굽힘 — 재료·하중조건에 따라 조정).
///
/// 추가한 값은 모두 **참고값**이므로 설계 확정 전 제조사 카탈로그 확인 권장:
/// - `SS400_fatigue` 31.0 MPa — 기존 정하중 47.0 MPa × 2/3 비율(31.3)과 일관.
/// - `SUS316` 39.0 / `SUS316_fatigue` 26.0 MPa — SUS304 와 항복강도(205 MPa 수준)가 비슷해
///   같은 보수적 참고값을 쓴다.
pub const SHAFT_MATERIALS: [ShaftMaterial; 10] = [
    ShaftMaterial { key: "SM45C", label: "SM45C (정하중)", tau_a: 66.0 },
    ShaftMaterial { key: "SM45C_fatigue", label: "SM45C (반복)", tau_a: 44.0 },
    ShaftMaterial { key: "SCM440", label: "SCM440 (정하중)", tau_a: 126.0 },
    ShaftMaterial { key: "SCM440_fatigue", label: "SCM440 (반복)", tau_a: 84.0 },
    ShaftMaterial { key: "SUS304", label: "SUS304 (정하중)", tau_a: 39.0 },
    ShaftMaterial { key: "SUS304_fatigue", label: "SUS304 (반복)", tau_a: 26.0 },
    ShaftMaterial { key: "SUS316", label: "SUS316 (정하중)", tau_a: 39.0 },
    ShaftMaterial { key: "SUS316_fatigue", label: "SUS316 (반복)", tau_a: 26.0 },
    ShaftMaterial { key: "SS400", label: "SS400 (정하중)", tau_a: 47.0 },
    ShaftMaterial { key: "SS400_fatigue", label: "SS400 (반복)", tau_a: 31.0 },
];

/// Look up a shaft material preset by key, alias or label (`SM45C`, `S45C`, `SUS304`, `SS400_fatigue`,
/// `SUS316 (반복)`, …).
pub fn shaft_material(key: &str) -> Option<&'static ShaftMaterial> {
    let k = material_token(key);
    let alias = match k.as_str() {
        "s45c" | "sm45c_정하중" => "sm45c",
        "s45c_fatigue" | "s45c_반복" => "sm45c_fatigue",
        "sts304" | "sus304_정하중" => "sus304",
        "sts304_fatigue" | "sus304_반복" => "sus304_fatigue",
        "sts316" | "sus316_정하중" => "sus316",
        "sts316_fatigue" | "sus316_반복" => "sus316_fatigue",
        "ss400_반복" => "ss400_fatigue",
        _ => k.as_str(),
    };
    SHAFT_MATERIALS.iter().find(|m| material_token(m.key) == alias || material_token(m.label) == k || material_token(m.label) == alias)
}

/// Key material preset: key, label, allowable shear τa (MPa), allowable bearing/compression σa (MPa).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyMaterial {
    /// Stable key.
    pub key: &'static str,
    /// Display name.
    pub label: &'static str,
    /// Allowable shear stress (MPa).
    pub tau_a: f64,
    /// Allowable bearing (compression) stress (MPa).
    pub sigma_a: f64,
}

/// Key material presets (참고값 — 제조사 카탈로그 확인 권장).
/// - `SUS304`: 스테인리스용 보수적 참고값 — τa 39 MPa(축 SUS304 정하중과 같은 수준,
///   σa 68 MPa ≈ √3·τa 로 기존 S45C·SS400 의 σa/τa 비율과 같음).
/// - `SUS304_fatigue`: τa 26 MPa, σa 45 MPa(≈ √3·26).
/// - 허브 재질이 주철·알루미늄이면 지압 허용응력 σa 를 더 낮게 잡는다(강철보다 무름).
pub const KEY_MATERIALS: [KeyMaterial; 6] = [
    KeyMaterial { key: "S45C", label: "S45C (정하중)", tau_a: 66.0, sigma_a: 115.0 },
    KeyMaterial { key: "S45C_fatigue", label: "S45C (반복)", tau_a: 44.0, sigma_a: 76.0 },
    KeyMaterial { key: "SS400", label: "SS400 (정하중)", tau_a: 47.0, sigma_a: 82.0 },
    KeyMaterial { key: "SS400_fatigue", label: "SS400 (반복)", tau_a: 31.0, sigma_a: 54.0 },
    KeyMaterial { key: "SUS304", label: "SUS304 (정하중)", tau_a: 39.0, sigma_a: 68.0 },
    KeyMaterial { key: "SUS304_fatigue", label: "SUS304 (반복)", tau_a: 26.0, sigma_a: 45.0 },
];

/// Look up a key material preset by key, alias or label (`S45C`, `SUS304_fatigue`, …).
pub fn key_material(key: &str) -> Option<&'static KeyMaterial> {
    let k = material_token(key);
    let alias = match k.as_str() {
        "sm45c" | "s45c_정하중" => "s45c",
        "s45c_반복" => "s45c_fatigue",
        "ss400_정하중" => "ss400",
        "ss400_반복" => "ss400_fatigue",
        "sts304" | "sus304_정하중" => "sus304",
        "sts304_fatigue" | "sus304_반복" => "sus304_fatigue",
        _ => k.as_str(),
    };
    KEY_MATERIALS.iter().find(|m| material_token(m.key) == alias || material_token(m.label) == k || material_token(m.label) == alias)
}

/// Standard gear modules (KS B ISO 54 series 1: 1~50 mm, 18 sizes; 0.5 and 0.8 are common
/// additions for small gears, outside that series).
pub const GEAR_MODULES: [f64; 20] = [0.5, 0.8, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0];

/// Gear material allowable bending stress presets σa (MPa): key, label, σa.
/// `GC200` 주철과 `MC_NYLON` 수지는 보수적 **참고값**이며 제조사 카탈로그 확인 권장:
/// - `GC200 주철 (반복)` 40 MPa — 주철 기어의 반복 굽힘을 보수적으로 본 참고값.
/// - `MC나일론 수지 (참고)` 25 MPa — 수지 기어는 온도·습도·치수에 따라 크게 달라지므로 보수적 참고값.
pub const GEAR_MATERIALS: [(&str, &str, f64); 6] = [
    ("S45C", "S45C (반복)", 76.0),
    ("S45C_static", "S45C (정하중)", 115.0),
    ("SCM440", "SCM440 (반복)", 145.0),
    ("SUS304", "SUS304 (반복)", 45.0),
    ("GC200", "GC200 주철 (반복)", 40.0),
    ("MC_NYLON", "MC나일론 수지 (참고)", 25.0),
];

/// Look up a gear material allowable bending stress by key, alias or label (`S45C`, `SCM440`,
/// `GC200`, `MC_NYLON`, `MC나일론`, …).
pub fn gear_material(key: &str) -> Option<(&'static str, &'static str, f64)> {
    let k = material_token(key);
    let alias = match k.as_str() {
        "sm45c" => "s45c",
        "s45c_정하중" => "s45c_static",
        "s45c_반복" => "s45c",
        "sts304" | "sus304_반복" => "sus304",
        "gc200_주철_반복" | "gc200_주철" | "gc200" => "gc200",
        "mc_나일론_수지_참고" | "mc_나일론_수지" | "mc_나일론" | "mc나일론" | "mcnylon" | "mc_nylon" => "mc_nylon",
        _ => k.as_str(),
    };
    GEAR_MATERIALS
        .iter()
        .find(|(key, label, _)| material_token(key) == alias || material_token(label) == k || material_token(label) == alias)
        .copied()
}

/// V-belt section data (KS M 6535 / JIS K 6323 classical V-belt): key, top width, height, pitch width, min pitch diameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VbeltSection {
    /// `"M"`, `"A"`, `"B"`, `"C"`.
    pub key: &'static str,
    /// 윗폭 (mm).
    pub top: f64,
    /// 높이 (mm).
    pub height: f64,
    /// 피치 폭 (mm).
    pub pitch_width: f64,
    /// KS B 1400 최소 호칭(피치원) 지름 (mm).
    pub min_pitch_dia: f64,
}

/// V-belt sections M/A/B/C.
pub const VBELT_SECTIONS: [VbeltSection; 4] = [
    VbeltSection { key: "M", top: 10.0, height: 5.5, pitch_width: 8.0, min_pitch_dia: 50.0 },
    VbeltSection { key: "A", top: 12.5, height: 9.0, pitch_width: 9.2, min_pitch_dia: 71.0 },
    VbeltSection { key: "B", top: 16.5, height: 11.0, pitch_width: 12.5, min_pitch_dia: 125.0 },
    VbeltSection { key: "C", top: 22.0, height: 14.0, pitch_width: 16.9, min_pitch_dia: 200.0 },
];

/// Look up a V-belt section (`m`, `a`, `b`, `c`, Korean `엠` etc.).
pub fn vbelt_section(key: &str) -> Option<&'static VbeltSection> {
    let k = key.trim().to_ascii_uppercase();
    let k = match k.as_str() {
        "엠" => "M",
        "에이" => "A",
        "비" => "B",
        "씨" => "C",
        other => other,
    };
    VBELT_SECTIONS.iter().find(|s| s.key == k || s.key.eq_ignore_ascii_case(k))
}

/// Bearing rating row from `bearing_rating.tsv` (Cr, C0r in kN).
#[derive(Clone, Debug, PartialEq)]
pub struct BearingRating {
    /// Bearing designation, e.g. `6204`.
    pub size: String,
    /// Basic dynamic load rating Cr (kN).
    pub c: f64,
    /// Basic static load rating C0r (kN).
    pub c0: f64,
}

/// Basic load ratings text (NSK catalogue table; see `data/README.md`).
pub const BEARING_RATING_TSV: &str = include_str!("data/bearing_rating.tsv");

fn parse_bearing_ratings() -> Vec<BearingRating> {
    BEARING_RATING_TSV
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let size = it.next()?.trim().to_string();
            let c = it.next()?.trim().parse::<f64>().ok()?;
            let c0 = it.next()?.trim().parse::<f64>().ok()?;
            Some(BearingRating { size, c, c0 })
        })
        .collect()
}

/// All bearing rating rows, parsed once.
pub fn bearing_ratings() -> &'static [BearingRating] {
    static LIST: OnceLock<Vec<BearingRating>> = OnceLock::new();
    LIST.get_or_init(parse_bearing_ratings)
}

/// Look up the rating row of a bearing designation.
pub fn bearing_rating(size: &str) -> Option<&'static BearingRating> {
    let s = size.trim().to_ascii_uppercase();
    bearing_ratings().iter().find(|r| r.size == s)
}

// ---------------------------------------------------------------------------------------------
// Input / result
// ---------------------------------------------------------------------------------------------

/// Parsed calculator input (all six tabs in one struct; unused fields hold defaults).
#[derive(Clone, Debug, PartialEq)]
pub struct CalcInput {
    /// Active tab.
    pub tab: CalcTab,
    /// Bolt call size (`M12`).
    pub size: String,
    /// Bolt property class (`8.8`).
    pub grade: String,
    /// Nut factor K (default 0.20).
    pub k: f64,
    /// Tightening torque T (N·m).
    pub torque_nm: Option<f64>,
    /// Axial preload F (kN).
    pub preload_kn: Option<f64>,
    /// Transverse shear load V (kN).
    pub shear_kn: f64,
    /// Number of shear planes (default 1).
    pub shear_planes: u32,
    /// Shaft power P (kW).
    pub power_kw: f64,
    /// Shaft speed N (rpm) — also used for the bearing life tab.
    pub speed_rpm: f64,
    /// Shaft bending moment M (N·m).
    pub bending_nm: f64,
    /// Shaft material key or name.
    pub material: String,
    /// Allowable shear stress τa override (MPa).
    pub tau_a: Option<f64>,
    /// Chosen shaft diameter d (mm).
    pub diameter: Option<f64>,
    /// Key shaft diameter d (mm).
    pub shaft_d: f64,
    /// Key designation override (`8×7`).
    pub key_size: Option<String>,
    /// Key length L (mm).
    pub key_length: Option<f64>,
    /// Key allowable shear stress τa (MPa).
    pub key_tau_a: f64,
    /// Key allowable bearing stress σa (MPa).
    pub key_sigma_a: f64,
    /// Bearing designation (`6204`).
    pub bearing: String,
    /// Dynamic load rating C override (kN).
    pub c_dyn: Option<f64>,
    /// Static load rating C0 override (kN).
    pub c_static: Option<f64>,
    /// Radial load Fr (kN).
    pub fr: f64,
    /// Axial load Fa (kN).
    pub fa: f64,
    /// Equivalent dynamic load P override (kN).
    pub p_override: Option<f64>,
    /// Load factor fd (default 1.2).
    pub load_factor: f64,
    /// Target life (h).
    pub target_hours: f64,
    /// Gear module m (mm).
    pub module: f64,
    /// Pinion teeth z1.
    pub z1: u32,
    /// Gear teeth z2.
    pub z2: u32,
    /// Pressure angle α (degrees).
    pub alpha_deg: f64,
    /// Face width b (mm).
    pub face_width: Option<f64>,
    /// Gear allowable bending stress σa (MPa).
    pub gear_sigma_a: f64,
    /// V-belt section (`M/A/B/C`).
    pub section: String,
    /// Pulley 1 pitch diameter D1 (mm).
    pub d1: f64,
    /// Pulley 2 pitch diameter D2 (mm).
    pub d2: f64,
    /// Center distance C (mm).
    pub center: Option<f64>,
    /// Belt pitch length L (mm) — used to solve C when center is absent.
    pub belt_length: Option<f64>,
    /// Pulley 1 speed N1 (rpm).
    pub speed1: f64,
}

impl CalcInput {
    /// Sensible defaults for `tab`.
    pub fn defaults(tab: CalcTab) -> Self {
        let mut inp = CalcInput {
            tab,
            size: "M12".into(),
            grade: "8.8".into(),
            k: 0.20,
            torque_nm: Some(50.0),
            preload_kn: None,
            shear_kn: 0.0,
            shear_planes: 1,
            power_kw: 7.5,
            speed_rpm: 1450.0,
            bending_nm: 0.0,
            material: "SM45C".into(),
            tau_a: None,
            diameter: Some(30.0),
            shaft_d: 40.0,
            key_size: None,
            key_length: None,
            key_tau_a: 66.0,
            key_sigma_a: 115.0,
            bearing: "6204".into(),
            c_dyn: None,
            c_static: None,
            fr: 2.0,
            fa: 0.0,
            p_override: None,
            load_factor: 1.2,
            target_hours: 20000.0,
            module: 2.0,
            z1: 20,
            z2: 40,
            alpha_deg: 20.0,
            face_width: Some(20.0),
            gear_sigma_a: 76.0,
            section: "A".into(),
            d1: 100.0,
            d2: 200.0,
            center: Some(300.0),
            belt_length: None,
            speed1: 1450.0,
        };
        if tab == CalcTab::Gear {
            inp.torque_nm = None;
        }
        inp
    }
}

/// One label/value row of the inputs or results table.
#[derive(Clone, Debug, PartialEq)]
pub struct CalcRow {
    /// Korean item label.
    pub label: String,
    /// Formatted value (without unit).
    pub value: String,
    /// Unit (`mm`, `kN`, …); empty when the value is text.
    pub unit: String,
}

impl CalcRow {
    fn new(label: impl Into<String>, value: impl Into<String>, unit: impl Into<String>) -> Self {
        CalcRow { label: label.into(), value: value.into(), unit: unit.into() }
    }
    /// `"12.5 mm"` style text.
    pub fn text(&self) -> String {
        if self.unit.is_empty() { self.value.clone() } else { format!("{} {}", self.value, self.unit) }
    }
}

/// Complete calculation result for one tab.
#[derive(Clone, Debug, PartialEq)]
pub struct CalcResult {
    /// Active tab.
    pub tab: CalcTab,
    /// Headline, e.g. `볼트 체결력 계산 — M12 · 8.8`.
    pub title: String,
    /// Standard / formula line.
    pub subtitle: String,
    /// Input rows.
    pub inputs: Vec<CalcRow>,
    /// Result rows.
    pub results: Vec<CalcRow>,
    /// Checks that build the verdict.
    pub checks: Vec<KsCheck>,
    /// Worst verdict of the checks.
    pub verdict: Verdict,
    /// One-line summary.
    pub summary: String,
    /// Extra numeric values for scripts (`json` output).
    pub values: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------------

fn fval(p: &Value, keys: &[&str]) -> Result<Option<f64>, String> {
    for k in keys {
        let Some(v) = p.get(*k) else { continue };
        if v.is_null() {
            continue;
        }
        if let Some(f) = v.as_f64() {
            if f.is_finite() {
                return Ok(Some(f));
            }
            return Err(format!("`{k}` 값이 유한한 숫자가 아닙니다"));
        }
        if let Some(s) = v.as_str() {
            let t = s.trim().replace(',', "").replace("kN", "").replace("N·m", "").replace("mm", "").replace("MPa", "");
            if t.trim().is_empty() {
                continue;
            }
            if let Ok(f) = t.trim().parse::<f64>()
                && f.is_finite()
            {
                return Ok(Some(f));
            }
        }
        return Err(format!("`{k}`은(는) 숫자여야 합니다 (입력: {v})"));
    }
    Ok(None)
}

fn uval(p: &Value, keys: &[&str]) -> Result<Option<u32>, String> {
    if let Some(f) = fval(p, keys)? {
        if f >= 0.0 && f.fract() == 0.0 && f <= f64::from(u32::MAX) {
            return Ok(Some(f as u32));
        }
        return Err(format!("`{}`은(는) 0 이상의 정수여야 합니다 (입력: {f})", keys[0]));
    }
    Ok(None)
}

fn sval(p: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = p.get(*k)
            && let Some(s) = v.as_str()
            && !s.trim().is_empty()
        {
            return Some(s.trim().to_string());
        }
    }
    None
}

/// Parse a magnification given as a number (`2`, `5`) or a ratio string (`"2:1"`, `"5:1"`, `"0.5"`).
pub fn parse_magnification(s: &str) -> Option<f64> {
    let t = s.trim().replace('：', ":").to_ascii_lowercase();
    if let Some((a, b)) = t.split_once(':') {
        let a = a.trim().parse::<f64>().ok()?;
        let b = b.trim().parse::<f64>().ok()?;
        if b > 0.0 && a > 0.0 && (a - b).abs() > 1e-12 {
            return Some(a / b);
        }
        return None;
    }
    let t = t.trim_end_matches(":1").trim_end_matches('x').trim_end_matches('×');
    t.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// Parse `kscalc` JSON parameters into [`CalcInput`].
pub fn parse_calc_params(p: &Value) -> Result<CalcInput, String> {
    let tab_s = sval(p, &["tab", "type", "calc"]).unwrap_or_else(|| "bolt".to_string());
    let tab = CalcTab::from_key(&tab_s).ok_or_else(|| format!("알 수 없는 `tab` `{tab_s}`: bolt, shaft, key, bearing, gear, vbelt"))?;
    let mut inp = CalcInput::defaults(tab);
    inp.tab = tab;
    match tab {
        CalcTab::Bolt => parse_bolt(p, &mut inp)?,
        CalcTab::Shaft => parse_shaft(p, &mut inp)?,
        CalcTab::Key => parse_key(p, &mut inp)?,
        CalcTab::Bearing => parse_bearing(p, &mut inp)?,
        CalcTab::Gear => parse_gear(p, &mut inp)?,
        CalcTab::Vbelt => parse_vbelt(p, &mut inp)?,
    }
    Ok(inp)
}

fn parse_bolt(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(s) = sval(p, &["size", "nominal", "M"]) {
        inp.size = s.to_ascii_uppercase();
    }
    if let Some(g) = sval(p, &["grade", "class", "propertyClass", "strength"]) {
        inp.grade = g;
    }
    if let Some(k) = fval(p, &["K", "k", "friction", "nutFactor"])? {
        inp.k = k;
    }
    let f = fval(p, &["F", "preload", "preloadKN"])?;
    let t = fval(p, &["T", "torque", "torqueNm"])?;
    if let Some(f) = f {
        inp.preload_kn = Some(f);
        inp.torque_nm = t;
    } else if let Some(t) = t {
        inp.torque_nm = Some(t);
    }
    if let Some(v) = fval(p, &["V", "shear", "shearKN"])? {
        inp.shear_kn = v;
    }
    if let Some(n) = uval(p, &["planes", "shearPlanes"])? {
        inp.shear_planes = n.max(1);
    }
    Ok(())
}

fn parse_shaft(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(v) = fval(p, &["P", "power", "powerKW"])? {
        inp.power_kw = v;
    }
    if let Some(v) = fval(p, &["N", "n", "speed", "rpm"])? {
        inp.speed_rpm = v;
    }
    if let Some(v) = fval(p, &["M", "moment", "bending", "bendingNm"])? {
        inp.bending_nm = v;
    }
    if let Some(m) = sval(p, &["material", "mat"]) {
        inp.material = m;
    }
    inp.tau_a = fval(p, &["tauA", "tau_a", "allowable", "allowableShear"])?;
    inp.diameter = fval(p, &["d", "D", "diameter"])?;
    Ok(())
}

fn parse_key(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(v) = fval(p, &["T", "torque", "torqueNm"])? {
        inp.torque_nm = Some(v);
    }
    if let Some(v) = fval(p, &["d", "D", "shaftD", "shaft_d", "diameter"])? {
        inp.shaft_d = v;
    }
    inp.key_size = sval(p, &["size", "key", "keySize"]);
    inp.key_length = fval(p, &["L", "length", "keyLength"])?;
    if let Some(m) = sval(p, &["material", "keyMaterial"]) {
        // A listed key material preset sets both allowables unless they are given explicitly.
        if let Some(km) = key_material(&m) {
            inp.key_tau_a = km.tau_a;
            inp.key_sigma_a = km.sigma_a;
        } else {
            return Err(format!(
                "알 수 없는 키 재질 `{m}`: S45C, S45C_fatigue, SS400, SS400_fatigue, SUS304, SUS304_fatigue (또는 `tauA`·`sigmaA` 직접 입력)"
            ));
        }
    }
    if let Some(v) = fval(p, &["tauA", "tau_a", "allowableShear"])? {
        inp.key_tau_a = v;
    }
    if let Some(v) = fval(p, &["sigmaA", "sigma_a", "allowableBearing", "allowableCompression"])? {
        inp.key_sigma_a = v;
    }
    Ok(())
}

fn parse_bearing(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(s) = sval(p, &["bearing", "size", "name", "designation"]) {
        inp.bearing = s.to_ascii_uppercase();
    }
    inp.c_dyn = fval(p, &["C", "c", "Cr", "dynamic", "dynamicC"])?;
    inp.c_static = fval(p, &["C0", "c0", "C0r", "static", "staticC"])?;
    if let Some(v) = fval(p, &["Fr", "fr", "radial"])? {
        inp.fr = v;
    }
    if let Some(v) = fval(p, &["Fa", "fa", "axial"])? {
        inp.fa = v;
    }
    inp.p_override = fval(p, &["P", "p", "equivalent", "pEquivalent"])?;
    if let Some(v) = fval(p, &["fd", "loadFactor", "factor"])? {
        inp.load_factor = v;
    }
    if let Some(v) = fval(p, &["N", "n", "speed", "rpm"])? {
        inp.speed_rpm = v;
    }
    if let Some(v) = fval(p, &["targetHours", "target", "hours", "requiredLife"])? {
        inp.target_hours = v;
    }
    Ok(())
}

fn parse_gear(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(v) = fval(p, &["m", "module"])? {
        inp.module = v;
    }
    if let Some(v) = uval(p, &["z1", "teeth1", "z"])? {
        inp.z1 = v;
    }
    if let Some(v) = uval(p, &["z2", "teeth2"])? {
        inp.z2 = v;
    }
    if let Some(v) = fval(p, &["alpha", "pressureAngle", "pressure"])? {
        inp.alpha_deg = v;
    }
    inp.face_width = fval(p, &["b", "faceWidth", "width"])?;
    inp.torque_nm = fval(p, &["T", "torque", "torqueNm"])?;
    if let Some(m) = sval(p, &["material", "gearMaterial"]) {
        if let Some((_, _, sa)) = gear_material(&m) {
            inp.gear_sigma_a = sa;
            inp.material = m;
        } else {
            return Err(format!("알 수 없는 기어 재질 `{m}`: S45C, S45C_static, SCM440, SUS304, GC200, MC_NYLON (또는 `sigmaA` 직접 입력)"));
        }
    }
    if let Some(v) = fval(p, &["sigmaA", "sigma_a", "allowableBending"])? {
        inp.gear_sigma_a = v;
    }
    Ok(())
}

fn parse_vbelt(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(s) = sval(p, &["section", "type", "belt"]) {
        inp.section = s.to_ascii_uppercase();
    }
    if let Some(v) = fval(p, &["D1", "d1", "pulley1"])? {
        inp.d1 = v;
    }
    if let Some(v) = fval(p, &["D2", "d2", "pulley2"])? {
        inp.d2 = v;
    }
    let c = fval(p, &["C", "c", "center", "centerDistance"])?;
    inp.belt_length = fval(p, &["L", "length", "beltLength"])?;
    // Give `C` or `L`, not both: when only `L` is given the default C (300 mm) must be cleared so
    // the center distance is solved from L instead of C silently taking over.
    inp.center = match (c, inp.belt_length) {
        (Some(c), _) => Some(c),
        (None, Some(_)) => None,
        (None, None) => inp.center,
    };
    if let Some(v) = fval(p, &["N1", "N", "n", "speed", "speed1", "rpm"])? {
        inp.speed1 = v;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Formatting / check helpers
// ---------------------------------------------------------------------------------------------

fn num(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let s = format!("{v:.dec$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn check(id: &'static str, label: &'static str, verdict: Verdict, message: String) -> KsCheck {
    KsCheck { id, label, verdict, message }
}

/// Verdict from a safety factor (allowable / actual): ≥ 1.2 OK, ≥ 1.0 주의, else NG.
fn n_verdict(n: f64) -> Verdict {
    if !n.is_finite() {
        Verdict::Ng
    } else if n >= 1.2 {
        Verdict::Ok
    } else if n >= 1.0 {
        Verdict::Warn
    } else {
        Verdict::Ng
    }
}

fn worst(checks: &[KsCheck]) -> Verdict {
    checks.iter().map(|c| c.verdict).max().unwrap_or(Verdict::Ok)
}

// ---------------------------------------------------------------------------------------------
// Compute
// ---------------------------------------------------------------------------------------------

/// Compute the active tab of `inp`.
pub fn compute_calc(inp: &CalcInput) -> Result<CalcResult, String> {
    match inp.tab {
        CalcTab::Bolt => compute_bolt(inp),
        CalcTab::Shaft => compute_shaft(inp),
        CalcTab::Key => compute_key(inp),
        CalcTab::Bearing => compute_bearing(inp),
        CalcTab::Gear => compute_gear(inp),
        CalcTab::Vbelt => compute_vbelt(inp),
    }
}

/// Convenience: parse JSON and compute.
pub fn compute_calc_json(p: &Value) -> Result<CalcResult, String> {
    let inp = parse_calc_params(p)?;
    compute_calc(&inp)
}

/// Whether `x` is not a positive number — zero, negative or NaN (a load/scale input that is
/// refused).
fn not_positive(x: f64) -> bool {
    x.is_nan() || x <= 0.0
}

/// The parts of a result that [`finish_result`] assembles besides the tab.
struct ResultDraft {
    title: String,
    subtitle: String,
    inputs: Vec<CalcRow>,
    results: Vec<CalcRow>,
    checks: Vec<KsCheck>,
    summary: String,
    values: Map<String, Value>,
}

fn finish_result(tab: CalcTab, d: ResultDraft) -> CalcResult {
    let verdict = worst(&d.checks);
    CalcResult {
        tab,
        title: d.title,
        subtitle: d.subtitle,
        inputs: d.inputs,
        results: d.results,
        checks: d.checks,
        verdict,
        summary: d.summary,
        values: d.values,
    }
}

// ------------------------------- 1 · Bolt -----------------------------------------------

fn compute_bolt(inp: &CalcInput) -> Result<CalcResult, String> {
    let size =
        if inp.size.trim().to_ascii_uppercase().starts_with('M') { inp.size.trim().to_ascii_uppercase() } else { format!("M{}", inp.size.trim()) };
    let part = find_fastener(PartKind::HexBoltPartial, Series::Ks, &size)
        .or_else(|| find_fastener(PartKind::HexBoltFull, Series::Ks, &size))
        .ok_or_else(|| format!("`{size}` 볼트 치수를 찾을 수 없습니다 (M3~M36)"))?;
    let p = part.p.ok_or_else(|| format!("{size} 피치(P) 정보가 없습니다"))?;
    let d = part.d;
    if !(inp.k > 0.0 && inp.k <= 1.0) {
        return Err(format!("마찰계수 K는 0보다 크고 1 이하여야 합니다 (입력: {})", num(inp.k, 3)));
    }
    let grade =
        bolt_grade_for_size(&inp.grade, &size).ok_or_else(|| format!("알 수 없는 강도등급 `{}`: 4.8, 8.8, 10.9, 12.9, A2-70, A4-80", inp.grade))?;
    // The applied class tag: 8.8 above M16 is marked so the table and summary say which ISO value was used.
    let grade_tag = if grade.standard.contains("M16 초과") { format!("{} (M16 초과)", grade.key) } else { grade.key.to_string() };
    let as_mm2 = PI / 4.0 * ((d - 0.649519 * p + d - 1.226869 * p) / 2.0).powi(2);
    let (t_nm, f_n) = match (inp.torque_nm, inp.preload_kn) {
        (Some(t), _) => (t, t * 1000.0 / (inp.k * d)),
        (None, Some(f)) => (inp.k * f * 1000.0 * d / 1000.0, f * 1000.0),
        (None, None) => return Err("체결 토크 `T`(N·m) 또는 축력 `F`(kN) 중 하나를 입력하세요".into()),
    };
    if not_positive(t_nm) || not_positive(f_n) {
        return Err("체결 토크·축력은 0보다 커야 합니다".into());
    }
    let v_n = inp.shear_kn.max(0.0) * 1000.0;
    let planes = inp.shear_planes.max(1) as f64;
    let sigma_t = f_n / as_mm2;
    let tau = v_n / (planes * as_mm2);
    let sigma_vm = (sigma_t * sigma_t + 3.0 * tau * tau).sqrt();
    let f_yield = grade.re * as_mm2;
    let ratio_y = f_n / f_yield;
    let n = grade.re / sigma_vm;
    let mut checks = Vec::new();
    if ratio_y > 1.0 {
        checks.push(check(
            "bolt_preload",
            "체결력(축력)",
            Verdict::Ng,
            format!("체결력 F = {:.1} kN이 항복하중 Fy = {:.1} kN을 넘습니다", f_n / 1000.0, f_yield / 1000.0),
        ));
    } else if ratio_y > 0.75 {
        checks.push(check(
            "bolt_preload",
            "체결력(축력)",
            Verdict::Warn,
            format!(
                "체결력 F = {:.1} kN이 권장 초기 체결력 0.75·Fy = {:.1} kN을 넘습니다 (Fy의 {:.0}%)",
                f_n / 1000.0,
                0.75 * f_yield / 1000.0,
                ratio_y * 100.0
            ),
        ));
    } else {
        checks.push(check(
            "bolt_preload",
            "체결력(축력)",
            Verdict::Ok,
            format!("체결력 F = {:.1} kN은 항복하중 Fy = {:.1} kN의 {:.0}% (권장 0.75 Fy 이하)", f_n / 1000.0, f_yield / 1000.0, ratio_y * 100.0),
        ));
    }
    let v = n_verdict(n);
    let vmsg = if v == Verdict::Ng {
        format!("von Mises 응력 σvm = {:.1} MPa이 항복강도 Re = {:.0} MPa를 넘습니다 (n = {:.2})", sigma_vm, grade.re, n)
    } else {
        format!("von Mises 응력 σvm = {:.1} MPa · 안전율 n = Re/σvm = {:.2} (기준 1.2)", sigma_vm, n)
    };
    checks.push(check("bolt_von_mises", "인장+전단 강도", v, vmsg));
    // The stainless presets are ISO 3506-1 minimums stated for M20 and below; a larger stainless
    // bolt needs the standard / maker's catalog checked (reference value — honest range warning).
    let stainless = grade.key.starts_with("A2") || grade.key.starts_with("A4");
    if stainless && bolt_nominal_diameter(&size).unwrap_or(d) > 20.0 {
        checks.push(check(
            "bolt_grade_range",
            "강도등급 적용 범위",
            Verdict::Warn,
            format!(
                "{} 참고값(Re {:.0}·Rm {:.0} MPa)은 M20 이하 최소값입니다 — M20 초과는 ISO 3506-1 원문·제조사 카탈로그 확인 권장",
                grade.key, grade.re, grade.rm
            ),
        ));
    }
    let inputs = vec![
        CalcRow::new("호칭", size.clone(), ""),
        CalcRow::new("강도등급", grade_tag.clone(), ""),
        CalcRow::new("마찰계수 K", num(inp.k, 3), ""),
        CalcRow::new("체결 토크 T", num(t_nm, 2), "N·m"),
        CalcRow::new("축력 F", num(f_n / 1000.0, 2), "kN"),
        CalcRow::new("전단하중 V", num(inp.shear_kn, 2), "kN"),
        CalcRow::new("전단면 수", inp.shear_planes.max(1).to_string(), "면"),
    ];
    let results = vec![
        CalcRow::new("응력 단면적 As", num(as_mm2, 2), "mm²"),
        CalcRow::new("인장응력 σt", num(sigma_t, 1), "MPa"),
        CalcRow::new("전단응력 τ", num(tau, 1), "MPa"),
        CalcRow::new("von Mises 응력 σvm", num(sigma_vm, 1), "MPa"),
        CalcRow::new("항복강도 Re", num(grade.re, 0), "MPa"),
        CalcRow::new("인장강도 Rm", num(grade.rm, 0), "MPa"),
        CalcRow::new("적용 기준", grade.standard, ""),
        CalcRow::new("안전율 n", num(n, 2), ""),
        CalcRow::new("항복 대비", num(ratio_y * 100.0, 1), "%"),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("d", d),
        ("pitch", p),
        ("stressArea", as_mm2),
        ("torqueNm", t_nm),
        ("preloadKN", f_n / 1000.0),
        ("sigmaT", sigma_t),
        ("tau", tau),
        ("sigmaVm", sigma_vm),
        ("yieldMPa", grade.re),
        ("tensileMPa", grade.rm),
        ("yieldRatio", ratio_y),
        ("safetyFactor", n),
        ("yieldLoadKN", f_yield / 1000.0),
    ] {
        values.insert(k.into(), json!(v));
    }
    values.insert("gradeApplied".into(), json!(grade_tag));
    values.insert("gradeStandard".into(), json!(grade.standard));
    let title = format!("볼트 체결력 계산 — {size} · {grade_tag}");
    let summary = format!(
        "{size} {grade_tag}: T = {} N·m → F = {} kN · σt = {} MPa · σvm = {} MPa · Re = {} MPa · n = {} ({})",
        num(t_nm, 2),
        num(f_n / 1000.0, 2),
        num(sigma_t, 1),
        num(sigma_vm, 1),
        num(grade.re, 0),
        num(n, 2),
        worst(&checks).label()
    );
    let subtitle = format!(
        "KS B 1002 / {} · Re {} MPa · Rm {} MPa · T = K·F·d · As = π/4·((d2+d3)/2)² · σvm = √(σt²+3τ²)",
        grade.standard,
        num(grade.re, 0),
        num(grade.rm, 0)
    );
    Ok(finish_result(CalcTab::Bolt, ResultDraft { title, subtitle, inputs, results, checks, summary, values }))
}

// ------------------------------- 2 · Shaft ----------------------------------------------

fn compute_shaft(inp: &CalcInput) -> Result<CalcResult, String> {
    if not_positive(inp.power_kw) || not_positive(inp.speed_rpm) {
        return Err("동력 P(kW)와 회전수 N(rpm)은 0보다 커야 합니다".into());
    }
    if inp.bending_nm < 0.0 {
        return Err("굽힘모멘트 M은 0 이상이어야 합니다".into());
    }
    let tau_a = match inp.tau_a {
        Some(v) if v > 0.0 => v,
        Some(v) => return Err(format!("허용 전단응력 τa는 0보다 커야 합니다 (입력: {v})")),
        None => {
            let mat = shaft_material(&inp.material).ok_or_else(|| {
                format!(
                    "알 수 없는 축 재질 `{}`: SM45C, SM45C_fatigue, SCM440, SCM440_fatigue, SUS304, SUS304_fatigue, SUS316, SUS316_fatigue, SS400, SS400_fatigue (또는 `tauA` 직접 입력)",
                    inp.material
                )
            })?;
            mat.tau_a
        }
    };
    let t_nm = 9550.0 * inp.power_kw / inp.speed_rpm;
    let m_nm = inp.bending_nm;
    let te_nm = (t_nm * t_nm + m_nm * m_nm).sqrt();
    let d_min = (16.0 * te_nm * 1000.0 / (PI * tau_a)).cbrt();
    let mat_label = shaft_material(&inp.material).map_or_else(|| inp.material.clone(), |m| m.label.to_string());
    let mut inputs = vec![
        CalcRow::new("동력 P", num(inp.power_kw, 2), "kW"),
        CalcRow::new("회전수 N", num(inp.speed_rpm, 0), "rpm"),
        CalcRow::new("굽힘모멘트 M", num(m_nm, 1), "N·m"),
        CalcRow::new("재질", mat_label, ""),
        CalcRow::new("허용 전단응력 τa", num(tau_a, 1), "MPa"),
    ];
    let mut results = vec![
        CalcRow::new("토크 T", num(t_nm, 2), "N·m"),
        CalcRow::new("상당 비틀림모멘트 Te", num(te_nm, 2), "N·m"),
        CalcRow::new("최소 축경 d_min", num(d_min, 2), "mm"),
    ];
    let mut checks = Vec::new();
    let mut values = Map::new();
    for (k, v) in [("torqueNm", t_nm), ("bendingNm", m_nm), ("equivTorqueNm", te_nm), ("tauAllowMPa", tau_a), ("dMinMm", d_min)] {
        values.insert(k.into(), json!(v));
    }
    if let Some(d) = inp.diameter.filter(|d| *d > 0.0) {
        let tau = 16.0 * te_nm * 1000.0 / (PI * d.powi(3));
        let n = if tau > 0.0 { tau_a / tau } else { f64::INFINITY };
        inputs.push(CalcRow::new("선정 축경 d", num(d, 2), "mm"));
        results.push(CalcRow::new("비틀림 응력 τ", num(tau, 1), "MPa"));
        results.push(CalcRow::new("안전율 n", num(n, 2), ""));
        let v = n_verdict(n);
        let msg = if v == Verdict::Ng {
            format!(
                "d = {} mm에서 τ = {:.1} MPa > τa = {} MPa (n = {:.2}) — d_min = {} mm 이상 필요",
                num(d, 2),
                tau,
                num(tau_a, 1),
                n,
                num(d_min, 2)
            )
        } else if d + 1e-9 < d_min {
            format!("d = {} mm는 d_min = {} mm보다 작습니다 (τ = {:.1} MPa, n = {:.2})", num(d, 2), num(d_min, 2), tau, n)
        } else {
            format!("d = {} mm에서 τ = {:.1} MPa · 안전율 n = {:.2} (기준 1.2)", num(d, 2), tau, n)
        };
        checks.push(check("shaft_torsion", "축 비틀림 강도", v, msg));
        values.insert("dMm".into(), json!(d));
        values.insert("tauActualMPa".into(), json!(tau));
        values.insert("safetyFactor".into(), json!(n));
    } else {
        checks.push(check(
            "shaft_min_dia",
            "최소 축경",
            Verdict::Ok,
            format!("최소 축경 d_min = {} mm 이상으로 선정하세요 (Te = {} N·m, τa = {} MPa)", num(d_min, 2), num(te_nm, 2), num(tau_a, 1)),
        ));
    }
    let title = format!("축 설계 — {} kW · {} rpm", num(inp.power_kw, 2), num(inp.speed_rpm, 0));
    let summary = format!(
        "T = {} N·m · Te = {} N·m · d_min = {} mm (τa = {} MPa, {})",
        num(t_nm, 2),
        num(te_nm, 2),
        num(d_min, 2),
        num(tau_a, 1),
        worst(&checks).label()
    );
    Ok(finish_result(
        CalcTab::Shaft,
        ResultDraft {
            title,
            // KS B 0001 is the machine-drawing standard, not a shaft formula, so the subtitle names no KS number.
            subtitle: "일반 기계설계 공식 · T = 9550·P/N · Te = √(T²+M²) · d_min = ∛(16·Te·1000/(π·τa))".to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ------------------------------- 3 · Key -----------------------------------------------

fn find_key_row(inp: &CalcInput) -> Result<&'static super::KeyWay, String> {
    if let Some(size) = &inp.key_size {
        return find_key(size).ok_or_else(|| format!("키 규격 `{size}`을(를) 찾을 수 없습니다 (예: 8×7, 12×8)"));
    }
    let d = inp.shaft_d;
    if not_positive(d) {
        return Err("축 지름 d는 0보다 커야 합니다".into());
    }
    keyways()
        .iter()
        .find(|k| d > k.d_min - 1e-9 && d <= k.d_max + 1e-9)
        .ok_or_else(|| format!("축 지름 d = {} mm에 해당하는 평행 키 규격이 표(Ø6~500) 밖입니다", num(d, 2)))
}

fn compute_key(inp: &CalcInput) -> Result<CalcResult, String> {
    let t_nm = inp.torque_nm.ok_or_else(|| "전달 토크 `T`(N·m)를 입력하세요".to_string())?;
    if not_positive(t_nm) {
        return Err("전달 토크 T는 0보다 커야 합니다".into());
    }
    let d = inp.shaft_d;
    if not_positive(d) {
        return Err("축 지름 d는 0보다 커야 합니다".into());
    }
    let row = find_key_row(inp)?;
    let l = match inp.key_length {
        Some(v) if v > 0.0 => v,
        Some(v) => return Err(format!("키 길이 L은 0보다 커야 합니다 (입력: {v})")),
        None => default_key_length(row),
    };
    if not_positive(inp.key_tau_a) || not_positive(inp.key_sigma_a) {
        return Err("키 허용응력(τa, σa)은 0보다 커야 합니다".into());
    }
    let ft = 2.0 * t_nm * 1000.0 / d;
    let tau = ft / (row.b * l);
    let sigma_b = ft / (row.h / 2.0 * l);
    let l_min_shear = ft / (row.b * inp.key_tau_a);
    let l_min_bearing = ft / (row.h / 2.0 * inp.key_sigma_a);
    let l_min = l_min_shear.max(l_min_bearing);
    let n_shear = inp.key_tau_a / tau;
    let n_bearing = inp.key_sigma_a / sigma_b;
    let mut checks = Vec::new();
    let vs = n_verdict(n_shear);
    checks.push(check(
        "key_shear",
        "키 전단 강도",
        vs,
        format!("전단응력 τ = {:.1} MPa (허용 {:.0} MPa) · 안전율 {:.2}", tau, inp.key_tau_a, n_shear),
    ));
    let vb = n_verdict(n_bearing);
    checks.push(check(
        "key_bearing",
        "키 지압(면압) 강도",
        vb,
        format!("지압응력 σb = {:.1} MPa (허용 {:.0} MPa) · 안전율 {:.2}", sigma_b, inp.key_sigma_a, n_bearing),
    ));
    let vl = if l + 1e-9 < l_min { Verdict::Ng } else { Verdict::Ok };
    checks.push(check(
        "key_length",
        "키 길이",
        vl,
        format!("필요 최소 길이 L_min = {:.1} mm (전단 {:.1} · 지압 {:.1} mm) · 사용 L = {} mm", l_min, l_min_shear, l_min_bearing, num(l, 1)),
    ));
    if d <= row.d_min || d > row.d_max {
        checks.push(check(
            "key_fit",
            "축경 적용 범위",
            Verdict::Warn,
            format!("키 {}의 적용 축경 범위는 {} < d ≤ {} mm 입니다 (입력 d = {} mm)", row.size, num(row.d_min, 1), num(row.d_max, 1), num(d, 2)),
        ));
    }
    if l < row.l_min - 1e-9 || l > row.l_max + 1e-9 {
        checks.push(check(
            "key_standard_length",
            "표준 키 길이",
            Verdict::Warn,
            format!("권장 키 길이 범위는 {}~{} mm 입니다 (입력 L = {} mm)", num(row.l_min, 0), num(row.l_max, 0), num(l, 1)),
        ));
    }
    let inputs = vec![
        CalcRow::new("전달 토크 T", num(t_nm, 2), "N·m"),
        CalcRow::new("축 지름 d", num(d, 2), "mm"),
        CalcRow::new("키 규격 (b×h)", row.size.clone(), "mm"),
        CalcRow::new("키 길이 L", num(l, 1), "mm"),
        CalcRow::new("허용 전단응력 τa", num(inp.key_tau_a, 0), "MPa"),
        CalcRow::new("허용 지압응력 σa", num(inp.key_sigma_a, 0), "MPa"),
    ];
    let results = vec![
        CalcRow::new("접선력 Ft", num(ft, 0), "N"),
        CalcRow::new("전단응력 τ", num(tau, 1), "MPa"),
        CalcRow::new("지압응력 σb", num(sigma_b, 1), "MPa"),
        CalcRow::new("필요 최소 길이 L_min", num(l_min, 1), "mm"),
        CalcRow::new("전단 필요 길이", num(l_min_shear, 1), "mm"),
        CalcRow::new("지압 필요 길이", num(l_min_bearing, 1), "mm"),
        CalcRow::new("안전율 (전단)", num(n_shear, 2), ""),
        CalcRow::new("안전율 (지압)", num(n_bearing, 2), ""),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("keySize", json!(row.size)),
        ("b", json!(row.b)),
        ("h", json!(row.h)),
        ("t1", json!(row.t1)),
        ("t2", json!(row.t2)),
        ("length", json!(l)),
        ("tangentialForceN", json!(ft)),
        ("tauMPa", json!(tau)),
        ("sigmaBearingMPa", json!(sigma_b)),
        ("lMinMm", json!(l_min)),
        ("lMinShearMm", json!(l_min_shear)),
        ("lMinBearingMm", json!(l_min_bearing)),
        ("safetyShear", json!(n_shear)),
        ("safetyBearing", json!(n_bearing)),
    ] {
        values.insert(k.into(), v);
    }
    let title = format!("평행 키 검토 — {}×{} · d {}", row.size, num(l, 1), num(d, 2));
    let summary = format!(
        "키 {} L={} mm · d={} mm: Ft = {:.0} N · τ = {:.1} MPa · σb = {:.1} MPa · L_min = {:.1} mm ({})",
        row.size,
        num(l, 1),
        num(d, 2),
        ft,
        tau,
        sigma_b,
        l_min,
        worst(&checks).label()
    );
    Ok(finish_result(
        CalcTab::Key,
        ResultDraft {
            title,
            subtitle: "KS B 1311 / JIS B 1301 · τ = 2T/(d·b·L) · σb = 4T/(d·h·L) · L_min = max(2T/(d·b·τa), 4T/(d·h·σa))".to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ------------------------------- 4 · Bearing --------------------------------------------

/// Deep-groove ball bearing axial-load factors (e and Y by Fa/C0; NSK/ISO 281 table).
const BEARING_FA_C0: [(f64, f64, f64); 9] = [
    (0.014, 0.19, 2.30),
    (0.028, 0.22, 1.99),
    (0.056, 0.26, 1.71),
    (0.084, 0.28, 1.55),
    (0.11, 0.30, 1.45),
    (0.17, 0.34, 1.31),
    (0.28, 0.38, 1.15),
    (0.42, 0.42, 1.04),
    (0.56, 0.44, 1.00),
];

/// Interpolate (e, Y) for a `Fa/C0` ratio; clamps to the table ends.
fn bearing_xy(x: f64) -> (f64, f64) {
    let (_, e0, y0) = BEARING_FA_C0[0];
    if x <= BEARING_FA_C0[0].0 {
        return (e0, y0);
    }
    for w in BEARING_FA_C0.windows(2) {
        let (x0, e0, y0) = w[0];
        let (x1, e1, y1) = w[1];
        if x <= x1 {
            let t = (x - x0) / (x1 - x0);
            return (e0 + (e1 - e0) * t, y0 + (y1 - y0) * t);
        }
    }
    let (_, e_last, y_last) = BEARING_FA_C0[BEARING_FA_C0.len() - 1];
    (e_last, y_last)
}

fn compute_bearing(inp: &CalcInput) -> Result<CalcResult, String> {
    let row = find_bearing(&inp.bearing)
        .ok_or_else(|| format!("베어링 `{}`을(를) 찾을 수 없습니다 (KS B 2023 60/62/63 계열 33종: 6000~6310)", inp.bearing))?;
    let rating = bearing_rating(&row.size)
        .ok_or_else(|| format!("베어링 {}의 정격하중(Cr, C0r)이 표에 없습니다 — `C`(동정격, kN)를 직접 입력하세요", row.size))?;
    let c = inp.c_dyn.unwrap_or(rating.c);
    let c0 = inp.c_static.unwrap_or(rating.c0);
    if not_positive(c) || not_positive(c0) {
        return Err("기본 동정격하중 C와 정정격하중 C0는 0보다 커야 합니다".into());
    }
    if not_positive(inp.speed_rpm) {
        return Err("회전수 N(rpm)은 0보다 커야 합니다".into());
    }
    if inp.fr < 0.0 || inp.fa < 0.0 || (inp.fr == 0.0 && inp.fa == 0.0 && inp.p_override.is_none()) {
        return Err("방사하중 Fr과 축하중 Fa은 0 이상이어야 하며, 둘 다 0일 수 없습니다".into());
    }
    if not_positive(inp.load_factor) {
        return Err("하중계수 fd는 0보다 커야 합니다".into());
    }
    let (e, y, x_factor, p_eq) = if let Some(p) = inp.p_override {
        (0.0, 0.0, 1.0, p.max(0.0))
    } else {
        let x_ratio = inp.fa / c0;
        let (e, y) = bearing_xy(x_ratio);
        if inp.fa == 0.0 || (inp.fr > 0.0 && inp.fa / inp.fr <= e) { (e, y, 1.0, inp.fr) } else { (e, y, 0.56, 0.56 * inp.fr + y * inp.fa) }
    };
    let p_design = inp.load_factor * p_eq;
    if not_positive(p_design) {
        return Err("등가동하중 P가 0입니다 — Fr, Fa 또는 P를 확인하세요".into());
    }
    let l10 = (c / p_design).powi(3);
    let l10h = 1_000_000.0 / (60.0 * inp.speed_rpm) * l10;
    let target = inp.target_hours.max(0.0);
    let life_ratio = if target > 0.0 { l10h / target } else { f64::INFINITY };
    let v = if target <= 0.0 || l10h >= target {
        Verdict::Ok
    } else if l10h >= 0.8 * target {
        Verdict::Warn
    } else {
        Verdict::Ng
    };
    let msg = if target <= 0.0 {
        format!("L10h = {:.0} h (목표 수명 미지정)", l10h)
    } else if v == Verdict::Ok {
        format!("L10h = {:.0} h ≥ 목표 {} h (여유 {:.2}배)", l10h, num(target, 0), life_ratio)
    } else if v == Verdict::Warn {
        format!("L10h = {:.0} h가 목표 {} h에 약간 못 미칩니다 (여유 {:.2}배)", l10h, num(target, 0), life_ratio)
    } else {
        format!("L10h = {:.0} h < 목표 {} h (여유 {:.2}배) — C가 더 큰 베어링이나 회전수·하중 검토", l10h, num(target, 0), life_ratio)
    };
    let mut checks = vec![check("bearing_life", "베어링 수명 L10h", v, msg)];
    if inp.p_override.is_none() && inp.fa > 0.0 && inp.fr > 0.0 && inp.fa / inp.fr > 1.5 {
        checks.push(check(
            "bearing_axial",
            "축하중 비",
            Verdict::Warn,
            format!("Fa/Fr = {:.2} > 1.5 — 깊은 홈 볼 베어링에 축하중이 큰 편입니다", inp.fa / inp.fr),
        ));
    }
    let inputs = vec![
        CalcRow::new("베어링 호칭", format!("{} ({}×{}×{})", row.size, num(row.d, 0), num(row.od, 0), num(row.b, 0)), ""),
        CalcRow::new("기본 동정격하중 C", num(c, 2), "kN"),
        CalcRow::new("기본 정정격하중 C0", num(c0, 2), "kN"),
        CalcRow::new("방사하중 Fr", num(inp.fr, 2), "kN"),
        CalcRow::new("축하중 Fa", num(inp.fa, 2), "kN"),
        CalcRow::new("하중계수 fd", num(inp.load_factor, 2), ""),
        CalcRow::new("회전수 N", num(inp.speed_rpm, 0), "rpm"),
        CalcRow::new("목표 수명", num(target, 0), "h"),
    ];
    let results = vec![
        CalcRow::new("등가동하중 P", num(p_eq, 2), "kN"),
        CalcRow::new("설계하중 Pd = fd·P", num(p_design, 2), "kN"),
        CalcRow::new("수명 L10", num(l10, 1), "10⁶회"),
        CalcRow::new("수명 L10h", num(l10h, 0), "h"),
        CalcRow::new("목표 대비", num(life_ratio * 100.0, 0), "%"),
        CalcRow::new("e (Fa/C0)", num(e, 3), ""),
        CalcRow::new("Y", num(y, 2), ""),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("d", row.d),
        ("D", row.od),
        ("B", row.b),
        ("C", c),
        ("C0", c0),
        ("Fr", inp.fr),
        ("Fa", inp.fa),
        ("e", e),
        ("Y", y),
        ("X", x_factor),
        ("P", p_eq),
        ("Pd", p_design),
        ("L10", l10),
        ("L10h", l10h),
        ("lifeRatio", life_ratio),
    ] {
        values.insert(k.into(), json!(v));
    }
    let title = format!("베어링 수명 계산 — {}", row.size);
    let summary = format!(
        "{} (C = {} kN, C0 = {} kN): P = {} kN · Pd = {} kN · L10 = {} ×10⁶회 · L10h = {} h ({})",
        row.size,
        num(c, 2),
        num(c0, 2),
        num(p_eq, 2),
        num(p_design, 2),
        num(l10, 1),
        num(l10h, 0),
        worst(&checks).label()
    );
    Ok(finish_result(
        CalcTab::Bearing,
        ResultDraft {
            title,
            subtitle: "KS B 2023 / ISO 281 · L10 = (C/Pd)³ · L10h = 10⁶/(60·N)·L10 · P = 0.56·Fr + Y·Fa (Fa/Fr > e)".to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ------------------------------- 5 · Spur gear ------------------------------------------

fn compute_gear(inp: &CalcInput) -> Result<CalcResult, String> {
    let m = inp.module;
    if not_positive(m) {
        return Err("모듈 m은 0보다 커야 합니다".into());
    }
    if inp.z1 < 2 || inp.z2 < 2 {
        return Err("잇수 z1, z2는 각각 2 이상이어야 합니다".into());
    }
    if !(inp.alpha_deg > 0.0 && inp.alpha_deg < 45.0) {
        return Err("압력각 α는 0°와 45° 사이여야 합니다 (표준 20°)".into());
    }
    let (z1, z2) = (f64::from(inp.z1), f64::from(inp.z2));
    let alpha = inp.alpha_deg.to_radians();
    let d1 = m * z1;
    let d2 = m * z2;
    let da1 = m * (z1 + 2.0);
    let da2 = m * (z2 + 2.0);
    let df1 = m * (z1 - 2.5);
    let df2 = m * (z2 - 2.5);
    let db1 = d1 * alpha.cos();
    let db2 = d2 * alpha.cos();
    let a = m * (z1 + z2) / 2.0;
    let i = z2 / z1;
    let pitch = PI * m;
    let inputs = vec![
        CalcRow::new("모듈 m", num(m, 2), "mm"),
        CalcRow::new("잇수 z1 / z2", format!("{} / {}", inp.z1, inp.z2), ""),
        CalcRow::new("압력각 α", num(inp.alpha_deg, 1), "°"),
        CalcRow::new("이폭 b", inp.face_width.map_or_else(|| "—".into(), |b| num(b, 1)), "mm"),
        CalcRow::new("전달 토크 T1", inp.torque_nm.map_or_else(|| "—".into(), |t| num(t, 2)), "N·m"),
    ];
    let mut results = vec![
        CalcRow::new("피치원 지름 d1 / d2", format!("{} / {}", num(d1, 2), num(d2, 2)), "mm"),
        CalcRow::new("이끝원 지름 da1 / da2", format!("{} / {}", num(da1, 2), num(da2, 2)), "mm"),
        CalcRow::new("이뿌리원 지름 df1 / df2", format!("{} / {}", num(df1, 2), num(df2, 2)), "mm"),
        CalcRow::new("기초원 지름 db1 / db2", format!("{} / {}", num(db1, 2), num(db2, 2)), "mm"),
        CalcRow::new("중심거리 a", num(a, 2), "mm"),
        CalcRow::new("기어비 i", num(i, 3), ""),
        CalcRow::new("원주피치 p", num(pitch, 2), "mm"),
        CalcRow::new("전체 이높이 h", num(2.25 * m, 2), "mm"),
    ];
    let mut checks = Vec::new();
    let mut values = Map::new();
    for (k, v) in [
        ("m", m),
        ("z1", f64::from(inp.z1)),
        ("z2", f64::from(inp.z2)),
        ("alphaDeg", inp.alpha_deg),
        ("d1", d1),
        ("d2", d2),
        ("da1", da1),
        ("da2", da2),
        ("df1", df1),
        ("df2", df2),
        ("db1", db1),
        ("db2", db2),
        ("centerDistance", a),
        ("ratio", i),
        ("circularPitch", pitch),
    ] {
        values.insert(k.into(), json!(v));
    }
    if inp.z1 < 17 && (inp.alpha_deg - 20.0).abs() < 1e-9 {
        checks.push(check(
            "gear_undercut",
            "언더컷",
            Verdict::Warn,
            format!("z1 = {} < 17: 20° 표준 치형에서 언더컷이 생길 수 있습니다 (전위 치형 또는 z ≥ 17 권장)", inp.z1),
        ));
    }
    if i > 6.0 {
        checks.push(check("gear_ratio", "기어비", Verdict::Warn, format!("기어비 i = {:.2} > 6: 1단 감속으로는 무리입니다 (2단 감속 검토)", i)));
    }
    match (inp.torque_nm, inp.face_width) {
        (Some(t), Some(b)) if t > 0.0 && b > 0.0 => {
            let ft = 2.0 * t * 1000.0 / d1;
            let y1 = 0.484 - 2.87 / z1;
            let y2 = 0.484 - 2.87 / z2;
            if !(y1 > 0.0 && y2 > 0.0) {
                return Err("잇수가 너무 적어 Lewis 계수를 계산할 수 없습니다".into());
            }
            let sigma1 = ft / (b * m * y1);
            let sigma2 = ft / (b * m * y2);
            let sigma = sigma1.max(sigma2);
            let sigma_a = inp.gear_sigma_a;
            let n = sigma_a / sigma;
            let v = n_verdict(n);
            let msg = if v == Verdict::Ng {
                format!("Lewis 굽힘응력 σ = {:.1} MPa > 허용 {:.0} MPa (Ft = {:.0} N, Y = {:.3}, n = {:.2})", sigma, sigma_a, ft, y1, n)
            } else {
                format!("Lewis 굽힘응력 σ = {:.1} MPa · 허용 {:.0} MPa · 안전율 n = {:.2} (Ft = {:.0} N)", sigma, sigma_a, n, ft)
            };
            checks.push(check("gear_lewis", "Lewis 굽힘 강도", v, msg));
            results.push(CalcRow::new("접선력 Ft", num(ft, 0), "N"));
            results.push(CalcRow::new("Lewis 계수 Y1 / Y2", format!("{} / {}", num(y1, 3), num(y2, 3)), ""));
            results.push(CalcRow::new("굽힘응력 σ", num(sigma, 1), "MPa"));
            results.push(CalcRow::new("허용 굽힘응력 σa", num(sigma_a, 0), "MPa"));
            results.push(CalcRow::new("안전율 n", num(n, 2), ""));
            for (k, v) in [
                ("faceWidth", b),
                ("torqueNm", t),
                ("tangentialForce", ft),
                ("lewisY1", y1),
                ("lewisY2", y2),
                ("bendingMPa", sigma),
                ("allowBendingMPa", sigma_a),
                ("safetyFactor", n),
            ] {
                values.insert(k.into(), json!(v));
            }
        }
        (Some(t), None) if t > 0.0 => {
            checks.push(check("gear_lewis", "Lewis 굽힘 강도", Verdict::Warn, "이폭 b를 입력하면 Lewis 굽힘 강도 검토를 합니다".into()));
        }
        _ => {}
    }
    if checks.is_empty() {
        checks.push(check("gear_geometry", "치수 계산", Verdict::Ok, format!("표준 평기어 치수 계산 완료 (i = {:.2}, a = {} mm)", i, num(a, 2))));
    }
    let title = format!("평기어 계산 — m{} · z1 {} · z2 {}", num(m, 2), inp.z1, inp.z2);
    let summary = format!(
        "m{} z1={} z2={}: d1 = {} mm · d2 = {} mm · a = {} mm · i = {:.2} ({})",
        num(m, 2),
        inp.z1,
        inp.z2,
        num(d1, 2),
        num(d2, 2),
        num(a, 2),
        i,
        worst(&checks).label()
    );
    Ok(finish_result(
        CalcTab::Gear,
        ResultDraft {
            title,
            // KS B 1403 is withdrawn (old V-belt standard) and KS B 0204 is metric fine thread; the
            // current gear standards are KS B ISO 54 (modules) and KS B ISO 53 (basic rack profile).
            subtitle: "KS B ISO 54 / KS B ISO 53 · d = m·z · da = m(z+2) · df = m(z−2.5) · a = m(z1+z2)/2 · Lewis 20° 근사 σ = Ft/(b·m·Y)"
                .to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ------------------------------- 6 · V-belt ---------------------------------------------

fn compute_vbelt(inp: &CalcInput) -> Result<CalcResult, String> {
    let sec = vbelt_section(&inp.section).ok_or_else(|| format!("알 수 없는 V벨트 형 `{}`: M, A, B, C", inp.section))?;
    if not_positive(inp.d1) || not_positive(inp.d2) {
        return Err("풀리 피치 지름 D1, D2는 0보다 커야 합니다".into());
    }
    if not_positive(inp.speed1) {
        return Err("풀리 1 회전수 N1(rpm)은 0보다 커야 합니다".into());
    }
    let delta = inp.d2 - inp.d1;
    // Belt length wrapped on the two pulley halves alone, and the shortest L that still yields a
    // positive center distance: L(C) = 2C + π(D1+D2)/2 + Δ²/(4C) has its minimum at C = |Δ|/(2√2).
    let half_arc = PI * (inp.d1 + inp.d2) / 2.0;
    let l_min = half_arc + 2.0_f64.sqrt() * delta.abs();
    if let Some(l) = inp.belt_length
        && not_positive(l)
    {
        return Err(format!("벨트 길이 L은 0보다 커야 합니다 (입력: {})", num(l, 1)));
    }
    if let Some(c) = inp.center
        && not_positive(c)
    {
        return Err(format!("축간 거리 C는 0보다 커야 합니다 (입력: {})", num(c, 1)));
    }
    let (c, l) = match (inp.center, inp.belt_length) {
        (Some(c), l_given) => {
            let l_calc = 2.0 * c + half_arc + delta * delta / (4.0 * c);
            if let Some(l_given) = l_given {
                // Both C and L given: C fixes the belt length, so a clearly different L is refused
                // instead of showing geometry and length that do not belong together.
                if (l_given - l_calc).abs() > (0.005 * l_calc).max(1.0) {
                    return Err(format!(
                        "축간 거리 C = {} mm에서 벨트 피치 길이는 L = {} mm입니다 — 입력한 L = {} mm와 맞지 않습니다 (C 또는 L 중 하나만 입력하세요)",
                        num(c, 1),
                        num(l_calc, 1),
                        num(l_given, 1)
                    ));
                }
            }
            (c, l_calc)
        }
        (None, Some(l)) => {
            if l <= half_arc + 1e-9 {
                return Err(format!(
                    "벨트 길이 L = {} mm가 너무 짧습니다 — 두 풀리 반원 합 π(D1+D2)/2 = {} mm보다 길어야 합니다 (D1 {}, D2 {})",
                    num(l, 1),
                    num(half_arc, 1),
                    num(inp.d1, 1),
                    num(inp.d2, 1)
                ));
            }
            let b = l - half_arc;
            let disc = b * b - 2.0 * delta * delta;
            if disc < 0.0 {
                return Err(format!(
                    "벨트 길이 L = {} mm가 너무 짧아 풀리에 감기지 않습니다 — 최소 길이 L_min = {} mm 이상이어야 합니다 (D1 {}, D2 {})",
                    num(l, 1),
                    num(l_min, 1),
                    num(inp.d1, 1),
                    num(inp.d2, 1)
                ));
            }
            let c = (b + disc.sqrt()) / 4.0;
            if not_positive(c) {
                return Err(format!(
                    "벨트 길이 L = {} mm로는 축간 거리 C를 풀 수 없습니다 — 최소 길이 L_min = {} mm 이상이어야 합니다 (D1 {}, D2 {})",
                    num(l, 1),
                    num(l_min, 1),
                    num(inp.d1, 1),
                    num(inp.d2, 1)
                ));
            }
            (c, l)
        }
        _ => return Err("축간 거리 `C`(mm) 또는 벨트 길이 `L`(mm) 중 하나를 입력하세요".into()),
    };
    let ratio_arg = delta / (2.0 * c);
    if ratio_arg.abs() > 1.0 {
        return Err(format!("D2−D1 = {} mm가 2C = {} mm보다 커서 벨트가 풀리에 감기지 않습니다", num(delta, 1), num(2.0 * c, 1)));
    }
    let asin = ratio_arg.asin().to_degrees();
    let theta1 = 180.0 - 2.0 * asin;
    let theta2 = 180.0 + 2.0 * asin;
    let theta_min = theta1.min(theta2);
    let v = PI * inp.d1 * inp.speed1 / 60000.0;
    let i = inp.d2 / inp.d1;
    let n2 = inp.speed1 * inp.d1 / inp.d2;
    let mut checks = Vec::new();
    let vt = if theta_min >= 120.0 {
        Verdict::Ok
    } else if theta_min >= 90.0 {
        Verdict::Warn
    } else {
        Verdict::Ng
    };
    let tmsg = if vt == Verdict::Ok {
        format!("감기각 θ1 = {:.1}° (작은 풀리 {:.1}°) ≥ 120° 권장", theta1, theta_min)
    } else if vt == Verdict::Warn {
        format!("감기각 θ1 = {:.1}° (작은 풀리 {:.1}°) < 120° 권장 — 축간 거리를 늘리거나 지름비를 줄이세요", theta1, theta_min)
    } else {
        format!("감기각 θ1 = {:.1}° (작은 풀리 {:.1}°) < 90° — 미끄러짐이 커 사용할 수 없습니다", theta1, theta_min)
    };
    checks.push(check("vbelt_wrap", "감기각", vt, tmsg));
    let vv = if v <= 25.0 {
        Verdict::Ok
    } else if v <= 30.0 {
        Verdict::Warn
    } else {
        Verdict::Ng
    };
    let vmsg = if vv == Verdict::Ok {
        format!("벨트 속도 v = {:.2} m/s ≤ 25 m/s (권장 10~20 m/s)", v)
    } else if vv == Verdict::Warn {
        format!("벨트 속도 v = {:.2} m/s > 25 m/s — 풀리 지름·회전수를 줄이세요 (최대 30 m/s)", v)
    } else {
        format!("벨트 속도 v = {:.2} m/s > 30 m/s — 사용할 수 없습니다", v)
    };
    checks.push(check("vbelt_speed", "벨트 속도", vv, vmsg));
    let min_d = inp.d1.min(inp.d2);
    let vp = if min_d + 1e-9 >= sec.min_pitch_dia { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "vbelt_pulley",
        "최소 풀리 지름",
        vp,
        if vp == Verdict::Ok {
            format!("풀리 지름 {} mm ≥ {}형 최소 호칭지름 {} mm", num(min_d, 1), sec.key, num(sec.min_pitch_dia, 0))
        } else {
            format!("풀리 지름 {} mm < {}형 최소 호칭지름 {} mm — 벨트 수명이 짧아집니다", num(min_d, 1), sec.key, num(sec.min_pitch_dia, 0))
        },
    ));
    let inputs = vec![
        CalcRow::new("벨트 형", sec.key, ""),
        CalcRow::new("단면 윗폭×높이", format!("{}×{}", num(sec.top, 1), num(sec.height, 1)), "mm"),
        CalcRow::new("피치 지름 D1 / D2", format!("{} / {}", num(inp.d1, 1), num(inp.d2, 1)), "mm"),
        CalcRow::new("축간 거리 C", num(c, 1), "mm"),
        CalcRow::new("벨트 길이 L", num(l, 1), "mm"),
        CalcRow::new("풀리 1 회전수 N1", num(inp.speed1, 0), "rpm"),
    ];
    let results = vec![
        CalcRow::new("벨트 피치 길이 L", num(l, 1), "mm"),
        CalcRow::new("축간 거리 C", num(c, 1), "mm"),
        CalcRow::new("감기각 θ1", num(theta1, 1), "°"),
        CalcRow::new("작은 풀리 감기각", num(theta_min, 1), "°"),
        CalcRow::new("벨트 속도 v", num(v, 2), "m/s"),
        CalcRow::new("회전비 i", num(i, 3), ""),
        CalcRow::new("풀리 2 회전수 N2", num(n2, 1), "rpm"),
        CalcRow::new("최소 호칭지름", num(sec.min_pitch_dia, 0), "mm"),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("sectionTop", sec.top),
        ("sectionHeight", sec.height),
        ("pitchWidth", sec.pitch_width),
        ("minPitchDia", sec.min_pitch_dia),
        ("D1", inp.d1),
        ("D2", inp.d2),
        ("C", c),
        ("L", l),
        ("theta1Deg", theta1),
        ("thetaMinDeg", theta_min),
        ("beltSpeed", v),
        ("ratio", i),
        ("N2", n2),
    ] {
        values.insert(k.into(), json!(v));
    }
    let title = format!("V벨트 계산 — {} · D1 {} · D2 {}", sec.key, num(inp.d1, 1), num(inp.d2, 1));
    let summary = format!(
        "{}형 D1={} D2={}: L = {} mm · C = {} mm · θ1 = {:.1}° · v = {:.2} m/s · i = {:.2} ({})",
        sec.key,
        num(inp.d1, 1),
        num(inp.d2, 1),
        num(l, 1),
        num(c, 1),
        theta1,
        v,
        i,
        worst(&checks).label()
    );
    Ok(finish_result(
        CalcTab::Vbelt,
        ResultDraft {
            title,
            subtitle: "KS M 6535 / KS B 1400 · L = 2C + π(D1+D2)/2 + (D2−D1)²/(4C) · θ1 = 180° − 2·asin((D2−D1)/(2C)) · v = π·D1·N1/60000"
                .to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ---------------------------------------------------------------------------------------------
// JSON / summary table
// ---------------------------------------------------------------------------------------------

fn rows_json(rows: &[CalcRow]) -> Value {
    json!(rows.iter().map(|r| json!({ "label": r.label, "value": r.value, "unit": r.unit })).collect::<Vec<_>>())
}

fn checks_json(checks: &[KsCheck]) -> Value {
    json!(checks.iter().map(|c| json!({ "id": c.id, "label": c.label, "verdict": c.verdict.key(), "message": c.message })).collect::<Vec<_>>())
}

/// JSON output of a calculation (`kscalc` without insertion).
pub fn calc_json(res: &CalcResult) -> Value {
    let mut m = Map::new();
    m.insert("tab".into(), json!(res.tab.key()));
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("inputs".into(), rows_json(&res.inputs));
    m.insert("results".into(), rows_json(&res.results));
    m.insert("checks".into(), checks_json(&res.checks));
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert("verdictLabel".into(), json!(res.verdict.label()));
    m.insert("summary".into(), json!(res.summary));
    for (k, v) in &res.values {
        m.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(m)
}

/// Width of a Hangul-heavy text estimate for Windows Korean fonts: ASCII letters and digits run
/// about 0.8·h (not 0.62·h) and Hangul reaches about 1.3·h, so keep generous per-character widths
/// plus 15% slack. Right-column values are also natively right-aligned, so a slightly wider font
/// grows into the slack towards the column rule instead of past the right border.
fn cell_w(text: &str, h: f64) -> f64 {
    let units: f64 = text.chars().map(|c| if c.is_ascii() { 0.78 } else { 1.3 }).sum();
    units * h * 1.15
}

struct Sheet {
    th: f64,
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
    outline: Vec<Vec<Vec2>>,
    thin: Vec<Vec<Vec2>>,
    labels: Vec<KsText>,
}

impl Sheet {
    fn line(&mut self, a: Vec2, b: Vec2) {
        if (b - a).len() > 1e-9 {
            self.outline.push(vec![a, b]);
        }
    }
    fn text(&mut self, at: Vec2, s: &str, h: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: h, rotation: 0.0, right: false });
    }
    /// Right-aligned text: `at` is the right end of the baseline (`HAlign::Right`).
    fn right_text(&mut self, at: Vec2, s: &str, h: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: h, rotation: 0.0, right: true });
    }
    fn finish(self) -> KsDrawing {
        let pad = 2.0 * self.th;
        let min = Vec2::new(self.x0 - pad, self.y0 - self.h - pad);
        let max = Vec2::new(self.x0 + self.w + pad, self.y0 + pad);
        let b = Bounds2 { min, max };
        KsDrawing { outline: self.outline, thin: self.thin, center: Vec::new(), dims: Vec::new(), labels: self.labels, bounds: b, preview_bounds: b }
    }
}

/// Build the drawing of the calculation summary table (title + inputs + results + verdict),
/// with its top-left corner at the origin. Insert it at `at` by translating every point/label.
///
/// Layout (units mm at text height `text_h`): a title band above a ruled two-column table
/// (`항목` left, `값` right-aligned with native `HAlign::Right`). A separator rule divides inputs
/// from the results and the last row shows the verdict. Horizontal padding (1.2·h) and generous
/// width estimates leave room for wide Windows Korean fonts; right-column values are anchored
/// at the right padding line, so an even wider font grows leftward inside the cell and can never
/// cross the right border.
pub fn calc_table_drawing(res: &CalcResult, text_h: f64) -> Result<KsDrawing, String> {
    if !text_h.is_finite() || !(1.0..=20.0).contains(&text_h) {
        return Err(format!("`textHeight`은(는) 1~20 mm여야 합니다 (입력: {text_h})"));
    }
    let th = text_h;
    let pad_x = 1.2 * th;
    let row_h = 2.6 * th;
    let title_h = th * 1.25;
    // Column widths from all rows.
    let mut w_label = cell_w("항목", th);
    let mut w_value = cell_w("값", th);
    for r in res.inputs.iter().chain(res.results.iter()) {
        w_label = w_label.max(cell_w(&r.label, th));
        w_value = w_value.max(cell_w(&r.text(), th));
    }
    w_label = w_label.max(cell_w("판정", th));
    w_value = w_value.max(cell_w(res.verdict.label(), th));
    let w_label = w_label + 2.0 * pad_x;
    let w_value = w_value + 2.0 * pad_x;
    let w = w_label + w_value;
    // Row plan: a column-header row, "입력" section rows, "계산 결과" section rows, then the verdict.
    let mut rows: Vec<(RowKind, String)> = Vec::new();
    rows.push((RowKind::Header, String::new()));
    rows.push((RowKind::Section, "입력".into()));
    for r in &res.inputs {
        rows.push((RowKind::Data, format!("{}\t{}", r.label, r.text())));
    }
    rows.push((RowKind::Section, "계산 결과".into()));
    for r in &res.results {
        rows.push((RowKind::Data, format!("{}\t{}", r.label, r.text())));
    }
    rows.push((RowKind::Data, format!("판정\t{}", res.verdict.label())));
    let title_text = res.title.clone();
    let title_w = cell_w(&title_text, title_h) + 2.0 * pad_x;
    let total_w = w.max(title_w);
    let title_band = 2.8 * th;
    let body_h = row_h * rows.len() as f64;
    let total_h = title_band + body_h;
    // Top-left at origin: title baseline in the title band, table below it.
    let mut sh = Sheet { th, x0: 0.0, y0: 0.0, w: total_w, h: total_h, outline: Vec::new(), thin: Vec::new(), labels: Vec::new() };
    // Outer border.
    sh.line(Vec2::new(0.0, 0.0), Vec2::new(total_w, 0.0));
    sh.line(Vec2::new(total_w, 0.0), Vec2::new(total_w, -total_h));
    sh.line(Vec2::new(total_w, -total_h), Vec2::new(0.0, -total_h));
    sh.line(Vec2::new(0.0, -total_h), Vec2::new(0.0, 0.0));
    // Title band bottom.
    sh.line(Vec2::new(0.0, -title_band), Vec2::new(total_w, -title_band));
    sh.text(Vec2::new(pad_x, -title_band + (title_band - title_h) * 0.5), &title_text, title_h);
    // Table rows.
    let mut y = -title_band;
    let x_mid = w_label.min(total_w - w_value);
    let right_x = total_w - pad_x;
    for (kind, text) in &rows {
        let bottom = y - row_h;
        sh.line(Vec2::new(0.0, bottom), Vec2::new(total_w, bottom));
        let base = bottom + (row_h - th) * 0.5;
        match kind {
            RowKind::Header => {
                sh.text(Vec2::new(pad_x, base), "항목", th);
                sh.right_text(Vec2::new(right_x, base), "값", th);
            }
            RowKind::Section => {
                sh.text(Vec2::new(pad_x, base), text, th);
            }
            RowKind::Data => {
                let (label, value) = text.split_once('\t').unwrap_or((text.as_str(), ""));
                sh.text(Vec2::new(pad_x, base), label, th);
                sh.right_text(Vec2::new(right_x, base), value, th);
            }
        }
        y = bottom;
    }
    // Column divider runs from the header row down to the bottom (inside the outer border).
    sh.line(Vec2::new(x_mid, -title_band), Vec2::new(x_mid, -total_h));
    Ok(sh.finish())
}

enum RowKind {
    Header,
    Section,
    Data,
}

/// Translate a summary table drawing so its top-left corner lands at `at`.
pub fn translate_drawing(d: &KsDrawing, at: Vec2) -> KsDrawing {
    let tr = |p: Vec2| p + at;
    let map_lines = |ls: &[Vec<Vec2>]| ls.iter().map(|l| l.iter().map(|p| tr(*p)).collect()).collect::<Vec<_>>();
    let labels = d
        .labels
        .iter()
        .map(|t| KsText { at: tr(t.at), text: t.text.clone(), height: t.height, rotation: t.rotation, right: t.right })
        .collect::<Vec<_>>();
    KsDrawing {
        outline: map_lines(&d.outline),
        thin: map_lines(&d.thin),
        center: map_lines(&d.center),
        dims: map_lines(&d.dims),
        labels,
        bounds: Bounds2 { min: tr(d.bounds.min), max: tr(d.bounds.max) },
        preview_bounds: Bounds2 { min: tr(d.preview_bounds.min), max: tr(d.preview_bounds.max) },
    }
}

/// All bolt call sizes offered for the bolt tab (`M3`…`M36`, from v1 `fasteners.tsv`).
pub fn bolt_sizes() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = super::sizes_of(PartKind::HexBoltPartial, Series::Ks)
        .into_iter()
        .filter(|s| s.trim_start_matches('M').parse::<f64>().is_ok_and(|d| (3.0..=36.0).contains(&d)))
        .collect();
    v.sort_by(|a, b| {
        let fa = a.trim_start_matches('M').parse::<f64>().unwrap_or(0.0);
        let fb = b.trim_start_matches('M').parse::<f64>().unwrap_or(0.0);
        fa.total_cmp(&fb)
    });
    v
}

/// Bearing designations offered for the bearing tab (all 33 v4 rows, 6000–6310).
pub fn bearing_sizes() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = bearings().iter().map(|b| b.size.as_str()).collect();
    v.sort_by_key(|s| (**s).to_string());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn bolt_hand_calculation() {
        let inp = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "K": 0.2, "T": 50 })).unwrap();
        let r = compute_calc(&inp).unwrap();
        // M12 P=1.75: d2=10.863, d3=9.853, avg 10.358 -> As = 84.27 mm² (standard 84.3)
        let as_mm2 = r.values["stressArea"].as_f64().unwrap();
        close(as_mm2, 84.27, 0.05);
        let f = 50.0 * 1000.0 / (0.2 * 12.0);
        close(r.values["preloadKN"].as_f64().unwrap(), f / 1000.0, 1e-9);
        close(r.values["sigmaT"].as_f64().unwrap(), f / as_mm2, 0.05);
        close(r.values["sigmaVm"].as_f64().unwrap(), f / as_mm2, 0.05);
        close(r.values["safetyFactor"].as_f64().unwrap(), 640.0 / (f / as_mm2), 0.01);
        assert_eq!(r.verdict, Verdict::Ok);
        // With shear V: von Mises = sqrt(σt² + 3τ²).
        let inp = CalcInput { shear_kn: 15.0, ..inp };
        let r2 = compute_calc(&inp).unwrap();
        let st = f / as_mm2;
        let tau = 15_000.0 / as_mm2;
        close(r2.values["sigmaVm"].as_f64().unwrap(), (st * st + 3.0 * tau * tau).sqrt(), 0.05);
        // 12.9 grade at high torque fails.
        let bad = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "4.8", "T": 150 })).unwrap();
        assert_eq!(compute_calc(&bad).unwrap().verdict, Verdict::Ng);
        // Preload input gives T = K·F·d.
        let f_in = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "K": 0.2, "F": 30 })).unwrap();
        let rf = compute_calc(&f_in).unwrap();
        close(rf.values["torqueNm"].as_f64().unwrap(), 0.2 * 30_000.0 * 12.0 / 1000.0, 1e-9);
        // Unknown grade or missing torque is refused.
        assert!(parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "6.6" })).is_ok());
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "6.6" })).unwrap()).is_err());
        let none = CalcInput { torque_nm: None, preload_kn: None, ..CalcInput::defaults(CalcTab::Bolt) };
        assert!(compute_calc(&none).is_err(), "neither T nor F is refused");
    }

    #[test]
    fn shaft_hand_calculation() {
        // 5.5 kW, 1450 rpm, τa = 66 MPa: T = 9550·5.5/1450 = 36.224 N·m; d_min = 17.2·cbrt(0.5488) = 14.08 mm.
        let inp = parse_calc_params(&json!({ "tab": "shaft", "P": 5.5, "N": 1450, "material": "SM45C", "d": 20 })).unwrap();
        let r = compute_calc(&inp).unwrap();
        let t = 9550.0 * 5.5 / 1450.0;
        close(r.values["torqueNm"].as_f64().unwrap(), t, 1e-6);
        close(r.values["tauAllowMPa"].as_f64().unwrap(), 66.0, 1e-9);
        // Exact hand expression from the unrounded T (using the rounded 36.224 shifts d_min by 1.8e-5 mm).
        close(r.values["dMinMm"].as_f64().unwrap(), (16.0 * t * 1000.0 / (PI * 66.0)).cbrt(), 1e-9);
        close(r.values["dMinMm"].as_f64().unwrap(), 14.08, 0.02);
        assert_eq!(r.verdict, Verdict::Ok);
        // Bending + torsion: Te = sqrt(T² + M²); 300 N·m M with 119.37 N·m T -> Te = 322.9 N·m.
        let inp2 = parse_calc_params(&json!({ "tab": "shaft", "P": 15, "N": 1200, "M": 300, "tauA": 44, "d": 30 })).unwrap();
        let r2 = compute_calc(&inp2).unwrap();
        close(r2.values["equivTorqueNm"].as_f64().unwrap(), (119.375_f64.powi(2) + 300.0_f64.powi(2)).sqrt(), 1e-3);
        assert_eq!(r2.verdict, Verdict::Ng, "d=30 < d_min≈33.5 mm with τa=44");
        let inp3 = parse_calc_params(&json!({ "tab": "shaft", "P": 15, "N": 1200, "M": 300, "tauA": 44, "d": 40 })).unwrap();
        assert_eq!(compute_calc(&inp3).unwrap().verdict, Verdict::Ok);
        // No diameter: gives the minimum diameter as an OK informational check.
        let inp4 = parse_calc_params(&json!({ "tab": "shaft", "P": 5.5, "N": 1450 })).unwrap();
        let r4 = compute_calc(&inp4).unwrap();
        assert_eq!(r4.verdict, Verdict::Ok);
        assert!(r4.values.get("tauActualMPa").is_none());
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "shaft", "P": 0, "N": 1450 })).unwrap()).is_err());
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "shaft", "P": 5, "N": 1450, "material": "UNOBTAINIUM" })).unwrap()).is_err());
    }

    #[test]
    fn key_hand_calculation() {
        // d=40 -> 12×8 (38<d≤44, L default 40): T=119.4 N·m -> Ft=5970 N, τ=12.4 MPa, σb=37.3 MPa.
        let inp = parse_calc_params(&json!({ "tab": "key", "T": 119.4, "d": 40, "L": 40 })).unwrap();
        let r = compute_calc(&inp).unwrap();
        assert_eq!(r.values["keySize"], json!("12×8"));
        let ft = 2.0 * 119_400.0 / 40.0;
        close(r.values["tangentialForceN"].as_f64().unwrap(), ft, 1e-6);
        close(r.values["tauMPa"].as_f64().unwrap(), ft / (12.0 * 40.0), 1e-6);
        close(r.values["sigmaBearingMPa"].as_f64().unwrap(), ft / (4.0 * 40.0), 1e-6);
        close(r.values["lMinShearMm"].as_f64().unwrap(), ft / (12.0 * 66.0), 1e-6);
        close(r.values["lMinBearingMm"].as_f64().unwrap(), ft / (4.0 * 115.0), 1e-6);
        close(r.values["lMinMm"].as_f64().unwrap(), (ft / (4.0 * 115.0)).max(ft / (12.0 * 66.0)), 1e-6);
        assert_eq!(r.verdict, Verdict::Ok);
        // Overload: T = 1000 N·m, d=40, 12×8, L=40 -> τ=104 MPa > 66 (Ng) and σb=312 > 115 (Ng).
        let bad = compute_calc(&parse_calc_params(&json!({ "tab": "key", "T": 1000, "d": 40, "L": 40 })).unwrap()).unwrap();
        assert_eq!(bad.verdict, Verdict::Ng);
        // Short key: L < L_min.
        let short = compute_calc(&parse_calc_params(&json!({ "tab": "key", "T": 119.4, "d": 40, "L": 10 })).unwrap()).unwrap();
        assert_eq!(short.verdict, Verdict::Ng);
        assert!(short.checks.iter().any(|c| c.id == "key_length" && c.verdict == Verdict::Ng));
        // Explicit key size and d outside the table range warns.
        let warn = compute_calc(&parse_calc_params(&json!({ "tab": "key", "T": 119.4, "d": 20, "size": "12×8", "L": 40 })).unwrap()).unwrap();
        assert_eq!(warn.verdict, Verdict::Warn);
        assert!(warn.checks.iter().any(|c| c.id == "key_fit"));
        // d with no key in the table is an error.
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "key", "T": 10, "d": 700 })).unwrap()).is_err());
    }

    #[test]
    fn bearing_hand_calculation() {
        // 6204 Cr = 14.1 kN. Fr = 2 kN, Fa = 0, fd = 1.2 -> Pd = 2.4 kN, L10 = (14.1/2.4)^3 = 202.8 Mrev,
        // L10h = 10^6/(60·1450)·202.8 = 2331 h (ISO 281). A 2000 h target passes; the default 20000 h does not.
        let inp = parse_calc_params(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 2.0, "Fa": 0.0, "fd": 1.2, "N": 1450, "targetHours": 2000 }))
            .unwrap();
        let r = compute_calc(&inp).unwrap();
        close(r.values["C"].as_f64().unwrap(), 14.1, 1e-9);
        close(r.values["C0"].as_f64().unwrap(), 6.6, 1e-9);
        let pd = 1.2 * 2.0;
        close(r.values["Pd"].as_f64().unwrap(), pd, 1e-9);
        let l10 = (14.1_f64 / pd).powi(3);
        close(r.values["L10"].as_f64().unwrap(), l10, 1e-6);
        let l10h = 1_000_000.0 / (60.0 * 1450.0) * l10;
        close(r.values["L10h"].as_f64().unwrap(), l10h, 1e-3);
        close(l10h, 2331.0, 2.0);
        assert!(r.values["L10h"].as_f64().unwrap() > 2000.0);
        assert_eq!(r.verdict, Verdict::Ok);
        // The same bearing asked for the default 20000 h target falls short -> NG.
        let long =
            parse_calc_params(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 2.0, "Fa": 0.0, "fd": 1.2, "N": 1450, "targetHours": 20000 }))
                .unwrap();
        assert_eq!(compute_calc(&long).unwrap().verdict, Verdict::Ng, "2331 h < 20000 h target");
        // Axial load: Fa/C0 = 1/6.6 = 0.1515 -> e≈0.328, Y≈1.35; Fa/Fr = 0.5 > e -> P = 0.56·1 + Y·1.
        let ax =
            compute_calc(&parse_calc_params(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 1.0, "Fa": 1.0, "fd": 1.0, "N": 1450 })).unwrap())
                .unwrap();
        let x = 1.0 / 6.6;
        let (e, y) = bearing_xy(x);
        let (_, e0, y0) = BEARING_FA_C0[4];
        let (_, e1, y1) = BEARING_FA_C0[5];
        let tt = (x - 0.11) / (0.17 - 0.11);
        close(e, e0 + (e1 - e0) * tt, 1e-9);
        close(y, y0 + (y1 - y0) * tt, 1e-9);
        close(ax.values["P"].as_f64().unwrap(), 0.56 * 1.0 + y * 1.0, 1e-9);
        close(ax.values["e"].as_f64().unwrap(), e, 1e-9);
        // Custom C override and equivalent P override.
        let custom =
            compute_calc(&parse_calc_params(&json!({ "tab": "bearing", "bearing": "6204", "C": 20.0, "P": 5.0, "fd": 1.0, "N": 1000 })).unwrap())
                .unwrap();
        close(custom.values["L10"].as_f64().unwrap(), 64.0, 1e-9);
        // Overload fails life target.
        let bad = compute_calc(
            &parse_calc_params(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 10.0, "fd": 1.5, "N": 1450, "targetHours": 20000 })).unwrap(),
        )
        .unwrap();
        assert_eq!(bad.verdict, Verdict::Ng);
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "bearing", "bearing": "9999", "Fr": 1.0 })).unwrap()).is_err());
        assert_eq!(bearing_ratings().len(), 33);
        assert_eq!(bearings().len(), 33);
        for b in bearings() {
            assert!(bearing_rating(&b.size).is_some(), "rating for {}", b.size);
        }
    }

    #[test]
    fn gear_hand_calculation() {
        let inp = parse_calc_params(&json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40, "alpha": 20, "b": 20, "T": 50 })).unwrap();
        let r = compute_calc(&inp).unwrap();
        assert_eq!(r.values["d1"], json!(40.0));
        assert_eq!(r.values["d2"], json!(80.0));
        assert_eq!(r.values["da1"], json!(44.0));
        assert_eq!(r.values["da2"], json!(84.0));
        assert_eq!(r.values["df1"], json!(35.0));
        assert_eq!(r.values["df2"], json!(75.0));
        assert_eq!(r.values["centerDistance"], json!(60.0));
        assert_eq!(r.values["ratio"], json!(2.0));
        close(r.values["db1"].as_f64().unwrap(), 40.0 * 20.0_f64.to_radians().cos(), 1e-9);
        // Lewis: Ft = 2·50000/40 = 2500 N; Y = 0.484 − 2.87/20 = 0.3405; σ = 2500/(20·2·0.3405) = 183.6 MPa.
        let y = 0.484 - 2.87 / 20.0;
        close(r.values["tangentialForce"].as_f64().unwrap(), 2500.0, 1e-9);
        close(r.values["lewisY1"].as_f64().unwrap(), y, 1e-12);
        close(r.values["bendingMPa"].as_f64().unwrap(), 2500.0 / (20.0 * 2.0 * y), 1e-6);
        assert_eq!(r.verdict, Verdict::Ng, "σ 183.6 > 76 MPa");
        // Bigger module/face width passes.
        let ok =
            compute_calc(&parse_calc_params(&json!({ "tab": "gear", "m": 4, "z1": 25, "z2": 50, "b": 50, "T": 50, "material": "SCM440" })).unwrap())
                .unwrap();
        assert_eq!(ok.verdict, Verdict::Ok);
        // No torque: geometry only, OK.
        let geom = compute_calc(&parse_calc_params(&json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40 })).unwrap()).unwrap();
        assert_eq!(geom.verdict, Verdict::Ok);
        assert!(geom.values.get("bendingMPa").is_none());
        // Small pinion warns about undercut.
        let small = compute_calc(&parse_calc_params(&json!({ "tab": "gear", "m": 2, "z1": 12, "z2": 30 })).unwrap()).unwrap();
        assert_eq!(small.verdict, Verdict::Warn);
    }

    #[test]
    fn subtitles_name_the_current_standards() {
        // 평기어는 KS B ISO 54(모듈)·KS B ISO 53(기준 래크) — 폐지된 KS B 1403, 미터 가는나사 KS B 0204 가 아니다.
        let gear = compute_calc(&parse_calc_params(&json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40 })).unwrap()).unwrap();
        assert!(gear.subtitle.contains("KS B ISO 54 / KS B ISO 53"), "{}", gear.subtitle);
        assert!(gear.subtitle.contains("Lewis 20°"), "{}", gear.subtitle);
        assert!(!gear.subtitle.contains("KS B 1403") && !gear.subtitle.contains("KS B 0204"), "{}", gear.subtitle);
        // 축 설계는 KS B 0001(기계 제도)을 달지 않는다.
        let shaft = compute_calc(&parse_calc_params(&json!({ "tab": "shaft", "P": 5.5, "N": 1450 })).unwrap()).unwrap();
        assert!(shaft.subtitle.starts_with("일반 기계설계 공식"), "{}", shaft.subtitle);
        assert!(!shaft.subtitle.contains("KS B 0001"), "{}", shaft.subtitle);
        // 모듈 목록: KS B ISO 54 제1계열 1~50 18종 + 소형 관용 0.5·0.8.
        assert_eq!(GEAR_MODULES.len(), 20);
        assert_eq!(&GEAR_MODULES[..2], &[0.5, 0.8]);
        assert_eq!(GEAR_MODULES.iter().filter(|m| (1.0..=50.0).contains(*m)).count(), 18);
    }

    #[test]
    fn bolt_grade_for_size_switches_8_8_above_m16_and_offers_stainless_classes() {
        assert_eq!(BOLT_GRADES.len(), 6);
        // 8.8: M16 이하는 Re 640 / Rm 800, M16 초과는 ISO 898-1 의 Re 660 / Rm 830 MPa.
        let m12 = bolt_grade_for_size("8.8", "M12").unwrap();
        assert_eq!((m12.re, m12.rm), (640.0, 800.0));
        assert!(m12.standard.contains("M16 이하"), "{}", m12.standard);
        let m16 = bolt_grade_for_size("88", "m16").unwrap();
        assert_eq!((m16.re, m16.rm), (640.0, 800.0), "M16 itself keeps 640/800");
        let m20 = bolt_grade_for_size("8.8", "M20").unwrap();
        assert_eq!((m20.re, m20.rm), (660.0, 830.0));
        assert!(m20.standard.contains("M16 초과"), "{}", m20.standard);
        let m30 = bolt_grade_for_size("8_8", "M30").unwrap();
        assert_eq!((m30.re, m30.rm), (660.0, 830.0));
        // Other classes keep their values for every size.
        assert_eq!(bolt_grade_for_size("4.8", "M30").unwrap().re, 320.0);
        assert_eq!(bolt_grade_for_size("10.9", "M30").unwrap().re, 900.0);
        assert_eq!(bolt_grade_for_size("12.9", "M30").unwrap().re, 1080.0);
        // ISO 3506-1 stainless presets (reference: M20 이하 최소 Re 450/600, Rm 700/800 MPa).
        let a2 = bolt_grade("a2-70").expect("A2-70 alias");
        assert_eq!((a2.key, a2.re, a2.rm), ("A2-70", 450.0, 700.0));
        assert!(a2.standard.contains("ISO 3506-1"), "{}", a2.standard);
        assert!(a2.standard.contains("M20 이하"), "{}", a2.standard);
        let a4 = bolt_grade_for_size("A4_80", "M12").expect("A4-80 alias");
        assert_eq!((a4.key, a4.re, a4.rm), ("A4-80", 600.0, 800.0));
        assert!(bolt_grade("A270").is_some() && bolt_grade("a480").is_some());
        assert!(bolt_grade("6.6").is_none() && bolt_grade("").is_none());
        assert!(bolt_grade_for_size("6.6", "M12").is_none());
    }

    #[test]
    fn bolt_result_and_summary_states_the_applied_re_rm_and_the_m16_basis() {
        // M20 · 8.8 takes the M16 초과 value Re 660 / Rm 830 MPa; the table, summary and subtitle say so.
        let r = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M20", "grade": "8.8", "T": 50 })).unwrap()).unwrap();
        assert_eq!(r.values["yieldMPa"].as_f64(), Some(660.0));
        assert_eq!(r.values["tensileMPa"].as_f64(), Some(830.0));
        let row = |label: &str| r.results.iter().find(|c| c.label == label).map(CalcRow::text).unwrap_or_default();
        assert_eq!(row("항복강도 Re"), "660 MPa");
        assert_eq!(row("인장강도 Rm"), "830 MPa");
        assert!(row("적용 기준").contains("M16 초과"), "{}", row("적용 기준"));
        assert!(r.inputs.iter().any(|c| c.label == "강도등급" && c.value == "8.8 (M16 초과)"), "{:?}", r.inputs);
        assert!(r.title.contains("8.8 (M16 초과)"), "{}", r.title);
        assert!(r.summary.contains("8.8 (M16 초과)") && r.summary.contains("Re = 660 MPa"), "{}", r.summary);
        assert!(
            r.subtitle.contains("ISO 898-1 · M16 초과") && r.subtitle.contains("Re 660 MPa") && r.subtitle.contains("Rm 830 MPa"),
            "{}",
            r.subtitle
        );

        // M16 and below keep 640 / 800 MPa with no "M16 초과" tag.
        let r16 = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M16", "grade": "8.8", "T": 50 })).unwrap()).unwrap();
        assert_eq!(r16.values["yieldMPa"].as_f64(), Some(640.0));
        assert_eq!(r16.values["tensileMPa"].as_f64(), Some(800.0));
        assert!(r16.results.iter().any(|c| c.label == "적용 기준" && c.value.contains("M16 이하")), "{:?}", r16.results);
        assert!(!r16.title.contains("M16 초과") && !r16.summary.contains("M16 초과"));
        assert!(r16.subtitle.contains("Re 640 MPa") && r16.subtitle.contains("Rm 800 MPa"), "{}", r16.subtitle);

        // A2-70 / A4-80 use ISO 3506-1 and show their own Re/Rm.
        let a2 = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "A2-70", "T": 30 })).unwrap()).unwrap();
        assert_eq!(a2.values["yieldMPa"].as_f64(), Some(450.0));
        assert_eq!(a2.values["tensileMPa"].as_f64(), Some(700.0));
        assert!(a2.subtitle.contains("ISO 3506-1") && a2.subtitle.contains("Re 450 MPa") && a2.subtitle.contains("Rm 700 MPa"), "{}", a2.subtitle);
        assert!(a2.results.iter().any(|c| c.label == "적용 기준" && c.value.contains("M20 이하")), "{:?}", a2.results);
        let a4 = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "A4-80", "T": 30 })).unwrap()).unwrap();
        assert_eq!((a4.values["yieldMPa"].as_f64(), a4.values["tensileMPa"].as_f64()), (Some(600.0), Some(800.0)));
        // Above M20 the stainless reference range is flagged honestly (Warn), not silently hidden.
        let big = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M24", "grade": "A2-70", "T": 30 })).unwrap()).unwrap();
        assert!(big.checks.iter().any(|c| c.id == "bolt_grade_range" && c.verdict == Verdict::Warn), "{:?}", big.checks);
        assert_eq!(big.verdict, Verdict::Warn);
        // Unknown class still refused with the expanded list.
        let err = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "6.6" })).unwrap()).unwrap_err();
        assert!(err.contains("A2-70") && err.contains("A4-80"), "{err}");
    }

    #[test]
    fn added_shaft_key_and_gear_materials_are_reference_values_with_aliases() {
        // Shaft: SS400(반복) 31.0 = 47.0 × 2/3 와 일관, SUS316 / SUS316(반복) 은 SUS304 와 같은 보수적 참고값.
        assert_eq!(SHAFT_MATERIALS.len(), 10);
        assert_eq!(shaft_material("SS400_fatigue").unwrap().tau_a, 31.0);
        assert_eq!(shaft_material("SS400 (반복)").unwrap().key, "SS400_fatigue");
        assert_eq!(shaft_material("SUS316").unwrap().tau_a, 39.0);
        assert_eq!(shaft_material("SUS316_fatigue").unwrap().tau_a, 26.0);
        assert_eq!(shaft_material("SUS316 (반복)").unwrap().key, "SUS316_fatigue");
        assert_eq!(shaft_material("sts316").unwrap().key, "SUS316");
        assert_eq!(shaft_material("SUS304 (반복)").unwrap().key, "SUS304_fatigue");
        // Existing aliases stay: S45C → SM45C, 스테인리스 SUS304.
        assert_eq!(shaft_material("S45C").unwrap().tau_a, 66.0);
        assert_eq!(shaft_material("SM45C_fatigue").unwrap().tau_a, 44.0);

        // Key: SUS304 정하중 39·68 MPa, 반복 26·45 MPa (σa ≈ √3·τa).
        assert_eq!(KEY_MATERIALS.len(), 6);
        let k = key_material("SUS304").unwrap();
        assert_eq!((k.label, k.tau_a, k.sigma_a), ("SUS304 (정하중)", 39.0, 68.0));
        let kf = key_material("SUS304 (반복)").unwrap();
        assert_eq!((kf.key, kf.tau_a, kf.sigma_a), ("SUS304_fatigue", 26.0, 45.0));
        assert_eq!(key_material("sts304").unwrap().key, "SUS304");
        assert_eq!(key_material("sm45c").unwrap().key, "S45C");
        assert_eq!(key_material("SS400 (반복)").unwrap().key, "SS400_fatigue");

        // Gear: GC200 주철(반복) 40 MPa, MC나일론 수지(참고) 25 MPa — 보수적 참고값.
        assert_eq!(GEAR_MATERIALS.len(), 6);
        let gc = gear_material("GC200").unwrap();
        assert_eq!((gc.1, gc.2), ("GC200 주철 (반복)", 40.0));
        assert_eq!(gear_material("gc200 주철").unwrap().0, "GC200");
        let mc = gear_material("MC_NYLON").unwrap();
        assert_eq!((mc.1, mc.2), ("MC나일론 수지 (참고)", 25.0));
        assert_eq!(gear_material("mc나일론").unwrap().0, "MC_NYLON");
        assert_eq!(gear_material("MC 나일론 수지").unwrap().0, "MC_NYLON");
        assert_eq!(gear_material("SCM440").unwrap().2, 145.0);
        assert_eq!(gear_material("S45C (정하중)").unwrap().0, "S45C_static");

        // The presets flow through JSON.
        let sh = parse_calc_params(&json!({ "tab": "shaft", "P": 5.5, "N": 1450, "material": "SUS316_fatigue" })).unwrap();
        assert_eq!(compute_calc(&sh).unwrap().values["tauAllowMPa"].as_f64(), Some(26.0));
        let key = parse_calc_params(&json!({ "tab": "key", "T": 119.4, "d": 40, "L": 40, "material": "SUS304" })).unwrap();
        assert_eq!((key.key_tau_a, key.key_sigma_a), (39.0, 68.0));
        assert!(compute_calc(&key).is_ok());
        let gr = parse_calc_params(&json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40, "b": 20, "T": 50, "material": "MC_NYLON" })).unwrap();
        assert_eq!(gr.gear_sigma_a, 25.0);
        assert!(compute_calc(&gr).is_ok());
    }

    #[test]
    fn vbelt_hand_calculation() {
        // A, D1=100, D2=200, C=300 -> L = 600 + 471.24 + 10000/1200 = 1079.57 mm; θ1 = 180 − 2 asin(100/600) = 160.8°.
        let inp = parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 300, "N1": 1450 })).unwrap();
        let r = compute_calc(&inp).unwrap();
        let l = 2.0 * 300.0 + PI * 300.0 / 2.0 + 100.0_f64.powi(2) / 1200.0;
        close(r.values["L"].as_f64().unwrap(), l, 1e-6);
        close(r.values["theta1Deg"].as_f64().unwrap(), 180.0 - 2.0 * (100.0_f64 / 600.0).asin().to_degrees(), 1e-9);
        close(r.values["thetaMinDeg"].as_f64().unwrap(), 180.0 - 2.0 * (100.0_f64 / 600.0).asin().to_degrees(), 1e-9);
        close(r.values["beltSpeed"].as_f64().unwrap(), PI * 100.0 * 1450.0 / 60000.0, 1e-9);
        close(r.values["ratio"].as_f64().unwrap(), 2.0, 1e-12);
        close(r.values["N2"].as_f64().unwrap(), 725.0, 1e-9);
        assert_eq!(r.verdict, Verdict::Ok);
        // Solve C from L: recover 300 mm.
        let solved =
            compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "L": l, "N1": 1450 })).unwrap()).unwrap();
        close(solved.values["C"].as_f64().unwrap(), 300.0, 1e-6);
        // Short center distance: wrap angle below 120° warns -> and tiny -> NG.
        let tight =
            compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 90, "N1": 1450 })).unwrap()).unwrap();
        assert!(tight.checks.iter().any(|c| c.id == "vbelt_wrap" && c.verdict == Verdict::Warn));
        let too_tight =
            compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 60, "N1": 1450 })).unwrap()).unwrap();
        assert_eq!(too_tight.verdict, Verdict::Ng);
        // Small pulley below the A min pitch diameter (71) warns.
        let small =
            compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 63, "D2": 125, "C": 300, "N1": 900 })).unwrap()).unwrap();
        assert!(small.checks.iter().any(|c| c.id == "vbelt_pulley" && c.verdict == Verdict::Warn));
        // High belt speed fails.
        let fast = compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 200, "D2": 200, "C": 400, "N1": 3500 })).unwrap())
            .unwrap();
        assert_eq!(fast.verdict, Verdict::Ng);
        // Belt too short for the pulleys is an error (L is solved on its own, not hidden by the default C).
        let short = compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "L": 100 })).unwrap());
        assert!(short.as_ref().is_err_and(|e| e.contains("너무 짧습니다")), "{short:?}");
        // Above the half-circumference sum but below the solvable minimum L_min = π(D1+D2)/2 + √2·|D2−D1| = 612.7 mm.
        let below_min = compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "L": 500 })).unwrap());
        assert!(below_min.as_ref().is_err_and(|e| e.contains("최소 길이")), "{below_min:?}");
        // A given C fixes L; a conflicting L is refused instead of showing unrelated geometry.
        let conflict =
            compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 300, "L": 1000 })).unwrap());
        assert!(conflict.as_ref().is_err_and(|e| e.contains("맞지 않습니다")), "{conflict:?}");
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "vbelt", "section": "Z", "D1": 100, "D2": 200, "C": 300 })).unwrap()).is_err());
    }

    #[test]
    #[allow(clippy::cognitive_complexity)] // one long table-layout assertion sequence reads better together
    fn summary_table_drawing_is_clean_and_right_aligned() {
        let r = compute_calc(&parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "T": 50 })).unwrap()).unwrap();
        let d = calc_table_drawing(&r, 3.0).unwrap();
        assert!(d.check_finite().is_ok());
        assert!(!d.outline.is_empty() && d.labels.len() > 10);
        assert!(d.bounds.max.x > d.bounds.min.x && d.bounds.max.y > d.bounds.min.y);
        // Title, input section, result section and the verdict row are present.
        let texts: Vec<&str> = d.labels.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("볼트 체결력 계산")));
        assert!(texts.iter().any(|t| t == &"입력"));
        assert!(texts.iter().any(|t| t == &"계산 결과"));
        assert!(texts.iter().any(|t| t == &"판정"));
        assert!(texts.iter().any(|t| t == &"OK"));
        // Every right-column value (and the 값 header) is natively right-aligned at the same
        // anchor: total_w - pad_x (pad_x = 1.2·h), so a wider OS font grows left inside the cell
        // and can never pass the right border.
        let th = 3.0_f64;
        let pad_x = 1.2 * th;
        let total_w = d.bounds.max.x - 2.0 * th;
        let right_x = total_w - pad_x;
        let values: Vec<&KsText> = d
            .labels
            .iter()
            .filter(|t| {
                t.text.ends_with("mm²")
                    || t.text.ends_with("MPa")
                    || t.text.ends_with("kN")
                    || t.text.ends_with("N·m")
                    || t.height.eq(&th) && (t.text == "값" || t.text == "OK")
            })
            .collect();
        assert!(values.len() >= 4);
        for t in &values {
            assert!(t.right, "value {:?} must be right-aligned", t.text);
            assert!((t.at.x - right_x).abs() < 1e-6, "value {:?} anchor {} vs {}", t.text, t.at.x, right_x);
            // Its estimated box (generous cell_w) stays right of the column divider and inside the border.
            let left = t.at.x - cell_w(&t.text, t.height);
            assert!(left > pad_x, "value {:?} box {left} crosses the left border", t.text);
            assert!(t.at.x <= total_w - pad_x + 1e-6, "value {:?} anchor outside the right border", t.text);
        }
        // The column divider (x = w_label) sits left of every value's estimated left edge.
        let x_mid = d.outline.iter().flatten().map(|p| p.x).find(|x| *x > 1e-6 && *x < total_w - 2.0 * th - 1e-6).expect("column divider");
        let divider = d.outline.iter().filter(|l| l.len() == 2 && (l[0].x - l[1].x).abs() < 1e-9 && (l[0].x - x_mid).abs() < 1e-9).count();
        assert!(divider == 1, "one column divider");
        for (_, t) in d.labels.iter().enumerate().filter(|(_, t)| {
            t.height.eq(&th) && (t.text.ends_with("mm²") || t.text.ends_with("MPa") || t.text.ends_with("kN") || t.text.ends_with("N·m"))
        }) {
            let left = t.at.x - cell_w(&t.text, t.height);
            assert!(left >= x_mid + pad_x - 1e-6, "value {:?} estimated box {left} touches divider {x_mid}", t.text);
        }
        // The title fits inside the border with the padding on both sides.
        let title_w = cell_w(&r.title, th * 1.25);
        let title_left = pad_x;
        assert!(title_left + title_w <= total_w - pad_x + 1e-6, "title right {} > {} (total_w {total_w})", title_left + title_w, total_w - pad_x);
        // Taller rows (2.6·h) and title band (2.8·h).
        let row_bottoms: Vec<f64> = d
            .outline
            .iter()
            .filter(|l| l.len() == 2 && (l[0].y - l[1].y).abs() < 1e-9 && (l[0].x - 0.0).abs() < 1e-9 && (l[1].x - total_w).abs() < 1e-9)
            .map(|l| l[0].y)
            .collect();
        assert!(row_bottoms.iter().any(|y| (y + 2.8 * th).abs() < 1e-6), "title band 2.8·h: {row_bottoms:?}");
        let body: Vec<f64> = row_bottoms.iter().copied().filter(|y| *y < -2.8 * th - 1e-6).collect();
        assert!(body.len() >= 2);
        assert!((body[0] - body[1] - 2.6 * th).abs() < 1e-6, "row height 2.6·h: {body:?}");
        assert!(calc_table_drawing(&r, 0.5).is_err());
        // Translated copy lands at the requested corner and keeps the right-alignment flag.
        let moved = translate_drawing(&d, Vec2::new(10.0, 20.0));
        close(moved.bounds.min.x, d.bounds.min.x + 10.0, 1e-9);
        close(moved.bounds.max.y, d.bounds.max.y + 20.0, 1e-9);
        assert_eq!(moved.labels.iter().filter(|t| t.right).count(), d.labels.iter().filter(|t| t.right).count());
        // Inserting the table writes the right-column values as native HAlign::Right TEXT
        // entities on KSP_TEXT, so the CAD renderer anchors them at the right edge even when
        // the Windows Korean font is wider than the estimate; labels and the title stay left.
        let mut s = crate::Session::new();
        crate::cmd::ksparts::insert_ksparts(&mut s, &d, Vec2::ZERO).unwrap();
        let doc = s.doc().unwrap();
        let mut right_texts: Vec<&str> = Vec::new();
        let mut left_texts: Vec<&str> = Vec::new();
        for e in doc.model.iter() {
            if let cadcraft_doc::EntityKind::Text(t) = &e.kind
                && e.common.layer == crate::cmd::ksparts::LAYER_TEXT
            {
                match t.halign {
                    cadcraft_doc::HAlign::Right => right_texts.push(t.value.as_str()),
                    cadcraft_doc::HAlign::Left => left_texts.push(t.value.as_str()),
                    _ => {}
                }
            }
        }
        assert!(right_texts.iter().any(|t| t.ends_with("kN") || t.ends_with("MPa") || t.ends_with("N·m")), "{right_texts:?}");
        assert!(right_texts.contains(&"값"), "the value column header is right-aligned too");
        assert!(left_texts.iter().any(|t| t.contains("볼트 체결력 계산")), "title stays left-aligned: {left_texts:?}");
        assert!(left_texts.contains(&"판정"), "row labels stay left-aligned");
    }

    #[test]
    fn magnification_parser_and_tab_keys() {
        assert_eq!(parse_magnification("2:1"), Some(2.0));
        assert_eq!(parse_magnification("5 : 1"), Some(5.0));
        assert_eq!(parse_magnification("2.5"), Some(2.5));
        assert_eq!(parse_magnification("0:1"), None);
        assert_eq!(parse_magnification("abc"), None);
        for t in CalcTab::ALL {
            assert_eq!(CalcTab::from_key(t.key()), Some(t));
        }
        assert!(bolt_sizes().len() >= 10);
        assert!(bolt_sizes().iter().all(|s| s.starts_with('M')));
        assert!(bolt_sizes().contains(&"M12") && bolt_sizes().contains(&"M36"));
        assert_eq!(bearing_sizes().len(), 33);
        assert!(shaft_material("SM45C").is_some() && shaft_material("S45C").is_some() && shaft_material("SUS304").is_some());
        assert!(key_material("S45C").is_some() && gear_material("SCM440").is_some());
        assert_eq!(vbelt_section("a").map(|s| s.key), Some("A"));
        assert_eq!(vbelt_section("엠").map(|s| s.key), Some("M"));
    }
}
