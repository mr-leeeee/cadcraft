//! The Sheet Metal Patterns dialog (SHEETMETAL): pick one of the nine shapes (elbow, cone,
//! square-to-round, rectangular hopper, eccentric cone, screw, divided screw, sloped hopper,
//! branch pipe), type its dimensions, see the live 2D flat pattern and the dimension summary,
//! and insert it into the drawing at 1:1 — at a typed point, or by clicking the canvas.
//!
//! The right-hand preview has two tabs: the flat pattern development (`Flat Pattern`, default)
//! and the finished-part dimension schematic (`Finished Part Diagram`), which draws the
//! fabricated shape with every dimension symbol and its live value (`H1 = 300`, `h1 = 100`, …).
//!
//! A second tab shows the current KS material table (KS D 3503, KS D 3515, KS D 3705/3698,
//! KS D 4101, KS D 4301) and the KDS 14 30 10 allowable stress formulas (Ft = 0.6 Fy,
//! Fv = 0.4 Fy, Fb = 0.66 Fy, 1.33× for short-term loads).
//!
//! Every calculation lives in the engine's pure `cmd::sheetmetal` module; this file only
//! holds the dialog state, the preview painter and the insert / canvas-pick actions.

use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_engine::cmd::sheetmetal::{
    Bounds2, ConeInput, DIVISION_CHOICES, EccentricConeInput, ElbowInput, Label2D, OutlinePrim, Pattern2D, PipeInsertInput, RectHopperInput, SHAPES,
    ScrewInput, Shape, ShapeInput, SlopedHopperInput, SquareToRoundInput, SscrewInput, SummaryRow, format_number,
};
use cadcraft_geom::Vec2;
use egui::RichText;
use serde_json::{Map, Value, json};

use super::{CadApp, no_drawing, set_temp, temp};
use crate::theme::Tokens;

mod diagram;

/// Bumped each time SHEETMETAL opens its dialog, so it starts fresh.
static SHEETMETAL_GEN: AtomicU32 = AtomicU32::new(0);

/// Serialises the tests that open or draw the dialog: `SHEETMETAL_GEN` is process-wide, so a
/// test opening the dialog while another renders stored state would reset that state.
#[cfg(test)]
pub(crate) static DIALOG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const STATE_KEY: &str = "sheetmetal_state";

// ---------------------------------------------------------------------------------------------
// KS material table and allowable stress references (current Korean standards)
// ---------------------------------------------------------------------------------------------

/// One row of the KS material table: standard, grade, thickness range, yield and tensile strength
/// (minimum, MPa).
pub(crate) struct KsMaterial {
    pub standard: &'static str,
    pub grade: &'static str,
    pub thickness: &'static str,
    pub fy: &'static str,
    pub fu: &'static str,
    pub note: &'static str,
}

/// Current KS grades used in sheet metal work (MPa).
pub(crate) const KS_MATERIALS: &[KsMaterial] = &[
    KsMaterial {
        standard: "KS D 3503",
        grade: "SS275",
        thickness: "≤16 / 16~40 / 40~75 mm",
        fy: "275 / 265 / 245",
        fu: "410~550",
        note: "Rolled steel for general structure (former SS400)",
    },
    KsMaterial {
        standard: "KS D 3503",
        grade: "SS235",
        thickness: "≤16 / 16~40 / 40~75 mm",
        fy: "235 / 225 / 205",
        fu: "330~450",
        note: "Former SS330",
    },
    KsMaterial {
        standard: "KS D 3515",
        grade: "SM355",
        thickness: "≤16 / 16~40 / 40~75 mm",
        fy: "355 / 345 / 335",
        fu: "490~630",
        note: "Rolled steel for welded structure (former SM490)",
    },
    KsMaterial {
        standard: "KS D 3515",
        grade: "SM275",
        thickness: "≤16 / 16~40 / 40~75 mm",
        fy: "275 / 265 / 255",
        fu: "410~550",
        note: "Former SM400",
    },
    KsMaterial {
        standard: "KS D 3515",
        grade: "SM420",
        thickness: "≤16 / 16~40 / 40~75 mm",
        fy: "420 / 410 / 400",
        fu: "520~700",
        note: "Former SM520",
    },
    KsMaterial {
        standard: "KS D 3705 / 3698",
        grade: "STS304",
        thickness: "–",
        fy: "≥205",
        fu: "≥520 (연신 ≥40%)",
        note: "Stainless steel plate and strip",
    },
    KsMaterial { standard: "KS D 4101", grade: "SC360", thickness: "–", fy: "≥175", fu: "≥360", note: "Carbon steel castings" },
    KsMaterial { standard: "KS D 4101", grade: "SC410", thickness: "–", fy: "≥205", fu: "≥410", note: "Carbon steel castings" },
    KsMaterial { standard: "KS D 4101", grade: "SC450", thickness: "–", fy: "≥225", fu: "≥450", note: "Carbon steel castings" },
    KsMaterial { standard: "KS D 4101", grade: "SC480", thickness: "–", fy: "≥245", fu: "≥480", note: "Carbon steel castings" },
    KsMaterial {
        standard: "KS D 4301",
        grade: "GC100~GC350",
        thickness: "–",
        fy: "– (취성)",
        fu: "100~350 (최소)",
        note: "Gray iron castings (no yield point)",
    },
];

/// Grades offered for the KDS allowable stress reference (name, Fy in MPa).
pub(crate) const ALLOWABLE_BASES: &[(&str, f64)] = &[
    ("SS275", 275.0),
    ("SS235", 235.0),
    ("SM275", 275.0),
    ("SM355", 355.0),
    ("SM420", 420.0),
    ("STS304", 205.0),
    ("SC360", 175.0),
    ("SC410", 205.0),
    ("SC450", 225.0),
    ("SC480", 245.0),
];

/// KDS 14 30 10 (강구조 허용응력설계법) allowable stress reference for yield strength `fy`:
/// tension Ft = 0.6 Fy, shear Fv = 0.4 Fy, bending Fb = 0.66 Fy, and 1.33× for short-term loads.
pub(crate) fn allowable_stresses(fy: f64) -> [(f64, f64); 3] {
    [(0.6 * fy, 0.6 * fy * 1.33), (0.4 * fy, 0.4 * fy * 1.33), (0.66 * fy, 0.66 * fy * 1.33)]
}

// ---------------------------------------------------------------------------------------------
// Dialog state
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Shape(Shape),
    Ks,
}

