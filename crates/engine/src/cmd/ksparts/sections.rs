//! KS 강재 단면 6종: L형강(등변·부등변 ㄱ형강), ㄷ형강(찬넬), 평철(FB), 각관(각형 강관) — 2차 패치 —
//! 와 원형 강관(SPP·STK), 환봉·육각봉 — 3차 패치 —.
//!
//! 내장 데이터(모두 `include_str!`, 런타임 네트워크 없음 — 출처는 `data/README.md`):
//! - `data/angles.tsv`: KS D 3502 / JIS G 3192 ㄱ형강 53종(등변 40 + 부등변 13).
//! - `data/channel.tsv`: KS D 3502 / JIS G 3192 경사두께 ㄷ형강 16종.
//! - `data/flatbar.tsv`: KS D 3052 / JIS G 3194 평철 125종(표준 예시 + 국내 유통 치수).
//! - `data/tube.tsv`: KS D 3568 / JIS G 3466 각형 강관 77종(정사각 45 + 직사각 32).
//! - `data/pipe.tsv`: KS D 3507 SPP(15A~300A) 17종 + KS D 3566 STK/SGT(21.7~318.5) 53종.
//! - `data/roundbar.tsv`: KS D 3051 환봉(Ø6~Ø200) 51종 + 육각봉(대변 6~70) 35종.
//!
//! 평철은 표의 호칭 대신 `b`(폭)·`t`(두께)를 직접 받아 사용자 치수로도 만들 수 있다
//! (JIS G 3194 정의: 폭 500 mm 이하, 두께 100 mm 이하).
//!
//! 모든 계산은 순수 함수 [`compute_section`] 이고, 도면 지오메트리는 `drawing::build_section` 이 만든다.

use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::{BeamView, DrawOptions, KsCheck, KsDrawing, Verdict, draw_options_params, fmt, fopt, opt_f, show, str_param};

/// KS D 3502 / JIS G 3192 ㄱ형강 TSV (53행).
pub const ANGLES_TSV: &str = include_str!("data/angles.tsv");
/// KS D 3502 / JIS G 3192 경사두께 ㄷ형강 TSV (16행).
pub const CHANNEL_TSV: &str = include_str!("data/channel.tsv");
/// KS D 3052 / JIS G 3194 평철 TSV (125행).
pub const FLATBAR_TSV: &str = include_str!("data/flatbar.tsv");
/// KS D 3568 / JIS G 3466 각형 강관 TSV (77행).
pub const TUBE_TSV: &str = include_str!("data/tube.tsv");
/// KS D 3507 SPP + KS D 3566 STK/SGT 원형 강관 TSV (17 + 53행).
pub const PIPE_TSV: &str = include_str!("data/pipe.tsv");
/// KS D 3051 환봉 + 육각봉 TSV (51 + 35행).
pub const ROUNDBAR_TSV: &str = include_str!("data/roundbar.tsv");

/// 사용자 평철 폭 상한 (mm) — JIS G 3194 정의(폭 500 mm 이하).
pub const FLATBAR_MAX_B: f64 = 500.0;
/// 사용자 평철 두께 상한 (mm) — JIS G 3194 정의(두께 100 mm 이하).
pub const FLATBAR_MAX_T: f64 = 100.0;

// ---------------------------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------------------------

/// The steel-section families: four added in the 2nd patch, pipe and round/hex bar in the 3rd.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionCategory {
    /// L형강 / ㄱ형강 (angles, KS D 3502).
    Angle,
    /// ㄷ형강 / 찬넬 (channels, KS D 3502).
    Channel,
    /// 평철 / 평강 (flat bars, KS D 3052).
    FlatBar,
    /// 각관 / 각형 강관 (hollow structural sections, KS D 3568).
    Tube,
    /// 원형 강관 (SPP KS D 3507 / STK·SGT KS D 3566).
    Pipe,
    /// 환봉·육각봉 (round / hex bars, KS D 3051).
    RoundBar,
}

impl SectionCategory {
    /// Every section family, in strip order.
    pub const ALL: [SectionCategory; 6] = [
        SectionCategory::Angle,
        SectionCategory::Channel,
        SectionCategory::FlatBar,
        SectionCategory::Tube,
        SectionCategory::Pipe,
        SectionCategory::RoundBar,
    ];

    /// JSON `category` key.
    pub fn key(self) -> &'static str {
        match self {
            SectionCategory::Angle => "angle",
            SectionCategory::Channel => "channel",
            SectionCategory::FlatBar => "flatbar",
            SectionCategory::Tube => "tube",
            SectionCategory::Pipe => "pipe",
            SectionCategory::RoundBar => "roundbar",
        }
    }

    /// Parse a category key (Korean aliases and shape symbols accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k: String = s.trim().to_lowercase().chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect();
        Some(match k.as_str() {
            "angle" | "l" | "l형강" | "ㄱ형강" | "ㄱ" | "ㄱ형강(l)" | "langles" => SectionCategory::Angle,
            "channel" | "ㄷ형강" | "ㄷ" | "찬넬" | "채널" | "chan" | "[" | "c채널" => SectionCategory::Channel,
            "flatbar" | "fb" | "평철" | "평강" | "플랫바" | "flat" | "flatsteelbar" => SectionCategory::FlatBar,
            "tube" | "각관" | "각형강관" | "각파이프" | "사각관" | "사각파이프" | "shs" | "rhs" | "hollow" => SectionCategory::Tube,
            "pipe" | "원형강관" | "원관" | "원형파이프" | "강관" | "파이프" | "steelpipe" | "roundpipe" => SectionCategory::Pipe,
            "roundbar" | "round" | "환봉" | "원형봉" | "원형강" | "라운드바" | "육각봉" | "육각강" | "hexbar" | "hex" | "봉강" => {
                SectionCategory::RoundBar
            }
            _ => return None,
        })
    }

    /// Korean label used in titles and summaries.
    pub fn label(self) -> &'static str {
        match self {
            SectionCategory::Angle => "L형강",
            SectionCategory::Channel => "ㄷ형강",
            SectionCategory::FlatBar => "평철",
            SectionCategory::Tube => "각관",
            SectionCategory::Pipe => "원형 강관",
            SectionCategory::RoundBar => "환봉",
        }
    }

    /// Dimension standard cited in the title and data summary.
    pub fn standard(self) -> &'static str {
        match self {
            SectionCategory::Angle | SectionCategory::Channel => "KS D 3502",
            SectionCategory::FlatBar => "KS D 3052",
            SectionCategory::Tube => "KS D 3568",
            SectionCategory::Pipe => "KS D 3507 / KS D 3566",
            SectionCategory::RoundBar => "KS D 3051",
        }
    }
}

/// 원형 강관 계열: 배관용 SPP(KS D 3507) 또는 구조용 STK·SGT(KS D 3566).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipeKind {
    /// KS D 3507 배관용 탄소강관 (SPP, 구 JIS G 3452 SGP).
    Spp,
    /// KS D 3566 일반구조용 탄소강관 (구 STK400, 현행 SGT275).
    Sgt,
}

