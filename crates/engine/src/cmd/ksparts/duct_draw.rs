//! 덕트 그리기 유틸 (`ductsection` · `ductline` · `ductelbow` · `ductreducer` · `ductroute`) — v5.23.
//!
//! 집진기 v6 1단계 `덕트·풍량` 계산기와 같은 크기(원형 `ØD` / 사각 `W×H`)를 도면에 그린다.
//! - `ductsection`: 단면(원: 원 + 중심 십자선, 사각: 사각형 + 중심 십자선 + 크기 라벨)
//! - `ductline`: 직관 (외곽 2선 + 중심선 + 크기 라벨)
//! - `ductelbow`: 엘보 (내곽 호·외곽 호·중심 호 + 양단 마구리선 + 라벨). 중심 반지름 `R = k·폭`.
//! - `ductreducer`: 레듀서 (이경관 — 테이퍼 2선 + 마구리선 2선 + 중심선 + 라벨, 편심 옵션)
//! - `ductroute`: 중심선 점(또는 선택한 폴리라인·선)으로 직관·엘보·레듀서를 자동 생성
//!
//! 모든 형상은 순수 기하 함수([`build_duct_route`], [`elbow_at`], [`push_reducer`], [`section_prims`])가
//! [`DuctPrim`] 목록으로 만들고, 명령은 이를 KSP 레이어(`KSP_OUTLINE` 외곽선 · `KSP_CENTER` 중심선 ·
//! `KSP_TEXT` 라벨)에 삽입한다. 한 번의 명령 실행(대화형은 Enter/마지막 클릭까지)이 Undo 한 단계다.
//!
//! 엘보 기하: 꺾임 꼭짓점 `V`에서 들어오는 단위 방향 `u1`, 나가는 `u2`, 꺾임각 `θ`(부호 있음)라 하면
//! 탄젠트 길이 `T = R·tan(θ/2)`, 중심 `C = V + b·(R/cos(θ/2))` (`b = normalize(u2 − u1)`),
//! 접점 `P1 = V − T·u1`, `P2 = V + T·u2`. 호 반지름은 중심선 `R`, 외곽 `R + 폭/2`, 내곽 `R − 폭/2`.
//! 자동 라우트에서는 `T`가 인접 선분의 45 %(`T ≤ 0.45·min(직전 구간, 다음 구간 − 레듀서 길이)`)를
//! 넘지 않도록 `R`을 줄이고(`clamped`), `R ≤ 폭/2`가 되면 내곽은 호 대신 꺾인 두 직선으로 그려
//! 반지름이 음수로 뒤집히지 않게 한다.

use std::f64::consts::PI;

use cadcraft_doc::{EntityKind, HAlign, VAlign};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::calc::DuctShape;
use super::{LAYER_CENTER, LAYER_OUTLINE, LAYER_TEXT, ensure_layers};
use crate::cmd::draw::make_text;
use crate::cmd::{CommandSpec, bad, bool_or, f64_or, point_param, point_req, points_param, size_param, targets};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// 명령 id.
pub const CMD_SECTION: &str = "ductsection";
pub const CMD_LINE: &str = "ductline";
pub const CMD_ELBOW: &str = "ductelbow";
pub const CMD_REDUCER: &str = "ductreducer";
pub const CMD_ROUTE: &str = "ductroute";

const DEFAULT_D: f64 = 350.0;
const DEFAULT_W: f64 = 400.0;
const DEFAULT_H: f64 = 300.0;

// ---------------------------------------------------------------------------------------------
// Size, primitives, route plan
// ---------------------------------------------------------------------------------------------

/// 덕트 단면 크기. 원형은 내경 `D`, 사각은 `W`×`H` (모두 mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DuctSize {
    Circle { d: f64 },
    Rect { w: f64, h: f64 },
}

impl DuctSize {
    /// 그리기 폭(원형 `D`, 사각 `W`) [mm] — 선분에 수직인 방향의 폭.
    pub fn width(self) -> f64 {
        match self {
            DuctSize::Circle { d } => d,
            DuctSize::Rect { w, .. } => w,
        }
    }

    /// 세로(사각 `H`, 원형 `D`) [mm] — 단면과 라벨용.
    pub fn height(self) -> f64 {
        match self {
            DuctSize::Circle { d } => d,
            DuctSize::Rect { h, .. } => h,
        }
    }

    /// 도면 라벨: 원형 `Ø350`, 사각 `400×300`.
    pub fn label(self) -> String {
        match self {
            DuctSize::Circle { d } => format!("Ø{}", fmt_mm(d)),
            DuctSize::Rect { w, h } => format!("{}×{}", fmt_mm(w), fmt_mm(h)),
        }
    }

    /// All sides finite and positive.
    pub fn is_valid(self) -> bool {
        match self {
            DuctSize::Circle { d } => d.is_finite() && d > 0.0,
            DuctSize::Rect { w, h } => w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0,
        }
    }

    /// 크기와 모양이 같은지 (폭·높이 모두 1e-6 mm 이내).
    pub fn same(self, other: DuctSize) -> bool {
        match (self, other) {
            (DuctSize::Circle { d: a }, DuctSize::Circle { d: b }) => (a - b).abs() < 1e-6,
            (DuctSize::Rect { w: w1, h: h1 }, DuctSize::Rect { w: w2, h: h2 }) => (w1 - w2).abs() < 1e-6 && (h1 - h2).abs() < 1e-6,
            _ => false,
        }
    }
}

/// 그릴 조각 하나. `center`/`center_line`은 중심선(`KSP_CENTER` 레이어) 여부.
#[derive(Clone, Debug, PartialEq)]
pub enum DuctPrim {
    Line { a: Vec2, b: Vec2, center: bool },
    Arc { center: Vec2, radius: f64, start: f64, end: f64, center_line: bool },
    Circle { center: Vec2, radius: f64 },
    Label { at: Vec2, text: String, height: f64, rotation: f64 },
}

/// 중심선 라우트의 도면 결과.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RoutePlan {
    /// 그릴 조각(레듀서·직관·엘보·중심선·라벨).
    pub prims: Vec<DuctPrim>,
    /// 꺾임 꼭짓점마다의 중심선 엘보 반지름 R [mm] (엘보가 없으면 0).
    pub elbow_radii: Vec<f64>,
    /// 짧은 선분 때문에 엘보 반지름을 줄인 곳이 하나라도 있는지.
    pub clamped: bool,
    /// 경고 문구(클램핑·레듀서 길이 축소·직관 길이 0 등).
    pub warnings: Vec<String>,
    /// 만들어진 직관 조각 수.
    pub straight_count: usize,
    /// 만들어진 엘보 수.
    pub elbow_count: usize,
    /// 만들어진 레듀서 수.
    pub reducer_count: usize,
}

// ---------------------------------------------------------------------------------------------
// Pure geometry
// ---------------------------------------------------------------------------------------------

fn fmt_mm(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    if (v - v.round()).abs() < 1e-6 { format!("{v:.0}") } else { format!("{v:.1}") }
}

fn label_height(width: f64) -> f64 {
    (width * 0.06).clamp(8.0, 30.0)
}

/// 직관: 외곽 2선 + 중심선 1선(+ 라벨). 길이가 0이면 아무것도 넣지 않고 `false`.
fn push_straight(out: &mut Vec<DuctPrim>, a: Vec2, b: Vec2, size: DuctSize, with_label: bool) -> bool {
    let d = b - a;
    let len = d.len();
    if !(len > 1e-6) || !size.is_valid() {
        return false;
    }
    let u = d / len;
    let n = u.perp();
    let hw = size.width() * 0.5;
    out.push(DuctPrim::Line { a: a + n * hw, b: b + n * hw, center: false });
    out.push(DuctPrim::Line { a: a - n * hw, b: b - n * hw, center: false });
    out.push(DuctPrim::Line { a, b, center: true });
    if with_label {
        let th = label_height(size.width());
        out.push(DuctPrim::Label { at: a.mid(b) + n * (hw + th * 0.9), text: size.label(), height: th, rotation: 0.0 });
    }
    true
}

fn straight_prims(a: Vec2, b: Vec2, size: DuctSize, with_label: bool) -> Vec<DuctPrim> {
    let mut out = Vec::new();
    push_straight(&mut out, a, b, size, with_label);
    out
}

/// 레듀서(이경관): 테이퍼 2선 + 마구리선 2선 + 중심선 1선(+ 라벨).
/// `at`은 큰 끝 중심, `dir`은 큰 끝 → 작은 끝 방향. `eccentric`이면 오른쪽 법선 반대쪽(아랫면)이
/// 일직선으로 남는다.
fn push_reducer(out: &mut Vec<DuctPrim>, at: Vec2, dir: Vec2, len: f64, size1: DuctSize, size2: DuctSize, eccentric: bool, with_label: bool) -> bool {
    if !(len > 1e-6) || !size1.is_valid() || !size2.is_valid() {
        return false;
    }
    let u = dir.normalized();
    if u == Vec2::ZERO {
        return false;
    }
    let n = u.perp();
    let h1 = size1.width() * 0.5;
    let h2 = size2.width() * 0.5;
    let (top1, bot1, top2, bot2, c2) = if eccentric {
        // 아랫면(법선 −n 쪽)은 −h1 그대로, 작은 끝은 그 위로 2·h2 만큼.
        (h1, -h1, -h1 + 2.0 * h2, -h1, -h1 + h2)
    } else {
        (h1, -h1, h2, -h2, 0.0)
    };
    let end = at + u * len;
    out.push(DuctPrim::Line { a: at + n * bot1, b: end + n * bot2, center: false });
    out.push(DuctPrim::Line { a: at + n * top1, b: end + n * top2, center: false });
    out.push(DuctPrim::Line { a: at + n * bot1, b: at + n * top1, center: false });
    out.push(DuctPrim::Line { a: end + n * bot2, b: end + n * top2, center: false });
    out.push(DuctPrim::Line { a: at, b: end + n * c2, center: true });
    if with_label {
        let th = label_height(size1.width().max(size2.width()));
        let top = top1.abs().max(top2.abs());
        out.push(DuctPrim::Label {
            at: at + u * (len * 0.5) + n * (top + th),
            text: format!("{}→{}", size1.label(), size2.label()),
            height: th,
            rotation: 0.0,
        });
    }
    true
}

fn reducer_prims(at: Vec2, dir: Vec2, len: f64, size1: DuctSize, size2: DuctSize, eccentric: bool, with_label: bool) -> Vec<DuctPrim> {
    let mut out = Vec::new();
    push_reducer(&mut out, at, dir, len, size1, size2, eccentric, with_label);
    out
}

/// 단면: 원(원 + 중심 십자선) 또는 사각(사각형 + 중심 십자선) + 크기 라벨.
fn section_prims(at: Vec2, size: DuctSize) -> Vec<DuctPrim> {
    let mut out = Vec::new();
    if !size.is_valid() {
        return out;
    }
    let th = label_height(size.width());
    match size {
        DuctSize::Circle { d } => {
            let r = d * 0.5;
            out.push(DuctPrim::Circle { center: at, radius: r });
            let ext = r + th * 1.2;
            out.push(DuctPrim::Line { a: at + Vec2::new(-ext, 0.0), b: at + Vec2::new(ext, 0.0), center: true });
            out.push(DuctPrim::Line { a: at + Vec2::new(0.0, -ext), b: at + Vec2::new(0.0, ext), center: true });
            out.push(DuctPrim::Label { at: at + Vec2::new(0.0, -(r + th * 1.6)), text: size.label(), height: th, rotation: 0.0 });
        }
        DuctSize::Rect { w, h } => {
            let hw = w * 0.5;
            let hh = h * 0.5;
            let c = [at + Vec2::new(-hw, -hh), at + Vec2::new(hw, -hh), at + Vec2::new(hw, hh), at + Vec2::new(-hw, hh)];
            for i in 0..4 {
                out.push(DuctPrim::Line { a: c[i], b: c[(i + 1) % 4], center: false });
            }
            let ex = hw + th * 1.2;
            let ey = hh + th * 1.2;
            out.push(DuctPrim::Line { a: at + Vec2::new(-ex, 0.0), b: at + Vec2::new(ex, 0.0), center: true });
            out.push(DuctPrim::Line { a: at + Vec2::new(0.0, -ey), b: at + Vec2::new(0.0, ey), center: true });
            out.push(DuctPrim::Label { at: at + Vec2::new(0.0, -(hh + th * 1.6)), text: size.label(), height: th, rotation: 0.0 });
        }
    }
    out
}

struct ElbowPlan {
    prims: Vec<DuctPrim>,
    /// 꼭짓점에서 양쪽 선분으로 잘라낼 탄젠트 길이 T [mm].
    trim: f64,
    /// 중심선 반지름 R [mm] (클램핑 후).
    radius: f64,
    /// 짧은 선분 때문에 R을 줄였는지.
    clamped: bool,
}

