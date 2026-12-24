//! The KS Parts Palette (KSPARTS): a compact, docked palette on the right side of the drawing
//! window instead of a large centre dialog. Pick a part from the `KS 규격` strip (`볼트` … `I형강`),
//! choose the series, call size, length, plate thickness, view and which annotation layers to
//! include, watch the live 1:1 mm preview and verdict badge, then press `도면 삽입 (연속)` to
//! place the clean part block at each clicked point (Esc ends the placement). `회전 90°` turns the
//! inserted block in 90° steps.
//!
//! Defaults insert a clean part block only: outer lines, KS thread simple lines and the centre
//! line; the title, dimensions and the set plate stay off unless switched on.
//!
//! Every calculation and the drawing geometry live in the engine's `cmd::ksparts`; this file holds
//! the palette state, the preview painter and the placement actions.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{
    self, AngleKind, BeamView, FastenerInput, FastenerView, HBEAM_GROUPS, HBeamGroup, HBeamInput, InsertMode, KsCheck, KsDrawing, PartKind,
    SectionCategory, SectionInput, Series, TubeKind, Verdict, angle_names, channel_names, default_angle_name, default_bolt_length,
    default_channel_name, default_flatbar_name, default_tube_name, find_fastener, flatbar_names, hbeam_names, min_set_length, set_missing, sizes_of,
    tube_names,
};
use cadcraft_geom::Vec2;
use egui::{Color32, RichText, Stroke, vec2};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::theme::Tokens;

/// Bumped each time the palette opens afresh, so it starts from the defaults.
static KS_PARTS_GEN: AtomicU32 = AtomicU32::new(0);
/// Set by the `ksparts` command (no parameters) to open the palette on the next frame; the command
/// route has no egui context, so the palette reads and clears it.
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);

const STATE_KEY: &str = "ks_parts_state";
/// Palette width (px) on the right edge of the window.
const PALETTE_WIDTH: f32 = 320.0;
/// Height (px) of the live preview box.
const PREVIEW_HEIGHT: f32 = 150.0;
/// Accent fill of the active choice and the primary insert button.
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);

// ---------------------------------------------------------------------------------------------
// Part buttons (the `KS 규격` strip)
// ---------------------------------------------------------------------------------------------

/// One part button of the `KS 규격` strip: `볼트 | 너트 | 평와샤 | 스프링와샤 | 렌치볼트 | H형강 | I형강`.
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
}

impl PartButton {
    /// Every button, in strip order.
    pub(crate) const ALL: [PartButton; 11] = [
        PartButton::Bolt,
        PartButton::Nut,
        PartButton::PlainWasher,
        PartButton::SpringWasher,
        PartButton::SocketScrew,
        PartButton::HBeam,
        PartButton::IBeam,
        PartButton::Angle,
        PartButton::Channel,
        PartButton::FlatBar,
        PartButton::Tube,
    ];

    /// English source label (translated through `i18n::t`).
    pub(crate) fn label_key(self) -> &'static str {
        match self {
            PartButton::Bolt => "KS part bolt",
            PartButton::Nut => "KS part nut",
            PartButton::PlainWasher => "KS part plain washer",
            PartButton::SpringWasher => "KS part spring washer",
            PartButton::SocketScrew => "KS part socket screw",
            PartButton::HBeam => "KS part H-beam",
            PartButton::IBeam => "KS part I-beam",
            PartButton::Angle => "KS part angle",
            PartButton::Channel => "KS part channel",
            PartButton::FlatBar => "KS part flat bar",
            PartButton::Tube => "KS part tube",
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
        }
        st.reset_view();
    }
}

/// The strip button matching the palette's current part, when the palette is open.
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
}

/// The computed preview of the current state.
enum Preview {
    Fastener(Box<ksparts::FastenerResult>),
    HBeam(Box<ksparts::HBeamResult>),
    Section(Box<ksparts::SectionResult>),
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
    view: FastenerView,
    beam_view: BeamView,
    include_center: bool,
    include_dims: bool,
    include_title: bool,
    include_plate: bool,
    rotation_deg: f64,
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
            view: FastenerView::Front,
            beam_view: BeamView::Section,
            include_center: true,
            include_dims: false,
            include_title: false,
            include_plate: false,
            rotation_deg: 0.0,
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
            m.insert("rotation".into(), json!(self.rotation_deg));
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
            Category::Angle | Category::Channel | Category::FlatBar | Category::Tube => {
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
        };
        SectionInput {
            category,
            name,
            b,
            t,
            length: self.beam_length,
            view: self.beam_view,
            options: ksparts::DrawOptions {
                include_center: self.include_center,
                include_dims: self.include_dims,
                include_title: self.include_title,
                include_plate: self.include_plate,
            },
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
            options: ksparts::DrawOptions {
                include_center: self.include_center,
                include_dims: self.include_dims,
                include_title: self.include_title,
                include_plate: self.include_plate,
            },
            rotation_deg: self.rotation_deg,
        }
    }

    fn hbeam_input(&self) -> HBeamInput {
        HBeamInput {
            name: self.beam_name.clone(),
            length: self.beam_length,
            view: self.beam_view,
            options: ksparts::DrawOptions {
                include_center: self.include_center,
                include_dims: self.include_dims,
                include_title: self.include_title,
                include_plate: self.include_plate,
            },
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
            self.bump_length_for_set();
        }
    }

    /// When the set assembly is chosen, raise a too-short bolt length to the next 5 mm step at or
    /// above the minimum recommended length `T + washers + nut + 2P` (the user can shorten it again
    /// and see the warning).
    fn bump_length_for_set(&mut self) {
        if let Some(min_l) = min_set_length(self.kind, self.series, &self.size, self.plate_t)
            && self.length + 1e-9 < min_l
        {
            self.length = (min_l / 5.0).ceil() * 5.0;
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

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }
}

