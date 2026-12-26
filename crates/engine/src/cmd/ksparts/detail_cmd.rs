//! `detailview`(별칭 `ksdetail`, `detail`) 명령 — 상세도 삽입과 DIMLFAC 자동 보정.
//!
//! 도면의 원본 영역(원/직사각형)에 걸리는 선·원·원호·폴리라인을 [`super::detail`] 로 클리핑·확대해
//! `KSP_DETAIL` 레이어에 복사한다. 원본 영역에는 지시 원(또는 상자)과 라벨(`A`, `B`, …)을,
//! 대상 경계 아래에는 표제 `"상세 A (2:1)"` 를 그린다.
//!
//! **INSERT 블록 확장**: KS 부품은 기본적으로 `BLOCK`/`INSERT`(+속성) 로 들어가므로, 원본 형상을
//! 모을 때 `INSERT` 를 블록 정의로 따라 들어가(삽입점·회전·배율·블록 기준점 반영, 중첩 블록은
//! 최대 [`MAX_BLOCK_DEPTH`] 단계까지) 안의 선·원·원호·폴리라인을 원본 모양으로 펼친다. 영역 안에
//! 확대할 도형이 하나도 없으면 빈 상세도(겹친 빈 원)를 만들지 않고 오류로 알린다.
//!
//! **마우스 지정**: `detailview` 를 인자 없이 시작하면(앱의 `도면에서 영역 지정` 버튼, 또는 명령어
//! 입력) 도면을 클릭해 원본 중심 → 테두리(반지름)/반대쪽 모서리 → 배치 중심 순서로 지정한다.
//! 진행 상태는 [`DetailPickHandle`] 로 팔레트와 공유하며, 세 번째 단계에서는 커서 자리에 확대
//! 결과를 미리 보여 주고 Enter 로 겹치지 않는 추천 위치([`suggested_target`])를 받는다.
//!
//! **DIMLFAC**: 상세도 위의 길이는 실제보다 S배 크므로, 이 명령은 현재 치수 스타일을 바탕으로
//! `KS_DETAIL_<라벨>_<S:1>` 스타일을 만들어 `linearFactor`(DIMLFAC) = 1/S 로 두고 현재 치수
//! 스타일(`DIMSTYLE`)로 지정한다. 헤더 `DIMLFAC` 도 1/S 로 기록되므로, 이후 상세도에 그리는 치수는
//! 확대된 길이를 재더라도 실제 1:1 mm 값으로 표시된다(치수 스타일을 바꾸면 다른 치수에 영향이 간다).
//! CADCraft 의 `Dimension.overrides["linearFactor"]` 와 `DimStyle.linear_factor` 가 DIMLFAC 이다.

use std::sync::{Arc, Mutex};

use cadcraft_doc::{Arc as DocArc, Circle as DocCircle, Drawing, Entity, EntityKind, HAlign, HVal, Line as DocLine, LwPolyline, VAlign};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Map, Value, json};

use super::detail::{
    DetailInput, DetailResult, DetailShape, DetailWindow, build_detail, callout_leader, num_text, parse_detail_params, parse_scale_value,
    scale_label, suggested_target,
};
use super::{LAYER_DETAIL, LAYER_DIM, LAYER_TEXT, ensure_layers};
use crate::cmd::draw::make_text;
use crate::cmd::{CommandSpec, bad};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

/// How many block references deep the source geometry is followed (guards against a block that
/// inserts itself, directly or through other blocks).
pub const MAX_BLOCK_DEPTH: usize = 8;

/// Error text when the selected window holds no geometry to magnify (command path).
pub const NO_SHAPES_MESSAGE: &str =
    "선택 영역 안에 확대할 도형이 없습니다 — 원본 영역 안에 선·원·원호·폴리라인(블록 INSERT 내부 포함)이 있는지 확인하세요";

/// Shorter message echoed while picking a region before the placement step.
pub const NO_SHAPES_IN_WINDOW: &str = "선택 영역 안에 확대할 도형이 없습니다 — 원본 영역을 다시 지정하세요";

// ---------------------------------------------------------------------------------------------
// Source geometry (model space, INSERT blocks expanded)
// ---------------------------------------------------------------------------------------------

