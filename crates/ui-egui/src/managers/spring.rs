//! The Compression Spring dialog (SPRING): pick the material (KS B 2402 presets), enter the wire
//! and coil dimensions and up to five compression lengths, see the live 2D spring side view, the
//! spring rate, Wahl-corrected shear stress and the OK / 주의 / NG verdict, and insert the 1:1
//! side view with its summary table into the drawing at a typed point or a canvas pick.
//!
//! Every calculation lives in the engine's pure `cmd::spring` module; this file only holds the
//! dialog state, the preview painter and the insert / canvas-pick actions.

use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_engine::cmd::sheetmetal::format_number;
use cadcraft_engine::cmd::spring::{
    KGF_TO_N, MATERIALS, MAX_STAGES, Material, SpringInput, SpringResult, SpringView, StressMode, Verdict, compute, default_stage_lengths,
    spring_text_width,
};
use cadcraft_geom::Vec2;
use egui::RichText;
use serde_json::{Map, Value, json};

use super::{CadApp, no_drawing, set_temp, temp};
use crate::theme::Tokens;

/// Bumped each time SPRING opens its dialog, so it starts fresh.
static SPRING_GEN: AtomicU32 = AtomicU32::new(0);

const STATE_KEY: &str = "spring_state";

// ---------------------------------------------------------------------------------------------
// Dialog state
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    material: Material,
    d: f64,
    mean_d: f64,
    n_active: f64,
    n_total: f64,
    free_length: f64,
    ground_ends: bool,
    view_mode: SpringView,
    stress_mode: StressMode,
    stress_ratio: f64,
    tau_allow_custom: f64,
    g_mpa: f64,
    sigma_b_mpa: f64,
    stage_count: usize,
    stages: [f64; MAX_STAGES],
    auto_stages: bool,
    at_x: f64,
    at_y: f64,
    error: Option<String>,
    picking: bool,
    pick_uid: Option<u64>,
    pick_count: usize,
}

impl State {
    fn new(generation: u32, uid: Option<u64>) -> Self {
        // The verified xlsx reference case: SWP-B, Ø2 wire, mean Ø20, Na 10, Nt 12, free length 80.
        let material = Material::SwpB;
        let d = 2.0;
        let n_total = 12.0;
        let free_length = 80.0;
        let g_mpa = material.g_mpa().unwrap_or(78_500.0);
        let sigma_b_mpa = material.sigma_b_mpa(d).unwrap_or(2010.0);
        let mut stages = [0.0; MAX_STAGES];
        if let Some(def) = default_stage_lengths(d, n_total, free_length) {
            for (i, v) in def.iter().enumerate().take(MAX_STAGES) {
                stages[i] = *v;
            }
        }
        State {
            generation,
            uid,
            material,
            d,
            mean_d: 20.0,
            n_active: 10.0,
            n_total,
            free_length,
            ground_ends: true,
            view_mode: SpringView::Side,
            stress_mode: StressMode::Static,
            stress_ratio: 0.45,
            tau_allow_custom: 0.45 * sigma_b_mpa,
            g_mpa,
            sigma_b_mpa,
            stage_count: MAX_STAGES,
            stages,
            auto_stages: true,
            at_x: 0.0,
            at_y: 0.0,
            error: None,
            picking: false,
            pick_uid: None,
            pick_count: 0,
        }
    }

    /// Apply the material preset's G and σb(d) to the current values.
    fn apply_preset(&mut self) {
        if let Some(g) = self.material.g_mpa() {
            self.g_mpa = g;
        }
        if let Some(sb) = self.material.sigma_b_mpa(self.d) {
            self.sigma_b_mpa = sb;
        }
    }

    fn active_stages(&self) -> Vec<f64> {
        self.stages[..self.stage_count.clamp(1, MAX_STAGES)].to_vec()
    }

