//! 상세도 팔레트 (`ksdetail` / `detailview`): right-dock palette that creates a 2D magnified detail
//! view from a circular or rectangular source region through the engine's `detailview` command.
//! Shows the resulting DIMLFAC / dimension style (`KS_DETAIL_<label>_<S:1>`) and automatically
//! advances the label letter (A → B → C …) for the next detail.
//!
//! `도면에서 영역 지정` starts the engine's interactive pick ([`DetailPickHandle`]):
//! click the source center (circle) or first corner (rect), the edge/opposite corner, then the
//! placement center — Enter accepts the suggested non-overlapping spot. The palette's numeric
//! fields stay available for fine-tuning, and while `배치 자동` is on the target follows
//! [`suggested_target`] (right of the source with a clear gap) so the source callout and
//! the magnified boundary never overlap.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use cadcraft_engine::cmd::ksparts::{DetailPickHandle, DetailWindow, suggested_target};
use cadcraft_geom::Vec2;
use egui::{Color32, RichText, Stroke, vec2};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::theme::Tokens;

static DETAIL_GEN: AtomicU32 = AtomicU32::new(0);
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);

const STATE_KEY: &str = "ks_detail_state";
const PALETTE_WIDTH: f32 = 320.0;
const PALETTE_MARGIN_X: i8 = 10;
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);
/// The prominent `도면에서 영역 지정` pick button (a green that stands apart from the blue create button).
const PICK_GREEN: Color32 = Color32::from_rgb(0x1f, 0x8a, 0x4c);

/// Scale presets offered as buttons.
pub const SCALE_PRESETS: [f64; 4] = [2.0, 3.0, 5.0, 10.0];

/// Whether the detail-view palette is open.
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    temp::<State>(ctx, STATE_KEY).is_some_and(|s| s.open)
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    open: bool,
    source_x: f64,
    source_y: f64,
    rect_window: bool,
    radius: f64,
    width: f64,
    height: f64,
    target_x: f64,
    target_y: f64,
    /// The target follows the suggested non-overlapping placement (until the user edits it or picks one).
    target_auto: bool,
    scale: f64,
    label: String,
    text_height: f64,
    error: Option<String>,
    last: Option<String>,
    /// The running interactive pick (engine `detailview` command), if any.
    pick: Option<DetailPickHandle>,
    /// Current pick step read from the handle (1-3; 0 when not picking).
    pick_step: u8,
    /// Latest note of the pick (e.g. the window held no geometry).
    pick_message: Option<String>,
}

impl State {
    fn new(generation: u32, uid: Option<u64>) -> Self {
        State {
            generation,
            uid,
            open: false,
            source_x: 0.0,
            source_y: 0.0,
            rect_window: false,
            radius: 10.0,
            width: 20.0,
            height: 12.0,
            target_x: 50.0,
            target_y: 0.0,
            target_auto: true,
            scale: 2.0,
            label: "A".into(),
            text_height: 3.5,
            error: None,
            last: None,
            pick: None,
            pick_step: 0,
            pick_message: None,
        }
    }

    fn params(&self) -> Value {
        let mut v = json!({
            "source": [self.source_x, self.source_y],
            "target": [self.target_x, self.target_y],
            "scale": self.scale,
            "label": self.label.trim(),
            "textHeight": self.text_height,
        });
        if self.rect_window {
            v["window"] = json!("rect");
            v["width"] = json!(self.width);
            v["height"] = json!(self.height);
        } else {
            v["window"] = json!("circle");
            v["radius"] = json!(self.radius);
        }
        v
    }

    /// Parameters of the interactive pick: the window shape, magnification, label and title height.
    /// The source region and placement come from the clicks.
    fn pick_params(&self) -> Value {
        let label = self.label.trim();
        json!({
            "window": if self.rect_window { "rect" } else { "circle" },
            "scale": self.scale,
            "label": if label.is_empty() { "A" } else { label },
            "textHeight": self.text_height,
        })
    }

    fn window(&self) -> DetailWindow {
        if self.rect_window { DetailWindow::Rect { width: self.width, height: self.height } } else { DetailWindow::Circle { radius: self.radius } }
    }

