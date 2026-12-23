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

/// The BOM template's columns: header and alignment. Column widths are auto-fitted to the text.
const BOM_COLUMNS: [(&str, Align); 6] =
    [("품번", Align::Center), ("품명", Align::Left), ("재질", Align::Center), ("규격", Align::Left), ("수량", Align::Center), ("비고", Align::Left)];
/// Empty data rows the BOM template starts with (under its header row).
const BOM_DATA_ROWS: usize = 3;
const MAX_ROWS: usize = 500;
const MAX_COLS: usize = 50;

/// Screen pixels per millimetre for the grid cells. The same linear scale for every column and
/// row, so the grid's proportions match the table drawn in the drawing (`col_widths` in mm).
const GRID_PX_PER_MM: f32 = 4.0;
/// Limits for resizing by dragging a column edge or a row number.
const MIN_COL_WIDTH_MM: f64 = 5.0;
const MAX_COL_WIDTH_MM: f64 = 500.0;
const MIN_ROW_HEIGHT_MM: f64 = 4.0;
const MAX_ROW_HEIGHT_MM: f64 = 200.0;
/// The on-screen cell size limits, in the same px/mm scale as the drawing's mm limits.
const GRID_MIN_COL_PX: f32 = MIN_COL_WIDTH_MM as f32 * GRID_PX_PER_MM;
const GRID_MAX_COL_PX: f32 = MAX_COL_WIDTH_MM as f32 * GRID_PX_PER_MM;
const GRID_MIN_ROW_PX: f32 = MIN_ROW_HEIGHT_MM as f32 * GRID_PX_PER_MM;
const GRID_MAX_ROW_PX: f32 = MAX_ROW_HEIGHT_MM as f32 * GRID_PX_PER_MM;
/// Width of the row-number column that carries the row height drag handle.
const ROW_NUMBER_W: f32 = 28.0;
const GRID_HEADER_H: f32 = 22.0;
/// Width of the invisible strip on a column's right edge that starts a width drag.
const COL_RESIZE_HIT_PX: f32 = 8.0;
/// Estimated drawn width of a full-width (CJK / Hangul / fullwidth) character, in text heights.
const WIDE_CHAR_FACTOR: f64 = 1.0;
/// Estimated drawn width of a half-width (ASCII) character, in text heights.
const NARROW_CHAR_FACTOR: f64 = 0.6;
/// Cell padding around the text, in text heights (0.6 on each side).
const CELL_PADDING_FACTOR: f64 = 1.2;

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

/// The Part Table dialog's last saved values: its cells, column widths and alignments, row height,
/// per-row heights and text height. Saved automatically when the table is inserted or updated and
/// by the dialog's Save Current Values button; restored by Load Last Saved. Kept in the app
/// preferences across restarts ([`CadApp::prefs_json`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BomTablePreset {
    data: Vec<Vec<String>>,
    col_widths: Vec<f64>,
    col_aligns: Vec<Align>,
    row_height: f64,
    row_heights: Vec<f64>,
    text_height: f64,
}

fn positive_number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n > 0.0)
}

impl BomTablePreset {
    /// The snapshot of the dialog's current values.
    fn from_state(st: &State) -> Self {
        Self {
            data: st.data.clone(),
            col_widths: st.col_widths.clone(),
            col_aligns: st.col_aligns.clone(),
            row_height: st.row_height,
            row_heights: st.row_heights.clone(),
            text_height: st.text_height,
        }
    }

    /// Restore the snapshot into the dialog's grid, keeping its edit target and insertion point.
    fn apply_to(&self, st: &mut State) {
        st.data = self.data.iter().take(MAX_ROWS).map(|row| row.iter().take(MAX_COLS).cloned().collect()).collect();
        st.col_widths = self.col_widths.iter().take(MAX_COLS).copied().collect();
        st.col_aligns = self.col_aligns.iter().take(MAX_COLS).copied().collect();
        st.row_height = self.row_height;
        st.row_heights = self.row_heights.clone();
        st.text_height = self.text_height;
        st.focus = None;
        st.error = None;
        normalize(st);
    }

