//! The KS Parts Palette (KSPARTS): a compact, docked palette on the right side of the drawing
//! window instead of a large centre dialog. Pick a part from the `KS 규격` strip (`볼트` … `I형강`),
//! choose the series, call size, length, plate thickness, view and which annotation layers to
//! include, watch the live 1:1 mm preview and verdict badge, then press `도면 삽입 (연속)` to
//! place the clean part block at each clicked point (Esc ends the placement). The rotation angle
//! can be any degree typed in the angle box, stepped with `회전 90°`, or dragged on the canvas
//! after the insertion point click (`삽입 시 각도 드래그`, on by default: move the mouse to set
//! the angle, Shift snaps to 15°, click places, Enter uses the fixed angle, Esc cancels).
//!
//! Defaults insert a clean part block only: outer lines, KS thread simple lines and the centre
//! line; the title, dimensions and the set plate stay off unless switched on.
//!
//! Every calculation and the drawing geometry live in the engine's `cmd::ksparts`; this file holds
//! the palette state, the preview painter and the placement actions.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{
    self, AngleKind, BeamView, FastenerInput, FastenerView, HBEAM_GROUPS, HBeamGroup, HBeamInput, HoleFit, HoleInput, HoleKind, HoleView, InsertMode,
    KsCheck, KsDrawing, MechKind, MechView, ORingSeries, ORingService, PartKind, PipeKind, PipeThread, RoundBarKind, SectionCategory, SectionInput,
    Series, SlotLength, SnapRingType, SpecialInput, SpecialKind, TubeKind, Verdict, angle_names, channel_names, default_angle_name,
    default_bolt_length, default_channel_name, default_flatbar_name, default_hole_thickness, default_key_length, default_mech_size,
    default_pipe_name, default_roundbar_name, default_snapring_size, default_special_length, default_tap_depth, default_tube_name, find_fastener,
    find_hole, find_key, find_special, flatbar_names, hbeam_names, hole_sizes, mech_sizes, min_set_length, oring_series_sizes, pipe_names,
    roundbar_names, set_length_for_grip, set_missing, sizes_of, snapring_sizes, special_sizes, tube_names,
};
use cadcraft_geom::Vec2;
use egui::{Color32, RichText, Stroke, vec2};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::theme::Tokens;

mod oring_table;

/// Bumped each time the palette opens afresh, so it starts from the defaults.
static KS_PARTS_GEN: AtomicU32 = AtomicU32::new(0);
/// Set by the `ksparts` command (no parameters) to open the palette on the next frame; the command
/// route has no egui context, so the palette reads and clears it.
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);
/// Set by the `ksbom` command (no parameters) to open the palette on its BOM view.
static OPEN_BOM_REQUEST: AtomicBool = AtomicBool::new(false);

const STATE_KEY: &str = "ks_parts_state";
/// Palette width (px) on the right edge of the window.
const PALETTE_WIDTH: f32 = 320.0;
/// Horizontal inner margin of the palette frame (px, each side).
const PALETTE_MARGIN_X: i8 = 10;
/// Fixed width (px) of the rotate button so long insert labels cannot push it out.
const ROTATE_WIDTH: f32 = 86.0;
/// Height (px) of the live preview box.
const PREVIEW_HEIGHT: f32 = 150.0;
/// Accent fill of the active choice and the primary insert button.
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);

// ---------------------------------------------------------------------------------------------
// Part buttons (the `KS 규격` strip)
// ---------------------------------------------------------------------------------------------

/// One KS part entry of the toolbar category menus: `체결류 v` (bolts, nuts, washers, socket screws and
/// the special bolts/nuts), `형강 v` (H/I-beams and the steel sections) and `홀·탭 v` (taps, counterbore,
/// countersink, clearance hole, slot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartButton {
    /// Hex bolt (part thread).
    Bolt,
    /// Hex nut.
    Nut,
    /// Plain washer.
    PlainWasher,
    /// Spring lock washer.
    SpringWasher,
    /// Socket head cap screw (L-wrench bolt).
    SocketScrew,
    /// 특수 볼트·너트 (접시/둥근/무두/전산/아이/앵커볼트, 플랜지/캡/나비너트).
    Special(SpecialKind),
    /// H-beam.
    HBeam,
    /// I-beam.
    IBeam,
    /// L형강 (angle).
    Angle,
    /// ㄷ형강 (channel).
    Channel,
    /// 평철 (flat bar).
    FlatBar,
    /// 각관 (hollow section).
    Tube,
    /// 원형 강관 (SPP / STK·SGT).
    Pipe,
    /// 환봉·육각봉.
    RoundBar,
    /// M 미터나사 탭.
    HoleMTap,
    /// PT/PF 관용나사 탭.
    HolePipeTap,
    /// 렌치볼트 카운터보어.
    HoleCBore,
    /// 접시 카운터싱크.
    HoleCSink,
    /// 관통홀.
    HoleThrough,
    /// 장공 (Slot).
    HoleSlot,
    /// O링 & 홈 (KS B 2805 / KS B 2799).
    ORing,
    /// 깊은 홈 볼 베어링 (KS B 2023).
    Bearing,
    /// 평행 키 · 키홈 (KS B 1311).
    ParallelKey,
    /// 리테이닝 링 / 스냅링 (KS B 1336).
    SnapRing,
}

/// Toolbar category menu of a part button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartGroup {
    /// `체결류 v`.
    Fastener,
    /// `형강 v`.
    Steel,
    /// `홀·탭 v`.
    Hole,
    /// `기계요소 v`.
    Mech,
}

impl PartButton {
    /// Every part button: `체결류` 14 + `형강` 8 + `홀·탭` 6 + `기계요소` 4 (tests iterate them; the toolbar uses the four menus).
    #[cfg(test)]
    pub(crate) const ALL: [PartButton; 32] = [
        PartButton::Bolt,
        PartButton::Nut,
        PartButton::PlainWasher,
        PartButton::SpringWasher,
        PartButton::SocketScrew,
        PartButton::Special(SpecialKind::Countersunk),
        PartButton::Special(SpecialKind::RoundHead),
        PartButton::Special(SpecialKind::SetScrew),
        PartButton::Special(SpecialKind::ThreadedRod),
        PartButton::Special(SpecialKind::EyeBolt),
        PartButton::Special(SpecialKind::AnchorBolt),
        PartButton::Special(SpecialKind::FlangeNut),
        PartButton::Special(SpecialKind::CapNut),
        PartButton::Special(SpecialKind::WingNut),
        PartButton::HBeam,
        PartButton::IBeam,
        PartButton::Angle,
        PartButton::Channel,
        PartButton::FlatBar,
        PartButton::Tube,
        PartButton::Pipe,
        PartButton::RoundBar,
        PartButton::HoleMTap,
        PartButton::HolePipeTap,
        PartButton::HoleCBore,
        PartButton::HoleCSink,
        PartButton::HoleThrough,
        PartButton::HoleSlot,
        PartButton::ORing,
        PartButton::Bearing,
        PartButton::ParallelKey,
        PartButton::SnapRing,
    ];

    /// Buttons of the `체결류 v` menu, in menu order.
    pub(crate) const FASTENER_MENU: [PartButton; 14] = [
        PartButton::Bolt,
        PartButton::Nut,
        PartButton::PlainWasher,
        PartButton::SpringWasher,
        PartButton::SocketScrew,
        PartButton::Special(SpecialKind::Countersunk),
        PartButton::Special(SpecialKind::RoundHead),
        PartButton::Special(SpecialKind::SetScrew),
        PartButton::Special(SpecialKind::ThreadedRod),
        PartButton::Special(SpecialKind::EyeBolt),
        PartButton::Special(SpecialKind::AnchorBolt),
        PartButton::Special(SpecialKind::FlangeNut),
        PartButton::Special(SpecialKind::CapNut),
        PartButton::Special(SpecialKind::WingNut),
    ];

    /// Buttons of the `형강 v` menu, in menu order.
    pub(crate) const STEEL_MENU: [PartButton; 8] = [
        PartButton::HBeam,
        PartButton::IBeam,
        PartButton::Angle,
        PartButton::Channel,
        PartButton::FlatBar,
        PartButton::Tube,
        PartButton::Pipe,
        PartButton::RoundBar,
    ];

    /// Buttons of the `홀·탭 v` menu, in menu order.
    pub(crate) const HOLE_MENU: [PartButton; 6] =
        [PartButton::HoleMTap, PartButton::HolePipeTap, PartButton::HoleCBore, PartButton::HoleCSink, PartButton::HoleThrough, PartButton::HoleSlot];

    /// Buttons of the `기계요소 v` menu, in menu order.
    pub(crate) const MECH_MENU: [PartButton; 4] = [PartButton::ORing, PartButton::Bearing, PartButton::ParallelKey, PartButton::SnapRing];

    /// Category menu this button lives in.
    pub(crate) fn group(self) -> PartGroup {
        match self {
            PartButton::Bolt
            | PartButton::Nut
            | PartButton::PlainWasher
            | PartButton::SpringWasher
            | PartButton::SocketScrew
            | PartButton::Special(_) => PartGroup::Fastener,
            PartButton::HBeam
            | PartButton::IBeam
            | PartButton::Angle
            | PartButton::Channel
            | PartButton::FlatBar
            | PartButton::Tube
            | PartButton::Pipe
            | PartButton::RoundBar => PartGroup::Steel,
            PartButton::HoleMTap
            | PartButton::HolePipeTap
            | PartButton::HoleCBore
            | PartButton::HoleCSink
            | PartButton::HoleThrough
            | PartButton::HoleSlot => PartGroup::Hole,
            PartButton::ORing | PartButton::Bearing | PartButton::ParallelKey | PartButton::SnapRing => PartGroup::Mech,
        }
    }