/// 꼭짓점 `v`에서 들어오는 방향 `u1` → 나가는 방향 `u2`로 꺾는 엘보.
/// `R0 = k·폭`, `T0 = R0·tan(θ/2)`이고 `T = min(T0, max_trim)`으로 제한한다(무한대면 제한 없음).
fn elbow_at(v: Vec2, u1: Vec2, u2: Vec2, size: DuctSize, k: f64, max_trim: f64) -> Option<ElbowPlan> {
    let w = size.width();
    if !size.is_valid() || !(k > 0.0) {
        return None;
    }
    let turn = u1.cross(u2).atan2(u1.dot(u2));
    let sweep = turn.abs();
    if sweep < 1e-4 || sweep > PI - 1e-3 {
        return None;
    }
    let half = sweep * 0.5;
    let t_half = half.tan();
    if !(t_half > 0.0) {
        return None;
    }
    let t0 = k * w * t_half;
    let t_limit = if max_trim.is_finite() { max_trim.max(0.0) } else { f64::INFINITY };
    let t = t0.min(t_limit);
    if !(t > 1e-6) {
        return None;
    }
    let r = t / t_half;
    let clamped = t < t0 - 1e-9;
    let bis = (u2 - u1).normalized();
    if bis == Vec2::ZERO {
        return None;
    }
    let cos_half = half.cos();
    if cos_half < 1e-9 {
        return None;
    }
    let center = v + bis * (r / cos_half);
    let p1 = v - u1 * t;
    let p2 = v + u2 * t;
    let s = if turn > 0.0 { 1.0 } else { -1.0 };
    let n_in1 = u1.perp() * s;
    let n_in2 = u2.perp() * s;
    let hw = w * 0.5;
    // 호는 항상 CCW(start → end)로 적는다: 왼쪽 꺾임은 P1→P2, 오른쪽 꺾임은 P2→P1.
    let (start, end) = if turn > 0.0 {
        let a1 = (p1 - center).angle();
        (a1, a1 + sweep)
    } else {
        let a2 = (p2 - center).angle();
        (a2, a2 + sweep)
    };
    let mut prims = Vec::new();
    prims.push(DuctPrim::Arc { center, radius: r, start, end, center_line: true });
    prims.push(DuctPrim::Arc { center, radius: r + hw, start, end, center_line: false });
    let q1 = p1 + n_in1 * hw;
    let q2 = p2 + n_in2 * hw;
    if r - hw > 1e-6 {
        prims.push(DuctPrim::Arc { center, radius: r - hw, start, end, center_line: false });
    } else {
        // 내곽 반지름이 0 이하: 내곽 두 오프셋 선의 교점까지 꺾인 두 직선으로 그린다(역전 방지).
        let m = v + bis * (hw / cos_half);
        prims.push(DuctPrim::Line { a: q1, b: m, center: false });
        prims.push(DuctPrim::Line { a: m, b: q2, center: false });
    }
    // 양단 마구리선 (내곽 끝 → 외곽 끝).
    prims.push(DuctPrim::Line { a: q1, b: p1 - n_in1 * hw, center: false });
    prims.push(DuctPrim::Line { a: q2, b: p2 - n_in2 * hw, center: false });
    let th = label_height(w);
    prims.push(DuctPrim::Label { at: v - bis * (hw + th), text: size.label(), height: th, rotation: 0.0 });
    Some(ElbowPlan { prims, trim: t, radius: r, clamped })
}

/// 중심선 점들 `points`와 구간별 크기 `sizes`(구간 i = points[i] → points[i+1], 모자라면 마지막
/// 크기 유지)로 직관·엘보·레듀서를 자동 생성한다.
///
/// - 꺾이는 꼭짓점: 실제 꺾임각 θ의 엘보, `T ≤ 0.45·min(직전 구간, 다음 구간 − 레듀서 길이)`로 클램핑.
/// - 크기가 바뀌는 구간: 앞 구간 크기로 엘보를 그린 뒤 그 출구 접점에서 다음 구간 시작까지 레듀서 삽입.
/// - 각 엘보·레듀서·직관 끝은 서로 맞닿는다(직관 외곽선 끝 = 엘보 마구리선 끝 = 레듀서 단면 끝).
pub fn build_duct_route(points: &[Vec2], sizes: &[DuctSize], k: f64, reducer_len: f64) -> RoutePlan {
    let mut plan = RoutePlan::default();
    if !(k > 0.0) {
        return plan;
    }
    // 연속 중복점 정리.
    let mut pts: Vec<Vec2> = Vec::with_capacity(points.len());
    for p in points {
        if !p.is_finite() {
            continue;
        }
        if pts.last().is_some_and(|l| l.near(*p, 1e-6)) {
            continue;
        }
        pts.push(*p);
    }
    if pts.len() < 2 || sizes.is_empty() {
        return plan;
    }
    let n = pts.len() - 1;
    let mut seg_size: Vec<DuctSize> = Vec::with_capacity(n);
    for i in 0..n {
        let s = sizes.get(i).copied().or_else(|| sizes.last().copied()).unwrap_or(DuctSize::Circle { d: DEFAULT_D });
        if !s.is_valid() {
            return plan;
        }
        seg_size.push(s);
    }
    let dirs: Vec<Vec2> = (0..n).map(|i| (pts[i + 1] - pts[i]).normalized()).collect();
    let lens: Vec<f64> = (0..n).map(|i| (pts[i + 1] - pts[i]).len()).collect();
    if dirs.iter().any(|d| *d == Vec2::ZERO) {
        return plan;
    }
    // 구간 시작 꼭짓점의 레듀서(앞 구간과 크기가 다를 때)와 길이.
    let mut lead_red = vec![0.0_f64; n];
    for i in 1..n {
        if !seg_size[i - 1].same(seg_size[i]) {
            let want = if reducer_len.is_finite() && reducer_len > 0.0 { reducer_len } else { 300.0 };
            let fit = lens[i] * 0.4;
            let l = want.min(fit);
            if l < want - 1e-6 {
                plan.warnings.push(format!("구간 {}이 짧아 레듀서 길이를 {} mm로 줄였습니다.", i, fmt_mm(l)));
            }
            if l > 1e-6 {
                lead_red[i] = l;
            } else {
                plan.warnings.push(format!("구간 {}이 너무 짧아 레듀서를 넣지 못했습니다.", i));
            }
        }
    }
    let usable: Vec<f64> = (0..n).map(|i| (lens[i] - lead_red[i]).max(0.0)).collect();
    // 꺾임 꼭짓점 i = 1..n-1 → elbows[i-1].
    let mut elbows: Vec<Option<ElbowPlan>> = Vec::with_capacity(n.saturating_sub(1));
    for i in 1..n {
        let u1 = dirs[i - 1];
        let u2 = dirs[i];
        let turn = u1.cross(u2).atan2(u1.dot(u2));
        let sweep = turn.abs();
        if sweep < 1e-4 {
            elbows.push(None);
            plan.elbow_radii.push(0.0);
            continue;
        }
        if sweep > PI - 1e-3 {
            plan.warnings.push(format!("꼭짓점 {}이 180° 되돌림이라 엘보 없이 이어 그립니다.", i));
            elbows.push(None);
            plan.elbow_radii.push(0.0);
            continue;
        }
        let t_limit = 0.45 * usable[i - 1].min(usable[i]);
        match elbow_at(pts[i], u1, u2, seg_size[i - 1], k, t_limit) {
            Some(ep) => {
                if ep.clamped {
                    plan.clamped = true;
                    plan.warnings.push(format!("짧은 구간 때문에 꼭짓점 {} 엘보 반지름을 {} mm로 줄였습니다.", i, fmt_mm(ep.radius)));
                }
                plan.elbow_radii.push(ep.radius);
                elbows.push(Some(ep));
            }
            None => {
                plan.warnings.push(format!("꼭짓점 {}에 엘보를 넣을 공간이 없어 직선으로 이었습니다.", i));
                plan.elbow_radii.push(0.0);
                elbows.push(None);
            }
        }
    }
    // 조각 방출: 구간 i → 레듀서(구간 시작) → 직관 → 꼭짓점 i+1 엘보.
    for i in 0..n {
        let trim_start = if i == 0 { 0.0 } else { elbows[i - 1].as_ref().map_or(0.0, |e| e.trim) };
        let trim_end = if i + 1 == n { 0.0 } else { elbows[i].as_ref().map_or(0.0, |e| e.trim) };
        if lead_red[i] > 1e-6
            && push_reducer(&mut plan.prims, pts[i] + dirs[i] * trim_start, dirs[i], lead_red[i], seg_size[i - 1], seg_size[i], false, true)
        {
            plan.reducer_count += 1;
        }
        let a = pts[i] + dirs[i] * (trim_start + lead_red[i]);
        let b = pts[i + 1] - dirs[i] * trim_end;
        if push_straight(&mut plan.prims, a, b, seg_size[i], true) {
            plan.straight_count += 1;
        } else {
            plan.warnings.push(format!("구간 {}의 직관 길이가 0이 되어 건너뛰었습니다.", i + 1));
        }
        if i + 1 < n
            && let Some(ep) = elbows[i].as_ref()
        {
            plan.prims.extend(ep.prims.iter().cloned());
            plan.elbow_count += 1;
        }
    }
    plan
}

// ---------------------------------------------------------------------------------------------
// Insertion
// ---------------------------------------------------------------------------------------------

fn prim_entities(s: &Session, prims: &[DuctPrim]) -> Vec<(EntityKind, &'static str)> {
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let mut out = Vec::with_capacity(prims.len());
    for p in prims {
        match p {
            DuctPrim::Line { a, b, center } => {
                let kind = EntityKind::Line(cadcraft_doc::Line { a: a.to3(0.0), b: b.to3(0.0) });
                out.push((kind, if *center { LAYER_CENTER } else { LAYER_OUTLINE }));
            }
            DuctPrim::Arc { center, radius, start, end, center_line } => {
                let kind = EntityKind::Arc(cadcraft_doc::Arc {
                    center: center.to3(0.0),
                    radius: *radius,
                    start: cadcraft_geom::norm_angle(*start),
                    end: cadcraft_geom::norm_angle(*end),
                });
                out.push((kind, if *center_line { LAYER_CENTER } else { LAYER_OUTLINE }));
            }
            DuctPrim::Circle { center, radius } => {
                out.push((EntityKind::Circle(cadcraft_doc::Circle { center: center.to3(0.0), radius: *radius }), LAYER_OUTLINE));
            }
            DuctPrim::Label { at, text, height, rotation } => {
                let t = make_text(s, &style, *at, text, *height, *rotation, (HAlign::Left, VAlign::Baseline));
                out.push((t, LAYER_TEXT));
            }
        }
    }
    out
}

/// 미리보기용 엔티티(라벨 제외).
fn preview_entities(prims: &[DuctPrim]) -> Vec<EntityKind> {
    let mut out = Vec::with_capacity(prims.len());
    for p in prims {
        match p {
            DuctPrim::Line { a, b, .. } => out.push(EntityKind::Line(cadcraft_doc::Line { a: a.to3(0.0), b: b.to3(0.0) })),
            DuctPrim::Arc { center, radius, start, end, .. } => out.push(EntityKind::Arc(cadcraft_doc::Arc {
                center: center.to3(0.0),
                radius: *radius,
                start: cadcraft_geom::norm_angle(*start),
                end: cadcraft_geom::norm_angle(*end),
            })),
            DuctPrim::Circle { center, radius } => out.push(EntityKind::Circle(cadcraft_doc::Circle { center: center.to3(0.0), radius: *radius })),
            DuctPrim::Label { .. } => {}
        }
    }
    out
}

fn insert_duct(s: &mut Session, prims: &[DuctPrim]) -> Result<Vec<cadcraft_doc::Handle>> {
    if prims.is_empty() {
        return Err(bad("duct", "그릴 형상이 없습니다 — 점이나 크기를 확인하세요"));
    }
    ensure_layers(s)?;
    let ents = prim_entities(s, prims);
    let mut handles = Vec::with_capacity(ents.len());
    for (kind, layer) in ents {
        handles.push(s.add_entity_on(kind, Some(layer))?);
    }
    Ok(handles)
}

fn warning_suffix(plan: &RoutePlan) -> String {
    if plan.warnings.is_empty() { String::new() } else { format!(" 주의: {}", plan.warnings.join(" / ")) }
}

// ---------------------------------------------------------------------------------------------
// Parameter parsing
// ---------------------------------------------------------------------------------------------

fn shape_of(p: &Value) -> std::result::Result<DuctShape, String> {
    match p.get("shape").and_then(Value::as_str) {
        Some(s) => DuctShape::from_key(s).ok_or_else(|| format!("알 수 없는 덕트 단면 `{s}`: circle, rect")),
        None => Ok(DuctShape::Circle),
    }
}

fn default_size(shape: DuctShape) -> DuctSize {
    match shape {
        DuctShape::Circle => DuctSize::Circle { d: DEFAULT_D },
        DuctShape::Rect => DuctSize::Rect { w: DEFAULT_W, h: DEFAULT_H },
    }
}

/// 첫 크기: 원형 `D1`/`D`, 사각 `W1`/`W`·`H1`/`H`.
fn primary_size(cmd: &str, p: &Value, shape: DuctShape) -> Result<Option<DuctSize>> {
    match shape {
        DuctShape::Circle => {
            let d = size_param(cmd, p, "D1", false)?.or(size_param(cmd, p, "D", false)?);
            Ok(d.map(|d| DuctSize::Circle { d }))
        }
        DuctShape::Rect => {
            let w = size_param(cmd, p, "W1", false)?.or(size_param(cmd, p, "W", false)?);
            let h = size_param(cmd, p, "H1", false)?.or(size_param(cmd, p, "H", false)?);
            if w.is_none() && h.is_none() {
                return Ok(None);
            }
            Ok(Some(DuctSize::Rect { w: w.unwrap_or(DEFAULT_W), h: h.unwrap_or(DEFAULT_H) }))
        }
    }
}

