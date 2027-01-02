//! KS 기계요소 설계 계산기 (`kscalc`) — 8탭(볼트 체결력 · 축 설계 · 평행 키 · 베어링 수명 · 평기어 · V벨트 · 스프링 · 덕트·풍량).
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
//! - 스프링 (3종): 압축은 `crate::cmd::spring` 의 검증된 KS B 2402 / Wahl 계산을 그대로 호출한다
//!   (`k = G·d⁴/(8·D³·Na)`, `Hs = (Nt+1)·d`, `K = (4C−1)/(4C−4) + 0.615/C`, `τ = K·8·P·D/(π·d³)`, `n = τa/τ`, `L0/D` 좌굴).
//!   인장은 KS B 2402 참고식 `k = G·d⁴/(8·D³·Na)`, `P = Fi + k·δ`, `τ = K·8·P·D/(π·d³)`, `n = τa/τ` (후크부 응력은 별도 검토).
//!   비틀림은 `kθ = E·d⁴/(64·D·Na)` (N·mm/rad), `M = kθ·θ`, `σ = Ki·32·M/(π·d³)`,
//!   `Ki = (4C²−C−1)/(4C(C−1))`, `n = σa/σ` (E·σa 는 참고값).
//! - 덕트·풍량 (집진기 v6 1단계): 이상기체 법칙으로 표준상태 풍량을 보정한다 —
//!   `Q_a = Q_n·(P_0/P_a)·(T_a/T_0)` (Nm³/min → Am³/min, `P_a = P_0 + P_g`, `T_a = T + 273.15 K`),
//!   `Q_n = Q_a·(P_a/P_0)·(T_0/T_a)` (반대 방향), `ρ = ρ_0·(P_a/P_0)·(T_0/T_a)`.
//!   기준 상태는 0 ℃·101.325 kPa·ρ0 1.293 kg/m³ (DIN 1343 Nm³) 또는 20 ℃·101.325 kPa·ρ0 1.204 kg/m³.
//!   공기 점도는 Sutherland 법 `μ = μ0·(T/T0)^1.5·(T0+S)/(T+S)` (μ0 1.716e-5 Pa·s, T0 273.15 K, S 110.4 K;
//!   U.S. Standard Atmosphere 1976).
//!   원형 덕트 `A = πD²/4`, 사각 덕트 `A = W·H`, 수력직경 `D_h = 2WH/(W+H)` (ASHRAE Duct Design),
//!   마찰손실용 등가직경 `D_e = 1.30·(W·H)^0.625/(W+H)^0.25` (Huebscher 1948; ASHRAE Handbook—Fundamentals
//!   Duct Design Eq. 25, 300×500 mm → 420 mm). 유속 `v = Q_a/A`, `Re = ρ·v·D_h/μ`.
//!   Darcy-Weisbach `ΔP = f·(L/D_e)·P_d`, 동압 `P_d = 0.5·ρ·v²`, `1 mmAq = 9.80665 Pa`.
//!   마찰계수 f: 층류 `64/Re`, 난류는 Swamee-Jain (1976) `f = 0.25/[log10(ε/(3.7·D_e) + 5.74/Re^0.9)]²`
//!   (원 논문 기준 Re 5×10³~10⁸, 10⁻⁶ ≤ ε/D ≤ 10⁻² 에서 Colebrook-White 와 1% 이내; 경계역은 근사).
//!   국부손실은 `ΔP = (f·(L+L_eq)/D_e + Σζ)·P_d` 로 합산한다.
//!   거칠기 ε (White, Fluid Mechanics Table 6.1 / Crane TP-410 / TiSoft 표): 아연도금 강판 0.15 mm,
//!   일반 강판·용접 강관 0.045 mm, 스테인리스 0.015 mm, 경질 PVC 0.0015 mm.
//!   분진 반송 유속 기준은 ACGIH Industrial Ventilation (23판, Table A.4.2.5; NFPA 91 Table A.4.2.5 인용)의
//!   m/min 값을 m/s 로 환산했다 (예: 일반 공업 분진 1068~1220 m/min = 17.8~20.3 m/s).
//!   원형 표준 호칭경은 국내 스파이럴 덕트 제작 호칭(제일스파이럴 카탈로그 2020, Ø75~Ø1200)을 쓴다.
//!
//! 판정 기준은 공통으로 **안전율 n ≥ 1.2 → OK, 1.0 ≤ n < 1.2 → 주의, n < 1.0 → NG** 다.
//! 허용응력·정격하중은 설계 기준·제조사 카탈로그에 따라 달라지므로 입력으로 덮어쓸 수 있다.

use std::f64::consts::PI;
use std::sync::OnceLock;

use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::super::sheetmetal::Bounds2;
use super::{
    KEY_LENGTHS, KsCheck, KsDrawing, KsText, PartKind, Series, Verdict, bearings, default_key_length, find_bearing, find_fastener, find_key, keyways,
};

// ---------------------------------------------------------------------------------------------
// Presets / data
// ---------------------------------------------------------------------------------------------

/// 8개 탭.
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
    /// 스프링 (압축·인장·비틀림 코일 스프링).
    Spring,
    /// 덕트·풍량 (집진기 v6 1단계: 표준상태 보정·유속·덕트 직경·마찰손실).
    Duct,
}

impl CalcTab {
    /// Every tab, in tab order.
    pub const ALL: [CalcTab; 8] =
        [CalcTab::Bolt, CalcTab::Shaft, CalcTab::Key, CalcTab::Bearing, CalcTab::Gear, CalcTab::Vbelt, CalcTab::Spring, CalcTab::Duct];

    /// JSON `tab` key.
    pub fn key(self) -> &'static str {
        match self {
            CalcTab::Bolt => "bolt",
            CalcTab::Shaft => "shaft",
            CalcTab::Key => "key",
            CalcTab::Bearing => "bearing",
            CalcTab::Gear => "gear",
            CalcTab::Vbelt => "vbelt",
            CalcTab::Spring => "spring",
            CalcTab::Duct => "duct",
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
            "spring" | "coilspring" | "스프링" | "용수철" | "압축스프링" | "인장스프링" | "비틀림스프링" => CalcTab::Spring,
            "duct" | "ductflow" | "kcalsduct" | "덕트" | "덕트풍량" | "풍량" | "집진덕트" => CalcTab::Duct,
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
            CalcTab::Spring => "스프링",
            CalcTab::Duct => "덕트·풍량",
        }
    }

    /// Short tab label for the 8-tab button strip.
    pub fn short_label(self) -> &'static str {
        match self {
            CalcTab::Bolt => "볼트",
            CalcTab::Shaft => "축",
            CalcTab::Key => "키",
            CalcTab::Bearing => "베어링",
            CalcTab::Gear => "기어",
            CalcTab::Vbelt => "V벨트",
            CalcTab::Spring => "스프링",
            CalcTab::Duct => "덕트",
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

// ---------------------------------------------------------------------------------------------
// Spring presets (compression / tension / torsion coil spring)
// ---------------------------------------------------------------------------------------------

/// Kind of coil spring in the `spring` tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpringKind {
    /// 압축 코일 스프링 (KS B 2402 · Wahl).
    Compression,
    /// 인장 코일 스프링 (KS B 2402 참고).
    Tension,
    /// 원통 비틀림 코일 스프링.
    Torsion,
}

impl SpringKind {
    /// Every kind, in button order.
    pub const ALL: [SpringKind; 3] = [SpringKind::Compression, SpringKind::Tension, SpringKind::Torsion];

    /// JSON `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            SpringKind::Compression => "compression",
            SpringKind::Tension => "tension",
            SpringKind::Torsion => "torsion",
        }
    }

    /// Parse a `kind` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "compression" | "compress" | "coilcompression" | "압축" | "압축코일" | "압축스프링" | "압축코일스프링" => {
                SpringKind::Compression
            }
            "tension" | "extension" | "ext" | "인장" | "인장코일" | "인장스프링" | "인장코일스프링" => SpringKind::Tension,
            "torsion" | "twist" | "비틀림" | "비틀림코일" | "비틀림스프링" | "비틀림코일스프링" => SpringKind::Torsion,
            _ => return None,
        })
    }

    /// Korean name used in the title and input table.
    pub fn label(self) -> &'static str {
        match self {
            SpringKind::Compression => "압축 코일 스프링",
            SpringKind::Tension => "인장 코일 스프링",
            SpringKind::Torsion => "비틀림 코일 스프링",
        }
    }
}

/// End form of a compression coil spring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpringEnd {
    /// 양단 연마 (closed & ground): Nt = Na + 2, 이론 Hs = Nt·d.
    ClosedGround,
    /// 양단 닫힘 (closed): Nt = Na + 2.
    Closed,
    /// 양단 개방 (open): Nt = Na + 1.
    Open,
}

impl SpringEnd {
    /// Every end form, in button order.
    pub const ALL: [SpringEnd; 3] = [SpringEnd::ClosedGround, SpringEnd::Closed, SpringEnd::Open];

    /// JSON `end` key.
    pub fn key(self) -> &'static str {
        match self {
            SpringEnd::ClosedGround => "closed_ground",
            SpringEnd::Closed => "closed",
            SpringEnd::Open => "open",
        }
    }

    /// Parse an `end` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "closedground" | "ground" | "grounded" | "연마" | "양단연마" | "닫힘연마" => SpringEnd::ClosedGround,
            "closed" | "닫힘" | "양단닫힘" => SpringEnd::Closed,
            "open" | "개방" | "양단개방" => SpringEnd::Open,
            _ => return None,
        })
    }

    /// Korean label of the end form.
    pub fn label(self) -> &'static str {
        match self {
            SpringEnd::ClosedGround => "양단 연마",
            SpringEnd::Closed => "양단 닫힘",
            SpringEnd::Open => "양단 개방",
        }
    }

    /// Total turns `Nt` for `na` active turns with this end form (KS B 2402 convention).
    pub fn total_turns(self, na: f64) -> f64 {
        match self {
            SpringEnd::ClosedGround | SpringEnd::Closed => na + 2.0,
            SpringEnd::Open => na + 1.0,
        }
    }
}

/// Young's modulus `E` (GPa) preset for a torsion spring — reference values:
/// steel spring wire 206, SUS304-WPB 193, phosphor bronze 110.
pub fn spring_torsion_e_gpa(material: crate::cmd::spring::Material) -> f64 {
    use crate::cmd::spring::Material;
    match material {
        Material::Sus304Wpb => 193.0,
        Material::Pbw => 110.0,
        _ => 206.0,
    }
}

/// `E` (GPa) preset for a torsion spring material key (`None` when the key is unknown).
pub fn spring_torsion_e_for_key(key: &str) -> Option<f64> {
    crate::cmd::spring::Material::from_key(key).map(spring_torsion_e_gpa)
}

// ---------------------------------------------------------------------------------------------
// Duct / airflow (집진기 v6 1단계) — presets & constants
// ---------------------------------------------------------------------------------------------

/// `1 mmAq` (1 mm water column at standard gravity 9.80665 m/s², water 1000 kg/m³) in Pa.
pub const MMAQ_PA: f64 = 9.80665;
/// Standard atmosphere `101,325 Pa` = `10,332 mmAq`.
pub const STANDARD_ATMOSPHERE_PA: f64 = 101_325.0;
/// Sutherland law constants for dry air (U.S. Standard Atmosphere 1976): μ0 (Pa·s) at T0 (K), S (K).
pub const AIR_SUTHERLAND_MU0: f64 = 1.716e-5;
pub const AIR_SUTHERLAND_T0: f64 = 273.15;
pub const AIR_SUTHERLAND_S: f64 = 110.4;

/// Duct cross-section shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DuctShape {
    /// 원형 (내경 D).
    Circle,
    /// 사각 (가로 W × 세로 H).
    Rect,
}

impl DuctShape {
    /// JSON `shape` key.
    pub fn key(self) -> &'static str {
        match self {
            DuctShape::Circle => "circle",
            DuctShape::Rect => "rect",
        }
    }
    /// Parse a `shape` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "circle" | "round" | "circular" | "원" | "원형" | "원형관" => DuctShape::Circle,
            "rect" | "rectangle" | "rectangular" | "사각" | "사각형" | "사각덕트" => DuctShape::Rect,
            _ => return None,
        })
    }
}

/// Direction of the standard-state flow conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DuctFlowMode {
    /// 표준 풍량 Nm³/min → 실제 풍량 Am³/min.
    NormalToActual,
    /// 실제 풍량 Am³/min → 표준 풍량 Nm³/min.
    ActualToNormal,
}

impl DuctFlowMode {
    /// JSON `flowMode` key.
    pub fn key(self) -> &'static str {
        match self {
            DuctFlowMode::NormalToActual => "n2a",
            DuctFlowMode::ActualToNormal => "a2n",
        }
    }
    /// Parse a `flowMode` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_'], "");
        Some(match k.as_str() {
            "n2a" | "n→a" | "n->a" | "normaltoactual" | "표준→실제" | "표준상태→실제" => DuctFlowMode::NormalToActual,
            "a2n" | "a→n" | "a->n" | "actualtonormal" | "실제→표준" | "실제→표준상태" => DuctFlowMode::ActualToNormal,
            _ => return None,
        })
    }
}

/// Reference state of the standard flow: normal (0 ℃, DIN 1343) or 20 ℃ standard air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuctRefState {
    pub key: &'static str,
    /// Korean label (UI).
    pub label: &'static str,
    /// Reference temperature T0 (K).
    pub temp_k: f64,
    /// Reference density ρ0 (kg/m³) at T0 and 101.325 kPa dry air.
    pub rho: f64,
}

/// Reference states: `0 ℃·101.325 kPa (Nm³, 1.293 kg/m³)` is the default; 20 ℃ standard air is 1.204 kg/m³.
pub const DUCT_REF_STATES: [DuctRefState; 2] = [
    DuctRefState { key: "n", label: "0℃ · 101.325 kPa (Nm³ · 1.293 kg/m³)", temp_k: 273.15, rho: 1.293 },
    DuctRefState { key: "s20", label: "20℃ · 101.325 kPa (상온 · 1.204 kg/m³)", temp_k: 293.15, rho: 1.204 },
];

/// Look up a reference state by key (`None` when unknown).
pub fn duct_ref_state(key: &str) -> Option<&'static DuctRefState> {
    let k = key.trim().to_ascii_lowercase().replace(' ', "");
    DUCT_REF_STATES.iter().find(|r| r.key == k.as_str() || (k == "0c" && r.key == "n") || (k == "20c" && r.key == "s20"))
}

/// Dust class and its design (minimum conveying) velocity range in m/s.
/// Source: ACGIH Industrial Ventilation 23rd ed. Table A.4.2.5 (quoted in NFPA 91 Table A.4.2.5),
/// m/min converted to m/s (divide by 60). The wet/heavy upper bound 32 m/s follows Nordfab's
/// practical range (25~32 m/s) because ACGIH leaves it open (`1373 and up`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DustClass {
    pub key: &'static str,
    /// Korean label (UI).
    pub label: &'static str,
    /// Lower end of the design velocity range (m/s).
    pub v_min: f64,
    /// Upper end of the design velocity range (m/s).
    pub v_max: f64,
}

/// 분진 종류별 반송 유속 기준 (ACGIH Industrial Ventilation Table A.4.2.5).
pub const DUCT_DUST_CLASSES: [DustClass; 7] = [
    DustClass { key: "vapor", label: "증기·가스·연기", v_min: 305.0 / 60.0, v_max: 610.0 / 60.0 },
    DustClass { key: "fume", label: "용접 흄", v_min: 610.0 / 60.0, v_max: 763.0 / 60.0 },
    DustClass { key: "fine_light", label: "아주 가벼운 미세 분진 (솜먼지·목분)", v_min: 763.0 / 60.0, v_max: 915.0 / 60.0 },
    DustClass { key: "dry_dust", label: "마른 분진·분말 (고무·가벼운 톱밥)", v_min: 915.0 / 60.0, v_max: 1220.0 / 60.0 },
    DustClass { key: "general", label: "일반 공업 분진 (연삭·시멘트·석회석)", v_min: 1068.0 / 60.0, v_max: 1220.0 / 60.0 },
    DustClass { key: "heavy", label: "무거운 분진 (금속 칩·모래·쇼트)", v_min: 1220.0 / 60.0, v_max: 1373.0 / 60.0 },
    DustClass { key: "wet_heavy", label: "무겁고 젖은 분진 (젖은 톱밥·시멘트)", v_min: 1373.0 / 60.0, v_max: 32.0 },
];

/// Look up a dust class by key (`None` when unknown).
pub fn duct_dust_class(key: &str) -> Option<&'static DustClass> {
    let k = key.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    DUCT_DUST_CLASSES.iter().find(|d| d.key == k.as_str())
}

/// Duct wall roughness preset (absolute roughness ε in mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuctRoughness {
    pub key: &'static str,
    /// Korean label (UI).
    pub label: &'static str,
    /// Absolute roughness ε (mm).
    pub eps_mm: f64,
}

/// Roughness presets: galvanized 0.15, steel 0.045, stainless 0.015, PVC 0.0015 mm
/// (White, Fluid Mechanics Table 6.1; Crane TP-410 / TiSoft roughness table; hydraulics text table 5.1).
pub const DUCT_ROUGHNESS: [DuctRoughness; 4] = [
    DuctRoughness { key: "galvanized", label: "아연도금 강판 (스파이럴·GI)", eps_mm: 0.15 },
    DuctRoughness { key: "steel", label: "일반 강판·용접 강관", eps_mm: 0.045 },
    DuctRoughness { key: "stainless", label: "스테인리스 강판", eps_mm: 0.015 },
    DuctRoughness { key: "pvc", label: "경질 PVC·플라스틱", eps_mm: 0.0015 },
];

/// Look up a roughness preset by key (`None` when unknown).
pub fn duct_roughness(key: &str) -> Option<&'static DuctRoughness> {
    let k = key.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    DUCT_ROUGHNESS.iter().find(|r| r.key == k.as_str())
}

/// Standard spiral duct nominal inside diameters (mm), Ø75~Ø1200 — domestic spiral duct shop
/// sizes (제일스파이럴 카탈로그 2020; material KS D 3506 용융아연도금강판).
pub const DUCT_NOMINAL_MM: [f64; 32] = [
    75.0, 100.0, 125.0, 150.0, 175.0, 200.0, 225.0, 250.0, 275.0, 300.0, 325.0, 350.0, 375.0, 400.0, 425.0, 450.0, 475.0, 500.0, 550.0, 600.0, 650.0,
    700.0, 750.0, 800.0, 850.0, 900.0, 950.0, 1000.0, 1050.0, 1100.0, 1150.0, 1200.0,
];