/// Which preview the right-hand pane shows: the flat pattern development (default) or the
/// finished-part dimension schematic.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PreviewView {
    Flat,
    Finished,
}

/// Per-shape dimensions (the common thickness, neutral option and division count live on
/// [`State`]).
#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    tab: Tab,
    /// Right-hand preview tab; kept while switching shapes.
    preview_view: PreviewView,
    t: f64,
    neutral: bool,
    divisions: u32,
    /// Include the automatic mark-out dimensions and coordinate table (default true).
    include_dims: bool,
    at_x: f64,
    at_y: f64,
    error: Option<String>,
    picking: bool,
    pick_uid: Option<u64>,
    pick_count: usize,
    ks_basis: usize,
    // Shape parameters (defaults are the verified reference cases).
    elbow_n: u32,
    elbow_d: f64,
    elbow_x: f64,
    cone_d1: f64,
    cone_d2: f64,
    cone_h: f64,
    sq_h: f64,
    sq_h1: f64,
    sq_v1: f64,
    sq_h2: f64,
    sq_v2: f64,
    sq_d: f64,
    hop_h: f64,
    hop_h1: f64,
    hop_v1: f64,
    hop_h2: f64,
    hop_v2: f64,
    hop_x: f64,
    hop_y: f64,
    ecc_d1: f64,
    ecc_d2: f64,
    ecc_h: f64,
    ecc_x: f64,
    ecc_y: f64,
    screw_id: f64,
    screw_od: f64,
    screw_p: f64,
    screw_l: f64,
    sscrew_id: f64,
    sscrew_od: f64,
    sscrew_p: f64,
    sscrew_l: f64,
    slope_h1: f64,
    slope_h2: f64,
    slope_v1: f64,
    slope_v2: f64,
    slope_hh1: f64,
    slope_hh2: f64,
    slope_x: f64,
    slope_y: f64,
    pipe_d: f64,
    pipe_big_d: f64,
}

impl State {
    fn new(generation: u32, uid: Option<u64>) -> Self {
        State {
            generation,
            uid,
            tab: Tab::Shape(Shape::Elbow),
            preview_view: PreviewView::Flat,
            t: 0.0,
            neutral: true,
            divisions: 24,
            include_dims: true,
            at_x: 0.0,
            at_y: 0.0,
            error: None,
            picking: false,
            pick_uid: None,
            pick_count: 0,
            ks_basis: 0,
            elbow_n: 3,
            elbow_d: 200.0,
            elbow_x: 300.0,
            cone_d1: 100.0,
            cone_d2: 200.0,
            cone_h: 150.0,
            sq_h: 150.0,
            sq_h1: 300.0,
            sq_v1: 200.0,
            sq_h2: 150.0,
            sq_v2: 100.0,
            sq_d: 120.0,
            hop_h: 150.0,
            hop_h1: 300.0,
            hop_v1: 200.0,
            hop_h2: 120.0,
            hop_v2: 120.0,
            hop_x: 100.0,
            hop_y: 80.0,
            ecc_d1: 100.0,
            ecc_d2: 200.0,
            ecc_h: 150.0,
            ecc_x: 20.0,
            ecc_y: 15.0,
            screw_id: 100.0,
            screw_od: 300.0,
            screw_p: 250.0,
            screw_l: 1000.0,
            sscrew_id: 100.0,
            sscrew_od: 300.0,
            sscrew_p: 200.0,
            sscrew_l: 1000.0,
            slope_h1: 80.0,
            slope_h2: 50.0,
            slope_v1: 50.0,
            slope_v2: 25.0,
            slope_hh1: 100.0,
            slope_hh2: 50.0,
            slope_x: 10.0,
            slope_y: 5.0,
            pipe_d: 10.0,
            pipe_big_d: 30.0,
        }
    }

    fn shape(&self) -> Shape {
        match self.tab {
            Tab::Shape(s) => s,
            Tab::Ks => Shape::Elbow,
        }
    }

    /// The engine input of the active shape.
    fn input(&self) -> ShapeInput {
        let (t, divisions, neutral) = (self.t, self.divisions, self.neutral);
        match self.shape() {
            Shape::Elbow => ShapeInput::Elbow(ElbowInput { n: self.elbow_n, d: self.elbow_d, x: self.elbow_x, t, divisions, neutral }),
            Shape::Cone => ShapeInput::Cone(ConeInput { d1: self.cone_d1, d2: self.cone_d2, h: self.cone_h, t, divisions, neutral }),
            Shape::SquareToRound => ShapeInput::SquareToRound(SquareToRoundInput {
                h: self.sq_h,
                h1: self.sq_h1,
                v1: self.sq_v1,
                h2: self.sq_h2,
                v2: self.sq_v2,
                d: self.sq_d,
                t,
                divisions,
                neutral,
            }),
            Shape::RectHopper => ShapeInput::RectHopper(RectHopperInput {
                h: self.hop_h,
                h1: self.hop_h1,
                v1: self.hop_v1,
                h2: self.hop_h2,
                v2: self.hop_v2,
                x: self.hop_x,
                y: self.hop_y,
                t,
                neutral,
            }),
            Shape::EccentricCone => ShapeInput::EccentricCone(EccentricConeInput {
                d1: self.ecc_d1,
                d2: self.ecc_d2,
                h: self.ecc_h,
                x: self.ecc_x,
                y: self.ecc_y,
                t,
                divisions,
                neutral,
            }),
            Shape::Screw => ShapeInput::Screw(ScrewInput { id: self.screw_id, od: self.screw_od, p: self.screw_p, l: self.screw_l, t, neutral }),
            Shape::Sscrew => {
                ShapeInput::Sscrew(SscrewInput { id: self.sscrew_id, od: self.sscrew_od, p: self.sscrew_p, l: self.sscrew_l, t, divisions, neutral })
            }
            Shape::SlopedHopper => ShapeInput::SlopedHopper(SlopedHopperInput {
                h1: self.slope_h1,
                v1: self.slope_v1,
                h2: self.slope_h2,
                v2: self.slope_v2,
                hh1: self.slope_hh1,
                hh2: self.slope_hh2,
                x: self.slope_x,
                y: self.slope_y,
                t,
                neutral,
            }),
            Shape::PipeInsert => ShapeInput::PipeInsert(PipeInsertInput { d: self.pipe_d, big_d: self.pipe_big_d, t, divisions, neutral }),
        }
    }