impl PipeKind {
    /// Both kinds, in dialog order.
    pub const ALL: [PipeKind; 2] = [PipeKind::Spp, PipeKind::Sgt];

    /// Data `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            PipeKind::Spp => "spp",
            PipeKind::Sgt => "sgt",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "spp" | "sgp" | "ksd3507" | "배관용" | "배관용탄소강관" | "일반배관용" => PipeKind::Spp,
            "sgt" | "stk" | "stk400" | "sgt275" | "ksd3566" | "구조용" | "일반구조용" | "일반구조용탄소강관" => PipeKind::Sgt,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            PipeKind::Spp => "SPP (배관용)",
            PipeKind::Sgt => "STK/SGT (구조용)",
        }
    }

    /// Section description used in titles and summaries.
    pub fn description(self) -> &'static str {
        match self {
            PipeKind::Spp => "배관용 탄소강관 (SPP)",
            PipeKind::Sgt => "일반구조용 탄소강관 (STK/SGT)",
        }
    }

    /// Dimension standard.
    pub fn standard(self) -> &'static str {
        match self {
            PipeKind::Spp => "KS D 3507",
            PipeKind::Sgt => "KS D 3566",
        }
    }
}

/// 환봉 계열: 원형(환봉) 또는 육각봉.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoundBarKind {
    /// 환봉 (원형강).
    Round,
    /// 육각봉 (육각강, 대변 거리).
    Hex,
}

impl RoundBarKind {
    /// Both kinds, in dialog order.
    pub const ALL: [RoundBarKind; 2] = [RoundBarKind::Round, RoundBarKind::Hex];

    /// Data `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            RoundBarKind::Round => "round",
            RoundBarKind::Hex => "hex",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "round" | "roundbar" | "환봉" | "원형봉" | "원형강" | "라운드바" => RoundBarKind::Round,
            "hex" | "hexbar" | "육각" | "육각봉" | "육각강" => RoundBarKind::Hex,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            RoundBarKind::Round => "환봉",
            RoundBarKind::Hex => "육각봉",
        }
    }

    /// Section description used in titles and summaries.
    pub fn description(self) -> &'static str {
        match self {
            RoundBarKind::Round => "환봉(원형강)",
            RoundBarKind::Hex => "육각봉(육각강)",
        }
    }
}

/// Angle family: equal legs or unequal legs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AngleKind {
    /// 등변 (A = B).
    Equal,
    /// 부등변 (A > B).
    Unequal,
}

impl AngleKind {
    /// Both kinds, in dialog order.
    pub const ALL: [AngleKind; 2] = [AngleKind::Equal, AngleKind::Unequal];

    /// Data `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            AngleKind::Equal => "equal",
            AngleKind::Unequal => "unequal",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_lowercase();
        Some(match k.as_str() {
            "equal" | "eq" | "등변" | "등변ㄱ형강" | "equal_angle" | "equal-angle" => AngleKind::Equal,
            "unequal" | "uneq" | "부등변" | "부등변ㄱ형강" | "unequal_angle" | "unequal-angle" => AngleKind::Unequal,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            AngleKind::Equal => "등변",
            AngleKind::Unequal => "부등변",
        }
    }

    /// Section description used in titles and summaries.
    pub fn description(self) -> &'static str {
        match self {
            AngleKind::Equal => "등변 ㄱ형강",
            AngleKind::Unequal => "부등변 ㄱ형강",
        }
    }
}

/// Tube family: square or rectangular hollow section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TubeKind {
    /// 정사각 각형 강관 (H = B).
    Square,
    /// 직사각 각형 강관 (H > B).
    Rectangular,
}

impl TubeKind {
    /// Both kinds, in dialog order.
    pub const ALL: [TubeKind; 2] = [TubeKind::Square, TubeKind::Rectangular];

    /// Data `kind` key (SHS / RHS).
    pub fn key(self) -> &'static str {
        match self {
            TubeKind::Square => "shs",
            TubeKind::Rectangular => "rhs",
        }
    }

    /// Parse a kind key (Korean and SHS/RHS aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_lowercase();
        Some(match k.as_str() {
            "shs" | "square" | "sq" | "정사각" | "정사각형" | "정사각각관" => TubeKind::Square,
            "rhs" | "rect" | "rectangular" | "rectangle" | "직사각" | "직사각형" | "직사각각관" | "장방형" => TubeKind::Rectangular,
            _ => return None,
        })
    }

    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            TubeKind::Square => "정사각",
            TubeKind::Rectangular => "직사각",
        }
    }

    /// Section description used in titles and summaries.
    pub fn description(self) -> &'static str {
        match self {
            TubeKind::Square => "정사각 각형 강관",
            TubeKind::Rectangular => "직사각 각형 강관",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Static data
// ---------------------------------------------------------------------------------------------

/// One row of `angles.tsv` (mm, cm², kg/m).
#[derive(Clone, Debug, PartialEq)]
pub struct AngleSection {
    /// Equal or unequal legs.
    pub kind: AngleKind,
    /// Designation, e.g. `L-75×75×6` or `L-100×75×7`.
    pub name: String,
    /// Long/equal leg `A` (mm).
    pub a: f64,
    /// Short leg `B` (mm); equals `A` for equal angles.
    pub b: f64,
    /// Leg thickness `t` (mm).
    pub t: f64,
    /// Root (inner corner) fillet radius `r1` (mm).
    pub r1: f64,
    /// Toe fillet radius `r2` (mm).
    pub r2: f64,
    /// Cross-section area (cm², KS D 3502 value).
    pub area_cm2: f64,
    /// Unit mass (kg/m).
    pub weight_kg_m: f64,
}

/// One row of `channel.tsv` (mm, %, cm², kg/m).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelSection {
    /// Designation, e.g. `ㄷ-150×75×6.5×10`.
    pub name: String,
    /// Overall depth `H` (mm).
    pub h: f64,
    /// Flange width `B` (mm).
    pub b: f64,
    /// Web thickness `t1` (mm).
    pub t1: f64,
    /// Flange thickness `t2` measured at `(B − t1)/2` from the inner web face (mm).
    pub t2: f64,
    /// Inner root fillet radius `r1` (mm).
    pub r1: f64,
    /// Flange toe fillet radius `r2` (mm).
    pub r2: f64,
    /// Inner flange slope (%), `tan 5° = 8.749` — the flange inner face makes 95° with the web.
    pub slope_pct: f64,
    /// Cross-section area (cm²).
    pub area_cm2: f64,
    /// Unit mass (kg/m).
    pub weight_kg_m: f64,
}

/// One row of `flatbar.tsv`, or a custom `b × t` flat bar.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatBarSection {
    /// Designation, e.g. `FB-100×9` (width × thickness).
    pub name: String,
    /// Width `b` (mm).
    pub b: f64,
    /// Thickness `t` (mm).
    pub t: f64,
    /// Cross-section area (cm²) = `b·t/100`.
    pub area_cm2: f64,
    /// Unit mass (kg/m) = `area × 0.785`.
    pub weight_kg_m: f64,
    /// True when the size was entered by hand instead of picked from the table.
    pub custom: bool,
}

