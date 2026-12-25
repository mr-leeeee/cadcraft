//! `detailview`(별칭 `ksdetail`, `detail`) 명령 — 상세도 삽입과 DIMLFAC 자동 보정.
//!
//! 도면의 원본 영역(원/직사각형)에 걸리는 선·원·원호·폴리라인을 [`super::detail`] 로 클리핑·확대해
//! `KSP_DETAIL` 레이어에 복사한다. 원본 영역에는 지시 원(또는 상자)과 라벨(`A`, `B`, …)을,
//! 대상 경계 아래에는 표제 `"상세 A (2:1)"` 를 그린다.
//!
//! **DIMLFAC**: 상세도 위의 길이는 실제보다 S배 크므로, 이 명령은 현재 치수 스타일을 바탕으로
//! `KS_DETAIL_<라벨>_<S:1>` 스타일을 만들어 `linearFactor`(DIMLFAC) = 1/S 로 두고 현재 치수
//! 스타일(`DIMSTYLE`)로 지정한다. 헤더 `DIMLFAC` 도 1/S 로 기록되므로, 이후 상세도에 그리는 치수는
//! 확대된 길이를 재더라도 실제 1:1 mm 값으로 표시된다(치수 스타일을 바꾸면 다른 치수에 영향이 간다).
//! CADCraft 의 `Dimension.overrides["linearFactor"]` 와 `DimStyle.linear_factor` 가 DIMLFAC 이다.

use cadcraft_doc::{Arc as DocArc, Circle as DocCircle, Drawing, EntityKind, HAlign, HVal, Line as DocLine, LwPolyline, VAlign};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map, Value, json};

use super::detail::{DetailInput, DetailResult, DetailShape, DetailWindow, build_detail, parse_detail_params, scale_label};
use super::{LAYER_DETAIL, LAYER_DIM, LAYER_TEXT, ensure_layers};
use crate::cmd::draw::make_text;
use crate::cmd::{CommandSpec, bad};
use crate::{Result, Session};

/// Source geometry of the model space that a detail view may copy.
fn source_shapes(d: &Drawing) -> Vec<DetailShape> {
    let mut out = Vec::new();
    for e in d.model.iter() {
        let layer = e.common.layer.as_str();
        if layer.eq_ignore_ascii_case(LAYER_DETAIL) || layer.eq_ignore_ascii_case(LAYER_TEXT) || layer.eq_ignore_ascii_case(LAYER_DIM) {
            continue;
        }
        if let Some(l) = d.layer(layer)
            && (!l.on || l.frozen)
        {
            continue;
        }
        match &e.kind {
            EntityKind::Line(l) => {
                let (a, b) = (l.a.xy(), l.b.xy());
                if (b - a).len() > 1e-12 {
                    out.push(DetailShape::Line { a, b });
                }
            }
            EntityKind::Circle(c) if c.radius > 0.0 => out.push(DetailShape::Circle { c: c.center.xy(), r: c.radius }),
            EntityKind::Arc(a) if a.radius > 0.0 => out.push(DetailShape::Arc { c: a.center.xy(), r: a.radius, a0: a.start, a1: a.end }),
            EntityKind::LwPolyline(pl) => {
                let pts: Vec<Vec2> = pl.vertices.iter().map(|v| v.p).collect();
                if pts.len() >= 2 {
                    out.push(DetailShape::Polyline { pts, closed: pl.closed });
                }
            }
            EntityKind::Polyline3d(pl) => {
                let pts: Vec<Vec2> = pl.points.iter().map(|p| p.xy()).collect();
                if pts.len() >= 2 {
                    out.push(DetailShape::Polyline { pts, closed: pl.closed });
                }
            }
            _ => {}
        }
    }
    out
}

fn shape_kind(shape: &DetailShape) -> Option<EntityKind> {
    match shape {
        DetailShape::Line { a, b } => Some(EntityKind::Line(DocLine { a: a.to3(0.0), b: b.to3(0.0) })),
        DetailShape::Circle { c, r } => Some(EntityKind::Circle(DocCircle { center: c.to3(0.0), radius: *r })),
        DetailShape::Arc { c, r, a0, a1 } => Some(EntityKind::Arc(DocArc { center: c.to3(0.0), radius: *r, start: *a0, end: *a1 })),
        DetailShape::Polyline { pts, closed } => {
            if pts.len() < 2 {
                return None;
            }
            Some(EntityKind::LwPolyline(LwPolyline {
                vertices: pts.iter().map(|p| PolyVertex::new(*p)).collect(),
                closed: *closed,
                const_width: 0.0,
                elevation: 0.0,
                plinegen: false,
            }))
        }
    }
}

fn closed_poly(pts: &[Vec2], offset: Vec2) -> EntityKind {
    EntityKind::LwPolyline(LwPolyline {
        vertices: pts.iter().map(|p| PolyVertex::new(*p + offset)).collect(),
        closed: true,
        const_width: 0.0,
        elevation: 0.0,
        plinegen: false,
    })
}

/// Callout outline on the source region: circle or rectangle of the window.
fn callout_kind(input: &DetailInput) -> EntityKind {
    match input.window {
        DetailWindow::Circle { radius } => EntityKind::Circle(DocCircle { center: input.source.to3(0.0), radius }),
        DetailWindow::Rect { width, height } => {
            let (hw, hh) = (width / 2.0, height / 2.0);
            let pts = [Vec2::new(-hw, -hh), Vec2::new(hw, -hh), Vec2::new(hw, hh), Vec2::new(-hw, hh)];
            closed_poly(&pts, input.source)
        }
    }
}