/// Dry-air dynamic viscosity μ (Pa·s) at `t_k` (K) by Sutherland's law.
pub fn sutherland_air_mu(t_k: f64) -> f64 {
    AIR_SUTHERLAND_MU0 * (t_k / AIR_SUTHERLAND_T0).powf(1.5) * (AIR_SUTHERLAND_T0 + AIR_SUTHERLAND_S) / (t_k + AIR_SUTHERLAND_S)
}

/// Huebscher equivalent diameter `D_e = 1.30·(W·H)^0.625/(W+H)^0.25` [mm] — the round duct with the
/// same friction loss at the same airflow (Huebscher 1948; ASHRAE Handbook—Fundamentals, Duct
/// Design Eq. 25: 300×500 mm → 420 mm).
pub fn huebscher_equivalent_mm(w: f64, h: f64) -> f64 {
    1.30 * (w * h).powf(0.625) / (w + h).powf(0.25)
}

/// Flow regime of the friction factor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowRegime {
    /// Re < 2300 — `f = 64/Re`.
    Laminar,
    /// 2300 ≤ Re < 4000 — Swamee-Jain is applied as an estimate; the value is uncertain.
    Transitional,
    /// Re ≥ 4000 — Swamee-Jain (stated valid for 5×10³~10⁸, 10⁻⁶ ≤ ε/D ≤ 10⁻²).
    Turbulent,
}

/// Darcy friction factor `f` and the flow regime from `Re` and relative roughness `ε/D_e`.
/// Laminar `64/Re`; transitional and turbulent Swamee-Jain (1976)
/// `f = 0.25/[log10(ε/(3.7·D) + 5.74/Re^0.9)]²`.
pub fn darcy_friction_factor(re: f64, rel_roughness: f64) -> (f64, FlowRegime) {
    if !(re > 0.0) || !rel_roughness.is_finite() || rel_roughness < 0.0 {
        return (0.0, FlowRegime::Laminar);
    }
    if re < 2300.0 {
        return (64.0 / re, FlowRegime::Laminar);
    }
    let inside = rel_roughness / 3.7 + 5.74 / re.powf(0.9);
    let l = inside.log10();
    let f = if l.abs() > 1e-12 { 0.25 / (l * l) } else { 0.0 };
    let regime = if re < 4000.0 { FlowRegime::Transitional } else { FlowRegime::Turbulent };
    (f, regime)
}

/// Best round nominal diameter whose velocity falls in `[v_min, v_max]` (closest to the middle of
/// the range); when no nominal size fits, the one with the smallest violation.
fn best_nominal_diameter(q_a_m3s: f64, v_min: f64, v_max: f64) -> Option<f64> {
    let v_mid = 0.5 * (v_min + v_max);
    let mut best_in: Option<(f64, f64)> = None;
    let mut best_out: Option<(f64, f64)> = None;
    for d in DUCT_NOMINAL_MM {
        let d_m = d / 1000.0;
        let area = PI * d_m * d_m / 4.0;
        let v = q_a_m3s / area;
        if v >= v_min && v <= v_max {
            let score = (v - v_mid).abs();
            if best_in.is_none_or(|(_, s)| score < s) {
                best_in = Some((d, score));
            }
        } else {
            let violation = if v < v_min { v_min - v } else { v - v_max };
            if best_out.is_none_or(|(_, s)| violation < s) {
                best_out = Some((d, violation));
            }
        }
    }
    best_in.or(best_out).map(|(d, _)| d)
}

