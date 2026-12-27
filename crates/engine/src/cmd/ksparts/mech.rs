//! KS 기계요소 (4차 패치): O링·홈, 깊은 홈 볼 베어링, 평행 키·키홈, 리테이닝 링(스냅링).
//!
//! 내장 데이터(모두 `include_str!`, 런타임 네트워크 없음 — 출처는 `data/README.md`):
//! - `data/o_ring.tsv` — KS B 2805 O링 + KS B 2799 / JIS B 2401 홈 + SAE AS568 (AN). P 137 + G 56 + S 76 + AN 349 = 618행 (v5.4 전 호칭 확장).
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

/// O링·홈 TSV (P 137 + G 56 + S 76 + AN 349 = 618행).
pub const ORING_TSV: &str = include_str!("data/o_ring.tsv");
/// `o_ring.tsv` `series` value of a user-defined (custom) O-ring row.
pub const ORING_CUSTOM_SERIES: &str = "CUSTOM";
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

/// O링 계열 선택 — 팔레트의 `P | G | S | AN | 사용자 지정` 버튼.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ORingSeries {
    /// P 계열 (운동·고정용, KS B 2805 / JIS B 2401).
    P,
    /// G 계열 (고정용, KS B 2805 / JIS B 2401).
    G,
    /// S 계열 (축용·가는 선경, JIS B 2401).
    S,
    /// AN 계열 (SAE AS568A 인치 대시 번호, mm 환산).
    An,
    /// 사용자 지정 (d1·CS 직접 입력, 홈 자동 계산).
    Custom,
}

impl ORingSeries {
    /// Every series, in palette order.
    pub const ALL: [ORingSeries; 5] = [ORingSeries::P, ORingSeries::G, ORingSeries::S, ORingSeries::An, ORingSeries::Custom];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            ORingSeries::P => "p",
            ORingSeries::G => "g",
            ORingSeries::S => "s",
            ORingSeries::An => "an",
            ORingSeries::Custom => "custom",
        }
    }

    /// Parse a series key (`p`, `g`, `s`, `an`/`as568`, `custom`/`사용자 지정`).
    pub fn from_key(s: &str) -> Option<Self> {
        let k: String = s.trim().to_lowercase().chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect();
        Some(match k.as_str() {
            "p" | "p시리즈" | "p계열" | "seriesp" => ORingSeries::P,
            "g" | "g시리즈" | "g계열" | "seriesg" => ORingSeries::G,
            "s" | "s시리즈" | "s계열" | "seriess" => ORingSeries::S,
            "an" | "an시리즈" | "an계열" | "as568" | "as568a" | "as" | "saeas568" => ORingSeries::An,
            "custom" | "사용자지정" | "직접입력" | "user" | "수동" => ORingSeries::Custom,
            _ => return None,
        })
    }

    /// Row key in `o_ring.tsv` (`P` / `G` / `S` / `AN`); `None` for the custom mode.
    pub fn row_key(self) -> Option<&'static str> {
        match self {
            ORingSeries::P => Some("P"),
            ORingSeries::G => Some("G"),
            ORingSeries::S => Some("S"),
            ORingSeries::An => Some("AN"),
            ORingSeries::Custom => None,
        }
    }

    /// Series of a row's `series` column.
    pub fn from_row_series(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "P" => ORingSeries::P,
            "G" => ORingSeries::G,
            "S" => ORingSeries::S,
            "AN" | "AS568" | "AS568A" => ORingSeries::An,
            _ => ORingSeries::Custom,
        }
    }

    /// Series a call size belongs to (`p-22a` → P, `s-3` → S, `as568-006` / `an-006` → AN, `custom` → Custom).
    pub fn from_size(size: &str) -> Self {
        let k: String = size.trim().to_lowercase().chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect();
        if matches!(k.as_str(), "custom" | "사용자지정" | "직접입력" | "user") {
            return ORingSeries::Custom;
        }
        let t = normalize_plain(size);
        if t.starts_with("AS568") || t.starts_with("AN") || t.starts_with('-') || (t.len() == 3 && t.chars().all(|c| c.is_ascii_digit())) {
            ORingSeries::An
        } else if t.starts_with('S') && t.chars().nth(1).is_some_and(|c| c.is_ascii_digit() || c == '-') {
            ORingSeries::S
        } else if t.starts_with('G') && t.chars().nth(1).is_some_and(|c| c.is_ascii_digit() || c == '-') {
            ORingSeries::G
        } else {
            ORingSeries::P
        }
    }

    /// Display label / i18n key (`P`, `G`, `S`, `AN`, `Custom`).
    pub fn label(self) -> &'static str {
        match self {
            ORingSeries::P => "P",
            ORingSeries::G => "G",
            ORingSeries::S => "S",
            ORingSeries::An => "AN",
            ORingSeries::Custom => "Custom",
        }
    }

    /// Representative default call size of the series (empty for the custom mode).
    pub fn default_size(self) -> &'static str {
        match self {
            ORingSeries::P => "P-22A",
            ORingSeries::G => "G-25",
            ORingSeries::S => "S-3",
            ORingSeries::An => "AS568-006",
            ORingSeries::Custom => "",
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
    /// Series `P` (운동·고정용), `G` (고정용), `S` (가는 선경) or `AN` (SAE AS568); `CUSTOM` for a user-defined ring.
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

    /// Whether this row is a user-defined (custom) O-ring.
    pub fn is_custom(&self) -> bool {
        self.series == ORING_CUSTOM_SERIES
    }

    /// Series label of the row (`사용자 지정` for a custom row).
    pub fn series_label(&self) -> &'static str {
        match self.series.as_str() {
            "P" => "P",
            "G" => "G",
            "S" => "S",
            "AN" => "AN",
            _ => "사용자 지정",
        }
    }

    /// Standard cited for the row's series.
    pub fn standard(&self) -> &'static str {
        match self.series.as_str() {
            "S" => "KS B 2805 / JIS B 2401 S 계열",
            "AN" => "SAE AS568 (AS568A)",
            ORING_CUSTOM_SERIES => "KS B 2805 / KS B 2799 식 (oring 도구)",
            _ => MechKind::ORing.standard(),
        }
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