    /// The suggested non-overlapping placement for the current source / window / scale.
    fn suggestion(&self) -> (f64, f64) {
        let t = suggested_target(Vec2::new(self.source_x, self.source_y), &self.window(), self.scale);
        (t.x, t.y)
    }

    /// Advance the label letter A→B→C (other labels stay as typed).
    fn advance_label(&mut self) {
        let t = self.label.trim();
        let mut chars = t.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && c.is_ascii_uppercase()
            && c < 'Z'
        {
            self.label = ((c as u8 + 1) as char).to_string();
        }
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

pub(crate) fn open(_app: &mut CadApp) {
    OPEN_REQUEST.store(true, Ordering::Relaxed);
}

/// Close the detail palette if it is open.
pub(crate) fn close(ctx: &egui::Context) {
    if let Some(mut st) = temp::<State>(ctx, STATE_KEY)
        && st.open
    {
        st.open = false;
        set_temp(ctx, STATE_KEY, st);
    }
}

fn selectable(ui: &mut egui::Ui, active: bool, text: &str) -> egui::Response {
    let t = Tokens::get();
    let rich = RichText::new(text).color(if active { Color32::WHITE } else { t.text });
    ui.add(egui::Button::new(rich).fill(if active { ACTIVE_BLUE } else { t.control }).stroke(Stroke::NONE).min_size(vec2(0.0, 24.0)))
}

fn num_field(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    suffix: &str,
    decimals: usize,
) -> egui::Response {
    ui.label(RichText::new(label).weak());
    ui.add(egui::DragValue::new(value).speed(speed).range(range).max_decimals(decimals).suffix(suffix))
}

fn scale_text(s: f64) -> String {
    let v = format!("{s:.3}");
    format!("{}:1", v.trim_end_matches('0').trim_end_matches('.'))
}

/// The result line shown after a detail was created.
fn result_note(v: &Value) -> String {
    let label = v["label"].as_str().unwrap_or("A").to_string();
    let scale_label = v["scaleLabel"].as_str().unwrap_or("").to_string();
    let dimlfac = v["dimlfac"].as_f64().unwrap_or(0.0);
    let dim_style = v["dimStyle"].as_str().unwrap_or("").to_string();
    let n = v["scaledShapes"].as_u64().unwrap_or(0);
    format!(
        "{} ({}): {} shapes · DIMLFAC {} · {}",
        crate::tf!("Detail {label}", label = label),
        scale_label,
        n,
        format!("{dimlfac:.4}").trim_end_matches('0').trim_end_matches('.'),
        dim_style
    )
}

/// Copy the created detail's settings back into the palette (source, window, target, result note)
/// and advance the label letter. `from_pick` stops the target from following the suggestion so
/// the placement the user clicked is kept.
fn apply_result(st: &mut State, v: &Value, from_pick: bool) {
    if let Some(a) = v["source"].as_array()
        && a.len() == 2
    {
        if let Some(x) = a[0].as_f64() {
            st.source_x = x;
        }
        if let Some(y) = a[1].as_f64() {
            st.source_y = y;
        }
    }
    match v["window"]["kind"].as_str() {
        Some("rect") => {
            st.rect_window = true;
            if let Some(w) = v["window"]["width"].as_f64() {
                st.width = w;
            }
            if let Some(h) = v["window"]["height"].as_f64() {
                st.height = h;
            }
        }
        _ => {
            st.rect_window = false;
            if let Some(r) = v["window"]["radius"].as_f64() {
                st.radius = r;
            }
        }
    }
    if let Some(a) = v["target"].as_array()
        && a.len() == 2
    {
        if let Some(x) = a[0].as_f64() {
            st.target_x = x;
        }
        if let Some(y) = a[1].as_f64() {
            st.target_y = y;
        }
    }
    if let Some(s) = v["scale"].as_f64() {
        st.scale = s;
    }
    if let Some(l) = v["label"].as_str() {
        st.label = l.to_string();
    }
    if from_pick {
        st.target_auto = false;
    }
    st.last = Some(result_note(v));
    st.error = None;
    st.advance_label();
}

fn create_detail(app: &mut CadApp, st: &mut State) {
    st.error = None;
    let params = st.params();
    match app.run("detailview", params) {
        Ok(v) => apply_result(st, &v, false),
        Err(e) => {
            st.last = None;
            st.error = Some(e);
        }
    }
}

/// Start the engine's interactive pick (source center/corner → edge/opposite corner → placement).
fn start_pick(app: &mut CadApp, st: &mut State) {
    st.error = None;
    st.last = None;
    st.pick_message = None;
    match app.session.start_detail_pick(&st.pick_params()) {
        Ok(handle) => {
            st.pick = Some(handle);
            st.pick_step = 1;
        }
        Err(e) => {
            st.pick = None;
            st.pick_step = 0;
            st.error = Some(e.to_string());
        }
    }
}

/// Follow the interactive pick: show its step/message and, once it finished, copy the created
/// detail's settings into the palette (or show its error).
fn sync_pick(app: &CadApp, st: &mut State) {
    let Some(handle) = st.pick.clone() else { return };
    let status = handle.lock().map(|s| s.clone()).unwrap_or_default();
    st.pick_step = status.step;
    st.pick_message = status.message.clone();
    if !status.finished {
        if !app.session.running.as_ref().is_some_and(|r| r.id == "detailview") {
            st.pick = None;
            st.pick_step = 0;
        }
        return;
    }
    st.pick = None;
    st.pick_step = 0;
    if let Some(v) = status.result.as_ref() {
        apply_result(st, v, true);
        st.pick_message = None;
    } else if status.cancelled {
        st.pick_message = None;
    } else if let Some(err) = status.error.as_ref() {
        st.last = None;
        st.error = Some(err.clone());
    }
}

/// Called each logic frame: sync the running detail pick's progress/result into the palette state.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if st.pick.is_none() {
        return;
    }
    sync_pick(app, &mut st);
    set_temp(ctx, STATE_KEY, st);
}

