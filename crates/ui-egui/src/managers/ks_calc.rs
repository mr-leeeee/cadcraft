//! 설계 계산기 팔레트 (`kscalc`): right-dock palette with 8 tabs — 볼트 체결력 · 축 설계 · 평행 키 ·
//! 베어링 수명 · 평기어 · V벨트 · 스프링(압축·인장·비틀림) · 덕트·풍량(집진기 v6 1단계, 덕트 그리기 버튼 포함). Every calculation lives in the engine's pure `cmd::ksparts::calc`;
//! this file holds the palette state, input widgets, the result/verdict box and the
//! "Insert Summary to Drawing" placement (a formatted 2-column table on the KSP layers).

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_8, TAU};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{
    BOLT_GRADES, CalcRecommendation, CalcResult, CalcTab, DUCT_DUST_CLASSES, DUCT_REF_STATES, DUCT_ROUGHNESS, DuctShape, FRICTION_PRESETS,
    GEAR_MATERIALS, GEAR_MODULES, KEY_MATERIALS, SHAFT_MATERIALS, SpringEnd, SpringKind, VBELT_SECTIONS, Verdict, bearing_rating, bearing_sizes,
    bolt_grade_for_size, bolt_sizes, compute_calc_json, default_key_length, duct_dust_class, duct_roughness, find_key, keyways, recommend_calc_json,
    spring_torsion_e_for_key, vbelt_section,
};
use cadcraft_engine::cmd::spring::{MATERIALS as SPRING_MATERIALS, Material as SpringMaterial};
use egui::{Color32, RichText, Stroke, vec2};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::theme::Tokens;

static CALC_GEN: AtomicU32 = AtomicU32::new(0);
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);

const STATE_KEY: &str = "ks_calc_state";
const PALETTE_WIDTH: f32 = 320.0;
const PALETTE_MARGIN_X: i8 = 10;
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);

/// Short translated tab label key (also used by the tests).
pub(crate) fn tab_label_key(tab: CalcTab) -> &'static str {
    match tab {
        CalcTab::Bolt => "Calc tab bolt",
        CalcTab::Shaft => "Calc tab shaft",
        CalcTab::Key => "Calc tab key",
        CalcTab::Bearing => "Calc tab bearing",
        CalcTab::Gear => "Calc tab gear",
        CalcTab::Vbelt => "Calc tab vbelt",
        CalcTab::Spring => "Calc tab spring",
        CalcTab::Duct => "Calc tab duct",
    }
}

/// The drawing tools the palette can place on the drawing. Each one runs its own interactive
/// command (`id`) so the palette can tell which placement is still running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaceTool {
    /// 계산표(요약표) 넣기 — `kscalc`.
    Table,
    /// 덕트 단면.
    Section,
    /// 직관.
    Run,
    /// 엘보.
    Elbow,
    /// 레듀서.
    Reducer,
    /// 중심선 다점 라우트.
    Route,
}

impl PlaceTool {
    fn id(self) -> &'static str {
        match self {
            PlaceTool::Table => "kscalc",
            PlaceTool::Section => "ductsection",
            PlaceTool::Run => "ductline",
            PlaceTool::Elbow => "ductelbow",
            PlaceTool::Reducer => "ductreducer",
            PlaceTool::Route => "ductroute",
        }
    }
    fn duct_kind(self) -> &'static str {
        match self {
            PlaceTool::Table | PlaceTool::Section => "section",
            PlaceTool::Run => "run",
            PlaceTool::Elbow => "elbow",
            PlaceTool::Reducer => "reducer",
            PlaceTool::Route => "route",
        }
    }
}

fn tab_label(tab: CalcTab) -> &'static str {
    crate::i18n::t(tab_label_key(tab))
}

/// Plain-language name of a bolt property class shown in the combo box, e.g. `8.8 (기계 표준)`.
/// The i18n source key is the English wording; an unknown class falls back to its own key.
fn bolt_grade_text(key: &str) -> String {
    let src = match key {
        "4.8" => "4.8 (mild steel)",
        "8.8" => "8.8 (machine standard)",
        "10.9" => "10.9 (high strength)",
        "12.9" => "12.9 (extra high strength)",
        "A2-70" => "A2-70 (stainless 304)",
        "A4-80" => "A4-80 (stainless 316)",
        _ => return key.to_string(),
    };
    crate::i18n::t(src).to_string()
}

/// English UI names of the spring wire materials (translated through the i18n catalog; the
/// material keys are the engine's `cmd::spring::Material` keys).
fn spring_material_src(m: SpringMaterial) -> &'static str {
    match m {
        SpringMaterial::SwpB => "SWP-B (Piano wire B)",
        SpringMaterial::SwpA => "SWP-A (Piano wire A)",
        SpringMaterial::Swc => "SWC (Hard-drawn wire)",
        SpringMaterial::Sus304Wpb => "SUS304-WPB (Stainless spring wire)",
        SpringMaterial::Sup9 => "SUP9 (Alloy spring steel)",
        SpringMaterial::Sup10 => "SUP10 (Alloy spring steel)",
        SpringMaterial::Pbw => "PBW (Phosphor bronze)",
        SpringMaterial::Custom => "User defined",
    }
}

fn spring_material_name(key: &str) -> String {
    SPRING_MATERIALS
        .iter()
        .find(|m| m.key().eq_ignore_ascii_case(key))
        .map_or_else(|| key.to_string(), |m| crate::i18n::t(spring_material_src(*m)).to_string())
}

/// Whether the calculator palette is open (for the toolbar button highlight).
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    temp::<State>(ctx, STATE_KEY).is_some_and(|s| s.open)
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    open: bool,
    tab: CalcTab,
    // Bolt
    bolt_size: String,
    bolt_grade: String,
    bolt_k: f64,
    bolt_use_torque: bool,
    bolt_t: f64,
    bolt_f: f64,
    bolt_v: f64,
    bolt_planes: u32,
    // Shaft
    shaft_p: f64,
    shaft_n: f64,
    shaft_m: f64,
    shaft_material: String,
    shaft_tau: f64,
    shaft_use_d: bool,
    shaft_d: f64,
    // Key
    key_t: f64,
    key_d: f64,
    key_auto: bool,
    key_size: String,
    key_l: f64,
    key_tau: f64,
    key_sigma: f64,
    // Bearing
    bearing: String,
    bearing_c: f64,
    bearing_c0: f64,
    bearing_fr: f64,
    bearing_fa: f64,
    bearing_fd: f64,
    bearing_n: f64,
    bearing_target: f64,
    // Gear
    gear_m: f64,
    gear_z1: u32,
    gear_z2: u32,
    gear_alpha: f64,
    gear_b: f64,
    gear_use_t: bool,
    gear_t: f64,
    gear_material: String,
    gear_sigma: f64,
    // V-belt
    vb_section: String,
    vb_d1: f64,
    vb_d2: f64,
    vb_solve_l: bool,
    vb_c: f64,
    vb_l: f64,
    vb_n1: f64,
    // Spring
    spring_kind: SpringKind,
    spring_material: String,
    spring_d: f64,
    spring_dm: f64,
    spring_na: f64,
    spring_l0: f64,
    spring_end: SpringEnd,
    spring_delta: f64,
    spring_fi: f64,
    spring_theta: f64,
    spring_e: f64,
    /// Set by the `상세 도면` button: the palette opens the SPRING dialog after the panel.
    open_spring_detail: bool,
    // Duct · airflow (집진기 v6 1단계)
    duct_shape: DuctShape,
    duct_flow_normal: bool,
    duct_q: f64,
    duct_t: f64,
    duct_pg_mmaq: bool,
    duct_pg: f64,
    duct_p0: f64,
    duct_ref: String,
    duct_d: f64,
    duct_w: f64,
    duct_h: f64,
    duct_dust: String,
    duct_v_target: f64,
    duct_roughness_key: String,
    duct_eps: f64,
    duct_length: f64,
    duct_leq: f64,
    duct_zeta: f64,
    // Duct drawing
    duct_elbow_angle: f64,
    duct_elbow_k: f64,
    duct_red_d2: f64,
    duct_red_w2: f64,
    duct_red_h2: f64,
    duct_red_len: f64,
    duct_red_ecc: bool,
    // UI
    error: Option<String>,
    picking: bool,
    /// Which drawing tool the running placement is for (valid while `picking`).
    place_tool: PlaceTool,
    /// Set by a duct drawing button inside the tab: the palette starts this placement after the panel.
    request_tool: Option<PlaceTool>,
    active_params: Option<Value>,
    /// The plain-language help card under the tabs is unfolded (starts closed).
    help_open: bool,
}

impl State {
    fn new(generation: u32, uid: Option<u64>) -> Self {
        let (bearing_c, bearing_c0) = bearing_rating("6204").map_or((14.1, 6.6), |r| (r.c, r.c0));
        let key_size = "12×8".to_string();
        let key_l = find_key(&key_size).map_or(40.0, default_key_length);
        State {
            generation,
            uid,
            open: false,
            tab: CalcTab::Bolt,
            bolt_size: "M12".into(),
            bolt_grade: "8.8".into(),
            bolt_k: 0.20,
            bolt_use_torque: true,
            bolt_t: 50.0,
            bolt_f: 20.8,
            bolt_v: 0.0,
            bolt_planes: 1,
            shaft_p: 7.5,
            shaft_n: 1450.0,
            shaft_m: 0.0,
            shaft_material: "SM45C".into(),
            shaft_tau: 66.0,
            shaft_use_d: true,
            shaft_d: 30.0,
            key_t: 119.4,
            key_d: 40.0,
            key_auto: true,
            key_size,
            key_l,
            key_tau: 66.0,
            key_sigma: 115.0,
            bearing: "6204".into(),
            bearing_c,
            bearing_c0,
            bearing_fr: 2.0,
            bearing_fa: 0.0,
            bearing_fd: 1.2,
            bearing_n: 1450.0,
            bearing_target: 20000.0,
            gear_m: 2.0,
            gear_z1: 20,
            gear_z2: 40,
            gear_alpha: 20.0,
            gear_b: 20.0,
            gear_use_t: false,
            gear_t: 50.0,
            gear_material: "S45C".into(),
            gear_sigma: 76.0,
            vb_section: "A".into(),
            vb_d1: 100.0,
            vb_d2: 200.0,
            vb_solve_l: false,
            vb_c: 300.0,
            vb_l: 1079.6,
            vb_n1: 1450.0,
            spring_kind: SpringKind::Compression,
            spring_material: "swp_b".into(),
            spring_d: 2.0,
            spring_dm: 20.0,
            spring_na: 10.0,
            spring_l0: 80.0,
            spring_end: SpringEnd::ClosedGround,
            spring_delta: 15.0,
            spring_fi: 10.0,
            spring_theta: 90.0,
            spring_e: 206.0,
            open_spring_detail: false,
            duct_shape: DuctShape::Circle,
            duct_flow_normal: true,
            duct_q: 100.0,
            duct_t: 60.0,
            duct_pg_mmaq: true,
            duct_pg: 0.0,
            duct_p0: 101325.0,
            duct_ref: "n".into(),
            duct_d: 350.0,
            duct_w: 400.0,
            duct_h: 300.0,
            duct_dust: "general".into(),
            duct_v_target: 19.0,
            duct_roughness_key: "galvanized".into(),
            duct_eps: 0.15,
            duct_length: 20.0,
            duct_leq: 0.0,
            duct_zeta: 0.0,
            duct_elbow_angle: 90.0,
            duct_elbow_k: 1.5,
            duct_red_d2: 250.0,
            duct_red_w2: 300.0,
            duct_red_h2: 200.0,
            duct_red_len: 500.0,
            duct_red_ecc: false,
            error: None,
            picking: false,
            place_tool: PlaceTool::Table,
            request_tool: None,
            active_params: None,
            help_open: false,
        }
    }

    /// Duct drawing tool JSON params (same `kind` the engine's `start_duct_placement` reads).
    fn duct_tool_params(&self, tool: PlaceTool) -> Value {
        let shape = self.duct_shape.key();
        let base = json!({
            "kind": tool.duct_kind(), "shape": shape,
            "D": self.duct_d, "W": self.duct_w, "H": self.duct_h,
            "D2": self.duct_red_d2, "W2": self.duct_red_w2, "H2": self.duct_red_h2,
        });
        let mut v = base;
        match tool {
            PlaceTool::Elbow => {
                v["angle"] = json!(self.duct_elbow_angle);
                v["k"] = json!(self.duct_elbow_k);
            }
            PlaceTool::Reducer => {
                v["length"] = json!(self.duct_red_len);
                v["eccentric"] = json!(self.duct_red_ecc);
            }
            PlaceTool::Route => {
                v["k"] = json!(self.duct_elbow_k);
                v["reducerLength"] = json!(self.duct_red_len);
            }
            PlaceTool::Table | PlaceTool::Section | PlaceTool::Run => {}
        }
        v
    }

    /// The `kscalc` JSON parameters for the active tab.
    fn params(&self) -> Value {
        match self.tab {
            CalcTab::Bolt => {
                let mut v = json!({
                    "tab": "bolt", "size": self.bolt_size, "grade": self.bolt_grade, "K": self.bolt_k,
                    "V": self.bolt_v, "planes": self.bolt_planes,
                });
                if self.bolt_use_torque {
                    v["T"] = json!(self.bolt_t);
                } else {
                    v["F"] = json!(self.bolt_f);
                }
                v
            }
            CalcTab::Shaft => {
                let mut v = json!({
                    "tab": "shaft", "P": self.shaft_p, "N": self.shaft_n, "M": self.shaft_m,
                    "material": self.shaft_material, "tauA": self.shaft_tau,
                });
                if self.shaft_use_d {
                    v["d"] = json!(self.shaft_d);
                }
                v
            }
            CalcTab::Key => {
                let mut v =
                    json!({ "tab": "key", "T": self.key_t, "d": self.key_d, "L": self.key_l, "tauA": self.key_tau, "sigmaA": self.key_sigma });
                if !self.key_auto {
                    v["size"] = json!(self.key_size);
                }
                v
            }
            CalcTab::Bearing => json!({
                "tab": "bearing", "bearing": self.bearing, "C": self.bearing_c, "C0": self.bearing_c0,
                "Fr": self.bearing_fr, "Fa": self.bearing_fa, "fd": self.bearing_fd,
                "N": self.bearing_n, "targetHours": self.bearing_target,
            }),
            CalcTab::Gear => {
                let mut v = json!({
                    "tab": "gear", "m": self.gear_m, "z1": self.gear_z1, "z2": self.gear_z2,
                    "alpha": self.gear_alpha, "b": self.gear_b, "material": self.gear_material, "sigmaA": self.gear_sigma,
                });
                if self.gear_use_t {
                    v["T"] = json!(self.gear_t);
                }
                v
            }
            CalcTab::Vbelt => {
                let mut v = json!({ "tab": "vbelt", "section": self.vb_section, "D1": self.vb_d1, "D2": self.vb_d2, "N1": self.vb_n1 });
                if self.vb_solve_l {
                    v["L"] = json!(self.vb_l);
                } else {
                    v["C"] = json!(self.vb_c);
                }
                v
            }
            CalcTab::Spring => {
                let mut v = json!({
                    "tab": "spring", "kind": self.spring_kind.key(), "material": self.spring_material,
                    "d": self.spring_d, "D": self.spring_dm, "Na": self.spring_na,
                });
                match self.spring_kind {
                    SpringKind::Compression => {
                        v["L0"] = json!(self.spring_l0);
                        v["end"] = json!(self.spring_end.key());
                        v["delta"] = json!(self.spring_delta);
                    }
                    SpringKind::Tension => {
                        v["Fi"] = json!(self.spring_fi);
                        v["delta"] = json!(self.spring_delta);
                    }
                    SpringKind::Torsion => {
                        v["theta"] = json!(self.spring_theta);
                        v["E"] = json!(self.spring_e);
                    }
                }
                v
            }
            CalcTab::Duct => {
                let (pg, pg_unit) = if self.duct_pg_mmaq { (self.duct_pg, "mmAq") } else { (self.duct_pg, "Pa") };
                let shape = self.duct_shape.key();
                json!({
                    "tab": "duct", "shape": shape, "flowMode": if self.duct_flow_normal { "n2a" } else { "a2n" },
                    "Q": self.duct_q, "T": self.duct_t, "Pg": pg, "pgUnit": pg_unit, "P0": self.duct_p0,
                    "ref": self.duct_ref, "D": self.duct_d, "W": self.duct_w, "H": self.duct_h,
                    "dust": self.duct_dust, "vTarget": self.duct_v_target, "material": self.duct_roughness_key,
                    "epsilon": self.duct_eps, "L": self.duct_length, "Leq": self.duct_leq, "zeta": self.duct_zeta,
                })
            }
        }
    }

    /// Keep the key row and default length in step with the shaft diameter while auto is on.
    fn sync_key_auto(&mut self) {
        if !self.key_auto {
            return;
        }
        let d = self.key_d;
        if let Some(row) = keyways().iter().find(|k| d > k.d_min - 1e-9 && d <= k.d_max + 1e-9) {
            self.key_size = row.size.clone();
            self.key_l = default_key_length(row);
        }
    }
}

fn compute_state(st: &State) -> Result<CalcResult, String> {
    compute_calc_json(&st.params())
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

pub(crate) fn open(_app: &mut CadApp) {
    OPEN_REQUEST.store(true, Ordering::Relaxed);
}

/// Close the calculator palette if it is open.
pub(crate) fn close(ctx: &egui::Context) {
    if let Some(mut st) = temp::<State>(ctx, STATE_KEY)
        && st.open
    {
        st.open = false;
        st.picking = false;
        st.active_params = None;
        set_temp(ctx, STATE_KEY, st);
    }
}

fn start_placement(app: &mut CadApp, st: &mut State, tool: PlaceTool) -> bool {
    let params = match tool {
        PlaceTool::Table => st.params(),
        _ => st.duct_tool_params(tool),
    };
    st.error = None;
    let started = match tool {
        PlaceTool::Table => app.session.start_kscalc_placement(&params),
        _ => app.session.start_duct_placement(&params),
    };
    match started {
        Ok(()) => {
            st.picking = true;
            st.place_tool = tool;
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

/// Cancel the placement this palette started (if it is still the running command).
fn cancel_placement(app: &mut CadApp, st: &mut State) {
    if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) == Some(st.place_tool.id()) {
        app.session.cancel();
    }
    st.picking = false;
    st.active_params = None;
}

/// Called each logic frame: when the `kscalc` placement started from the palette has ended, clear
/// the palette's placing flag. The docked palette stays open.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.picking {
        return;
    }
    if app.session.running.as_ref().map(|r| r.id.as_str()) != Some(st.place_tool.id()) {
        st.picking = false;
        st.active_params = None;
        set_temp(ctx, STATE_KEY, st);
    }
}

fn verdict_color(v: Verdict) -> Color32 {
    let t = Tokens::get();
    match v {
        Verdict::Ok => Color32::from_rgb(0x2e, 0xa0, 0x43),
        Verdict::Warn => t.warn,
        Verdict::Ng => Color32::from_rgb(0xe0, 0x3b, 0x3b),
    }
}

fn selectable(ui: &mut egui::Ui, active: bool, text: &str) -> egui::Response {
    let t = Tokens::get();
    let rich = RichText::new(text).color(if active { Color32::WHITE } else { t.text });
    ui.add(egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { t.control }).stroke(Stroke::NONE).min_size(vec2(0.0, 24.0)))
}

fn num_row(ui: &mut egui::Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, suffix: &str, decimals: usize) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).weak());
    ui.horizontal(|ui| {
        let resp = ui.add(egui::DragValue::new(value).speed(speed).range(range).max_decimals(decimals).suffix(suffix));
        changed |= resp.changed();
    });
    changed
}

fn int_row(ui: &mut egui::Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).weak());
    ui.horizontal(|ui| {
        let resp = ui.add(egui::DragValue::new(value).speed(1.0).range(range));
        changed |= resp.changed();
    });
    changed
}

fn toggle_row(ui: &mut egui::Ui, choices: &[(bool, &'static str)], current: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (val, label) in choices {
            if selectable(ui, *current == *val, crate::i18n::t(label)).clicked() && *current != *val {
                *current = *val;
                changed = true;
            }
        }
    });
    changed
}

fn combo_row(ui: &mut egui::Ui, id: &str, label: &str, selected: &str, choices: &[String]) -> Option<String> {
    let mut picked = None;
    ui.label(RichText::new(label).weak());
    egui::ComboBox::from_id_salt(id).selected_text(selected).width(ui.available_width().min(250.0)).show_ui(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(format!("{id}_list")).max_height(220.0).show(ui, |ui| {
            for c in choices {
                if ui.selectable_label(c == selected, c).clicked() && c != selected {
                    picked = Some(c.clone());
                }
            }
        });
    });
    picked
}

