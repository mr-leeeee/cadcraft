//! KS 기계요소 (4차 패치): O링·홈, 깊은 홈 볼 베어링, 평행 키·키홈, 리테이닝 링(스냅링).
//!
//! 내장 데이터(모두 `include_str!`, 런타임 네트워크 없음 — 출처는 `data/README.md`):
//! - `data/o_ring.tsv` — KS B 2805 O링 + KS B 2799 / JIS B 2401 홈. P 시리즈(운동·고정용) 25 + G 시리즈(고정용) 11 = 36행.
//! - `data/bearing.tsv` — KS B 2023 (ISO 15) 깊은 홈 볼 베어링 60/62/63 계열 33행 (d 10~50 mm).
//! - `data/key.tsv` — KS B 1311 (JIS B 1301) 평행 키·키홈 보통형 26행 (축 Ø6~500).
//! - `data/snapring.tsv` — KS B 1336 C형 멈춤링 (JIS B 2804:2010 / DIN 471·472 대조) 축용 15 + 구멍용 13 = 28행.
//!
//! 개당 중량은 공식 치수로 계산한 근사값입니다(O링 NBR 1.25 g/cm³, 철강 7.85 g/cm³ — `data/README.md` 참조).
//! 모든 계산은 순수 함수 [`compute_mech`] 이고 도면 지오메트리는 `drawing_mech::build_mech` 가 만듭니다.

use std::f64::consts::PI;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::{DrawOptions, KsCheck, KsDrawing, Verdict, draw_options_params, fmt, fopt, opt_f, show, str_param};

/// O링·홈 TSV (P 25 + G 11 = 36행).
pub const ORING_TSV: &str = include_str!("data/o_ring.tsv");
/// 깊은 홈 볼 베어링 TSV (60/62/63 계열 33행).
pub const BEARING_TSV: &str = include_str!("data/bearing.tsv");
/// 평행 키·키홈 TSV (26행).
pub const KEY_TSV: &str = include_str!("data/key.tsv");
/// 리테이닝 링(스냅링) TSV (축용 15 + 구멍용 13 = 28행).
pub const SNAPRING_TSV: &str = include_str!("data/snapring.tsv");

/// 강의 밀도 (kg/mm³) = 7.85 g/cm³.
const STEEL_KG_MM3: f64 = 7.85e-6;
/// NBR 고무 밀도 (kg/mm³) = 1.25 g/cm³ (O링 중량 기준).
const NBR_KG_MM3: f64 = 1.25e-6;

// ---------------------------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------------------------

/// 기계요소 종류 (4차 패치).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MechKind {
    /// O링 & 홈 (KS B 2805 / KS B 2799).
    ORing,
    /// 깊은 홈 볼 베어링 (KS B 2023).
    Bearing,
    /// 평행 키 · 키홈 (KS B 1311).
    Key,
    /// 리테이닝 링 / 스냅링 (KS B 1336).
    SnapRing,
}

impl MechKind {
    /// Every kind, in dialog order.
    pub const ALL: [MechKind; 4] = [MechKind::ORing, MechKind::Bearing, MechKind::Key, MechKind::SnapRing];

    /// JSON `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            MechKind::ORing => "oring",
            MechKind::Bearing => "bearing",
            MechKind::Key => "key",
            MechKind::SnapRing => "snapring",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k: String = s.trim().to_lowercase().chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect();
        Some(match k.as_str() {
            "oring" | "o링" | "오링" | "o-ring" | "oringgroove" | "오링홈" | "오링·홈" | "o링·홈" => MechKind::ORing,
            "bearing" | "ballbearing" | "deepgrooveballbearing" | "볼베어링" | "베어링" | "깊은홈볼베어링" | "깊은홈베어링" => {
                MechKind::Bearing
            }
            "key" | "parallelkey" | "parallelykey" | "keyway" | "평행키" | "키" | "키홈" | "평행키·키홈" | "평행키홈" => {
                MechKind::Key
            }
            "snapring" | "retainingring" | "circlip" | "cring" | "스냅링" | "리테이닝링" | "멈춤링" | "c형멈춤링" | "리테이닝링·스냅링" => {
                MechKind::SnapRing
            }
            _ => return None,
        })
    }

    /// Korean dialog label.
    pub fn label(self) -> &'static str {
        match self {
            MechKind::ORing => "O링 & 홈",
            MechKind::Bearing => "깊은 홈 볼 베어링",
            MechKind::Key => "평행 키 · 키홈",
            MechKind::SnapRing => "리테이닝 링 (스냅링)",
        }
    }

    /// Standard name cited in the title and the `KS_STD` attribute.
    pub fn standard(self) -> &'static str {
        match self {
            MechKind::ORing => "KS B 2805 / KS B 2799 (JIS B 2401)",
            MechKind::Bearing => "KS B 2023 (ISO 15)",
            MechKind::Key => "KS B 1311 (JIS B 1301)",
            MechKind::SnapRing => "KS B 1336 (JIS B 2804)",
        }
    }

    /// Default call size of the kind.
    pub fn default_size(self) -> &'static str {
        match self {
            MechKind::ORing => "P-22A",
            MechKind::Bearing => "6204",
            MechKind::Key => "8×7",
            MechKind::SnapRing => "S-20",
        }
    }

    /// Views offered for the kind, in dialog order.
    pub fn views(self) -> &'static [MechView] {
        match self {
            MechKind::SnapRing => &[MechView::Front],
            _ => &[MechView::Front, MechView::Section, MechView::Both],
        }
    }

    /// Default view of the kind.
    pub fn default_view(self) -> MechView {
        match self {
            MechKind::ORing | MechKind::Key => MechView::Section,
            MechKind::Bearing | MechKind::SnapRing => MechView::Front,
        }
    }
}

