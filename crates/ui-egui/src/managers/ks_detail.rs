//! 상세도 팔레트 (`ksdetail` / `detailview`): right-dock palette that creates a 2D magnified detail
//! view from a circular or rectangular source region through the engine's `detailview` command.
//! Shows the resulting DIMLFAC / dimension style (`KS_DETAIL_<label>_<S:1>`) and automatically
//! advances the label letter (A → B → C …) for the next detail.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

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
    scale: f64,
    label: String,
    text_height: f64,
    error: Option<String>,
    last: Option<String>,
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
            scale: 2.0,
            label: "A".into(),
            text_height: 3.5,
            error: None,
            last: None,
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

fn num_field(ui: &mut egui::Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, suffix: &str, decimals: usize) {
    ui.label(RichText::new(label).weak());
    ui.add(egui::DragValue::new(value).speed(speed).range(range).max_decimals(decimals).suffix(suffix));
}

fn scale_text(s: f64) -> String {
    let v = format!("{s:.3}");
    format!("{}:1", v.trim_end_matches('0').trim_end_matches('.'))
}

fn create_detail(app: &mut CadApp, st: &mut State) {
    st.error = None;
    let params = st.params();
    match app.run("detailview", params) {
        Ok(v) => {
            let label = v["label"].as_str().unwrap_or("A").to_string();
            let scale_label = v["scaleLabel"].as_str().unwrap_or("").to_string();
            let dimlfac = v["dimlfac"].as_f64().unwrap_or(0.0);
            let dim_style = v["dimStyle"].as_str().unwrap_or("").to_string();
            let n = v["scaledShapes"].as_u64().unwrap_or(0);
            st.last = Some(format!(
                "{} ({}): {} shapes · DIMLFAC {} · {}",
                crate::tf!("Detail {label}", label = label),
                scale_label,
                n,
                format!("{dimlfac:.4}").trim_end_matches('0').trim_end_matches('.'),
                dim_style
            ));
            st.advance_label();
        }
        Err(e) => {
            st.last = None;
            st.error = Some(e);
        }
    }
}

/// The detail-view palette, drawn from `CadApp::draw` on the right edge when open.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    if want && app.session.doc().is_ok() {
        super::ks_parts::close(&ctx);
        super::ks_calc::close(&ctx);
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

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut create_clicked = false;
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
            ui.label(RichText::new(crate::i18n::t("Source region")).strong().color(t.text));
            num_field(ui, crate::i18n::t("Source center X"), &mut st.source_x, -1.0e6..=1.0e6, 0.5, " mm", 2);
            num_field(ui, crate::i18n::t("Source center Y"), &mut st.source_y, -1.0e6..=1.0e6, 0.5, " mm", 2);
            ui.label(RichText::new(crate::i18n::t("Window shape")).weak());
            ui.horizontal(|ui| {
                if selectable(ui, !st.rect_window, crate::i18n::t("Circle window")).clicked() {
                    st.rect_window = false;
                }
                if selectable(ui, st.rect_window, crate::i18n::t("Rectangular window")).clicked() {
                    st.rect_window = true;
                }
            });
            if st.rect_window {
                num_field(ui, crate::i18n::t("Window width"), &mut st.width, 0.01..=1.0e5, 0.5, " mm", 2);
                num_field(ui, crate::i18n::t("Window height"), &mut st.height, 0.01..=1.0e5, 0.5, " mm", 2);
            } else {
                num_field(ui, crate::i18n::t("Window radius"), &mut st.radius, 0.01..=1.0e5, 0.5, " mm", 2);
            }
            ui.separator();
            ui.label(RichText::new(crate::i18n::t("Detail placement")).strong().color(t.text));
            num_field(ui, crate::i18n::t("Target center X"), &mut st.target_x, -1.0e6..=1.0e6, 1.0, " mm", 2);
            num_field(ui, crate::i18n::t("Target center Y"), &mut st.target_y, -1.0e6..=1.0e6, 1.0, " mm", 2);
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

    if create_clicked {
        create_detail(app, &mut st);
    }
    if close_clicked {
        st.open = false;
    }
    set_temp(&ctx, STATE_KEY, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_state_params_and_label_advance() {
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
        assert_eq!(scale_text(2.0), "2:1");
        assert_eq!(scale_text(2.5), "2.5:1");
        assert_eq!(scale_text(10.0), "10:1");
    }

    #[test]
    fn detail_palette_creates_detail_view_and_advances_the_label() {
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
        // The × button closes the palette.
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(!is_open(&h.ctx));
    }
}
