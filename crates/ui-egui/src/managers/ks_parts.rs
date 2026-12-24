//! The KS Parts Library dialog (KSPARTS): pick a fastener (hex bolts, hex nut, plain/spring washer,
//! socket head cap screw; KS annex or ISO series) or a KS D 3502 H-beam, see the live 1:1 mm
//! preview with zoom/pan and the dimension summary, then press `도면 삽입` to hide the dialog and
//! click the base point in the drawing (the same canvas-pick flow as SHEETMETAL and SPRING).
//!
//! Every calculation and the drawing geometry live in the engine's `cmd::ksparts`; this file holds
//! the dialog state, the preview painter and the placement actions.

use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{
    self, FastenerInput, HBEAM_GROUPS, HBeamGroup, HBeamInput, InsertMode, KINDS, KsCheck, KsDrawing, PartKind, Series, Verdict, default_bolt_length,
    find_fastener, hbeam_names, min_set_length, set_missing, sizes_of,
};
use cadcraft_geom::Vec2;
use egui::RichText;
use serde_json::{Value, json};

use super::{CadApp, no_drawing, set_temp, temp};
use crate::theme::Tokens;

/// Bumped each time the dialog opens, so it starts fresh.
static KS_PARTS_GEN: AtomicU32 = AtomicU32::new(0);

const STATE_KEY: &str = "ks_parts_state";

// ---------------------------------------------------------------------------------------------
// Dialog state
// ---------------------------------------------------------------------------------------------

/// Dialog category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    /// bolts, nuts, washers, socket screws.
    Fastener,
    /// KS D 3502 H-beams (and I-beams).
    HBeam,
}

/// The computed preview of the current state.
enum Preview {
    Fastener(Box<ksparts::FastenerResult>),
    HBeam(Box<ksparts::HBeamResult>),
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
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
    zoom: f32,
    pan: egui::Vec2,
    error: Option<String>,
    picking: bool,
    pick_uid: Option<u64>,
    pick_count: usize,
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
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            error: None,
            picking: false,
            pick_uid: None,
            pick_count: 0,
        }
    }

    /// The `ksparts` parameters for the current choices (no `at`: placement clicks the point).
    fn params(&self) -> Value {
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
                Value::Object(m)
            }
            Category::HBeam => json!({ "category": "hbeam", "name": self.beam_name, "length": self.beam_length }),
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
        }
    }

    fn hbeam_input(&self) -> HBeamInput {
        HBeamInput { name: self.beam_name.clone(), length: self.beam_length }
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

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }
}

fn compute_state(st: &State) -> Result<Preview, String> {
    match st.category {
        Category::Fastener => ksparts::compute_fastener(&st.fastener_input()).map(|r| Preview::Fastener(Box::new(r))),
        Category::HBeam => ksparts::compute_hbeam(&st.hbeam_input()).map(|r| Preview::HBeam(Box::new(r))),
    }
}

fn preview_parts(p: &Preview) -> (&str, &KsDrawing, &[KsCheck]) {
    match p {
        Preview::Fastener(r) => (&r.title, &r.drawing, &r.checks),
        Preview::HBeam(r) => (&r.title, &r.drawing, &r.checks),
    }
}

fn preview_summary(p: &Preview) -> &[String] {
    match p {
        Preview::Fastener(r) => &r.summary,
        Preview::HBeam(r) => &r.summary,
    }
}

fn preview_verdict(p: &Preview) -> Verdict {
    match p {
        Preview::Fastener(r) => r.verdict,
        Preview::HBeam(r) => r.verdict,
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

/// Open the KS Parts dialog afresh. Any interactive placement still running is cancelled so its
/// canvas preview cannot stay behind the dialog.
pub(crate) fn open(app: &mut CadApp) {
    KS_PARTS_GEN.fetch_add(1, Ordering::Relaxed);
    if app.session.running.is_some() {
        app.session.cancel();
    }
    app.ui.dialog = Some("ksparts".into());
}

// ---------------------------------------------------------------------------------------------
// Placement actions
// ---------------------------------------------------------------------------------------------

/// Hide the dialog and start the interactive placement of the current part on the canvas.
fn start_placement(app: &mut CadApp, ctx: &egui::Context, st: &mut State) -> bool {
    let uid = drawing_uid(app);
    let params = st.params();
    st.error = None;
    set_temp(ctx, STATE_KEY, st.clone());
    app.ui.dialog = None;
    match app.session.start_ksparts_placement(&params) {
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
            app.ui.dialog = Some("ksparts".into());
            false
        }
    }
}

/// Called each frame from `CadApp::logic`: when a canvas placement started by the dialog has ended,
/// reopen the dialog if the pick was cancelled (nothing inserted); when it was placed the dialog
/// stays closed.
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
        app.ui.dialog = Some("ksparts".into());
    }
}