    /// English source label (translated through `i18n::t`).
    pub(crate) fn label_key(self) -> &'static str {
        match self {
            PartButton::Bolt => "KS part bolt",
            PartButton::Nut => "KS part nut",
            PartButton::PlainWasher => "KS part plain washer",
            PartButton::SpringWasher => "KS part spring washer",
            PartButton::SocketScrew => "KS part socket screw",
            PartButton::Special(k) => match k {
                SpecialKind::Countersunk => "KS part countersunk bolt",
                SpecialKind::RoundHead => "KS part round head bolt",
                SpecialKind::SetScrew => "KS part set screw",
                SpecialKind::ThreadedRod => "KS part threaded rod",
                SpecialKind::EyeBolt => "KS part eye bolt",
                SpecialKind::AnchorBolt => "KS part anchor bolt",
                SpecialKind::FlangeNut => "KS part flange nut",
                SpecialKind::CapNut => "KS part cap nut",
                SpecialKind::WingNut => "KS part wing nut",
            },
            PartButton::HBeam => "KS part H-beam",
            PartButton::IBeam => "KS part I-beam",
            PartButton::Angle => "KS part angle",
            PartButton::Channel => "KS part channel",
            PartButton::FlatBar => "KS part flat bar",
            PartButton::Tube => "KS part tube",
            PartButton::Pipe => "KS part pipe",
            PartButton::RoundBar => "KS part round bar",
            PartButton::HoleMTap => "KS part M tap",
            PartButton::HolePipeTap => "KS part PT PF tap",
            PartButton::HoleCBore => "KS part counterbore",
            PartButton::HoleCSink => "KS part countersink",
            PartButton::HoleThrough => "KS part through hole",
            PartButton::HoleSlot => "KS part slot",
            PartButton::ORing => "KS part O-ring",
            PartButton::Bearing => "KS part bearing",
            PartButton::ParallelKey => "KS part parallel key",
            PartButton::SnapRing => "KS part snap ring",
        }
    }

    /// Select the part this button stands for in the palette state.
    fn apply(self, st: &mut State) {
        match self {
            PartButton::Bolt | PartButton::Nut | PartButton::PlainWasher | PartButton::SpringWasher | PartButton::SocketScrew => {
                st.category = Category::Fastener;
                st.kind = match self {
                    PartButton::Bolt => PartKind::HexBoltPartial,
                    PartButton::Nut => PartKind::HexNut,
                    PartButton::PlainWasher => PartKind::PlainWasher,
                    PartButton::SpringWasher => PartKind::SpringWasher,
                    _ => PartKind::SocketScrew,
                };
                st.normalize_fastener();
            }
            PartButton::Special(kind) => {
                st.category = Category::Special;
                st.special_kind = kind;
                st.normalize_special();
            }
            PartButton::HBeam => {
                st.category = Category::HBeam;
                st.beam_group = Some(HBeamGroup::Hw);
                st.normalize_beam();
            }
            PartButton::IBeam => {
                st.category = Category::HBeam;
                st.beam_group = Some(HBeamGroup::I);
                st.normalize_beam();
            }
            PartButton::Angle => {
                st.category = Category::Angle;
                st.angle_kind = AngleKind::Equal;
                st.angle_name = default_angle_name(AngleKind::Equal).to_string();
                st.normalize_angle();
            }
            PartButton::Channel => {
                st.category = Category::Channel;
                st.channel_name = default_channel_name().to_string();
            }
            PartButton::FlatBar => {
                st.category = Category::FlatBar;
                st.flatbar_custom = false;
                st.flatbar_name = default_flatbar_name().to_string();
            }
            PartButton::Tube => {
                st.category = Category::Tube;
                st.tube_kind = TubeKind::Square;
                st.tube_name = default_tube_name(TubeKind::Square).to_string();
                st.normalize_tube();
            }
            PartButton::Pipe => {
                st.category = Category::Pipe;
                st.pipe_kind = PipeKind::Spp;
                st.pipe_name = default_pipe_name(PipeKind::Spp).to_string();
            }
            PartButton::RoundBar => {
                st.category = Category::RoundBar;
                st.roundbar_kind = RoundBarKind::Round;
                st.roundbar_name = default_roundbar_name(RoundBarKind::Round).to_string();
            }
            PartButton::HoleMTap
            | PartButton::HolePipeTap
            | PartButton::HoleCBore
            | PartButton::HoleCSink
            | PartButton::HoleThrough
            | PartButton::HoleSlot => {
                st.category = Category::Hole;
                st.hole_kind = match self {
                    PartButton::HoleMTap => HoleKind::MTap,
                    PartButton::HolePipeTap => HoleKind::PipeTap,
                    PartButton::HoleCBore => HoleKind::Counterbore,
                    PartButton::HoleCSink => HoleKind::Countersink,
                    PartButton::HoleThrough => HoleKind::Through,
                    _ => HoleKind::Slot,
                };
                st.normalize_hole();
            }
            PartButton::ORing | PartButton::Bearing | PartButton::ParallelKey | PartButton::SnapRing => {
                st.category = Category::Mech;
                let kind = match self {
                    PartButton::ORing => MechKind::ORing,
                    PartButton::Bearing => MechKind::Bearing,
                    PartButton::ParallelKey => MechKind::Key,
                    _ => MechKind::SnapRing,
                };
                if st.mech_kind != kind {
                    // A different mechanical part starts on its own default view (O-ring: groove section),
                    // the same as picking it in the kind combo; the previous part's view is not kept.
                    st.mech_kind = kind;
                    st.mech_view = kind.default_view();
                }
                if kind == MechKind::ORing {
                    // Opening the O-ring button always starts on the P series (P-22A default).
                    st.mech_oring_series = ORingSeries::P;
                }
                st.mech_size = match st.mech_kind {
                    MechKind::SnapRing => default_snapring_size(st.mech_ring_type).to_string(),
                    _ => default_mech_size(st.mech_kind).to_string(),
                };
                st.material = match st.mech_kind {
                    MechKind::ORing => "NBR".to_string(),
                    MechKind::Bearing => "SUJ2".to_string(),
                    MechKind::Key => "S45C".to_string(),
                    MechKind::SnapRing => "SK5".to_string(),
                };
                st.normalize_mech();
            }
        }
        st.reset_view();
    }
}

/// Whether the palette is open on its BOM view (for the toolbar BOM button highlight).
pub(crate) fn bom_view_active(ctx: &egui::Context) -> bool {
    temp::<State>(ctx, STATE_KEY).is_some_and(|s| s.open && s.bom_view)
}