/// One row of `pipe.tsv` (mm, cm², kg/m).
#[derive(Clone, Debug, PartialEq)]
pub struct PipeSection {
    /// Pipe family (SPP or STK/SGT).
    pub kind: PipeKind,
    /// Designation, e.g. `SPP-15A` or `STK-48.6×2.3`.
    pub name: String,
    /// Reference nominal size (`15A`); empty for structural sizes with no pipe call-out.
    pub label: String,
    /// Outside diameter `D` (mm).
    pub od: f64,
    /// Wall thickness `t` (mm).
    pub t: f64,
    /// Cross-section area (cm²) = π·t·(D − t)/100.
    pub area_cm2: f64,
    /// Unit mass (kg/m) = 0.02466·t·(D − t).
    pub weight_kg_m: f64,
}

/// One row of `roundbar.tsv` (mm, cm², kg/m).
#[derive(Clone, Debug, PartialEq)]
pub struct RoundBarSection {
    /// Round or hex.
    pub kind: RoundBarKind,
    /// Designation, e.g. `Ø16` or `HEX-19`.
    pub name: String,
    /// Diameter `d` (round) or across-flats `s` (hex), mm.
    pub d: f64,
    /// Cross-section area (cm²).
    pub area_cm2: f64,
    /// Unit mass (kg/m) = area × 0.785.
    pub weight_kg_m: f64,
}

/// One row of `tube.tsv` (mm, cm², kg/m).
#[derive(Clone, Debug, PartialEq)]
pub struct TubeSection {
    /// Square or rectangular.
    pub kind: TubeKind,
    /// Designation, e.g. `□-100×100×4.5`.
    pub name: String,
    /// Longer outside side `H` (mm).
    pub h: f64,
    /// Shorter outside side `B` (mm).
    pub b: f64,
    /// Wall thickness `t` (mm).
    pub t: f64,
    /// Outer corner radius `r_out` = `2t` (mm) — the KS D 3568 weight formula's shape.
    pub r_out: f64,
    /// Inner corner radius `r_in` = `t` (mm).
    pub r_in: f64,
    /// Cross-section area (cm²).
    pub area_cm2: f64,
    /// Unit mass (kg/m).
    pub weight_kg_m: f64,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn tsv_rows(tsv: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    tsv.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split('\t').collect::<Vec<_>>())
}

fn parse_angles() -> Vec<AngleSection> {
    tsv_rows(ANGLES_TSV)
        .filter_map(|c| {
            if c.len() < 9 {
                return None;
            }
            let kind = match c[0] {
                "equal" => AngleKind::Equal,
                "unequal" => AngleKind::Unequal,
                _ => return None,
            };
            Some(AngleSection {
                kind,
                name: c[1].trim().to_string(),
                a: opt_f(c[2])?,
                b: opt_f(c[3])?,
                t: opt_f(c[4])?,
                r1: opt_f(c[5])?,
                r2: opt_f(c[6])?,
                area_cm2: opt_f(c[7])?,
                weight_kg_m: opt_f(c[8])?,
            })
        })
        .collect()
}

fn parse_channels() -> Vec<ChannelSection> {
    tsv_rows(CHANNEL_TSV)
        .filter_map(|c| {
            if c.len() < 10 {
                return None;
            }
            Some(ChannelSection {
                name: c[0].trim().to_string(),
                h: opt_f(c[1])?,
                b: opt_f(c[2])?,
                t1: opt_f(c[3])?,
                t2: opt_f(c[4])?,
                r1: opt_f(c[5])?,
                r2: opt_f(c[6])?,
                slope_pct: opt_f(c[7])?,
                area_cm2: opt_f(c[8])?,
                weight_kg_m: opt_f(c[9])?,
            })
        })
        .collect()
}

fn parse_flatbars() -> Vec<FlatBarSection> {
    tsv_rows(FLATBAR_TSV)
        .filter_map(|c| {
            if c.len() < 5 {
                return None;
            }
            Some(FlatBarSection {
                name: c[0].trim().to_string(),
                b: opt_f(c[1])?,
                t: opt_f(c[2])?,
                area_cm2: opt_f(c[3])?,
                weight_kg_m: opt_f(c[4])?,
                custom: false,
            })
        })
        .collect()
}

fn parse_tubes() -> Vec<TubeSection> {
    tsv_rows(TUBE_TSV)
        .filter_map(|c| {
            if c.len() < 9 {
                return None;
            }
            let kind = match c[0] {
                "shs" => TubeKind::Square,
                "rhs" => TubeKind::Rectangular,
                _ => return None,
            };
            Some(TubeSection {
                kind,
                name: c[1].trim().to_string(),
                h: opt_f(c[2])?,
                b: opt_f(c[3])?,
                t: opt_f(c[4])?,
                r_out: opt_f(c[5])?,
                r_in: opt_f(c[6])?,
                area_cm2: opt_f(c[7])?,
                weight_kg_m: opt_f(c[8])?,
            })
        })
        .collect()
}

/// All embedded KS angle rows (53: equal 40 + unequal 13), parsed once.
pub fn angles() -> &'static [AngleSection] {
    static LIST: OnceLock<Vec<AngleSection>> = OnceLock::new();
    LIST.get_or_init(parse_angles)
}

/// All embedded KS channel rows (16), parsed once.
pub fn channels() -> &'static [ChannelSection] {
    static LIST: OnceLock<Vec<ChannelSection>> = OnceLock::new();
    LIST.get_or_init(parse_channels)
}

/// All embedded KS flat-bar rows (125), parsed once.
pub fn flatbars() -> &'static [FlatBarSection] {
    static LIST: OnceLock<Vec<FlatBarSection>> = OnceLock::new();
    LIST.get_or_init(parse_flatbars)
}

/// All embedded KS hollow-section rows (77: square 45 + rectangular 32), parsed once.
pub fn tubes() -> &'static [TubeSection] {
    static LIST: OnceLock<Vec<TubeSection>> = OnceLock::new();
    LIST.get_or_init(parse_tubes)
}

fn parse_pipes() -> Vec<PipeSection> {
    tsv_rows(PIPE_TSV)
        .filter_map(|c| {
            if c.len() < 7 {
                return None;
            }
            let kind = match c[0] {
                "spp" => PipeKind::Spp,
                "sgt" => PipeKind::Sgt,
                _ => return None,
            };
            Some(PipeSection {
                kind,
                name: c[1].trim().to_string(),
                label: c[2].trim().to_string(),
                od: opt_f(c[3])?,
                t: opt_f(c[4])?,
                area_cm2: opt_f(c[5])?,
                weight_kg_m: opt_f(c[6])?,
            })
        })
        .collect()
}

fn parse_roundbars() -> Vec<RoundBarSection> {
    tsv_rows(ROUNDBAR_TSV)
        .filter_map(|c| {
            if c.len() < 5 {
                return None;
            }
            let kind = match c[0] {
                "round" => RoundBarKind::Round,
                "hex" => RoundBarKind::Hex,
                _ => return None,
            };
            Some(RoundBarSection { kind, name: c[1].trim().to_string(), d: opt_f(c[2])?, area_cm2: opt_f(c[3])?, weight_kg_m: opt_f(c[4])? })
        })
        .collect()
}

