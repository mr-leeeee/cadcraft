//! CADKOREA stage-2 tools — lines, shapes and mechanical drafting helpers (v5.20, fork
//! `feat/multiplot-v2` only).
//!
//! Every tool is an engine command registered by [`super::specs`] and shown on the window's
//! `선·도형` tab (`super::ACTIONS`). Each works on the selected objects (or an explicit `handles`
//! list), changes the drawing through the document so Undo and Redo restore a whole step, and
//! reports what it did in `message`.

use cadcraft_doc::{Entity, EntityKind, HAlign, Handle, Lineweight, VAlign, entity_bounds};
use cadcraft_geom::{Arc as GArc, Bounds2, Line as GLine, Mat3, PolyVertex, Polyline, Segment, TAU, Vec2, norm_angle};
use serde_json::{Value, json};

use super::super::draw::make_text;
use super::super::{CommandSpec, bad, bool_or, helpers, point_param, size_param, str_param, targets};
use super::format_number;
use crate::{EngineError, Result, Session};

// ---------------------------------------------------------------------------------------------
// Small parameter helpers
// ---------------------------------------------------------------------------------------------

/// A finite number parameter, `None` when absent, null or not a finite number.
fn num(p: &Value, key: &str) -> Option<f64> {
    p.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// `decimals` 0..=10 (default `default`).
fn decimals_param(cmd: &str, p: &Value, default: usize) -> Result<usize> {
    match p.get("decimals") {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_u64().filter(|n| *n <= 10).map(|n| n as usize).ok_or_else(|| bad(cmd, "`decimals`는 0~10 정수여야 합니다.")),
    }
}

/// `tolerance` (distance, 0 or more; default `default`), never below 1e-12 so a zero tolerance
/// still matches coincident points.
fn tolerance_param(cmd: &str, p: &Value, default: f64) -> Result<f64> {
    match p.get("tolerance") {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e9)
            .map(|x| x.max(1e-12))
            .ok_or_else(|| bad(cmd, "`tolerance`는 0 이상의 숫자여야 합니다.")),
    }
}

/// A text height parameter: the given positive height, else `fallback` (the largest selected
/// text height) when it is above zero, else 2.5.
fn label_height(p: &Value, fallback: f64) -> f64 {
    num(p, "height").filter(|h| *h > 0.0 && *h <= 1e6).unwrap_or(if fallback > 0.0 { fallback } else { 2.5 })
}

/// The drawing's current text style name.
fn text_style(s: &Session) -> Result<String> {
    Ok(s.doc()?.header.str("TEXTSTYLE", "Standard").to_string())
}

/// A text placed at `at` with `rotation`, centred on the point (`Middle` / `Center`).
fn centred_text(s: &Session, style: &str, at: Vec2, value: &str, height: f64, rotation: f64) -> EntityKind {
    make_text(s, style, at, value, height, rotation, (HAlign::Center, VAlign::Middle))
}

