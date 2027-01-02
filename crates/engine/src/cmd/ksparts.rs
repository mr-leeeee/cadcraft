//! KS 규격 기계요소·형강 라이브러리 (KSPARTS, 포크 `feat/multiplot-v2` 전용).
//!
//! 1차 패치 범위:
//! - 체결류: 육각볼트(부분나사/전나사, KS B 1002 부속서·ISO 4014/4017), 육각너트(KS B 1012 부속서·ISO 4032),
//!   평와샤(KS B 1326 부속서·ISO 7089), 스프링와샤(KS B 1324·DIN 127-A), 렌치볼트(KS B 1176·DIN 912/ISO 4762).
//!   나사산은 KS 제도 표준 단순선(외형선 + 골지름 가는 실선)으로 그린다.
//!   삽입 모드는 단품 / 세트 조립(볼트 + 평와샤 + 스프링와샤 + 너트, 판 두께 `T` 기준) 두 가지이며,
//!   세트 조립에서는 조립 좌표와 최소 권장 길이(L = 조립 두께 + 2산)를 계산하고 부족을 경고한다.
//! - 형강: KS D 3502 H형강(및 I형강) 122항목. 단면(필릿 `r` 원호 포함)과 선택적 길이 입면,
//!   단위중량(kg/m) 및 길이 지정 시 총중량(kg)을 계산한다.
//! - 데이터: `ksparts/data/fasteners.tsv`(320행)와 `ksparts/data/hbeam.tsv`(122행)를 `include_str!` 로 내장.
//!   체결류 데이터 출처는 Longze Engineering *Fastener Standards Data* v1.1.0 (CC BY 4.0)이며,
//!   형강 데이터는 <https://utilunit.com/ko/jis-h-beams/> (KS D 3502 / JIS G 3192 표, 2026-12-24 파싱)이다.
//!   자세한 출처·열 정의는 `ksparts/data/README.md` 참조.
//!
//! 2차 패치(강재 단면 4종: L형강·ㄷ형강·평철·각관)에 이어 **3차 패치(v3)** 범위:
//! - 원형 강관(SPP KS D 3507 / STK·SGT KS D 3566 70종), 환봉·육각봉(KS D 3051 86종),
//!   특수 볼트·너트 9종 84행(접시/둥근/무두/전산/아이/앵커볼트, 플랜지/캡/나비너트),
//!   홀·탭 75행(M탭, PT/PF탭, C'Bore, C'Sink, 관통홀, 장공) — `data/README.md` 참조.
//! - 부품 삽입은 기본적으로 DXF 호환 `BLOCK`/`INSERT` + `ATTDEF`/`ATTRIB` 8개(`block.rs`):
//!   `KS_STD`, `CATEGORY`, `PART_NAME`, `SPEC`, `LENGTH`, `MATERIAL`, `UNIT_MASS`, `MASS`
//!   (기본 ON, `include_block: false` 면 1·2차처럼 낱개 엔티티). 블록명 `KSP_<분류>_<규격>_<해시>`.
//! - BOM(`bom.rs`, 명령 `ksbom`): 도면의 KS `INSERT` 를 스캔해 `(KS_STD, PART_NAME, SPEC, LENGTH, MATERIAL)` 로
//!   집계하고, 도면에 BOM 표를 삽입하거나 UTF-8 BOM CSV 를 내보낸다(홀·탭 블록은 제외).
//!
//!
//! 4차 패치(v4) 범위 — KS 기계요소 4종(`mech.rs` · `drawing_mech.rs`, `data/README.md`):
//! - O링 & 홈(KS B 2805 / KS B 2799 P·G 시리즈 36종), 깊은 홈 볼 베어링(KS B 2023 60/62/63 계열 33종),
//!   평행 키·키홈(KS B 1311 26종), 리테이닝 링·스냅링(KS B 1336 C형 축용/구멍용 28종).
//! - 기존 `BLOCK`/`ATTRIB` 8개 · `ksbom` 집계(`CATEGORY` = `기계요소`) · 팔레트/툴바 `기계요소 v` 메뉴를 그대로 씁니다.
//!
//! 5차 패치(v5) 범위 — 상세도(DIMLFAC 자동 보정)와 기계요소 설계 계산기 8탭(`calc.rs`, `detail.rs`, `detail_cmd.rs`, `calc_cmd.rs`):
//! - `detailview`(별칭 `ksdetail`): 원형/직사각형 원본 영역을 S배로 확대해 대상 경계 원/상자 안에
//!   클리핑·복사하고, 지시 원과 라벨, 표제 `"상세 A (2:1)"` 를 그린다. 치수 스타일 `KS_DETAIL_<라벨>_<S:1>`
//!   (DIMLFAC = 1/S)을 만들어 현재 치수 스타일로 두므로 상세도에 그리는 치수는 실제 1:1 mm 를 표시한다.
//! - `kscalc`: 볼트 체결력 · 축 설계 · 평행 키 · 베어링 수명 · 평기어 · V벨트 · 스프링(압축·인장·비틀림) · 덕트·풍량 8탭 계산과 도면 삽입용 요약표.
//! - 덕트 그리기(v5.23): `ductsection` · `ductline` · `ductelbow` · `ductreducer` · `ductroute` (`duct_draw.rs`) — 집진기 덕트를 원형 ØD/사각 W×H로 그리고 중심선에서 직관·엘보·레듀서를 자동 생성.
//!   베어링 동·정정격하중은 `data/bearing_rating.tsv`(NSK 카탈로그, 33종).
//!
//! 5.3 패치(v5.3) 범위 — 상세도 마우스 지정 개편(`detail_cmd.rs`):
//! - `INSERT` 블록(KS 부품 기본 삽입) 내부 도형을 삽입점·회전·배율·블록 기준점을 적용해 최대 8단계까지 펼쳐
//!   상세도에 확대한다(블록의 `KSP_DIM`·`KSP_CENTER` 도 부품 형상의 일부로 포함).
//! - 선택 영역 안에 확대할 도형이 없으면 빈 경계·지시 원을 그리지 않고 오류로 알린다.
//! - `도면에서 영역 지정`: 원본 중심(또는 첫 모서리) → 테두리(반지름)/반대쪽 모서리 → 배치 중심을
//!   도면에서 클릭한다. 배치 단계에서는 확대 결과를 커서에서 미리 보고, Enter 로 원본과 겹치지 않는
//!   추천 위치(`suggested_target`, 최소 20 mm 간격)를 받는다.
//!
//! 5.8 패치(v5.8) 범위 — 원 좌표표(`holetable.rs`, 명령 `ksholetable`):
//! - 도면의 원(선택 우선, 없으면 모델 공간 전체)의 기준점 기준 `(dx, dy)` 와 지름 `Ø=2r` 을
//!   제목 띠·머리글·`HAlign::Right` 숫자 정렬 표로 그리고, 각 원에 `H1, H2, …` 라벨과 짧은 지시선,
//!   지름별 수량 요약 줄을 `KS_HOLETABLE` 레이어에 넣는다. 선택적으로 CSV(`번호,X,Y,Ø`)를 쓴다(쓰기 루트 검사).
//!
//! 모든 계산·지오메트리는 순수 함수([`compute_fastener`], [`compute_hbeam`], [`compute_section`],
//! [`compute_special`], [`compute_hole`], [`compute_mech`])이고, 이 파일은 데이터 파싱, JSON 명령 실행(`ksparts`),
//! 대화상자의 캔버스 클릭 배치([`Session::start_ksparts_placement`])를 담당한다.
//! 상세도 명령(`detailview`)과 클릭 지정([`Session::start_detail_pick`])은 `detail_cmd.rs`, 지오메트리는 `detail.rs` 에 있다.
//! 공동 작업 표기: @mr-leeeee · 딱지 (Pickle AI).

use std::f64::consts::PI;
use std::sync::OnceLock;

use cadcraft_color::Color;
use cadcraft_doc::{EntityKind, HAlign, Line as DocLine, VAlign};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map, Value, json};

use super::sheetmetal::{Bounds2, format_number, text_width};
use super::{CommandSpec, bad, point_param};
use crate::cmd::draw::make_text;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

mod drawing;
pub use drawing::{KsDrawing, KsText};
mod drawing_hole;
mod drawing_special;
mod sections;
use sections::section_json;
pub use sections::{
    ANGLES_TSV, AngleKind, AngleSection, CHANNEL_TSV, ChannelSection, FLATBAR_MAX_B, FLATBAR_MAX_T, FLATBAR_TSV, FlatBarSection, PIPE_TSV, PipeKind,
    PipeSection, ROUNDBAR_TSV, RoundBarKind, RoundBarSection, SectionCategory, SectionInput, SectionProfile, SectionResult, TUBE_TSV, TubeKind,
    TubeSection, angle_names, angles, channel_names, channels, compute_section, custom_flatbar, default_angle_name, default_channel_name,
    default_flatbar_name, default_pipe_name, default_roundbar_name, default_tube_name, find_angle, find_channel, find_flatbar, find_pipe,
    find_roundbar, find_tube, flatbar_names, flatbars, guess_section_category, parse_section_params, pipe_names, pipes, roundbar_names, roundbars,
    tube_names, tubes,
};
mod block;
pub use block::{ATTR_TAGS, KsAttribs, LAYER_PART, block_name_for};
mod bom;
pub use bom::{BomRow, BomTable, CSV_HEADERS as BOM_CSV_HEADERS, bom_csv, insert_bom_table, scan_bom};
mod specials;
pub use specials::{
    Special, SpecialInput, SpecialKind, SpecialResult, compute_special, default_special_length, find_special, normalize_special_size, special_mass,
    special_sizes, specials,
};
mod holes;
pub use holes::{
    HoleFit, HoleInput, HoleKind, HoleResult, HoleRow, HoleView, PipeThread, SlotLength, compute_hole, default_hole_thickness, default_tap_depth,
    find_hole, hole_rows, hole_sizes, normalize_hole_size,
};
mod drawing_mech;
mod mech;
pub use mech::{
    BEARING_TSV, Bearing, KEY_LENGTHS, KEY_TSV, KeyWay, MechInput, MechKind, MechResult, MechView, ORING_CUSTOM_SERIES, ORING_TSV, ORing,
    ORingSeries, ORingService, SNAPRING_TSV, SnapRing, SnapRingType, bearings, compute_mech, custom_oring, default_key_length, default_mech_size,
    default_snapring_size, find_bearing, find_key, find_oring, find_snapring, keyways, mech_mass, mech_sizes, normalize_mech_size, oring_clearance,
    oring_matches_query, oring_row_series, oring_series_sizes, oring_table_rows, orings, parse_mech_params, snapring_sizes, snaprings,
};
mod calc;
pub use calc::{
    BEARING_RATING_TSV, BOLT_GRADES, BearingRating, BoltGrade, CalcInput, CalcRecommendation, CalcResult, CalcRow, CalcTab, DUCT_DUST_CLASSES,
    DUCT_NOMINAL_MM, DUCT_REF_STATES, DUCT_ROUGHNESS, DuctFlowMode, DuctRefState, DuctRoughness, DuctShape, DustClass, FRICTION_PRESETS, FlowRegime,
    GEAR_MATERIALS, GEAR_MODULES, KEY_MATERIALS, KeyMaterial, MMAQ_PA, SHAFT_MATERIALS, STANDARD_ATMOSPHERE_PA, ShaftMaterial, SpringEnd, SpringKind,
    VBELT_SECTIONS, VbeltSection, bearing_rating, bearing_ratings, bearing_sizes, bolt_grade, bolt_grade_for_size, bolt_sizes, calc_json,
    calc_table_drawing, compute_calc, compute_calc_json, darcy_friction_factor, duct_dust_class, duct_ref_state, duct_roughness, gear_material,
    huebscher_equivalent_mm, key_material, parse_calc_params, parse_magnification, recommend_calc, recommend_calc_json, shaft_material,
    spring_torsion_e_for_key, spring_torsion_e_gpa, sutherland_air_mu, translate_drawing, vbelt_section,
};
mod duct_draw;
pub use duct_draw::{DuctPrim, DuctSize, RoutePlan, build_duct_route};
mod detail;
pub use detail::{
    DETAIL_TARGET_MARGIN, DetailInput, DetailResult, DetailShape, DetailWindow, build_detail, default_detail_title, detail_dim_style_name,
    parse_detail_params, parse_scale_value, scale_label, suggested_target,
};
mod calc_cmd;
mod detail_cmd;
pub use detail_cmd::{DetailPickHandle, DetailPickStatus};
mod holetable;
pub use holetable::{
    CMD as HOLETABLE_CMD, DEFAULT_DECIMALS as HOLETABLE_DEFAULT_DECIMALS, DEFAULT_PREFIX as HOLETABLE_DEFAULT_PREFIX,
    DEFAULT_TEXT_HEIGHT as HOLETABLE_DEFAULT_TEXT_HEIGHT, DiameterCount, HoleSort, HoleTableInput, HoleTableResult, HoleTableRow, LAYER_HOLETABLE,
    XDATA_APP as HOLETABLE_XDATA_APP, compute_holetable, fmt_fixed as holetable_fmt_fixed, holetable_csv, is_holetable_entity,
    parse_holetable_params, summary_line as holetable_summary_line,
};