/// All embedded KS pipe rows (70: SPP 17 + STK/SGT 53), parsed once.
pub fn pipes() -> &'static [PipeSection] {
    static LIST: OnceLock<Vec<PipeSection>> = OnceLock::new();
    LIST.get_or_init(parse_pipes)
}

/// All embedded KS round/hex bar rows (86: round 51 + hex 35), parsed once.
pub fn roundbars() -> &'static [RoundBarSection] {
    static LIST: OnceLock<Vec<RoundBarSection>> = OnceLock::new();
    LIST.get_or_init(parse_roundbars)
}

// ---------------------------------------------------------------------------------------------
// Name normalisation and lookup
// ---------------------------------------------------------------------------------------------

/// Strip the first matching shape prefix (longest first) and any following `-`.
fn strip_shape_prefix<'a>(s: &'a str, prefixes: &[&str]) -> &'a str {
    for p in prefixes {
        if let Some(rest) = s.strip_prefix(p) {
            return rest.trim_start_matches('-');
        }
    }
    s
}

/// Parse a section designation into its numeric dimensions.
/// Spaces removed, `x`/`X`/`*` treated as `×`, optional trailing `T` on a dimension ignored.
fn parse_dim_name(s: &str, prefixes: &[&str], count: usize) -> Option<Vec<f64>> {
    let up = s.trim().to_ascii_uppercase().replace([' ', '\t'], "").replace(['*', 'X'], "×");
    let body = strip_shape_prefix(&up, prefixes);
    let parts: Vec<&str> = body.split('×').collect();
    if parts.len() != count {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for p in parts {
        let p = p.strip_suffix('T').unwrap_or(p);
        out.push(p.trim().parse::<f64>().ok().filter(|v| v.is_finite())?);
    }
    Some(out)
}

const ANGLE_PREFIXES: [&str; 6] = ["ㄱ형강-", "ㄱ형강", "ㄱ-", "ㄱ", "L-", "L"];
const CHANNEL_PREFIXES: [&str; 12] = ["CHANNEL-", "CHANNEL", "CH-", "CH", "ㄷ-", "ㄷ", "[-", "[", "찬넬-", "찬넬", "채널-", "채널"];
const FLATBAR_PREFIXES: [&str; 10] = ["FLATBAR-", "FLATBAR", "FLAT-", "FLAT", "FB-", "FB", "평철-", "평철", "평강-", "평강"];
const TUBE_PREFIXES: [&str; 10] = ["각형강관-", "각형강관", "각관-", "각관", "SQUARE-", "RECT-", "SHS-", "RHS-", "SH-", "□"];

/// Look up an angle by designation (`L-75×75×6`, `L-100×75×7`; swapped legs accepted).
pub fn find_angle(name: &str) -> Option<&'static AngleSection> {
    let v = parse_dim_name(name, &ANGLE_PREFIXES, 3)?;
    let list = angles();
    if let Some(a) = list.iter().find(|s| close(s.a, v[0]) && close(s.b, v[1]) && close(s.t, v[2])) {
        return Some(a);
    }
    list.iter().find(|s| s.kind == AngleKind::Unequal && close(s.a, v[1]) && close(s.b, v[0]) && close(s.t, v[2]))
}

/// Look up a channel by designation (`ㄷ-150×75×6.5×10`; `[-150×…` also accepted).
pub fn find_channel(name: &str) -> Option<&'static ChannelSection> {
    let v = parse_dim_name(name, &CHANNEL_PREFIXES, 4)?;
    channels().iter().find(|s| close(s.h, v[0]) && close(s.b, v[1]) && close(s.t1, v[2]) && close(s.t2, v[3]))
}

/// Look up a flat bar by designation (`FB-100×9`; conventional `FB-9×100` also accepted).
pub fn find_flatbar(name: &str) -> Option<&'static FlatBarSection> {
    let v = parse_dim_name(name, &FLATBAR_PREFIXES, 2)?;
    let list = flatbars();
    if let Some(f) = list.iter().find(|s| close(s.b, v[0]) && close(s.t, v[1])) {
        return Some(f);
    }
    list.iter().find(|s| close(s.b, v[1]) && close(s.t, v[0]))
}

/// Look up a hollow section by designation (`□-100×100×4.5`; trailing `T` and swapped sides accepted).
pub fn find_tube(name: &str) -> Option<&'static TubeSection> {
    let v = parse_dim_name(name, &TUBE_PREFIXES, 3)?;
    let list = tubes();
    if let Some(t) = list.iter().find(|s| close(s.h, v[0]) && close(s.b, v[1]) && close(s.t, v[2])) {
        return Some(t);
    }
    list.iter().find(|s| s.kind == TubeKind::Rectangular && close(s.h, v[1]) && close(s.b, v[0]) && close(s.t, v[2]))
}

/// Angle designations, optionally limited to one kind.
pub fn angle_names(kind: Option<AngleKind>) -> Vec<&'static str> {
    angles().iter().filter(|a| kind.is_none_or(|k| a.kind == k)).map(|a| a.name.as_str()).collect()
}

/// Channel designations in table order.
pub fn channel_names() -> Vec<&'static str> {
    channels().iter().map(|c| c.name.as_str()).collect()
}

/// Flat-bar designations in table order (width, then thickness).
pub fn flatbar_names() -> Vec<&'static str> {
    flatbars().iter().map(|f| f.name.as_str()).collect()
}

/// Hollow-section designations, optionally limited to one kind.
pub fn tube_names(kind: Option<TubeKind>) -> Vec<&'static str> {
    tubes().iter().filter(|t| kind.is_none_or(|k| t.kind == k)).map(|t| t.name.as_str()).collect()
}

/// Default angle designation for each kind (palette defaults; they exist in the table).
pub fn default_angle_name(kind: AngleKind) -> &'static str {
    match kind {
        AngleKind::Equal => "L-75×75×6",
        AngleKind::Unequal => "L-100×75×7",
    }
}

/// Default channel designation.
pub fn default_channel_name() -> &'static str {
    "ㄷ-150×75×6.5×10"
}

/// Default flat-bar designation.
pub fn default_flatbar_name() -> &'static str {
    "FB-100×9"
}

/// Default hollow-section designation for each kind.
pub fn default_tube_name(kind: TubeKind) -> &'static str {
    match kind {
        TubeKind::Square => "□-100×100×4.5",
        TubeKind::Rectangular => "□-150×100×4.5",
    }
}

const PIPE_PREFIXES: [&str; 8] = ["원형강관-", "원형강관", "강관-", "강관", "SPP-", "SPP", "STK-", "STK"];
const HEX_PREFIXES: [&str; 8] = ["HEX-", "HEX", "육각봉-", "육각봉", "육각-", "육각", "⬡-", "⬡"];
const ROUND_PREFIXES: [&str; 10] = ["ROUNDBAR-", "ROUND-", "DIA-", "환봉-", "환봉", "Ø", "ø", "φ", "Φ", "D"];