/// The step hint shown under the pick button while a pick is running.
fn pick_hint(st: &State) -> Option<String> {
    let key = match st.pick_step {
        1 if st.rect_window => "Step 1/3: click the source first corner on the drawing",
        1 => "Step 1/3: click the source center on the drawing",
        2 if st.rect_window => "Step 2/3: click the opposite corner",
        2 => "Step 2/3: click the edge to set the radius",
        3 => "Step 3/3: click where the detail goes (Enter = suggested spot)",
        _ => return None,
    };
    Some(crate::i18n::t(key).to_string())
}

/// The detail-view palette, drawn from `CadApp::draw` on the right edge when open.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    if want && app.session.doc().is_ok() {
        super::ks_parts::close(&ctx);
        super::ks_calc::close(&ctx);
        super::ks_title::close(&ctx);
        super::ks_ai::close(&ctx);
        let uid = drawing_uid(app);
        let generation = DETAIL_GEN.load(Ordering::Relaxed);
        let existing = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
        match existing {
            Some(mut st) => {
                st.open = true;
                st.error = None;
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                DETAIL_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(DETAIL_GEN.load(Ordering::Relaxed), uid);
                st.open = true;
                set_temp(&ctx, STATE_KEY, st);
            }
        }
    }
    let uid = drawing_uid(app);
    let generation = DETAIL_GEN.load(Ordering::Relaxed);
    let Some(mut st) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open) else { return };
    if app.session.doc().is_err() {
        st.open = false;
        set_temp(&ctx, STATE_KEY, st);
        return;
    }
    sync_pick(app, &mut st);
    // While the placement follows the suggestion, keep the target clear of the source callout.
    if st.target_auto {
        let (x, y) = st.suggestion();
        st.target_x = x;
        st.target_y = y;
    }

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut create_clicked = false;
    let mut pick_clicked = false;
    egui::Panel::right("cc_ks_detail")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(PALETTE_MARGIN_X, 8)))
        .show(ui, |ui| {
            let inner_w = (PALETTE_WIDTH - 2.0 * f32::from(PALETTE_MARGIN_X)).max(120.0);
            let min = ui.cursor().min;
            ui.expand_to_include_rect(egui::Rect::from_min_size(min, vec2(inner_w, 0.0)));
            ui.set_width_range(inner_w..=inner_w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Detail View")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Close")));
                    if resp.clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.separator();
            // 1) Window shape and the prominent canvas-pick button.
            ui.label(RichText::new(crate::i18n::t("Window shape")).weak());
            ui.horizontal(|ui| {
                if selectable(ui, !st.rect_window, crate::i18n::t("Circle window")).clicked() {
                    st.rect_window = false;
                }
                if selectable(ui, st.rect_window, crate::i18n::t("Rectangular window")).clicked() {
                    st.rect_window = true;
                }
            });
            ui.add_space(4.0);
            let picking = st.pick.is_some();
            let pick_label = if picking { crate::i18n::t("Picking... (Esc cancels)") } else { crate::i18n::t("Pick region on drawing") };
            let pick_btn = egui::Button::new(RichText::new(pick_label).strong().color(Color32::WHITE))
                .fill(PICK_GREEN)
                .stroke(Stroke::NONE)
                .min_size(vec2(ui.available_width(), 30.0));
            let pick_resp = ui
                .add(pick_btn)
                .on_hover_text(crate::i18n::t("Click the source center, its edge, then the placement center in the drawing (Esc cancels)"));
            if pick_resp.clicked() {
                pick_clicked = true;
            }
            if picking {
                if let Some(hint) = pick_hint(&st) {
                    ui.label(RichText::new(hint).color(PICK_GREEN));
                }
                if let Some(msg) = &st.pick_message {
                    ui.label(RichText::new(msg.as_str()).color(t.warn));
                }
            }
            ui.separator();
            // 2) Numeric fields for fine-tuning the source region.
            ui.label(RichText::new(crate::i18n::t("Source region")).strong().color(t.text));
            num_field(ui, crate::i18n::t("Source center X"), &mut st.source_x, -1.0e6..=1.0e6, 0.5, " mm", 2);
            num_field(ui, crate::i18n::t("Source center Y"), &mut st.source_y, -1.0e6..=1.0e6, 0.5, " mm", 2);
            if st.rect_window {
                num_field(ui, crate::i18n::t("Window width"), &mut st.width, 0.01..=1.0e5, 0.5, " mm", 2);
                num_field(ui, crate::i18n::t("Window height"), &mut st.height, 0.01..=1.0e5, 0.5, " mm", 2);
            } else {
                num_field(ui, crate::i18n::t("Window radius"), &mut st.radius, 0.01..=1.0e5, 0.5, " mm", 2);
            }
            ui.separator();
            // 3) Placement.
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Detail placement")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui
                        .add_enabled(!st.target_auto, egui::Button::new(RichText::new(crate::i18n::t("Suggested spot")).small()))
                        .on_hover_text(crate::i18n::t("Place the detail right of the source, clear of the callout"));
                    if resp.clicked() {
                        st.target_auto = true;
                    }
                });
            });
            let rx = num_field(ui, crate::i18n::t("Target center X"), &mut st.target_x, -1.0e6..=1.0e6, 1.0, " mm", 2);
            let ry = num_field(ui, crate::i18n::t("Target center Y"), &mut st.target_y, -1.0e6..=1.0e6, 1.0, " mm", 2);
            if rx.changed() || ry.changed() {
                st.target_auto = false;
            }
            ui.label(RichText::new(crate::i18n::t("Magnification")).weak());
            ui.horizontal(|ui| {
                for s in SCALE_PRESETS {
                    if selectable(ui, (st.scale - s).abs() < 1e-9, &scale_text(s)).clicked() {
                        st.scale = s;
                    }
                }
            });
            ui.add(egui::DragValue::new(&mut st.scale).speed(0.5).range(0.1..=100.0).max_decimals(2).suffix(" : 1"));
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Detail label")).weak());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.label).desired_width(48.0).char_limit(4));
                ui.label(RichText::new(crate::i18n::t("e.g. A, B")).weak());
            });
            num_field(ui, crate::i18n::t("Title text height"), &mut st.text_height, 1.0..=20.0, 0.1, " mm", 1);
            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::i18n::t("Copies lines, circles and arcs inside the source region, scaled ×S, into the target boundary circle/box on layer KSP_DETAIL. Dimensions drawn afterwards use the detail style with DIMLFAC = 1/S and show true 1:1 mm values."))
                    .weak()
                    .small(),
            );
            ui.separator();
            if let Some(last) = &st.last {
                ui.label(RichText::new(last.as_str()).color(Color32::from_rgb(0x6a, 0xc7, 0x8a)));
            }
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(t.warn));
            }
            let btn = egui::Button::new(RichText::new(crate::i18n::t("Create Detail View")).color(Color32::WHITE))
                .fill(ACTIVE_BLUE)
                .stroke(Stroke::NONE)
                .min_size(vec2(ui.available_width(), 30.0));
            if ui.add(btn).clicked() {
                create_clicked = true;
            }
        });

    if pick_clicked {
        if st.pick.is_some() {
            // Second click while picking cancels it (like Esc).
            app.session.cancel();
            st.pick = None;
            st.pick_step = 0;
            st.pick_message = None;
        } else {
            start_pick(app, &mut st);
        }
    }
    if create_clicked {
        if st.pick.is_some() {
            app.session.cancel();
            st.pick = None;
            st.pick_step = 0;
            st.pick_message = None;
        }
        create_detail(app, &mut st);
    }
    if close_clicked {
        if st.pick.is_some() {
            app.session.cancel();
            st.pick = None;
            st.pick_step = 0;
            st.pick_message = None;
        }
        st.open = false;
    }
    set_temp(&ctx, STATE_KEY, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Share the palette tests' lock: the `OPEN_REQUEST` flag and interface language are global.
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::managers::ks_parts::tests::lock()
    }

    #[test]
    fn detail_state_params_and_label_advance() {
        let _g = lock();
        let mut st = State::new(1, None);
        let p = st.params();
        assert_eq!(p["window"], json!("circle"));
        assert_eq!(p["radius"], json!(10.0));
        assert_eq!(p["scale"], json!(2.0));
        assert_eq!(p["label"], json!("A"));
        st.rect_window = true;
        let p = st.params();
        assert_eq!(p["window"], json!("rect"));
        assert_eq!((p["width"].as_f64(), p["height"].as_f64()), (Some(20.0), Some(12.0)));
        st.label = "A".into();
        st.advance_label();
        assert_eq!(st.label, "B");
        st.label = "Z".into();
        st.advance_label();
        assert_eq!(st.label, "Z");
        st.label = "A1".into();
        st.advance_label();
        assert_eq!(st.label, "A1");
    }

    #[test]
    fn scale_text_trims_trailing_zeros() {
        let _g = lock();
        assert_eq!(scale_text(2.0), "2:1");
        assert_eq!(scale_text(2.5), "2.5:1");
        assert_eq!(scale_text(10.0), "10:1");
    }

    #[test]
    fn suggested_target_keeps_the_magnified_circle_clear_of_the_source() {
        let _g = lock();
        // The user's overlap case: source (0,0) r=10 at 5:1 made a boundary circle of radius 50 at
        // (50,0) that sat on top of the 10 mm callout. The suggestion moves it to 0+10+50+20 = 80.
        let mut st = State::new(1, None);
        let (x, y) = st.suggestion();
        assert_eq!((x, y), (50.0, 0.0), "2:1 default is unchanged (0 + 10 + 20 + 20)");
        st.scale = 5.0;
        assert_eq!(st.suggestion(), (80.0, 0.0));
        st.rect_window = true;
        st.scale = 2.0;
        assert_eq!(st.suggestion(), (0.0 + 10.0 + 20.0 + 20.0, 0.0), "rect uses the half width: 0 + 10 + 20 + 20 = 50");
        // Picking parameters carry only the settings that are not picked on the drawing.
        let p = st.pick_params();
        assert_eq!(p["window"], json!("rect"));
        assert_eq!(p["scale"], json!(2.0));
        assert_eq!(p["label"], json!("A"));
        assert_eq!(p["textHeight"], json!(3.5));
        assert!(p.get("source").is_none() && p.get("target").is_none());
    }

    #[test]
    fn detail_palette_creates_detail_view_and_advances_the_label() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        // Source line crossing the default circular window (source [0,0], radius 10).
        let a = cadcraft_geom::Vec2::new(-20.0, 0.0).to3(0.0);
        let b = cadcraft_geom::Vec2::new(20.0, 0.0).to3(0.0);
        app.session.add_entity_on(cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a, b }), Some("0")).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx), "detail palette opened");
        h.get_by_label(crate::i18n::t("Create Detail View")).click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).expect("state");
        assert!(st.error.is_none(), "detail error: {:?}", st.error);
        assert!(st.last.is_some(), "result note shown");
        assert_eq!(st.label, "B", "label advanced after creating detail A");
        let d = h.state().session.doc().unwrap();
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DETAIL_A_2_1");
        assert!((d.header.f64("DIMLFAC", 0.0) - 0.5).abs() < 1e-12);
        assert!(d.model.iter().any(|e| e.common.layer.eq_ignore_ascii_case("KSP_DETAIL")));
        assert!(d.dim_style("KS_DETAIL_A_2_1").is_some());
        // A second click creates detail B.
        h.get_by_label(crate::i18n::t("Create Detail View")).click();
        h.run_steps(2);
        assert_eq!(h.state().session.doc().unwrap().header.str("DIMSTYLE", ""), "KS_DETAIL_B_2_1");
        // Changing the magnification with the target still following the suggestion moves the
        // target so the 5:1 boundary circle (radius 50) stays clear of the callout: 0+10+50+20 = 80.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.scale = 5.0;
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.target_auto);
        assert_eq!(st.target_x, 80.0);
        // The × button closes the palette.
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(!is_open(&h.ctx));
    }

    #[test]
    fn pick_region_button_runs_the_interactive_pick_and_fills_the_fields() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        let a = cadcraft_geom::Vec2::new(-20.0, 0.0).to3(0.0);
        let b = cadcraft_geom::Vec2::new(20.0, 0.0).to3(0.0);
        app.session.add_entity_on(cadcraft_doc::EntityKind::Line(cadcraft_doc::Line { a, b }), Some("0")).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx));
        // The prominent pick button starts the engine detailview command.
        h.get_by_label(crate::i18n::t("Pick region on drawing")).click();
        h.run_steps(2);
        assert_eq!(h.state().session.running.as_ref().map(|r| r.id.as_str()), Some("detailview"));
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.pick.is_some() && st.pick_step == 1);
        // Step 1: source center (0,0). Step 2: edge (10,0) → radius 10. Step 3: Enter accepts the
        // suggested placement 0+10+20+20 = 50.
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(0.0, 0.0))).unwrap();
        h.run_steps(1);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().pick_step, 2);
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(10.0, 0.0))).unwrap();
        h.run_steps(1);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().pick_step, 3);
        h.state_mut().session.input(cadcraft_engine::Input::Enter).unwrap();
        h.run_steps(2);
        assert!(h.state().session.running.is_none(), "pick finished");
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.pick.is_none(), "pick handle cleared");
        assert!(st.error.is_none(), "pick error: {:?}", st.error);
        assert_eq!((st.source_x, st.source_y, st.radius), (0.0, 0.0, 10.0));
        assert_eq!((st.target_x, st.target_y), (50.0, 0.0));
        assert!(!st.target_auto, "the picked placement is kept");
        assert_eq!(st.label, "B", "label advanced after detail A");
        let note = st.last.unwrap();
        assert!(note.contains("A (2:1)"), "{note}");
        assert!(note.contains("KS_DETAIL_A_2_1"), "{note}");
        assert!(note.contains(": 1 shapes") || note.contains(": 1 shape"), "shapes were found in the window: {note}");
        let d = h.state().session.doc().unwrap();
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DETAIL_A_2_1");
        assert!(d.model.iter().any(|e| e.common.layer.eq_ignore_ascii_case("KSP_DETAIL")));
        // A rectangular window picked by two corners: first corner → opposite corner → placement click.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.rect_window = true;
            st.label = "C".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Pick region on drawing")).click();
        h.run_steps(2);
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(-10.0, -5.0))).unwrap();
        h.run_steps(1);
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(10.0, 5.0))).unwrap();
        h.run_steps(1);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().pick_step, 3);
        h.state_mut().session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(120.0, 0.0))).unwrap();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.error.is_none(), "{:?}", st.error);
        assert!(st.rect_window);
        assert_eq!((st.width, st.height), (20.0, 10.0));
        assert_eq!((st.source_x, st.source_y), (0.0, 0.0));
        assert_eq!((st.target_x, st.target_y), (120.0, 0.0));
        assert_eq!(st.label, "D");
        assert_eq!(h.state().session.doc().unwrap().header.str("DIMSTYLE", ""), "KS_DETAIL_C_2_1");
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(!is_open(&h.ctx));
    }
}