fn draw_inputs(ui: &mut egui::Ui, st: &mut State) {
    match st.tab {
        CalcTab::Bolt => {
            let sizes: Vec<String> = bolt_sizes().into_iter().map(str::to_string).collect();
            if let Some(s) = combo_row(ui, "ksc_bolt_size", crate::i18n::t("Call size"), &st.bolt_size, &sizes) {
                st.bolt_size = s;
            }
            let grades: Vec<String> = BOLT_GRADES.iter().map(|g| bolt_grade_text(g.key)).collect();
            let disp = bolt_grade_text(&st.bolt_grade);
            if let Some(pick) = combo_row(ui, "ksc_bolt_grade", crate::i18n::t("Property class"), &disp, &grades)
                && let Some(g) = BOLT_GRADES.iter().find(|g| bolt_grade_text(g.key) == pick)
            {
                st.bolt_grade = g.key.to_string();
            }
            ui.add_space(4.0);
            if num_row(ui, crate::i18n::t("Friction coefficient K"), &mut st.bolt_k, 0.05..=0.60, 0.01, "", 3) {
                st.error = None;
            }
            ui.horizontal(|ui| {
                for (i, (key, k)) in FRICTION_PRESETS.iter().enumerate() {
                    let label = match i {
                        0 => crate::i18n::t("Dry (K 0.20)"),
                        _ => crate::i18n::t("Lubricated (K 0.12)"),
                    };
                    if selectable(ui, (st.bolt_k - k).abs() < 1e-9, label).clicked() {
                        st.bolt_k = *k;
                        let _ = key;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::t("Input by")).weak());
            if toggle_row(ui, &[(true, "Torque T (N·m)"), (false, "Preload F (kN)")], &mut st.bolt_use_torque) {
                st.error = None;
            }
            if st.bolt_use_torque {
                num_row(ui, crate::i18n::t("Tightening torque T"), &mut st.bolt_t, 0.1..=100000.0, 1.0, " N·m", 2);
            } else {
                num_row(ui, crate::i18n::t("Preload F"), &mut st.bolt_f, 0.01..=100000.0, 0.5, " kN", 2);
            }
            ui.add_space(4.0);
            num_row(ui, crate::i18n::t("Shear load V"), &mut st.bolt_v, 0.0..=100000.0, 0.5, " kN", 2);
            int_row(ui, crate::i18n::t("Shear planes"), &mut st.bolt_planes, 1..=4);
        }
        CalcTab::Shaft => {
            num_row(ui, crate::i18n::t("Power P"), &mut st.shaft_p, 0.01..=100000.0, 0.5, " kW", 2);
            num_row(ui, crate::i18n::t("Speed N"), &mut st.shaft_n, 1.0..=100000.0, 50.0, " rpm", 0);
            num_row(ui, crate::i18n::t("Bending moment M"), &mut st.shaft_m, 0.0..=1000000.0, 10.0, " N·m", 1);
            ui.add_space(4.0);
            let mats: Vec<String> = SHAFT_MATERIALS.iter().map(|m| format!("{}|{}", m.key, m.label)).collect();
            let disp = SHAFT_MATERIALS
                .iter()
                .find(|m| m.key.eq_ignore_ascii_case(&st.shaft_material))
                .map_or(st.shaft_material.clone(), |m| format!("{}|{}", m.key, m.label));
            if let Some(pick) = combo_row(ui, "ksc_shaft_mat", crate::i18n::t("Shaft material"), &disp, &mats)
                && let Some((key, _)) = pick.split_once('|')
            {
                st.shaft_material = key.to_string();
                if let Some(m) = SHAFT_MATERIALS.iter().find(|m| m.key == key) {
                    st.shaft_tau = m.tau_a;
                }
            }
            num_row(ui, crate::i18n::t("Allowable shear stress τa"), &mut st.shaft_tau, 1.0..=1000.0, 1.0, " MPa", 1);
            ui.add_space(6.0);
            ui.checkbox(&mut st.shaft_use_d, crate::i18n::t("Check a chosen diameter d"));
            if st.shaft_use_d {
                num_row(ui, crate::i18n::t("Chosen shaft diameter d"), &mut st.shaft_d, 0.1..=5000.0, 1.0, " mm", 2);
            }
        }
        CalcTab::Key => {
            num_row(ui, crate::i18n::t("Torque T"), &mut st.key_t, 0.01..=1000000.0, 5.0, " N·m", 2);
            ui.label(RichText::new(crate::i18n::t("Shaft diameter d")).weak());
            let mut d = st.key_d;
            if ui.add(egui::DragValue::new(&mut d).speed(1.0).range(1.0..=500.0).max_decimals(2).suffix(" mm")).changed() {
                st.key_d = d;
                st.sync_key_auto();
                st.error = None;
            }
            ui.add_space(4.0);
            ui.checkbox(&mut st.key_auto, crate::i18n::t("Pick the key from the table by d"));
            if st.key_auto {
                ui.label(RichText::new(format!("{}: {}", crate::i18n::t("Key size"), st.key_size)).weak());
            } else {
                let sizes: Vec<String> = cadcraft_engine::cmd::ksparts::keyways().iter().map(|k| k.size.clone()).collect();
                if let Some(s) = combo_row(ui, "ksc_key_size", crate::i18n::t("Key size"), &st.key_size, &sizes) {
                    st.key_size = s;
                }
            }
            num_row(ui, crate::i18n::t("Key length L"), &mut st.key_l, 1.0..=2000.0, 1.0, " mm", 1);
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Key material presets")).weak());
            ui.horizontal_wrapped(|ui| {
                for m in KEY_MATERIALS.iter() {
                    let active = (st.key_tau - m.tau_a).abs() < 1e-9 && (st.key_sigma - m.sigma_a).abs() < 1e-9;
                    if selectable(ui, active, m.label).clicked() {
                        st.key_tau = m.tau_a;
                        st.key_sigma = m.sigma_a;
                    }
                }
            });
            num_row(ui, crate::i18n::t("Allowable shear stress τa"), &mut st.key_tau, 1.0..=1000.0, 1.0, " MPa", 0);
            num_row(ui, crate::i18n::t("Allowable bearing stress σa"), &mut st.key_sigma, 1.0..=1000.0, 1.0, " MPa", 0);
            ui.label(
                RichText::new(crate::i18n::t("Cast iron or aluminum hub: lower σa (reference value — check the maker's catalog)")).weak().small(),
            );
        }
        CalcTab::Bearing => {
            let sizes: Vec<String> = bearing_sizes().into_iter().map(str::to_string).collect();
            if let Some(s) = combo_row(ui, "ksc_bearing_size", crate::i18n::t("Bearing designation"), &st.bearing, &sizes) {
                st.bearing = s;
                if let Some(r) = bearing_rating(&st.bearing) {
                    st.bearing_c = r.c;
                    st.bearing_c0 = r.c0;
                }
                st.error = None;
            }
            num_row(ui, crate::i18n::t("Basic dynamic rating C"), &mut st.bearing_c, 0.1..=100000.0, 1.0, " kN", 2);
            num_row(ui, crate::i18n::t("Basic static rating C0"), &mut st.bearing_c0, 0.1..=100000.0, 1.0, " kN", 2);
            ui.add_space(4.0);
            num_row(ui, crate::i18n::t("Radial load Fr"), &mut st.bearing_fr, 0.0..=100000.0, 0.5, " kN", 2);
            num_row(ui, crate::i18n::t("Axial load Fa"), &mut st.bearing_fa, 0.0..=100000.0, 0.5, " kN", 2);
            num_row(ui, crate::i18n::t("Load factor fd"), &mut st.bearing_fd, 0.5..=5.0, 0.05, "", 2);
            num_row(ui, crate::i18n::t("Speed N"), &mut st.bearing_n, 1.0..=100000.0, 50.0, " rpm", 0);
            num_row(ui, crate::i18n::t("Target life"), &mut st.bearing_target, 100.0..=200000.0, 1000.0, " h", 0);
        }
        CalcTab::Gear => {
            let modules: Vec<String> = GEAR_MODULES.iter().map(|m| format!("{}", m)).collect();
            let m_s = format!("{}", st.gear_m);
            if let Some(s) = combo_row(ui, "ksc_gear_m", crate::i18n::t("Module m"), &m_s, &modules)
                && let Ok(v) = s.parse::<f64>()
            {
                st.gear_m = v;
            }
            int_row(ui, crate::i18n::t("Pinion teeth z1"), &mut st.gear_z1, 2..=400);
            int_row(ui, crate::i18n::t("Gear teeth z2"), &mut st.gear_z2, 2..=400);
            num_row(ui, crate::i18n::t("Pressure angle α"), &mut st.gear_alpha, 10.0..=30.0, 0.5, " °", 1);
            num_row(ui, crate::i18n::t("Face width b"), &mut st.gear_b, 0.5..=2000.0, 1.0, " mm", 1);
            ui.add_space(4.0);
            ui.checkbox(&mut st.gear_use_t, crate::i18n::t("Check Lewis bending with torque T1"));
            if st.gear_use_t {
                num_row(ui, crate::i18n::t("Torque T1"), &mut st.gear_t, 0.01..=1000000.0, 5.0, " N·m", 2);
            }
            let mats: Vec<String> = GEAR_MATERIALS.iter().map(|(k, l, _)| format!("{k}|{l}")).collect();
            let disp = mats.iter().find(|s| s.starts_with(&format!("{}|", st.gear_material))).cloned().unwrap_or_else(|| st.gear_material.clone());
            if let Some(pick) = combo_row(ui, "ksc_gear_mat", crate::i18n::t("Gear material"), &disp, &mats)
                && let Some((key, _)) = pick.split_once('|')
            {
                st.gear_material = key.to_string();
                if let Some((_, _, sa)) = GEAR_MATERIALS.iter().find(|(k, _, _)| *k == key) {
                    st.gear_sigma = *sa;
                }
            }
            num_row(ui, crate::i18n::t("Allowable bending stress σa"), &mut st.gear_sigma, 1.0..=1000.0, 1.0, " MPa", 0);
        }
        CalcTab::Vbelt => {
            let sections: Vec<String> = VBELT_SECTIONS.iter().map(|s| s.key.to_string()).collect();
            if let Some(s) = combo_row(ui, "ksc_vb_section", crate::i18n::t("Belt section"), &st.vb_section, &sections) {
                st.vb_section = s;
                st.error = None;
            }
            if let Some(sec) = vbelt_section(&st.vb_section) {
                ui.label(
                    RichText::new(crate::tf!(
                        "Section: top {top} × height {h} mm, pitch width {pw} mm, min pitch dia {dmin} mm",
                        top = sec.top,
                        h = sec.height,
                        pw = sec.pitch_width,
                        dmin = sec.min_pitch_dia
                    ))
                    .weak(),
                );
            }
            num_row(ui, crate::i18n::t("Pulley 1 pitch dia D1"), &mut st.vb_d1, 1.0..=5000.0, 5.0, " mm", 1);
            num_row(ui, crate::i18n::t("Pulley 2 pitch dia D2"), &mut st.vb_d2, 1.0..=5000.0, 5.0, " mm", 1);
            ui.add_space(4.0);
            if toggle_row(ui, &[(false, "Center distance C"), (true, "Belt length L")], &mut st.vb_solve_l) {
                st.error = None;
            }
            if st.vb_solve_l {
                num_row(ui, crate::i18n::t("Belt pitch length L"), &mut st.vb_l, 10.0..=100000.0, 10.0, " mm", 1);
            } else {
                num_row(ui, crate::i18n::t("Center distance C"), &mut st.vb_c, 1.0..=100000.0, 10.0, " mm", 1);
            }
            num_row(ui, crate::i18n::t("Pulley 1 speed N1"), &mut st.vb_n1, 1.0..=100000.0, 50.0, " rpm", 0);
        }
        CalcTab::Spring => {
            ui.label(RichText::new(crate::i18n::t("Spring kind")).weak());
            ui.horizontal(|ui| {
                for kind in SpringKind::ALL {
                    let label = match kind {
                        SpringKind::Compression => "Compression spring",
                        SpringKind::Tension => "Tension spring",
                        SpringKind::Torsion => "Torsion spring",
                    };
                    if selectable(ui, st.spring_kind == kind, crate::i18n::t(label)).clicked() && st.spring_kind != kind {
                        st.spring_kind = kind;
                        st.error = None;
                    }
                }
            });
            let mats: Vec<String> = SPRING_MATERIALS.iter().map(|m| format!("{}|{}", m.key(), spring_material_name(m.key()))).collect();
            let disp =
                mats.iter().find(|s| s.starts_with(&format!("{}|", st.spring_material))).cloned().unwrap_or_else(|| st.spring_material.clone());
            if let Some(pick) = combo_row(ui, "ksc_spring_mat", crate::i18n::t("Spring material"), &disp, &mats)
                && let Some((key, _)) = pick.split_once('|')
            {
                st.spring_material = key.to_string();
                if let Some(e) = spring_torsion_e_for_key(key) {
                    st.spring_e = e;
                }
                st.error = None;
            }
            num_row(ui, crate::i18n::t("Wire diameter d"), &mut st.spring_d, 0.05..=60.0, 0.1, " mm", 2);
            num_row(ui, crate::i18n::t("Mean coil diameter D"), &mut st.spring_dm, 0.5..=1000.0, 0.5, " mm", 2);
            num_row(ui, crate::i18n::t("Active turns Na"), &mut st.spring_na, 0.5..=500.0, 0.5, "", 2);
            match st.spring_kind {
                SpringKind::Compression => {
                    num_row(ui, crate::i18n::t("Free length L0"), &mut st.spring_l0, 1.0..=5000.0, 1.0, " mm", 1);
                    ui.label(RichText::new(crate::i18n::t("End form")).weak());
                    ui.horizontal(|ui| {
                        for end in SpringEnd::ALL {
                            let label = match end {
                                SpringEnd::ClosedGround => "Closed & ground",
                                SpringEnd::Closed => "Closed ends",
                                SpringEnd::Open => "Open ends",
                            };
                            if selectable(ui, st.spring_end == end, crate::i18n::t(label)).clicked() && st.spring_end != end {
                                st.spring_end = end;
                                st.error = None;
                            }
                        }
                    });
                    num_row(ui, crate::i18n::t("Working deflection δ"), &mut st.spring_delta, 0.1..=5000.0, 0.5, " mm", 2);
                    ui.add_space(4.0);
                    if ui
                        .button(crate::i18n::t("Detailed compression spring drawing..."))
                        .on_hover_text(crate::i18n::t("Open the SPRING dialog for the 1:1 drawing, half section and load stages"))
                        .clicked()
                    {
                        st.open_spring_detail = true;
                    }
                }
                SpringKind::Tension => {
                    num_row(ui, crate::i18n::t("Initial tension Fi"), &mut st.spring_fi, 0.0..=100000.0, 0.5, " N", 2);
                    num_row(ui, crate::i18n::t("Working deflection δ"), &mut st.spring_delta, 0.1..=5000.0, 0.5, " mm", 2);
                    ui.label(RichText::new(crate::i18n::t("Hook bending and torsion stress is not included — reference values only")).weak().small());
                }
                SpringKind::Torsion => {
                    num_row(ui, crate::i18n::t("Working angle θ"), &mut st.spring_theta, 0.1..=1080.0, 5.0, " °", 1);
                    num_row(ui, crate::i18n::t("Young's modulus E"), &mut st.spring_e, 50.0..=250.0, 1.0, " GPa", 1);
                    ui.label(
                        RichText::new(crate::i18n::t("E and allowable bending stress are reference values — check the maker's catalog"))
                            .weak()
                            .small(),
                    );
                }
            }
        }
        CalcTab::Duct => {
            ui.label(RichText::new(crate::i18n::t("Duct shape")).weak());
            ui.horizontal(|ui| {
                for shape in [DuctShape::Circle, DuctShape::Rect] {
                    let key = if shape == DuctShape::Circle { "Circular (ØD)" } else { "Rectangular (W×H)" };
                    if selectable(ui, st.duct_shape == shape, crate::i18n::t(key)).clicked() && st.duct_shape != shape {
                        st.duct_shape = shape;
                        st.error = None;
                    }
                }
            });
            match st.duct_shape {
                DuctShape::Circle => {
                    num_row(ui, crate::i18n::t("Inner diameter D"), &mut st.duct_d, 10.0..=5000.0, 5.0, " mm", 0);
                }
                DuctShape::Rect => {
                    num_row(ui, crate::i18n::t("Width W"), &mut st.duct_w, 10.0..=5000.0, 5.0, " mm", 0);
                    num_row(ui, crate::i18n::t("Height H"), &mut st.duct_h, 10.0..=5000.0, 5.0, " mm", 0);
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Standard-state flow conversion")).weak());
            if toggle_row(ui, &[(true, "Standard → actual (Nm³→Am³)"), (false, "Actual → standard (Am³→Nm³)")], &mut st.duct_flow_normal)
            {
                st.error = None;
            }
            let q_suffix = if st.duct_flow_normal { " Nm³/min" } else { " Am³/min" };
            num_row(ui, crate::i18n::t("Flow rate Q"), &mut st.duct_q, 0.001..=1000000.0, 1.0, q_suffix, 1);
            num_row(ui, crate::i18n::t("Gas temperature T"), &mut st.duct_t, -50.0..=1000.0, 1.0, " ℃", 1);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Gauge pressure unit")).weak());
                if selectable(ui, st.duct_pg_mmaq, "mmAq").clicked() && !st.duct_pg_mmaq {
                    st.duct_pg *= 9.80665;
                    st.duct_pg_mmaq = true;
                }
                if selectable(ui, !st.duct_pg_mmaq, "Pa").clicked() && st.duct_pg_mmaq {
                    st.duct_pg /= 9.80665;
                    st.duct_pg_mmaq = false;
                }
            });
            if st.duct_pg_mmaq {
                num_row(ui, crate::i18n::t("Gauge pressure Pg"), &mut st.duct_pg, -5000.0..=100000.0, 10.0, " mmAq", 1);
            } else {
                num_row(ui, crate::i18n::t("Gauge pressure Pg"), &mut st.duct_pg, -50000.0..=1000000.0, 50.0, " Pa", 1);
            }
            num_row(ui, crate::i18n::t("Reference atmospheric pressure P0"), &mut st.duct_p0, 50000.0..=110000.0, 100.0, " Pa", 0);
            let ref_labels: Vec<String> = DUCT_REF_STATES.iter().map(|r| r.label.to_string()).collect();
            let ref_disp =
                DUCT_REF_STATES.iter().find(|r| r.key == st.duct_ref.as_str()).map_or_else(|| st.duct_ref.clone(), |r| r.label.to_string());
            if let Some(pick) = combo_row(ui, "ksc_duct_ref", crate::i18n::t("Standard reference state"), &ref_disp, &ref_labels)
                && let Some(r) = DUCT_REF_STATES.iter().find(|r| r.label == pick.as_str())
            {
                st.duct_ref = r.key.to_string();
                st.error = None;
            }
            let dust_text = |d: &cadcraft_engine::cmd::ksparts::DustClass| format!("{} ({}~{} m/s)", d.label, fnum(d.v_min, 1), fnum(d.v_max, 1));
            let dust_labels: Vec<String> = DUCT_DUST_CLASSES.iter().map(dust_text).collect();
            let dust_disp = DUCT_DUST_CLASSES.iter().find(|d| d.key == st.duct_dust.as_str()).map_or_else(|| st.duct_dust.clone(), dust_text);
            if let Some(pick) = combo_row(ui, "ksc_duct_dust", crate::i18n::t("Dust class (conveying velocity)"), &dust_disp, &dust_labels)
                && let Some(d) = DUCT_DUST_CLASSES.iter().find(|d| dust_text(*d) == pick)
            {
                st.duct_dust = d.key.to_string();
                st.duct_v_target = ((d.v_min + d.v_max) * 0.5 * 2.0).round() / 2.0;
                st.error = None;
            }
            num_row(ui, crate::i18n::t("Target velocity v_target"), &mut st.duct_v_target, 1.0..=60.0, 0.5, " m/s", 1);
            let rough_text = |r: &cadcraft_engine::cmd::ksparts::DuctRoughness| format!("{} · ε = {} mm", r.label, fnum(r.eps_mm, 3));
            let rough_labels: Vec<String> = DUCT_ROUGHNESS.iter().map(rough_text).collect();
            let rough_disp =
                DUCT_ROUGHNESS.iter().find(|r| r.key == st.duct_roughness_key.as_str()).map_or_else(|| st.duct_roughness_key.clone(), rough_text);
            if let Some(pick) = combo_row(ui, "ksc_duct_rough", crate::i18n::t("Duct material (roughness ε)"), &rough_disp, &rough_labels)
                && let Some(r) = DUCT_ROUGHNESS.iter().find(|r| rough_text(*r) == pick)
            {
                st.duct_roughness_key = r.key.to_string();
                st.duct_eps = r.eps_mm;
                st.error = None;
            }
            num_row(ui, crate::i18n::t("Roughness ε"), &mut st.duct_eps, 0.0..=10.0, 0.005, " mm", 4);
            num_row(ui, crate::i18n::t("Straight length L"), &mut st.duct_length, 0.1..=10000.0, 1.0, " m", 1);
            num_row(ui, crate::i18n::t("Equivalent length Leq"), &mut st.duct_leq, 0.0..=10000.0, 1.0, " m", 1);
            num_row(ui, crate::i18n::t("Local loss Σζ"), &mut st.duct_zeta, 0.0..=100.0, 0.1, "", 2);
            ui.add_space(6.0);
            ui.separator();
            ui.label(RichText::new(crate::i18n::t("Duct drawing (uses the size above)")).strong());
            num_row(ui, crate::i18n::t("Elbow angle"), &mut st.duct_elbow_angle, 1.0..=179.0, 5.0, " °", 1);
            ui.horizontal(|ui| {
                for a in [45.0_f64, 90.0_f64] {
                    let txt = format!("{a:.0}°");
                    if selectable(ui, (st.duct_elbow_angle - a).abs() < 1e-9, &txt).clicked() {
                        st.duct_elbow_angle = a;
                    }
                }
            });
            num_row(ui, crate::i18n::t("Elbow R/D"), &mut st.duct_elbow_k, 0.6..=5.0, 0.1, "", 2);
            match st.duct_shape {
                DuctShape::Circle => {
                    num_row(ui, crate::i18n::t("Reducer small diameter D2"), &mut st.duct_red_d2, 10.0..=4900.0, 5.0, " mm", 0);
                }
                DuctShape::Rect => {
                    num_row(ui, crate::i18n::t("Reducer small width W2"), &mut st.duct_red_w2, 10.0..=4900.0, 5.0, " mm", 0);
                    num_row(ui, crate::i18n::t("Reducer small height H2"), &mut st.duct_red_h2, 10.0..=4900.0, 5.0, " mm", 0);
                }
            }
            num_row(ui, crate::i18n::t("Reducer length"), &mut st.duct_red_len, 10.0..=10000.0, 10.0, " mm", 0);
            ui.checkbox(&mut st.duct_red_ecc, crate::i18n::t("Eccentric reducer (one side flat)"));
            ui.add_space(4.0);
            let tk = Tokens::get();
            let tool_buttons: [(PlaceTool, &'static str); 5] = [
                (PlaceTool::Route, "Draw duct from centerline"),
                (PlaceTool::Section, "Draw section"),
                (PlaceTool::Run, "Draw straight duct"),
                (PlaceTool::Elbow, "Draw elbow"),
                (PlaceTool::Reducer, "Draw reducer"),
            ];
            for (tool, key) in tool_buttons {
                let active = st.picking && st.place_tool == tool;
                let rich = RichText::new(crate::i18n::t(key)).color(if active { Color32::WHITE } else { tk.text });
                let btn = egui::Button::new(rich)
                    .fill(if active { ACTIVE_BLUE } else { tk.control })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(ui.available_width(), 24.0));
                if ui.add(btn).clicked() {
                    st.request_tool = Some(tool);
                    st.error = None;
                }
            }
            if st.picking && matches!(st.place_tool, PlaceTool::Route) {
                ui.label(
                    RichText::new(crate::i18n::t(
                        "Clicks add centerline points · [Size] type a new size (250 or 400x300) · [Undo] last point · Enter ends",
                    ))
                    .weak()
                    .small(),
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reference diagram — vector schematics painted straight onto the palette with `egui::Painter`
// (no image files). Every dimension label carries the live input and, when the inputs compute,
// the calculated value; colours come from `ui.visuals()` so the dark and light themes both work.
// ---------------------------------------------------------------------------------------------

/// Design-space size of a diagram; the painter fits this box uniformly into the palette width.
const DIAG_W: f32 = 300.0;
const DIAG_H: f32 = 132.0;
/// Label size in screen pixels — constant, so text stays readable when the box scales down.
const DIAG_LABEL_PX: f32 = 11.0;
/// Screen-pixel nudges tried in order when a label would sit on one already placed.
const DIAG_NUDGES: [(f32, f32); 9] =
    [(0.0, 0.0), (0.0, -11.0), (0.0, 11.0), (14.0, 0.0), (-14.0, 0.0), (0.0, -22.0), (0.0, 22.0), (16.0, -11.0), (-16.0, 11.0)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagStroke {
    /// Visible part outline.
    Outline,
    /// Lighter construction line (thread, tip circle, hub surface).
    Thin,
    /// Dashed centre line.
    Center,
    /// Dimension line with arrowheads.
    Dim,
    /// Load / torque arrow.
    Load,
}

#[derive(Clone, Debug, PartialEq)]
enum DiagItem {
    Path {
        pts: Vec<[f32; 2]>,
        closed: bool,
        kind: DiagStroke,
    },
    /// Straight arrow from `from` to `to`, head at `to`.
    Arrow {
        from: [f32; 2],
        to: [f32; 2],
        kind: DiagStroke,
    },
    /// Standalone arrowhead: tip at `tip`, pointing along `tip − from`.
    Head {
        from: [f32; 2],
        tip: [f32; 2],
        kind: DiagStroke,
    },
    Label {
        at: [f32; 2],
        align: egui::Align2,
        text: String,
        value: bool,
    },
}

fn finite2(p: [f32; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

/// One reference schematic in the [`DIAG_W`] × [`DIAG_H`] design space (y down).
#[derive(Clone, Debug, Default)]
struct Diagram {
    items: Vec<DiagItem>,
}

impl Diagram {
    fn path(&mut self, pts: Vec<[f32; 2]>, closed: bool, kind: DiagStroke) {
        if pts.len() >= 2 && pts.iter().all(|p| finite2(*p)) {
            self.items.push(DiagItem::Path { pts, closed, kind });
        }
    }

    fn line(&mut self, a: [f32; 2], b: [f32; 2], kind: DiagStroke) {
        self.path(vec![a, b], false, kind);
    }

    fn circle(&mut self, c: [f32; 2], r: f32, kind: DiagStroke) {
        if r.is_finite() && r > 0.05 {
            let steps = 40;
            let pts = (0..steps)
                .map(|i| -> [f32; 2] {
                    let t = TAU * i as f32 / steps as f32;
                    [c[0] + r * t.cos(), c[1] + r * t.sin()]
                })
                .collect();
            self.path(pts, true, kind);
        }
    }

    fn arc(&mut self, c: [f32; 2], r: f32, a0: f32, a1: f32, kind: DiagStroke) {
        self.ellipse_arc(c, r, r, a0, a1, kind);
    }

    fn ellipse_arc(&mut self, c: [f32; 2], rx: f32, ry: f32, a0: f32, a1: f32, kind: DiagStroke) {
        if !(rx.is_finite() && ry.is_finite() && rx > 0.05 && ry > 0.05 && a0.is_finite() && a1.is_finite()) {
            return;
        }
        let steps = (((a1 - a0).abs() * rx.max(ry) * 0.22).ceil() as usize).clamp(6, 48);
        let pts = (0..=steps)
            .map(|i| -> [f32; 2] {
                let t = a0 + (a1 - a0) * i as f32 / steps as f32;
                [c[0] + rx * t.cos(), c[1] + ry * t.sin()]
            })
            .collect();
        self.path(pts, false, kind);
    }

    fn arrow(&mut self, from: [f32; 2], to: [f32; 2], kind: DiagStroke) {
        if finite2(from) && finite2(to) {
            self.items.push(DiagItem::Arrow { from, to, kind });
        }
    }

    fn head(&mut self, from: [f32; 2], tip: [f32; 2], kind: DiagStroke) {
        if finite2(from) && finite2(tip) {
            self.items.push(DiagItem::Head { from, tip, kind });
        }
    }

    fn label(&mut self, at: [f32; 2], align: egui::Align2, text: impl Into<String>, value: bool) {
        if finite2(at) {
            self.items.push(DiagItem::Label { at, align, text: text.into(), value });
        }
    }

    /// Horizontal dimension between `x0` and `x1` on the line `y`; the label sits `label_dy` below
    /// the line (positive, top-aligned) or above it (negative, bottom-aligned).
    fn dim_h(&mut self, x0: f32, x1: f32, y: f32, text: &str, label_dy: f32) {
        let mid = (x0 + x1) * 0.5;
        self.arrow([mid, y], [x0, y], DiagStroke::Dim);
        self.arrow([mid, y], [x1, y], DiagStroke::Dim);
        let align = if label_dy < 0.0 { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP };
        self.label([mid, y + label_dy], align, text, true);
    }

    /// Vertical dimension between `y0` and `y1` on the line `x`, with its label at `label_at`.
    fn dim_v(&mut self, y0: f32, y1: f32, x: f32, text: &str, label_at: [f32; 2], align: egui::Align2) {
        let mid = (y0 + y1) * 0.5;
        self.arrow([x, mid], [x, y0], DiagStroke::Dim);
        self.arrow([x, mid], [x, y1], DiagStroke::Dim);
        self.label(label_at, align, text, true);
    }

    /// Every label text in drawing order.
    #[cfg(test)]
    fn texts(&self) -> Vec<&str> {
        self.items
            .iter()
            .filter_map(|it| match it {
                DiagItem::Label { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// A finite computed value by key, if the inputs computed.
fn cv(computed: &Result<CalcResult, String>, key: &str) -> Option<f64> {
    computed.as_ref().ok().and_then(|r| r.values.get(key)).and_then(Value::as_f64).filter(|v| v.is_finite())
}

/// A computed string value by key, if the inputs computed.
fn cs<'a>(computed: &'a Result<CalcResult, String>, key: &str) -> Option<&'a str> {
    computed.as_ref().ok().and_then(|r| r.values.get(key)).and_then(Value::as_str)
}

/// Number for a diagram label: trailing zeros trimmed, `—` for non-finite.
fn fnum(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let s = format!("{v:.dec$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A finite number clamped to `[lo, hi]` for drawing geometry.
fn diag_clamp(v: f64, lo: f64, hi: f64) -> f32 {
    let v = if v.is_finite() { v } else { lo };
    v.clamp(lo, hi) as f32
}

/// The reference schematic of the active tab with every live dimension label.
fn reference_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    match st.tab {
        CalcTab::Bolt => bolt_diagram(st, computed),
        CalcTab::Shaft => shaft_diagram(st, computed),
        CalcTab::Key => key_diagram(st, computed),
        CalcTab::Bearing => bearing_diagram(st, computed),
        CalcTab::Gear => gear_diagram(st, computed),
        CalcTab::Vbelt => vbelt_diagram(st, computed),
        CalcTab::Spring => spring_diagram(st, computed),
        CalcTab::Duct => duct_diagram(st, computed),
    }
}

/// 7 · Coil spring — the compression / tension / torsion spring chosen in the spring tab,
/// with its live wire diameter, mean diameter and the calculated rate drawn on it.
fn spring_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    match st.spring_kind {
        SpringKind::Compression => compression_spring_diagram(st, computed),
        SpringKind::Tension => tension_spring_diagram(st, computed),
        SpringKind::Torsion => torsion_spring_diagram(st, computed),
    }
}

/// A side-view coil wave from `top` to `bottom` between `cx ± r` with `coils` visible turns.
fn coil_wave(cx: f32, r: f32, top: f32, bottom: f32, coils: f32) -> Vec<[f32; 2]> {
    let steps = (coils * 24.0).max(24.0) as usize;
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            [cx - r * (t * coils * TAU).sin(), top + (bottom - top) * t]
        })
        .collect()
}

/// Compression spring: vertical coil with ground end faces, push arrows, and the L0 / D / d / k labels.
fn compression_spring_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let d = cv(computed, "d").unwrap_or(st.spring_d);
    let dm = cv(computed, "D").unwrap_or(st.spring_dm);
    let na = cv(computed, "Na").unwrap_or(st.spring_na);
    let l0 = cv(computed, "L0").unwrap_or(st.spring_l0);
    let delta = cv(computed, "delta").unwrap_or(st.spring_delta);
    let k = cv(computed, "k").unwrap_or(f64::NAN);
    let hs = cv(computed, "Hs").unwrap_or(f64::NAN);
    let p = cv(computed, "P").unwrap_or(f64::NAN);
    let cx = 150.0_f32;
    let r = 32.0_f32;
    let top = 22.0_f32;
    let bottom = 92.0_f32;
    let coils = (na.round() as i32).clamp(3, 6) as f32;
    dg.path(coil_wave(cx, r, top, bottom, coils), false, DiagStroke::Outline);
    // Ground end faces and the axis.
    dg.line([cx - r - 5.0, top], [cx + r + 5.0, top], DiagStroke::Outline);
    dg.line([cx - r - 5.0, bottom], [cx + r + 5.0, bottom], DiagStroke::Outline);
    dg.line([cx, top - 9.0], [cx, bottom + 6.0], DiagStroke::Center);
    // The working push arrows on the top face.
    dg.arrow([cx - r * 0.55, top - 10.0], [cx - r * 0.55, top - 1.0], DiagStroke::Load);
    dg.arrow([cx + r * 0.55, top - 10.0], [cx + r * 0.55, top - 1.0], DiagStroke::Load);
    // L0 on the left, D below.
    dg.dim_v(top, bottom, 98.0, &format!("L0 = {} mm", fnum(l0, 1)), [92.0, 57.0], egui::Align2::RIGHT_CENTER);
    dg.dim_h(cx - r, cx + r, 106.0, &format!("D = {} mm", fnum(dm, 1)), 3.0);
    dg.label([8.0, 12.0], egui::Align2::LEFT_CENTER, format!("k = {} N/mm", fnum(k, 4)), true);
    dg.label([292.0, 12.0], egui::Align2::RIGHT_CENTER, format!("δ = {} mm", fnum(delta, 1)), true);
    dg.label([196.0, 34.0], egui::Align2::LEFT_CENTER, format!("d = {} mm", fnum(d, 2)), true);
    dg.label([196.0, 56.0], egui::Align2::LEFT_CENTER, format!("Hs = {} mm", fnum(hs, 1)), true);
    dg.label([196.0, 78.0], egui::Align2::LEFT_CENTER, format!("P = {} N", fnum(p, 1)), true);
    dg
}

/// Tension spring: vertical coil body with the hook loops at both ends, a pull arrow and the Fi / P labels.
fn tension_spring_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let d = cv(computed, "d").unwrap_or(st.spring_d);
    let dm = cv(computed, "D").unwrap_or(st.spring_dm);
    let na = cv(computed, "Na").unwrap_or(st.spring_na);
    let delta = cv(computed, "delta").unwrap_or(st.spring_delta);
    let fi = cv(computed, "Fi").unwrap_or(st.spring_fi);
    let k = cv(computed, "k").unwrap_or(f64::NAN);
    let p = cv(computed, "P").unwrap_or(f64::NAN);
    let cx = 150.0_f32;
    let r = 30.0_f32;
    let top = 36.0_f32;
    let bottom = 88.0_f32;
    let coils = (na.round() as i32).clamp(3, 6) as f32;
    dg.path(coil_wave(cx, r, top, bottom, coils), false, DiagStroke::Outline);
    // Hook loops (top and bottom) joined to the coil body by short ends.
    dg.circle([cx, 21.0], 9.0, DiagStroke::Outline);
    dg.circle([cx, 103.0], 9.0, DiagStroke::Outline);
    dg.line([cx, 30.0], [cx, top], DiagStroke::Outline);
    dg.line([cx, bottom], [cx, 94.0], DiagStroke::Outline);
    dg.line([cx, 6.0], [cx, 114.0], DiagStroke::Center);
    // The pull arrows (outward) at the hooks.
    dg.arrow([cx - 18.0, 10.0], [cx - 18.0, 2.0], DiagStroke::Load);
    dg.arrow([cx + 18.0, 114.0], [cx + 18.0, 122.0], DiagStroke::Load);
    dg.label([8.0, 12.0], egui::Align2::LEFT_CENTER, format!("k = {} N/mm", fnum(k, 4)), true);
    dg.label([292.0, 12.0], egui::Align2::RIGHT_CENTER, format!("Fi = {} N", fnum(fi, 1)), true);
    dg.label([198.0, 34.0], egui::Align2::LEFT_CENTER, format!("d = {} mm", fnum(d, 2)), true);
    dg.label([198.0, 56.0], egui::Align2::LEFT_CENTER, format!("D = {} mm", fnum(dm, 1)), true);
    dg.label([198.0, 78.0], egui::Align2::LEFT_CENTER, format!("P = {} N", fnum(p, 1)), true);
    dg.label([8.0, 112.0], egui::Align2::LEFT_CENTER, format!("δ = {} mm", fnum(delta, 1)), true);
    dg
}

/// Torsion spring: horizontal coil body with the two arms, a turning arrow and the θ / M / σ labels.
fn torsion_spring_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let d = cv(computed, "d").unwrap_or(st.spring_d);
    let dm = cv(computed, "D").unwrap_or(st.spring_dm);
    let na = cv(computed, "Na").unwrap_or(st.spring_na);
    let theta = cv(computed, "thetaDeg").unwrap_or(st.spring_theta);
    let k_rad = cv(computed, "kRad").unwrap_or(f64::NAN);
    let m = cv(computed, "M").unwrap_or(f64::NAN);
    let sigma = cv(computed, "sigmaMPa").unwrap_or(f64::NAN);
    let cx = 132.0_f32;
    let cy = 58.0_f32;
    let r = 20.0_f32;
    let left = 64.0_f32;
    let right = 200.0_f32;
    let coils = (na.round() as i32).clamp(3, 6) as f32;
    let steps = (coils * 24.0).max(24.0) as usize;
    let pts: Vec<[f32; 2]> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            [left + (right - left) * t, cy + r * (t * coils * TAU).sin()]
        })
        .collect();
    dg.path(pts, false, DiagStroke::Outline);
    dg.line([left - 10.0, cy], [right + 10.0, cy], DiagStroke::Center);
    // The two arms of the torsion spring.
    dg.line([left, cy - 12.0], [left - 24.0, cy - 32.0], DiagStroke::Outline);
    dg.line([right, cy + 12.0], [right + 20.0, cy + 30.0], DiagStroke::Outline);
    // The winding torque arrow above the coil.
    dg.arrow([cx - 22.0, 24.0], [cx + 22.0, 24.0], DiagStroke::Load);
    dg.label([8.0, 12.0], egui::Align2::LEFT_CENTER, format!("kθ = {} N·mm/rad", fnum(k_rad, 1)), true);
    dg.label([292.0, 12.0], egui::Align2::RIGHT_CENTER, format!("θ = {}°", fnum(theta, 1)), true);
    dg.label([292.0, 34.0], egui::Align2::RIGHT_CENTER, format!("d = {} mm", fnum(d, 2)), true);
    dg.label([292.0, 56.0], egui::Align2::RIGHT_CENTER, format!("D = {} mm", fnum(dm, 1)), true);
    dg.label([292.0, 78.0], egui::Align2::RIGHT_CENTER, format!("M = {} N·mm", fnum(m, 1)), true);
    dg.label([8.0, 118.0], egui::Align2::LEFT_CENTER, format!("σ = {} MPa", fnum(sigma, 1)), true);
    dg
}

/// 1 · Bolt — side view of the head and threaded shank with the axial preload arrows.
fn bolt_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let raw = st.bolt_size.trim();
    let size = if raw.to_ascii_uppercase().starts_with('M') { raw.to_ascii_uppercase() } else { format!("M{raw}") };
    let dia = cv(computed, "d").unwrap_or_else(|| size.trim_start_matches('M').parse::<f64>().unwrap_or(0.0));
    let axis = 66.0_f32;

    // Hex head (side view, chamfered corners) and the shank; the right half carries the thread.
    dg.path(
        vec![[20.0, 47.0], [25.0, 42.0], [45.0, 42.0], [50.0, 47.0], [50.0, 85.0], [45.0, 90.0], [25.0, 90.0], [20.0, 85.0]],
        true,
        DiagStroke::Outline,
    );
    dg.path(vec![[50.0, 53.0], [196.0, 53.0], [196.0, 79.0], [50.0, 79.0]], true, DiagStroke::Outline);
    dg.line([124.0, 58.0], [196.0, 58.0], DiagStroke::Thin);
    dg.line([124.0, 74.0], [196.0, 74.0], DiagStroke::Thin);
    for i in 0..7 {
        let x = 124.0 + i as f32 * 10.5;
        dg.line([x, 53.0], [(x + 8.0).min(196.0), 79.0], DiagStroke::Thin);
    }
    dg.line([10.0, axis], [216.0, axis], DiagStroke::Center);
    // Preload F pulls the head and the threaded end apart along the bolt axis.
    dg.arrow([20.0, axis], [4.0, axis], DiagStroke::Load);
    dg.arrow([196.0, axis], [214.0, axis], DiagStroke::Load);
    // Nominal diameter d at the threaded end.
    dg.line([198.0, 53.0], [236.0, 53.0], DiagStroke::Dim);
    dg.line([198.0, 79.0], [236.0, 79.0], DiagStroke::Dim);
    dg.dim_v(53.0, 79.0, 232.0, &format!("d = {} mm", fnum(dia, 1)), [232.0, 47.0], egui::Align2::CENTER_BOTTOM);

    if let Some(f) = cv(computed, "preloadKN").or_else(|| (!st.bolt_use_torque).then_some(st.bolt_f)) {
        dg.label([6.0, 14.0], egui::Align2::LEFT_CENTER, format!("F = {} kN", fnum(f, 2)), true);
    }
    if let Some(t) = cv(computed, "torqueNm").or_else(|| st.bolt_use_torque.then_some(st.bolt_t)) {
        dg.label([150.0, 112.0], egui::Align2::CENTER_CENTER, format!("T = {} N·m", fnum(t, 2)), true);
    }
    if st.bolt_v > 0.0 {
        dg.label([150.0, 14.0], egui::Align2::CENTER_CENTER, format!("V = {} kN", fnum(st.bolt_v, 2)), true);
    }
    // The caption marks an 8.8 bolt above M16, where Re 660 / Rm 830 MPa (ISO 898-1) apply.
    let caption = match bolt_grade_for_size(&st.bolt_grade, &size) {
        Some(g) if g.standard.contains("M16 초과") => format!("{size} · {} (M16 초과)", g.key),
        _ => format!("{size} · {}", st.bolt_grade),
    };
    dg.label([294.0, 14.0], egui::Align2::RIGHT_CENTER, caption, false);
    dg.label([6.0, 112.0], egui::Align2::LEFT_CENTER, format!("K = {}", fnum(st.bolt_k, 3)), true);
    dg
}

/// 2 · Shaft — stepped cylinder with the torque arrow, bending arrows and the diameter dimension.
fn shaft_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let cy = 72.0_f32;
    dg.path(
        vec![[28.0, 62.0], [62.0, 62.0], [62.0, 54.0], [238.0, 54.0], [238.0, 90.0], [62.0, 90.0], [62.0, 82.0], [28.0, 82.0]],
        true,
        DiagStroke::Outline,
    );
    dg.line([14.0, cy], [286.0, cy], DiagStroke::Center);
    // Torque T: circular arrow wrapped around the shaft end.
    let t0 = 100.0_f32.to_radians();
    let t1 = 250.0_f32.to_radians();
    let tor = |t: f32| [46.0 + 8.0 * t.cos(), cy + 24.0 * t.sin()];
    dg.ellipse_arc([46.0, cy], 8.0, 24.0, t0, t1, DiagStroke::Load);
    dg.head(tor(t1 - 0.3), tor(t1), DiagStroke::Load);
    // Bending moment M: two transverse loads on the top of the shaft.
    dg.arrow([118.0, 22.0], [118.0, 50.0], DiagStroke::Load);
    dg.arrow([182.0, 22.0], [182.0, 50.0], DiagStroke::Load);
    // Shaft diameter d on the right.
    dg.line([240.0, 54.0], [258.0, 54.0], DiagStroke::Dim);
    dg.line([240.0, 90.0], [258.0, 90.0], DiagStroke::Dim);

    let t_nm = cv(computed, "torqueNm").unwrap_or_else(|| if st.shaft_n > 0.0 { 9550.0 * st.shaft_p / st.shaft_n } else { f64::NAN });
    let m_nm = cv(computed, "bendingNm").unwrap_or(st.shaft_m);
    let d_min = cv(computed, "dMinMm");
    let d_sel = cv(computed, "dMm").or_else(|| st.shaft_use_d.then_some(st.shaft_d));
    let d_text = match (d_sel, d_min) {
        (Some(d), _) => format!("d = {} mm", fnum(d, 1)),
        (None, Some(dm)) => format!("d = {} mm (min)", fnum(dm, 2)),
        _ => "d = — mm".to_string(),
    };
    // Placed below the shaft so it stays clear of the right-aligned P and N lines above it.
    dg.dim_v(54.0, 90.0, 256.0, &d_text, [256.0, 95.0], egui::Align2::CENTER_TOP);
    dg.label([6.0, 14.0], egui::Align2::LEFT_CENTER, format!("T = {} N·m", fnum(t_nm, 1)), true);
    dg.label([150.0, 14.0], egui::Align2::CENTER_CENTER, format!("M = {} N·m", fnum(m_nm, 1)), true);
    dg.label([294.0, 11.0], egui::Align2::RIGHT_CENTER, format!("P = {} kW", fnum(st.shaft_p, 2)), true);
    dg.label([294.0, 33.0], egui::Align2::RIGHT_CENTER, format!("N = {} rpm", fnum(st.shaft_n, 0)), true);
    if let Some(dm) = d_min {
        dg.label([6.0, 112.0], egui::Align2::LEFT_CENTER, format!("d_min = {} mm", fnum(dm, 2)), false);
    }
    dg
}

/// 3 · Parallel key — shaft cross-section with the keyway and the key, plus the key side view.
fn key_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let size = cs(computed, "keySize").map_or_else(|| st.key_size.clone(), str::to_string);
    let mut parts = size.split(['×', 'x', 'X', '*']);
    let b_in = parts.next().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let h_in = parts.next().and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let b = cv(computed, "b").unwrap_or(b_in);
    let h = cv(computed, "h").unwrap_or(h_in);
    let length = cv(computed, "length").unwrap_or(st.key_l);

    // Shaft cross-section: a circle with the keyway slot at the top.
    let c = [62.0_f32, 66.0_f32];
    let r = 36.0_f32;
    let hw = (diag_clamp(b, 2.0, 30.0) / 12.0 * 10.0).clamp(5.0, 13.0);
    let depth = (diag_clamp(h, 2.0, 30.0) / 8.0 * 13.0).clamp(8.0, 18.0);
    let half_ang = (hw / r).clamp(0.05, 0.9).asin();
    let top_y = c[1] - (r * r - hw * hw).max(1.0).sqrt();
    let slot_y = top_y + depth;
    let t_left = -FRAC_PI_2 - half_ang;
    let t_right = -FRAC_PI_2 + half_ang;
    let steps = 32;
    let mut outline: Vec<[f32; 2]> = (0..=steps)
        .map(|i| {
            let t = t_left + (t_right - TAU - t_left) * i as f32 / steps as f32;
            [c[0] + r * t.cos(), c[1] + r * t.sin()]
        })
        .collect();
    outline.push([c[0] + hw, slot_y]);
    outline.push([c[0] - hw, slot_y]);
    dg.path(outline, true, DiagStroke::Outline);
    // The key sits in the keyway and projects above the shaft surface.
    let key_top = top_y - 12.0;
    dg.path(vec![[c[0] - hw, key_top], [c[0] + hw, key_top], [c[0] + hw, slot_y], [c[0] - hw, slot_y]], true, DiagStroke::Outline);
    dg.line([c[0], 10.0], [c[0], 106.0], DiagStroke::Center);
    dg.line([12.0, c[1]], [104.0, c[1]], DiagStroke::Center);
    // Diameter dimension across the section at 45°.
    let k = r * FRAC_1_SQRT_2;
    dg.arrow([c[0], c[1]], [c[0] - k, c[1] + k], DiagStroke::Dim);
    dg.arrow([c[0], c[1]], [c[0] + k, c[1] - k], DiagStroke::Dim);
    dg.label([c[0], 16.0], egui::Align2::CENTER_BOTTOM, format!("b×h = {}×{}", fnum(b, 1), fnum(h, 1)), true);
    dg.label([c[0], 110.0], egui::Align2::CENTER_TOP, format!("d = {} mm", fnum(st.key_d, 1)), true);

    // Key side view between the shaft (top) and hub (bottom) surfaces.
    dg.line([112.0, 44.0], [278.0, 44.0], DiagStroke::Thin);
    dg.line([112.0, 84.0], [278.0, 84.0], DiagStroke::Thin);
    dg.path(vec![[120.0, 54.0], [270.0, 54.0], [270.0, 74.0], [120.0, 74.0]], true, DiagStroke::Outline);
    dg.line([106.0, 64.0], [284.0, 64.0], DiagStroke::Center);
    dg.line([120.0, 74.0], [120.0, 104.0], DiagStroke::Dim);
    dg.line([270.0, 74.0], [270.0, 104.0], DiagStroke::Dim);
    dg.dim_h(120.0, 270.0, 100.0, &format!("L = {} mm", fnum(length, 1)), 3.0);
    dg.label([294.0, 14.0], egui::Align2::RIGHT_CENTER, format!("T = {} N·m", fnum(st.key_t, 1)), true);
    dg
}

/// 4 · Bearing — section rings with the balls, radial/axial load arrows and the rating data.
fn bearing_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let c = [62.0_f32, 68.0_f32];
    dg.line([c[0], 16.0], [c[0], 120.0], DiagStroke::Center);
    dg.line([10.0, c[1]], [114.0, c[1]], DiagStroke::Center);
    dg.circle(c, 44.0, DiagStroke::Outline);
    dg.circle(c, 38.0, DiagStroke::Thin);
    dg.circle(c, 27.0, DiagStroke::Thin);
    dg.circle(c, 15.0, DiagStroke::Outline);
    for i in 0..8 {
        let t = TAU * i as f32 / 8.0 + FRAC_PI_8;
        dg.circle([c[0] + 32.5 * t.cos(), c[1] + 32.5 * t.sin()], 5.2, DiagStroke::Outline);
    }
    dg.arrow([c[0], 6.0], [c[0], 22.0], DiagStroke::Load);
    dg.arrow([4.0, c[1]], [18.0, c[1]], DiagStroke::Load);
    dg.label([c[0] + 6.0, 11.0], egui::Align2::LEFT_CENTER, "Fr", false);
    dg.label([5.0, c[1] - 12.0], egui::Align2::LEFT_CENTER, "Fa", false);

    let name = st.bearing.trim().to_ascii_uppercase();
    let c_dyn = cv(computed, "C").unwrap_or(st.bearing_c);
    let c0 = cv(computed, "C0").unwrap_or(st.bearing_c0);
    let fr = cv(computed, "Fr").unwrap_or(st.bearing_fr);
    let fa = cv(computed, "Fa").unwrap_or(st.bearing_fa);
    let x = 126.0;
    // 21-unit column pitch: room for taller Windows line metrics without nudging into a neighbour.
    dg.label([x, 10.0], egui::Align2::LEFT_CENTER, name, true);
    dg.label([x, 31.0], egui::Align2::LEFT_CENTER, format!("C = {} kN", fnum(c_dyn, 2)), true);
    dg.label([x, 52.0], egui::Align2::LEFT_CENTER, format!("C0 = {} kN", fnum(c0, 2)), true);
    dg.label([x, 73.0], egui::Align2::LEFT_CENTER, format!("Fr = {} kN", fnum(fr, 2)), true);
    dg.label([x, 94.0], egui::Align2::LEFT_CENTER, format!("Fa = {} kN", fnum(fa, 2)), true);
    if let Some(l) = cv(computed, "L10h") {
        dg.label([x, 115.0], egui::Align2::LEFT_CENTER, format!("L10h = {} h", fnum(l, 0)), true);
    }
    dg
}

/// 5 · Spur gear — two meshing pitch circles with the tooth counts, diameters and centre distance.
fn gear_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let m = cv(computed, "m").unwrap_or(st.gear_m);
    let z1 = cv(computed, "z1").map(|v| v.round()).unwrap_or(f64::from(st.gear_z1));
    let z2 = cv(computed, "z2").map(|v| v.round()).unwrap_or(f64::from(st.gear_z2));
    let (z1c, z2c) = (z1.clamp(2.0, 400.0), z2.clamp(2.0, 400.0));
    let total = z1c + z2c;
    let mut r1 = (72.0 * z1c / total).clamp(9.0, 54.0);
    let mut r2 = (72.0 * z2c / total).clamp(9.0, 58.0);
    if r1 + r2 > 72.0 {
        let k = 72.0 / (r1 + r2);
        r1 *= k;
        r2 *= k;
    }
    let (r1, r2) = (r1 as f32, r2 as f32);
    let cy = 62.0_f32;
    let cx1 = 16.0 + r1;
    let cx2 = cx1 + r1 + r2;
    let m_vis = (r1 / z1c as f32).min(r2 / z2c as f32).clamp(0.6, 2.5);
    dg.circle([cx1, cy], r1, DiagStroke::Outline);
    dg.circle([cx2, cy], r2, DiagStroke::Outline);
    dg.circle([cx1, cy], r1 + m_vis, DiagStroke::Thin);
    dg.circle([cx2, cy], r2 + m_vis, DiagStroke::Thin);
    dg.line([cx1 - r1 - 5.0, cy], [cx2 + r2 + 5.0, cy], DiagStroke::Center);
    dg.line([cx1, cy - r1 - m_vis - 4.0], [cx1, 128.0], DiagStroke::Center);
    dg.line([cx2, cy - r2 - m_vis - 4.0], [cx2, 128.0], DiagStroke::Center);

    let d1 = cv(computed, "d1").unwrap_or(m * z1);
    let d2 = cv(computed, "d2").unwrap_or(m * z2);
    let a = cv(computed, "centerDistance").unwrap_or(m * (z1 + z2) / 2.0);
    dg.dim_h(cx1, cx2, 125.0, &format!("a = {} mm", fnum(a, 2)), -3.0);
    let x = 190.0;
    // 21-unit column pitch (the former 16~18 units let taller Windows fonts nudge `d1` onto `d2`).
    dg.label([x, 10.0], egui::Align2::LEFT_CENTER, format!("m = {}", fnum(m, 2)), true);
    dg.label([x, 31.0], egui::Align2::LEFT_CENTER, format!("z1 = {}", fnum(z1, 0)), true);
    dg.label([x, 52.0], egui::Align2::LEFT_CENTER, format!("z2 = {}", fnum(z2, 0)), true);
    dg.label([x, 73.0], egui::Align2::LEFT_CENTER, format!("d1 = {} mm", fnum(d1, 1)), true);
    dg.label([x, 94.0], egui::Align2::LEFT_CENTER, format!("d2 = {} mm", fnum(d2, 1)), true);
    dg.label([x, 115.0], egui::Align2::LEFT_CENTER, format!("b = {} mm", fnum(st.gear_b, 1)), true);
    dg
}

/// 6 · V-belt — two pulleys wrapped by the belt with the diameters, speed and centre distance.
fn vbelt_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let d1 = cv(computed, "D1").unwrap_or(st.vb_d1);
    let d2 = cv(computed, "D2").unwrap_or(st.vb_d2);
    let c_val = cv(computed, "C").unwrap_or(st.vb_c);
    let l_val = cv(computed, "L").unwrap_or(st.vb_l);
    let ratio = if d1 > 0.0 && d2 > 0.0 { (d2 / d1).clamp(0.4, 2.4) } else { 2.0 };
    let r1 = 17.0_f32;
    let r2 = (r1 * ratio as f32).clamp(8.0, 38.0);
    let cy = 48.0_f32;
    let c_vis = 50.0 + r1 + r2;
    let span = c_vis + r1 + r2;
    let left = 16.0 + (228.0 - span).max(0.0) * 0.5;
    let cx1 = left + r1;
    let cx2 = cx1 + c_vis;

    // Common external tangents: the normal at both tangent points has x = −(r2−r1)/C.
    let s = ((r2 - r1) / c_vis).clamp(-0.95, 0.95);
    let cc = (1.0 - s * s).sqrt();
    let n_up = [-s, -cc];
    let n_lo = [-s, cc];
    let p1t = [cx1 + r1 * n_up[0], cy + r1 * n_up[1]];
    let p2t = [cx2 + r2 * n_up[0], cy + r2 * n_up[1]];
    let p1b = [cx1 + r1 * n_lo[0], cy + r1 * n_lo[1]];
    let p2b = [cx2 + r2 * n_lo[0], cy + r2 * n_lo[1]];
    dg.circle([cx1, cy], r1, DiagStroke::Outline);
    dg.circle([cx2, cy], r2, DiagStroke::Outline);
    dg.line(p1t, p2t, DiagStroke::Outline);
    dg.line(p2b, p1b, DiagStroke::Outline);
    let a_lo = n_lo[1].atan2(n_lo[0]);
    let mut a_up = n_up[1].atan2(n_up[0]);
    if a_up < a_lo {
        a_up += TAU;
    }
    dg.arc([cx1, cy], r1, a_lo, a_up, DiagStroke::Outline);
    dg.arc([cx2, cy], r2, a_up, a_lo + TAU, DiagStroke::Outline);
    dg.line([cx1, cy - r1 - 8.0], [cx1, 124.0], DiagStroke::Center);
    dg.line([cx2, cy - r2 - 8.0], [cx2, 124.0], DiagStroke::Center);
    dg.line([cx1 - r1 - 8.0, cy], [cx2 + r2 + 8.0, cy], DiagStroke::Center);

    dg.label([8.0, 12.0], egui::Align2::LEFT_CENTER, format!("N1 = {} rpm", fnum(st.vb_n1, 0)), true);
    dg.label([292.0, 12.0], egui::Align2::RIGHT_CENTER, format!("L = {} mm", fnum(l_val, 1)), true);
    dg.label([cx1, cy + r1 + 6.0], egui::Align2::CENTER_TOP, format!("D1 = {} mm", fnum(d1, 1)), true);
    dg.label([cx2, cy + r2 + 6.0], egui::Align2::CENTER_TOP, format!("D2 = {} mm", fnum(d2, 1)), true);
    dg.dim_h(cx1, cx2, 112.0, &format!("C = {} mm", fnum(c_val, 1)), 2.0);
    dg
}

