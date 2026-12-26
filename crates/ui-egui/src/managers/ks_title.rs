//! KS 표제란 자동 기입 팔레트 (`kstitle`): right-dock palette that fills the KS title block
//! (회사명 · 품명 · 도면번호 · 척도 · 투상법 · 작성자 · 검토 · 일자 · 재질 · 리비전 표) inside the
//! current KS paper frame through the engine's `kspaper` (frame only, no simple title box) and
//! `kstitle` commands.
//!
//! The sheet and scale come from the KS paper strip's remembered choices (`ks_paper`): the
//! palette's 용지 · 도각 combo edits them and 척도 shows the strip's scale label, so the 척도
//! cell is filled from the sheet's own scale. 작성일 is left to the engine when empty (today).
//! With `기본값 기억` on, applying stores 회사명 · 작성자 · 검토 · 재질 · 투상법 · 리비전 표 into the
//! interface preferences (`UiState::ks_title`, [`KsTitleDefaults`]) for the next drawing.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::{Color32, RichText, Stroke, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::chrome::ks_paper::{KS_SIZES, KsPaperState};
use crate::theme::Tokens;

static TITLE_GEN: AtomicU32 = AtomicU32::new(0);
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);

const STATE_KEY: &str = "ks_title_state";
const PALETTE_WIDTH: f32 = 320.0;
const PALETTE_MARGIN_X: i8 = 10;
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);

/// The title block defaults remembered across drawings (persisted with the interface state).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KsTitleDefaults {
    pub company: String,
    pub author: String,
    pub checked: String,
    pub material: String,
    /// `"third"` (제3각법) or `"first"` (제1각법).
    pub projection: String,
    pub include_revision_table: bool,
}

impl Default for KsTitleDefaults {
    fn default() -> Self {
        KsTitleDefaults {
            company: "경민테크(주)".into(),
            author: "이해광".into(),
            checked: String::new(),
            material: String::new(),
            projection: "third".into(),
            include_revision_table: true,
        }
    }
}

/// One revision table row of the palette.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RevRow {
    rev: String,
    date: String,
    description: String,
    by: String,
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    open: bool,
    company: String,
    author: String,
    checked: String,
    material: String,
    projection: String,
    remember_defaults: bool,
    drawing_title: String,
    drawing_no: String,
    /// `YYYY-MM-DD`; empty leaves the date to the engine (today).
    date: String,
    /// Current revision letter shown in the 도면번호 cell (`KM-2612-004 (REV B)`).
    revision: String,
    /// The revision row text typed in `리비전 (자동 줄 추가)`, e.g. `REV B · 볼트 홀 PCD 수정`.
    rev_entry: String,
    revisions: Vec<RevRow>,
    include_revision_table: bool,
    error: Option<String>,
    last: Option<String>,
}

impl State {
    fn new(generation: u32, uid: Option<u64>, defaults: &KsTitleDefaults) -> Self {
        State {
            generation,
            uid,
            open: false,
            company: defaults.company.clone(),
            author: defaults.author.clone(),
            checked: defaults.checked.clone(),
            material: defaults.material.clone(),
            projection: if defaults.projection == "first" { "first".into() } else { "third".into() },
            remember_defaults: true,
            drawing_title: String::new(),
            drawing_no: String::new(),
            date: String::new(),
            revision: "A".into(),
            rev_entry: String::new(),
            revisions: Vec::new(),
            include_revision_table: defaults.include_revision_table,
            error: None,
            last: None,
        }
    }

    /// The `kstitle` command parameters for the current fields.
    fn params(&self) -> Value {
        json!({
            "company": self.company.trim(),
            "drawingTitle": self.drawing_title.trim(),
            "drawingNo": self.drawing_no.trim(),
            "author": self.author.trim(),
            "checked": self.checked.trim(),
            "date": self.date.trim(),
            "revision": self.revision.trim(),
            "material": self.material.trim(),
            "projection": self.projection,
            "revisionTable": self.include_revision_table,
            "revisions": self
                .revisions
                .iter()
                .map(|r| json!({ "rev": r.rev, "date": r.date, "description": r.description, "by": r.by }))
                .collect::<Vec<_>>(),
            "replaceExisting": true,
        })
    }