    /// The `sheetmetal` command parameters of the active shape (with or without `at`).
    fn params(&self, with_at: bool) -> Value {
        let shape = self.shape();
        let mut m = Map::new();
        m.insert("shape".into(), json!(shape.key()));
        m.insert("t".into(), json!(self.t));
        m.insert("neutral".into(), json!(self.neutral));
        m.insert("include_dims".into(), json!(self.include_dims));
        if uses_divisions(shape) {
            m.insert("divisions".into(), json!(self.divisions));
        }
        match shape {
            Shape::Elbow => {
                m.insert("n".into(), json!(self.elbow_n));
                put(&mut m, "D", self.elbow_d);
                put(&mut m, "X", self.elbow_x);
            }
            Shape::Cone => {
                put(&mut m, "D1", self.cone_d1);
                put(&mut m, "D2", self.cone_d2);
                put(&mut m, "H", self.cone_h);
            }
            Shape::SquareToRound => {
                put(&mut m, "H", self.sq_h);
                put(&mut m, "H1", self.sq_h1);
                put(&mut m, "V1", self.sq_v1);
                put(&mut m, "H2", self.sq_h2);
                put(&mut m, "V2", self.sq_v2);
                put(&mut m, "d", self.sq_d);
            }
            Shape::RectHopper => {
                put(&mut m, "H", self.hop_h);
                put(&mut m, "H1", self.hop_h1);
                put(&mut m, "V1", self.hop_v1);
                put(&mut m, "H2", self.hop_h2);
                put(&mut m, "V2", self.hop_v2);
                put(&mut m, "X", self.hop_x);
                put(&mut m, "Y", self.hop_y);
            }
            Shape::EccentricCone => {
                put(&mut m, "D1", self.ecc_d1);
                put(&mut m, "D2", self.ecc_d2);
                put(&mut m, "H", self.ecc_h);
                put(&mut m, "x", self.ecc_x);
                put(&mut m, "y", self.ecc_y);
            }
            Shape::Screw => {
                put(&mut m, "id", self.screw_id);
                put(&mut m, "od", self.screw_od);
                put(&mut m, "p", self.screw_p);
                put(&mut m, "L", self.screw_l);
            }
            Shape::Sscrew => {
                put(&mut m, "id", self.sscrew_id);
                put(&mut m, "od", self.sscrew_od);
                put(&mut m, "p", self.sscrew_p);
                put(&mut m, "L", self.sscrew_l);
            }
            Shape::SlopedHopper => {
                put(&mut m, "H1", self.slope_h1);
                put(&mut m, "V1", self.slope_v1);
                put(&mut m, "H2", self.slope_h2);
                put(&mut m, "V2", self.slope_v2);
                put(&mut m, "h1", self.slope_hh1);
                put(&mut m, "h2", self.slope_hh2);
                put(&mut m, "x", self.slope_x);
                put(&mut m, "y", self.slope_y);
            }
            Shape::PipeInsert => {
                put(&mut m, "d", self.pipe_d);
                put(&mut m, "D", self.pipe_big_d);
            }
        }
        if with_at {
            m.insert("at".into(), json!([self.at_x, self.at_y]));
        }
        Value::Object(m)
    }
}

fn put(m: &mut Map<String, Value>, key: &str, v: f64) {
    m.insert(key.into(), json!(v));
}

/// Whether the shape uses the division count.
fn uses_divisions(shape: Shape) -> bool {
    matches!(shape, Shape::Elbow | Shape::Cone | Shape::SquareToRound | Shape::EccentricCone | Shape::Sscrew | Shape::PipeInsert)
}

/// English UI names of the shapes (translated through the i18n catalog).
fn shape_ui_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Elbow => "Elbow",
        Shape::Cone => "Cone",
        Shape::SquareToRound => "Square to Round",
        Shape::RectHopper => "Rectangular Hopper",
        Shape::EccentricCone => "Eccentric Cone",
        Shape::Screw => "Screw",
        Shape::Sscrew => "Screw Divisions",
        Shape::SlopedHopper => "Sloped Hopper",
        Shape::PipeInsert => "Pipe Insert",
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

fn entity_count(app: &CadApp) -> usize {
    app.session
        .doc()
        .map(|d| {
            let n = |store: &cadcraft_doc::EntityStore| store.iter().count();
            n(&d.model) + d.layouts.iter().map(|l| n(&l.entities)).sum::<usize>() + d.blocks.values().map(|b| n(&b.entities)).sum::<usize>()
        })
        .unwrap_or(0)
}

/// Open the Sheet Metal Patterns dialog afresh. Any interactive placement still running (from a
/// previous "Pick Point on Canvas" or another command) is cancelled so its canvas preview
/// cannot stay behind the dialog.
pub(super) fn open(app: &mut CadApp) {
    SHEETMETAL_GEN.fetch_add(1, Ordering::Relaxed);
    if app.session.running.is_some() {
        app.session.cancel();
    }
    app.ui.dialog = Some("sheetmetal".into());
}

// ---------------------------------------------------------------------------------------------
// Dialog actions
// ---------------------------------------------------------------------------------------------

/// Insert the dialog's pattern into the drawing through the `sheetmetal` command; on error the
/// dialog stays open with the message.
fn insert_into_drawing(app: &mut CadApp, st: &mut State) -> bool {
    match app.run("sheetmetal", st.params(true)) {
        Ok(_) => {
            st.error = None;
            true
        }
        Err(e) => {
            st.error = Some(e);
            false
        }
    }
}

/// Hide the dialog and start the interactive placement of the current pattern on the canvas.
fn start_placement(app: &mut CadApp, ctx: &egui::Context, st: &mut State) -> bool {
    let uid = drawing_uid(app);
    let params = st.params(false);
    st.error = None;
    set_temp(ctx, STATE_KEY, st.clone());
    app.ui.dialog = None;
    match app.session.start_sheetmetal_placement(&params) {
        Ok(()) => {
            st.picking = true;
            st.pick_uid = uid;
            st.pick_count = entity_count(app);
            set_temp(ctx, STATE_KEY, st.clone());
            true
        }
        Err(e) => {
            st.picking = false;
            st.pick_uid = None;
            st.error = Some(e.to_string());
            set_temp(ctx, STATE_KEY, st.clone());
            app.ui.dialog = Some("sheetmetal".into());
            false
        }
    }
}