fn compute_state(st: &State) -> Result<Preview, String> {
    match st.category {
        Category::Fastener => ksparts::compute_fastener(&st.fastener_input()).map(|r| Preview::Fastener(Box::new(r))),
        Category::HBeam => ksparts::compute_hbeam(&st.hbeam_input()).map(|r| Preview::HBeam(Box::new(r))),
        Category::Angle | Category::Channel | Category::FlatBar | Category::Tube => {
            ksparts::compute_section(&st.section_input()).map(|r| Preview::Section(Box::new(r)))
        }
    }
}

fn preview_parts(p: &Preview) -> (&str, &KsDrawing, &[KsCheck]) {
    match p {
        Preview::Fastener(r) => (&r.title, &r.drawing, &r.checks),
        Preview::HBeam(r) => (&r.title, &r.drawing, &r.checks),
        Preview::Section(r) => (&r.title, &r.drawing, &r.checks),
    }
}

fn preview_verdict(p: &Preview) -> Verdict {
    match p {
        Preview::Fastener(r) => r.verdict,
        Preview::HBeam(r) => r.verdict,
        Preview::Section(r) => r.verdict,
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
                ui.label(RichText::new(crate::i18n::t("Plate thickness T (mm)")).weak());
                ui.add(egui::DragValue::new(&mut st.plate_t).speed(0.5).range(0.1..=1000.0).max_decimals(2));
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
        ui.label(RichText::new(crate::tf!("Min recommended L = {l} mm", l = ks_parts_number(min_l))).monospace().weak());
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

fn draw_inputs(ui: &mut egui::Ui, st: &mut State) {
    match st.category {
        Category::Fastener => draw_fastener_inputs(ui, st),
        Category::HBeam => draw_hbeam_inputs(ui, st),
        Category::Angle => draw_angle_inputs(ui, st),
        Category::Channel => draw_channel_inputs(ui, st),
        Category::FlatBar => draw_flatbar_inputs(ui, st),
        Category::Tube => draw_tube_inputs(ui, st),
    }
    ui.add_space(4.0);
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
            painter.text(to_screen(l.at), egui::Align2::LEFT_BOTTOM, l.text.as_str(), font, text_color);
        } else {
            let w = ks_parts_text_width(&l.text, l.height);
            let dir = Vec2::new(l.rotation.cos(), l.rotation.sin());
            let up = Vec2::new(-l.rotation.sin(), l.rotation.cos());
            let center = l.at + dir * (w / 2.0) + up * (l.height / 2.0);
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

/// The KS parts palette. Drawn from `CadApp::draw` on the right edge of the window whenever it is
/// open for the current drawing.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if OPEN_REQUEST.swap(false, Ordering::Relaxed) && app.session.doc().is_ok() {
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
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                KS_PARTS_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
                st.open = true;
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

    egui::Panel::right("cc_ks_parts")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(10, 8)))
        .show(ui, |ui| {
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
            let bottom = 86.0;
            let list_h = (ui.available_height() - bottom).max(180.0);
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
            ui.horizontal(|ui| {
                let spacing = ui.spacing().item_spacing.x;
                let rotate_w = 86.0;
                let primary_w = (ui.available_width() - rotate_w - spacing).max(120.0);
                let ok = compute_state(&st).is_ok();
                let label = if st.picking { crate::i18n::t("Inserting... (Esc ends)") } else { crate::i18n::t("Insert into Drawing (continuous)") };
                let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE))
                    .fill(ACTIVE_BLUE)
                    .stroke(Stroke::NONE)
                    .min_size(vec2(primary_w, 30.0));
                let resp = ui
                    .add_enabled(ok || st.picking, btn)
                    .on_hover_text(crate::i18n::t("Click points in the drawing to place 1:1 blocks; Esc ends the placement"));
                if resp.clicked() {
                    insert_clicked = true;
                }
                let rotate = ui.button(RichText::new(crate::i18n::t("Rotate 90°")).strong()).on_hover_text(crate::tf!(
                    "Rotate the inserted block by 90° counter-clockwise (current {deg}°)",
                    deg = ks_parts_number(st.rotation_deg)
                ));
                if rotate.clicked() {
                    rotate_clicked = true;
                }
            });
            if st.rotation_deg != 0.0 {
                ui.label(RichText::new(format!("{}: {}°", crate::i18n::t("Rotation"), ks_parts_number(st.rotation_deg))).weak());
            }
        });

    if close_clicked {
        if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) == Some("ksparts") {
            app.session.cancel();
        }
        st.picking = false;
        st.active_params = None;
        st.open = false;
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
mod tests;
