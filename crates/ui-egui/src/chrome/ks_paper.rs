//! The KS paper strip beneath the menu bar: one click applies a KS sheet size (A1–A4) with the
//! drawing scale, orientation, title block and replace/add mode chosen here, through the engine
//! `kspaper` command.

use egui::{Color32, RichText, Stroke, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// Sheet buttons, largest first: `(key, label)`.
pub const SIZES: [(&str, &str); 4] = [("a1", "A1"), ("a2", "A2"), ("a3", "A3"), ("a4", "A4")];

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
}

impl Default for KsPaperState {
    fn default() -> Self {
        KsPaperState { size: "a4".into(), scale: 1.0, portrait: false, title_block: true, replace_existing: true }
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
        })
    }

    /// The scale label shown in the dropdown (`1:1`, `1:2`, … `2:1`).
    pub fn scale_label(&self) -> &'static str {
        SCALES.iter().find(|(s, _)| (*s - self.scale).abs() < 1e-9).map_or("1:1", |(_, label)| *label)
    }

    /// Apply the current choices: run `kspaper` and fit the view to the new sheet.
    pub fn apply(&self, app: &mut CadApp) -> Result<Value, String> {
        let result = app.run("kspaper", self.params())?;
        let _ = app.run("zoom.extents", json!({}));
        Ok(result)
    }
}

/// Draw the KS paper strip: label, A1–A4 buttons, scale list, orientation toggle, title-block
/// checkbox and replace/add checkbox. Any change re-applies `kspaper` (which replaces only its
/// own earlier entities, or adds the new frame beside them when `Replace Existing` is off).
pub fn toolbar(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let mut state = app.ui.ks_paper.clone();
    let mut changed = false;
    egui::Panel::top("cc_ks_paper").exact_size(32.0).frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 4))).show(
        ui,
        |ui| {
            egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(8, 1)).show(
                ui,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 0.0);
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
                },
            );
        },
    );
    app.ui.ks_paper = state.clone();
    if changed && let Err(e) = state.apply(app) {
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
        assert_eq!(st.params(), json!({ "size": "a4", "scale": 1.0, "orientation": "landscape", "title_block": true, "replace_existing": true }));
    }

    #[test]
    fn saved_state_without_replace_existing_defaults_to_replace() {
        let st: KsPaperState = serde_json::from_str(r#"{"size":"a3","scale":2.0,"portrait":true,"titleBlock":false}"#).unwrap();
        assert_eq!(st.size, "a3");
        assert_eq!(st.scale, 2.0);
        assert!(st.portrait);
        assert!(!st.title_block);
        assert!(st.replace_existing, "older saved preferences keep replace mode");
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