/// All embedded O-ring rows (P 137 + G 56 + S 76 + AN 349 = 618), parsed once.
pub fn orings() -> &'static [ORing] {
    static LIST: OnceLock<Vec<ORing>> = OnceLock::new();
    LIST.get_or_init(parse_orings)
}

/// O-ring rows of one standard series (P / G / S / AN), in table order.
pub fn oring_series_sizes(series: ORingSeries) -> Vec<&'static str> {
    let Some(key) = series.row_key() else { return Vec::new() };
    orings().iter().filter(|r| r.series == key).map(|r| r.size.as_str()).collect()
}

/// O-ring series of a table row.
pub fn oring_row_series(row: &ORing) -> ORingSeries {
    ORingSeries::from_row_series(&row.series)
}

/// Whether an O-ring row matches a spec-table search query.
///
/// The query is trimmed and case-insensitive. It matches the designation with hyphens, spaces and
/// dots ignored (`p22a` → `P-22A`, `as568110` → `AS568-110`), or — for a numeric query — a
/// substring of `d1`, `cs` or `bore` (`2.62`, `9.19`, `113`). An empty query matches every row.
pub fn oring_matches_query(row: &ORing, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let ql = q.to_lowercase();
    let squeeze = |s: &str| -> String { s.to_lowercase().chars().filter(|c| !matches!(c, '-' | ' ' | '_' | '.' | '×')).collect() };
    let compact = squeeze(&ql);
    if !compact.is_empty() && squeeze(&row.size).contains(&compact) {
        return true;
    }
    let qn = ql.replace(',', ".");
    if qn.chars().any(|c| c.is_ascii_digit()) && qn.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return [row.d1, row.cs, row.bore].iter().any(|v| fmt(*v).contains(&qn) || format!("{v:.3}").contains(&qn));
    }
    false
}

/// O-ring rows of the spec table filtered by series (`None` = 전체) and a search query, in table order.
pub fn oring_table_rows(series: Option<ORingSeries>, query: &str) -> Vec<&'static ORing> {
    orings().iter().filter(|r| series.is_none_or(|s| s.row_key() == Some(r.series.as_str()))).filter(|r| oring_matches_query(r, query)).collect()
}

/// ISO 3601-2 recommended diametral clearance (mm) — `mr-leeeee/oring` `clearance_for_diameter`:
/// D ≤ 100 → 0.10, 100 < D ≤ 200 → 0.15, D > 200 → 0.20.
pub fn oring_clearance(d: f64) -> f64 {
    if d <= 100.0 {
        0.10
    } else if d <= 200.0 {
        0.15
    } else {
        0.20
    }
}

