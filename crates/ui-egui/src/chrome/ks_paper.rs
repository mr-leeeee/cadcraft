//! The KS paper strip beneath the menu bar: one click applies a KS sheet size (A1–A4) with the
//! drawing scale, orientation, title block and replace/add mode chosen here, through the engine
//! `kspaper` command. With `도면` (Drawing Frame) off, the call applies only the KS dimension
//! style, layers and scale variables and leaves existing frames and the view alone.

use egui::{Color32, RichText, Stroke, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// Sheet buttons, largest first: `(key, label)`.
pub const SIZES: [(&str, &str); 4] = [("a1", "A1"), ("a2", "A2"), ("a3", "A3"), ("a4", "A4")];

/// Sheet choices with their landscape size in mm: `(key, label, width, height)`. Shared by the
/// strip and the title block palette's 용지 · 도각 combo.
pub const KS_SIZES: [(&str, &str, f64, f64); 4] =
    [("a1", "A1", 841.0, 594.0), ("a2", "A2", 594.0, 420.0), ("a3", "A3", 420.0, 297.0), ("a4", "A4", 297.0, 210.0)];

/// Scale choices: `(scale sent to kspaper, label)`. The label is the drawing scale `1:N`, and
/// `2:1` for an enlarged drawing (scale 0.5).
pub const SCALES: [(f64, &str); 8] =
    [(1.0, "1:1"), (2.0, "1:2"), (5.0, "1:5"), (10.0, "1:10"), (20.0, "1:20"), (50.0, "1:50"), (100.0, "1:100"), (0.5, "2:1")];

/// Highlight colour of the active sheet button.
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);

/// The KS paper strip's remembered choices (persisted with the interface state).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KsPaperState {
    /// `"a1"` … `"a4"`.
    pub size: String,
    /// Drawing scale multiplier sent to `kspaper` (1.0 = 1:1, 2.0 = 1:2, 0.5 = 2:1).
    pub scale: f64,
    /// Portrait when true, landscape otherwise.
    pub portrait: bool,
    /// Include the title block.
    pub title_block: bool,
    /// Replace the existing KS frame(s) when true; when false, add the new frame beside them
    /// (side-by-side in model space).
    pub replace_existing: bool,
    /// Draw the KS frame (paper trim, inner border, centre marks, title block). When false, only
    /// the KS dimension style, layers and scale variables are applied.
    pub draw_frame: bool,
}

impl Default for KsPaperState {
    fn default() -> Self {
        KsPaperState { size: "a4".into(), scale: 1.0, portrait: false, title_block: true, replace_existing: true, draw_frame: true }
    }
}

impl KsPaperState {
    /// The `kspaper` command parameters for the current choices.
    pub fn params(&self) -> Value {
        json!({
            "size": self.size,
            "scale": self.scale,
            "orientation": if self.portrait { "portrait" } else { "landscape" },
            "title_block": self.title_block,
            "replace_existing": self.replace_existing,
            "draw_frame": self.draw_frame,
        })
    }

    /// The scale label shown in the dropdown (`1:1`, `1:2`, … `2:1`).
    pub fn scale_label(&self) -> &'static str {
        SCALES.iter().find(|(s, _)| (*s - self.scale).abs() < 1e-9).map_or("1:1", |(_, label)| *label)
    }

    /// Apply the current choices: run `kspaper` and fit the view to the new sheet. With the
    /// frame off the view is left where it is, so applying the style does not jump the canvas.
    pub fn apply(&self, app: &mut CadApp) -> Result<Value, String> {
        let result = app.run("kspaper", self.params())?;
        if self.draw_frame {
            let _ = app.run("zoom.extents", json!({}));
        }
        Ok(result)
    }
}

/// Whether the `표제란` and `기존 교체` checkboxes accept changes: they apply only while the
/// drawing frame is on. Their saved values stay in the state either way.
fn frame_options_enabled(state: &KsPaperState) -> bool {
    state.draw_frame
}