/// Best rectangular height H (10 mm steps, W kept) whose velocity falls in `[v_min, v_max]`.
fn best_rect_height(w_mm: f64, q_a_m3s: f64, v_min: f64, v_max: f64) -> Option<f64> {
    if !(w_mm > 0.0) {
        return None;
    }
    let v_mid = 0.5 * (v_min + v_max);
    let mut best_in: Option<(f64, f64)> = None;
    let mut best_out: Option<(f64, f64)> = None;
    for step in 5..=500 {
        let h = step as f64 * 10.0;
        let area = w_mm * h / 1e6;
        let v = q_a_m3s / area;
        if v >= v_min && v <= v_max {
            let score = (v - v_mid).abs();
            if best_in.is_none_or(|(_, s)| score < s) {
                best_in = Some((h, score));
            }
        } else {
            let violation = if v < v_min { v_min - v } else { v - v_max };
            if best_out.is_none_or(|(_, s)| violation < s) {
                best_out = Some((h, violation));
            }
        }
    }
    best_in.or(best_out).map(|(h, _)| h)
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

/// Parsed calculator input (all eight tabs in one struct; unused fields hold default values).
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
    /// Spring kind (`compression` / `tension` / `torsion`).
    pub spring_kind: SpringKind,
    /// Spring wire material key (`swp_b` … `custom`, the `cmd::spring::Material` keys).
    pub spring_material: String,
    /// Spring wire diameter d (mm).
    pub spring_d: f64,
    /// Spring mean coil diameter D (mm).
    pub spring_d_mean: f64,
    /// Spring active turns Na.
    pub spring_na: f64,
    /// Compression spring total turns Nt (when omitted it follows the end form).
    pub spring_n_total: Option<f64>,
    /// Compression spring free length L0 (mm).
    pub spring_l0: f64,
    /// Compression spring end form key (`closed_ground` / `closed` / `open`).
    pub spring_end: String,
    /// Working deflection δ (mm) of a compression / tension spring.
    pub spring_deflection: Option<f64>,
    /// Working load P (N) of a compression / tension spring (overrides the deflection when given).
    pub spring_load: Option<f64>,
    /// Initial tension Fi (N) of a tension spring.
    pub spring_fi: f64,
    /// Working angle θ (degrees) of a torsion spring.
    pub spring_theta: f64,
    /// Shear modulus G override (GPa) of a compression / tension spring.
    pub spring_g: Option<f64>,
    /// Young's modulus E override (GPa) of a torsion spring.
    pub spring_e: Option<f64>,
    /// Tensile strength σb override (MPa).
    pub spring_sigma_b: Option<f64>,
    /// Allowable shear stress τa override (MPa).
    pub spring_tau_a: Option<f64>,
    /// Allowable bending stress σa override (MPa) of a torsion spring.
    pub spring_sigma_a: Option<f64>,
    /// Duct cross-section (`circle` / `rect`).
    pub duct_shape: DuctShape,
    /// Flow conversion direction (`n2a` / `a2n`).
    pub duct_flow_mode: DuctFlowMode,
    /// Given flow rate Q (m³/min) — normal or actual as `duct_flow_mode` says.
    pub duct_q: f64,
    /// Gas temperature T (℃).
    pub duct_temp_c: f64,
    /// Gauge (static) pressure P_g (Pa).
    pub duct_pg_pa: f64,
    /// Reference atmospheric pressure P_0 (Pa, default 101325).
    pub duct_p0_pa: f64,
    /// Reference state key (`n` 0 ℃ / `s20` 20 ℃).
    pub duct_ref: String,
    /// Circular inside diameter D (mm).
    pub duct_d: f64,
    /// Rectangular width W (mm).
    pub duct_w: f64,
    /// Rectangular height H (mm).
    pub duct_h: f64,
    /// Dust class key (`DUCT_DUST_CLASSES`).
    pub duct_dust: String,
    /// Target velocity v_target (m/s) for the required diameter / height.
    pub duct_v_target: f64,
    /// Wall roughness ε (mm).
    pub duct_epsilon_mm: f64,
    /// Straight duct length L (m).
    pub duct_length_m: f64,
    /// Equivalent length of local fittings L_eq (m).
    pub duct_le_eq_m: f64,
    /// Sum of local loss coefficients Σζ.
    pub duct_zeta: f64,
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
            spring_kind: SpringKind::Compression,
            spring_material: "swp_b".into(),
            spring_d: 2.0,
            spring_d_mean: 20.0,
            spring_na: 10.0,
            spring_n_total: None,
            spring_l0: 80.0,
            spring_end: "closed_ground".into(),
            spring_deflection: Some(15.0),
            spring_load: None,
            spring_fi: 10.0,
            spring_theta: 90.0,
            spring_g: None,
            spring_e: None,
            spring_sigma_b: None,
            spring_tau_a: None,
            spring_sigma_a: None,
            duct_shape: DuctShape::Circle,
            duct_flow_mode: DuctFlowMode::NormalToActual,
            duct_q: 100.0,
            duct_temp_c: 60.0,
            duct_pg_pa: 0.0,
            duct_p0_pa: STANDARD_ATMOSPHERE_PA,
            duct_ref: "n".into(),
            duct_d: 350.0,
            duct_w: 400.0,
            duct_h: 300.0,
            duct_dust: "general".into(),
            duct_v_target: 19.0,
            duct_epsilon_mm: 0.15,
            duct_length_m: 20.0,
            duct_le_eq_m: 0.0,
            duct_zeta: 0.0,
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
    let tab = CalcTab::from_key(&tab_s).ok_or_else(|| format!("알 수 없는 `tab` `{tab_s}`: bolt, shaft, key, bearing, gear, vbelt, spring, duct"))?;
    let mut inp = CalcInput::defaults(tab);
    inp.tab = tab;
    match tab {
        CalcTab::Bolt => parse_bolt(p, &mut inp)?,
        CalcTab::Shaft => parse_shaft(p, &mut inp)?,
        CalcTab::Key => parse_key(p, &mut inp)?,
        CalcTab::Bearing => parse_bearing(p, &mut inp)?,
        CalcTab::Gear => parse_gear(p, &mut inp)?,
        CalcTab::Vbelt => parse_vbelt(p, &mut inp)?,
        CalcTab::Spring => parse_spring(p, &mut inp)?,
        CalcTab::Duct => parse_duct(p, &mut inp)?,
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

fn parse_spring(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(k) = sval(p, &["kind", "springKind", "springType", "spring"]) {
        inp.spring_kind = SpringKind::from_key(&k).ok_or_else(|| format!("알 수 없는 스프링 종류 `{k}`: compression, tension, torsion"))?;
    }
    if let Some(m) = sval(p, &["material", "springMaterial", "mat"]) {
        inp.spring_material = m;
    }
    let d = fval(p, &["d", "wire", "wireD"])?;
    if let Some(d) = d {
        inp.spring_d = d;
    }
    if let Some(v) = fval(p, &["D", "Dm", "meanDia", "meanDiameter", "mean"])? {
        inp.spring_d_mean = v;
    } else if let Some(d2) = fval(p, &["D2", "outerDia", "outer"])? {
        inp.spring_d_mean = d2 - inp.spring_d;
    } else if let Some(d1) = fval(p, &["D1", "innerDia", "inner"])? {
        inp.spring_d_mean = d1 + inp.spring_d;
    }
    if let Some(v) = fval(p, &["Na", "nActive", "na"])? {
        inp.spring_na = v;
    }
    inp.spring_n_total = fval(p, &["Nt", "nTotal", "nt"])?;
    if let Some(v) = fval(p, &["L0", "L", "freeLength", "free"])? {
        inp.spring_l0 = v;
    }
    if let Some(e) = sval(p, &["end", "ends", "endType", "endForm"]) {
        inp.spring_end = e;
    }
    inp.spring_deflection = fval(p, &["delta", "deflection", "workingDeflection"])?;
    inp.spring_load = fval(p, &["P", "load", "F", "workingLoad"])?;
    if let Some(v) = fval(p, &["Fi", "initialTension", "F0"])? {
        inp.spring_fi = v;
    }
    if let Some(v) = fval(p, &["theta", "angle", "thetaDeg", "workingAngle"])? {
        inp.spring_theta = v;
    }
    inp.spring_g = fval(p, &["G", "gGPa"])?;
    inp.spring_e = fval(p, &["E", "eGPa"])?;
    inp.spring_sigma_b = fval(p, &["sigmaB", "sigma_b", "tensile", "tensileStrength"])?;
    inp.spring_tau_a = fval(p, &["tauA", "tau_a", "allowableShear", "tauAllow"])?;
    inp.spring_sigma_a = fval(p, &["sigmaA", "sigma_a", "allowableBending", "sigmaAllow"])?;
    Ok(())
}

fn parse_duct(p: &Value, inp: &mut CalcInput) -> Result<(), String> {
    if let Some(s) = sval(p, &["shape"]) {
        inp.duct_shape = DuctShape::from_key(&s).ok_or_else(|| format!("알 수 없는 덕트 단면 `{s}`: circle, rect"))?;
    }
    if let Some(s) = sval(p, &["flowMode", "direction", "basis"]) {
        inp.duct_flow_mode = DuctFlowMode::from_key(&s).ok_or_else(|| format!("알 수 없는 `flowMode` `{s}`: n2a (Nm³→Am³), a2n (Am³→Nm³)"))?;
    }
    if let Some(v) = fval(p, &["Q", "q", "flow", "flowM3Min"])? {
        inp.duct_q = v;
    }
    if let Some(v) = fval(p, &["T", "temp", "tempC", "temperature"])? {
        inp.duct_temp_c = v;
    }
    let pg_unit = sval(p, &["pgUnit", "pressureUnit"]).unwrap_or_else(|| "mmAq".to_string()).to_ascii_lowercase();
    if let Some(v) = fval(p, &["Pg", "pg", "gauge", "staticPressure"])? {
        inp.duct_pg_pa = match pg_unit.as_str() {
            "pa" => v,
            "kpa" => v * 1000.0,
            "mmaq" | "mmh2o" | "mm_aq" => v * MMAQ_PA,
            other => return Err(format!("알 수 없는 압력 단위 `{other}`: mmAq, Pa, kPa")),
        };
    }
    if let Some(v) = fval(p, &["P0", "p0", "atmospheric", "referencePressure"])? {
        inp.duct_p0_pa = v;
    }
    if let Some(s) = sval(p, &["ref", "refState", "stdRef", "reference"]) {
        let r = duct_ref_state(&s).ok_or_else(|| format!("알 수 없는 표준 기준 `{s}`: n (0℃ Nm³), s20 (20℃ 상온)"))?;
        inp.duct_ref = r.key.to_string();
    }
    if let Some(v) = fval(p, &["D", "d", "diameter"])? {
        inp.duct_d = v;
    }
    if let Some(v) = fval(p, &["W", "w", "width"])? {
        inp.duct_w = v;
    }
    if let Some(v) = fval(p, &["H", "h", "height"])? {
        inp.duct_h = v;
    }
    if let Some(s) = sval(p, &["dust", "dustClass"]) {
        let d =
            duct_dust_class(&s).ok_or_else(|| format!("알 수 없는 분진 종류 `{s}`: vapor, fume, fine_light, dry_dust, general, heavy, wet_heavy"))?;
        inp.duct_dust = d.key.to_string();
    }
    if let Some(v) = fval(p, &["vTarget", "v_target", "targetVelocity"])? {
        inp.duct_v_target = v;
    }
    if let Some(s) = sval(p, &["material", "roughnessPreset", "roughnessKey", "ductMaterial"]) {
        if let Some(r) = duct_roughness(&s) {
            inp.duct_epsilon_mm = r.eps_mm;
        } else {
            return Err(format!("알 수 없는 덕트 재질 `{s}`: galvanized, steel, stainless, pvc (또는 `epsilon` 직접 입력)"));
        }
    }
    if let Some(v) = fval(p, &["epsilon", "roughness", "eps"])? {
        inp.duct_epsilon_mm = v;
    }
    if let Some(v) = fval(p, &["L", "length", "lengthM"])? {
        inp.duct_length_m = v;
    }
    if let Some(v) = fval(p, &["Leq", "lEq", "equivalentLength"])? {
        inp.duct_le_eq_m = v;
    }
    if let Some(v) = fval(p, &["zeta", "sumZeta", "sigmaZeta", "localLoss"])? {
        inp.duct_zeta = v;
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
        CalcTab::Spring => compute_spring(inp),
        CalcTab::Duct => compute_duct(inp),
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

// ------------------------------- 7 · Coil spring -----------------------------------------

/// Wahl stress correction factor `K = (4C−1)/(4C−4) + 0.615/C` (C > 1).
fn wahl_k(c: f64) -> f64 {
    (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c
}

/// Bending stress correction factor `Ki = (4C²−C−1)/(4C(C−1))` (C > 1).
fn ki_bending(c: f64) -> f64 {
    (4.0 * c * c - c - 1.0) / (4.0 * c * (c - 1.0))
}

/// Validate `d`, `D` and `Na` and return `(d, D, Na, C, K)`.
fn spring_geometry(inp: &CalcInput) -> Result<(f64, f64, f64, f64, f64), String> {
    let (d, dm, na) = (inp.spring_d, inp.spring_d_mean, inp.spring_na);
    if not_positive(d) || not_positive(dm) || not_positive(na) {
        return Err("선경 d, 평균코일지름 D, 유효권수 Na는 모두 0보다 커야 합니다".into());
    }
    if dm <= d {
        return Err(format!("평균코일지름 D({})는 선경 d({})보다 커야 합니다 (스프링 지수 C > 1)", num(dm, 2), num(d, 2)));
    }
    if na > 1000.0 {
        return Err(format!("유효권수 Na는 1000 이하여야 합니다 (입력: {})", num(na, 1)));
    }
    let c = dm / d;
    Ok((d, dm, na, c, wahl_k(c)))
}

/// Spring wire material preset and the `G` (MPa) · `σb` (MPa) to calculate with.
fn spring_wire_props(inp: &CalcInput, m: crate::cmd::spring::Material, d: f64) -> Result<(f64, f64), String> {
    let need = || "사용자 지정(custom) 스프링 재질은 `G`(GPa)와 `sigmaB`(MPa)를 입력하세요".to_string();
    let g_mpa = match inp.spring_g {
        Some(g) => g * 1000.0,
        None => m.g_mpa().ok_or_else(need)?,
    };
    let sigma_b = match inp.spring_sigma_b {
        Some(s) => s,
        None => m.sigma_b_mpa(d).ok_or_else(need)?,
    };
    if not_positive(g_mpa) {
        return Err("횡탄성계수 G(GPa)는 0보다 커야 합니다".into());
    }
    if not_positive(sigma_b) {
        return Err("인장강도 sigmaB(MPa)는 0보다 커야 합니다".into());
    }
    Ok((g_mpa, sigma_b))
}

/// The spring material named by the input (`swp_b`, `swp_a`, `swc`, `sus304_wpb`, `sup9`, `sup10`, `pbw`, `custom`).
fn spring_material(inp: &CalcInput) -> Result<crate::cmd::spring::Material, String> {
    crate::cmd::spring::Material::from_key(&inp.spring_material)
        .ok_or_else(|| format!("알 수 없는 스프링 재질 `{}`: swp_b, swp_a, swc, sus304_wpb, sup9, sup10, pbw, custom", inp.spring_material))
}

fn compute_spring(inp: &CalcInput) -> Result<CalcResult, String> {
    let material = spring_material(inp)?;
    match inp.spring_kind {
        SpringKind::Compression => compute_spring_compression(inp, material),
        SpringKind::Tension => compute_spring_tension(inp, material),
        SpringKind::Torsion => compute_spring_torsion(inp, material),
    }
}

fn compute_spring_compression(inp: &CalcInput, material: crate::cmd::spring::Material) -> Result<CalcResult, String> {
    use crate::cmd::spring::{self as coil, SpringInput, StressMode};
    let (d, dm, na, c, _kw) = spring_geometry(inp)?;
    let end =
        SpringEnd::from_key(&inp.spring_end).ok_or_else(|| format!("알 수 없는 양단 형식 `{}`: closed_ground, closed, open", inp.spring_end))?;
    let l0 = inp.spring_l0;
    if not_positive(l0) {
        return Err("자유장 L0(mm)은 0보다 커야 합니다".into());
    }
    let nt = inp.spring_n_total.unwrap_or_else(|| end.total_turns(na));
    if !nt.is_finite() || nt + 1e-9 < na {
        return Err(format!("총권수 Nt({})는 유효권수 Na({}) 이상이어야 합니다", num(nt, 2), num(na, 2)));
    }
    if nt > 1000.0 {
        return Err(format!("총권수 Nt는 1000 이하여야 합니다 (입력: {})", num(nt, 1)));
    }
    let (g_mpa, sigma_b) = spring_wire_props(inp, material, d)?;
    let hs = (nt + 1.0) * d;
    if l0 <= hs {
        return Err(format!("자유장 L0({})은 밀착높이 Hs({})보다 커야 합니다", num(l0, 1), num(hs, 2)));
    }
    let usable = l0 - hs;
    let k_est = g_mpa * d.powi(4) / (8.0 * na * dm.powi(3));
    if !(k_est.is_finite() && k_est > 0.0) {
        return Err("스프링 상수를 계산할 수 없습니다 (입력값을 확인하세요)".into());
    }
    let delta = match inp.spring_load {
        Some(p) => {
            if not_positive(p) {
                return Err(format!("작동 하중 P(N)은 0보다 커야 합니다 (입력: {})", num(p, 2)));
            }
            p / k_est
        }
        None => inp.spring_deflection.unwrap_or_else(|| (0.2 * l0).min(0.5 * usable)),
    };
    if not_positive(delta) {
        return Err(format!("작동 처짐 δ(mm)는 0보다 커야 합니다 (입력: {})", num(delta, 2)));
    }
    if delta >= l0 {
        return Err(format!("작동 처짐 δ({})는 자유장 L0({})보다 작아야 합니다", num(delta, 1), num(l0, 1)));
    }
    // Reuse the verified SPRING module calculation (KS B 2402 presets, Wahl K, solid height, check messages).
    let mut sinp = SpringInput::with_preset(material, d, dm, na, nt, l0);
    sinp.ground_ends = end == SpringEnd::ClosedGround;
    sinp.stress_mode = StressMode::Static;
    sinp.tau_allow_mpa = inp.spring_tau_a;
    sinp.g_mpa = g_mpa;
    sinp.sigma_b_mpa = sigma_b;
    sinp.stages = vec![l0 - delta];
    let res = coil::compute(&sinp)?;
    let st = res.stages.first().ok_or_else(|| "스프링 하중 단계 결과가 없습니다".to_string())?;
    let tau = st.shear_mpa;
    let tau_allow = res.tau_allow_mpa;
    let safety = if tau > 0.0 { tau_allow / tau } else { f64::NAN };
    let slenderness = res.slenderness;

    let mut checks = Vec::new();
    let c_v = if (4.0..=22.0).contains(&c) { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "spring_index",
        "스프링 지수 C",
        c_v,
        if c_v == Verdict::Ok {
            format!("C = D/d = {} (권장 4~22) — OK", num(c, 2))
        } else {
            format!("C = D/d = {} (권장 4~22 벗어남) — 성형·응력 주의", num(c, 2))
        },
    ));
    let b_v = if slenderness <= 4.0 { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "spring_buckling",
        "좌굴 L0/D",
        b_v,
        if b_v == Verdict::Ok {
            format!("L0/D = {} (권장 ≤ 4.0) — 좌굴 여유 OK", num(slenderness, 2))
        } else {
            format!("L0/D = {} > 4.0 — 좌굴 주의 (가이드·보스 사용)", num(slenderness, 2))
        },
    ));
    let s_v = n_verdict(safety);
    checks.push(check(
        "spring_stress",
        "전단응력 안전율",
        s_v,
        match s_v {
            Verdict::Ok => format!("τ = {} MPa ≤ 허용 {} MPa · n = τa/τ = {} (≥ 1.2)", num(tau, 1), num(tau_allow, 1), num(safety, 2)),
            Verdict::Warn => format!("τ = {} MPa, 허용 {} MPa · n = {} (1.0~1.2) — 여유가 작습니다", num(tau, 1), num(tau_allow, 1), num(safety, 2)),
            Verdict::Ng => format!("τ = {} MPa > 허용 {} MPa · n = {} < 1.0 — 선경·재질을 올리세요", num(tau, 1), num(tau_allow, 1), num(safety, 2)),
        },
    ));
    let solid_v = if delta <= usable + 1e-9 { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "spring_solid",
        "밀착 여유",
        solid_v,
        if solid_v == Verdict::Ok {
            format!("δ = {} mm ≤ 가용 처짐 L0−Hs = {} mm — OK", num(delta, 2), num(usable, 2))
        } else {
            format!("δ = {} mm > 가용 처짐 L0−Hs = {} mm — 밀착 간섭", num(delta, 2), num(usable, 2))
        },
    ));
    let verdict = worst(&checks);

    let inputs = vec![
        CalcRow::new("스프링 종류", SpringKind::Compression.label(), ""),
        CalcRow::new("재질", material.label(), ""),
        CalcRow::new("선경 d", num(d, 2), "mm"),
        CalcRow::new("평균코일지름 D", num(dm, 2), "mm"),
        CalcRow::new("유효권수 Na", num(na, 2), ""),
        CalcRow::new("총권수 Nt", num(nt, 2), ""),
        CalcRow::new("자유장 L0", num(l0, 1), "mm"),
        CalcRow::new("양단 형식", end.label(), ""),
        CalcRow::new("작동 처짐 δ", num(delta, 2), "mm"),
    ];
    let results = vec![
        CalcRow::new("스프링 상수 k", num(res.rate_n_mm, 4), "N/mm"),
        CalcRow::new("밀착높이 Hs", num(res.solid_height, 2), "mm"),
        CalcRow::new("가용 처짐 L0−Hs", num(usable, 2), "mm"),
        CalcRow::new("스프링 지수 C", num(c, 2), ""),
        CalcRow::new("Wahl 응력수정계수 K", num(res.wahl_k, 4), ""),
        CalcRow::new("작동 하중 P", num(st.load_n, 2), "N"),
        CalcRow::new("전단응력 τ", num(tau, 1), "MPa"),
        CalcRow::new("허용전단응력 τa", num(tau_allow, 1), "MPa"),
        CalcRow::new("안전율 n", num(safety, 2), ""),
        CalcRow::new("세장비 L0/D", num(slenderness, 2), ""),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("d", d),
        ("D", dm),
        ("Na", na),
        ("Nt", nt),
        ("L0", l0),
        ("delta", delta),
        ("k", res.rate_n_mm),
        ("Hs", res.solid_height),
        ("HsGround", res.solid_height_ground),
        ("usableDeflection", usable),
        ("C", c),
        ("K", res.wahl_k),
        ("P", st.load_n),
        ("tauMPa", tau),
        ("tauAllowMPa", tau_allow),
        ("safety", safety),
        ("slenderness", slenderness),
        ("G_GPa", g_mpa / 1000.0),
        ("sigmaB_MPa", sigma_b),
    ] {
        values.insert(k.into(), json!(v));
    }
    values.insert("kind".into(), json!(SpringKind::Compression.key()));
    values.insert("end".into(), json!(end.key()));
    let title = format!("{} 계산 — {} · d {} · D {} · Na {}", SpringKind::Compression.label(), material.label(), num(d, 2), num(dm, 1), num(na, 1));
    let summary = format!(
        "압축 d={} D={} Na={} L0={} ({}): k = {} N/mm · Hs = {} mm · P = {} N · τ = {} MPa / 허용 {} MPa · n = {} ({})",
        num(d, 2),
        num(dm, 1),
        num(na, 1),
        num(l0, 1),
        end.label(),
        num(res.rate_n_mm, 4),
        num(res.solid_height, 2),
        num(st.load_n, 2),
        num(tau, 1),
        num(tau_allow, 1),
        num(safety, 2),
        verdict.label()
    );
    Ok(finish_result(
        CalcTab::Spring,
        ResultDraft {
            title,
            subtitle: "KS B 2402 / Wahl · k = G·d⁴/(8·D³·Na) · τ = K·8·P·D/(π·d³) · K = (4C−1)/(4C−4) + 0.615/C · Hs = (Nt+1)·d · 좌굴 L0/D ≤ 4"
                .to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

fn compute_spring_tension(inp: &CalcInput, material: crate::cmd::spring::Material) -> Result<CalcResult, String> {
    let (d, dm, na, c, kw) = spring_geometry(inp)?;
    let (g_mpa, sigma_b) = spring_wire_props(inp, material, d)?;
    let fi = inp.spring_fi;
    if !fi.is_finite() || fi < 0.0 {
        return Err(format!("초기장력 Fi(N)는 0 이상이어야 합니다 (입력: {})", num(fi, 2)));
    }
    let k = g_mpa * d.powi(4) / (8.0 * na * dm.powi(3));
    if !(k.is_finite() && k > 0.0) {
        return Err("스프링 상수를 계산할 수 없습니다 (입력값을 확인하세요)".into());
    }
    let delta = match inp.spring_load {
        Some(p) => {
            if p <= fi {
                return Err(format!("작동 하중 P({} N)는 초기장력 Fi({} N)보다 커야 합니다", num(p, 2), num(fi, 2)));
            }
            (p - fi) / k
        }
        None => inp.spring_deflection.unwrap_or(15.0),
    };
    if not_positive(delta) {
        return Err(format!("작동 처짐 δ(mm)는 0보다 커야 합니다 (입력: {})", num(delta, 2)));
    }
    let p_load = fi + k * delta;
    let tau = kw * 8.0 * p_load * dm / (PI * d.powi(3));
    let tau_allow = match inp.spring_tau_a {
        Some(t) => t,
        None => 0.45 * sigma_b,
    };
    if not_positive(tau_allow) {
        return Err("허용전단응력 tauA(MPa)는 0보다 커야 합니다".into());
    }
    let safety = if tau > 0.0 { tau_allow / tau } else { f64::NAN };

    let mut checks = Vec::new();
    let c_v = if (4.0..=22.0).contains(&c) { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "spring_index",
        "스프링 지수 C",
        c_v,
        if c_v == Verdict::Ok {
            format!("C = D/d = {} (권장 4~22) — OK", num(c, 2))
        } else {
            format!("C = D/d = {} (권장 4~22 벗어남) — 성형·응력 주의", num(c, 2))
        },
    ));
    let s_v = n_verdict(safety);
    checks.push(check(
        "spring_stress",
        "본체 전단응력 안전율",
        s_v,
        match s_v {
            Verdict::Ok => {
                format!("본체 τ = {} MPa ≤ 허용 {} MPa · n = τa/τ = {} (≥ 1.2) — 후크부는 별도 검토", num(tau, 1), num(tau_allow, 1), num(safety, 2))
            }
            Verdict::Warn => format!(
                "본체 τ = {} MPa, 허용 {} MPa · n = {} (1.0~1.2) — 여유가 작습니다 (후크부 별도 검토)",
                num(tau, 1),
                num(tau_allow, 1),
                num(safety, 2)
            ),
            Verdict::Ng => {
                format!("본체 τ = {} MPa > 허용 {} MPa · n = {} < 1.0 — 선경·재질을 올리세요", num(tau, 1), num(tau_allow, 1), num(safety, 2))
            }
        },
    ));
    let verdict = worst(&checks);

    let inputs = vec![
        CalcRow::new("스프링 종류", SpringKind::Tension.label(), ""),
        CalcRow::new("재질", material.label(), ""),
        CalcRow::new("선경 d", num(d, 2), "mm"),
        CalcRow::new("평균코일지름 D", num(dm, 2), "mm"),
        CalcRow::new("유효권수 Na", num(na, 2), ""),
        CalcRow::new("초기장력 Fi", num(fi, 2), "N"),
        CalcRow::new("작동 처짐 δ", num(delta, 2), "mm"),
    ];
    let results = vec![
        CalcRow::new("스프링 상수 k", num(k, 4), "N/mm"),
        CalcRow::new("스프링 지수 C", num(c, 2), ""),
        CalcRow::new("Wahl 응력수정계수 K", num(kw, 4), ""),
        CalcRow::new("작동 하중 P = Fi+kδ", num(p_load, 2), "N"),
        CalcRow::new("본체 전단응력 τ", num(tau, 1), "MPa"),
        CalcRow::new("허용전단응력 τa", num(tau_allow, 1), "MPa"),
        CalcRow::new("안전율 n", num(safety, 2), ""),
        CalcRow::new("후크부 응력", "별도 검토 (참고값)", ""),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("d", d),
        ("D", dm),
        ("Na", na),
        ("delta", delta),
        ("Fi", fi),
        ("k", k),
        ("C", c),
        ("K", kw),
        ("P", p_load),
        ("tauMPa", tau),
        ("tauAllowMPa", tau_allow),
        ("safety", safety),
        ("G_GPa", g_mpa / 1000.0),
        ("sigmaB_MPa", sigma_b),
    ] {
        values.insert(k.into(), json!(v));
    }
    values.insert("kind".into(), json!(SpringKind::Tension.key()));
    let title = format!("{} 계산 — {} · d {} · D {} · Na {}", SpringKind::Tension.label(), material.label(), num(d, 2), num(dm, 1), num(na, 1));
    let summary = format!(
        "인장 d={} D={} Na={} Fi={} N δ={}: k = {} N/mm · P = Fi+kδ = {} N · τ = {} MPa / 허용 {} MPa · n = {} ({}) · 후크부 별도 검토(참고값)",
        num(d, 2),
        num(dm, 1),
        num(na, 1),
        num(fi, 2),
        num(delta, 2),
        num(k, 4),
        num(p_load, 2),
        num(tau, 1),
        num(tau_allow, 1),
        num(safety, 2),
        verdict.label()
    );
    Ok(finish_result(
        CalcTab::Spring,
        ResultDraft {
            title,
            subtitle: "KS B 2402 참고 · k = G·d⁴/(8·D³·Na) · P = Fi + k·δ · τ = K·8·P·D/(π·d³) · n = τa/τ · 허용 τa = 0.45·σb(참고) · 후크부 굽힘·비틀림 응력은 별도 검토"
                .to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

fn compute_spring_torsion(inp: &CalcInput, material: crate::cmd::spring::Material) -> Result<CalcResult, String> {
    let (d, dm, na, c, _kw) = spring_geometry(inp)?;
    let e_gpa = inp.spring_e.unwrap_or_else(|| spring_torsion_e_gpa(material));
    let e_mpa = e_gpa * 1000.0;
    if not_positive(e_mpa) {
        return Err("탄성계수 E(GPa)는 0보다 커야 합니다".into());
    }
    let theta = inp.spring_theta;
    if not_positive(theta) {
        return Err(format!("작동 각도 theta(°)는 0보다 커야 합니다 (입력: {})", num(theta, 1)));
    }
    let sigma_allow = match (inp.spring_sigma_a, inp.spring_sigma_b.or_else(|| material.sigma_b_mpa(d))) {
        (Some(s), _) => s,
        (None, Some(sb)) => 0.50 * sb,
        (None, None) => return Err("사용자 지정(custom) 비틀림 스프링 재질은 `sigmaA`(MPa) 또는 `sigmaB`(MPa)를 입력하세요".into()),
    };
    if not_positive(sigma_allow) {
        return Err("허용굽힘응력 sigmaA(MPa)는 0보다 커야 합니다".into());
    }
    let ki = ki_bending(c);
    let k_rad = e_mpa * d.powi(4) / (64.0 * dm * na);
    if !(k_rad.is_finite() && k_rad > 0.0) {
        return Err("스프링 상수를 계산할 수 없습니다 (입력값을 확인하세요)".into());
    }
    let k_deg = k_rad * PI / 180.0;
    let moment = k_rad * theta.to_radians();
    let sigma = ki * 32.0 * moment / (PI * d.powi(3));
    let safety = if sigma > 0.0 { sigma_allow / sigma } else { f64::NAN };

    let mut checks = Vec::new();
    let c_v = if (4.0..=22.0).contains(&c) { Verdict::Ok } else { Verdict::Warn };
    checks.push(check(
        "spring_index",
        "스프링 지수 C",
        c_v,
        if c_v == Verdict::Ok {
            format!("C = D/d = {} (권장 4~22) — OK", num(c, 2))
        } else {
            format!("C = D/d = {} (권장 4~22 벗어남) — 성형 응력 주의", num(c, 2))
        },
    ));
    let s_v = n_verdict(safety);
    checks.push(check(
        "spring_stress",
        "굽힘응력 안전율",
        s_v,
        match s_v {
            Verdict::Ok => format!("σ = {} MPa ≤ 허용굽힘 σa {} MPa · n = σa/σ = {} (≥ 1.2)", num(sigma, 1), num(sigma_allow, 1), num(safety, 2)),
            Verdict::Warn => {
                format!("σ = {} MPa, 허용굽힘 σa {} MPa · n = {} (1.0~1.2) — 여유가 작습니다", num(sigma, 1), num(sigma_allow, 1), num(safety, 2))
            }
            Verdict::Ng => {
                format!("σ = {} MPa > 허용굽힘 σa {} MPa · n = {} < 1.0 — 선경·재질을 올리세요", num(sigma, 1), num(sigma_allow, 1), num(safety, 2))
            }
        },
    ));
    let verdict = worst(&checks);

    let inputs = vec![
        CalcRow::new("스프링 종류", SpringKind::Torsion.label(), ""),
        CalcRow::new("재질", material.label(), ""),
        CalcRow::new("선경 d", num(d, 2), "mm"),
        CalcRow::new("평균코일지름 D", num(dm, 2), "mm"),
        CalcRow::new("유효권수 Na", num(na, 2), ""),
        CalcRow::new("작동 각도 θ", num(theta, 1), "°"),
        CalcRow::new("탄성계수 E", num(e_gpa, 1), "GPa"),
    ];
    let results = vec![
        CalcRow::new("스프링 상수 kθ (/rad)", num(k_rad, 2), "N·mm/rad"),
        CalcRow::new("스프링 상수 kθ (/°)", num(k_deg, 3), "N·mm/°"),
        CalcRow::new("스프링 지수 C", num(c, 2), ""),
        CalcRow::new("굽힘응력수정계수 Ki", num(ki, 4), ""),
        CalcRow::new("작동 토크 M = kθ·θ", num(moment, 2), "N·mm"),
        CalcRow::new("굽힘응력 σ", num(sigma, 1), "MPa"),
        CalcRow::new("허용굽힘응력 σa", num(sigma_allow, 1), "MPa"),
        CalcRow::new("안전율 n", num(safety, 2), ""),
    ];
    let mut values = Map::new();
    for (k, v) in [
        ("d", d),
        ("D", dm),
        ("Na", na),
        ("thetaDeg", theta),
        ("E_GPa", e_gpa),
        ("kRad", k_rad),
        ("kDeg", k_deg),
        ("C", c),
        ("Ki", ki),
        ("M", moment),
        ("sigmaMPa", sigma),
        ("sigmaAllowMPa", sigma_allow),
        ("safety", safety),
    ] {
        values.insert(k.into(), json!(v));
    }
    values.insert("kind".into(), json!(SpringKind::Torsion.key()));
    let title = format!("{} 계산 — {} · d {} · D {} · Na {}", SpringKind::Torsion.label(), material.label(), num(d, 2), num(dm, 1), num(na, 1));
    let summary = format!(
        "비틀림 d={} D={} Na={} θ={}°: kθ = {} N·mm/rad ({} N·mm/°) · M = {} N·mm · σ = {} MPa / 허용 {} MPa · n = {} ({})",
        num(d, 2),
        num(dm, 1),
        num(na, 1),
        num(theta, 1),
        num(k_rad, 2),
        num(k_deg, 3),
        num(moment, 2),
        num(sigma, 1),
        num(sigma_allow, 1),
        num(safety, 2),
        verdict.label()
    );
    Ok(finish_result(
        CalcTab::Spring,
        ResultDraft {
            title,
            subtitle: "원통 비틀림 코일 스프링 · kθ = E·d⁴/(64·D·Na) · M = kθ·θ · σ = Ki·32·M/(π·d³) · Ki = (4C²−C−1)/(4C(C−1)) · E(206/193/110 GPa)·σa = 0.50·σb(참고값)"
                .to_string(),
            inputs,
            results,
            checks,
            summary,
            values,
        },
    ))
}

// ------------------------------- 8 · Duct · airflow ----------------------------------------------

fn compute_duct(inp: &CalcInput) -> Result<CalcResult, String> {
    // --- 입력 검증 ---
    if not_positive(inp.duct_q) {
        return Err("기준 풍량 Q는 0보다 커야 합니다".into());
    }
    if !inp.duct_temp_c.is_finite() || !(-50.0..=1000.0).contains(&inp.duct_temp_c) {
        return Err(format!("가스 온도 T는 -50~1000 ℃여야 합니다 (입력: {})", num(inp.duct_temp_c, 1)));
    }
    if not_positive(inp.duct_p0_pa) {
        return Err("기준 대기압 P0는 0보다 커야 합니다".into());
    }
    if !inp.duct_pg_pa.is_finite() {
        return Err("게이지 압력 Pg가 유한한 숫자가 아닙니다".into());
    }
    let p_a = inp.duct_p0_pa + inp.duct_pg_pa;
    if not_positive(p_a) {
        return Err("절대 압력 P_a = P0 + Pg가 0 이하입니다 — 게이지 압력과 기준 대기압을 확인하세요".into());
    }
    let ref_state = duct_ref_state(&inp.duct_ref).ok_or_else(|| format!("알 수 없는 표준 기준 `{}`", inp.duct_ref))?;
    let dust = duct_dust_class(&inp.duct_dust).ok_or_else(|| format!("알 수 없는 분진 종류 `{}`", inp.duct_dust))?;
    if not_positive(inp.duct_v_target) {
        return Err("목표 유속 v_target은 0보다 커야 합니다".into());
    }
    if !inp.duct_epsilon_mm.is_finite() || inp.duct_epsilon_mm < 0.0 {
        return Err("거칠기 ε은 0 이상이어야 합니다".into());
    }
    if not_positive(inp.duct_length_m) {
        return Err("직관 길이 L은 0보다 커야 합니다".into());
    }
    if !inp.duct_le_eq_m.is_finite() || inp.duct_le_eq_m < 0.0 {
        return Err("등가 길이 Leq는 0 이상이어야 합니다".into());
    }
    if !inp.duct_zeta.is_finite() || inp.duct_zeta < 0.0 {
        return Err("국부손실계수 Σζ는 0 이상이어야 합니다".into());
    }
    // --- 단면 기하 ---
    let (area_mm2, width_mm, height_mm, d_h_mm, d_e_mm) = match inp.duct_shape {
        DuctShape::Circle => {
            if not_positive(inp.duct_d) {
                return Err("원형 덕트 내경 D는 0보다 커야 합니다".into());
            }
            let a = PI * inp.duct_d * inp.duct_d / 4.0;
            (a, inp.duct_d, inp.duct_d, inp.duct_d, inp.duct_d)
        }
        DuctShape::Rect => {
            if not_positive(inp.duct_w) || not_positive(inp.duct_h) {
                return Err("사각 덕트 가로 W와 세로 H는 0보다 커야 합니다".into());
            }
            let a = inp.duct_w * inp.duct_h;
            let dh = 2.0 * inp.duct_w * inp.duct_h / (inp.duct_w + inp.duct_h);
            let de = huebscher_equivalent_mm(inp.duct_w, inp.duct_h);
            (a, inp.duct_w, inp.duct_h, dh, de)
        }
    };
    let rel_rough = inp.duct_epsilon_mm / d_e_mm;
    if rel_rough > 0.05 {
        return Err(format!("상대 거칠기 ε/De = {rel_rough:.4} 가 0.05를 넘습니다 — Swamee-Jain 적용 범위를 벗어납니다"));
    }
    // --- 표준상태 보정 (이상기체 PV/T = 일정) ---
    let t_a = inp.duct_temp_c + 273.15;
    let t_ref = ref_state.temp_k;
    let (q_n, q_a) = match inp.duct_flow_mode {
        DuctFlowMode::NormalToActual => (inp.duct_q, inp.duct_q * (inp.duct_p0_pa / p_a) * (t_a / t_ref)),
        DuctFlowMode::ActualToNormal => (inp.duct_q * (p_a / inp.duct_p0_pa) * (t_ref / t_a), inp.duct_q),
    };
    let rho = ref_state.rho * (p_a / inp.duct_p0_pa) * (t_ref / t_a);
    let mu = sutherland_air_mu(t_a);
    let nu = mu / rho;
    // --- 유속·Reynolds·마찰계수 ---
    let q_a_m3s = q_a / 60.0;
    let area_m2 = area_mm2 / 1_000_000.0;
    let v = q_a_m3s / area_m2;
    let d_h_m = d_h_mm / 1000.0;
    let d_e_m = d_e_mm / 1000.0;
    let re = rho * v * d_h_m / mu;
    let (f, regime) = darcy_friction_factor(re, rel_rough);
    let p_d = 0.5 * rho * v * v;
    let dp_straight = f * (inp.duct_length_m / d_e_m) * p_d;
    let dp_eq = f * (inp.duct_le_eq_m / d_e_m) * p_d;
    let dp_minor = inp.duct_zeta * p_d;
    let dp_total = dp_straight + dp_eq + dp_minor;
    let per_m = dp_straight / inp.duct_length_m;
    // --- 덕트 크기 권장 ---
    let d_req_mm = (4.0 * q_a_m3s / (PI * inp.duct_v_target)).sqrt() * 1000.0;
    let (d_rec_mm, v_rec, h_rec_mm) = match inp.duct_shape {
        DuctShape::Circle => {
            let d_rec = best_nominal_diameter(q_a_m3s, dust.v_min, dust.v_max).unwrap_or(inp.duct_d);
            let dm = d_rec / 1000.0;
            (d_rec, q_a_m3s / (PI * dm * dm / 4.0), 0.0)
        }
        DuctShape::Rect => {
            let h_rec = best_rect_height(inp.duct_w, q_a_m3s, dust.v_min, dust.v_max).unwrap_or(inp.duct_h);
            (0.0, q_a_m3s / (inp.duct_w * h_rec / 1_000_000.0), h_rec)
        }
    };
    // --- 판정 ---
    let mut checks: Vec<KsCheck> = Vec::new();
    let range_txt = format!("{}~{} m/s", num(dust.v_min, 1), num(dust.v_max, 1));
    let (vel_verdict, vel_msg) = if v < dust.v_min {
        (Verdict::Ng, format!("유속 {} m/s — 최소 {} m/s보다 느림 (저속: 분진 침강·막힘 위험, 적정 {range_txt})", num(v, 2), num(dust.v_min, 1)))
    } else if v > dust.v_max {
        (
            Verdict::Warn,
            format!("유속 {} m/s — 최대 {} m/s보다 빠름 (과속: 마모·소음·압력손실 증가, 적정 {range_txt})", num(v, 2), num(dust.v_max, 1)),
        )
    } else {
        (Verdict::Ok, format!("유속 {} m/s — 적정 범위 {range_txt} 안 ({})", num(v, 2), dust.label))
    };
    checks.push(check("duct_velocity", "유속 판정", vel_verdict, vel_msg));
    match inp.duct_shape {
        DuctShape::Circle => {
            let nominal = DUCT_NOMINAL_MM.iter().any(|n| (n - inp.duct_d).abs() < 0.5);
            let nearest =
                DUCT_NOMINAL_MM.iter().copied().min_by(|a, b| (a - inp.duct_d).abs().total_cmp(&(b - inp.duct_d).abs())).unwrap_or(inp.duct_d);
            if nominal {
                checks.push(check("duct_nominal", "표준 호칭경", Verdict::Ok, format!("Ø{} mm — 스파이럴 덕트 표준 호칭경", num(inp.duct_d, 0))));
            } else {
                checks.push(check(
                    "duct_nominal",
                    "표준 호칭경",
                    Verdict::Warn,
                    format!(
                        "Ø{} mm는 표준 호칭경이 아닙니다 — 가까운 호칭 Ø{} mm (권장 Ø{} mm · 유속 {} m/s)",
                        num(inp.duct_d, 0),
                        num(nearest, 0),
                        num(d_rec_mm, 0),
                        num(v_rec, 2)
                    ),
                ));
            }
        }
        DuctShape::Rect => {
            let ratio = inp.duct_w.max(inp.duct_h) / inp.duct_w.min(inp.duct_h);
            if ratio <= 8.0 {
                checks.push(check(
                    "duct_aspect",
                    "단면 비율",
                    Verdict::Ok,
                    format!("W/H = {} — Huebscher 등가직경 적용 범위(8:1 이하)", num(ratio, 2)),
                ));
            } else {
                checks.push(check(
                    "duct_aspect",
                    "단면 비율",
                    Verdict::Warn,
                    format!("W/H = {} — 8:1을 넘으면 모서리 마찰을 과소평가할 수 있습니다 (권장 H {} mm)", num(ratio, 2), num(h_rec_mm, 0)),
                ));
            }
        }
    }
    let (regime_verdict, regime_msg) = match regime {
        FlowRegime::Turbulent => (Verdict::Ok, format!("난류 (Re = {}) — Swamee-Jain 마찰계수", num(re, 0))),
        FlowRegime::Transitional => (Verdict::Warn, format!("천이역 (Re = {}) — 마찰계수 추정값(불확실)", num(re, 0))),
        FlowRegime::Laminar => (Verdict::Warn, format!("층류 (Re = {}) — f = 64/Re 적용, 덕트 반송으로는 너무 느림", num(re, 0))),
    };
    checks.push(check("duct_regime", "흐름 상태", regime_verdict, regime_msg));
    // --- 표·값 ---
    let shape_label = match inp.duct_shape {
        DuctShape::Circle => format!("원형 Ø{} mm", num(inp.duct_d, 0)),
        DuctShape::Rect => format!("사각 {}×{} mm", num(inp.duct_w, 0), num(inp.duct_h, 0)),
    };
    let title = format!("덕트·풍량 계산 — {shape_label}");
    let subtitle = "이상기체 보정 · Darcy-Weisbach · Swamee-Jain · Huebscher 등가직경 · ACGIH 반송 유속".to_string();
    let inputs = vec![
        CalcRow::new("기준 풍량 Q", num(inp.duct_q, 1), if inp.duct_flow_mode == DuctFlowMode::NormalToActual { "Nm³/min" } else { "Am³/min" }),
        CalcRow::new("변환 방향", if inp.duct_flow_mode == DuctFlowMode::NormalToActual { "Nm³→Am³" } else { "Am³→Nm³" }, ""),
        CalcRow::new("가스 온도 T", num(inp.duct_temp_c, 1), "℃"),
        CalcRow::new("게이지 압력 Pg", num(inp.duct_pg_pa, 1), "Pa"),
        CalcRow::new("기준 대기압 P0", num(inp.duct_p0_pa, 0), "Pa"),
        CalcRow::new("표준 기준", format!("{} ℃ · ρ0 {}", num(ref_state.temp_k - 273.15, 0), num(ref_state.rho, 3)), "kg/m³"),
        CalcRow::new("단면", shape_label.clone(), ""),
        CalcRow::new("분진 종류", format!("{} ({}~{})", dust.label, num(dust.v_min, 1), num(dust.v_max, 1)), "m/s"),
        CalcRow::new("목표 유속 v_target", num(inp.duct_v_target, 1), "m/s"),
        CalcRow::new("거칠기 ε", num(inp.duct_epsilon_mm, 3), "mm"),
        CalcRow::new("직관 길이 L", num(inp.duct_length_m, 1), "m"),
        CalcRow::new("등가 길이 Leq", num(inp.duct_le_eq_m, 1), "m"),
        CalcRow::new("국부손실 Σζ", num(inp.duct_zeta, 2), ""),
    ];
    let mut results = vec![
        CalcRow::new("표준 풍량 Q_n", num(q_n, 1), "Nm³/min"),
        CalcRow::new("실제 풍량 Q_a", num(q_a, 1), "Am³/min"),
        CalcRow::new("실제 풍량 Q_a", num(q_a_m3s, 3), "m³/s"),
        CalcRow::new("절대 압력 P_a", num(p_a / 1000.0, 2), "kPa"),
        CalcRow::new("실제 가스 밀도 ρ", num(rho, 3), "kg/m³"),
        CalcRow::new("공기 점도 μ", num(mu * 1e5, 3), "×10⁻⁵ Pa·s"),
        CalcRow::new("동점도 ν", num(nu * 1e6, 3), "×10⁻⁶ m²/s"),
        CalcRow::new("단면적 A", num(area_m2, 4), "m²"),
    ];
    match inp.duct_shape {
        DuctShape::Circle => {
            results.push(CalcRow::new("내경 D", num(inp.duct_d, 0), "mm"));
        }
        DuctShape::Rect => {
            results.push(CalcRow::new("사각 W×H", format!("{} × {}", num(inp.duct_w, 0), num(inp.duct_h, 0)), "mm"));
            results.push(CalcRow::new("수력직경 D_h = 2WH/(W+H)", num(d_h_mm, 1), "mm"));
            results.push(CalcRow::new("등가직경 D_e (Huebscher)", num(d_e_mm, 1), "mm"));
        }
    }
    results.extend([
        CalcRow::new("평균 유속 v", num(v, 2), "m/s"),
        CalcRow::new("Reynolds 수 Re", num(re, 0), ""),
        CalcRow::new("마찰계수 f", num(f, 4), ""),
        CalcRow::new("동압 P_d", num(p_d, 1), "Pa"),
        CalcRow::new("동압 P_d", num(p_d / MMAQ_PA, 2), "mmAq"),
        CalcRow::new("직관 마찰손실 ΔP_f", num(dp_straight, 1), "Pa"),
        CalcRow::new("직관 마찰손실 ΔP_f", num(dp_straight / MMAQ_PA, 2), "mmAq"),
        CalcRow::new("국부손실 ΔP_l", num(dp_minor, 1), "Pa"),
        CalcRow::new("국부손실 ΔP_l", num(dp_minor / MMAQ_PA, 2), "mmAq"),
        CalcRow::new("등가길이 손실 ΔP_e", num(dp_eq, 1), "Pa"),
        CalcRow::new("전체 압력손실 ΔP_total", num(dp_total, 1), "Pa"),
        CalcRow::new("전체 압력손실 ΔP_total", num(dp_total / MMAQ_PA, 2), "mmAq"),
        CalcRow::new("1 m당 압력손실", num(per_m, 2), "Pa/m"),
        CalcRow::new("1 m당 압력손실", num(per_m / MMAQ_PA, 3), "mmAq/m"),
    ]);
    match inp.duct_shape {
        DuctShape::Circle => {
            results.push(CalcRow::new("권장 내경 D_req (v_target 기준)", num(d_req_mm, 0), "mm"));
            results.push(CalcRow::new("권장 호칭경 (적정 유속)", num(d_rec_mm, 0), "mm"));
            results.push(CalcRow::new("권장 호칭경의 유속", num(v_rec, 2), "m/s"));
        }
        DuctShape::Rect => {
            results.push(CalcRow::new("권장 등가직경 D_req (v_target 기준)", num(d_req_mm, 0), "mm"));
            results.push(CalcRow::new("권장 세로 H (가로 W 유지)", num(h_rec_mm, 0), "mm"));
            results.push(CalcRow::new("권장 단면의 유속", num(v_rec, 2), "m/s"));
        }
    }
    let verdict_word = vel_verdict.label();
    let summary = format!(
        "유속 {} m/s ({}) · 전체 압력손실 {} mmAq ({} Pa) · Q_a = {} Am³/min",
        num(v, 2),
        verdict_word,
        num(dp_total / MMAQ_PA, 2),
        num(dp_total, 1),
        num(q_a, 1)
    );
    let mut values = Map::new();
    values.insert("shape".into(), json!(inp.duct_shape.key()));
    values.insert("flowMode".into(), json!(inp.duct_flow_mode.key()));
    values.insert("qN".into(), json!(q_n));
    values.insert("qA".into(), json!(q_a));
    values.insert("qAM3s".into(), json!(q_a_m3s));
    values.insert("pAbsPa".into(), json!(p_a));
    values.insert("rho".into(), json!(rho));
    values.insert("muPas".into(), json!(mu));
    values.insert("nuM2s".into(), json!(nu));
    values.insert("areaM2".into(), json!(area_m2));
    values.insert("widthMm".into(), json!(width_mm));
    values.insert("heightMm".into(), json!(height_mm));
    values.insert("dHydraulicMm".into(), json!(d_h_mm));
    values.insert("dEquivalentMm".into(), json!(d_e_mm));
    values.insert("velocity".into(), json!(v));
    values.insert("reynolds".into(), json!(re));
    values.insert("frictionFactor".into(), json!(f));
    values.insert("dynamicPressurePa".into(), json!(p_d));
    values.insert("dynamicPressureMmAq".into(), json!(p_d / MMAQ_PA));
    values.insert("frictionLossPa".into(), json!(dp_straight));
    values.insert("frictionLossMmAq".into(), json!(dp_straight / MMAQ_PA));
    values.insert("minorLossPa".into(), json!(dp_minor));
    values.insert("minorLossMmAq".into(), json!(dp_minor / MMAQ_PA));
    values.insert("equivalentLengthLossPa".into(), json!(dp_eq));
    values.insert("totalLossPa".into(), json!(dp_total));
    values.insert("totalLossMmAq".into(), json!(dp_total / MMAQ_PA));
    values.insert("lossPerMeterPa".into(), json!(per_m));
    values.insert("lossPerMeterMmAq".into(), json!(per_m / MMAQ_PA));
    values.insert("vMin".into(), json!(dust.v_min));
    values.insert("vMax".into(), json!(dust.v_max));
    values.insert("vTarget".into(), json!(inp.duct_v_target));
    values.insert("dReqMm".into(), json!(d_req_mm));
    values.insert("dRecMm".into(), json!(d_rec_mm));
    values.insert("hRecMm".into(), json!(h_rec_mm));
    values.insert("vRec".into(), json!(v_rec));
    Ok(finish_result(CalcTab::Duct, ResultDraft { title, subtitle, inputs, results, checks, summary, values }))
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

// ---------------------------------------------------------------------------------------------
// NG recommendations — verified fixes
// ---------------------------------------------------------------------------------------------

/// One verified fix for an NG result: the input changes to apply (JSON keys of this tab's `kscalc`
/// parameters) and the recomputed numbers that show why the change passes.
///
/// Every recommendation with changes was recomputed with [`compute_calc`] and has
/// `verdict == Verdict::Ok` — nothing is recommended from an estimate alone.
#[derive(Clone, Debug, PartialEq)]
pub struct CalcRecommendation {
    /// Short Korean heading that names the change, e.g. `강도등급 10.9로 올리기`.
    pub title: String,
    /// `(parameter key, new value)` pairs for the `kscalc` params of this tab (`"grade"` → `"10.9"`).
    /// Empty for a text-only hint that no single input change can apply.
    pub changes: Vec<(String, Value)>,
    /// Plain-language reason with the recomputed values, e.g. `안전율 n = 1.45 (1.2 이상이면 OK)`.
    pub detail: String,
    /// The recomputed result after the change (always `Verdict::Ok`); `None` for a text-only hint.
    pub result: Option<CalcResult>,
}

/// A numeric entry of a result's `values` map.
fn value_of(res: &CalcResult, key: &str) -> Option<f64> {
    res.values.get(key).and_then(Value::as_f64)
}

/// Text value of a JSON change, when it is a string.
fn text_value(value: &Value) -> Option<&str> {
    value.as_str()
}

/// Positive finite number of a JSON change.
fn positive_value(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| v.is_finite() && *v > 0.0)
}

/// Apply one parameter change onto `inp` with the same JSON keys the `kscalc` params use.
/// Returns `false` when the key does not belong to this tab or the value has the wrong type.
fn apply_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match inp.tab {
        CalcTab::Bolt => apply_bolt_change(inp, key, value),
        CalcTab::Shaft => apply_shaft_change(inp, key, value),
        CalcTab::Key => apply_key_change(inp, key, value),
        CalcTab::Bearing => apply_bearing_change(inp, key, value),
        CalcTab::Gear => apply_gear_change(inp, key, value),
        CalcTab::Vbelt => apply_vbelt_change(inp, key, value),
        CalcTab::Spring => apply_spring_change(inp, key, value),
        CalcTab::Duct => apply_duct_change(inp, key, value),
    }
}

/// Bolt: `size` (call size) and `grade` (property class).
fn apply_bolt_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match (key, text_value(value)) {
        ("size", Some(v)) => {
            inp.size = v.to_string();
            true
        }
        ("grade", Some(v)) => {
            inp.grade = v.to_string();
            true
        }
        _ => false,
    }
}

/// Shaft: `d` (chosen diameter), `material` (also sets its τa) and `tauA`.
fn apply_shaft_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "material" => match text_value(value).and_then(shaft_material) {
            Some(m) => {
                inp.material = m.key.to_string();
                inp.tau_a = Some(m.tau_a);
                true
            }
            None => false,
        },
        "d" => match positive_value(value) {
            Some(v) => {
                inp.diameter = Some(v);
                true
            }
            None => false,
        },
        "tauA" => match positive_value(value) {
            Some(v) => {
                inp.tau_a = Some(v);
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Key: `size`, `d` (shaft diameter), `L` (key length), `tauA` and `sigmaA`.
fn apply_key_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "size" => match text_value(value) {
            Some(v) => {
                inp.key_size = Some(v.to_string());
                true
            }
            None => false,
        },
        "d" => match positive_value(value) {
            Some(v) => {
                inp.shaft_d = v;
                true
            }
            None => false,
        },
        "L" => match positive_value(value) {
            Some(v) => {
                inp.key_length = Some(v);
                true
            }
            None => false,
        },
        "tauA" => match positive_value(value) {
            Some(v) => {
                inp.key_tau_a = v;
                true
            }
            None => false,
        },
        "sigmaA" => match positive_value(value) {
            Some(v) => {
                inp.key_sigma_a = v;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Bearing: `bearing` (designation), `C` and `C0` (catalog ratings).
fn apply_bearing_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "bearing" => match text_value(value) {
            Some(v) => {
                inp.bearing = v.to_string();
                true
            }
            None => false,
        },
        "C" => match positive_value(value) {
            Some(v) => {
                inp.c_dyn = Some(v);
                true
            }
            None => false,
        },
        "C0" => match positive_value(value) {
            Some(v) => {
                inp.c_static = Some(v);
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Gear: `m` (module), `b` (face width), `material` (also sets its σa) and `sigmaA`.
fn apply_gear_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "m" => match positive_value(value) {
            Some(v) => {
                inp.module = v;
                true
            }
            None => false,
        },
        "b" => match positive_value(value) {
            Some(v) => {
                inp.face_width = Some(v);
                true
            }
            None => false,
        },
        "material" => match text_value(value).and_then(gear_material) {
            Some((key, _, sigma_a)) => {
                inp.material = key.to_string();
                inp.gear_sigma_a = sigma_a;
                true
            }
            None => false,
        },
        "sigmaA" => match positive_value(value) {
            Some(v) => {
                inp.gear_sigma_a = v;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// V-belt: `section`, `D1`, `D2`, `N1`, `C` (center distance) and `L` (belt length).
fn apply_vbelt_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "section" => match text_value(value).and_then(vbelt_section) {
            Some(sec) => {
                inp.section = sec.key.to_string();
                true
            }
            None => false,
        },
        "D1" => match positive_value(value) {
            Some(v) => {
                inp.d1 = v;
                true
            }
            None => false,
        },
        "D2" => match positive_value(value) {
            Some(v) => {
                inp.d2 = v;
                true
            }
            None => false,
        },
        "N1" => match positive_value(value) {
            Some(v) => {
                inp.speed1 = v;
                true
            }
            None => false,
        },
        "C" => match positive_value(value) {
            Some(v) => {
                inp.center = Some(v);
                true
            }
            None => false,
        },
        "L" => match positive_value(value) {
            Some(v) => {
                inp.center = None;
                inp.belt_length = Some(v);
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Spring: `material` (a torsion spring also takes its E), `E`, `d`, `D` and `Na`.
fn apply_spring_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "material" => match text_value(value).and_then(crate::cmd::spring::Material::from_key) {
            Some(m) => {
                inp.spring_material = m.key().to_string();
                if inp.spring_kind == SpringKind::Torsion {
                    inp.spring_e = Some(spring_torsion_e_gpa(m));
                }
                true
            }
            None => false,
        },
        "E" => match positive_value(value) {
            Some(v) => {
                inp.spring_e = Some(v);
                true
            }
            None => false,
        },
        "d" => match positive_value(value) {
            Some(v) => {
                inp.spring_d = v;
                true
            }
            None => false,
        },
        "D" => match positive_value(value) {
            Some(v) => {
                inp.spring_d_mean = v;
                true
            }
            None => false,
        },
        "Na" => match positive_value(value) {
            Some(v) => {
                inp.spring_na = v;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Duct: `D`, `W`, `H`, `vTarget`, `Q`, `T`, `L`, `zeta`, `epsilon`, `dust`, `material` (roughness), `shape`, `flowMode`.
fn apply_duct_change(inp: &mut CalcInput, key: &str, value: &Value) -> bool {
    match key {
        "D" => match positive_value(value) {
            Some(v) => {
                inp.duct_d = v;
                true
            }
            None => false,
        },
        "W" => match positive_value(value) {
            Some(v) => {
                inp.duct_w = v;
                true
            }
            None => false,
        },
        "H" => match positive_value(value) {
            Some(v) => {
                inp.duct_h = v;
                true
            }
            None => false,
        },
        "vTarget" => match positive_value(value) {
            Some(v) => {
                inp.duct_v_target = v;
                true
            }
            None => false,
        },
        "Q" => match positive_value(value) {
            Some(v) => {
                inp.duct_q = v;
                true
            }
            None => false,
        },
        "L" => match positive_value(value) {
            Some(v) => {
                inp.duct_length_m = v;
                true
            }
            None => false,
        },
        "zeta" => match value.as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
            Some(v) => {
                inp.duct_zeta = v;
                true
            }
            None => false,
        },
        "epsilon" => match value.as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
            Some(v) => {
                inp.duct_epsilon_mm = v;
                true
            }
            None => false,
        },
        "T" => match value.as_f64().filter(|v| v.is_finite()) {
            Some(v) => {
                inp.duct_temp_c = v;
                true
            }
            None => false,
        },
        "shape" => match text_value(value) {
            Some(v) => match DuctShape::from_key(v) {
                Some(s) => {
                    inp.duct_shape = s;
                    true
                }
                None => false,
            },
            None => false,
        },
        "flowMode" => match text_value(value) {
            Some(v) => match DuctFlowMode::from_key(v) {
                Some(m) => {
                    inp.duct_flow_mode = m;
                    true
                }
                None => false,
            },
            None => false,
        },
        "dust" | "dustClass" => match text_value(value).and_then(duct_dust_class) {
            Some(d) => {
                inp.duct_dust = d.key.to_string();
                true
            }
            None => false,
        },
        "material" | "roughness" => match text_value(value).and_then(duct_roughness) {
            Some(r) => {
                inp.duct_epsilon_mm = r.eps_mm;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Recompute `inp` with `changes` applied. The recommendation is kept only when the recomputed
/// verdict is really `Verdict::Ok`, and `detail` describes the passing numbers.
fn verified(inp: &CalcInput, title: String, changes: &[(&str, Value)], detail: fn(&CalcResult) -> String) -> Option<CalcRecommendation> {
    let mut candidate = inp.clone();
    for (key, value) in changes {
        if !apply_change(&mut candidate, key, value) {
            return None;
        }
    }
    if candidate == *inp {
        return None;
    }
    let result = compute_calc(&candidate).ok()?;
    if result.verdict != Verdict::Ok {
        return None;
    }
    let detail = detail(&result);
    Some(CalcRecommendation {
        title,
        changes: changes.iter().map(|(key, value)| ((*key).to_string(), value.clone())).collect(),
        detail,
        result: Some(result),
    })
}

/// Recommend up to two verified fixes when the active tab of `inp` comes out `NG`.
///
/// Only changes whose recomputed result is `Verdict::Ok` are returned; an `OK` or `주의(Warn)`
/// result returns an empty list.
pub fn recommend_calc(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let Ok(result) = compute_calc(inp) else { return Vec::new() };
    if result.verdict != Verdict::Ng {
        return Vec::new();
    }
    let mut out = match inp.tab {
        CalcTab::Bolt => recommend_bolt(inp),
        CalcTab::Shaft => recommend_shaft(inp),
        CalcTab::Key => recommend_key(inp),
        CalcTab::Bearing => recommend_bearing(inp),
        CalcTab::Gear => recommend_gear(inp),
        CalcTab::Vbelt => recommend_vbelt(inp),
        CalcTab::Spring => recommend_spring(inp),
        CalcTab::Duct => recommend_duct(inp),
    };
    out.truncate(2);
    out
}

/// Convenience: parse `kscalc` JSON params and recommend fixes for an NG result.
pub fn recommend_calc_json(p: &Value) -> Result<Vec<CalcRecommendation>, String> {
    Ok(recommend_calc(&parse_calc_params(p)?))
}

/// `M12` style call size from a user size (`12` → `M12`).
fn bolt_call_size(size: &str) -> String {
    let t = size.trim().to_ascii_uppercase();
    if t.starts_with('M') { t } else { format!("M{t}") }
}

/// Property classes offered as upgrades from `current`, weakest first (`4.8 → 8.8 → 10.9 → 12.9`;
/// stainless `A2-70 → A4-80`, then high-strength `10.9`, `12.9`).
fn bolt_ladder(current: &str) -> Vec<&'static str> {
    let t = grade_token(current);
    if t == grade_token("A2-70") {
        return vec!["A2-70", "A4-80", "10.9", "12.9"];
    }
    if t == grade_token("A4-80") {
        return vec!["A4-80", "10.9", "12.9"];
    }
    const CARBON: [&str; 4] = ["4.8", "8.8", "10.9", "12.9"];
    CARBON.iter().position(|g| grade_token(g) == t).map_or_else(Vec::new, |i| CARBON[i..].to_vec())
}

fn bolt_detail(r: &CalcResult) -> String {
    let n = value_of(r, "safetyFactor").unwrap_or(f64::NAN);
    let ratio = value_of(r, "yieldRatio").unwrap_or(f64::NAN);
    format!("안전율 n = {} (1.2 이상이면 OK) · 체결력이 항복하중의 {}% (75% 이하면 좋음)", num(n, 2), num(ratio * 100.0, 0))
}

fn recommend_bolt(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let size = bolt_call_size(&inp.size);
    let ladder = bolt_ladder(&inp.grade);
    // A) keep the call size and raise the property class to the lowest class that passes.
    for grade in ladder.iter().skip(1) {
        if let Some(rec) = verified(inp, format!("{size} 유지 · 강도등급 {grade}로 올리기"), &[("grade", json!(grade))], bolt_detail) {
            out.push(rec);
            break;
        }
    }
    // B) raise the call size; at each size take the lowest class at or above the current one.
    let sizes = bolt_sizes();
    let Some(pos) = sizes.iter().position(|s| s.eq_ignore_ascii_case(&size)) else { return out };
    'sizes: for next in sizes.iter().skip(pos + 1) {
        for grade in &ladder {
            let changes = [("size", json!(next)), ("grade", json!(grade))];
            let title = if ladder.first() == Some(grade) {
                format!("호칭 {next}로 올리기")
            } else {
                format!("호칭 {next} · 등급 {grade}로 올리기")
            };
            if let Some(rec) = verified(inp, title, &changes, bolt_detail) {
                out.push(rec);
                break 'sizes;
            }
        }
    }
    out
}

fn shaft_detail(r: &CalcResult) -> String {
    let tau = value_of(r, "tauActualMPa").unwrap_or(f64::NAN);
    let n = value_of(r, "safetyFactor").unwrap_or(f64::NAN);
    let tau_a = value_of(r, "tauAllowMPa").unwrap_or(f64::NAN);
    format!("비틀림 응력 τ = {} MPa ≤ 허용 τa = {} MPa · 안전율 n = {} (1.2 이상이면 OK)", num(tau, 1), num(tau_a, 1), num(n, 2))
}

fn recommend_shaft(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let Some(d) = inp.diameter.filter(|d| d.is_finite() && *d > 0.0) else { return Vec::new() };
    let mut out = Vec::new();
    // A) a stronger shaft steel at the same diameter.
    if let Some(tau_now) = inp.tau_a.or_else(|| shaft_material(&inp.material).map(|m| m.tau_a)) {
        let mut mats: Vec<&ShaftMaterial> = SHAFT_MATERIALS.iter().filter(|m| m.tau_a > tau_now + 1e-9).collect();
        mats.sort_by(|a, b| a.tau_a.total_cmp(&b.tau_a));
        for m in mats {
            // The UI sends τa explicitly, so the recommendation carries the new material's τa too.
            let changes = [("material", json!(m.key)), ("tauA", json!(m.tau_a))];
            if let Some(rec) = verified(inp, format!("재질 {}로 바꾸기", m.label), &changes, shaft_detail) {
                out.push(rec);
                break;
            }
        }
    }
    // B) a thicker shaft in the same steel: the smallest whole millimetre that passes.
    let start = d.floor() as i64 + 1;
    let end = ((d * 4.0).ceil() as i64).clamp(start, 5000);
    for di in start..=end {
        if let Some(rec) = verified(inp, format!("축 지름 d = {di} mm로 올리기"), &[("d", json!(di as f64))], shaft_detail) {
            out.push(rec);
            break;
        }
    }
    out
}

fn key_detail(r: &CalcResult) -> String {
    let ns = value_of(r, "safetyShear").unwrap_or(f64::NAN);
    let nb = value_of(r, "safetyBearing").unwrap_or(f64::NAN);
    let lmin = value_of(r, "lMinMm").unwrap_or(f64::NAN);
    format!("전단 안전율 {} · 지압 안전율 {} (둘 다 1.2 이상이면 OK) · 필요 최소 길이 L_min = {} mm", num(ns, 2), num(nb, 2), num(lmin, 1))
}

fn recommend_key(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let Ok(row) = find_key_row(inp) else { return out };
    let l_now = match inp.key_length {
        Some(l) if l > 0.0 => l,
        _ => default_key_length(row),
    };
    // A) a longer standard key inside the recommended length range.
    for l in KEY_LENGTHS {
        if l > l_now + 1e-9
            && l >= row.l_min - 1e-9
            && l <= row.l_max + 1e-9
            && let Some(rec) = verified(inp, format!("키 길이 L = {} mm로 늘리기", num(l, 0)), &[("L", json!(l))], key_detail)
        {
            out.push(rec);
            break;
        }
    }
    // B) a stronger key steel (both allowables at least the current ones).
    if out.len() < 2 {
        let mut mats: Vec<&KeyMaterial> = KEY_MATERIALS
            .iter()
            .filter(|m| {
                m.tau_a >= inp.key_tau_a - 1e-9
                    && m.sigma_a >= inp.key_sigma_a - 1e-9
                    && (m.tau_a > inp.key_tau_a + 1e-9 || m.sigma_a > inp.key_sigma_a + 1e-9)
            })
            .collect();
        mats.sort_by(|a, b| a.tau_a.total_cmp(&b.tau_a).then(a.sigma_a.total_cmp(&b.sigma_a)));
        for m in mats {
            let changes = [("tauA", json!(m.tau_a)), ("sigmaA", json!(m.sigma_a))];
            if let Some(rec) = verified(inp, format!("키 재질 {}로 바꾸기", m.label), &changes, key_detail) {
                out.push(rec);
                break;
            }
        }
    }
    if out.is_empty() {
        // No standard length or listed steel passes: point at the next shaft / key section instead.
        out.push(CalcRecommendation {
            title: "축 지름을 키워 더 큰 키 규격으로 바꾸기".to_string(),
            changes: Vec::new(),
            detail: format!(
                "지금 {}×{} 키로 표준 길이 {}~{} mm와 목록 재질 안에서는 기준을 넘습니다 — 축 지름 d를 키우면 더 큰 키 단면(b×h)을 쓸 수 있습니다",
                row.b,
                row.h,
                num(row.l_min, 0),
                num(row.l_max, 0)
            ),
            result: None,
        });
    }
    out
}

fn bearing_detail(r: &CalcResult) -> String {
    let l10h = value_of(r, "L10h").unwrap_or(f64::NAN);
    let ratio = value_of(r, "lifeRatio").unwrap_or(f64::NAN);
    let c = value_of(r, "C").unwrap_or(f64::NAN);
    format!("수명 L10h = {} h · 목표의 {}배 (목표 이상이면 OK) · 정격하중 C = {} kN", num(l10h, 0), num(ratio, 2), num(c, 2))
}

fn recommend_bearing(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let Ok(base) = compute_calc(inp) else { return out };
    let c_now = value_of(&base, "C").unwrap_or(f64::NAN);
    // The smallest catalog rating C above the one in use; a bigger C gives a longer L10h.
    let mut rows: Vec<&BearingRating> = bearing_ratings().iter().filter(|r| r.c > c_now + 1e-9).collect();
    rows.sort_by(|a, b| a.c.total_cmp(&b.c).then_with(|| a.size.cmp(&b.size)));
    for r in rows {
        let changes = [("bearing", json!(r.size)), ("C", json!(r.c)), ("C0", json!(r.c0))];
        let title = format!("베어링 {}로 올리기 (C {} → {} kN)", r.size, num(c_now, 2), num(r.c, 2));
        if let Some(rec) = verified(inp, title, &changes, bearing_detail) {
            out.push(rec);
            break;
        }
    }
    out
}

fn gear_detail(r: &CalcResult) -> String {
    let sigma = value_of(r, "bendingMPa").unwrap_or(f64::NAN);
    let allow = value_of(r, "allowBendingMPa").unwrap_or(f64::NAN);
    let n = value_of(r, "safetyFactor").unwrap_or(f64::NAN);
    format!("굽힘응력 σ = {} MPa ≤ 허용 σa = {} MPa · 안전율 n = {} (1.2 이상이면 OK)", num(sigma, 1), num(allow, 0), num(n, 2))
}

fn recommend_gear(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let Ok(base) = compute_calc(inp) else { return out };
    // A) a wider face at the same module and steel: the smallest half-millimetre that passes.
    if let Some(b) = inp.face_width.filter(|b| b.is_finite() && *b > 0.0)
        && let (Some(sigma), Some(allow)) = (value_of(&base, "bendingMPa"), value_of(&base, "allowBendingMPa"))
        && sigma.is_finite()
        && allow > 0.0
    {
        // σ ∝ 1/b, and OK needs n = σa/σ ≥ 1.2.
        let need = b * sigma * 1.2 / allow;
        let mut b_try = ((need * 2.0).ceil() / 2.0).max((b * 2.0).ceil() / 2.0 + 0.5);
        for _ in 0..400 {
            if let Some(rec) = verified(inp, format!("치폭 b = {} mm로 넓히기", num(b_try, 1)), &[("b", json!(b_try))], gear_detail) {
                out.push(rec);
                break;
            }
            b_try += 0.5;
        }
    }
    // B) a stronger gear steel at the same dimensions.
    if out.len() < 2 {
        let mut mats: Vec<(&str, &str, f64)> = GEAR_MATERIALS.iter().copied().filter(|(_, _, sa)| *sa > inp.gear_sigma_a + 1e-9).collect();
        mats.sort_by(|a, b| a.2.total_cmp(&b.2));
        for (key, label, sigma_a) in mats {
            // The UI sends σa explicitly, so the recommendation carries the new material's σa too.
            let changes = [("material", json!(key)), ("sigmaA", json!(sigma_a))];
            if let Some(rec) = verified(inp, format!("재질 {}로 바꾸기", label), &changes, gear_detail) {
                out.push(rec);
                break;
            }
        }
    }
    // C) the next standard module from the KS B ISO 54 series.
    if out.len() < 2 {
        for m in GEAR_MODULES {
            if m > inp.module + 1e-9
                && let Some(rec) = verified(inp, format!("모듈 m = {}로 올리기", num(m, 2)), &[("m", json!(m))], gear_detail)
            {
                out.push(rec);
                break;
            }
        }
    }
    out
}

fn vbelt_detail(r: &CalcResult) -> String {
    let th = value_of(r, "thetaMinDeg").unwrap_or(f64::NAN);
    let v = value_of(r, "beltSpeed").unwrap_or(f64::NAN);
    format!("작은 풀리 감기각 {}° (120° 이상이면 OK) · 벨트 속도 {} m/s (25 m/s 이하면 OK)", num(th, 1), num(v, 2))
}

fn recommend_vbelt(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let Ok(base) = compute_calc(inp) else { return out };
    // A) pull the pulleys farther apart: a larger center distance C, or a longer belt L.
    // Wrap ≥ 120° needs C ≥ |D2 − D1|, so start the search there.
    if let Some(c0) = inp.center.filter(|c| c.is_finite() && *c > 0.0) {
        let wrap_need = (inp.d2 - inp.d1).abs();
        let mut c = (((c0 / 5.0).ceil() * 5.0) + 5.0).max((wrap_need / 5.0).ceil() * 5.0);
        for _ in 0..60 {
            if let Some(rec) = verified(inp, format!("축간 거리 C = {} mm로 늘리기", num(c, 0)), &[("C", json!(c))], vbelt_detail) {
                out.push(rec);
                break;
            }
            c += 5.0;
        }
    } else if let Some(l0) = inp.belt_length.filter(|l| l.is_finite() && *l > 0.0) {
        let half_arc = PI * (inp.d1 + inp.d2) / 2.0;
        let wrap_need = half_arc + 2.25 * (inp.d2 - inp.d1).abs();
        let mut l = (((l0 / 10.0).ceil() * 10.0) + 10.0).max((wrap_need / 10.0).ceil() * 10.0);
        for _ in 0..60 {
            if let Some(rec) = verified(inp, format!("벨트 길이 L = {} mm로 늘리기", num(l, 0)), &[("L", json!(l))], vbelt_detail) {
                out.push(rec);
                break;
            }
            l += 10.0;
        }
    }
    // B) a smaller driving pulley D1: the belt speed falls in step with D1.
    if let Some(sec) = vbelt_section(&inp.section) {
        let mut d1 = (inp.d1 / 5.0).ceil() * 5.0 - 5.0;
        while d1 + 1e-9 >= sec.min_pitch_dia && d1 > 0.0 {
            if let Some(rec) = verified(inp, format!("풀리 1 지름 D1 = {} mm로 줄이기", num(d1, 0)), &[("D1", json!(d1))], vbelt_detail) {
                out.push(rec);
                break;
            }
            d1 -= 5.0;
        }
    }
    // C) a slower driving pulley N1, when the belt speed is over the 25 m/s limit.
    let speed = value_of(&base, "beltSpeed").unwrap_or(f64::NAN);
    if out.len() < 2 && speed.is_finite() && speed > 25.0 && inp.d1 > 0.0 {
        let cap = 25.0 * 60000.0 / (PI * inp.d1);
        let mut n1 = (cap / 10.0).floor() * 10.0;
        let mut steps = 0;
        while n1 > 0.0 && steps < 200 {
            if let Some(rec) = verified(inp, format!("풀리 1 회전수 N1 = {} rpm으로 낮추기", num(n1, 0)), &[("N1", json!(n1))], vbelt_detail)
            {
                out.push(rec);
                break;
            }
            n1 -= 10.0;
            steps += 1;
        }
    }
    // D) another belt section (a smaller section accepts smaller pulleys).
    if out.len() < 2 {
        for sec in &VBELT_SECTIONS {
            if sec.key.eq_ignore_ascii_case(&inp.section) {
                continue;
            }
            if let Some(rec) = verified(inp, format!("벨트 형 {}형으로 바꾸기", sec.key), &[("section", json!(sec.key))], vbelt_detail) {
                out.push(rec);
                break;
            }
        }
    }
    // E) together — farther apart and a smaller D1 — when neither change alone is enough.
    if out.is_empty()
        && inp.speed1 > 0.0
        && let (Some(c0), Some(sec)) = (inp.center, vbelt_section(&inp.section))
    {
        let d1_cap = (25.0 * 60000.0 / (PI * inp.speed1) / 5.0).floor() * 5.0;
        let mut d1 = inp.d1.min(d1_cap);
        if (d1 - inp.d1).abs() < 1e-9 {
            d1 -= 5.0;
        }
        while d1 + 1e-9 >= sec.min_pitch_dia && d1 > 0.0 {
            let wrap_need = (inp.d2 - d1).abs();
            let mut c = (((c0 / 5.0).ceil() * 5.0) + 5.0).max((wrap_need / 5.0).ceil() * 5.0);
            for _ in 0..20 {
                let changes = [("C", json!(c)), ("D1", json!(d1))];
                let title = format!("축간 거리 C = {} mm · 풀리 D1 = {} mm로 바꾸기", num(c, 0), num(d1, 0));
                if let Some(rec) = verified(inp, title, &changes, vbelt_detail) {
                    out.push(rec);
                    break;
                }
                c += 5.0;
            }
            if !out.is_empty() {
                break;
            }
            d1 -= 5.0;
        }
    }
    out
}

fn spring_detail(r: &CalcResult) -> String {
    let n = value_of(r, "safety").unwrap_or(f64::NAN);
    if let Some(tau) = value_of(r, "tauMPa") {
        let allow = value_of(r, "tauAllowMPa").unwrap_or(f64::NAN);
        return format!("전단응력 τ = {} MPa ≤ 허용 {} MPa · 안전율 n = {} (1.2 이상이면 OK)", num(tau, 1), num(allow, 1), num(n, 2));
    }
    let sigma = value_of(r, "sigmaMPa").unwrap_or(f64::NAN);
    let allow = value_of(r, "sigmaAllowMPa").unwrap_or(f64::NAN);
    format!("굽힘응력 σ = {} MPa ≤ 허용 {} MPa · 안전율 n = {} (1.2 이상이면 OK)", num(sigma, 1), num(allow, 1), num(n, 2))
}

/// Next wire diameter step above `d` (0.05 / 0.1 / 0.2 / 0.5 mm by size).
fn next_wire(d: f64) -> f64 {
    let step = if d < 1.0 {
        0.05
    } else if d < 3.0 {
        0.1
    } else if d < 6.0 {
        0.2
    } else {
        0.5
    };
    let n = (d / step).round();
    let up = n * step;
    let value = if up > d + 1e-9 { up } else { (n + 1.0) * step };
    (value * 100.0).round() / 100.0
}

fn recommend_spring(inp: &CalcInput) -> Vec<CalcRecommendation> {
    use crate::cmd::spring::{MATERIALS as WIRE_MATERIALS, Material as Wire};
    let mut out: Vec<CalcRecommendation> = Vec::new();
    let Ok(base) = compute_calc(inp) else { return out };
    let kind = inp.spring_kind;
    // A) a stronger wire steel (higher σb at this wire diameter) — the coil geometry stays.
    if let Some(cur) = Wire::from_key(&inp.spring_material)
        && cur != Wire::Custom
        && inp.spring_sigma_b.is_none()
        && inp.spring_tau_a.is_none()
        && inp.spring_sigma_a.is_none()
    {
        let cur_sb = cur.sigma_b_mpa(inp.spring_d).unwrap_or(f64::NAN);
        let mut cands: Vec<(f64, Wire)> = WIRE_MATERIALS
            .iter()
            .copied()
            .filter(|m| *m != Wire::Custom && *m != cur)
            .filter_map(|m| m.sigma_b_mpa(inp.spring_d).filter(|sb| *sb > cur_sb + 1e-6).map(|sb| (sb, m)))
            .collect();
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, m) in cands {
            let mut changes: Vec<(&str, Value)> = vec![("material", json!(m.key()))];
            if kind == SpringKind::Torsion {
                changes.push(("E", json!(spring_torsion_e_gpa(m))));
            }
            if let Some(rec) = verified(inp, format!("재질 {}로 바꾸기", m.label()), &changes, spring_detail) {
                out.push(rec);
                break;
            }
        }
    }
    // B) more active turns — softer, so the same deflection makes less force.
    if out.len() < 2 {
        let mut na_max = 500.0;
        if kind == SpringKind::Compression
            && let (Some(usable), Some(delta), Some(d)) = (value_of(&base, "usableDeflection"), value_of(&base, "delta"), value_of(&base, "d"))
        {
            // Each extra turn raises the solid height by d: only turns that still clear δ fit.
            na_max =
                if d > 0.0 && usable >= delta { (inp.spring_na + ((usable - delta) / d / 0.5).floor() * 0.5).min(na_max) } else { inp.spring_na };
        }
        let mut na = (inp.spring_na * 2.0).ceil() / 2.0 + 0.5;
        while na <= na_max + 1e-9 {
            if let Some(rec) = verified(inp, format!("유효권수 Na = {}로 늘리기", num(na, 2)), &[("Na", json!(na))], spring_detail) {
                out.push(rec);
                break;
            }
            na += 0.5;
        }
    }
    // C) a larger mean coil diameter — the stress falls roughly with D² (compression / tension).
    if out.len() < 2 {
        let mut dm = (inp.spring_d_mean * 2.0).ceil() / 2.0 + 0.5;
        let d_max = (22.0 * inp.spring_d).min(1000.0); // spring index C ≤ 22 stays inside the recommended range
        let mut steps = 0;
        while dm <= d_max + 1e-9 && steps < 800 {
            if let Some(rec) = verified(inp, format!("평균코일지름 D = {} mm로 키우기", num(dm, 2)), &[("D", json!(dm))], spring_detail) {
                out.push(rec);
                break;
            }
            dm += 0.5;
            steps += 1;
        }
    }
    // D) a thicker wire: with a fixed working load P the stress falls as 1/d³. With a fixed
    // deflection, however, a thicker wire makes a much stronger spring and raises the stress.
    if out.len() < 2 && inp.spring_load.is_some() {
        let mut d_next = next_wire(inp.spring_d);
        for _ in 0..60 {
            if d_next > 60.0 {
                break;
            }
            if let Some(rec) = verified(inp, format!("선경 d = {} mm로 굵게", num(d_next, 2)), &[("d", json!(d_next))], spring_detail) {
                out.push(rec);
                break;
            }
            d_next = next_wire(d_next);
        }
    }
    // E) wire and coil scaled together (the same spring index C): the stress falls as 1/d.
    if out.len() < 2 {
        let index = inp.spring_d_mean / inp.spring_d;
        let mut d_next = next_wire(inp.spring_d);
        for _ in 0..60 {
            if d_next > 60.0 {
                break;
            }
            let dm = (d_next * index * 100.0).round() / 100.0;
            let changes = [("d", json!(d_next)), ("D", json!(dm))];
            let title = format!("선경 d {} mm · 코일 지름 D {} mm로 같이 올리기 (스프링 지수 유지)", num(d_next, 2), num(dm, 2));
            if let Some(rec) = verified(inp, title, &changes, spring_detail) {
                out.push(rec);
                break;
            }
            d_next = next_wire(d_next);
        }
    }
    out
}

fn duct_detail(r: &CalcResult) -> String {
    let v = value_of(r, "velocity").unwrap_or(f64::NAN);
    let vmin = value_of(r, "vMin").unwrap_or(f64::NAN);
    let vmax = value_of(r, "vMax").unwrap_or(f64::NAN);
    let dp = value_of(r, "totalLossMmAq").unwrap_or(f64::NAN);
    format!("유속 {} m/s (적정 {}~{} m/s) · 전체 압력손실 {} mmAq", num(v, 2), num(vmin, 1), num(vmax, 1), num(dp, 2))
}

/// Duct: when the velocity is below the dust class minimum (NG) recommend the nearest standard
/// diameter (or 10 mm-step height, W kept) whose recomputed result is really OK.
fn recommend_duct(inp: &CalcInput) -> Vec<CalcRecommendation> {
    let mut out = Vec::new();
    let Some(dust) = duct_dust_class(&inp.duct_dust) else { return out };
    let Ok(res) = compute_duct(inp) else { return out };
    let q_a_m3s = value_of(&res, "qAM3s").unwrap_or(0.0);
    let v_now = value_of(&res, "velocity").unwrap_or(0.0);
    if !(q_a_m3s > 0.0) {
        return out;
    }
    match inp.duct_shape {
        DuctShape::Circle => {
            let Some(d) = best_nominal_diameter(q_a_m3s, dust.v_min, dust.v_max) else { return out };
            if (d - inp.duct_d).abs() < 1e-6 {
                return out;
            }
            let title = if v_now < dust.v_min {
                format!("내경 Ø{} mm로 줄이기", num(d, 0))
            } else {
                format!("내경 Ø{} mm로 키우기", num(d, 0))
            };
            if let Some(rec) = verified(inp, title, &[("D", json!(d))], duct_detail) {
                out.push(rec);
            }
        }
        DuctShape::Rect => {
            let Some(h) = best_rect_height(inp.duct_w, q_a_m3s, dust.v_min, dust.v_max) else { return out };
            if (h - inp.duct_h).abs() < 1e-6 {
                return out;
            }
            let title = if v_now < dust.v_min {
                format!("세로 H = {} mm로 줄이기 (가로 W {} mm 유지)", num(h, 0), num(inp.duct_w, 0))
            } else {
                format!("세로 H = {} mm로 키우기 (가로 W {} mm 유지)", num(h, 0), num(inp.duct_w, 0))
            };
            if let Some(rec) = verified(inp, title, &[("H", json!(h))], duct_detail) {
                out.push(rec);
            }
        }
    }
    out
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
    fn spring_compression_hand_calculation_reuses_ks_b_2402() {
        // SWP-B d=2, D=20, Na=10, L0=80, closed & ground -> Nt=12, Hs=(12+1)·2=26, k=1.9625 N/mm.
        // δ=15 -> P=29.4375 N; C=10, K=1.144833; τ=K·8·P·D/(π·d³)=214.6 MPa; τa=0.45·2010=904.5; n=4.21.
        let inp = parse_calc_params(
            &json!({ "tab": "spring", "kind": "compression", "material": "swp_b", "d": 2, "D": 20, "Na": 10, "L0": 80, "delta": 15 }),
        )
        .unwrap();
        assert_eq!(inp.tab, CalcTab::Spring);
        assert_eq!(inp.spring_kind, SpringKind::Compression);
        let r = compute_calc(&inp).unwrap();
        assert_eq!(r.tab, CalcTab::Spring);
        close(r.values["Nt"].as_f64().unwrap(), 12.0, 1e-12);
        close(r.values["k"].as_f64().unwrap(), 1.9625, 1e-9);
        close(r.values["Hs"].as_f64().unwrap(), 26.0, 1e-9);
        close(r.values["HsGround"].as_f64().unwrap(), 24.0, 1e-9);
        close(r.values["C"].as_f64().unwrap(), 10.0, 1e-12);
        let kw = (4.0 * 10.0 - 1.0) / (4.0 * 10.0 - 4.0) + 0.615 / 10.0;
        close(r.values["K"].as_f64().unwrap(), kw, 1e-9);
        let p = 1.9625 * 15.0;
        close(r.values["P"].as_f64().unwrap(), p, 1e-9);
        let tau = kw * 8.0 * p * 20.0 / (PI * 8.0);
        close(r.values["tauMPa"].as_f64().unwrap(), tau, 1e-9);
        close(r.values["tauAllowMPa"].as_f64().unwrap(), 0.45 * 2010.0, 1e-9);
        close(r.values["safety"].as_f64().unwrap(), 0.45 * 2010.0 / tau, 1e-9);
        close(r.values["slenderness"].as_f64().unwrap(), 4.0, 1e-12);
        assert_eq!(r.verdict, Verdict::Ok);
        assert!(r.checks.iter().any(|c| c.id == "spring_index" && c.verdict == Verdict::Ok));
        assert!(r.checks.iter().any(|c| c.id == "spring_buckling" && c.verdict == Verdict::Ok));
        assert!(r.checks.iter().any(|c| c.id == "spring_stress" && c.verdict == Verdict::Ok));
        assert!(r.checks.iter().any(|c| c.id == "spring_solid" && c.verdict == Verdict::Ok));
        assert!(r.results.iter().any(|c| c.label == "스프링 상수 k" && c.text() == "1.9625 N/mm"), "{:?}", r.results);
        // Working load input is converted to the same deflection.
        let by_load = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 80, "P": p })).unwrap()).unwrap();
        close(by_load.values["delta"].as_f64().unwrap(), 15.0, 1e-9);
        close(by_load.values["P"].as_f64().unwrap(), p, 1e-9);
        // Open ends: Nt = Na + 1, Hs = 24 mm; ground ends flag off.
        let open =
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 80, "end": "open", "delta": 15 })).unwrap())
                .unwrap();
        close(open.values["Nt"].as_f64().unwrap(), 11.0, 1e-12);
        close(open.values["Hs"].as_f64().unwrap(), 24.0, 1e-9);
        // Nt can be given exactly as in the SPRING command.
        let nt = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "Nt": 14, "L0": 80, "delta": 15 })).unwrap())
            .unwrap();
        close(nt.values["Nt"].as_f64().unwrap(), 14.0, 1e-12);
        close(nt.values["Hs"].as_f64().unwrap(), 30.0, 1e-9);
        // Buckling warn: L0/D > 4.
        let long = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 100, "delta": 15 })).unwrap()).unwrap();
        assert_eq!(long.verdict, Verdict::Warn);
        assert!(long.checks.iter().any(|c| c.id == "spring_buckling" && c.verdict == Verdict::Warn));
        // Solid interference: δ > L0 − Hs warns.
        let interference =
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 80, "delta": 60 })).unwrap()).unwrap();
        assert!(interference.checks.iter().any(|c| c.id == "spring_solid" && c.verdict == Verdict::Warn));
        // Overload: γ large enough that τ > τa -> NG.
        let overload =
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 80, "tauA": 100, "delta": 15 })).unwrap())
                .unwrap();
        assert_eq!(overload.verdict, Verdict::Ng);
        // Guards.
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 2, "Na": 10, "L0": 80 })).unwrap()).is_err());
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D": 20, "Na": 10, "L0": 20 })).unwrap()).is_err());
        assert!(
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "material": "unobtainium", "d": 2, "D": 20, "Na": 10, "L0": 80 })).unwrap())
                .is_err()
        );
        assert!(compute_calc(&parse_calc_params(&json!({ "tab": "spring", "end": "wavy", "d": 2, "D": 20, "Na": 10, "L0": 80 })).unwrap()).is_err());
        assert!(parse_calc_params(&json!({ "tab": "spring", "kind": "leaf" })).is_err());
        // D2 / D1 aliases like the SPRING command.
        let d2 = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D2": 22, "Na": 10, "L0": 80, "delta": 15 })).unwrap()).unwrap();
        close(d2.values["D"].as_f64().unwrap(), 20.0, 1e-9);
        let d1 = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "d": 2, "D1": 18, "Na": 10, "L0": 80, "delta": 15 })).unwrap()).unwrap();
        close(d1.values["D"].as_f64().unwrap(), 20.0, 1e-9);
    }

    #[test]
    fn spring_tension_and_torsion_hand_calculations() {
        // Tension: k=1.9625 N/mm, Fi=10 N, δ=15 -> P=39.4375 N, τ=K·8·P·D/(π·d³)=287.4 MPa, n=3.15.
        let t = compute_calc(
            &parse_calc_params(&json!({ "tab": "spring", "kind": "tension", "d": 2, "D": 20, "Na": 10, "Fi": 10, "delta": 15 })).unwrap(),
        )
        .unwrap();
        assert_eq!(t.values["kind"], json!("tension"));
        close(t.values["k"].as_f64().unwrap(), 1.9625, 1e-9);
        let p = 10.0 + 1.9625 * 15.0;
        close(t.values["P"].as_f64().unwrap(), p, 1e-9);
        let kw = (4.0 * 10.0 - 1.0) / (4.0 * 10.0 - 4.0) + 0.615 / 10.0;
        let tau = kw * 8.0 * p * 20.0 / (PI * 8.0);
        close(t.values["tauMPa"].as_f64().unwrap(), tau, 1e-9);
        close(t.values["safety"].as_f64().unwrap(), 0.45 * 2010.0 / tau, 1e-9);
        assert_eq!(t.verdict, Verdict::Ok);
        assert!(t.results.iter().any(|r| r.label == "후크부 응력" && r.value.contains("참고값")), "{:?}", t.results);
        assert!(t.subtitle.contains("후크부"), "{}", t.subtitle);
        // Working load input: δ = (P − Fi)/k.
        let by_p =
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "kind": "tension", "d": 2, "D": 20, "Na": 10, "Fi": 10, "P": p })).unwrap())
                .unwrap();
        close(by_p.values["delta"].as_f64().unwrap(), 15.0, 1e-9);
        assert!(
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "kind": "tension", "d": 2, "D": 20, "Na": 10, "Fi": 50, "P": 20 })).unwrap())
                .is_err()
        );

        // Torsion: E=206 GPa, kθ=E·d⁴/(64·D·Na)=257.5 N·mm/rad; θ=90° -> M=404.49 N·mm;
        // Ki=(4C²−C−1)/(4C(C−1))=1.080556; σ=Ki·32·M/(π·d³)=556.4 MPa; σa=0.50·2010=1005; n=1.81.
        let r = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "kind": "torsion", "d": 2, "D": 20, "Na": 10, "theta": 90 })).unwrap())
            .unwrap();
        assert_eq!(r.values["kind"], json!("torsion"));
        close(r.values["E_GPa"].as_f64().unwrap(), 206.0, 1e-12);
        let k_rad = 206_000.0 * 16.0 / (64.0 * 20.0 * 10.0);
        close(r.values["kRad"].as_f64().unwrap(), k_rad, 1e-9);
        close(k_rad, 257.5, 1e-9);
        close(r.values["kDeg"].as_f64().unwrap(), k_rad * PI / 180.0, 1e-9);
        let m = k_rad * 90.0_f64.to_radians();
        close(r.values["M"].as_f64().unwrap(), m, 1e-9);
        let ki = (4.0 * 100.0 - 10.0 - 1.0) / (4.0 * 10.0 * 9.0);
        close(r.values["Ki"].as_f64().unwrap(), ki, 1e-12);
        let sigma = ki * 32.0 * m / (PI * 8.0);
        close(r.values["sigmaMPa"].as_f64().unwrap(), sigma, 1e-9);
        close(r.values["sigmaAllowMPa"].as_f64().unwrap(), 0.50 * 2010.0, 1e-9);
        close(r.values["safety"].as_f64().unwrap(), 0.50 * 2010.0 / sigma, 1e-9);
        assert_eq!(r.verdict, Verdict::Ok);
        // Material E presets: SUS304-WPB 193 GPa, PBW 110 GPa.
        assert_eq!(spring_torsion_e_for_key("sus304_wpb"), Some(193.0));
        assert_eq!(spring_torsion_e_for_key("pbw"), Some(110.0));
        assert_eq!(spring_torsion_e_for_key("swp_b"), Some(206.0));
        assert_eq!(spring_torsion_e_for_key("nope"), None);
        let sus = compute_calc(
            &parse_calc_params(&json!({ "tab": "spring", "kind": "torsion", "material": "sus304_wpb", "d": 2, "D": 20, "Na": 10, "theta": 90 }))
                .unwrap(),
        )
        .unwrap();
        close(sus.values["kRad"].as_f64().unwrap(), 193_000.0 * 16.0 / (64.0 * 20.0 * 10.0), 1e-9);
        // E and sigmaA overrides, and overload -> NG.
        let over = compute_calc(
            &parse_calc_params(&json!({ "tab": "spring", "kind": "torsion", "d": 2, "D": 20, "Na": 10, "theta": 90, "sigmaA": 300 })).unwrap(),
        )
        .unwrap();
        assert_eq!(over.verdict, Verdict::Ng);
        let custom = compute_calc(
            &parse_calc_params(
                &json!({ "tab": "spring", "kind": "torsion", "material": "custom", "d": 2, "D": 20, "Na": 10, "theta": 90, "E": 200, "sigmaA": 800 }),
            )
            .unwrap(),
        )
        .unwrap();
        close(custom.values["E_GPa"].as_f64().unwrap(), 200.0, 1e-12);
        assert_eq!(custom.verdict, Verdict::Ok);
        assert!(
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "kind": "torsion", "d": 2, "D": 20, "Na": 10, "theta": 0 })).unwrap()).is_err()
        );
        // Compression/tension custom material needs G and sigmaB; overrides work.
        assert!(
            compute_calc(&parse_calc_params(&json!({ "tab": "spring", "material": "custom", "d": 2, "D": 20, "Na": 10, "L0": 80 })).unwrap())
                .is_err()
        );
        let cust = compute_calc(
            &parse_calc_params(
                &json!({ "tab": "spring", "material": "custom", "d": 2, "D": 20, "Na": 10, "L0": 80, "delta": 15, "G": 80, "sigmaB": 1800 }),
            )
            .unwrap(),
        )
        .unwrap();
        close(cust.values["k"].as_f64().unwrap(), 80_000.0 * 16.0 / (8.0 * 10.0 * 8000.0), 1e-9);
        assert_eq!(cust.verdict, Verdict::Ok);
    }

    #[test]
    fn spring_tab_is_in_the_calculator_and_builds_a_summary_table() {
        assert_eq!(CalcTab::ALL.len(), 8);
        assert_eq!(CalcTab::ALL[6], CalcTab::Spring);
        assert_eq!(CalcTab::ALL[7], CalcTab::Duct);
        assert_eq!(CalcTab::from_key("spring"), Some(CalcTab::Spring));
        assert_eq!(CalcTab::from_key("스프링"), Some(CalcTab::Spring));
        for kind in SpringKind::ALL {
            assert_eq!(SpringKind::from_key(kind.key()), Some(kind));
            let r = compute_calc(&parse_calc_params(&json!({ "tab": "spring", "kind": kind.key() })).unwrap()).unwrap();
            assert_eq!(r.tab, CalcTab::Spring);
            assert!(!r.results.is_empty() && r.checks.len() >= 2);
            let d = calc_table_drawing(&r, 3.0).unwrap();
            assert!(d.check_finite().is_ok(), "{kind:?} table finite");
            assert!(d.labels.iter().any(|t| t.text.contains(r.verdict.label())), "{kind:?} verdict row");
        }
        for e in SpringEnd::ALL {
            assert_eq!(SpringEnd::from_key(e.key()), Some(e));
        }
        assert_eq!(SpringEnd::ClosedGround.total_turns(10.0), 12.0);
        assert_eq!(SpringEnd::Closed.total_turns(10.0), 12.0);
        assert_eq!(SpringEnd::Open.total_turns(10.0), 11.0);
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

    /// One NG example for every tab (spring: all three kinds).
    fn ng_examples() -> Vec<(&'static str, Value)> {
        vec![
            ("bolt", json!({ "tab": "bolt", "size": "M12", "grade": "4.8", "K": 0.2, "T": 150 })),
            ("shaft", json!({ "tab": "shaft", "P": 15, "N": 1200, "M": 300, "tauA": 44, "d": 30 })),
            ("key", json!({ "tab": "key", "T": 600, "d": 40, "L": 25 })),
            ("bearing", json!({ "tab": "bearing", "bearing": "6204", "Fr": 2.0, "fd": 1.2, "N": 1450, "targetHours": 20000 })),
            ("gear", json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40, "b": 20, "T": 27.2, "material": "S45C" })),
            ("vbelt-wrap", json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 60, "N1": 1450 })),
            ("vbelt-speed", json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 300, "N1": 6000 })),
            (
                "spring-compression",
                json!({ "tab": "spring", "kind": "compression", "material": "swp_b", "d": 2.0, "D": 10.0, "Na": 5, "L0": 40, "end": "closed_ground", "delta": 20 }),
            ),
            (
                "spring-tension",
                json!({ "tab": "spring", "kind": "tension", "material": "swp_b", "d": 2.0, "D": 20.0, "Na": 10, "Fi": 10, "delta": 60 }),
            ),
            ("spring-torsion", json!({ "tab": "spring", "kind": "torsion", "material": "swp_b", "d": 2.0, "D": 20.0, "Na": 10, "theta": 180 })),
            ("duct-circle", json!({ "tab": "duct", "shape": "circle", "D": 500, "Q": 100, "T": 60, "dust": "general" })),
            ("duct-rect", json!({ "tab": "duct", "shape": "rect", "W": 500, "H": 300, "Q": 100, "T": 60, "dust": "general" })),
        ]
    }

    #[test]
    fn recommendations_fix_every_ng_tab_with_a_recomputed_ok_result() {
        for (name, params) in ng_examples() {
            let inp = parse_calc_params(&params).unwrap();
            assert_eq!(compute_calc(&inp).unwrap().verdict, Verdict::Ng, "{name}: example must start NG");
            let recs = recommend_calc(&inp);
            assert!(!recs.is_empty(), "{name}: no recommendation");
            assert!(recs.len() <= 2, "{name}: at most two recommendations (got {})", recs.len());
            for rec in &recs {
                assert!(!rec.title.contains("NaN") && !rec.detail.contains("NaN"), "{name}: {}", rec.title);
                if rec.changes.is_empty() {
                    continue;
                }
                let result = rec.result.as_ref().unwrap_or_else(|| panic!("{name}: {} has no recomputed result", rec.title));
                assert_eq!(result.verdict, Verdict::Ok, "{name}: {} must recompute to OK", rec.title);
                // The same changes written into the JSON params reproduce the recomputed result.
                let mut patched = params.clone();
                for (key, value) in &rec.changes {
                    patched[key] = value.clone();
                }
                let again = compute_calc_json(&patched).unwrap();
                assert_eq!(again.verdict, Verdict::Ok, "{name}: params JSON apply — {}", rec.title);
                assert_eq!(again.summary, result.summary, "{name}: JSON apply matches the recomputed result — {}", rec.title);
            }
        }
    }

    #[test]
    fn recommendations_are_empty_unless_the_result_is_ng() {
        // OK (M12 8.8 at 50 N·m) and Warn (preload over 75 % of yield) both return nothing.
        let ok = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "K": 0.2, "T": 50 })).unwrap();
        assert_eq!(compute_calc(&ok).unwrap().verdict, Verdict::Ok);
        assert!(recommend_calc(&ok).is_empty());
        let warn = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "K": 0.2, "T": 100 })).unwrap();
        assert_eq!(compute_calc(&warn).unwrap().verdict, Verdict::Warn);
        assert!(recommend_calc(&warn).is_empty());
        assert!(recommend_calc_json(&json!({"tab": "nope"})).is_err());
    }

    #[test]
    fn bolt_recommendation_ladder_prefers_grade_then_size() {
        // M12 4.8 at 150 N·m: 10.9 passes the stress but the preload is over 75 % of yield, so 12.9 is
        // the first grade-only fix; the size-up option raises the call size with a suitable class.
        let inp = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "4.8", "K": 0.2, "T": 150 })).unwrap();
        let recs = recommend_calc(&inp);
        assert_eq!(recs[0].changes, vec![("grade".to_string(), json!("12.9"))]);
        assert!(recs[0].title.contains("12.9"), "{}", recs[0].title);
        assert!(recs[1].changes.iter().any(|(k, v)| k == "size" && v != &json!("M12")), "{:?}", recs[1].changes);
        // Stainless A2-70 tries A4-80 first, then the high-strength classes.
        let a2 = parse_calc_params(&json!({ "tab": "bolt", "size": "M12", "grade": "A2-70", "K": 0.2, "T": 110 })).unwrap();
        assert_eq!(compute_calc(&a2).unwrap().verdict, Verdict::Ng);
        let recs = recommend_calc(&a2);
        assert!(!recs.is_empty());
        for rec in &recs {
            assert_eq!(rec.result.as_ref().unwrap().verdict, Verdict::Ok);
        }
    }

    #[test]
    fn spring_recommendation_uses_real_stress_levers() {
        // At a fixed deflection a thicker wire raises the stress (τ ∝ d), so the passing fixes are
        // more active turns or a larger mean coil diameter — both verified by recompute.
        let inp = parse_calc_params(&ng_examples()[8].1).unwrap();
        assert_eq!(inp.spring_kind, SpringKind::Tension);
        let recs = recommend_calc(&inp);
        assert_eq!(recs.len(), 2, "{recs:?}");
        assert!(recs.iter().any(|r| r.changes.iter().any(|(k, _)| k == "Na")), "{:?}", recs.iter().map(|r| &r.title).collect::<Vec<_>>());
        assert!(recs.iter().any(|r| r.changes.iter().any(|(k, _)| k == "D")), "{:?}", recs.iter().map(|r| &r.title).collect::<Vec<_>>());
        // With a fixed load P instead of a deflection, a thicker wire is the right lever.
        let load = parse_calc_params(&json!({
            "tab": "spring", "kind": "compression", "material": "swp_b", "d": 2.0, "D": 10.0, "Na": 5, "L0": 40, "end": "closed_ground", "P": 300
        }))
        .unwrap();
        assert_eq!(compute_calc(&load).unwrap().verdict, Verdict::Ng);
        let recs = recommend_calc(&load);
        assert!(!recs.is_empty());
        assert!(recs.iter().any(|r| r.changes.iter().any(|(k, _)| k == "d")), "{:?}", recs.iter().map(|r| &r.title).collect::<Vec<_>>());
        for rec in &recs {
            assert_eq!(rec.result.as_ref().unwrap().verdict, Verdict::Ok);
        }
    }

    // ------------------------------- Duct · airflow (v5.23) -------------------------------

    #[test]
    fn duct_circle_hand_calculation() {
        // Q_n = 100 Nm³/min (0 ℃, 101.325 kPa, ρ0 1.293), T = 60 ℃, Pg = 0, D = 350 mm, L = 20 m, galvanized ε = 0.15 mm.
        let inp = parse_calc_params(&json!({
            "tab": "duct", "shape": "circle", "flowMode": "n2a", "Q": 100, "T": 60, "Pg": 0, "ref": "n",
            "D": 350, "dust": "heavy", "vTarget": 19, "material": "galvanized", "L": 20
        }))
        .unwrap();
        let r = compute_calc(&inp).unwrap();
        // 이상기체 보정: Q_a = Q_n·(T_a/T_ref) = 100·333.15/273.15 = 121.966 Am³/min = 2.03277 m³/s.
        let ta = 333.15;
        let qa = 100.0 * ta / 273.15;
        close(r.values["qN"].as_f64().unwrap(), 100.0, 1e-9);
        close(r.values["qA"].as_f64().unwrap(), qa, 1e-6);
        close(r.values["qA"].as_f64().unwrap(), 121.966, 0.001);
        let qa_s = qa / 60.0;
        let area = PI * 0.35 * 0.35 / 4.0;
        let v = qa_s / area;
        close(r.values["areaM2"].as_f64().unwrap(), area, 1e-9);
        close(r.values["velocity"].as_f64().unwrap(), v, 1e-9);
        close(v, 21.128, 0.001);
        // 실제 밀도 ρ = ρ0·(T_ref/T_a) = 1.293·273.15/333.15 = 1.06013 kg/m³.
        let rho = 1.293 * 273.15 / ta;
        close(r.values["rho"].as_f64().unwrap(), rho, 1e-9);
        close(rho, 1.0601, 0.0001);
        // Sutherland 점도: μ = 1.716e-5·(333.15/273.15)^1.5·(383.55/443.55) = 1.9987e-5 Pa·s.
        let mu = 1.716e-5 * (ta / 273.15).powf(1.5) * (273.15 + 110.4) / (ta + 110.4);
        close(r.values["muPas"].as_f64().unwrap(), mu, 1e-12);
        close(mu * 1e5, 1.9987, 0.0005);
        // Re = ρ·v·D/μ = 392,225; Swamee-Jain f = 0.017567 (Colebrook-White 0.017456, 0.64 % 차이).
        let re = rho * v * 0.35 / mu;
        close(r.values["reynolds"].as_f64().unwrap(), re, 1e-6);
        close(re, 392_225.0, 2.0);
        let rel = 0.15 / 350.0;
        let f = 0.25 / (rel / 3.7 + 5.74 / re.powf(0.9)).log10().powi(2);
        close(r.values["frictionFactor"].as_f64().unwrap(), f, 1e-12);
        close(f, 0.017567, 0.000002);
        // 동압 P_d = 0.5·ρ·v² = 236.62 Pa = 24.129 mmAq.
        let pd = 0.5 * rho * v * v;
        close(r.values["dynamicPressurePa"].as_f64().unwrap(), pd, 1e-6);
        close(pd, 236.62, 0.02);
        close(r.values["dynamicPressureMmAq"].as_f64().unwrap(), pd / 9.80665, 1e-9);
        // ΔP = f·(L/D)·P_d = 237.53 Pa = 24.221 mmAq, 11.876 Pa/m.
        let dp = f * (20.0 / 0.35) * pd;
        close(r.values["frictionLossPa"].as_f64().unwrap(), dp, 1e-6);
        close(dp, 237.53, 0.02);
        close(r.values["frictionLossMmAq"].as_f64().unwrap(), dp / 9.80665, 1e-9);
        close(dp / 9.80665, 24.221, 0.002);
        close(r.values["lossPerMeterPa"].as_f64().unwrap(), dp / 20.0, 1e-9);
        close(r.values["lossPerMeterMmAq"].as_f64().unwrap(), dp / 20.0 / 9.80665, 1e-9);
        // Heavy dust 20.3~22.9 m/s: 21.13 m/s is inside -> OK; D 350 is a nominal size.
        assert_eq!(r.verdict, Verdict::Ok, "{}", r.summary);
        assert!(r.checks.iter().any(|c| c.id == "duct_velocity" && c.verdict == Verdict::Ok));
        assert!(r.checks.iter().any(|c| c.id == "duct_nominal" && c.verdict == Verdict::Ok));
        close(r.values["dReqMm"].as_f64().unwrap(), (4.0 * qa_s / (PI * 19.0)).sqrt() * 1000.0, 1e-9);
        close(r.values["dReqMm"].as_f64().unwrap(), 369.08, 0.02);
        // The summary table builds with verdict, units and both shape labels.
        let d = calc_table_drawing(&r, 3.0).unwrap();
        assert!(d.check_finite().is_ok());
        assert!(d.labels.iter().any(|t| t.text.contains("Ø350")));
    }

    #[test]
    fn duct_rect_huebscher_equivalent_diameter_hand_calculation() {
        // Huebscher: De = 1.30·(W·H)^0.625/(W+H)^0.25; 300×500 → 420 mm (ASHRAE table).
        close(huebscher_equivalent_mm(300.0, 500.0), 419.98, 0.05);
        close(huebscher_equivalent_mm(500.0, 300.0), 419.98, 0.05);
        let inp = parse_calc_params(&json!({
            "tab": "duct", "shape": "rect", "W": 500, "H": 300, "Q": 100, "T": 60, "dust": "general", "material": "galvanized", "L": 20
        }))
        .unwrap();
        let r = compute_calc(&inp).unwrap();
        let qa_s = (100.0 * 333.15 / 273.15) / 60.0;
        // A = W·H = 0.15 m², v = 2.03277/0.15 = 13.552 m/s (일반 공업 분진 17.8~20.3 보다 느림 → NG).
        close(r.values["areaM2"].as_f64().unwrap(), 0.15, 1e-12);
        close(r.values["velocity"].as_f64().unwrap(), qa_s / 0.15, 1e-9);
        close(r.values["velocity"].as_f64().unwrap(), 13.5518, 0.0002);
        // 수력직경 Dh = 2·500·300/(800) = 375 mm; 등가직경 De = 419.98 mm.
        close(r.values["dHydraulicMm"].as_f64().unwrap(), 375.0, 1e-9);
        close(r.values["dEquivalentMm"].as_f64().unwrap(), 419.98, 0.05);
        // Re = ρ·v·Dh/μ — Dh = 0.375 m.
        let rho = 1.293 * 273.15 / 333.15;
        let mu = sutherland_air_mu(333.15);
        let re = rho * (qa_s / 0.15) * 0.375 / mu;
        close(r.values["reynolds"].as_f64().unwrap(), re, 1e-6);
        // 마찰손실은 등가직경 De 로: ΔP = f·(L/De)·P_d.
        let pd = 0.5 * rho * (qa_s / 0.15).powi(2);
        let rel = 0.15 / 419.98;
        let f = 0.25 / (rel / 3.7 + 5.74 / re.powf(0.9)).log10().powi(2);
        close(r.values["frictionFactor"].as_f64().unwrap(), f, 1e-6);
        close(r.values["frictionLossPa"].as_f64().unwrap(), f * (20.0 / 0.41998) * pd, 0.05);
        assert_eq!(r.verdict, Verdict::Ng);
        assert!(r.checks.iter().any(|c| c.id == "duct_aspect" && c.verdict == Verdict::Ok));
        // NG 추천: W 500 유지, H 를 10 mm 단위로 바꿔 적정 유속으로 (H = 210 → 19.36 m/s).
        let recs = recommend_calc(&inp);
        assert_eq!(recs.len(), 1, "{recs:?}");
        assert_eq!(recs[0].changes, vec![("H".to_string(), json!(210.0))]);
        let fixed = recs[0].result.as_ref().unwrap();
        assert_eq!(fixed.verdict, Verdict::Ok);
        close(fixed.values["velocity"].as_f64().unwrap(), 19.36, 0.01);
    }

    #[test]
    fn duct_velocity_verdicts_nominal_check_and_recommendation() {
        // Default circle case (D 350, 100 Nm³/min, 60 ℃): 21.13 m/s is faster than the general dust
        // range 17.8~20.3 → Warn (과속), not NG, so no recommendation card; D 375 is recommended.
        let over = parse_calc_params(&json!({ "tab": "duct", "D": 350, "Q": 100, "T": 60, "dust": "general" })).unwrap();
        let r = compute_calc(&over).unwrap();
        assert_eq!(r.verdict, Verdict::Warn);
        close(r.values["dRecMm"].as_f64().unwrap(), 375.0, 1e-9);
        close(r.values["vRec"].as_f64().unwrap(), 18.405, 0.002);
        assert!(recommend_calc(&over).is_empty(), "Warn has no recommendation card");
        // Low speed: D 500 → 10.35 m/s < 17.8 → NG; the recommendation lowers D to Ø375 and passes.
        let low = parse_calc_params(&json!({ "tab": "duct", "D": 500, "Q": 100, "T": 60, "dust": "general" })).unwrap();
        let rl = compute_calc(&low).unwrap();
        assert_eq!(rl.verdict, Verdict::Ng);
        let recs = recommend_calc(&low);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].changes, vec![("D".to_string(), json!(375.0))]);
        assert_eq!(recs[0].result.as_ref().unwrap().verdict, Verdict::Ok);
        // Non-nominal D 360 (v = 19.98 m/s, in range) → Warn only because 360 is not a nominal size.
        let odd = parse_calc_params(&json!({ "tab": "duct", "D": 360, "Q": 100, "T": 60, "dust": "general" })).unwrap();
        let ro = compute_calc(&odd).unwrap();
        assert_eq!(ro.verdict, Verdict::Warn);
        assert!(ro.checks.iter().any(|c| c.id == "duct_nominal" && c.verdict == Verdict::Warn && c.message.contains("Ø350")));
        // Actual → normal and pressure: Q_a 100 Am³/min at 60 ℃ → Q_n = 100·273.15/333.15 = 81.99 Nm³/min.
        let a2n = parse_calc_params(&json!({ "tab": "duct", "flowMode": "a2n", "Q": 100, "T": 60, "D": 350, "dust": "heavy" })).unwrap();
        let ra = compute_calc(&a2n).unwrap();
        close(ra.values["qN"].as_f64().unwrap(), 100.0 * 273.15 / 333.15, 1e-9);
        close(ra.values["qA"].as_f64().unwrap(), 100.0, 1e-9);
        // Gauge pressure 100 mmAq = 980.665 Pa: Q_a = 100·(101325/102305.665)·(333.15/273.15) = 120.797.
        let pg = parse_calc_params(&json!({ "tab": "duct", "Q": 100, "T": 60, "Pg": 100, "pgUnit": "mmAq", "D": 350, "dust": "heavy" })).unwrap();
        let rg = compute_calc(&pg).unwrap();
        close(rg.values["pAbsPa"].as_f64().unwrap(), 102_305.665, 1e-6);
        close(rg.values["qA"].as_f64().unwrap(), 120.797, 0.001);
        close(rg.values["rho"].as_f64().unwrap(), 1.0704, 0.0002);
        // Pa unit and 20 ℃ reference state: Q_a = 100·333.15/293.15 = 113.645, ρ = 1.204·293.15/333.15 = 1.05944.
        let s20 = parse_calc_params(&json!({ "tab": "duct", "Q": 100, "T": 60, "Pg": 0, "pgUnit": "Pa", "ref": "s20", "D": 350, "dust": "heavy" }))
            .unwrap();
        let rs = compute_calc(&s20).unwrap();
        close(rs.values["qA"].as_f64().unwrap(), 113.645, 0.001);
        close(rs.values["rho"].as_f64().unwrap(), 1.05944, 0.0001);
        // Kit losses: Σζ 2.0 and L_eq 5 m → ΔP_minor = 2·P_d, ΔP_eq = f·(5/D)·P_d.
        let loc = parse_calc_params(&json!({ "tab": "duct", "D": 350, "Q": 100, "T": 60, "dust": "heavy", "zeta": 2.0, "Leq": 5, "L": 20 })).unwrap();
        let rloc = compute_calc(&loc).unwrap();
        let pd = rloc.values["dynamicPressurePa"].as_f64().unwrap();
        let f = rloc.values["frictionFactor"].as_f64().unwrap();
        close(rloc.values["minorLossPa"].as_f64().unwrap(), 2.0 * pd, 1e-6);
        close(rloc.values["equivalentLengthLossPa"].as_f64().unwrap(), f * (5.0 / 0.35) * pd, 1e-6);
        close(rloc.values["totalLossPa"].as_f64().unwrap(), rloc.values["frictionLossPa"].as_f64().unwrap() + f * (5.0 / 0.35) * pd + 2.0 * pd, 1e-6);
    }

    #[test]
    fn duct_invalid_inputs_are_refused() {
        let bad = |p: Value| {
            let inp = parse_calc_params(&p).unwrap();
            compute_calc(&inp).is_err()
        };
        assert!(bad(json!({ "tab": "duct", "Q": 0 })), "Q = 0");
        assert!(bad(json!({ "tab": "duct", "Q": -5 })), "Q < 0");
        assert!(bad(json!({ "tab": "duct", "T": -80 })), "T below -50 ℃");
        assert!(bad(json!({ "tab": "duct", "D": 0 })), "D = 0");
        assert!(bad(json!({ "tab": "duct", "shape": "rect", "W": 0 })), "W = 0");
        assert!(bad(json!({ "tab": "duct", "shape": "rect", "H": -10 })), "H < 0");
        assert!(bad(json!({ "tab": "duct", "L": 0 })), "L = 0");
        assert!(bad(json!({ "tab": "duct", "zeta": -1 })), "negative zeta");
        assert!(bad(json!({ "tab": "duct", "Leq": -1 })), "negative Leq");
        assert!(bad(json!({ "tab": "duct", "vTarget": 0 })), "zero v_target");
        assert!(bad(json!({ "tab": "duct", "Pg": -200000 })), "absolute pressure <= 0");
        assert!(bad(json!({ "tab": "duct", "epsilon": 50.0, "D": 100 })), "ε/D > 0.05");
        assert!(parse_calc_params(&json!({ "tab": "duct", "dust": "nope" })).is_err(), "unknown dust");
        assert!(parse_calc_params(&json!({ "tab": "duct", "material": "nope" })).is_err(), "unknown material");
        assert!(parse_calc_params(&json!({ "tab": "duct", "shape": "triangle" })).is_err(), "unknown shape");
        assert!(parse_calc_params(&json!({ "tab": "duct", "flowMode": "sideways" })).is_err(), "unknown flowMode");
        assert!(parse_calc_params(&json!({ "tab": "duct", "ref": "nope" })).is_err(), "unknown ref");
        // Tiny flow in a huge duct is laminar: Warn (f = 64/Re), never a division by zero.
        let lam = parse_calc_params(&json!({ "tab": "duct", "Q": 0.0001, "T": 20, "D": 1200, "dust": "vapor" })).unwrap();
        let r = compute_calc(&lam).unwrap();
        let re = r.values["reynolds"].as_f64().unwrap();
        assert!(re < 2300.0, "Re = {re}");
        close(r.values["frictionFactor"].as_f64().unwrap(), 64.0 / re, 1e-9);
        assert!(r.verdict == Verdict::Ng || r.verdict == Verdict::Warn);
        // Dust class lookup and nominal list sanity.
        assert_eq!(duct_dust_class("general").map(|d| d.key), Some("general"));
        close(duct_dust_class("general").unwrap().v_min, 17.8, 1e-9);
        close(duct_dust_class("general").unwrap().v_max, 20.3333, 0.001);
        assert_eq!(DUCT_NOMINAL_MM.len(), 32);
        assert!(DUCT_NOMINAL_MM.contains(&350.0) && DUCT_NOMINAL_MM.contains(&1200.0));
        assert_eq!(duct_ref_state("n").map(|r| r.rho), Some(1.293));
        assert_eq!(duct_ref_state("s20").map(|r| r.rho), Some(1.204));
        assert_eq!(duct_roughness("galvanized").map(|r| r.eps_mm), Some(0.15));
    }
}