/// A user-defined O-ring (`사용자 지정`): inner diameter d1 and cross-section CS in mm, compression
/// ratio 0.05..=0.45 (default 0.25) and the static/dynamic service.
///
/// Groove width and depth follow the user's `mr-leeeee/oring` selector (`o_ring_selector.py`):
/// `groove_w = CS + 2·wall_clearance` (static 0.05 / dynamic 0.10 mm per side) and
/// `groove_depth = CS·(1 − compression)`. The groove root (shaft reference) is the inner diameter
/// `d = d1`, and the bore reference is the compressed outer diameter `d1 + 2·CS·(1 − compression)`.
pub fn custom_oring(d1: f64, cs: f64, compression: f64, service: ORingService) -> Result<ORing, String> {
    if !d1.is_finite() || d1 <= 0.0 {
        return Err(format!("사용자 지정 O링 내경 d1은(는) 0보다 커야 합니다 (입력: {})", show(d1)));
    }
    if !cs.is_finite() || cs <= 0.0 {
        return Err(format!("사용자 지정 O링 단면 CS은(는) 0보다 커야 합니다 (입력: {})", show(cs)));
    }
    if !compression.is_finite() || !(0.05..=0.45).contains(&compression) {
        return Err(format!("사용자 지정 O링 압축률은 0.05~0.45 (5~45 %) 범위여야 합니다 (입력: {})", show(compression)));
    }
    let groove_w = cs + 2.0 * service.wall_clearance();
    let depth = cs * (1.0 - compression);
    Ok(ORing {
        size: format!("Ø{}×{}", fmt(d1), fmt(cs)),
        series: ORING_CUSTOM_SERIES.to_string(),
        d1,
        cs,
        d: d1,
        bore: d1 + 2.0 * depth,
        groove_w,
        t_plane: depth,
    })
}