// ---------------------------------------------------------------------------------------------
// Input panel
// ---------------------------------------------------------------------------------------------

fn kind_ui_name(kind: PartKind) -> &'static str {
    match kind {
        PartKind::HexBoltPartial => "Hex bolt (part thread)",
        PartKind::HexBoltFull => "Hex bolt (full thread)",
        PartKind::HexNut => "Hex nut",
        PartKind::PlainWasher => "Plain washer",
        PartKind::SpringWasher => "Spring lock washer",
        PartKind::SocketScrew => "Socket head cap screw (L-wrench bolt)",
    }
}

fn category_ui_name(c: Category) -> &'static str {
    match c {
        Category::Fastener => "Fasteners",
        Category::HBeam => "H-Beam",
    }
}

fn draw_fastener_inputs(ui: &mut egui::Ui, st: &mut State) {
    // Standard series (KS annex = DIN family vs ISO).
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Standard series"));
        for series in [Series::Ks, Series::Iso] {
            let name = match series {
                Series::Ks => crate::i18n::t("KS Annex"),
                Series::Iso => "ISO",
            };
            if ui.selectable_label(st.series == series, name).clicked() && st.series != series {
                st.series = series;
                st.normalize_fastener();
                st.reset_view();
            }
        }
    });
    // Part kind.
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Part kind"));
        egui::ComboBox::from_id_salt("ks_parts_kind").selected_text(crate::i18n::t(kind_ui_name(st.kind))).width(230.0).show_ui(ui, |ui| {
            for kind in KINDS {
                if ui.selectable_label(st.kind == kind, crate::i18n::t(kind_ui_name(kind))).clicked() && st.kind != kind {
                    st.kind = kind;
                    st.normalize_fastener();
                    st.mode = if kind.supports_set() { st.mode } else { InsertMode::Single };
                    st.reset_view();
                }
            }
        });
    });
    // Call size.
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Call size"));
        egui::ComboBox::from_id_salt("ks_parts_size").selected_text(st.size.as_str()).width(110.0).show_ui(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("ks_parts_size_list").max_height(260.0).show(ui, |ui| {
                for size in st.sizes() {
                    if ui.selectable_label(st.size == size, size).clicked() && st.size != size {
                        st.size = size.to_string();
                        st.normalize_fastener();
                        st.reset_view();
                    }
                }
            });
        });
        ui.label(RichText::new(st.kind.standard(st.series)).weak());
    });
    if st.kind.is_bolt_like() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::t("Length L (mm)"));
            if ui.add(egui::DragValue::new(&mut st.length).speed(1.0).range(1.0..=5000.0).max_decimals(1)).changed() {
                st.error = None;
            }
        });
        ui.label(RichText::new(crate::i18n::t("Thread: KS simple line")).weak());
    }
    if st.kind.supports_set() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::t("Insert mode"));
            for mode in [InsertMode::Single, InsertMode::Set] {
                let label = match mode {
                    InsertMode::Single => crate::i18n::t("Single part"),
                    InsertMode::Set => crate::i18n::t("Set assembly"),
                };
                let missing = set_missing(st.kind, st.series, &st.size);
                let enabled = mode == InsertMode::Single || missing.is_empty();
                let resp = ui.add_enabled(enabled, egui::Button::new(label).selected(st.mode == mode));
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
                }
            }
        });
        if st.mode == InsertMode::Set {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::t("Plate thickness T (mm)"));
                ui.add(egui::DragValue::new(&mut st.plate_t).speed(0.5).range(0.1..=1000.0).max_decimals(2));
            });
            if let Some(min_l) = min_set_length(st.kind, st.series, &st.size, st.plate_t) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::tf!("Min recommended L = {l} mm", l = ks_parts_number(min_l))).monospace());
                    if ui.button(crate::i18n::t("Use min L")).clicked() {
                        st.length = min_l;
                        st.error = None;
                    }
                });
            }
        }
    }
}