/// 8 · 덕트·풍량 — 직관의 원형/사각 외곽과 중심선 위에 흐름 화살표, 입력 크기·유속·압력손실·적정 범위.
fn duct_diagram(st: &State, computed: &Result<CalcResult, String>) -> Diagram {
    let mut dg = Diagram::default();
    let v = cv(computed, "velocity").unwrap_or(f64::NAN);
    let dp = cv(computed, "totalLossMmAq").unwrap_or(f64::NAN);
    let re = cv(computed, "reynolds").unwrap_or(f64::NAN);
    let vmin = cv(computed, "vMin").or_else(|| duct_dust_class(&st.duct_dust).map(|d| d.v_min)).unwrap_or(f64::NAN);
    let vmax = cv(computed, "vMax").or_else(|| duct_dust_class(&st.duct_dust).map(|d| d.v_max)).unwrap_or(f64::NAN);
    let cy = 66.0_f32;
    let hh = 20.0_f32;
    let x0 = 34.0_f32;
    let x1 = 266.0_f32;
    // 덕트 외곽 2줄, 양단, 중심선, 흐름 화살표.
    dg.line([x0, cy - hh], [x1, cy - hh], DiagStroke::Outline);
    dg.line([x0, cy + hh], [x1, cy + hh], DiagStroke::Outline);
    dg.line([x0, cy - hh], [x0, cy + hh], DiagStroke::Thin);
    dg.line([x1, cy - hh], [x1, cy + hh], DiagStroke::Thin);
    dg.line([x0 - 10.0, cy], [x1 + 10.0, cy], DiagStroke::Center);
    dg.arrow([x0 + 30.0, cy], [x0 + 86.0, cy], DiagStroke::Load);
    let q_unit = if st.duct_flow_normal { "Nm³/min" } else { "Am³/min" };
    let size_text = match st.duct_shape {
        DuctShape::Circle => format!("D = {} mm", fnum(st.duct_d, 0)),
        DuctShape::Rect => format!("W×H = {}×{} mm", fnum(st.duct_w, 0), fnum(st.duct_h, 0)),
    };
    dg.label([8.0, 13.0], egui::Align2::LEFT_CENTER, format!("Q = {} {q_unit}", fnum(st.duct_q, 1)), true);
    dg.label([292.0, 13.0], egui::Align2::RIGHT_CENTER, format!("ΔP = {} mmAq", fnum(dp, 2)), true);
    dg.label([150.0, 38.0], egui::Align2::CENTER_BOTTOM, format!("v = {} m/s", fnum(v, 2)), true);
    dg.label([8.0, 102.0], egui::Align2::LEFT_CENTER, size_text, true);
    dg.label([292.0, 102.0], egui::Align2::RIGHT_CENTER, format!("{}~{} m/s", fnum(vmin, 1), fnum(vmax, 1)), true);
    dg.label([150.0, 118.0], egui::Align2::CENTER_CENTER, format!("Re = {}", fnum(re, 0)), true);
    dg
}