/// 외형선 레이어(흰색, 연속선).
pub const LAYER_OUTLINE: &str = "KSP_OUTLINE";
/// 가는 실선 레이어(회색): 나사산 골지름선·숨은선·해치.
pub const LAYER_THIN: &str = "KSP_THIN";
/// 중심선 레이어(빨강, CENTER 선종).
pub const LAYER_CENTER: &str = "KSP_CENTER";
/// 치수선·지시선·화살표 레이어(녹색).
pub const LAYER_DIM: &str = "KSP_DIM";
/// 치수 문자·표제 문자 레이어(노랑).
pub const LAYER_TEXT: &str = "KSP_TEXT";
/// 상세도 전용 레이어(청록): 확대한 형상과 경계 원/상자. 원본 영역에서 다시 상세도를 만들 때 제외한다.
pub const LAYER_DETAIL: &str = "KSP_DETAIL";

/// 체결류 TSV 데이터 (CC BY 4.0, 출처는 `data/README.md`).
pub const FASTENERS_TSV: &str = include_str!("ksparts/data/fasteners.tsv");
/// H형강 TSV 데이터 (utilunit.com/ko/jis-h-beams/, 2026-12-24).
pub const HBEAM_TSV: &str = include_str!("ksparts/data/hbeam.tsv");

// ---------------------------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------------------------

/// 체결류 부품 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// 육각볼트, 부분나사 (KS B 1002 부속서 = DIN 931 / ISO 4014).
    HexBoltPartial,
    /// 육각볼트, 전나사 (KS B 1002 부속서 = DIN 933 / ISO 4017).
    HexBoltFull,
    /// 육각너트 (KS B 1012 부속서 = DIN 934 / ISO 4032).
    HexNut,
    /// 평와샤 (KS B 1326 부속서 = DIN 125-A / ISO 7089).
    PlainWasher,
    /// 스프링와샤 (KS B 1324 = DIN 127-A).
    SpringWasher,
    /// 렌치볼트 / 육각구멍붙이 볼트 (KS B 1176 = DIN 912 / ISO 4762).
    SocketScrew,
}

/// Every part kind, in dialog order.
pub const KINDS: [PartKind; 6] =
    [PartKind::HexBoltPartial, PartKind::HexBoltFull, PartKind::HexNut, PartKind::PlainWasher, PartKind::SpringWasher, PartKind::SocketScrew];

impl PartKind {
    /// JSON `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            PartKind::HexBoltPartial => "hex_bolt_partial",
            PartKind::HexBoltFull => "hex_bolt_full",
            PartKind::HexNut => "hex_nut",
            PartKind::PlainWasher => "plain_washer",
            PartKind::SpringWasher => "spring_washer",
            PartKind::SocketScrew => "socket_screw",
        }
    }

    /// Parse a `kind` key (short aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match k.as_str() {
            "hex_bolt_partial" | "hex_bolt" | "bolt" | "bolt_partial" | "육각볼트(부분나사)" => PartKind::HexBoltPartial,
            "hex_bolt_full" | "bolt_full" | "tap_bolt" | "육각볼트(전나사)" => PartKind::HexBoltFull,
            "hex_nut" | "nut" | "육각너트" => PartKind::HexNut,
            "plain_washer" | "washer" | "flat_washer" | "평와샤" | "평와셔" => PartKind::PlainWasher,
            "spring_washer" | "swasher" | "스프링와샤" | "스프링와셔" => PartKind::SpringWasher,
            "socket_screw" | "socket" | "cap_screw" | "l_wrench_bolt" | "렌치볼트" => PartKind::SocketScrew,
            _ => return None,
        })
    }

    /// Korean dialog label.
    pub fn label(self) -> &'static str {
        match self {
            PartKind::HexBoltPartial => "육각볼트 (부분나사)",
            PartKind::HexBoltFull => "육각볼트 (전나사)",
            PartKind::HexNut => "육각너트",
            PartKind::PlainWasher => "평와샤",
            PartKind::SpringWasher => "스프링와샤",
            PartKind::SocketScrew => "렌치볼트 (육각구멍붙이)",
        }
    }

    /// Standard name of this kind in `series`.
    pub fn standard(self, series: Series) -> &'static str {
        match (self, series) {
            (PartKind::HexBoltPartial, Series::Ks) => "KS B 1002 부속서 (DIN 931)",
            (PartKind::HexBoltPartial, Series::Iso) => "ISO 4014",
            (PartKind::HexBoltFull, Series::Ks) => "KS B 1002 부속서 (DIN 933)",
            (PartKind::HexBoltFull, Series::Iso) => "ISO 4017",
            (PartKind::HexNut, Series::Ks) => "KS B 1012 부속서 (DIN 934)",
            (PartKind::HexNut, Series::Iso) => "ISO 4032",
            (PartKind::PlainWasher, Series::Ks) => "KS B 1326 부속서 (DIN 125-A)",
            (PartKind::PlainWasher, Series::Iso) => "ISO 7089",
            (PartKind::SpringWasher, _) => "KS B 1324 (DIN 127-A)",
            (PartKind::SocketScrew, Series::Ks) => "KS B 1176 (DIN 912)",
            (PartKind::SocketScrew, Series::Iso) => "ISO 4762",
        }
    }

    /// Whether the part has a shank length `L` (bolt-like).
    pub fn is_bolt_like(self) -> bool {
        matches!(self, PartKind::HexBoltPartial | PartKind::HexBoltFull | PartKind::SocketScrew)
    }

    /// Whether a set assembly (bolt + plain washer + spring washer + nut) applies — hex bolts only.
    pub fn supports_set(self) -> bool {
        matches!(self, PartKind::HexBoltPartial | PartKind::HexBoltFull)
    }
}

/// Standard series: KS annex (DIN family) or ISO.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Series {
    /// KS 부속서 (DIN 계열).
    Ks,
    /// ISO 대변.
    Iso,
}

impl Series {
    /// JSON `series` key.
    pub fn key(self) -> &'static str {
        match self {
            Series::Ks => "ks",
            Series::Iso => "iso",
        }
    }

    /// Parse a series key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase();
        Some(match k.as_str() {
            "ks" | "ks_annex" | "din" | "부속서" | "ks 부속서" | "ks부속서" => Series::Ks,
            "iso" | "iso_대변" => Series::Iso,
            _ => return None,
        })
    }

    /// Dialog label.
    pub fn label(self) -> &'static str {
        match self {
            Series::Ks => "KS 부속서",
            Series::Iso => "ISO",
        }
    }
}

impl std::fmt::Display for Series {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Insertion mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertMode {
    /// Single part.
    Single,
    /// Ball + plain washer + spring washer + nut assembly.
    Set,
}

impl InsertMode {
    /// JSON `mode` key.
    pub fn key(self) -> &'static str {
        match self {
            InsertMode::Single => "single",
            InsertMode::Set => "set",
        }
    }

    /// Parse a mode key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match k.as_str() {
            "single" | "part" | "단품" => InsertMode::Single,
            "set" | "assembly" | "세트" | "세트조립" | "세트_조립" => InsertMode::Set,
            _ => return None,
        })
    }

    /// Dialog label.
    pub fn label(self) -> &'static str {
        match self {
            InsertMode::Single => "단품",
            InsertMode::Set => "세트 조립",
        }
    }
}

impl std::fmt::Display for PartKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Which view of a fastener is drawn (default: the single clean front view).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FastenerView {
    /// Front elevation along the bolt axis (head / shank / washer / nut stack).
    Front,
    /// Side (end) view looking along the axis (hexagon face, thread circles).
    Side,
    /// Front elevation with the side view beside it.
    Both,
}

impl FastenerView {
    /// Every view, in dialog order.
    pub const ALL: [FastenerView; 3] = [FastenerView::Front, FastenerView::Side, FastenerView::Both];

    /// JSON `view` key.
    pub fn key(self) -> &'static str {
        match self {
            FastenerView::Front => "front",
            FastenerView::Side => "side",
            FastenerView::Both => "both",
        }
    }

    /// Parse a `view` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "front" | "elevation" | "정면" => FastenerView::Front,
            "side" | "end" | "측면" | "단면" => FastenerView::Side,
            "both" | "front+side" | "정면+측면" | "측면+정면" => FastenerView::Both,
            _ => return None,
        })
    }
}

/// Which view of an H-beam / I-beam is drawn (default: the section only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BeamView {
    /// Cross-section with the four fillet arcs.
    Section,
    /// Elevation over the beam length `L`.
    Elevation,
    /// Section with the length elevation beside it.
    Both,
}

impl BeamView {
    /// Every view, in dialog order.
    pub const ALL: [BeamView; 3] = [BeamView::Section, BeamView::Elevation, BeamView::Both];

    /// JSON `view` key.
    pub fn key(self) -> &'static str {
        match self {
            BeamView::Section => "section",
            BeamView::Elevation => "elevation",
            BeamView::Both => "both",
        }
    }

    /// Parse a `view` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "section" | "단면" => BeamView::Section,
            "elevation" | "front" | "side" | "입면" | "정면" | "입면(정면)" => BeamView::Elevation,
            "both" | "section+elevation" | "단면+입면" | "입면+단면" => BeamView::Both,
            _ => return None,
        })
    }
}

/// Optional annotation layers of an inserted drawing. The defaults give a clean part block:
/// centre line on, everything else off (the title, dimensions and plate are dialog-only unless
/// switched on), inserted as one DXF block (`BLOCK`/`INSERT` + `ATTDEF`/`ATTRIB`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawOptions {
    /// Draw the centre lines (default `true`).
    pub include_center: bool,
    /// Draw the dimension lines and dimension labels (default `false`).
    pub include_dims: bool,
    /// Draw the title and summary text block, warnings included (default `false`).
    pub include_title: bool,
    /// Draw the clamped plate section and its hatch in the set assembly (default `false`).
    pub include_plate: bool,
    /// Wrap the part into one block reference with its attributes (default `true`, 3rd patch).
    /// `false` inserts the loose geometry on the KSP layers as the 1st/2nd patches did.
    pub include_block: bool,
}

impl Default for DrawOptions {
    fn default() -> Self {
        DrawOptions { include_center: true, include_dims: false, include_title: false, include_plate: false, include_block: true }
    }
}

impl DrawOptions {
    /// JSON object of the options.
    pub fn to_json(self) -> Value {
        json!({
            "center": self.include_center,
            "dims": self.include_dims,
            "title": self.include_title,
            "plate": self.include_plate,
            "block": self.include_block,
        })
    }
}

/// Check verdict, ordered `Ok < Warn < Ng` so `max` combines them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Pass / information.
    Ok,
    /// Review recommended.
    Warn,
    /// Does not fit (e.g. bolt too short).
    Ng,
}

impl Verdict {
    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::Warn => "warn",
            Verdict::Ng => "ng",
        }
    }

    /// Badge label.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Ok => "OK",
            Verdict::Warn => "주의",
            Verdict::Ng => "NG",
        }
    }
}

/// H-beam family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HBeamGroup {
    /// Wide flange (광폭).
    Hw,
    /// Medium flange (중간폭).
    Hm,
    /// Narrow flange (협폭).
    Hn,
    /// I형강 (테이퍼 플랜지).
    I,
}

/// Every H-beam group, in dialog order.
pub const HBEAM_GROUPS: [HBeamGroup; 4] = [HBeamGroup::Hw, HBeamGroup::Hm, HBeamGroup::Hn, HBeamGroup::I];