/// Look up a pipe by designation: `SPP-15A`, `15A` (SPP), `STK-48.6×2.3`, `48.6×2.3`, `SGT-114.3×4.5`.
pub fn find_pipe(name: &str) -> Option<&'static PipeSection> {
    let list = pipes();
    let raw = name.trim();
    let up = raw.to_ascii_uppercase().replace([' ', '\t'], "").replace(['*', 'X'], "×");
    // By designation (`SPP-15A`, `STK-21.7×2.0`, `SGT-…`; a bare `15A` is SPP).
    let target = if let Some(rest) = up.strip_prefix("SGT-") { format!("STK-{rest}") } else { up.clone() };
    if let Some(p) = list.iter().find(|p| p.name.to_ascii_uppercase() == target) {
        return Some(p);
    }
    if let Some(p) = list.iter().find(|p| !p.label.is_empty() && p.label.to_ascii_uppercase() == up) {
        return Some(p);
    }
    // By `D×t` (the SPP row is checked first; structural pipe sizes differ).
    if let Some(v) = parse_dim_name(raw, &PIPE_PREFIXES, 2)
        && let Some(p) = list.iter().find(|p| close(p.od, v[0]) && close(p.t, v[1]))
    {
        return Some(p);
    }
    None
}

/// Pipe designations, optionally limited to one family.
pub fn pipe_names(kind: Option<PipeKind>) -> Vec<&'static str> {
    pipes().iter().filter(|p| kind.is_none_or(|k| p.kind == k)).map(|p| p.name.as_str()).collect()
}

/// Default pipe designation for each family (palette defaults; they exist in the table).
pub fn default_pipe_name(kind: PipeKind) -> &'static str {
    match kind {
        PipeKind::Spp => "SPP-15A",
        PipeKind::Sgt => "STK-48.6×2.3",
    }
}

/// Look up a round or hex bar by designation: `Ø16`, `16`, `D16`, `HEX-19`, `육각 19`.
pub fn find_roundbar(name: &str) -> Option<&'static RoundBarSection> {
    let list = roundbars();
    let raw = name.trim();
    // Designations contain the letter X (`HEX-19`), so only the dimension parser folds `X`/`*` into `×`.
    let up = raw.to_ascii_uppercase().replace([' ', '\t'], "");
    if let Some(p) = list.iter().find(|p| p.name.to_ascii_uppercase() == up) {
        return Some(p);
    }
    // Round bar first: a bare number (`16`) means a round bar; hex needs its `HEX-`/`육각` marker.
    if let Some(v) = parse_dim_name(raw, &ROUND_PREFIXES, 1)
        && let Some(p) = list.iter().find(|p| p.kind == RoundBarKind::Round && close(p.d, v[0]))
    {
        return Some(p);
    }
    let bare = up.strip_prefix('Ø').unwrap_or(&up);
    if let Ok(v) = bare.parse::<f64>()
        && let Some(p) = list.iter().find(|p| p.kind == RoundBarKind::Round && close(p.d, v))
    {
        return Some(p);
    }
    if let Some(v) = parse_dim_name(raw, &HEX_PREFIXES, 1)
        && let Some(p) = list.iter().find(|p| p.kind == RoundBarKind::Hex && close(p.d, v[0]))
    {
        return Some(p);
    }
    None
}

/// Round/hex bar designations, optionally limited to one kind.
pub fn roundbar_names(kind: Option<RoundBarKind>) -> Vec<&'static str> {
    roundbars().iter().filter(|p| kind.is_none_or(|k| p.kind == k)).map(|p| p.name.as_str()).collect()
}

/// Default round/hex bar designation for each kind.
pub fn default_roundbar_name(kind: RoundBarKind) -> &'static str {
    match kind {
        RoundBarKind::Round => "Ø16",
        RoundBarKind::Hex => "HEX-19",
    }
}