/// The part button matching the palette's current part, when the palette is open.
pub(crate) fn active_button(ctx: &egui::Context) -> Option<PartButton> {
    let st = temp::<State>(ctx, STATE_KEY)?;
    if !st.open {
        return None;
    }
    Some(match st.category {
        Category::Fastener => match st.kind {
            PartKind::HexBoltPartial | PartKind::HexBoltFull => PartButton::Bolt,
            PartKind::HexNut => PartButton::Nut,
            PartKind::PlainWasher => PartButton::PlainWasher,
            PartKind::SpringWasher => PartButton::SpringWasher,
            PartKind::SocketScrew => PartButton::SocketScrew,
        },
        Category::Special => PartButton::Special(st.special_kind),
        Category::HBeam => {
            if st.beam_group == Some(HBeamGroup::I) {
                PartButton::IBeam
            } else {
                PartButton::HBeam
            }
        }
        Category::Angle => PartButton::Angle,
        Category::Channel => PartButton::Channel,
        Category::FlatBar => PartButton::FlatBar,
        Category::Tube => PartButton::Tube,
        Category::Pipe => PartButton::Pipe,
        Category::RoundBar => PartButton::RoundBar,
        Category::Hole => match st.hole_kind {
            HoleKind::MTap => PartButton::HoleMTap,
            HoleKind::PipeTap => PartButton::HolePipeTap,
            HoleKind::Counterbore => PartButton::HoleCBore,
            HoleKind::Countersink => PartButton::HoleCSink,
            HoleKind::Through => PartButton::HoleThrough,
            HoleKind::Slot => PartButton::HoleSlot,
        },
        Category::Mech => match st.mech_kind {
            MechKind::ORing => PartButton::ORing,
            MechKind::Bearing => PartButton::Bearing,
            MechKind::Key => PartButton::ParallelKey,
            MechKind::SnapRing => PartButton::SnapRing,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// Palette state
// ---------------------------------------------------------------------------------------------

/// Dialog category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    /// bolts, nuts, washers, socket screws.
    Fastener,
    /// 특수 볼트/너트 (접시/둥근/무두/전산/아이/앵커볼트, 플랜지/캡/나비너트).
    Special,
    /// KS D 3502 H-beams (and I-beams).
    HBeam,
    /// KS D 3502 L형강 (angles).
    Angle,
    /// KS D 3502 ㄷ형강 (channels).
    Channel,
    /// KS D 3052 평철 (flat bars).
    FlatBar,
    /// KS D 3568 각관 (hollow structural sections).
    Tube,
    /// KS D 3507 / KS D 3566 원형 강관 (SPP · STK/SGT).
    Pipe,
    /// KS D 3051 환봉·육각봉.
    RoundBar,
    /// 홀·탭 (M탭, PT/PF탭, C'Bore, C'Sink, 관통홀, 장공).
    Hole,
    /// KS 기계요소 (O링·홈, 깊은 홈 볼 베어링, 평행 키·키홈, 리테이닝 링).
    Mech,
}

/// The computed preview of the current state.
enum Preview {
    Fastener(Box<ksparts::FastenerResult>),
    HBeam(Box<ksparts::HBeamResult>),
    Section(Box<ksparts::SectionResult>),
    Special(Box<ksparts::SpecialResult>),
    Hole(Box<ksparts::HoleResult>),
    Mech(Box<ksparts::MechResult>),
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    open: bool,
    category: Category,
    kind: PartKind,
    series: Series,
    size: String,
    length: f64,
    mode: InsertMode,
    plate_t: f64,
    beam_group: Option<HBeamGroup>,
    beam_name: String,
    beam_length: f64,
    angle_kind: AngleKind,
    angle_name: String,
    channel_name: String,
    flatbar_name: String,
    flatbar_custom: bool,
    flatbar_b: f64,
    flatbar_t: f64,
    tube_kind: TubeKind,
    tube_name: String,
    pipe_kind: PipeKind,
    pipe_name: String,
    roundbar_kind: RoundBarKind,
    roundbar_name: String,
    special_kind: SpecialKind,
    special_size: String,
    special_length: f64,
    hole_kind: HoleKind,
    hole_size: String,
    hole_view: HoleView,
    hole_thread: PipeThread,
    hole_thickness: f64,
    hole_depth: f64,
    hole_fit: HoleFit,
    hole_slot_len: SlotLength,
    mech_kind: MechKind,
    mech_size: String,
    mech_ring_type: SnapRingType,
    mech_service: ORingService,
    /// O-ring series button (`P | G | S | AN | 사용자 지정`).
    mech_oring_series: ORingSeries,
    /// Custom O-ring inner diameter d1 (mm).
    mech_oring_d1: f64,
    /// Custom O-ring cross-section CS (mm).
    mech_oring_cs: f64,
    /// Custom O-ring compression ratio (0.25 = 25 %).
    mech_oring_compression: f64,
    /// O-ring spec table (`규격표`) floating window is open.
    oring_table_open: bool,
    /// Series filter of the spec table (`None` = 전체).
    oring_table_filter: Option<ORingSeries>,
    /// Search text of the spec table (designation or d1 / CS / bore).
    oring_table_query: String,
    mech_length: f64,
    mech_view: MechView,
    view: FastenerView,
    beam_view: BeamView,
    include_center: bool,
    include_dims: bool,
    include_title: bool,
    include_plate: bool,
    include_block: bool,
    material: String,
    /// Palette shows the BOM (parts list) view instead of the part inputs.
    bom_view: bool,
    /// Fixed rotation (degrees CCW) of the inserted part: the angle box, `회전 90°` and the
    /// angle Enter places with while dragging.
    rotation_deg: f64,
    /// Drag the insertion angle after clicking the insertion point (default on): 1st click fixes
    /// the point, the mouse sets the angle (Shift = 15° snap), the 2nd click places; off places
    /// at the fixed angle on the first click.
    rotate_drag: bool,
    /// Set assembly only: `false` (`고정 T`, default) keeps the palette grip length `T` (and its
    /// bolt length `L`) while the drag only sets the angle; `true` (`드래그 T`) also sets `T` from
    /// the drag distance and recomputes `L`.
    grip_drag: bool,
    zoom: f32,
    pan: egui::Vec2,
    error: Option<String>,
    picking: bool,
    active_params: Option<Value>,
}

impl State {
    fn new(generation: u32, uid: Option<u64>) -> Self {
        let kind = PartKind::HexBoltPartial;
        let series = Series::Ks;
        let size = "M12".to_string();
        let length = find_fastener(kind, series, &size).map_or(50.0, default_bolt_length);
        State {
            generation,
            uid,
            open: false,
            category: Category::Fastener,
            kind,
            series,
            size,
            length,
            mode: InsertMode::Single,
            plate_t: 20.0,
            beam_group: None,
            beam_name: "H-200×200×8×12".to_string(),
            beam_length: 1000.0,
            angle_kind: AngleKind::Equal,
            angle_name: default_angle_name(AngleKind::Equal).to_string(),
            channel_name: default_channel_name().to_string(),
            flatbar_name: default_flatbar_name().to_string(),
            flatbar_custom: false,
            flatbar_b: 100.0,
            flatbar_t: 9.0,
            tube_kind: TubeKind::Square,
            tube_name: default_tube_name(TubeKind::Square).to_string(),
            pipe_kind: PipeKind::Spp,
            pipe_name: default_pipe_name(PipeKind::Spp).to_string(),
            roundbar_kind: RoundBarKind::Round,
            roundbar_name: default_roundbar_name(RoundBarKind::Round).to_string(),
            special_kind: SpecialKind::Countersunk,
            special_size: "M10".to_string(),
            special_length: 30.0,
            hole_kind: HoleKind::MTap,
            hole_size: "M10".to_string(),
            hole_view: HoleView::Plan,
            hole_thread: PipeThread::Pt,
            hole_thickness: 20.0,
            hole_depth: 20.0,
            hole_fit: HoleFit::Medium,
            hole_slot_len: SlotLength::Short,
            mech_kind: MechKind::ORing,
            mech_size: default_mech_size(MechKind::ORing).to_string(),
            mech_ring_type: SnapRingType::Shaft,
            mech_service: ORingService::Static,
            mech_oring_series: ORingSeries::P,
            mech_oring_d1: 21.7,
            mech_oring_cs: 3.5,
            mech_oring_compression: 0.25,
            oring_table_open: false,
            oring_table_filter: None,
            oring_table_query: String::new(),
            mech_length: 0.0,
            mech_view: MechView::Section,
            view: FastenerView::Front,
            beam_view: BeamView::Section,
            include_center: true,
            include_dims: false,
            include_title: false,
            include_plate: false,
            include_block: true,
            material: "SS400".to_string(),
            bom_view: false,
            rotation_deg: 0.0,
            rotate_drag: true,
            grip_drag: false,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            error: None,
            picking: false,
            active_params: None,
        }
    }

    /// The `ksparts` parameters for the current choices (no `at`: placement clicks the point).
    fn params(&self) -> Value {
        let common = |m: &mut serde_json::Map<String, Value>| {
            m.insert("include_center".into(), json!(self.include_center));
            m.insert("include_dims".into(), json!(self.include_dims));
            m.insert("include_title".into(), json!(self.include_title));
            m.insert("include_block".into(), json!(self.include_block));
            m.insert("material".into(), json!(self.material.trim()));
            m.insert("rotation".into(), json!(self.rotation_deg));
            m.insert("rotate_drag".into(), json!(self.rotate_drag));
        };
        match self.category {
            Category::Fastener => {
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!("fastener"));
                m.insert("kind".into(), json!(self.kind.key()));
                m.insert("series".into(), json!(self.series.key()));
                m.insert("size".into(), json!(self.size));
                if self.kind.is_bolt_like() {
                    m.insert("L".into(), json!(self.length));
                }
                m.insert("mode".into(), json!(self.mode.key()));
                if self.mode == InsertMode::Set && self.kind.supports_set() {
                    m.insert("T".into(), json!(self.plate_t));
                    m.insert("grip_drag".into(), json!(self.grip_drag));
                }
                m.insert("view".into(), json!(self.view.key()));
                m.insert("include_plate".into(), json!(self.include_plate));
                common(&mut m);
                Value::Object(m)
            }
            Category::HBeam => {
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!("hbeam"));
                m.insert("name".into(), json!(self.beam_name));
                m.insert("length".into(), json!(self.beam_length));
                m.insert("view".into(), json!(self.beam_view.key()));
                common(&mut m);
                Value::Object(m)
            }
            Category::Special => {
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!("special"));
                m.insert("kind".into(), json!(self.special_kind.key()));
                m.insert("size".into(), json!(self.special_size));
                if self.special_kind.has_length() {
                    m.insert("L".into(), json!(self.special_length));
                }
                common(&mut m);
                Value::Object(m)
            }
            Category::Hole => {
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!("hole"));
                m.insert("kind".into(), json!(self.hole_kind.key()));
                m.insert("size".into(), json!(self.hole_size));
                m.insert("view".into(), json!(self.hole_view.key()));
                m.insert("thickness".into(), json!(self.hole_thickness));
                match self.hole_kind {
                    HoleKind::MTap => {
                        m.insert("depth".into(), json!(self.hole_depth));
                    }
                    HoleKind::PipeTap => {
                        m.insert("depth".into(), json!(self.hole_depth));
                        m.insert("thread".into(), json!(self.hole_thread.key()));
                    }
                    HoleKind::Through => {
                        m.insert("fit".into(), json!(self.hole_fit.key()));
                    }
                    HoleKind::Slot => {
                        m.insert("slotLen".into(), json!(self.hole_slot_len.key()));
                    }
                    HoleKind::Counterbore | HoleKind::Countersink => {}
                }
                common(&mut m);
                Value::Object(m)
            }
            Category::Mech => {
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!("mech"));
                m.insert("kind".into(), json!(self.mech_kind.key()));
                if self.mech_kind == MechKind::ORing {
                    m.insert("oringSeries".into(), json!(self.mech_oring_series.key()));
                    if self.mech_oring_series == ORingSeries::Custom {
                        m.insert("size".into(), json!("CUSTOM"));
                        m.insert("d1".into(), json!(self.mech_oring_d1));
                        m.insert("cs".into(), json!(self.mech_oring_cs));
                        m.insert("compression".into(), json!(self.mech_oring_compression));
                    } else {
                        m.insert("size".into(), json!(self.mech_size));
                    }
                    m.insert("service".into(), json!(self.mech_service.key()));
                } else {
                    m.insert("size".into(), json!(self.mech_size));
                }
                m.insert("view".into(), json!(self.mech_view.key()));
                if self.mech_kind == MechKind::SnapRing {
                    m.insert("ringType".into(), json!(self.mech_ring_type.key()));
                }
                if self.mech_kind == MechKind::Key {
                    m.insert("L".into(), json!(self.mech_length));
                }
                common(&mut m);
                Value::Object(m)
            }
            Category::Angle | Category::Channel | Category::FlatBar | Category::Tube | Category::Pipe | Category::RoundBar => {
                let category = self.section_category();
                let mut m = serde_json::Map::new();
                m.insert("category".into(), json!(category.key()));
                match category {
                    SectionCategory::Angle => {
                        m.insert("name".into(), json!(self.angle_name));
                    }
                    SectionCategory::Channel => {
                        m.insert("name".into(), json!(self.channel_name));
                    }
                    SectionCategory::FlatBar => {
                        if self.flatbar_custom {
                            m.insert("b".into(), json!(self.flatbar_b));
                            m.insert("t".into(), json!(self.flatbar_t));
                        } else {
                            m.insert("name".into(), json!(self.flatbar_name));
                        }
                    }
                    SectionCategory::Tube => {
                        m.insert("name".into(), json!(self.tube_name));
                    }
                    SectionCategory::Pipe => {
                        m.insert("name".into(), json!(self.pipe_name));
                    }
                    SectionCategory::RoundBar => {
                        m.insert("name".into(), json!(self.roundbar_name));
                    }
                }
                m.insert("length".into(), json!(self.beam_length));
                m.insert("view".into(), json!(self.beam_view.key()));
                common(&mut m);
                Value::Object(m)
            }
        }
    }

    /// The steel-section family of the current category.
    fn section_category(&self) -> SectionCategory {
        match self.category {
            Category::Angle => SectionCategory::Angle,
            Category::Channel => SectionCategory::Channel,
            Category::FlatBar => SectionCategory::FlatBar,
            Category::Pipe => SectionCategory::Pipe,
            Category::RoundBar => SectionCategory::RoundBar,
            _ => SectionCategory::Tube,
        }
    }

    /// The engine input of the current steel-section choices.
    fn section_input(&self) -> SectionInput {
        let category = self.section_category();
        let (name, b, t) = match category {
            SectionCategory::Angle => (Some(self.angle_name.clone()), None, None),
            SectionCategory::Channel => (Some(self.channel_name.clone()), None, None),
            SectionCategory::FlatBar => {
                if self.flatbar_custom {
                    (None, Some(self.flatbar_b), Some(self.flatbar_t))
                } else {
                    (Some(self.flatbar_name.clone()), None, None)
                }
            }
            SectionCategory::Tube => (Some(self.tube_name.clone()), None, None),
            SectionCategory::Pipe => (Some(self.pipe_name.clone()), None, None),
            SectionCategory::RoundBar => (Some(self.roundbar_name.clone()), None, None),
        };
        SectionInput {
            category,
            name,
            b,
            t,
            length: self.beam_length,
            view: self.beam_view,
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    /// The shared annotation/block switches of the palette.
    fn draw_options(&self) -> ksparts::DrawOptions {
        ksparts::DrawOptions {
            include_center: self.include_center,
            include_dims: self.include_dims,
            include_title: self.include_title,
            include_plate: self.include_plate,
            include_block: self.include_block,
        }
    }

    fn special_input(&self) -> SpecialInput {
        SpecialInput {
            kind: self.special_kind,
            size: self.special_size.clone(),
            length: if self.special_kind.has_length() { self.special_length } else { 0.0 },
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    fn hole_input(&self) -> HoleInput {
        HoleInput {
            kind: self.hole_kind,
            thread: self.hole_thread,
            size: self.hole_size.clone(),
            view: self.hole_view,
            thickness: self.hole_thickness,
            depth: if matches!(self.hole_kind, HoleKind::MTap | HoleKind::PipeTap) { self.hole_depth } else { 0.0 },
            fit: self.hole_fit,
            slot_len: self.hole_slot_len,
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    fn mech_input(&self) -> ksparts::MechInput {
        let custom = self.mech_kind == MechKind::ORing && self.mech_oring_series == ORingSeries::Custom;
        ksparts::MechInput {
            kind: self.mech_kind,
            size: if custom { "CUSTOM".to_string() } else { self.mech_size.clone() },
            ring_type: self.mech_ring_type,
            service: self.mech_service,
            oring_series: self.mech_oring_series,
            oring_d1: self.mech_oring_d1,
            oring_cs: self.mech_oring_cs,
            oring_compression: self.mech_oring_compression,
            length: if self.mech_kind == MechKind::Key { self.mech_length } else { 0.0 },
            view: self.mech_view,
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    fn fastener_input(&self) -> FastenerInput {
        FastenerInput {
            kind: self.kind,
            series: self.series,
            size: self.size.clone(),
            length: if self.kind.is_bolt_like() { self.length } else { 0.0 },
            mode: if self.kind.supports_set() { self.mode } else { InsertMode::Single },
            plate_t: self.plate_t,
            view: self.view,
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    fn hbeam_input(&self) -> HBeamInput {
        HBeamInput {
            name: self.beam_name.clone(),
            length: self.beam_length,
            view: self.beam_view,
            options: self.draw_options(),
            rotation_deg: self.rotation_deg,
        }
    }

    /// Sizes offered for the current kind/series.
    fn sizes(&self) -> Vec<&'static str> {
        sizes_of(self.kind, self.series)
    }

    /// After a kind/series change: keep the call size when it exists, else the nearest diameter
    /// (or M12), reset the length to the default, and leave set mode when the size has no set.
    fn normalize_fastener(&mut self) {
        let sizes = self.sizes();
        if !sizes.iter().any(|s| *s == self.size) {
            let want = self.size.trim_start_matches('M').parse::<f64>().unwrap_or(12.0);
            let nearest = sizes.iter().min_by(|a, b| {
                let da = (a.trim_start_matches('M').parse::<f64>().unwrap_or(0.0) - want).abs();
                let db = (b.trim_start_matches('M').parse::<f64>().unwrap_or(0.0) - want).abs();
                da.total_cmp(&db)
            });
            self.size = nearest.map_or_else(|| "M12".to_string(), |s| (*s).to_string());
        }
        if self.kind.is_bolt_like()
            && let Some(part) = find_fastener(self.kind, self.series, &self.size)
        {
            self.length = default_bolt_length(part);
        }
        if self.mode == InsertMode::Set && (!self.kind.supports_set() || !set_missing(self.kind, self.series, &self.size).is_empty()) {
            self.mode = InsertMode::Single;
        }
        if self.mode == InsertMode::Set {
            self.apply_set_grip();
        }
    }

    /// When the set assembly is chosen, raise a too-short bolt length to the next 5 mm step at or
    /// above the minimum recommended length `T + washers + nut + 2P` (the user can shorten it again
    /// and see the warning).
    fn bump_length_for_set(&mut self) {
        if let Some(l) = set_length_for_grip(self.kind, self.series, &self.size, self.plate_t)
            && self.length + 1e-9 < l
        {
            self.length = l;
        }
    }

    /// Set-mode grip length `T` → the recommended bolt length `L` (5 mm step of
    /// `T + h(평와샤) + h(스프링와샤) + m(너트) + 2P`), so the drawn set, the block attributes
    /// (`SPEC`, `LENGTH`, `UNIT_MASS`, `MASS`) and the BOM follow the changed `T`.
    fn apply_set_grip(&mut self) {
        if self.mode == InsertMode::Set
            && let Some(l) = set_length_for_grip(self.kind, self.series, &self.size, self.plate_t)
        {
            self.length = l;
        }
    }

    /// After a group change in H-beam: keep the beam when it belongs to the group, else the first.
    fn normalize_beam(&mut self) {
        let names = hbeam_names(self.beam_group);
        if !names.iter().any(|n| *n == self.beam_name)
            && let Some(first) = names.first()
        {
            self.beam_name = (*first).to_string();
        }
    }

    /// After an angle kind change: keep the designation when it belongs to the kind, else that kind's default.
    fn normalize_angle(&mut self) {
        let names = angle_names(Some(self.angle_kind));
        if !names.iter().any(|n| *n == self.angle_name) {
            self.angle_name = default_angle_name(self.angle_kind).to_string();
        }
    }

    /// After a tube kind change: keep the designation when it belongs to the kind, else that kind's default.
    fn normalize_tube(&mut self) {
        let names = tube_names(Some(self.tube_kind));
        if !names.iter().any(|n| *n == self.tube_name) {
            self.tube_name = default_tube_name(self.tube_kind).to_string();
        }
    }

    /// After a special-kind change: keep the call size when it exists, else the nearest one, and
    /// reset the length to that kind's default.
    fn normalize_special(&mut self) {
        let sizes = special_sizes(self.special_kind);
        if !sizes.iter().any(|s| *s == self.special_size)
            && let Some(first) = sizes.first()
        {
            self.special_size = (*first).to_string();
        }
        if let Some(part) = find_special(self.special_kind, &self.special_size) {
            self.special_length = default_special_length(self.special_kind, part.d);
        }
    }

    /// After a hole-kind change: keep the call size when it exists, else the first, and reset the
    /// plate thickness and tap depth to the kind's defaults.
    fn normalize_hole(&mut self) {
        let sizes = hole_sizes(self.hole_kind);
        if !sizes.iter().any(|s| *s == self.hole_size)
            && let Some(first) = sizes.first()
        {
            self.hole_size = (*first).to_string();
        }
        if let Some(row) = find_hole(self.hole_kind, &self.hole_size) {
            self.hole_thickness = default_hole_thickness(row.d);
            self.hole_depth = default_tap_depth(self.hole_kind, row.d).max(0.1);
        }
    }

    /// After a mechanical-element change: keep the call size when it exists, else the kind's
    /// default; the view falls back to the kind's default when it is not offered (snap ring: front only);
    /// the key length resets to the table default.
    fn normalize_mech(&mut self) {
        let sizes: Vec<&str> = match self.mech_kind {
            MechKind::SnapRing => snapring_sizes(self.mech_ring_type),
            MechKind::ORing => oring_series_sizes(self.mech_oring_series),
            _ => mech_sizes(self.mech_kind),
        };
        let custom_oring = self.mech_kind == MechKind::ORing && self.mech_oring_series == ORingSeries::Custom;
        if !custom_oring && !sizes.iter().any(|s| *s == self.mech_size) {
            self.mech_size = match self.mech_kind {
                MechKind::SnapRing => default_snapring_size(self.mech_ring_type).to_string(),
                MechKind::ORing => self.mech_oring_series.default_size().to_string(),
                _ => default_mech_size(self.mech_kind).to_string(),
            };
        }
        let views = self.mech_kind.views();
        if !views.contains(&self.mech_view) {
            self.mech_view = self.mech_kind.default_view();
        }
        if self.mech_kind == MechKind::Key
            && let Some(row) = find_key(&self.mech_size)
        {
            self.mech_length = default_key_length(row);
        }
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }
}

fn compute_state(st: &State) -> Result<Preview, String> {
    match st.category {
        Category::Fastener => ksparts::compute_fastener(&st.fastener_input()).map(|r| Preview::Fastener(Box::new(r))),
        Category::Special => ksparts::compute_special(&st.special_input()).map(|r| Preview::Special(Box::new(r))),
        Category::HBeam => ksparts::compute_hbeam(&st.hbeam_input()).map(|r| Preview::HBeam(Box::new(r))),
        Category::Angle | Category::Channel | Category::FlatBar | Category::Tube | Category::Pipe | Category::RoundBar => {
            ksparts::compute_section(&st.section_input()).map(|r| Preview::Section(Box::new(r)))
        }
        Category::Hole => ksparts::compute_hole(&st.hole_input()).map(|r| Preview::Hole(Box::new(r))),
        Category::Mech => ksparts::compute_mech(&st.mech_input()).map(|r| Preview::Mech(Box::new(r))),
    }
}

fn preview_parts(p: &Preview) -> (&str, &KsDrawing, &[KsCheck]) {
    match p {
        Preview::Fastener(r) => (&r.title, &r.drawing, &r.checks),
        Preview::HBeam(r) => (&r.title, &r.drawing, &r.checks),
        Preview::Section(r) => (&r.title, &r.drawing, &r.checks),
        Preview::Special(r) => (&r.title, &r.drawing, &r.checks),
        Preview::Hole(r) => (&r.title, &r.drawing, &r.checks),
        Preview::Mech(r) => (&r.title, &r.drawing, &r.checks),
    }
}

fn preview_verdict(p: &Preview) -> Verdict {
    match p {
        Preview::Fastener(r) => r.verdict,
        Preview::HBeam(r) => r.verdict,
        Preview::Section(r) => r.verdict,
        Preview::Special(r) => r.verdict,
        Preview::Hole(r) => r.verdict,
        Preview::Mech(r) => r.verdict,
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

// ---------------------------------------------------------------------------------------------
// Opening, placement actions
// ---------------------------------------------------------------------------------------------

/// Open the KS parts palette (the `ksparts` command without parameters). The palette reads the
/// request on its next frame.
pub(crate) fn open(_app: &mut CadApp) {
    OPEN_REQUEST.store(true, Ordering::Relaxed);
}

/// Open the KS parts palette on its BOM (parts list) view (the `ksbom` command without parameters,
/// or the toolbar `BOM` button).
pub(crate) fn open_bom(_app: &mut CadApp) {
    OPEN_BOM_REQUEST.store(true, Ordering::Relaxed);
}

/// Close the KS parts palette if it is open (the calculator/detail palettes call this so only one
/// right-dock palette is shown at a time).
pub(crate) fn close(ctx: &egui::Context) {
    if let Some(mut st) = temp::<State>(ctx, STATE_KEY)
        && st.open
    {
        st.open = false;
        st.picking = false;
        st.active_params = None;
        st.oring_table_open = false;
        set_temp(ctx, STATE_KEY, st);
    }
}

/// Open the palette with the part of a `KS 규격` strip button selected. When the palette is
/// already open on this drawing only the selection changes, keeping the other choices.
pub(crate) fn open_button(app: &mut CadApp, ctx: &egui::Context, button: PartButton) {
    let uid = drawing_uid(app);
    let generation = KS_PARTS_GEN.load(Ordering::Relaxed);
    let existing = temp::<State>(ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open);
    if let Some(mut st) = existing {
        button.apply(&mut st);
        st.error = None;
        // While placing, `palette` restarts the placement with the new part on its next frame.
        set_temp(ctx, STATE_KEY, st);
        return;
    }
    if app.session.doc().is_err() {
        return;
    }
    if app.session.running.as_ref().is_some_and(|r| r.id != "ksparts") {
        app.session.cancel();
    }
    super::ks_calc::close(ctx);
    super::ks_detail::close(ctx);
    super::ks_title::close(ctx);
    KS_PARTS_GEN.fetch_add(1, Ordering::Relaxed);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    button.apply(&mut st);
    set_temp(ctx, STATE_KEY, st);
}

/// Start the continuous placement of the current part: each clicked point inserts the 1:1 block
/// and the command keeps running until Esc (or Enter).
fn start_placement(app: &mut CadApp, st: &mut State) -> bool {
    let params = st.params();
    st.error = None;
    match app.session.start_ksparts_placement(&params) {
        Ok(()) => {
            st.picking = true;
            st.active_params = Some(params);
            true
        }
        Err(e) => {
            st.picking = false;
            st.active_params = None;
            st.error = Some(e.to_string());
            false
        }
    }
}

/// Called each logic frame: when the placement started from the palette has ended (Esc, Enter or
/// another command), clear the palette's placing flag. The docked palette itself stays open.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.picking {
        return;
    }
    if app.session.running.as_ref().map(|r| r.id.as_str()) != Some("ksparts") {
        st.picking = false;
        st.active_params = None;
        set_temp(ctx, STATE_KEY, st);
    }
}

// ---------------------------------------------------------------------------------------------
// Palette drawing
// ---------------------------------------------------------------------------------------------

fn ks_parts_number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn selectable(ui: &mut egui::Ui, active: bool, text: &str) -> egui::Response {
    let t = Tokens::get();
    let rich = RichText::new(text).color(if active { Color32::WHITE } else { t.text });
    ui.add(egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { t.control }).stroke(Stroke::NONE).min_size(vec2(0.0, 24.0)))
}

fn view_key_fastener(v: FastenerView) -> &'static str {
    match v {
        FastenerView::Front => "Front view",
        FastenerView::Side => "Side view",
        FastenerView::Both => "Front + side view",
    }
}

fn view_key_beam(v: BeamView) -> &'static str {
    match v {
        BeamView::Section => "Section view",
        BeamView::Elevation => "Elevation view",
        BeamView::Both => "Section + elevation",
    }
}

fn view_key_hole(v: HoleView) -> &'static str {
    match v {
        HoleView::Plan => "Plan view",
        HoleView::Section => "Section view",
        HoleView::Both => "Plan + section",
    }
}

fn view_key_mech(kind: MechKind, v: MechView) -> &'static str {
    match (kind, v) {
        (_, MechView::Front) => {
            if kind == MechKind::Key {
                "Plan view"
            } else {
                "Front view"
            }
        }
        (_, MechView::Section) => "Section view",
        (_, MechView::Both) => {
            if kind == MechKind::Key {
                "Plan + section"
            } else {
                "Front + section view"
            }
        }
    }
}

fn draw_mech_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Mechanical element")).weak());
    egui::ComboBox::from_id_salt("ks_parts_mech_kind").selected_text(st.mech_kind.label()).width(ui.available_width().min(260.0)).show_ui(ui, |ui| {
        for k in MechKind::ALL {
            if ui.selectable_label(st.mech_kind == k, k.label()).clicked() && st.mech_kind != k {
                st.mech_kind = k;
                st.mech_view = k.default_view();
                if k == MechKind::ORing {
                    st.mech_oring_series = ORingSeries::P;
                    st.mech_size = ORingSeries::P.default_size().to_string();
                }
                st.normalize_mech();
                st.reset_view();
                st.error = None;
            }
        }
    });
    if st.mech_kind == MechKind::SnapRing {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("Snap ring type")).weak());
        let mut ring_type = st.mech_ring_type;
        let labels: Vec<(SnapRingType, &str)> =
            vec![(SnapRingType::Shaft, crate::i18n::t("Shaft ring (S)")), (SnapRingType::Bore, crate::i18n::t("Bore ring (R)"))];
        if kind_selector(ui, &mut ring_type, &labels) {
            st.mech_ring_type = ring_type;
            st.mech_size = default_snapring_size(ring_type).to_string();
            st.normalize_mech();
            st.reset_view();
            st.error = None;
        }
    }
    if st.mech_kind == MechKind::ORing {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("O-ring series")).weak());
        ui.horizontal_wrapped(|ui| {
            for series in ORingSeries::ALL {
                let active = st.mech_oring_series == series;
                // Only 사용자 지정 is a word; P · G · S · AN stay verbatim (the Korean catalog has
                // `S` → `남`, compass south, so translating the letter would show `남` here).
                let series_label = if series == ORingSeries::Custom { crate::i18n::t(series.label()) } else { series.label() };
                if selectable(ui, active, series_label).clicked() && !active {
                    st.mech_oring_series = series;
                    if series != ORingSeries::Custom {
                        st.mech_size = series.default_size().to_string();
                    }
                    st.normalize_mech();
                    st.reset_view();
                    st.error = None;
                }
            }
            // Spec table (`규격표`) button next to the series selector: opens the floating list of
            // every O-ring row (P · G · S · AN). Opening it syncs the series filter with the
            // palette's current series (or 전체 for 사용자 지정).
            let table_open = st.oring_table_open;
            let resp = selectable(ui, table_open, crate::i18n::t("Spec table"))
                .on_hover_text(crate::i18n::t("Open the O-ring spec table (all series, search, click a row to select)"));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), table_open, crate::i18n::t("Spec table")));
            if resp.clicked() {
                st.oring_table_open = !st.oring_table_open;
                if st.oring_table_open {
                    st.oring_table_filter = if st.mech_oring_series == ORingSeries::Custom { None } else { Some(st.mech_oring_series) };
                    st.oring_table_query.clear();
                }
            }
        });
        if st.mech_oring_series == ORingSeries::Custom {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Inner diameter d1 (mm)")).weak());
                if ui.add(egui::DragValue::new(&mut st.mech_oring_d1).speed(0.1).range(0.1..=2000.0).max_decimals(2)).changed() {
                    st.error = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Cross-section CS (mm)")).weak());
                if ui.add(egui::DragValue::new(&mut st.mech_oring_cs).speed(0.05).range(0.1..=200.0).max_decimals(2)).changed() {
                    st.error = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Compression ratio (%)")).weak());
                let mut pct = st.mech_oring_compression * 100.0;
                if ui.add(egui::DragValue::new(&mut pct).speed(0.5).range(5.0..=45.0).max_decimals(1).suffix(" %")).changed() {
                    st.mech_oring_compression = pct / 100.0;
                    st.error = None;
                }
            });
        }
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("O-ring service")).weak());
        let mut service = st.mech_service;
        let labels: Vec<(ORingService, &str)> =
            vec![(ORingService::Static, crate::i18n::t("Static (fixed)")), (ORingService::Dynamic, crate::i18n::t("Dynamic (moving)"))];
        if kind_selector(ui, &mut service, &labels) {
            st.mech_service = service;
            st.reset_view();
            st.error = None;
        }
    }
    let custom_oring = st.mech_kind == MechKind::ORing && st.mech_oring_series == ORingSeries::Custom;
    if !custom_oring {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Call size")).weak());
                let sizes: Vec<&str> = match st.mech_kind {
                    MechKind::SnapRing => snapring_sizes(st.mech_ring_type),
                    MechKind::ORing => oring_series_sizes(st.mech_oring_series),
                    _ => mech_sizes(st.mech_kind),
                };
                egui::ComboBox::from_id_salt("ks_parts_mech_size").selected_text(st.mech_size.as_str()).width(140.0).show_ui(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("ks_parts_mech_size_list").max_height(240.0).show(ui, |ui| {
                        for size in sizes {
                            if ui.selectable_label(st.mech_size == size, size).clicked() && st.mech_size != size {
                                st.mech_size = size.to_string();
                                st.normalize_mech();
                                st.reset_view();
                                st.error = None;
                            }
                        }
                    });
                });
            });
            if st.mech_kind == MechKind::Key {
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::t("Key length L (mm)")).weak());
                    if ui.add(egui::DragValue::new(&mut st.mech_length).speed(1.0).range(1.0..=2000.0).max_decimals(1)).changed() {
                        st.error = None;
                    }
                });
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("View direction")).weak());
        egui::ComboBox::from_id_salt("ks_parts_mech_view")
            .selected_text(crate::i18n::t(view_key_mech(st.mech_kind, st.mech_view)))
            .width(132.0)
            .show_ui(ui, |ui| {
                for v in st.mech_kind.views() {
                    if ui.selectable_label(st.mech_view == *v, crate::i18n::t(view_key_mech(st.mech_kind, *v))).clicked() && st.mech_view != *v {
                        st.mech_view = *v;
                        st.reset_view();
                    }
                }
            });
    });
}