/// Which view of a mechanical element is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MechView {
    /// Front / face view (for a key: the plan view along the shaft).
    Front,
    /// Section view (for an O-ring: the groove cross-section).
    Section,
    /// Both views side by side.
    Both,
}

impl MechView {
    /// Every view, in dialog order.
    pub const ALL: [MechView; 3] = [MechView::Front, MechView::Section, MechView::Both];

    /// JSON `view` key.
    pub fn key(self) -> &'static str {
        match self {
            MechView::Front => "front",
            MechView::Section => "section",
            MechView::Both => "both",
        }
    }

    /// Parse a `view` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "front" | "face" | "plan" | "정면" | "평면" | "평면도" => MechView::Front,
            "section" | "groove" | "단면" | "단면도" | "홈" => MechView::Section,
            "both" | "front+section" | "section+front" | "plan+section" | "정면+단면" | "평면+단면" => MechView::Both,
            _ => return None,
        })
    }
}

/// O링 사용 조건: 정적(고정) 또는 동적(운동) — 벽 여유 안내에 씁니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ORingService {
    /// 정적 (고정용) — 벽 여유 0.05 mm/쪽.
    Static,
    /// 동적 (운동용) — 벽 여유 0.10 mm/쪽.
    Dynamic,
}

impl ORingService {
    /// Both choices, in dialog order.
    pub const ALL: [ORingService; 2] = [ORingService::Static, ORingService::Dynamic];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            ORingService::Static => "static",
            ORingService::Dynamic => "dynamic",
        }
    }

    /// Parse a key (Korean accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "static" | "fixed" | "정적" | "고정" | "고정용" => ORingService::Static,
            "dynamic" | "moving" | "동적" | "운동" | "운동용" => ORingService::Dynamic,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            ORingService::Static => "정적 (고정)",
            ORingService::Dynamic => "동적 (운동)",
        }
    }

    /// Recommended groove wall clearance per side (mm) — 사용자 oring 선정 도구 기준.
    pub fn wall_clearance(self) -> f64 {
        match self {
            ORingService::Static => 0.05,
            ORingService::Dynamic => 0.10,
        }
    }
}

/// 스냅링 종류: 축용(external, S) 또는 구멍용(internal, R).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SnapRingType {
    /// 축용 (S) — 축 바깥에 끼우는 C형 링.
    Shaft,
    /// 구멍용 (R) — 하우징 구멍 안쪽에 끼우는 C형 링.
    Bore,
}

impl SnapRingType {
    /// Both types, in dialog order.
    pub const ALL: [SnapRingType; 2] = [SnapRingType::Shaft, SnapRingType::Bore];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            SnapRingType::Shaft => "shaft",
            SnapRingType::Bore => "bore",
        }
    }

    /// Parse a key (Korean and S/R prefixes accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "shaft" | "s" | "external" | "축" | "축용" | "축용(s)" => SnapRingType::Shaft,
            "bore" | "hole" | "r" | "internal" | "구멍" | "구멍용" | "구멍용(r)" => SnapRingType::Bore,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            SnapRingType::Shaft => "축용 (S)",
            SnapRingType::Bore => "구멍용 (R)",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Static data
// ---------------------------------------------------------------------------------------------

/// One row of `o_ring.tsv` (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct ORing {
    /// Designation, e.g. `P-22A`.
    pub size: String,
    /// Series `P` (운동·고정용) or `G` (고정용).
    pub series: String,
    /// Inner diameter d1 (mm).
    pub d1: f64,
    /// Cross-section diameter CS (mm).
    pub cs: f64,
    /// Mating shaft diameter / shaft groove bottom d (mm).
    pub d: f64,
    /// Mating bore diameter D (mm).
    pub bore: f64,
    /// Groove width b (mm).
    pub groove_w: f64,
    /// Plane (axial face) groove depth t (mm).
    pub t_plane: f64,
}

impl ORing {
    /// Cylindrical groove depth (D − d) / 2 (mm).
    pub fn t_radial(&self) -> f64 {
        (self.bore - self.d) / 2.0
    }

    /// O-ring outer diameter d1 + 2·CS (mm).
    pub fn od(&self) -> f64 {
        self.d1 + 2.0 * self.cs
    }
}

/// One row of `bearing.tsv` (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Bearing {
    /// Designation, e.g. `6204`.
    pub size: String,
    /// Dimension series `60` / `62` / `63`.
    pub series: String,
    /// Bore diameter d (mm).
    pub d: f64,
    /// Outside diameter D (mm).
    pub od: f64,
    /// Width B (mm).
    pub b: f64,
}

impl Bearing {
    /// Pitch diameter (d + D) / 2 (mm).
    pub fn pitch_dia(&self) -> f64 {
        (self.d + self.od) / 2.0
    }