fn ks_parts_number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn draw_hbeam_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Group"));
        let text = match st.beam_group {
            None => crate::i18n::t("All").to_string(),
            Some(g) => g.label().to_string(),
        };
        egui::ComboBox::from_id_salt("ks_parts_beam_group").selected_text(text).width(200.0).show_ui(ui, |ui| {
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
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Section"));
        egui::ComboBox::from_id_salt("ks_parts_beam_name").selected_text(st.beam_name.as_str()).width(200.0).show_ui(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("ks_parts_beam_list").max_height(280.0).show(ui, |ui| {
                for name in hbeam_names(st.beam_group) {
                    if ui.selectable_label(st.beam_name == name, name).clicked() && st.beam_name != name {
                        st.beam_name = name.to_string();
                        st.reset_view();
                    }
                }
            });
        });
    });
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Beam length (mm, 0 = section only)"));
        if ui.add(egui::DragValue::new(&mut st.beam_length).speed(10.0).range(0.0..=30000.0).max_decimals(0)).changed() {
            st.error = None;
        }
    });
    ui.label(RichText::new(crate::i18n::t("KS D 3502 section with fillet arcs, 1:1 mm")).weak());
}

fn draw_inputs(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::t("Category")).strong());
        for c in [Category::Fastener, Category::HBeam] {
            if ui.add(egui::Button::new(crate::i18n::t(category_ui_name(c))).selected(st.category == c)).clicked() && st.category != c {
                st.category = c;
                st.error = None;
                st.reset_view();
            }
        }
    });
    ui.separator();
    match st.category {
        Category::Fastener => draw_fastener_inputs(ui, st),
        Category::HBeam => draw_hbeam_inputs(ui, st),
    }
}

// ---------------------------------------------------------------------------------------------
// Summary and checks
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

fn draw_summary(ui: &mut egui::Ui, computed: &Result<Preview, String>) {
    let t = Tokens::get();
    match computed {
        Err(e) => {
            ui.label(RichText::new(e.as_str()).color(t.warn));
        }
        Ok(p) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Summary")).strong());
                verdict_badge(ui, preview_verdict(p));
            });
            for line in preview_summary(p) {
                ui.label(RichText::new(line.as_str()).monospace());
            }
        }
    }
}