/// Called each frame from [`crate::CadApp::logic`]: when a canvas placement started by the dialog
/// has ended, reopen the dialog if the pick was cancelled (nothing inserted); when the pattern
/// was inserted the dialog stays closed.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.picking || app.session.running.is_some() {
        return;
    }
    let uid = drawing_uid(app);
    let placed = uid == st.pick_uid && entity_count(app) > st.pick_count;
    st.picking = false;
    st.pick_uid = None;
    let same_drawing = uid == st.uid;
    set_temp(ctx, STATE_KEY, st);
    if same_drawing && !placed && app.ui.dialog.is_none() {
        app.ui.dialog = Some("sheetmetal".into());
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------------------------

fn num_row(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64) {
    ui.horizontal(|ui| {
        let l = ui.label(crate::i18n::t(label));
        ui.add(egui::DragValue::new(v).speed(speed).max_decimals(3));
        l.on_hover_text(crate::i18n::t(label));
    });
}

fn int_row(ui: &mut egui::Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.horizontal(|ui| {
        let l = ui.label(crate::i18n::t(label));
        ui.add(egui::DragValue::new(v).speed(0.1).range(range));
        l.on_hover_text(crate::i18n::t(label));
    });
}

fn draw_tabs(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal_wrapped(|ui| {
        for shape in SHAPES {
            let label = crate::i18n::t(shape_ui_name(shape));
            if ui.selectable_label(st.tab == Tab::Shape(shape), label).clicked() {
                st.tab = Tab::Shape(shape);
                st.error = None;
            }
        }
        ui.separator();
        if ui.selectable_label(st.tab == Tab::Ks, crate::i18n::t("KS Material Table")).clicked() {
            st.tab = Tab::Ks;
            st.error = None;
        }
    });
}

fn draw_common(ui: &mut egui::Ui, st: &mut State) {
    let shape = st.shape();
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(crate::i18n::t("Plate thickness t (mm)"));
        ui.add(egui::DragValue::new(&mut st.t).speed(0.1).range(0.0..=1000.0).max_decimals(3));
        l.on_hover_text(crate::i18n::t("Plate thickness t (mm)"));
        ui.checkbox(&mut st.neutral, crate::i18n::t("Mean diameter (neutral axis) correction"))
            .on_hover_text(crate::i18n::t("Use the mean (neutral) surface D − t for diameters and plan lengths"));
    });
    if uses_divisions(shape) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::t("Divisions"));
            for d in DIVISION_CHOICES {
                ui.selectable_value(&mut st.divisions, d, d.to_string());
            }
        });
    }
    ui.checkbox(&mut st.include_dims, crate::i18n::t("Include dimensions and coordinate table"))
        .on_hover_text(crate::i18n::t("Add overall dimensions, division pitch, station numbers and a mark-out coordinate table (layer SM_DIM)"));
}

fn draw_shape_inputs(ui: &mut egui::Ui, st: &mut State) {
    match st.shape() {
        Shape::Elbow => {
            int_row(ui, "Pieces n", &mut st.elbow_n, 2..=1000);
            num_row(ui, "Diameter D (mm)", &mut st.elbow_d, 1.0);
            num_row(ui, "Centre radius X (mm)", &mut st.elbow_x, 1.0);
        }
        Shape::Cone => {
            num_row(ui, "Small diameter D1 (mm)", &mut st.cone_d1, 1.0);
            num_row(ui, "Large diameter D2 (mm)", &mut st.cone_d2, 1.0);
            num_row(ui, "Height H (mm)", &mut st.cone_h, 1.0);
        }
        Shape::SquareToRound => {
            num_row(ui, "Height H (mm)", &mut st.sq_h, 1.0);
            num_row(ui, "Base width H1 (mm)", &mut st.sq_h1, 1.0);
            num_row(ui, "Base depth V1 (mm)", &mut st.sq_v1, 1.0);
            num_row(ui, "Circle centre H2 (mm)", &mut st.sq_h2, 1.0);
            num_row(ui, "Circle centre V2 (mm)", &mut st.sq_v2, 1.0);
            num_row(ui, "Circle diameter d (mm)", &mut st.sq_d, 1.0);
        }
        Shape::RectHopper => {
            num_row(ui, "Height H (mm)", &mut st.hop_h, 1.0);
            num_row(ui, "Base width H1 (mm)", &mut st.hop_h1, 1.0);
            num_row(ui, "Base depth V1 (mm)", &mut st.hop_v1, 1.0);
            num_row(ui, "Top centre H2 (mm)", &mut st.hop_h2, 1.0);
            num_row(ui, "Top centre V2 (mm)", &mut st.hop_v2, 1.0);
            num_row(ui, "Top width X (mm)", &mut st.hop_x, 1.0);
            num_row(ui, "Top depth Y (mm)", &mut st.hop_y, 1.0);
        }
        Shape::EccentricCone => {
            num_row(ui, "Small diameter D1 (mm)", &mut st.ecc_d1, 1.0);
            num_row(ui, "Large diameter D2 (mm)", &mut st.ecc_d2, 1.0);
            num_row(ui, "Height H (mm)", &mut st.ecc_h, 1.0);
            num_row(ui, "Offset x (mm)", &mut st.ecc_x, 1.0);
            num_row(ui, "Offset y (mm)", &mut st.ecc_y, 1.0);
        }
        Shape::Screw => {
            num_row(ui, "Shaft diameter id (mm)", &mut st.screw_id, 1.0);
            num_row(ui, "Outside diameter od (mm)", &mut st.screw_od, 1.0);
            num_row(ui, "Pitch p (mm)", &mut st.screw_p, 1.0);
            num_row(ui, "Length L (mm)", &mut st.screw_l, 1.0);
        }
        Shape::Sscrew => {
            num_row(ui, "Shaft diameter id (mm)", &mut st.sscrew_id, 1.0);
            num_row(ui, "Outside diameter od (mm)", &mut st.sscrew_od, 1.0);
            num_row(ui, "Pitch p (mm)", &mut st.sscrew_p, 1.0);
            num_row(ui, "Length L (mm)", &mut st.sscrew_l, 1.0);
        }
        Shape::SlopedHopper => {
            num_row(ui, "Base width H1 (mm)", &mut st.slope_h1, 1.0);
            num_row(ui, "Base depth V1 (mm)", &mut st.slope_v1, 1.0);
            num_row(ui, "Opening centre H2 (mm)", &mut st.slope_h2, 1.0);
            num_row(ui, "Opening centre V2 (mm)", &mut st.slope_v2, 1.0);
            num_row(ui, "Left opening height h1 (mm)", &mut st.slope_hh1, 1.0);
            num_row(ui, "Right opening height h2 (mm)", &mut st.slope_hh2, 1.0);
            num_row(ui, "Opening width x (mm)", &mut st.slope_x, 1.0);
            num_row(ui, "Opening depth y (mm)", &mut st.slope_y, 1.0);
        }
        Shape::PipeInsert => {
            num_row(ui, "Branch diameter d (mm)", &mut st.pipe_d, 1.0);
            num_row(ui, "Main pipe diameter D (mm)", &mut st.pipe_big_d, 1.0);
        }
    }
}