/// Put `pieces` in place of object `h`, as BREAK and TRIM leave them: the first piece takes over
/// the object's handle and properties, the others are new objects with the same properties at the
/// end of the object's space. Returns the pieces' handles.
fn replace_object(s: &mut Session, h: Handle, pieces: Vec<EntityKind>) -> Result<Vec<Handle>> {
    let d = s.doc_mut()?;
    let (Some(space), Some(old)) = (d.space_of(h), d.entity(h).cloned()) else {
        return Err(EngineError::Other("no such object".into()));
    };
    let mut it = pieces.into_iter();
    let Some(first) = it.next() else { return Ok(Vec::new()) };
    d.modify_entity(h, |e| e.kind = first)?;
    let mut out = vec![h];
    for kind in it {
        let handle = d.new_handle();
        if let Some(st) = d.space_mut(&space) {
            st.push(Entity { handle, common: old.common.clone(), kind });
            out.push(handle);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Command specs
// ---------------------------------------------------------------------------------------------

/// The CADKOREA stage-2 commands (`선·도형` tab).
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("cklen", "Line Length Sum", run_cklen).params(
            "{handles? (default: selection), placeText?: bool (default false; also place the result as a TEXT), at?: [x, y] (default just below the selection), height?: number (default 2.5), decimals?: integer 0..10 (default 4)} → {count, total, average, skipped, placedHandle, message}: total, count and average length of the selected lines, arcs, circles and polylines",
        ),
        CommandSpec::new("ckflat", "Flatten to Z = 0", run_ckflat).params(
            "{handles? (default: selection), all?: bool (default false; the whole current space when nothing is selected)} → {flattened, changed, skipped, message}: sets the Z of lines, points, circles, arcs, ellipses, polylines, text, mtext, solids, leaders and block references to 0",
        ),
        CommandSpec::new("ckrad", "Circle Radius", run_ckrad)
            .params("{handles? (default: selection), radius: number > 0} → {updated, skipped, radius, message}: gives every selected circle the same radius"),
        CommandSpec::new("cklwidth", "Line Width & Weight", run_cklwidth).params(
            "{handles? (default: selection), width?: number >= 0 (uniform width of selected LWPOLYLINEs), lineweight?: number 0..2.11 (mm) | \"bylayer\" | \"byblock\" | \"default\"} → {polylines, lineweights, skipped, message}: changes the polyline width and/or the lineweight of the selected objects",
        ),
        CommandSpec::new("ckjoin", "Join Broken Lines", run_ckjoin).params(
            "{handles? (default: selection), tolerance?: number >= 0 (default 0.001; endpoints within this distance join)} → {joined, chains, closed, handles, message}: joins lines and open polylines whose endpoints meet into open or closed LWPOLYLINEs (directions are reversed as needed)",
        ),
        CommandSpec::new("ckslope", "Draw Slope Line", run_ckslope).params(
            "{base?: [x, y] (default [0, 0]), ratio?: \"horizontal:vertical\" (default \"1:1\"), length: number > 0 (horizontal distance), dir?: ur|ul|lr|ll (default ur; up-right, up-left, down-right, down-left)} → {handle, start, end, length, angle, message}: draws a line with the given slope",
        ),
        CommandSpec::new("ckbbox", "Bounding Box", run_ckbbox).params(
            "{handles? (default: selection), margin?: number >= 0 (default 0)} → {handle, min, max, width, height, message}: draws one closed rectangular LWPOLYLINE around everything selected and reports width × height",
        ),
        CommandSpec::new("ckdoffset", "Double Offset", run_ckdoffset).params(
            "{handles? (default: selection), distance: number > 0, delete?: bool (default false; erase the originals)} → {copies, skipped, handles, message}: offsets lines, circles, arcs and polylines to both sides at once",
        ),
        CommandSpec::new("ckchain", "Chain Selection", run_ckchain)
            .params("{handles? (default: selection), tolerance?: number >= 0 (default 0.001)} → {selected, added, handles, message}: selects every line and polyline in the same space whose endpoints connect to the selection"),
        CommandSpec::new("ckpbrk", "Break at Intersections", run_ckpbrk).params(
            "{handles? (default: selection)} → {split, pieces, handles, message}: splits the selected lines and polylines at every intersection between them",
        ),
        CommandSpec::new("ckmidlen", "Length at Midpoint", run_ckmidlen).params(
            "{handles? (default: selection), height?: number > 0 (default 2.5), decimals?: integer 0..10 (default 2), offset?: number (perpendicular offset from the segment, default 0)} → {texts, handles, message}: writes the length of every line or polyline segment as a TEXT at its midpoint, turned to the segment",
        ),
        CommandSpec::new("ckxy", "Show Coordinates", run_ckxy).params(
            "{handles? (default: selection: points, circle and arc centres), at?: [x, y] (an explicit coordinate), height?: number > 0 (default 2.5), decimals?: integer 0..10 (default 2), offset?: [dx, dy]} → {labels, handles, message}: places an `X=…, Y=…` TEXT label at each selected point, circle centre or the given coordinate",
        ),
        CommandSpec::new("ckholetable", "Hole Coordinate Auto Table", run_ckholetable).params(
            "{handles? (default: selection), sort?: xy|yx (default xy: X then Y; yx: Y then X), prefix?: string (default H), decimals?: integer 0..10 (default 2), draw?: bool (default true: draw the table on the drawing), at?: [x, y] (table top-left; default right of the selection), height?: number > 0 (default 2.5)} → {count, rows: [{label, diameter, x, y}], csv, drawn, handles, message}: numbered hole table (H1, H2 …) of the selected circles with diameter and X, Y, drawn as lines and texts and returned as CSV text",
        ),
        CommandSpec::new("ckshadow", "Shadow Box", run_ckshadow).params(
            "{handles? (default: selection: closed rectangles and polylines), offset?: number >= 0 (default 2), dx?: number (default +offset), dy?: number (default -offset)} → {shadows, handles, message}: draws a shifted copy of each closed polyline behind it (down-right by default)",
        ),
        CommandSpec::new("ckarclen", "Arc Length & Copy", run_ckarclen).params(
            "{handles? (default: selection, one or more arcs plus the objects to copy), count?: integer 0..1000 (equal copies along the arc), spacing?: number > 0 (distance along the arc between copies), decimals?: integer 0..10 (default 4)} → {arcs: [{handle, radius, length, angle, chord}], length, angle, radius, chord, copies, handles, message}: length, angle, radius and chord of each selected arc, and even copies rotated along the first arc",
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// CKLEN — total length of lines, arcs, circles and polylines
// ---------------------------------------------------------------------------------------------

/// The length of a line, circle, arc or polyline; `None` for any other kind.
fn curve_length(k: &EntityKind) -> Option<f64> {
    match k {
        EntityKind::Line(l) => {
            let (dx, dy, dz) = (l.b.x - l.a.x, l.b.y - l.a.y, l.b.z - l.a.z);
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            len.is_finite().then_some(len)
        }
        EntityKind::Circle(c) => Some(TAU * c.radius),
        EntityKind::Arc(a) => Some(GArc::new(a.center.xy(), a.radius, a.start, a.end).len()),
        EntityKind::LwPolyline(p) => Some(Polyline { vertices: p.vertices.clone(), closed: p.closed }.len()),
        _ => None,
    }
}

fn run_cklen(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cklen";
    let decimals = decimals_param(cmd, p, 4)?;
    let hs = targets(s, p)?;
    let (lengths, max_h, bounds, style, skipped) = {
        let d = s.doc()?;
        let mut lengths: Vec<f64> = Vec::new();
        let mut max_h = 0.0f64;
        let mut bounds = Bounds2::EMPTY;
        let mut skipped = 0usize;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            match curve_length(&e.kind).filter(|l| l.is_finite()) {
                Some(l) => {
                    lengths.push(l);
                    bounds = bounds.union(&entity_bounds(d, e, 0));
                    if let Some(hh) = super::text_height(&e.kind)
                        && hh.is_finite()
                    {
                        max_h = max_h.max(hh);
                    }
                }
                None => skipped += 1,
            }
        }
        (lengths, max_h, bounds, d.header.str("TEXTSTYLE", "Standard").to_string(), skipped)
    };
    if lengths.is_empty() {
        return Err(bad(cmd, "길이를 잴 선·호·원·폴리선을 선택하세요."));
    }
    let count = lengths.len();
    let total: f64 = lengths.iter().sum();
    let average = total / count as f64;
    let place = bool_or(p, "placeText", false) || bool_or(p, "place", false);
    let height = num(p, "height").filter(|h| *h > 0.0 && *h <= 1e6).unwrap_or(if max_h > 0.0 { max_h } else { 2.5 });
    let mut placed: Option<Handle> = None;
    if place {
        let at = point_param(p, "at").unwrap_or_else(|| {
            if bounds.is_empty() || !bounds.min.x.is_finite() { Vec2::ZERO } else { Vec2::new(bounds.min.x, bounds.min.y - height * 2.0) }
        });
        let text = format!("총 길이 {} · 개수 {} · 평균 {}", format_number(total, decimals), count, format_number(average, decimals));
        let kind = make_text(s, &style, at, &text, height, 0.0, (HAlign::Left, VAlign::Baseline));
        placed = Some(s.add_entity(kind)?);
    }
    let message = if skipped > 0 {
        format!(
            "객체 {count}개의 총 길이 {} · 평균 {} (길이를 잴 수 없는 객체 {skipped}개 건너뜀)",
            format_number(total, decimals),
            format_number(average, decimals)
        )
    } else {
        format!("객체 {count}개의 총 길이 {} · 평균 {}", format_number(total, decimals), format_number(average, decimals))
    };
    Ok(json!({
        "count": count,
        "total": total,
        "average": average,
        "skipped": skipped,
        "placedHandle": placed.map(|h| h.hex()),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKFLAT — flatten Z to 0
// ---------------------------------------------------------------------------------------------

/// Put the kind's Z heights at 0. `Some(changed)` for a kind this handles, `None` for others.
fn flatten_kind(k: &mut EntityKind) -> Option<bool> {
    let zero = |p: &mut cadcraft_geom::Vec3| {
        let was = p.z != 0.0;
        p.z = 0.0;
        was
    };
    let changed = match k {
        EntityKind::Line(l) => zero(&mut l.a) | zero(&mut l.b),
        EntityKind::Point(pt) => zero(&mut pt.p),
        EntityKind::Circle(c) => zero(&mut c.center),
        EntityKind::Arc(a) => zero(&mut a.center),
        EntityKind::Ellipse(e) => zero(&mut e.center) | zero(&mut e.major),
        EntityKind::LwPolyline(pl) => {
            let was = pl.elevation != 0.0;
            pl.elevation = 0.0;
            was
        }
        EntityKind::Polyline3d(pl) => {
            let mut was = false;
            for pt in &mut pl.points {
                was |= zero(pt);
            }
            was
        }
        EntityKind::Solid(s) | EntityKind::Trace(s) => {
            let mut was = false;
            for c in &mut s.corners {
                was |= zero(c);
            }
            was
        }
        EntityKind::Face3d(f) => {
            let mut was = false;
            for c in &mut f.corners {
                was |= zero(c);
            }
            was
        }
        EntityKind::Text(t) => {
            let mut was = zero(&mut t.insert);
            if let Some(a) = &mut t.align_pt {
                was |= zero(a);
            }
            was
        }
        EntityKind::MText(t) => zero(&mut t.insert),
        EntityKind::Insert(ins) => zero(&mut ins.insert),
        EntityKind::Leader(l) => {
            let mut was = false;
            for pt in &mut l.vertices {
                was |= zero(pt);
            }
            was
        }
        _ => return None,
    };
    Some(changed)
}

fn run_ckflat(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckflat";
    let explicit = p.get("handles").is_some_and(|v| !v.is_null());
    let hs = targets(s, p)?;
    let all = bool_or(p, "all", false) || (hs.is_empty() && !explicit);
    if hs.is_empty() && !all {
        return Err(bad(cmd, "높이를 0으로 맞출 객체를 선택하거나 `all: true`로 전체 도면을 지정하세요."));
    }
    let list: Vec<Handle> = if all && hs.is_empty() {
        let space = s.space();
        s.doc()?.space(&space).map(|st| st.handles()).unwrap_or_default()
    } else {
        hs
    };
    if list.is_empty() {
        return Err(bad(cmd, "높이를 0으로 맞출 객체가 없습니다."));
    }
    let mut flattened = 0usize;
    let mut changed = 0usize;
    let mut skipped = 0usize;
    {
        let d = s.doc_mut()?;
        for h in &list {
            let Some(kind) = d.entity(*h).map(|e| e.kind.clone()) else { continue };
            let mut probe = kind.clone();
            match flatten_kind(&mut probe) {
                None => {
                    skipped += 1;
                    continue;
                }
                Some(was) => {
                    flattened += 1;
                    if was {
                        d.modify_entity(*h, |e| {
                            flatten_kind(&mut e.kind);
                        })?;
                        changed += 1;
                    }
                }
            }
        }
    }
    if flattened == 0 {
        return Err(bad(cmd, "높이를 0으로 맞출 수 있는 객체(선·원·호·폴리선·글자 등)가 없습니다."));
    }
    let message = if changed == 0 {
        format!("이미 모든 객체의 높이가 0입니다 (객체 {flattened}개 확인).")
    } else if skipped > 0 {
        format!("객체 {flattened}개의 높이를 0으로 맞췄습니다 (바뀜 {changed}개 · 건너뜀 {skipped}개).")
    } else {
        format!("객체 {flattened}개의 높이를 0으로 맞췄습니다 (바뀜 {changed}개).")
    };
    Ok(json!({ "flattened": flattened, "changed": changed, "skipped": skipped, "message": message }))
}

// ---------------------------------------------------------------------------------------------
// CKRAD — one radius for every selected circle
// ---------------------------------------------------------------------------------------------

fn run_ckrad(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckrad";
    let radius = size_param(cmd, p, "radius", false)?.ok_or_else(|| bad(cmd, "`radius`(반지름)을 주세요."))?;
    let hs = targets(s, p)?;
    let circles: Vec<Handle> = {
        let d = s.doc()?;
        hs.iter().filter(|h| d.entity(**h).is_some_and(|e| matches!(e.kind, EntityKind::Circle(_)))).copied().collect()
    };
    if circles.is_empty() {
        return Err(bad(cmd, "선택한 객체 중 원이 없습니다."));
    }
    let updated = circles.len();
    let skipped = hs.len().saturating_sub(updated);
    {
        let d = s.doc_mut()?;
        for h in &circles {
            d.modify_entity(*h, |e| {
                if let EntityKind::Circle(c) = &mut e.kind {
                    c.radius = radius;
                }
            })?;
        }
    }
    let message = if skipped > 0 {
        format!("원 {updated}개의 반지름을 {}으로 바꿨습니다 (원이 아닌 객체 {skipped}개 건너뜀).", format_number(radius, 4))
    } else {
        format!("원 {updated}개의 반지름을 {}으로 바꿨습니다.", format_number(radius, 4))
    };
    Ok(json!({ "updated": updated, "skipped": skipped, "radius": radius, "message": message }))
}

// ---------------------------------------------------------------------------------------------
// CKLWIDTH — polyline width and object lineweight
// ---------------------------------------------------------------------------------------------

/// A `lineweight` parameter: a millimetre number (0..2.11) or one of bylayer, byblock, default.
fn lineweight_param(cmd: &str, p: &Value) -> Result<Option<Lineweight>> {
    match p.get("lineweight") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "" => Ok(None),
            "bylayer" => Ok(Some(Lineweight::ByLayer)),
            "byblock" => Ok(Some(Lineweight::ByBlock)),
            "default" => Ok(Some(Lineweight::Default)),
            other => Err(bad(cmd, format!("알 수 없는 선가중치 `{other}` (bylayer, byblock, default 또는 mm 값)"))),
        },
        Some(v) => {
            let mm = v
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 0.0 && *x <= 2.11)
                .ok_or_else(|| bad(cmd, "`lineweight`는 0~2.11 mm 숫자여야 합니다."))?;
            Ok(Some(Lineweight::Mm100((mm * 100.0).round() as u16)))
        }
    }
}

fn run_cklwidth(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cklwidth";
    let width = match p.get("width") {
        None | Some(Value::Null) => None,
        Some(v) => {
            Some(v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e6).ok_or_else(|| bad(cmd, "`width`는 0 이상의 숫자여야 합니다."))?)
        }
    };
    let lw = lineweight_param(cmd, p)?;
    if width.is_none() && lw.is_none() {
        return Err(bad(cmd, "폴리선 폭(`width`) 또는 선가중치(`lineweight`) 중 하나를 주세요."));
    }
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "두께를 바꿀 객체를 선택하세요."));
    }
    let poly_count = {
        let d = s.doc()?;
        hs.iter().filter(|h| d.entity(**h).is_some_and(|e| matches!(e.kind, EntityKind::LwPolyline(_)))).count()
    };
    if width.is_some() && poly_count == 0 {
        return Err(bad(cmd, "선택한 객체 중 일정 폭을 바꿀 폴리선(LWPOLYLINE)이 없습니다."));
    }
    let mut polylines = 0usize;
    let mut lineweights = 0usize;
    let mut skipped = 0usize;
    {
        let d = s.doc_mut()?;
        for h in &hs {
            let Some(kind) = d.entity(*h).map(|e| e.kind.clone()) else {
                skipped += 1;
                continue;
            };
            let mut touched = false;
            if let Some(w) = width
                && matches!(kind, EntityKind::LwPolyline(_))
            {
                d.modify_entity(*h, |e| {
                    if let EntityKind::LwPolyline(pl) = &mut e.kind {
                        pl.const_width = w;
                        for v in &mut pl.vertices {
                            v.start_width = 0.0;
                            v.end_width = 0.0;
                        }
                    }
                })?;
                polylines += 1;
                touched = true;
            }
            if let Some(l) = lw {
                d.modify_entity(*h, |e| e.common.lineweight = l)?;
                lineweights += 1;
                touched = true;
            }
            if !touched {
                skipped += 1;
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(w) = width {
        parts.push(format!("폴리선 {polylines}개의 폭 {}", format_number(w, 4)));
    }
    if let Some(l) = lw {
        parts.push(format!("선가중치 {} (객체 {lineweights}개)", l.name()));
    }
    let message = if skipped > 0 {
        format!("{} 을(를) 바꿨습니다 (적용 못 함 {skipped}개).", parts.join(" · "))
    } else {
        format!("{} 을(를) 바꿨습니다.", parts.join(" · "))
    };
    Ok(json!({ "polylines": polylines, "lineweights": lineweights, "skipped": skipped, "message": message }))
}

// ---------------------------------------------------------------------------------------------
// CKJOIN — join lines and open polylines whose endpoints meet
// ---------------------------------------------------------------------------------------------

/// One object to chain: its vertices in order (each bulge to the next) and its elevation.
#[derive(Clone)]
struct ChainPiece {
    owner: Handle,
    verts: Vec<PolyVertex>,
    elevation: f64,
}

/// `v` from its far end back: the point order reversed and every bulge negated (a bulge to the
/// next vertex becomes the bulge back from it).
fn reverse_vertices(v: &[PolyVertex]) -> Vec<PolyVertex> {
    let n = v.len();
    let mut out: Vec<PolyVertex> = Vec::with_capacity(n);
    for j in 0..n {
        let p = v[n - 1 - j].p;
        let bulge = if j + 1 < n { -v[n - 2 - j].bulge } else { 0.0 };
        out.push(PolyVertex { p, bulge, start_width: 0.0, end_width: 0.0 });
    }
    out
}

fn run_ckjoin(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckjoin";
    let tol = tolerance_param(cmd, p, 1e-3)?;
    let hs = targets(s, p)?;
    // One piece per selected line or open polyline, in selection order.
    let mut pieces: Vec<ChainPiece> = {
        let d = s.doc()?;
        let mut pieces = Vec::new();
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            match &e.kind {
                EntityKind::Line(l) => {
                    let len = l.a.xy().dist(l.b.xy());
                    if len <= 1e-12 {
                        continue;
                    }
                    pieces.push(ChainPiece { owner: *h, verts: vec![PolyVertex::new(l.a.xy()), PolyVertex::new(l.b.xy())], elevation: l.a.z });
                }
                EntityKind::LwPolyline(pl) if !pl.closed && pl.vertices.len() >= 2 => {
                    let verts: Vec<PolyVertex> = pl
                        .vertices
                        .iter()
                        .map(|v| PolyVertex { p: v.p, bulge: v.bulge, start_width: v.start_width, end_width: v.end_width })
                        .collect();
                    pieces.push(ChainPiece { owner: *h, verts, elevation: pl.elevation });
                }
                _ => {}
            }
        }
        pieces
    };
    if pieces.len() < 2 {
        return Err(bad(cmd, "끊어진 선이나 열린 폴리선을 2개 이상 선택하세요."));
    }
    // Greedy chains: start from the first piece left, extend forward while a piece's end or start
    // meets the chain's end, then extend backward from the chain's start.
    let mut chains: Vec<(Vec<PolyVertex>, bool, Vec<Handle>, f64)> = Vec::new();
    while !pieces.is_empty() {
        let first = pieces.remove(0);
        let mut chain = first.verts.clone();
        let mut owners = vec![first.owner];
        let elev = first.elevation;
        loop {
            let Some(&end) = chain.last().map(|v| &v.p) else { break };
            let found = pieces
                .iter()
                .position(|pc| pc.verts.first().is_some_and(|v| v.p.near(end, tol)) || pc.verts.last().is_some_and(|v| v.p.near(end, tol)));
            let Some(i) = found else { break };
            let pc = pieces.remove(i);
            let mut v = pc.verts;
            if !v.first().is_some_and(|x| x.p.near(end, tol)) {
                v = reverse_vertices(&v);
            }
            if let (Some(last), Some(v0)) = (chain.last_mut(), v.first()) {
                last.bulge = v0.bulge;
            }
            chain.extend(v.into_iter().skip(1));
            owners.push(pc.owner);
        }
        loop {
            let Some(start) = chain.first().map(|v| v.p) else { break };
            let found = pieces
                .iter()
                .position(|pc| pc.verts.last().is_some_and(|v| v.p.near(start, tol)) || pc.verts.first().is_some_and(|v| v.p.near(start, tol)));
            let Some(i) = found else { break };
            let pc = pieces.remove(i);
            let mut v = pc.verts;
            if !v.last().is_some_and(|x| x.p.near(start, tol)) {
                v = reverse_vertices(&v);
            }
            // The piece's last vertex sits on the chain's first: it takes over the chain's first bulge.
            if let Some(last) = v.last_mut() {
                last.bulge = chain.first().map(|f| f.bulge).unwrap_or(0.0);
            }
            let mut merged = v;
            merged.extend(chain.into_iter().skip(1));
            chain = merged;
            owners.push(pc.owner);
        }
        let closed = chain.len() >= 2 && chain.last().is_some_and(|l| l.p.near(chain[0].p, tol));
        if closed {
            chain.pop();
        }
        chains.push((chain, closed, owners, elev));
    }
    // Write the chains that join at least two objects (or close one object that loops back).
    let mut joined_objects = 0usize;
    let mut new_chains = 0usize;
    let mut closed_count = 0usize;
    let mut out_handles: Vec<Handle> = Vec::new();
    {
        let d = s.doc_mut()?;
        for (verts, closed, owners, elev) in &chains {
            if owners.len() < 2 && !closed {
                continue;
            }
            if verts.len() < 2 {
                continue;
            }
            let first = owners[0];
            let mut kind = helpers::lwpoly(verts.clone(), *closed);
            if let EntityKind::LwPolyline(pl) = &mut kind {
                pl.elevation = *elev;
            }
            if owners.len() < 2 {
                // One object whose own ends meet: close it in place.
                d.modify_entity(first, |e| {
                    if let EntityKind::LwPolyline(pl) = &mut e.kind {
                        pl.vertices = verts.clone();
                        pl.closed = true;
                    }
                })?;
            } else {
                d.modify_entity(first, |e| e.kind = kind)?;
                for h in owners.iter().skip(1) {
                    d.remove_entity(*h);
                }
            }
            joined_objects += owners.len();
            new_chains += 1;
            if *closed {
                closed_count += 1;
            }
            out_handles.push(first);
        }
    }
    let message = if new_chains == 0 {
        "허용 오차 안에 끝점이 맞닿은 연결을 찾지 못했습니다.".to_string()
    } else if closed_count > 0 {
        format!("객체 {joined_objects}개를 폴리선 {new_chains}개로 이었습니다 (닫힌 폴리선 {closed_count}개).")
    } else {
        format!("객체 {joined_objects}개를 폴리선 {new_chains}개로 이었습니다.")
    };
    Ok(json!({
        "joined": joined_objects,
        "chains": new_chains,
        "closed": closed_count,
        "handles": out_handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKSLOPE — line from a slope ratio
// ---------------------------------------------------------------------------------------------

/// `"horizontal:vertical"` as `(run, rise)`; both may be any finite numbers with the horizontal
/// part above zero.
fn parse_ratio(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.trim().split_once([':', '/'])?;
    let run: f64 = a.trim().parse().ok()?;
    let rise: f64 = b.trim().parse().ok()?;
    (run.is_finite() && rise.is_finite() && run > 0.0 && rise >= 0.0).then_some((run, rise))
}

fn run_ckslope(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckslope";
    let base = point_param(p, "base").unwrap_or(Vec2::ZERO);
    let ratio_text = str_param(p, "ratio").unwrap_or("1:1").to_string();
    let (run, rise) =
        parse_ratio(&ratio_text).ok_or_else(|| bad(cmd, format!("기울기 비율 `{ratio_text}`을(를) 읽을 수 없습니다. `수평:수직` 예: 1:1.5")))?;
    let length = size_param(cmd, p, "length", false)?.ok_or_else(|| bad(cmd, "`length`(수평거리)를 0보다 큰 숫자로 주세요."))?;
    let dir = str_param(p, "dir").unwrap_or("ur").trim().to_ascii_lowercase();
    let (sx, sy) = match dir.as_str() {
        "ur" | "up-right" | "우상" | "오른쪽위" | "" => (1.0, 1.0),
        "ul" | "up-left" | "좌상" | "왼쪽위" => (-1.0, 1.0),
        "lr" | "down-right" | "우하" | "오른쪽아래" => (1.0, -1.0),
        "ll" | "down-left" | "좌하" | "왼쪽아래" => (-1.0, -1.0),
        other => return Err(bad(cmd, format!("알 수 없는 방향 `{other}` (ur 우상, ul 좌상, lr 우하, ll 좌하)"))),
    };
    let dx = sx * length;
    let dy = sy * length * (rise / run);
    let end = Vec2::new(base.x + dx, base.y + dy);
    if !(end.is_finite() && base.is_finite()) {
        return Err(bad(cmd, "기울기 선의 끝점이 유한한 좌표가 아닙니다."));
    }
    let h = s.add_entity(helpers::line(base, end))?;
    let len = base.dist(end);
    let angle = dy.atan2(dx).to_degrees();
    Ok(json!({
        "handle": h.hex(),
        "start": [base.x, base.y],
        "end": [end.x, end.y],
        "length": len,
        "angle": angle,
        "run": dx.abs(),
        "rise": dy.abs(),
        "message": format!(
            "기울기 {ratio_text} 선을 그렸습니다. 길이 {} · 각도 {}°",
            format_number(len, 4),
            format_number(angle, 2)
        ),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKBBOX — one bounding rectangle around the selection
// ---------------------------------------------------------------------------------------------

fn run_ckbbox(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckbbox";
    let margin = match p.get("margin") {
        None | Some(Value::Null) => 0.0,
        Some(v) => {
            v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 1e9).ok_or_else(|| bad(cmd, "`margin`(여백)은 0 이상의 숫자여야 합니다."))?
        }
    };
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "외곽 상자를 만들 객체를 선택하세요."));
    }
    let bounds = {
        let d = s.doc()?;
        let mut b = Bounds2::EMPTY;
        for h in &hs {
            if let Some(e) = d.entity(*h) {
                b = b.union(&entity_bounds(d, e, 0));
            }
        }
        b
    };
    if bounds.is_empty() || !(bounds.min.x.is_finite() && bounds.min.y.is_finite() && bounds.max.x.is_finite() && bounds.max.y.is_finite()) {
        return Err(bad(cmd, "선택한 객체의 외곽 크기를 계산할 수 없습니다."));
    }
    let min = Vec2::new(bounds.min.x - margin, bounds.min.y - margin);
    let max = Vec2::new(bounds.max.x + margin, bounds.max.y + margin);
    let h = s.add_entity(helpers::lwpoly(helpers::rect_vertices(min, max), true))?;
    let width = max.x - min.x;
    let height = max.y - min.y;
    Ok(json!({
        "handle": h.hex(),
        "min": [min.x, min.y],
        "max": [max.x, max.y],
        "width": width,
        "height": height,
        "message": format!(
            "외곽 상자: 가로 {} × 세로 {} (여백 {})",
            format_number(width, 4),
            format_number(height, 4),
            format_number(margin, 4)
        ),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKDOFFSET — offset to both sides at once
// ---------------------------------------------------------------------------------------------

fn run_ckdoffset(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckdoffset";
    let d0 = size_param(cmd, p, "distance", false)?.ok_or_else(|| bad(cmd, "`distance`(오프셋 거리)를 0보다 큰 숫자로 주세요."))?;
    if d0 > 1e6 {
        return Err(bad(cmd, "`distance`가 너무 큽니다."));
    }
    let delete = bool_or(p, "delete", false);
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "양쪽으로 오프셋할 선·원·호·폴리선을 선택하세요."));
    }
    // (source handle, the two offset kinds)
    let mut plan: Vec<(Handle, EntityKind, EntityKind)> = Vec::new();
    let mut skipped = 0usize;
    {
        let d = s.doc()?;
        for h in &hs {
            let Some(e) = d.entity(*h) else {
                skipped += 1;
                continue;
            };
            let pair: Option<(EntityKind, EntityKind)> = match &e.kind {
                EntityKind::Line(l) => {
                    let ln = GLine::new(l.a.xy(), l.b.xy());
                    if ln.len() <= 1e-12 {
                        None
                    } else {
                        let a = ln.offset(d0);
                        let b = ln.offset(-d0);
                        let mut k1 = helpers::line(a.a, a.b);
                        let mut k2 = helpers::line(b.a, b.b);
                        if let (EntityKind::Line(l1), EntityKind::Line(l2)) = (&mut k1, &mut k2) {
                            l1.a.z = l.a.z;
                            l1.b.z = l.b.z;
                            l2.a.z = l.a.z;
                            l2.b.z = l.b.z;
                        }
                        Some((k1, k2))
                    }
                }
                EntityKind::Circle(c) => {
                    let outside = helpers::circle(c.center.xy(), c.radius + d0);
                    let inside = (c.radius - d0 > 1e-12).then(|| helpers::circle(c.center.xy(), c.radius - d0));
                    inside.map(|i| (outside, i))
                }
                EntityKind::Arc(a) => {
                    let g = GArc::new(a.center.xy(), a.radius, a.start, a.end);
                    let outside = cadcraft_doc::Arc { center: a.center, radius: a.radius + d0, start: g.start, end: g.end };
                    (a.radius - d0 > 1e-12).then(|| {
                        let inside = cadcraft_doc::Arc { center: a.center, radius: a.radius - d0, start: g.start, end: g.end };
                        (EntityKind::Arc(outside.clone()), EntityKind::Arc(inside))
                    })
                }
                EntityKind::LwPolyline(pl) => {
                    let gpl = Polyline { vertices: pl.vertices.clone(), closed: pl.closed };
                    match (super::super::modify::offset_polyline(&gpl, d0, 0), super::super::modify::offset_polyline(&gpl, -d0, 0)) {
                        (Some(a), Some(b)) => {
                            let mk = |vs: Vec<PolyVertex>| {
                                let mut k = helpers::lwpoly(vs, pl.closed);
                                if let EntityKind::LwPolyline(lp) = &mut k {
                                    lp.const_width = pl.const_width;
                                    lp.elevation = pl.elevation;
                                    lp.plinegen = pl.plinegen;
                                }
                                k
                            };
                            Some((mk(a), mk(b)))
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            match pair {
                Some((a, b)) => plan.push((*h, a, b)),
                None => skipped += 1,
            }
        }
    }
    if plan.is_empty() {
        return Err(bad(
            cmd,
            "선택한 객체 중 양쪽으로 오프셋할 수 있는 선·원·호·폴리선이 없습니다 (거리가 반지름보다 크면 안쪽 복사는 만들어지지 않습니다).",
        ));
    }
    let mut handles: Vec<Handle> = Vec::with_capacity(plan.len() * 2);
    for (src, a, b) in &plan {
        handles.push(s.add_entity(a.clone())?);
        handles.push(s.add_entity(b.clone())?);
        if delete {
            let d = s.doc_mut()?;
            d.remove_entity(*src);
        }
    }
    let copies = handles.len();
    let message = if skipped > 0 {
        format!("객체 {}개를 양쪽 {} 만큼 복제했습니다 (복사본 {copies}개 · 건너뜀 {skipped}개).", plan.len(), format_number(d0, 4))
    } else {
        format!("객체 {}개를 양쪽 {} 만큼 복제했습니다 (복사본 {copies}개).", plan.len(), format_number(d0, 4))
    };
    Ok(json!({
        "copies": copies,
        "skipped": skipped,
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKCHAIN — chain selection through touching endpoints
// ---------------------------------------------------------------------------------------------

/// The points where a line or polyline can connect to another: a line's two ends, an open
/// polyline's two ends, every vertex of a closed polyline.
fn connect_points(k: &EntityKind) -> Option<Vec<Vec2>> {
    match k {
        EntityKind::Line(l) => Some(vec![l.a.xy(), l.b.xy()]),
        EntityKind::LwPolyline(pl) if pl.vertices.len() >= 2 => {
            if pl.closed {
                Some(pl.vertices.iter().map(|v| v.p).collect())
            } else {
                Some(vec![pl.vertices[0].p, pl.vertices[pl.vertices.len() - 1].p])
            }
        }
        _ => None,
    }
}

fn run_ckchain(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckchain";
    let tol = tolerance_param(cmd, p, 1e-3)?;
    let tol = tol.max(1e-9);
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "연쇄 선택을 시작할 선이나 폴리선을 먼저 선택하세요."));
    }
    let pool: Vec<(Handle, Vec<Vec2>)> = {
        let d = s.doc()?;
        let space = d.space_of(hs[0]).unwrap_or_else(|| s.space());
        d.space(&space).map(|st| st.iter().filter_map(|e| Some((e.handle, connect_points(&e.kind)?))).collect()).unwrap_or_default()
    };
    if pool.is_empty() {
        return Err(bad(cmd, "현재 공간에 선이나 폴리선이 없습니다."));
    }
    // Selected objects first (those that exist here), then the chain grows from their points.
    let mut chosen: Vec<Handle> = Vec::new();
    let mut frontier: Vec<Vec2> = Vec::new();
    for h in &hs {
        if let Some((_, pts)) = pool.iter().find(|(xh, _)| xh == h) {
            if !chosen.contains(h) {
                chosen.push(*h);
                frontier.extend(pts.iter().copied());
            }
        }
    }
    if chosen.is_empty() {
        return Err(bad(cmd, "선택한 객체 중 선이나 폴리선이 없습니다."));
    }
    let initial = chosen.len();
    loop {
        let mut grew = false;
        for (h, pts) in &pool {
            if chosen.contains(h) {
                continue;
            }
            if pts.iter().any(|q| frontier.iter().any(|f| q.dist(*f) <= tol)) {
                chosen.push(*h);
                frontier.extend(pts.iter().copied());
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let added = chosen.len() - initial;
    s.set_selection(chosen.clone());
    let message = if added == 0 {
        format!("연결된 새 객체가 없습니다 (선택 {initial}개 유지).")
    } else {
        format!("연쇄 선택: 연결된 객체 {added}개를 더해 모두 {}개를 선택했습니다.", chosen.len())
    };
    Ok(json!({
        "selected": chosen.len(),
        "added": added,
        "handles": chosen.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKPBRK — break every selected line and polyline at its intersections
// ---------------------------------------------------------------------------------------------

/// A sub-polyline between length parameters `a` and `b` of the segment list `segs` (open
/// polyline), keeping each piece's bulge.
fn sub_polyline(segs: &[Segment], a: f64, b: f64) -> Vec<PolyVertex> {
    let mut out: Vec<PolyVertex> = Vec::new();
    let mut acc = 0.0;
    for s in segs {
        let len = s.len();
        let s0 = acc;
        let s1 = acc + len;
        acc = s1;
        if s1 <= a + 1e-12 || s0 >= b - 1e-12 || len <= 1e-15 {
            continue;
        }
        let t0 = ((a - s0) / len).clamp(0.0, 1.0);
        let t1 = ((b - s0) / len).clamp(0.0, 1.0);
        let p0 = s.at(t0);
        let bulge = match s {
            Segment::Line(_) => 0.0,
            Segment::Arc { arc, ccw } => {
                let sw = arc.sweep() * (t1 - t0);
                cadcraft_geom::arc_to_bulge(if *ccw { sw } else { -sw })
            }
        };
        if out.last().is_none_or(|l| !l.p.near(p0, 1e-9)) {
            out.push(PolyVertex { p: p0, bulge, ..Default::default() });
        } else if let Some(l) = out.last_mut() {
            l.bulge = bulge;
        }
        out.push(PolyVertex::new(s.at(t1)));
    }
    out
}

/// Parameter (0..1) of point `q` along segment `sg`.
fn seg_param(sg: &Segment, q: Vec2) -> f64 {
    match sg {
        Segment::Line(l) => l.param_of(q).clamp(0.0, 1.0),
        Segment::Arc { arc, ccw } => {
            let sweep = arc.sweep();
            if sweep <= 0.0 {
                return 0.0;
            }
            let a = arc.center.angle_to(q);
            let t = if *ccw { norm_angle(a - arc.start) } else { norm_angle(arc.end - a) };
            (t / sweep).clamp(0.0, 1.0)
        }
    }
}

/// One object to split: its handle, segments, total length, whether it is a plain line or a
/// closed polyline, and the segment list as a polyline (for lines, one segment).
struct BreakObj {
    h: Handle,
    segs: Vec<Segment>,
    total: f64,
    line: Option<GLine>,
    closed: bool,
}

fn run_ckpbrk(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckpbrk";
    let hs = targets(s, p)?;
    let objs: Vec<BreakObj> = {
        let d = s.doc()?;
        let mut objs = Vec::new();
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            match &e.kind {
                EntityKind::Line(l) => {
                    let ln = GLine::new(l.a.xy(), l.b.xy());
                    if ln.len() <= 1e-12 {
                        continue;
                    }
                    let seg = Segment::Line(ln);
                    objs.push(BreakObj { h: *h, segs: vec![seg], total: ln.len(), line: Some(ln), closed: false });
                }
                EntityKind::LwPolyline(pl) if pl.vertices.len() >= 2 => {
                    let gpl = Polyline { vertices: pl.vertices.clone(), closed: pl.closed };
                    let segs = gpl.segments();
                    let total: f64 = segs.iter().map(Segment::len).sum();
                    if segs.is_empty() || total <= 1e-12 {
                        continue;
                    }
                    objs.push(BreakObj { h: *h, segs, total, line: None, closed: pl.closed });
                }
                _ => {}
            }
        }
        objs
    };
    if objs.len() < 2 {
        return Err(bad(cmd, "교차점에서 끊을 선이나 폴리선을 2개 이상 선택하세요."));
    }
    let total_segs: usize = objs.iter().map(|o| o.segs.len()).sum();
    if total_segs > 4000 {
        return Err(bad(cmd, "한 번에 끊을 선분이 너무 많습니다. 4000개 이하로 나눠서 실행하세요."));
    }
    // Every intersection between two different objects is a cut for both.
    let mut cuts: Vec<Vec<Vec2>> = vec![Vec::new(); objs.len()];
    for i in 0..objs.len() {
        for j in (i + 1)..objs.len() {
            for a in &objs[i].segs {
                for b in &objs[j].segs {
                    for q in cadcraft_geom::intersect_segments(a, b) {
                        if q.is_finite() {
                            cuts[i].push(q);
                            cuts[j].push(q);
                        }
                    }
                }
            }
        }
    }
    // Per object: break positions as lengths from its start (lines: fraction along the line).
    let mut plans: Vec<(usize, Vec<f64>, Vec<EntityKind>)> = Vec::new();
    let mut split = 0usize;
    for (i, o) in objs.iter().enumerate() {
        let eps = 1e-9 * (1.0 + o.total);
        let locs: Vec<f64> = if let Some(ln) = o.line {
            cuts[i].iter().map(|q| ln.param_of(*q) * o.total).filter(|d| *d > eps && *d < o.total - eps).collect()
        } else {
            // Cumulative segment lengths give the polyline's vertex positions.
            let mut verts: Vec<f64> = Vec::with_capacity(o.segs.len() + 1);
            let mut acc = 0.0;
            verts.push(0.0);
            for sg in &o.segs {
                acc += sg.len();
                verts.push(acc);
            }
            let mut out = Vec::new();
            for q in &cuts[i] {
                let mut best: Option<(f64, f64)> = None;
                let mut a0 = 0.0;
                for sg in &o.segs {
                    let c = sg.closest(*q);
                    let dd = c.dist(*q);
                    if dd <= eps && best.is_none_or(|(bd, _)| dd < bd) {
                        best = Some((dd, a0 + seg_param(sg, c) * sg.len()));
                    }
                    a0 += sg.len();
                }
                if let Some((_, loc)) = best {
                    // A point at or on an existing vertex needs no cut.
                    if loc > eps && loc < o.total - eps && !verts.iter().any(|v| (v - loc).abs() <= eps) {
                        out.push(loc);
                    }
                }
            }
            out
        };
        let mut locs = locs;
        locs.sort_by(|a, b| a.total_cmp(b));
        locs.dedup_by(|a, b| (*a - *b).abs() <= eps);
        if locs.is_empty() {
            continue;
        }
        // Pieces between the sorted cut positions.
        let mut pieces: Vec<EntityKind> = Vec::new();
        if let Some(ln) = o.line {
            let mut marks = vec![0.0];
            marks.extend(locs.iter().copied());
            marks.push(o.total);
            for w in marks.windows(2) {
                let t0 = w[0] / o.total;
                let t1 = w[1] / o.total;
                pieces.push(helpers::line(ln.at(t0), ln.at(t1)));
            }
        } else {
            // A closed polyline cut at k places breaks into k pieces: between neighbours, and one
            // running from the last cut through the start vertex round to the first.
            let doubled: Vec<Segment> = o.segs.iter().chain(o.segs.iter()).copied().collect();
            if o.closed {
                if locs.len() < 2 {
                    // One cut opens it: one open piece from the cut round to the cut.
                    let a = locs[0];
                    pieces.push(helpers::lwpoly(sub_polyline(&doubled, a, a + o.total), false));
                } else {
                    for w in locs.windows(2) {
                        pieces.push(helpers::lwpoly(sub_polyline(&o.segs, w[0], w[1]), false));
                    }
                    let last = locs[locs.len() - 1];
                    pieces.push(helpers::lwpoly(sub_polyline(&doubled, last, locs[0] + o.total), false));
                }
            } else {
                let mut marks = vec![0.0];
                marks.extend(locs.iter().copied());
                marks.push(o.total);
                for w in marks.windows(2) {
                    pieces.push(helpers::lwpoly(sub_polyline(&o.segs, w[0], w[1]), false));
                }
            }
        }
        if pieces.len() >= 2 {
            plans.push((i, locs, pieces));
            split += 1;
        }
    }
    let mut all_handles: Vec<Handle> = Vec::new();
    let mut piece_count = 0usize;
    for (i, _locs, pieces) in &plans {
        let h = objs[*i].h;
        piece_count += pieces.len();
        let got = replace_object(s, h, pieces.clone())?;
        all_handles.extend(got);
    }
    let message = if split == 0 {
        "교차하는 점이 없어 객체를 그대로 두었습니다.".to_string()
    } else {
        format!("교차점에서 객체 {split}개를 끊어 조각 {piece_count}개로 나눴습니다.")
    };
    Ok(json!({
        "split": split,
        "pieces": piece_count,
        "handles": all_handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKMIDLEN — length written at the middle of every segment
// ---------------------------------------------------------------------------------------------

/// A rotation that reads left to right (or bottom to top for a vertical line): angles pointing
/// left are turned by half a turn.
fn readable_angle(a: f64) -> f64 {
    let r = norm_angle(a);
    let half = std::f64::consts::FRAC_PI_2;
    if r > half && r <= half * 3.0 { r - std::f64::consts::PI } else { r }
}

fn run_ckmidlen(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckmidlen";
    let decimals = decimals_param(cmd, p, 2)?;
    let offset = match p.get("offset") {
        None | Some(Value::Null) => 0.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e6).ok_or_else(|| bad(cmd, "`offset`은 숫자여야 합니다."))?,
    };
    let hs = targets(s, p)?;
    // (midpoint, tangent angle, length) of every segment to label, with the largest text height.
    let (segs, max_h): (Vec<(Vec2, f64, f64)>, f64) = {
        let d = s.doc()?;
        let mut segs = Vec::new();
        let mut max_h = 0.0f64;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            match &e.kind {
                EntityKind::Line(l) => {
                    let ln = GLine::new(l.a.xy(), l.b.xy());
                    if ln.len() > 1e-12 {
                        segs.push((ln.mid(), ln.dir().angle(), ln.len()));
                    }
                }
                EntityKind::LwPolyline(pl) => {
                    let gpl = Polyline { vertices: pl.vertices.clone(), closed: pl.closed };
                    for sg in gpl.segments() {
                        let len = sg.len();
                        if len > 1e-12 {
                            segs.push((sg.mid(), sg.tangent(0.5).angle(), len));
                        }
                    }
                }
                _ => {}
            }
            if let Some(hh) = super::text_height(&e.kind)
                && hh.is_finite()
            {
                max_h = max_h.max(hh);
            }
        }
        (segs, max_h)
    };
    if segs.is_empty() {
        return Err(bad(cmd, "길이를 쓸 선이나 폴리선을 선택하세요."));
    }
    let height = label_height(p, max_h);
    let style = text_style(s)?;
    let mut handles: Vec<Handle> = Vec::with_capacity(segs.len());
    for (mid, ang, len) in &segs {
        let rot = readable_angle(*ang);
        let n = Vec2::new(-ang.sin(), ang.cos());
        let at = Vec2::new(mid.x + n.x * offset, mid.y + n.y * offset);
        let kind = centred_text(s, &style, at, &format_number(*len, decimals), height, rot);
        handles.push(s.add_entity(kind)?);
    }
    Ok(json!({
        "texts": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("선·폴리선 변 {}개의 가운데에 길이를 썼습니다.", handles.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKXY — X=…, Y=… labels
// ---------------------------------------------------------------------------------------------

fn run_ckxy(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckxy";
    let decimals = decimals_param(cmd, p, 2)?;
    let hs = targets(s, p)?;
    let at = point_param(p, "at");
    // (coordinate to label, where the label starts before the offset).
    let mut pts: Vec<(Vec2, Vec2)> = Vec::new();
    {
        let d = s.doc()?;
        if let Some(q) = at
            && hs.is_empty()
        {
            pts.push((q, q));
        } else {
            for h in &hs {
                let Some(e) = d.entity(*h) else { continue };
                match &e.kind {
                    EntityKind::Point(pt) => {
                        let q = pt.p.xy();
                        pts.push((q, q));
                    }
                    EntityKind::Circle(c) => {
                        let q = c.center.xy();
                        pts.push((q, Vec2::new(q.x + c.radius.abs(), q.y)));
                    }
                    EntityKind::Arc(a) => {
                        let q = a.center.xy();
                        pts.push((q, q));
                    }
                    _ => {}
                }
            }
        }
    };
    if pts.is_empty() {
        return Err(bad(cmd, "좌표를 표시할 점이나 원을 선택하거나 `at` 좌표를 주세요."));
    }
    let height = num(p, "height").filter(|h| *h > 0.0 && *h <= 1e6).unwrap_or(2.5);
    let off = point_param(p, "offset").unwrap_or_else(|| Vec2::new(height * 0.5, height * 0.5));
    let style = text_style(s)?;
    let mut handles: Vec<Handle> = Vec::with_capacity(pts.len());
    for (q, base) in &pts {
        let at_txt = Vec2::new(base.x + off.x, base.y + off.y);
        let text = format!("X={}, Y={}", format_number(q.x, decimals), format_number(q.y, decimals));
        let kind = make_text(s, &style, at_txt, &text, height, 0.0, (HAlign::Left, VAlign::Baseline));
        handles.push(s.add_entity(kind)?);
    }
    Ok(json!({
        "labels": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("좌표 라벨 {}개를 붙였습니다.", handles.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKHOLETABLE — numbered hole coordinate table (drawn + CSV)
// ---------------------------------------------------------------------------------------------

/// CSV field: quoted when it holds a comma, a quote or a line break.
fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// A table cell's width for `text` at text height `th`.
fn cell_width(text: &str, th: f64) -> f64 {
    text.chars().count() as f64 * th * 0.72 + th * 1.2
}

fn run_ckholetable(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckholetable";
    let hs = targets(s, p)?;
    let decimals = decimals_param(cmd, p, 2)?;
    let prefix = str_param(p, "prefix").map(str::trim).filter(|x| !x.is_empty()).unwrap_or("H").to_string();
    if prefix.chars().count() > 12 {
        return Err(bad(cmd, "`prefix`는 12자 이하로 주세요."));
    }
    let sort = str_param(p, "sort").unwrap_or("xy").trim().to_ascii_lowercase();
    let by_y = match sort.as_str() {
        "xy" | "x" | "x-y" | "x→y" | "lr" | "" => false,
        "yx" | "y" | "y-x" | "y→x" | "tb" => true,
        other => return Err(bad(cmd, format!("알 수 없는 정렬 `{other}` (xy, yx)"))),
    };
    let draw = bool_or(p, "draw", true);
    let (mut circles, bounds, style): (Vec<(Vec2, f64)>, Bounds2, String) = {
        let d = s.doc()?;
        let mut circles = Vec::new();
        let mut bounds = Bounds2::EMPTY;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            if let EntityKind::Circle(c) = &e.kind {
                circles.push((c.center.xy(), c.radius.abs()));
                bounds = bounds.union(&entity_bounds(d, e, 0));
            }
        }
        (circles, bounds, d.header.str("TEXTSTYLE", "Standard").to_string())
    };
    if circles.is_empty() {
        return Err(bad(cmd, "홀 좌표표를 만들 원을 선택하세요."));
    }
    if by_y {
        circles.sort_by(|a, b| a.0.y.total_cmp(&b.0.y).then_with(|| a.0.x.total_cmp(&b.0.x)));
    } else {
        circles.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then_with(|| a.0.y.total_cmp(&b.0.y)));
    }
    let labels: Vec<String> = (0..circles.len()).map(|i| format!("{prefix}{}", i + 1)).collect();
    // CSV: header + one line per hole (plain numbers, quoted when the prefix needs it).
    let mut csv = String::from("번호,지름,X,Y");
    for (i, (c, r)) in circles.iter().enumerate() {
        csv.push('\n');
        csv.push_str(
            &[csv_field(&labels[i]), format_number(r * 2.0, decimals), format_number(c.x, decimals), format_number(c.y, decimals)].join(","),
        );
    }
    let rows: Vec<Value> =
        circles.iter().enumerate().map(|(i, (c, r))| json!({ "label": labels[i], "diameter": r * 2.0, "x": c.x, "y": c.y })).collect();
    let mut created: Vec<Handle> = Vec::new();
    if draw {
        let th = num(p, "height").filter(|h| *h > 0.0 && *h <= 1e4).unwrap_or(2.5);
        let headers = ["번호", "지름", "X", "Y"];
        let mut all: Vec<[String; 4]> = vec![headers.map(str::to_string)];
        for (i, (c, r)) in circles.iter().enumerate() {
            all.push([
                labels[i].clone(),
                format!("Ø{}", format_number(r * 2.0, decimals)),
                format_number(c.x, decimals),
                format_number(c.y, decimals),
            ]);
        }
        let mut widths = [0.0f64; 4];
        for (col, h) in headers.iter().enumerate() {
            widths[col] = cell_width(h, th);
        }
        for row in &all {
            for (col, cell) in row.iter().enumerate() {
                widths[col] = widths[col].max(cell_width(cell, th));
            }
        }
        let row_h = th * 2.2;
        let total_w: f64 = widths.iter().sum();
        let n_rows = all.len();
        let total_h = row_h * n_rows as f64;
        let top_left = point_param(p, "at").unwrap_or_else(|| {
            if bounds.is_empty() || !bounds.max.x.is_finite() {
                Vec2::new(th * 2.0, th * 6.0)
            } else {
                Vec2::new(bounds.max.x + th * 2.0, bounds.max.y)
            }
        });
        if !(top_left.is_finite() && total_w.is_finite() && total_h.is_finite()) {
            return Err(bad(cmd, "표를 그릴 위치를 계산할 수 없습니다."));
        }
        // Grid: horizontal lines at every row boundary, vertical lines at every column boundary.
        for i in 0..=n_rows {
            let y = top_left.y - i as f64 * row_h;
            created.push(s.add_entity(helpers::line(Vec2::new(top_left.x, y), Vec2::new(top_left.x + total_w, y)))?);
        }
        let mut x = top_left.x;
        created.push(s.add_entity(helpers::line(Vec2::new(x, top_left.y), Vec2::new(x, top_left.y - total_h)))?);
        for w in widths {
            x += w;
            created.push(s.add_entity(helpers::line(Vec2::new(x, top_left.y), Vec2::new(x, top_left.y - total_h)))?);
        }
        // Cell texts, left aligned and vertically centred.
        for (ri, row) in all.iter().enumerate() {
            let y_mid = top_left.y - (ri as f64 + 0.5) * row_h;
            let mut cx = top_left.x;
            for (ci, cell) in row.iter().enumerate() {
                let at = Vec2::new(cx + th * 0.6, y_mid);
                let kind = make_text(s, &style, at, cell, th, 0.0, (HAlign::Left, VAlign::Middle));
                created.push(s.add_entity(kind)?);
                cx += widths[ci];
            }
        }
    }
    let message = if draw {
        format!("원 {}개의 홀 좌표표를 만들었습니다 ({} ~ {}). CSV 문자열도 준비되었습니다.", circles.len(), labels[0], labels[labels.len() - 1])
    } else {
        format!("원 {}개의 홀 좌표표 데이터를 만들었습니다 (도면에 그리지 않음).", circles.len())
    };
    Ok(json!({
        "count": circles.len(),
        "rows": rows,
        "csv": csv,
        "drawn": draw,
        "handles": created.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKSHADOW — shifted copy behind a closed polyline
// ---------------------------------------------------------------------------------------------

fn run_ckshadow(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckshadow";
    let offset = match p.get("offset") {
        None | Some(Value::Null) => 2.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && (0.0..=1e6).contains(x)).ok_or_else(|| bad(cmd, "`offset`은 0 이상의 숫자여야 합니다."))?,
    };
    let dx = match p.get("dx") {
        None | Some(Value::Null) => offset,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e6).ok_or_else(|| bad(cmd, "`dx`는 숫자여야 합니다."))?,
    };
    let dy = match p.get("dy") {
        None | Some(Value::Null) => -offset,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e6).ok_or_else(|| bad(cmd, "`dy`는 숫자여야 합니다."))?,
    };
    if dx == 0.0 && dy == 0.0 {
        return Err(bad(cmd, "그림자 오프셋이 0입니다. `offset`이나 `dx`, `dy`를 주세요."));
    }
    let hs = targets(s, p)?;
    let sources: Vec<(Handle, Vec<PolyVertex>, f64, f64)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                match &e.kind {
                    EntityKind::LwPolyline(pl) if pl.closed && pl.vertices.len() >= 2 => {
                        Some((*h, pl.vertices.clone(), pl.const_width, pl.elevation))
                    }
                    _ => None,
                }
            })
            .collect()
    };
    if sources.is_empty() {
        return Err(bad(cmd, "그림자를 만들 닫힌 사각형·폴리선을 선택하세요."));
    }
    let mut handles: Vec<Handle> = Vec::with_capacity(sources.len());
    for (src, verts, cw, elev) in &sources {
        let moved: Vec<PolyVertex> = verts.iter().map(|v| PolyVertex { p: Vec2::new(v.p.x + dx, v.p.y + dy), ..*v }).collect();
        let mut kind = helpers::lwpoly(moved, true);
        if let EntityKind::LwPolyline(lp) = &mut kind {
            lp.const_width = *cw;
            lp.elevation = *elev;
        }
        let h = s.add_entity(kind)?;
        // Behind the shape: at the back of the draw order of its space.
        let space = s.doc().ok().and_then(|d| d.space_of(*src));
        if let (Some(space), Ok(d)) = (space, s.doc_mut())
            && let Some(st) = d.space_mut(&space)
        {
            st.send_to_back(h);
        }
        handles.push(h);
    }
    Ok(json!({
        "shadows": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!(
            "그림자 상자 {}개를 만들었습니다 (오프셋 {}, {}).",
            handles.len(),
            format_number(dx, 4),
            format_number(dy, 4)
        ),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKARCLEN — arc length, angle, radius, chord and even copies along the arc
// ---------------------------------------------------------------------------------------------

fn run_ckarclen(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckarclen";
    let decimals = decimals_param(cmd, p, 4)?;
    let count = match p.get("count") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().filter(|n| *n <= 1000).ok_or_else(|| bad(cmd, "`count`(복사 개수)는 0~1000 정수여야 합니다."))? as usize),
    };
    let spacing = match p.get("spacing") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .filter(|x| x.is_finite() && *x > 0.0 && *x <= 1e9)
                .ok_or_else(|| bad(cmd, "`spacing`(호를 따라 간격)은 0보다 큰 숫자여야 합니다."))?,
        ),
    };
    let hs = targets(s, p)?;
    let arcs: Vec<(Handle, GArc)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| match &d.entity(*h)?.kind {
                EntityKind::Arc(a) => Some((*h, GArc::new(a.center.xy(), a.radius, a.start, a.end))),
                _ => None,
            })
            .collect()
    };
    if arcs.is_empty() {
        return Err(bad(cmd, "호(ARC)를 선택하세요. 호의 길이·각도·반지름·현 길이를 알려 주고, 개수를 넣으면 호를 따라 복사합니다."));
    }
    let info: Vec<Value> = arcs
        .iter()
        .map(|(h, a)| {
            json!({
                "handle": h.hex(),
                "radius": a.radius,
                "length": a.len(),
                "angle": a.sweep().to_degrees(),
                "chord": a.start_point().dist(a.end_point()),
            })
        })
        .collect();
    let (ph, path) = arcs[0];
    let sweep = path.sweep();
    // Copies: the first arc is the path; the other selected objects are rotated along it. When
    // only arcs were selected, the path arc itself is copied along itself.
    let want_copy = count.is_some_and(|c| c > 0) || spacing.is_some();
    let mut created: Vec<Handle> = Vec::new();
    if want_copy && sweep > 0.0 && path.radius > 0.0 {
        let items: Vec<Handle> = {
            let d = s.doc()?;
            let rest: Vec<Handle> = hs.iter().filter(|h| **h != ph && d.entity(**h).is_some()).copied().collect();
            if rest.is_empty() { vec![ph] } else { rest }
        };
        let (step, n): (f64, usize) = if let Some(c) = count.filter(|c| *c > 0) {
            (sweep / (c as f64 + 1.0), c)
        } else if let Some(sp) = spacing {
            let st = sp / path.radius;
            if st <= 0.0 { (0.0, 0) } else { (st, ((sweep / st) + 1e-9).floor().min(1000.0) as usize) }
        } else {
            (0.0, 0)
        };
        if n > 0 && step > 0.0 {
            for k in 1..=n {
                let m = Mat3::rotate_about(path.center, step * k as f64);
                let got = super::super::modify::transform_entities(s, &items, &m, true)?;
                created.extend(got);
            }
        }
    }
    let (length, angle, radius, chord) = (path.len(), sweep.to_degrees(), path.radius, path.start_point().dist(path.end_point()));
    let mut message = format!(
        "호 길이 {} · 각도 {}° · 반지름 {} · 현 길이 {}",
        format_number(length, decimals),
        format_number(angle, 2),
        format_number(radius, decimals),
        format_number(chord, decimals)
    );
    if !created.is_empty() {
        message.push_str(&format!(" · 원호를 따라 복사 {}개", created.len()));
    }
    if arcs.len() > 1 {
        message.push_str(&format!(" (호 {}개 측정)", arcs.len()));
    }
    Ok(json!({
        "arcs": info,
        "length": length,
        "angle": angle,
        "radius": radius,
        "chord": chord,
        "copies": created.len(),
        "handles": created.iter().take(200).map(|h| h.hex()).collect::<Vec<_>>(),
        "message": message,
    }))
}