/// Whether a `size` string asks for the custom O-ring mode (`custom`, `사용자 지정`, `직접 입력`).
fn is_custom_oring_size(s: &str) -> bool {
    let k: String = s.trim().to_lowercase().chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect();
    matches!(k.as_str(), "custom" | "사용자지정" | "직접입력" | "user")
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

/// Normalise a call size for `kind` (`p-22a` → `P-22A`, `s3` → `S-3`, `an-006` → `AS568-006`,
/// `8x7` → `8×7`, `20`+shaft → `S-20`).
pub fn normalize_mech_size(kind: MechKind, s: &str) -> String {
    let t = normalize_plain(s);
    match kind {
        MechKind::ORing => resolve_oring_size(&t).map(|r| r.size.clone()).unwrap_or(t),
        MechKind::Key => t,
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

/// Look up an O-ring row. Aliases accepted: `S3` → `S-3`, `P22A` → `P-22A`, `G25` → `G-25`,
/// `AN-006` / `AS568A-006` / `-006` / `006` → `AS568-006`.
pub fn find_oring(size: &str) -> Option<&'static ORing> {
    resolve_oring_size(&normalize_plain(size))
}

fn resolve_oring_size(t: &str) -> Option<&'static ORing> {
    if let Some(row) = orings().iter().find(|r| r.size == t) {
        return Some(row);
    }
    let alias = oring_size_alias(t)?;
    orings().iter().find(|r| r.size == alias)
}

fn oring_size_alias(t: &str) -> Option<String> {
    let compact: String = t.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    for prefix in ["AS568A", "AS568", "AN"] {
        if let Some(rest) = compact.strip_prefix(prefix)
            && !rest.is_empty()
            && rest.len() <= 3
            && rest.chars().all(|c| c.is_ascii_digit())
        {
            return Some(format!("AS568-{rest:0>3}"));
        }
    }
    if let Some(rest) = t.strip_prefix('-')
        && (2..=3).contains(&rest.len())
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return Some(format!("AS568-{rest:0>3}"));
    }
    if (2..=3).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("AS568-{t:0>3}"));
    }
    let mut ch = t.chars();
    if let Some(first) = ch.next()
        && matches!(first, 'P' | 'G' | 'S')
    {
        let rest: String = ch.collect();
        if rest.starts_with(|c: char| c.is_ascii_digit()) && !rest.contains('-') {
            return Some(format!("{first}-{rest}"));
        }
    }
    None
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
    /// O-ring series selector (P / G / S / AN / custom); ignored for the other kinds.
    pub oring_series: ORingSeries,
    /// Custom O-ring inner diameter d1 (mm).
    pub oring_d1: f64,
    /// Custom O-ring cross-section CS (mm).
    pub oring_cs: f64,
    /// Custom O-ring compression ratio (0.05..=0.45, default 0.25).
    pub oring_compression: f64,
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
            let custom = inp.oring_series == ORingSeries::Custom || is_custom_oring_size(&inp.size);
            let row = if custom {
                custom_oring(inp.oring_d1, inp.oring_cs, inp.oring_compression, inp.service)?
            } else {
                find_oring(&inp.size)
                    .ok_or_else(|| not_found(inp.kind, &normalize_mech_size(MechKind::ORing, &inp.size), &mech_sizes(MechKind::ORing)))?
                    .clone()
            };
            size_used = row.size.clone();
            let service = inp.service;
            let wall = service.wall_clearance();
            let rule_w = row.cs + 2.0 * wall;
            let rule_h = row.cs * (1.0 - 0.25);
            let series_label = row.series_label();
            let standard = row.standard();
            if custom {
                let comp = inp.oring_compression;
                let squeeze = comp * 100.0;
                let clearance = oring_clearance(row.d1);
                title = format!("사용자 지정 O링 {} · {}", row.size, standard);
                subtitle = format!(
                    "d1={} CS={} · 홈 폭 {} × 깊이 {} · 축 Ø{} / 구멍 Ø{} · 압축률 {} % · {}",
                    fmt(row.d1),
                    fmt(row.cs),
                    fmt(row.groove_w),
                    fmt(row.t_plane),
                    fmt(row.d),
                    fmt(row.bore),
                    fmt(squeeze),
                    service.label()
                );
                summary.push(format!("{} — {}", MechKind::ORing.label(), standard));
                summary.push(subtitle.clone());
                summary.push(format!(
                    "홈 자동 계산(oring 도구 식): 폭 = CS + 2·벽 여유({} mm/쪽) = {} · 깊이 = CS·(1−{}) = {} · 압축률 {} % (권장 20~30 %)",
                    fmt(wall),
                    fmt(row.groove_w),
                    fmt(comp),
                    fmt(row.t_plane),
                    fmt(squeeze)
                ));
                summary.push(format!(
                    "기준 지름: 축(홈 바닥) Ø{} = d1 · 구멍 Ø{} = d1 + 2·깊이 (압축 후 외경) · ISO 3601-2 틈새 {} mm 반영 권장 구멍 Ø{}",
                    fmt(row.d),
                    fmt(row.bore),
                    fmt(clearance),
                    fmt(row.bore + clearance)
                ));
                checks.push(KsCheck {
                    id: "part",
                    label: "치수",
                    verdict: Verdict::Ok,
                    message: format!(
                        "사용자 지정 · Ø{}×{} · 홈 {}×{} · 축 Ø{} / 구멍 Ø{} · 압축률 {} % · {}",
                        fmt(row.d1),
                        fmt(row.cs),
                        fmt(row.groove_w),
                        fmt(row.t_plane),
                        fmt(row.d),
                        fmt(row.bore),
                        fmt(squeeze),
                        service.label()
                    ),
                });
                checks.push(KsCheck {
                    id: "clearance",
                    label: "홈 여유",
                    verdict: Verdict::Ok,
                    message: format!(
                        "{}: 벽 여유 {} mm/쪽 · 홈 폭 {} · 깊이 {} · 압축률 {} %",
                        service.label(),
                        fmt(wall),
                        fmt(rule_w),
                        fmt(row.t_plane),
                        fmt(squeeze)
                    ),
                });
                if !(0.20..=0.30).contains(&comp) {
                    verdict = Verdict::Warn;
                    checks.push(KsCheck {
                        id: "compression",
                        label: "압축률",
                        verdict: Verdict::Warn,
                        message: format!("압축률 {} % 는 oring 도구 권장 20~30 % 밖입니다", fmt(squeeze)),
                    });
                }
            } else {
                title = format!("{} O링 · {}", row.size, standard);
                subtitle = format!(
                    "d1={} CS={} · 홈 폭 {} · 원통 깊이 {} · 평면 깊이 {} · {}",
                    fmt(row.d1),
                    fmt(row.cs),
                    fmt(row.groove_w),
                    fmt(row.t_radial()),
                    fmt(row.t_plane),
                    service.label()
                );
                summary.push(format!("{} — {}", MechKind::ORing.label(), standard));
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
                        series_label,
                        row.series_desc(),
                        standard,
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
            }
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
    res.drawing = super::drawing_mech::build_mech(&res)?;
    res.drawing = super::drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