fn draw_summary(ui: &mut egui::Ui, pat: &Pattern2D, max_height: f32) {
    ui.label(RichText::new(crate::i18n::t("Pattern Results")).strong());
    // Quantise the list height to whole rows (monospace line ~15 px + 3 px spacing) so the
    // scroll area never cuts a row in half.
    let row_pitch = 20.0_f32;
    let raw = (max_height - 250.0).clamp(100.0, 400.0);
    let rows = ((raw / row_pitch).floor() as usize).max(4);
    let list_h = rows as f32 * row_pitch + 8.0;
    egui::ScrollArea::vertical().id_salt("sheetmetal_results").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("sheetmetal_results_grid").num_columns(3).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
            for SummaryRow { symbol, label, unit: _, value, .. } in &pat.summary_rows {
                ui.label(RichText::new(symbol.as_str()).monospace());
                ui.label(label.as_str());
                ui.label(RichText::new(format!("{} {}", format_number(*value), unit_of(pat, symbol))).monospace());
                ui.end_row();
            }
        });
    });
    for note in &pat.notes {
        ui.label(RichText::new(note.as_str()).weak());
    }
}

/// The unit of a summary row (looked up in the pattern's rows).
fn unit_of(pat: &Pattern2D, symbol: &str) -> &'static str {
    pat.summary_rows.iter().find(|r| r.symbol == symbol).map_or("", |r| r.unit)
}

/// Paint the pattern in the available space, fitted to its preview bounds (without the
/// coordinate table and dense ordinate labels). Everything is clipped to the preview rect, and
/// labels are placed in screen space so their pixel line spacing never overlaps when the
/// pattern is fitted small.
fn draw_preview(ui: &mut egui::Ui, pat: &Pattern2D, max_h: f32) {
    let tokens = Tokens::get();
    let avail = ui.available_size();
    let h = avail.y.min(max_h).clamp(180.0, 540.0);
    let size = egui::vec2(avail.x.max(300.0), h);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // Strictly clip to the preview rect (intersected with the dialog's clip rect) so no stroke
    // or label can leak outside the preview box.
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, tokens.field);
    painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, tokens.border), egui::StrokeKind::Inside);

    let b: Bounds2 = pat.preview_bounds;
    if !(b.width().is_finite() && b.height().is_finite()) || b.width() <= 0.0 || b.height() <= 0.0 {
        return;
    }
    let pad = 18.0_f32;
    let scale = ((rect.width() - 2.0 * pad).max(20.0) / b.width() as f32).min((rect.height() - 2.0 * pad).max(20.0) / b.height() as f32);
    let c = b.center();
    let mid = rect.center();
    let to_screen = |p: Vec2| egui::pos2(mid.x + (p.x - c.x) as f32 * scale, mid.y - (p.y - c.y) as f32 * scale);

    let outline_stroke = egui::Stroke::new(1.6, tokens.text);
    for o in &pat.outline {
        match o {
            OutlinePrim::Polyline { points, closed } => {
                if points.len() < 2 {
                    continue;
                }
                let mut pts: Vec<egui::Pos2> = points.iter().map(|p| to_screen(*p)).collect();
                if *closed {
                    pts.push(pts[0]);
                }
                painter.add(egui::Shape::line(pts, outline_stroke));
            }
            OutlinePrim::Arc { center, radius, start, end } => {
                let sweep = (end - start).max(0.0);
                let steps = (((sweep * *radius) as f32 * scale / 3.0).ceil() as usize).clamp(8, 256);
                let pts: Vec<egui::Pos2> = (0..=steps)
                    .map(|i| {
                        let a = start + sweep * (i as f64 / steps as f64);
                        to_screen(Vec2::polar(*center, *radius, a))
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, outline_stroke));
            }
        }
    }
    let bend_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(0, 200, 220));
    for line in &pat.bend_lines {
        let pts: Vec<egui::Pos2> = line.points.iter().map(|p| to_screen(*p)).collect();
        if pts.len() >= 2 {
            painter.extend(egui::Shape::dashed_line(&pts, bend_stroke, 6.0, 4.0));
        }
    }
    // Automatic mark-out dimension lines (green) over the geometry.
    let dim_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(90, 200, 120));
    for line in &pat.dim_lines {
        let pts: Vec<egui::Pos2> = line.points.iter().map(|p| to_screen(*p)).collect();
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(pts, dim_stroke));
        }
    }
    // Labels: piece titles and overall dimension labels only (the dense ordinate heights and
    // the coordinate table stay in the drawing). Screen-space collision avoidance keeps the
    // minimum pixel line spacing readable even when the pattern is fitted very small.
    let text_color = egui::Color32::from_rgb(230, 200, 60);
    let dim_color = egui::Color32::from_rgb(160, 225, 150);
    let mut placed: Vec<egui::Rect> = Vec::new();
    let mut draw_label = |at: Vec2, text: &str, height: f64, primary: bool| {
        let p = to_screen(at);
        if p.x < rect.left() - 4.0 || p.x > rect.right() + 4.0 || p.y < rect.top() - 4.0 || p.y > rect.bottom() + 4.0 {
            return;
        }
        let (min_px, max_px) = if primary { (10.0, 16.0) } else { (8.5, 12.5) };
        let px = ((height as f32) * scale).clamp(min_px, max_px);
        let color = if primary { text_color } else { dim_color };
        let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(px), color);
        let gs = galley.size();
        let mut bottom = p.y;
        let mut label_rect = egui::Rect::from_min_max(egui::pos2(p.x, bottom - gs.y), egui::pos2(p.x + gs.x, bottom));
        // Nudge upward a few line heights to clear an earlier label (keeps the lines apart in
        // screen pixels even when the world-space gap shrinks below one text height).
        let mut tries = 0;
        while placed.iter().any(|r| r.expand(1.5).intersects(label_rect)) && tries < 6 {
            bottom -= gs.y + 2.0;
            label_rect = egui::Rect::from_min_max(egui::pos2(p.x, bottom - gs.y), egui::pos2(p.x + gs.x, bottom));
            tries += 1;
        }
        if placed.iter().any(|r| r.expand(1.5).intersects(label_rect)) {
            return; // no room left: drop this secondary label instead of overlapping
        }
        placed.push(label_rect);
        painter.galley(label_rect.min, galley, color);
    };
    for Label2D { at, text, height, rotation: _ } in &pat.labels {
        draw_label(*at, text, *height, true);
    }
    for Label2D { at, text, height, rotation: _ } in &pat.dim_labels {
        draw_label(*at, text, *height, false);
    }
}

