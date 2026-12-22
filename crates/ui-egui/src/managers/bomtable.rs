//! The Part Table dialog (BOMTABLE): edit a table or BOM in a modal window, like a spreadsheet,
//! and insert the completed native `ACAD_TABLE` into the drawing at once.
//!
//! The dialog holds its cell grid, column widths and alignments, row height, text height and
//! insertion point; Insert into Drawing runs the engine's `bomtable.insert` command, and Pick
//! Point on Canvas hides the dialog and places the same table with an interactive point click.
//! Everything goes through the engine command, so the insertion is a single undo step.

use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_doc::{EntityKind, Handle};
use cadcraft_engine::doc::Drawing;
use egui::RichText;
use serde_json::{Value, json};

use super::{Action, CadApp, no_drawing, set_temp, temp};
use crate::theme::Tokens;

/// Bumped each time BOMTABLE opens its dialog, so it starts fresh with the BOM template.
static BOMTABLE_GEN: AtomicU32 = AtomicU32::new(0);

const STATE_KEY: &str = "bomtable_state";

/// The BOM template's columns: header, default width at a 2.5 text height (mm), alignment.
const BOM_COLUMNS: [(&str, f64, Align); 6] = [
    ("품번", 15.0, Align::Center),
    ("품명", 45.0, Align::Left),
    ("재질", 20.0, Align::Center),
    ("규격", 35.0, Align::Left),
    ("수량", 12.0, Align::Center),
    ("비고", 30.0, Align::Left),
];
/// Empty data rows the BOM template starts with (under its header row).
const BOM_DATA_ROWS: usize = 3;
const MAX_ROWS: usize = 500;
const MAX_COLS: usize = 50;

/// Screen pixels per millimetre for the grid cells (the scale the dialog has always used:
/// a 15 mm column is 60 px wide).
const GRID_PX_PER_MM: f32 = 4.0;
/// The on-screen cell size limits: a very narrow column or short row stays usable.
const GRID_MIN_COL_PX: f32 = 32.0;
const GRID_MAX_COL_PX: f32 = 640.0;
const GRID_MIN_ROW_PX: f32 = 18.0;
const GRID_MAX_ROW_PX: f32 = 800.0;
/// Width of the row-number column that carries the row height drag handle.
const ROW_NUMBER_W: f32 = 28.0;
const GRID_HEADER_H: f32 = 22.0;
/// Width of the invisible strip on a column's right edge that starts a width drag.
const COL_RESIZE_HIT_PX: f32 = 8.0;
/// Limits for resizing by dragging a column edge or a row number.
const MIN_COL_WIDTH_MM: f64 = 5.0;
const MAX_COL_WIDTH_MM: f64 = 500.0;
const MIN_ROW_HEIGHT_MM: f64 = 4.0;
const MAX_ROW_HEIGHT_MM: f64 = 200.0;