fn draw_fastener_inputs(ui: &mut egui::Ui, st: &mut State) {
    // Standard series (KS annex = DIN family vs ISO).
    ui.label(RichText::new(crate::i18n::t("Standard series")).weak());
    ui.horizontal(|ui| {
        for series in [Series::Ks, Series::Iso] {
            let name = match series {
                Series::Ks => crate::i18n::t("KS Annex (DIN)"),
                Series::Iso => "ISO",
            };
            if selectable(ui, st.series == series, name).clicked() && st.series != series {
                st.series = series;
                st.normalize_fastener();
                st.reset_view();
                st.error = None;
            }
        }
    });
    // Insert mode.
    if st.kind.supports_set() {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("Insert mode")).weak());
        ui.horizontal(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            let w = ((ui.available_width() - spacing) / 2.0).max(90.0);
            for mode in [InsertMode::Single, InsertMode::Set] {
                let label = match mode {
                    InsertMode::Single => crate::i18n::t("Single part"),
                    InsertMode::Set => crate::i18n::t("Set (washer+nut)"),
                };
                let missing = set_missing(st.kind, st.series, &st.size);
                let enabled = mode == InsertMode::Single || missing.is_empty();
                let active = st.mode == mode;
                let rich = RichText::new(label).color(if active { Color32::WHITE } else { Tokens::get().text });
                let btn = egui::Button::new(rich)
                    .fill(if active { ACTIVE_BLUE } else { Tokens::get().control })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(w, 26.0));
                let resp = ui.add_enabled(enabled, btn);
                let resp = if enabled {
                    resp.on_hover_text(crate::i18n::t("Single part, or bolt + plain washer + spring washer + nut"))
                } else {
                    resp.on_disabled_hover_text(crate::tf!("Set assembly unavailable at this size: {parts}", parts = missing.join("·")))
                };
                if resp.clicked() && st.mode != mode {
                    st.mode = mode;
                    if mode == InsertMode::Set {
                        st.bump_length_for_set();
                    }
                    st.reset_view();
                    st.error = None;
                }
            }
        });
    }
    ui.add_space(4.0);
    // Call size and length side by side.
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Call size")).weak());
            let selected = match find_fastener(st.kind, st.series, &st.size).and_then(|f| f.s) {
                Some(s) => format!("{} (s={})", st.size, ks_parts_number(s)),
                None => st.size.clone(),
            };
            egui::ComboBox::from_id_salt("ks_parts_size").selected_text(selected).width(122.0).show_ui(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ks_parts_size_list").max_height(240.0).show(ui, |ui| {
                    for size in st.sizes() {
                        if ui.selectable_label(st.size == size, size).clicked() && st.size != size {
                            st.size = size.to_string();
                            st.normalize_fastener();
                            st.reset_view();
                            st.error = None;
                        }
                    }
                });
            });
        });
        if st.kind.is_bolt_like() {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Length L (mm)")).weak());
                if ui.add(egui::DragValue::new(&mut st.length).speed(1.0).range(1.0..=5000.0).max_decimals(1)).changed() {
                    st.error = None;
                }
            });
        }
    });
    ui.horizontal(|ui| {
        if st.mode == InsertMode::Set && st.kind.supports_set() {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Grip length T (mm)")).weak());
                let t_resp =
                    ui.add(egui::DragValue::new(&mut st.plate_t).speed(0.5).range(0.1..=1000.0).max_decimals(2)).on_hover_text(crate::i18n::t(
                        "Clamped grip length T, from the bolt head bearing face to the clamped plate face; changing it updates the bolt length L",
                    ));
                if t_resp.changed() {
                    st.apply_set_grip();
                    st.error = None;
                }
            });
        }
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("View direction")).weak());
            egui::ComboBox::from_id_salt("ks_parts_view").selected_text(crate::i18n::t(view_key_fastener(st.view))).width(116.0).show_ui(ui, |ui| {
                for v in FastenerView::ALL {
                    if ui.selectable_label(st.view == v, crate::i18n::t(view_key_fastener(v))).clicked() && st.view != v {
                        st.view = v;
                        st.reset_view();
                    }
                }
            });
        });
    });
    if st.mode == InsertMode::Set
        && st.kind.supports_set()
        && let Some(min_l) = min_set_length(st.kind, st.series, &st.size, st.plate_t)
    {
        // How the drawing drag treats the grip length T: keep the palette T (fixed, default) or
        // take T from the drag distance (drag T) and let L follow it.
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::t("Grip length T in drawing")).weak());
            ui.selectable_value(&mut st.grip_drag, false, crate::i18n::t("Fixed T")).on_hover_text(crate::i18n::t(
                "Keep the palette grip length T (and bolt length L) while dragging: the drag only sets the rotation angle",
            ));
            ui.selectable_value(&mut st.grip_drag, true, crate::i18n::t("Drag T")).on_hover_text(crate::i18n::t(
                "The drag distance sets the grip length T (0.5 mm steps, 1 mm with Shift) and the bolt length L follows it",
            ));
        });
        ui.label(RichText::new(crate::tf!("Min recommended L = {l} mm", l = ks_parts_number(min_l))).monospace().weak());
        if st.rotate_drag {
            let hint = if st.grip_drag {
                "On the drawing: drag direction = angle, drag distance = grip length T"
            } else {
                "On the drawing: drag direction = angle (T fixed)"
            };
            ui.label(RichText::new(crate::i18n::t(hint)).weak());
        }
    }
    ui.label(RichText::new(crate::i18n::t("Thread: KS simple line")).weak());
}