// ---------------------------------------------------------------------------------------------
// Finished-part dimension schematic preview
// ---------------------------------------------------------------------------------------------

/// Paint a finished-part schematic: outline strokes, dimension lines with arrowheads,
/// extension lines and value labels, all clipped to the preview rectangle and fitted inside a
/// margin that leaves room for the labels.
fn draw_sketch(ui: &mut egui::Ui, sk: &diagram::Sketch, max_h: f32) {
    let tokens = Tokens::get();
    let avail = ui.available_size();
    let h = avail.y.min(max_h).clamp(180.0, 540.0);
    let size = egui::vec2(avail.x.max(300.0), h);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // Strictly clip to the preview rect (intersected with the dialog's clip rect) so no stroke
    // or label can leak outside the preview box.
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, tokens.field);
    painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, tokens.border), egui::StrokeKind::Inside);

    let Some((bmin, bmax)) = sk.bounds() else { return };
    let bw = bmax.x - bmin.x;
    let bh = bmax.y - bmin.y;
    if !(bw.is_finite() && bh.is_finite()) || bw < 0.0 || bh < 0.0 {
        return;
    }
    // Reserve room for dimension lines and labels around the fitted geometry.
    let pad_x = 82.0_f32.min(rect.width() * 0.25);
    let pad_top = 42.0_f32.min(rect.height() * 0.20);
    let pad_bottom = 64.0_f32.min(rect.height() * 0.25);
    let inner = egui::Rect::from_min_max(rect.min + egui::vec2(pad_x, pad_top), rect.max - egui::vec2(pad_x, pad_bottom));
    let iw = inner.width().max(20.0) as f64;
    let ih = inner.height().max(20.0) as f64;
    let mut scale = (iw / bw.max(1e-9)).min(ih / bh.max(1e-9));
    if !scale.is_finite() || scale <= 0.0 {
        scale = 1.0;
    }
    let scale = scale.min(400.0) as f32;
    let center = Vec2::new((bmin.x + bmax.x) * 0.5, (bmin.y + bmax.y) * 0.5);
    let mid = inner.center();
    let to_screen = |p: Vec2| egui::pos2(mid.x + (p.x - center.x) as f32 * scale, mid.y - (p.y - center.y) as f32 * scale);

    let outline = egui::Stroke::new(1.8, tokens.text);
    let thin = egui::Stroke::new(1.0, tokens.text_dim);
    let center_line = egui::Stroke::new(1.0, egui::Color32::from_rgb(220, 100, 100));
    let dim_color = egui::Color32::from_rgb(110, 210, 140);
    for path in &sk.paths {
        if path.pts.len() < 2 {
            continue;
        }
        let mut pts: Vec<egui::Pos2> = path.pts.iter().map(|p| to_screen(*p)).collect();
        if path.closed {
            pts.push(pts[0]);
        }
        match path.kind {
            diagram::SkLine::Outline => {
                painter.add(egui::Shape::line(pts, outline));
            }
            diagram::SkLine::Thin => {
                painter.add(egui::Shape::line(pts, thin));
            }
            diagram::SkLine::Center => {
                painter.extend(egui::Shape::dashed_line(&pts, center_line, 8.0, 4.0));
            }
            diagram::SkLine::Dim => {
                painter.extend(egui::Shape::dashed_line(&pts, egui::Stroke::new(1.0, dim_color), 6.0, 4.0));
            }
        }
    }

    let dim_stroke = egui::Stroke::new(1.1, dim_color);
    let ext_stroke = egui::Stroke::new(1.0, dim_color.gamma_multiply(0.7));
    let value_color = egui::Color32::from_rgb(245, 214, 80);
    let note_color = tokens.text_dim;
    let bg = tokens.field;
    let mut placed: Vec<egui::Rect> = Vec::new();
    let mut note_y = rect.top() + 6.0;
    for note in &sk.notes {
        let galley = painter.layout_no_wrap(note.clone(), egui::FontId::proportional(11.0), note_color);
        let r = egui::Rect::from_min_size(egui::pos2(rect.left() + 8.0, note_y), galley.size());
        placed.push(r.expand(1.5));
        painter.galley(r.min, galley, note_color);
        note_y += 13.0;
    }

    for d in &sk.dims {
        let sa = to_screen(d.a);
        let sb = to_screen(d.b);
        let delta = sb - sa;
        let len = delta.length();
        let (n, horizontal, u) = if len > 1e-3 {
            let u = delta / len;
            // Screen-space left normal: rotating a screen vector 90° counter-clockwise (y down).
            let n = egui::vec2(u.y, -u.x);
            (n, delta.x.abs() >= delta.y.abs(), u)
        } else {
            (egui::vec2(0.0, -1.0), true, egui::Vec2::ZERO)
        };
        let p0 = sa + n * d.offset;
        let p1 = sb + n * d.offset;
        let dir = if d.offset < 0.0 { -n } else { n };
        if (d.offset.abs() > 0.01 || d.ext.is_some()) && len > 1e-3 {
            let (e0, e1) = d.ext.map_or((sa, sb), |(a, b)| (to_screen(a), to_screen(b)));
            let over = if d.offset.abs() > 0.01 { 4.0 } else { 0.0 };
            for (e, p) in [(e0, p0), (e1, p1)] {
                let end = p + dir * over;
                if e.distance(end) > 1.0 {
                    painter.add(egui::Shape::line(vec![e, end], ext_stroke));
                }
            }
        } else if len <= 1e-3 && d.offset.abs() > 0.01 {
            // A zero-width span still gets its two (coincident) extension stubs.
            let (e0, e1) = d.ext.map_or((sa, sb), |(a, b)| (to_screen(a), to_screen(b)));
            for (e, p) in [(e0, p0), (e1, p1)] {
                if e.distance(p) > 1.0 {
                    painter.add(egui::Shape::line(vec![e, p], ext_stroke));
                }
            }
        }
        if len > 0.3 {
            painter.add(egui::Shape::line(vec![p0, p1], dim_stroke));
            if len >= 8.0 {
                let alen = (len * 0.30).clamp(5.0, 8.0);
                let half = 3.0;
                let perp = egui::vec2(-u.y, u.x);
                for (tip, into) in [(p0, u), (p1, -u)] {
                    painter.add(egui::Shape::convex_polygon(
                        vec![tip, tip + into * alen + perp * half, tip + into * alen - perp * half],
                        dim_color,
                        egui::Stroke::NONE,
                    ));
                }
            }
        }
        // Value label outside the dimension line, aligned with the line direction.
        let midpoint = p0 + (p1 - p0) * 0.5;
        let (anchor, align) = if horizontal {
            (midpoint + dir * 11.0, egui::Align2::CENTER_CENTER)
        } else if dir.x >= 0.0 {
            (midpoint + egui::vec2(9.0, 0.0), egui::Align2::LEFT_CENTER)
        } else {
            (midpoint - egui::vec2(9.0, 0.0), egui::Align2::RIGHT_CENTER)
        };
        draw_sketch_label(&painter, rect, &mut placed, &d.text, anchor, align, value_color, 12.5, bg);
    }

    for l in &sk.labels {
        let anchor = to_screen(l.at) + egui::vec2(l.dx, l.dy);
        draw_sketch_label(&painter, rect, &mut placed, &l.text, anchor, l.align, value_color, 12.5, bg);
    }
}