/// Target boundary: circle or rectangle scaled by S about the target center.
fn boundary_kind(input: &DetailInput) -> EntityKind {
    match input.window {
        DetailWindow::Circle { radius } => EntityKind::Circle(DocCircle { center: input.target.to3(0.0), radius: radius * input.scale }),
        DetailWindow::Rect { width, height } => {
            let (hw, hh) = (width * input.scale / 2.0, height * input.scale / 2.0);
            let pts = [Vec2::new(-hw, -hh), Vec2::new(hw, -hh), Vec2::new(hw, hh), Vec2::new(-hw, hh)];
            closed_poly(&pts, input.target)
        }
    }
}

fn insert_detail(s: &mut Session, input: &DetailInput, res: &DetailResult) -> Result<Vec<cadcraft_doc::Handle>> {
    ensure_layers(s)?;
    let mut handles = Vec::new();
    // Scaled, clipped geometry on its own layer (KSP_DETAIL).
    for shape in &res.scaled {
        if let Some(kind) = shape_kind(shape) {
            handles.push(s.add_entity_on(kind, Some(LAYER_DETAIL))?);
        }
    }
    // Target boundary on KSP_DETAIL, callout on KSP_DIM.
    handles.push(s.add_entity_on(boundary_kind(input), Some(LAYER_DETAIL))?);
    handles.push(s.add_entity_on(callout_kind(input), Some(LAYER_DIM))?);
    // Label letter and detail title from the review drawing's label list (already positioned).
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    for t in &res.drawing.labels {
        let kind = make_text(s, &style, t.at, &t.text, t.height, t.rotation, (HAlign::Left, VAlign::Baseline));
        handles.push(s.add_entity_on(kind, Some(LAYER_TEXT))?);
    }
    Ok(handles)
}

/// Create/update the detail's dim style (DIMLFAC = 1/S) and make it current.
fn apply_dimlfac(s: &mut Session, res: &DetailResult) -> Result<()> {
    let d = s.doc_mut()?;
    let current = d.header.str("DIMSTYLE", "Standard");
    let mut style = d.dim_style(&current).cloned().unwrap_or_default();
    style.name = res.dim_style.clone();
    style.linear_factor = res.dimlfac;
    match d.dim_styles.by_name_mut(&res.dim_style) {
        Some(existing) => *existing = style,
        None => d.dim_styles.push(style),
    }
    d.header.set_str("DIMSTYLE", &res.dim_style);
    d.sync_dim_vars();
    d.header.set("DIMLFAC", HVal::Real(res.dimlfac));
    // Existing dimensions are untouched; only dimensions drawn from now on take the new style.
    Ok(())
}

fn run_detail(s: &mut Session, p: &Value) -> Result<Value> {
    let input = parse_detail_params(p).map_err(|m| bad("detailview", m))?;
    let shapes = source_shapes(s.doc()?);
    let res = build_detail(&input, &shapes).map_err(|m| bad("detailview", m))?;
    let handles = insert_detail(s, &input, &res)?;
    apply_dimlfac(s, &res)?;
    let boundary_half = match input.window {
        DetailWindow::Circle { radius } => radius * input.scale,
        DetailWindow::Rect { width, height } => width.max(height) * input.scale / 2.0,
    };
    let mut m = Map::new();
    m.insert("label".into(), json!(input.label));
    m.insert("scale".into(), json!(input.scale));
    m.insert("scaleLabel".into(), json!(scale_label(input.scale)));
    m.insert("title".into(), json!(res.text));
    m.insert("dimlfac".into(), json!(res.dimlfac));
    m.insert("dimStyle".into(), json!(res.dim_style));
    m.insert("source".into(), json!([input.source.x, input.source.y]));
    m.insert("target".into(), json!([input.target.x, input.target.y]));
    m.insert(
        "window".into(),
        match input.window {
            DetailWindow::Circle { radius } => json!({ "kind": "circle", "radius": radius }),
            DetailWindow::Rect { width, height } => json!({ "kind": "rect", "width": width, "height": height }),
        },
    );
    m.insert("boundaryHalfSize".into(), json!(boundary_half));
    m.insert("sourceShapes".into(), json!(shapes.len()));
    m.insert("scaledShapes".into(), json!(res.scaled.len()));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    m.insert("bounds".into(), json!([res.drawing.bounds.min.x, res.drawing.bounds.min.y, res.drawing.bounds.max.x, res.drawing.bounds.max.y]));
    s.echo(format!(
        "상세 {} ({}): 형상 {}개 확대 · DIMLFAC = {} · 치수 스타일 {}",
        input.label,
        scale_label(input.scale),
        res.scaled.len(),
        res.dimlfac,
        res.dim_style
    ));
    Ok(Value::Object(m))
}

/// Command specifications of `detailview` / `ksdetail`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("detailview", "Detail view with DIMLFAC compensation...", run_detail)
            .alias(&["ksdetail", "detail"])
            .params(
                "{source: [x, y] (source region center), radius?: mm (circle window) | width?, height?: mm (rect window) | window?: circle|rect, target: [x, y] (detail center), scale?: number or \"2:1\"|\"5:1\" (default 2), label?: A|B|... (default A), textHeight?: mm (default 3.5), title?: override} → {label, scale, scaleLabel, title, dimlfac (1/scale), dimStyle (KS_DETAIL_<label>_<S:1>), source, target, window, boundaryHalfSize, sourceShapes, scaledShapes, handles, bounds}. Copies/clips intersecting lines, circles, arcs and polylines from the source region (KSP_DETAIL/KSP_DIM/KSP_TEXT layers skipped) scaled by `scale` into the target boundary circle/box on layer KSP_DETAIL, draws the callout circle + label on the source and the title \"상세 A (2:1)\" below it, and makes a dimension style with DIMLFAC = 1/scale current so dimensions drawn on the detail view show true 1:1 mm values. Without parameters the app opens the detail-view palette",
            ),
    ]
}
