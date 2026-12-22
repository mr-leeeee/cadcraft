//! Part tables (BOM): build a complete native `ACAD_TABLE` from a 2-D cell grid, column widths,
//! row height, text height and per-column alignment in one undoable step.
//!
//! The Part Table dialog edits the same parameters (`bomtableinsert`'s JSON form), and
//! `Session::start_bom_table` places a prepared table at a point picked on the canvas.

use cadcraft_doc::{CellStyle, Drawing, EntityKind, Handle, Table, TableStyle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::paste::{self, MAX_PASTE_CELLS};
use super::{MAX_COLS, MAX_ROWS, style_of};
use crate::cmd::helpers::{line, v3};
use crate::cmd::{CommandSpec, bad, point_param};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// Above this many cells the interactive placement preview draws the table outline only.
const PREVIEW_CELL_LIMIT: usize = 200;

/// Cell style names carrying each column's horizontal alignment, defined on the current table
/// style when a part table is inserted.
const ALIGN_STYLES: [(&str, u8); 3] = [("BOM Left", 4), ("BOM Center", 5), ("BOM Right", 6)];

/// A column's text alignment (MTEXT attachment middle-left/centre/right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColAlign {
    Left,
    Center,
    Right,
}

impl ColAlign {
    fn parse(v: &Value) -> Option<Self> {
        if let Some(n) = v.as_u64() {
            return match n {
                0 => Some(Self::Left),
                1 => Some(Self::Center),
                2 => Some(Self::Right),
                _ => None,
            };
        }
        let s = v.as_str()?.trim().to_ascii_lowercase();
        match s.as_str() {
            "left" | "l" | "ml" | "middleleft" => Some(Self::Left),
            "center" | "centre" | "c" | "mc" | "middlecenter" => Some(Self::Center),
            "right" | "r" | "mr" | "middleright" => Some(Self::Right),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Left => "BOM Left",
            Self::Center => "BOM Center",
            Self::Right => "BOM Right",
        }
    }
}

/// The parameters of one part table insertion.
#[derive(Clone, Debug)]
pub(crate) struct PartTableSpec {
    pub(crate) data: Vec<Vec<String>>,
    pub(crate) col_widths: Option<Vec<f64>>,
    pub(crate) row_height: Option<f64>,
    /// Per-row heights; rows past this list keep `row_height` (or the default).
    pub(crate) row_heights: Option<Vec<f64>>,
    pub(crate) text_height: Option<f64>,
    pub(crate) col_aligns: Vec<ColAlign>,
    pub(crate) at: Vec2,
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("bomtable", "Part Table...", run_bomtable)
            .menu(&["Util", "Part Table..."])
            // `pt` is left to the user: a LISP command c:PT and other tools use it. The app's
            // dialog route still opens Part Table for a typed PT.
            .alias(&["bom"])
            .params(
                "{data: [[text...]], col_widths?: [w...] (or colWidths), row_height?: h (or rowHeight), row_heights?: [h...] (or rowHeights), text_height?: h (or textHeight), col_aligns?: [left|center|right...] (or colAligns), at: [x,y]} → {handle, rows, cols}; without parameters (typed, menu) the app opens the Part Table dialog",
            ),
        CommandSpec::new("bomtable.insert", "Insert Part Table", run_insert).params(
            "{data: [[text...]], col_widths?: [w...], row_height?: h, row_heights?: [h...], text_height?: h, col_aligns?: [left|center|right...], at: [x,y]} → {handle, rows, cols}",
        ),
        CommandSpec::new("bomtable.update", "Update Part Table", run_update).params(
            "{handle, data: [[text...]], col_widths?: [w...], row_height?: h, row_heights?: [h...], text_height?: h, col_aligns?: [left|center|right...], at?: [x,y]} → {handle, rows, cols}",
        ),
    ]
}

fn get_any<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| p.get(*k).filter(|v| !v.is_null()))
}