/// A column's text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn label(self) -> &'static str {
        match self {
            Self::Left => crate::tl!("Left"),
            Self::Center => crate::tl!("Center"),
            Self::Right => crate::tl!("Right"),
        }
    }

    fn json(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

/// The dialog's state while open (also kept while the dialog is hidden for a canvas point pick).
#[derive(Clone, Debug)]
pub(crate) struct State {
    generation: u32,
    uid: Option<u64>,
    /// The table being edited in place (`None`: the dialog builds a new table).
    edit_handle: Option<Handle>,
    data: Vec<Vec<String>>,
    col_widths: Vec<f64>,
    col_aligns: Vec<Align>,
    row_height: f64,
    text_height: f64,
    /// Row and column counts the Empty Table button builds.
    empty_rows: usize,
    empty_cols: usize,
    at_x: f64,
    at_y: f64,
    /// The cell last given keyboard focus: Delete Row / Delete Column target its row or column.
    focus: Option<(usize, usize)>,
    error: Option<String>,
    /// The dialog is hidden while the interactive `bomtable.insert` command waits for a point.
    picking: bool,
    pick_uid: Option<u64>,
    pick_tables: usize,
}

impl State {
    fn cols(&self) -> usize {
        self.col_widths.len()
    }

    fn rows(&self) -> usize {
        self.data.len()
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

/// The current table style's text height and margin, for the dialog's new defaults.
fn style_defaults(doc: Option<&Drawing>) -> (f64, f64) {
    let th = doc
        .and_then(|d| {
            let cur = d.header.str("CTABLESTYLE", "Standard");
            d.table_styles.iter().find(|s| s.name.eq_ignore_ascii_case(&cur)).or(d.table_styles.first()).map(|s| s.text_height)
        })
        .filter(|h| h.is_finite() && *h > 0.0)
        .unwrap_or(2.5);
    let margin = doc
        .and_then(|d| {
            let cur = d.header.str("CTABLESTYLE", "Standard");
            d.table_styles.iter().find(|s| s.name.eq_ignore_ascii_case(&cur)).or(d.table_styles.first()).map(|s| s.margin)
        })
        .filter(|m| m.is_finite() && *m >= 0.0)
        .unwrap_or(1.0);
    (th, margin)
}

/// A fresh dialog state with the BOM template loaded.
fn default_state(generation: u32, uid: Option<u64>, doc: Option<&Drawing>) -> State {
    let (th, margin) = style_defaults(doc);
    let row_height = th * 5.0 / 3.0 + 2.0 * margin;
    let mut st = State {
        generation,
        uid,
        edit_handle: None,
        data: Vec::new(),
        col_widths: Vec::new(),
        col_aligns: Vec::new(),
        row_height,
        text_height: th,
        empty_rows: 3,
        empty_cols: 4,
        at_x: 0.0,
        at_y: 0.0,
        focus: None,
        error: None,
        picking: false,
        pick_uid: None,
        pick_tables: 0,
    };
    apply_bom_template(&mut st);
    st
}

/// Load the BOM template: `품번 | 품명 | 재질 | 규격 | 수량 | 비고` with a header row and empty
/// data rows. Widths follow the current text height (the defaults are for 2.5).
fn apply_bom_template(st: &mut State) {
    let k = if st.text_height.is_finite() && st.text_height > 0.0 { st.text_height / 2.5 } else { 1.0 };
    st.col_widths = BOM_COLUMNS.iter().map(|(_, w, _)| *w * k).collect();
    st.col_aligns = BOM_COLUMNS.iter().map(|(_, _, a)| *a).collect();
    let cols = BOM_COLUMNS.len();
    let mut data: Vec<Vec<String>> = Vec::with_capacity(BOM_DATA_ROWS + 1);
    data.push(BOM_COLUMNS.iter().map(|(h, _, _)| (*h).to_string()).collect());
    for _ in 0..BOM_DATA_ROWS {
        data.push(vec![String::new(); cols]);
    }
    st.data = data;
    st.focus = None;
    st.error = None;
}

/// The dialog state for editing the existing table `handle`: its cells, column widths and
/// alignments, row height, text height and insertion point read from the drawing.
fn state_for_table(generation: u32, uid: Option<u64>, handle: Handle, doc: &Drawing) -> Option<State> {
    let params = cadcraft_engine::cmd::table::part_table_params(doc, handle).ok()?;
    let data: Vec<Vec<String>> = params["data"]
        .as_array()?
        .iter()
        .map(|row| row.as_array().map(|r| r.iter().map(|c| c.as_str().unwrap_or_default().to_string()).collect()).unwrap_or_default())
        .collect();
    if data.is_empty() {
        return None;
    }
    let col_widths: Vec<f64> = params["col_widths"].as_array()?.iter().filter_map(Value::as_f64).collect();
    if col_widths.is_empty() {
        return None;
    }
    let col_aligns: Vec<Align> = params["col_aligns"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| match v.as_str() {
                    Some("center") => Align::Center,
                    Some("right") => Align::Right,
                    _ => Align::Left,
                })
                .collect()
        })
        .unwrap_or_default();
    let at = params["at"].as_array();
    let mut st = State {
        generation,
        uid,
        edit_handle: Some(handle),
        data,
        col_widths,
        col_aligns,
        row_height: params["row_height"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(8.0),
        text_height: params["text_height"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(2.5),
        empty_rows: 3,
        empty_cols: 4,
        at_x: at.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(0.0),
        at_y: at.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
        focus: None,
        error: None,
        picking: false,
        pick_uid: None,
        pick_tables: 0,
    };
    normalize(&mut st);
    Some(st)
}

/// Load a blank table of `empty_rows` × `empty_cols` cells with all columns left aligned.
fn apply_empty_template(st: &mut State) {
    let cols = st.empty_cols.clamp(1, MAX_COLS);
    let rows = st.empty_rows.clamp(1, MAX_ROWS);
    let k = if st.text_height.is_finite() && st.text_height > 0.0 { st.text_height / 2.5 } else { 1.0 };
    st.col_widths = vec![20.0 * k; cols];
    st.col_aligns = vec![Align::Left; cols];
    st.data = vec![vec![String::new(); cols]; rows];
    st.focus = None;
    st.error = None;
}

/// Keep every row as wide as the column lists after adding or removing columns.
fn normalize(st: &mut State) {
    let cols = st.col_widths.len().max(1);
    st.col_widths.resize(cols, 20.0);
    st.col_aligns.resize(cols, Align::Left);
    for row in &mut st.data {
        row.resize(cols, String::new());
    }
    if st.data.is_empty() {
        st.data.push(vec![String::new(); cols]);
    }
    if let Some((r, c)) = st.focus
        && (r >= st.data.len() || c >= cols)
    {
        st.focus = None;
    }
}

fn add_row(st: &mut State) {
    if st.data.len() >= MAX_ROWS {
        return;
    }
    let cols = st.cols();
    st.data.push(vec![String::new(); cols]);
    st.error = None;
}

fn delete_row(st: &mut State) {
    if st.data.len() <= 1 {
        return;
    }
    let r = st.focus.map_or(st.data.len() - 1, |(r, _)| r).min(st.data.len() - 1);
    st.data.remove(r);
    if let Some((fr, _)) = &mut st.focus {
        if *fr > r {
            *fr -= 1;
        } else if *fr == r {
            st.focus = None;
        }
    }
    st.error = None;
}

fn add_column(st: &mut State) {
    if st.cols() >= MAX_COLS {
        return;
    }
    let w = st.col_widths.last().copied().filter(|w| w.is_finite() && *w > 0.0).unwrap_or(20.0);
    st.col_widths.push(w);
    st.col_aligns.push(Align::Left);
    for row in &mut st.data {
        row.push(String::new());
    }
    st.error = None;
}

fn delete_column(st: &mut State) {
    if st.cols() <= 1 {
        return;
    }
    let c = st.focus.map_or(st.cols() - 1, |(_, c)| c).min(st.cols() - 1);
    st.col_widths.remove(c);
    st.col_aligns.remove(c);
    for row in &mut st.data {
        if c < row.len() {
            row.remove(c);
        }
    }
    if let Some((_, fc)) = &mut st.focus {
        if *fc > c {
            *fc -= 1;
        } else if *fc == c {
            st.focus = None;
        }
    }
    st.error = None;
}

/// Fill the first column with 1, 2, 3…: starting at row 0 when the first cell is empty or a
/// number, or at row 1 when row 0 is a header (its first cell is non-numeric text).
fn fill_part_numbers(data: &mut [Vec<String>]) {
    let header = data.first().and_then(|r| r.first()).is_some_and(|s| !s.trim().is_empty() && s.trim().parse::<f64>().is_err());
    let start = usize::from(header);
    for (i, row) in data.iter_mut().skip(start).enumerate() {
        if row.is_empty() {
            row.push(String::new());
        }
        row[0] = (i + 1).to_string();
    }
}

/// The `bomtable.insert` parameters for the dialog's current table.
fn insert_params(st: &State) -> Result<Value, String> {
    if st.data.is_empty() || st.cols() == 0 {
        return Err(crate::tl!("The table has no cells").to_string());
    }
    if !(st.text_height.is_finite() && st.text_height > 0.0) {
        return Err(crate::tl!("Text height must be a positive number").to_string());
    }
    if !(st.row_height.is_finite() && st.row_height > 0.0) {
        return Err(crate::tl!("Row height must be a positive number").to_string());
    }
    if st.col_widths.iter().any(|w| !(w.is_finite() && *w > 0.0)) {
        return Err(crate::tl!("Column width must be a positive number").to_string());
    }
    if !(st.at_x.is_finite() && st.at_y.is_finite()) {
        return Err(crate::tl!("Insertion point must be a number").to_string());
    }
    let cols = st.cols();
    let data: Vec<Vec<String>> = st.data.iter().map(|row| (0..cols).map(|c| row.get(c).cloned().unwrap_or_default()).collect()).collect();
    let aligns: Vec<&str> = st.col_aligns.iter().map(|a| a.json()).collect();
    Ok(json!({
        "data": data,
        "col_widths": st.col_widths,
        "row_height": st.row_height,
        "text_height": st.text_height,
        "col_aligns": aligns,
        "at": [st.at_x, st.at_y],
    }))
}

/// Insert the dialog's table through `bomtable.insert`, or update the table it edits in place
/// through `bomtable.update`; on error, keep the dialog open with the message. Returns whether the
/// drawing was changed.
fn insert_into_drawing(app: &mut CadApp, st: &mut State) -> bool {
    let mut params = match insert_params(st) {
        Ok(p) => p,
        Err(e) => {
            st.error = Some(e);
            return false;
        }
    };
    let (cmd, edited) = match st.edit_handle {
        Some(h) => {
            if let Some(o) = params.as_object_mut() {
                o.insert("handle".into(), json!(h.hex()));
            }
            ("bomtable.update", true)
        }
        None => ("bomtable.insert", false),
    };
    match app.run(cmd, params) {
        Ok(_) => {
            st.error = None;
            if edited {
                st.edit_handle = None;
            }
            true
        }
        Err(e) => {
            st.error = Some(e);
            false
        }
    }
}

/// Count the drawing's Table entities (model, layouts and blocks): a placement pick that ends
/// with more tables than before inserted one.
fn table_count(app: &CadApp) -> usize {
    let count = |store: &cadcraft_doc::EntityStore| store.iter().filter(|e| matches!(e.kind, EntityKind::Table(_))).count();
    app.session
        .doc()
        .map(|d| {
            count(&d.model)
                + d.layouts.iter().map(|l| count(&l.entities)).sum::<usize>()
                + d.blocks.values().map(|b| count(&b.entities)).sum::<usize>()
        })
        .unwrap_or(0)
}

/// Hide the dialog and start the interactive point placement with the current table.
/// Returns true when the command started; on failure the dialog stays open with the error.
fn start_placement(app: &mut CadApp, ctx: &egui::Context, st: &mut State) -> bool {
    let params = match insert_params(st) {
        Ok(p) => p,
        Err(e) => {
            st.error = Some(e);
            set_temp(ctx, STATE_KEY, st.clone());
            return false;
        }
    };
    let uid = drawing_uid(app);
    st.error = None;
    st.picking = true;
    st.pick_uid = uid;
    st.pick_tables = table_count(app);
    set_temp(ctx, STATE_KEY, st.clone());
    app.ui.dialog = None;
    if let Err(e) = app.session.start_bom_table(&params) {
        st.picking = false;
        st.pick_uid = None;
        st.error = Some(e.to_string());
        set_temp(ctx, STATE_KEY, st.clone());
        app.ui.dialog = Some("bomtable".into());
        return false;
    }
    true
}

/// Called every frame from [`crate::CadApp::logic`]: when a canvas point placement started by the
/// dialog has ended, reopen the dialog if the pick was cancelled; if the table was inserted, the
/// dialog stays closed.
pub(crate) fn resume(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.picking || app.session.running.is_some() {
        return;
    }
    let uid = drawing_uid(app);
    let placed = uid == st.uid && table_count(app) > st.pick_tables;
    st.picking = false;
    st.pick_uid = None;
    let same_drawing = uid == st.uid;
    set_temp(ctx, STATE_KEY, st);
    if same_drawing && !placed && app.ui.dialog.is_none() {
        app.ui.dialog = Some("bomtable".into());
    }
}

/// Open the Part Table dialog afresh for a new table, from the command line, a menu or the toolbar.
pub(super) fn open(app: &mut CadApp) {
    BOMTABLE_GEN.fetch_add(1, Ordering::Relaxed);
    app.bomtable_edit = None;
    app.ui.dialog = Some("bomtable".into());
}

/// Open the Part Table dialog on the selected table to edit it in place; with no single table
/// selected it opens for a new table.
pub(super) fn open_selected(app: &mut CadApp) {
    let selected = app.session.selection();
    let handle = match selected.as_slice() {
        [h] if app.session.doc().ok().and_then(|d| d.entity(*h)).is_some_and(|e| matches!(e.kind, EntityKind::Table(_))) => Some(*h),
        _ => None,
    };
    match handle {
        Some(h) => open_edit_handle(app, h),
        None => open(app),
    }
}

/// Open the Part Table dialog editing the table `handle` in place.
pub(crate) fn open_edit_handle(app: &mut CadApp, handle: Handle) {
    BOMTABLE_GEN.fetch_add(1, Ordering::Relaxed);
    app.bomtable_edit = Some(handle);
    app.ui.dialog = Some("bomtable".into());
}

/// Open the Part Table dialog to edit the selected table (BOMTABLE.EDIT).
pub(crate) fn open_edit(app: &mut CadApp) {
    open_selected(app);
}

fn draw_templates(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::tl!("Template")).strong());
        if ui.button(crate::tl!("BOM Template")).on_hover_text(crate::tl!("Part No. | Part Name | Material | Spec | Qty | Remarks")).clicked() {
            apply_bom_template(st);
        }
        ui.separator();
        let rows_label = ui.label(crate::tl!("Rows"));
        ui.add(egui::DragValue::new(&mut st.empty_rows).speed(0.2).range(1..=MAX_ROWS)).labelled_by(rows_label.id);
        let cols_label = ui.label(crate::tl!("Columns"));
        ui.add(egui::DragValue::new(&mut st.empty_cols).speed(0.2).range(1..=MAX_COLS)).labelled_by(cols_label.id);
        if ui.button(crate::tl!("Empty Table")).on_hover_text(crate::tl!("Start a blank table with this many rows and columns")).clicked() {
            apply_empty_template(st);
        }
    });
}