    /// The snapshot as JSON for the app preferences.
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "data": self.data,
            "col_widths": self.col_widths,
            "col_aligns": self.col_aligns.iter().map(|a| a.json()).collect::<Vec<_>>(),
            "row_height": self.row_height,
            "row_heights": self.row_heights,
            "text_height": self.text_height,
        })
    }

    /// A snapshot read back from the preferences; `None` when the saved value is malformed.
    pub(crate) fn from_json(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let data: Vec<Vec<String>> = v
            .get("data")?
            .as_array()?
            .iter()
            .take(MAX_ROWS)
            .map(|row| row.as_array().and_then(|r| r.iter().take(MAX_COLS).map(|c| c.as_str().map(str::to_string)).collect()))
            .collect::<Option<Vec<_>>>()?;
        if data.is_empty() {
            return None;
        }
        let col_widths: Vec<f64> = v.get("col_widths")?.as_array()?.iter().take(MAX_COLS).map(positive_number).collect::<Option<Vec<_>>>()?;
        if col_widths.is_empty() {
            return None;
        }
        let col_aligns: Vec<Align> = v
            .get("col_aligns")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .take(MAX_COLS)
                    .map(|value| match value.as_str() {
                        Some("center") => Align::Center,
                        Some("right") => Align::Right,
                        _ => Align::Left,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let row_height = positive_number(v.get("row_height")?)?;
        let text_height = positive_number(v.get("text_height")?)?;
        let row_heights: Vec<f64> = v
            .get("row_heights")
            .and_then(Value::as_array)
            .map(|a| a.iter().take(MAX_ROWS).map(|value| value.as_f64().filter(|h| h.is_finite() && *h > 0.0).unwrap_or(row_height)).collect())
            .unwrap_or_default();
        Some(Self { data, col_widths, col_aligns, row_height, row_heights, text_height })
    }
}

/// Save the dialog's current values as the last-values snapshot, kept in the app preferences.
fn remember_last_values(app: &mut CadApp, st: &State) {
    app.bomtable_last = Some(BomTablePreset::from_state(st));
}

/// Restore the saved last-values snapshot into the dialog's grid. Returns false, leaving the grid
/// as it is, when nothing has been saved yet.
fn load_last_values(last: Option<&BomTablePreset>, st: &mut State) -> bool {
    match last {
        Some(preset) => {
            preset.apply_to(st);
            true
        }
        None => false,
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
    /// Shared row height (mm): the default for new rows, and what the Row height field sets on
    /// every row at once.
    row_height: f64,
    /// Per-row heights (mm), one per data row: dragging a row number changes only that row.
    row_heights: Vec<f64>,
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

    /// The height (mm) of row `r`: its own height, else the shared row height.
    fn row_height_of(&self, r: usize) -> f64 {
        self.row_heights.get(r).copied().filter(|h| h.is_finite() && *h > 0.0).unwrap_or(self.row_height)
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
        row_heights: Vec::new(),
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
/// data rows. Column widths are auto-fitted to the longest text in each column (the header).
fn apply_bom_template(st: &mut State) {
    st.col_aligns = BOM_COLUMNS.iter().map(|(_, a)| *a).collect();
    let cols = BOM_COLUMNS.len();
    let mut data: Vec<Vec<String>> = Vec::with_capacity(BOM_DATA_ROWS + 1);
    data.push(BOM_COLUMNS.iter().map(|(h, _)| (*h).to_string()).collect());
    for _ in 0..BOM_DATA_ROWS {
        data.push(vec![String::new(); cols]);
    }
    st.col_widths = auto_fit_col_widths(&data, st.text_height);
    st.row_heights = vec![st.row_height; data.len()];
    st.data = data;
    st.focus = None;
    st.error = None;
}

/// Estimated drawn width (mm) of `text` as a table column at `text_height`: the widest line's
/// characters (full-width CJK about 1.0 × text height, ASCII about 0.6 ×) plus cell padding
/// (0.6 × text height on each side), clamped to the allowed column widths.
fn estimate_text_width_mm(text: &str, text_height: f64) -> f64 {
    let th = if text_height.is_finite() && text_height > 0.0 { text_height } else { 2.5 };
    let widest_line: f64 = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .map(|line| line.chars().map(|c| if is_wide_char(c) { th * WIDE_CHAR_FACTOR } else { th * NARROW_CHAR_FACTOR }).sum::<f64>())
        .fold(0.0, f64::max);
    (widest_line + th * CELL_PADDING_FACTOR).clamp(MIN_COL_WIDTH_MM, MAX_COL_WIDTH_MM)
}

/// Whether `c` is a full-width character (Hangul syllables and jamo, CJK ideographs and kana,
/// and full-width forms): drawn about one text height wide in the drawing.
fn is_wide_char(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD)
}

/// Column widths (mm) that fit each column to its longest text (header and every row).
fn auto_fit_col_widths(rows: &[Vec<String>], text_height: f64) -> Vec<f64> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..cols)
        .map(|c| rows.iter().filter_map(|row| row.get(c)).map(|text| estimate_text_width_mm(text, text_height)).fold(MIN_COL_WIDTH_MM, f64::max))
        .collect()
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
    let row_height = params["row_height"].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(8.0);
    let row_heights: Vec<f64> = params["row_heights"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_f64().filter(|h| h.is_finite() && *h > 0.0).unwrap_or(row_height)).collect())
        .unwrap_or_default();
    let mut st = State {
        generation,
        uid,
        edit_handle: Some(handle),
        data,
        col_widths,
        col_aligns,
        row_height,
        row_heights,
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
    st.data = vec![vec![String::new(); cols]; rows];
    st.col_widths = auto_fit_col_widths(&st.data, st.text_height);
    st.col_aligns = vec![Align::Left; cols];
    st.row_heights = vec![st.row_height; rows];
    st.focus = None;
    st.error = None;
}

/// Set the shared row height and apply it to every row.
fn set_row_height_all(st: &mut State, height: f64) {
    st.row_height = height;
    st.row_heights.resize(st.data.len(), height);
    st.row_heights.fill(height);
}

/// Keep every row as wide as the column lists after adding or removing columns, and every row
/// with its own height after adding or removing rows.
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
    let fallback = if st.row_height.is_finite() && st.row_height > 0.0 { st.row_height } else { 8.0 };
    st.row_heights.resize(st.data.len(), fallback);
    for h in &mut st.row_heights {
        if !(h.is_finite() && *h > 0.0) {
            *h = fallback;
        }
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
    st.row_heights.push(st.row_height);
    st.error = None;
}

fn delete_row(st: &mut State) {
    if st.data.len() <= 1 {
        return;
    }
    let r = st.focus.map_or(st.data.len() - 1, |(r, _)| r).min(st.data.len() - 1);
    st.data.remove(r);
    if r < st.row_heights.len() {
        st.row_heights.remove(r);
    }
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
    let row_heights: Vec<f64> = (0..st.data.len()).map(|r| st.row_height_of(r)).collect();
    Ok(json!({
        "data": data,
        "col_widths": st.col_widths,
        "row_height": st.row_height,
        "row_heights": row_heights,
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
            remember_last_values(app, st);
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
    if placed {
        remember_last_values(app, &st);
    }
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

fn draw_templates(ui: &mut egui::Ui, st: &mut State, last: &mut Option<BomTablePreset>) {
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
        ui.separator();
        if ui
            .button(crate::tl!("Save Current Values"))
            .on_hover_text(crate::tl!("Remember the current table, sizes and text height as the last values"))
            .clicked()
        {
            *last = Some(BomTablePreset::from_state(st));
            st.error = None;
        }
        let load = ui
            .add_enabled(last.is_some(), egui::Button::new(crate::tl!("Load Last Saved")))
            .on_hover_text(crate::tl!("Restore the table, sizes and text height you saved last"))
            .on_disabled_hover_text(crate::tl!("No saved values yet: save them with Save Current Values, or insert a table"));
        if load.clicked() {
            load_last_values(last.as_ref(), st);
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
        let rh = ui
            .add(egui::DragValue::new(&mut st.row_height).speed(0.1).range(0.001..=1e6).max_decimals(4).update_while_editing(false))
            .labelled_by(rh_label.id);
        // A changed shared row height applies to every row; dragging a row number resizes one row.
        if rh.changed() {
            set_row_height_all(st, st.row_height);
        }
        ui.label(RichText::new(crate::tl!("(applies to all rows)")).weak());
    });
}

fn draw_column_settings(ui: &mut egui::Ui, st: &mut State) {
    ui.label(RichText::new(crate::tl!("Column widths and alignment")).strong());
    egui::ScrollArea::vertical().id_salt("bomtable_col_settings").max_height(COLUMN_SETTINGS_MAX_H).auto_shrink([false, true]).show(ui, |ui| {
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
        if ui.button(crate::tl!("Auto-Fit Column Widths")).on_hover_text(crate::tl!("Fit each column width to its longest text")).clicked() {
            st.col_widths = auto_fit_col_widths(&st.data, st.text_height);
            st.error = None;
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

/// The row's height (mm) after dragging its row number by `delta_px` screen pixels.
fn drag_row_height(current_mm: f64, delta_px: f32) -> f64 {
    drag_adjusted_mm(current_mm, delta_px, MIN_ROW_HEIGHT_MM, MAX_ROW_HEIGHT_MM)
}

/// On-screen width of a grid cell for a column width in millimetres: the same linear px/mm
/// scale as the drawing's table, so the grid's column proportions match the drawn table.
fn col_cell_width_px(width_mm: f64) -> f32 {
    let mm = if width_mm.is_finite() { width_mm } else { 20.0 } as f32;
    (mm * GRID_PX_PER_MM).clamp(GRID_MIN_COL_PX, GRID_MAX_COL_PX)
}

/// On-screen height of a grid row for a row height in millimetres (same linear px/mm scale).
fn row_cell_height_px(row_height_mm: f64) -> f32 {
    let mm = if row_height_mm.is_finite() { row_height_mm } else { 8.0 } as f32;
    (mm * GRID_PX_PER_MM).clamp(GRID_MIN_ROW_PX, GRID_MAX_ROW_PX)
}

/// On-screen font size (px) for cell text at `text_height` (mm): text height × the grid's
/// px/mm scale, so the text fills the same share of its cell as in the drawn table.
fn cell_font_px(text_height: f64) -> f32 {
    let th = if text_height.is_finite() && text_height > 0.0 { text_height } else { 2.5 } as f32;
    (th * GRID_PX_PER_MM).clamp(8.0, 48.0)
}

fn draw_grid(ui: &mut egui::Ui, st: &mut State) {
    egui::ScrollArea::both().id_salt("bomtable_grid").max_height(GRID_MAX_H).auto_shrink([false, false]).show(ui, |ui| {
        let tokens = Tokens::get();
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
                let row_h = row_cell_height_px(st.row_height_of(r));
                // The row number is that row's height drag handle.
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
                    let h = drag_row_height(st.row_height_of(r), num.drag_delta().y);
                    if r < st.row_heights.len() {
                        st.row_heights[r] = h;
                    } else {
                        st.row_height = h;
                    }
                }
                if num.hovered() || num.dragged() {
                    ui.painter().rect_stroke(num.rect.shrink(1.0), 2.0, egui::Stroke::new(1.0, tokens.accent), egui::StrokeKind::Inside);
                }
                // Cell text is drawn at the text height's share of the grid scale, like the table on canvas.
                let font = egui::FontId::proportional(cell_font_px(st.text_height));
                for c in 0..cols {
                    let w = col_cell_width_px(st.col_widths.get(c).copied().unwrap_or(20.0));
                    let name = format!("{} {} · {} {}", crate::tl!("Row"), r + 1, crate::tl!("Column"), c + 1);
                    let resp = ui
                        .add_sized(
                            [w, row_h],
                            egui::TextEdit::singleline(&mut st.data[r][c]).id(ui.make_persistent_id(("bomtable_cell", r, c))).font(font.clone()),
                        )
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

/// The Part Table dialog's default size (px), about 15% smaller than the earlier 780×560 so it
/// leaves breathing room on a 1280×720 / 1366×768 laptop screen.
const DIALOG_DEFAULT_SIZE: egui::Vec2 = egui::vec2(660.0, 476.0);
/// Share of the screen the dialog may grow to when resized; the rest is a margin around it.
const DIALOG_MAX_SCREEN_SHARE: f32 = 0.85;
/// Minimum content width (px).
const MIN_CONTENT_WIDTH: f32 = 580.0;
/// Scroll area heights (px): the column settings list and the cell grid.
const COLUMN_SETTINGS_MAX_H: f32 = 64.0;
const GRID_MAX_H: f32 = 144.0;

/// Usable dialog size limits for the current screen: the window is capped to the content rect
/// minus a small margin so its title bar and bottom action buttons always stay fully visible
/// (even on a standard Windows desktop with the taskbar), and to 85% of the screen.
fn window_limits(ctx: &egui::Context) -> (egui::Rect, egui::Vec2) {
    let screen = ctx.content_rect();
    let constrain = screen.shrink(8.0);
    let max_size = egui::vec2(
        ((constrain.width() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(480.0),
        ((constrain.height() - 40.0) * DIALOG_MAX_SCREEN_SHARE).max(320.0),
    );
    (constrain, max_size)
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
    let (constrain, max_size) = window_limits(ctx);
    let default_size = egui::vec2(DIALOG_DEFAULT_SIZE.x.min(max_size.x), DIALOG_DEFAULT_SIZE.y.min(max_size.y));
    egui::Window::new(title)
        .id(egui::Id::unique("bomtable_window"))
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
            draw_templates(ui, &mut st, &mut app.bomtable_last);
            ui.separator();
            draw_format(ui, &mut st);
            ui.separator();
            draw_column_settings(ui, &mut st);
            ui.separator();
            draw_grid_tools(ui, &mut st);
            ui.label(RichText::new(crate::tl!("Drag a column header's right edge to resize the column, or a row number to resize that row")).weak());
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
    fn dialog_window_fits_the_screen_with_room_for_title_bar_and_bottom_buttons() {
        for (w, h) in [(1920.0_f32, 1040.0_f32), (1366.0, 700.0), (1280.0, 680.0)] {
            let ctx = egui::Context::default();
            crate::framework::install_headless(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut app = app_new();
            open(&mut app);
            let mut open_flag = true;
            for _ in 0..2 {
                let mut out = ctx.run_ui(input.clone(), |ui| {
                    dialog(&mut app, ui.ctx(), &mut open_flag);
                });
                out.textures_delta.clear();
            }
            assert!(open_flag, "{w}x{h}: dialog stays open");
            let rect = ctx.memory(|m| m.area_rect(egui::Id::unique("bomtable_window"))).unwrap_or_else(|| panic!("{w}x{h}: window rect"));
            assert!(rect.top() >= screen.top() - 0.5, "{w}x{h}: title bar stays on screen: {rect:?}");
            assert!(rect.bottom() <= screen.bottom() + 0.5, "{w}x{h}: bottom action buttons stay on screen: {rect:?}");
            assert!(rect.left() >= screen.left() - 0.5 && rect.right() <= screen.right() + 0.5, "{w}x{h}: window stays on screen: {rect:?}");
            // The dialog is the smaller default size (660×476 vs the earlier 780×560) and fills at
            // most 85% of the screen in either direction.
            let (constrain, max_size) = window_limits(&ctx);
            assert!(max_size.x <= constrain.width() && max_size.y <= constrain.height(), "{w}x{h}: limits within the content rect");
            assert!(
                max_size.x <= w * DIALOG_MAX_SCREEN_SHARE && max_size.y <= h * DIALOG_MAX_SCREEN_SHARE,
                "{w}x{h}: limits cap the dialog at 85% of the screen: {max_size:?}"
            );
            assert!(rect.width() <= DIALOG_DEFAULT_SIZE.x + 0.5, "{w}x{h}: smaller default width: {rect:?}");
            assert!(rect.height() <= DIALOG_DEFAULT_SIZE.y + 0.5, "{w}x{h}: smaller default height: {rect:?}");
            assert!(
                rect.width() <= w * DIALOG_MAX_SCREEN_SHARE && rect.height() <= h * DIALOG_MAX_SCREEN_SHARE,
                "{w}x{h}: dialog fills at most 85% of the screen: {rect:?}"
            );
        }
    }

    #[test]
    fn template_buttons_load_the_bom_and_empty_tables() {
        let mut st = default_state(1, None, Some(&Drawing::default()));
        assert_eq!(st.data[0], vec!["품번", "품명", "재질", "규격", "수량", "비고"]);
        assert_eq!(st.col_aligns, vec![Align::Center, Align::Left, Align::Center, Align::Left, Align::Center, Align::Left]);
        assert_eq!(st.cols(), 6);
        assert_eq!(st.rows(), BOM_DATA_ROWS + 1);
        // Default widths are auto-fitted to the longest text in each column (the header,
        // since the data rows start empty).
        assert_eq!(st.col_widths, auto_fit_col_widths(&st.data, st.text_height));
        let header_width = estimate_text_width_mm("품번", st.text_height);
        assert!(st.col_widths.iter().all(|w| (*w - header_width).abs() < 1e-9));
        assert_eq!(st.row_heights, vec![st.row_height; st.rows()]);
        assert!(st.text_height > 0.0 && st.row_height > st.text_height);

        st.empty_rows = 2;
        st.empty_cols = 3;
        apply_empty_template(&mut st);
        assert_eq!((st.rows(), st.cols()), (2, 3));
        assert!(st.data.iter().all(|r| r.len() == 3 && r.iter().all(String::is_empty)));
        assert!(st.col_aligns.iter().all(|a| *a == Align::Left));
        assert!(st.col_widths.iter().all(|w| *w == MIN_COL_WIDTH_MM), "an empty column keeps the minimum width");
        assert_eq!(st.row_heights, vec![st.row_height; 2]);
    }

    #[test]
    fn row_and_column_buttons_keep_the_grid_rectangular() {
        let mut st = default_state(1, None, Some(&Drawing::default()));
        st.focus = Some((1, 1));
        let before_rows = st.rows();
        add_row(&mut st);
        assert_eq!(st.rows(), before_rows + 1);
        assert!(st.data.last().is_some_and(|r| r.len() == 6));
        assert_eq!(st.row_heights.len(), st.rows(), "a new row starts at the shared row height");
        assert_eq!(st.row_height_of(before_rows), st.row_height);
        // Delete Row removes the focused row (row 1: the first data row) and its height.
        st.row_heights[1] = 12.0;
        let last_height = st.row_heights[before_rows];
        st.focus = Some((1, 1));
        delete_row(&mut st);
        assert_eq!(st.rows(), before_rows);
        assert_eq!(st.row_heights.len(), before_rows);
        assert_eq!(st.row_heights, vec![st.row_height; before_rows]);
        assert_eq!(*st.row_heights.last().unwrap(), last_height, "the added row keeps its height");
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
        set_row_height_all(&mut st, 9.0);
        st.row_heights[1] = 12.0;
        st.col_widths[0] = 18.0;
        st.col_aligns[2] = Align::Right;
        st.at_x = 120.0;
        st.at_y = 45.0;
        assert!(insert_into_drawing(&mut app, &mut st));
        assert_eq!(st.error, None);
        let t = table_of(&app);
        assert_eq!(t.insert.xy(), cadcraft_geom::Vec2::new(120.0, 45.0));
        assert_eq!(t.text_height, 3.0);
        assert_eq!(t.row_heights, vec![9.0, 12.0, 9.0, 9.0]);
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
        assert!(app.bomtable_last.is_none(), "saved when the table is actually placed");
        resume(&mut app, &ctx);
        assert_eq!(app.ui.dialog, None, "still picking");
        app.session.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(7.0, 8.0))).unwrap();
        resume(&mut app, &ctx);
        assert_eq!(app.ui.dialog, None, "inserted: the dialog stays closed");
        let t = table_of(&app);
        assert_eq!(t.insert.xy(), cadcraft_geom::Vec2::new(7.0, 8.0));
        assert_eq!(t.cells[0][0].text, "품번");
        assert_eq!(app.bomtable_last, Some(BomTablePreset::from_state(&st)), "placing on the canvas auto-saves the last values");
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
        assert!(app.bomtable_last.is_none(), "a cancelled pick saves nothing");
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
        assert_eq!(crate::i18n::tr("ko", "Auto-Fit Column Widths"), "열 너비 자동 맞춤");
        assert_eq!(crate::i18n::tr("ko", "Save Current Values"), "현재 값 저장");
        assert_eq!(crate::i18n::tr("ko", "Load Last Saved"), "마지막 값 불러오기");
        assert_eq!(
            crate::i18n::tr("ko", "Remember the current table, sizes and text height as the last values"),
            "현재 표 내용과 크기·문자 높이를 마지막 값으로 저장합니다"
        );
        assert_eq!(
            crate::i18n::tr("ko", "Restore the table, sizes and text height you saved last"),
            "마지막으로 저장한 표 내용과 크기·문자 높이를 불러옵니다"
        );
        assert_eq!(
            crate::i18n::tr("ko", "No saved values yet: save them with Save Current Values, or insert a table"),
            "저장된 값이 없습니다. 현재 값 저장을 누르거나 표를 도면에 넣으면 저장됩니다"
        );
        assert_eq!(crate::i18n::tr("ko", "Fit each column width to its longest text"), "가장 긴 텍스트에 맞춰 각 열의 너비를 자동으로 맞춥니다");
        assert_eq!(crate::i18n::tr("ko", "Drag to change the column width"), "드래그해서 열 너비 조절");
        assert_eq!(crate::i18n::tr("ko", "Drag to change the row height"), "드래그해서 행 높이 조절");
        assert_eq!(
            crate::i18n::tr("ko", "Drag a column header's right edge to resize the column, or a row number to resize that row"),
            "열 머리글의 오른쪽 경계를 드래그하면 열 너비가, 행 번호를 위아래로 드래그하면 그 행의 높이가 바뀝니다"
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
        // One linear px/mm scale: the pixel widths keep the millimetre proportions.
        for (w1, w2) in [(8.0, 18.5), (18.5, 45.0), (5.0, 500.0)] {
            let mm_ratio = (w2 / w1) as f32;
            let px_ratio = col_cell_width_px(w2) / col_cell_width_px(w1);
            assert!((mm_ratio - px_ratio).abs() < 1e-4, "{mm_ratio} vs {px_ratio}");
        }
        // Cell text is sized at the same px/mm scale as the drawing's text height.
        assert_eq!(cell_font_px(2.5), 10.0);
        assert_eq!(cell_font_px(5.0), 20.0);
        assert_eq!(cell_font_px(f64::NAN), 10.0);
        assert_eq!(cell_font_px(100.0), 48.0);
    }

    #[test]
    fn text_width_estimates_full_width_and_ascii_characters() {
        // Empty text keeps the minimum column width (padding only).
        assert_eq!(estimate_text_width_mm("", 2.5), MIN_COL_WIDTH_MM);
        // Two full-width Hangul characters at 2.5 mm: 2 × 2.5 + 1.2 × 2.5 padding = 8 mm.
        assert!((estimate_text_width_mm("품번", 2.5) - 8.0).abs() < 1e-9);
        // Five half-width characters: 5 × 0.6 × 2.5 + 3 = 10.5 mm.
        assert!((estimate_text_width_mm("M8x20", 2.5) - 10.5).abs() < 1e-9);
        assert!(estimate_text_width_mm("품번", 2.5) < estimate_text_width_mm("M8x20", 2.5));
        // Mixed text adds both widths.
        assert!((estimate_text_width_mm("볼트 M8", 2.5) - 12.5).abs() < 1e-9);
        // Full-width forms count as wide characters too.
        assert!((estimate_text_width_mm("Ａ", 2.5) - 5.5).abs() < 1e-9);
        // Multi-line text uses its widest line, not the sum.
        let multi = estimate_text_width_mm("짧음\n더 긴 줄", 2.5);
        assert!((multi - estimate_text_width_mm("더 긴 줄", 2.5)).abs() < 1e-9);
        assert!((multi - 13.5).abs() < 1e-9);
        // Widths scale with the text height.
        assert!((estimate_text_width_mm("품번", 5.0) - 16.0).abs() < 1e-9);
        // Very long text clamps to the maximum; bad text heights fall back to 2.5.
        assert_eq!(estimate_text_width_mm(&"가".repeat(1000), 2.5), MAX_COL_WIDTH_MM);
        assert!((estimate_text_width_mm("품번", f64::NAN) - 8.0).abs() < 1e-9);
        assert!((estimate_text_width_mm("품번", 0.0) - 8.0).abs() < 1e-9);
    }

    #[test]
    fn auto_fit_col_widths_fits_the_longest_cell_in_each_column() {
        let rows = vec![
            vec!["품번".to_string(), "품명".into(), "비고".into(), String::new()],
            vec!["1".into(), "긴 부품 이름".into(), String::new(), String::new()],
            vec!["2".into(), "M8x20".into(), String::new(), String::new()],
        ];
        let widths = auto_fit_col_widths(&rows, 2.5);
        assert_eq!(widths.len(), 4);
        assert!((widths[0] - 8.0).abs() < 1e-9, "the header 품번 (8 mm) is the longest text");
        assert!((widths[1] - estimate_text_width_mm("긴 부품 이름", 2.5)).abs() < 1e-9);
        assert!(widths[1] > widths[0], "the long part name widens its column");
        assert_eq!(widths[2], 8.0, "the header 비고 is the longest text in its column");
        assert_eq!(widths[3], MIN_COL_WIDTH_MM, "an empty column keeps the minimum width");
        // Every column is clamped to the allowed widths.
        let wide = vec![vec!["가".repeat(1000), String::new()]];
        assert_eq!(auto_fit_col_widths(&wide, 2.5), vec![MAX_COL_WIDTH_MM, MIN_COL_WIDTH_MM]);
        // Ragged rows: the column count comes from the widest row.
        assert_eq!(auto_fit_col_widths(&[vec!["A".to_string()], vec!["B".into(), "BB".into()]], 2.5).len(), 2);
    }

    #[test]
    fn default_bom_widths_match_the_drawn_table_proportions() {
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.text_height = 2.5;
        set_row_height_all(&mut st, 8.0);
        apply_bom_template(&mut st);
        assert_eq!(st.col_widths, vec![8.0; 6], "the default form auto-fits its two-character headers");
        // Fill in typical BOM rows, auto-fit again and insert the table.
        st.data[1] = vec!["1".into(), "베어링 하우징".into(), "S45C".into(), "M8x20".into(), "4".into(), "도금".into()];
        st.data[2] = vec!["2".into(), "볼트".into(), "STS304".into(), "M6x16".into(), "12".into(), String::new()];
        st.col_widths = auto_fit_col_widths(&st.data, st.text_height);
        assert_eq!(st.col_widths, vec![8.0, 19.5, 12.0, 10.5, 8.0, 8.0]);
        assert!(insert_into_drawing(&mut app, &mut st));
        let t = table_of(&app);
        assert_eq!(t.col_widths, st.col_widths, "the drawn table uses the dialog's col_widths");
        // The grid's pixel widths are exactly the drawn table's ratios (one linear px/mm scale).
        for c in 0..st.cols() {
            let px = col_cell_width_px(st.col_widths[c]);
            assert!((px - st.col_widths[c] as f32 * GRID_PX_PER_MM).abs() < 1e-3, "column {}: {px} px", c + 1);
        }
        let total_px: f32 = st.col_widths.iter().map(|w| col_cell_width_px(*w)).sum();
        let px_share = col_cell_width_px(st.col_widths[0]) / total_px;
        let mm_share = (st.col_widths[0] / t.col_widths.iter().sum::<f64>()) as f32;
        assert!((px_share - mm_share).abs() < 1e-4, "{px_share} vs {mm_share}");
    }

    #[test]
    fn opening_a_table_with_per_row_heights_keeps_and_updates_them() {
        let mut app = app_new();
        app.run(
            "bomtable.insert",
            json!({
                "data": [["품번", "품명"], ["1", "볼트"], ["2", "너트"]],
                "col_widths": [15.0, 40.0],
                "row_height": 9.0,
                "row_heights": [8.0, 10.0, 12.0],
                "text_height": 2.5,
                "col_aligns": ["center", "left"],
                "at": [0.0, 0.0]
            }),
        )
        .unwrap();
        let handle = app.session.selection()[0];
        let mut st = state_for_table(1, drawing_uid(&app), handle, app.session.doc().unwrap()).unwrap();
        assert_eq!(st.row_heights, vec![8.0, 10.0, 12.0]);
        assert_eq!(st.row_height, 8.0);
        // Dragging row 2's number 16 px down makes only that row 4 mm taller.
        st.row_heights[1] = drag_row_height(st.row_height_of(1), 16.0);
        assert_eq!(st.row_heights, vec![8.0, 14.0, 12.0]);
        assert!(insert_into_drawing(&mut app, &mut st));
        assert_eq!(table_of(&app).row_heights, vec![8.0, 14.0, 12.0]);
        // The shared Row height field applies its value to every row.
        set_row_height_all(&mut st, 7.0);
        assert_eq!((st.row_height, st.row_heights.clone()), (7.0, vec![7.0; 3]));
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
        assert_eq!(st.col_widths[0], 8.0, "the header 품번 auto-fits to 8 mm");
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
        assert_eq!(st.col_widths[1], 8.0, "the other columns are left alone");

        // Drag row 1's number 16 px down: only that row grows by 4 mm.
        let row_number_x = edges[0] - (ROW_NUMBER_W + 4.0 + col_cell_width_px(before) + 2.0) + ROW_NUMBER_W / 2.0;
        let row_h = row_cell_height_px(st.row_height_of(0));
        let num = egui::pos2(row_number_x, GRID_HEADER_H + 4.0 + row_h / 2.0);
        let before = st.row_height_of(0);
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(num)]);
        let _ = frame(&mut st, vec![button(num, true)]);
        let moved = num + egui::vec2(0.0, 16.0);
        let _ = frame(&mut st, vec![egui::Event::PointerMoved(moved)]);
        let _ = frame(&mut st, vec![button(moved, false)]);
        assert!((st.row_heights[0] - (before + 4.0)).abs() < 0.01, "a 16 px downward drag makes the row 4 mm taller, got {}", st.row_heights[0]);
        assert_eq!(st.row_heights[1], 8.0, "the other rows keep their height");
        assert_eq!(st.row_height, 8.0, "the shared row height is unchanged");
    }

    #[test]
    fn saving_current_values_then_loading_restores_a_reset_grid_exactly() {
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.data[1] = vec!["1".into(), "볼트".into(), "S45C".into(), "M8x20".into(), "4".into(), "도금".into()];
        st.data[2][1] = "너트".into();
        st.col_widths = vec![12.0, 30.5, 14.0, 16.0, 9.0, 18.0];
        st.col_aligns = vec![Align::Center, Align::Left, Align::Right, Align::Left, Align::Center, Align::Right];
        st.row_height = 9.5;
        st.row_heights = vec![8.0, 11.0, 12.5, 8.0];
        st.text_height = 3.25;
        // Save Current Values stores the dialog's values as the last-values snapshot.
        app.bomtable_last = Some(BomTablePreset::from_state(&st));
        assert!(app.bomtable_last.is_some(), "has_saved");

        // Reset the dialog to a blank table (Empty Table), and lose focus and error state.
        let mut grid = default_state(1, drawing_uid(&app), app.session.doc().ok());
        grid.empty_rows = 2;
        grid.empty_cols = 3;
        apply_empty_template(&mut grid);
        grid.focus = Some((0, 0));
        grid.error = Some("old error".into());
        assert_ne!(grid.data, st.data);

        // Load Last Saved restores every saved value.
        assert!(load_last_values(app.bomtable_last.as_ref(), &mut grid));
        assert_eq!(grid.data, st.data);
        assert_eq!(grid.col_widths, st.col_widths);
        assert_eq!(grid.col_aligns, st.col_aligns);
        assert_eq!(grid.row_height, st.row_height);
        assert_eq!(grid.row_heights, st.row_heights);
        assert_eq!(grid.text_height, st.text_height);
        assert_eq!(grid.focus, None);
        assert_eq!(grid.error, None);

        // The snapshot is kept in the app preferences and survives a restart.
        let prefs = app.prefs_json();
        let mut restarted = app_new();
        assert!(restarted.bomtable_last.is_none());
        restarted.load_prefs(&prefs);
        assert_eq!(restarted.bomtable_last, app.bomtable_last);
        let mut grid = default_state(2, drawing_uid(&restarted), restarted.session.doc().ok());
        apply_empty_template(&mut grid);
        assert!(load_last_values(restarted.bomtable_last.as_ref(), &mut grid));
        assert_eq!((grid.data, grid.col_widths, grid.row_heights), (st.data.clone(), st.col_widths.clone(), st.row_heights.clone()));
        // Malformed or older preferences are ignored, keeping the saved snapshot.
        for bad in [
            r#"{"bomtableLast": "oops"}"#,
            r#"{"bomtableLast": {"data": []}}"#,
            r#"{"bomtableLast": {"data": [["A"]], "col_widths": [0], "row_height": 8, "text_height": 2.5}}"#,
            r#"{"bomtableLast": {"data": [["A"]], "col_widths": [], "row_height": 8, "text_height": 2.5}}"#,
            r#"{"bomtableLast": {"data": [["A"]], "col_widths": [10], "row_height": -1, "text_height": 2.5}}"#,
            "[]",
        ] {
            restarted.load_prefs(bad);
            assert_eq!(restarted.bomtable_last, app.bomtable_last, "{bad}");
        }
        // A snapshot read back from prefs clamps nothing valid away: a finite saved value stays.
        let saved = app.bomtable_last.clone().unwrap();
        let once = BomTablePreset::from_json(&saved.to_json()).unwrap();
        assert_eq!(once, saved);
    }

    #[test]
    fn loading_without_saved_values_leaves_the_current_table_alone() {
        let app = app_new();
        assert!(app.bomtable_last.is_none(), "nothing saved yet");
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.data[1][1] = "내 편집".into();
        st.col_widths[0] = 21.0;
        st.row_heights[1] = 13.0;
        let before = BomTablePreset::from_state(&st);
        assert!(!load_last_values(app.bomtable_last.as_ref(), &mut st), "nothing to load");
        assert_eq!(BomTablePreset::from_state(&st), before, "the grid is untouched");
    }

    #[test]
    fn inserting_and_updating_a_table_auto_saves_the_last_values() {
        let mut app = app_new();
        let mut st = default_state(1, drawing_uid(&app), app.session.doc().ok());
        st.data[1] = vec!["1".into(), "볼트".into(), "S45C".into(), "M8x20".into(), "4".into(), "도금".into()];
        st.col_widths[1] = 33.0;
        set_row_height_all(&mut st, 9.0);
        st.row_heights[2] = 12.0;
        st.text_height = 3.0;
        st.col_aligns[5] = Align::Right;
        assert!(app.bomtable_last.is_none());
        // Insert into Drawing saves the inserted values automatically.
        assert!(insert_into_drawing(&mut app, &mut st));
        let saved = BomTablePreset::from_state(&st);
        assert_eq!(app.bomtable_last, Some(saved.clone()));
        // A failed insert does not overwrite the saved values.
        st.text_height = 0.0;
        assert!(!insert_into_drawing(&mut app, &mut st));
        assert_eq!(app.bomtable_last, Some(saved.clone()));
        st.text_height = 3.0;

        // Edit the inserted table and apply (Update Table): the new values are saved too.
        let handle = app.session.selection()[0];
        let mut edit = state_for_table(1, drawing_uid(&app), handle, app.session.doc().unwrap()).unwrap();
        assert_eq!(app.bomtable_last, Some(BomTablePreset::from_state(&edit)), "the saved snapshot matches the table after insert");
        edit.data[1][1] = "너트".into();
        edit.col_widths[0] = 19.0;
        edit.row_heights[1] = 15.0;
        edit.text_height = 2.75;
        edit.col_aligns[1] = Align::Center;
        assert!(insert_into_drawing(&mut app, &mut edit));
        let updated = BomTablePreset::from_state(&edit);
        assert_ne!(updated, saved);
        assert_eq!(app.bomtable_last, Some(updated));
        // Loading the updated snapshot restores the edited values.
        let mut grid = default_state(2, drawing_uid(&app), app.session.doc().ok());
        assert!(load_last_values(app.bomtable_last.as_ref(), &mut grid));
        assert_eq!(grid.data[1][1], "너트");
        assert_eq!(grid.col_widths[0], 19.0);
        assert_eq!(grid.row_heights[1], 15.0);
        assert_eq!(grid.text_height, 2.75);
        assert_eq!(grid.col_aligns[1], Align::Center);
    }

    #[test]
    fn dialog_draws_with_and_without_saved_last_values() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = app_new();
        // Without saved values the dialog draws (the Load Last Saved button is disabled).
        open(&mut app);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag);
        assert!(app.bomtable_last.is_none());
        // With saved values the dialog still opens on the fresh template; the user loads them.
        let mut st = default_state(BOMTABLE_GEN.load(Ordering::Relaxed), drawing_uid(&app), app.session.doc().ok());
        st.data[1][0] = "7".into();
        app.bomtable_last = Some(BomTablePreset::from_state(&st));
        open(&mut app);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        let shown = temp::<State>(&ctx, STATE_KEY).unwrap();
        assert_eq!(shown.data[1][0], "", "opening afresh keeps the BOM template");
        assert!(app.bomtable_last.is_some(), "until Load Last Saved is clicked the saved values stay");
    }
}