impl ORing {
    /// Description of the series (P: dynamic + static; G: static; S: thin section; AN: AS568).
    pub fn series_desc(&self) -> &'static str {
        match self.series.as_str() {
            "G" => "고정용(정적) G 계열",
            "S" => "축용·가는 선경 S 계열 (JIS B 2401)",
            "AN" => "인치계열 미국 항공우주 규격 AN (SAE AS568)",
            ORING_CUSTOM_SERIES => "사용자 지정 (d1·CS 직접 입력, 홈 자동 계산)",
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
    // O-ring series selector (P / G / S / AN / custom) and the custom d1 · CS · compression.
    let oring_series = if kind == MechKind::ORing {
        match str_param(p, &["oringSeries", "oring_series", "series"]) {
            Some(s) => ORingSeries::from_key(s).ok_or_else(|| format!("알 수 없는 O링 계열 `{s}`: p, g, s, an (as568), custom (사용자 지정)"))?,
            None => raw_size.map_or(ORingSeries::P, ORingSeries::from_size),
        }
    } else {
        ORingSeries::P
    };
    let size = if kind == MechKind::ORing && oring_series == ORingSeries::Custom {
        "CUSTOM".to_string()
    } else {
        match raw_size {
            Some(s) => normalize_mech_size(kind, s),
            None => match kind {
                MechKind::SnapRing => default_snapring_size(ring_type).to_string(),
                _ => kind.default_size().to_string(),
            },
        }
    };
    let oring_d1 = fopt(p, &["d1", "ID", "inner"], "d1")?.unwrap_or(0.0);
    let oring_cs = fopt(p, &["cs", "CS", "crossSection", "cross_section"], "cs")?.unwrap_or(0.0);
    let oring_compression = fopt(p, &["compression", "squeeze", "ratio"], "compression")?.unwrap_or(0.25);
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
    Ok(MechInput { kind, size, ring_type, service, oring_series, oring_d1, oring_cs, oring_compression, length, view, options, rotation_deg })
}

/// JSON info for one mechanical-element result (without `at`/handles).
pub(super) fn mech_json(res: &MechResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("category".into(), json!("mech"));
    m.insert("kind".into(), json!(res.input.kind.key()));
    m.insert("label".into(), json!(res.input.kind.label()));
    let standard = res.oring.as_ref().map(|r| r.standard()).unwrap_or_else(|| res.input.kind.standard());
    m.insert("standard".into(), json!(standard));
    m.insert("size".into(), json!(res.input.size));
    m.insert("view".into(), json!(res.input.view.key()));
    m.insert("L".into(), json!(res.length));
    m.insert("massKg".into(), json!(res.mass_kg));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    if let Some(r) = &res.oring {
        m.insert("series".into(), json!(r.series));
        m.insert("oringSeries".into(), json!(ORingSeries::from_row_series(&r.series).key()));
        m.insert("service".into(), json!(res.input.service.key()));
        m.insert("d1".into(), json!(r.d1));
        m.insert("cs".into(), json!(r.cs));
        m.insert("shaftD".into(), json!(r.d));
        m.insert("boreD".into(), json!(r.bore));
        m.insert("grooveWidth".into(), json!(r.groove_w));
        m.insert("grooveDepth".into(), json!(r.t_radial()));
        m.insert("grooveDepthPlane".into(), json!(r.t_plane));
        if r.is_custom() {
            m.insert("custom".into(), json!(true));
            m.insert("compression".into(), json!(res.input.oring_compression));
            m.insert("squeezePercent".into(), json!(res.input.oring_compression * 100.0));
            m.insert("clearance".into(), json!(oring_clearance(r.d1)));
        }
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
        assert_eq!(orings().len(), 618, "P 137 + G 56 + S 76 + AN 349");
        assert_eq!(bearings().len(), 33, "60/62/63 계열 각 11");
        assert_eq!(keyways().len(), 26);
        assert_eq!(snaprings().len(), 28, "축용 15 + 구멍용 13");
        assert_eq!(mech_sizes(MechKind::ORing).len(), 618);
        assert_eq!(oring_series_sizes(ORingSeries::P).len(), 137);
        assert_eq!(oring_series_sizes(ORingSeries::G).len(), 56);
        assert_eq!(oring_series_sizes(ORingSeries::S).len(), 76);
        assert_eq!(oring_series_sizes(ORingSeries::An).len(), 349);
        assert!(oring_series_sizes(ORingSeries::Custom).is_empty());
        assert_eq!(oring_series_sizes(ORingSeries::P).first().copied(), Some("P-3"));
        assert_eq!(oring_series_sizes(ORingSeries::P).last().copied(), Some("P-400"));
        assert_eq!(oring_series_sizes(ORingSeries::G).first().copied(), Some("G-25"));
        assert_eq!(oring_series_sizes(ORingSeries::G).last().copied(), Some("G-300"));
        assert_eq!(oring_series_sizes(ORingSeries::S).first().copied(), Some("S-3"));
        assert_eq!(oring_series_sizes(ORingSeries::S).last().copied(), Some("S-200"));
        assert_eq!(oring_series_sizes(ORingSeries::An).first().copied(), Some("AS568-001"));
        assert_eq!(oring_series_sizes(ORingSeries::An).last().copied(), Some("AS568-475"));
        for s in ORingSeries::ALL {
            if let Some(size) = s.row_key().map(|_| s.default_size()) {
                assert!(oring_series_sizes(s).contains(&size), "{} default {size}", s.label());
            }
        }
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

    #[test]
    fn oring_series_aliases_and_custom_groove_formula() {
        // Series parsing and aliases: S3 → S-3, P22A → P-22A, AN/AS568/-006/006 → AS568-006.
        assert_eq!(ORingSeries::from_key("AN").unwrap(), ORingSeries::An);
        assert_eq!(ORingSeries::from_key("as568").unwrap(), ORingSeries::An);
        assert_eq!(ORingSeries::from_key("사용자 지정").unwrap(), ORingSeries::Custom);
        assert_eq!(ORingSeries::from_size("s-3"), ORingSeries::S);
        assert_eq!(ORingSeries::from_size("AS568-210"), ORingSeries::An);
        assert_eq!(ORingSeries::from_size("G-25"), ORingSeries::G);
        assert_eq!(ORingSeries::from_size("P-22A"), ORingSeries::P);
        assert_eq!(ORingSeries::from_size("custom"), ORingSeries::Custom);
        assert_eq!(find_oring("S3").unwrap().size, "S-3");
        assert_eq!(find_oring("P22A").unwrap().size, "P-22A");
        assert_eq!(find_oring("G25").unwrap().size, "G-25");
        for alias in ["AS568-006", "AS568A-006", "AN-006", "AN006", "-006", "006"] {
            assert_eq!(find_oring(alias).unwrap().size, "AS568-006", "{alias}");
        }
        // Verified standard dimensions (JIS B 2401 S series / SAE AS568A).
        let s3 = find_oring("S-3").unwrap();
        assert!((s3.d1 - 2.5).abs() < 1e-9 && (s3.cs - 1.5).abs() < 1e-9);
        let s100 = find_oring("S-100").unwrap();
        assert!((s100.d1 - 99.5).abs() < 1e-9 && (s100.cs - 2.0).abs() < 1e-9);
        let an006 = find_oring("AS568-006").unwrap();
        assert!((an006.d1 - 2.90).abs() < 1e-9 && (an006.cs - 1.78).abs() < 1e-9);
        let an110 = find_oring("AS568-110").unwrap();
        assert!((an110.d1 - 9.19).abs() < 1e-9 && (an110.cs - 2.62).abs() < 1e-9);
        let an210 = find_oring("AS568-210").unwrap();
        assert!((an210.d1 - 18.64).abs() < 1e-9 && (an210.cs - 3.53).abs() < 1e-9);
        let an228 = find_oring("AS568-228").unwrap();
        assert!((an228.d1 - 56.74).abs() < 1e-9 && (an228.cs - 3.53).abs() < 1e-9);
        let an425 = find_oring("AS568-425").unwrap();
        assert!((an425.d1 - 113.67).abs() < 1e-9 && (an425.cs - 6.99).abs() < 1e-9);

        // Custom groove formula (mr-leeeee/oring): w = CS + 2·wall, depth = CS·(1 − compression).
        let r = custom_oring(21.7, 3.5, 0.25, ORingService::Static).unwrap();
        assert!(r.is_custom() && r.series_label() == "사용자 지정");
        assert!((r.groove_w - 3.6).abs() < 1e-9, "static wall 0.05/side → 3.5 + 0.1");
        assert!((r.t_plane - 2.625).abs() < 1e-9, "3.5 × (1 − 0.25)");
        assert!((r.t_radial() - 2.625).abs() < 1e-9);
        assert!((r.d - 21.7).abs() < 1e-9 && (r.bore - 26.95).abs() < 1e-9);
        let dyn_r = custom_oring(21.7, 3.5, 0.25, ORingService::Dynamic).unwrap();
        assert!((dyn_r.groove_w - 3.7).abs() < 1e-9, "dynamic wall 0.10/side → 3.5 + 0.2");
        let c30 = custom_oring(10.0, 2.0, 0.30, ORingService::Static).unwrap();
        assert!((c30.t_plane - 1.4).abs() < 1e-9 && (c30.bore - 12.8).abs() < 1e-9);
        // Validation: d1 > 0, CS > 0, compression 0.05..=0.45.
        assert!(custom_oring(0.0, 3.5, 0.25, ORingService::Static).is_err());
        assert!(custom_oring(-1.0, 3.5, 0.25, ORingService::Static).is_err());
        assert!(custom_oring(21.7, 0.0, 0.25, ORingService::Static).is_err());
        assert!(custom_oring(21.7, 3.5, 0.049, ORingService::Static).is_err());
        assert!(custom_oring(21.7, 3.5, 0.451, ORingService::Static).is_err());
        assert!(custom_oring(21.7, 3.5, f64::NAN, ORingService::Static).is_err());
        assert!(custom_oring(21.7, 3.5, 0.05, ORingService::Static).is_ok());
        assert!(custom_oring(21.7, 3.5, 0.45, ORingService::Static).is_ok());
        assert_eq!(oring_clearance(100.0), 0.10);
        assert_eq!(oring_clearance(150.0), 0.15);
        assert_eq!(oring_clearance(250.0), 0.20);
    }

    #[test]
    fn oring_full_v54_rows_values_and_formula_groove() {
        // v5.4 전 호칭 확장 — JIS B 2401 / AS568 대조값.
        let p13 = find_oring("P-13").unwrap();
        assert!((p13.d1 - 12.8).abs() < 1e-9 && (p13.cs - 2.4).abs() < 1e-9, "P-13");
        let p224 = find_oring("P22.4").unwrap();
        assert_eq!(p224.size, "P-22.4");
        assert!((p224.d1 - 22.1).abs() < 1e-9 && (p224.cs - 3.5).abs() < 1e-9);
        let p400 = find_oring("P-400").unwrap();
        assert!((p400.d1 - 399.5).abs() < 1e-9 && (p400.cs - 8.4).abs() < 1e-9);
        let g275 = find_oring("G-275").unwrap();
        assert!((g275.d1 - 274.3).abs() < 1e-9 && (g275.cs - 5.7).abs() < 1e-9);
        let s112 = find_oring("S11.2").unwrap();
        assert_eq!(s112.size, "S-11.2");
        assert!((s112.d1 - 10.7).abs() < 1e-9 && (s112.cs - 1.5).abs() < 1e-9);
        let s200 = find_oring("S-200").unwrap();
        assert!((s200.d1 - 199.5).abs() < 1e-9 && (s200.cs - 2.0).abs() < 1e-9);
        // AS568 -001..-003 have smaller cross-sections; -390/-456 use the exact inch×25.4 mm value.
        let an001 = find_oring("AS568-001").unwrap();
        assert!((an001.d1 - 0.74).abs() < 1e-9 && (an001.cs - 1.02).abs() < 1e-9);
        let an003 = find_oring("AS568-003").unwrap();
        assert!((an003.d1 - 1.42).abs() < 1e-9 && (an003.cs - 1.52).abs() < 1e-9);
        let an390 = find_oring("AS568-390").unwrap();
        assert!((an390.d1 - 532.26).abs() < 1e-9 && (an390.cs - 5.33).abs() < 1e-9);
        let an456 = find_oring("AS568-456").unwrap();
        assert!((an456.d1 - 342.27).abs() < 1e-9 && (an456.cs - 6.99).abs() < 1e-9);
        // Newly added rows use the mr-leeeee/oring static formula (wall 0.05/side, compression 25 %).
        for size in ["P-13", "P-325", "G-275", "S-155", "AS568-001", "AS568-390", "AS568-475"] {
            let r = find_oring(size).unwrap();
            assert!((r.d - r.d1).abs() < 1e-9, "{size}: d = d1");
            assert!((r.groove_w - (r.cs + 0.1)).abs() < 1e-3, "{size}: groove_w = cs + 0.1");
            assert!((r.t_plane - 0.75 * r.cs).abs() < 1e-3, "{size}: t_plane = 0.75·cs");
            assert!((r.bore - (r.d1 + 1.5 * r.cs)).abs() < 1e-3, "{size}: bore = d1 + 1.5·cs");
        }
        // The original 36 P/G rows keep their standard groove table values untouched.
        let p3 = find_oring("P-3").unwrap();
        assert_eq!((p3.d, p3.bore, p3.groove_w, p3.t_plane), (3.0, 6.0, 2.5, 1.4));
        let g200 = find_oring("G-200").unwrap();
        assert_eq!((g200.d, g200.bore, g200.groove_w, g200.t_plane), (200.0, 210.0, 7.5, 4.6));
    }

    #[test]
    fn oring_spec_table_filter_and_search() {
        // 전체 / 계열 필터.
        assert_eq!(oring_table_rows(None, "").len(), 618);
        assert_eq!(oring_table_rows(Some(ORingSeries::P), "").len(), 137);
        assert_eq!(oring_table_rows(Some(ORingSeries::G), "").len(), 56);
        assert_eq!(oring_table_rows(Some(ORingSeries::S), "").len(), 76);
        assert_eq!(oring_table_rows(Some(ORingSeries::An), "").len(), 349);
        assert!(oring_table_rows(Some(ORingSeries::Custom), "").is_empty());
        // 호칭 검색 (하이픈·대소문자 무시) 및 숫자 검색 (d1 / cs / bore).
        let hits: Vec<&str> = oring_table_rows(None, "as568110").iter().map(|r| r.size.as_str()).collect();
        assert!(hits.contains(&"AS568-110"), "{hits:?}");
        let hits = oring_table_rows(Some(ORingSeries::G), "g250");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].size, "G-250");
        let hits = oring_table_rows(Some(ORingSeries::G), "g-25");
        assert!(hits.iter().any(|r| r.size == "G-25"));
        let hits = oring_table_rows(None, "p22.4");
        assert!(hits.iter().any(|r| r.size == "P-22.4"));
        let hits = oring_table_rows(Some(ORingSeries::An), "9.19");
        assert!(hits.iter().any(|r| r.size == "AS568-110"), "d1 9.19");
        let hits = oring_table_rows(None, "1.02");
        assert!(hits.iter().any(|r| r.size == "AS568-001"), "cs 1.02");
        let hits = oring_table_rows(None, "247.32");
        assert!(hits.iter().any(|r| r.size == "AS568-178"), "d1 247.32");
        assert!(oring_table_rows(None, "zzz").is_empty());
        assert!(oring_matches_query(find_oring("P-22A").unwrap(), ""));
    }

