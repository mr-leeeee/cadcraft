//! 상세도(`detailview` / `ksdetail`) 지오메트리 — 원형·직사각형 원본 영역을 S배로 확대해
//! 대상 경계 원(또는 상자) 안으로 클리핑·복사한다.
//!
//! 이 파일은 순수 지오메트리다(도면 엔티티를 읽고 쓰는 명령 부분은 `detail_cmd.rs`).
//! - [`DetailWindow`]: 원본 영역(원 또는 직사각형).
//! - [`DetailShape`]: 선·원·원호·폴리라인. 원본 도면에서 뽑아 온 모양도, 확대 결과도 같은 형식이다.
//! - [`build_detail`]: 원본 모양을 창 안으로 클리핑 → `target` 기준 S배 확대 → 경계 원/상자,
//!   지시 원(callout), 상세 표제 `"상세 A (2:1)"` 를 그린 [`KsDrawing`] 을 돌려준다.
//! - `dimlfac = 1/S`: 상세도 위에 그리는 치수는 확대된 길이(S배)를 재므로 DIMLFAC 을 1/S 로 두어
//!   실제 1:1 mm 값을 표시하게 한다(명령이 이 값으로 `KS_DETAIL_<라벨>_<S:1>` 치수 스타일을 만든다).
//!
//! 클리핑 규칙:
//! - 선·폴리라인은 창 경계에서 정확히 잘라 남는 부분만 남긴다(창은 볼록하므로 꼭짓점이 모두 안이면 전체 유지).
//! - 원은 완전히 안이면 그대로, 창과 교차하면 창 안에 남는 원호를 정확히 계산한다(원형 창).
//!   직사각형 창과 원·원호의 교차는 2° 간격 표본으로 잘라 폴리라인 조각으로 남긴다.
//! - 원호는 완전히 안이면 그대로, 일부만 들어오면 표본을 잘라 폴리라인 조각으로 남긴다.

use std::f64::consts::PI;

use cadcraft_geom::Vec2;
use serde_json::Value;

use super::super::sheetmetal::{Bounds2, text_width};
use super::{KsDrawing, KsText};

/// Source region of a detail view (centered on `source`).
#[derive(Clone, Debug, PartialEq)]
pub enum DetailWindow {
    /// Circular window of this radius (mm).
    Circle {
        /// Window radius (mm).
        radius: f64,
    },
    /// Axis-aligned rectangular window (mm).
    Rect {
        /// Window width (mm).
        width: f64,
        /// Window height (mm).
        height: f64,
    },
}

impl DetailWindow {
    fn contains(&self, source: Vec2, p: Vec2) -> bool {
        match self {
            DetailWindow::Circle { radius } => {
                let d = p - source;
                d.dot(d) <= radius * radius + 1e-9 * (1.0 + radius * radius)
            }
            DetailWindow::Rect { width, height } => (p.x - source.x).abs() <= width / 2.0 + 1e-9 && (p.y - source.y).abs() <= height / 2.0 + 1e-9,
        }
    }

    /// Half extents of the window about its center.
    fn half(&self) -> Vec2 {
        match self {
            DetailWindow::Circle { radius } => Vec2::new(*radius, *radius),
            DetailWindow::Rect { width, height } => Vec2::new(width / 2.0, height / 2.0),
        }
    }
}

/// A geometric shape in model space (source) or in the detail view (scaled).
#[derive(Clone, Debug, PartialEq)]
pub enum DetailShape {
    /// Line segment.
    Line {
        /// Start point.
        a: Vec2,
        /// End point.
        b: Vec2,
    },
    /// Full circle.
    Circle {
        /// Center.
        c: Vec2,
        /// Radius.
        r: f64,
    },
    /// Circular arc, angles in radians CCW from `a0` to `a1` (span added by 2π when needed).
    Arc {
        /// Center.
        c: Vec2,
        /// Radius.
        r: f64,
        /// Start angle (rad).
        a0: f64,
        /// End angle (rad).
        a1: f64,
    },
    /// Open or closed polyline.
    Polyline {
        /// Vertices.
        pts: Vec<Vec2>,
        /// Closed loop when true.
        closed: bool,
    },
}

/// Input of one detail view.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailInput {
    /// Source region center.
    pub source: Vec2,
    /// Source region window.
    pub window: DetailWindow,
    /// Target detail center.
    pub target: Vec2,
    /// Magnification S (e.g. 2.0 for 2:1).
    pub scale: f64,
    /// Label letter (`A`, `B`, …).
    pub label: String,
    /// Detail title text height (mm).
    pub text_height: f64,
    /// Optional title override; default `"상세 {label} ({S}:1)"`.
    pub title: Option<String>,
}

/// Result of a detail view: the scaled shapes plus the review drawing (callout + boundary + title).
#[derive(Clone, Debug, PartialEq)]
pub struct DetailResult {
    /// Input (with any normalized fields).
    pub input: DetailInput,
    /// Scaled, clipped shapes in target coordinates.
    pub scaled: Vec<DetailShape>,
    /// Detail title drawn under the boundary (e.g. `상세 A (2:1)`).
    pub text: String,
    /// DIMLFAC to use on the detail view: `1.0 / scale`.
    pub dimlfac: f64,
    /// Dimension style name recorded for this detail (`KS_DETAIL_A_2_1`).
    pub dim_style: String,
    /// Review drawing combining the source callout, the target boundary and the scaled geometry.
    pub drawing: KsDrawing,
}