/// 바뀐 뒤 크기: 원형 `D2`, 사각 `W2`·`H2` (사각은 둘 다 필요).
fn secondary_size(cmd: &str, p: &Value, shape: DuctShape) -> Result<Option<DuctSize>> {
    match shape {
        DuctShape::Circle => {
            let d = size_param(cmd, p, "D2", false)?;
            Ok(d.map(|d| DuctSize::Circle { d }))
        }
        DuctShape::Rect => {
            let w = size_param(cmd, p, "W2", false)?;
            let h = size_param(cmd, p, "H2", false)?;
            match (w, h) {
                (None, None) => Ok(None),
                (Some(w), Some(h)) => Ok(Some(DuctSize::Rect { w, h })),
                _ => Err(bad(cmd, "사각 레듀서는 `W2`와 `H2`를 모두 주세요")),
            }
        }
    }
}

/// 직접 입력한 덕트 크기 문자열을 읽는다.
/// - 원형: `250`, `Ø250`, `ø250`, `d250` (숫자 하나)
/// - 사각: `400x300`, `400×300`, `400*300`, `400,300`, `400 300` (가로·세로 두 숫자)
/// 0보다 큰 유한한 수만 받는다.
fn parse_duct_size_input(text: &str) -> std::result::Result<DuctSize, String> {
    let raw = text.trim();
    if raw.is_empty() {
        return Err("빈 입력".into());
    }
    let body = raw.strip_prefix(['Ø', 'ø', 'φ', 'Φ', 'd', 'D']).unwrap_or(raw).trim();
    let lower = body.to_ascii_lowercase();
    let has_sep = lower.chars().any(|c| matches!(c, 'x' | '×' | '*' | ',') || c.is_whitespace());
    let tokens: Vec<&str> = lower.split(|c: char| matches!(c, 'x' | '×' | '*' | ',') || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
    let positive = |t: &str| -> std::result::Result<f64, String> {
        t.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| format!("덕트 크기를 읽을 수 없습니다 (입력: `{raw}`) — 원형 `250` 또는 사각 `400x300`처럼 0보다 큰 숫자로 입력하세요"))
    };
    match tokens.as_slice() {
        [one] if !has_sep => Ok(DuctSize::Circle { d: positive(one)? }),
        [w, h] => Ok(DuctSize::Rect { w: positive(w)?, h: positive(h)? }),
        _ => Err(format!("덕트 크기를 읽을 수 없습니다 (입력: `{raw}`) — 원형 `250` 또는 사각 `400x300`처럼 입력하세요")),
    }
}