fn parse_data(p: &Value) -> std::result::Result<Vec<Vec<String>>, String> {
    let arr = p.get("data").and_then(Value::as_array).ok_or("`data` (2-D array of cell texts) is required")?;
    if arr.is_empty() {
        return Err("`data` must contain at least one row".into());
    }
    if arr.len() > MAX_ROWS {
        return Err(format!("`data` exceeds {MAX_ROWS} rows"));
    }
    let mut rows = Vec::with_capacity(arr.len());
    let mut cols = 0usize;
    for (r, row) in arr.iter().enumerate() {
        let a = row.as_array().ok_or_else(|| format!("`data[{r}]` must be an array of cell texts"))?;
        if a.len() > MAX_COLS {
            return Err(format!("`data` exceeds {MAX_COLS} columns"));
        }
        cols = cols.max(a.len());
        rows.push(
            a.iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>(),
        );
    }
    if cols == 0 {
        return Err("`data` must contain at least one column".into());
    }
    if rows.len().saturating_mul(cols) > MAX_PASTE_CELLS {
        return Err(format!("part table exceeds {MAX_PASTE_CELLS} cell limit"));
    }
    for row in &mut rows {
        row.resize(cols, String::new());
    }
    Ok(rows)
}

fn parse_size(p: &Value, keys: &[&str], label: &str) -> std::result::Result<Option<f64>, String> {
    let Some(v) = get_any(p, keys) else { return Ok(None) };
    v.as_f64().filter(|x| x.is_finite() && *x > 0.0 && *x <= 1e9).map(Some).ok_or_else(|| format!("`{label}` must be a positive number"))
}

fn parse_col_widths(p: &Value, cols: usize) -> std::result::Result<Option<Vec<f64>>, String> {
    let Some(v) = get_any(p, &["col_widths", "colWidths"]) else { return Ok(None) };
    let arr = v.as_array().ok_or("`col_widths` must be an array of positive numbers")?;
    let mut out = Vec::with_capacity(cols.min(arr.len()));
    for (i, item) in arr.iter().take(cols).enumerate() {
        let w =
            item.as_f64().filter(|x| x.is_finite() && *x > 0.0 && *x <= 1e9).ok_or_else(|| format!("`col_widths[{i}]` must be a positive number"))?;
        out.push(w);
    }
    Ok(Some(out))
}

fn parse_row_heights(p: &Value, rows: usize) -> std::result::Result<Option<Vec<f64>>, String> {
    let Some(v) = get_any(p, &["row_heights", "rowHeights"]) else { return Ok(None) };
    let arr = v.as_array().ok_or("`row_heights` must be an array of positive numbers")?;
    let mut out = Vec::with_capacity(rows.min(arr.len()));
    for (i, item) in arr.iter().take(rows).enumerate() {
        let h = item
            .as_f64()
            .filter(|x| x.is_finite() && *x > 0.0 && *x <= 1e9)
            .ok_or_else(|| format!("`row_heights[{i}]` must be a positive number"))?;
        out.push(h);
    }
    Ok(Some(out))
}

fn parse_col_aligns(p: &Value, cols: usize) -> std::result::Result<Vec<ColAlign>, String> {
    let mut out = vec![ColAlign::Left; cols];
    let Some(v) = get_any(p, &["col_aligns", "colAligns"]) else { return Ok(out) };
    let arr = v.as_array().ok_or("`col_aligns` must be an array of left|center|right")?;
    for (i, item) in arr.iter().take(cols).enumerate() {
        out[i] = ColAlign::parse(item).ok_or_else(|| format!("`col_aligns[{i}]` must be left, center or right"))?;
    }
    Ok(out)
}

fn parse_spec(p: &Value, require_at: bool) -> std::result::Result<PartTableSpec, String> {
    if !p.is_object() {
        return Err("`data` (2-D array of cell texts) is required; without parameters the Part Table dialog opens in the app".into());
    }
    let data = parse_data(p)?;
    let cols = data.first().map_or(1, Vec::len);
    let col_widths = parse_col_widths(p, cols)?;
    let row_height = parse_size(p, &["row_height", "rowHeight"], "row_height")?;
    let row_heights = parse_row_heights(p, data.len())?;
    let text_height = parse_size(p, &["text_height", "textHeight"], "text_height")?;
    let col_aligns = parse_col_aligns(p, cols)?;
    let at = if require_at {
        point_param(p, "at").ok_or_else(|| "`at` ([x, y]) is required".to_string())?
    } else {
        match p.get("at") {
            None | Some(Value::Null) => Vec2::ZERO,
            Some(_) => point_param(p, "at").ok_or_else(|| "`at` must be a point [x, y]".to_string())?,
        }
    };
    Ok(PartTableSpec { data, col_widths, row_height, row_heights, text_height, col_aligns, at })
}