fn draw_format(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::tl!("Format")).strong());
        let th_label = ui.label(crate::tl!("Text height"));
        ui.add(egui::DragValue::new(&mut st.text_height).speed(0.1).range(0.001..=1e6).max_decimals(4).update_while_editing(false))
            .labelled_by(th_label.id);
        let rh_label = ui.label(crate::tl!("Row height"));
        ui.add(egui::DragValue::new(&mut st.row_height).speed(0.1).range(0.001..=1e6).max_decimals(4).update_while_editing(false))
            .labelled_by(rh_label.id);
        // A changed row height applies to every row of this simple table.
        ui.label(RichText::new(crate::tl!("(applies to all rows)")).weak());
    });
}

fn draw_column_settings(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::tl!("Column widths and alignment")).strong());
    egui::ScrollArea::vertical().id_salt("bomtable_col_settings").max_height(110.0).auto_shrink([false, true]).show(ui, |ui| {
        for c in 0..st.cols() {
            ui.horizontal(|ui| {
                ui.label(format!("{} {}", crate::tl!("Column"), c + 1));
                let w_label = ui.label(crate::tl!("Width"));
                ui.add(egui::DragValue::new(&mut st.col_widths[c]).speed(0.5).range(0.001..=1e6).max_decimals(3).update_while_editing(false))
                    .labelled_by(w_label.id);
                ui.label(crate::tl!("Align"));
                for align in [Align::Left, Align::Center, Align::Right] {
                    ui.selectable_value(&mut st.col_aligns[c], align, align.label());
                }
            });
        }
    });
}