fn draw_hbeam_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Group")).weak());
            let text = match st.beam_group {
                None => crate::i18n::t("All").to_string(),
                Some(g) => g.label().to_string(),
            };
            egui::ComboBox::from_id_salt("ks_parts_beam_group").selected_text(text).width(114.0).show_ui(ui, |ui| {
                if ui.selectable_label(st.beam_group.is_none(), crate::i18n::t("All")).clicked() && st.beam_group.is_some() {
                    st.beam_group = None;
                    st.normalize_beam();
                    st.reset_view();
                }
                for g in HBEAM_GROUPS {
                    if ui.selectable_label(st.beam_group == Some(g), g.label()).clicked() && st.beam_group != Some(g) {
                        st.beam_group = Some(g);
                        st.normalize_beam();
                        st.reset_view();
                    }
                }
            });
        });
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Beam length (mm, 0 = section only)")).weak());
            if ui.add(egui::DragValue::new(&mut st.beam_length).speed(10.0).range(0.0..=30000.0).max_decimals(0)).changed() {
                st.error = None;
            }
        });
    });
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    egui::ComboBox::from_id_salt("ks_parts_beam_name").selected_text(st.beam_name.as_str()).width(ui.available_width().min(260.0)).show_ui(
        ui,
        |ui| {
            egui::ScrollArea::vertical().id_salt("ks_parts_beam_list").max_height(240.0).show(ui, |ui| {
                for name in hbeam_names(st.beam_group) {
                    if ui.selectable_label(st.beam_name == name, name).clicked() && st.beam_name != name {
                        st.beam_name = name.to_string();
                        st.reset_view();
                        st.error = None;
                    }
                }
            });
        },
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("View direction")).weak());
        egui::ComboBox::from_id_salt("ks_parts_beam_view").selected_text(crate::i18n::t(view_key_beam(st.beam_view))).width(116.0).show_ui(
            ui,
            |ui| {
                for v in BeamView::ALL {
                    if ui.selectable_label(st.beam_view == v, crate::i18n::t(view_key_beam(v))).clicked() && st.beam_view != v {
                        st.beam_view = v;
                        st.reset_view();
                    }
                }
            },
        );
    });
}