/// Build the table's cell grid, column widths, row heights and text height from `spec`.
/// Alignments are attached to the cells as style names; the styles themselves are defined on
/// the drawing only when the table is inserted.
pub(crate) fn build_part_table(doc: &Drawing, st: &TableStyle, at: Vec2, spec: &PartTableSpec) -> std::result::Result<Table, String> {
    let mut t = paste::build_table(doc, st, at, &spec.data, spec.text_height);
    let cols = spec.data.first().map_or(1, Vec::len).max(1);
    if let Some(widths) = &spec.col_widths {
        for (c, w) in widths.iter().enumerate().take(cols.min(t.col_widths.len())) {
            t.col_widths[c] = *w;
        }
    }
    if let Some(h) = spec.row_height {
        for height in &mut t.row_heights {
            *height = h;
        }
    }
    if let Some(heights) = &spec.row_heights {
        for (i, h) in heights.iter().enumerate().take(t.row_heights.len()) {
            t.row_heights[i] = *h;
        }
    }
    for (c, align) in spec.col_aligns.iter().enumerate().take(cols) {
        let name = align.name();
        for row in &mut t.cells {
            if let Some(cell) = row.get_mut(c) {
                cell.style = name.to_string();
            }
        }
    }
    Ok(t)
}

/// Define (or refresh) the three BOM alignment cell styles on the table style `st` in `doc`, so
/// each cell's style name resolves to its column's alignment when the table is drawn.
pub(crate) fn define_align_styles(doc: &mut Drawing, st: &TableStyle) -> std::result::Result<(), String> {
    let idx = match doc.table_styles.iter().position(|ts| ts.name.eq_ignore_ascii_case(&st.name)) {
        Some(i) => i,
        None => {
            doc.table_styles.push(st.clone());
            doc.table_styles.len() - 1
        }
    };
    let base = st.cell_style(CellStyle::DATA);
    let needs_new = ALIGN_STYLES.iter().filter(|(name, _)| !st.has_cell_style(name)).count();
    if st.cell_styles.len().saturating_add(needs_new) > cadcraft_doc::MAX_CELL_STYLES {
        return Err("too many cell styles".into());
    }
    let Some(target) = doc.table_styles.get_mut(idx) else { return Err("no table style".into()) };
    for (name, align) in ALIGN_STYLES {
        let mut cs = base.clone();
        cs.name = name.to_string();
        cs.align = align;
        cs.merge = false;
        target.set_cell_style(cs);
    }
    Ok(())
}

fn insert_part_table(s: &mut Session, spec: &PartTableSpec) -> Result<Value> {
    let id = "bomtable.insert";
    let rows = spec.data.len();
    let cols = spec.data.first().map_or(1, Vec::len);
    let st = style_of(s);
    let table = {
        let doc = s.doc()?;
        build_part_table(doc, &st, spec.at, spec).map_err(|m| bad(id, m))?
    };
    define_align_styles(s.doc_mut()?, &st).map_err(|m| bad(id, m))?;
    let h = s.add_entity(EntityKind::Table(table))?;
    s.set_selection(vec![h]);
    Ok(json!({ "handle": h.hex(), "rows": rows, "cols": cols, "textHeight": spec.text_height.unwrap_or(st.text_height) }))
}

fn run_insert(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = parse_spec(p, true).map_err(|m| bad("bomtable.insert", m))?;
    insert_part_table(s, &spec)
}

fn run_bomtable(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = parse_spec(p, true).map_err(|m| bad("bomtable", m))?;
    insert_part_table(s, &spec)
}