/// Format a scale number without trailing zeros (`2` → `2`, `2.5` → `2.5`).
pub fn num_text(v: f64, dec: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let s = format!("{v:.dec$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// Scale label `S:1` (e.g. `2:1`, `2.5:1`).
pub fn scale_label(scale: f64) -> String {
    format!("{}:1", num_text(scale, 3))
}

/// Distance from a window's center to its outline along unit direction `u`.
fn window_reach(window: &DetailWindow, u: Vec2) -> f64 {
    match window {
        DetailWindow::Circle { radius } => *radius,
        DetailWindow::Rect { width, height } => {
            let (hw, hh) = (width / 2.0, height / 2.0);
            let tx = if u.x.abs() > 1e-12 { hw / u.x.abs() } else { f64::INFINITY };
            let ty = if u.y.abs() > 1e-12 { hh / u.y.abs() } else { f64::INFINITY };
            tx.min(ty)
        }
    }
}

/// Leader segment from the source callout's outline (the point facing the detail) to the detail
/// boundary's outline (the point facing the source). `None` when the centers coincide or when the
/// callout and the scaled boundary touch or overlap, so no leader is drawn through/inside them.
pub fn callout_leader(input: &DetailInput) -> Option<(Vec2, Vec2)> {
    let d = input.target - input.source;
    let len = d.len();
    if !len.is_finite() || len <= 1e-9 {
        return None;
    }
    let u = d / len;
    let reach = window_reach(&input.window, u);
    let gap = len - reach * (1.0 + input.scale);
    if !(gap > 1e-6) {
        return None;
    }
    let a = input.source + u * reach;
    let b = input.target - u * (reach * input.scale);
    Some((a, b))
}

/// Default detail title `"상세 A (2:1)"`.
pub fn default_detail_title(label: &str, scale: f64) -> String {
    format!("상세 {} ({})", label.trim(), scale_label(scale))
}

/// Clear gap (mm) kept between the source callout and the suggested detail boundary.
pub const DETAIL_TARGET_MARGIN: f64 = 20.0;

/// A non-overlapping default placement center for a detail view: to the right of the source
/// region with at least [`DETAIL_TARGET_MARGIN`] mm between the callout outline and the boundary.
/// `target_x = source_x + half + half·scale + margin` (half: window radius, or half the window
/// width for a rectangle), so the source circle and the magnified boundary never overlap.
pub fn suggested_target(source: Vec2, window: &DetailWindow, scale: f64) -> Vec2 {
    let half = match window {
        DetailWindow::Circle { radius } => *radius,
        DetailWindow::Rect { width, .. } => *width / 2.0,
    };
    let half = if half.is_finite() && half > 0.0 { half } else { 0.0 };
    let s = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    Vec2::new(source.x + half + half * s + DETAIL_TARGET_MARGIN, source.y)
}

/// Dimension style name recorded for a detail view: `KS_DETAIL_<label>_<S:1>` (e.g. `KS_DETAIL_A_2_1`).
pub fn detail_dim_style_name(label: &str, scale: f64) -> String {
    let clean: String = label.trim().chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    let clean = if clean.is_empty() { "A".to_string() } else { clean };
    let tag = scale_label(scale).replace(':', "_").replace('.', "_");
    format!("KS_DETAIL_{clean}_{tag}")
}

/// Parse a magnification given as a number or a ratio string (`"2:1"`, `"5:1"`).
pub fn parse_scale_value(v: &Value) -> Option<f64> {
    if let Some(f) = v.as_f64() {
        return f.is_finite().then_some(f);
    }
    let s = v.as_str()?.trim();
    if let Some((a, b)) = s.split_once(':') {
        let a = a.trim().parse::<f64>().ok()?;
        let b = b.trim().parse::<f64>().ok()?;
        return (a > 0.0 && b > 0.0 && (a - b).abs() > 1e-12).then_some(a / b);
    }
    s.trim_end_matches(":1").parse::<f64>().ok().filter(|f| f.is_finite() && *f > 0.0)
}

/// Parse `detailview` JSON parameters.
pub fn parse_detail_params(p: &Value) -> Result<DetailInput, String> {
    let source = point(p, &["source", "center", "src"]).ok_or_else(|| "`source`(원본 중심 [x, y])가 필요합니다".to_string())?;
    let target = point(p, &["target", "placement", "at"]).ok_or_else(|| "`target`(상세도 배치 중심 [x, y])가 필요합니다".to_string())?;
    let scale = match p.get("scale").or_else(|| p.get("magnify")).or_else(|| p.get("magnification")) {
        None | Some(Value::Null) => 2.0,
        Some(v) => {
            parse_scale_value(v).ok_or_else(|| "`scale`은(는) 1보다 큰 배율 숫자(2, 5) 또는 비율 문자열(2:1, 5:1)이어야 합니다".to_string())?
        }
    };
    let window_kind = p.get("window").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase());
    let radius = num_key(p, &["radius", "r"])?;
    let width = num_key(p, &["width", "w"])?;
    let height = num_key(p, &["height", "h"])?;
    let window = match window_kind.as_deref() {
        Some("rect" | "rectangle" | "box" | "직사각형" | "사각") => DetailWindow::Rect {
            width: width.ok_or_else(|| "직사각형 창에는 `width`와 `height`가 필요합니다".to_string())?,
            height: height.ok_or_else(|| "직사각형 창에는 `width`와 `height`가 필요합니다".to_string())?,
        },
        Some("circle" | "circular" | "원" | "원형") => {
            DetailWindow::Circle { radius: radius.ok_or_else(|| "원형 창에는 `radius`가 필요합니다".to_string())? }
        }
        Some(other) => return Err(format!("알 수 없는 `window` `{other}`: circle, rect")),
        None => {
            if let (Some(width), Some(height)) = (width, height) {
                DetailWindow::Rect { width, height }
            } else {
                DetailWindow::Circle {
                    radius: radius.ok_or_else(|| "`radius`(원본 창 반지름) 또는 `width`·`height`가 필요합니다".to_string())?
                }
            }
        }
    };
    let label = p.get("label").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("A").to_string();
    let text_height = match p.get("textHeight").or_else(|| p.get("titleHeight")) {
        None | Some(Value::Null) => 3.5,
        Some(v) => v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| "`textHeight`은(는) 숫자여야 합니다".to_string())?,
    };
    let title = p.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    Ok(DetailInput { source, window, target, scale, label, text_height, title })
}