    /// Ball diameter — schematic estimate 0.30·(D − d) (mm).
    pub fn ball_dia(&self) -> f64 {
        0.30 * (self.od - self.d)
    }

    /// Ball count — schematic estimate from the pitch circumference, rounded to an even number.
    pub fn ball_count(&self) -> u32 {
        let dw = self.ball_dia().max(0.5);
        let n = (PI * self.pitch_dia() / (1.7 * dw)).round().max(6.0) as u32;
        if n.is_multiple_of(2) { n } else { n + 1 }
    }
}

/// One row of `key.tsv` (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyWay {
    /// Key designation `b×h`, e.g. `8×7`.
    pub size: String,
    /// Shaft diameter range: over `d_min`, up to `d_max` (mm).
    pub d_min: f64,
    /// Shaft diameter range upper bound (mm).
    pub d_max: f64,
    /// Key width b (mm).
    pub b: f64,
    /// Key height h (mm).
    pub h: f64,
    /// Shaft keyway depth t1 (mm).
    pub t1: f64,
    /// Hub keyway depth t2 (mm).
    pub t2: f64,
    /// Recommended key length range (mm).
    pub l_min: f64,
    /// Recommended key length range upper bound (mm).
    pub l_max: f64,
}

/// Standard key length series (mm), KS B 1311 / JIS B 1301.
pub const KEY_LENGTHS: [f64; 33] = [
    6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 32.0, 36.0, 40.0, 45.0, 50.0, 56.0, 63.0, 70.0, 80.0, 90.0, 100.0, 110.0, 125.0,
    140.0, 160.0, 180.0, 200.0, 220.0, 250.0, 280.0, 320.0, 400.0,
];

impl KeyWay {
    /// Nominal drawing shaft diameter — upper bound of the range (mm).
    pub fn shaft_nominal(&self) -> f64 {
        self.d_max
    }
}

/// One row of `snapring.tsv` (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct SnapRing {
    /// Designation, e.g. `S-20` or `R-25`.
    pub size: String,
    /// Shaft (external) or bore (internal) ring.
    pub ring_type: SnapRingType,
    /// Nominal shaft / bore diameter d1 (mm).
    pub d1: f64,
    /// Ring thickness t (mm).
    pub t: f64,
    /// Free diameter d3: inner diameter (shaft) or outer diameter (bore) (mm).
    pub d3: f64,
    /// Lug height a (max, mm).
    pub a: f64,
    /// Ring radial width b (approx, mm).
    pub b: f64,
    /// Lug hole diameter d5 (min, mm).
    pub d5: f64,
    /// Groove diameter d2 (mm).
    pub groove_d: f64,
    /// Groove width m (mm).
    pub groove_w: f64,
    /// Minimum distance from the groove to the shaft/bore end n (mm).
    pub n: f64,
}

/// Parse `o_ring.tsv`.
fn parse_orings() -> Vec<ORing> {
    ORING_TSV
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 8 {
                return None;
            }
            Some(ORing {
                size: c[0].trim().to_string(),
                series: c[1].trim().to_ascii_uppercase(),
                d1: opt_f(c[2])?,
                cs: opt_f(c[3])?,
                d: opt_f(c[4])?,
                bore: opt_f(c[5])?,
                groove_w: opt_f(c[6])?,
                t_plane: opt_f(c[7])?,
            })
        })
        .collect()
}

/// Parse `bearing.tsv`.
fn parse_bearings() -> Vec<Bearing> {
    BEARING_TSV
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 5 {
                return None;
            }
            Some(Bearing { size: c[0].trim().to_string(), series: c[1].trim().to_string(), d: opt_f(c[2])?, od: opt_f(c[3])?, b: opt_f(c[4])? })
        })
        .collect()
}

/// Parse `key.tsv`.
fn parse_keyways() -> Vec<KeyWay> {
    KEY_TSV
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 9 {
                return None;
            }
            Some(KeyWay {
                size: c[0].trim().to_string(),
                d_min: opt_f(c[1])?,
                d_max: opt_f(c[2])?,
                b: opt_f(c[3])?,
                h: opt_f(c[4])?,
                t1: opt_f(c[5])?,
                t2: opt_f(c[6])?,
                l_min: opt_f(c[7])?,
                l_max: opt_f(c[8])?,
            })
        })
        .collect()
}

/// Parse `snapring.tsv`.
fn parse_snaprings() -> Vec<SnapRing> {
    SNAPRING_TSV
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 11 {
                return None;
            }
            let ring_type = match c[1].trim().to_ascii_uppercase().as_str() {
                "S" | "SHAFT" => SnapRingType::Shaft,
                "R" | "BORE" | "HOLE" => SnapRingType::Bore,
                _ => return None,
            };
            Some(SnapRing {
                size: c[0].trim().to_string(),
                ring_type,
                d1: opt_f(c[2])?,
                t: opt_f(c[3])?,
                d3: opt_f(c[4])?,
                a: opt_f(c[5])?,
                b: opt_f(c[6])?,
                d5: opt_f(c[7])?,
                groove_d: opt_f(c[8])?,
                groove_w: opt_f(c[9])?,
                n: opt_f(c[10])?,
            })
        })
        .collect()
}