/// Read an existing table as the Part Table dialog's parameters (`data` as plain cell texts,
/// `col_widths`, `row_height`, `text_height`, `col_aligns` per column and `at`), so the dialog can
/// open it for editing and `bomtable.update` can replace it in place.
pub fn part_table_params(doc: &Drawing, handle: Handle) -> std::result::Result<Value, String> {
    let Some(EntityKind::Table(t)) = doc.entity(handle).map(|e| &e.kind) else {
        return Err("object is not a table".into());
    };
    let cols = t.col_widths.len().max(1);
    let rows = t.cells.len().max(t.row_heights.len()).max(1);
    let data: Vec<Vec<String>> = (0..rows)
        .map(|r| {
            (0..cols)
                .map(|c| t.cells.get(r).and_then(|row| row.get(c)).map(|cell| cadcraft_fonts::plain_mtext(&cell.text)).unwrap_or_default())
                .collect()
        })
        .collect();
    let st = cadcraft_render::table_style_of(doc, t);
    let col_aligns: Vec<&str> = (0..cols)
        .map(|c| {
            // Most cells of the column settle its alignment (a header cell may differ).
            let mut votes = [0usize; 3];
            for r in 0..rows {
                let cs = st.cell_style(t.cell_style_name(r, c.min(cols.saturating_sub(1))));
                let idx = usize::from((cs.align.clamp(1, 9) - 1) % 3);
                votes[idx] += 1;
            }
            let mut best = 0;
            for i in 1..3 {
                if votes[i] > votes[best] {
                    best = i;
                }
            }
            ["left", "center", "right"][best]
        })
        .collect();
    // A simple table has one row height: take a data row's (past any title/header row).
    let data_row = usize::from(t.title) + usize::from(t.header);
    let row_height = t
        .row_heights
        .get(data_row)
        .or(t.row_heights.first())
        .copied()
        .filter(|h| h.is_finite() && *h > 0.0)
        .unwrap_or_else(|| st.text_height * 5.0 / 3.0 + 2.0 * st.margin);
    let text_height = if t.text_height.is_finite() && t.text_height > 0.0 { t.text_height } else { st.text_height };
    Ok(json!({
        "handle": handle.hex(),
        "data": data,
        "col_widths": t.col_widths,
        "row_height": row_height,
        "row_heights": t.row_heights,
        "text_height": text_height,
        "col_aligns": col_aligns,
        "at": [t.insert.x, t.insert.y],
    }))
}

fn parse_update_spec(p: &Value, existing_at: Vec2) -> std::result::Result<PartTableSpec, String> {
    if !p.is_object() {
        return Err("`data` (2-D array of cell texts) is required".into());
    }
    let data = parse_data(p)?;
    let cols = data.first().map_or(1, Vec::len);
    let col_widths = parse_col_widths(p, cols)?;
    let row_height = parse_size(p, &["row_height", "rowHeight"], "row_height")?;
    let row_heights = parse_row_heights(p, data.len())?;
    let text_height = parse_size(p, &["text_height", "textHeight"], "text_height")?;
    let col_aligns = parse_col_aligns(p, cols)?;
    let at = match p.get("at") {
        None | Some(Value::Null) => existing_at,
        Some(_) => point_param(p, "at").ok_or_else(|| "`at` must be a point [x, y]".to_string())?,
    };
    Ok(PartTableSpec { data, col_widths, row_height, row_heights, text_height, col_aligns, at })
}

/// Replace the table `handle` in place with the dialog's table: its cells, widths, row height,
/// text height, column alignments and insertion point. One undo step, as one command.
fn run_update(s: &mut Session, p: &Value) -> Result<Value> {
    let id = "bomtable.update";
    let h = super::table_handle(s, p, id)?;
    let existing = match s.doc()?.entity(h).map(|e| &e.kind) {
        Some(EntityKind::Table(t)) => t.clone(),
        _ => return Err(bad(id, "object is not a table")),
    };
    let spec = parse_update_spec(p, existing.insert.xy()).map_err(|m| bad(id, m))?;
    let rows = spec.data.len();
    let cols = spec.data.first().map_or(1, Vec::len);
    let st = cadcraft_render::table_style_of(s.doc()?, &existing);
    let table = build_part_table(s.doc()?, &st, spec.at, &spec).map_err(|m| bad(id, m))?;
    define_align_styles(s.doc_mut()?, &st).map_err(|m| bad(id, m))?;
    s.doc_mut()?.modify_entity(h, |e| e.kind = EntityKind::Table(table))?;
    s.set_selection(vec![h]);
    Ok(json!({ "handle": h.hex(), "rows": rows, "cols": cols, "textHeight": spec.text_height.unwrap_or(st.text_height) }))
}