fn draw_grid_tools(ui: &mut egui::Ui, st: &mut State) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::tl!("+ Add Row")).on_hover_text(crate::tl!("Add a row at the bottom")).clicked() {
            add_row(st);
        }
        if ui
            .add_enabled(st.rows() > 1, egui::Button::new(crate::tl!("- Delete Row")))
            .on_hover_text(crate::tl!("Delete the row of the focused cell (else the last row)"))
            .clicked()
        {
            delete_row(st);
        }
        if ui.button(crate::tl!("+ Add Column")).on_hover_text(crate::tl!("Add a column on the right")).clicked() {
            add_column(st);
        }
        if ui
            .add_enabled(st.cols() > 1, egui::Button::new(crate::tl!("- Delete Column")))
            .on_hover_text(crate::tl!("Delete the column of the focused cell (else the last column)"))
            .clicked()
        {
            delete_column(st);
        }
        if ui
            .button(crate::tl!("Auto-Fill Part Numbers (1, 2, 3...)"))
            .on_hover_text(crate::tl!("Number the first column 1, 2, 3 (skipping a header row)"))
            .clicked()
        {
            fill_part_numbers(&mut st.data);
        }
    });
}

/// Turn a drag in screen pixels into a new size in millimetres, clamped to `min_mm..=max_mm`.
/// A non-finite current value starts from `min_mm`; a non-finite drag delta changes nothing.
fn drag_adjusted_mm(current_mm: f64, delta_px: f32, min_mm: f64, max_mm: f64) -> f64 {
    let base = if current_mm.is_finite() { current_mm } else { min_mm };
    let delta_mm = if delta_px.is_finite() { f64::from(delta_px) / f64::from(GRID_PX_PER_MM) } else { 0.0 };
    (base + delta_mm).clamp(min_mm, max_mm)
}

/// A column width (mm) after dragging its right-edge handle by `delta_px` screen pixels.
fn drag_column_width(current_mm: f64, delta_px: f32) -> f64 {
    drag_adjusted_mm(current_mm, delta_px, MIN_COL_WIDTH_MM, MAX_COL_WIDTH_MM)
}

/// The shared row height (mm) after dragging a row number by `delta_px` screen pixels.
fn drag_row_height(current_mm: f64, delta_px: f32) -> f64 {
    drag_adjusted_mm(current_mm, delta_px, MIN_ROW_HEIGHT_MM, MAX_ROW_HEIGHT_MM)
}

/// On-screen width of a grid cell for a column width in millimetres.
fn col_cell_width_px(width_mm: f64) -> f32 {
    let mm = if width_mm.is_finite() { width_mm } else { 20.0 } as f32;
    (mm * GRID_PX_PER_MM).clamp(GRID_MIN_COL_PX, GRID_MAX_COL_PX)
}

/// On-screen height of a grid row for the shared row height in millimetres.
fn row_cell_height_px(row_height_mm: f64) -> f32 {
    let mm = if row_height_mm.is_finite() { row_height_mm } else { 8.0 } as f32;
    (mm * GRID_PX_PER_MM).clamp(GRID_MIN_ROW_PX, GRID_MAX_ROW_PX)
}