fn draw_checks(ui: &mut egui::Ui, checks: &[KsCheck], max_h: f32) {
    ui.label(RichText::new(crate::i18n::t("Design checks")).strong());
    egui::ScrollArea::vertical().id_salt("ks_parts_checks").max_height(max_h.clamp(44.0, 110.0)).auto_shrink([false, true]).show(ui, |ui| {
        for c in checks {
            ui.horizontal_wrapped(|ui| {
                verdict_badge(ui, c.verdict);
                ui.label(format!("{}: {}", c.label, c.message));
            });
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Preview painter
// ---------------------------------------------------------------------------------------------

/// Paint the KSPARTS geometry: outer lines, thin lines (thread roots, hidden lines, hatch),
/// dash-dot centre lines, green dimensions and yellow labels, with zoom/pan from the wheel and drag.
fn draw_preview(ui: &mut egui::Ui, st: &mut State, drawing: &KsDrawing, max_h: f32) {
    let tokens = Tokens::get();
    let avail = ui.available_size();
    let h = (max_h - 96.0).clamp(220.0, 520.0);
    let size = egui::vec2(avail.x.max(300.0), h);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, tokens.field);
    painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, tokens.border), egui::StrokeKind::Inside);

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
    let pad = 14.0_f32;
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
    let thin_stroke = egui::Stroke::new((0.10 * scale).clamp(0.8, 1.3), egui::Color32::from_rgb(120, 180, 220));
    for line in &drawing.thin {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(line.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), thin_stroke));
        }
    }
    // Centre lines (dash-dot; the CAD linetype carries the pattern).
    let center_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(220, 90, 90));
    for line in &drawing.center {
        if line.len() >= 2 {
            let pts: Vec<egui::Pos2> = line.iter().map(|p| to_screen(*p)).collect();
            painter.extend(egui::Shape::dashed_line(&pts, center_stroke, 8.0, 4.0));
        }
    }
    // Dimensions and arrowheads.
    let dim_color = egui::Color32::from_rgb(110, 210, 130);
    let dim_stroke = egui::Stroke::new((0.10 * scale).clamp(0.8, 1.3), dim_color);
    for line in &drawing.dims {
        if line.len() >= 2 {
            painter.add(egui::Shape::line(line.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), dim_stroke));
        }
    }
    // Labels (horizontal or rotated 90° CCW like the CAD text entities).
    let text_color = egui::Color32::from_rgb(240, 208, 70);
    for l in &drawing.labels {
        let px = ((l.height as f32) * scale).clamp(7.0, 26.0);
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

// ---------------------------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------------------------

/// The dialog's default size (px), matching the smaller Sheet Metal / Spring dialogs.
const DIALOG_DEFAULT_SIZE: egui::Vec2 = egui::vec2(952.0, 612.0);
/// Share of the screen the dialog may grow to when resized; the rest is a margin around it.
const DIALOG_MAX_SCREEN_SHARE: f32 = 0.85;
/// Left input column width (px) and the minimum content width (px).
const LEFT_COLUMN_WIDTH: f32 = 330.0;
const MIN_CONTENT_WIDTH: f32 = 860.0;

/// Usable dialog size limits for the current screen (same clamp as the Spring dialog).
fn window_limits(ctx: &egui::Context) -> (egui::Rect, egui::Vec2) {
    let screen = ctx.content_rect();
    let constrain = screen.shrink(8.0);
    let max_size = egui::vec2(
        ((constrain.width() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(480.0),
        ((constrain.height() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(320.0),
    );
    (constrain, max_size)
}

/// The KS Parts Library dialog.
pub(crate) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let uid = drawing_uid(app);
    let generation = KS_PARTS_GEN.load(Ordering::Relaxed);
    let kept = temp::<State>(ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
    if app.session.doc().is_err() {
        no_drawing(ctx, crate::i18n::t("KS Parts Library"), open);
        return;
    }
    let mut st = kept.unwrap_or_else(|| State::new(generation, uid));

    let mut insert_clicked = false;
    let mut close_clicked = false;

    let (constrain, max_size) = window_limits(ctx);
    let default_size = egui::vec2(DIALOG_DEFAULT_SIZE.x.min(max_size.x), DIALOG_DEFAULT_SIZE.y.min(max_size.y));
    let body_max_h = (max_size.y - 150.0).max(200.0);

    egui::Window::new(crate::i18n::t("KS Parts Library"))
        .id(egui::Id::unique("ks_parts_window"))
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
            ui.horizontal_top(|ui| {
                let mut computed: Option<Result<Preview, String>> = None;
                ui.vertical(|ui| {
                    ui.set_width(LEFT_COLUMN_WIDTH);
                    egui::ScrollArea::vertical().id_salt("ks_parts_left").max_height(body_max_h).auto_shrink([false, true]).show(ui, |ui| {
                        draw_inputs(ui, &mut st);
                        let res = compute_state(&st);
                        ui.separator();
                        draw_summary(ui, &res);
                        computed = Some(res);
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    let preview = computed.as_ref();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::t("Preview")).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("+").on_hover_text(crate::i18n::t("Zoom in")).clicked() {
                                st.zoom = (st.zoom * 1.25).clamp(0.2, 200.0);
                            }
                            if ui.small_button("−").on_hover_text(crate::i18n::t("Zoom out")).clicked() {
                                st.zoom = (st.zoom / 1.25).clamp(0.2, 200.0);
                            }
                            if ui.button(crate::i18n::t("Fit")).clicked() {
                                st.reset_view();
                            }
                            ui.label(RichText::new(format!("{:.0}%", st.zoom * 100.0)).monospace());
                        });
                    });
                    ui.label(RichText::new(crate::i18n::t("Wheel: zoom · Drag: pan · Double-click: fit")).weak());
                    match preview {
                        Some(Ok(p)) => {
                            let (title, drawing, checks) = preview_parts(p);
                            ui.label(RichText::new(title).monospace().weak());
                            draw_preview(ui, &mut st, drawing, body_max_h);
                            draw_checks(ui, checks, body_max_h - 96.0 - 60.0);
                        }
                        Some(Err(e)) => {
                            ui.add_space(24.0);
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
                let ok = compute_state(&st).is_ok();
                insert_clicked = ui
                    .add_enabled(ok, egui::Button::new(crate::i18n::t("Insert into Drawing (1:1)")))
                    .on_hover_text(crate::i18n::t("Hide this dialog and click the base point in the drawing to place it 1:1 (Esc cancels)"))
                    .on_disabled_hover_text(crate::i18n::t("Fix the input first"))
                    .clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close_clicked = ui.button(crate::i18n::t("Close")).clicked();
                });
            });
        });

    if close_clicked {
        *open = false;
    }
    if insert_clicked {
        start_placement(app, ctx, &mut st);
    }
    set_temp(ctx, STATE_KEY, st);
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