fn num_key(p: &Value, keys: &[&str]) -> Result<Option<f64>, String> {
    for k in keys {
        if let Some(v) = p.get(*k)
            && !v.is_null()
        {
            return v.as_f64().filter(|f| f.is_finite()).map(Some).ok_or_else(|| format!("`{k}`은(는) 숫자여야 합니다"));
        }
    }
    Ok(None)
}

fn point(p: &Value, keys: &[&str]) -> Option<Vec2> {
    for k in keys {
        if let Some(v) = p.get(*k)
            && let Some(a) = v.as_array()
            && a.len() >= 2
            && let (Some(x), Some(y)) = (a[0].as_f64(), a[1].as_f64())
            && x.is_finite()
            && y.is_finite()
        {
            return Some(Vec2::new(x, y));
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Clipping
// ---------------------------------------------------------------------------------------------

fn clip_segment(window: &DetailWindow, source: Vec2, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
    match window {
        DetailWindow::Circle { radius } => {
            if window.contains(source, a) && window.contains(source, b) {
                return Some((a, b));
            }
            let d = b - a;
            let f = a - source;
            let qa = d.dot(d);
            if qa < 1e-18 {
                return None;
            }
            let qb = 2.0 * d.dot(f);
            let qc = f.dot(f) - radius * radius;
            let disc = qb * qb - 4.0 * qa * qc;
            if disc <= 0.0 {
                return None;
            }
            let s = disc.sqrt();
            let t0 = ((-qb - s) / (2.0 * qa)).max(0.0);
            let t1 = ((-qb + s) / (2.0 * qa)).min(1.0);
            if t1 - t0 <= 1e-12 {
                return None;
            }
            Some((a + d * t0, a + d * t1))
        }
        DetailWindow::Rect { width, height } => {
            let (xmin, xmax) = (source.x - width / 2.0, source.x + width / 2.0);
            let (ymin, ymax) = (source.y - height / 2.0, source.y + height / 2.0);
            let d = b - a;
            let mut t0 = 0.0_f64;
            let mut t1 = 1.0_f64;
            for (p, q) in [(-d.x, a.x - xmin), (d.x, xmax - a.x), (-d.y, a.y - ymin), (d.y, ymax - a.y)] {
                if p.abs() < 1e-18 {
                    if q < 0.0 {
                        return None;
                    }
                } else {
                    let r = q / p;
                    if p < 0.0 {
                        t0 = t0.max(r);
                    } else {
                        t1 = t1.min(r);
                    }
                    if t0 > t1 {
                        return None;
                    }
                }
            }
            if t1 - t0 <= 1e-12 {
                return None;
            }
            Some((a + d * t0, a + d * t1))
        }
    }
}

fn same_pt(a: Vec2, b: Vec2) -> bool {
    (a - b).len() <= 1e-7
}

/// Clip an ordered list of segments (a polyline) and merge touching clipped pieces into runs.
fn clip_segments(window: &DetailWindow, source: Vec2, segs: impl IntoIterator<Item = (Vec2, Vec2)>, out: &mut Vec<DetailShape>) {
    let mut runs: Vec<Vec<Vec2>> = Vec::new();
    for (a, b) in segs {
        let Some((p0, p1)) = clip_segment(window, source, a, b) else { continue };
        if (p1 - p0).len() <= 1e-12 {
            continue;
        }
        let join = runs.last_mut().filter(|run| same_pt(*run.last().unwrap_or(&p0), p0));
        if let Some(run) = join {
            run.push(p1);
        } else {
            runs.push(vec![p0, p1]);
        }
    }
    for run in runs {
        if run.len() == 2 {
            out.push(DetailShape::Line { a: run[0], b: run[1] });
        } else if run.len() > 2 {
            out.push(DetailShape::Polyline { pts: run, closed: false });
        }
    }
}

fn arc_points(c: Vec2, r: f64, a0: f64, a1: f64) -> Vec<Vec2> {
    let mut span = a1 - a0;
    if span <= 1e-12 {
        span += 2.0 * PI;
    }
    let steps = ((span.abs() / (2.0_f64).to_radians()).ceil() as usize).clamp(2, 360);
    (0..=steps)
        .map(|i| {
            let a = a0 + span * i as f64 / steps as f64;
            Vec2::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

fn circle_points(c: Vec2, r: f64) -> Vec<Vec2> {
    (0..96)
        .map(|i| {
            let a = 2.0 * PI * i as f64 / 96.0;
            Vec2::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

fn clip_circle_shape(window: &DetailWindow, source: Vec2, c: Vec2, r: f64, out: &mut Vec<DetailShape>) {
    if r <= 0.0 {
        return;
    }
    match window {
        DetailWindow::Circle { radius: wr } => {
            let d = (c - source).len();
            let eps = 1e-9 * (1.0 + wr.max(r));
            if d + r <= *wr + eps {
                out.push(DetailShape::Circle { c, r });
                return;
            }
            if d >= r + *wr - eps {
                // Disjoint, or the window lies wholly inside the circle.
                return;
            }
            if d - r >= *wr - eps || d < eps {
                // Circle wholly outside (d − r ≥ R) or concentric and larger: nothing inside the boundary.
                return;
            }
            if r >= d + *wr - eps {
                // Window wholly inside the circle: circumference lies outside the window.
                return;
            }
            // Partial arc inside the window: |c + r·u − source| ≤ R → cos(θ − φ) ≥ (d² + r² − R²)/(2·d·r).
            let a = ((d * d + r * r - *wr * *wr) / (2.0 * d * r)).clamp(-1.0, 1.0);
            let psi = a.acos();
            if psi >= PI - 1e-9 {
                out.push(DetailShape::Circle { c, r });
                return;
            }
            if psi <= 1e-9 {
                return;
            }
            let phi = (source.y - c.y).atan2(source.x - c.x);
            out.push(DetailShape::Arc { c, r, a0: phi - psi, a1: phi + psi });
        }
        DetailWindow::Rect { width, height } => {
            let (hw, hh) = (width / 2.0, height / 2.0);
            let eps = 1e-9 * (1.0 + hw.max(hh).max(r));
            if (c.x - source.x).abs() + r <= hw + eps && (c.y - source.y).abs() + r <= hh + eps {
                out.push(DetailShape::Circle { c, r });
                return;
            }
            if (c.x - source.x).abs() - r >= hw - eps || (c.y - source.y).abs() - r >= hh - eps {
                return;
            }
            let pts = circle_points(c, r);
            let mut segs = Vec::with_capacity(pts.len());
            for i in 0..pts.len() {
                segs.push((pts[i], pts[(i + 1) % pts.len()]));
            }
            clip_segments(window, source, segs, out);
        }
    }
}

fn clip_arc_shape(window: &DetailWindow, source: Vec2, c: Vec2, r: f64, a0: f64, a1: f64, out: &mut Vec<DetailShape>) {
    if r <= 0.0 {
        return;
    }
    let pts = arc_points(c, r, a0, a1);
    let all_in = pts.iter().all(|p| window.contains(source, *p));
    if all_in {
        out.push(DetailShape::Arc { c, r, a0, a1 });
        return;
    }
    let mut any_in = false;
    for w in pts.windows(2) {
        if clip_segment(window, source, w[0], w[1]).is_some() {
            any_in = true;
            break;
        }
    }
    if !any_in {
        return;
    }
    // Clip each sampled segment; clip_segments merges touching pieces into runs.
    clip_segments(window, source, pts.windows(2).map(|w| (w[0], w[1])), out);
}

fn clip_shape(window: &DetailWindow, source: Vec2, shape: &DetailShape, out: &mut Vec<DetailShape>) {
    match shape {
        DetailShape::Line { a, b } => {
            if let Some((p0, p1)) = clip_segment(window, source, *a, *b) {
                if (p1 - p0).len() > 1e-12 {
                    out.push(DetailShape::Line { a: p0, b: p1 });
                }
            }
        }
        DetailShape::Circle { c, r } => clip_circle_shape(window, source, *c, *r, out),
        DetailShape::Arc { c, r, a0, a1 } => clip_arc_shape(window, source, *c, *r, *a0, *a1, out),
        DetailShape::Polyline { pts, closed } => {
            if pts.len() < 2 {
                return;
            }
            let all_in = pts.iter().all(|p| window.contains(source, *p));
            if all_in {
                out.push(DetailShape::Polyline { pts: pts.clone(), closed: *closed });
                return;
            }
            let mut segs: Vec<(Vec2, Vec2)> = pts.windows(2).map(|w| (w[0], w[1])).collect();
            if *closed && pts.len() >= 3 {
                segs.push((pts[pts.len() - 1], pts[0]));
            }
            clip_segments(window, source, segs, out);
        }
    }
}

fn transform_shape(shape: &DetailShape, source: Vec2, target: Vec2, s: f64) -> DetailShape {
    let tr = |p: Vec2| target + (p - source) * s;
    match shape {
        DetailShape::Line { a, b } => DetailShape::Line { a: tr(*a), b: tr(*b) },
        DetailShape::Circle { c, r } => DetailShape::Circle { c: tr(*c), r: r * s },
        DetailShape::Arc { c, r, a0, a1 } => DetailShape::Arc { c: tr(*c), r: r * s, a0: *a0, a1: *a1 },
        DetailShape::Polyline { pts, closed } => DetailShape::Polyline { pts: pts.iter().map(|p| tr(*p)).collect(), closed: *closed },
    }
}

// ---------------------------------------------------------------------------------------------
// Build
// ---------------------------------------------------------------------------------------------

fn polyline_of(shape: &DetailShape) -> Vec<Vec2> {
    match shape {
        DetailShape::Line { a, b } => vec![*a, *b],
        DetailShape::Circle { c, r } => {
            let mut p = circle_points(*c, *r);
            if let Some(first) = p.first().copied() {
                p.push(first);
            }
            p
        }
        DetailShape::Arc { c, r, a0, a1 } => arc_points(*c, *r, *a0, *a1),
        DetailShape::Polyline { pts, closed } => {
            let mut p = pts.clone();
            if *closed && let Some(first) = p.first().copied() {
                p.push(first);
            }
            p
        }
    }
}

fn window_outline(input: &DetailInput) -> Vec<Vec2> {
    match input.window {
        DetailWindow::Circle { .. } => {
            let r = input.window.half().x * input.scale;
            let mut p: Vec<Vec2> = (0..96)
                .map(|i| {
                    let a = 2.0 * PI * i as f64 / 96.0;
                    Vec2::new(input.target.x + r * a.cos(), input.target.y + r * a.sin())
                })
                .collect();
            p.push(p[0]);
            p
        }
        DetailWindow::Rect { width, height } => {
            let (hw, hh) = (width * input.scale / 2.0, height * input.scale / 2.0);
            let (x, y) = (input.target.x, input.target.y);
            vec![
                Vec2::new(x - hw, y - hh),
                Vec2::new(x + hw, y - hh),
                Vec2::new(x + hw, y + hh),
                Vec2::new(x - hw, y + hh),
                Vec2::new(x - hw, y - hh),
            ]
        }
    }
}

fn build_review_drawing(input: &DetailInput, scaled: &[DetailShape], title: &str) -> KsDrawing {
    let mut outline: Vec<Vec<Vec2>> = Vec::new();
    let mut thin: Vec<Vec<Vec2>> = Vec::new();
    let mut dims: Vec<Vec<Vec2>> = Vec::new();
    let mut labels: Vec<KsText> = Vec::new();
    let th = input.text_height;
    // Scaled geometry (outline).
    for s in scaled {
        let pts = polyline_of(s);
        if pts.len() >= 2 {
            outline.push(pts);
        }
    }
    // Target boundary.
    thin.push(window_outline(input));
    // Source callout circle (dashed-look not needed: a clean circle on the dims colour).
    let callout_r = match input.window {
        DetailWindow::Circle { radius } => radius,
        DetailWindow::Rect { width, height } => (width.max(height)) / 2.0,
    };
    let mut call: Vec<Vec2> = (0..72)
        .map(|i| {
            let a = 2.0 * PI * i as f64 / 72.0;
            Vec2::new(input.source.x + callout_r * a.cos(), input.source.y + callout_r * a.sin())
        })
        .collect();
    call.push(call[0]);
    dims.push(call);
    if let DetailWindow::Rect { width, height } = input.window {
        let (hw, hh) = (width / 2.0, height / 2.0);
        let (x, y) = (input.source.x, input.source.y);
        dims.push(vec![
            Vec2::new(x - hw, y - hh),
            Vec2::new(x + hw, y - hh),
            Vec2::new(x + hw, y + hh),
            Vec2::new(x - hw, y + hh),
            Vec2::new(x - hw, y - hh),
        ]);
    }
    // Leader line from the callout to the detail boundary (none when they overlap).
    if let Some((a, b)) = callout_leader(input) {
        dims.push(vec![a, b]);
    }
    // Label letter next to the callout (upper-right, outside the callout).
    let k = std::f64::consts::FRAC_1_SQRT_2;
    let label_at = Vec2::new(input.source.x + callout_r * k + 0.3 * th, input.source.y + callout_r * k + 0.25 * th);
    labels.push(KsText { at: label_at, text: input.label.clone(), height: th * 1.3, rotation: 0.0, right: false });
    // Detail title under the boundary.
    let half_h = match input.window {
        DetailWindow::Circle { radius } => radius * input.scale,
        DetailWindow::Rect { height, .. } => height * input.scale / 2.0,
    };
    let w = text_width(title, th);
    labels.push(KsText {
        at: Vec2::new(input.target.x - w / 2.0, input.target.y - half_h - 1.8 * th),
        text: title.to_string(),
        height: th,
        rotation: 0.0,
        right: false,
    });
    // Bounds.
    let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |p: Vec2| {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    };
    for list in [&outline, &thin, &dims] {
        for l in list {
            for p in l {
                grow(*p);
            }
        }
    }
    for t in &labels {
        let tw = text_width(&t.text, t.height);
        grow(t.at);
        grow(Vec2::new(t.at.x + tw, t.at.y));
        grow(Vec2::new(t.at.x + tw, t.at.y + t.height));
        grow(Vec2::new(t.at.x, t.at.y + t.height));
    }
    if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) {
        min = Vec2::ZERO;
        max = Vec2::ZERO;
    }
    let b = Bounds2 { min, max };
    KsDrawing { outline, thin, center: Vec::new(), dims, labels, bounds: b, preview_bounds: b }
}

/// Build a detail view from `input` and the source shapes in model space.
pub fn build_detail(input: &DetailInput, shapes: &[DetailShape]) -> Result<DetailResult, String> {
    if !(input.scale.is_finite() && input.scale > 0.0 && input.scale <= 100.0) {
        return Err(format!("배율은 0보다 크고 100 이하여야 합니다 (입력: {})", input.scale));
    }
    if !(input.text_height.is_finite() && input.text_height > 0.0) {
        return Err(format!("표제 문자 높이는 0보다 커야 합니다 (입력: {})", input.text_height));
    }
    let label = input.label.trim();
    if label.is_empty() {
        return Err("상세도 라벨(예: A)이 비어 있습니다".into());
    }
    match input.window {
        DetailWindow::Circle { radius } => {
            if !(radius.is_finite() && radius > 0.0) {
                return Err(format!("원본 창 반지름은 0보다 커야 합니다 (입력: {radius})"));
            }
        }
        DetailWindow::Rect { width, height } => {
            if !(width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0) {
                return Err(format!("원본 창 폭·높이는 0보다 커야 합니다 (입력: {width} × {height})"));
            }
        }
    }
    let mut clipped: Vec<DetailShape> = Vec::new();
    for s in shapes {
        clip_shape(&input.window, input.source, s, &mut clipped);
    }
    let scaled: Vec<DetailShape> = clipped.iter().map(|s| transform_shape(s, input.source, input.target, input.scale)).collect();
    let text = input.title.clone().unwrap_or_else(|| default_detail_title(label, input.scale));
    let drawing = build_review_drawing(input, &scaled, &text);
    Ok(DetailResult { input: input.clone(), scaled, text, dimlfac: 1.0 / input.scale, dim_style: detail_dim_style_name(label, input.scale), drawing })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b}");
    }

    /// Compare two angles modulo 2π so equivalent start/end angles match (e.g. `φ−ψ` and `−(φ+ψ)`).
    fn close_angle(a: f64, b: f64, tol: f64) {
        let d = (a - b).rem_euclid(2.0 * PI);
        assert!(d <= tol || 2.0 * PI - d <= tol, "{a} vs {b} (mod 2π)");
    }

    #[test]
    fn line_clipping_and_scaling() {
        let input = DetailInput {
            source: Vec2::new(0.0, 0.0),
            window: DetailWindow::Circle { radius: 10.0 },
            target: Vec2::new(100.0, 0.0),
            scale: 2.0,
            label: "A".into(),
            text_height: 3.5,
            title: None,
        };
        let shapes = vec![
            DetailShape::Line { a: Vec2::new(-20.0, 0.0), b: Vec2::new(20.0, 0.0) },
            DetailShape::Line { a: Vec2::new(0.0, -5.0), b: Vec2::new(0.0, 5.0) },
            DetailShape::Line { a: Vec2::new(15.0, 15.0), b: Vec2::new(20.0, 20.0) },
        ];
        let r = build_detail(&input, &shapes).unwrap();
        assert_eq!(r.scaled.len(), 2, "outside line dropped");
        let DetailShape::Line { a, b } = r.scaled[0] else { panic!("line") };
        close(a.x, 80.0, 1e-9);
        close(b.x, 120.0, 1e-9);
        close(a.y, 0.0, 1e-9);
        close(b.y, 0.0, 1e-9);
        let DetailShape::Line { a, b } = r.scaled[1] else { panic!("line") };
        close(a.y, -10.0, 1e-9);
        close(b.y, 10.0, 1e-9);
        close(r.dimlfac, 0.5, 1e-12);
        assert_eq!(r.dim_style, "KS_DETAIL_A_2_1");
        assert_eq!(r.text, "상세 A (2:1)");
        // Callout circle stays on the source at radius 10; boundary radius is 20 at the target.
        close(r.drawing.dims[0].iter().map(|p| (p.x * p.x + p.y * p.y).sqrt()).fold(0.0, f64::max), 10.0, 1e-9);
        let bpts = &r.drawing.thin[0];
        close(bpts.iter().map(|p| ((p.x - 100.0).powi(2) + p.y.powi(2)).sqrt()).fold(0.0, f64::max), 20.0, 1e-9);
        assert!(r.drawing.labels.iter().any(|t| t.text == "A"));
        assert!(r.drawing.labels.iter().any(|t| t.text == "상세 A (2:1)"));
        assert!(r.drawing.check_finite().is_ok());
    }

    #[test]
    fn circle_and_arc_clipping() {
        // Window circle R=10 at origin. Circle r=4 at (8,0): partial -> arc inside around angle 0 (toward center).
        let win = DetailWindow::Circle { radius: 10.0 };
        let src = Vec2::new(0.0, 0.0);
        let mut out = Vec::new();
        clip_circle_shape(&win, src, Vec2::new(8.0, 0.0), 4.0, &mut out);
        assert_eq!(out.len(), 1);
        match &out[0] {
            DetailShape::Arc { c, r, a0, a1 } => {
                close(*r, 4.0, 1e-9);
                assert!((*c - Vec2::new(8.0, 0.0)).len() < 1e-9);
                let mid = (*a0 + *a1) / 2.0;
                // Midpoint of the inside arc lies inside the window: |c + r·u| ≤ 10.
                let p = Vec2::new(c.x + r * mid.cos(), c.y + r * mid.sin());
                assert!(p.len() <= 10.0 + 1e-6, "{p:?}");
                // The inside arc is symmetric about the direction to the window centre (φ = π),
                // so a0 = φ − ψ and a1 = φ + ψ: a0 ≡ −a1 (mod 2π).
                close_angle(*a0, -a1, 1e-9);
            }
            other => panic!("expected arc, got {other:?}"),
        }
        // Circle at (2,0) r=3 wholly inside -> circle kept.
        let mut out = Vec::new();
        clip_circle_shape(&win, src, Vec2::new(2.0, 0.0), 3.0, &mut out);
        assert!(matches!(out[0], DetailShape::Circle { r, .. } if (r - 3.0).abs() < 1e-9));
        // Circle at (20,0) r=3 outside -> dropped.
        let mut out = Vec::new();
        clip_circle_shape(&win, src, Vec2::new(20.0, 0.0), 3.0, &mut out);
        assert!(out.is_empty());
        // Circle r=15 enclosing the window -> dropped (circumference outside).
        let mut out = Vec::new();
        clip_circle_shape(&win, src, Vec2::new(0.0, 0.0), 15.0, &mut out);
        assert!(out.is_empty());
        // Arc partly inside: arc centered (0,0) r=5 from 0° to 90° -> all inside, kept as an arc.
        let mut out = Vec::new();
        clip_arc_shape(&win, src, Vec2::new(0.0, 0.0), 5.0, 0.0, PI / 2.0, &mut out);
        assert!(matches!(out[0], DetailShape::Arc { .. }));
        // Arc centered (12,0) r=5 from 90° to 270° (left half passes through the window) -> clipped pieces.
        let mut out = Vec::new();
        clip_arc_shape(&win, src, Vec2::new(12.0, 0.0), 5.0, PI / 2.0, 3.0 * PI / 2.0, &mut out);
        assert!(!out.is_empty());
        assert!(out.iter().all(|s| match s {
            DetailShape::Polyline { pts, .. } => pts.iter().all(|p| p.len() <= 10.0 + 1e-6),
            _ => false,
        }));
    }

    #[test]
    fn rect_window_clipping_and_polyline_preservation() {
        let win = DetailWindow::Rect { width: 10.0, height: 6.0 };
        let src = Vec2::new(0.0, 0.0);
        // A closed rectangle completely inside stays closed and is scaled about the target.
        let shape =
            DetailShape::Polyline { pts: vec![Vec2::new(-2.0, -1.0), Vec2::new(2.0, -1.0), Vec2::new(2.0, 1.0), Vec2::new(-2.0, 1.0)], closed: true };
        let inp = DetailInput {
            source: src,
            window: win.clone(),
            target: Vec2::new(30.0, 10.0),
            scale: 3.0,
            label: "B".into(),
            text_height: 3.0,
            title: None,
        };
        let r = build_detail(&inp, std::slice::from_ref(&shape)).unwrap();
        assert_eq!(r.scaled.len(), 1);
        match &r.scaled[0] {
            DetailShape::Polyline { pts, closed } => {
                assert!(*closed && pts.len() == 4);
                close(pts[0].x, 30.0 - 6.0, 1e-9);
                close(pts[2].y, 10.0 + 3.0, 1e-9);
            }
            other => panic!("{other:?}"),
        }
        // A line crossing the rect is clipped at x = ±5, y = ±3. The line y = x/20 + 1 crosses
        // x = −5 at y = 0.75 and x = 5 at y = 1.25.
        let mut out = Vec::new();
        clip_shape(&win, src, &DetailShape::Line { a: Vec2::new(-20.0, 0.0), b: Vec2::new(20.0, 2.0) }, &mut out);
        let DetailShape::Line { a, b } = out[0] else { panic!("line") };
        close(a.x, -5.0, 1e-9);
        close(b.x, 5.0, 1e-9);
        close(a.y, 0.75, 1e-9);
        close(b.y, 1.25, 1e-9);
        // A circle partly crossing the rect becomes clipped polyline pieces inside the rect.
        let mut out = Vec::new();
        clip_circle_shape(&win, src, Vec2::new(4.0, 0.0), 3.0, &mut out);
        assert!(!out.is_empty());
        for s in &out {
            if let DetailShape::Polyline { pts, .. } = s {
                assert!(pts.iter().all(|p| p.x.abs() <= 5.0 + 1e-6 && p.y.abs() <= 3.0 + 1e-6));
            } else {
                panic!("expected clipped polyline piece, got {s:?}");
            }
        }
        // Boundary is a box of width 30 × height 18 centered at the target.
        let b = &r.drawing.thin[0];
        let xs: Vec<f64> = b.iter().map(|p| p.x).collect();
        close(xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min), 30.0, 1e-9);
        assert_eq!(r.dim_style, "KS_DETAIL_B_3_1");
    }

    #[test]
    fn parse_detail_params_handles_circle_rect_scale_strings() {
        let inp =
            parse_detail_params(&serde_json::json!({ "source": [5, 6], "radius": 8, "target": [40, 0], "scale": "5:1", "label": "C" })).unwrap();
        assert_eq!(inp.source, Vec2::new(5.0, 6.0));
        assert_eq!(inp.window, DetailWindow::Circle { radius: 8.0 });
        close(inp.scale, 5.0, 1e-12);
        assert_eq!(inp.label, "C");
        close(inp.text_height, 3.5, 1e-12);
        let rect = parse_detail_params(&serde_json::json!({ "source": [0, 0], "width": 20, "height": 10, "target": [50, 0], "scale": 3 })).unwrap();
        assert_eq!(rect.window, DetailWindow::Rect { width: 20.0, height: 10.0 });
        assert!(parse_detail_params(&serde_json::json!({ "source": [0, 0], "target": [1, 0] })).is_err());
        assert!(parse_detail_params(&serde_json::json!({ "source": [0, 0], "radius": 5, "target": [1, 0], "scale": "0:1" })).is_err());
        let neg = parse_detail_params(&serde_json::json!({ "source": [0, 0], "radius": -5, "target": [1, 0] })).unwrap();
        assert!(build_detail(&neg, &[]).is_err(), "negative radius refused at build");
        let zero = parse_detail_params(&serde_json::json!({ "source": [0, 0], "radius": 5, "target": [1, 0], "scale": 0 })).unwrap();
        assert!(build_detail(&zero, &[]).is_err(), "zero scale refused at build");
    }

    #[test]
    fn suggested_target_clears_the_source_callout_at_every_scale() {
        let src = Vec2::new(20.0, -5.0);
        // Circle window r=10: 2:1 → 20 + 10 + 20 + 20 = 70; 5:1 → 20 + 10 + 50 + 20 = 100.
        let c2 = suggested_target(src, &DetailWindow::Circle { radius: 10.0 }, 2.0);
        close(c2.x, 70.0, 1e-12);
        close(c2.y, -5.0, 1e-12);
        let c5 = suggested_target(src, &DetailWindow::Circle { radius: 10.0 }, 5.0);
        close(c5.x, 100.0, 1e-12);
        // Rect 20×12 at 5:1 uses the half width (10): 20 + 10 + 50 + 20 = 100.
        let r5 = suggested_target(src, &DetailWindow::Rect { width: 20.0, height: 12.0 }, 5.0);
        close(r5.x, 100.0, 1e-12);
        for (window, scale) in [
            (DetailWindow::Circle { radius: 10.0 }, 2.0),
            (DetailWindow::Circle { radius: 10.0 }, 5.0),
            (DetailWindow::Circle { radius: 3.0 }, 10.0),
            (DetailWindow::Rect { width: 20.0, height: 12.0 }, 2.0),
            (DetailWindow::Rect { width: 20.0, height: 12.0 }, 5.0),
        ] {
            let t = suggested_target(src, &window, scale);
            let half = window.half();
            // Clear gap between the callout's right edge and the boundary's left edge.
            let gap = (t.x - half.x * scale) - (src.x + half.x);
            assert!(gap >= DETAIL_TARGET_MARGIN - 1e-9, "{window:?} ×{scale}: gap {gap}");
            // The default placement builds a detail whose callout and boundary do not intersect.
            let inp = DetailInput { source: src, window: window.clone(), target: t, scale, label: "A".into(), text_height: 3.5, title: None };
            let out = build_detail(&inp, &[DetailShape::Circle { c: src, r: half.x.min(half.y) }]).unwrap();
            let callout_max = out.drawing.dims[0].iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
            let boundary_min = out.drawing.thin[0].iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            assert!(callout_max < boundary_min, "{window:?} ×{scale}: callout {callout_max} vs boundary {boundary_min}");
            // A clean leader joins the callout's right edge to the boundary's left edge across the gap.
            let (a, b) = callout_leader(&inp).expect("leader across the clear gap");
            close(a.x, callout_max, 1e-9);
            close(b.x, boundary_min, 1e-9);
            assert!(b.x - a.x >= DETAIL_TARGET_MARGIN - 1e-9);
        }
    }
}