    #[test]
    fn custom_oring_compute_summary_and_compression_warning() {
        let inp = MechInput {
            kind: MechKind::ORing,
            size: "CUSTOM".into(),
            ring_type: SnapRingType::Shaft,
            service: ORingService::Static,
            oring_series: ORingSeries::Custom,
            oring_d1: 21.7,
            oring_cs: 3.5,
            oring_compression: 0.25,
            length: 0.0,
            view: MechView::Section,
            options: DrawOptions::default(),
            rotation_deg: 0.0,
        };
        let res = compute_mech(&inp).unwrap();
        assert_eq!(res.verdict, Verdict::Ok);
        assert!(res.title.contains("사용자 지정"), "{}", res.title);
        let r = res.oring.clone().unwrap();
        assert!(r.is_custom());
        assert!(res.summary.iter().any(|s| s.contains("3.6") && s.contains("2.625")), "{:?}", res.summary);
        assert!(res.summary.iter().any(|s| s.contains("25 %")), "{:?}", res.summary);
        assert!(res.summary.iter().any(|s| s.contains("축") && s.contains("구멍")), "{:?}", res.summary);
        assert!(!res.drawing.outline.is_empty());
        // Compression outside the recommended 20~30 % warns but still draws.
        let mut wide = inp.clone();
        wide.oring_compression = 0.40;
        let w = compute_mech(&wide).unwrap();
        assert_eq!(w.verdict, Verdict::Warn);
        assert!(w.checks.iter().any(|c| c.id == "compression"));
        // Invalid custom input is refused.
        let mut bad = inp.clone();
        bad.oring_d1 = 0.0;
        assert!(compute_mech(&bad).is_err());
        bad = inp.clone();
        bad.oring_cs = 0.0;
        assert!(compute_mech(&bad).is_err());
        bad = inp.clone();
        bad.oring_compression = 0.9;
        assert!(compute_mech(&bad).is_err());
    }