/// Length `L` field and view selector shared by the four steel-section families.
fn section_length_and_view(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Beam length (mm, 0 = section only)")).weak());
    if ui.add(egui::DragValue::new(&mut st.beam_length).speed(10.0).range(0.0..=30000.0).max_decimals(0)).changed() {
        st.error = None;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("View direction")).weak());
        egui::ComboBox::from_id_salt("ks_parts_section_view").selected_text(crate::i18n::t(view_key_beam(st.beam_view))).width(116.0).show_ui(
            ui,
            |ui| {
                for v in BeamView::ALL {
                    if ui.selectable_label(st.beam_view == v, crate::i18n::t(view_key_beam(v))).clicked() && st.beam_view != v {
                        st.beam_view = v;
                        st.reset_view();
                    }
                }
            },
        );
    });
}

/// Two-button sub-family selector (등변/부등변, 정사각/직사각).
fn kind_selector<T: Copy + PartialEq>(ui: &mut egui::Ui, current: &mut T, choices: &[(T, &str)]) -> bool {
    let mut changed = false;
    let spacing = ui.spacing().item_spacing.x;
    let w = ((ui.available_width() - spacing) / 2.0).max(90.0);
    ui.horizontal(|ui| {
        for (value, label) in choices {
            let active = *current == *value;
            let rich = RichText::new(*label).color(if active { Color32::WHITE } else { Tokens::get().text });
            let btn =
                egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { Tokens::get().control }).stroke(Stroke::NONE).min_size(vec2(w, 24.0));
            if ui.add(btn).clicked() && !active {
                *current = *value;
                changed = true;
            }
        }
    });
    changed
}

/// Designation combo of a section table, scrolling inside the docked palette.
fn section_name_combo(ui: &mut egui::Ui, id: &str, list_id: &str, current: &mut String, names: Vec<&'static str>) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(current.as_str()).width(ui.available_width().min(260.0)).show_ui(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(list_id).max_height(240.0).show(ui, |ui| {
            for name in names {
                if ui.selectable_label(current.as_str() == name, name).clicked() && current.as_str() != name {
                    *current = name.to_string();
                    changed = true;
                }
            }
        });
    });
    changed
}

fn draw_angle_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Angle kind")).weak());
    let mut kind = st.angle_kind;
    let labels: Vec<(AngleKind, &str)> =
        vec![(AngleKind::Equal, crate::i18n::t("Equal angle")), (AngleKind::Unequal, crate::i18n::t("Unequal angle"))];
    if kind_selector(ui, &mut kind, &labels) {
        st.angle_kind = kind;
        st.normalize_angle();
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    let names = angle_names(Some(st.angle_kind));
    if section_name_combo(ui, "ks_parts_angle_name", "ks_parts_angle_list", &mut st.angle_name, names) {
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_channel_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    if section_name_combo(ui, "ks_parts_channel_name", "ks_parts_channel_list", &mut st.channel_name, channel_names()) {
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_flatbar_inputs(ui: &mut egui::Ui, st: &mut State) {
    if ui
        .checkbox(&mut st.flatbar_custom, crate::i18n::t("Custom size (width · thickness)"))
        .on_hover_text(crate::i18n::t("Enter width b and thickness t directly instead of picking a table size"))
        .changed()
    {
        st.error = None;
    }
    if st.flatbar_custom {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Width b (mm)")).weak());
                if ui.add(egui::DragValue::new(&mut st.flatbar_b).speed(1.0).range(0.1..=500.0).max_decimals(2)).changed() {
                    st.error = None;
                }
            });
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Thickness t (mm)")).weak());
                if ui.add(egui::DragValue::new(&mut st.flatbar_t).speed(0.5).range(0.1..=100.0).max_decimals(2)).changed() {
                    st.error = None;
                }
            });
        });
    } else {
        ui.label(RichText::new(crate::i18n::t("Section")).weak());
        if section_name_combo(ui, "ks_parts_flatbar_name", "ks_parts_flatbar_list", &mut st.flatbar_name, flatbar_names()) {
            st.reset_view();
            st.error = None;
        }
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_tube_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Tube kind")).weak());
    let mut kind = st.tube_kind;
    let labels: Vec<(TubeKind, &str)> =
        vec![(TubeKind::Square, crate::i18n::t("Square tube")), (TubeKind::Rectangular, crate::i18n::t("Rectangular tube"))];
    if kind_selector(ui, &mut kind, &labels) {
        st.tube_kind = kind;
        st.normalize_tube();
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    let names = tube_names(Some(st.tube_kind));
    if section_name_combo(ui, "ks_parts_tube_name", "ks_parts_tube_list", &mut st.tube_name, names) {
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_pipe_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Pipe family")).weak());
    let mut kind = st.pipe_kind;
    let labels: Vec<(PipeKind, &str)> =
        vec![(PipeKind::Spp, crate::i18n::t("SPP (piping)")), (PipeKind::Sgt, crate::i18n::t("STK/SGT (structural)"))];
    if kind_selector(ui, &mut kind, &labels) {
        st.pipe_kind = kind;
        if !pipe_names(Some(kind)).contains(&st.pipe_name.as_str()) {
            st.pipe_name = default_pipe_name(kind).to_string();
        }
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    let names = pipe_names(Some(st.pipe_kind));
    if section_name_combo(ui, "ks_parts_pipe_name", "ks_parts_pipe_list", &mut st.pipe_name, names) {
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_roundbar_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Bar kind")).weak());
    let mut kind = st.roundbar_kind;
    let labels: Vec<(RoundBarKind, &str)> = vec![(RoundBarKind::Round, crate::i18n::t("Round bar")), (RoundBarKind::Hex, crate::i18n::t("Hex bar"))];
    if kind_selector(ui, &mut kind, &labels) {
        st.roundbar_kind = kind;
        if !roundbar_names(Some(kind)).contains(&st.roundbar_name.as_str()) {
            st.roundbar_name = default_roundbar_name(kind).to_string();
        }
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::t("Section")).weak());
    let names = roundbar_names(Some(st.roundbar_kind));
    if section_name_combo(ui, "ks_parts_roundbar_name", "ks_parts_roundbar_list", &mut st.roundbar_name, names) {
        st.reset_view();
        st.error = None;
    }
    ui.add_space(4.0);
    section_length_and_view(ui, st);
}

fn draw_special_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Special part")).weak());
    egui::ComboBox::from_id_salt("ks_parts_special_kind").selected_text(st.special_kind.label()).width(ui.available_width().min(260.0)).show_ui(
        ui,
        |ui| {
            for k in SpecialKind::ALL {
                if ui.selectable_label(st.special_kind == k, k.label()).clicked() && st.special_kind != k {
                    st.special_kind = k;
                    st.normalize_special();
                    st.reset_view();
                    st.error = None;
                }
            }
        },
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Call size")).weak());
            egui::ComboBox::from_id_salt("ks_parts_special_size").selected_text(st.special_size.as_str()).width(110.0).show_ui(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ks_parts_special_size_list").max_height(220.0).show(ui, |ui| {
                    for size in special_sizes(st.special_kind) {
                        if ui.selectable_label(st.special_size == size, size).clicked() && st.special_size != size {
                            st.special_size = size.to_string();
                            st.normalize_special();
                            st.reset_view();
                            st.error = None;
                        }
                    }
                });
            });
        });
        if st.special_kind.has_length() {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Length L (mm)")).weak());
                let max = if st.special_kind == SpecialKind::ThreadedRod { 12000.0 } else { 3000.0 };
                if ui.add(egui::DragValue::new(&mut st.special_length).speed(1.0).range(1.0..=max).max_decimals(1)).changed() {
                    st.error = None;
                }
            });
        }
    });
}

fn draw_hole_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Hole kind")).weak());
    egui::ComboBox::from_id_salt("ks_parts_hole_kind").selected_text(st.hole_kind.label()).width(ui.available_width().min(260.0)).show_ui(ui, |ui| {
        for k in HoleKind::ALL {
            if ui.selectable_label(st.hole_kind == k, k.label()).clicked() && st.hole_kind != k {
                st.hole_kind = k;
                st.normalize_hole();
                st.reset_view();
                st.error = None;
            }
        }
    });
    if st.hole_kind == HoleKind::PipeTap {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("Thread series")).weak());
        let mut thread = st.hole_thread;
        let labels: Vec<(PipeThread, &str)> = vec![(PipeThread::Pt, "PT"), (PipeThread::Pf, "PF")];
        if kind_selector(ui, &mut thread, &labels) {
            st.hole_thread = thread;
            st.reset_view();
            st.error = None;
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Call size")).weak());
            egui::ComboBox::from_id_salt("ks_parts_hole_size").selected_text(st.hole_size.as_str()).width(110.0).show_ui(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ks_parts_hole_size_list").max_height(220.0).show(ui, |ui| {
                    for size in hole_sizes(st.hole_kind) {
                        if ui.selectable_label(st.hole_size == size, size).clicked() && st.hole_size != size {
                            st.hole_size = size.to_string();
                            st.normalize_hole();
                            st.reset_view();
                            st.error = None;
                        }
                    }
                });
            });
        });
        ui.vertical(|ui| {
            ui.label(RichText::new(crate::i18n::t("Plate thickness (mm)")).weak());
            if ui.add(egui::DragValue::new(&mut st.hole_thickness).speed(0.5).range(1.0..=500.0).max_decimals(2)).changed() {
                st.error = None;
            }
        });
        if matches!(st.hole_kind, HoleKind::MTap | HoleKind::PipeTap) {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t("Tap depth (mm)")).weak());
                let max = st.hole_thickness.max(0.1);
                if ui.add(egui::DragValue::new(&mut st.hole_depth).speed(0.5).range(0.1..=max).max_decimals(2)).changed() {
                    st.error = None;
                }
            });
        }
    });
    match st.hole_kind {
        HoleKind::Through => {
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Fit class")).weak());
            let mut fit = st.hole_fit;
            let labels: Vec<(HoleFit, &str)> = HoleFit::ALL
                .iter()
                .map(|f| {
                    (
                        *f,
                        crate::i18n::t(match f {
                            HoleFit::Fine => "Fine",
                            HoleFit::Medium => "Medium",
                            HoleFit::Coarse => "Coarse",
                        }),
                    )
                })
                .collect();
            if kind_selector(ui, &mut fit, &labels) {
                st.hole_fit = fit;
                st.reset_view();
                st.error = None;
            }
        }
        HoleKind::Slot => {
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Slot")).weak());
            let mut slot = st.hole_slot_len;
            let labels: Vec<(SlotLength, &str)> =
                vec![(SlotLength::Short, crate::i18n::t("Short slot")), (SlotLength::Long, crate::i18n::t("Long slot"))];
            if kind_selector(ui, &mut slot, &labels) {
                st.hole_slot_len = slot;
                st.reset_view();
                st.error = None;
            }
        }
        _ => {}
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("View direction")).weak());
        egui::ComboBox::from_id_salt("ks_parts_hole_view").selected_text(crate::i18n::t(view_key_hole(st.hole_view))).width(116.0).show_ui(
            ui,
            |ui| {
                for v in HoleView::ALL {
                    if ui.selectable_label(st.hole_view == v, crate::i18n::t(view_key_hole(v))).clicked() && st.hole_view != v {
                        st.hole_view = v;
                        st.reset_view();
                    }
                }
            },
        );
    });
}

