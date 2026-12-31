//! CADKOREA stage-3 tools — blocks, tables, drawing management and layer clean-up (v5.22, fork
//! `feat/multiplot-v2` only).
//!
//! Every tool is an engine command registered by [`super::specs`] and shown on the window's
//! `도면` tab or `필터·레이어` tab (`super::ACTIONS`). Each works on the selected objects (or an
//! explicit `handles` list), changes the drawing through the document so Undo and Redo restore a
//! whole step, and reports what it did in `message`. Tools that make table data return it as a
//! `csv` string for the window's one-click copy button.

use std::collections::{BTreeMap, HashSet};

use cadcraft_doc::{Drawing, Entity, EntityKind, EntityStore, HAlign, Handle, Prim, VAlign, entity_bounds};
use cadcraft_geom::{Bounds2, Segment, Vec2};
use serde_json::{Value, json};

use super::super::draw::make_text;
use super::super::{CommandSpec, bad, bool_or, f64_or, helpers, point_param, str_param, targets};
use super::stage2::{cell_width, centred_text, csv_field, num, text_style, tolerance_param};
use super::{format_padded_number, mtext_plain, plain_of, text_anchor, text_height};
use crate::{EngineError, Result, Session};

// ---------------------------------------------------------------------------------------------
// Command specs
// ---------------------------------------------------------------------------------------------

/// The CADKOREA stage-3 commands (`도면` and `필터·레이어` tabs).
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ckblkcount", "Block Count", run_ckblkcount).params(
            "{handles? (default: selection, or the whole current space when nothing is selected), excludeHidden?: bool (default true: skip references on off/frozen layers and invisible ones), excludeAnonymous?: bool (default true: skip *-named blocks), placeTable?: bool (default false: draw a small count table), at?: [x, y], height?: number > 0 (default 2.5), decimals?} → {count, kinds, blocks: [{name, count}], excluded, csv, drawn, handles, message}: counts block references by block name and returns the count table as CSV text",
        ),
        CommandSpec::new("ckburst", "Explode Keeping Attributes", run_ckburst).params(
            "{handles? (default: selection; block references)} → {exploded, pieces, handles, message}: explodes block references like EXPLODE but turns their attribute values into plain TEXT/MTEXT (the block's attribute definitions are dropped)",
        ),
        CommandSpec::new("cksameblk", "Select Same Block", run_cksameblk).params(
            "{handles? (default: selection; block references as the model)} → {blocks, selected, handles, message}: selects every block reference in the current space with the same block name as the selected one(s)",
        ),
        CommandSpec::new("ckblkrep", "Replace Blocks", run_ckblkrep).params(
            "{from? (source block name; default: the block name of the selected block references), to: replacement block name, handles?} → {replaced, from, to, handles, message}: replaces every reference of the source block in the current space with the replacement block, keeping position, rotation and scale",
        ),
        CommandSpec::new("cktblcsv", "Export Table to Excel", run_cktblcsv).params(
            "{handles? (default: selection: a Table, or TEXT/MTEXT laid out in rows and columns), tolerance?: number >= 0 (row spacing for texts; default half the text height)} → {source, rows, cols, csv, message}: turns the selected Table or the selected texts into CSV text (rows top to bottom, columns left to right)",
        ),
        CommandSpec::new("ckdwgno", "Auto Drawing Number", run_ckdwgno).params(
            "{handles? (default: selection: closed frames/rectangles or block references), prefix?: string (default \\\"DWG-\\\"), start?: number (default 1), step?: number (default 1), pad?: integer 0..12 (zero-pad width, default 3), order?: rows|cols (default rows: top to bottom rows, left to right in a row; cols: left to right columns), tag?: attribute tag (update that ATTRIB of each block instead of adding a TEXT), height?: number > 0 (default 2.5), tolerance?: number (row band)} → {numbered, created, updated, missing, codes, handles, message}: numbers the selected frames or block references DWG-001, DWG-002 … in reading order",
        ),
        CommandSpec::new("ckrevdiff", "Revision Cloud on Changes", run_ckrevdiff).params(
            "{area1?: [x1, y1, x2, y2], area2?: [x1, y1, x2, y2], offset?: [dx, dy] (area2 = area1 + offset), tolerance?: number >= 0 (default 0.5), margin?: number >= 0 (default 1), arcLength?: number > 0} → {added, deleted, changed, clouds, handles, message}: compares the geometry in two areas within the tolerance and draws a revision cloud around every added, deleted or changed object",
        ),
        CommandSpec::new("cksplit", "Save Each Drawing Separately", run_cksplit).params(
            "{handles? (default: selection: closed rectangles/frames), dir: folder to save into (required), prefix?: file name prefix (default \\\"dwg\\\"), tolerance?: number >= 0 (default 0.01)} → {saved, files, counts, skipped, message}: for each selected closed frame saves the objects inside it to its own DXF file `{prefix}_{01}.dxf` in `dir`",
        ),
        CommandSpec::new("cklaymerge", "Merge Layers", run_cklaymerge).params(
            "{from? (source layer name or names; default: the layers of the selected objects), to: target layer name (must exist), handles?} → {from, to, moved, message}: moves every object on the source layers to the target layer and deletes the emptied source layers (layer 0, Defpoints and the current layer are protected)",
        ),
        CommandSpec::new("cklaycheck", "Check Layer Mistakes", run_cklaycheck).params(
            "{select?: bool (default false: select the objects on layer 0 and Defpoints in the current space)} → {zeroLayer, defpoints, offLayers, frozenLayers, lockedLayers, selected, handles, message}: counts objects on layer 0 and Defpoints, and lists layers that are off, frozen or locked",
        ),
        CommandSpec::new("ckdeeppurge", "Deep Purge", run_ckdeeppurge).params(
            "{} → {before, after, removed, total, message}: runs the PURGE scan repeatedly to remove unused blocks, layers, linetypes, text/dimension styles and other named objects, and reports what was removed",
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

/// A rectangle from `[x1, y1, x2, y2]`, `[[x1, y1], [x2, y2]]` or `{min: [x, y], max: [x, y]}`.
fn rect_param(p: &Value, key: &str) -> Result<Option<(Vec2, Vec2)>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let pts: Option<(Vec2, Vec2)> = if let Some(a) = v.as_array() {
        match a.len() {
            4 => match (a[0].as_f64(), a[1].as_f64(), a[2].as_f64(), a[3].as_f64()) {
                (Some(x1), Some(y1), Some(x2), Some(y2)) => Some((Vec2::new(x1, y1), Vec2::new(x2, y2))),
                _ => None,
            },
            2 => crate::cmd::point_value(&a[0]).zip(crate::cmd::point_value(&a[1])),
            _ => None,
        }
    } else if v.is_object() {
        v.get("min").and_then(crate::cmd::point_value).zip(v.get("max").and_then(crate::cmd::point_value))
    } else {
        None
    };
    let Some((a, b)) = pts else {
        return Err(bad("ckrevdiff", format!("`{key}`는 [x1, y1, x2, y2] 형식의 사각형 영역이어야 합니다.")));
    };
    if !(a.is_finite() && b.is_finite()) {
        return Err(bad("ckrevdiff", format!("`{key}`의 좌표가 유한한 숫자가 아닙니다.")));
    }
    Ok(Some((Vec2::new(a.x.min(b.x), a.y.min(b.y)), Vec2::new(a.x.max(b.x), a.y.max(b.y)))))
}