/// Lay out one schematic text label at `anchor` with `align`, keeping it inside the preview
/// rectangle and nudging it away from labels already placed. A small field-coloured backing
/// keeps the value legible where it crosses a stroke.
#[allow(clippy::too_many_arguments)]
fn draw_sketch_label(
    painter: &egui::Painter,
    rect: egui::Rect,
    placed: &mut Vec<egui::Rect>,
    text: &str,
    anchor: egui::Pos2,
    align: egui::Align2,
    color: egui::Color32,
    px: f32,
    bg: egui::Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(px), color);
    let size = galley.size();
    let keep_inside = |r: egui::Rect| -> egui::Rect {
        let dx = if r.left() < rect.left() + 3.0 {
            rect.left() + 3.0 - r.left()
        } else if r.right() > rect.right() - 3.0 {
            rect.right() - 3.0 - r.right()
        } else {
            0.0
        };
        let dy = if r.top() < rect.top() + 3.0 {
            rect.top() + 3.0 - r.top()
        } else if r.bottom() > rect.bottom() - 3.0 {
            rect.bottom() - 3.0 - r.bottom()
        } else {
            0.0
        };
        r.translate(egui::vec2(dx, dy))
    };
    const NUDGES: [(f32, f32); 13] = [
        (0.0, 0.0),
        (0.0, -18.0),
        (0.0, 18.0),
        (16.0, 0.0),
        (-16.0, 0.0),
        (16.0, -18.0),
        (-16.0, -18.0),
        (16.0, 18.0),
        (-16.0, 18.0),
        (0.0, -36.0),
        (0.0, 36.0),
        (32.0, 0.0),
        (-32.0, 0.0),
    ];
    let mut chosen = keep_inside(align.anchor_size(anchor, size));
    for (dx, dy) in NUDGES {
        let candidate = keep_inside(align.anchor_size(anchor + egui::vec2(dx, dy), size));
        if !placed.iter().any(|p| p.expand(1.5).intersects(candidate)) {
            chosen = candidate;
            break;
        }
    }
    placed.push(chosen.expand(1.5));
    painter.rect_filled(chosen.expand(2.0), 2.0, bg);
    painter.galley(chosen.min, galley, color);
}

// ---------------------------------------------------------------------------------------------
// KS material table tab
// ---------------------------------------------------------------------------------------------

fn draw_ks_tab(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::i18n::t("Current KS material table (MPa)")).strong());
    egui::ScrollArea::vertical().id_salt("sheetmetal_ks_table").max_height(250.0).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("sheetmetal_ks_grid").num_columns(6).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
            for head in ["KS Standard", "Grade", "Thickness (mm)", "Yield Fy (MPa)", "Tensile Fu (MPa)", "Note"] {
                ui.label(RichText::new(crate::i18n::t(head)).strong());
            }
            ui.end_row();
            for m in KS_MATERIALS {
                ui.label(m.standard);
                ui.label(RichText::new(m.grade).strong());
                ui.label(m.thickness);
                ui.label(m.fy);
                ui.label(m.fu);
                ui.label(crate::i18n::t(m.note));
                ui.end_row();
            }
        });
    });
    ui.separator();
    ui.label(RichText::new(crate::i18n::t("Allowable stress reference — KDS 14 30 10")).strong());
    ui.label(
        RichText::new(crate::i18n::t(
            "Allowable stresses are reference values from the design code: Ft = 0.6 Fy, Fv = 0.4 Fy, Fb = 0.66 Fy; short-term loads ×1.33.",
        ))
        .weak(),
    );
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Basis grade"));
        let current = ALLOWABLE_BASES.get(st.ks_basis).map_or("SS275", |b| b.0);
        egui::ComboBox::from_id_salt("sheetmetal_ks_basis").selected_text(current).show_ui(ui, |ui| {
            for (i, (name, _)) in ALLOWABLE_BASES.iter().enumerate() {
                ui.selectable_value(&mut st.ks_basis, i, *name);
            }
        });
    });
    let (name, fy) = ALLOWABLE_BASES.get(st.ks_basis).copied().unwrap_or(ALLOWABLE_BASES[0]);
    let [(ft, ft_s), (fv, fv_s), (fb, fb_s)] = allowable_stresses(fy);
    egui::Grid::new("sheetmetal_ks_allowable").num_columns(4).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
        for head in ["", "Grade", "Fy (MPa)", "Allowable (MPa) / Short-term (MPa)"] {
            ui.label(RichText::new(crate::i18n::t(head)).strong());
        }
        ui.end_row();
        ui.label(crate::i18n::t("Tension Ft = 0.6 Fy"));
        ui.label(name);
        ui.label(format_number(fy));
        ui.label(format!("{} / {}", format_number(ft), format_number(ft_s)));
        ui.end_row();
        ui.label(crate::i18n::t("Shear Fv = 0.4 Fy"));
        ui.label(name);
        ui.label(format_number(fy));
        ui.label(format!("{} / {}", format_number(fv), format_number(fv_s)));
        ui.end_row();
        ui.label(crate::i18n::t("Bending Fb = 0.66 Fy"));
        ui.label(name);
        ui.label(format_number(fy));
        ui.label(format!("{} / {}", format_number(fb), format_number(fb_s)));
        ui.end_row();
    });
    ui.label(
        RichText::new(crate::i18n::t(
            "Sources: KS D 3503:2018(2023), KS D 3515:2016, KS D 3705 / KS D 3698, KS D 4101, KS D 4301; KDS 14 30 10 (2024). Yield and tensile values are minimum specification values in MPa.",
        ))
        .weak(),
    );
}