fn draw_inputs(ui: &mut egui::Ui, st: &mut State) {
    match st.category {
        Category::Fastener => draw_fastener_inputs(ui, st),
        Category::Special => draw_special_inputs(ui, st),
        Category::HBeam => draw_hbeam_inputs(ui, st),
        Category::Angle => draw_angle_inputs(ui, st),
        Category::Channel => draw_channel_inputs(ui, st),
        Category::FlatBar => draw_flatbar_inputs(ui, st),
        Category::Tube => draw_tube_inputs(ui, st),
        Category::Pipe => draw_pipe_inputs(ui, st),
        Category::RoundBar => draw_roundbar_inputs(ui, st),
        Category::Hole => draw_hole_inputs(ui, st),
        Category::Mech => draw_mech_inputs(ui, st),
    }
    ui.add_space(4.0);
    // Block + attributes switch (default ON) and the MATERIAL attribute of the inserted block.
    // Wrapped: the long English label plus the material combo used to overflow the 300 px dock
    // content and push the exact-size panel off the right edge of the window.
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut st.include_block, crate::i18n::t("Group into a block (with attributes)"))
            .on_hover_text(crate::i18n::t("Insert one DXF block with its part information as attributes (BOM); off inserts loose lines"))
            .changed();
        ui.label(RichText::new(crate::i18n::t("Material")).weak());
        egui::ComboBox::from_id_salt("ks_parts_material").selected_text(st.material.as_str()).width(78.0).show_ui(ui, |ui| {
            for m in ["SS400", "S45C", "SCM435", "SUS304", "NBR", "FKM", "SUJ2", "SK5"] {
                if ui.selectable_label(st.material == m, m).clicked() && st.material != m {
                    st.material = m.to_string();
                    st.error = None;
                }
            }
        });
    });
    ui.add_space(2.0);
    ui.label(RichText::new(crate::i18n::t("Drawing elements (default: clean part only)")).weak());
    ui.horizontal_wrapped(|ui| {
        if ui
            .checkbox(&mut st.include_center, crate::i18n::t("Center Line"))
            .on_hover_text(crate::i18n::t("Draw centre lines on the inserted part"))
            .changed()
        {
            st.error = None;
        }
        if ui
            .checkbox(&mut st.include_dims, crate::i18n::t("Dimensions"))
            .on_hover_text(crate::i18n::t("Include dimension lines and labels (off = clean part geometry only)"))
            .changed()
        {
            st.error = None;
        }
        if ui
            .checkbox(&mut st.include_title, crate::i18n::t("Title"))
            .on_hover_text(crate::i18n::t("Include the title and summary text block"))
            .changed()
        {
            st.error = None;
        }
        let plate_ok = st.category == Category::Fastener && st.kind.supports_set() && st.mode == InsertMode::Set;
        ui.add_enabled(plate_ok, egui::Checkbox::new(&mut st.include_plate, crate::i18n::t("Show set plate")))
            .on_hover_text(crate::i18n::t("Draw the clamped plate section (hatch) in the set assembly"));
    });
}

fn verdict_color(v: Verdict) -> Color32 {
    match v {
        Verdict::Ok => Color32::from_rgb(46, 139, 87),
        Verdict::Warn => Color32::from_rgb(184, 128, 24),
        Verdict::Ng => Color32::from_rgb(184, 60, 60),
    }
}

/// Short verdict lines shown under the preview: the recommended-length check for a set assembly,
/// the key dimensions for a single part, area / unit mass / total mass for a beam, plus any
/// warning or NG messages.
fn verdict_lines(p: &Preview) -> Vec<String> {
    let mut lines = Vec::new();
    match p {
        Preview::Fastener(r) => {
            if let (Some(min_l), Some(prot)) = (r.min_length, r.protrusion) {
                lines.push(format!(
                    "{} ({} {} mm)",
                    crate::tf!("Min recommended L = {l} mm", l = ks_parts_number(min_l)),
                    crate::i18n::t("Protrusion"),
                    ks_parts_number(prot)
                ));
                if let Some(sp) = &r.set_parts {
                    lines.push(format!(
                        "{} {} + {} {} + {} {}",
                        crate::i18n::t("Plain washer"),
                        sp.plain.size,
                        crate::i18n::t("Spring lock washer"),
                        sp.spring.size,
                        crate::i18n::t("Hex nut"),
                        sp.nut.size
                    ));
                }
            } else if r.summary.len() > 2 {
                lines.push(r.summary[1].clone());
                lines.push(r.summary[2].clone());
            }
            for c in r.checks.iter().filter(|c| c.verdict != Verdict::Ok) {
                lines.push(format!("{}: {}", c.label, c.message));
            }
        }
        Preview::HBeam(r) => {
            if let Some(s) = r.summary.get(2) {
                lines.push(s.clone());
            }
            if let Some(s) = r.summary.get(3) {
                lines.push(s.clone());
            }
        }
        Preview::Section(r) => {
            if let Some(s) = r.summary.get(2) {
                lines.push(s.clone());
            }
            if let Some(s) = r.summary.get(3) {
                lines.push(s.clone());
            }
        }
        Preview::Special(r) => {
            if let Some(s) = r.summary.get(2) {
                lines.push(s.clone());
            }
        }
        Preview::Hole(r) => {
            if let Some(s) = r.summary.get(2) {
                lines.push(s.clone());
            }
        }
        Preview::Mech(r) => {
            if let Some(s) = r.summary.get(2) {
                lines.push(s.clone());
            }
            for c in r.checks.iter().filter(|c| c.verdict != Verdict::Ok) {
                lines.push(format!("{}: {}", c.label, c.message));
            }
        }
    }
    lines
}

/// Paint the KSPARTS geometry: outer lines, thin lines (thread roots, hidden lines, hatch),
/// dash-dot centre lines, green dimensions and yellow labels, with zoom/pan from the wheel and drag.
fn draw_preview(ui: &mut egui::Ui, st: &mut State, drawing: &KsDrawing, height: f32) {
    let tokens = Tokens::get();
    let avail = ui.available_size();
    let size = egui::vec2(avail.x.max(200.0), height);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 4.0, tokens.field);
    painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0, tokens.border), egui::StrokeKind::Inside);

    // Zoom (wheel) and pan (drag); double-click fits.
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            st.zoom = (st.zoom * (1.0 + scroll * 0.0025)).clamp(0.2, 200.0);
        }
    }
    if resp.dragged() {
        st.pan += resp.drag_delta();
    }
    if resp.double_clicked() {
        st.reset_view();
    }

    let b = drawing.preview_bounds;
    if !(b.width().is_finite() && b.height().is_finite()) || b.width() <= 0.0 || b.height() <= 0.0 {
        return;
    }
    let pad = 12.0_f32;
    let fit = ((rect.width() - 2.0 * pad).max(20.0) / b.width() as f32).min((rect.height() - 2.0 * pad).max(20.0) / b.height() as f32);
    let scale = fit * st.zoom;
    let c = b.center();
    let mid = rect.center() + st.pan;
    let to_screen = |p: Vec2| egui::pos2(mid.x + (p.x - c.x) as f32 * scale, mid.y - (p.y - c.y) as f32 * scale);

    // Outer lines.
    let outline_stroke = egui::Stroke::new((0.16 * scale).clamp(1.2, 2.2), tokens.text);
    for line in &drawing.outline {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(line.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), outline_stroke));
        }
    }
    // Thin solid lines (thread root, hidden lines, hatch).
    let thin_stroke = egui::Stroke::new((0.10 * scale).clamp(0.8, 1.3), Color32::from_rgb(120, 180, 220));
    for line in &drawing.thin {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(line.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), thin_stroke));
        }
    }
    // Centre lines (dash-dot; the CAD linetype carries the pattern).
    let center_stroke = egui::Stroke::new(1.0, Color32::from_rgb(220, 90, 90));
    for line in &drawing.center {
        if line.len() >= 2 {
            let pts: Vec<egui::Pos2> = line.iter().map(|p| to_screen(*p)).collect();
            painter.extend(egui::Shape::dashed_line(&pts, center_stroke, 8.0, 4.0));
        }
    }
    // Dimensions and arrowheads.
    let dim_color = Color32::from_rgb(110, 210, 130);
    let dim_stroke = egui::Stroke::new((0.10 * scale).clamp(0.8, 1.3), dim_color);
    for line in &drawing.dims {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(line.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), dim_stroke));
        }
    }
    // Labels (horizontal or rotated 90° CCW like the CAD text entities).
    let text_color = Color32::from_rgb(240, 208, 70);
    for l in &drawing.labels {
        let px = ((l.height as f32) * scale).clamp(7.0, 20.0);
        let font = egui::FontId::proportional(px);
        if l.rotation.abs() < 1e-6 {
            let anchor = if l.right { egui::Align2::RIGHT_BOTTOM } else { egui::Align2::LEFT_BOTTOM };
            painter.text(to_screen(l.at), anchor, l.text.as_str(), font, text_color);
        } else {
            let w = ks_parts_text_width(&l.text, l.height);
            let dir = Vec2::new(l.rotation.cos(), l.rotation.sin());
            let up = Vec2::new(-l.rotation.sin(), l.rotation.cos());
            let along = if l.right { -w / 2.0 } else { w / 2.0 };
            let center = l.at + dir * along + up * (l.height / 2.0);
            let cs = to_screen(center);
            let galley = painter.layout_no_wrap(l.text.clone(), font, text_color);
            let sz = galley.size();
            let angle = -(l.rotation as f32);
            let (sa, ca) = angle.sin_cos();
            let half = egui::vec2(sz.x * 0.5, sz.y * 0.5);
            let off = egui::vec2(half.x * ca - half.y * sa, half.x * sa + half.y * ca);
            painter.add(egui::epaint::TextShape::new(cs - off, galley, text_color).with_angle(angle));
        }
    }
}

fn ks_parts_text_width(text: &str, h: f64) -> f64 {
    ksparts::ksparts_text_width(text, h)
}

fn draw_preview_section(ui: &mut egui::Ui, st: &mut State, computed: &Result<Preview, String>) {
    let tag = match computed {
        Ok(Preview::Fastener(_)) => {
            if st.mode == InsertMode::Set {
                crate::i18n::t("Set assembly")
            } else {
                crate::i18n::t("Single part")
            }
        }
        Ok(Preview::HBeam(_)) => crate::i18n::t(view_key_beam(st.beam_view)),
        Ok(Preview::Section(_)) => crate::i18n::t(view_key_beam(st.beam_view)),
        Ok(Preview::Special(_)) => crate::i18n::t("Single part"),
        Ok(Preview::Hole(_)) => crate::i18n::t(view_key_hole(st.hole_view)),
        Ok(Preview::Mech(_)) => crate::i18n::t(view_key_mech(st.mech_kind, st.mech_view)),
        Err(_) => "",
    };
    ui.label(RichText::new(format!("{} ({})", crate::i18n::t("Live preview"), tag)).weak());
    match computed {
        Ok(p) => {
            let (_, drawing, _) = preview_parts(p);
            draw_preview(ui, st, drawing, PREVIEW_HEIGHT);
        }
        Err(e) => {
            let t = Tokens::get();
            egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(egui::Margin::same(10)).show(
                ui,
                |ui| {
                    ui.set_min_size(vec2(ui.available_width(), PREVIEW_HEIGHT - 24.0));
                    ui.label(RichText::new(e.as_str()).color(t.warn));
                },
            );
        }
    }
}