/// Design-space → screen mapping and the theme strokes of one painted diagram.
struct DiagPaint {
    origin: egui::Pos2,
    scale: f32,
}

impl DiagPaint {
    fn map(&self, p: [f32; 2]) -> egui::Pos2 {
        egui::pos2(self.origin.x + p[0] * self.scale, self.origin.y + p[1] * self.scale)
    }

    fn stroke(&self, vis: &egui::Visuals, kind: DiagStroke) -> egui::Stroke {
        match kind {
            DiagStroke::Outline => egui::Stroke::new((1.6 * self.scale).clamp(1.2, 2.0), vis.text_color()),
            DiagStroke::Thin => egui::Stroke::new(1.0, vis.weak_text_color()),
            DiagStroke::Center => egui::Stroke::new(1.0, vis.warn_fg_color),
            DiagStroke::Dim => egui::Stroke::new(1.0, vis.hyperlink_color),
            DiagStroke::Load => egui::Stroke::new((1.8 * self.scale).clamp(1.4, 2.2), vis.error_fg_color),
        }
    }

    fn head_len(&self) -> f32 {
        6.5 * self.scale.clamp(0.75, 1.25)
    }

    fn head_half(&self) -> f32 {
        2.8 * self.scale.clamp(0.75, 1.25)
    }
}