impl HBeamGroup {
    /// Data `group` key and dialog label.
    pub fn key(self) -> &'static str {
        match self {
            HBeamGroup::Hw => "HW",
            HBeamGroup::Hm => "HM",
            HBeamGroup::Hn => "HN",
            HBeamGroup::I => "I",
        }
    }

    /// Parse a group key.
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "HW" => HBeamGroup::Hw,
            "HM" => HBeamGroup::Hm,
            "HN" => HBeamGroup::Hn,
            "I" | "I형강" => HBeamGroup::I,
            _ => return None,
        })
    }

    /// Korean dialog label.
    pub fn label(self) -> &'static str {
        match self {
            HBeamGroup::Hw => "HW (광폭)",
            HBeamGroup::Hm => "HM (중간폭)",
            HBeamGroup::Hn => "HN (협폭)",
            HBeamGroup::I => "I형강 (테이퍼 플랜지)",
        }
    }

    /// Short Korean description of the section.
    pub fn description(self) -> &'static str {
        match self {
            HBeamGroup::Hw => "광폭 H형강",
            HBeamGroup::Hm => "중간폭 H형강",
            HBeamGroup::Hn => "협폭 H형강",
            HBeamGroup::I => "I형강",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Static data
// ---------------------------------------------------------------------------------------------

/// One row of `fasteners.tsv` (dimensions in mm; `None` = not applicable).
#[derive(Clone, Debug, PartialEq)]
pub struct Fastener {
    /// Part kind.
    pub kind: PartKind,
    /// Series (`ks` or `iso`).
    pub series: Series,
    /// Call size, e.g. `M12`.
    pub size: String,
    /// Nominal thread diameter (mm).
    pub d: f64,
    /// Pitch (mm).
    pub p: Option<f64>,
    /// Width across flats (head / nut) or hex socket width, mm.
    pub s: Option<f64>,
    /// Width across corners (min), mm.
    pub e: Option<f64>,
    /// Head height `k` (bolt/screw) or nut height `m`, mm.
    pub k: Option<f64>,
    /// Fillet radius under the head `r_min`, mm.
    pub r: Option<f64>,
    /// Max shank diameter `da_max`, mm.
    pub da: Option<f64>,
    /// Min bearing face diameter `dw_min`, mm.
    pub dw: Option<f64>,
    /// Socket screw head diameter `dk`, mm.
    pub dk: Option<f64>,
    /// Socket depth `w_min`, mm.
    pub depth: Option<f64>,
    /// Washer bore `d1`, mm.
    pub d1: Option<f64>,
    /// Washer outside diameter `d2`, mm.
    pub d2: Option<f64>,
    /// Washer thickness `h` (plain) or `s` (spring), mm.
    pub h: Option<f64>,
}

/// One row of `hbeam.tsv`.
#[derive(Clone, Debug, PartialEq)]
pub struct HBeam {
    /// Section designation, e.g. `H-200×200×8×12`.
    pub name: String,
    /// Family group.
    pub group: HBeamGroup,
    /// Overall depth `H` (mm).
    pub h: f64,
    /// Flange width `B` (mm).
    pub b: f64,
    /// Web thickness `t1` (mm).
    pub t1: f64,
    /// Flange thickness `t2` (mm).
    pub t2: f64,
    /// Fillet radius `r` (mm) — KS value when the source lists one, else JIS.
    pub r: f64,
    /// JIS fillet radius listed by the source, when present (mm).
    pub r_jis: Option<f64>,
    /// Cross-section area (cm²).
    pub area_cm2: f64,
    /// Unit mass (kg/m).
    pub weight_kg_m: f64,
    /// True when the unit mass was derived as `area × 0.785` (source listed neither weight).
    pub weight_derived: bool,
}

fn opt_f(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() { None } else { t.parse::<f64>().ok().filter(|v| v.is_finite()) }
}

fn parse_fastener_line(line: &str) -> Option<Fastener> {
    let c: Vec<&str> = line.split('\t').collect();
    if c.len() < 16 {
        return None;
    }
    let kind = PartKind::from_key(c[0])?;
    let series = Series::from_key(c[1])?;
    let d = opt_f(c[3])?;
    Some(Fastener {
        kind,
        series,
        size: c[2].trim().to_string(),
        d,
        p: opt_f(c[4]),
        s: opt_f(c[5]),
        e: opt_f(c[6]),
        k: opt_f(c[7]),
        r: opt_f(c[8]),
        da: opt_f(c[9]),
        dw: opt_f(c[10]),
        dk: opt_f(c[11]),
        depth: opt_f(c[12]),
        d1: opt_f(c[13]),
        d2: opt_f(c[14]),
        h: opt_f(c[15]),
    })
}

fn parse_fasteners() -> Vec<Fastener> {
    FASTENERS_TSV.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(parse_fastener_line).collect()
}

/// H-section area from the KS fillet radius: `2·B·t2 + (H − 2·t2)·t1 + (4 − π)·r²` in cm².
pub fn hbeam_area_cm2(h: f64, b: f64, t1: f64, t2: f64, r: f64) -> f64 {
    (2.0 * b * t2 + (h - 2.0 * t2) * t1 + (4.0 - PI) * r * r) / 100.0
}

fn parse_hbeam_line(line: &str) -> Option<HBeam> {
    let c: Vec<&str> = line.split('\t').collect();
    if c.len() < 11 {
        return None;
    }
    let group = HBeamGroup::from_key(c[1])?;
    let (h, b, t1, t2) = (opt_f(c[2])?, opt_f(c[3])?, opt_f(c[4])?, opt_f(c[5])?);
    let r_ks = opt_f(c[6]);
    let r_jis = opt_f(c[7]);
    let r = r_ks.or(r_jis)?;
    let area_jis = opt_f(c[8]);
    let weight_ks = opt_f(c[9]);
    let weight_jis = opt_f(c[10]);
    // H형강 is parallel-flanged: the area follows the KS fillet radius. I형강 has tapered flanges,
    // where the formula misses the slope, so the source table's JIS area/weight is used as is.
    let (area_cm2, weight_kg_m, weight_derived) = if group == HBeamGroup::I {
        let a = area_jis.unwrap_or_else(|| hbeam_area_cm2(h, b, t1, t2, r));
        match weight_jis.or(weight_ks) {
            Some(w) => (a, w, false),
            None => (a, a * 0.785, true),
        }
    } else {
        let a = hbeam_area_cm2(h, b, t1, t2, r);
        match weight_ks.or(weight_jis) {
            Some(w) => (a, w, false),
            None => (a, a * 0.785, true),
        }
    };
    Some(HBeam { name: c[0].trim().to_string(), group, h, b, t1, t2, r, r_jis, area_cm2, weight_kg_m, weight_derived })
}

fn parse_hbeams() -> Vec<HBeam> {
    HBEAM_TSV.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(parse_hbeam_line).collect()
}

/// All embedded fastener rows (320 rows: kind × series × size), parsed once.
pub fn fasteners() -> &'static [Fastener] {
    static LIST: OnceLock<Vec<Fastener>> = OnceLock::new();
    LIST.get_or_init(parse_fasteners)
}

/// All embedded KS D 3502 H-beam / I-beam rows (122 rows), parsed once.
pub fn hbeams() -> &'static [HBeam] {
    static LIST: OnceLock<Vec<HBeam>> = OnceLock::new();
    LIST.get_or_init(parse_hbeams)
}

/// Normalise a call size (`"12"`, `"m12"` → `"M12"`).
pub fn normalize_size(s: &str) -> String {
    let t = s.trim().to_ascii_uppercase();
    if t.starts_with('M') { t } else { format!("M{t}") }
}

/// Look up one fastener spec row.
pub fn find_fastener(kind: PartKind, series: Series, size: &str) -> Option<&'static Fastener> {
    let size = normalize_size(size);
    fasteners().iter().find(|f| f.kind == kind && f.series == series && f.size == size)
}

/// Sizes offered for `kind` in `series`, ascending by nominal diameter.
pub fn sizes_of(kind: PartKind, series: Series) -> Vec<&'static str> {
    let mut v: Vec<&'static Fastener> = fasteners().iter().filter(|f| f.kind == kind && f.series == series).collect();
    v.sort_by(|a, b| a.d.total_cmp(&b.d).then_with(|| a.size.cmp(&b.size)));
    v.into_iter().map(|f| f.size.as_str()).collect()
}

/// Normalise an H-beam name for lookup (`h-200x200x8x12`, spaces → `H-200×200×8×12`).
pub fn normalize_hbeam_name(s: &str) -> String {
    let mut t = s.trim().to_ascii_uppercase().replace([' ', '\t'], "").replace('X', "×");
    if !t.starts_with("H-") && !t.starts_with("I-") && t.contains('×') {
        t = format!("H-{t}");
    }
    t
}

/// Look up one H-beam by its designation.
pub fn find_hbeam(name: &str) -> Option<&'static HBeam> {
    let n = normalize_hbeam_name(name);
    hbeams().iter().find(|b| normalize_hbeam_name(&b.name) == n)
}

/// H-beam designations, optionally limited to one group.
pub fn hbeam_names(group: Option<HBeamGroup>) -> Vec<&'static str> {
    hbeams().iter().filter(|b| group.is_none_or(|g| b.group == g)).map(|b| b.name.as_str()).collect()
}

/// Default bolt length for a dialog: 5 mm steps of at least 2.5d (minimum 20 mm).
pub fn default_bolt_length(part: &Fastener) -> f64 {
    let raw = (2.5 * part.d).max(20.0);
    (raw / 5.0).ceil() * 5.0
}

/// Which set components (plain washer, spring washer, nut) are missing for `kind`/`series`/`size`.
/// Korean component names are returned in that order; empty means a full set can be built.
pub fn set_missing(kind: PartKind, series: Series, size: &str) -> Vec<&'static str> {
    if !kind.supports_set() {
        return vec![];
    }
    let mut out = Vec::new();
    if find_fastener(PartKind::PlainWasher, series, size).is_none() {
        out.push("평와샤");
    }
    if find_fastener(PartKind::SpringWasher, series, size).is_none() {
        out.push("스프링와샤");
    }
    if find_fastener(PartKind::HexNut, series, size).is_none() {
        out.push("육각너트");
    }
    out
}

/// Minimum set-assembly bolt length for `kind`/`series`/`size`: `T + h(평와샤) + h(스프링와샤) + m(너트) + 2P`.
/// `None` when the size has no complete set or no pitch.
pub fn min_set_length(kind: PartKind, series: Series, size: &str, plate_t: f64) -> Option<f64> {
    if !kind.supports_set() || !set_missing(kind, series, size).is_empty() || !plate_t.is_finite() || plate_t <= 0.0 {
        return None;
    }
    let bolt = find_fastener(kind, series, size)?;
    let plain = find_fastener(PartKind::PlainWasher, series, size)?;
    let spring = find_fastener(PartKind::SpringWasher, series, size)?;
    let nut = find_fastener(PartKind::HexNut, series, size)?;
    Some(plate_t + plain.h? + spring.h? + nut.k? + 2.0 * bolt.p?)
}

/// Recommended bolt length `L` for a set assembly with grip length `T`: [`min_set_length`]
/// (`T + h(평와샤) + h(스프링와샤) + m(너트) + 2P`) rounded up to a 5 mm step — the same step KS bolt
/// lengths and the palette's length box use. `None` when the size has no complete set.
/// Used by the palette (changing `T`) and the canvas grip drag, so the placed block's attributes
/// (`SPEC`, `LENGTH`, `UNIT_MASS`, `MASS`) and the BOM always match the resulting `L`.
pub fn set_length_for_grip(kind: PartKind, series: Series, size: &str, plate_t: f64) -> Option<f64> {
    min_set_length(kind, series, size, plate_t).map(|m| (m / 5.0).ceil() * 5.0)
}

// ---------------------------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------------------------

/// One check line shown in the dialog and returned as JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct KsCheck {
    /// Stable id.
    pub id: &'static str,
    /// Short Korean label.
    pub label: &'static str,
    /// Verdict.
    pub verdict: Verdict,
    /// Explanation with numbers.
    pub message: String,
}

/// Set assembly parts (plain washer, spring washer, nut) for a bolt.
#[derive(Clone, Debug, PartialEq)]
pub struct SetParts {
    /// 평와샤.
    pub plain: Fastener,
    /// 스프링와샤.
    pub spring: Fastener,
    /// 육각너트.
    pub nut: Fastener,
}

/// Input of a fastener drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct FastenerInput {
    /// Part kind.
    pub kind: PartKind,
    /// Series.
    pub series: Series,
    /// Call size (`M12`).
    pub size: String,
    /// Bolt/screw length `L` (mm); ignored for nuts and washers.
    pub length: f64,
    /// Insertion mode.
    pub mode: InsertMode,
    /// Clamped plate thickness `T` (mm), used in [`InsertMode::Set`]: the washers and nut are
    /// placed behind a gap of this thickness; the plate itself is drawn only with
    /// [`DrawOptions::include_plate`].
    pub plate_t: f64,
    /// View drawn (default [`FastenerView::Front`]).
    pub view: FastenerView,
    /// Optional annotation layers (default: clean part, centre line only).
    pub options: DrawOptions,
    /// Rotation of the whole drawing about the insertion point, degrees counter-clockwise
    /// (default 0; the palette's `회전 90°` button adds 90° each click).
    pub rotation_deg: f64,
}

/// Complete result of one fastener drawing.
#[derive(Clone, Debug)]
pub struct FastenerResult {
    /// Input.
    pub input: FastenerInput,
    /// The selected part's data row.
    pub part: Fastener,
    /// Title line (size × length, part, standard).
    pub title: String,
    /// Second title line (thread style / key dimensions).
    pub subtitle: String,
    /// Threaded length drawn from the bolt end (mm).
    pub thread_length: f64,
    /// Reference thread length for the length class before clamping to `L` (mm).
    pub thread_b_ref: f64,
    /// Thread root (minor) diameter `d3 = d − 1.2269P` (mm).
    pub minor_d: f64,
    /// Set components when `mode == Set`.
    pub set_parts: Option<SetParts>,
    /// Clamped stack thickness `T + h + h + m` (mm) in set mode.
    pub stack: Option<f64>,
    /// Minimum recommended bolt length `stack + 2P` (mm) in set mode.
    pub min_length: Option<f64>,
    /// Protrusion `L − stack` (mm) in set mode.
    pub protrusion: Option<f64>,
    /// Approximate mass of one piece (kg; whole set in set mode) — steel 7.85 g/cm³.
    pub mass_kg: f64,
    /// Overall verdict (worst check).
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines for the dialog.
    pub summary: Vec<String>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

/// Input of an H-beam drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct HBeamInput {
    /// Designation, e.g. `H-200×200×8×12`.
    pub name: String,
    /// Length (mm) of the elevation view(s); ignored by [`BeamView::Section`].
    pub length: f64,
    /// View drawn (default [`BeamView::Section`]).
    pub view: BeamView,
    /// Optional annotation layers (default: clean section, centre lines only).
    pub options: DrawOptions,
    /// Rotation of the whole drawing about the insertion point, degrees counter-clockwise
    /// (default 0).
    pub rotation_deg: f64,
}