    /// The engine input of the dialog.
    fn input(&self) -> SpringInput {
        let (stress_ratio, tau_allow_mpa) = match self.stress_mode {
            StressMode::Custom => (None, Some(self.tau_allow_custom)),
            _ => (Some(self.stress_ratio), None),
        };
        SpringInput {
            material: self.material,
            d: self.d,
            d_mean: self.mean_d,
            n_active: self.n_active,
            n_total: self.n_total,
            free_length: self.free_length,
            ground_ends: self.ground_ends,
            view_mode: self.view_mode,
            stress_mode: self.stress_mode,
            stress_ratio,
            tau_allow_mpa,
            g_mpa: self.g_mpa,
            sigma_b_mpa: self.sigma_b_mpa,
            stages: self.active_stages(),
        }
    }

    /// The `spring` command parameters (with or without `at`).
    fn params(&self, with_at: bool) -> Value {
        let mut m = Map::new();
        m.insert("material".into(), json!(self.material.key()));
        put(&mut m, "d", self.d);
        put(&mut m, "D", self.mean_d);
        put(&mut m, "Na", self.n_active);
        put(&mut m, "Nt", self.n_total);
        put(&mut m, "L", self.free_length);
        m.insert("ground_ends".into(), json!(self.ground_ends));
        m.insert("view_mode".into(), json!(self.view_mode.key()));
        m.insert("stress_mode".into(), json!(self.stress_mode.key()));
        match self.stress_mode {
            StressMode::Custom => put(&mut m, "tau_allow_mpa", self.tau_allow_custom),
            _ => put(&mut m, "stress_ratio", self.stress_ratio),
        }
        put(&mut m, "G", self.g_mpa / 1000.0);
        put(&mut m, "sigma_b", self.sigma_b_mpa);
        m.insert("B".into(), json!(self.active_stages()));
        if with_at {
            m.insert("at".into(), json!([self.at_x, self.at_y]));
        }
        Value::Object(m)
    }
}

fn put(m: &mut Map<String, Value>, key: &str, v: f64) {
    m.insert(key.into(), json!(v));
}

fn fmt(v: f64) -> String {
    format_number(v)
}

/// English UI names of the materials (translated through the i18n catalog).
fn material_ui_name(m: Material) -> &'static str {
    match m {
        Material::SwpB => "SWP-B (Piano wire B)",
        Material::SwpA => "SWP-A (Piano wire A)",
        Material::Swc => "SWC (Hard-drawn wire)",
        Material::Sus304Wpb => "SUS304-WPB (Stainless spring wire)",
        Material::Sup9 => "SUP9 (Alloy spring steel)",
        Material::Sup10 => "SUP10 (Alloy spring steel)",
        Material::Pbw => "PBW (Phosphor bronze)",
        Material::Custom => "User defined",
    }
}

/// English UI names of the stress conditions.
fn stress_mode_ui_name(m: StressMode) -> &'static str {
    match m {
        StressMode::Static => "Static (τ_allow = 0.45 σb)",
        StressMode::Dynamic => "Dynamic / repeated (τ_allow = 0.30 σb)",
        StressMode::Custom => "Direct input (τ_allow)",
    }
}

/// English UI names of the drawing views.
fn view_ui_name(v: SpringView) -> &'static str {
    match v {
        SpringView::Side => "Side view (external)",
        SpringView::HalfSection => "Half section (KS)",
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

/// Open the Compression Spring dialog afresh. Any interactive placement still running (from a
/// previous "Pick Point on Canvas" or another command such as SHEETMETAL) is cancelled so its
/// canvas preview cannot stay behind the dialog.
pub(super) fn open(app: &mut CadApp) {
    SPRING_GEN.fetch_add(1, Ordering::Relaxed);
    if app.session.running.is_some() {
        app.session.cancel();
    }
    app.ui.dialog = Some("spring".into());
}

// ---------------------------------------------------------------------------------------------
// Dialog actions
// ---------------------------------------------------------------------------------------------

/// Insert the dialog's spring into the drawing through the `spring` command; on error the dialog
/// stays open with the message.
fn insert_into_drawing(app: &mut CadApp, st: &mut State) -> bool {
    match app.run("spring", st.params(true)) {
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

/// Hide the dialog and start the interactive placement of the current spring on the canvas.
fn start_placement(app: &mut CadApp, ctx: &egui::Context, st: &mut State) -> bool {
    let uid = drawing_uid(app);
    let params = st.params(false);
    st.error = None;
    set_temp(ctx, STATE_KEY, st.clone());
    app.ui.dialog = None;
    match app.session.start_spring_placement(&params) {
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
            app.ui.dialog = Some("spring".into());
            false
        }
    }
}

/// Called each frame from [`crate::CadApp::logic`]: when a canvas placement started by the dialog
/// has ended, reopen the dialog if the pick was cancelled (nothing inserted); when the spring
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
        app.ui.dialog = Some("spring".into());
    }
}