fn draw_verdict_box(ui: &mut egui::Ui, computed: &Result<Preview, String>) {
    let t = Tokens::get();
    match computed {
        Err(_) => {}
        Ok(p) => {
            let v = preview_verdict(p);
            let c = verdict_color(v);
            let fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 26);
            egui::Frame::NONE.fill(fill).stroke(Stroke::new(1.0, c)).corner_radius(4.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!(" {} ", v.label())).strong().color(Color32::WHITE).background_color(c));
                    for (i, line) in verdict_lines(p).into_iter().enumerate() {
                        if i > 0 {
                            ui.end_row();
                        }
                        ui.label(RichText::new(line).color(t.text));
                    }
                });
            });
        }
    }
}

/// The BOM view of the palette: parts aggregated from the drawing's KS `INSERT` blocks.
fn draw_bom_view(ui: &mut egui::Ui, table: &ksparts::BomTable) {
    let t = Tokens::get();
    ui.label(
        RichText::new(crate::tf!("KS part blocks: {scanned} · holes left out: {holes}", scanned = table.scanned, holes = table.excluded_holes))
            .weak(),
    );
    if table.rows.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(crate::i18n::t("No KS part blocks in this drawing")).color(t.warn));
        return;
    }
    ui.add_space(4.0);
    egui::Grid::new("ks_bom_grid").num_columns(5).striped(true).spacing(vec2(4.0, 2.0)).show(ui, |ui| {
        for h in ["Part", "Spec", "L", "Qty", "Total kg"] {
            ui.label(RichText::new(crate::i18n::t(h)).strong());
        }
        ui.end_row();
        for r in &table.rows {
            ui.label(format!("{} {}", r.part_name, if r.material.is_empty() { String::new() } else { format!("·{}", r.material) }));
            ui.label(r.spec.as_str());
            ui.label(r.length.as_str());
            ui.label(r.qty.to_string());
            ui.label(format!("{:.3}", r.total_mass()));
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.label(RichText::new(crate::tf!("Total: {qty} pcs · {mass} kg", qty = table.total_qty, mass = format!("{:.3}", table.total_mass))).strong());
}

/// The KS parts palette. Drawn from `CadApp::draw` on the right edge of the window whenever it is
/// open for the current drawing.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want_parts = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    let want_bom = OPEN_BOM_REQUEST.swap(false, Ordering::Relaxed);
    if (want_parts || want_bom) && app.session.doc().is_ok() {
        super::ks_calc::close(&ctx);
        super::ks_detail::close(&ctx);
        super::ks_title::close(&ctx);
        super::ks_ai::close(&ctx);
        if app.session.running.as_ref().is_some_and(|r| r.id != "ksparts") {
            app.session.cancel();
        }
        let uid = drawing_uid(app);
        let generation = KS_PARTS_GEN.load(Ordering::Relaxed);
        let existing = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
        match existing {
            Some(mut st) => {
                if !st.open {
                    KS_PARTS_GEN.fetch_add(1, Ordering::Relaxed);
                    st.generation = KS_PARTS_GEN.load(Ordering::Relaxed);
                }
                st.open = true;
                st.bom_view = want_bom && !want_parts;
                st.error = None;
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                KS_PARTS_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
                st.open = true;
                st.bom_view = want_bom && !want_parts;
                set_temp(&ctx, STATE_KEY, st);
            }
        }
    }
    let uid = drawing_uid(app);
    let generation = KS_PARTS_GEN.load(Ordering::Relaxed);
    let Some(mut st) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open) else { return };
    if app.session.doc().is_err() {
        st.open = false;
        set_temp(&ctx, STATE_KEY, st);
        return;
    }

    // Sync with the interactive placement: clear the flag when the command ended, and restart the
    // placement with the new drawing when a choice changes while placing.
    if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) != Some("ksparts") {
        st.picking = false;
        st.active_params = None;
    }
    let params = st.params();
    if st.picking && st.active_params.as_ref() != Some(&params) {
        match app.session.start_ksparts_placement(&params) {
            Ok(()) => {
                st.active_params = Some(params);
                st.error = None;
            }
            Err(e) => {
                st.picking = false;
                st.active_params = None;
                st.error = Some(e.to_string());
            }
        }
    }

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut insert_clicked = false;
    let mut rotate_clicked = false;
    let mut bom_insert_clicked = false;
    let mut bom_csv_clicked = false;
    // The BOM view scans the current drawing's KS part blocks.
    let bom_table = if st.bom_view { app.session.doc().map(ksparts::scan_bom).ok() } else { None };

    egui::Panel::right("cc_ks_parts")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(PALETTE_MARGIN_X, 8)))
        .show(ui, |ui| {
            // Pin the content width to the dock width: some egui builds size a non-resizable panel
            // from its content, which would shrink the dock to the widest label. Expand the ui's
            // min/max rect to the dock's inner width up front (a plain set_min_width can be lost
            // when the content is narrower than the frame, e.g. English labels in a headless test).
            let inner_w = (PALETTE_WIDTH - 2.0 * f32::from(PALETTE_MARGIN_X)).max(120.0);
            let min = ui.cursor().min;
            ui.expand_to_include_rect(egui::Rect::from_min_size(min, vec2(inner_w, 0.0)));
            ui.set_width_range(inner_w..=inner_w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("KS Parts Palette")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Close")));
                    if resp.clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let spacing = ui.spacing().item_spacing.x;
                let w = ((ui.available_width() - spacing) / 2.0).max(80.0);
                for (bom, key) in [(false, "Parts"), (true, "BOM (parts list)")] {
                    let active = st.bom_view == bom;
                    let rich = RichText::new(crate::i18n::t(key)).color(if active { Color32::WHITE } else { t.text });
                    let btn = egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { t.control }).stroke(Stroke::NONE).min_size(vec2(w, 24.0));
                    if ui.add(btn).clicked() && !active {
                        st.bom_view = bom;
                        st.error = None;
                    }
                }
            });
            let bottom = 116.0;
            let list_h = (ui.available_height() - bottom).max(180.0);
            if let Some(table) = &bom_table {
                egui::ScrollArea::vertical().id_salt("ks_bom_palette_scroll").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    draw_bom_view(ui, table);
                });
                ui.separator();
                if let Some(err) = &st.error {
                    ui.label(RichText::new(err.as_str()).color(t.warn));
                }
                let has_rows = !table.rows.is_empty();
                let btn = egui::Button::new(RichText::new(crate::i18n::t("Insert BOM table into drawing")).color(Color32::WHITE))
                    .fill(ACTIVE_BLUE)
                    .stroke(Stroke::NONE)
                    .min_size(vec2(ui.available_width(), 28.0));
                let resp = ui.add_enabled(has_rows, btn).on_hover_text(crate::i18n::t("Click the table's top-left corner in the drawing"));
                if resp.clicked() {
                    bom_insert_clicked = true;
                }
                let csv_btn =
                    egui::Button::new(RichText::new(crate::i18n::t("Export BOM CSV (Excel)")).strong()).min_size(vec2(ui.available_width(), 26.0));
                let resp = ui.add_enabled(has_rows, csv_btn).on_hover_text(crate::i18n::t("UTF-8 BOM CSV so Korean shows correctly in Excel"));
                if resp.clicked() {
                    bom_csv_clicked = true;
                }
            } else {
                egui::ScrollArea::vertical().id_salt("ks_parts_palette_scroll").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    draw_inputs(ui, &mut st);
                    ui.add_space(6.0);
                    let res = compute_state(&st);
                    draw_preview_section(ui, &mut st, &res);
                    ui.add_space(6.0);
                    draw_verdict_box(ui, &res);
                    ui.label(RichText::new(crate::i18n::t("Wheel: zoom · Drag: pan · Double-click: fit")).weak());
                });
                ui.separator();
                if let Some(err) = &st.error {
                    ui.label(RichText::new(err.as_str()).color(t.warn));
                }
                // Rotation: any angle typed or dragged here (0–360°), plus the fixed 90° step button.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::t("Rotation")).weak());
                    let angle = ui
                        .add(egui::DragValue::new(&mut st.rotation_deg).range(0.0..=360.0).speed(1.0).max_decimals(2).suffix("°"))
                        .on_hover_text(crate::i18n::t("Rotation angle of the inserted part (0–360°): type or drag to set any angle"));
                    if angle.changed() {
                        st.rotation_deg = ksparts::normalize_angle_deg(st.rotation_deg);
                        st.error = None;
                    }
                    let rotate = ui
                        .add_sized(vec2(ROTATE_WIDTH, 26.0), egui::Button::new(RichText::new(crate::i18n::t("Rotate 90°")).strong()).truncate())
                        .on_hover_text(crate::tf!(
                            "Rotate the inserted block by 90° counter-clockwise (current {deg}°)",
                            deg = ks_parts_number(st.rotation_deg)
                        ));
                    if rotate.clicked() {
                        rotate_clicked = true;
                    }
                });
                ui.add(egui::Checkbox::new(&mut st.rotate_drag, crate::i18n::t("Drag angle on insert"))).on_hover_text(crate::i18n::t(
                    "After clicking the insertion point, move the mouse to set the angle: click to place, Shift = 15° steps, Enter = fixed angle, Esc = cancel",
                ));
                {
                    let ok = compute_state(&st).is_ok();
                    let primary_w = ui.available_width().max(120.0);
                    let label =
                        if st.picking { crate::i18n::t("Inserting... (Esc ends)") } else { crate::i18n::t("Insert into Drawing (continuous)") };
                    let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACTIVE_BLUE).stroke(Stroke::NONE).truncate();
                    let resp = ui
                        .add_enabled_ui(ok || st.picking, |ui| ui.add_sized(vec2(primary_w, 30.0), btn))
                        .inner
                        .on_hover_text(crate::i18n::t("Click points in the drawing to place 1:1 blocks; Esc ends the placement"));
                    if resp.clicked() {
                        insert_clicked = true;
                    }
                }
            }
        });

    if st.open && st.oring_table_open {
        oring_table::show(&ctx, &mut st);
    }

    if bom_insert_clicked {
        st.error = None;
        if let Err(e) = app.session.start_ksbom_placement(&json!({ "textHeight": 3.0 })) {
            st.error = Some(e.to_string());
        }
    } else if bom_csv_clicked {
        st.error = None;
        let title = app.session.state().map(|s| s.title.clone()).unwrap_or_default();
        let stem = std::path::Path::new(&title).file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty());
        let suggested = format!("{}-BOM.csv", stem.unwrap_or_else(|| "Drawing".into()));
        let _ = app.pick_then(crate::Pick::Save(suggested), move |app, path| {
            app.run("ksbom", json!({ "csv": path })).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        });
    }
    if close_clicked {
        if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) == Some("ksparts") {
            app.session.cancel();
        }
        st.picking = false;
        st.active_params = None;
        st.open = false;
        st.oring_table_open = false;
    } else {
        if rotate_clicked {
            st.rotation_deg = (st.rotation_deg + 90.0).rem_euclid(360.0);
            st.error = None;
        }
        if insert_clicked {
            if st.picking {
                if app.session.running.as_ref().map(|r| r.id.as_str()) == Some("ksparts") {
                    app.session.cancel();
                }
                st.picking = false;
                st.active_params = None;
            } else {
                start_placement(app, &mut st);
            }
        }
    }
    set_temp(&ctx, STATE_KEY, st);
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests;