    /// Remember the shared defaults into the interface state when `기본값 기억` is on.
    fn remembered(&self) -> Option<KsTitleDefaults> {
        self.remember_defaults.then(|| KsTitleDefaults {
            company: self.company.trim().to_string(),
            author: self.author.trim().to_string(),
            checked: self.checked.trim().to_string(),
            material: self.material.trim().to_string(),
            projection: if self.projection == "first" { "first".to_string() } else { "third".to_string() },
            include_revision_table: self.include_revision_table,
        })
    }
}

/// Whether the title block palette is open.
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    temp::<State>(ctx, STATE_KEY).is_some_and(|s| s.open)
}

pub(crate) fn open(_app: &mut CadApp) {
    OPEN_REQUEST.store(true, Ordering::Relaxed);
}

/// Close the title block palette if it is open.
pub(crate) fn close(ctx: &egui::Context) {
    if let Some(mut st) = temp::<State>(ctx, STATE_KEY)
        && st.open
    {
        st.open = false;
        set_temp(ctx, STATE_KEY, st);
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

/// Today's local date as `YYYY-MM-DD` (the web build has no clock, so the field stays empty).
fn today_string() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    }
    #[cfg(target_arch = "wasm32")]
    {
        String::new()
    }
}

/// `A3 Landscape (420 × 297 mm)` for a sheet key (`"a3"`) and orientation.
fn sheet_label(size_key: &str, portrait: bool) -> String {
    let (label, w, h) = KS_SIZES
        .iter()
        .find(|(k, _, _, _)| k.eq_ignore_ascii_case(size_key))
        .map(|(_, label, w, h)| (*label, *w, *h))
        .unwrap_or(("A4", 297.0, 210.0));
    let (w, h) = if portrait { (h, w) } else { (w, h) };
    let orient = if portrait { crate::i18n::t("Portrait") } else { crate::i18n::t("Landscape") };
    format!("{label} {orient} ({} × {} mm)", w as i64, h as i64)
}

/// Next single uppercase revision letter (`A` → `B` … `Z` stays `Z`); other text is kept.
fn next_revision(rev: &str) -> String {
    let t = rev.trim();
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_uppercase() && c < 'Z' => ((c as u8 + 1) as char).to_string(),
        _ => t.to_string(),
    }
}

/// Parse the revision entry: `REV B · 볼트 홀 PCD 수정` (or `B · …`) gives the letter and the
/// description; without `·` the current revision letter is used and the whole text is the
/// description.
fn parse_rev_entry(entry: &str, current_rev: &str, date: &str, by: &str) -> RevRow {
    let entry = entry.trim();
    let (rev_part, desc) = match entry.split_once('·') {
        Some((a, b)) => (a.trim(), b.trim()),
        None => ("", entry),
    };
    let head = rev_part.trim();
    let letter = head.strip_prefix("REV").or_else(|| head.strip_prefix("Rev")).or_else(|| head.strip_prefix("rev")).unwrap_or(head).trim();
    let rev = if letter.is_empty() { current_rev.trim() } else { letter };
    RevRow { rev: rev.to_string(), date: date.to_string(), description: desc.to_string(), by: by.trim().to_string() }
}

/// Add the typed revision as a new row of the revision table and advance the revision letter.
fn add_revision(st: &mut State) {
    if st.rev_entry.trim().is_empty() {
        return;
    }
    let date = {
        let typed = st.date.trim();
        if typed.is_empty() { today_string() } else { typed.to_string() }
    };
    let row = parse_rev_entry(&st.rev_entry, &st.revision, &date, &st.author);
    if row.rev.is_empty() && row.description.is_empty() {
        return;
    }
    st.revision = next_revision(&row.rev);
    st.revisions.push(row);
    st.rev_entry.clear();
    st.include_revision_table = true;
}