fn paint_arrowhead(painter: &egui::Painter, from: egui::Pos2, tip: egui::Pos2, len: f32, half: f32, color: Color32) {
    let v = tip - from;
    let d = v.length();
    if !(d.is_finite() && d > 1e-3) {
        return;
    }
    let u = v / d;
    let n = egui::vec2(-u.y, u.x);
    painter.add(egui::Shape::convex_polygon(vec![tip, tip - u * len + n * half, tip - u * len - n * half], color, egui::Stroke::NONE));
}

fn paint_diagram_geometry(painter: &egui::Painter, items: &[DiagItem], paint: &DiagPaint, vis: &egui::Visuals) {
    for item in items {
        match item {
            DiagItem::Path { pts, closed, kind } => {
                let mut screen: Vec<egui::Pos2> = pts.iter().map(|p| paint.map(*p)).collect();
                if *closed && !screen.is_empty() {
                    screen.push(screen[0]);
                }
                let stroke = paint.stroke(vis, *kind);
                if *kind == DiagStroke::Center {
                    painter.extend(egui::Shape::dashed_line(&screen, stroke, 6.0, 3.0));
                } else {
                    painter.add(egui::Shape::line(screen, stroke));
                }
            }
            DiagItem::Arrow { from, to, kind } | DiagItem::Head { from, tip: to, kind } => {
                let a = paint.map(*from);
                let b = paint.map(*to);
                let stroke = paint.stroke(vis, *kind);
                painter.line_segment([a, b], stroke);
                paint_arrowhead(painter, a, b, paint.head_len(), paint.head_half(), stroke.color);
            }
            DiagItem::Label { .. } => {}
        }
    }
}

/// Shift `r` (a label rectangle) so it stays inside `rect` with a 2 px margin.
fn keep_label_inside(rect: egui::Rect, r: egui::Rect) -> egui::Rect {
    let mut r = r;
    if r.left() < rect.left() + 2.0 {
        r = r.translate(egui::vec2(rect.left() + 2.0 - r.left(), 0.0));
    }
    if r.right() > rect.right() - 2.0 {
        r = r.translate(egui::vec2(rect.right() - 2.0 - r.right(), 0.0));
    }
    if r.top() < rect.top() + 2.0 {
        r = r.translate(egui::vec2(0.0, rect.top() + 2.0 - r.top()));
    }
    if r.bottom() > rect.bottom() - 2.0 {
        r = r.translate(egui::vec2(0.0, rect.bottom() - 2.0 - r.bottom()));
    }
    r
}

fn paint_diagram_labels(painter: &egui::Painter, rect: egui::Rect, items: &[DiagItem], paint: &DiagPaint, vis: &egui::Visuals) {
    let bg = vis.extreme_bg_color;
    let mut placed: Vec<egui::Rect> = Vec::new();
    for item in items {
        let DiagItem::Label { at, align, text, value } = item else { continue };
        let color = if *value { vis.text_color() } else { vis.weak_text_color() };
        let galley = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(DIAG_LABEL_PX), color);
        let size = galley.size();
        let anchor = paint.map(*at);
        let mut chosen = keep_label_inside(rect, align.anchor_size(anchor, size));
        for (dx, dy) in DIAG_NUDGES {
            let candidate = keep_label_inside(rect, align.anchor_size(anchor + egui::vec2(dx, dy), size));
            if !placed.iter().any(|p| p.expand(1.0).intersects(candidate)) {
                chosen = candidate;
                break;
            }
        }
        placed.push(chosen);
        painter.rect_filled(chosen.expand(1.0), 2.0, bg);
        painter.galley(chosen.min, galley, color);
    }
}

/// Paint the reference schematic of the active tab above the input rows: a box as wide as the
/// palette and [`DIAG_H`] tall. The design-space drawing is fitted uniformly and centred, and
/// clipped to the box, so nothing spills out in the narrow right dock.
fn draw_reference_diagram(ui: &mut egui::Ui, st: &State, computed: &Result<CalcResult, String>) {
    let vis = ui.visuals().clone();
    let diagram = reference_diagram(st, computed);
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, DIAG_H), egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 4.0, vis.extreme_bg_color);
    painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);

    let scale = ((rect.width() - 8.0) / DIAG_W).min((rect.height() - 8.0) / DIAG_H).clamp(0.2, 4.0);
    let origin = egui::pos2(rect.center().x - DIAG_W * scale * 0.5, rect.center().y - DIAG_H * scale * 0.5);
    let paint = DiagPaint { origin, scale };
    paint_diagram_geometry(&painter, &diagram.items, &paint, &vis);
    paint_diagram_labels(&painter, rect, &diagram.items, &paint, &vis);
}

fn draw_result(ui: &mut egui::Ui, computed: &Result<CalcResult, String>) {
    let t = Tokens::get();
    match computed {
        Err(e) => {
            egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(egui::Margin::same(8)).show(
                ui,
                |ui| {
                    ui.label(RichText::new(e.as_str()).color(t.warn));
                },
            );
        }
        Ok(res) => {
            // Verdict badge + checks.
            let c = verdict_color(res.verdict);
            let fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 26);
            egui::Frame::NONE.fill(fill).stroke(Stroke::new(1.0, c)).corner_radius(4.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!(" {} ", res.verdict.label())).strong().color(Color32::WHITE).background_color(c));
                    for ch in &res.checks {
                        let cc = verdict_color(ch.verdict);
                        ui.label(RichText::new(format!("{}: {}", ch.label, ch.message)).color(cc));
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new(res.title.as_str()).strong().color(t.text));
            ui.label(RichText::new(res.subtitle.as_str()).weak().small());
            ui.add_space(4.0);
            egui::Grid::new("ks_calc_results_grid").num_columns(2).striped(true).spacing(vec2(8.0, 2.0)).show(ui, |ui| {
                for r in &res.results {
                    ui.label(RichText::new(r.label.as_str()).color(t.text));
                    let wide = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(wide, 18.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(r.text()).strong().color(t.text));
                    });
                    ui.end_row();
                }
            });
        }
    }
}

/// Fill one recommendation's `(param key, new value)` changes into the palette inputs of the
/// active tab. Returns `true` when at least one field changed.
fn apply_changes(st: &mut State, changes: &[(String, Value)]) -> bool {
    let mut touched = false;
    for (key, value) in changes {
        touched |= match st.tab {
            CalcTab::Bolt => apply_bolt_change(st, key, value),
            CalcTab::Shaft => apply_shaft_change(st, key, value),
            CalcTab::Key => apply_key_change(st, key, value),
            CalcTab::Bearing => apply_bearing_change(st, key, value),
            CalcTab::Gear => apply_gear_change(st, key, value),
            CalcTab::Vbelt => apply_vbelt_change(st, key, value),
            CalcTab::Spring => apply_spring_change(st, key, value),
            CalcTab::Duct => apply_duct_change(st, key, value),
        };
    }
    if touched {
        st.error = None;
    }
    touched
}

/// Apply a JSON number change when it is a finite number.
fn with_number(value: &Value, set: impl FnOnce(f64)) -> bool {
    match value.as_f64().filter(|v| v.is_finite()) {
        Some(v) => {
            set(v);
            true
        }
        None => false,
    }
}

/// Bolt: `grade` and `size`.
fn apply_bolt_change(st: &mut State, key: &str, value: &Value) -> bool {
    match (key, value.as_str()) {
        ("grade", Some(v)) => {
            st.bolt_grade = v.to_string();
            true
        }
        ("size", Some(v)) => {
            st.bolt_size = v.to_string();
            true
        }
        _ => false,
    }
}

/// Shaft: `d`, `material` (also sets its τa) and `tauA`.
fn apply_shaft_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "d" => with_number(value, |v| {
            st.shaft_d = v;
            st.shaft_use_d = true;
        }),
        "material" => match value.as_str() {
            Some(v) => {
                st.shaft_material = v.to_string();
                if let Some(m) = SHAFT_MATERIALS.iter().find(|m| m.key.eq_ignore_ascii_case(v)) {
                    st.shaft_tau = m.tau_a;
                }
                true
            }
            None => false,
        },
        "tauA" => with_number(value, |v| st.shaft_tau = v),
        _ => false,
    }
}

/// Key: `size`, `d` (shaft diameter), `L` (key length), `tauA` and `sigmaA`.
fn apply_key_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "size" => match value.as_str() {
            Some(v) => {
                st.key_size = v.to_string();
                st.key_auto = false;
                true
            }
            None => false,
        },
        "d" => with_number(value, |v| {
            st.key_d = v;
            st.sync_key_auto();
        }),
        "L" => with_number(value, |v| st.key_l = v),
        "tauA" => with_number(value, |v| st.key_tau = v),
        "sigmaA" => with_number(value, |v| st.key_sigma = v),
        _ => false,
    }
}

/// Bearing: `bearing`, `C` and `C0`.
fn apply_bearing_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "bearing" => match value.as_str() {
            Some(v) => {
                st.bearing = v.to_string();
                true
            }
            None => false,
        },
        "C" => with_number(value, |v| st.bearing_c = v),
        "C0" => with_number(value, |v| st.bearing_c0 = v),
        _ => false,
    }
}

/// Gear: `m`, `b`, `material` (also sets its σa) and `sigmaA`.
fn apply_gear_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "m" => with_number(value, |v| st.gear_m = v),
        "b" => with_number(value, |v| st.gear_b = v),
        "material" => match value.as_str() {
            Some(v) => {
                st.gear_material = v.to_string();
                if let Some((_, _, sa)) = GEAR_MATERIALS.iter().find(|(k, _, _)| *k == v) {
                    st.gear_sigma = *sa;
                }
                true
            }
            None => false,
        },
        "sigmaA" => with_number(value, |v| st.gear_sigma = v),
        _ => false,
    }
}

/// V-belt: `section`, `D1`, `D2`, `N1`, `C` (center distance) and `L` (belt length).
fn apply_vbelt_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "section" => match value.as_str() {
            Some(v) => {
                st.vb_section = v.to_string();
                true
            }
            None => false,
        },
        "D1" => with_number(value, |v| st.vb_d1 = v),
        "D2" => with_number(value, |v| st.vb_d2 = v),
        "N1" => with_number(value, |v| st.vb_n1 = v),
        "C" => with_number(value, |v| {
            st.vb_c = v;
            st.vb_solve_l = false;
        }),
        "L" => with_number(value, |v| {
            st.vb_l = v;
            st.vb_solve_l = true;
        }),
        _ => false,
    }
}

/// Spring: `material`, `E`, `d`, `D` and `Na`.
fn apply_spring_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "material" => match value.as_str() {
            Some(v) => {
                if st.spring_kind == SpringKind::Torsion
                    && let Some(e) = spring_torsion_e_for_key(v)
                {
                    st.spring_e = e;
                }
                st.spring_material = v.to_string();
                true
            }
            None => false,
        },
        "E" => with_number(value, |v| st.spring_e = v),
        "d" => with_number(value, |v| st.spring_d = v),
        "D" => with_number(value, |v| st.spring_dm = v),
        "Na" => with_number(value, |v| st.spring_na = v),
        _ => false,
    }
}

/// Duct: `D`, `W`, `H`, `vTarget`, `Q`, `T`, `L`, `zeta`, `epsilon`, `dust`, `material`, `shape`, `flowMode`.
fn apply_duct_change(st: &mut State, key: &str, value: &Value) -> bool {
    match key {
        "D" => with_number(value, |v| st.duct_d = v),
        "W" => with_number(value, |v| st.duct_w = v),
        "H" => with_number(value, |v| st.duct_h = v),
        "vTarget" => with_number(value, |v| st.duct_v_target = v),
        "Q" => with_number(value, |v| st.duct_q = v),
        "T" => with_number(value, |v| st.duct_t = v),
        "L" => with_number(value, |v| st.duct_length = v),
        "zeta" => with_number(value, |v| st.duct_zeta = v),
        "epsilon" => with_number(value, |v| st.duct_eps = v),
        "dust" | "dustClass" => match value.as_str().and_then(duct_dust_class) {
            Some(d) => {
                st.duct_dust = d.key.to_string();
                true
            }
            None => false,
        },
        "material" | "roughness" => match value.as_str().and_then(duct_roughness) {
            Some(r) => {
                st.duct_roughness_key = r.key.to_string();
                st.duct_eps = r.eps_mm;
                true
            }
            None => false,
        },
        "shape" => match value.as_str().and_then(DuctShape::from_key) {
            Some(s) => {
                st.duct_shape = s;
                true
            }
            None => false,
        },
        "flowMode" => match value.as_str() {
            Some("n2a") => {
                st.duct_flow_normal = true;
                true
            }
            Some("a2n") => {
                st.duct_flow_normal = false;
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// Draw the `추천 사양` card under an NG result: up to two verified OK fixes with their
/// recomputed numbers and an `Apply` button each. Returns the changes of the pressed row so the
/// caller fills them into the inputs above (the next frame turns red NG into green OK).
fn draw_recommendations(ui: &mut egui::Ui, recs: &[CalcRecommendation]) -> Option<Vec<(String, Value)>> {
    let t = Tokens::get();
    let mut picked = None;
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(ACTIVE_BLUE.r(), ACTIVE_BLUE.g(), ACTIVE_BLUE.b(), 22))
        .stroke(Stroke::new(1.0, ACTIVE_BLUE))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::t("Recommended spec (fix NG)")).strong().color(t.text));
            if recs.is_empty() {
                ui.label(RichText::new(crate::i18n::t("No recommendation found for these inputs")).color(t.text));
                return;
            }
            for rec in recs {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(rec.title.as_str()).strong().color(t.text));
                    if !rec.changes.is_empty() {
                        let btn =
                            egui::Button::new(RichText::new(crate::i18n::t("Apply")).color(Color32::WHITE)).fill(ACTIVE_BLUE).stroke(Stroke::NONE);
                        if ui.add(btn).on_hover_text(crate::i18n::t("Fill this recommended value into the input box")).clicked() {
                            picked = Some(rec.changes.clone());
                        }
                    }
                });
                ui.label(RichText::new(rec.detail.as_str()).small().color(verdict_color(Verdict::Ok)));
            }
        });
    picked
}

/// Plain-language guide of one tab (middle-school level): when to use it, what the input boxes mean
/// and how to read the coloured verdict. Every string is an i18n source key.
struct TabHelp {
    uses: &'static str,
    inputs: &'static [(&'static str, &'static str)],
    result: &'static str,
    /// Plain-language tips under "재질·등급 고르는 법": which material/grade to pick and what to do on Warn/NG.
    materials: &'static [&'static str],
}