/// Guess the section family from a designation (used when `category` is omitted in JSON).
/// Returns `None` for names that are not one of the four section families (e.g. H-beams).
pub fn guess_section_category(name: &str) -> Option<SectionCategory> {
    if find_angle(name).is_some() {
        return Some(SectionCategory::Angle);
    }
    if find_channel(name).is_some() {
        return Some(SectionCategory::Channel);
    }
    if find_flatbar(name).is_some() {
        return Some(SectionCategory::FlatBar);
    }
    if find_tube(name).is_some() {
        return Some(SectionCategory::Tube);
    }
    if find_pipe(name).is_some() {
        return Some(SectionCategory::Pipe);
    }
    if find_roundbar(name).is_some() {
        return Some(SectionCategory::RoundBar);
    }
    let up = name.trim().to_ascii_uppercase();
    if name.trim_start().starts_with('ㄱ') || up.starts_with("L-") || up.starts_with("L") {
        return Some(SectionCategory::Angle);
    }
    if name.trim_start().starts_with('ㄷ') || name.trim_start().starts_with('[') || up.starts_with("CH") {
        return Some(SectionCategory::Channel);
    }
    if up.starts_with("FB") || name.trim_start().starts_with("평철") {
        return Some(SectionCategory::FlatBar);
    }
    if name.trim_start().starts_with('□') || up.starts_with("SH") || up.starts_with("RH") || name.trim_start().starts_with("각관") {
        return Some(SectionCategory::Tube);
    }
    if up.starts_with("SPP")
        || up.starts_with("STK")
        || up.starts_with("SGT")
        || name.trim_start().starts_with("원형")
        || name.trim_start().starts_with("강관")
    {
        return Some(SectionCategory::Pipe);
    }
    if up.starts_with("HEX")
        || name.trim_start().starts_with("환봉")
        || name.trim_start().starts_with("육각")
        || name.trim_start().starts_with('Ø')
        || name.trim_start().starts_with('φ')
    {
        return Some(SectionCategory::RoundBar);
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Inputs, results
// ---------------------------------------------------------------------------------------------

/// Input of a steel-section drawing (shared by all four families).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionInput {
    /// Section family.
    pub category: SectionCategory,
    /// Designation from the table (unused for a custom flat bar).
    pub name: Option<String>,
    /// Flat-bar custom width `b` (mm); when set together with `t`, the size is built by hand.
    pub b: Option<f64>,
    /// Flat-bar custom thickness `t` (mm).
    pub t: Option<f64>,
    /// Length (mm) of the elevation view(s); ignored by [`BeamView::Section`].
    pub length: f64,
    /// View drawn (default [`BeamView::Section`]).
    pub view: BeamView,
    /// Optional annotation layers (default: clean section, centre lines only).
    pub options: DrawOptions,
    /// Rotation of the whole drawing about the insertion point, degrees counter-clockwise (default 0).
    pub rotation_deg: f64,
}

/// The resolved section data of a [`SectionResult`].
#[derive(Clone, Debug, PartialEq)]
pub enum SectionProfile {
    /// L형강.
    Angle(AngleSection),
    /// ㄷ형강.
    Channel(ChannelSection),
    /// 평철.
    FlatBar(FlatBarSection),
    /// 각관.
    Tube(TubeSection),
    /// 원형 강관.
    Pipe(PipeSection),
    /// 환봉·육각봉.
    RoundBar(RoundBarSection),
}

impl SectionProfile {
    /// Designation.
    pub fn name(&self) -> &str {
        match self {
            SectionProfile::Angle(a) => &a.name,
            SectionProfile::Channel(c) => &c.name,
            SectionProfile::FlatBar(f) => &f.name,
            SectionProfile::Tube(t) => &t.name,
            SectionProfile::Pipe(p) => &p.name,
            SectionProfile::RoundBar(r) => &r.name,
        }
    }

    /// Cross-section area (cm²).
    pub fn area_cm2(&self) -> f64 {
        match self {
            SectionProfile::Angle(a) => a.area_cm2,
            SectionProfile::Channel(c) => c.area_cm2,
            SectionProfile::FlatBar(f) => f.area_cm2,
            SectionProfile::Tube(t) => t.area_cm2,
            SectionProfile::Pipe(p) => p.area_cm2,
            SectionProfile::RoundBar(r) => r.area_cm2,
        }
    }

    /// Unit mass (kg/m).
    pub fn weight_kg_m(&self) -> f64 {
        match self {
            SectionProfile::Angle(a) => a.weight_kg_m,
            SectionProfile::Channel(c) => c.weight_kg_m,
            SectionProfile::FlatBar(f) => f.weight_kg_m,
            SectionProfile::Tube(t) => t.weight_kg_m,
            SectionProfile::Pipe(p) => p.weight_kg_m,
            SectionProfile::RoundBar(r) => r.weight_kg_m,
        }
    }

    /// Overall width `B` (mm) of the section drawing.
    pub fn width(&self) -> f64 {
        match self {
            SectionProfile::Angle(a) => a.a,
            SectionProfile::Channel(c) => c.b,
            SectionProfile::FlatBar(f) => f.b,
            SectionProfile::Tube(t) => t.b,
            SectionProfile::Pipe(p) => p.od,
            SectionProfile::RoundBar(r) => r.d,
        }
    }

    /// Overall height `H` (mm) of the section drawing.
    pub fn height(&self) -> f64 {
        match self {
            SectionProfile::Angle(a) => a.b,
            SectionProfile::Channel(c) => c.h,
            SectionProfile::FlatBar(f) => f.t,
            SectionProfile::Tube(t) => t.h,
            SectionProfile::Pipe(p) => p.od,
            SectionProfile::RoundBar(r) => r.d,
        }
    }
}

/// Complete result of one steel-section drawing.
#[derive(Clone, Debug)]
pub struct SectionResult {
    /// Section family.
    pub category: SectionCategory,
    /// Resolved section data.
    pub profile: SectionProfile,
    /// Designation.
    pub name: String,
    /// Title line.
    pub title: String,
    /// Length (mm) used by the elevation view(s).
    pub length: f64,
    /// View drawn.
    pub view: BeamView,
    /// Annotation layers chosen.
    pub options: DrawOptions,
    /// Rotation in degrees.
    pub rotation_deg: f64,
    /// Total mass for `length` (kg); `None` when length is 0.
    pub total_kg: Option<f64>,
    /// Overall verdict (always `Ok` for sections).
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines for the palette and title block.
    pub summary: Vec<String>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

// ---------------------------------------------------------------------------------------------
// Calculation
// ---------------------------------------------------------------------------------------------

/// Build a custom flat bar from `b` and `t` (validated: 0 < b ≤ 500 mm, 0 < t ≤ 100 mm).
pub fn custom_flatbar(b: f64, t: f64) -> std::result::Result<FlatBarSection, String> {
    if !b.is_finite() || b <= 0.0 || b > FLATBAR_MAX_B {
        return Err(format!("평철 폭 b은(는) 0보다 크고 {FLATBAR_MAX_B} mm 이하여야 합니다 (입력: {})", show(b)));
    }
    if !t.is_finite() || t <= 0.0 || t > FLATBAR_MAX_T {
        return Err(format!("평철 두께 t은(는) 0보다 크고 {FLATBAR_MAX_T} mm 이하여야 합니다 (입력: {})", show(t)));
    }
    let area = b * t / 100.0;
    Ok(FlatBarSection { name: format!("FB-{}×{}", fmt(b), fmt(t)), b, t, area_cm2: area, weight_kg_m: area * 0.785, custom: true })
}

fn resolve_profile(inp: &SectionInput) -> std::result::Result<SectionProfile, String> {
    let name = inp.name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    match inp.category {
        SectionCategory::Angle => {
            let n = name.ok_or_else(|| "`name` (L형강 호칭, 예: L-75×75×6)이 필요합니다".to_string())?;
            let row = find_angle(n)
                .cloned()
                .ok_or_else(|| format!("L형강 `{n}`이(가) 데이터에 없습니다 (예: L-75×75×6 · 등변 40종 + 부등변 13종, 전체 {}종)", angles().len()))?;
            Ok(SectionProfile::Angle(row))
        }
        SectionCategory::Channel => {
            let n = name.ok_or_else(|| "`name` (ㄷ형강 호칭, 예: ㄷ-150×75×6.5×10)이 필요합니다".to_string())?;
            let row = find_channel(n)
                .cloned()
                .ok_or_else(|| format!("ㄷ형강 `{n}`이(가) 데이터에 없습니다 (예: ㄷ-150×75×6.5×10 · 전체 {}종)", channels().len()))?;
            Ok(SectionProfile::Channel(row))
        }
        SectionCategory::FlatBar => {
            if inp.b.is_some() || inp.t.is_some() {
                let b = inp.b.ok_or_else(|| "평철 사용자 치수에는 `b`(폭)와 `t`(두께)가 모두 필요합니다".to_string())?;
                let t = inp.t.ok_or_else(|| "평철 사용자 치수에는 `b`(폭)와 `t`(두께)가 모두 필요합니다".to_string())?;
                return custom_flatbar(b, t).map(SectionProfile::FlatBar);
            }
            let n = name.ok_or_else(|| "`name` (평철 호칭, 예: FB-100×9) 또는 사용자 치수 `b`·`t`가 필요합니다".to_string())?;
            let row = find_flatbar(n).cloned().ok_or_else(|| {
                format!("평철 `{n}`이(가) 데이터에 없습니다 (예: FB-100×9 · 전체 {}종; 사용자 치수는 `b`·`t`로 직접 입력)", flatbars().len())
            })?;
            Ok(SectionProfile::FlatBar(row))
        }
        SectionCategory::Tube => {
            let n = name.ok_or_else(|| "`name` (각관 호칭, 예: □-100×100×4.5)이 필요합니다".to_string())?;
            let row = find_tube(n).cloned().ok_or_else(|| {
                format!("각관 `{n}`이(가) 데이터에 없습니다 (예: □-100×100×4.5 · 정사각 45종 + 직사각 32종, 전체 {}종)", tubes().len())
            })?;
            Ok(SectionProfile::Tube(row))
        }
        SectionCategory::Pipe => {
            let n = name.ok_or_else(|| "`name` (원형 강관 호칭, 예: SPP-15A, STK-48.6×2.3)이 필요합니다".to_string())?;
            let row = find_pipe(n).cloned().ok_or_else(|| {
                format!(
                    "원형 강관 `{n}`이(가) 데이터에 없습니다 (예: SPP-15A · SPP 15A~300A 17종 + STK/SGT 21.7~318.5 53종, 전체 {}종)",
                    pipes().len()
                )
            })?;
            Ok(SectionProfile::Pipe(row))
        }
        SectionCategory::RoundBar => {
            let n = name.ok_or_else(|| "`name` (환봉·육각봉 호칭, 예: Ø16, HEX-19)이 필요합니다".to_string())?;
            let row = find_roundbar(n).cloned().ok_or_else(|| {
                format!(
                    "환봉·육각봉 `{n}`이(가) 데이터에 없습니다 (예: Ø16, HEX-19 · 환봉 Ø6~Ø200 {}종 + 육각봉 6~70 {}종)",
                    roundbars().iter().filter(|r| r.kind == RoundBarKind::Round).count(),
                    roundbars().iter().filter(|r| r.kind == RoundBarKind::Hex).count()
                )
            })?;
            Ok(SectionProfile::RoundBar(row))
        }
    }
}

fn view_label(view: BeamView) -> &'static str {
    match view {
        BeamView::Section => "단면",
        BeamView::Elevation => "입면",
        BeamView::Both => "단면+입면",
    }
}

fn section_title(profile: &SectionProfile) -> String {
    match profile {
        SectionProfile::Angle(a) => format!("{} · KS D 3502 · {}", a.name, a.kind.description()),
        SectionProfile::Channel(c) => format!("{} · KS D 3502 · ㄷ형강(찬넬)", c.name),
        SectionProfile::FlatBar(f) => format!("{} · KS D 3052 · 평철(평강)", f.name),
        SectionProfile::Tube(t) => format!("{} · KS D 3568 · {}", t.name, t.kind.description()),
        SectionProfile::Pipe(p) => format!("{} · {} · {}", p.name, p.kind.standard(), p.kind.description()),
        SectionProfile::RoundBar(r) => format!("{} · KS D 3051 · {}", r.name, r.kind.description()),
    }
}

fn section_summary(profile: &SectionProfile) -> Vec<String> {
    match profile {
        SectionProfile::Angle(a) => vec![
            format!("L형강(등변·부등변 ㄱ형강) · KS D 3502 · {}", a.kind.description()),
            format!("A {} · B {} · t {} · r1 {} · r2 {} (KS D 3502)", fmt(a.a), fmt(a.b), fmt(a.t), fmt(a.r1), fmt(a.r2)),
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(a.area_cm2), fmt(a.weight_kg_m)),
        ],
        SectionProfile::Channel(c) => vec![
            "ㄷ형강(찬넬) · KS D 3502 · 경사두께 ㄷ형강".to_string(),
            format!(
                "H {} · B {} · t1 {} · t2 {} · r1 {} · r2 {} · 플랜지 경사 {}%",
                fmt(c.h),
                fmt(c.b),
                fmt(c.t1),
                fmt(c.t2),
                fmt(c.r1),
                fmt(c.r2),
                fmt(c.slope_pct)
            ),
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(c.area_cm2), fmt(c.weight_kg_m)),
        ],
        SectionProfile::FlatBar(f) => vec![
            if f.custom { "평철(평강) · KS D 3052 · 사용자 치수".to_string() } else { "평철(평강) · KS D 3052".to_string() },
            format!("폭 b {} · 두께 t {}", fmt(f.b), fmt(f.t)),
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(f.area_cm2), fmt(f.weight_kg_m)),
        ],
        SectionProfile::Tube(t) => vec![
            format!("각관(각형 강관) · KS D 3568 · {}", t.kind.description()),
            format!("H {} · B {} · t {} · 모서리 R {} (2t) / 안쪽 R {}", fmt(t.h), fmt(t.b), fmt(t.t), fmt(t.r_out), fmt(t.r_in)),
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(t.area_cm2), fmt(t.weight_kg_m)),
        ],
        SectionProfile::Pipe(p) => vec![
            format!("원형 강관 · {} · {}", p.kind.standard(), p.kind.description()),
            format!(
                "D {} · t {}{} · 안지름 {}",
                fmt(p.od),
                fmt(p.t),
                if p.label.is_empty() { String::new() } else { format!(" · 참고 호칭 {}", p.label) },
                fmt(p.od - 2.0 * p.t)
            ),
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(p.area_cm2), fmt(p.weight_kg_m)),
        ],
        SectionProfile::RoundBar(r) => vec![
            format!("{} · KS D 3051 · {}", r.kind.label(), r.kind.description()),
            if r.kind == RoundBarKind::Hex {
                format!("대변 s {} · 대각 {}", fmt(r.d), fmt(r.d * 2.0 / 3.0_f64.sqrt()))
            } else {
                format!("지름 Ø{}", fmt(r.d))
            },
            format!("단면적 {} cm² · 단위중량 {} kg/m", fmt(r.area_cm2), fmt(r.weight_kg_m)),
        ],
    }
}