/// All embedded O-ring rows (36), parsed once.
pub fn orings() -> &'static [ORing] {
    static LIST: OnceLock<Vec<ORing>> = OnceLock::new();
    LIST.get_or_init(parse_orings)
}

/// All embedded bearing rows (33).
pub fn bearings() -> &'static [Bearing] {
    static LIST: OnceLock<Vec<Bearing>> = OnceLock::new();
    LIST.get_or_init(parse_bearings)
}

/// All embedded key rows (26).
pub fn keyways() -> &'static [KeyWay] {
    static LIST: OnceLock<Vec<KeyWay>> = OnceLock::new();
    LIST.get_or_init(parse_keyways)
}

/// All embedded snap-ring rows (28).
pub fn snaprings() -> &'static [SnapRing] {
    static LIST: OnceLock<Vec<SnapRing>> = OnceLock::new();
    LIST.get_or_init(parse_snaprings)
}

fn normalize_plain(s: &str) -> String {
    s.trim().to_ascii_uppercase().replace(['×', 'x', 'X', '*'], "×").replace(' ', "")
}

/// Sizes offered for a mechanical kind, in table order.
pub fn mech_sizes(kind: MechKind) -> Vec<&'static str> {
    match kind {
        MechKind::ORing => orings().iter().map(|r| r.size.as_str()).collect(),
        MechKind::Bearing => bearings().iter().map(|r| r.size.as_str()).collect(),
        MechKind::Key => keyways().iter().map(|r| r.size.as_str()).collect(),
        MechKind::SnapRing => snaprings().iter().map(|r| r.size.as_str()).collect(),
    }
}

/// Sizes offered for a snap-ring type (`S-…` or `R-…`).
pub fn snapring_sizes(ring_type: SnapRingType) -> Vec<&'static str> {
    snaprings().iter().filter(|r| r.ring_type == ring_type).map(|r| r.size.as_str()).collect()
}

/// Normalise a call size for `kind` (`p-22a` → `P-22A`, `8x7` → `8×7`, `20`+shaft → `S-20`).
pub fn normalize_mech_size(kind: MechKind, s: &str) -> String {
    let t = normalize_plain(s);
    match kind {
        MechKind::ORing | MechKind::Key => t,
        MechKind::Bearing => t.to_ascii_uppercase(),
        MechKind::SnapRing => {
            if t.starts_with("S-") || t.starts_with("R-") || t.contains('-') {
                t
            } else if let Ok(n) = t.parse::<f64>() {
                format!("S-{}", fmt(n))
            } else {
                t
            }
        }
    }
}

/// Look up an O-ring row.
pub fn find_oring(size: &str) -> Option<&'static ORing> {
    let size = normalize_mech_size(MechKind::ORing, size);
    orings().iter().find(|r| r.size == size)
}

/// Look up a bearing row.
pub fn find_bearing(size: &str) -> Option<&'static Bearing> {
    let size = normalize_mech_size(MechKind::Bearing, size);
    bearings().iter().find(|r| r.size == size)
}

/// Look up a key row.
pub fn find_key(size: &str) -> Option<&'static KeyWay> {
    let size = normalize_mech_size(MechKind::Key, size);
    keyways().iter().find(|r| r.size == size)
}

/// Look up a snap-ring row (size `S-20` / `R-25`; a bare number uses `ring_type`).
pub fn find_snapring(ring_type: SnapRingType, size: &str) -> Option<&'static SnapRing> {
    let t = normalize_plain(size);
    let key = if t.starts_with("S-") || t.starts_with("R-") || t.contains('-') {
        t
    } else if let Ok(n) = t.parse::<f64>() {
        format!("{}-{}", if ring_type == SnapRingType::Shaft { "S" } else { "R" }, fmt(n))
    } else {
        t
    };
    snaprings().iter().find(|r| r.size == key)
}

/// Default key length: the standard length nearest `1.4 × d_max`, clamped to the recommended range.
pub fn default_key_length(row: &KeyWay) -> f64 {
    let target = (1.4 * row.d_max).clamp(row.l_min, row.l_max);
    KEY_LENGTHS
        .iter()
        .copied()
        .filter(|l| *l >= row.l_min - 1e-9 && *l <= row.l_max + 1e-9)
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
        .unwrap_or_else(|| target.round())
}

/// Default call size of `kind`.
pub fn default_mech_size(kind: MechKind) -> &'static str {
    kind.default_size()
}

/// Default size of `kind` for a snap-ring type.
pub fn default_snapring_size(ring_type: SnapRingType) -> &'static str {
    match ring_type {
        SnapRingType::Shaft => "S-20",
        SnapRingType::Bore => "R-20",
    }
}

// ---------------------------------------------------------------------------------------------
// Mass (kg per piece)
// ---------------------------------------------------------------------------------------------