// ---------------------------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------------------------

/// The dialog's default size (px), about 15% smaller than the earlier 1040×680 so it leaves
/// breathing room on a 1280×720 / 1366×768 laptop screen.
const DIALOG_DEFAULT_SIZE: egui::Vec2 = egui::vec2(880.0, 576.0);
/// Share of the screen the dialog may grow to when resized; the rest is a margin around it.
const DIALOG_MAX_SCREEN_SHARE: f32 = 0.85;
/// Left input column width (px) and the minimum content width (px).
const LEFT_COLUMN_WIDTH: f32 = 320.0;
const MIN_CONTENT_WIDTH: f32 = 800.0;

/// Usable dialog size limits for the current screen: the window is capped to the content rect
/// minus a small margin so its title bar and bottom action bar always stay fully visible (even
/// on a standard Windows desktop with the taskbar), and to 85% of the screen for breathing room.
fn window_limits(ctx: &egui::Context) -> (egui::Rect, egui::Vec2) {
    let screen = ctx.content_rect();
    let constrain = screen.shrink(8.0);
    // egui measures the outer window a little larger than the requested size (frame margin and
    // title bar); leave a 40 px cushion on top of the 8 px margin so the outer rect still fits.
    let max_size = egui::vec2(
        ((constrain.width() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(480.0),
        ((constrain.height() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(320.0),
    );
    (constrain, max_size)
}

/// The Sheet Metal Patterns dialog.
pub(crate) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let uid = drawing_uid(app);
    let generation = SHEETMETAL_GEN.load(Ordering::Relaxed);
    let kept = temp::<State>(ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
    if app.session.doc().is_err() {
        no_drawing(ctx, crate::i18n::t("Sheet Metal Patterns"), open);
        return;
    }
    let mut st = kept.unwrap_or_else(|| State::new(generation, uid));

    let computed: Option<Result<Pattern2D, String>> = match st.tab {
        Tab::Shape(_) => Some(st.input().compute_opts(st.include_dims)),
        Tab::Ks => None,
    };

    let mut insert_clicked = false;
    let mut pick_clicked = false;
    let mut close_clicked = false;

    let (constrain, max_size) = window_limits(ctx);
    let default_size = egui::vec2(DIALOG_DEFAULT_SIZE.x.min(max_size.x), DIALOG_DEFAULT_SIZE.y.min(max_size.y));
    // Height left for the dialog body once the title bar, tabs and bottom action bar are placed.
    let body_max_h = (max_size.y - 150.0).max(200.0);

    egui::Window::new(crate::i18n::t("Sheet Metal Patterns"))
        .id(egui::Id::unique("sheetmetal_window"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_size(default_size)
        .max_size(max_size)
        .constrain_to(constrain)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(constrain.center())
        .show(ctx, |ui| {
            ui.set_min_width(MIN_CONTENT_WIDTH.min(max_size.x - 24.0));
            draw_tabs(ui, &mut st);
            ui.separator();
            match st.tab {
                Tab::Ks => draw_ks_tab(ui, &mut st),
                Tab::Shape(_) => {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(LEFT_COLUMN_WIDTH);
                            egui::ScrollArea::vertical().id_salt("sheetmetal_left").max_height(body_max_h).auto_shrink([false, true]).show(
                                ui,
                                |ui| {
                                    draw_common(ui, &mut st);
                                    ui.separator();
                                    draw_shape_inputs(ui, &mut st);
                                    ui.separator();
                                    match &computed {
                                        Some(Ok(pat)) => draw_summary(ui, pat, body_max_h),
                                        Some(Err(e)) => {
                                            ui.label(RichText::new(e.as_str()).color(Tokens::get().warn));
                                        }
                                        None => {}
                                    }
                                },
                            );
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut st.preview_view, PreviewView::Flat, crate::i18n::t("Flat Pattern"))
                                    .on_hover_text(crate::i18n::t("Live 2D flat pattern development"));
                                ui.selectable_value(&mut st.preview_view, PreviewView::Finished, crate::i18n::t("Finished Part Diagram"))
                                    .on_hover_text(crate::i18n::t("Finished part schematic showing each dimension symbol and its current value"));
                            });
                            ui.add_space(2.0);
                            match st.preview_view {
                                PreviewView::Flat => match &computed {
                                    Some(Ok(pat)) => draw_preview(ui, pat, body_max_h),
                                    Some(Err(e)) => {
                                        ui.label(RichText::new(e.as_str()).color(Tokens::get().warn));
                                    }
                                    None => {}
                                },
                                PreviewView::Finished => {
                                    let sk = diagram::sketch(st.shape(), &st);
                                    draw_sketch(ui, &sk, body_max_h);
                                    if let Some(Err(e)) = &computed {
                                        ui.label(RichText::new(e.as_str()).color(Tokens::get().warn));
                                    }
                                }
                            }
                        });
                    });
                }
            }
            ui.separator();
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(Tokens::get().warn));
            }
            ui.horizontal_wrapped(|ui| {
                if matches!(st.tab, Tab::Shape(_)) {
                    ui.label(crate::i18n::t("Insertion point"));
                    let xl = ui.label("X");
                    ui.add(egui::DragValue::new(&mut st.at_x).speed(1.0).max_decimals(3)).labelled_by(xl.id);
                    let yl = ui.label("Y");
                    ui.add(egui::DragValue::new(&mut st.at_y).speed(1.0).max_decimals(3)).labelled_by(yl.id);
                    insert_clicked = ui
                        .button(crate::i18n::t("Insert into Drawing"))
                        .on_hover_text(crate::i18n::t("Insert the 1:1 flat pattern at the insertion point"))
                        .clicked();
                    pick_clicked = ui
                        .button(crate::i18n::t("Pick Point on Canvas"))
                        .on_hover_text(crate::i18n::t("Hide this dialog and click the insertion point in the drawing"))
                        .clicked();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close_clicked = ui.button(crate::i18n::t("Close")).clicked();
                });
            });
        });

    if close_clicked {
        *open = false;
    }
    if insert_clicked && insert_into_drawing(app, &mut st) {
        *open = false;
    }
    if pick_clicked {
        start_placement(app, ctx, &mut st);
    }
    set_temp(ctx, STATE_KEY, st);
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