fn section_check(profile: &SectionProfile) -> KsCheck {
    let message = match profile {
        SectionProfile::Angle(a) => format!(
            "A = {} cm² · 단위중량 {} kg/m · r1={} mm · r2={} mm (KS D 3502 {})",
            fmt(a.area_cm2),
            fmt(a.weight_kg_m),
            fmt(a.r1),
            fmt(a.r2),
            a.kind.description()
        ),
        SectionProfile::Channel(c) => format!(
            "A = {} cm² · 단위중량 {} kg/m · r1={} mm · r2={} mm · 플랜지 경사 {}% (KS D 3502)",
            fmt(c.area_cm2),
            fmt(c.weight_kg_m),
            fmt(c.r1),
            fmt(c.r2),
            fmt(c.slope_pct)
        ),
        SectionProfile::FlatBar(f) => format!(
            "A = {} cm² · 단위중량 {} kg/m · 폭 b={} mm · 두께 t={} mm{}",
            fmt(f.area_cm2),
            fmt(f.weight_kg_m),
            fmt(f.b),
            fmt(f.t),
            if f.custom { " (사용자 치수)" } else { "" }
        ),
        SectionProfile::Tube(t) => format!(
            "A = {} cm² · 단위중량 {} kg/m · 모서리 R={} mm(2t) (KS D 3568 {})",
            fmt(t.area_cm2),
            fmt(t.weight_kg_m),
            fmt(t.r_out),
            t.kind.description()
        ),
        SectionProfile::Pipe(p) => format!(
            "A = {} cm² · 단위중량 {} kg/m · D={} mm · t={} mm ({} {})",
            fmt(p.area_cm2),
            fmt(p.weight_kg_m),
            fmt(p.od),
            fmt(p.t),
            p.kind.standard(),
            p.kind.description()
        ),
        SectionProfile::RoundBar(r) => format!(
            "A = {} cm² · 단위중량 {} kg/m · {}={} mm (KS D 3051 {})",
            fmt(r.area_cm2),
            fmt(r.weight_kg_m),
            if r.kind == RoundBarKind::Hex { "대변 s" } else { "Ø" },
            fmt(r.d),
            r.kind.description()
        ),
    };
    KsCheck { id: "section", label: "단면 성능", verdict: Verdict::Ok, message }
}