/// Draw the KS paper strip: label, A1–A4 buttons, scale list, orientation toggle, drawing-frame
/// checkbox, title-block checkbox and replace/add checkbox. Any change re-applies `kspaper`
/// (which replaces only its own earlier entities, or adds the new frame beside them when
/// `Replace Existing` is off); with `도면` off the call applies only the KS dimension style,
/// layers and scale, and the title-block and replace checkboxes are disabled.
pub fn toolbar(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let mut state = app.ui.ks_paper.clone();
    let mut changed = false;
    let mut part_button: Option<crate::managers::ks_parts::PartButton> = None;
    let mut bom_clicked = false;
    let mut calc_clicked = false;
    let mut detail_clicked = false;
    let mut title_clicked = false;
    let mut ai_clicked = false;
    let active_part = crate::managers::ks_parts::active_button(ui.ctx());
    // On a narrow window the strip wraps onto extra rows instead of clipping the part buttons.
    let narrow = ui.available_width() < 1560.0;
    let strip_h = if narrow { 96.0 } else { 32.0 };
    egui::Panel::top("cc_ks_paper").exact_size(strip_h).frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 4))).show(
        ui,
        |ui| {
            egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 1)).show(
                ui,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        // Keep each button's label on one line: long English labels used to wrap
                        // letter by letter inside a squeezed button on a narrow strip; instead the
                        // whole button moves to the next row.
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
                        ui.label(RichText::new(crate::tl!("KS Paper")).strong().color(t.text));
                        ui.add_space(2.0);
                        for (key, label) in SIZES {
                            let active = state.size.eq_ignore_ascii_case(key);
                            let text = RichText::new(label).color(if active { Color32::WHITE } else { t.text });
                            let button = egui::Button::new(text)
                                .fill(if active { ACTIVE_BLUE } else { t.control })
                                .stroke(Stroke::NONE)
                                .min_size(vec2(30.0, 22.0));
                            if ui.add(button).on_hover_text(crate::tl!("Apply KS paper size")).clicked() {
                                state.size = key.to_string();
                                changed = true;
                            }
                        }
                        ui.add_space(3.0);
                        let mut picked = None;
                        egui::ComboBox::from_id_salt("ks_paper_scale").width(62.0).selected_text(state.scale_label()).show_ui(ui, |ui| {
                            for (scale, label) in SCALES {
                                if ui.selectable_label((state.scale - scale).abs() < 1e-9, label).clicked() {
                                    picked = Some(scale);
                                }
                            }
                        });
                        if let Some(scale) = picked {
                            state.scale = scale;
                            changed = true;
                        }
                        ui.add_space(3.0);
                        let orient = if state.portrait { crate::tl!("Portrait") } else { crate::tl!("Landscape") };
                        if ui.button(orient).on_hover_text(crate::tl!("Switch sheet orientation")).clicked() {
                            state.portrait = !state.portrait;
                            changed = true;
                        }
                        if ui
                            .checkbox(&mut state.draw_frame, crate::tl!("Drawing Frame"))
                            .on_hover_text(crate::tl!("Turn off to apply only the KS dimension style, layers and scale without a drawing frame"))
                            .changed()
                        {
                            changed = true;
                        }
                        ui.add_enabled_ui(frame_options_enabled(&state), |ui| {
                            if ui.checkbox(&mut state.title_block, crate::tl!("Title Block")).changed() {
                                changed = true;
                            }
                            let replace = ui
                                .checkbox(&mut state.replace_existing, crate::tl!("Replace Existing"))
                                .on_hover_text(crate::tl!("Turn off to add several KS sheets side by side in model space"));
                            if replace.changed() {
                                changed = true;
                            }
                        });
                        ui.add_space(3.0);
                        ui.label(RichText::new(crate::tl!("KS parts:")).strong().color(t.text));
                        ui.spacing_mut().item_spacing = vec2(3.0, 2.0);
                        ui.spacing_mut().button_padding = vec2(5.0, 2.0);
                        use crate::managers::ks_parts::{PartButton, PartGroup};
                        let menus: [(PartGroup, &str, &[PartButton]); 4] = [
                            (PartGroup::Fastener, "KS menu fasteners", &PartButton::FASTENER_MENU),
                            (PartGroup::Steel, "KS menu steel", &PartButton::STEEL_MENU),
                            (PartGroup::Hole, "KS menu hole tap", &PartButton::HOLE_MENU),
                            (PartGroup::Mech, "KS menu mech", &PartButton::MECH_MENU),
                        ];
                        for (group, label_key, buttons) in menus {
                            let group_active = active_part.is_some_and(|b| b.group() == group);
                            let title =
                                RichText::new(format!("{} v", crate::i18n::t(label_key))).color(if group_active { Color32::WHITE } else { t.text });
                            let fill = if group_active { ACTIVE_BLUE } else { t.control };
                            // Put the menu button straight on the wrapping strip: a `ui.scope` child can
                            // not start a new row for its first widget, so a scoped menu button
                            // overflowed the right edge on a narrow window instead of wrapping.
                            let button = egui::Button::new(title).fill(fill);
                            let prev_padding = ui.spacing().button_padding;
                            ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                            let response = egui::containers::menu::MenuButton::from_button(button)
                                .ui(ui, |ui| {
                                    for b in buttons {
                                        let active = active_part == Some(*b);
                                        let text = RichText::new(crate::i18n::t(b.label_key())).color(if active { Color32::WHITE } else { t.text });
                                        let button = egui::Button::new(text)
                                            .fill(if active { ACTIVE_BLUE } else { t.control })
                                            .stroke(Stroke::NONE)
                                            .min_size(vec2(168.0, 22.0));
                                        if ui.add(button).clicked() {
                                            part_button = Some(*b);
                                            ui.close();
                                        }
                                    }
                                })
                                .0;
                            ui.spacing_mut().button_padding = prev_padding;
                            response.on_hover_text(crate::tl!("Pick a part from this group and open the KS parts palette"));
                        }
                        let bom_active = crate::managers::ks_parts::bom_view_active(ui.ctx());
                        let bom_text = RichText::new(crate::tl!("BOM")).strong().color(if bom_active { Color32::WHITE } else { t.text });
                        let bom_button = egui::Button::new(bom_text)
                            .fill(if bom_active { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0.0, 22.0));
                        if ui
                            .add(bom_button)
                            .on_hover_text(crate::tl!("Scan the drawing's KS part blocks and open the BOM (parts list) view"))
                            .clicked()
                        {
                            bom_clicked = true;
                        }
                        // Detail view and design calculator palettes (v5).
                        let detail_active = crate::managers::ks_detail::is_open(ui.ctx());
                        let detail_text =
                            RichText::new(crate::tl!("Detail view")).strong().color(if detail_active { Color32::WHITE } else { t.text });
                        let detail_button = egui::Button::new(detail_text)
                            .fill(if detail_active { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0.0, 22.0));
                        if ui.add(detail_button).on_hover_text(crate::tl!("Create a magnified detail view with DIMLFAC 1/S compensation")).clicked() {
                            detail_clicked = true;
                        }
                        let calc_active = crate::managers::ks_calc::is_open(ui.ctx());
                        let calc_text =
                            RichText::new(crate::tl!("Design calculator")).strong().color(if calc_active { Color32::WHITE } else { t.text });
                        let calc_button = egui::Button::new(calc_text)
                            .fill(if calc_active { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0.0, 22.0));
                        if ui
                            .add(calc_button)
                            .on_hover_text(crate::tl!(
                                "Open the 7-tab mechanical design calculator (bolt, shaft, key, bearing, gear, V-belt, spring)"
                            ))
                            .clicked()
                        {
                            calc_clicked = true;
                        }
                        let title_active = crate::managers::ks_title::is_open(ui.ctx());
                        let title_text =
                            RichText::new(crate::tl!("Title Block Auto-Fill")).strong().color(if title_active { Color32::WHITE } else { t.text });
                        let title_button = egui::Button::new(title_text)
                            .fill(if title_active { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0.0, 22.0));
                        if ui
                            .add(title_button)
                            .on_hover_text(crate::tl!("Open the KS title block auto-fill panel (company, drawing number, scale, date, revision)"))
                            .clicked()
                        {
                            title_clicked = true;
                        }
                        let ai_active = crate::managers::ks_ai::is_open(ui.ctx());
                        let ai_text = RichText::new(crate::tl!("AI Assistant")).strong().color(if ai_active { Color32::WHITE } else { t.text });
                        let ai_button = egui::Button::new(ai_text)
                            .fill(if ai_active { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0.0, 22.0));
                        if ui.add(ai_button).on_hover_text(crate::tl!("Open the built-in AI assistant panel (API, local CLI or MCP)")).clicked() {
                            ai_clicked = true;
                        }
                    });
                },
            );
        },
    );
    app.ui.ks_paper = state.clone();
    if let Some(btn) = part_button {
        crate::managers::ks_parts::open_button(app, ui.ctx(), btn);
    } else if bom_clicked {
        crate::managers::ks_parts::open_bom(app);
    } else if detail_clicked {
        crate::managers::ks_detail::open(app);
    } else if calc_clicked {
        crate::managers::ks_calc::open(app);
    } else if title_clicked {
        crate::managers::ks_title::open(app);
    } else if ai_clicked {
        crate::managers::ks_ai::open(app);
    } else if changed && let Err(e) = state.apply(app) {
        app.set_status(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::Session;

    fn app() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        app
    }

    #[test]
    fn default_state_is_a4_1_to_1_landscape_with_title_block() {
        let st = KsPaperState::default();
        assert_eq!(st.size, "a4");
        assert_eq!(st.scale_label(), "1:1");
        assert!(st.replace_existing, "replace mode is the default");
        assert!(st.draw_frame, "drawing the frame is the default");
        assert_eq!(
            st.params(),
            json!({ "size": "a4", "scale": 1.0, "orientation": "landscape", "title_block": true, "replace_existing": true, "draw_frame": true })
        );
    }

    #[test]
    fn saved_state_without_replace_existing_defaults_to_replace() {
        let st: KsPaperState = serde_json::from_str(r#"{"size":"a3","scale":2.0,"portrait":true,"titleBlock":false}"#).unwrap();
        assert_eq!(st.size, "a3");
        assert_eq!(st.scale, 2.0);
        assert!(st.portrait);
        assert!(!st.title_block);
        assert!(st.replace_existing, "older saved preferences keep replace mode");
        assert!(st.draw_frame, "older saved preferences without drawFrame keep drawing the frame");
    }

    #[test]
    fn draw_frame_off_applies_style_layers_and_scales_without_a_frame_or_zoom() {
        let mut app = app();
        app.session.execute("line", &json!({ "points": [[40.0, 40.0], [90.0, 40.0]] })).unwrap();
        let view_before = app.session.state().unwrap().view();
        let limits_before = {
            let d = app.session.doc().unwrap();
            (d.header.point("LIMMIN").unwrap().xy(), d.header.point("LIMMAX").unwrap().xy())
        };
        let st = KsPaperState { size: "a3".into(), scale: 2.0, draw_frame: false, ..Default::default() };
        let r = st.apply(&mut app).unwrap();
        assert_eq!(r["drawFrame"], false);
        assert_eq!(r["removed"], 0);
        assert_eq!(r["handles"], json!([]));
        assert_eq!(r["dimStyle"], "KS_DIM_A3_1_2");
        assert_eq!(r["titleBlock"], false);
        let d = app.session.doc().unwrap();
        assert_eq!(d.model.iter().count(), 1, "only the user's line, no frame");
        assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("LTSCALE", 0.0), 2.0);
        assert_eq!(d.header.f64("TEXTSIZE", 0.0), 5.0);
        for name in ["01_외형선", "02_숨은선", "03_중심선", "04_치수선", "05_문자", "KS_BORDER", "paper"] {
            assert!(d.layer(name).is_some(), "missing layer {name}");
        }
        assert_eq!(d.header.point("LIMMIN").unwrap().xy(), limits_before.0);
        assert_eq!(d.header.point("LIMMAX").unwrap().xy(), limits_before.1);
        assert_eq!(app.session.state().unwrap().view(), view_before, "the view is not refit when no frame is drawn");
    }

    #[test]
    fn turning_the_frame_off_keeps_the_existing_frame_and_turning_it_on_replaces_it() {
        let mut app = app();
        let first = KsPaperState::default().apply(&mut app).unwrap();
        let framed = first["handles"].as_array().unwrap().len();
        let off = KsPaperState { size: "a3".into(), scale: 2.0, draw_frame: false, ..Default::default() };
        let r = off.apply(&mut app).unwrap();
        assert_eq!(r["removed"], 0);
        assert_eq!(r["handles"], json!([]));
        let ks_count = |app: &CadApp| {
            app.session.doc().unwrap().model.iter().filter(|e| e.common.xdata.iter().any(|t| t.code == 1001 && t.value == "KS_PAPER")).count()
        };
        assert_eq!(ks_count(&app), framed, "the earlier KS frame stays untouched");
        assert_eq!(app.session.doc().unwrap().header.str("DIMSTYLE", ""), "KS_DIM_A3_1_2");
        // Turning the frame back on replaces the old frame with the new sheet.
        let on = KsPaperState { size: "a3".into(), scale: 2.0, draw_frame: true, ..Default::default() };
        let r = on.apply(&mut app).unwrap();
        assert_eq!(r["drawFrame"], true);
        assert_eq!(r["removed"], framed);
        assert!(ks_count(&app) > 0);
    }

    #[test]
    fn draw_frame_off_keeps_saved_title_block_and_replace_choices_but_disables_them() {
        let off = KsPaperState { draw_frame: false, title_block: true, replace_existing: false, ..Default::default() };
        assert!(!frame_options_enabled(&off), "title block and replace are disabled without the frame");
        assert!(frame_options_enabled(&KsPaperState::default()), "enabled while the frame is drawn");
        // The saved choices stay in the state and are passed unchanged; the engine ignores them.
        assert!(off.title_block);
        assert!(!off.replace_existing);
        assert_eq!(off.params()["draw_frame"], false);
        assert_eq!(off.params()["title_block"], true);
        assert_eq!(off.params()["replace_existing"], false);
    }

    #[test]
    fn toolbar_disables_title_block_and_replace_while_the_frame_is_off() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = app();
        app.ui.ks_paper = KsPaperState { draw_frame: false, ..Default::default() };
        // The strip's pre-existing scale ComboBox has no accessible name, so the harness's
        // accessibility check is off; the checks below only need labels and clicks.
        let mut h = Harness::builder()
            .with_size(egui::vec2(900.0, 60.0))
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut CadApp| toolbar(app, ui), app);
        h.run_steps(2);
        // While 도면 is off the title-block and replace checkboxes are disabled: clicking them
        // leaves their saved values as they were.
        h.get_by_label("Title Block").click();
        h.run_steps(2);
        assert!(h.state().ui.ks_paper.title_block, "title block keeps its saved value while disabled");
        h.get_by_label("Replace Existing").click();
        h.run_steps(2);
        assert!(h.state().ui.ks_paper.replace_existing, "replace keeps its saved value while disabled");
        assert!(h.state().session.doc().unwrap().model.iter().count() == 0, "no frame drawn while off");
        // The 도면 checkbox itself stays enabled: clicking it turns the frame back on and draws it.
        h.get_by_label("Drawing Frame").click();
        h.run_steps(2);
        assert!(h.state().ui.ks_paper.draw_frame, "drawing frame toggles back on");
        assert!(h.state().session.doc().unwrap().model.iter().any(|e| e.common.layer == "paper"), "the frame is drawn again");
    }

    #[test]
    fn add_mode_keeps_the_first_frame_and_adds_the_next_beside_it() {
        let mut app = app();
        let a4 = KsPaperState::default().apply(&mut app).unwrap();
        let st = KsPaperState { size: "a3".into(), replace_existing: false, ..Default::default() };
        let a3 = st.apply(&mut app).unwrap();
        assert_eq!(a3["removed"], 0);
        assert_eq!(a3["origin"], json!([317.0, 0.0]));
        assert_eq!(a3["dimStyle"], "KS_DIM_A3_1_1");
        let d = app.session.doc().unwrap();
        let ks = d.model.iter().filter(|e| e.common.xdata.iter().any(|t| t.code == 1001 && t.value == "KS_PAPER")).count();
        assert_eq!(ks, a4["handles"].as_array().unwrap().len() + a3["handles"].as_array().unwrap().len());
        let (books, skipped) = cadcraft_engine::cmd::frame_books_with_options(
            d,
            cadcraft_engine::cmd::FrameFindOptions { layer_filter: Some("paper".into()), ..cadcraft_engine::cmd::FrameFindOptions::flexible(1.0) },
        );
        assert_eq!(skipped, 0);
        assert_eq!(books.iter().flatten().count(), 2);
    }

    #[test]
    fn scale_labels_follow_the_drawing_scale() {
        for (scale, label) in SCALES {
            let st = KsPaperState { scale, ..Default::default() };
            assert_eq!(st.scale_label(), label);
        }
        assert_eq!(SCALES.iter().find(|(s, _)| (*s - 0.5).abs() < 1e-9).map(|(_, l)| *l), Some("2:1"));
    }

    #[test]
    fn apply_runs_kspaper_with_the_current_choices() {
        let mut app = app();
        let st = KsPaperState { size: "a3".into(), scale: 2.0, portrait: true, title_block: false, ..Default::default() };
        let r = st.apply(&mut app).unwrap();
        assert_eq!(r["size"], "A3");
        assert_eq!(r["orientation"], "portrait");
        assert_eq!(r["scaleLabel"], "1:2");
        assert_eq!(r["titleBlock"], false);
        assert_eq!(r["drawFrame"], true);
        let d = app.session.doc().unwrap();
        assert_eq!(d.header.f64("DIMSCALE", 0.0), 2.0);
        assert!(d.layer("01_외형선").is_some());
        assert!(d.layer("KS_BORDER").is_some());
    }

    #[test]
    fn applying_twice_replaces_the_earlier_border_without_stacking_it() {
        let mut app = app();
        let st = KsPaperState::default();
        let first = st.apply(&mut app).unwrap();
        let st2 = KsPaperState { size: "a2".into(), ..st.clone() };
        let second = st2.apply(&mut app).unwrap();
        assert_eq!(second["removed"], first["handles"].as_array().unwrap().len());
        let d = app.session.doc().unwrap();
        let ks = d.model.iter().filter(|e| e.common.xdata.iter().any(|t| t.code == 1001 && t.value == "KS_PAPER")).count();
        assert_eq!(ks, second["handles"].as_array().unwrap().len());
    }
}