/// Interactive placement of a prepared part table: the table follows the cursor and is inserted
/// on the next click (Esc cancels).
struct PartTableM {
    table: Table,
    rows: usize,
    cols: usize,
}

impl Interactive for PartTableM {
    fn name(&self) -> &'static str {
        "BOMTABLE"
    }
    fn begin(&mut self, _s: &mut Session) -> Result<Step> {
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify insertion point", Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            Input::Point(p) => {
                let mut t = self.table.clone();
                t.insert = v3(p);
                let st = cadcraft_render::table_style_of(s.doc()?, &t);
                define_align_styles(s.doc_mut()?, &st).map_err(|m| bad("bomtable.insert", m))?;
                let h = s.add_entity(EntityKind::Table(t))?;
                s.set_selection(vec![h]);
                s.echo(format!("Inserted {}x{} part table.", self.rows, self.cols));
                Ok(Step::Done)
            }
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, c: Vec2) -> Vec<EntityKind> {
        if self.rows.saturating_mul(self.cols) <= PREVIEW_CELL_LIMIT {
            let mut t = self.table.clone();
            t.insert = v3(c);
            return vec![EntityKind::Table(t)];
        }
        let w: f64 = self.table.col_widths.iter().sum();
        let h: f64 = self.table.row_heights.iter().sum();
        let a = c;
        let b = c + Vec2::new(w, 0.0);
        let d = c + Vec2::new(w, -h);
        let e = c + Vec2::new(0.0, -h);
        vec![line(a, b), line(b, d), line(d, e), line(e, a)]
    }
}