/// 구간별 크기 목록. `s2`가 있고 `s1`과 다르면 폴리라인 길이의 중간에 가장 가까운 꼭짓점부터 `s2`.
fn route_sizes(points: &[Vec2], s1: DuctSize, s2: Option<DuctSize>) -> Vec<DuctSize> {
    let n = points.len().saturating_sub(1);
    if n == 0 {
        return Vec::new();
    }
    let Some(s2) = s2 else { return vec![s1; n] };
    if s1.same(s2) || n == 1 {
        return vec![s1; n];
    }
    let total: f64 = points.windows(2).map(|w| w[0].dist(w[1])).sum();
    let half = total * 0.5;
    let mut acc = 0.0;
    let mut change_at = n;
    let mut best = f64::INFINITY;
    for i in 1..points.len() - 1 {
        acc += points[i - 1].dist(points[i]);
        let d = (acc - half).abs();
        if d < best {
            best = d;
            change_at = i;
        }
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(if i < change_at { s1 } else { s2 });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Commands (JSON)
// ---------------------------------------------------------------------------------------------

fn run_section(s: &mut Session, p: &Value) -> Result<Value> {
    let shape = shape_of(p).map_err(|m| bad(CMD_SECTION, m))?;
    let size = primary_size(CMD_SECTION, p, shape)?.unwrap_or_else(|| default_size(shape));
    let at = point_req(CMD_SECTION, p, "at")?;
    let prims = section_prims(at, size);
    let handles = insert_duct(s, &prims)?;
    let label = size.label();
    s.echo(format!("덕트 단면 {label}: 객체 {}개를 삽입했습니다.", handles.len()));
    Ok(json!({
        "shape": shape.key(), "label": label, "widthMm": size.width(), "heightMm": size.height(),
        "entities": handles.len(), "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

fn run_line(s: &mut Session, p: &Value) -> Result<Value> {
    let shape = shape_of(p).map_err(|m| bad(CMD_LINE, m))?;
    let size = primary_size(CMD_LINE, p, shape)?.unwrap_or_else(|| default_size(shape));
    let (a, b) = match (point_param(p, "p1"), point_param(p, "p2")) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            let a = point_param(p, "p1").or(point_param(p, "at")).ok_or_else(|| bad(CMD_LINE, "`p1`(시작점) 또는 `at`을 [x, y]로 주세요"))?;
            let len = size_param(CMD_LINE, p, "length", false)?
                .or(size_param(CMD_LINE, p, "L", false)?)
                .ok_or_else(|| bad(CMD_LINE, "`p2`(끝점) 또는 `length`(길이 mm)를 주세요"))?;
            let ang = f64_or(p, "angle", 0.0).to_radians();
            (a, a + Vec2::from_angle(ang) * len)
        }
    };
    let d = b - a;
    let length = d.len();
    if length < 1e-6 {
        return Err(bad(CMD_LINE, "시작점과 끝점이 같아 직관을 그릴 수 없습니다"));
    }
    let prims = straight_prims(a, b, size, true);
    let handles = insert_duct(s, &prims)?;
    let angle = d.angle().to_degrees();
    s.echo(format!("덕트 직관 {} · 길이 {} mm · 각도 {}°: 객체 {}개를 삽입했습니다.", size.label(), fmt_mm(length), fmt_mm(angle), handles.len()));
    Ok(json!({
        "shape": shape.key(), "label": size.label(), "widthMm": size.width(), "heightMm": size.height(),
        "lengthMm": length, "angleDeg": angle, "entities": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

fn run_elbow(s: &mut Session, p: &Value) -> Result<Value> {
    let shape = shape_of(p).map_err(|m| bad(CMD_ELBOW, m))?;
    let size = primary_size(CMD_ELBOW, p, shape)?.unwrap_or_else(|| default_size(shape));
    let at = point_req(CMD_ELBOW, p, "at")?;
    let angle = f64_or(p, "angle", 90.0);
    let k = f64_or(p, "k", f64_or(p, "rOverD", 1.5));
    let dir = f64_or(p, "dir", 0.0).to_radians();
    if !(angle > 0.0 && angle < 180.0) {
        return Err(bad(CMD_ELBOW, format!("엘보 각도는 0~180° 사이여야 합니다 (입력: {})", fmt_mm(angle))));
    }
    if !(k > 0.5) {
        return Err(bad(CMD_ELBOW, format!("곡률비 R/D는 0.5보다 커야 합니다 — 내곽 반지름이 0 이하가 됩니다 (입력: {})", fmt_mm(k))));
    }
    let u1 = Vec2::from_angle(dir);
    let u2 = u1.rotate(angle.to_radians());
    let plan =
        elbow_at(at, u1, u2, size, k, f64::INFINITY).ok_or_else(|| bad(CMD_ELBOW, "엘보 형상을 만들 수 없습니다 — 각도와 크기를 확인하세요"))?;
    let handles = insert_duct(s, &plan.prims)?;
    let w = size.width();
    let r = plan.radius;
    s.echo(format!("덕트 엘보 {} · {}° · 중심 반지름 R {} mm: 객체 {}개를 삽입했습니다.", size.label(), fmt_mm(angle), fmt_mm(r), handles.len()));
    Ok(json!({
        "shape": shape.key(), "label": size.label(), "widthMm": w, "heightMm": size.height(),
        "angleDeg": angle, "k": k, "centerRadiusMm": r, "innerRadiusMm": r - w * 0.5, "outerRadiusMm": r + w * 0.5,
        "tangentTrimMm": plan.trim, "entities": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

fn run_reducer(s: &mut Session, p: &Value) -> Result<Value> {
    let shape = shape_of(p).map_err(|m| bad(CMD_REDUCER, m))?;
    let s1 = primary_size(CMD_REDUCER, p, shape)?.unwrap_or_else(|| default_size(shape));
    let s2 = secondary_size(CMD_REDUCER, p, shape)?.ok_or_else(|| bad(CMD_REDUCER, "작은 쪽 크기 `D2`(원형) 또는 `W2`·`H2`(사각)를 주세요"))?;
    if !(s1.width() > s2.width() + 1e-6) {
        return Err(bad(CMD_REDUCER, format!("큰 쪽 폭 {}이 작은 쪽 폭 {}보다 커야 합니다", fmt_mm(s1.width()), fmt_mm(s2.width()))));
    }
    let at = point_req(CMD_REDUCER, p, "at")?;
    let length = size_param(CMD_REDUCER, p, "length", false)?
        .or(size_param(CMD_REDUCER, p, "L", false)?)
        .ok_or_else(|| bad(CMD_REDUCER, "레듀서 길이 `length`(mm)를 주세요"))?;
    let angle = f64_or(p, "angle", 0.0).to_radians();
    let eccentric = bool_or(p, "eccentric", false);
    let prims = reducer_prims(at, Vec2::from_angle(angle), length, s1, s2, eccentric, true);
    if prims.is_empty() {
        return Err(bad(CMD_REDUCER, "레듀서 형상을 만들 수 없습니다 — 길이와 크기를 확인하세요"));
    }
    let handles = insert_duct(s, &prims)?;
    s.echo(format!("덕트 레듀서 {} → {} · 길이 {} mm: 객체 {}개를 삽입했습니다.", s1.label(), s2.label(), fmt_mm(length), handles.len()));
    Ok(json!({
        "shape": shape.key(), "labelFrom": s1.label(), "labelTo": s2.label(), "bigWidthMm": s1.width(), "smallWidthMm": s2.width(),
        "lengthMm": length, "eccentric": eccentric, "entities": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

fn points_for_route(s: &Session, p: &Value) -> Result<Vec<Vec2>> {
    if p.get("points").is_some() {
        return points_param(p, "points").ok_or_else(|| bad(CMD_ROUTE, "`points`는 [[x, y], …] 점 목록이어야 합니다"));
    }
    let hs = targets(s, p)?;
    let Some(h) = hs.first().copied() else {
        return Err(bad(CMD_ROUTE, "중심선 점 `points`를 주거나 폴리라인·선을 선택한 뒤 실행하세요"));
    };
    let d = s.doc()?;
    let e = d.entity(h).ok_or_else(|| bad(CMD_ROUTE, "선택한 객체를 찾을 수 없습니다"))?;
    let mut pts: Vec<Vec2> = match &e.kind {
        EntityKind::LwPolyline(lw) => lw.vertices.iter().map(|v| v.p).collect(),
        EntityKind::Line(l) => vec![l.a.xy(), l.b.xy()],
        _ => return Err(bad(CMD_ROUTE, "폴리라인(LWPolyline) 또는 선(Line)만 덕트 중심선으로 바꿀 수 있습니다")),
    };
    if pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.near(*b, 1e-6)) {
        pts.pop();
    }
    Ok(pts)
}

fn run_route(s: &mut Session, p: &Value) -> Result<Value> {
    let shape = shape_of(p).map_err(|m| bad(CMD_ROUTE, m))?;
    let s1 = primary_size(CMD_ROUTE, p, shape)?.unwrap_or_else(|| default_size(shape));
    let s2 = secondary_size(CMD_ROUTE, p, shape)?;
    let k = f64_or(p, "k", 1.5);
    if !(k > 0.0) {
        return Err(bad(CMD_ROUTE, "곡률비 R/D(`k`)는 0보다 커야 합니다"));
    }
    let reducer_len = f64_or(p, "reducerLength", 300.0);
    let pts = points_for_route(s, p)?;
    if pts.len() < 2 {
        return Err(bad(CMD_ROUTE, "중심선 점이 2개 이상 필요합니다"));
    }
    let sizes = route_sizes(&pts, s1, s2);
    let plan = build_duct_route(&pts, &sizes, k, reducer_len);
    if plan.prims.is_empty() {
        return Err(bad(CMD_ROUTE, "덕트를 그릴 수 없습니다 — 점을 확인하세요"));
    }
    let handles = insert_duct(s, &plan.prims)?;
    s.echo(format!(
        "중심선 덕트: 직관 {} · 엘보 {} · 레듀서 {} · 객체 {}개를 삽입했습니다.{}",
        plan.straight_count,
        plan.elbow_count,
        plan.reducer_count,
        handles.len(),
        warning_suffix(&plan)
    ));
    Ok(json!({
        "shape": shape.key(), "pointCount": pts.len(), "straightCount": plan.straight_count, "elbowCount": plan.elbow_count,
        "reducerCount": plan.reducer_count, "clamped": plan.clamped, "elbowRadii": plan.elbow_radii,
        "warnings": plan.warnings, "entities": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------------------------
// Interactive placement (palette buttons) and command-line factories
// ---------------------------------------------------------------------------------------------

fn enabled_of(id: &str) -> fn(&Session) -> std::result::Result<(), String> {
    crate::find_command(id).map_or((|_| Ok(())) as fn(&Session) -> std::result::Result<(), String>, |c| c.enabled)
}

struct DuctSectionM {
    size: DuctSize,
}

impl Interactive for DuctSectionM {
    fn name(&self) -> &'static str {
        "DUCTSECTION"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(format!("덕트 단면 {} 중심점 지정 (Esc 취소)", self.size.label()), Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(p) => {
                let prims = section_prims(p, self.size);
                let handles = insert_duct(s, &prims)?;
                s.echo(format!("덕트 단면 {}: 객체 {}개를 삽입했습니다.", self.size.label(), handles.len()));
                Ok(Step::Cancel)
            }
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        preview_entities(&section_prims(cursor, self.size))
    }
}

struct DuctRunM {
    size: DuctSize,
    start: Option<Vec2>,
}

impl DuctRunM {
    fn prims(&self, a: Vec2, b: Vec2) -> Vec<DuctPrim> {
        straight_prims(a, b, self.size, true)
    }
}

impl Interactive for DuctRunM {
    fn name(&self) -> &'static str {
        "DUCTLINE"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.start.is_none() {
            Prompt::new(format!("덕트 직관 {} 시작점 지정 (Esc 취소)", self.size.label()), Accept::POINT)
        } else {
            Prompt::new(format!("덕트 직관 {} 끝점 지정 (Esc 취소)", self.size.label()), Accept::POINT).base_opt(self.start)
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(p) => match self.start {
                None => {
                    self.start = Some(p);
                    Ok(Step::Continue)
                }
                Some(a) => {
                    let len = (p - a).len();
                    if len < 1e-6 {
                        s.echo("시작점과 같은 점입니다 — 끝점을 다시 지정하세요.");
                        return Ok(Step::Continue);
                    }
                    let prims = self.prims(a, p);
                    let handles = insert_duct(s, &prims)?;
                    s.echo(format!("덕트 직관 {} · 길이 {} mm: 객체 {}개를 삽입했습니다.", self.size.label(), fmt_mm(len), handles.len()));
                    Ok(Step::Cancel)
                }
            },
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        match self.start {
            Some(a) => preview_entities(&self.prims(a, cursor)),
            None => {
                let w = self.size.width().max(1.0);
                preview_entities(&self.prims(cursor, cursor + Vec2::new(w * 3.0, 0.0)))
            }
        }
    }
}

struct DuctElbowM {
    size: DuctSize,
    angle_deg: f64,
    k: f64,
}

impl DuctElbowM {
    fn prims_at(&self, v: Vec2) -> Vec<DuctPrim> {
        let u1 = Vec2::X;
        let u2 = u1.rotate(self.angle_deg.to_radians());
        elbow_at(v, u1, u2, self.size, self.k, f64::INFINITY).map(|p| p.prims).unwrap_or_default()
    }
}

impl Interactive for DuctElbowM {
    fn name(&self) -> &'static str {
        "DUCTELBOW"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(format!("덕트 엘보 {} · {}° 꼭짓점 지정 (Esc 취소)", self.size.label(), fmt_mm(self.angle_deg)), Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(v) => {
                let prims = self.prims_at(v);
                if prims.is_empty() {
                    s.echo("엘보 형상을 만들 수 없습니다 — 각도와 크기를 확인하세요.");
                    return Ok(Step::Cancel);
                }
                let handles = insert_duct(s, &prims)?;
                s.echo(format!("덕트 엘보 {} · {}°: 객체 {}개를 삽입했습니다.", self.size.label(), fmt_mm(self.angle_deg), handles.len()));
                Ok(Step::Cancel)
            }
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        preview_entities(&self.prims_at(cursor))
    }
}

struct DuctReducerM {
    size1: DuctSize,
    size2: DuctSize,
    length: f64,
    eccentric: bool,
}

impl DuctReducerM {
    fn prims_at(&self, at: Vec2) -> Vec<DuctPrim> {
        reducer_prims(at, Vec2::X, self.length, self.size1, self.size2, self.eccentric, true)
    }
}

impl Interactive for DuctReducerM {
    fn name(&self) -> &'static str {
        "DUCTREDUCER"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(format!("덕트 레듀서 {} → {} 큰 끝 중심점 지정 (Esc 취소)", self.size1.label(), self.size2.label()), Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(at) => {
                let prims = self.prims_at(at);
                let handles = insert_duct(s, &prims)?;
                s.echo(format!("덕트 레듀서 {} → {}: 객체 {}개를 삽입했습니다.", self.size1.label(), self.size2.label(), handles.len()));
                Ok(Step::Cancel)
            }
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        preview_entities(&self.prims_at(cursor))
    }
}

struct DuctRouteM {
    size_a: DuctSize,
    size_b: Option<DuctSize>,
    use_b: bool,
    k: f64,
    reducer_len: f64,
    points: Vec<Vec2>,
    seg_sizes: Vec<DuctSize>,
    /// `[Size]` 뒤 새 크기를 직접 입력받는 중 (v5.23.1).
    awaiting_size: bool,
}

impl DuctRouteM {
    fn new(size_a: DuctSize, size_b: Option<DuctSize>, k: f64, reducer_len: f64) -> Self {
        DuctRouteM {
            size_a,
            size_b: size_b.filter(|b| !b.same(size_a)),
            use_b: false,
            k,
            reducer_len,
            points: Vec::new(),
            seg_sizes: Vec::new(),
            awaiting_size: false,
        }
    }
    fn next_size(&self) -> DuctSize {
        if self.use_b { self.size_b.unwrap_or(self.size_a) } else { self.size_a }
    }
    /// 직접 입력한 크기를 다음 구간 크기로 삼는다. 첫 크기와 같으면 원래 크기로 돌아가고, 다르면
    /// 그 크기를 `size_b`로 두어 빈 Enter `[Size]`로 첫 크기와 오갈 수 있게 한다.
    fn set_next_size(&mut self, size: DuctSize) {
        if size.same(self.size_a) {
            self.use_b = false;
        } else {
            self.size_b = Some(size);
            self.use_b = true;
        }
    }
    fn push_point(&mut self, p: Vec2) {
        if let Some(last) = self.points.last() {
            if last.near(p, 1e-6) {
                return;
            }
            let sz = self.next_size();
            self.seg_sizes.push(sz);
        }
        self.points.push(p);
    }
    /// 직전 점 하나(와 그 구간 크기)를 되돌린다. 되돌릴 점이 없으면 `false`.
    fn undo_point(&mut self) -> bool {
        if self.points.pop().is_none() {
            return false;
        }
        self.seg_sizes.pop();
        true
    }
    /// `[Size]` 키워드: 새 크기를 직접 입력받는 모드로 들어간다.
    fn begin_size(&mut self, s: &mut Session) {
        self.awaiting_size = true;
        s.echo(format!("현재 크기 {} — 새 덕트 크기를 입력하세요 (원형 250 / 사각 400x300).", self.next_size().label()));
    }
    /// 점 프롬프트의 키워드(영문 키워드·짧은 별칭·한글 별칭) 처리.
    fn keyword(&mut self, s: &mut Session, k: &str) {
        let k = k.trim();
        if k.eq_ignore_ascii_case("size") || k.eq_ignore_ascii_case("s") || k == "크기" {
            self.begin_size(s);
        } else if k.eq_ignore_ascii_case("undo") || k.eq_ignore_ascii_case("u") || k == "취소" {
            if self.undo_point() {
                s.echo(format!("직전 점을 취소했습니다 — 남은 점 {}개 · 다음 구간 크기 {}.", self.points.len(), self.next_size().label()));
            } else {
                s.echo("취소할 점이 없습니다.");
            }
        }
    }
    /// 직접 크기 입력 프롬프트. 미리 정한 다른 크기가 있으면 빈 Enter로 그 크기로 전환된다.
    fn size_prompt(&self) -> Prompt {
        let toggle_to = match (self.use_b, self.size_b) {
            (true, Some(_)) => Some(self.size_a),
            (false, Some(b)) => Some(b),
            _ => None,
        };
        match toggle_to {
            Some(alt) => {
                let label = alt.label();
                Prompt::new(format!("새 덕트 크기 입력 — 원형 250 / 사각 400x300 (빈 엔터: {label}로 전환)"), Accept::TEXT).default(label)
            }
            None => Prompt::new("새 덕트 크기 입력 — 원형 250 / 사각 400x300 (빈 엔터: 취소)", Accept::TEXT),
        }
    }
    /// 직접 크기 입력 모드의 입력 처리. 잘못된 값은 에러만 남기고 크기를 유지한다.
    fn input_size(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Text(t) => {
                self.awaiting_size = false;
                match parse_duct_size_input(&t) {
                    Ok(size) => {
                        self.set_next_size(size);
                        s.echo(format!("다음 구간 크기: {}.", self.next_size().label()));
                    }
                    Err(msg) => s.echo(format!("{msg} — 크기 {} 그대로입니다. [Size]를 다시 눌러 입력하세요.", self.next_size().label())),
                }
                Ok(Step::Continue)
            }
            Input::Enter => {
                self.awaiting_size = false;
                if self.size_b.is_some() {
                    self.use_b = !self.use_b;
                    s.echo(format!("다음 구간 크기: {}.", self.next_size().label()));
                } else {
                    s.echo(format!("크기 변경을 취소했습니다 — 크기 {}.", self.next_size().label()));
                }
                Ok(Step::Continue)
            }
            Input::Cancel => {
                self.awaiting_size = false;
                s.echo(format!("크기 입력을 취소했습니다 — 크기 {}.", self.next_size().label()));
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }
    fn plan(&self, cursor: Option<Vec2>) -> RoutePlan {
        let mut pts = self.points.clone();
        let mut sizes = self.seg_sizes.clone();
        if let Some(c) = cursor
            && let Some(last) = self.points.last()
            && !last.near(c, 1e-6)
        {
            pts.push(c);
            sizes.push(self.next_size());
        }
        if pts.len() < 2 {
            return RoutePlan::default();
        }
        build_duct_route(&pts, &sizes, self.k, self.reducer_len)
    }
    fn commit(&mut self, s: &mut Session) -> Result<Step> {
        let plan = self.plan(None);
        if self.points.len() < 2 || plan.prims.is_empty() {
            s.echo("중심선 점이 2개 미만이라 덕트를 그리지 않았습니다.");
            return Ok(Step::Cancel);
        }
        let handles = insert_duct(s, &plan.prims)?;
        s.echo(format!(
            "중심선 덕트: 직관 {} · 엘보 {} · 레듀서 {} · 객체 {}개를 삽입했습니다.{}",
            plan.straight_count,
            plan.elbow_count,
            plan.reducer_count,
            handles.len(),
            warning_suffix(&plan)
        ));
        Ok(Step::Cancel)
    }
}

impl Interactive for DuctRouteM {
    fn name(&self) -> &'static str {
        "DUCTROUTE"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.awaiting_size {
            return self.size_prompt();
        }
        let cur = self.next_size().label();
        if self.points.is_empty() {
            Prompt::new(format!("중심선 덕트 시작점 지정 · 크기 {cur} (Esc 취소)"), Accept::POINT)
        } else {
            // v5.23.1: size_b 유무와 상관없이 첫 점 뒤에는 [Size/Undo]를 항상 보여 준다.
            Prompt::new(format!("중심선 다음 점 지정 · 다음 구간 {cur} · Enter 종료"), Accept::POINT).kw(&["Size", "Undo"])
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.awaiting_size {
            return self.input_size(s, i);
        }
        match i {
            Input::Point(p) => {
                self.push_point(p);
                Ok(Step::Continue)
            }
            Input::Keyword(k) => {
                self.keyword(s, &k);
                Ok(Step::Continue)
            }
            Input::Text(t) => {
                // `Size`·`Undo`는 프롬프트 키워드라 Keyword로 오지만, 한글 별칭(`크기`·`취소`)은 Text로 온다.
                let t = t.trim();
                if t == "크기" || t == "취소" {
                    self.keyword(s, t);
                }
                Ok(Step::Continue)
            }
            Input::Enter => self.commit(s),
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        preview_entities(&self.plan(Some(cursor)).prims)
    }
}

impl Session {
    /// 팔레트의 `덕트 그리기` 버튼이 부르는 진입점. `kind`: `section` | `run` | `elbow` | `reducer` | `route`.
    /// 크기는 `덕트·풍량` 탭의 현재 값이 그대로 실려 온다(원형 `D`, 사각 `W`·`H`).
    pub fn start_duct_placement(&mut self, params: &Value) -> Result<()> {
        let kind = params.get("kind").and_then(Value::as_str).unwrap_or("section").trim().to_ascii_lowercase();
        let shape = shape_of(params).map_err(|m| bad("duct", m))?;
        match kind.as_str() {
            "section" | "단면" => {
                let size = primary_size("duct", params, shape)?.unwrap_or_else(|| default_size(shape));
                self.launch_interactive(CMD_SECTION, enabled_of(CMD_SECTION), Box::new(DuctSectionM { size }))
            }
            "run" | "line" | "직관" => {
                let size = primary_size("duct", params, shape)?.unwrap_or_else(|| default_size(shape));
                self.launch_interactive(CMD_LINE, enabled_of(CMD_LINE), Box::new(DuctRunM { size, start: None }))
            }
            "elbow" | "엘보" => {
                let size = primary_size("duct", params, shape)?.unwrap_or_else(|| default_size(shape));
                let angle = f64_or(params, "angle", 90.0);
                let k = f64_or(params, "k", 1.5);
                if !(angle > 0.0 && angle < 180.0) {
                    return Err(bad("duct", format!("엘보 각도는 0~180° 사이여야 합니다 (입력: {})", fmt_mm(angle))));
                }
                if !(k > 0.5) {
                    return Err(bad("duct", format!("곡률비 R/D는 0.5보다 커야 합니다 (입력: {})", fmt_mm(k))));
                }
                self.launch_interactive(CMD_ELBOW, enabled_of(CMD_ELBOW), Box::new(DuctElbowM { size, angle_deg: angle, k }))
            }
            "reducer" | "레듀서" => {
                let s1 = primary_size("duct", params, shape)?.unwrap_or_else(|| default_size(shape));
                let s2 = secondary_size("duct", params, shape)?.ok_or_else(|| bad("duct", "작은 쪽 크기 D2(원형) 또는 W2·H2(사각)를 입력하세요"))?;
                if !(s1.width() > s2.width() + 1e-6) {
                    return Err(bad("duct", format!("레듀서는 큰 쪽 폭 {}이 작은 쪽 폭 {}보다 커야 합니다", fmt_mm(s1.width()), fmt_mm(s2.width()))));
                }
                let length = f64_or(params, "length", 500.0);
                if !(length > 0.0) {
                    return Err(bad("duct", "레듀서 길이는 0보다 커야 합니다"));
                }
                let eccentric = bool_or(params, "eccentric", false);
                self.launch_interactive(CMD_REDUCER, enabled_of(CMD_REDUCER), Box::new(DuctReducerM { size1: s1, size2: s2, length, eccentric }))
            }
            "route" | "중심선" => {
                let s1 = primary_size("duct", params, shape)?.unwrap_or_else(|| default_size(shape));
                let s2 = secondary_size("duct", params, shape)?;
                let k = f64_or(params, "k", 1.5);
                if !(k > 0.0) {
                    return Err(bad("duct", "곡률비 R/D는 0보다 커야 합니다"));
                }
                let reducer_len = f64_or(params, "reducerLength", f64_or(params, "length", 300.0));
                self.launch_interactive(CMD_ROUTE, enabled_of(CMD_ROUTE), Box::new(DuctRouteM::new(s1, s2, k, reducer_len)))
            }
            other => Err(bad("duct", format!("알 수 없는 덕트 그리기 종류 `{other}`: section, run, elbow, reducer, route"))),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Command registration
// ---------------------------------------------------------------------------------------------

fn factory_section(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DuctSectionM { size: default_size(DuctShape::Circle) }))
}

fn factory_line(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DuctRunM { size: default_size(DuctShape::Circle), start: None }))
}

fn factory_elbow(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DuctElbowM { size: default_size(DuctShape::Circle), angle_deg: 90.0, k: 1.5 }))
}

fn factory_reducer(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DuctReducerM { size1: default_size(DuctShape::Circle), size2: DuctSize::Circle { d: 250.0 }, length: 500.0, eccentric: false }))
}

fn factory_route(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DuctRouteM::new(default_size(DuctShape::Circle), None, 1.5, 300.0)))
}

/// Command specifications of the duct drawing tools.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD_SECTION, "Duct Section", run_section)
            .alias(&["dsection"])
            .interactive(factory_section)
            .params(
                "Duct cross-section. {at: [x, y] (center), shape?: circle|rect (default circle), D?: mm (default 350) | W?: mm, H?: mm (default 400×300)} → draws circle/rectangle on KSP_OUTLINE, center cross on KSP_CENTER and a size label (ØD or W×H) on KSP_TEXT. Returns {shape, label, widthMm, heightMm, entities, handles}.",
            ),
        CommandSpec::new(CMD_LINE, "Duct Straight Run", run_line)
            .alias(&["dline"])
            .interactive(factory_line)
            .params(
                "Straight duct run: two outer walls + centerline + size label. {p1: [x, y], p2: [x, y]} or {p1|at: [x, y], length: mm, angle?: deg (default 0)}, shape?: circle|rect, D? or W?/H? → {shape, label, widthMm, heightMm, lengthMm, angleDeg, entities, handles}.",
            ),
        CommandSpec::new(CMD_ELBOW, "Duct Elbow", run_elbow)
            .alias(&["delbow"])
            .interactive(factory_elbow)
            .params(
                "Duct elbow: inner/outer/center arcs + two end caps + label. {at: [x, y] (corner point of the centerlines), shape?: circle|rect, D? or W?/H?, angle?: deg (default 90, 0<angle<180; turns CCW), k?: R/D (default 1.5, must be >0.5), dir?: deg (incoming direction, default 0 = +X)} → {shape, label, angleDeg, k, centerRadiusMm, innerRadiusMm, outerRadiusMm, tangentTrimMm, entities, handles}.",
            ),
        CommandSpec::new(CMD_REDUCER, "Duct Reducer", run_reducer)
            .alias(&["dreducer"])
            .interactive(factory_reducer)
            .params(
                "Duct reducer (concentric or eccentric): two taper lines + two end caps + centerline + label. {at: [x, y] (center of the big end), shape?, D1?/D? or W1?/W?, H1?/H?, D2 (small, circle) or W2 & H2 (small, rect), length: mm, angle?: deg (default 0), eccentric?: bool (default false → one side flat on −normal)} → {shape, labelFrom, labelTo, bigWidthMm, smallWidthMm, lengthMm, eccentric, entities, handles}.",
            ),
        CommandSpec::new(CMD_ROUTE, "Duct Route from Centerline", run_route)
            .alias(&["droute", "ckductroute"])
            .interactive(factory_route)
            .params(
                "Auto duct route from a centerline polyline: straight runs + elbows at each turn (R = k·width, tangent T = R·tan(θ/2) clamped to 45 % of the adjacent segments) + a reducer where the size changes. {points: [[x,y],…]} or {handle|selection of a LWPolyline/Line}, shape?: circle|rect, D?/D2? or W?,H?/W2?,H2? (end size: change at the vertex nearest the middle of the polyline length), k?: R/D (default 1.5), reducerLength?: mm (default 300)} → {shape, pointCount, straightCount, elbowCount, reducerCount, clamped, elbowRadii, warnings, entities, handles}. One undo reverts the whole route.",
            ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Interactive;
    use cadcraft_doc::EntityKind;
    use cadcraft_geom::Vec2;

    fn circle(d: f64) -> DuctSize {
        DuctSize::Circle { d }
    }

    fn rect(w: f64, h: f64) -> DuctSize {
        DuctSize::Rect { w, h }
    }

    fn lines(plan: &RoutePlan) -> Vec<(Vec2, Vec2, bool)> {
        plan.prims
            .iter()
            .filter_map(|p| match p {
                DuctPrim::Line { a, b, center } => Some((*a, *b, *center)),
                _ => None,
            })
            .collect()
    }

    fn arcs(plan: &RoutePlan) -> Vec<(Vec2, f64, f64, f64, bool)> {
        plan.prims
            .iter()
            .filter_map(|p| match p {
                DuctPrim::Arc { center, radius, start, end, center_line } => Some((*center, *radius, *start, *end, *center_line)),
                _ => None,
            })
            .collect()
    }

    fn labels(plan: &RoutePlan) -> Vec<String> {
        plan.prims
            .iter()
            .filter_map(|p| match p {
                DuctPrim::Label { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn duct_run_draws_two_walls_a_centerline_and_the_size_label() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let r = s.execute(CMD_LINE, &json!({ "p1": [0, 0], "p2": [1000, 0], "D": 350 })).unwrap();
        assert_eq!(r["label"], json!("Ø350"));
        assert_eq!(r["lengthMm"].as_f64().unwrap(), 1000.0);
        assert_eq!(r["entities"], json!(4), "2 walls + centerline + label");
        let d = s.doc().unwrap();
        let mut walls = 0;
        let mut centers = 0;
        for e in d.model.iter() {
            match &e.kind {
                EntityKind::Line(l) => {
                    assert!(l.a.xy().x.abs() < 1e-9 && (l.b.xy().x - 1000.0).abs() < 1e-9, "runs along +X");
                    let y = l.a.xy().y;
                    assert!((y - l.b.xy().y).abs() < 1e-9);
                    if e.common.layer == LAYER_CENTER {
                        assert!(y.abs() < 1e-9, "centerline on y = 0");
                        centers += 1;
                    } else {
                        assert!((y.abs() - 175.0).abs() < 1e-9, "outer wall at ±D/2 (y = {y})");
                        walls += 1;
                    }
                }
                EntityKind::Text(t) => assert_eq!(t.value, "Ø350"),
                other => panic!("unexpected entity {other:?}"),
            }
        }
        assert_eq!((walls, centers), (2, 1));
        // Rectangular mode: width W = 500, label 500×300 (H only in the label).
        let mut s2 = Session::new();
        s2.execute("new", &json!({})).unwrap();
        let r2 = s2.execute(CMD_LINE, &json!({ "at": [0, 0], "length": 600, "angle": 90, "shape": "rect", "W": 500, "H": 300 })).unwrap();
        assert_eq!(r2["label"], json!("500×300"));
        assert_eq!(r2["widthMm"].as_f64().unwrap(), 500.0);
        assert_eq!(r2["heightMm"].as_f64().unwrap(), 300.0);
        let d2 = s2.doc().unwrap();
        let xs: Vec<f64> = d2
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Line(l) if e.common.layer == LAYER_OUTLINE => Some(l.a.xy().x.abs()),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 2);
        assert!(xs.iter().all(|x| (x - 250.0).abs() < 1e-9), "rectangular walls at ±W/2: {xs:?}");
        assert!(d2.model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "500×300")));
    }

    #[test]
    fn duct_elbow_traces_inner_center_and_outer_arcs_with_end_caps() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let r = s.execute(CMD_ELBOW, &json!({ "at": [0, 0], "D": 350, "angle": 90, "k": 1.5 })).unwrap();
        // R = k·D = 525; inner 350; outer 700; T = R·tan45 = 525.
        assert!((r["centerRadiusMm"].as_f64().unwrap() - 525.0).abs() < 1e-9);
        assert!((r["innerRadiusMm"].as_f64().unwrap() - 350.0).abs() < 1e-9);
        assert!((r["outerRadiusMm"].as_f64().unwrap() - 700.0).abs() < 1e-9);
        assert!((r["tangentTrimMm"].as_f64().unwrap() - 525.0).abs() < 1e-9);
        assert_eq!(r["entities"], json!(6), "3 arcs + 2 caps + label");
        let d = s.doc().unwrap();
        let arcs: Vec<(f64, f64, f64)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Arc(a) => Some((a.radius, a.start, a.end)),
                _ => None,
            })
            .collect();
        assert_eq!(arcs.len(), 3);
        for radius in [350.0, 525.0, 700.0] {
            assert!(arcs.iter().any(|a| (a.0 - radius).abs() < 1e-9), "arc radius {radius}: {arcs:?}");
        }
        for (radius, start, end) in &arcs {
            let sweep = (end - start).rem_euclid(std::f64::consts::TAU);
            assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "90° arc (r {radius}): {start} → {end}");
        }
        // Center of the arc at (−525, 525) (inside corner of the left turn from +X to +Y).
        let arcs_doc: Vec<(Vec2, f64)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Arc(a) => Some((a.center.xy(), a.radius)),
                _ => None,
            })
            .collect();
        for (c, _) in &arcs_doc {
            assert!((c.x + 525.0).abs() < 1e-9 && (c.y - 525.0).abs() < 1e-9, "arc center {c:?}");
        }
        // Two end caps at the tangent points P1 = (−525, 0) and P2 = (0, 525), each 350 long.
        let caps: Vec<(Vec2, Vec2)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Line(l) if e.common.layer == LAYER_OUTLINE => Some((l.a.xy(), l.b.xy())),
                _ => None,
            })
            .collect();
        assert_eq!(caps.len(), 2);
        assert!(caps.iter().any(|(a, b)| (a.dist(*b) - 350.0).abs() < 1e-9 && a.mid(*b).dist(Vec2::new(-525.0, 0.0)) < 1e-9));
        assert!(caps.iter().any(|(a, b)| (a.dist(*b) - 350.0).abs() < 1e-9 && a.mid(*b).dist(Vec2::new(0.0, 525.0)) < 1e-9));
        // 45° preset: T = R·tan(22.5°) = 525·0.41421356 = 217.46; sweep 45°.
        let r45 = s.execute(CMD_ELBOW, &json!({ "at": [2000, 0], "D": 350, "angle": 45 })).unwrap();
        let t45 = 525.0 * (22.5_f64.to_radians()).tan();
        assert!((r45["tangentTrimMm"].as_f64().unwrap() - t45).abs() < 1e-9);
        // Rectangular elbow: width W = 500 → R = 750, inner 500, outer 1000, label 500×300.
        let rr = s.execute(CMD_ELBOW, &json!({ "at": [4000, 0], "shape": "rect", "W": 500, "H": 300, "angle": 90 })).unwrap();
        assert!((rr["centerRadiusMm"].as_f64().unwrap() - 750.0).abs() < 1e-9);
        assert!((rr["innerRadiusMm"].as_f64().unwrap() - 500.0).abs() < 1e-9);
        assert!((rr["outerRadiusMm"].as_f64().unwrap() - 1000.0).abs() < 1e-9);
        assert_eq!(rr["label"], json!("500×300"));
        // k ≤ 0.5 or angle out of range are refused.
        assert!(s.execute(CMD_ELBOW, &json!({ "at": [0, 0], "D": 350, "k": 0.5 })).is_err());
        assert!(s.execute(CMD_ELBOW, &json!({ "at": [0, 0], "D": 350, "angle": 180 })).is_err());
        assert!(s.execute(CMD_ELBOW, &json!({ "at": [0, 0], "D": 350, "angle": 0 })).is_err());
    }

    #[test]
    fn duct_reducer_tapers_from_big_end_to_small_end() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let r = s.execute(CMD_REDUCER, &json!({ "at": [0, 0], "D1": 400, "D2": 350, "length": 500 })).unwrap();
        assert_eq!(r["labelFrom"], json!("Ø400"));
        assert_eq!(r["labelTo"], json!("Ø350"));
        assert_eq!(r["entities"], json!(6), "2 taper + 2 caps + centerline + label");
        let d = s.doc().unwrap();
        let ls: Vec<(Vec2, Vec2, bool)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Line(l) => Some((l.a.xy(), l.b.xy(), e.common.layer == LAYER_CENTER)),
                _ => None,
            })
            .collect();
        assert_eq!(ls.len(), 5);
        // Big-end cap at x = 0 spans 400 (±200); small-end cap at x = 500 spans 350 (±175).
        let cap = |x: f64| -> f64 {
            ls.iter()
                .filter(|(a, b, c)| !*c && (a.x - x).abs() < 1e-9 && (b.x - x).abs() < 1e-9)
                .map(|(a, b, _)| (a.y - b.y).abs())
                .fold(0.0, f64::max)
        };
        assert!((cap(0.0) - 400.0).abs() < 1e-9, "big end span 400");
        assert!((cap(500.0) - 350.0).abs() < 1e-9, "small end span 350");
        // Taper walls join (0, ±200) to (500, ±175).
        assert!(ls.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(0.0, 200.0)) < 1e-9 && b.dist(Vec2::new(500.0, 175.0)) < 1e-9));
        assert!(ls.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(0.0, -200.0)) < 1e-9 && b.dist(Vec2::new(500.0, -175.0)) < 1e-9));
        // Centerline (0,0) → (500,0).
        assert!(ls.iter().any(|(a, b, c)| *c && a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(500.0, 0.0)) < 1e-9));
        // Eccentric: bottom flat at y = −200; small end spans −200 → 150 (350 tall).
        let mut s2 = Session::new();
        s2.execute("new", &json!({})).unwrap();
        s2.execute(CMD_REDUCER, &json!({ "at": [0, 0], "D1": 400, "D2": 350, "length": 500, "eccentric": true })).unwrap();
        let d2 = s2.doc().unwrap();
        let ls2: Vec<(Vec2, Vec2, bool)> = d2
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Line(l) => Some((l.a.xy(), l.b.xy(), e.common.layer == LAYER_CENTER)),
                _ => None,
            })
            .collect();
        assert!(ls2.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(0.0, -200.0)) < 1e-9 && b.dist(Vec2::new(500.0, -200.0)) < 1e-9), "flat bottom");
        assert!(ls2.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(0.0, 200.0)) < 1e-9 && b.dist(Vec2::new(500.0, 150.0)) < 1e-9), "tapered top");
        assert!(
            ls2.iter().any(|(a, b, c)| *c && a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(500.0, -25.0)) < 1e-9),
            "centerline ends at small-end center −25"
        );
        // Rectangular reducer 500×300 → 400×250: drawn width goes 500 → 400, label shows both sizes.
        let rr =
            s2.execute(CMD_REDUCER, &json!({ "at": [0, 0], "shape": "rect", "W1": 500, "H1": 300, "W2": 400, "H2": 250, "length": 300 })).unwrap();
        assert_eq!(rr["labelFrom"], json!("500×300"));
        assert_eq!(rr["labelTo"], json!("400×250"));
        assert_eq!(rr["bigWidthMm"].as_f64().unwrap(), 500.0);
        assert_eq!(rr["smallWidthMm"].as_f64().unwrap(), 400.0);
        // Smaller "small end" or missing D2 is refused.
        assert!(s2.execute(CMD_REDUCER, &json!({ "at": [0, 0], "D1": 350, "D2": 400, "length": 300 })).is_err());
        assert!(s2.execute(CMD_REDUCER, &json!({ "at": [0, 0], "D1": 400, "length": 300 })).is_err());
    }

    #[test]
    fn duct_section_labels_circle_and_rect_and_size() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let r = s.execute(CMD_SECTION, &json!({ "at": [10, 20], "D": 350 })).unwrap();
        assert_eq!(r["label"], json!("Ø350"));
        assert_eq!(r["entities"], json!(4), "circle + 2 center lines + label");
        let d = s.doc().unwrap();
        let c = d
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Circle(c) => Some(c.clone()),
                _ => None,
            })
            .expect("circle");
        assert!((c.radius - 175.0).abs() < 1e-9);
        assert!((c.center.xy() - Vec2::new(10.0, 20.0)).len() < 1e-9);
        assert!(d.model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "Ø350")));
        let rr = s.execute(CMD_SECTION, &json!({ "at": [500, 0], "shape": "rect", "W": 500, "H": 300 })).unwrap();
        assert_eq!(rr["label"], json!("500×300"));
        assert_eq!(rr["entities"], json!(7), "4 sides + 2 center lines + label");
        let d = s.doc().unwrap();
        let outline: Vec<(Vec2, Vec2)> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Line(l) if e.common.layer == LAYER_OUTLINE => Some((l.a.xy(), l.b.xy())),
                _ => None,
            })
            .collect();
        assert_eq!(outline.len(), 4);
        assert!(outline.iter().all(|(a, b)| {
            let dx = (a.x - b.x).abs();
            let dy = (a.y - b.y).abs();
            (dx - 500.0).abs() < 1e-9 && dy < 1e-9 || (dy - 300.0).abs() < 1e-9 && dx < 1e-9
        }));
        assert!(d.model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "500×300")));
    }

    #[test]
    fn duct_route_l_shape_90_makes_two_runs_one_elbow_and_tangent_contact() {
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(2000.0, 0.0), Vec2::new(2000.0, 1500.0)];
        let plan = build_duct_route(&pts, &[circle(350.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(plan.straight_count, 2);
        assert_eq!(plan.elbow_count, 1);
        assert_eq!(plan.reducer_count, 0);
        assert!(!plan.clamped);
        assert!((plan.elbow_radii[0] - 525.0).abs() < 1e-9, "R = k·D = 525");
        // T = R·tan45 = 525 ≤ 0.45·min(2000, 1500) = 675 → not clamped, so the runs are 2000−525 and 1500−525.
        let ls = lines(&plan);
        let outer: Vec<(Vec2, Vec2)> = ls.iter().filter(|(_, _, c)| !*c).map(|(a, b, _)| (*a, *b)).collect();
        let centers: Vec<(Vec2, Vec2)> = ls.iter().filter(|(_, _, c)| *c).map(|(a, b, _)| (*a, *b)).collect();
        // Run 1 centerline (0,0) → (1475,0); run 2 centerline (2000,525) → (2000,1500).
        assert!(centers.iter().any(|(a, b)| a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(1475.0, 0.0)) < 1e-9), "{centers:?}");
        assert!(centers.iter().any(|(a, b)| a.dist(Vec2::new(2000.0, 525.0)) < 1e-9 && b.dist(Vec2::new(2000.0, 1500.0)) < 1e-9), "{centers:?}");
        // Tangent contact: the elbow cap at P1 = (1475, 0) ends exactly where the run-1 walls end.
        let p1 = Vec2::new(1475.0, 0.0);
        let p2 = Vec2::new(2000.0, 525.0);
        let cap1 = outer.iter().find(|(a, b)| a.mid(*b).dist(p1) < 1e-9).expect("cap at P1");
        assert!((cap1.0.dist(cap1.1) - 350.0).abs() < 1e-9);
        let cap2 = outer.iter().find(|(a, b)| a.mid(*b).dist(p2) < 1e-9).expect("cap at P2");
        assert!((cap2.0.dist(cap2.1) - 350.0).abs() < 1e-9);
        // Run-1 wall endpoints at x = 1475 are the same two points as the cap1 ends.
        let wall_ends: Vec<Vec2> = outer
            .iter()
            .filter(|(a, b)| (a.x - 1475.0).abs() < 1e-9 && (b.x - 1475.0).abs() < 1e-9 && a.y.abs() > 1.0)
            .flat_map(|(a, b)| [*a, *b])
            .collect();
        assert!(wall_ends.len() >= 2, "run-1 walls end at x = 1475: {outer:?}");
        for e in [cap1.0, cap1.1] {
            assert!(wall_ends.iter().any(|w| w.dist(e) < 1e-9), "cap end {e:?} touches the run wall ends {wall_ends:?}");
        }
        // Arcs: center 525, inner 350, outer 700, each sweeping 90°.
        let arcs = arcs(&plan);
        assert_eq!(arcs.len(), 3);
        for radius in [350.0, 525.0, 700.0] {
            let a = arcs.iter().find(|a| (a.1 - radius).abs() < 1e-9).unwrap_or_else(|| panic!("arc {radius}"));
            let sweep = (a.3 - a.2).rem_euclid(std::f64::consts::TAU);
            assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "r {radius} sweep {sweep}");
            assert!(a.0.dist(Vec2::new(1475.0, 525.0)) < 1e-9, "center at ({}, {})", a.0.x, a.0.y);
        }
        assert!(labels(&plan).iter().any(|t| t.as_str() == "Ø350"));
    }

    #[test]
    fn duct_route_arbitrary_45_and_60_degree_turns_follow_the_real_angle() {
        // 45° turn: second segment at 45°.
        let turn45 = 45.0_f64.to_radians();
        let second = Vec2::new(2000.0, 0.0) + Vec2::from_angle(turn45) * 1500.0;
        let plan45 = build_duct_route(&[Vec2::new(0.0, 0.0), Vec2::new(2000.0, 0.0), second], &[circle(350.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(plan45.elbow_count, 1);
        let t45 = 525.0 * 22.5_f64.to_radians().tan();
        assert!((plan45.elbow_radii[0] - 525.0).abs() < 1e-9, "R stays 525 (not clamped)");
        assert!(!plan45.clamped);
        let arcs45 = arcs(&plan45);
        let center_arc = arcs45.iter().find(|a| a.4).expect("center arc");
        let sweep45 = (center_arc.3 - center_arc.2).rem_euclid(std::f64::consts::TAU);
        assert!((sweep45 - turn45).abs() < 1e-9, "45° sweep: {sweep45}");
        // Trim along the incoming segment = T = 525·tan(22.5°) = 217.46.
        let centers45: Vec<(Vec2, Vec2)> = lines(&plan45).iter().filter(|(_, _, c)| *c).map(|(a, b, _)| (*a, *b)).collect();
        assert!(centers45.iter().any(|(a, b)| a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(2000.0 - t45, 0.0)) < 1e-6), "{centers45:?}");
        assert!(centers45.iter().any(|(a, b)| a.dist(Vec2::new(2000.0, 0.0) + Vec2::from_angle(turn45) * t45) < 1e-6 && b.dist(second) < 1e-6));
        // 60° turn.
        let turn60 = 60.0_f64.to_radians();
        let third = Vec2::new(2000.0, 0.0) + Vec2::from_angle(turn60) * 1500.0;
        let plan60 = build_duct_route(&[Vec2::new(0.0, 0.0), Vec2::new(2000.0, 0.0), third], &[circle(350.0), circle(350.0)], 1.5, 300.0);
        let arcs60 = arcs(&plan60);
        let center60 = arcs60.iter().find(|a| a.4).expect("center arc");
        let sweep60 = (center60.3 - center60.2).rem_euclid(std::f64::consts::TAU);
        assert!((sweep60 - turn60).abs() < 1e-9, "60° sweep: {sweep60}");
        // T = 525·tan(30°) = 303.11 < 0.45·1500 = 675 → not clamped.
        let t60 = 525.0 * 30.0_f64.to_radians().tan();
        let centers60: Vec<(Vec2, Vec2)> = lines(&plan60).iter().filter(|(_, _, c)| *c).map(|(a, b, _)| (*a, *b)).collect();
        assert!(centers60.iter().any(|(a, b)| a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(2000.0 - t60, 0.0)) < 1e-6));
        // Right turn (clockwise 90°): mirrored arcs still sweep 90° CCW start→end.
        let right =
            build_duct_route(&[Vec2::new(0.0, 0.0), Vec2::new(2000.0, 0.0), Vec2::new(2000.0, -1500.0)], &[circle(350.0), circle(350.0)], 1.5, 300.0);
        let arc_r = arcs(&right);
        assert_eq!(arc_r.len(), 3);
        for a in &arc_r {
            let sweep = (a.3 - a.2).rem_euclid(std::f64::consts::TAU);
            assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "right turn sweep {sweep}");
            assert!(a.0.dist(Vec2::new(1475.0, -525.0)) < 1e-9, "right-turn center {:?}", a.0);
        }
        assert_eq!(right.elbow_count, 1);
    }

    #[test]
    fn duct_route_short_segment_clamps_the_elbow_and_never_reverses_a_run() {
        // 100 mm legs with D 350: R0 = 525, T0 = 525 > 0.45·100 = 45 → T = 45, R = 45 (clamped).
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0)];
        let plan = build_duct_route(&pts, &[circle(350.0), circle(350.0)], 1.5, 300.0);
        assert!(plan.clamped);
        assert!((plan.elbow_radii[0] - 45.0).abs() < 1e-9, "R clamped to 45: {}", plan.elbow_radii[0]);
        assert_eq!(plan.elbow_count, 1);
        assert_eq!(plan.straight_count, 2);
        assert!(!plan.warnings.is_empty());
        // The runs are 100 − 45 = 55 mm each, positive and along the segment directions.
        let centers: Vec<(Vec2, Vec2)> = lines(&plan).iter().filter(|(_, _, c)| *c).map(|(a, b, _)| (*a, *b)).collect();
        assert!(centers.iter().any(|(a, b)| a.dist(Vec2::ZERO) < 1e-9 && b.dist(Vec2::new(55.0, 0.0)) < 1e-9), "{centers:?}");
        assert!(centers.iter().any(|(a, b)| a.dist(Vec2::new(100.0, 45.0)) < 1e-9 && b.dist(Vec2::new(100.0, 100.0)) < 1e-9), "{centers:?}");
        // Every line is non-degenerate (no reversed or zero-length run).
        for (a, b, _) in lines(&plan) {
            assert!(a.dist(b) > 1e-6, "zero-length line at {a:?}");
        }
        // R = 45 < D/2 = 175 → inner boundary is two straight pieces to the inner corner, not an arc.
        let arcs = arcs(&plan);
        assert!(arcs.iter().all(|a| a.1 > 0.0));
        assert!(arcs.iter().any(|a| (a.1 - 45.0).abs() < 1e-9), "center arc R = 45");
        assert!(arcs.iter().any(|a| (a.1 - 220.0).abs() < 1e-9), "outer arc R + D/2 = 220");
        assert!(!arcs.iter().any(|a| (a.1 - 0.0).abs() < 1e-6), "no negative/zero arc");
        // Inner corner at (−175, 175) from V = (100, 0): q1 = (−45+100, 175) = (55, 175) → M → q2 = (−75, 45).
        let ls = lines(&plan);
        assert!(ls.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(55.0, 175.0)) < 1e-6 && b.dist(Vec2::new(-75.0, 175.0)) < 1e-6), "{ls:?}");
        assert!(ls.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(-75.0, 175.0)) < 1e-6 && b.dist(Vec2::new(-75.0, 45.0)) < 1e-6), "{ls:?}");
    }

    #[test]
    fn duct_route_size_change_inserts_a_reducer_after_the_elbow() {
        // Circle Ø400 → Ø350 after the 90° turn. R = k·400 = 600, T = 600 ≤ 0.45·(3000−300)=1215.
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(4000.0, 0.0), Vec2::new(4000.0, 3000.0)];
        let plan = build_duct_route(&pts, &[circle(400.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(plan.straight_count, 2);
        assert_eq!(plan.elbow_count, 1);
        assert_eq!(plan.reducer_count, 1);
        assert!(!plan.clamped);
        assert!((plan.elbow_radii[0] - 600.0).abs() < 1e-9, "elbow uses the incoming Ø400 → R 600");
        let arcs = arcs(&plan);
        for radius in [400.0, 600.0, 800.0] {
            assert!(arcs.iter().any(|a| (a.1 - radius).abs() < 1e-9), "arc {radius}: {arcs:?}");
        }
        let ls = lines(&plan);
        // Elbow outlet tangent point P2 = (4000, 600); reducer runs +Y 300 mm to (4000, 900), 400 → 350 wide.
        let taper = ls
            .iter()
            .find(|(a, b, c)| !*c && a.dist(Vec2::new(3800.0, 600.0)) < 1e-9 && b.dist(Vec2::new(3825.0, 900.0)) < 1e-9)
            .unwrap_or_else(|| panic!("taper 400→350 on the left wall: {ls:?}"));
        assert!(taper.2 == false);
        // Small end cap at (4000, 900) spans 350; big end cap at P2 spans 400.
        // Cap ends may be stored in either order (bot → top), so compare both ways.
        let joins = |x: Vec2, y: Vec2, p: Vec2, q: Vec2| (p.dist(x) < 1e-9 && q.dist(y) < 1e-9) || (p.dist(y) < 1e-9 && q.dist(x) < 1e-9);
        assert!(ls.iter().any(|(a, b, c)| !*c && joins(Vec2::new(3825.0, 900.0), Vec2::new(4175.0, 900.0), *a, *b)));
        assert!(ls.iter().any(|(a, b, c)| !*c && joins(Vec2::new(3800.0, 600.0), Vec2::new(4200.0, 600.0), *a, *b)));
        // Run 2 centerline starts at the reducer small end (4000, 900) and ends at (4000, 3000).
        let centers: Vec<(Vec2, Vec2)> = ls.iter().filter(|(_, _, c)| *c).map(|(a, b, _)| (*a, *b)).collect();
        assert!(centers.iter().any(|(a, b)| a.dist(Vec2::new(4000.0, 900.0)) < 1e-9 && b.dist(Vec2::new(4000.0, 3000.0)) < 1e-9), "{centers:?}");
        assert!(
            centers.iter().any(|(a, b)| a.dist(Vec2::new(4000.0, 600.0)) < 1e-9 && b.dist(Vec2::new(4000.0, 900.0)) < 1e-9),
            "reducer centerline"
        );
        assert!(labels(&plan).iter().any(|t| t.as_str() == "Ø400→Ø350"), "{:?}", labels(&plan));
        // Rectangular 500×300 → 400×250: drawn width 500 → 400; elbow uses the incoming width 500 (R = 750).
        let plan_r = build_duct_route(&pts, &[rect(500.0, 300.0), rect(400.0, 250.0)], 1.5, 300.0);
        assert_eq!(plan_r.reducer_count, 1);
        assert_eq!(plan_r.elbow_count, 1);
        assert!((plan_r.elbow_radii[0] - 750.0).abs() < 1e-9, "rect elbow R = k·W = 750");
        let ls_r = lines(&plan_r);
        // P2 = (4000, 750); reducer 300 mm → (4000, 1050); left taper (4000−250, 750) → (4000−200, 1050).
        assert!(ls_r.iter().any(|(a, b, c)| !*c && a.dist(Vec2::new(3750.0, 750.0)) < 1e-9 && b.dist(Vec2::new(3800.0, 1050.0)) < 1e-9), "{ls_r:?}");
        assert!(ls_r.iter().any(|(a, b, c)| !*c && joins(Vec2::new(3750.0, 750.0), Vec2::new(4250.0, 750.0), *a, *b)), "big end 500");
        assert!(ls_r.iter().any(|(a, b, c)| !*c && joins(Vec2::new(3800.0, 1050.0), Vec2::new(4200.0, 1050.0), *a, *b)), "small end 400");
        assert!(labels(&plan_r).iter().any(|t| t.as_str() == "500×300→400×250"), "{:?}", labels(&plan_r));
        // A short outgoing segment shrinks the reducer length instead of overlapping the elbow.
        let short =
            build_duct_route(&[Vec2::new(0.0, 0.0), Vec2::new(4000.0, 0.0), Vec2::new(4000.0, 600.0)], &[circle(400.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(short.reducer_count, 1);
        assert!(short.warnings.iter().any(|w| w.contains("레듀서 길이")), "{:?}", short.warnings);
        for (a, b, _) in lines(&short) {
            assert!(a.dist(b) > 1e-6);
        }
    }

    #[test]
    fn duct_route_size_list_switches_near_the_middle_of_the_polyline() {
        // 3 segments of 1000 mm each: middle of the length is at the 2nd vertex? cumulative 1000, 2000, 3000 → half 1500
        // → nearest vertex is vertex 2 (|2000−1500| = 500 vs |1000−1500| = 500 → first minimal stays vertex 1 at 1000?
        // |1000−1500| = 500 at i=1, |2000−1500| = 500 at i=2 not strictly smaller → change_at = 1.
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(1000.0, 0.0), Vec2::new(2000.0, 0.0), Vec2::new(3000.0, 0.0)];
        let sizes = route_sizes(&pts, circle(400.0), Some(circle(350.0)));
        assert_eq!(sizes, vec![circle(400.0), circle(350.0), circle(350.0)]);
        // 2 segments: change at the single interior vertex.
        let pts2 = vec![Vec2::new(0.0, 0.0), Vec2::new(1000.0, 0.0), Vec2::new(1000.0, 1000.0)];
        assert_eq!(route_sizes(&pts2, circle(400.0), Some(circle(350.0))), vec![circle(400.0), circle(350.0)]);
        // Same size (or no end size) → all the start size.
        assert_eq!(route_sizes(&pts2, circle(350.0), Some(circle(350.0))), vec![circle(350.0), circle(350.0)]);
        assert_eq!(route_sizes(&pts2, circle(350.0), None), vec![circle(350.0), circle(350.0)]);
    }

    #[test]
    fn duct_route_command_converts_a_polyline_and_undoes_in_one_step() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let h = s
            .add_entity(EntityKind::LwPolyline(cadcraft_doc::LwPolyline {
                vertices: vec![
                    cadcraft_geom::PolyVertex::new(Vec2::new(0.0, 0.0)),
                    cadcraft_geom::PolyVertex::new(Vec2::new(2000.0, 0.0)),
                    cadcraft_geom::PolyVertex::new(Vec2::new(2000.0, 1500.0)),
                ],
                closed: false,
                const_width: 0.0,
                elevation: 0.0,
                plinegen: false,
            }))
            .unwrap();
        let before = s.doc().unwrap().model.iter().count();
        let r = s.execute(CMD_ROUTE, &json!({ "handle": h.hex(), "D": 350, "D2": 250, "k": 1.5, "reducerLength": 300 })).unwrap();
        assert_eq!(r["straightCount"], json!(2));
        assert_eq!(r["elbowCount"], json!(1));
        assert_eq!(r["reducerCount"], json!(1));
        let after = s.doc().unwrap().model.iter().count();
        assert!(after > before + 15, "route entities inserted: {after} vs {before}");
        // One undo takes the whole route back (the polyline stays).
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(s.doc().unwrap().model.iter().count(), before, "single undo reverts the whole route");
        // points form draws the same counts; missing points and bad shapes are refused.
        let r2 = s.execute(CMD_ROUTE, &json!({ "points": [[0, 0], [2000, 0], [2000, 1500]], "D": 350 })).unwrap();
        assert_eq!(r2["reducerCount"], json!(0));
        assert!(s.execute(CMD_ROUTE, &json!({ "points": [[0, 0]], "D": 350 })).is_err());
        assert!(s.execute(CMD_ROUTE, &json!({ "points": [[0, 0], [10, 0]], "D": 350, "k": 0 })).is_err());
    }

    #[test]
    fn duct_route_interactive_preview_size_toggle_and_commit() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        // Interactive route from the palette params: circle Ø350 → Ø250, keyword Size toggles the next segment.
        s.start_duct_placement(&json!({ "kind": "route", "shape": "circle", "D": 350, "D2": 250, "k": 1.5, "reducerLength": 300 })).unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some(CMD_ROUTE));
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        // Live preview follows the cursor with a tentative last segment (3 entities: 2 walls + centerline).
        let cur = Vec2::new(2000.0, 0.0);
        let pv = s.running.as_ref().map(|r| r.machine.preview(&s, cur)).unwrap_or_default();
        assert!(pv.len() >= 3, "preview entities: {}", pv.len());
        s.input(Input::Point(cur)).unwrap();
        // v5.23.1: Size는 새 크기를 직접 입력받는 프롬프트를 연다 — 빈 Enter는 미리 정해 둔 다른 크기(Ø250)로 전환.
        s.input(Input::Keyword("Size".into())).unwrap();
        assert!(s.prompt_text().contains("새 덕트 크기 입력"), "size prompt: {}", s.prompt_text());
        s.input(Input::Enter).unwrap();
        assert!(s.prompt_text().contains("Ø250"), "toggle back to the prompt with Ø250: {}", s.prompt_text());
        s.input(Input::Point(Vec2::new(2000.0, 1500.0))).unwrap();
        // Preview before Enter already includes the elbow (3 arcs) and reducer (5 lines).
        let pv2 = s.running.as_ref().map(|r| r.machine.preview(&s, Vec2::new(2000.0, 3000.0))).unwrap_or_default();
        assert!(pv2.iter().filter(|k| matches!(k, EntityKind::Arc(_))).count() >= 3, "elbow arcs in preview");
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter finishes the route");
        let d = s.doc().unwrap();
        let arc_count = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Arc(_))).count();
        let line_count = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        assert_eq!(arc_count, 3, "one 90° elbow on the Ø350 side");
        assert!(line_count >= 13, "lines: runs 3+3, elbow caps 2, reducer 5 = 13 (got {line_count})");
        let total = d.model.iter().count();
        // The reducer's small end is 250 wide: small end cap spans 250 at y = 525 + 300 = 825.
        let has_reducer_cap = d.model.iter().any(|e| match &e.kind {
            EntityKind::Line(l) if e.common.layer == LAYER_OUTLINE => {
                let a = l.a.xy();
                let b = l.b.xy();
                (a.y - 825.0).abs() < 1e-6 && (b.y - 825.0).abs() < 1e-6 && (a.dist(b) - 250.0).abs() < 1e-6
            }
            _ => false,
        });
        assert!(has_reducer_cap, "reducer small-end cap 250 wide at y = 825");
        // One undo reverts the whole interactive route.
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(s.doc().unwrap().model.iter().count(), 0, "undo clears everything drawn by the route ({total} entities)");
    }

    #[test]
    fn duct_palette_placements_draw_section_run_elbow_and_reducer_on_click() {
        // Each palette tool starts against its command id and inserts on one click (run: two clicks).
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s.start_duct_placement(&json!({ "kind": "section", "shape": "circle", "D": 350 })).unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some(CMD_SECTION));
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert_eq!(s.doc().unwrap().model.iter().count(), 4);
        s.start_duct_placement(&json!({ "kind": "run", "shape": "rect", "W": 400, "H": 300 })).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        assert!(s.running.is_some(), "run waits for the end point");
        s.input(Input::Point(Vec2::new(1000.0, 0.0))).unwrap();
        assert!(s.running.is_none());
        let rect_label = s.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "400×300"));
        assert!(rect_label, "rect run labelled 400×300");
        s.start_duct_placement(&json!({ "kind": "elbow", "shape": "rect", "W": 500, "H": 300, "angle": 90, "k": 1.5 })).unwrap();
        s.input(Input::Point(Vec2::new(3000.0, 0.0))).unwrap();
        let elbow_label = s.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "500×300"));
        assert!(elbow_label, "rect elbow labelled 500×300 (R = 750 on W)");
        s.start_duct_placement(&json!({ "kind": "reducer", "shape": "circle", "D": 400, "D2": 350, "length": 400 })).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 500.0))).unwrap();
        let reducer_label = s.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "Ø400→Ø350"));
        assert!(reducer_label, "circle reducer labelled Ø400→Ø350");
        // A reducer with D2 ≥ D is refused before starting (palette shows the error).
        assert!(s.start_duct_placement(&json!({ "kind": "reducer", "shape": "circle", "D": 350, "D2": 400, "length": 400 })).is_err());
        assert!(s.start_duct_placement(&json!({ "kind": "elbow", "shape": "circle", "D": 350, "k": 0.5 })).is_err());
        assert!(s.start_duct_placement(&json!({ "kind": "nope" })).is_err());
    }

    #[test]
    fn duct_route_shows_size_always_and_accepts_a_typed_circle_size() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        // `droute`를 계산기 없이 그대로 시작: size_b가 없어도(원형 Ø350 기본) 첫 점 뒤 [Size/Undo]가 보인다.
        s.start("droute").unwrap();
        assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some(CMD_ROUTE));
        let first = s.current_prompt().unwrap();
        assert!(first.keywords.is_empty(), "first point prompt has no size keyword yet: {first:?}");
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        let shown = s.prompt_text();
        assert!(shown.contains("[Size/Undo]"), "prompt shows [Size/Undo]: {shown}");
        assert!(shown.contains("Ø350"), "current size in prompt: {shown}");
        // 첫 구간은 Ø350으로 찍고 나서 Size로 다음 구간 크기를 바꾼다.
        s.input(Input::Point(Vec2::new(2000.0, 0.0))).unwrap();
        // Size → 직접 입력 프롬프트(텍스트) → "250" → 다음 구간 크기 Ø250.
        s.input(Input::Keyword("Size".into())).unwrap();
        let sp = s.current_prompt().unwrap();
        assert!(sp.accept.text && !sp.accept.point, "size entry asks for text: {sp:?}");
        assert!(sp.display().contains("새 덕트 크기"), "size entry prompt: {}", sp.display());
        s.input(Input::Text("250".into())).unwrap();
        assert!(s.prompt_text().contains("Ø250"), "next size is Ø250: {}", s.prompt_text());
        // 커서 미리보기: Ø350 구간 + 엘보(호 3) + 레듀서(선 5) + Ø250 예정 직관이 모두 보인다.
        let pv = s.running.as_ref().map(|r| r.machine.preview(&s, Vec2::new(2000.0, 1500.0))).unwrap_or_default();
        assert!(pv.iter().filter(|k| matches!(k, EntityKind::Arc(_))).count() >= 3, "elbow arcs in preview: {}", pv.len());
        let pv_lines = pv.iter().filter(|k| matches!(k, EntityKind::Line(_))).count();
        assert!(pv_lines >= 13, "runs 6 + reducer 5 + elbow caps 2 = 13 lines in preview (got {pv_lines} of {})", pv.len());
        s.input(Input::Point(Vec2::new(2000.0, 1500.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none(), "Enter finishes the route");
        let d = s.doc().unwrap();
        let labels: Vec<String> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|l| l == "Ø350→Ø250"), "reducer label Ø350→Ø250: {labels:?}");
        assert!(labels.iter().any(|l| l == "Ø250"), "small run labelled Ø250: {labels:?}");
        assert!(labels.iter().any(|l| l == "Ø350"), "big run labelled Ø350: {labels:?}");
        // 레듀서 5선 + 직관 3+3 + 엘보 3호·2마구리선 = 선 13개, 호 3개.
        let lines = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        let arcs = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Arc(_))).count();
        assert_eq!(arcs, 3, "one 90° elbow");
        assert!(lines >= 13, "lines: runs 6 + reducer 5 + elbow caps 2 = 13 (got {lines})");
    }

    #[test]
    fn duct_route_typed_rect_size_and_size_parser_forms() {
        assert_eq!(parse_duct_size_input("250"), Ok(circle(250.0)));
        assert_eq!(parse_duct_size_input(" Ø250 "), Ok(circle(250.0)));
        assert_eq!(parse_duct_size_input("ø250"), Ok(circle(250.0)));
        assert_eq!(parse_duct_size_input("d250"), Ok(circle(250.0)));
        assert_eq!(parse_duct_size_input("D250"), Ok(circle(250.0)));
        assert_eq!(parse_duct_size_input("250.5"), Ok(circle(250.5)));
        assert_eq!(parse_duct_size_input("400x300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400X300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400×300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400*300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400,300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400 300"), Ok(rect(400.0, 300.0)));
        assert_eq!(parse_duct_size_input("400 x 300"), Ok(rect(400.0, 300.0)));
        for bad in ["", "0", "-250", "250x", "x300", "400x300x200", "1 2 3", "abc", "250mm", "400,,x"] {
            assert!(parse_duct_size_input(bad).is_err(), "`{bad}` must be rejected");
        }

        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        // 사각 원형 크기 W 500×H 300으로 시작하고 size_b는 없다 → Size로 직접 사각 크기 입력.
        s.start_duct_placement(&json!({ "kind": "route", "shape": "rect", "W": 500, "H": 300, "k": 1.5, "reducerLength": 300 })).unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(2000.0, 0.0))).unwrap();
        s.input(Input::Keyword("Size".into())).unwrap();
        // 잘못된 입력은 에러만 남기고 크기를 바꾸지 않는다(점 프롬프트로 돌아온다).
        let mark = s.log_mark();
        s.input(Input::Text("abc".into())).unwrap();
        assert!(s.log_since(mark).join(" | ").contains("덕트 크기를 읽을 수 없습니다"), "bad input echo: {:?}", s.log_since(mark));
        assert!(s.prompt_text().contains("500×300"), "size kept after bad input: {}", s.prompt_text());
        s.input(Input::Keyword("Size".into())).unwrap();
        s.input(Input::Text("400x300".into())).unwrap();
        assert!(s.prompt_text().contains("400×300"), "next size is 400×300: {}", s.prompt_text());
        // 빈 Enter Size는 첫 크기와 오간다: 400×300 → 500×300 → 다시 400×300.
        s.input(Input::Keyword("Size".into())).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.prompt_text().contains("500×300"), "toggle back to 500×300: {}", s.prompt_text());
        s.input(Input::Keyword("Size".into())).unwrap();
        s.input(Input::Text("400x300".into())).unwrap();
        s.input(Input::Point(Vec2::new(2000.0, 1500.0))).unwrap();
        s.input(Input::Enter).unwrap();
        assert!(s.running.is_none());
        let d = s.doc().unwrap();
        let labels: Vec<String> = d
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|l| l == "500×300→400×300"), "rect reducer label: {labels:?}");
        assert!(labels.iter().any(|l| l == "400×300"), "small rect run labelled 400×300: {labels:?}");
        // 사각 레듀서 작은 끝 마구리선은 400 폭.
        let has_cap = d.model.iter().any(|e| match &e.kind {
            EntityKind::Line(l) if e.common.layer == LAYER_OUTLINE => (l.a.xy().dist(l.b.xy()) - 400.0).abs() < 1e-6,
            _ => false,
        });
        assert!(has_cap, "a 400 wide rect end cap (reducer small end)");
    }

    #[test]
    fn duct_route_undo_keyword_removes_the_last_point_and_keeps_drawing() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s.start("droute").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        s.input(Input::Point(Vec2::new(2000.0, 0.0))).unwrap();
        // 잘못 찍은 점을 Undo로 되돌리고 다른 점으로 다시 그린다.
        let mark = s.log_mark();
        s.input(Input::Keyword("Undo".into())).unwrap();
        assert!(s.log_since(mark).join(" | ").contains("남은 점 1개"), "undo echo: {:?}", s.log_since(mark));
        s.input(Input::Point(Vec2::new(0.0, 1500.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let d = s.doc().unwrap();
        let lines = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        assert_eq!(lines, 3, "one Ø350 straight after undo (got {lines})");
        assert_eq!(d.model.iter().filter(|e| matches!(e.kind, EntityKind::Arc(_))).count(), 0, "no elbow after undo");
        let before = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        // Undo로 점을 모두 지우면 시작점 프롬프트로 돌아간다.
        s.start("droute").unwrap();
        s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
        let mark = s.log_mark();
        s.input(Input::Keyword("u".into())).unwrap();
        assert!(s.log_since(mark).join(" | ").contains("남은 점 0개"), "undo echo: {:?}", s.log_since(mark));
        assert!(s.prompt_text().contains("시작점"), "back to the start prompt: {}", s.prompt_text());
        // 한글 별칭 `취소`도 Text로 들어와 직전 점을 되돌린다(남은 점 1개 → 다음 점 프롬프트).
        s.input(Input::Point(Vec2::new(100.0, 100.0))).unwrap();
        s.input(Input::Point(Vec2::new(300.0, 100.0))).unwrap();
        let mark = s.log_mark();
        s.input(Input::Text("취소".into())).unwrap();
        assert!(s.log_since(mark).join(" | ").contains("남은 점 1개"), "undo echo: {:?}", s.log_since(mark));
        assert!(s.prompt_text().contains("다음 점"), "prompt after undo: {}", s.prompt_text());
        // 되돌린 뒤 다시 찍어 완성하면 점 2개(직관 1개)만 그려진다.
        s.input(Input::Point(Vec2::new(100.0, 400.0))).unwrap();
        s.input(Input::Enter).unwrap();
        let n = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        assert_eq!(n, before + 3, "only one Ø350 straight (3 lines) added after undo and redraw (got {n}, before {before})");
    }

    #[test]
    fn duct_route_degenerate_inputs_are_safe() {
        assert!(build_duct_route(&[], &[circle(350.0)], 1.5, 300.0).prims.is_empty());
        assert!(build_duct_route(&[Vec2::ZERO], &[circle(350.0)], 1.5, 300.0).prims.is_empty());
        // Duplicate consecutive points collapse to one → no route.
        assert!(build_duct_route(&[Vec2::ZERO, Vec2::ZERO], &[circle(350.0)], 1.5, 300.0).prims.is_empty());
        // Zero radius factor → nothing.
        assert!(build_duct_route(&[Vec2::ZERO, Vec2::new(1000.0, 0.0)], &[circle(350.0)], 0.0, 300.0).prims.is_empty());
        // Near-collinear vertex: no elbow, a single straight piece through both segments.
        let straight =
            build_duct_route(&[Vec2::ZERO, Vec2::new(1000.0, 0.0), Vec2::new(2000.0, 0.0001)], &[circle(350.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(straight.elbow_count, 0);
        assert_eq!(straight.straight_count, 2);
        // 180° reversal: no elbow, warning, and no infinite geometry.
        let back = build_duct_route(&[Vec2::ZERO, Vec2::new(1000.0, 0.0), Vec2::new(0.0, 0.0)], &[circle(350.0), circle(350.0)], 1.5, 300.0);
        assert_eq!(back.elbow_count, 0);
        assert!(!back.warnings.is_empty());
        for (a, b, _) in lines(&back) {
            assert!(a.is_finite() && b.is_finite());
        }
        // Only one segment with an end size: no reducer (nothing to transition at).
        let single = build_duct_route(&[Vec2::ZERO, Vec2::new(1000.0, 0.0)], &[circle(400.0)], 1.5, 300.0);
        assert_eq!(single.reducer_count, 0);
        assert_eq!(single.straight_count, 1);
    }
}