    #[test]
    fn parse_mech_params_reads_series_and_custom_fields() {
        // Custom O-ring through JSON parameters (palette params shape).
        let inp = parse_mech_params(&json!({
            "kind": "oring", "oringSeries": "custom", "size": "CUSTOM",
            "d1": 21.7, "cs": 3.5, "compression": 0.25, "service": "static"
        }))
        .unwrap();
        assert_eq!(inp.oring_series, ORingSeries::Custom);
        assert_eq!(inp.oring_d1, 21.7);
        assert_eq!(inp.oring_cs, 3.5);
        assert_eq!(inp.oring_compression, 0.25);
        let res = compute_mech(&inp).unwrap();
        let r = res.oring.clone().unwrap();
        assert!(r.is_custom());
        assert!((r.groove_w - 3.6).abs() < 1e-9 && (r.t_plane - 2.625).abs() < 1e-9);
        // Default compression 0.25 when omitted.
        let inp2 = parse_mech_params(&json!({ "kind": "oring", "series": "custom", "d1": 10.0, "cs": 2.0 })).unwrap();
        assert_eq!(inp2.oring_compression, 0.25);
        // Standard series rows through aliases: AN-210 → AS568-210, S3 → S-3.
        let an = parse_mech_params(&json!({ "kind": "oring", "size": "AN-210" })).unwrap();
        assert_eq!(an.oring_series, ORingSeries::An);
        assert_eq!(an.size, "AS568-210");
        let an_res = compute_mech(&an).unwrap();
        assert_eq!(an_res.oring.unwrap().series, "AN");
        let s3 = parse_mech_params(&json!({ "kind": "oring", "size": "S3" })).unwrap();
        assert_eq!(s3.oring_series, ORingSeries::S);
        assert_eq!(s3.size, "S-3");
        let s_res = compute_mech(&s3).unwrap();
        assert_eq!(s_res.verdict, Verdict::Ok);
        // Unknown series key is refused.
        assert!(parse_mech_params(&json!({ "kind": "oring", "series": "zzz", "size": "P-22A" })).is_err());
    }
}