// ---------------------------------------------------------------------------------------------
// Input panel
// ---------------------------------------------------------------------------------------------

fn dim_row(ui: &mut egui::Ui, label: &str, value: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>) -> bool {
    ui.horizontal(|ui| {
        let l = ui.label(crate::i18n::t(label));
        let changed = ui.add(egui::DragValue::new(value).speed(speed).range(range).max_decimals(3)).changed();
        l.on_hover_text(crate::i18n::t(label));
        changed
    })
    .inner
}

fn draw_inputs(ui: &mut egui::Ui, st: &mut State) {
    // Drawing view: external side view or KS half section.
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Drawing view"));
        egui::ComboBox::from_id_salt("spring_view_mode").selected_text(crate::i18n::t(view_ui_name(st.view_mode))).width(220.0).show_ui(ui, |ui| {
            for v in [SpringView::Side, SpringView::HalfSection] {
                if ui.selectable_label(st.view_mode == v, crate::i18n::t(view_ui_name(v))).clicked() {
                    st.view_mode = v;
                }
            }
        });
    });

    // Material preset.
    let mut mat_changed = false;
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Material"));
        egui::ComboBox::from_id_salt("spring_material").selected_text(crate::i18n::t(material_ui_name(st.material))).width(280.0).show_ui(ui, |ui| {
            for m in MATERIALS {
                if ui.selectable_label(st.material == m, crate::i18n::t(material_ui_name(m))).clicked() && st.material != m {
                    st.material = m;
                    mat_changed = true;
                }
            }
        });
    });
    if mat_changed {
        st.apply_preset();
    }

    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Shear modulus G (GPa)"));
        let mut g = st.g_mpa / 1000.0;
        if ui.add(egui::DragValue::new(&mut g).speed(0.1).range(0.1..=500.0).max_decimals(3)).changed() {
            st.g_mpa = g * 1000.0;
        }
        ui.label(RichText::new(format!("{} kgf/mm²", fmt(st.g_mpa / KGF_TO_N))).monospace());
    });
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Tensile strength σb (MPa)"));
        ui.add(egui::DragValue::new(&mut st.sigma_b_mpa).speed(5.0).range(1.0..=6000.0).max_decimals(2));
        if ui.button(crate::i18n::t("Load preset values")).clicked() {
            st.apply_preset();
        }
    });

    ui.separator();

    // Dimensions (D2 / D / D1 stay in sync).
    let mut d = st.d;
    if dim_row(ui, "Wire diameter d (mm)", &mut d, 0.05, 0.05..=60.0) {
        st.d = d;
        if st.material != Material::Custom {
            st.apply_preset();
        }
        if st.mean_d <= st.d {
            st.mean_d = 5.0 * st.d;
        }
    }
    let mut d2 = st.mean_d + st.d;
    if dim_row(ui, "Outer diameter D2 (mm)", &mut d2, 0.1, (2.0 * st.d + 0.01)..=5000.0) {
        st.mean_d = d2 - st.d;
    }
    let mut dm = st.mean_d;
    if dim_row(ui, "Mean diameter D (mm)", &mut dm, 0.1, (st.d + 0.005)..=4990.0) {
        st.mean_d = dm;
    }
    let mut d1 = st.mean_d - st.d;
    if dim_row(ui, "Inner diameter D1 (mm)", &mut d1, 0.1, 0.005..=(4990.0 - 2.0 * st.d).max(0.01)) {
        st.mean_d = d1 + st.d;
    }

    let mut na = st.n_active;
    if dim_row(ui, "Effective turns Na", &mut na, 0.1, 0.1..=st.n_total.max(0.1)) {
        st.n_active = na;
    }
    let mut nt = st.n_total;
    if dim_row(ui, "Total turns Nt", &mut nt, 0.1, st.n_active.max(0.1)..=1000.0) {
        st.n_total = nt;
    }
    let hs = (st.n_total + 1.0) * st.d;
    let mut l = st.free_length;
    if dim_row(ui, "Free length L (mm)", &mut l, 0.5, (hs + 0.1).min(9999.0)..=10000.0) {
        st.free_length = l;
    }
    ui.checkbox(&mut st.ground_ends, crate::i18n::t("Ground ends"))
        .on_hover_text(crate::i18n::t("Flatten the end coils (ground ends: theoretical Hs = Nt·d; calculated and drawn conservatively as (Nt+1)·d)"));
    if st.ground_ends {
        let ground = st.n_total * st.d;
        let conservative = (st.n_total + 1.0) * st.d;
        ui.label(RichText::new(format!("연마 기준 Hs = Nt·d = {} mm · 계산·표시는 보수적 (Nt+1)·d = {} mm", fmt(ground), fmt(conservative))).weak());
    }

    ui.separator();

    // Allowable-stress condition.
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Stress condition"));
        let prev = st.stress_mode;
        egui::ComboBox::from_id_salt("spring_stress_mode").selected_text(crate::i18n::t(stress_mode_ui_name(st.stress_mode))).width(280.0).show_ui(
            ui,
            |ui| {
                for m in [StressMode::Static, StressMode::Dynamic, StressMode::Custom] {
                    if ui.selectable_label(st.stress_mode == m, crate::i18n::t(stress_mode_ui_name(m))).clicked() {
                        st.stress_mode = m;
                    }
                }
            },
        );
        if st.stress_mode != prev {
            if let Some(r) = st.stress_mode.default_ratio() {
                st.stress_ratio = r;
            } else {
                st.tau_allow_custom = (st.stress_ratio * st.sigma_b_mpa).max(0.01);
            }
        }
    });
    match st.stress_mode {
        StressMode::Custom => {
            let mut t = st.tau_allow_custom;
            if dim_row(ui, "Allowable shear stress τ_allow (MPa)", &mut t, 5.0, 1.0..=10_000.0) {
                st.tau_allow_custom = t;
            }
        }
        _ => {
            let mut r = st.stress_ratio;
            if dim_row(ui, "Allowable stress ratio", &mut r, 0.01, 0.01..=1.0) {
                st.stress_ratio = r;
            }
            ui.label(
                RichText::new(format!(
                    "τ_allow = {} × {} = {} MPa",
                    fmt(st.stress_ratio),
                    fmt(st.sigma_b_mpa),
                    fmt(st.stress_ratio * st.sigma_b_mpa)
                ))
                .monospace(),
            );
        }
    }

    ui.separator();

    // Load stages B1..B5.
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("Load stages")).strong());
        ui.label(crate::i18n::t("Stage count"));
        ui.add(egui::DragValue::new(&mut st.stage_count).speed(0.05).range(1..=MAX_STAGES));
        ui.checkbox(&mut st.auto_stages, crate::i18n::t("Auto default"));
        if !st.auto_stages && ui.button(crate::i18n::t("Recalculate defaults")).clicked() {
            st.auto_stages = true;
        }
    });
    for i in 0..st.stage_count.clamp(1, MAX_STAGES) {
        let mut b = st.stages[i];
        let max_b = (st.free_length - 0.001).max(0.002);
        let free = st.free_length;
        ui.horizontal(|ui| {
            ui.label(format!("{} {}", i + 1, crate::i18n::t("Stage")));
            let r = ui
                .add(egui::DragValue::new(&mut b).speed(0.5).range(0.001..=max_b).max_decimals(3))
                .on_hover_text(crate::i18n::t("Compression length B (mm)"));
            if r.changed() {
                st.stages[i] = b;
                st.auto_stages = false;
            }
            ui.label(RichText::new(format!("δ = {} mm", fmt(free - b))).monospace());
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Results panel
// ---------------------------------------------------------------------------------------------

fn verdict_color(v: Verdict) -> egui::Color32 {
    match v {
        Verdict::Ok => egui::Color32::from_rgb(46, 139, 87),
        Verdict::Warn => egui::Color32::from_rgb(184, 128, 24),
        Verdict::Ng => egui::Color32::from_rgb(184, 60, 60),
    }
}

fn verdict_badge(ui: &mut egui::Ui, v: Verdict) {
    ui.label(RichText::new(format!(" {} ", v.label())).strong().color(egui::Color32::WHITE).background_color(verdict_color(v)));
}

fn draw_results(ui: &mut egui::Ui, res: &Result<SpringResult, String>, max_height: f32) {
    let tokens = Tokens::get();
    match res {
        Err(e) => {
            ui.label(RichText::new(e.as_str()).color(tokens.warn));
        }
        Ok(res) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Overall verdict")).strong());
                verdict_badge(ui, res.verdict);
                ui.label(
                    RichText::new(format!(
                        "C={} · K={} · L/D={} · k={} N/mm ({} kgf/mm)",
                        fmt(res.index),
                        fmt(res.wahl_k),
                        fmt(res.slenderness),
                        fmt(res.rate_n_mm),
                        fmt(res.rate_kgf_mm)
                    ))
                    .monospace(),
                );
            });
            ui.label(RichText::new(crate::i18n::t("Results")).strong());
            // Quantise the list height to whole rows (monospace line ~15 px + 3 px spacing) so
            // the scroll area does not cut a row in half.
            let row_pitch = 20.0_f32;
            let raw = (max_height * 0.42).clamp(100.0, 260.0);
            let rows = ((raw / row_pitch).floor() as usize).max(4);
            let list_h = rows as f32 * row_pitch + 8.0;
            egui::ScrollArea::vertical().id_salt("spring_results").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("spring_results_grid").num_columns(3).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                    for row in &res.rows {
                        ui.label(RichText::new(row.symbol.as_str()).monospace());
                        ui.label(row.label.as_str());
                        ui.label(RichText::new(row.text.as_str()).monospace());
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new(crate::i18n::t("Load stages (B, δ, P, τ)")).strong());
                egui::Grid::new("spring_stages_grid").num_columns(7).striped(true).spacing([8.0, 3.0]).show(ui, |ui| {
                    for h in ["Stage", "B (mm)", "δ (mm)", "P N (kgf)", "±5% (N)", "τ MPa (%)", "Verdict"] {
                        ui.label(RichText::new(crate::i18n::t(h)).strong());
                    }
                    ui.end_row();
                    for st in &res.stages {
                        ui.label(format!("{}", st.index));
                        ui.label(RichText::new(fmt(st.length)).monospace());
                        ui.label(RichText::new(fmt(st.deflection)).monospace());
                        ui.label(RichText::new(format!("{} ({})", fmt(st.load_n), fmt(st.load_kgf))).monospace());
                        ui.label(RichText::new(format!("{}~{}", fmt(st.load_low_n), fmt(st.load_high_n))).monospace());
                        ui.label(RichText::new(format!("{} ({}%)", fmt(st.shear_mpa), fmt(st.tau_over_allow * 100.0))).monospace());
                        verdict_badge(ui, st.verdict);
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Design checks")).strong());
            let checks_h = (max_height * 0.22).clamp(64.0, 150.0);
            egui::ScrollArea::vertical().id_salt("spring_checks").max_height(checks_h).auto_shrink([false, true]).show(ui, |ui| {
                for c in &res.checks {
                    ui.horizontal_wrapped(|ui| {
                        verdict_badge(ui, c.verdict);
                        ui.label(format!("{}: {}", c.label, c.message));
                    });
                }
                for note in &res.notes {
                    ui.label(RichText::new(note.as_str()).weak());
                }
            });
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Preview painter
// ---------------------------------------------------------------------------------------------

/// Paint the spring drawing: dimension lines / arrows / hatch (thin green), the wire outline
/// (crisp white), the dashed centre line (red) and the rotated dimension labels (yellow), all
/// fitted inside the drawing's preview bounds.
fn draw_preview(ui: &mut egui::Ui, res: &SpringResult, max_h: f32) {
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

    let b = res.drawing.preview_bounds;
    if !(b.width().is_finite() && b.height().is_finite()) || b.width() <= 0.0 || b.height() <= 0.0 {
        return;
    }
    let pad = 18.0_f32;
    let scale = ((rect.width() - 2.0 * pad).max(20.0) / b.width() as f32).min((rect.height() - 2.0 * pad).max(20.0) / b.height() as f32);
    let c = b.center();
    let mid = rect.center();
    let to_screen = |p: Vec2| egui::pos2(mid.x + (p.x - c.x) as f32 * scale, mid.y - (p.y - c.y) as f32 * scale);

    // Dimension lines, extension lines, arrowheads, leader and section hatch.
    let dim_color = egui::Color32::from_rgb(110, 210, 130);
    let dim_stroke = egui::Stroke::new((0.22 * scale).clamp(0.9, 1.4), dim_color);
    for line in &res.drawing.dims {
        if line.len() < 2 {
            continue;
        }
        let pts: Vec<egui::Pos2> = line.iter().map(|p| to_screen(*p)).collect();
        painter.add(egui::Shape::line(pts, dim_stroke));
    }
    // Wire outline and section circles.
    let outline_stroke = egui::Stroke::new(1.5, tokens.text);
    for line in &res.drawing.outline {
        if line.len() < 2 {
            continue;
        }
        let pts: Vec<egui::Pos2> = line.iter().map(|p| to_screen(*p)).collect();
        painter.add(egui::Shape::line(pts, outline_stroke));
    }
    // Centre line (dashed).
    let center_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(220, 90, 90));
    for line in &res.drawing.centerlines {
        if line.len() < 2 {
            continue;
        }
        let pts: Vec<egui::Pos2> = line.iter().map(|p| to_screen(*p)).collect();
        painter.extend(egui::Shape::dashed_line(&pts, center_stroke, 10.0, 5.0));
    }
    // Dimension labels (rotated labels read bottom to top like the CAD text entities).
    let text_color = egui::Color32::from_rgb(240, 208, 70);
    for l in &res.drawing.labels {
        let px = ((l.height as f32) * scale).clamp(9.0, 18.0);
        let font = egui::FontId::proportional(px);
        if l.rotation.abs() < 1e-6 {
            painter.text(to_screen(l.at), egui::Align2::LEFT_BOTTOM, l.text.as_str(), font, text_color);
        } else {
            let w = spring_text_width(&l.text, l.height);
            let dir = Vec2::new(l.rotation.cos(), l.rotation.sin());
            let up = Vec2::new(-l.rotation.sin(), l.rotation.cos());
            let center = l.at + dir * (w / 2.0) + up * (l.height / 2.0);
            let cs = to_screen(center);
            let galley = painter.layout_no_wrap(l.text.clone(), font, text_color);
            let sz = galley.size();
            // egui rotates clockwise radians about the top-left `pos`; a world CCW rotation
            // stays CCW on screen (y is flipped), so the angle is -rotation.
            let angle = -(l.rotation as f32);
            let (sa, ca) = angle.sin_cos();
            let half = egui::vec2(sz.x * 0.5, sz.y * 0.5);
            let off = egui::vec2(half.x * ca - half.y * sa, half.x * sa + half.y * ca);
            painter.add(egui::epaint::TextShape::new(cs - off, galley, text_color).with_angle(angle));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------------------------

/// The dialog's default size (px), about 15% smaller than the earlier 1120×720 so it leaves
/// breathing room on a 1280×720 / 1366×768 laptop screen.
const DIALOG_DEFAULT_SIZE: egui::Vec2 = egui::vec2(952.0, 612.0);
/// Share of the screen the dialog may grow to when resized; the rest is a margin around it.
const DIALOG_MAX_SCREEN_SHARE: f32 = 0.85;
/// Left input column width (px) and the minimum content width (px).
const LEFT_COLUMN_WIDTH: f32 = 400.0;
const MIN_CONTENT_WIDTH: f32 = 860.0;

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

/// The Compression Spring dialog.
pub(crate) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let uid = drawing_uid(app);
    let generation = SPRING_GEN.load(Ordering::Relaxed);
    let kept = temp::<State>(ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
    if app.session.doc().is_err() {
        no_drawing(ctx, crate::i18n::t("Compression Spring"), open);
        return;
    }
    let mut st = kept.unwrap_or_else(|| State::new(generation, uid));

    let mut insert_clicked = false;
    let mut pick_clicked = false;
    let mut close_clicked = false;

    let (constrain, max_size) = window_limits(ctx);
    let default_size = egui::vec2(DIALOG_DEFAULT_SIZE.x.min(max_size.x), DIALOG_DEFAULT_SIZE.y.min(max_size.y));
    // Height left for the dialog body once the title bar and bottom action bar are placed.
    let body_max_h = (max_size.y - 150.0).max(200.0);

    egui::Window::new(crate::i18n::t("Compression Spring"))
        .id(egui::Id::unique("spring_window"))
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
            // Default compression lengths follow the geometry while auto mode is on.
            if st.auto_stages
                && let Some(def) = default_stage_lengths(st.d, st.n_total, st.free_length)
            {
                for (i, v) in def.iter().enumerate().take(MAX_STAGES) {
                    st.stages[i] = *v;
                }
            }
            let mut computed: Option<Result<SpringResult, String>> = None;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(LEFT_COLUMN_WIDTH);
                    egui::ScrollArea::vertical().id_salt("spring_left").max_height(body_max_h).auto_shrink([false, true]).show(ui, |ui| {
                        draw_inputs(ui, &mut st);
                        let res = compute(&st.input());
                        ui.separator();
                        draw_results(ui, &res, body_max_h);
                        computed = Some(res);
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::t("Spring Preview")).strong());
                    match computed.as_ref() {
                        Some(Ok(res)) => draw_preview(ui, res, body_max_h),
                        Some(Err(e)) => {
                            ui.label(RichText::new(e.as_str()).color(Tokens::get().warn));
                        }
                        None => {}
                    }
                });
            });
            ui.separator();
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(Tokens::get().warn));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::t("Insertion point"));
                let xl = ui.label("X");
                ui.add(egui::DragValue::new(&mut st.at_x).speed(1.0).max_decimals(3)).labelled_by(xl.id);
                let yl = ui.label("Y");
                ui.add(egui::DragValue::new(&mut st.at_y).speed(1.0).max_decimals(3)).labelled_by(yl.id);
                insert_clicked = ui
                    .button(crate::i18n::t("Insert into Drawing"))
                    .on_hover_text(crate::i18n::t("Insert the 1:1 spring side view at the insertion point"))
                    .clicked();
                pick_clicked = ui
                    .button(crate::i18n::t("Pick Point on Canvas"))
                    .on_hover_text(crate::i18n::t("Hide this dialog and click the insertion point in the drawing"))
                    .clicked();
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
