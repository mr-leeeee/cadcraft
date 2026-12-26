//! 설계 계산기 팔레트 (`kscalc`): right-dock palette with 6 tabs — 볼트 체결력 · 축 설계 · 평행 키 ·
//! 베어링 수명 · 평기어 · V벨트. Every calculation lives in the engine's pure `cmd::ksparts::calc`;
//! this file holds the palette state, input widgets, the result/verdict box and the
//! "Insert Summary to Drawing" placement (a formatted 2-column table on the KSP layers).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{
    BOLT_GRADES, CalcResult, CalcTab, FRICTION_PRESETS, GEAR_MATERIALS, GEAR_MODULES, KEY_MATERIALS, SHAFT_MATERIALS, VBELT_SECTIONS, Verdict,
    bearing_rating, bearing_sizes, bolt_sizes, compute_calc_json, default_key_length, find_key, keyways, vbelt_section,
};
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
    }
}

fn tab_label(tab: CalcTab) -> &'static str {
    crate::i18n::t(tab_label_key(tab))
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
    // UI
    error: Option<String>,
    picking: bool,
    active_params: Option<Value>,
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
            error: None,
            picking: false,
            active_params: None,
        }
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

fn start_placement(app: &mut CadApp, st: &mut State) -> bool {
    let params = st.params();
    st.error = None;
    match app.session.start_kscalc_placement(&params) {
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

/// Called each logic frame: when the `kscalc` placement started from the palette has ended, clear
/// the palette's placing flag. The docked palette stays open.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.picking {
        return;
    }
    if app.session.running.as_ref().map(|r| r.id.as_str()) != Some("kscalc") {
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
            let grades: Vec<String> = BOLT_GRADES.iter().map(|g| g.key.to_string()).collect();
            if let Some(g) = combo_row(ui, "ksc_bolt_grade", crate::i18n::t("Property class"), &st.bolt_grade, &grades) {
                st.bolt_grade = g;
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
            if let Some(pick) = combo_row(ui, "ksc_shaft_mat", crate::i18n::t("Shaft material"), &disp, &mats) {
                if let Some((key, _)) = pick.split_once('|') {
                    st.shaft_material = key.to_string();
                    if let Some(m) = SHAFT_MATERIALS.iter().find(|m| m.key == key) {
                        st.shaft_tau = m.tau_a;
                    }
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
            if let Some(pick) = combo_row(ui, "ksc_gear_mat", crate::i18n::t("Gear material"), &disp, &mats) {
                if let Some((key, _)) = pick.split_once('|') {
                    st.gear_material = key.to_string();
                    if let Some((_, _, sa)) = GEAR_MATERIALS.iter().find(|(k, _, _)| *k == key) {
                        st.gear_sigma = *sa;
                    }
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
    }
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

    // Sync with the interactive table placement.
    if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) != Some("kscalc") {
        st.picking = false;
        st.active_params = None;
    }
    let params = st.params();
    if st.picking && st.active_params.as_ref() != Some(&params) {
        let _ = start_placement(app, &mut st);
    }

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut insert_clicked = false;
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
                });
            });
            ui.separator();
            // 6 tabs in two rows of three.
            let spacing = ui.spacing().item_spacing.x;
            let w = ((ui.available_width() - 2.0 * spacing) / 3.0).max(60.0);
            for row in CalcTab::ALL.chunks(3) {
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
                    draw_inputs(ui, &mut st);
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new(crate::i18n::t("Results")).strong().color(t.text));
                    let computed = compute_state(&st);
                    draw_result(ui, &computed);
                    ui.add_space(4.0);
                    ui.label(RichText::new(crate::i18n::t("Wheel: zoom · Drag: pan · Double-click: fit")).weak());
                    computed
                })
                .inner;
            ui.separator();
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(t.warn));
            }
            let ok = computed.is_ok() || st.picking;
            let label = if st.picking { crate::i18n::t("Placing table... (Esc ends)") } else { crate::i18n::t("Insert Summary to Drawing") };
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
        if st.picking && app.session.running.as_ref().map(|r| r.id.as_str()) == Some("kscalc") {
            app.session.cancel();
        }
        st.picking = false;
        st.active_params = None;
        st.open = false;
    } else if insert_clicked {
        if st.picking {
            if app.session.running.as_ref().map(|r| r.id.as_str()) == Some("kscalc") {
                app.session.cancel();
            }
            st.picking = false;
            st.active_params = None;
        } else {
            start_placement(app, &mut st);
        }
    }
    // Remember nothing across frames except the placement flag.
    set_temp(&ctx, STATE_KEY, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_state_params_cover_six_tabs_and_compute() {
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
    fn kscalc_palette_renders_six_tab_switching_and_starts_table_placement() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx), "kscalc opened the palette");
        // Switch through all 6 tabs by clicking the tab buttons.
        for tab in CalcTab::ALL {
            let label = crate::i18n::t(tab_label_key(tab));
            h.get_by_label(label).click();
            h.run_steps(2);
            let st = temp::<State>(&h.ctx, STATE_KEY).expect("state");
            assert_eq!(st.tab, tab, "tab switch to {label}");
            assert!(compute_state(&st).is_ok(), "{tab:?} computes");
        }
        // Back to bolt and start the summary-table placement.
        h.get_by_label(crate::i18n::t(tab_label_key(CalcTab::Bolt))).click();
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
}