/// Apply: redraw the KS frame without the simple title box (`kspaper`) and fill the full title
/// block (`kstitle`). The strip's `Title Block` checkbox is turned off so later strip changes do
/// not draw the simple box over the full block.
fn apply_title(app: &mut CadApp, st: &mut State) {
    st.error = None;
    st.last = None;
    if let Some(defaults) = st.remembered() {
        app.ui.ks_title = defaults;
    }
    let mut paper: KsPaperState = app.ui.ks_paper.clone();
    paper.title_block = false;
    paper.draw_frame = true;
    paper.replace_existing = true;
    app.ui.ks_paper = paper.clone();
    if let Err(e) = paper.apply(app) {
        st.error = Some(e);
        return;
    }
    match app.run("kstitle", st.params()) {
        Ok(v) => {
            st.last = Some(v["message"].as_str().unwrap_or_default().to_string());
        }
        Err(e) => st.error = Some(e),
    }
}

/// The title block palette, drawn from `CadApp::draw` on the right edge when open.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    if want && app.session.doc().is_ok() {
        super::ks_parts::close(&ctx);
        super::ks_calc::close(&ctx);
        super::ks_detail::close(&ctx);
        super::ks_ai::close(&ctx);
        let uid = drawing_uid(app);
        let generation = TITLE_GEN.load(Ordering::Relaxed);
        let existing = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
        match existing {
            Some(mut st) => {
                st.open = true;
                st.error = None;
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                TITLE_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(TITLE_GEN.load(Ordering::Relaxed), uid, &app.ui.ks_title);
                st.open = true;
                set_temp(&ctx, STATE_KEY, st);
            }
        }
    }
    let uid = drawing_uid(app);
    let generation = TITLE_GEN.load(Ordering::Relaxed);
    let Some(mut st) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open) else { return };
    if app.session.doc().is_err() {
        st.open = false;
        set_temp(&ctx, STATE_KEY, st);
        return;
    }

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut apply_clicked = false;
    let mut add_clicked = false;
    let mut remove_row: Option<usize> = None;
    let mut paper_edit = app.ui.ks_paper.clone();
    let mut paper_changed = false;
    egui::Panel::right("cc_ks_title")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(PALETTE_MARGIN_X, 8)))
        .show(ui, |ui| {
            let inner_w = (PALETTE_WIDTH - 2.0 * f32::from(PALETTE_MARGIN_X)).max(120.0);
            let min = ui.cursor().min;
            ui.expand_to_include_rect(egui::Rect::from_min_size(min, vec2(inner_w, 0.0)));
            ui.set_width_range(inner_w..=inner_w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("KS Title Block Auto-Fill")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Close")));
                    if resp.clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::t("Sheet / Frame")).weak());
            egui::ComboBox::from_id_salt("ks_title_sheet").width(inner_w).selected_text(sheet_label(&paper_edit.size, paper_edit.portrait)).show_ui(
                ui,
                |ui| {
                    for (key, _, _, _) in KS_SIZES {
                        for portrait in [false, true] {
                            let selected = paper_edit.size.eq_ignore_ascii_case(key) && paper_edit.portrait == portrait;
                            if ui.selectable_label(selected, sheet_label(key, portrait)).clicked() && !selected {
                                paper_edit.size = key.to_string();
                                paper_edit.portrait = portrait;
                                paper_changed = true;
                            }
                        }
                    }
                },
            );
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Company name")).weak()).on_hover_text(crate::i18n::t("Company name shown in the title block"));
            ui.add(egui::TextEdit::singleline(&mut st.company).desired_width(inner_w));
            ui.label(RichText::new(crate::i18n::t("Drawing title")).weak()).on_hover_text(crate::i18n::t("Drawing title (part name)"));
            ui.add(egui::TextEdit::singleline(&mut st.drawing_title).desired_width(inner_w));
            ui.label(RichText::new(crate::i18n::t("Drawing number")).weak())
                .on_hover_text(crate::i18n::t("Drawing number with revision, e.g. KM-2612-001 (REV A)"));
            ui.add(egui::TextEdit::singleline(&mut st.drawing_no).desired_width(inner_w).hint_text("KM-2612-001"));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Scale (title block)")).weak())
                    .on_hover_text(crate::i18n::t("Scale is taken automatically from the selected sheet and scale"));
                ui.label(RichText::new(paper_edit.scale_label()).strong());
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::t("Projection")).weak()).on_hover_text(crate::i18n::t("Projection method (KS B 0001)"));
                let current = if st.projection == "first" { crate::i18n::t("First angle") } else { crate::i18n::t("Third angle") };
                egui::ComboBox::from_id_salt("ks_title_projection").width(86.0).selected_text(current).show_ui(ui, |ui| {
                    for (key, label) in [("third", crate::i18n::t("Third angle")), ("first", crate::i18n::t("First angle"))] {
                        if ui.selectable_label(st.projection == key, label).clicked() {
                            st.projection = key.to_string();
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Material (optional)")).weak());
            ui.add(egui::TextEdit::singleline(&mut st.material).desired_width(inner_w));
            ui.label(RichText::new(crate::i18n::t("Author")).weak()).on_hover_text(crate::i18n::t("Author who drew the sheet"));
            ui.add(egui::TextEdit::singleline(&mut st.author).desired_width(inner_w));
            ui.label(RichText::new(crate::i18n::t("Checked by (optional)")).weak())
                .on_hover_text(crate::i18n::t("Checker / approver (optional, adds a column)"));
            ui.add(egui::TextEdit::singleline(&mut st.checked).desired_width(inner_w));
            ui.label(RichText::new(crate::i18n::t("Date (empty = today)")).weak())
                .on_hover_text(crate::i18n::t("Date written as YYYY-MM-DD; empty fills today"));
            ui.add(egui::TextEdit::singleline(&mut st.date).desired_width(inner_w).hint_text(today_string()));
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::t("Revision (auto-add row)")).weak())
                .on_hover_text(crate::i18n::t("Type a revision line as REV B · change note and press Add revision row"));
            ui.add(
                egui::TextEdit::singleline(&mut st.rev_entry).desired_width(inner_w).hint_text(crate::i18n::t("e.g. REV B · bolt hole PCD change")),
            );
            if st.revisions.is_empty() {
                ui.label(RichText::new(crate::i18n::t("No revision rows")).weak().small());
            } else {
                for (i, row) in st.revisions.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let line = format!("{}  {}  {}  {}", row.rev, row.date, row.description, row.by);
                        ui.add(egui::Label::new(RichText::new(line).small().color(t.text)).selectable(false).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let resp = ui.small_button("✕").on_hover_text(crate::i18n::t("Remove revision row"));
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Remove revision row")));
                            if resp.clicked() {
                                remove_row = Some(i);
                            }
                        });
                    });
                }
            }
            ui.add_space(2.0);
            ui.checkbox(&mut st.include_revision_table, crate::i18n::t("Include revision table"))
                .on_hover_text(crate::i18n::t("Draws the revision table above the title block"));
            ui.checkbox(&mut st.remember_defaults, crate::i18n::t("Remember defaults"))
                .on_hover_text(crate::i18n::t("Keep company, author, material and projection for the next title block"));
            ui.add_space(4.0);
            if let Some(last) = &st.last {
                ui.label(RichText::new(last.as_str()).small().color(Color32::from_rgb(0x6a, 0xc7, 0x8a)));
            }
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).small().color(t.warn));
            }
            ui.add_space(2.0);
            let gap = ui.spacing().item_spacing.x;
            let button_w = ((inner_w - gap) / 2.0).max(60.0);
            ui.horizontal(|ui| {
                let can_add = !st.rev_entry.trim().is_empty();
                let add = egui::Button::new(RichText::new(crate::i18n::t("Add revision row")).small()).min_size(vec2(button_w, 30.0));
                let add = ui.add_enabled(can_add, add).on_hover_text(crate::i18n::t("Adds the revision as a new row of the revision table"));
                if add.clicked() {
                    add_clicked = true;
                }
                let apply = egui::Button::new(RichText::new(crate::i18n::t("Apply title block")).strong().color(Color32::WHITE))
                    .fill(ACTIVE_BLUE)
                    .stroke(Stroke::NONE)
                    .min_size(vec2(button_w, 30.0));
                if ui
                    .add(apply)
                    .on_hover_text(crate::i18n::t("Draws the frame without the simple title box, then fills the KS title block"))
                    .clicked()
                {
                    apply_clicked = true;
                }
            });
        });

    if paper_changed {
        paper_edit.title_block = false;
        app.ui.ks_paper = paper_edit;
    }
    if let Some(i) = remove_row
        && i < st.revisions.len()
    {
        st.revisions.remove(i);
    }
    if add_clicked {
        add_revision(&mut st);
    }
    if apply_clicked {
        apply_title(app, &mut st);
    }
    if close_clicked {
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

    fn app() -> CadApp {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        app
    }

    /// How many entities carry the `KS_TITLE` xdata (the title block this palette drew).
    fn title_count(d: &cadcraft_doc::Drawing) -> usize {
        d.model.iter().filter(|e| e.common.xdata.iter().any(|t| t.code == 1001 && t.value == "KS_TITLE")).count()
    }

    #[test]
    fn default_state_comes_from_the_remembered_defaults_and_params_match_the_engine() {
        let _g = lock();
        let st = State::new(1, None, &KsTitleDefaults::default());
        assert_eq!(st.company, "경민테크(주)");
        assert_eq!(st.author, "이해광");
        assert_eq!(st.projection, "third");
        assert_eq!(st.revision, "A");
        assert!(st.include_revision_table && st.remember_defaults);
        let p = st.params();
        assert_eq!(p["company"], "경민테크(주)");
        assert_eq!(p["projection"], "third");
        assert_eq!(p["revisionTable"], true);
        assert_eq!(p["replaceExisting"], true);
        assert_eq!(p["revisions"], json!([]));
        assert_eq!(p["date"], "");
        // Remembered defaults are written back with the trimmed fields.
        let mut st2 = st.clone();
        st2.company = " 새회사 ".into();
        st2.projection = "first".into();
        let d = st2.remembered().unwrap();
        assert_eq!((d.company.as_str(), d.projection.as_str()), ("새회사", "first"));
        st2.remember_defaults = false;
        assert!(st2.remembered().is_none());
    }

    #[test]
    fn revision_entry_parses_letter_and_description_and_advances_the_letter() {
        let _g = lock();
        let row = parse_rev_entry("REV B · 볼트 홀 PCD 수정", "A", "2026-12-25", "이해광");
        assert_eq!(
            (row.rev.as_str(), row.description.as_str(), row.date.as_str(), row.by.as_str()),
            ("B", "볼트 홀 PCD 수정", "2026-12-25", "이해광")
        );
        let row = parse_rev_entry("치수 수정", "C", "2026-12-25", "이해광");
        assert_eq!((row.rev.as_str(), row.description.as_str()), ("C", "치수 수정"));
        let row = parse_rev_entry("B · 도면번호 변경", "A", "2026-12-25", "");
        assert_eq!((row.rev.as_str(), row.description.as_str()), ("B", "도면번호 변경"));
        assert_eq!(next_revision("A"), "B");
        assert_eq!(next_revision("Z"), "Z");
        assert_eq!(next_revision("A1"), "A1");
        let mut st = State::new(1, None, &KsTitleDefaults::default());
        st.rev_entry = "REV B · 볼트 홀 PCD 수정".into();
        add_revision(&mut st);
        assert_eq!(st.revisions.len(), 1);
        assert_eq!(st.revisions[0].rev, "B");
        assert_eq!(st.revisions[0].date, today_string(), "the row takes today when Date is empty");
        assert_eq!(st.revision, "C", "the revision letter advances");
        assert!(st.rev_entry.is_empty());
        // An empty entry adds nothing.
        add_revision(&mut st);
        assert_eq!(st.revisions.len(), 1);
        let p = st.params();
        assert_eq!(p["revisions"][0]["description"], "볼트 홀 PCD 수정");
        assert_eq!(p["revision"], "C");
    }

    #[test]
    fn sheet_labels_and_today() {
        let _g = lock();
        crate::i18n::with_language("en", || {
            assert_eq!(sheet_label("a3", false), "A3 Landscape (420 × 297 mm)");
            assert_eq!(sheet_label("a3", true), "A3 Portrait (297 × 420 mm)");
            assert_eq!(sheet_label("a4", false), "A4 Landscape (297 × 210 mm)");
            assert_eq!(sheet_label("unknown", false), "A4 Landscape (297 × 210 mm)");
        });
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(today_string().len(), 10, "YYYY-MM-DD");
    }

    #[test]
    fn palette_applies_the_frame_and_full_title_block_and_remembers_defaults() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = app();
        // An earlier KS frame with the simple title box: applying replaces it with the full block.
        app.session.execute("kspaper", &json!({ "size": "a4" })).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx), "title palette opened");
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.drawing_title = "집진기 플랜지 하우징".into();
            st.drawing_no = "KM-2612-004".into();
            st.material = "SS400".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Apply title block")).click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).expect("state");
        assert!(st.error.is_none(), "apply error: {:?}", st.error);
        assert_eq!(st.last.as_deref(), Some("A4 1:1 KS 표제란이 기입되었습니다. (KM-2612-004 REV A)"));
        // The strip's simple-title checkbox is turned off so later strip changes do not overlap it.
        assert!(!h.state().ui.ks_paper.title_block);
        {
            let d = h.state().session.doc().unwrap();
            let texts: Vec<String> = d
                .model
                .iter()
                .filter_map(|e| match &e.kind {
                    cadcraft_doc::EntityKind::Text(t) if e.common.layer == "KSP_TITLE" => Some(t.value.clone()),
                    _ => None,
                })
                .collect();
            for want in ["집진기 플랜지 하우징", "경민테크(주)", "KM-2612-004 (REV A)", "1:1", "SS400", "이해광", "제3각법", "A4 (297×210)"]
            {
                assert!(texts.iter().any(|t| t == want), "missing {want:?} in {texts:?}");
            }
            // The simple box from kspaper is gone and the frame remains one KS sheet.
            assert!(!texts.iter().any(|t| t == "도명"));
            assert!(d.model.iter().any(|e| e.common.layer == "paper"));
        }
        // Remembered defaults follow the applied fields.
        assert_eq!(h.state().ui.ks_title.company, "경민테크(주)");
        assert_eq!(h.state().ui.ks_title.material, "SS400");
        assert_eq!(h.state().ui.ks_title.author, "이해광");
        // Applying again with another title replaces the block instead of stacking it.
        let before = title_count(h.state().session.doc().unwrap());
        assert!(before > 0, "title entities present");
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.drawing_title = "새 도면".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Apply title block")).click();
        h.run_steps(2);
        {
            let d = h.state().session.doc().unwrap();
            let titles: Vec<String> = d
                .model
                .iter()
                .filter_map(|e| match &e.kind {
                    cadcraft_doc::EntityKind::Text(t) if e.common.layer == "KSP_TITLE" => Some(t.value.clone()),
                    _ => None,
                })
                .collect();
            assert!(titles.iter().any(|t| t == "새 도면"));
            assert!(!titles.iter().any(|t| t == "집진기 플랜지 하우징"));
            assert_eq!(title_count(d), before, "second apply replaces the first block");
        }
        // Remember off: a changed company is not written into the interface defaults.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.remember_defaults = false;
            st.company = "임시회사".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Apply title block")).click();
        h.run_steps(2);
        assert_eq!(h.state().ui.ks_title.company, "경민테크(주)", "remember off keeps the stored defaults");
        // × closes the palette.
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(!is_open(&h.ctx));
    }

    #[test]
    fn add_revision_row_button_fills_the_table_and_remove_button_drops_it() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let mut app = app();
        // The strip's remembered choices: A3 1:2 (the palette's 용지 · 도각 combo and 척도 read them).
        app.ui.ks_paper.size = "a3".into();
        app.ui.ks_paper.scale = 2.0;
        app.session.execute("kspaper", &json!({ "size": "a3", "scale": 2.0, "title_block": false })).unwrap();
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        assert!(is_open(&h.ctx));
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.rev_entry = "REV B · 볼트 홀 PCD 수정".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Add revision row")).click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert_eq!(st.revisions.len(), 1);
        assert_eq!((st.revisions[0].rev.as_str(), st.revisions[0].description.as_str()), ("B", "볼트 홀 PCD 수정"));
        assert_eq!(st.revision, "C");
        // Apply: the revision table is drawn above the title block on the A3 1:2 sheet.
        h.get_by_label(crate::i18n::t("Apply title block")).click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.error.is_none(), "{:?}", st.error);
        {
            let d = h.state().session.doc().unwrap();
            let texts: Vec<String> = d
                .model
                .iter()
                .filter_map(|e| match &e.kind {
                    cadcraft_doc::EntityKind::Text(t) if e.common.layer == "KSP_TITLE" => Some(t.value.clone()),
                    _ => None,
                })
                .collect();
            assert!(texts.iter().any(|t| t == "볼트 홀 PCD 수정"), "{texts:?}");
            assert!(texts.iter().any(|t| t == "1:2"), "scale comes from the strip's A3 1:2 sheet: {texts:?}");
        }
        // The row's ✕ removes it.
        h.get_by_label(crate::i18n::t("Remove revision row")).click();
        h.run_steps(2);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().revisions.is_empty());
    }

    #[test]
    fn toolbar_button_opens_the_palette() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder().with_size(egui::vec2(1400.0, 860.0)).with_accessibility_check(false).allow_missing_glyphs().build_ui_state(
            |ui, app: &mut CadApp| {
                crate::chrome::ks_paper::toolbar(app, ui);
                palette(app, ui);
            },
            app,
        );
        h.run_steps(2);
        assert!(!is_open(&h.ctx), "closed by default");
        h.get_by_label(crate::i18n::t("Title Block Auto-Fill")).click();
        h.run_steps(2);
        assert!(is_open(&h.ctx), "the strip's Title Block Auto-Fill button opens the palette");
    }

    #[test]
    fn new_labels_are_translated_to_korean_and_chinese() {
        let _g = lock();
        for (en, ko) in [
            ("Title Block Auto-Fill", "표제란 자동 기입"),
            ("KS Title Block Auto-Fill", "KS 표제란 자동 기입"),
            ("Sheet / Frame", "용지 · 도각"),
            ("Company name", "회사명"),
            ("Drawing title", "품명 (도면 제목)"),
            ("Drawing number", "도면번호"),
            ("Scale (title block)", "척도"),
            ("Projection", "투상법"),
            ("Third angle", "제3각법"),
            ("First angle", "제1각법"),
            ("Author", "작성자"),
            ("Checked by (optional)", "검토자 (선택)"),
            ("Date (empty = today)", "작성일자 (비우면 오늘)"),
            ("Revision (auto-add row)", "리비전 (자동 줄 추가)"),
            ("Add revision row", "리비전 줄 추가"),
            ("Remove revision row", "리비전 행 삭제"),
            ("No revision rows", "리비전 행 없음"),
            ("Apply title block", "표제란 자동 적용"),
            ("Include revision table", "리비전 표 함께 삽입"),
            ("Remember defaults", "기본값 기억"),
        ] {
            assert_eq!(crate::i18n::tr("ko", en), ko, "ko label {en}");
        }
        for (en, zh) in [
            ("Title Block Auto-Fill", "标题栏自动填写"),
            ("KS Title Block Auto-Fill", "KS 标题栏自动填写"),
            ("Sheet / Frame", "图纸·图框"),
            ("Company name", "公司名"),
            ("Drawing title", "品名（图纸标题）"),
            ("Drawing number", "图号"),
            ("Scale (title block)", "比例"),
            ("Projection", "投影法"),
            ("Third angle", "第三角法"),
            ("First angle", "第一角法"),
            ("Author", "设计者"),
            ("Checked by (optional)", "审核者（可选）"),
            ("Date (empty = today)", "填写日期（留空为今天）"),
            ("Revision (auto-add row)", "修订（自动添加行）"),
            ("Add revision row", "添加修订行"),
            ("Remove revision row", "删除修订行"),
            ("No revision rows", "暂无修订行"),
            ("Apply title block", "自动应用标题栏"),
            ("Include revision table", "同时插入修订表"),
            ("Remember defaults", "记住默认值"),
        ] {
            assert_eq!(crate::i18n::tr("zh", en), zh, "zh label {en}");
        }
    }
}