impl Session {
    /// Start interactive placement of a part table described by `params` (the same JSON as
    /// `bomtable.insert`, without `at`): the table is built now, follows the cursor and is
    /// inserted at the clicked point. Enter repeats the placement with the same parameters.
    pub fn start_bom_table(&mut self, params: &Value) -> Result<()> {
        let spec = parse_spec(params, false).map_err(|m| bad("bomtable.insert", m))?;
        let st = style_of(self);
        let table = {
            let fallback;
            let doc = match self.doc() {
                Ok(d) => d,
                Err(_) => {
                    fallback = Drawing::default();
                    &fallback
                }
            };
            build_part_table(doc, &st, Vec2::ZERO, &spec).map_err(|m| bad("bomtable.insert", m))?
        };
        let rows = spec.data.len();
        let cols = spec.data.first().map_or(1, Vec::len);
        self.last_bom_table = Some(params.clone());
        let enabled = crate::find_command("bomtable.insert").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("bomtable.insert", enabled, Box::new(PartTableM { table, rows, cols }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Handle;

    fn table_of(s: &Session, res: &Value) -> Table {
        let h = Handle::parse_hex(res["handle"].as_str().unwrap()).unwrap();
        match &s.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Table(t) => t.clone(),
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn bomtable_insert_builds_cells_widths_heights_and_alignment() {
        let mut s = Session::new();
        let res = s
            .execute(
                "bomtable.insert",
                &json!({
                    "data": [["품번", "품명", "수량"], ["1", "볼트", "4"], ["2", "너트", "8"]],
                    "col_widths": [12.0, 40.0, 10.0],
                    "row_height": 8.5,
                    "text_height": 2.5,
                    "col_aligns": ["center", "left", "right"],
                    "at": [100.0, 50.0]
                }),
            )
            .unwrap();
        assert_eq!((res["rows"].as_u64(), res["cols"].as_u64()), (Some(3), Some(3)));
        let t = table_of(&s, &res);
        assert_eq!(t.insert.xy(), Vec2::new(100.0, 50.0));
        assert_eq!(t.col_widths, vec![12.0, 40.0, 10.0]);
        assert_eq!(t.row_heights, vec![8.5; 3]);
        assert_eq!(t.text_height, 2.5);
        assert_eq!(t.cells.len(), 3);
        assert!(t.cells.iter().all(|r| r.len() == 3));
        assert_eq!(t.cells[0][0].text, "품번");
        assert_eq!(t.cells[1][1].text, "볼트");
        assert_eq!(t.cells[2][2].text, "8");
        assert_eq!(t.cells[0][0].style, "BOM Center");
        assert_eq!(t.cells[1][1].style, "BOM Left");
        assert_eq!(t.cells[2][2].style, "BOM Right");
        // The cell styles resolve to middle-left / centre / right in the drawing's table style.
        let d = s.doc().unwrap();
        let st = d.table_styles.iter().find(|st| st.name.eq_ignore_ascii_case(&t.style)).unwrap();
        assert_eq!(st.cell_style("BOM Left").align, 4);
        assert_eq!(st.cell_style("BOM Center").align, 5);
        assert_eq!(st.cell_style("BOM Right").align, 6);
        // The renderer places column 2's text at the right edge of its cell, column 1 centred.
        let g = cadcraft_render::table_geometry(d, &t);
        let at = |r: usize, c: usize| g.texts.iter().find(|tx| tx.row == r && tx.col == c).unwrap().attach;
        assert_eq!((at(0, 0), at(0, 1), at(0, 2)), (5, 4, 6));
    }

    #[test]
    fn bomtable_insert_and_update_accept_per_row_heights() {
        let mut s = Session::new();
        let res = s
            .execute(
                "bomtable.insert",
                &json!({
                    "data": [["품번", "품명"], ["1", "볼트"], ["2", "너트"]],
                    "row_height": 8.0,
                    "row_heights": [10.0, 12.5, 7.0],
                    "at": [0, 0]
                }),
            )
            .unwrap();
        let handle = Handle::parse_hex(res["handle"].as_str().unwrap()).unwrap();
        assert_eq!(table_of(&s, &res).row_heights, vec![10.0, 12.5, 7.0]);
        // The dialog reads the per-row heights back.
        let params = part_table_params(s.doc().unwrap(), handle).unwrap();
        assert_eq!(params["row_heights"], json!([10.0, 12.5, 7.0]));
        assert_eq!(params["row_height"], json!(10.0), "the first row gives the shared default");
        // A shorter list keeps the shared row_height for the remaining rows.
        let updated = s
            .execute(
                "bomtable.update",
                &json!({
                    "handle": handle.hex(),
                    "data": [["품번", "품명"], ["1", "볼트"], ["2", "너트"]],
                    "row_height": 9.0,
                    "row_heights": [11.0],
                }),
            )
            .unwrap();
        assert_eq!(table_of(&s, &updated).row_heights, vec![11.0, 9.0, 9.0]);
        // Invalid per-row heights are rejected.
        let err = s.execute("bomtable.insert", &json!({ "data": [["A"]], "row_heights": [0.0], "at": [0, 0] })).unwrap_err().to_string();
        assert!(err.contains("row_heights[0]"), "{err}");
    }

    #[test]
    fn bomtable_insert_pads_ragged_rows_and_defaults_missing_options() {
        let mut s = Session::new();
        let res = s.execute("bomtable.insert", &json!({ "data": [["A", "B", "C"], ["1"], []], "at": [0, 0] })).unwrap();
        let t = table_of(&s, &res);
        assert_eq!(t.cells.len(), 3);
        assert!(t.cells.iter().all(|r| r.len() == 3));
        assert_eq!(t.cells[1][1].text, "");
        assert_eq!(t.cells[2][2].text, "");
        assert_eq!(t.cells[0][0].style, "BOM Left");
        assert!(t.col_widths.iter().all(|w| *w > 0.0));
        assert!(t.row_heights.iter().all(|h| *h > 0.0));
    }

    #[test]
    fn bomtable_insert_accepts_camel_case_aliases_and_is_undoable() {
        let mut s = Session::new();
        let res = s
            .execute(
                "bomtable",
                &json!({
                    "data": [["A"]],
                    "colWidths": [7.5],
                    "rowHeight": 6.0,
                    "textHeight": 3.0,
                    "colAligns": ["Right"],
                    "at": [1, 2]
                }),
            )
            .unwrap();
        assert!(res["handle"].as_str().is_some());
        let d = s.doc().unwrap();
        let t = match &d.model.iter().next().unwrap().kind {
            EntityKind::Table(t) => t.clone(),
            _ => panic!("expected table"),
        };
        assert_eq!((t.col_widths.clone(), t.row_heights.clone(), t.text_height), (vec![7.5], vec![6.0], 3.0));
        assert_eq!(t.cells[0][0].style, "BOM Right");
        s.undo().unwrap();
        assert!(s.doc().unwrap().model.is_empty());
        // The cell styles defined with the table are undone with it too.
        let st = s.doc().unwrap().table_styles.iter().find(|st| st.name.eq_ignore_ascii_case("Standard")).unwrap();
        assert!(!st.cell_styles.iter().any(|c| c.name == "BOM Right") || st.cell_style("BOM Right").align == 4);
    }

    #[test]
    fn bomtable_insert_rejects_bad_parameters() {
        let mut s = Session::new();
        for (params, needle) in [
            (json!({ "at": [0, 0] }), "`data`"),
            (json!({ "data": [], "at": [0, 0] }), "at least one row"),
            (json!({ "data": [[]], "at": [0, 0] }), "at least one column"),
            (json!({ "data": [["A"]], "at": [0, 0], "col_widths": [0] }), "positive"),
            (json!({ "data": [["A"]], "at": [0, 0], "row_height": -1 }), "positive"),
            (json!({ "data": [["A"]], "at": [0, 0], "col_aligns": ["diagonal"] }), "left, center or right"),
            (json!({ "data": [["A"]] }), "`at`"),
        ] {
            let err = s.execute("bomtable.insert", &params).unwrap_err().to_string();
            assert!(err.contains(needle), "{params}: {err}");
        }
        assert!(s.doc().unwrap().model.is_empty());
    }

    #[test]
    fn interactive_placement_inserts_at_clicked_point_and_supports_undo() {
        let mut s = Session::new();
        s.start_bom_table(&json!({
            "data": [["Part", "Qty"], ["1", "2"]],
            "col_widths": [20.0, 10.0],
            "row_height": 7.0,
            "text_height": 2.5,
            "col_aligns": ["left", "center"]
        }))
        .unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("bomtable.insert"));
        assert!(!s.preview(Vec2::new(5.0, 5.0)).is_empty());
        s.input(Input::Point(Vec2::new(30.0, 40.0))).unwrap();
        assert!(s.running.is_none());
        let d = s.doc().unwrap();
        assert_eq!(d.model.len(), 1);
        let t = match &d.model.iter().next().unwrap().kind {
            EntityKind::Table(t) => t,
            _ => panic!("expected table"),
        };
        assert_eq!(t.insert.xy(), Vec2::new(30.0, 40.0));
        assert_eq!(t.col_widths, vec![20.0, 10.0]);
        assert_eq!(t.row_heights, vec![7.0; 2]);
        s.undo().unwrap();
        assert!(s.doc().unwrap().model.is_empty());
    }

    #[test]
    fn cancel_during_placement_leaves_the_drawing_unchanged() {
        let mut s = Session::new();
        let before = s.doc().unwrap().clone();
        s.start_bom_table(&json!({ "data": [["A", "B"]], "col_aligns": ["center", "right"] })).unwrap();
        s.cancel();
        assert!(s.running.is_none());
        assert_eq!(*s.doc().unwrap(), before);
    }

    #[test]
    fn bomtable_update_replaces_the_table_in_place_with_one_undo_step() {
        let mut s = Session::new();
        let inserted = s
            .execute(
                "bomtable.insert",
                &json!({
                    "data": [["품번", "품명", "수량"], ["1", "볼트", "4"]],
                    "col_widths": [12.0, 40.0, 10.0],
                    "row_height": 8.5,
                    "text_height": 2.5,
                    "col_aligns": ["center", "left", "right"],
                    "at": [100.0, 50.0]
                }),
            )
            .unwrap();
        let handle = Handle::parse_hex(inserted["handle"].as_str().unwrap()).unwrap();
        let original = table_of(&s, &inserted);
        // Read the table back as the dialog's parameters.
        let params = part_table_params(s.doc().unwrap(), handle).unwrap();
        assert_eq!(params["data"], json!([["품번", "품명", "수량"], ["1", "볼트", "4"]]));
        assert_eq!(params["col_widths"], json!([12.0, 40.0, 10.0]));
        assert_eq!(params["row_height"], json!(8.5));
        assert_eq!(params["text_height"], json!(2.5));
        assert_eq!(params["col_aligns"], json!(["center", "left", "right"]));
        assert_eq!(params["at"], json!([100.0, 50.0]));
        // Edit the cells, widths, alignments and insertion point, then update in place.
        let updated = s
            .execute(
                "bomtable.update",
                &json!({
                    "handle": handle.hex(),
                    "data": [["품번", "품명"], ["1", "너트"], ["2", "와셔"]],
                    "col_widths": [15.0, 50.0],
                    "row_height": 9.0,
                    "text_height": 3.0,
                    "col_aligns": ["right", "center"],
                    "at": [110.0, 40.0]
                }),
            )
            .unwrap();
        assert_eq!(updated["handle"].as_str(), Some(handle.hex().as_str()));
        assert_eq!((updated["rows"].as_u64(), updated["cols"].as_u64()), (Some(3), Some(2)));
        assert_eq!(s.doc().unwrap().model.len(), 1, "the original table is replaced, not duplicated");
        let t = table_of(&s, &updated);
        assert_eq!(t.col_widths, vec![15.0, 50.0]);
        assert_eq!(t.row_heights, vec![9.0; 3]);
        assert_eq!(t.text_height, 3.0);
        assert_eq!(t.insert.xy(), Vec2::new(110.0, 40.0));
        assert_eq!(t.cells[0][0].text, "품번");
        assert_eq!(t.cells[1][1].text, "너트");
        assert_eq!(t.cells[2][1].text, "와셔");
        assert_eq!(t.cells[1][0].style, "BOM Right");
        assert_eq!(t.cells[1][1].style, "BOM Center");
        let d = s.doc().unwrap();
        let g = cadcraft_render::table_geometry(d, &t);
        let at = |r: usize, c: usize| g.texts.iter().find(|tx| tx.row == r && tx.col == c).unwrap().attach;
        assert_eq!((at(1, 0), at(1, 1)), (6, 5));
        // One undo brings the whole original table back.
        s.undo().unwrap();
        let restored = match &s.doc().unwrap().entity(handle).unwrap().kind {
            EntityKind::Table(t) => t.clone(),
            _ => panic!("expected table"),
        };
        assert_eq!(restored.cells, original.cells);
        assert_eq!(restored.col_widths, original.col_widths);
        assert_eq!(restored.row_heights, original.row_heights);
        assert_eq!(restored.text_height, original.text_height);
        assert_eq!(restored.insert, original.insert);
        assert_eq!(s.doc().unwrap().model.len(), 1);
    }

    #[test]
    fn bomtable_update_keeps_at_when_omitted_and_rejects_non_tables() {
        let mut s = Session::new();
        let inserted = s.execute("bomtable.insert", &json!({ "data": [["A", "B"]], "at": [7.0, 8.0] })).unwrap();
        let handle = Handle::parse_hex(inserted["handle"].as_str().unwrap()).unwrap();
        s.execute("bomtable.update", &json!({ "handle": handle.hex(), "data": [["C", "D"]] })).unwrap();
        let t = match &s.doc().unwrap().entity(handle).unwrap().kind {
            EntityKind::Table(t) => t.clone(),
            _ => panic!("expected table"),
        };
        assert_eq!(t.insert.xy(), Vec2::new(7.0, 8.0));
        assert_eq!(t.cells[0][0].text, "C");
        let l = s.execute("line", &json!({ "points": [[0, 0], [1, 1]] })).unwrap();
        let lh = l["handles"][0].as_str().unwrap();
        assert!(s.execute("bomtable.update", &json!({ "handle": lh, "data": [["X"]] })).is_err());
        s.set_selection(Vec::new());
        assert!(s.execute("bomtable.update", &json!({ "data": [["X"]] })).is_err(), "no handle or selected table");
    }

    #[test]
    fn enter_repeats_bomtable_insert_with_last_payload() {
        let mut s = Session::new();
        let params = json!({ "data": [["A", "B"], ["1", "2"]], "col_widths": [15.0, 15.0] });
        s.start_bom_table(&params).unwrap();
        s.input(Input::Point(Vec2::ZERO)).unwrap();
        s.input(Input::Enter).unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("bomtable.insert"));
        s.input(Input::Point(Vec2::new(50.0, 0.0))).unwrap();
        let tables: Vec<Table> = s
            .doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Table(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].insert.xy(), Vec2::ZERO);
        assert_eq!(tables[1].insert.xy(), Vec2::new(50.0, 0.0));
        assert_eq!(tables[0].cells, tables[1].cells);
    }
}