/// Compute a steel section (L / ㄷ / FB / 각관) and its 1:1 drawing.
/// Invalid inputs return `Err` with a Korean message and no drawing.
pub fn compute_section(inp: &SectionInput) -> std::result::Result<SectionResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let profile = resolve_profile(inp)?;
    let l = inp.length;
    if !l.is_finite() || !(0.0..=30000.0).contains(&l) {
        return Err(format!("길이 L은(는) 0(단면만) 또는 0보다 크고 30000 mm 이하여야 합니다 (입력: {})", show(l)));
    }
    if inp.view != BeamView::Section && l <= 0.0 {
        return Err(format!(
            "{} 보기는 길이 L이 0보다 커야 합니다 (입력: L={}); 단면만 넣으시려면 보기를 단면으로 두세요",
            view_label(inp.view),
            show(l)
        ));
    }
    let total_kg = if l > 0.0 { Some(profile.weight_kg_m() * l / 1000.0) } else { None };
    let title = section_title(&profile);
    let mut summary = section_summary(&profile);
    match total_kg {
        Some(kg) => summary.push(format!("길이 {} mm → 총중량 {} kg", fmt(l), fmt(kg))),
        None => summary.push("길이 0 → 단면만 표시".to_string()),
    }
    let mut checks = vec![section_check(&profile)];
    if let Some(kg) = total_kg {
        checks.push(KsCheck {
            id: "weight",
            label: "총중량",
            verdict: Verdict::Ok,
            message: format!("길이 {} mm × {} kg/m = {} kg", fmt(l), fmt(profile.weight_kg_m()), fmt(kg)),
        });
    }
    let name = profile.name().to_string();
    let mut res = SectionResult {
        category: inp.category,
        profile,
        name,
        title,
        length: l,
        view: inp.view,
        options: inp.options,
        rotation_deg: inp.rotation_deg,
        total_kg,
        verdict: Verdict::Ok,
        checks,
        summary,
        drawing: KsDrawing::empty(),
    };
    res.drawing = super::drawing::build_section(&res);
    res.drawing = super::drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

// ---------------------------------------------------------------------------------------------
// JSON parameters and result
// ---------------------------------------------------------------------------------------------

/// Parse the `ksparts` parameters of one of the four steel-section families.
pub fn parse_section_params(cat: SectionCategory, p: &Value) -> std::result::Result<SectionInput, String> {
    let mut name = str_param(p, &["name", "section"]).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    // Pipe and round bar also take the family with `kind` (and fall back to that kind's default designation).
    if cat == SectionCategory::Pipe
        && let Some(k) = str_param(p, &["kind"]).and_then(PipeKind::from_key)
        && name.as_deref().is_none_or(|n| find_pipe(n).is_none_or(|r| r.kind != k))
    {
        name = Some(default_pipe_name(k).to_string());
    }
    if cat == SectionCategory::RoundBar
        && let Some(k) = str_param(p, &["kind"]).and_then(RoundBarKind::from_key)
        && name.as_deref().is_none_or(|n| find_roundbar(n).is_none_or(|r| r.kind != k))
    {
        name = Some(default_roundbar_name(k).to_string());
    }
    let b = fopt(p, &["b", "width"], "b")?;
    let t = fopt(p, &["t", "thickness"], "t")?;
    let length = fopt(p, &["length", "L", "len"], "length")?.unwrap_or(1000.0);
    let view = match str_param(p, &["view"]) {
        None => BeamView::Section,
        Some(v) => BeamView::from_key(v).ok_or_else(|| format!("알 수 없는 보기 `{v}`: section, elevation, both"))?,
    };
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(SectionInput { category: cat, name, b, t, length, view, options, rotation_deg })
}

/// JSON info for one steel-section draw result (without `at`/handles).
pub(super) fn section_json(res: &SectionResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("category".into(), json!(res.category.key()));
    m.insert("name".into(), json!(res.name));
    match &res.profile {
        SectionProfile::Angle(a) => {
            m.insert("kind".into(), json!(a.kind.key()));
            m.insert("A".into(), json!(a.a));
            m.insert("B".into(), json!(a.b));
            m.insert("t".into(), json!(a.t));
            m.insert("r1".into(), json!(a.r1));
            m.insert("r2".into(), json!(a.r2));
        }
        SectionProfile::Channel(c) => {
            m.insert("H".into(), json!(c.h));
            m.insert("B".into(), json!(c.b));
            m.insert("t1".into(), json!(c.t1));
            m.insert("t2".into(), json!(c.t2));
            m.insert("r1".into(), json!(c.r1));
            m.insert("r2".into(), json!(c.r2));
            m.insert("slopePct".into(), json!(c.slope_pct));
        }
        SectionProfile::FlatBar(f) => {
            m.insert("b".into(), json!(f.b));
            m.insert("t".into(), json!(f.t));
            m.insert("custom".into(), json!(f.custom));
        }
        SectionProfile::Tube(t) => {
            m.insert("kind".into(), json!(t.kind.key()));
            m.insert("H".into(), json!(t.h));
            m.insert("B".into(), json!(t.b));
            m.insert("t".into(), json!(t.t));
            m.insert("rOut".into(), json!(t.r_out));
            m.insert("rIn".into(), json!(t.r_in));
        }
        SectionProfile::Pipe(p) => {
            m.insert("kind".into(), json!(p.kind.key()));
            m.insert("label".into(), json!(p.label));
            m.insert("D".into(), json!(p.od));
            m.insert("t".into(), json!(p.t));
            m.insert("id".into(), json!(p.od - 2.0 * p.t));
            m.insert("standard".into(), json!(p.kind.standard()));
        }
        SectionProfile::RoundBar(r) => {
            m.insert("kind".into(), json!(r.kind.key()));
            m.insert("d".into(), json!(r.d));
            m.insert("standard".into(), json!("KS D 3051"));
        }
    }
    m.insert("areaCm2".into(), json!(res.profile.area_cm2()));
    m.insert("weightKgM".into(), json!(res.profile.weight_kg_m()));
    m.insert("length".into(), json!(res.length));
    m.insert("view".into(), json!(res.view.key()));
    m.insert("options".into(), res.options.to_json());
    m.insert("rotation".into(), json!(res.rotation_deg.rem_euclid(360.0)));
    if let Some(kg) = res.total_kg {
        m.insert("totalKg".into(), json!(kg));
    }
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert("checks".into(), super::checks_json(&res.checks));
    m.insert("summary".into(), json!(res.summary));
    m.insert("counts".into(), super::drawing_counts(&res.drawing));
    m.insert("bounds".into(), super::bounds_json(&res.drawing));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(m)
}