fn draw_grid(ui: &mut egui::Ui, st: &mut State) {
    egui::ScrollArea::both().id_salt("bomtable_grid").max_height(240.0).auto_shrink([false, false]).show(ui, |ui| {
        let tokens = Tokens::get();
        let row_h = row_cell_height_px(st.row_height);
        let mut col_handles: Vec<(usize, egui::Rect)> = Vec::new();
        egui::Grid::new("bomtable_grid_cells").spacing([4.0, 4.0]).show(ui, |ui| {
            let cols = st.cols();
            // Column-number header row: the right edge of each header cell is a drag handle.
            ui.add_sized([ROW_NUMBER_W, GRID_HEADER_H], egui::Label::new(""));
            for c in 0..cols {
                let w = col_cell_width_px(st.col_widths.get(c).copied().unwrap_or(20.0));
                let label = format!("{} {}", crate::tl!("Column"), c + 1);
                let resp = ui.add_sized([w, GRID_HEADER_H], egui::Label::new(RichText::new(label).strong()).truncate());
                let r = resp.rect;
                // The boundary sits in the middle of the 4 px gap between the cells.
                let x = r.right() + 2.0;
                let hit =
                    egui::Rect::from_min_max(egui::pos2(x - COL_RESIZE_HIT_PX / 2.0, r.top()), egui::pos2(x + COL_RESIZE_HIT_PX / 2.0, r.bottom()));
                col_handles.push((c, hit));
            }
            ui.end_row();
            for r in 0..st.data.len() {
                // The row number is the row height drag handle.
                let num = ui.allocate_response(egui::vec2(ROW_NUMBER_W, row_h), egui::Sense::drag());
                ui.painter().text(
                    num.rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}", r + 1),
                    egui::FontId::proportional(13.0),
                    tokens.text_dim,
                );
                let num = num.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(crate::tl!("Drag to change the row height"));
                if num.dragged() {
                    st.row_height = drag_row_height(st.row_height, num.drag_delta().y);
                }
                if num.hovered() || num.dragged() {
                    ui.painter().rect_stroke(num.rect.shrink(1.0), 2.0, egui::Stroke::new(1.0, tokens.accent), egui::StrokeKind::Inside);
                }
                for c in 0..cols {
                    let w = col_cell_width_px(st.col_widths.get(c).copied().unwrap_or(20.0));
                    let name = format!("{} {} · {} {}", crate::tl!("Row"), r + 1, crate::tl!("Column"), c + 1);
                    let resp = ui
                        .add_sized([w, row_h], egui::TextEdit::singleline(&mut st.data[r][c]).id(ui.make_persistent_id(("bomtable_cell", r, c))))
                        .accessible_name(name);
                    if resp.has_focus() {
                        st.focus = Some((r, c));
                    }
                    if resp.changed() {
                        st.error = None;
                    }
                }
                ui.end_row();
            }
        });
        // Register the column handles after the header labels so they sit on top of them.
        for (c, hit) in col_handles {
            if c >= st.col_widths.len() {
                continue;
            }
            let resp = ui
                .interact(hit, ui.make_persistent_id(("bomtable_col_resize", c)), egui::Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text(crate::tl!("Drag to change the column width"));
            if resp.dragged() {
                st.col_widths[c] = drag_column_width(st.col_widths[c], resp.drag_delta().x);
            }
            let x = hit.center().x;
            let color = if resp.dragged() {
                tokens.accent
            } else if resp.hovered() {
                tokens.icon_accent
            } else {
                tokens.border
            };
            let width = if resp.dragged() || resp.hovered() { 2.0 } else { 1.0 };
            ui.painter().line_segment([egui::pos2(x, hit.top()), egui::pos2(x, hit.bottom())], egui::Stroke::new(width, color));
        }
    });
}