fn tab_help(tab: CalcTab) -> TabHelp {
    match tab {
        CalcTab::Bolt => TabHelp {
            uses: "A bolt is like a very stiff spring: when you tighten it, it pulls the parts together. This tab tells you how hard the bolt is pulled and whether it breaks.",
            inputs: &[
                ("Bolt size (M3~M36)", "M12 means the thread is 12 mm across, like a ruler."),
                (
                    "Property class (4.8~12.9, A2-70, A4-80)",
                    "How strong the bolt steel is. 8.8 holds 640 MPa up to M16 and 660 MPa above M16; 12.9 holds 1080 MPa. A2-70 and A4-80 are stainless (450 and 600 MPa, reference values).",
                ),
                ("Friction coefficient K", "How slippery the thread and the contact face are. About 0.20 dry, 0.12 with oil."),
                (
                    "Tightening torque T / Preload F",
                    "T is the turning force on the wrench (N·m). F is the pulling force the bolt makes (kN). Type one of them.",
                ),
                (
                    "Shear load V / Shear planes",
                    "V is a sideways push that tries to cut the bolt (kN). Planes is how many cut faces share that push; a normal joint has 1.",
                ),
            ],
            result: "Green OK: the bolt has at least 1.2 times the strength it needs. Amber: it is close to the limit. Red NG: the bolt stretches or shears, so pick a bigger size or a higher class (8.8 to 10.9).",
            materials: &[
                "Read the marking on the bolt head: 4.8 ordinary steel, 8.8 general machine bolt, 10.9 high strength, 12.9 extra high strength, A2-70 stainless 304, A4-80 stainless 316.",
                "K is the friction of the thread: about 0.20 dry and 0.12 with oil — press Dry or Lubricated to fill it in.",
                "Choose stainless (A2-70, A4-80) for outdoors, water or food areas; it is weaker than a 10.9 steel bolt. An 8.8 bolt above M16 is recalculated automatically with Re 660 MPa and Rm 830 MPa (ISO 898-1).",
                "If the result is Amber or Red, go one size larger first (M12 to M16) or one grade higher, then check the shear load V.",
                "The stainless values (Re 450/600 MPa, Rm 700/800 MPa) are ISO 3506-1 minimums for M20 and below — reference values; check the maker's catalog.",
            ],
        },
        CalcTab::Shaft => TabHelp {
            uses: "A shaft is the turning rod that carries power from a motor to a machine. This tab works out how thick the shaft must be so it does not twist or bend.",
            inputs: &[
                ("Power P / Speed N", "P is how much power the shaft carries (kW). N is how fast it turns, in turns per minute (rpm)."),
                ("Bending moment M", "How hard a sideways load tries to bend the shaft (N·m). Leave 0 when the shaft only turns."),
                ("Shaft material / τa", "The steel the shaft is made of. τa is the stress it may take (MPa); choosing the material fills it in."),
                ("Chosen shaft diameter d", "The thickness you want to use (mm). Tick the box to compare it with the smallest size the shaft needs."),
            ],
            result: "Green: your chosen d stays under the allowed stress with a 1.2 safety margin. Red: the stress τ is over τa, so use at least the minimum diameter d_min shown.",
            materials: &[
                "SM45C is ordinary machine steel, SCM440 is for heavy loads, and SUS304 or SUS316 resists rust.",
                "Pick the (반복) preset when the load repeats or changes; use the (정하중) preset for a steady load.",
                "SUS316 and SS400 (반복) are conservative reference values — check the maker's catalog. If the result is Amber or Red, make the shaft thicker or pick a stronger steel.",
            ],
        },
        CalcTab::Key => TabHelp {
            uses: "A parallel key is a small steel block put into a groove between the shaft and the wheel on it, so both turn together. This tab checks whether the key is long and thick enough for the torque.",
            inputs: &[
                (
                    "Torque T / Shaft diameter d",
                    "T is the turning force the shaft carries (N·m). d is the shaft thickness (mm); the key size is picked from a table by d.",
                ),
                ("Key size (b×h)", "The width b and height h of the key in mm."),
                ("Key length L", "How far the key runs along the shaft (mm). It has to reach the calculated minimum L_min."),
                (
                    "Allowable stresses τa, σa",
                    "τa is how much cutting the key may take and σa how much squeezing (MPa). Press a material button or type your own.",
                ),
            ],
            result: "Three green lines mean the key passes cutting, squeezing and length. If one is red, make the key longer L first; if it still fails, use the next larger key section for d.",
            materials: &[
                "S45C and SS400 are the usual key steels. SUS304 is for stainless parts — reference values; check the maker's catalog.",
                "If the hub (the wheel on the shaft) is cast iron or aluminum, lower the bearing stress σa — they are much softer than steel.",
                "If the result is Amber or Red, make the key longer L first, then use the next larger key size for d.",
            ],
        },
        CalcTab::Bearing => TabHelp {
            uses: "A ball bearing lets a shaft spin inside a ring of steel balls. This tab predicts how many hours it can turn before 1 bearing in 10 starts to fail (that is L10h).",
            inputs: &[
                ("Bearing designation (6000~6310)", "The number written on the bearing, such as 6204."),
                (
                    "Basic dynamic rating C / static rating C0",
                    "How much load the bearing can carry while turning (C) and while standing still (C0), in kN. Choosing the number fills them from the table.",
                ),
                ("Radial load Fr / Axial load Fa", "Fr pushes the bearing from the side, Fa pushes along the shaft (kN)."),
                ("Load factor fd", "An extra number for bumps and shaking: about 1.0 for quiet running, 1.2 to 1.5 for normal machines."),
                ("Speed N / Target life", "N is how fast the shaft turns (rpm). Target life is the hours you want the bearing to last."),
            ],
            result: "Green: L10h is longer than your target life. Amber: it reaches 80% to 100% of the target. Red: it is shorter, so pick a bearing with a bigger C, lighten the load or turn slower.",
            materials: &[
                "A bearing is picked by its number, not by material: the maker's catalog gives C and C0.",
                "If the result is Amber or Red, choose a bigger bearing number (6204 to 6206), or type the maker's C and C0 directly.",
            ],
        },
        CalcTab::Gear => TabHelp {
            uses: "Two gears that touch pass turning force from one shaft to the next. The small one is the pinion (z1) and the big one is the gear (z2). This tab works out their sizes and checks whether the teeth break.",
            inputs: &[
                ("Module m", "The size of one tooth. A gear with z teeth has a pitch circle of m × z mm. 2 is a common module."),
                (
                    "Pinion teeth z1 / Gear teeth z2",
                    "How many teeth each gear has. z2 ÷ z1 is the gear ratio: how much slower and stronger the second shaft turns.",
                ),
                ("Pressure angle α", "How the tooth face leans. Standard gears use 20 degrees."),
                (
                    "Face width b / Torque T1",
                    "b is how wide the gear is (mm). T1 is the torque the pinion carries (N·m). Tick the box to check tooth strength.",
                ),
                ("Gear material / σa", "The gear steel and the bending stress its teeth may take (MPa)."),
            ],
            result: "Green: the teeth are 1.2 times stronger than the load needs. Red: the tooth stress σ is over the allowed σa, so make the gear wider (bigger b), use a larger module m or a stronger steel.",
            materials: &[
                "S45C is the usual gear steel, SCM440 is stronger, SUS304 is stainless, GC200 is cast iron, and MC nylon resin is for light, quiet gears.",
                "GC200 cast iron and MC nylon resin values are conservative references — check the gear maker's catalog.",
                "If the result is Amber or Red, make the gear wider (b), use a larger module m, or pick a stronger material.",
            ],
        },
        CalcTab::Vbelt => TabHelp {
            uses: "A V-belt is the rubber belt that carries power from a small pulley on the motor to a big pulley on the machine, like a bicycle chain. This tab works out the belt length and the distance between the pulleys.",
            inputs: &[
                (
                    "Belt section (M/A/B/C)",
                    "The thickness class of the belt: M is the smallest, then A, B and C. The class sets the smallest pulley you may use.",
                ),
                ("Pulley 1 / 2 pitch diameter D1 / D2", "The diameter of the small driving pulley (D1) and the big driven pulley (D2), in mm."),
                (
                    "Center distance C / Belt length L",
                    "The gap between the two pulley centers (C), or the length of the belt you have (L). Type one of them.",
                ),
                ("Pulley 1 speed N1", "How fast the driving pulley turns (rpm). The belt speed v and the speed of pulley 2 come from it."),
            ],
            result: "Green: the belt wraps the small pulley 120 degrees or more and runs at 25 m/s or less. Amber: the wrap is short, the speed is high or the pulley is small — move the pulleys apart or slow down. Red: the belt slips or runs over 30 m/s.",
            materials: &[
                "V-belts are rubber: M, A, B and C are sizes from small to large. Pick the section from the pulley maker's catalog.",
                "If the result is Amber or Red, move the pulleys farther apart, slow them down or use a bigger section.",
            ],
        },
        CalcTab::Spring => TabHelp {
            uses: "A spring stores energy when it is pushed, pulled or turned, then gives it back. This tab checks a coil spring: its spring rate, stress and safety factor.",
            inputs: &[
                ("Spring kind", "Pick compression (pushed, like a car suspension), tension (pulled) or torsion (turned, like a clothespin spring)."),
                (
                    "Spring material",
                    "The wire the spring is made of. Piano wire SWP-B is the usual choice, SUS304-WPB is stainless, PBW is phosphor bronze.",
                ),
                (
                    "Wire diameter d / Mean coil diameter D",
                    "d is the wire thickness (mm). D is the coil diameter through the middle (mm). D ÷ d is the spring index C.",
                ),
                ("Active turns Na", "How many coils really flex. Closed ends add about 2 end coils that do not flex; open ends add 1."),
                (
                    "Free length L0 / End form / Working deflection δ",
                    "L0 is the length with no load (mm). Closed and ground ends are flattened so the spring stands square. δ is how far it is pushed at work (mm).",
                ),
                (
                    "Initial tension Fi / Working angle θ",
                    "Tension springs start with a built-in pull Fi (N). Torsion springs are turned by an angle θ (degrees), and E is the wire stiffness (GPa).",
                ),
            ],
            result: "Green OK: the safety factor n is 1.2 or more and buckling L0/D is 4 or less. Amber: close to the limit, buckling risk or coils touching. Red NG: stress is over the allowable value, so use a thicker wire or a stronger material.",
            materials: &[
                "SWP-B piano wire is the standard spring steel; SUS304-WPB resists rust for wet or outdoor use; PBW phosphor bronze is for electrical or corrosion work.",
                "E values (steel 206, SUS 193, phosphor bronze 110 GPa) and allowable stresses (0.45·σb in shear, 0.50·σb in bending) are reference values — check the spring maker's catalog.",
                "Tension spring hooks bend and twist on top of the body stress, so check them separately. A compression spring with L0/D over 4 needs a rod or bore guide.",
                "If the result is Amber or Red, make the wire thicker, make the coil smaller or pick a stronger material. The detail button opens the full 1:1 SPRING drawing.",
            ],
        },
        CalcTab::Duct => TabHelp {
            uses: "A dust collector pulls dusty air through ducts. This tab corrects the air flow for temperature and pressure, checks the dust speed in the duct and adds up the pressure loss.",
            inputs: &[
                (
                    "Circular (ØD) / Rectangular (W×H)",
                    "Pick round (one inside diameter D) or rectangular (width W and height H). Corners add a little friction.",
                ),
                (
                    "Flow Q and direction (Nm³ → Am³ / Am³ → Nm³)",
                    "Nm³/min is air counted at 0 ℃ and 1 atm. 100 Nm³/min at 60 ℃ is about 122 Am³/min of real air in the duct.",
                ),
                (
                    "Gas temperature T / Gauge pressure Pg",
                    "T is the gas temperature (℃). Pg is the pressure above atmospheric (1 mmAq = 9.80665 Pa); absolute pressure is P0 + Pg.",
                ),
                (
                    "Standard reference state (0 ℃ Nm³ / 20 ℃)",
                    "0 ℃ normal air weighs 1.293 kg/m³ and 20 ℃ standard air 1.204 kg/m³. Pick the one your flow number uses.",
                ),
                (
                    "Dust class and target velocity v_target",
                    "Dust must move fast enough not to settle (ACGIH: general dust 17.8~20.3 m/s, heavy metal 20.3~22.9 m/s).",
                ),
                (
                    "Duct material and roughness ε",
                    "Roughness is the bump height inside the wall (mm): galvanized 0.15, steel 0.045, stainless 0.015, PVC 0.0015.",
                ),
                (
                    "Straight length L / Equivalent length Leq / Local loss Σζ",
                    "L is the straight duct length (m); Leq stands in for elbows and branches; Σζ sums their loss factors: (f·(L+Leq)/De + Σζ) × dynamic pressure.",
                ),
                (
                    "Duct drawing buttons (centerline, section, straight, elbow, reducer)",
                    "They use the size above. Centerline: click point after point to see runs, elbows and reducers live; press [Size] to type a new size (circle 250, rect 400x300) for the following segments (empty Enter toggles a preset size), [Undo] removes the last point, Enter to finish.",
                ),
            ],
            result: "Green OK: speed is inside the dust range, the size is standard and flow is turbulent. Amber: too fast, non-standard size, very flat rectangle or transition flow. Red NG: too slow — press Apply on the recommended size.",
            materials: &[
                "Default is general industrial dust (17.8~20.3 m/s); fine light dust 12.7~15.3 m/s, heavy metal 20.3~22.9 m/s, wet heavy 22.9 m/s or more (ACGIH).",
                "Rectangular ducts use Dh = 2WH/(W+H) for Reynolds number and Huebscher De = 1.30·(W·H)^0.625/(W+H)^0.25 for friction (300×500 mm ≈ Ø420 mm).",
                "Roughness presets: galvanized 0.15 mm, steel 0.045 mm, stainless 0.015 mm, PVC 0.0015 mm — or type the maker's ε.",
                "On Amber or Red pick a standard round size (Ø75~Ø1200) near the recommendation or change H. The drawing buttons draw the same size and one Ctrl+Z undoes it.",
            ],
        },
    }
}

/// Painted above the reference diagram when `? Help` is open: the selected tab in plain words.
fn draw_help(ui: &mut egui::Ui, tab: CalcTab) {
    let t = Tokens::get();
    let help = tab_help(tab);
    egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(format!("{} · {}", crate::i18n::t("Help"), crate::i18n::t(tab_label_key(tab)))).strong().color(t.text));
        ui.add_space(2.0);
        ui.label(RichText::new(crate::i18n::t("When do you use this? (easy words)")).strong().color(t.text));
        ui.label(RichText::new(crate::i18n::t(help.uses)).color(t.text));
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("What the input boxes mean")).strong().color(t.text));
        for (term, meaning) in help.inputs {
            ui.label(RichText::new(format!("· {} — {}", crate::i18n::t(term), crate::i18n::t(meaning))).color(t.text));
        }
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("How to read the result")).strong().color(t.text));
        ui.label(RichText::new(crate::i18n::t(help.result)).color(t.text));
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("How to choose material and grade")).strong().color(t.text));
        for tip in help.materials {
            ui.label(RichText::new(format!("· {}", crate::i18n::t(tip))).color(t.text));
        }
    });
}