/// Complete result of one H-beam drawing.
#[derive(Clone, Debug)]
pub struct HBeamResult {
    /// Input.
    pub input: HBeamInput,
    /// The selected section's data row.
    pub beam: HBeam,
    /// Title line.
    pub title: String,
    /// Total mass for `length` (kg); `None` when length is 0.
    pub total_kg: Option<f64>,
    /// Overall verdict.
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines for the dialog.
    pub summary: Vec<String>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

fn show(v: f64) -> String {
    if v.is_finite() { format_number(v) } else { format!("{v}") }
}

fn fmt(v: f64) -> String {
    format_number(v)
}

/// Reference thread length of a partially threaded hex bolt: `2d+6` (L ≤ 125), `2d+12` (L ≤ 200),
/// `2d+25` (L > 200).
pub fn thread_length_ref(d: f64, length: f64) -> f64 {
    if length <= 125.0 {
        2.0 * d + 6.0
    } else if length <= 200.0 {
        2.0 * d + 12.0
    } else {
        2.0 * d + 25.0
    }
}

fn not_found_message(kind: PartKind, series: Series, size: &str) -> String {
    let sizes = sizes_of(kind, series);
    let range = match (sizes.first(), sizes.last()) {
        (Some(a), Some(b)) if a == b => (*a).to_string(),
        (Some(a), Some(b)) => format!("{a}~{b}"),
        _ => "없음".to_string(),
    };
    format!("`{}`은(는) {} · {} 규격에 없습니다 (지원 호칭: {range}, {}종)", normalize_size(size), kind.label(), series.label(), sizes.len())
}

/// Whether `kind`/`series`/`size` is a valid call size.
pub fn fastener_exists(kind: PartKind, series: Series, size: &str) -> bool {
    find_fastener(kind, series, size).is_some()
}

// ---------------------------------------------------------------------------------------------
// Fastener calculation
// ---------------------------------------------------------------------------------------------

/// Compute a fastener (single part or set assembly) and its 1:1 drawing.
/// Invalid inputs return `Err` with a Korean message and no drawing.
pub fn compute_fastener(inp: &FastenerInput) -> std::result::Result<FastenerResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let part = find_fastener(inp.kind, inp.series, &inp.size).ok_or_else(|| not_found_message(inp.kind, inp.series, &inp.size))?.clone();
    let size = part.size.clone();
    let d = part.d;
    let p = part.p.unwrap_or(0.0);
    let (length, thread_b_ref, thread_length) = fastener_lengths(inp, &part)?;
    let minor_d = if p > 0.0 { d - 1.2269 * p } else { d };
    let set_parts = set_assembly_parts(inp, &size)?;
    let stack = set_parts.as_ref().map(|s| inp.plate_t + s.plain.h.unwrap_or(0.0) + s.spring.h.unwrap_or(0.0) + s.nut.k.unwrap_or(0.0));
    let min_length = stack.map(|st| st + 2.0 * p);
    let protrusion = stack.map(|st| length - st);
    let mass_kg = fastener_mass(&part, length, set_parts.as_ref());
    let checks = fastener_checks(inp, &part, length, thread_b_ref, stack, min_length, protrusion);
    let verdict = checks.iter().map(|c| c.verdict).max().unwrap_or(Verdict::Ok);
    let title = fastener_title(inp, &part, length);
    let subtitle = fastener_subtitle(inp, &part, thread_length, minor_d);
    let summary = fastener_summary(inp, &part, thread_length, thread_b_ref, minor_d, set_parts.as_ref(), stack, min_length, protrusion);
    let mut res = FastenerResult {
        input: FastenerInput { length, ..inp.clone() },
        part,
        title,
        subtitle,
        thread_length,
        thread_b_ref,
        minor_d,
        set_parts,
        stack,
        min_length,
        protrusion,
        mass_kg,
        verdict,
        checks,
        summary,
        drawing: KsDrawing::empty(),
    };
    res.drawing = drawing::build_fastener(&res);
    res.drawing = drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

/// Validates `L` and `T` and returns `(length, thread_b_ref, thread_length)`. Non-bolt kinds use
/// length 0 and no thread length.
fn fastener_lengths(inp: &FastenerInput, part: &Fastener) -> std::result::Result<(f64, f64, f64), String> {
    if !part.kind.is_bolt_like() {
        return Ok((0.0, 0.0, 0.0));
    }
    let l = inp.length;
    if !l.is_finite() || l <= 0.0 || l > 5000.0 {
        return Err(format!("볼트 길이 L은(는) 0보다 크고 5000 mm 이하여야 합니다 (입력: {})", show(l)));
    }
    let d = part.d;
    let (b_ref, b) = match part.kind {
        PartKind::HexBoltPartial => {
            let r = thread_length_ref(d, l);
            (r, r.min(l))
        }
        _ => (l, l),
    };
    Ok((l, b_ref, b))
}

/// Set assembly components for `mode == Set`; validates `T` and completeness.
fn set_assembly_parts(inp: &FastenerInput, size: &str) -> std::result::Result<Option<SetParts>, String> {
    if inp.mode != InsertMode::Set {
        return Ok(None);
    }
    if !inp.kind.supports_set() {
        return Err(format!("{} 단품은 세트 조립을 지원하지 않습니다 (세트 조립: 육각볼트 + 평와샤 + 스프링와샤 + 너트)", inp.kind.label()));
    }
    let t = inp.plate_t;
    if !t.is_finite() || t <= 0.0 || t > 1000.0 {
        return Err(format!("판 두께 T은(는) 0보다 크고 1000 mm 이하여야 합니다 (입력: {})", show(t)));
    }
    let missing = set_missing(inp.kind, inp.series, size);
    if !missing.is_empty() {
        return Err(format!(
            "{} {} {} 호칭은 {} 데이터가 없어 세트 조립을 만들 수 없습니다",
            inp.series.label(),
            inp.kind.label(),
            size,
            missing.join("·")
        ));
    }
    let get = |kind: PartKind| -> std::result::Result<Fastener, String> {
        find_fastener(kind, inp.series, size).cloned().ok_or_else(|| format!("{size} {} 데이터가 없습니다", kind.label()))
    };
    let parts = SetParts { plain: get(PartKind::PlainWasher)?, spring: get(PartKind::SpringWasher)?, nut: get(PartKind::HexNut)? };
    if parts.plain.h.is_none() || parts.spring.h.is_none() || parts.nut.k.is_none() || inp_has_no_pitch(inp, size) {
        return Err(format!("{size} 세트 조립에 필요한 두께·높이 데이터가 일부 없습니다"));
    }
    Ok(Some(parts))
}

fn inp_has_no_pitch(inp: &FastenerInput, size: &str) -> bool {
    find_fastener(inp.kind, inp.series, size).is_none_or(|f| f.p.is_none())
}

fn fastener_checks(
    inp: &FastenerInput,
    part: &Fastener,
    length: f64,
    thread_b_ref: f64,
    stack: Option<f64>,
    min_length: Option<f64>,
    protrusion: Option<f64>,
) -> Vec<KsCheck> {
    let mut checks = Vec::new();
    let p = part.p.unwrap_or(0.0);
    if let (Some(stack), Some(min_length), Some(protrusion)) = (stack, min_length, protrusion) {
        let engage_ok = protrusion > 1e-9;
        checks.push(KsCheck {
            id: "engage",
            label: "너트 체결",
            verdict: if engage_ok { Verdict::Ok } else { Verdict::Ng },
            message: if engage_ok {
                format!("L={} mm ≥ 조립 두께 {} mm (T={} + 와셔·너트)", fmt(length), fmt(stack), fmt(inp.plate_t))
            } else {
                format!("너트 체결 부족: L={} mm < 조립 두께 {} mm (모자람 {} mm)", fmt(length), fmt(stack), fmt(-protrusion))
            },
        });
        let two_p = 2.0 * p;
        let (v, msg) = if protrusion + 1e-9 >= two_p {
            (Verdict::Ok, format!("나사 돌출 {} mm ≥ 권장 2산 {} mm", fmt(protrusion), fmt(two_p)))
        } else if protrusion > 1e-9 {
            (Verdict::Warn, format!("나사 돌출 {} mm < 권장 2산 {} mm — 볼트를 조금 더 길게", fmt(protrusion), fmt(two_p)))
        } else {
            (Verdict::Ng, format!("볼트 끝이 너트 끝면에 닿지 못합니다 (돌출 {} mm, 권장 ≥ {} mm)", fmt(protrusion), fmt(two_p)))
        };
        checks.push(KsCheck { id: "protrusion", label: "나사 돌출", verdict: v, message: msg });
        checks.push(KsCheck {
            id: "min_length",
            label: "최소 권장 길이",
            verdict: Verdict::Ok,
            message: format!("최소 권장 L = 조립 두께 {} mm + 2산 {} mm = {} mm", fmt(stack), fmt(two_p), fmt(min_length)),
        });
    } else if part.kind.is_bolt_like() {
        if let Some(k) = part.k
            && length < k
        {
            checks.push(KsCheck {
                id: "length",
                label: "볼트 길이",
                verdict: Verdict::Warn,
                message: format!("볼트 길이 L={} mm < 머리 높이 k={} mm", fmt(length), fmt(k)),
            });
        }
        if part.kind == PartKind::HexBoltPartial && length <= thread_b_ref + 1e-9 {
            checks.push(KsCheck {
                id: "thread",
                label: "나사부",
                verdict: Verdict::Ok,
                message: format!("L({}) ≤ 기준 나사부 길이 b({})라 나사부가 볼트 끝까지 이어집니다 (전나사 표시)", fmt(length), fmt(thread_b_ref)),
            });
        }
    }
    checks
}

fn fastener_title(_inp: &FastenerInput, part: &Fastener, length: f64) -> String {
    let spec = if part.kind.is_bolt_like() { format!("{}×{}", part.size, fmt(length)) } else { part.size.clone() };
    format!("{spec} {} · {}", part.kind.label(), part.kind.standard(part.series))
}

fn fastener_subtitle(_inp: &FastenerInput, part: &Fastener, thread_length: f64, minor_d: f64) -> String {
    match part.kind {
        PartKind::HexBoltPartial | PartKind::HexBoltFull => format!(
            "d={} P={} s={} e={} k={} · 나사부 b={} · 나사산: KS 제도 단순선 (골지름 d3={})",
            fmt(part.d),
            fmt(part.p.unwrap_or(0.0)),
            fmt(part.s.unwrap_or(0.0)),
            fmt(part.e.unwrap_or(0.0)),
            fmt(part.k.unwrap_or(0.0)),
            fmt(thread_length),
            fmt(minor_d)
        ),
        PartKind::SocketScrew => format!(
            "d={} P={} dk={} k={} 육각구멍 s={} 깊이={} · 나사부 b={} · 나사산: KS 단순선 (d3={})",
            fmt(part.d),
            fmt(part.p.unwrap_or(0.0)),
            fmt(part.dk.unwrap_or(0.0)),
            fmt(part.k.unwrap_or(0.0)),
            fmt(part.s.unwrap_or(0.0)),
            fmt(part.depth.unwrap_or(0.0)),
            fmt(thread_length),
            fmt(minor_d)
        ),
        PartKind::HexNut => format!(
            "d={} P={} s={} e={} m={} · 나사산: KS 제도 단순선 (안지름 D1={})",
            fmt(part.d),
            fmt(part.p.unwrap_or(0.0)),
            fmt(part.s.unwrap_or(0.0)),
            fmt(part.e.unwrap_or(0.0)),
            fmt(part.k.unwrap_or(0.0)),
            fmt(part.d - 1.0825 * part.p.unwrap_or(0.0))
        ),
        PartKind::PlainWasher | PartKind::SpringWasher => {
            format!(
                "d1={} d2={} 두께 h={} · KS B 1324/B 1326 와셔",
                fmt(part.d1.unwrap_or(0.0)),
                fmt(part.d2.unwrap_or(0.0)),
                fmt(part.h.unwrap_or(0.0))
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fastener_summary(
    inp: &FastenerInput,
    part: &Fastener,
    thread_length: f64,
    thread_b_ref: f64,
    minor_d: f64,
    set_parts: Option<&SetParts>,
    stack: Option<f64>,
    min_length: Option<f64>,
    protrusion: Option<f64>,
) -> Vec<String> {
    let mut out = vec![format!("{} — {}", part.kind.label(), part.kind.standard(part.series))];
    if part.kind.is_bolt_like() {
        out.push(format!(
            "d {} · P {} · s {} · e {} · k {} · r {}",
            fmt(part.d),
            fmt(part.p.unwrap_or(0.0)),
            fmt(part.s.unwrap_or(0.0)),
            fmt(part.e.unwrap_or(0.0)),
            fmt(part.k.unwrap_or(0.0)),
            fmt(part.r.unwrap_or(0.0))
        ));
        let b_note = if inp.kind == PartKind::HexBoltPartial {
            format!("기준 b={} (L≤125: 2d+6, ≤200: 2d+12, >200: 2d+25)", fmt(thread_b_ref))
        } else {
            "전나사 (b=L)".to_string()
        };
        out.push(format!("나사부 {} · {b_note} · 나사산 단순선 골지름 d3={}", fmt(thread_length), fmt(minor_d)));
    } else if matches!(part.kind, PartKind::PlainWasher | PartKind::SpringWasher) {
        out.push(format!("d1 {} · d2 {} · 두께 h {}", fmt(part.d1.unwrap_or(0.0)), fmt(part.d2.unwrap_or(0.0)), fmt(part.h.unwrap_or(0.0))));
    } else {
        out.push(format!(
            "d {} · P {} · s {} · e {} · m {}",
            fmt(part.d),
            fmt(part.p.unwrap_or(0.0)),
            fmt(part.s.unwrap_or(0.0)),
            fmt(part.e.unwrap_or(0.0)),
            fmt(part.k.unwrap_or(0.0))
        ));
    }
    if let Some(sp) = set_parts {
        let series_label = inp.series.label();
        out.push(format!(
            "평와샤 {}: d1 {} · d2 {} · h {} ({})",
            sp.plain.size,
            fmt(sp.plain.d1.unwrap_or(0.0)),
            fmt(sp.plain.d2.unwrap_or(0.0)),
            fmt(sp.plain.h.unwrap_or(0.0)),
            PartKind::PlainWasher.standard(inp.series)
        ));
        out.push(format!(
            "스프링와샤 {}: d1 {} · d2 {} · h {} ({})",
            sp.spring.size,
            fmt(sp.spring.d1.unwrap_or(0.0)),
            fmt(sp.spring.d2.unwrap_or(0.0)),
            fmt(sp.spring.h.unwrap_or(0.0)),
            PartKind::SpringWasher.standard(inp.series)
        ));
        out.push(format!(
            "육각너트 {}: s {} · m {} ({})",
            sp.nut.size,
            fmt(sp.nut.s.unwrap_or(0.0)),
            fmt(sp.nut.k.unwrap_or(0.0)),
            PartKind::HexNut.standard(inp.series)
        ));
        if let (Some(stack), Some(min_length), Some(protrusion)) = (stack, min_length, protrusion) {
            out.push(format!(
                "판 두께 T {} ({series_label}) · 조립 두께 {} · 돌출 {} · 최소 권장 L {}",
                fmt(inp.plate_t),
                fmt(stack),
                fmt(protrusion),
                fmt(min_length)
            ));
        }
    }
    out
}

/// Approximate mass per piece (kg) of a fastener (steel 7.85 g/cm³, threads and chamfers ignored;
/// a set assembly adds its plain washer, spring washer and nut).
pub fn fastener_mass(part: &Fastener, length: f64, set: Option<&SetParts>) -> f64 {
    let cyl = |d: f64, h: f64| PI / 4.0 * d * d * h;
    let hex = |s: f64, h: f64| (3.0_f64.sqrt() / 2.0) * s * s * h;
    let vol = match part.kind {
        PartKind::HexBoltPartial | PartKind::HexBoltFull => {
            let s = part.s.unwrap_or(part.d * 1.5);
            let k = part.k.unwrap_or(part.d * 0.65);
            hex(s, k) + cyl(part.d, (length - k).max(0.0))
        }
        PartKind::HexNut => {
            let s = part.s.unwrap_or(part.d * 1.5);
            let m = part.k.unwrap_or(part.d * 0.8);
            (hex(s, m) - cyl(part.d, m)).max(0.0)
        }
        PartKind::PlainWasher | PartKind::SpringWasher => {
            let d1 = part.d1.unwrap_or(part.d);
            let d2 = part.d2.unwrap_or(part.d * 2.0);
            let h = part.h.unwrap_or(part.d * 0.15);
            (cyl(d2, h) - cyl(d1, h)).max(0.0)
        }
        PartKind::SocketScrew => {
            let dk = part.dk.unwrap_or(part.d * 1.6);
            let k = part.k.unwrap_or(part.d);
            cyl(dk, k) + cyl(part.d, (length - k).max(0.0))
        }
    };
    let mut m = vol * 7.85e-6;
    if let Some(sp) = set {
        m += fastener_mass(&sp.plain, 0.0, None) + fastener_mass(&sp.spring, 0.0, None) + fastener_mass(&sp.nut, 0.0, None);
    }
    m
}

// ---------------------------------------------------------------------------------------------
// H-beam calculation
// ---------------------------------------------------------------------------------------------

/// Compute an H-beam section (+ optional length elevation) and its 1:1 drawing.
pub fn compute_hbeam(inp: &HBeamInput) -> std::result::Result<HBeamResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let beam = find_hbeam(&inp.name)
        .cloned()
        .ok_or_else(|| format!("H형강 `{}`이(가) 데이터에 없습니다 (예: H-200×200×8×12 · 전체 {}종)", inp.name.trim(), hbeams().len()))?;
    let l = inp.length;
    if !l.is_finite() || !(0.0..=30000.0).contains(&l) {
        return Err(format!("길이 L은(는) 0(단면만) 또는 0보다 크고 30000 mm 이하여야 합니다 (입력: {})", show(l)));
    }
    if inp.view != BeamView::Section && l <= 0.0 {
        return Err(format!(
            "{} 보기는 길이 L이 0보다 커야 합니다 (입력: L={}); 단면만 넣으시려면 보기를 단면으로 두세요",
            match inp.view {
                BeamView::Section => "단면",
                BeamView::Elevation => "입면",
                BeamView::Both => "단면+입면",
            },
            show(l)
        ));
    }
    let total_kg = if l > 0.0 { Some(beam.weight_kg_m * l / 1000.0) } else { None };
    let verdict = Verdict::Ok;
    let weight_note = if beam.weight_derived { " (계산값: 단면적×0.785)" } else { "" };
    let mut checks = vec![KsCheck {
        id: "section",
        label: "단면 성능",
        verdict: Verdict::Ok,
        message: format!(
            "A = {} cm² · 단위중량 {} kg/m{} · 필릿 r={} mm ({})",
            fmt(beam.area_cm2),
            fmt(beam.weight_kg_m),
            weight_note,
            fmt(beam.r),
            if beam.group == HBeamGroup::I { "JIS 테이퍼 플랜지" } else { "KS 필릿" }
        ),
    }];
    if let Some(kg) = total_kg {
        checks.push(KsCheck {
            id: "weight",
            label: "총중량",
            verdict: Verdict::Ok,
            message: format!("길이 {} mm × {} kg/m = {} kg", fmt(l), fmt(beam.weight_kg_m), fmt(kg)),
        });
    }
    let title = format!("{} · KS D 3502 · {}", beam.name, beam.group.label());
    let mut summary = vec![
        format!("{} · {}", beam.group.description(), beam.group.label()),
        format!(
            "H {} · B {} · t1 {} · t2 {} · r {} (KS 필릿{})",
            fmt(beam.h),
            fmt(beam.b),
            fmt(beam.t1),
            fmt(beam.t2),
            fmt(beam.r),
            match beam.r_jis {
                Some(rj) if (rj - beam.r).abs() > 1e-9 => format!(", JIS r {}", fmt(rj)),
                _ => String::new(),
            }
        ),
        format!("단면적 {} cm² · 단위중량 {} kg/m{}", fmt(beam.area_cm2), fmt(beam.weight_kg_m), weight_note),
    ];
    match total_kg {
        Some(kg) => summary.push(format!("길이 {} mm → 총중량 {} kg", fmt(l), fmt(kg))),
        None => summary.push("길이 0 → 단면만 표시".to_string()),
    }
    let mut res = HBeamResult {
        input: HBeamInput { name: beam.name.clone(), length: l, view: inp.view, options: inp.options, rotation_deg: inp.rotation_deg },
        beam,
        title,
        total_kg,
        verdict,
        checks,
        summary,
        drawing: KsDrawing::empty(),
    };
    res.drawing = drawing::build_hbeam(&res);
    res.drawing = drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

// ---------------------------------------------------------------------------------------------
// Drawn text width helper (dialog preview places rotated labels like the CAD text entities)
// ---------------------------------------------------------------------------------------------

/// Estimated text width in mm of a KSPARTS drawing label of height `h`.
pub fn ksparts_text_width(text: &str, h: f64) -> f64 {
    text_width(text, h)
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

fn str_param<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a str> {
    get(p, keys).and_then(Value::as_str)
}

fn bool_param(p: &Value, key: &str, default: bool) -> std::result::Result<bool, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}`은(는) true 또는 false여야 합니다")),
    }
}

/// The annotation and block switches, each defaulting to the clean-block value.
fn draw_options_params(p: &Value) -> std::result::Result<DrawOptions, String> {
    let d = DrawOptions::default();
    Ok(DrawOptions {
        include_center: bool_param(p, "include_center", d.include_center)?,
        include_dims: bool_param(p, "include_dims", d.include_dims)?,
        include_title: bool_param(p, "include_title", d.include_title)?,
        include_plate: bool_param(p, "include_plate", d.include_plate)?,
        include_block: bool_param(p, "include_block", d.include_block)?,
    })
}

/// The part material stored in the `MATERIAL` attribute (default `SS400`).
fn material_param(p: &Value) -> std::result::Result<String, String> {
    match str_param(p, &["material", "mat"]) {
        None => Ok("SS400".to_string()),
        Some(v) => {
            let t = v.trim();
            if t.is_empty() || t.len() > 40 { Err(format!("`material`은(는) 1~40자여야 합니다 (입력: {v:?})")) } else { Ok(t.to_string()) }
        }
    }
}

fn fmt_len(v: f64) -> String {
    format_number(v)
}

/// Parse the `ksparts` fastener parameters.
pub fn parse_fastener_params(p: &Value) -> std::result::Result<FastenerInput, String> {
    let kind_s = str_param(p, &["kind", "part"]).ok_or_else(|| {
        "`kind` (부품 종류)가 필요합니다 (예: hex_bolt_partial, hex_bolt_full, hex_nut, plain_washer, spring_washer, socket_screw)".to_string()
    })?;
    let kind = PartKind::from_key(kind_s).ok_or_else(|| {
        format!("알 수 없는 부품 종류 `{kind_s}`: hex_bolt_partial, hex_bolt_full, hex_nut, plain_washer, spring_washer, socket_screw")
    })?;
    let series = match str_param(p, &["series", "std"]) {
        None => Series::Ks,
        Some(v) => Series::from_key(v).ok_or_else(|| format!("알 수 없는 규격 계열 `{v}`: ks, iso"))?,
    };
    let size_raw = str_param(p, &["size", "call"]).ok_or_else(|| "`size` (호칭, 예: M12)가 필요합니다".to_string())?;
    let size = normalize_size(size_raw);
    let mode = match str_param(p, &["mode", "insert_mode"]) {
        None => InsertMode::Single,
        Some(v) => InsertMode::from_key(v).ok_or_else(|| format!("알 수 없는 삽입 모드 `{v}`: single, set"))?,
    };
    let default_l = find_fastener(kind, series, &size).map(default_bolt_length).unwrap_or(50.0);
    let length = fopt(p, &["L", "length", "l"], "L")?.unwrap_or(default_l);
    let plate_t = fopt(p, &["T", "t", "plate", "plate_t", "plate_t_mm"], "T")?.unwrap_or(0.0);
    let view = match str_param(p, &["view"]) {
        None => FastenerView::Front,
        Some(v) => FastenerView::from_key(v).ok_or_else(|| format!("알 수 없는 보기 `{v}`: front, side, both"))?,
    };
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(FastenerInput { kind, series, size, length, mode, plate_t, view, options, rotation_deg })
}

/// Parse the `ksparts` H-beam parameters.
pub fn parse_hbeam_params(p: &Value) -> std::result::Result<HBeamInput, String> {
    let name =
        str_param(p, &["name", "section", "beam"]).ok_or_else(|| "`name` (H형강 호칭, 예: H-200×200×8×12)이 필요합니다".to_string())?.to_string();
    let length = fopt(p, &["length", "L", "len"], "length")?.unwrap_or(1000.0);
    let view = match str_param(p, &["view"]) {
        None => BeamView::Section,
        Some(v) => BeamView::from_key(v).ok_or_else(|| format!("알 수 없는 보기 `{v}`: section, elevation, both"))?,
    };
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(HBeamInput { name, length, view, options, rotation_deg })
}

/// A prepared `ksparts` result: the 1:1 drawing, its JSON info, the title, the block attributes and
/// whether to wrap it in a block reference.
struct Prepared {
    drawing: KsDrawing,
    info: Value,
    title: String,
    attribs: KsAttribs,
    block: bool,
}

fn fmt_mass_attr(v: f64) -> String {
    if v >= 1.0 { format!("{v:.3}") } else { format!("{v:.4}") }
}

#[allow(clippy::too_many_arguments)]
fn attrs8(ks_std: &str, category: &str, part_name: &str, spec: &str, length: &str, material: &str, unit_mass: f64, mass: f64) -> KsAttribs {
    KsAttribs::new([
        ks_std.to_string(),
        category.to_string(),
        part_name.to_string(),
        spec.to_string(),
        length.to_string(),
        material.to_string(),
        fmt_mass_attr(unit_mass),
        fmt_mass_attr(mass),
    ])
}

fn section_attribs(res: &SectionResult, material: &str) -> KsAttribs {
    let (ks_std, part_name) = match &res.profile {
        SectionProfile::Angle(a) => ("KS D 3502", a.kind.description().to_string()),
        SectionProfile::Channel(_) => ("KS D 3502", "ㄷ형강".to_string()),
        SectionProfile::FlatBar(_) => ("KS D 3052", "평철".to_string()),
        SectionProfile::Tube(t) => ("KS D 3568", t.kind.description().to_string()),
        SectionProfile::Pipe(p) => (p.kind.standard(), p.kind.description().to_string()),
        SectionProfile::RoundBar(r) => ("KS D 3051", r.kind.description().to_string()),
    };
    let w = res.profile.weight_kg_m();
    attrs8(ks_std, "형강", &part_name, &res.name, &fmt_len(res.length), material, w, w * res.length / 1000.0)
}

fn fastener_attribs(res: &FastenerResult, material: &str) -> KsAttribs {
    let p = &res.part;
    let set = res.set_parts.is_some();
    let part_name = if set { format!("{} 세트 조립", p.kind.label()) } else { p.kind.label().to_string() };
    let bolt = p.kind.is_bolt_like();
    let spec = if bolt { format!("{}×{}", p.size, fmt_len(res.input.length)) } else { p.size.clone() };
    let len = if bolt { fmt_len(res.input.length) } else { "0".to_string() };
    attrs8(p.kind.standard(res.input.series), "체결류", &part_name, &spec, &len, material, res.mass_kg, res.mass_kg)
}

fn hbeam_attribs(res: &HBeamResult, material: &str) -> KsAttribs {
    let w = res.beam.weight_kg_m;
    let mass = w * res.input.length / 1000.0;
    attrs8("KS D 3502", "형강", res.beam.group.description(), &res.beam.name, &fmt_len(res.input.length), material, w, mass)
}

fn special_attribs(res: &SpecialResult, material: &str) -> KsAttribs {
    let p = &res.part;
    let len = if p.kind.has_length() { fmt_len(res.length) } else { "0".to_string() };
    let spec = if p.kind.has_length() { format!("{}×{}", p.size, fmt_len(res.length)) } else { p.size.clone() };
    let unit_mass = if p.kind == SpecialKind::ThreadedRod { p.mass_kg_m.unwrap_or(res.mass_kg) } else { res.mass_kg };
    attrs8(p.kind.standard(), "체결류", p.kind.label(), &spec, &len, material, unit_mass, res.mass_kg)
}

fn mech_attribs(res: &MechResult, material: &str) -> KsAttribs {
    let kind = res.input.kind;
    let (part_name, spec, length, unit_mass) = match kind {
        MechKind::ORing => {
            let r = res.oring.as_ref();
            if let Some(r) = r.filter(|r| r.is_custom()) {
                let squeeze = res.input.oring_compression * 100.0;
                (
                    format!("O링 사용자 지정 ({})", res.input.service.label()),
                    format!(
                        "사용자 지정 Ø{}×{} · 홈 {}×{} · 축 Ø{} / 구멍 Ø{} · 압축 {} %",
                        fmt_len(r.d1),
                        fmt_len(r.cs),
                        fmt_len(r.groove_w),
                        fmt_len(r.t_plane),
                        fmt_len(r.d),
                        fmt_len(r.bore),
                        fmt_len(squeeze)
                    ),
                    "0".to_string(),
                    res.mass_kg,
                )
            } else {
                let (series, d1, cs) = r.map(|r| (r.series.as_str(), r.d1, r.cs)).unwrap_or(("P", 0.0, 0.0));
                (
                    format!("O링 {} ({})", series, res.input.service.label()),
                    format!("{} (ID {}×CS {})", res.input.size, fmt_len(d1), fmt_len(cs)),
                    "0".to_string(),
                    res.mass_kg,
                )
            }
        }
        MechKind::Bearing => {
            let b = res.bearing.as_ref();
            let (d, od, w) = b.map(|b| (b.d, b.od, b.b)).unwrap_or((0.0, 0.0, 0.0));
            ("깊은 홈 볼 베어링".to_string(), format!("{} ({}×{}×{})", res.input.size, fmt_len(d), fmt_len(od), fmt_len(w)), fmt_len(w), res.mass_kg)
        }
        MechKind::Key => {
            let k = res.keyway.as_ref();
            let range = k.map(|k| format!("축 Ø{}~{}", fmt_len(k.d_min), fmt_len(k.d_max))).unwrap_or_default();
            ("평행 키".to_string(), format!("{}×{} ({})", res.input.size, fmt_len(res.length), range), fmt_len(res.length), res.mass_kg)
        }
        MechKind::SnapRing => {
            let s = res.snapring.as_ref();
            let t = s.map(|s| s.t).unwrap_or(0.0);
            let label = match res.input.ring_type {
                SnapRingType::Shaft => "리테이닝 링 (축용)",
                SnapRingType::Bore => "리테이닝 링 (구멍용)",
            };
            (label.to_string(), res.input.size.clone(), fmt_len(t), res.mass_kg)
        }
    };
    let ks_std: &str = match kind {
        MechKind::ORing if res.oring.as_ref().is_some_and(|r| r.is_custom()) => "사용자 지정 O링 (KS B 2805 / KS B 2799 식)",
        MechKind::ORing => res.oring.as_ref().map(|r| r.standard()).unwrap_or_else(|| kind.standard()),
        _ => kind.standard(),
    };
    attrs8(ks_std, "기계요소", &part_name, &spec, &length, material, unit_mass, res.mass_kg)
}

fn hole_attribs(res: &HoleResult, material: &str) -> KsAttribs {
    let r = &res.row;
    let spec = match res.input.kind {
        HoleKind::PipeTap => format!("{} {}", res.input.thread.key().to_ascii_uppercase(), r.size),
        HoleKind::Slot => format!("{} {}", r.size, res.input.slot_len.key()),
        _ => r.size.clone(),
    };
    attrs8(res.input.kind.standard(), "홀·탭", res.input.kind.label(), &spec, &fmt_len(res.input.thickness), material, 0.0, 0.0)
}

/// Drawing and JSON info for one `ksparts` parameter set (without `at`/handles). Used by both the
/// command and the interactive placement.
fn prepare(p: &Value) -> std::result::Result<Prepared, String> {
    let material = material_param(p)?;
    let cat = match str_param(p, &["category", "cat"]) {
        Some(c) => c.trim().to_ascii_lowercase(),
        None if p.get("name").is_some() => {
            let name = str_param(p, &["name", "section"]).unwrap_or("");
            // Without `category`, a section designation (L-…, ㄷ-…, FB-…, □-…, SPP-…, Ø…, HEX-…) picks
            // its own family; anything else keeps the v1 default (H-beam when `name` is given).
            match guess_section_category(name) {
                Some(c) => c.key().to_string(),
                None => "hbeam".into(),
            }
        }
        None if p.get("kind").is_some() => {
            let kind = str_param(p, &["kind"]).unwrap_or("");
            if SpecialKind::from_key(kind).is_some() {
                "special".into()
            } else if HoleKind::from_key(kind).is_some() {
                "hole".into()
            } else if MechKind::from_key(kind).is_some() {
                "mech".into()
            } else {
                "fastener".into()
            }
        }
        None => "fastener".into(),
    };
    if let Some(c) = SectionCategory::from_key(&cat) {
        let inp = parse_section_params(c, p)?;
        let res = compute_section(&inp)?;
        let attribs = section_attribs(&res, &material);
        let info = section_json(&res, &[]);
        return Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block });
    }
    match cat.as_str() {
        "hbeam" | "h-beam" | "h_beam" | "형강" => {
            let inp = parse_hbeam_params(p)?;
            let res = compute_hbeam(&inp)?;
            let attribs = hbeam_attribs(&res, &material);
            let info = hbeam_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        "fastener" | "bolt" | "체결류" if p.get("kind").and_then(Value::as_str).and_then(SpecialKind::from_key).is_some() => {
            let inp = specials::parse_special_params(p)?;
            let res = compute_special(&inp)?;
            let attribs = special_attribs(&res, &material);
            let info = specials::special_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        "fastener" | "bolt" | "체결류" => {
            let inp = parse_fastener_params(p)?;
            let res = compute_fastener(&inp)?;
            let attribs = fastener_attribs(&res, &material);
            let info = fastener_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        "special" | "특수" | "특수볼트" | "특수볼트너트" | "specialbolt" | "specialparts" => {
            let inp = specials::parse_special_params(p)?;
            let res = compute_special(&inp)?;
            let attribs = special_attribs(&res, &material);
            let info = specials::special_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        "mech" | "기계요소" | "기계" | "mechanical" | "mechparts" => {
            let inp = parse_mech_params(p)?;
            let res = compute_mech(&inp)?;
            let attribs = mech_attribs(&res, &material);
            let info = mech::mech_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        "hole" | "홀" | "탭" | "홀·탭" | "홀탭" | "holetap" => {
            let inp = holes::parse_hole_params(p)?;
            let res = compute_hole(&inp)?;
            let attribs = hole_attribs(&res, &material);
            let info = holes::hole_json(&res, &[]);
            Ok(Prepared { drawing: res.drawing, info, title: res.title, attribs, block: inp.options.include_block })
        }
        other => Err(format!("알 수 없는 `category` `{other}`: fastener, hbeam, angle, channel, flatbar, tube, pipe, roundbar, special, hole, mech")),
    }
}

fn checks_json(checks: &[KsCheck]) -> Value {
    json!(checks.iter().map(|c| json!({ "id": c.id, "label": c.label, "verdict": c.verdict.key(), "message": c.message })).collect::<Vec<_>>())
}

fn fastener_json(res: &FastenerResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("category".into(), json!("fastener"));
    m.insert("kind".into(), json!(res.input.kind.key()));
    m.insert("series".into(), json!(res.input.series.key()));
    m.insert("size".into(), json!(res.part.size));
    m.insert("mode".into(), json!(res.input.mode.key()));
    m.insert("L".into(), json!(res.input.length));
    m.insert("T".into(), json!(res.input.plate_t));
    m.insert("view".into(), json!(res.input.view.key()));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    m.insert("d".into(), json!(res.part.d));
    for (k, v) in [
        ("p", res.part.p),
        ("s", res.part.s),
        ("e", res.part.e),
        ("k", res.part.k),
        ("r", res.part.r),
        ("d1", res.part.d1),
        ("d2", res.part.d2),
        ("h", res.part.h),
        ("dk", res.part.dk),
        ("socketDepth", res.part.depth),
    ] {
        if let Some(v) = v {
            m.insert(k.into(), json!(v));
        }
    }
    m.insert("threadLength".into(), json!(res.thread_length));
    m.insert("minorD".into(), json!(res.minor_d));
    if let Some(sp) = &res.set_parts {
        m.insert(
            "setParts".into(),
            json!({
                "plainWasher": { "size": sp.plain.size, "d1": sp.plain.d1, "d2": sp.plain.d2, "h": sp.plain.h },
                "springWasher": { "size": sp.spring.size, "d1": sp.spring.d1, "d2": sp.spring.d2, "h": sp.spring.h },
                "nut": { "size": sp.nut.size, "s": sp.nut.s, "e": sp.nut.e, "m": sp.nut.k },
            }),
        );
    }
    for (k, v) in [("stack", res.stack), ("minLength", res.min_length), ("protrusion", res.protrusion)] {
        if let Some(v) = v {
            m.insert(k.into(), json!(v));
        }
    }
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert("verdictLabel".into(), json!(res.verdict.label()));
    m.insert("checks".into(), checks_json(&res.checks));
    m.insert("summary".into(), json!(res.summary));
    m.insert("counts".into(), drawing_counts(&res.drawing));
    m.insert("bounds".into(), bounds_json(&res.drawing));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(m)
}

fn hbeam_json(res: &HBeamResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let b = &res.beam;
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("category".into(), json!("hbeam"));
    m.insert("name".into(), json!(b.name));
    m.insert("group".into(), json!(b.group.key()));
    m.insert("H".into(), json!(b.h));
    m.insert("B".into(), json!(b.b));
    m.insert("t1".into(), json!(b.t1));
    m.insert("t2".into(), json!(b.t2));
    m.insert("r".into(), json!(b.r));
    if let Some(rj) = b.r_jis {
        m.insert("rJis".into(), json!(rj));
    }
    m.insert("areaCm2".into(), json!(b.area_cm2));
    m.insert("weightKgM".into(), json!(b.weight_kg_m));
    m.insert("weightDerived".into(), json!(b.weight_derived));
    m.insert("length".into(), json!(res.input.length));
    m.insert("view".into(), json!(res.input.view.key()));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    if let Some(kg) = res.total_kg {
        m.insert("totalKg".into(), json!(kg));
    }
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert("checks".into(), checks_json(&res.checks));
    m.insert("summary".into(), json!(res.summary));
    m.insert("counts".into(), drawing_counts(&res.drawing));
    m.insert("bounds".into(), bounds_json(&res.drawing));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(m)
}

fn drawing_counts(d: &KsDrawing) -> Value {
    json!({
        "outline": d.outline.len(),
        "thin": d.thin.len(),
        "center": d.center.len(),
        "dims": d.dims.len(),
        "text": d.labels.len(),
    })
}

fn bounds_json(d: &KsDrawing) -> Value {
    let b: Bounds2 = d.bounds;
    json!([b.min.x, b.min.y, b.max.x, b.max.y])
}

// ---------------------------------------------------------------------------------------------
// Drawing insertion
// ---------------------------------------------------------------------------------------------

/// Create the five KSPARTS layers when absent: `KSP_OUTLINE` (white), `KSP_THIN` (grey),
/// `KSP_CENTER` (red, CENTER when available), `KSP_DIM` (green) and `KSP_TEXT` (yellow).
pub(super) fn ensure_layers(s: &mut Session) -> Result<()> {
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
    // Only a layer that does not exist yet is created with these properties: a layer the user
    // already set up keeps the colour and linetype they chose.
    for (name, color, is_center) in [
        (LAYER_OUTLINE, Color::Index(7), false),
        (LAYER_THIN, Color::Index(8), false),
        (LAYER_CENTER, Color::Index(1), true),
        (LAYER_DIM, Color::Index(3), false),
        (LAYER_TEXT, Color::Index(2), false),
        (LAYER_PART, Color::Index(7), false),
        (LAYER_DETAIL, Color::Index(4), false),
    ] {
        if d.layer(name).is_some() {
            continue;
        }
        d.ensure_layer(name);
        if let Some(l) = d.layer_mut(name) {
            l.color = color;
            l.linetype = if is_center && center { "CENTER".into() } else { "Continuous".into() };
        }
    }
    Ok(())
}

pub(super) fn poly_kind(points: &[Vec2], at: Vec2) -> EntityKind {
    let vs: Vec<PolyVertex> = points.iter().map(|p| PolyVertex::new(*p + at)).collect();
    EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vs, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false })
}

/// Translate a KSPARTS drawing into entities tagged with the layer each one goes on.
pub(super) fn drawing_entities(s: &Session, draw: &KsDrawing, at: Vec2) -> Vec<(EntityKind, &'static str)> {
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let mut out: Vec<(EntityKind, &'static str)> = Vec::new();
    for t in &draw.labels {
        let align = if t.right { HAlign::Right } else { HAlign::Left };
        let text = make_text(s, &style, t.at + at, &t.text, t.height, t.rotation, (align, VAlign::Baseline));
        out.push((text, LAYER_TEXT));
    }
    for (lines, layer) in [(&draw.outline, LAYER_OUTLINE), (&draw.thin, LAYER_THIN), (&draw.dims, LAYER_DIM), (&draw.center, LAYER_CENTER)] {
        for line in lines {
            if line.len() >= 2 {
                out.push((poly_kind(line, at), layer));
            }
        }
    }
    out
}

/// Insert a KSPARTS drawing on the five KSPARTS layers, translated by `at`.
pub fn insert_ksparts(s: &mut Session, draw: &KsDrawing, at: Vec2) -> Result<Vec<cadcraft_doc::Handle>> {
    ensure_layers(s)?;
    let entities = drawing_entities(s, draw, at);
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
    let mut v = vec![
        CommandSpec::new("ksparts", "KS Parts (Bolts, Nuts, Sections, Holes, BOM)...", run)
            .alias(&["kspart"])
            .params(
                "category?: fastener|hbeam|angle|channel|flatbar|tube|pipe|roundbar|special|hole (default: derived from `name` — L-…/ㄷ-…/FB-…/□-…/SPP-…/STK-…/Ø…/HEX-… pick that section family, H-…/I-… hbeam; from `kind` — special kinds → special, hole kinds → hole; else fastener). Common options: view?: fastener front|side|both (default front), beam/section section|elevation|both (default section), hole plan|section|both (default plan); include_center?: bool (default true); include_dims?: bool (default false); include_title?: bool (default false); include_plate?: bool (default false); include_block?: bool (default true → one DXF BLOCK/INSERT with 8 invisible ATTRIBs: KS_STD, CATEGORY, PART_NAME, SPEC, LENGTH, MATERIAL, UNIT_MASS, MASS; false → loose entities); material?: default SS400; rotation?: degrees CCW about `at` (default 0). Fastener: {kind: hex_bolt_partial|hex_bolt_full|hex_nut|plain_washer|spring_washer|socket_screw, series?: ks|iso (default ks), size: M6..M64, L?, mode?: single|set, T?, at?: [x, y]}. H-beam: {name: H-200×200×8×12, length?: mm (default 1000)}. Steel sections: angle {name: L-75×75×6}, channel {name: ㄷ-150×75×6.5×10}, flatbar {name: FB-100×9} or {b, t}, tube {name: □-100×100×4.5}, pipe {kind?: spp|sgt, name: SPP-15A | STK-48.6×2.3}, roundbar {kind?: round|hex, name: Ø16 | HEX-19}. Special: {kind: countersunk|roundhead|setscrew|threadedrod|eyebolt|anchor|flangenut|capnut|wingnut, size: M3..M24, L?}. Hole: {kind: mtap|pipetap|cbore|csink|through|slot, size: M3..M36 | 1/8..2, view?, thickness?: mm, depth?: mm (taps), thread?: pt|pf, fit?: fine|medium|coarse, slotLen?: short|long}. Mechanics: {kind: oring|bearing|key|snapring, size: P-22A | G-25 | S-3 | AS568-210 | 6204 | 8×7 | S-20, view?, service?: static|dynamic, ringType?: shaft|bore, L?}; O-ring series selector oringSeries?: p|g|s|an|custom (size is filtered by series in the palette), and the custom O-ring takes d1?, cs?, compression? (0.05..0.45, default 0.25) and computes the groove with the mr-leeeee/oring formula → {title, category, ..., options (incl. block), rotation, verdict, checks, summary, counts, bounds, handles, block, blockName?, attribs?, material}. Without parameters the app opens the KS parts palette",
            ),
    ];
    v.extend(bom::specs());
    v.extend(calc_cmd::specs());
    v.extend(duct_draw::specs());
    v.extend(detail_cmd::specs());
    v.extend(holetable::specs());
    v
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let prep = prepare(p).map_err(|m| bad("ksparts", m))?;
    let at = match p.get("at") {
        None | Some(Value::Null) => Vec2::ZERO,
        Some(_) => point_param(p, "at").ok_or_else(|| bad("ksparts", "`at`은(는) [x, y] 좌표여야 합니다"))?,
    };
    let handles = if prep.block { block::insert_ksparts_block(s, &prep.drawing, &prep.attribs, at)? } else { insert_ksparts(s, &prep.drawing, at)? };
    let mut info = prep.info;
    if let Some(o) = info.as_object_mut() {
        o.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
        o.insert("block".into(), json!(prep.block));
        o.insert("material".into(), json!(prep.attribs.get("MATERIAL")));
        if prep.block {
            o.insert("blockName".into(), json!(block::block_name_for(&prep.drawing, &prep.attribs)));
            let mut am = serde_json::Map::new();
            for (k, v) in prep.attribs.pairs() {
                am.insert(k.to_string(), json!(v));
            }
            o.insert("attribs".into(), Value::Object(am));
        }
    }
    if prep.block {
        s.echo(format!("{}: 블록 1개(속성 포함)를 삽입했습니다.", prep.title));
    } else {
        s.echo(format!("{}: 객체 {}개를 삽입했습니다.", prep.title, handles.len()));
    }
    Ok(info)
}

// ---------------------------------------------------------------------------------------------
// Interactive placement (dialog's "도면 삽입")
// ---------------------------------------------------------------------------------------------

/// Angle step (degrees) of the Shift snap while setting the insertion angle by dragging.
pub const DRAG_ANGLE_SNAP_DEG: f64 = 15.0;

/// Step (mm) of the grip length `T` dragged on the canvas for a set assembly.
pub const DRAG_GRIP_STEP_MM: f64 = 0.5;
/// Step (mm) of the dragged grip length `T` while Shift is held (together with the 15° angle snap).
pub const DRAG_GRIP_SHIFT_STEP_MM: f64 = 1.0;
/// Smallest grip length `T` (mm) a drag gives; the engine refuses `T <= 0`.
pub const MIN_GRIP_MM: f64 = 1.0;
/// Largest grip length `T` (mm) a drag gives (the engine's plate thickness limit).
pub const MAX_GRIP_MM: f64 = 1000.0;

/// Normalize an angle in degrees to [0, 360); a non-finite value reads as 0°.
pub fn normalize_angle_deg(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let r = deg.rem_euclid(360.0);
    if (1e-9..360.0 - 1e-9).contains(&r) { r } else { 0.0 }
}

/// Snap an angle in degrees to the nearest multiple of `step` (15° for Shift drag) and normalize
/// it to [0, 360). A non-positive or non-finite step leaves the angle only normalized.
pub fn snap_angle_deg(deg: f64, step: f64) -> f64 {
    if !(step.is_finite() && step > 0.0) {
        return normalize_angle_deg(deg);
    }
    normalize_angle_deg((normalize_angle_deg(deg) / step).round() * step)
}

/// Direction from `anchor` to `cursor` in degrees counter-clockwise from +x, in [0, 360).
pub fn drag_angle_deg(anchor: Vec2, cursor: Vec2) -> f64 {
    let d = cursor - anchor;
    normalize_angle_deg(d.y.atan2(d.x).to_degrees())
}

/// Rotation angle (degrees CCW) for a drag from `anchor` to `cursor`: the direction to the cursor,
/// snapped to [`DRAG_ANGLE_SNAP_DEG`] steps while Shift is held.
pub fn drag_rotation_deg(anchor: Vec2, cursor: Vec2, shift: bool) -> f64 {
    let a = drag_angle_deg(anchor, cursor);
    if shift { snap_angle_deg(a, DRAG_ANGLE_SNAP_DEG) } else { a }
}

/// An angle in degrees as the drag overlay and the angle box show it: whole degrees when close,
/// otherwise one decimal (`45°`, `22.5°`).
pub fn format_angle_deg(deg: f64) -> String {
    let r = normalize_angle_deg((normalize_angle_deg(deg) * 10.0).round() / 10.0);
    if (r - r.round()).abs() < 1e-9 { format!("{}°", r.round() as i64) } else { format!("{r:.1}°") }
}

/// Grip length `T` (mm) for a drag from `anchor` to `cursor`: their distance, rounded to
/// [`DRAG_GRIP_STEP_MM`] (1 mm steps while Shift is held) and clamped to
/// [`MIN_GRIP_MM`]..=[`MAX_GRIP_MM`].
pub fn drag_grip_mm(anchor: Vec2, cursor: Vec2, shift: bool) -> f64 {
    let step = if shift { DRAG_GRIP_SHIFT_STEP_MM } else { DRAG_GRIP_STEP_MM };
    let d = (cursor - anchor).len();
    if !d.is_finite() {
        return MIN_GRIP_MM;
    }
    ((d / step).round() * step).clamp(MIN_GRIP_MM, MAX_GRIP_MM)
}

/// The drag readout of a set assembly: grip length, the bolt length it gives, and the angle
/// (`T=20 · L=40 · 180°`).
pub fn format_grip_label(t: f64, l: f64, deg: f64) -> String {
    format!("T={} · L={} · {}", format_number(t), format_number(l), format_angle_deg(deg))
}

/// The palette's fixed rotation (`rotation` / `rotation_deg` / `rot`) of a placement's parameters.
fn rotation_param(p: &Value) -> f64 {
    ["rotation", "rotation_deg", "rot"].iter().find_map(|k| p.get(*k).and_then(Value::as_f64)).map(normalize_angle_deg).unwrap_or(0.0)
}

/// The dashed reference line from the fixed point toward the cursor and the readout beside it
/// (`label`: the angle, or `T=20 · L=40 · 180°` for a set assembly), drawn over the drag preview.
fn drag_overlay(s: &Session, draw: &KsDrawing, anchor: Vec2, cursor: Vec2, deg: f64, label: &str) -> Vec<EntityKind> {
    let span = {
        let w = (draw.bounds.max.x - draw.bounds.min.x).abs();
        let h = (draw.bounds.max.y - draw.bounds.min.y).abs();
        w.max(h).max(1.0)
    };
    let mut out = Vec::new();
    let delta = cursor - anchor;
    let dist = delta.len();
    let dir = if dist > 1e-9 { delta / dist } else { Vec2::from_angle(deg.to_radians()) };
    // The reference line: dashes of a size that reads at the part's own scale.
    let dash = (span * 0.06).clamp(1.0, 25.0);
    let len = if dist > 1e-9 { dist } else { dash * 6.0 };
    let mut t = 0.0;
    while t < len - 1e-9 {
        let e = (t + dash).min(len);
        out.push(EntityKind::Line(DocLine { a: (anchor + dir * t).to3(0.0), b: (anchor + dir * e).to3(0.0) }));
        t += dash * 2.0;
    }
    // The readout just past the cursor, on the left of the line.
    let h = (span * 0.07).clamp(2.5, 40.0);
    let at = anchor + dir * (len + h * 0.35) + dir.perp() * (h * 0.3);
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    out.push(make_text(s, &style, at, label, h, 0.0, (HAlign::Left, VAlign::Baseline)));
    out
}

/// Set assembly whose grip length `T` the mouse drag also sets: the bolt kind, series and size the
/// recommended length [`set_length_for_grip`] is computed for.
#[derive(Clone, Debug, PartialEq)]
struct GripDrag {
    kind: PartKind,
    series: Series,
    size: String,
}

impl GripDrag {
    /// The recommended bolt length `L` (5 mm step) for grip length `t`.
    fn length_at(&self, t: f64) -> Option<f64> {
        set_length_for_grip(self.kind, self.series, &self.size, t)
    }

    /// Rebuild the set assembly at rotation `deg`, grip length `t` and its recommended length `L`
    /// from the placement's palette `params`: drawing, attributes (`SPEC`, `LENGTH`, `UNIT_MASS`,
    /// `MASS`) and title — the same `prepare` path as the palette and the `ksparts` command.
    fn prepared_at(&self, params: &Value, deg: f64, t: f64) -> std::result::Result<Prepared, String> {
        let l = self.length_at(t).ok_or_else(|| format!("{} {} 세트 조립의 권장 길이를 계산할 수 없습니다", self.series.label(), self.size))?;
        let mut p = params.clone();
        if let Some(o) = p.as_object_mut() {
            o.insert("T".into(), json!(t));
            o.insert("L".into(), json!(l));
            o.insert("rotation".into(), json!(normalize_angle_deg(deg)));
        }
        prepare(&p)
    }
}

struct KsPartsM {
    /// The palette parameters the placement started from (without `at`): the template a grip
    /// length drag rebuilds the set assembly from.
    params: Value,
    /// The drawing at the palette's fixed rotation (`fixed_rotation`), as `prepare` built it.
    drawing: KsDrawing,
    attribs: KsAttribs,
    block: bool,
    title: String,
    /// The palette's fixed rotation (degrees CCW) the drawing was built with: the angle Enter and
    /// a click on the insertion point place with.
    fixed_rotation: f64,
    /// Drag the angle after the insertion point click: 1st click fixes the point, the mouse sets
    /// the angle, the 2nd click places; off keeps the single-click placement of v5.16.
    rotate_drag: bool,
    /// Set assembly whose grip length `T` the drag also sets (`grip_drag: true`, `mode: set`);
    /// `None` keeps the angle-only drag: the fixed `T` of the palette (the default, v5.18.2) or
    /// a part without a set (v5.17).
    grip: Option<GripDrag>,
    /// The placement is a set assembly (`mode: set`): its grip length `T` stays at the palette
    /// value unless `grip` drags it.
    fixed_set: bool,
    /// The palette's fixed grip length `T` and bolt length `L` (mm): what Enter places.
    fixed_t: f64,
    fixed_l: f64,
    /// The insertion point fixed by the first click while the angle (and grip) is being set.
    anchor: Option<Vec2>,
}

impl KsPartsM {
    /// The drawing turned to `deg` degrees CCW: `self.drawing` already carries `fixed_rotation`,
    /// so only the difference is rotated.
    fn drawing_at(&self, deg: f64) -> KsDrawing {
        drawing::rotated(&self.drawing, deg - self.fixed_rotation)
    }

    /// The angle a hover or click at `cursor` gives: the direction from the fixed point, snapped
    /// to 15° while Shift is held; on the point itself the fixed angle.
    fn angle_at(&self, anchor: Vec2, cursor: Vec2, shift: bool) -> f64 {
        if (cursor - anchor).len() <= 1e-9 { self.fixed_rotation } else { drag_rotation_deg(anchor, cursor, shift) }
    }

    /// The drawing the drag at `cursor` gives: `(drawing, label)`. Without a grip drag (`grip_drag`
    /// off, the default) the palette drawing is only turned to the dragged angle and its grip
    /// length `T` (and bolt length `L`) stays as the palette has it.
    fn drag_drawing(&self, anchor: Vec2, cursor: Vec2, shift: bool) -> (KsDrawing, String) {
        let deg = self.angle_at(anchor, cursor, shift);
        if let Some(grip) = &self.grip {
            let t = drag_grip_mm(anchor, cursor, shift);
            if let Some(l) = grip.length_at(t)
                && let Ok(prep) = grip.prepared_at(&self.params, deg, t)
            {
                return (prep.drawing, format_grip_label(t, l, deg));
            }
        }
        (self.drawing_at(deg), format_angle_deg(deg))
    }

    /// Insert the palette drawing at `at`, turned to `deg` degrees CCW.
    fn place(&self, s: &mut Session, at: Vec2, deg: f64) -> Result<()> {
        let draw = self.drawing_at(deg);
        if self.block {
            block::insert_ksparts_block(s, &draw, &self.attribs, at)?;
            s.echo(format!("{}: 블록 1개(속성 포함)를 삽입했습니다. (Esc 종료)", self.title));
        } else {
            let handles = insert_ksparts(s, &draw, at)?;
            s.echo(format!("{}: 객체 {}개를 삽입했습니다. (Esc 종료)", self.title, handles.len()));
        }
        Ok(())
    }

    /// Insert the set assembly rebuilt at `at`, turned to `deg` with grip length `t` and its
    /// recommended length `L`: the block's attributes and the BOM follow the dragged `T` and `L`.
    fn place_grip(&self, s: &mut Session, at: Vec2, deg: f64, t: f64) -> Result<()> {
        let Some(grip) = &self.grip else { return self.place(s, at, deg) };
        let prep = grip.prepared_at(&self.params, deg, t).map_err(|m| bad("ksparts", m))?;
        let label = format_grip_label(t, grip.length_at(t).unwrap_or(0.0), deg);
        if prep.block {
            block::insert_ksparts_block(s, &prep.drawing, &prep.attribs, at)?;
            s.echo(format!("{} ({label}): 블록 1개(속성 포함)를 삽입했습니다. (Esc 종료)", prep.title));
        } else {
            let handles = insert_ksparts(s, &prep.drawing, at)?;
            s.echo(format!("{} ({label}): 객체 {}개를 삽입했습니다. (Esc 종료)", prep.title, handles.len()));
        }
        Ok(())
    }
}

impl Interactive for KsPartsM {
    fn name(&self) -> &'static str {
        "KSPARTS"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match self.anchor {
            None => Prompt::new("Specify insertion point (Esc to finish)", Accept::POINT),
            // The angle prompt names the fixed rotation as its default, and Dynamic Input shows the
            // dragged angle as one angle box about the base point.
            Some(a) => Prompt::new("Specify rotation angle", Accept::POINT_OR_NUMBER).default(format_number(self.fixed_rotation)).base(a).angle(),
        }
    }

    /// Continuous placement: each picked point inserts the 1:1 drawing and the command stays
    /// running for the next point; Esc (or Enter) ends it. With drag rotation (`rotate_drag`), the
    /// first click fixes the point, the mouse sets the angle (Shift = 15° steps), and the second
    /// click places it; Enter places at the fixed angle; a typed number is an angle in degrees.
    /// With `grip_drag: true` a set assembly also takes the distance from the fixed point as the
    /// grip length `T` (0.5 mm steps, 1 mm with Shift) and the bolt length `L` follows from it;
    /// with the default `grip_drag: false` (`고정 T`) the drag only sets the angle and the palette
    /// `T` / `L` stay fixed.
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => Ok(Step::Cancel),
            Input::Enter => match self.anchor.take() {
                // While the angle is being set, Enter places at the fixed palette angle.
                Some(a) => {
                    self.place(s, a, self.fixed_rotation)?;
                    Ok(Step::Continue)
                }
                // At the insertion point Enter ends the continuous placement, as before.
                None => Ok(Step::Cancel),
            },
            Input::Point(p) => match self.anchor {
                None if self.rotate_drag => {
                    self.anchor = Some(p);
                    if self.grip.is_some() {
                        s.echo(format!(
                            "기준점 고정: 마우스로 각도·체결 길이 T를 지정하세요 — 클릭 확정 · Shift 15°·{}mm 스냅 · Enter 고정 T={} L={} ({}°) · Esc 취소",
                            fmt_len(DRAG_GRIP_SHIFT_STEP_MM),
                            fmt_len(self.fixed_t),
                            fmt_len(self.fixed_l),
                            format_angle_deg(self.fixed_rotation)
                        ));
                    } else if self.fixed_set {
                        s.echo(format!(
                            "기준점 고정: 마우스로 각도만 지정하세요 (체결 길이 T={} L={} 고정) — 클릭 확정 · Shift 15° 스냅 · Enter 고정 {}° · Esc 취소",
                            fmt_len(self.fixed_t),
                            fmt_len(self.fixed_l),
                            format_angle_deg(self.fixed_rotation)
                        ));
                    } else {
                        s.echo(format!(
                            "삽입점 고정: 마우스로 각도를 지정하세요 — 클릭 확정 · Shift 15° 스냅 · Enter 고정 {}° · Esc 취소",
                            format_angle_deg(self.fixed_rotation)
                        ));
                    }
                    Ok(Step::Continue)
                }
                None => {
                    self.place(s, p, self.fixed_rotation)?;
                    Ok(Step::Continue)
                }
                Some(a) => {
                    let deg = self.angle_at(a, p, s.shift_down);
                    if self.grip.is_some() {
                        let t = drag_grip_mm(a, p, s.shift_down);
                        self.place_grip(s, a, deg, t)?;
                    } else {
                        self.place(s, a, deg)?;
                    }
                    self.anchor = None;
                    Ok(Step::Continue)
                }
            },
            Input::Text(t) => {
                let Some(a) = self.anchor else { return Ok(Step::Continue) };
                let parsed = t.trim().trim_end_matches(['°', 'd', 'D']).trim().parse::<f64>().ok().filter(|v| v.is_finite());
                match parsed {
                    Some(v) => {
                        self.place(s, a, normalize_angle_deg(v))?;
                        self.anchor = None;
                        Ok(Step::Continue)
                    }
                    None => {
                        s.echo("각도(도) 숫자를 입력하거나 도면에서 방향을 클릭하세요.");
                        Ok(Step::Continue)
                    }
                }
            }
            _ => Ok(Step::Continue),
        }
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        match self.anchor {
            None => drawing_entities(s, &self.drawing, cursor).into_iter().map(|(k, _)| k).collect(),
            Some(a) => {
                let (draw, label) = self.drag_drawing(a, cursor, s.shift_down);
                let deg = self.angle_at(a, cursor, s.shift_down);
                let mut out: Vec<EntityKind> = drawing_entities(s, &draw, a).into_iter().map(|(k, _)| k).collect();
                out.extend(drag_overlay(s, &draw, a, cursor, deg, &label));
                out
            }
        }
    }

    /// What the angle box shows while the drag is being set: the dragged angle, or
    /// `T=20 · L=40 · 180°` when the drag also sets the grip length.
    fn live_value(&self, s: &Session, cursor: Vec2) -> Option<String> {
        let a = self.anchor?;
        Some(self.drag_drawing(a, cursor, s.shift_down).1)
    }
}

impl Session {
    /// Start interactive placement of the KSPARTS drawing described by `params` (the `ksparts`
    /// JSON parameters without `at`): the drawing is computed now, follows the cursor and is
    /// placed at each clicked point 1:1 until Esc ends the command. With `rotate_drag: true` the
    /// first click fixes the point and the mouse drags the angle (see [`KsPartsM`]); for a hex
    /// bolt set assembly (`mode: set`) only `grip_drag: true` (`드래그 T`) also takes the distance
    /// dragged as the grip length `T` and the bolt length `L` as the recommended 5 mm step for it
    /// ([`set_length_for_grip`]). The default `grip_drag: false` (`고정 T`) keeps the palette `T`
    /// and `L` and the drag only sets the angle.
    pub fn start_ksparts_placement(&mut self, params: &Value) -> Result<()> {
        let prep = prepare(params).map_err(|m| bad("ksparts", m))?;
        let fixed_rotation = rotation_param(params);
        let rotate_drag = params.get("rotate_drag").and_then(Value::as_bool).unwrap_or(false);
        let grip_drag = rotate_drag && params.get("grip_drag").and_then(Value::as_bool).unwrap_or(false);
        // A hex bolt set assembly with `grip_drag: true` and a complete set drags its grip length T
        // as well: the drag's distance sets T and the recommended L = ceil_5mm(T + washers + nut +
        // 2P), so the placed block's attributes (SPEC, LENGTH, UNIT_MASS, MASS) and the BOM follow
        // the drag. Without `grip_drag` the palette T and L stay fixed (`고정 T`).
        let fastener = if rotate_drag { parse_fastener_params(params).ok() } else { None };
        let set_fastener = match fastener {
            Some(f) if f.mode == InsertMode::Set && f.kind.supports_set() && set_length_for_grip(f.kind, f.series, &f.size, f.plate_t).is_some() => {
                Some(f)
            }
            _ => None,
        };
        let (grip, fixed_set, fixed_t, fixed_l) = match set_fastener {
            Some(f) => {
                let grip = if grip_drag { Some(GripDrag { kind: f.kind, series: f.series, size: f.size }) } else { None };
                (grip, true, f.plate_t, f.length)
            }
            None => (None, false, 0.0, 0.0),
        };
        let enabled = crate::find_command("ksparts").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive(
            "ksparts",
            enabled,
            Box::new(KsPartsM {
                params: params.clone(),
                drawing: prep.drawing,
                attribs: prep.attribs,
                block: prep.block,
                title: prep.title,
                fixed_rotation,
                rotate_drag,
                grip,
                fixed_set,
                fixed_t,
                fixed_l,
                anchor: None,
            }),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