/// Approximate mass per piece (kg) of `res`.
pub fn mech_mass(
    kind: MechKind,
    oring: Option<&ORing>,
    bearing: Option<&Bearing>,
    key: Option<&KeyWay>,
    snap: Option<&SnapRing>,
    length: f64,
) -> f64 {
    match kind {
        MechKind::ORing => {
            let Some(r) = oring else { return 0.0 };
            // Torus: V = 2π²·R·r² with R=(d1+cs)/2, r=cs/2 → π²(d1+cs)cs²/4.
            let v = PI * PI * (r.d1 + r.cs) * r.cs * r.cs / 4.0;
            v * NBR_KG_MM3
        }
        MechKind::Bearing => {
            let Some(b) = bearing else { return 0.0 };
            // Fill factor 0.65 × the bounding ring volume (steel rings + balls), 7.85 g/cm³.
            let v = PI / 4.0 * (b.od * b.od - b.d * b.d) * b.b * 0.65;
            v * STEEL_KG_MM3
        }
        MechKind::Key => {
            let Some(k) = key else { return 0.0 };
            // Series A (round ends): b·h·(l − 0.215·b).
            let l = if length > 0.0 { length } else { default_key_length(k) };
            k.b * k.h * (l - 0.215 * k.b).max(0.0) * STEEL_KG_MM3
        }
        MechKind::SnapRing => {
            let Some(s) = snap else { return 0.0 };
            let rm = match s.ring_type {
                SnapRingType::Shaft => s.d3 / 2.0 + s.b / 2.0,
                SnapRingType::Bore => s.d3 / 2.0 - s.b / 2.0,
            };
            // Full band minus the opening/lug relief (~12 %).
            let v = 2.0 * PI * rm * s.b * s.t * 0.88;
            v * STEEL_KG_MM3
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Inputs, results
// ---------------------------------------------------------------------------------------------

/// Input of a mechanical-element drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct MechInput {
    /// Element kind.
    pub kind: MechKind,
    /// Call size (e.g. `P-22A`, `6204`, `8×7`, `S-20`).
    pub size: String,
    /// Snap-ring type (used when `size` has no `S-`/`R-` prefix or `kind != SnapRing` ignored).
    pub ring_type: SnapRingType,
    /// O-ring service condition (clearance note only).
    pub service: ORingService,
    /// Key length `L` (mm); `0` = the table default.
    pub length: f64,
    /// View choice (snap ring only has the front view).
    pub view: MechView,
    /// Optional annotation layers.
    pub options: DrawOptions,
    /// Rotation about the insertion point, degrees CCW.
    pub rotation_deg: f64,
}

/// Complete result of one mechanical-element drawing.
#[derive(Clone, Debug)]
pub struct MechResult {
    /// Input (with resolved length).
    pub input: MechInput,
    /// Title line.
    pub title: String,
    /// Second line (key dimensions).
    pub subtitle: String,
    /// Mass of one piece (kg).
    pub mass_kg: f64,
    /// Length used for the key (mm); 0 for other kinds.
    pub length: f64,
    /// Verdict.
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines.
    pub summary: Vec<String>,
    /// Resolved O-ring row.
    pub oring: Option<ORing>,
    /// Resolved bearing row.
    pub bearing: Option<Bearing>,
    /// Resolved key row.
    pub keyway: Option<KeyWay>,
    /// Resolved snap-ring row.
    pub snapring: Option<SnapRing>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

fn fmt_mass(v: f64) -> String {
    if v >= 1.0 { format!("{v:.3}") } else { format!("{v:.4}") }
}

fn not_found(kind: MechKind, size: &str, sizes: &[&str]) -> String {
    let range = match (sizes.first(), sizes.last()) {
        (Some(a), Some(b)) if a == b => (*a).to_string(),
        (Some(a), Some(b)) => format!("{a}~{b}"),
        _ => "없음".to_string(),
    };
    format!("`{size}`은(는) {} 규격에 없습니다 (지원 호칭: {range}, {}종)", kind.label(), sizes.len())
}

/// Compute a mechanical-element drawing and its piece mass.
pub fn compute_mech(inp: &MechInput) -> std::result::Result<MechResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let mut checks: Vec<KsCheck> = Vec::new();
    let mut summary: Vec<String> = Vec::new();
    let mut verdict = Verdict::Ok;
    let mut length = 0.0;
    let mut oring = None;
    let mut bearing = None;
    let mut keyway = None;
    let mut snapring = None;
    let size_used: String;
    let (title, subtitle);
    match inp.kind {
        MechKind::ORing => {
            let row = find_oring(&inp.size)
                .ok_or_else(|| not_found(inp.kind, &normalize_mech_size(MechKind::ORing, &inp.size), &mech_sizes(MechKind::ORing)))?
                .clone();
            size_used = row.size.clone();
            let service = inp.service;
            let wall = service.wall_clearance();
            let rule_w = row.cs + 2.0 * wall;
            let rule_h = row.cs * (1.0 - 0.25);
            title = format!("{} O링 · {}", row.size, MechKind::ORing.standard());
            subtitle = format!(
                "d1={} CS={} · 홈 폭 {} · 원통 깊이 {} · 평면 깊이 {} · {}",
                fmt(row.d1),
                fmt(row.cs),
                fmt(row.groove_w),
                fmt(row.t_radial()),
                fmt(row.t_plane),
                service.label()
            );
            summary.push(format!("{} — {}", MechKind::ORing.label(), MechKind::ORing.standard()));
            summary.push(subtitle.clone());
            summary.push(format!(
                "적용: 축 Ø{} / 구멍 Ø{} mm · 홈 여유: {} (벽 여유 {} mm/쪽, 압축률 25 % 기준 — 정적 20~30 %)",
                fmt(row.d),
                fmt(row.bore),
                service.label(),
                fmt(wall)
            ));
            summary.push(format!(
                "자체 선정식(oring 도구) 홈 폭 = CS + 2·벽여유 = {} · 깊이 = CS·(1−0.25) = {} (규격표 홈 폭 {} · 깊이 {} 와 비교)",
                fmt(rule_w),
                fmt(rule_h),
                fmt(row.groove_w),
                fmt(row.t_plane)
            ));
            checks.push(KsCheck {
                id: "part",
                label: "치수",
                verdict: Verdict::Ok,
                message: format!(
                    "{} · {} O링 · {} · {} · d1={} CS={} 홈 {}×{}",
                    row.size,
                    &row.series,
                    row.series_desc(),
                    MechKind::ORing.standard(),
                    fmt(row.d1),
                    fmt(row.cs),
                    fmt(row.groove_w),
                    fmt(row.t_plane)
                ),
            });
            checks.push(KsCheck {
                id: "clearance",
                label: "홈 여유",
                verdict: Verdict::Ok,
                message: format!(
                    "{}: 벽 여유 {} mm/쪽 권고 (정적 0.05 · 동적 0.10) — 자체 선정식 홈 폭 {} · 깊이 {}",
                    service.label(),
                    fmt(wall),
                    fmt(rule_w),
                    fmt(rule_h)
                ),
            });
            oring = Some(row);
        }
        MechKind::Bearing => {
            let row = find_bearing(&inp.size)
                .ok_or_else(|| not_found(inp.kind, &normalize_mech_size(MechKind::Bearing, &inp.size), &mech_sizes(MechKind::Bearing)))?
                .clone();
            size_used = row.size.clone();
            title = format!("{} 깊은 홈 볼 베어링 · {}", row.size, MechKind::Bearing.standard());
            subtitle = format!(
                "d={} D={} B={} mm · 피치 지름 {} · 볼 {}개 Ø{} (도시용 근사)",
                fmt(row.d),
                fmt(row.od),
                fmt(row.b),
                fmt(row.pitch_dia()),
                row.ball_count(),
                fmt(row.ball_dia())
            );
            summary.push(format!("{} — {}", MechKind::Bearing.label(), MechKind::Bearing.standard()));
            summary.push(subtitle.clone());
            summary.push(format!(
                "개당 중량 ≈ {} kg (외형 체적 × 0.65 · 7.85 g/cm³ 근사) · 호칭 번호의 끝 두 자리 04 = 내경 20 mm",
                fmt_mass(mech_mass(MechKind::Bearing, None, Some(&row), None, None, 0.0))
            ));
            checks.push(KsCheck {
                id: "part",
                label: "치수",
                verdict: Verdict::Ok,
                message: format!(
                    "{} · {} 계열 · {} · d={} D={} B={} mm",
                    row.size,
                    row.series,
                    MechKind::Bearing.standard(),
                    fmt(row.d),
                    fmt(row.od),
                    fmt(row.b)
                ),
            });
            bearing = Some(row);
        }
        MechKind::Key => {
            let row = find_key(&inp.size)
                .ok_or_else(|| not_found(inp.kind, &normalize_mech_size(MechKind::Key, &inp.size), &mech_sizes(MechKind::Key)))?
                .clone();
            size_used = row.size.clone();
            let l = if inp.length > 0.0 { inp.length } else { default_key_length(&row) };
            if !l.is_finite() || l <= 0.0 || l > 2000.0 {
                return Err(format!("키 길이 L은(는) 0(자동) 또는 0보다 크고 2000 mm 이하여야 합니다 (입력: {})", show(l)));
            }
            length = l;
            title = format!("{}×{} 평행 키 · {}", row.b, row.h, MechKind::Key.standard());
            subtitle = format!(
                "적용 축 Ø{} 초과~{} 이하 · b×h×L = {}×{}×{} · 축 홈 t1={} · 허브 홈 t2={} · 권장 L {}~{}",
                fmt(row.d_min),
                fmt(row.d_max),
                fmt(row.b),
                fmt(row.h),
                fmt(l),
                fmt(row.t1),
                fmt(row.t2),
                fmt(row.l_min),
                fmt(row.l_max)
            );
            summary.push(format!("{} — {}", MechKind::Key.label(), MechKind::Key.standard()));
            summary.push(subtitle.clone());
            summary.push(format!(
                "개당 중량 ≈ {} kg (A형 둥근 끝: b·h·(L−0.215·b) · 7.85 g/cm³) · 키 홈 상면 틈 t1+t2−h = {} mm",
                fmt_mass(mech_mass(MechKind::Key, None, None, Some(&row), None, l)),
                fmt(row.t1 + row.t2 - row.h)
            ));
            if l < row.l_min - 1e-9 || l > row.l_max + 1e-9 {
                verdict = Verdict::Warn;
                checks.push(KsCheck {
                    id: "length",
                    label: "키 길이",
                    verdict: Verdict::Warn,
                    message: format!("L={} mm 는 이 호칭 권장 길이 {}~{} mm 밖입니다", fmt(l), fmt(row.l_min), fmt(row.l_max)),
                });
            }
            checks.insert(
                0,
                KsCheck {
                    id: "part",
                    label: "치수",
                    verdict: Verdict::Ok,
                    message: format!(
                        "{} · 축 Ø{}~{} · b={} h={} t1={} t2={} mm · L={} · {}",
                        row.size,
                        fmt(row.d_min),
                        fmt(row.d_max),
                        fmt(row.b),
                        fmt(row.h),
                        fmt(row.t1),
                        fmt(row.t2),
                        fmt(l),
                        MechKind::Key.standard()
                    ),
                },
            );
            keyway = Some(row);
        }
        MechKind::SnapRing => {
            let row = find_snapring(inp.ring_type, &inp.size)
                .ok_or_else(|| {
                    let sizes: Vec<&str> = snapring_sizes(inp.ring_type);
                    not_found(inp.kind, &normalize_mech_size(MechKind::SnapRing, &inp.size), &sizes)
                })?
                .clone();
            size_used = row.size.clone();
            let type_label = row.ring_type.label();
            title = format!("{} 리테이닝 링 ({}) · {}", row.size, type_label, MechKind::SnapRing.standard());
            subtitle = format!(
                "{} Ø{} · t={} · 자유 지름 d3={} · 홈 Ø{} 폭 {} · 러그 구멍 Ø{} · 끝면 거리 {}",
                type_label,
                fmt(row.d1),
                fmt(row.t),
                fmt(row.d3),
                fmt(row.groove_d),
                fmt(row.groove_w),
                fmt(row.d5),
                fmt(row.n)
            );
            summary.push(format!("{} — {}", MechKind::SnapRing.label(), MechKind::SnapRing.standard()));
            summary.push(subtitle.clone());
            summary.push(format!(
                "개당 중량 ≈ {} kg (링 띠 근사 · 7.85 g/cm³) · 링 폭 b≈{} · 러그 높이 a={}",
                fmt_mass(mech_mass(MechKind::SnapRing, None, None, None, Some(&row), 0.0)),
                fmt(row.b),
                fmt(row.a)
            ));
            checks.push(KsCheck {
                id: "part",
                label: "치수",
                verdict: Verdict::Ok,
                message: format!(
                    "{} · {} · d1={} t={} d3={} d2={} m={} d5={} · {}",
                    row.size,
                    type_label,
                    fmt(row.d1),
                    fmt(row.t),
                    fmt(row.d3),
                    fmt(row.groove_d),
                    fmt(row.groove_w),
                    fmt(row.d5),
                    MechKind::SnapRing.standard()
                ),
            });
            snapring = Some(row);
        }
    }
    let mass_kg = mech_mass(inp.kind, oring.as_ref(), bearing.as_ref(), keyway.as_ref(), snapring.as_ref(), length);
    let mut res = MechResult {
        input: MechInput {
            size: size_used.clone(),
            length,
            view: if inp.kind == MechKind::SnapRing { MechView::Front } else { inp.view },
            ..inp.clone()
        },
        title,
        subtitle,
        mass_kg,
        length,
        verdict,
        checks,
        summary,
        oring,
        bearing,
        keyway,
        snapring,
        drawing: KsDrawing::empty(),
    };
    res.drawing = super::drawing_mech::build_mech(&res);
    res.drawing = super::drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

impl ORing {
    /// Description of the series (P: dynamic + static; G: static).
    pub fn series_desc(&self) -> &'static str {
        match self.series.as_str() {
            "G" => "고정용(정적) G 계열",
            _ => "운동·고정용 P 계열",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// JSON parameters and result
// ---------------------------------------------------------------------------------------------

/// Parse the `ksparts` mechanical-element parameters (`category: mech`).
pub fn parse_mech_params(p: &Value) -> std::result::Result<MechInput, String> {
    let kind_s =
        str_param(p, &["kind", "part"]).ok_or_else(|| "`kind` (기계요소 종류)가 필요합니다 (예: oring, bearing, key, snapring)".to_string())?;
    let kind = MechKind::from_key(kind_s).ok_or_else(|| format!("알 수 없는 기계요소 종류 `{kind_s}`: oring, bearing, key, snapring"))?;
    let raw_size = str_param(p, &["size", "name", "call"]).map(str::trim).filter(|s| !s.is_empty());
    let mut ring_type = str_param(p, &["ringType", "ring_type", "ring"]).and_then(SnapRingType::from_key).unwrap_or_else(|| {
        match raw_size.map(|s| s.trim().to_ascii_uppercase()).as_deref() {
            Some(s) if s.starts_with('R') => SnapRingType::Bore,
            _ => SnapRingType::Shaft,
        }
    });
    if let Some(s) = raw_size
        && kind == MechKind::SnapRing
        && s.trim().to_ascii_uppercase().starts_with('R')
    {
        ring_type = SnapRingType::Bore;
    }
    let size = match raw_size {
        Some(s) => normalize_mech_size(kind, s),
        None => match kind {
            MechKind::SnapRing => default_snapring_size(ring_type).to_string(),
            _ => kind.default_size().to_string(),
        },
    };
    let service = match str_param(p, &["service", "condition"]) {
        None => ORingService::Static,
        Some(s) => ORingService::from_key(s).ok_or_else(|| format!("알 수 없는 O링 사용 조건 `{s}`: static, dynamic"))?,
    };
    let length = fopt(p, &["L", "length", "l"], "L")?.unwrap_or(0.0);
    let view = match str_param(p, &["view"]) {
        None => kind.default_view(),
        Some(v) => MechView::from_key(v).ok_or_else(|| format!("알 수 없는 보기 `{v}`: front, section, both"))?,
    };
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(MechInput { kind, size, ring_type, service, length, view, options, rotation_deg })
}

/// JSON info for one mechanical-element result (without `at`/handles).
pub(super) fn mech_json(res: &MechResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("category".into(), json!("mech"));
    m.insert("kind".into(), json!(res.input.kind.key()));
    m.insert("label".into(), json!(res.input.kind.label()));
    m.insert("standard".into(), json!(res.input.kind.standard()));
    m.insert("size".into(), json!(res.input.size));
    m.insert("view".into(), json!(res.input.view.key()));
    m.insert("L".into(), json!(res.length));
    m.insert("massKg".into(), json!(res.mass_kg));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    if let Some(r) = &res.oring {
        m.insert("series".into(), json!(r.series));
        m.insert("service".into(), json!(res.input.service.key()));
        m.insert("d1".into(), json!(r.d1));
        m.insert("cs".into(), json!(r.cs));
        m.insert("shaftD".into(), json!(r.d));
        m.insert("boreD".into(), json!(r.bore));
        m.insert("grooveWidth".into(), json!(r.groove_w));
        m.insert("grooveDepth".into(), json!(r.t_radial()));
        m.insert("grooveDepthPlane".into(), json!(r.t_plane));
    }
    if let Some(b) = &res.bearing {
        m.insert("series".into(), json!(b.series));
        m.insert("d".into(), json!(b.d));
        m.insert("D".into(), json!(b.od));
        m.insert("B".into(), json!(b.b));
        m.insert("pitchDia".into(), json!(b.pitch_dia()));
        m.insert("ballDia".into(), json!(b.ball_dia()));
        m.insert("ballCount".into(), json!(b.ball_count()));
    }
    if let Some(k) = &res.keyway {
        m.insert("shaftMin".into(), json!(k.d_min));
        m.insert("shaftMax".into(), json!(k.d_max));
        m.insert("b".into(), json!(k.b));
        m.insert("h".into(), json!(k.h));
        m.insert("t1".into(), json!(k.t1));
        m.insert("t2".into(), json!(k.t2));
        m.insert("lengthMin".into(), json!(k.l_min));
        m.insert("lengthMax".into(), json!(k.l_max));
    }
    if let Some(s) = &res.snapring {
        m.insert("ringType".into(), json!(s.ring_type.key()));
        m.insert("d1".into(), json!(s.d1));
        m.insert("t".into(), json!(s.t));
        m.insert("d3".into(), json!(s.d3));
        m.insert("a".into(), json!(s.a));
        m.insert("b".into(), json!(s.b));
        m.insert("d5".into(), json!(s.d5));
        m.insert("grooveD".into(), json!(s.groove_d));
        m.insert("grooveWidth".into(), json!(s.groove_w));
        m.insert("n".into(), json!(s.n));
    }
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
    fn mech_tables_have_expected_rows_and_all_sizes_lookup() {
        assert_eq!(orings().len(), 36, "P 25 + G 11");
        assert_eq!(bearings().len(), 33, "60/62/63 계열 각 11");
        assert_eq!(keyways().len(), 26);
        assert_eq!(snaprings().len(), 28, "축용 15 + 구멍용 13");
        assert_eq!(mech_sizes(MechKind::ORing).len(), 36);
        assert_eq!(snapring_sizes(SnapRingType::Shaft).len(), 15);
        assert_eq!(snapring_sizes(SnapRingType::Bore).len(), 13);
        for r in orings() {
            assert!(r.d1 > 0.0 && r.cs > 0.0 && r.bore > r.d && r.groove_w > r.cs && r.t_plane > 0.0 && r.t_plane < r.cs, "{}", r.size);
        }
        for b in bearings() {
            assert!(b.od > b.d && b.b > 0.0, "{}", b.size);
            assert!(b.ball_dia() > 0.0 && b.ball_count() >= 6);
        }
        for k in keyways() {
            assert!(k.d_max > k.d_min && k.b > 0.0 && k.h > 0.0 && k.t1 > 0.0 && k.t2 > 0.0, "{}", k.size);
            assert!(k.t1 + k.t2 > k.h - 1e-9, "{}: t1+t2 should not be below h", k.size);
            let l = default_key_length(k);
            assert!(l >= k.l_min && l <= k.l_max, "{}: default L {l}", k.size);
        }
        for s in snaprings() {
            assert!(s.d1 > 0.0 && s.t > 0.0 && s.a > s.b && s.d5 > 0.0 && s.groove_w > s.t * 0.9, "{}", s.size);
        }
        assert_eq!(find_oring("p-22a").unwrap().cs, 3.5);
        assert_eq!(find_bearing("6204").unwrap().od, 47.0);
        assert_eq!(find_key("8x7").unwrap().t1, 4.0);
        assert_eq!(find_snapring(SnapRingType::Bore, "25").unwrap().size, "R-25");
        assert_eq!(find_snapring(SnapRingType::Shaft, "S-20").unwrap().groove_d, 19.0);
    }
}