/// The design calculator palette, drawn from `CadApp::draw` on the right edge when open.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    if want && app.session.doc().is_ok() {
        super::ks_parts::close(&ctx);
        super::ks_detail::close(&ctx);
        super::ks_title::close(&ctx);
        super::ks_ai::close(&ctx);
        if app.session.running.as_ref().is_some_and(|r| r.id != "kscalc") {
            app.session.cancel();
        }
        let uid = drawing_uid(app);
        let generation = CALC_GEN.load(Ordering::Relaxed);
        let existing = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
        match existing {
            Some(mut st) => {
                st.open = true;
                st.error = None;
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                CALC_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(CALC_GEN.load(Ordering::Relaxed), uid);
                st.open = true;
                set_temp(&ctx, STATE_KEY, st);
            }
        }
    }
    let uid = drawing_uid(app);
    let generation = CALC_GEN.load(Ordering::Relaxed);
    let Some(mut st) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open) else { return };
    if app.session.doc().is_err() {
        st.open = false;
        set_temp(&ctx, STATE_KEY, st);
        return;
    }

    // Sync with the running placement (the summary table or a duct drawing tool).
    if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) != Some(st.place_tool.id()) {
        st.picking = false;
        st.active_params = None;
    }
    let params = match st.place_tool {
        PlaceTool::Table => st.params(),
        _ => st.duct_tool_params(st.place_tool),
    };
    if st.picking && st.active_params.as_ref() != Some(&params) {
        let tool = st.place_tool;
        let _ = start_placement(app, &mut st, tool);
    }

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut insert_clicked = false;
    let mut tool_clicked: Option<PlaceTool> = None;
    egui::Panel::right("cc_ks_calc")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(PALETTE_MARGIN_X, 8)))
        .show(ui, |ui| {
            let inner_w = (PALETTE_WIDTH - 2.0 * f32::from(PALETTE_MARGIN_X)).max(120.0);
            let min = ui.cursor().min;
            ui.expand_to_include_rect(egui::Rect::from_min_size(min, vec2(inner_w, 0.0)));
            ui.set_width_range(inner_w..=inner_w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Design Calculator")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Close")));
                    if resp.clicked() {
                        close_clicked = true;
                    }
                    // `? 도움말` toggle: closed by default so it takes only the button's own width.
                    let rich = RichText::new(crate::i18n::t("? Help")).color(if st.help_open { Color32::WHITE } else { t.text });
                    let btn = egui::Button::new(rich)
                        .fill(if st.help_open { ACTIVE_BLUE } else { t.control })
                        .stroke(Stroke::NONE)
                        .min_size(vec2(0.0, 20.0));
                    let help = ui.add(btn).on_hover_text(crate::i18n::t("Show or hide the plain-language guide for this tab"));
                    if help.clicked() {
                        st.help_open = !st.help_open;
                    }
                });
            });
            ui.separator();
            // 8 tabs in two rows of 4: 볼트 · 축 · 키 · 베어링 / 기어 · V벨트 · 스프링 · 덕트·풍량.
            let spacing = ui.spacing().item_spacing.x;
            let w = ((ui.available_width() - 3.0 * spacing) / 4.0).max(60.0);
            for row in [&CalcTab::ALL[..4], &CalcTab::ALL[4..]] {
                ui.horizontal(|ui| {
                    for tab in row {
                        let active = st.tab == *tab;
                        let rich = RichText::new(tab_label(*tab)).color(if active { Color32::WHITE } else { t.text });
                        let btn =
                            egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { t.control }).stroke(Stroke::NONE).min_size(vec2(w, 26.0));
                        if ui.add(btn).clicked() && !active {
                            st.tab = *tab;
                            st.error = None;
                        }
                    }
                });
            }
            ui.separator();
            let bottom = 126.0;
            let list_h = (ui.available_height() - bottom).max(160.0);
            let computed = egui::ScrollArea::vertical()
                .id_salt("ks_calc_scroll")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if st.help_open {
                        draw_help(ui, st.tab);
                        ui.add_space(6.0);
                    }
                    let diagram_calc = compute_state(&st);
                    draw_reference_diagram(ui, &st, &diagram_calc);
                    ui.add_space(6.0);
                    draw_inputs(ui, &mut st);
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::t("Results")).strong().color(t.text));
                    let computed = compute_state(&st);
                    draw_result(ui, &computed);
                    if let Ok(res) = &computed
                        && res.verdict == Verdict::Ng
                    {
                        let recs = recommend_calc_json(&st.params()).unwrap_or_default();
                        if let Some(changes) = draw_recommendations(ui, &recs) {
                            apply_changes(&mut st, &changes);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(crate::i18n::t("Wheel: zoom · Drag: pan · Double-click: fit")).weak());
                    computed
                })
                .inner;
            if let Some(tool) = st.request_tool.take() {
                tool_clicked = Some(tool);
            }
            ui.separator();
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(t.warn));
            }
            let placing_table = st.picking && st.place_tool == PlaceTool::Table;
            let ok = computed.is_ok() || st.picking;
            let label = if placing_table { crate::i18n::t("Placing table... (Esc ends)") } else { crate::i18n::t("Insert Summary to Drawing") };
            let btn = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACTIVE_BLUE).stroke(Stroke::NONE).truncate();
            let resp = ui
                .add_enabled_ui(ok, |ui| ui.add_sized(vec2(ui.available_width(), 30.0), btn))
                .inner
                .on_hover_text(crate::i18n::t("Click the table's top-left corner in the drawing"));
            if resp.clicked() {
                insert_clicked = true;
            }
        });

    if close_clicked {
        cancel_placement(app, &mut st);
        st.open = false;
    } else if let Some(tool) = tool_clicked {
        let same = st.picking && st.place_tool == tool;
        cancel_placement(app, &mut st);
        if !same {
            start_placement(app, &mut st, tool);
        }
    } else if insert_clicked {
        if st.picking {
            cancel_placement(app, &mut st);
        } else {
            start_placement(app, &mut st, PlaceTool::Table);
        }
    }
    // `상세 도면` button: open the existing SPRING dialog (1:1 drawing, half section, load stages).
    if st.open_spring_detail {
        st.open_spring_detail = false;
        super::spring::open(app);
    }
    // Remember nothing across frames except the placement flag.
    set_temp(&ctx, STATE_KEY, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OPEN_REQUEST` and `CALC_GEN` are process-wide: the palette tests take turns so one test's
    /// open request is never consumed by another test running in parallel (a poisoned lock from a
    /// failing test is taken as-is so the other tests still run).
    static PALETTE_OPEN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_palette_open() -> std::sync::MutexGuard<'static, ()> {
        PALETTE_OPEN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn calc_state_params_cover_seven_tabs_and_compute() {
        let st = State::new(1, None);
        assert_eq!(st.params()["tab"], json!("bolt"));
        for tab in CalcTab::ALL {
            let mut s = st.clone();
            s.tab = tab;
            let p = s.params();
            let r = compute_state(&s).unwrap_or_else(|e| panic!("{tab:?}: {e}"));
            assert_eq!(r.tab, tab);
            assert!(!r.results.is_empty());
            assert_eq!(p["tab"], json!(tab.key()));
        }
    }

    #[test]
    fn calc_key_auto_follows_shaft_diameter() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Key;
        st.key_d = 40.0;
        st.sync_key_auto();
        assert_eq!(st.key_size, "12×8");
        st.key_d = 24.0;
        st.sync_key_auto();
        assert_eq!(st.key_size, "8×7");
        assert!(st.key_l > 0.0);
        // The params omit an explicit size while auto is on.
        assert!(st.params().get("size").is_none());
        st.key_auto = false;
        assert_eq!(st.params()["size"], json!("8×7"));
    }

    #[test]
    fn kscalc_palette_renders_seven_tab_switching_and_starts_table_placement() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let _palette = lock_palette_open();
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            // The headless context has no Korean font: draw missing glyphs as tofu instead of
            // panicking. This touches the test's own egui context only — the app font chain and
            // rendering stay unchanged.
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx), "kscalc opened the palette");
        // Switch through all 8 tabs by clicking the tab buttons.
        for tab in CalcTab::ALL {
            let label = crate::i18n::t(tab_label_key(tab));
            // Headless runs in English, where the source keys (`Calc tab bearing`…) are long enough
            // that the later tab buttons of the 320 px palette run past the window edge; a pointer
            // click at their centre would miss, while the accesskit Click still presses the button.
            h.get_by_label(label).click_accesskit();
            h.run_steps(2);
            let st = temp::<State>(&h.ctx, STATE_KEY).expect("state");
            assert_eq!(st.tab, tab, "tab switch to {label}");
            assert!(compute_state(&st).is_ok(), "{tab:?} computes");
        }
        // Back to bolt and start the summary-table placement.
        h.get_by_label(crate::i18n::t(tab_label_key(CalcTab::Bolt))).click_accesskit();
        h.run_steps(2);
        h.get_by_label("Insert Summary to Drawing").click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).expect("state");
        assert!(st.picking, "placement started");
        assert_eq!(h.state().session.running.as_ref().map(|r| r.id.as_str()), Some("kscalc"));
        let before = h.state().session.doc().unwrap().model.iter().count();
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(0.0, 0.0))).unwrap();
        h.run_steps(2);
        let after = h.state().session.doc().unwrap().model.iter().count();
        assert!(after > before + 15, "summary table entities inserted: {after} vs {before}");
        let ctx = h.ctx.clone();
        resume(h.state_mut(), &ctx);
        h.run_steps(2);
        assert!(!temp::<State>(&h.ctx, STATE_KEY).expect("state").picking, "picking flag cleared after the placement ends");
        // The × button closes the palette.
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(!is_open(&h.ctx), "× closed the palette");
    }

    fn diagram_of(st: &State) -> Diagram {
        let computed = compute_state(st);
        reference_diagram(st, &computed)
    }

    fn assert_finite_diagram(dg: &Diagram, what: &str) {
        let mut strokes = 0usize;
        let mut labels = 0usize;
        for item in &dg.items {
            match item {
                DiagItem::Path { pts, .. } => {
                    strokes += 1;
                    assert!(pts.len() >= 2, "{what}: short path");
                    for p in pts {
                        assert!(finite2(*p), "{what}: non-finite point {p:?}");
                    }
                }
                DiagItem::Arrow { from, to, .. } => {
                    strokes += 1;
                    assert!(finite2(*from) && finite2(*to), "{what}: non-finite arrow");
                }
                DiagItem::Head { from, tip, .. } => {
                    strokes += 1;
                    assert!(finite2(*from) && finite2(*tip), "{what}: non-finite head");
                }
                DiagItem::Label { at, text, .. } => {
                    labels += 1;
                    assert!(finite2(*at), "{what}: non-finite label anchor");
                    assert!(!text.is_empty(), "{what}: empty label");
                }
            }
        }
        assert!(strokes >= 4, "{what}: only {strokes} strokes");
        assert!(labels >= 3, "{what}: only {labels} labels");
    }

    #[test]
    fn reference_diagrams_seven_tabs_show_live_symbols_and_values() {
        let mut st = State::new(1, None);
        for tab in CalcTab::ALL {
            st.tab = tab;
            let dg = diagram_of(&st);
            let what = format!("{tab:?}");
            assert_finite_diagram(&dg, &what);
            let texts = dg.texts();
            let joined = texts.join(" | ");
            let needles: &[&str] = match tab {
                CalcTab::Bolt => &["d = 12 mm", "F = ", "T = ", "K = ", "M12"],
                CalcTab::Shaft => &["d = 30 mm", "T = ", "M = ", "P = 7.5 kW", "N = 1450 rpm"],
                CalcTab::Key => &["b×h = 12×8", "d = 40 mm", "L = 63 mm", "T = "],
                CalcTab::Bearing => &["6204", "C = ", "C0 = ", "Fr = ", "Fa = ", "L10h = "],
                CalcTab::Gear => &["m = 2", "z1 = 20", "z2 = 40", "d1 = 40 mm", "d2 = 80 mm", "a = 60 mm"],
                CalcTab::Vbelt => &["D1 = 100 mm", "D2 = 200 mm", "N1 = 1450 rpm", "C = 300 mm", "L = 1079.6 mm"],
                CalcTab::Spring => &["d = 2 mm", "D = 20 mm", "L0 = 80 mm", "k = 1.9625 N/mm", "Hs = 26 mm", "δ = 15 mm"],
                CalcTab::Duct => &["D = 350 mm", "Q = 100 Nm³/min", "v = ", "ΔP = ", "Re = "],
            };
            for needle in needles {
                assert!(texts.iter().any(|t| t.contains(needle)), "{what}: missing {needle:?} in {joined}");
            }
        }
    }

    #[test]
    fn reference_diagram_labels_follow_changed_inputs() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Bolt;
        st.bolt_size = "M16".into();
        st.bolt_t = 120.0;
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("d = 16 mm"), "{texts}");
        assert!(texts.contains("T = 120 N·m"), "{texts}");
        assert!(texts.contains("F = 37.5 kN"), "{texts}");

        st.tab = CalcTab::Shaft;
        st.shaft_d = 45.0;
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("d = 45 mm"), "{texts}");

        st.tab = CalcTab::Key;
        st.key_d = 24.0;
        st.sync_key_auto();
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("d = 24 mm"), "{texts}");
        assert!(texts.contains("b×h = 8×7"), "{texts}");

        st.tab = CalcTab::Bearing;
        st.bearing = "6305".into();
        if let Some(r) = bearing_rating("6305") {
            st.bearing_c = r.c;
            st.bearing_c0 = r.c0;
        }
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("6305"), "{texts}");

        st.tab = CalcTab::Gear;
        st.gear_z2 = 60;
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("z2 = 60"), "{texts}");
        assert!(texts.contains("d2 = 120 mm"), "{texts}");
        assert!(texts.contains("a = 80 mm"), "{texts}");

        st.tab = CalcTab::Vbelt;
        st.vb_d2 = 250.0;
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("D2 = 250 mm"), "{texts}");
    }

    #[test]
    fn reference_diagram_stays_finite_when_inputs_do_not_compute() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Bolt;
        st.bolt_size = "M999".into();
        let computed = compute_state(&st);
        assert!(computed.is_err());
        let dg = reference_diagram(&st, &computed);
        assert_finite_diagram(&dg, "bolt without a compute");
        let texts = dg.texts().join(" | ");
        assert!(texts.contains("K = "), "{texts}");
        assert!(texts.contains("T = 50 N·m"), "{texts}");
        assert!(texts.contains("d = 999 mm"), "{texts}");

        st.tab = CalcTab::Vbelt;
        st.vb_d1 = 0.0;
        st.vb_d2 = 0.0;
        let computed = compute_state(&st);
        assert!(computed.is_err());
        let dg = reference_diagram(&st, &computed);
        assert_finite_diagram(&dg, "vbelt without a compute");
        let texts = dg.texts().join(" | ");
        assert!(texts.contains("D1 = 0 mm"), "{texts}");
    }

    fn collect_painted_text(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), shape.visual_bounding_rect(), clip)),
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_painted_text(s, clip, out);
                }
            }
            _ => {}
        }
    }

    fn run_diagram_pass(
        ctx: &egui::Context,
        st: &State,
        computed: &Result<CalcResult, String>,
        width: f32,
        screen: egui::Rect,
    ) -> Vec<(String, egui::Rect, egui::Rect)> {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = None;
        for _ in 0..2 {
            let mut pass = ctx.run_ui(input.clone(), |ui| {
                ui.set_width(width);
                draw_reference_diagram(ui, st, computed);
            });
            pass.textures_delta.clear();
            out = Some(pass);
        }
        let mut texts = Vec::new();
        if let Some(out) = out {
            for clipped in &out.shapes {
                collect_painted_text(&clipped.shape, clipped.clip_rect, &mut texts);
            }
        }
        texts
    }

    #[test]
    fn reference_diagram_paints_without_panicking_and_labels_stay_inside_the_box() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        crate::theme::install_fonts(&ctx, "en");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 420.0));
        let mut st = State::new(1, None);
        for tab in CalcTab::ALL {
            st.tab = tab;
            let computed = compute_state(&st);
            let texts = run_diagram_pass(&ctx, &st, &computed, 300.0, screen);
            assert!(!texts.is_empty(), "{tab:?}: no diagram text painted");
            let joined = texts.iter().map(|(t, ..)| t.as_str()).collect::<Vec<_>>().join(" | ");
            assert!(joined.contains(" = "), "{tab:?}: no dimension labels painted: {joined}");
            for (text, rect, clip) in &texts {
                assert!(clip.contains_rect(rect.expand(0.5)), "{tab:?}: label {text:?} {rect:?} is clipped by {clip:?}");
            }
            for (i, (ta, ra, _)) in texts.iter().enumerate() {
                for (tb, rb, _) in texts.iter().skip(i + 1) {
                    assert!(!ra.intersects(*rb), "{tab:?}: label {ta:?} {ra:?} overlaps {tb:?} {rb:?}");
                }
            }
        }
    }

    /// The palette (diagram above the inputs, result box, Insert button) paints headlessly. The
    /// headless context has no Korean font, so missing glyphs draw as tofu boxes instead of
    /// panicking; the diagram's own ASCII labels are asserted here.
    #[test]
    fn kscalc_palette_paints_the_reference_diagram_above_the_inputs() {
        let _palette = lock_palette_open();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut painted = String::new();
        let mut first_diagram_text_y = None;
        let mut first_input_text_y = None;
        for _ in 0..3 {
            let mut out = ctx.run_ui(input.clone(), |ui| palette(&mut app, ui));
            out.textures_delta.clear();
            painted.clear();
            first_diagram_text_y = None;
            first_input_text_y = None;
            fn walk(shape: &egui::Shape, out: &mut String) {
                match shape {
                    egui::Shape::Text(t) => {
                        out.push_str(t.galley.text());
                        out.push(' ');
                    }
                    egui::Shape::Vec(v) => {
                        for s in v {
                            walk(s, out);
                        }
                    }
                    _ => {}
                }
            }
            for c in &out.shapes {
                walk(&c.shape, &mut painted);
            }
            // The diagram's d dimension sits above the first input row (the bolt size field).
            for c in &out.shapes {
                let mut texts = Vec::new();
                collect_painted_text(&c.shape, c.clip_rect, &mut texts);
                for (text, rect, _) in texts {
                    if text == "d = 12 mm" {
                        first_diagram_text_y = Some(rect.top());
                    }
                    if text.contains("M12") && text != "d = 12 mm" {
                        // The diagram's own "M12 · 8.8" note is above; the selected bolt size in
                        // the first combo box is the lowest M12 text.
                        first_input_text_y = Some(first_input_text_y.map_or(rect.top(), |y: f32| y.max(rect.top())));
                    }
                }
            }
        }
        assert!(is_open(&ctx), "palette open");
        assert!(painted.contains("d = 12 mm"), "diagram painted in the palette: {painted}");
        assert!(painted.contains("F = 20.8 kN"), "diagram value painted: {painted}");
        let diagram_y = first_diagram_text_y.expect("diagram label y");
        let input_y = first_input_text_y.expect("input row y");
        assert!(diagram_y < input_y, "diagram ({diagram_y}) sits above the inputs ({input_y})");
    }

    #[test]
    fn reference_diagram_scales_into_a_narrow_light_panel() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        crate::theme::install_fonts(&ctx, "en");
        ctx.set_visuals(egui::Visuals::light());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(220.0, 260.0));
        let mut st = State::new(1, None);
        for tab in CalcTab::ALL {
            st.tab = tab;
            let computed = compute_state(&st);
            let texts = run_diagram_pass(&ctx, &st, &computed, 200.0, screen);
            assert!(!texts.is_empty(), "{tab:?}: no diagram text painted at 200 px");
            for (text, rect, clip) in &texts {
                assert!(clip.contains_rect(rect.expand(0.5)), "{tab:?}: label {text:?} {rect:?} is clipped by {clip:?}");
            }
        }
    }

    /// Every tab has its own plain-word guide: a one-line use, the input terms and how to read the verdict.
    #[test]
    fn help_guide_covers_all_seven_tabs_and_differs_per_tab() {
        let mut seen_uses = std::collections::BTreeSet::new();
        for tab in CalcTab::ALL {
            let help = tab_help(tab);
            assert!(help.uses.len() > 40, "{tab:?}: short use line: {}", help.uses);
            assert!(help.result.len() > 40, "{tab:?}: short result line: {}", help.result);
            assert!(help.inputs.len() >= 3, "{tab:?}: only {} input terms", help.inputs.len());
            for (term, meaning) in help.inputs {
                assert!(!term.is_empty() && !meaning.is_empty(), "{tab:?}: empty help row");
                assert_ne!(term, meaning, "{tab:?}: term repeats its meaning");
            }
            assert!(help.materials.len() >= 2, "{tab:?}: only {} material tips", help.materials.len());
            for &tip in help.materials {
                assert!(tip.len() > 20, "{tab:?}: short material tip: {tip}");
                assert!(!tip.contains(['\t', '\n', '{', '}']), "{tab:?}: material tip needs cleaning: {tip:?}");
                assert_ne!(crate::i18n::tr("ko", tip), tip, "{tab:?}: missing ko translation: {tip}");
                assert_ne!(crate::i18n::tr("zh", tip), tip, "{tab:?}: missing zh translation: {tip}");
            }
            assert!(seen_uses.insert(help.uses), "{tab:?}: duplicate guide text");
            // The source keys end up in a tab-separated catalog: no tabs or newlines, or no placeholders.
            let keys: Vec<&str> = std::iter::once(help.uses)
                .chain(std::iter::once(help.result))
                .chain(help.inputs.iter().flat_map(|(a, b)| [*a, *b]))
                .chain(help.materials.iter().copied())
                .collect();
            for s in keys {
                assert!(!s.contains(['\t', '\n', '{', '}']), "{tab:?}: help key needs cleaning: {s:?}");
                // The guide is Korean-first: both catalogs must carry every line, and fall back to none of them.
                assert_ne!(crate::i18n::tr("ko", s), s, "{tab:?}: missing ko translation: {s}");
                assert_ne!(crate::i18n::tr("zh", s), s, "{tab:?}: missing zh translation: {s}");
            }
        }
        for chrome in [
            "? Help",
            "When do you use this? (easy words)",
            "What the input boxes mean",
            "How to read the result",
            "How to choose material and grade",
        ] {
            assert_ne!(crate::i18n::tr("ko", chrome), chrome, "missing ko translation: {chrome}");
            assert_ne!(crate::i18n::tr("zh", chrome), chrome, "missing zh translation: {chrome}");
        }
        assert_eq!(seen_uses.len(), CalcTab::ALL.len());
        // The guide starts closed so the card takes no room until `? Help` is pressed.
        assert!(!State::new(1, None).help_open);
    }

    #[test]
    fn spring_tab_params_cover_three_kinds_and_compute() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Spring;
        for kind in SpringKind::ALL {
            st.spring_kind = kind;
            let p = st.params();
            assert_eq!(p["tab"], json!("spring"));
            assert_eq!(p["kind"], json!(kind.key()));
            let r = compute_state(&st).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert_eq!(r.tab, CalcTab::Spring);
            assert!(!r.results.is_empty());
            assert!(r.checks.len() >= 2);
        }
        // Compression passes L0/end/delta; tension passes Fi/delta; torsion passes theta/E.
        st.spring_kind = SpringKind::Compression;
        let p = st.params();
        assert_eq!(p["L0"], json!(80.0));
        assert_eq!(p["end"], json!("closed_ground"));
        st.spring_kind = SpringKind::Tension;
        let p = st.params();
        assert_eq!(p["Fi"], json!(10.0));
        assert!(p.get("L0").is_none());
        st.spring_kind = SpringKind::Torsion;
        let p = st.params();
        assert_eq!(p["theta"], json!(90.0));
        assert_eq!(p["E"], json!(206.0));
        // Changing the material follows the torsion E preset (SUS304-WPB 193, PBW 110).
        st.spring_material = "sus304_wpb".into();
        st.spring_e = spring_torsion_e_for_key(&st.spring_material).unwrap_or(st.spring_e);
        assert_eq!(st.spring_e, 193.0);
        assert_eq!(spring_material_name("swp_b"), crate::i18n::t("SWP-B (Piano wire B)"));
    }

    #[test]
    fn spring_tab_detail_flag_opens_the_existing_spring_dialog() {
        let _palette = lock_palette_open();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut out = ctx.run_ui(input.clone(), |ui| palette(&mut app, ui));
        out.textures_delta.clear();
        assert!(is_open(&ctx), "palette open");
        assert!(app.ui.dialog.is_none(), "no dialog yet");
        let uid = drawing_uid(&app);
        let generation = CALC_GEN.load(Ordering::Relaxed);
        let mut st = State::new(generation, uid);
        st.open = true;
        st.tab = CalcTab::Spring;
        st.open_spring_detail = true;
        set_temp(&ctx, STATE_KEY, st);
        let mut out = ctx.run_ui(input.clone(), |ui| palette(&mut app, ui));
        out.textures_delta.clear();
        assert_eq!(app.ui.dialog.as_deref(), Some("spring"), "the 상세 도면 button opens the SPRING dialog");
        let st = temp::<State>(&ctx, STATE_KEY).expect("state");
        assert!(!st.open_spring_detail, "the one-shot flag is cleared");
        assert!(st.open, "the design calculator palette stays open");
        assert_eq!(st.tab, CalcTab::Spring);
    }

    #[test]
    fn spring_diagrams_of_all_three_kinds_stay_finite_and_inside_the_box() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        crate::theme::install_fonts(&ctx, "en");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 420.0));
        let mut st = State::new(1, None);
        st.tab = CalcTab::Spring;
        for kind in SpringKind::ALL {
            st.spring_kind = kind;
            let computed = compute_state(&st);
            let dg = reference_diagram(&st, &computed);
            assert_finite_diagram(&dg, &format!("{kind:?}"));
            let joined = dg.texts().join(" | ");
            for needle in ["d = 2 mm", "D = 20 mm", "k = "] {
                if kind != SpringKind::Torsion || needle != "k = " {
                    assert!(joined.contains(needle), "{kind:?}: missing {needle:?} in {joined}");
                }
            }
            match kind {
                SpringKind::Compression => assert!(joined.contains("L0 = 80 mm") && joined.contains("δ = 15 mm"), "{joined}"),
                SpringKind::Tension => assert!(joined.contains("Fi = 10 N") && joined.contains("δ = 15 mm"), "{joined}"),
                SpringKind::Torsion => assert!(joined.contains("θ = 90°") && joined.contains("M = ") && joined.contains("kθ = "), "{joined}"),
            }
            for item in &dg.items {
                match item {
                    DiagItem::Path { pts, .. } => {
                        for p in pts {
                            assert!(p[0] >= 0.0 && p[0] <= DIAG_W && p[1] >= 0.0 && p[1] <= DIAG_H, "{kind:?}: point {p:?} outside the box");
                        }
                    }
                    DiagItem::Arrow { from, to, .. } | DiagItem::Head { from, tip: to, .. } => {
                        for p in [from, to] {
                            assert!(p[0] >= 0.0 && p[0] <= DIAG_W && p[1] >= 0.0 && p[1] <= DIAG_H, "{kind:?}: arrow {p:?} outside the box");
                        }
                    }
                    DiagItem::Label { at, text, .. } => {
                        assert!(at[0] >= 6.0 && at[0] <= DIAG_W - 6.0, "{kind:?}: label {text:?} at {at:?} hugs the side");
                        assert!(at[1] >= 10.0 && at[1] <= DIAG_H - 10.0, "{kind:?}: label {text:?} at {at:?} leaves the top/bottom margin");
                    }
                }
            }
            // Painted labels stay in the box and never overlap (300 px wide palette box).
            let texts = run_diagram_pass(&ctx, &st, &computed, 300.0, screen);
            assert!(!texts.is_empty(), "{kind:?}: no diagram text painted");
            for (text, rect, clip) in &texts {
                assert!(clip.contains_rect(rect.expand(0.5)), "{kind:?}: label {text:?} {rect:?} is clipped by {clip:?}");
            }
            for (i, (ta, ra, _)) in texts.iter().enumerate() {
                for (tb, rb, _) in texts.iter().skip(i + 1) {
                    assert!(!ra.intersects(*rb), "{kind:?}: label {ta:?} {ra:?} overlaps {tb:?} {rb:?}");
                }
            }
        }
        // The diagram also stays finite when the spring inputs do not compute (D ≤ d).
        st.spring_kind = SpringKind::Compression;
        st.spring_dm = 1.0;
        let computed = compute_state(&st);
        assert!(computed.is_err());
        let dg = reference_diagram(&st, &computed);
        assert_finite_diagram(&dg, "spring without a compute");
        assert!(dg.texts().join(" | ").contains("D = 1 mm"));
    }

    /// The help card paints inside the palette width with all four sections (use, inputs, result,
    /// material & grade tips) for the active tab.
    #[test]
    fn help_card_paints_the_three_sections_of_the_active_tab() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        crate::theme::install_fonts(&ctx, "en");
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        // Tall enough for the whole card including the "재질·등급 고르는 법" material tips (the palette itself scrolls).
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 1400.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        for tab in CalcTab::ALL {
            let help = tab_help(tab);
            let mut texts = Vec::new();
            let mut pass = ctx.run_ui(input.clone(), |ui| {
                ui.set_width(300.0);
                draw_help(ui, tab);
            });
            pass.textures_delta.clear();
            for clipped in &pass.shapes {
                collect_painted_text(&clipped.shape, clipped.clip_rect, &mut texts);
            }
            let joined = texts.iter().map(|(t, ..)| t.as_str()).collect::<Vec<_>>().join(" ");
            for needle in
                ["When do you use this? (easy words)", "What the input boxes mean", "How to read the result", "How to choose material and grade"]
            {
                assert!(joined.contains(needle), "{tab:?}: missing section {needle:?} in {joined}");
            }
            assert!(joined.contains(help.uses), "{tab:?}: use line not painted: {joined}");
            assert!(joined.contains(help.inputs[0].0), "{tab:?}: first input term not painted: {joined}");
            assert!(joined.contains(help.result), "{tab:?}: result line not painted: {joined}");
            assert!(joined.contains(crate::i18n::t(help.materials[0])), "{tab:?}: material tip not painted: {joined}");
            for (text, rect, clip) in &texts {
                assert!(clip.contains_rect(rect.expand(0.5)), "{tab:?}: help text {text:?} {rect:?} is clipped by {clip:?}");
            }
        }
    }

    /// `? Help` in the palette header opens the card for the selected tab, follows tab switches and
    /// closes again on a second click. Headless clicks are sent as raw pointer events at the
    /// painted label, so the shared `OPEN_REQUEST` stays with the other palette tests.
    #[test]
    fn kscalc_help_button_toggles_the_guide_for_the_selected_tab() {
        let _palette = lock_palette_open();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        // Keep the palette open every frame with the live CALC_GEN, even if another test opens its own palette.
        let mut frame = |ctx: &egui::Context, app: &mut CadApp, events: Vec<egui::Event>| -> Vec<(String, egui::Rect)> {
            let generation = CALC_GEN.load(Ordering::Relaxed);
            let uid = drawing_uid(app);
            let mut st = temp::<State>(ctx, STATE_KEY).unwrap_or_else(|| State::new(generation, uid));
            st.generation = generation;
            st.uid = uid;
            st.open = true;
            set_temp(ctx, STATE_KEY, st);
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| palette(app, ui));
            out.textures_delta.clear();
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_painted_text(&clipped.shape, clipped.clip_rect, &mut texts);
            }
            texts.into_iter().map(|(t, r, _)| (t, r)).collect()
        };
        let click = |ctx: &egui::Context,
                     app: &mut CadApp,
                     frame: &mut dyn FnMut(&egui::Context, &mut CadApp, Vec<egui::Event>) -> Vec<(String, egui::Rect)>,
                     label: &str| {
            let texts = frame(ctx, app, vec![]);
            let rect = texts.iter().find(|(t, _)| t == label).map_or_else(|| panic!("label {label:?} not painted"), |(_, r)| *r);
            let pos = rect.center();
            let press = egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
            frame(ctx, app, vec![egui::Event::PointerMoved(pos), press]);
            let release = egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE };
            frame(ctx, app, vec![release]);
            frame(ctx, app, vec![]);
        };
        frame(&ctx, &mut app, vec![]);
        assert!(!temp::<State>(&ctx, STATE_KEY).expect("state").help_open, "guide starts closed");

        click(&ctx, &mut app, &mut frame, "? Help");
        assert!(temp::<State>(&ctx, STATE_KEY).expect("state").help_open, "`? Help` opens the guide");
        let painted = frame(&ctx, &mut app, vec![]);
        let joined = painted.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert!(joined.contains("When do you use this? (easy words)"), "the guide card is painted: {joined}");
        assert!(joined.contains(tab_help(CalcTab::Bolt).uses), "the bolt guide is shown on the bolt tab");

        // Switching tabs keeps the guide open and swaps its text.
        let gear_tab = crate::i18n::t(tab_label_key(CalcTab::Gear)).to_string();
        click(&ctx, &mut app, &mut frame, &gear_tab);
        let st = temp::<State>(&ctx, STATE_KEY).expect("state");
        assert_eq!(st.tab, CalcTab::Gear);
        assert!(st.help_open, "guide stays open across tab switches");
        let painted = frame(&ctx, &mut app, vec![]);
        let joined = painted.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert!(joined.contains(tab_help(CalcTab::Gear).uses), "the gear guide is shown after switching tabs");
        assert!(!joined.contains(tab_help(CalcTab::Bolt).uses), "the bolt guide is gone after switching tabs");

        click(&ctx, &mut app, &mut frame, "? Help");
        assert!(!temp::<State>(&ctx, STATE_KEY).expect("state").help_open, "a second click closes the guide");
        let painted = frame(&ctx, &mut app, vec![]);
        let joined = painted.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert!(!joined.contains("When do you use this? (easy words)"), "the guide card is hidden again");
    }

    /// The bolt property-class combo shows a plain-language name beside each class, and the
    /// diagram caption marks an 8.8 bolt above M16 (where Re 660 / Rm 830 MPa apply).
    #[test]
    fn bolt_grade_names_are_plain_korean_and_diagram_marks_8_8_above_m16() {
        let names: Vec<String> = crate::i18n::with_language("ko", || BOLT_GRADES.iter().map(|g| bolt_grade_text(g.key)).collect());
        assert_eq!(
            names,
            ["4.8 (일반 철)", "8.8 (기계 표준)", "10.9 (고장력)", "12.9 (초고장력)", "A2-70 (스텐304)", "A4-80 (스텐316)"],
            "six plain-language names for the bolt grade combo"
        );
        // Every combo entry maps back to exactly one property class.
        for g in &BOLT_GRADES {
            let label = bolt_grade_text(g.key);
            assert_eq!(BOLT_GRADES.iter().filter(|o| bolt_grade_text(o.key) == label).count(), 1, "{label}");
        }
        assert_eq!(bolt_grade_text("6.6"), "6.6", "an unknown class falls back to its own key");

        let mut st = State::new(1, None);
        st.tab = CalcTab::Bolt;
        st.bolt_size = "M20".into();
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("M20 · 8.8 (M16 초과)"), "{texts}");
        st.bolt_size = "M16".into();
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("M16 · 8.8") && !texts.contains("M16 초과"), "{texts}");
        st.bolt_size = "M12".into();
        st.bolt_grade = "A2-70".into();
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("M12 · A2-70"), "{texts}");
    }

    /// The bolt schematic and its labels fit inside the 300 × 132 design box with room at the top
    /// and bottom (the screenshot's cut top was a scrolled list, not the drawing leaving its box).
    #[test]
    fn bolt_diagram_points_and_label_anchors_stay_inside_the_132_px_box() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Bolt;
        for (size, v) in [("M12", 0.0), ("M20", 5.0), ("M36", 0.0)] {
            st.bolt_size = size.into();
            st.bolt_v = v;
            let dg = diagram_of(&st);
            for item in &dg.items {
                match item {
                    DiagItem::Path { pts, .. } => {
                        for p in pts {
                            assert!(p[0] >= 0.0 && p[0] <= DIAG_W && p[1] >= 0.0 && p[1] <= DIAG_H, "{size}: point {p:?} outside the box");
                        }
                    }
                    DiagItem::Arrow { from, to, .. } => {
                        for p in [from, to] {
                            assert!(p[0] >= 0.0 && p[0] <= DIAG_W && p[1] >= 0.0 && p[1] <= DIAG_H, "{size}: arrow {p:?} outside the box");
                        }
                    }
                    DiagItem::Head { from, tip, .. } => {
                        for p in [from, tip] {
                            assert!(p[0] >= 0.0 && p[0] <= DIAG_W && p[1] >= 0.0 && p[1] <= DIAG_H, "{size}: head {p:?} outside the box");
                        }
                    }
                    DiagItem::Label { at, text, .. } => {
                        assert!(at[0] >= 6.0 && at[0] <= DIAG_W - 6.0, "{size}: label {text:?} at {at:?} hugs the side");
                        assert!(at[1] >= 12.0 && at[1] <= DIAG_H - 12.0, "{size}: label {text:?} at {at:?} leaves the top/bottom margin");
                    }
                }
            }
        }
    }

    /// Labels stacked in one column keep at least 21 design units (~20 px) between anchors, so a
    /// taller Windows font (larger line height) never nudges one label onto the next.
    #[test]
    fn reference_diagram_label_columns_leave_room_for_taller_fonts() {
        let mut st = State::new(1, None);
        for tab in CalcTab::ALL {
            st.tab = tab;
            let dg = diagram_of(&st);
            let labels: Vec<([f32; 2], &str)> = dg
                .items
                .iter()
                .filter_map(|it| match it {
                    DiagItem::Label { at, text, .. } => Some((*at, text.as_str())),
                    _ => None,
                })
                .collect();
            for (i, (pa, ta)) in labels.iter().enumerate() {
                for (pb, tb) in labels.iter().skip(i + 1) {
                    if (pa[0] - pb[0]).abs() < 2.0 && (pa[1] - pb[1]).abs() < 20.5 {
                        panic!("{tab:?}: {ta:?} at {pa:?} and {tb:?} at {pb:?} are stacked closer than 21 units");
                    }
                }
            }
        }
    }

    /// Palette inputs that compute to NG on `tab` (spring: compression; see [`spring_ng_state`]).
    fn ng_state(tab: CalcTab) -> State {
        let mut st = State::new(1, None);
        st.tab = tab;
        match tab {
            CalcTab::Bolt => {
                st.bolt_size = "M12".into();
                st.bolt_grade = "4.8".into();
                st.bolt_k = 0.20;
                st.bolt_use_torque = true;
                st.bolt_t = 150.0;
                st.bolt_v = 0.0;
                st.bolt_planes = 1;
            }
            CalcTab::Shaft => {
                st.shaft_p = 15.0;
                st.shaft_n = 1200.0;
                st.shaft_m = 300.0;
                st.shaft_material = "SM45C".into();
                st.shaft_tau = 44.0;
                st.shaft_use_d = true;
                st.shaft_d = 30.0;
            }
            CalcTab::Key => {
                st.key_t = 600.0;
                st.key_d = 40.0;
                st.key_auto = true;
                st.sync_key_auto();
                st.key_l = 25.0;
                st.key_tau = 66.0;
                st.key_sigma = 115.0;
            }
            CalcTab::Bearing => {
                st.bearing = "6204".into();
                st.bearing_c = 14.1;
                st.bearing_c0 = 6.6;
                st.bearing_fr = 2.0;
                st.bearing_fa = 0.0;
                st.bearing_fd = 1.2;
                st.bearing_n = 1450.0;
                st.bearing_target = 20000.0;
            }
            CalcTab::Gear => {
                st.gear_m = 2.0;
                st.gear_z1 = 20;
                st.gear_z2 = 40;
                st.gear_alpha = 20.0;
                st.gear_b = 20.0;
                st.gear_use_t = true;
                st.gear_t = 27.2;
                st.gear_material = "S45C".into();
                st.gear_sigma = 76.0;
            }
            CalcTab::Vbelt => {
                st.vb_section = "A".into();
                st.vb_d1 = 100.0;
                st.vb_d2 = 200.0;
                st.vb_solve_l = false;
                st.vb_c = 60.0;
                st.vb_n1 = 1450.0;
            }
            CalcTab::Spring => return spring_ng_state(SpringKind::Compression),
            CalcTab::Duct => {
                st.duct_shape = DuctShape::Circle;
                st.duct_d = 500.0;
                st.duct_q = 100.0;
                st.duct_t = 60.0;
                st.duct_pg = 0.0;
                st.duct_pg_mmaq = true;
                st.duct_p0 = 101325.0;
                st.duct_ref = "n".into();
                st.duct_dust = "general".into();
                st.duct_v_target = 19.0;
                st.duct_roughness_key = "galvanized".into();
                st.duct_eps = 0.15;
                st.duct_length = 20.0;
                st.duct_leq = 0.0;
                st.duct_zeta = 0.0;
                st.duct_flow_normal = true;
            }
        }
        st
    }

    /// NG spring inputs for each of the three coil spring kinds.
    fn spring_ng_state(kind: SpringKind) -> State {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Spring;
        st.spring_kind = kind;
        st.spring_material = "swp_b".into();
        match kind {
            SpringKind::Compression => {
                st.spring_d = 2.0;
                st.spring_dm = 10.0;
                st.spring_na = 5.0;
                st.spring_l0 = 40.0;
                st.spring_end = SpringEnd::ClosedGround;
                st.spring_delta = 20.0;
            }
            SpringKind::Tension => {
                st.spring_d = 2.0;
                st.spring_dm = 20.0;
                st.spring_na = 10.0;
                st.spring_fi = 10.0;
                st.spring_delta = 60.0;
            }
            SpringKind::Torsion => {
                st.spring_d = 2.0;
                st.spring_dm = 20.0;
                st.spring_na = 10.0;
                st.spring_theta = 180.0;
                st.spring_e = 206.0;
            }
        }
        st
    }

    /// Every tab (and all three coil spring kinds): an NG palette state gets a recommendation and
    /// pressing Apply (`apply_changes`) fills the inputs so the same calculation turns OK.
    #[test]
    fn applying_a_recommendation_turns_every_ng_tab_into_ok() {
        let mut cases: Vec<(&str, State)> = CalcTab::ALL.iter().map(|t| (t.key(), ng_state(*t))).collect();
        cases.push(("spring-tension", spring_ng_state(SpringKind::Tension)));
        cases.push(("spring-torsion", spring_ng_state(SpringKind::Torsion)));
        for (name, st) in cases {
            let before = compute_state(&st).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(before.verdict, Verdict::Ng, "{name}: example must start NG ({})", before.summary);
            let recs = recommend_calc_json(&st.params()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!recs.is_empty(), "{name}: no recommendation");
            assert!(recs.len() <= 2, "{name}: at most two recommendations");
            for rec in &recs {
                if rec.changes.is_empty() {
                    continue;
                }
                let mut applied = st.clone();
                assert!(apply_changes(&mut applied, &rec.changes), "{name}: apply '{}'", rec.title);
                let after = compute_state(&applied).unwrap_or_else(|e| panic!("{name}: {}: {e}", rec.title));
                assert_eq!(after.verdict, Verdict::Ok, "{name}: applying '{}' must give OK ({})", rec.title, after.summary);
                assert_eq!(
                    Some(&after.summary),
                    rec.result.as_ref().map(|r| &r.summary),
                    "{name}: UI recalculation matches the engine recommendation"
                );
            }
        }
    }

    /// The recommendation card paints its heading and an `Apply` button headlessly, and pressing
    /// the button returns the recommendation's parameter changes.
    #[test]
    fn recommendation_card_paints_and_its_apply_button_returns_the_changes() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let st = ng_state(CalcTab::Bearing);
        let recs = recommend_calc_json(&st.params()).unwrap();
        assert_eq!(recs.len(), 1);
        let picked = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = std::rc::Rc::clone(&picked);
        let card = recs.clone();
        let mut h =
            Harness::builder().with_size(egui::vec2(360.0, 300.0)).with_accessibility_check(false).allow_missing_glyphs().build_ui(move |ui| {
                if let Some(changes) = draw_recommendations(ui, &card) {
                    *sink.borrow_mut() = Some(changes);
                }
            });
        h.run_steps(2);
        assert!(h.query_by_label(crate::i18n::t("Recommended spec (fix NG)")).is_some(), "card heading painted");
        h.get_by_label(crate::i18n::t("Apply")).click();
        h.run_steps(2);
        let got = picked.borrow().clone().expect("Apply returned the changes");
        assert_eq!(got, recs[0].changes);
        let mut applied = st.clone();
        assert!(apply_changes(&mut applied, &got));
        assert_eq!(compute_state(&applied).unwrap().verdict, Verdict::Ok);
    }

    #[test]
    fn duct_tab_params_shapes_and_reference_diagram_labels() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Duct;
        // Default circle: Ø350, 100 Nm³/min, 60 ℃, general dust → 21.13 m/s is over-speed (Warn).
        let p = st.params();
        assert_eq!(p["tab"], json!("duct"));
        assert_eq!(p["shape"], json!("circle"));
        assert_eq!(p["flowMode"], json!("n2a"));
        assert_eq!(p["pgUnit"], json!("mmAq"));
        assert_eq!(p["D"], json!(350.0));
        let r = compute_state(&st).unwrap();
        assert_eq!(r.tab, CalcTab::Duct);
        assert_eq!(r.verdict, Verdict::Warn);
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("D = 350 mm"), "{texts}");
        assert!(texts.contains("Q = 100 Nm³/min"), "{texts}");
        assert!(texts.contains("v = 21.13 m/s"), "{texts}");
        assert!(texts.contains("17.8~20.3 m/s"), "{texts}");
        assert!(texts.contains("ΔP = ") && texts.contains("mmAq"), "{texts}");
        // Rectangular: confirm the width W and height H separately, label W×H and show the Huebscher values.
        st.duct_shape = DuctShape::Rect;
        let pr = st.params();
        assert_eq!(pr["shape"], json!("rect"));
        assert_eq!(pr["W"], json!(400.0));
        assert_eq!(pr["H"], json!(300.0));
        let rr = compute_state(&st).unwrap();
        assert_eq!(rr.tab, CalcTab::Duct);
        assert!(rr.results.iter().any(|row| row.label.contains("등가직경") && row.unit == "mm"), "Huebscher row");
        assert!(rr.summary.contains("유속"), "{}", rr.summary);
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("W×H = 400×300 mm"), "{texts}");
        assert!(!texts.contains("D = "), "rect diagram has no circle diameter: {texts}");
        for needle in ["Q = 100 Nm³/min", "v = ", "ΔP = ", "Re = "] {
            assert!(texts.contains(needle), "rect diagram missing {needle:?}: {texts}");
        }
        // Actual → normal and Pa pressure flow through the params and the engine.
        st.duct_flow_normal = false;
        st.duct_pg_mmaq = false;
        st.duct_pg = 500.0;
        let pa = st.params();
        assert_eq!(pa["flowMode"], json!("a2n"));
        assert_eq!(pa["pgUnit"], json!("Pa"));
        assert_eq!(pa["Pg"], json!(500.0));
        assert!(compute_state(&st).is_ok());
        let texts = diagram_of(&st).texts().join(" | ");
        assert!(texts.contains("Q = 100 Am³/min"), "{texts}");
    }

    #[test]
    fn duct_rect_ng_recommendation_applies_and_turns_ok() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Duct;
        st.duct_shape = DuctShape::Rect;
        st.duct_w = 500.0;
        st.duct_h = 300.0;
        // 13.55 m/s at 500×300 is below the general dust range 17.8~20.3 m/s → NG.
        let before = compute_state(&st).unwrap();
        assert_eq!(before.verdict, Verdict::Ng, "{}", before.summary);
        let recs = recommend_calc_json(&st.params()).unwrap();
        assert_eq!(recs.len(), 1, "{recs:?}");
        assert_eq!(recs[0].changes, vec![("H".to_string(), json!(210.0))]);
        let mut applied = st.clone();
        assert!(apply_changes(&mut applied, &recs[0].changes));
        assert_eq!(applied.duct_h, 210.0);
        let after = compute_state(&applied).unwrap();
        assert_eq!(after.verdict, Verdict::Ok, "{}", after.summary);
        assert_eq!(Some(&after.summary), recs[0].result.as_ref().map(|r| &r.summary));
    }

    #[test]
    fn duct_drawing_tool_params_use_the_current_shape_and_sizes() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Duct;
        // Circle: every tool carries shape circle, D 350, D2 250 and its own geometry.
        let sec = st.duct_tool_params(PlaceTool::Section);
        assert_eq!(sec["kind"], json!("section"));
        assert_eq!(sec["shape"], json!("circle"));
        assert_eq!(sec["D"], json!(350.0));
        assert!(sec.get("angle").is_none());
        let run = st.duct_tool_params(PlaceTool::Run);
        assert_eq!(run["kind"], json!("run"));
        let el = st.duct_tool_params(PlaceTool::Elbow);
        assert_eq!(el["kind"], json!("elbow"));
        assert_eq!(el["angle"], json!(90.0));
        assert_eq!(el["k"], json!(1.5));
        let red = st.duct_tool_params(PlaceTool::Reducer);
        assert_eq!(red["kind"], json!("reducer"));
        assert_eq!(red["D2"], json!(250.0));
        assert_eq!(red["length"], json!(500.0));
        assert_eq!(red["eccentric"], json!(false));
        let route = st.duct_tool_params(PlaceTool::Route);
        assert_eq!(route["kind"], json!("route"));
        assert_eq!(route["k"], json!(1.5));
        assert_eq!(route["reducerLength"], json!(500.0));
        assert_eq!(route["D"], json!(350.0));
        assert_eq!(route["D2"], json!(250.0));
        // Rect: the same tools follow W×H and W2×H2; elbow angle preset 45° is passed through.
        st.duct_shape = DuctShape::Rect;
        st.duct_w = 500.0;
        st.duct_h = 300.0;
        st.duct_red_w2 = 400.0;
        st.duct_red_h2 = 250.0;
        st.duct_elbow_angle = 45.0;
        st.duct_red_ecc = true;
        let red = st.duct_tool_params(PlaceTool::Reducer);
        assert_eq!(red["shape"], json!("rect"));
        assert_eq!(red["W"], json!(500.0));
        assert_eq!(red["H"], json!(300.0));
        assert_eq!(red["W2"], json!(400.0));
        assert_eq!(red["H2"], json!(250.0));
        assert_eq!(red["eccentric"], json!(true));
        let el = st.duct_tool_params(PlaceTool::Elbow);
        assert_eq!(el["angle"], json!(45.0));
        assert_eq!(el["W"], json!(500.0));
        // 중심선 도구도 사각 W·H와 다른 쪽 W2·H2를 그대로 싣는다(빈 Enter Size 전환용).
        let route = st.duct_tool_params(PlaceTool::Route);
        assert_eq!(route["shape"], json!("rect"));
        assert_eq!(route["W"], json!(500.0));
        assert_eq!(route["H"], json!(300.0));
        assert_eq!(route["W2"], json!(400.0));
        assert_eq!(route["H2"], json!(250.0));
        // The tool sizes are exactly what the engine's placement entry point reads.
        assert!(st.duct_tool_params(PlaceTool::Route).get("tab").is_none(), "tool params are not the calculator params");
    }

    #[test]
    fn duct_shape_and_flow_changes_apply_back_to_the_palette_state() {
        let mut st = State::new(1, None);
        st.tab = CalcTab::Duct;
        assert!(apply_duct_change(&mut st, "shape", &json!("rect")));
        assert_eq!(st.duct_shape, DuctShape::Rect);
        assert!(apply_duct_change(&mut st, "W", &json!(500.0)));
        assert!(apply_duct_change(&mut st, "H", &json!(210.0)));
        assert!(apply_duct_change(&mut st, "vTarget", &json!(18.5)));
        assert!(apply_duct_change(&mut st, "dust", &json!("heavy")));
        assert_eq!(st.duct_dust, "heavy");
        assert!(apply_duct_change(&mut st, "material", &json!("stainless")));
        assert_eq!(st.duct_roughness_key, "stainless");
        assert_eq!(st.duct_eps, 0.015);
        assert!(apply_duct_change(&mut st, "flowMode", &json!("a2n")));
        assert!(!st.duct_flow_normal);
        assert!(!apply_duct_change(&mut st, "shape", &json!("triangle")));
        assert!(!apply_duct_change(&mut st, "dust", &json!("nope")));
        assert_eq!(st.params()["shape"], json!("rect"));
        assert_eq!(st.params()["W"], json!(500.0));
    }

    #[test]
    fn kscalc_duct_tab_button_starts_centerline_placement() {
        let _palette = lock_palette_open();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let raw = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(raw(), |ui| palette(&mut app, ui));
        out.textures_delta.clear();
        assert!(is_open(&ctx), "palette open");
        // Open on the duct tab with the route tool requested as if its button was pressed.
        let uid = drawing_uid(&app);
        let generation = CALC_GEN.load(Ordering::Relaxed);
        let mut st = State::new(generation, uid);
        st.open = true;
        st.tab = CalcTab::Duct;
        st.request_tool = Some(PlaceTool::Route);
        set_temp(&ctx, STATE_KEY, st);
        let mut out = ctx.run_ui(raw(), |ui| palette(&mut app, ui));
        out.textures_delta.clear();
        let st = temp::<State>(&ctx, STATE_KEY).expect("state");
        assert!(st.picking, "duct drawing placement started");
        assert_eq!(st.place_tool, PlaceTool::Route);
        assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("ductroute"));
        // 첫 점을 찍으면 [Size/Undo]가 항상 보인다 — Size로 직접 입력한 새 크기·Undo로 직전 점 취소.
        app.session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(0.0, 0.0))).unwrap();
        let prompt = app.session.prompt_text();
        assert!(prompt.contains("[Size/Undo]"), "centerline prompt shows Size/Undo: {prompt}");
        assert!(prompt.contains("Ø350"), "centerline starts with the calculator's D: {prompt}");
        // Clicking the same tool's button again cancels it.
        let mut st = temp::<State>(&ctx, STATE_KEY).expect("state");
        st.request_tool = Some(PlaceTool::Route);
        set_temp(&ctx, STATE_KEY, st);
        let mut out = ctx.run_ui(raw(), |ui| palette(&mut app, ui));
        out.textures_delta.clear();
        let st = temp::<State>(&ctx, STATE_KEY).expect("state");
        assert!(!st.picking, "second click of the same tool cancels the placement");
        assert!(app.session.running.is_none());
        // The palette stays open and the × button still closes it.
        assert!(is_open(&ctx));
        close(&ctx);
        assert!(!is_open(&ctx));
    }
}