/// Append the drawable geometry of `e` (lines, circles, arcs, polylines) as [`DetailShape`]s.
/// A block reference (`INSERT`) is followed into its block definition: every entity of the
/// block is placed by the reference (translation, rotation, scale, block base point) and
/// collected instead, and a nested reference is followed the same way up to
/// [`MAX_BLOCK_DEPTH`] levels. Text, dimension and hatch entities are not detail geometry.
fn push_geometry(d: &Drawing, e: &Entity, depth: usize, out: &mut Vec<DetailShape>) {
    let layer = e.common.layer.as_str();
    // A detail view's own boundary is never source geometry, even inside a block.
    if layer.eq_ignore_ascii_case(LAYER_DETAIL) {
        return;
    }
    if let Some(l) = d.layer(layer)
        && (!l.on || l.frozen)
    {
        return;
    }
    match &e.kind {
        EntityKind::Insert(ins) => {
            if depth >= MAX_BLOCK_DEPTH {
                return;
            }
            let Some(blk) = d.block(&ins.block) else { return };
            let m = ins.transform(blk.base.xy());
            for be in blk.entities.iter() {
                let mut placed = (**be).clone();
                placed.kind.transform(&m);
                push_geometry(d, &placed, depth + 1, out);
            }
        }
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

/// Source geometry of the model space that a detail view may copy.
///
/// Top-level entities on `KSP_DETAIL`/`KSP_TEXT`/`KSP_DIM` are skipped (previous detail views,
/// their labels, callout circles and dimensions), and so are entities on a layer that is off or
/// frozen. `INSERT` block references (KS parts inserted as blocks) are expanded recursively —
/// inside a block the part's own `KSP_DIM`/`KSP_CENTER`/`KSP_THIN` geometry is part of the part
/// and is kept.
fn source_shapes(d: &Drawing) -> Vec<DetailShape> {
    let mut out = Vec::new();
    for e in d.model.iter() {
        let layer = e.common.layer.as_str();
        if layer.eq_ignore_ascii_case(LAYER_DETAIL) || layer.eq_ignore_ascii_case(LAYER_TEXT) || layer.eq_ignore_ascii_case(LAYER_DIM) {
            continue;
        }
        push_geometry(d, e, 0, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Entities of a detail view
// ---------------------------------------------------------------------------------------------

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

/// Leader line between the source callout and the detail boundary (only when there is a clear gap).
fn leader_kind(input: &DetailInput) -> Option<EntityKind> {
    callout_leader(input).map(|(a, b)| EntityKind::Line(DocLine { a: a.to3(0.0), b: b.to3(0.0) }))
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
    // Target boundary on KSP_DETAIL, callout and its leader to the detail on KSP_DIM.
    handles.push(s.add_entity_on(boundary_kind(input), Some(LAYER_DETAIL))?);
    handles.push(s.add_entity_on(callout_kind(input), Some(LAYER_DIM))?);
    if let Some(kind) = leader_kind(input) {
        handles.push(s.add_entity_on(kind, Some(LAYER_DIM))?);
    }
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

/// Build, insert and record one detail view: refuses (without drawing anything) when the selected
/// window holds no geometry, so an empty boundary/callout pair never lands on the drawing.
fn execute_detail(s: &mut Session, input: &DetailInput) -> Result<Value> {
    let shapes = source_shapes(s.doc()?);
    let res = build_detail(input, &shapes).map_err(|m| bad("detailview", m))?;
    if res.scaled.is_empty() {
        return Err(bad("detailview", NO_SHAPES_MESSAGE));
    }
    let handles = insert_detail(s, input, &res)?;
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

fn run_detail(s: &mut Session, p: &Value) -> Result<Value> {
    let input = parse_detail_params(p).map_err(|m| bad("detailview", m))?;
    execute_detail(s, &input)
}

// ---------------------------------------------------------------------------------------------
// Interactive pick: source center/edge (or corners) → placement center
// ---------------------------------------------------------------------------------------------

/// Progress of an interactive detail-view pick, shared with the palette that started it
/// ([`Session::start_detail_pick`]).
#[derive(Clone, Debug, Default)]
pub struct DetailPickStatus {
    /// Current step: 1 = source center (circle) / first corner (rect), 2 = radius / opposite
    /// corner, 3 = placement center; 0 once finished.
    pub step: u8,
    /// The pick ended (created, cancelled or failed).
    pub finished: bool,
    /// Ended by Esc (or Enter before the placement step).
    pub cancelled: bool,
    /// `detailview` result JSON when the detail was created.
    pub result: Option<Value>,
    /// Why the detail was not created.
    pub error: Option<String>,
    /// Latest note while picking (e.g. the window held no geometry).
    pub message: Option<String>,
}

/// Shared handle of a running interactive detail pick.
pub type DetailPickHandle = Arc<Mutex<DetailPickStatus>>;

fn new_pick_handle() -> DetailPickHandle {
    Arc::new(Mutex::new(DetailPickStatus { step: 1, ..Default::default() }))
}

/// The numeric settings an interactive pick starts from (the palette's fine-tuning fields).
struct PickTemplate {
    rect: bool,
    scale: f64,
    label: String,
    text_height: f64,
}

impl PickTemplate {
    fn from_params(p: &Value) -> Result<Self> {
        let rect = match p.get("window").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("rect" | "rectangle" | "box" | "직사각형" | "사각") => true,
            Some("circle" | "circular" | "원" | "원형") | None => {
                p.get("radius").is_none() && p.get("width").is_some() && p.get("height").is_some()
            }
            Some(other) => return Err(bad("detailview", format!("알 수 없는 `window` `{other}`: circle, rect"))),
        };
        let scale = match p.get("scale").or_else(|| p.get("magnify")).or_else(|| p.get("magnification")) {
            None | Some(Value::Null) => 2.0,
            Some(v) => parse_scale_value(v)
                .ok_or_else(|| bad("detailview", "`scale`은(는) 1보다 큰 배율 숫자(2, 5) 또는 비율 문자열(2:1, 5:1)이어야 합니다"))?,
        };
        if !(scale.is_finite() && scale > 0.0 && scale <= 100.0) {
            return Err(bad("detailview", format!("배율은 0보다 크고 100 이하여야 합니다 (입력: {scale})")));
        }
        let text_height = match p.get("textHeight").or_else(|| p.get("titleHeight")) {
            None | Some(Value::Null) => 3.5,
            Some(v) => {
                v.as_f64().filter(|f| f.is_finite() && *f > 0.0).ok_or_else(|| bad("detailview", "`textHeight`은(는) 0보다 큰 숫자여야 합니다"))?
            }
        };
        let label = p.get("label").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("A").to_string();
        Ok(PickTemplate { rect, scale, label, text_height })
    }
}

enum PickStage {
    /// Waiting for the source center (circle) or first corner (rect).
    Start,
    /// Circle: the center is picked; the next point sets the radius.
    Radius { center: Vec2 },
    /// Rect: the first corner is picked; the next point is the opposite corner.
    Corner { first: Vec2 },
    /// The source window is fixed; the next point is the placement center. `shapes` are the
    /// model shapes collected once for the preview at every cursor position.
    Place { input: DetailInput, shapes: Vec<DetailShape> },
}

struct DetailPick {
    template: PickTemplate,
    status: DetailPickHandle,
    stage: PickStage,
}

impl DetailPick {
    fn new(template: PickTemplate, status: DetailPickHandle) -> Self {
        DetailPick { template, status, stage: PickStage::Start }
    }

    fn update(&self, f: impl FnOnce(&mut DetailPickStatus)) {
        if let Ok(mut st) = self.status.lock() {
            f(&mut st);
        }
    }

    fn finish_ok(&self, v: Value) {
        self.update(|st| {
            st.finished = true;
            st.cancelled = false;
            st.step = 0;
            st.result = Some(v);
            st.error = None;
            st.message = None;
        });
    }

    fn finish_cancel(&self) {
        self.update(|st| {
            if !st.finished {
                st.finished = true;
                st.cancelled = true;
                st.step = 0;
            }
        });
    }

    /// The source window is fixed: check that it holds geometry, then wait for the placement.
    /// On an empty window the pick goes back to the start (returns the error the command line
    /// echoes, so the user picks the region again).
    fn window_fixed(&mut self, s: &mut Session, source: Vec2, window: DetailWindow) -> Result<Step> {
        let input = DetailInput {
            source,
            window,
            target: source,
            scale: self.template.scale,
            label: self.template.label.clone(),
            text_height: self.template.text_height,
            title: None,
        };
        let shapes = source_shapes(s.doc()?);
        let res = build_detail(&input, &shapes).map_err(|m| bad("detailview", m))?;
        if res.scaled.is_empty() {
            self.stage = PickStage::Start;
            self.update(|st| {
                st.step = 1;
                st.message = Some(NO_SHAPES_IN_WINDOW.to_string());
            });
            return Err(bad("detailview", NO_SHAPES_IN_WINDOW));
        }
        self.stage = PickStage::Place { input, shapes };
        self.update(|st| {
            st.step = 3;
            st.message = None;
            st.error = None;
        });
        Ok(Step::Continue)
    }

    fn place(&mut self, s: &mut Session, input: DetailInput) -> Result<Step> {
        match execute_detail(s, &input) {
            Ok(v) => {
                self.finish_ok(v);
                Ok(Step::Done)
            }
            Err(e) => {
                let msg = match &e {
                    EngineError::BadParams { msg, .. } => msg.clone(),
                    other => other.to_string(),
                };
                self.stage = PickStage::Start;
                self.update(|st| {
                    st.step = 1;
                    st.error = Some(msg.clone());
                    st.message = Some(msg);
                });
                Err(e)
            }
        }
    }
}

impl Interactive for DetailPick {
    fn name(&self) -> &'static str {
        "DETAILVIEW"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match &self.stage {
            PickStage::Start if self.template.rect => Prompt::new("Specify detail source first corner (Esc to cancel)", Accept::POINT),
            PickStage::Start => Prompt::new("Specify detail source center (Esc to cancel)", Accept::POINT),
            PickStage::Radius { center } => Prompt::new("Specify detail source radius (Esc to cancel)", Accept::POINT).base(*center).distance(),
            PickStage::Corner { first } => Prompt::new("Specify detail source opposite corner (Esc to cancel)", Accept::POINT).corner(*first),
            PickStage::Place { input, .. } => {
                let t = suggested_target(input.source, &input.window, input.scale);
                Prompt::new("Specify detail placement center (Esc to cancel, Enter = suggested)", Accept::POINT).default(format!(
                    "{},{}",
                    num_text(t.x, 2),
                    num_text(t.y, 2)
                ))
            }
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Cancel => {
                self.finish_cancel();
                Ok(Step::Cancel)
            }
            Input::Enter => {
                let stage = std::mem::replace(&mut self.stage, PickStage::Start);
                match stage {
                    // Enter accepts the suggested, non-overlapping placement shown as the default.
                    PickStage::Place { input, .. } => {
                        let mut input = input;
                        input.target = suggested_target(input.source, &input.window, input.scale);
                        self.place(s, input)
                    }
                    _ => {
                        self.finish_cancel();
                        Ok(Step::Cancel)
                    }
                }
            }
            Input::Point(p) => match std::mem::replace(&mut self.stage, PickStage::Start) {
                PickStage::Start => {
                    if self.template.rect {
                        self.stage = PickStage::Corner { first: p };
                    } else {
                        self.stage = PickStage::Radius { center: p };
                    }
                    self.update(|st| st.step = 2);
                    Ok(Step::Continue)
                }
                PickStage::Radius { center } => {
                    let r = (p - center).len();
                    self.stage = PickStage::Radius { center };
                    if !(r.is_finite() && r > 1e-6) {
                        return Err(bad("detailview", "원본 창 반지름이 0입니다 — 원본 중심에서 떨어진 테두리 지점을 클릭하세요"));
                    }
                    self.window_fixed(s, center, DetailWindow::Circle { radius: r })
                }
                PickStage::Corner { first } => {
                    let (w, h) = ((p.x - first.x).abs(), (p.y - first.y).abs());
                    self.stage = PickStage::Corner { first };
                    if !(w.is_finite() && h.is_finite() && w > 1e-6 && h > 1e-6) {
                        return Err(bad("detailview", "원본 창 폭·높이가 0입니다 — 첫 모서리와 다른 지점을 클릭하세요"));
                    }
                    let source = Vec2::new((first.x + p.x) / 2.0, (first.y + p.y) / 2.0);
                    self.window_fixed(s, source, DetailWindow::Rect { width: w, height: h })
                }
                PickStage::Place { input, .. } => {
                    let mut input = input;
                    input.target = p;
                    self.place(s, input)
                }
            },
            _ => Ok(Step::Continue),
        }
    }

    fn cancelled(&mut self, _s: &mut Session) {
        self.finish_cancel();
    }

    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        match &self.stage {
            PickStage::Start => Vec::new(),
            PickStage::Radius { center } => {
                let r = (cursor - *center).len();
                if r > 1e-9 { vec![EntityKind::Circle(DocCircle { center: center.to3(0.0), radius: r })] } else { Vec::new() }
            }
            PickStage::Corner { first } => {
                let pts = [*first, Vec2::new(cursor.x, first.y), cursor, Vec2::new(first.x, cursor.y)];
                vec![closed_poly(&pts, Vec2::ZERO)]
            }
            PickStage::Place { input, shapes } => {
                let mut inp = input.clone();
                inp.target = cursor;
                let Ok(res) = build_detail(&inp, shapes) else { return Vec::new() };
                let mut out: Vec<EntityKind> = res.scaled.iter().filter_map(shape_kind).collect();
                out.push(boundary_kind(&inp));
                out.push(callout_kind(&inp));
                if let Some(kind) = leader_kind(&inp) {
                    out.push(kind);
                }
                let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
                for t in &res.drawing.labels {
                    out.push(make_text(s, &style, t.at, &t.text, t.height, t.rotation, (HAlign::Left, VAlign::Baseline)));
                }
                out
            }
        }
    }
}

impl Session {
    /// Start the interactive detail-view pick: the source center (circle) or first corner (rect),
    /// then the edge/opposite corner that sets the window, then the placement center (Enter takes
    /// the suggested non-overlapping spot). `params` are the palette's current settings (window
    /// kind, `scale`, `label`, `textHeight`); `source`/`target`/`radius` are ignored and come
    /// from the clicks. The returned handle carries the progress and the resulting `detailview`
    /// JSON to the palette.
    pub fn start_detail_pick(&mut self, params: &Value) -> Result<DetailPickHandle> {
        let template = PickTemplate::from_params(params)?;
        let status = new_pick_handle();
        let enabled = crate::find_command("detailview").map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled);
        self.launch_interactive("detailview", enabled, Box::new(DetailPick::new(template, status.clone())))?;
        Ok(status)
    }
}

/// Interactive factory of the `detailview` command (typed without parameters, e.g. Enter repeat):
/// starts the same pick flow with default settings.
fn detail_pick_factory(_s: &Session) -> Result<Box<dyn Interactive>> {
    let template = PickTemplate::from_params(&Value::Null)?;
    Ok(Box::new(DetailPick::new(template, new_pick_handle())))
}

/// Command specifications of `detailview` / `ksdetail`.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("detailview", "Detail view with DIMLFAC compensation...", run_detail)
            .alias(&["ksdetail", "detail"])
            .interactive(detail_pick_factory)
            .params(
                "{source: [x, y] (source region center), radius?: mm (circle window) | width?, height?: mm (rect window) | window?: circle|rect, target: [x, y] (detail center), scale?: number or \"2:1\"|\"5:1\" (default 2), label?: A|B|... (default A), textHeight?: mm (default 3.5), title?: override} → {label, scale, scaleLabel, title, dimlfac (1/scale), dimStyle (KS_DETAIL_<label>_<S:1>), source, target, window, boundaryHalfSize, sourceShapes, scaledShapes, handles, bounds}. Copies/clips intersecting lines, circles, arcs and polylines from the source region (KSP_DETAIL/KSP_DIM/KSP_TEXT layers skipped; INSERT blocks expanded recursively up to 8 levels) scaled by `scale` into the target boundary circle/box on layer KSP_DETAIL, draws the callout circle + label on the source and the title \"상세 A (2:1)\" below it, and makes a dimension style with DIMLFAC = 1/scale current so dimensions drawn on the detail view show true 1:1 mm values. With no geometry inside the window nothing is drawn and an error is returned. Without parameters the app opens the detail-view palette; typed on the command line it picks the window and placement on the drawing",
            ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    use cadcraft_doc::Block;
    use cadcraft_geom::Vec3;

    fn new_session() -> Session {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s
    }

    fn model_len(s: &Session) -> usize {
        s.doc().unwrap().model.iter().count()
    }

    fn detail_layer_len(s: &Session) -> usize {
        s.doc().unwrap().model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(LAYER_DETAIL)).count()
    }

    fn add_line(s: &mut Session, a: (f64, f64), b: (f64, f64)) {
        let kind = EntityKind::Line(DocLine { a: Vec2::new(a.0, a.1).to3(0.0), b: Vec2::new(b.0, b.1).to3(0.0) });
        s.add_entity_on(kind, Some("0")).unwrap();
    }

    /// A block `B` with one line and one circle, inserted at `at` with rotation `deg` and scale `sc`.
    fn add_block(s: &mut Session, name: &str, at: (f64, f64), deg: f64, sc: f64) -> cadcraft_doc::Handle {
        let mut b = Block::new(name);
        let l = EntityKind::Line(DocLine { a: Vec2::new(0.0, 0.0).to3(0.0), b: Vec2::new(10.0, 0.0).to3(0.0) });
        let c = EntityKind::Circle(DocCircle { center: Vec2::new(10.0, 10.0).to3(0.0), radius: 4.0 });
        for k in [l, c] {
            b.entities.push(Entity { handle: s.doc_mut().unwrap().new_handle(), common: Default::default(), kind: k });
        }
        s.doc_mut().unwrap().blocks.insert(name.to_string(), Arc::new(b));
        let kind = EntityKind::Insert(cadcraft_doc::Insert {
            block: name.to_string(),
            insert: Vec2::new(at.0, at.1).to3(0.0),
            scale: Vec3::new(sc, sc, sc),
            rotation: deg.to_radians(),
            ..Default::default()
        });
        s.add_entity_on(kind, Some("KSP_PART")).unwrap()
    }

    #[test]
    fn insert_blocks_are_expanded_with_their_placement_and_magnified() {
        // Block at (100, 0), rotated 90°, scale 2: the line (0,0)-(10,0) becomes (100,0)-(100,20)
        // and the circle at (10,10) r=4 becomes (80,20) r=8.
        let mut s = new_session();
        add_block(&mut s, "B_GEOM", (100.0, 0.0), 90.0, 2.0);
        // Window around (90, 15) radius 20 catches the placed line and circle.
        let r = s.execute("detailview", &json!({ "source": [90, 15], "radius": 20, "target": [200, 0], "scale": 2, "label": "A" })).unwrap();
        assert!(r["scaledShapes"].as_u64().unwrap() >= 2, "block geometry was expanded: {r}");
        let d = s.doc().unwrap();
        let detail: Vec<_> = d.model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(LAYER_DETAIL)).collect();
        // The circle placed at (80,20) r=8, clipped by the window circle(r=20 at (90,15)) — it lies
        // wholly inside (distance 11.18 + 8 = 19.18 < 20) — then scaled ×2 about (90,15)→(200,0):
        // centre (200 + (80-90)*2, (20-15)*2) = (180, 10), radius 16.
        assert!(
            detail.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c)
                if (c.center.x - 180.0).abs() < 1e-6 && (c.center.y - 10.0).abs() < 1e-6 && (c.radius - 16.0).abs() < 1e-6)),
            "scaled circle from the block at (180,10) r=16"
        );
        // The line runs from (100,0) to (100,20): scaled points (200 + 20, -30) and (200 + 20, 10).
        assert!(
            detail.iter().any(|e| match &e.kind {
                EntityKind::Line(l) => {
                    let (a, b) = (l.a.xy(), l.b.xy());
                    let near = |p: Vec2, x: f64, y: f64| (p.x - x).abs() < 1e-6 && (p.y - y).abs() < 1e-6;
                    (near(a, 220.0, -30.0) && near(b, 220.0, 10.0)) || (near(a, 220.0, 10.0) && near(b, 220.0, -30.0))
                }
                _ => false,
            }),
            "scaled line from the block at x=220"
        );
    }

    #[test]
    fn nested_inserts_are_expanded_and_cycles_are_bounded() {
        let mut s = new_session();
        // Inner block: a vertical line (0,0)-(0,5).
        let mut inner = Block::new("B_INNER");
        let l = EntityKind::Line(DocLine { a: Vec2::new(0.0, 0.0).to3(0.0), b: Vec2::new(0.0, 5.0).to3(0.0) });
        inner.entities.push(Entity { handle: s.doc_mut().unwrap().new_handle(), common: Default::default(), kind: l });
        s.doc_mut().unwrap().blocks.insert("B_INNER".into(), Arc::new(inner));
        // Outer block: an INSERT of B_INNER moved to (50, 0).
        let mut outer = Block::new("B_OUTER");
        let ins = EntityKind::Insert(cadcraft_doc::Insert {
            block: "B_INNER".into(),
            insert: Vec2::new(50.0, 0.0).to3(0.0),
            scale: Vec3::new(1.0, 1.0, 1.0),
            ..Default::default()
        });
        outer.entities.push(Entity { handle: s.doc_mut().unwrap().new_handle(), common: Default::default(), kind: ins });
        s.doc_mut().unwrap().blocks.insert("B_OUTER".into(), Arc::new(outer));
        let kind = EntityKind::Insert(cadcraft_doc::Insert { block: "B_OUTER".into(), ..Default::default() });
        s.add_entity_on(kind, Some("KSP_PART")).unwrap();
        let r = s.execute("detailview", &json!({ "source": [50, 2.5], "radius": 10, "target": [100, 0], "scale": 2, "label": "A" })).unwrap();
        assert!(r["scaledShapes"].as_u64().unwrap() >= 1, "nested insert geometry: {r}");
        // Scaled line from (50,0)-(50,5) about (50,2.5) → (100,-5)-(100,5).
        let d = s.doc().unwrap();
        assert!(d.model.iter().any(|e| e.common.layer.eq_ignore_ascii_case(LAYER_DETAIL)
            && matches!(&e.kind, EntityKind::Line(l)
            if (l.a.xy() - Vec2::new(100.0, -5.0)).len() < 1e-6 && (l.b.xy() - Vec2::new(100.0, 5.0)).len() < 1e-6)));
    }

    #[test]
    fn a_self_referencing_block_stops_at_the_depth_cap() {
        let mut s = new_session();
        // B_SELF inserts itself: must not recurse forever, and must find no geometry.
        let mut b = Block::new("B_SELF");
        let ins = EntityKind::Insert(cadcraft_doc::Insert { block: "B_SELF".into(), ..Default::default() });
        b.entities.push(Entity { handle: s.doc_mut().unwrap().new_handle(), common: Default::default(), kind: ins });
        s.doc_mut().unwrap().blocks.insert("B_SELF".into(), Arc::new(b));
        let kind = EntityKind::Insert(cadcraft_doc::Insert { block: "B_SELF".into(), ..Default::default() });
        s.add_entity_on(kind, Some("KSP_PART")).unwrap();
        let err = s.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [50, 0] })).unwrap_err().to_string();
        assert!(err.contains("확대할 도형이 없습니다"), "{err}");
    }

    #[test]
    fn zero_shapes_is_refused_without_drawing_empty_circles() {
        let mut s = new_session();
        add_line(&mut s, (200.0, 200.0), (260.0, 200.0));
        let before = model_len(&s);
        let err = s.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [50, 0] })).unwrap_err().to_string();
        assert!(err.contains("확대할 도형이 없습니다"), "{err}");
        assert_eq!(model_len(&s), before, "nothing inserted for an empty window");
        assert_eq!(detail_layer_len(&s), 0);
        assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", ""), "Standard", "no detail dim style made");
    }

    #[test]
    fn ksparts_block_part_is_magnified_by_detailview() {
        // The user's failing case: a KS bolt inserted as a BLOCK/INSERT and a detail view over it.
        let mut s = new_session();
        let info = s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "12", "L": 50, "at": [0, 0] })).unwrap();
        assert_eq!(info["block"], json!(true), "inserted as a block");
        let b = info["bounds"].as_array().unwrap();
        let (minx, miny, maxx, maxy) = (b[0].as_f64().unwrap(), b[1].as_f64().unwrap(), b[2].as_f64().unwrap(), b[3].as_f64().unwrap());
        let center = [(minx + maxx) / 2.0, (miny + maxy) / 2.0];
        let radius = ((maxx - minx).max(maxy - miny) / 2.0) + 2.0;
        let r = s.execute("detailview", &json!({ "source": center, "radius": radius, "target": [200, 0], "scale": 2, "label": "A" })).unwrap();
        let scaled = r["scaledShapes"].as_u64().unwrap();
        assert!(scaled > 0, "geometry inside the KS part block was found and magnified: {r}");
        assert!(detail_layer_len(&s) > 1);
    }

    #[test]
    fn interactive_pick_reads_center_edge_and_placement() {
        let mut s = new_session();
        add_line(&mut s, (-20.0, 0.0), (20.0, 0.0));
        let handle = s.start_detail_pick(&json!({ "window": "circle", "scale": 2, "label": "A", "textHeight": 3.5 })).unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("detailview"));
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source center (Esc to cancel)");
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(handle.lock().unwrap().step, 2);
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source radius (Esc to cancel)");
        // A point on the edge sets the radius (10).
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        let prompt = s.current_prompt().unwrap();
        assert_eq!(prompt.message, "Specify detail placement center (Esc to cancel, Enter = suggested)");
        // Suggested placement for r=10 ×2: 0 + 10 + 20 + 20 = 50.
        assert_eq!(prompt.default.as_deref(), Some("50,0"));
        let before = model_len(&s);
        s.input(Input::Point(Vec2::new(80.0, 0.0))).unwrap();
        assert!(s.running.is_none(), "the command ends after the placement click");
        let st = handle.lock().unwrap().clone();
        assert!(st.finished && st.result.is_some() && st.error.is_none());
        let res = st.result.unwrap();
        assert_eq!(res["source"], json!([0.0, 0.0]));
        assert_eq!(res["target"], json!([80.0, 0.0]));
        assert_eq!(res["window"], json!({ "kind": "circle", "radius": 10.0 }));
        assert_eq!(res["dimStyle"], json!("KS_DETAIL_A_2_1"));
        assert!(res["scaledShapes"].as_u64().unwrap() >= 1);
        assert!(model_len(&s) > before);
    }

    #[test]
    fn interactive_pick_rect_window_and_enter_accepts_the_suggested_spot() {
        let mut s = new_session();
        add_line(&mut s, (-30.0, 0.0), (30.0, 0.0));
        let handle = s.start_detail_pick(&json!({ "window": "rect", "scale": 3, "label": "B" })).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source first corner (Esc to cancel)");
        s.input(Input::Point(Vec2::new(-10.0, -5.0))).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source opposite corner (Esc to cancel)");
        s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
        // Window 20×10 centered (0,0), ×3: suggested 0 + 10 + 30 + 20 = 60.
        assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("60,0"));
        s.input(Input::Enter).unwrap();
        let st = handle.lock().unwrap().clone();
        assert!(st.finished && st.result.is_some(), "{st:?}");
        let res = st.result.unwrap();
        assert_eq!(res["window"], json!({ "kind": "rect", "width": 20.0, "height": 10.0 }));
        assert_eq!(res["source"], json!([0.0, 0.0]));
        assert_eq!(res["target"], json!([60.0, 0.0]));
        assert_eq!(res["dimStyle"], json!("KS_DETAIL_B_3_1"));
    }

    #[test]
    fn interactive_pick_reprompts_and_reports_an_empty_window() {
        let mut s = new_session();
        add_line(&mut s, (200.0, 200.0), (260.0, 200.0));
        let handle = s.start_detail_pick(&json!({ "window": "circle", "scale": 2 })).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Edge click over the empty area: the command reports it and goes back to step 1.
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("detailview"));
        assert_eq!(handle.lock().unwrap().step, 1);
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source center (Esc to cancel)");
        assert!(s.log.iter().any(|l| l.contains("확대할 도형이 없습니다")), "warning echoed: {:?}", s.log.last());
        assert_eq!(detail_layer_len(&s), 0, "no empty detail circles drawn");
        // Esc cancels and finishes the handle.
        s.cancel();
        let st = handle.lock().unwrap().clone();
        assert!(st.finished && st.cancelled && st.result.is_none());
    }

    #[test]
    fn interactive_pick_rejects_zero_radius_and_preview_follows_the_cursor() {
        let mut s = new_session();
        add_line(&mut s, (-20.0, 0.0), (20.0, 0.0));
        let _h = s.start_detail_pick(&json!({ "window": "circle", "scale": 2 })).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Hovering at radius 10 previews the callout circle.
        let pv = s.preview(Vec2::new(10.0, 0.0));
        assert!(pv.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if (c.radius - 10.0).abs() < 1e-9)));
        // A click on the center itself gives radius 0 → refused, still waiting for the radius.
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source radius (Esc to cancel)");
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        let pv = s.preview(Vec2::new(80.0, 0.0));
        assert!(
            pv.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if (c.center.x - 80.0).abs() < 1e-9 && (c.radius - 20.0).abs() < 1e-9)),
            "boundary preview at cursor"
        );
        assert!(
            pv.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if c.center.x.abs() < 1e-9 && (c.radius - 10.0).abs() < 1e-9)),
            "callout preview at source"
        );
        s.cancel();
    }

    #[test]
    fn leader_line_joins_callout_and_boundary_only_when_they_are_apart() {
        let mut s = new_session();
        add_line(&mut s, (-20.0, 0.0), (20.0, 0.0));
        // r=10 at source (0,0), target (80,0) ×2: callout edge x=10, boundary edge x=60 → leader 10..60.
        s.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [80, 0], "scale": 2, "label": "A" })).unwrap();
        let d = s.doc().unwrap();
        assert!(
            d.model.iter().any(|e| e.common.layer.eq_ignore_ascii_case(LAYER_DIM)
                && matches!(&e.kind, EntityKind::Line(l)
                    if (l.a.xy() - Vec2::new(10.0, 0.0)).len() < 1e-6 && (l.b.xy() - Vec2::new(60.0, 0.0)).len() < 1e-6)),
            "leader from the callout edge x=10 to the boundary edge x=60"
        );
        // An overlapping target (the old 5:1 collision: target 50 with boundary radius 50) gets no leader.
        let mut s2 = new_session();
        add_line(&mut s2, (-20.0, 0.0), (20.0, 0.0));
        let r = s2.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [50, 0], "scale": 5, "label": "A" })).unwrap();
        let shapes = r["scaledShapes"].as_u64().unwrap();
        let d = s2.doc().unwrap();
        let dim_lines = d.model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(LAYER_DIM) && matches!(e.kind, EntityKind::Line(_))).count();
        assert_eq!(dim_lines, 0, "no leader when callout and boundary overlap (scaled {shapes})");
    }

    #[test]
    fn typed_detailview_command_starts_the_interactive_pick() {
        let mut s = new_session();
        add_line(&mut s, (-20.0, 0.0), (20.0, 0.0));
        s.start("detailview").unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("detailview"));
        assert_eq!(s.current_prompt().unwrap().message, "Specify detail source center (Esc to cancel)");
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        assert!(detail_layer_len(&s) > 0);
    }
}