/// The names in `key`: one string or a list of strings.
fn name_list(p: &Value, key: &str) -> Vec<String> {
    match p.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

/// Draw a simple grid table whose top-left corner is `top_left`, with a header row and data rows,
/// into the current space. Returns the handles of the created lines and texts.
fn draw_grid_table(s: &mut Session, style: &str, top_left: Vec2, headers: &[&str], rows: &[Vec<String>], th: f64) -> Result<Vec<Handle>> {
    let n_cols = headers.len();
    if n_cols == 0 || !(top_left.is_finite() && th.is_finite() && th > 0.0) {
        return Err(EngineError::Other("표를 그릴 위치나 크기를 계산할 수 없습니다.".into()));
    }
    let mut all: Vec<Vec<String>> = Vec::with_capacity(rows.len() + 1);
    all.push(headers.iter().map(|h| (*h).to_string()).collect());
    all.extend(rows.iter().cloned());
    let mut widths = vec![0.0f64; n_cols];
    for row in &all {
        for (col, cell) in row.iter().enumerate().take(n_cols) {
            widths[col] = widths[col].max(cell_width(cell, th));
        }
    }
    let row_h = th * 2.2;
    let total_w: f64 = widths.iter().sum();
    let n_rows = all.len();
    let total_h = row_h * n_rows as f64;
    if !(total_w.is_finite() && total_h.is_finite()) {
        return Err(EngineError::Other("표 크기가 유한한 숫자가 아닙니다.".into()));
    }
    let mut created: Vec<Handle> = Vec::new();
    for i in 0..=n_rows {
        let y = top_left.y - i as f64 * row_h;
        created.push(s.add_entity(helpers::line(Vec2::new(top_left.x, y), Vec2::new(top_left.x + total_w, y)))?);
    }
    let mut x = top_left.x;
    created.push(s.add_entity(helpers::line(Vec2::new(x, top_left.y), Vec2::new(x, top_left.y - total_h)))?);
    for &w in &widths {
        x += w;
        created.push(s.add_entity(helpers::line(Vec2::new(x, top_left.y), Vec2::new(x, top_left.y - total_h)))?);
    }
    for (ri, row) in all.iter().enumerate() {
        let y_mid = top_left.y - (ri as f64 + 0.5) * row_h;
        let mut cx = top_left.x;
        for (ci, cell) in row.iter().enumerate().take(n_cols) {
            let at = Vec2::new(cx + th * 0.6, y_mid);
            let kind = make_text(s, style, at, cell, th, 0.0, (HAlign::Left, VAlign::Middle));
            created.push(s.add_entity(kind)?);
            cx += widths[ci];
        }
    }
    Ok(created)
}

// ---------------------------------------------------------------------------------------------
// CKBLKCOUNT — count block references by block name (CSV + optional table)
// ---------------------------------------------------------------------------------------------

fn run_ckblkcount(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckblkcount";
    let exclude_hidden = bool_or(p, "excludeHidden", true);
    let exclude_anon = bool_or(p, "excludeAnonymous", true);
    let place = bool_or(p, "placeTable", false) || bool_or(p, "draw", false);
    let hs = targets(s, p)?;
    let (counts, excluded, bounds, style): (BTreeMap<String, usize>, usize, Bounds2, String) = {
        let d = s.doc()?;
        let scope: Vec<Handle> = if hs.is_empty() {
            let space = s.space();
            d.space(&space).map(|st| st.handles()).unwrap_or_default()
        } else {
            hs
        };
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut excluded = 0usize;
        let mut bounds = Bounds2::EMPTY;
        for h in scope {
            let Some(e) = d.entity(h) else { continue };
            let EntityKind::Insert(ins) = &e.kind else { continue };
            if exclude_anon && ins.block.starts_with('*') {
                excluded += 1;
                continue;
            }
            if exclude_hidden {
                let off = d.layer(&e.common.layer).is_some_and(|l| !l.on || l.frozen);
                if !e.common.visible || off {
                    excluded += 1;
                    continue;
                }
            }
            *counts.entry(ins.block.clone()).or_default() += 1;
            bounds = bounds.union(&entity_bounds(d, e, 0));
        }
        (counts, excluded, bounds, d.header.str("TEXTSTYLE", "Standard").to_string())
    };
    let total: usize = counts.values().sum();
    if total == 0 {
        return Err(bad(cmd, "집계할 블록 참조가 없습니다. 블록을 선택하거나, 선택을 비우고 전체 공간을 집계하세요."));
    }
    let mut rows: Vec<(String, usize)> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    let mut csv = String::from("블록명,개수");
    for (name, n) in &rows {
        csv.push('\n');
        csv.push_str(&[csv_field(name), n.to_string()].join(","));
    }
    csv.push('\n');
    csv.push_str(&["합계".to_string(), total.to_string()].join(","));
    let mut created: Vec<Handle> = Vec::new();
    if place {
        let th = num(p, "height").filter(|h| *h > 0.0 && *h <= 1e6).unwrap_or(2.5);
        let top_left = point_param(p, "at").unwrap_or_else(|| {
            if bounds.is_empty() || !bounds.max.x.is_finite() {
                Vec2::new(th * 2.0, th * 6.0)
            } else {
                Vec2::new(bounds.max.x + th * 2.0, bounds.max.y)
            }
        });
        let mut table_rows: Vec<Vec<String>> = rows.iter().map(|(name, n)| vec![name.clone(), n.to_string()]).collect();
        table_rows.push(vec!["합계".to_string(), total.to_string()]);
        created = draw_grid_table(s, &style, top_left, &["블록명", "개수"], &table_rows, th)?;
    }
    let blocks: Vec<Value> = rows.iter().map(|(name, n)| json!({ "name": name, "count": n })).collect();
    let mut message = format!("블록 참조 {total}개를 {}종류로 집계했습니다.", rows.len());
    if excluded > 0 {
        message.push_str(&format!(" (숨김·익명 블록 {excluded}개 제외)"));
    }
    if place {
        message.push_str(" 수량표도 도면에 그렸습니다.");
    }
    Ok(json!({
        "count": total,
        "kinds": rows.len(),
        "blocks": blocks,
        "excluded": excluded,
        "csv": csv,
        "drawn": place,
        "handles": created.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKBURST — explode block references, keeping their attribute values as text
// ---------------------------------------------------------------------------------------------

fn run_ckburst(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckburst";
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "분해할 블록을 선택하세요."));
    }
    let inserts: Vec<Handle> = {
        let d = s.doc()?;
        hs.iter().filter(|h| d.entity(**h).is_some_and(|e| matches!(&e.kind, EntityKind::Insert(_)))).copied().collect()
    };
    if inserts.is_empty() {
        return Err(bad(cmd, "선택한 객체 중 블록 참조가 없습니다."));
    }
    let pieces = crate::cmd::modify::explode_with(s, &inserts, crate::cmd::blocks::burst::burst_pieces)?;
    let exploded = {
        let d = s.doc()?;
        inserts.iter().filter(|h| d.entity(**h).is_none()).count()
    };
    if exploded == 0 {
        return Err(bad(cmd, "분해할 수 있는 블록 참조가 없습니다 (잠긴 레이어나 MINSERT 격자는 제외)."));
    }
    Ok(json!({
        "exploded": exploded,
        "pieces": pieces.len(),
        "handles": pieces.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("블록 {exploded}개를 속성 값을 글자로 남기고 분해했습니다 (객체 {}개 생성).", pieces.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKSAMEBLK — select every reference of the same block(s)
// ---------------------------------------------------------------------------------------------

fn run_cksameblk(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cksameblk";
    let hs = targets(s, p)?;
    let names: Vec<String> = {
        let d = s.doc()?;
        let mut names: Vec<String> = Vec::new();
        for h in &hs {
            if let Some(e) = d.entity(*h)
                && let EntityKind::Insert(ins) = &e.kind
                && !names.iter().any(|x| x.eq_ignore_ascii_case(&ins.block))
            {
                names.push(ins.block.clone());
            }
        }
        names
    };
    if names.is_empty() {
        return Err(bad(cmd, "기준이 될 블록을 먼저 선택하세요."));
    }
    let space = s.space();
    let selected: Vec<Handle> = {
        let d = s.doc()?;
        d.space(&space)
            .map(|st| {
                st.iter()
                    .filter(|e| matches!(&e.kind, EntityKind::Insert(i) if names.iter().any(|n| n.eq_ignore_ascii_case(&i.block))))
                    .map(|e| e.handle)
                    .collect()
            })
            .unwrap_or_default()
    };
    if selected.is_empty() {
        return Err(bad(cmd, "같은 블록 참조를 현재 공간에서 찾지 못했습니다."));
    }
    s.set_selection(selected.clone());
    Ok(json!({
        "blocks": names,
        "selected": selected.len(),
        "handles": selected.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("같은 블록({}) 참조 {}개를 선택했습니다.", names.join(", "), selected.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKBLKREP — replace every reference of one block by another
// ---------------------------------------------------------------------------------------------

fn run_ckblkrep(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckblkrep";
    let to_raw = str_param(p, "to")
        .or_else(|| str_param(p, "with"))
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .ok_or_else(|| bad(cmd, "바꿀 대상 블록명(`to`)을 주세요."))?
        .to_string();
    let hs = targets(s, p)?;
    let (to_name, to_tags): (String, HashSet<String>) = {
        let d = s.doc()?;
        let b = d.block(&to_raw).ok_or_else(|| bad(cmd, format!("바꿀 블록 `{to_raw}`이(가) 도면에 없습니다.")))?;
        let tags: HashSet<String> =
            b.entities.iter().filter_map(|e| if let EntityKind::AttDef(a) = &e.kind { Some(a.tag.to_ascii_uppercase()) } else { None }).collect();
        (b.name.clone(), tags)
    };
    let from: Vec<String> = match str_param(p, "from").map(str::trim).filter(|x| !x.is_empty()) {
        Some(f) => {
            let d = s.doc()?;
            let b = d.block(f).ok_or_else(|| bad(cmd, format!("원본 블록 `{f}`이(가) 도면에 없습니다.")))?;
            vec![b.name.clone()]
        }
        None => {
            let d = s.doc()?;
            let mut v: Vec<String> = Vec::new();
            for h in &hs {
                if let Some(e) = d.entity(*h)
                    && let EntityKind::Insert(i) = &e.kind
                    && !v.iter().any(|x| x.eq_ignore_ascii_case(&i.block))
                {
                    v.push(i.block.clone());
                }
            }
            if v.is_empty() {
                return Err(bad(cmd, "원본 블록명(`from`)을 주거나, 바꿀 블록을 선택하세요."));
            }
            v
        }
    };
    if from.iter().any(|f| f.eq_ignore_ascii_case(&to_name)) {
        return Err(bad(cmd, "원본 블록과 바꿀 블록이 같습니다."));
    }
    let space = s.space();
    let handles: Vec<Handle> = {
        let d = s.doc()?;
        d.space(&space)
            .map(|st| {
                st.iter()
                    .filter(|e| matches!(&e.kind, EntityKind::Insert(i) if from.iter().any(|f| f.eq_ignore_ascii_case(&i.block))))
                    .map(|e| e.handle)
                    .collect()
            })
            .unwrap_or_default()
    };
    if handles.is_empty() {
        return Err(bad(cmd, format!("바꿀 `{}` 블록 참조가 현재 공간에 없습니다.", from.join(", "))));
    }
    let d = s.doc_mut()?;
    for h in &handles {
        d.modify_entity(*h, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.block = to_name.clone();
                // Keep only the attributes the replacement block defines.
                i.attribs.retain(|a| to_tags.contains(&a.tag.to_ascii_uppercase()));
            }
        })?;
    }
    Ok(json!({
        "replaced": handles.len(),
        "from": from.clone(),
        "to": to_name.clone(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("블록 참조 {}개를 `{}`에서 `{to_name}`(으)로 바꿨습니다 (위치·회전·축척 유지).", handles.len(), from.join(", ")),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKTBLCSV — a Table or texts laid out as a table → CSV
// ---------------------------------------------------------------------------------------------

fn run_cktblcsv(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cktblcsv";
    let hs = targets(s, p)?;
    let table: Option<(Handle, Vec<Vec<String>>)> = {
        let d = s.doc()?;
        hs.iter().find_map(|h| match d.entity(*h).map(|e| &e.kind) {
            Some(EntityKind::Table(t)) => Some((*h, t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())),
            _ => None,
        })
    };
    let (rows, source): (Vec<Vec<String>>, &str) = if let Some((_, rows)) = table {
        (rows, "table")
    } else {
        let mut items: Vec<(f64, f64, String, f64)> = {
            let d = s.doc()?;
            hs.iter()
                .filter_map(|h| {
                    let e = d.entity(*h)?;
                    let plain = plain_of(&e.kind)?;
                    let a = text_anchor(&e.kind)?;
                    let hh = text_height(&e.kind).unwrap_or(0.0);
                    Some((a.x, a.y, plain.replace('\n', " "), hh))
                })
                .collect()
        };
        if items.is_empty() {
            return Err(bad(cmd, "표(Table) 또는 글자(TEXT/MTEXT)를 선택하세요."));
        }
        let max_h = items.iter().map(|i| i.3).filter(|h| h.is_finite()).fold(0.0f64, f64::max);
        let tol = tolerance_param(cmd, p, (max_h * 0.5).max(1e-6))?;
        // Rows from the top down: texts whose Y is within the tolerance of the row's first text.
        items.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.total_cmp(&b.0)));
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut row_y = f64::NAN;
        let mut cur: Vec<(f64, String)> = Vec::new();
        for (x, y, text, _) in items {
            if cur.is_empty() || (y - row_y).abs() <= tol {
                if cur.is_empty() {
                    row_y = y;
                }
                cur.push((x, text));
            } else {
                cur.sort_by(|a, b| a.0.total_cmp(&b.0));
                rows.push(std::mem::take(&mut cur).into_iter().map(|c| c.1).collect());
                row_y = y;
                cur.push((x, text));
            }
        }
        if !cur.is_empty() {
            cur.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows.push(cur.into_iter().map(|c| c.1).collect());
        }
        (rows, "text")
    };
    if rows.is_empty() {
        return Err(bad(cmd, "내보낼 표 내용이 없습니다."));
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let csv: String = rows.iter().map(|r| r.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\n");
    let label = if source == "table" { "표" } else { "글자" };
    let message = format!("{label}에서 {}행 {cols}열을 읽어 CSV로 만들었습니다.", rows.len());
    Ok(json!({
        "source": source,
        "rows": rows.len(),
        "cols": cols,
        "csv": csv,
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKDWGNO — drawing numbers in reading order (text at each centre, or an attribute)
// ---------------------------------------------------------------------------------------------

/// Group indices of `items` (sorted by Y descending) into rows whose Y is within `tol` of the
/// row's first item.
fn y_rows(items: &[(usize, Vec2)], tol: f64) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut row_y = f64::NAN;
    for (i, c) in items {
        if out.is_empty() || (c.y - row_y).abs() > tol {
            out.push(Vec::new());
            row_y = c.y;
        }
        out.last_mut().unwrap().push(*i);
    }
    out
}

fn run_ckdwgno(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckdwgno";
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "도번을 매길 도곽(닫힌 사각형)이나 블록 참조를 선택하세요."));
    }
    let prefix = str_param(p, "prefix").unwrap_or("DWG-").to_string();
    if prefix.chars().count() > 24 {
        return Err(bad(cmd, "`prefix`는 24자 이하로 주세요."));
    }
    let start = f64_or(p, "start", 1.0);
    let step = f64_or(p, "step", 1.0);
    if !start.is_finite() || !step.is_finite() {
        return Err(bad(cmd, "`start`와 `step`은 유한한 숫자여야 합니다."));
    }
    let pad = match p.get("pad") {
        None | Some(Value::Null) => 3,
        Some(v) => v.as_u64().filter(|n| *n <= 12).ok_or_else(|| bad(cmd, "`pad`는 0~12 정수여야 합니다."))? as u32,
    };
    let order = str_param(p, "order").unwrap_or("rows").trim().to_ascii_lowercase();
    let by_cols = match order.as_str() {
        "rows" | "row" | "yx" | "top" | "reading" | "" => false,
        "cols" | "col" | "xy" | "left" => true,
        other => return Err(bad(cmd, format!("알 수 없는 `order` `{other}` (rows: 위→아래 줄, cols: 좌→우 칸)"))),
    };
    let tag = str_param(p, "tag").map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
    let height = num(p, "height").filter(|h| *h > 0.0 && *h <= 1e6).unwrap_or(2.5);
    let style = text_style(s)?;
    // (handle, centre, bounds, is block reference) of every candidate in the selection.
    let cand: Vec<(Handle, Vec2, Bounds2, bool)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let b = entity_bounds(d, e, 0);
                let c = b.center();
                (c.is_finite() && b.width().is_finite() && b.height().is_finite()).then_some((*h, c, b, matches!(&e.kind, EntityKind::Insert(_))))
            })
            .collect()
    };
    if cand.is_empty() {
        return Err(bad(cmd, "도번을 매길 객체가 없습니다."));
    }
    let mut hsizes: Vec<f64> = cand.iter().map(|c| c.2.height()).filter(|h| *h > 0.0).collect();
    hsizes.sort_by(|a, b| a.total_cmp(b));
    let med_h = if hsizes.is_empty() { 1.0 } else { hsizes[hsizes.len() / 2] };
    let tol = tolerance_param(cmd, p, (med_h * 0.5).max(1e-6))?;
    // Ordered indices: reading order (rows top → bottom, left → right in a row) or columns.
    let ordered: Vec<usize> = if by_cols {
        let mut items: Vec<(usize, Vec2)> = (0..cand.len()).map(|i| (i, cand[i].1)).collect();
        items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then_with(|| b.1.y.total_cmp(&a.1.y)));
        let mut out = Vec::with_capacity(items.len());
        let mut cols: Vec<Vec<usize>> = Vec::new();
        let mut col_x = f64::NAN;
        for (i, c) in &items {
            if cols.is_empty() || (c.x - col_x).abs() > tol {
                cols.push(Vec::new());
                col_x = c.x;
            }
            cols.last_mut().unwrap().push(*i);
        }
        for mut col in cols {
            col.sort_by(|&a, &b| cand[b].1.y.total_cmp(&cand[a].1.y));
            out.extend(col);
        }
        out
    } else {
        let mut items: Vec<(usize, Vec2)> = (0..cand.len()).map(|i| (i, cand[i].1)).collect();
        items.sort_by(|a, b| b.1.y.total_cmp(&a.1.y).then_with(|| a.1.x.total_cmp(&b.1.x)));
        let mut out = Vec::with_capacity(items.len());
        for mut row in y_rows(&items, tol) {
            row.sort_by(|&a, &b| cand[a].1.x.total_cmp(&cand[b].1.x));
            out.extend(row);
        }
        out
    };
    let mut created = 0usize;
    let mut updated = 0usize;
    let mut missing = 0usize;
    let mut codes: Vec<String> = Vec::with_capacity(ordered.len());
    let mut handles: Vec<Handle> = Vec::new();
    for (pos, &i) in ordered.iter().enumerate() {
        let code = format!("{prefix}{}", format_padded_number(start + step * pos as f64, pad));
        codes.push(code.clone());
        let (h, center, _, is_insert) = cand[i];
        if let Some(tag) = &tag
            && is_insert
        {
            let mut found = false;
            {
                let d = s.doc()?;
                if let Some(e) = d.entity(h)
                    && let EntityKind::Insert(ins) = &e.kind
                {
                    found = ins.attribs.iter().any(|a| a.tag.eq_ignore_ascii_case(tag));
                }
            }
            if found {
                let d = s.doc_mut()?;
                d.modify_entity(h, |e| {
                    if let EntityKind::Insert(ins) = &mut e.kind {
                        for a in &mut ins.attribs {
                            if a.tag.eq_ignore_ascii_case(tag) {
                                a.text.value = code.clone();
                            }
                        }
                    }
                })?;
                updated += 1;
                handles.push(h);
            } else {
                missing += 1;
            }
            continue;
        }
        let kind = centred_text(s, &style, center, &code, height, 0.0);
        handles.push(s.add_entity(kind)?);
        created += 1;
    }
    let mut message = format!(
        "도번 {}개를 매겼습니다 ({} ~ {}).",
        codes.len(),
        codes.first().map(String::as_str).unwrap_or(""),
        codes.last().map(String::as_str).unwrap_or("")
    );
    if updated > 0 {
        message.push_str(&format!(" 속성 태그 `{}` 갱신 {updated}개.", tag.as_deref().unwrap_or("")));
    }
    if created > 0 {
        message.push_str(&format!(" 글자 생성 {created}개."));
    }
    if missing > 0 {
        message.push_str(&format!(" 지정 속성 태그가 없는 블록 {missing}개는 건너뛰었습니다."));
    }
    Ok(json!({
        "numbered": codes.len(),
        "created": created,
        "updated": updated,
        "missing": missing,
        "codes": codes,
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKREVDIFF — compare two areas and draw revision clouds around what changed
// ---------------------------------------------------------------------------------------------

fn quant(v: f64, tol: f64) -> i64 {
    if !v.is_finite() {
        return i64::MIN;
    }
    (v / tol).round() as i64
}

fn qpoint(p: Vec2, shift: Vec2, tol: f64) -> String {
    format!("{},{}", quant(p.x - shift.x, tol), quant(p.y - shift.y, tol))
}

/// A geometry signature of one primitive, in area-1 coordinates, rounded to `tol`.
fn prim_sig(pr: &Prim, shift: Vec2, tol: f64) -> String {
    match pr {
        Prim::Seg(seg) => match seg {
            Segment::Line(l) => format!("L:{}:{}", qpoint(l.a, shift, tol), qpoint(l.b, shift, tol)),
            Segment::Arc { arc, .. } => {
                format!("A:{}:{}:{}:{}", qpoint(arc.center, shift, tol), quant(arc.radius, tol), quant(arc.start, tol), quant(arc.end, tol))
            }
        },
        Prim::Circle(c) => format!("C:{}:{}", qpoint(c.center, shift, tol), quant(c.radius, tol)),
        Prim::Ellipse(e) => format!(
            "E:{}:{}:{}:{}:{}",
            qpoint(e.center, shift, tol),
            quant(e.major.x, tol),
            quant(e.major.y, tol),
            quant(e.ratio, tol),
            quant(e.start, tol)
        ),
        Prim::Spline(sp) => format!("S:{}", sp.control.iter().map(|p| qpoint(*p, shift, tol)).collect::<Vec<_>>().join(";")),
        Prim::Point(p) => format!("P:{}", qpoint(*p, shift, tol)),
        Prim::Infinite { base, dir, ray } => format!("I:{}:{}:{}", if *ray { "r" } else { "x" }, qpoint(*base, shift, tol), qpoint(*dir, shift, tol)),
        Prim::Fill(pts) => format!("F:{}", pts.iter().map(|p| qpoint(*p, shift, tol)).collect::<Vec<_>>().join(";")),
    }
}

/// A comparable signature of an object within `tol`, its geometry moved by `-shift` into the
/// first area's coordinates.
fn entity_sig(e: &Entity, shift: Vec2, tol: f64) -> String {
    let mut head: Vec<String> = Vec::new();
    match &e.kind {
        EntityKind::Text(t) => head.push(format!("txt={};h={}", t.value.trim(), quant(t.height, tol))),
        EntityKind::MText(t) => head.push(format!("mt={}", mtext_plain(&t.contents).trim())),
        EntityKind::Insert(i) => head.push(format!("ins={}", i.block.to_ascii_lowercase())),
        _ => {}
    }
    let mut ps: Vec<String> = e.kind.prims().iter().map(|pr| prim_sig(pr, shift, tol)).collect();
    ps.sort();
    format!("{}|{}|{}", e.kind.type_name(), head.join(","), ps.join(","))
}

/// One object found in a comparison area.
struct DiffObj {
    ty: &'static str,
    sig: String,
    center: Vec2,
    bounds: Bounds2,
}

fn objects_in_area(d: &Drawing, space: &cadcraft_doc::Space, area: (Vec2, Vec2), shift: Vec2, tol: f64) -> Vec<DiffObj> {
    let mut out = Vec::new();
    let Some(store) = d.space(space) else { return out };
    for e in store.iter() {
        let b = entity_bounds(d, e, 0);
        let c = b.center();
        if !(c.is_finite() && b.min.x.is_finite() && b.max.x.is_finite()) {
            continue;
        }
        let inside = c.x >= area.0.x && c.x <= area.1.x && c.y >= area.0.y && c.y <= area.1.y;
        if !inside {
            continue;
        }
        out.push(DiffObj { ty: e.kind.type_name(), sig: entity_sig(e, shift, tol), center: c, bounds: b });
    }
    out
}

fn run_ckrevdiff(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckrevdiff";
    let tol = tolerance_param(cmd, p, 0.5)?;
    let margin = match p.get("margin") {
        None | Some(Value::Null) => 1.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e6).ok_or_else(|| bad(cmd, "`margin`은 0 이상의 숫자여야 합니다."))?,
    };
    let arc_param = match p.get("arcLength") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| bad(cmd, "`arcLength`는 0보다 큰 숫자여야 합니다."))?),
    };
    let area1 = rect_param(p, "area1")?;
    let area2 = rect_param(p, "area2")?;
    let offset = point_param(p, "offset");
    let (a1, a2) = match (area1, area2, offset) {
        (Some(a1), Some(a2), _) => (a1, a2),
        (Some(a1), None, Some(off)) => (a1, (a1.0 + off, a1.1 + off)),
        (None, Some(a2), Some(off)) => ((a2.0 - off, a2.1 - off), a2),
        (Some(_), None, None) => return Err(bad(cmd, "두 번째 비교 영역(`area2`)이나 오프셋(`offset`)을 주세요.")),
        _ => return Err(bad(cmd, "비교할 두 영역(`area1`, `area2`) 또는 영역과 오프셋(`area1`+`offset`)을 주세요.")),
    };
    let shift = a2.0 - a1.0;
    let space = s.space();
    let (old, new) = {
        let d = s.doc()?;
        (objects_in_area(d, &space, a1, Vec2::ZERO, tol), objects_in_area(d, &space, a2, shift, tol))
    };
    // 1) identical geometry (within the tolerance) matched one to one.
    let mut by_sig: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, o) in old.iter().enumerate() {
        by_sig.entry(o.sig.clone()).or_default().push(i);
    }
    let mut old_used = vec![false; old.len()];
    let mut new_used = vec![false; new.len()];
    for (j, n) in new.iter().enumerate() {
        if let Some(list) = by_sig.get_mut(&n.sig)
            && let Some(pos) = list.iter().position(|&i| !old_used[i])
        {
            let i = list.remove(pos);
            old_used[i] = true;
            new_used[j] = true;
        }
    }
    // 2) the leftover objects: the same kind close together is a change, the rest are removed or
    //    added.
    let mut deleted: Vec<usize> = Vec::new();
    let mut changed_pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..old.len() {
        if old_used[i] {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for j in 0..new.len() {
            if new_used[j] || new[j].ty != old[i].ty {
                continue;
            }
            let c_new = new[j].center - shift;
            let dist = c_new.dist(old[i].center);
            if dist <= tol * 2.0 && best.is_none_or(|(_, d)| dist < d) {
                best = Some((j, dist));
            }
        }
        match best {
            Some((j, _)) => {
                new_used[j] = true;
                changed_pairs.push((i, j));
            }
            None => deleted.push(i),
        }
    }
    let added: Vec<usize> = (0..new.len()).filter(|j| !new_used[*j]).collect();
    // Draw a revision cloud around every difference.
    let mut handles: Vec<Handle> = Vec::new();
    let add_cloud = |s: &mut Session, b: Bounds2, handles: &mut Vec<Handle>| -> Result<()> {
        let b = b.expand(margin);
        if !(b.width().is_finite() && b.height().is_finite() && b.width() > 0.0 && b.height() > 0.0) {
            return Ok(());
        }
        let perim = 2.0 * (b.width() + b.height());
        let arc_len = arc_param.unwrap_or((perim / 12.0).max(1e-6));
        let pts: Vec<Vec2> = b.corners().into_iter().collect();
        if let Some(vs) = crate::cmd::draw2::cloud_vertices(&pts, arc_len, true, false) {
            handles.push(s.add_entity(helpers::lwpoly(vs, true))?);
        }
        Ok(())
    };
    for &i in &deleted {
        add_cloud(s, old[i].bounds, &mut handles)?;
    }
    for &j in &added {
        add_cloud(s, new[j].bounds, &mut handles)?;
    }
    for (_, j) in &changed_pairs {
        add_cloud(s, new[*j].bounds, &mut handles)?;
    }
    let (added_n, deleted_n, changed_n) = (added.len(), deleted.len(), changed_pairs.len());
    let message = if added_n + deleted_n + changed_n == 0 {
        "두 영역의 도형이 허용 오차 안에서 같습니다 (변경점 없음).".to_string()
    } else {
        format!("변경점: 추가 {added_n} · 삭제 {deleted_n} · 변경 {changed_n} → 구름 폴리선 {}개를 그렸습니다.", handles.len())
    };
    Ok(json!({
        "added": added_n,
        "deleted": deleted_n,
        "changed": changed_n,
        "clouds": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKSPLIT — save the objects inside each selected frame as its own DXF file
// ---------------------------------------------------------------------------------------------

fn run_cksplit(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cksplit";
    let dir = str_param(p, "dir")
        .or_else(|| str_param(p, "folder"))
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .ok_or_else(|| bad(cmd, "저장할 폴더(`dir`)를 지정하세요. 예: {\"dir\": \"C:/도면/분할\"}"))?;
    let prefix = str_param(p, "prefix").map(str::trim).filter(|x| !x.is_empty()).unwrap_or("dwg").to_string();
    if prefix.chars().count() > 60
        || prefix.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        || prefix.contains("..")
    {
        return Err(bad(cmd, "파일 이름 접두사(`prefix`)에 경로 문자나 사용할 수 없는 기호가 있습니다."));
    }
    let tol = match p.get("tolerance") {
        None | Some(Value::Null) => 0.01,
        Some(v) => {
            v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e6).ok_or_else(|| bad(cmd, "`tolerance`는 0 이상의 숫자여야 합니다."))?
        }
    };
    let hs = targets(s, p)?;
    // Closed rectangles/frames among the selection, in reading order (top rows first).
    let mut frames: Vec<(Handle, Bounds2)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                match &e.kind {
                    EntityKind::LwPolyline(pl) if pl.closed && pl.vertices.len() >= 3 => {
                        let b = entity_bounds(d, e, 0);
                        (b.width().is_finite() && b.height().is_finite() && b.width() > 0.0 && b.height() > 0.0).then_some((*h, b))
                    }
                    _ => None,
                }
            })
            .collect()
    };
    if frames.is_empty() {
        return Err(bad(cmd, "분할 기준이 될 닫힌 사각형(도곽)을 선택하세요."));
    }
    frames.sort_by(|a, b| {
        let (ca, cb) = (a.1.center(), b.1.center());
        cb.y.total_cmp(&ca.y).then_with(|| ca.x.total_cmp(&cb.x))
    });
    let frame_handles: HashSet<Handle> = frames.iter().map(|f| f.0).collect();
    // The objects inside each frame (bounds fully inside, within the tolerance).
    let (plans, drawing) = {
        let d = s.doc()?;
        let space = s.space();
        let store = d.space(&space);
        let mut plans: Vec<(usize, Vec<Entity>)> = Vec::new();
        for (i, (_, b)) in frames.iter().enumerate() {
            let grown = b.expand(tol);
            let inside: Vec<Entity> = store
                .map(|st| {
                    st.iter()
                        .filter(|e| !frame_handles.contains(&e.handle) && grown.contains_box(&entity_bounds(d, e, 0)))
                        .map(|e| (**e).clone())
                        .collect()
                })
                .unwrap_or_default();
            if !inside.is_empty() {
                plans.push((i, inside));
            }
        }
        (plans, d.clone())
    };
    if plans.is_empty() {
        return Err(bad(cmd, "선택한 도곽 안쪽에 들어가는 객체가 없습니다."));
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&dir, &prefix, &plans, &drawing);
        return Err(bad(cmd, "웹에서는 폴더에 파일로 저장할 수 없습니다."));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::path::Path;
        let hooks = crate::cmd::file::io().ok_or_else(|| bad(cmd, "이 빌드에서는 파일 형식(DXF)을 쓸 수 없습니다."))?;
        let dir_path = Path::new(&dir);
        let mut files: Vec<String> = Vec::new();
        let mut counts: Vec<usize> = Vec::new();
        for (i, entities) in &plans {
            let name = format!("{prefix}_{:02}.dxf", i + 1);
            let path = dir_path.join(&name);
            let path_str = path.to_string_lossy().into_owned();
            let mut out: Drawing = drawing.clone();
            let mut store = EntityStore::new();
            for e in entities {
                store.push(e.clone());
            }
            out.model = store;
            for l in &mut out.layouts {
                l.entities = EntityStore::new();
            }
            let bytes = (hooks.write)(&out, &path_str).map_err(|e| bad(cmd, format!("{name}: {e}")))?;
            crate::file_access::check_write(&path).map_err(|e| bad(cmd, e))?;
            crate::atomic_write::write_atomic_making_folders(&path, &bytes).map_err(|e| bad(cmd, format!("{name} 저장 실패: {e}")))?;
            files.push(path_str);
            counts.push(entities.len());
        }
        let skipped = frames.len() - plans.len();
        let mut message = format!("도곽 {}개를 각각 DXF 파일로 저장했습니다 ({dir}).", files.len());
        if skipped > 0 {
            message.push_str(&format!(" 객체가 없는 도곽 {skipped}개는 건너뛰었습니다."));
        }
        Ok(json!({
            "saved": files.len(),
            "files": files,
            "counts": counts,
            "skipped": skipped,
            "message": message,
        }))
    }
}

// ---------------------------------------------------------------------------------------------
// CKLAYMERGE — move every object of the source layer(s) into the target layer
// ---------------------------------------------------------------------------------------------

fn run_cklaymerge(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cklaymerge";
    let to_raw = str_param(p, "to").map(str::trim).filter(|x| !x.is_empty()).ok_or_else(|| bad(cmd, "합칠 대상 레이어(`to`)를 주세요."))?;
    let hs = targets(s, p)?;
    let (target, cur, mut sources): (String, String, Vec<String>) = {
        let d = s.doc()?;
        let target = d
            .layer(to_raw)
            .map(|l| l.name.clone())
            .ok_or_else(|| bad(cmd, format!("대상 레이어 `{to_raw}`이(가) 없습니다. 먼저 레이어를 만드세요.")))?;
        let cur = d.header.str("CLAYER", "0").to_string();
        let named = name_list(p, "from");
        let mut sources: Vec<String> = Vec::new();
        if !named.is_empty() {
            for n in named {
                let l = d.layer(n.trim()).ok_or_else(|| bad(cmd, format!("원본 레이어 `{}`이(가) 없습니다.", n.trim())))?;
                if !sources.iter().any(|x| x.eq_ignore_ascii_case(&l.name)) {
                    sources.push(l.name.clone());
                }
            }
        } else {
            for h in &hs {
                if let Some(e) = d.entity(*h)
                    && !sources.iter().any(|x| x.eq_ignore_ascii_case(&e.common.layer))
                {
                    sources.push(e.common.layer.clone());
                }
            }
        }
        (target, cur, sources)
    };
    if sources.is_empty() {
        return Err(bad(cmd, "원본 레이어명(`from`)을 주거나, 합칠 객체를 선택하세요."));
    }
    for src in &sources {
        if src.eq_ignore_ascii_case("0") {
            return Err(bad(cmd, "레이어 `0`은 합칠 수 없습니다 (보호)."));
        }
        if src.eq_ignore_ascii_case("Defpoints") {
            return Err(bad(cmd, "`Defpoints` 레이어는 합칠 수 없습니다 (보호)."));
        }
        if src.eq_ignore_ascii_case(&cur) {
            return Err(bad(cmd, format!("현재 레이어 `{src}`은 합칠 수 없습니다 (보호). 먼저 다른 레이어를 현재로 지정하세요.")));
        }
        if src.eq_ignore_ascii_case(&target) {
            return Err(bad(cmd, "원본 레이어와 대상 레이어가 같습니다."));
        }
    }
    sources.sort();
    let spec = crate::cmd::find_command("laymrg").ok_or_else(|| EngineError::Other("laymrg command is not registered".into()))?;
    let r = (spec.run)(s, &json!({ "from": sources, "to": target }))?;
    let moved = r["moved"].as_u64().unwrap_or(0);
    Ok(json!({
        "from": sources,
        "to": target,
        "moved": moved,
        "message": format!("레이어 {}을(를) `{target}`(으)로 합쳤습니다. 객체 {moved}개를 옮기고 빈 원본 레이어를 지웠습니다.", sources.join(", ")),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKLAYCHECK — objects on layer 0 / Defpoints, and off, frozen or locked layers
// ---------------------------------------------------------------------------------------------

fn run_cklaycheck(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cklaycheck";
    let _ = cmd;
    let select = bool_or(p, "select", false);
    let space = s.space();
    let (zero, defp, off, frozen, locked, problem): (usize, usize, Vec<String>, Vec<String>, Vec<String>, Vec<Handle>) = {
        let d = s.doc()?;
        let mut zero = 0usize;
        let mut defp = 0usize;
        for e in d.model.iter().chain(d.layouts.iter().flat_map(|l| l.entities.iter())) {
            if e.common.layer == "0" {
                zero += 1;
            } else if e.common.layer.eq_ignore_ascii_case("Defpoints") {
                defp += 1;
            }
        }
        let problem: Vec<Handle> = d
            .space(&space)
            .map(|st| st.iter().filter(|e| e.common.layer == "0" || e.common.layer.eq_ignore_ascii_case("Defpoints")).map(|e| e.handle).collect())
            .unwrap_or_default();
        let off: Vec<String> = d.layers.iter().filter(|l| !l.on).map(|l| l.name.clone()).collect();
        let frozen: Vec<String> = d.layers.iter().filter(|l| l.frozen).map(|l| l.name.clone()).collect();
        let locked: Vec<String> = d.layers.iter().filter(|l| l.locked).map(|l| l.name.clone()).collect();
        (zero, defp, off, frozen, locked, problem)
    };
    let mut selected = 0usize;
    if select && !problem.is_empty() {
        selected = problem.len();
        s.set_selection(problem.clone());
    }
    let mut parts: Vec<String> = vec![format!("`0` 레이어 객체 {zero}개"), format!("`Defpoints` 레이어 객체 {defp}개")];
    let list = |label: &str, names: &[String]| -> Option<String> {
        (!names.is_empty()).then(|| format!("{label} {}개 ({})", names.len(), names.join(", ")))
    };
    parts.extend(list("꺼진 레이어", &off));
    parts.extend(list("동결 레이어", &frozen));
    parts.extend(list("잠긴 레이어", &locked));
    let clean = zero == 0 && defp == 0 && off.is_empty() && frozen.is_empty() && locked.is_empty();
    let mut message = if clean { "레이어 사용에 문제가 없습니다.".to_string() } else { parts.join(" · ") };
    if selected > 0 {
        message.push_str(&format!(" 문제 객체 {selected}개를 선택했습니다."));
    }
    Ok(json!({
        "zeroLayer": zero,
        "defpoints": defp,
        "offLayers": off,
        "frozenLayers": frozen,
        "lockedLayers": locked,
        "selected": selected,
        "handles": problem.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKDEEPPURGE — repeated purge of every unused named object
// ---------------------------------------------------------------------------------------------

fn named_counts(d: &Drawing) -> [usize; 9] {
    [
        d.blocks.len(),
        d.layers.len(),
        d.linetypes.len(),
        d.text_styles.len(),
        d.dim_styles.len(),
        d.mleader_styles.len(),
        d.mline_styles.len(),
        d.table_styles.len(),
        d.groups.len(),
    ]
}

fn run_ckdeeppurge(s: &mut Session, _p: &Value) -> Result<Value> {
    let (before, after) = {
        let d = s.doc_mut()?;
        let before = named_counts(d);
        crate::cmd::blocks::purge::purge_unused(d);
        let after = named_counts(d);
        (before, after)
    };
    let keys = ["blocks", "layers", "linetypes", "textStyles", "dimStyles", "mleaderStyles", "mlineStyles", "tableStyles", "groups"];
    let labels = ["블록", "레이어", "선종류", "문자 스타일", "치수 스타일", "다중지시선 스타일", "다중선 스타일", "표 스타일", "그룹"];
    let mut removed = serde_json::Map::new();
    let mut parts: Vec<String> = Vec::new();
    let mut total = 0usize;
    for i in 0..keys.len() {
        let n = before[i].saturating_sub(after[i]);
        removed.insert(keys[i].into(), json!(n));
        if n > 0 {
            parts.push(format!("{} {n}개", labels[i]));
            total += n;
        }
    }
    let message = if total == 0 {
        "정리할 미사용 블록·레이어·스타일이 없습니다. 이미 깔끔합니다.".to_string()
    } else {
        format!("깔끔 정리 완료: 총 {total}개 제거 ({}).", parts.join(" · "))
    };
    Ok(json!({
        "before": before.iter().map(|n| json!(n)).collect::<Vec<_>>(),
        "after": after.iter().map(|n| json!(n)).collect::<Vec<_>>(),
        "removed": removed,
        "total": total,
        "message": message,
    }))
}