/// The Part Table dialog.
pub(super) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) -> Action {
    let uid = drawing_uid(app);
    let generation = BOMTABLE_GEN.load(Ordering::Relaxed);
    let kept = temp::<State>(ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
    let pending = if kept.is_none() { app.bomtable_edit.take() } else { None };
    let Ok(doc) = app.session.doc() else {
        no_drawing(ctx, crate::tl!("Part Table"), open);
        return None;
    };
    let mut st =
        kept.or_else(|| pending.and_then(|h| state_for_table(generation, uid, h, doc))).unwrap_or_else(|| default_state(generation, uid, Some(doc)));
    normalize(&mut st);
    let editing = st.edit_handle.is_some();

    let mut insert_clicked = false;
    let mut pick_clicked = false;
    let mut close_clicked = false;

    let title = crate::tl!("Part Table").to_string();
    egui::Window::new(title)
        .id(egui::Id::unique("bomtable_window"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(780.0, 560.0))
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_min_width(700.0);
            draw_templates(ui, &mut st);
            ui.separator();
            draw_format(ui, &mut st);
            ui.separator();
            draw_column_settings(ui, &mut st);
            ui.separator();
            draw_grid_tools(ui, &mut st);
            ui.label(
                RichText::new(crate::tl!("Drag a column header's right edge to resize the column, or a row number to change the row height")).weak(),
            );
            draw_grid(ui, &mut st);
            ui.separator();
            if let Some(err) = &st.error {
                ui.label(RichText::new(err.as_str()).color(Tokens::get().warn));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::tl!("Insertion point"));
                let x_label = ui.label("X");
                ui.add(egui::DragValue::new(&mut st.at_x).speed(1.0).max_decimals(4)).labelled_by(x_label.id);
                let y_label = ui.label("Y");
                ui.add(egui::DragValue::new(&mut st.at_y).speed(1.0).max_decimals(4)).labelled_by(y_label.id);
                if editing {
                    insert_clicked = ui.button(crate::tl!("Update Table")).on_hover_text(crate::tl!("Update the existing table in place")).clicked();
                } else {
                    insert_clicked = ui
                        .button(crate::tl!("Insert into Drawing"))
                        .on_hover_text(crate::tl!("Insert the completed table into the drawing at the insertion point"))
                        .clicked();
                    pick_clicked = ui
                        .button(crate::tl!("Pick Point on Canvas"))
                        .on_hover_text(crate::tl!("Hide this dialog and click the insertion point in the drawing"))
                        .clicked();
                }
            });
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close_clicked = ui.button(crate::tl!("Close")).clicked();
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
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::{Drawing, Table};
    use cadcraft_engine::Session;
    use serde_json::Value;

    fn app_new() -> CadApp {
        CadApp::new(Session::new(), crate::Services::default())
    }

    fn table_of(app: &CadApp) -> Table {
        app.session
            .doc()
            .unwrap()
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Table(t) => Some(t.clone()),
                _ => None,
            })
            .expect("a table in model space")
    }

    #[test]
    fn route_and_aliases_open_the_dialog_and_json_calls_do_not() {
        let mut app = app_new();
        for id in ["bomtable", "bom", "pt"] {
            app.ui.dialog = None;
            assert!(super::super::route(&mut app, id, &Value::Null).is_some(), "{id}");
            assert_eq!(app.ui.dialog.as_deref(), Some("bomtable"), "{id}");
        }
        app.ui.dialog = None;
        assert!(super::super::route(&mut app, "bomtable", &json!({ "data": [["A"]], "at": [0, 0] })).is_none());
        assert!(app.ui.dialog.is_none());
    }

    #[test]
    fn template_buttons_load_the_bom_and_empty_tables() {
        let mut st = default_state(1, None, Some(&Drawing::default()));
        assert_eq!(st.data[0], vec!["품번", "품명", "재질", "규격", "수량", "비고"]);
        assert_eq!(st.col_aligns, vec![Align::Center, Align::Left, Align::Center, Align::Left, Align::Center, Align::Left]);
        assert_eq!(st.cols(), 6);
        assert_eq!(st.rows(), BOM_DATA_ROWS + 1);
        assert!(st.col_widths[1] > st.col_widths[0], "the part name column is wider than the part number column");
        assert!(st.text_height > 0.0 && st.row_height > st.text_height);

        st.empty_rows = 2;
        st.empty_cols = 3;
        apply_empty_template(&mut st);
        assert_eq!((st.rows(), st.cols()), (2, 3));
        assert!(st.data.iter().all(|r| r.len() == 3 && r.iter().all(String::is_empty)));
        assert!(st.col_aligns.iter().all(|a| *a == Align::Left));
    }

    #[test]
    fn row_and_column_buttons_keep_the_grid_rectangular() {
        let mut st = default_state(1, None, Some(&Drawing::default()));
        st.focus = Some((1, 1));
        let before_rows = st.rows();
        add_row(&mut st);
        assert_eq!(st.rows(), before_rows + 1);
        assert!(st.data.last().is_some_and(|r| r.len() == 6));
        // Delete Row removes the focused row (row 1: the first data row).
        st.focus = Some((1, 1));
        delete_row(&mut st);
        assert_eq!(st.rows(), before_rows);
        assert_eq!(st.focus, None);

        st.focus = Some((1, 2));
        add_column(&mut st);
        assert_eq!(st.cols(), 7);
        assert!(st.data.iter().all(|r| r.len() == 7));
        delete_column(&mut st);
        assert_eq!(st.cols(), 6);
        assert!(st.data.iter().all(|r| r.len() == 6));
        // The last row and last column cannot be deleted.
        while st.rows() > 1 {
            st.focus = None;
            delete_row(&mut st);
        }
        delete_row(&mut st);
        assert_eq!(st.rows(), 1);
        while st.cols() > 1 {
            st.focus = None;
            delete_column(&mut st);
        }
        delete_column(&mut st);
        assert_eq!(st.cols(), 1);
    }

    #[test]
    fn auto_fill_part_numbers_skips_a_header_row_and_renumbers_data_rows() {
        let mut st = default_state(1, None, Some(&Drawing::default()));
        fill_part_numbers(&mut st.data);
        assert_eq!(st.data[0][0], "품번", "the header row is left alone");
        assert_eq!((st.data[1][0].as_str(), st.data[2][0].as_str(), st.data[3][0].as_str()), ("1", "2", "3"));
        // With no header row, numbering starts at the first row; running it again renumbers.
        st.data.remove(0);
        fill_part_numbers(&mut st.data);
        assert_eq!((st.data[0][0].as_str(), st.data[1][0].as_str(), st.data[2][0].as_str()), ("1", "2", "3"));
        st.data[1][0] = "99".into();
        fill_part_numbers(&mut st.data);
        assert_eq!(st.data[1][0], "2");
    }

    #[test]
    fn insert_into_drawing_creates_the_table_with_the_dialog_settings() {
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.data[1] = vec!["1".into(), "볼트".into(), "S45C".into(), "M8x20".into(), "4".into(), "도금".into()];
        st.text_height = 3.0;
        st.row_height = 9.0;
        st.col_widths[0] = 18.0;
        st.col_aligns[2] = Align::Right;
        st.at_x = 120.0;
        st.at_y = 45.0;
        assert!(insert_into_drawing(&mut app, &mut st));
        assert_eq!(st.error, None);
        let t = table_of(&app);
        assert_eq!(t.insert.xy(), cadcraft_geom::Vec2::new(120.0, 45.0));
        assert_eq!(t.text_height, 3.0);
        assert_eq!(t.row_heights, vec![9.0; st.rows()]);
        assert_eq!(t.col_widths[0], 18.0);
        assert_eq!(t.col_widths[1], st.col_widths[1]);
        assert_eq!(t.cells[1][1].text, "볼트");
        assert_eq!(t.cells[1][2].style, "BOM Right");
        assert_eq!(t.cells[1][1].style, "BOM Left");
        // The insertion is one undo step.
        app.session.undo().unwrap();
        assert!(app.session.doc().unwrap().model.iter().all(|e| !matches!(e.kind, EntityKind::Table(_))));
    }

    #[test]
    fn invalid_settings_keep_the_dialog_open_with_the_message() {
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.text_height = 0.0;
        assert!(!insert_into_drawing(&mut app, &mut st));
        assert!(st.error.as_deref().is_some_and(|e| e.contains("Text height")));
        assert!(app.session.doc().unwrap().model.is_empty());
        st.text_height = 2.5;
        st.col_widths[0] = f64::NAN;
        assert_eq!(insert_params(&st).unwrap_err(), crate::tl!("Column width must be a positive number"));
    }

    #[test]
    fn pick_point_hides_the_dialog_and_inserts_on_the_clicked_point() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        app.ui.dialog = Some("bomtable".into());
        assert!(start_placement(&mut app, &ctx, &mut st));
        assert_eq!(app.ui.dialog, None, "hidden while picking");
        assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("bomtable.insert"));
        resume(&mut app, &ctx);
        assert_eq!(app.ui.dialog, None, "still picking");
        app.session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(7.0, 8.0))).unwrap();
        resume(&mut app, &ctx);
        assert_eq!(app.ui.dialog, None, "inserted: the dialog stays closed");
        let t = table_of(&app);
        assert_eq!(t.insert.xy(), cadcraft_geom::Vec2::new(7.0, 8.0));
        assert_eq!(t.cells[0][0].text, "품번");
    }

    #[test]
    fn escape_during_pick_reopens_the_dialog_with_its_edits() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.data[1][1] = "내 편집".into();
        assert!(start_placement(&mut app, &ctx, &mut st));
        app.session.cancel();
        resume(&mut app, &ctx);
        assert_eq!(app.ui.dialog.as_deref(), Some("bomtable"));
        let kept = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert_eq!(kept.data[1][1], "내 편집");
        assert!(!kept.picking);
        assert!(app.session.doc().unwrap().model.is_empty());
    }

    #[test]
    fn dialog_draws_headlessly_with_the_bom_template() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = app_new();
        open(&mut app);
        assert_eq!(app.ui.dialog.as_deref(), Some("bomtable"));
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag);
        let st = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert_eq!(st.data[0], vec!["품번", "품명", "재질", "규격", "수량", "비고"]);
        // Opening again starts a fresh template.
        if let Some(mut st) = temp::<State>(&ctx, STATE_KEY) {
            st.data[1][0] = "99".into();
            set_temp(&ctx, STATE_KEY, st);
        }
        open(&mut app);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        let st = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert_eq!(st.data[1][0], "");
    }

    #[test]
    fn selecting_a_table_and_running_bomtable_opens_it_for_editing_in_place() {
        let mut app = app_new();
        app.run(
            "bomtable.insert",
            json!({
                "data": [["품번", "품명"], ["1", "볼트"]],
                "col_widths": [15.0, 40.0],
                "row_height": 9.0,
                "text_height": 3.0,
                "col_aligns": ["center", "right"],
                "at": [120.0, 45.0]
            }),
        )
        .unwrap();
        // The inserted table is selected: BOMTABLE opens it for editing.
        assert!(super::super::route(&mut app, "bomtable", &Value::Null).is_some());
        assert_eq!(app.ui.dialog.as_deref(), Some("bomtable"));
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag);
        let mut st = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert!(st.edit_handle.is_some());
        assert_eq!(st.data, vec![vec!["품번".to_string(), "품명".into()], vec!["1".into(), "볼트".into()]]);
        assert_eq!(st.col_widths, vec![15.0, 40.0]);
        assert_eq!(st.col_aligns, vec![Align::Center, Align::Right]);
        assert_eq!((st.row_height, st.text_height, st.at_x, st.at_y), (9.0, 3.0, 120.0, 45.0));
        // Edit the cells, an alignment and the insertion point, then apply: the original table is
        // updated in place, not duplicated.
        let handle = st.edit_handle.unwrap();
        st.data[1][1] = "너트".into();
        st.col_aligns[1] = Align::Left;
        st.at_x = 200.0;
        assert!(insert_into_drawing(&mut app, &mut st));
        assert!(st.edit_handle.is_none());
        assert_eq!(app.session.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Table(_))).count(), 1);
        let t = table_of(&app);
        assert_eq!(t.cells[1][1].text, "너트");
        assert_eq!(t.cells[1][1].style, "BOM Left");
        assert_eq!(t.insert.xy(), cadcraft_geom::Vec2::new(200.0, 45.0));
        assert!(app.session.doc().unwrap().entity(handle).is_some(), "same handle");
        // One undo restores the table.
        app.session.undo().unwrap();
        assert_eq!(table_of(&app).cells[1][1].text, "볼트");
    }

    #[test]
    fn bomtable_edit_route_and_double_click_target_open_the_same_table() {
        let mut app = app_new();
        let res = app.run("bomtable.insert", json!({ "data": [["A", "B"]], "at": [0, 0] })).unwrap();
        let handle = Handle::parse_hex(res["handle"].as_str().unwrap()).unwrap();
        // Double-click path: the table is selected and handed to the dialog.
        app.session.set_selection(Vec::new());
        open_edit_handle(&mut app, handle);
        assert_eq!(app.ui.dialog.as_deref(), Some("bomtable"));
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        let st = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert_eq!(st.edit_handle, Some(handle));
        assert_eq!(st.data, vec![vec!["A".to_string(), "B".into()]]);
        // Opening afresh without a selected table gives a new BOM template.
        app.session.set_selection(Vec::new());
        open(&mut app);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        let st = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert!(st.edit_handle.is_none());
        assert_eq!(st.data[0][0], "품번");
    }

    #[test]
    fn menu_and_korean_labels_are_translated() {
        let app = app_new();
        let util = crate::menus::tree(&app).into_iter().find(|(m, _)| m == "Util").expect("Util menu").1;
        assert!(
            util.iter().any(|e| matches!(e, crate::menus::Entry::Item { label, id, .. } if label == "Part Table..." && id == "bomtable")),
            "Util has Part Table..."
        );
        assert_eq!(crate::i18n::tr_menu("ko", "Util"), "유틸");
        assert_eq!(crate::i18n::tr("ko", "Part Table..."), "부품표 만들기...");
        assert_eq!(crate::i18n::tr("ko", "BOM Template"), "부품표(BOM) 양식");
        assert_eq!(crate::i18n::tr("ko", "Empty Table"), "빈 표");
        assert_eq!(crate::i18n::tr("ko", "Insert into Drawing"), "도면에 넣기");
        assert_eq!(crate::i18n::tr("ko", "Pick Point on Canvas"), "캔버스에서 위치 찍기");
        assert_eq!(crate::i18n::tr("ko", "Auto-Fill Part Numbers (1, 2, 3...)"), "품번 자동 채우기 (1, 2, 3...)");
        assert_eq!(crate::i18n::tr("ko", "Drag to change the column width"), "드래그해서 열 너비 조절");
        assert_eq!(crate::i18n::tr("ko", "Drag to change the row height"), "드래그해서 행 높이 조절");
        assert_eq!(
            crate::i18n::tr("ko", "Drag a column header's right edge to resize the column, or a row number to change the row height"),
            "열 머리글의 오른쪽 경계를 드래그하면 열 너비가, 행 번호를 위아래로 드래그하면 행 높이가 바뀝니다"
        );
    }

    #[test]
    fn drag_deltas_change_column_width_and_row_height_in_millimetres() {
        // 4 screen pixels per millimetre: a 40 px drag is +10 mm.
        assert_eq!(drag_column_width(30.0, 40.0), 40.0);
        assert_eq!(drag_column_width(30.0, -20.0), 25.0);
        assert_eq!(drag_row_height(8.0, 16.0), 12.0);
        assert_eq!(drag_row_height(8.0, -8.0), 6.0);
        // A zero drag leaves the value as it was.
        assert_eq!(drag_column_width(30.0, 0.0), 30.0);
        assert_eq!(drag_row_height(8.0, 0.0), 8.0);
        // Clamps at the allowed limits.
        assert_eq!(drag_column_width(4.0, 0.0), MIN_COL_WIDTH_MM);
        assert_eq!(drag_column_width(10.0, -1000.0), MIN_COL_WIDTH_MM);
        assert_eq!(drag_column_width(499.0, 400.0), MAX_COL_WIDTH_MM);
        assert_eq!(drag_row_height(1.0, 0.0), MIN_ROW_HEIGHT_MM);
        assert_eq!(drag_row_height(5.0, -1000.0), MIN_ROW_HEIGHT_MM);
        assert_eq!(drag_row_height(199.0, 400.0), MAX_ROW_HEIGHT_MM);
        // A large drag does not overshoot the limits.
        assert_eq!(drag_column_width(30.0, 1.0e9), MAX_COL_WIDTH_MM);
        assert_eq!(drag_row_height(8.0, -1.0e9), MIN_ROW_HEIGHT_MM);
        // NaN and infinite inputs are guarded.
        assert_eq!(drag_column_width(f64::NAN, 40.0), MIN_COL_WIDTH_MM + 10.0);
        assert_eq!(drag_column_width(30.0, f32::NAN), 30.0);
        assert_eq!(drag_column_width(30.0, f32::INFINITY), 30.0);
        assert_eq!(drag_row_height(f64::INFINITY, 8.0), MIN_ROW_HEIGHT_MM + 2.0);
        assert_eq!(drag_row_height(8.0, f32::NEG_INFINITY), 8.0);
    }

    #[test]
    fn grid_cells_follow_the_column_width_and_row_height_in_pixels() {
        assert_eq!(col_cell_width_px(15.0), 60.0);
        assert_eq!(col_cell_width_px(45.0), 180.0);
        assert_eq!(col_cell_width_px(1.0), GRID_MIN_COL_PX, "a tiny width stays clickable");
        assert_eq!(col_cell_width_px(1000.0), GRID_MAX_COL_PX);
        assert_eq!(col_cell_width_px(f64::NAN), 80.0, "fallback width");
        assert_eq!(row_cell_height_px(5.0), 20.0);
        assert_eq!(row_cell_height_px(1.0), GRID_MIN_ROW_PX);
        assert_eq!(row_cell_height_px(1000.0), GRID_MAX_ROW_PX);
        assert_eq!(row_cell_height_px(f64::NAN), 32.0, "fallback height");
    }

    #[test]
    fn dragging_a_column_edge_and_a_row_number_resizes_the_grid() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut st = default_state(1, None, Some(&Drawing::default()));
        st.text_height = 2.5;
        st.row_height = 8.0;
        apply_bom_template(&mut st);
        assert_eq!(st.col_widths[0], 15.0);
        let frame = |st: &mut State, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| draw_grid(ui, st));
            out.textures_delta.clear();
            out
        };
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Two settling frames so the scroll area and grid have their final layout.
        let _ = frame(&mut st, Vec::new());
        let out = frame(&mut st, Vec::new());
        // The column handles are the vertical lines painted on the header row's column edges.
        let mut edges: Vec<f32> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, .. } if (points[0].x - points[1].x).abs() < 0.01 && (points[0].y - points[1].y).abs() > 10.0 => {
                    Some(points[0].x)
                }
                _ => None,
            })
            .collect();
        edges.sort_by(f32::total_cmp);
        assert_eq!(edges.len(), 6, "one drag handle on each column's right edge");
        // Drag column 1's handle 40 px to the right: 10 mm wider.
        let edge = egui::pos2(edges[0], GRID_HEADER_H / 2.0);
        let before = st.col_widths[0];
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(edge)]);
        let _ = frame(&mut st, vec![button(edge, true)]);
        let moved = edge + egui::vec2(40.0, 0.0);
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(moved)]);
        let _ = frame(&mut st, vec![button(moved, false)]);
        assert!((st.col_widths[0] - (before + 10.0)).abs() < 0.01, "a 40 px drag widens column 1 by 10 mm, got {}", st.col_widths[0]);
        assert_eq!(st.col_widths[1], 45.0, "the other columns are left alone");

        // Drag row 1's number 16 px down: the shared row height grows by 4 mm.
        let row_number_x = edges[0] - (ROW_NUMBER_W + 4.0 + col_cell_width_px(before) + 2.0) + ROW_NUMBER_W / 2.0;
        let row_h = row_cell_height_px(st.row_height);
        let num = egui::pos2(row_number_x, GRID_HEADER_H + 4.0 + row_h / 2.0);
        let before = st.row_height;
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(num)]);
        let _ = frame(&mut st, vec![button(num, true)]);
        let moved = num + egui::vec2(0.0, 16.0);
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(moved)]);
        let _ = frame(&mut st, vec![button(moved, false)]);
        assert!((st.row_height - (before + 4.0)).abs() < 0.01, "a 16 px downward drag makes the rows 4 mm taller, got {}", st.row_height);
    }
}
