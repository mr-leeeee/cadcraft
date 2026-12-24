//! 1:1 mm 도면 지오메트리 (KSPARTS): 체결류 단품/세트 조립과 H형강 단면·길이 입면.
//!
//! 레이어 구분:
//! - `outline`: 외형선(굵은 실선) — 머리·너트 육각 외형, 나사 축 외형, 와셔·판 외형, H형강 단면.
//! - `thin`: 가는 실선 — KS 제도 단순선의 나사 골지름선, 숨은선(관통하는 볼트 축·육각구멍·와셔 구멍),
//!   판 해치, 렌치볼트 머리 단면의 나사 원.
//! - `center`: 중심선(긴 파선).
//! - `dims`: 치수선·치수보조선·화살표·지시선.
//! - `labels`: 치수 문자와 표제 문자.

use std::f64::consts::PI;

use cadcraft_geom::Vec2;

use super::super::sheetmetal::{Bounds2, format_number, text_width};
use super::{FastenerResult, HBeam, HBeamResult, KsCheck, PartKind, SetParts, Verdict};

/// A text placed on a KSPARTS drawing (baseline-left anchor, height in mm, CCW rotation).
#[derive(Clone, Debug, PartialEq)]
pub struct KsText {
    /// Baseline-left point.
    pub at: Vec2,
    /// Text.
    pub text: String,
    /// Text height (mm).
    pub height: f64,
    /// Rotation in radians, counter-clockwise from +x (0 horizontal, π/2 reading bottom to top).
    pub rotation: f64,
}

/// The 1:1 KSPARTS drawing grouped by line kind, with its bounding box.
#[derive(Clone, Debug, PartialEq)]
pub struct KsDrawing {
    /// 외형선 (KSP_OUTLINE).
    pub outline: Vec<Vec<Vec2>>,
    /// 가는 실선 (KSP_THIN): 나사 골지름선·숨은선·해치.
    pub thin: Vec<Vec<Vec2>>,
    /// 중심선 (KSP_CENTER).
    pub center: Vec<Vec<Vec2>>,
    /// 치수선·화살표·지시선 (KSP_DIM).
    pub dims: Vec<Vec<Vec2>>,
    /// 문자 (KSP_TEXT).
    pub labels: Vec<KsText>,
    /// Bounding box of everything (lines and text).
    pub bounds: Bounds2,
    /// Bounding box shown by the dialog preview (same as `bounds`).
    pub preview_bounds: Bounds2,
}

impl KsDrawing {
    /// An empty drawing (placeholder before the drawing is built).
    pub fn empty() -> Self {
        KsDrawing {
            outline: Vec::new(),
            thin: Vec::new(),
            center: Vec::new(),
            dims: Vec::new(),
            labels: Vec::new(),
            bounds: Bounds2 { min: Vec2::ZERO, max: Vec2::ZERO },
            preview_bounds: Bounds2 { min: Vec2::ZERO, max: Vec2::ZERO },
        }
    }

    /// Whether every coordinate, text height and bound is finite.
    pub fn check_finite(&self) -> std::result::Result<(), String> {
        let ok = |p: Vec2| p.is_finite();
        let pts_ok = self.outline.iter().chain(self.thin.iter()).chain(self.center.iter()).chain(self.dims.iter()).all(|l| l.iter().all(|p| ok(*p)));
        let text_ok = self.labels.iter().all(|t| ok(t.at) && t.height.is_finite() && t.height > 0.0 && t.rotation.is_finite());
        if pts_ok && text_ok && ok(self.bounds.min) && ok(self.bounds.max) && ok(self.preview_bounds.min) && ok(self.preview_bounds.max) {
            Ok(())
        } else {
            Err("도면 좌표에 유효하지 않은 수치가 있습니다 (입력값을 확인하세요)".into())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Builder
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Layer {
    Outline,
    Thin,
    Center,
    Dims,
}

struct Draw {
    outline: Vec<Vec<Vec2>>,
    thin: Vec<Vec<Vec2>>,
    center: Vec<Vec<Vec2>>,
    dims: Vec<Vec<Vec2>>,
    labels: Vec<KsText>,
    th: f64,
}

fn arc_pts(c: Vec2, r: f64, a0_deg: f64, a1_deg: f64, segs: usize) -> Vec<Vec2> {
    let n = segs.max(2);
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let a = (a0_deg + (a1_deg - a0_deg) * t).to_radians();
            Vec2::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}

fn text_corners(t: &KsText) -> [Vec2; 4] {
    let w = text_width(&t.text, t.height);
    let dir = Vec2::new(t.rotation.cos(), t.rotation.sin());
    let up = Vec2::new(-t.rotation.sin(), t.rotation.cos());
    [t.at, t.at + dir * w, t.at + dir * w + up * t.height, t.at + up * t.height]
}

fn grow(min: &mut Vec2, max: &mut Vec2, p: Vec2) {
    min.x = min.x.min(p.x);
    min.y = min.y.min(p.y);
    max.x = max.x.max(p.x);
    max.y = max.y.max(p.y);
}

impl Draw {
    fn new(th: f64) -> Self {
        Draw { outline: Vec::new(), thin: Vec::new(), center: Vec::new(), dims: Vec::new(), labels: Vec::new(), th }
    }

    fn push(&mut self, l: Layer, pts: Vec<Vec2>) {
        match l {
            Layer::Outline => self.outline.push(pts),
            Layer::Thin => self.thin.push(pts),
            Layer::Center => self.center.push(pts),
            Layer::Dims => self.dims.push(pts),
        }
    }

    fn line(&mut self, l: Layer, a: Vec2, b: Vec2) {
        if (b - a).len() > 1e-12 {
            self.push(l, vec![a, b]);
        }
    }

    fn closed(&mut self, l: Layer, pts: &[Vec2]) {
        let mut v = pts.to_vec();
        if let Some(first) = v.first().copied() {
            v.push(first);
            self.push(l, v);
        }
    }

    fn rect(&mut self, l: Layer, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        self.closed(l, &[Vec2::new(xa, ya), Vec2::new(xb, ya), Vec2::new(xb, yb), Vec2::new(xa, yb)]);
    }

    fn circle(&mut self, l: Layer, c: Vec2, r: f64, segs: usize) {
        if r > 0.0 {
            self.push(l, arc_pts(c, r, 0.0, 360.0, segs));
        }
    }

    fn arc(&mut self, l: Layer, c: Vec2, r: f64, a0: f64, a1: f64, segs: usize) {
        if r > 0.0 {
            self.push(l, arc_pts(c, r, a0, a1, segs));
        }
    }

    /// Dashed polyline from `a` to `b` (dash and gap lengths in mm).
    fn dashed(&mut self, l: Layer, a: Vec2, b: Vec2, dash: f64, gap: f64) {
        let d = b - a;
        let len = d.len();
        if !(len.is_finite() && len > 1e-9 && dash > 0.0) {
            return;
        }
        let u = d * (1.0 / len);
        let mut t = 0.0;
        let mut n = 0;
        while t < len - 1e-9 && n < 600 {
            let e = (t + dash).min(len);
            self.line(l, a + u * t, a + u * e);
            t = e + gap.max(0.0);
            n += 1;
        }
    }

    fn text_sized(&mut self, at: Vec2, s: &str, rot: f64, th: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: th, rotation: rot });
    }

    fn label_h(&mut self, cx: f64, baseline: f64, s: &str) {
        let w = text_width(s, self.th);
        self.text_sized(Vec2::new(cx - w / 2.0, baseline), s, 0.0, self.th);
    }

    fn label_v(&mut self, x: f64, cy: f64, s: &str) {
        let w = text_width(s, self.th);
        self.text_sized(Vec2::new(x, cy - w / 2.0), s, PI / 2.0, self.th);
    }

    /// Arrowhead with its tip at `tip`, pointing along the unit vector `dir`.
    fn arrow(&mut self, tip: Vec2, dir: Vec2) {
        let len = (self.th * 0.9).max(1.2);
        let half = len * 0.16;
        let perp = Vec2::new(-dir.y, dir.x);
        let base = tip - dir * len;
        self.closed(Layer::Dims, &[tip, base + perp * half, base - perp * half]);
    }

    /// Horizontal dimension between `x1` and `x2` on the line `y`; extension lines start at the
    /// object points `(x1, y_from1)` and `(x2, y_from2)`.
    fn dim_h(&mut self, x1: f64, x2: f64, y: f64, y_from1: f64, y_from2: f64, s: &str) {
        let (xa, xb, yf1, yf2) = if x1 <= x2 { (x1, x2, y_from1, y_from2) } else { (x2, x1, y_from2, y_from1) };
        if (xb - xa).abs() < 1e-12 {
            return;
        }
        let side = if y >= yf1.max(yf2) { 1.0 } else { -1.0 };
        let gap = 0.35 * self.th;
        let over = 0.6 * self.th;
        for (xx, yf) in [(xa, yf1), (xb, yf2)] {
            let from = yf + side * gap;
            let to = y + side * over;
            if (to - from) * side > 0.0 {
                self.line(Layer::Dims, Vec2::new(xx, from), Vec2::new(xx, to));
            }
        }
        self.line(Layer::Dims, Vec2::new(xa, y), Vec2::new(xb, y));
        self.arrow(Vec2::new(xa, y), Vec2::new(-1.0, 0.0));
        self.arrow(Vec2::new(xb, y), Vec2::new(1.0, 0.0));
        self.label_h((xa + xb) * 0.5, y + 0.45 * self.th, s);
    }

    /// Vertical dimension between `y1` and `y2` on the line `x`; extension lines start at the
    /// object points `(x_from1, y1)` and `(x_from2, y2)`.
    fn dim_v(&mut self, y1: f64, y2: f64, x: f64, x_from1: f64, x_from2: f64, s: &str) {
        let (ya, yb, xf1, xf2) = if y1 <= y2 { (y1, y2, x_from1, x_from2) } else { (y2, y1, x_from2, x_from1) };
        if (yb - ya).abs() < 1e-12 {
            return;
        }
        let side = if x >= xf1.max(xf2) { 1.0 } else { -1.0 };
        let gap = 0.35 * self.th;
        let over = 0.6 * self.th;
        for (yy, xf) in [(ya, xf1), (yb, xf2)] {
            let from = xf + side * gap;
            let to = x + side * over;
            if (to - from) * side > 0.0 {
                self.line(Layer::Dims, Vec2::new(from, yy), Vec2::new(to, yy));
            }
        }
        self.line(Layer::Dims, Vec2::new(x, ya), Vec2::new(x, yb));
        self.arrow(Vec2::new(x, ya), Vec2::new(0.0, -1.0));
        self.arrow(Vec2::new(x, yb), Vec2::new(0.0, 1.0));
        self.label_v(x - 0.15 * self.th, (ya + yb) * 0.5, s);
    }

    /// Leader from `from` to `elbow` with an arrowhead at `from` and the text at the elbow.
    fn leader(&mut self, from: Vec2, elbow: Vec2, s: &str) {
        let d = from - elbow;
        let len = d.len();
        if len < 1e-9 {
            return;
        }
        self.line(Layer::Dims, from, elbow);
        self.arrow(from, d * (1.0 / len));
        let right = elbow.x >= from.x;
        let w = text_width(s, self.th);
        let x = if right { elbow.x + 0.5 * self.th } else { elbow.x - 0.5 * self.th - w };
        self.text_sized(Vec2::new(x, elbow.y + 0.35 * self.th), s, 0.0, self.th);
    }

    fn finish(self) -> KsDrawing {
        let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for list in [&self.outline, &self.thin, &self.center, &self.dims] {
            for l in list {
                for p in l {
                    grow(&mut min, &mut max, *p);
                }
            }
        }
        for t in &self.labels {
            for c in text_corners(t) {
                grow(&mut min, &mut max, c);
            }
        }
        if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) {
            min = Vec2::ZERO;
            max = Vec2::ZERO;
        }
        let b = Bounds2 { min, max };
        KsDrawing { outline: self.outline, thin: self.thin, center: self.center, dims: self.dims, labels: self.labels, bounds: b, preview_bounds: b }
    }
}

// ---------------------------------------------------------------------------------------------
// Shared fastener geometry
// ---------------------------------------------------------------------------------------------

fn fmt(v: f64) -> String {
    format_number(v)
}

/// Chamfer at the free end of a threaded shank (mm).
fn end_chamfer(d: f64, p: f64) -> f64 {
    (0.1 * d).clamp(0.25, p.max(0.25))
}

/// Bolt head elevation: hexagon profile `e` tall with the 30° chamfer arc at the bearing face
/// (`x + h`), flats edges at `±s/2`.
fn hex_head_elevation(g: &mut Draw, x: f64, h: f64, s: f64, e: f64) {
    let e2 = e / 2.0;
    let s2 = s / 2.0;
    let rho = ((e - s) / 2.0).max(0.05);
    let x1 = x + h;
    g.line(Layer::Outline, Vec2::new(x, -e2), Vec2::new(x, e2));
    g.line(Layer::Outline, Vec2::new(x, e2), Vec2::new(x1 - rho, e2));
    g.arc(Layer::Outline, Vec2::new(x1 - rho, s2), rho, 90.0, 0.0, 6);
    g.line(Layer::Outline, Vec2::new(x1, s2), Vec2::new(x1, -s2));
    g.arc(Layer::Outline, Vec2::new(x1 - rho, -s2), rho, 0.0, -90.0, 6);
    g.line(Layer::Outline, Vec2::new(x1 - rho, -e2), Vec2::new(x, -e2));
    g.line(Layer::Outline, Vec2::new(x, s2), Vec2::new(x1, s2));
    g.line(Layer::Outline, Vec2::new(x, -s2), Vec2::new(x1, -s2));
}

/// Hex nut elevation: both ends chamfered, spanning `x .. x + h`.
fn hex_nut_elevation(g: &mut Draw, x: f64, h: f64, s: f64, e: f64) {
    let e2 = e / 2.0;
    let s2 = s / 2.0;
    let rho = ((e - s) / 2.0).max(0.05);
    let x1 = x + h;
    g.line(Layer::Outline, Vec2::new(x + rho, e2), Vec2::new(x1 - rho, e2));
    g.arc(Layer::Outline, Vec2::new(x1 - rho, s2), rho, 90.0, 0.0, 6);
    g.line(Layer::Outline, Vec2::new(x1, s2), Vec2::new(x1, -s2));
    g.arc(Layer::Outline, Vec2::new(x1 - rho, -s2), rho, 0.0, -90.0, 6);
    g.line(Layer::Outline, Vec2::new(x1 - rho, -e2), Vec2::new(x + rho, -e2));
    g.arc(Layer::Outline, Vec2::new(x + rho, -s2), rho, -90.0, -180.0, 6);
    g.line(Layer::Outline, Vec2::new(x, -s2), Vec2::new(x, s2));
    g.arc(Layer::Outline, Vec2::new(x + rho, s2), rho, 180.0, 90.0, 6);
    g.line(Layer::Outline, Vec2::new(x, s2), Vec2::new(x1, s2));
    g.line(Layer::Outline, Vec2::new(x, -s2), Vec2::new(x1, -s2));
}

fn centre_axis(g: &mut Draw, x0: f64, x1: f64) {
    g.dashed(Layer::Center, Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), 5.0 * g.th, 1.2 * g.th);
}

fn centre_cross(g: &mut Draw, c: Vec2, r: f64) {
    let (dash, gap) = (5.0 * g.th, 1.2 * g.th);
    g.dashed(Layer::Center, Vec2::new(c.x - r, c.y), Vec2::new(c.x + r, c.y), dash, gap);
    g.dashed(Layer::Center, Vec2::new(c.x, c.y - r), Vec2::new(c.x, c.y + r), dash, gap);
}

/// Thread end-view circles: thick circle at the crest (external) or root (internal) diameter and
/// a thin 3/4 circle for the other (KS simple thread representation).
fn thread_circles(g: &mut Draw, c: Vec2, major_r: f64, minor_r: f64, internal: bool) {
    let (thick_r, thin_r) = if internal { (minor_r, major_r) } else { (major_r, minor_r) };
    g.circle(Layer::Outline, c, thick_r, 56);
    if thin_r > 0.0 {
        g.arc(Layer::Thin, c, thin_r, 30.0, 300.0, 44);
    }
}

/// End view of a hex head / nut: hexagon (across flats `s` horizontal, across corners `e`
/// vertical), chamfer circle `s/2`, and optional thread circles.
fn hex_face(g: &mut Draw, c: Vec2, s: f64, e: f64, thread: Option<(f64, f64, bool)>) {
    let r = e / 2.0;
    let verts: Vec<Vec2> = (0..6)
        .map(|i| {
            let a = (30.0 + 60.0 * i as f64).to_radians();
            Vec2::new(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect();
    g.closed(Layer::Outline, &verts);
    g.circle(Layer::Outline, c, s / 2.0, 48);
    if let Some((major_r, minor_r, internal)) = thread {
        thread_circles(g, c, major_r, minor_r, internal);
    }
}

/// Single bolt / socket-screw shank with the KS thread simple lines: outer profile with the end
/// chamfer, thread start line (thick) and thin root lines at `minor_d/2`.
fn shank_single(g: &mut Draw, x0: f64, x1: f64, dia: f64, p: f64, thread_len: f64, minor_d: f64) {
    let d2 = dia / 2.0;
    let c = end_chamfer(dia, p);
    let xs = (x1 - thread_len).max(x0);
    g.line(Layer::Outline, Vec2::new(x0, d2), Vec2::new(x1 - c, d2));
    g.line(Layer::Outline, Vec2::new(x1 - c, d2), Vec2::new(x1, d2 - c));
    g.line(Layer::Outline, Vec2::new(x1, d2 - c), Vec2::new(x1, -d2 + c));
    g.line(Layer::Outline, Vec2::new(x1, -d2 + c), Vec2::new(x1 - c, -d2));
    g.line(Layer::Outline, Vec2::new(x1 - c, -d2), Vec2::new(x0, -d2));
    if xs > x0 + 1e-9 {
        g.line(Layer::Outline, Vec2::new(xs, -d2), Vec2::new(xs, d2));
    }
    let r = minor_d / 2.0;
    if r > 0.0 && r < d2 {
        g.line(Layer::Thin, Vec2::new(xs, r), Vec2::new(x1 - c, r));
        g.line(Layer::Thin, Vec2::new(xs, -r), Vec2::new(x1 - c, -r));
    }
}

/// Baseline of the first title line: clear of the dimension labels drawn just above the part
/// (a dim label reaches about `half + 3.35·th`), with room for every following line below it.
fn title_top(half: f64, th: f64, lines: usize) -> f64 {
    half + (5.7 + 1.6 * lines.saturating_sub(2) as f64) * th
}

/// Title line heights: first line 1.25·th, following lines `1.7·th` apart.
fn title_lines_spaced(g: &mut Draw, left: f64, top: f64, lines: &[String]) {
    let mut y = top;
    for (i, line) in lines.iter().enumerate() {
        if i == 0 {
            g.text_sized(Vec2::new(left, y), line, 0.0, 1.25 * g.th);
            y -= 1.85 * g.th;
        } else {
            g.text_sized(Vec2::new(left, y), line, 0.0, g.th);
            y -= 1.6 * g.th;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Fastener drawings
// ---------------------------------------------------------------------------------------------

/// Build the 1:1 drawing of a fastener (single part or set assembly).
pub(super) fn build_fastener(res: &FastenerResult) -> KsDrawing {
    match res.input.kind {
        PartKind::HexBoltPartial | PartKind::HexBoltFull => match &res.set_parts {
            Some(set) => build_bolt_set(res, set),
            None => build_bolt_single(res),
        },
        PartKind::SocketScrew => build_socket_single(res),
        PartKind::HexNut => build_nut_single(res),
        PartKind::PlainWasher | PartKind::SpringWasher => build_washer_single(res),
    }
}

fn build_bolt_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let (d, p) = (part.d, part.p.unwrap_or(1.0));
    let s = part.s.unwrap_or(d * 1.5);
    let e = part.e.unwrap_or(d * 1.75);
    let k = part.k.unwrap_or(d * 0.7);
    let l = res.input.length;
    let th = ((k + l).max(e) / 32.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th);
    let l_end = k + l;
    hex_head_elevation(&mut g, 0.0, k, s, e);
    shank_single(&mut g, k, l_end, d, p, res.thread_length, res.minor_d);
    centre_axis(&mut g, -1.2 * th, l_end + 1.6 * th);
    let below = -e / 2.0 - 1.9 * th;
    g.dim_h(k, l_end, below, -d / 2.0, -d / 2.0, &format!("L={}", fmt(l)));
    if res.thread_length < l - 1e-6 {
        let xs = l_end - res.thread_length;
        g.dim_h(xs, l_end, below - 1.9 * th, -d / 2.0, -d / 2.0, &format!("b={}", fmt(res.thread_length)));
    }
    g.dim_h(0.0, k, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("k={}", fmt(k)));
    g.dim_v(-d / 2.0, d / 2.0, l_end + 2.0 * th, l_end, l_end, &format!("d={}", fmt(d)));
    let gap = (0.10 * (k + l)).max(2.4 * th);
    let cx = -(gap + e / 2.0);
    let c = Vec2::new(cx, 0.0);
    hex_face(&mut g, c, s, e, Some((d / 2.0, res.minor_d / 2.0, false)));
    centre_cross(&mut g, c, e / 2.0 + 0.9 * th);
    g.dim_h(cx - s / 2.0, cx + s / 2.0, -e / 2.0 - 1.9 * th, -e / 4.0, -e / 4.0, &format!("s={}", fmt(s)));
    g.dim_v(-e / 2.0, e / 2.0, cx - e / 2.0 - 1.9 * th, cx - e / 2.0, cx - e / 2.0, &format!("e={}", fmt(e)));
    let left = cx - e / 2.0 - 2.9 * th;
    let lines = [res.title.clone(), res.subtitle.clone()];
    title_lines_spaced(&mut g, left, title_top(e / 2.0, th, lines.len()), &lines);
    g.finish()
}

fn build_nut_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let (d, p) = (part.d, part.p.unwrap_or(1.0));
    let s = part.s.unwrap_or(d * 1.5);
    let e = part.e.unwrap_or(d * 1.75);
    let m = part.k.unwrap_or(d * 0.8);
    let th = (m.max(e) / 26.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th);
    hex_nut_elevation(&mut g, 0.0, m, s, e);
    centre_axis(&mut g, -1.2 * th, m + 1.4 * th);
    g.dim_h(0.0, m, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("m={}", fmt(m)));
    let gap = (0.35 * m).max(2.6 * th);
    let cx = -(gap + e / 2.0);
    let c = Vec2::new(cx, 0.0);
    let minor_r = (d - 1.0825 * p) / 2.0;
    hex_face(&mut g, c, s, e, Some((d / 2.0, minor_r.max(0.0), true)));
    centre_cross(&mut g, c, e / 2.0 + 0.9 * th);
    g.dim_h(cx - s / 2.0, cx + s / 2.0, -e / 2.0 - 1.9 * th, -e / 4.0, -e / 4.0, &format!("s={}", fmt(s)));
    g.dim_v(-e / 2.0, e / 2.0, cx - e / 2.0 - 1.9 * th, cx - e / 2.0, cx - e / 2.0, &format!("e={}", fmt(e)));
    let left = cx - e / 2.0 - 2.9 * th;
    let lines = [res.title.clone(), res.subtitle.clone()];
    title_lines_spaced(&mut g, left, title_top(e / 2.0, th, lines.len()), &lines);
    g.finish()
}

fn build_washer_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let d1 = part.d1.unwrap_or(part.d * 1.1);
    let d2 = part.d2.unwrap_or(part.d * 1.8);
    let h = part.h.unwrap_or(1.0);
    let is_spring = part.kind == PartKind::SpringWasher;
    let th = (d2 / 26.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th);
    let cx = -(1.8 * th + 0.12 * d2 + d2 / 2.0);
    let c = Vec2::new(cx, 0.0);
    if is_spring {
        g.arc(Layer::Outline, c, d2 / 2.0, 10.0, 350.0, 52);
        g.arc(Layer::Outline, c, d1 / 2.0, 10.0, 350.0, 40);
        for a in [10.0_f64, 350.0] {
            let (sn, cs) = a.to_radians().sin_cos();
            g.line(Layer::Outline, Vec2::new(cx + d1 / 2.0 * cs, d1 / 2.0 * sn), Vec2::new(cx + d2 / 2.0 * cs, d2 / 2.0 * sn));
        }
    } else {
        g.circle(Layer::Outline, c, d2 / 2.0, 60);
        g.circle(Layer::Outline, c, d1 / 2.0, 44);
    }
    centre_cross(&mut g, c, d2 / 2.0 + 0.9 * th);
    g.rect(Layer::Outline, 0.0, -d2 / 2.0, h, d2 / 2.0);
    g.line(Layer::Thin, Vec2::new(0.0, d1 / 2.0), Vec2::new(h, d1 / 2.0));
    g.line(Layer::Thin, Vec2::new(0.0, -d1 / 2.0), Vec2::new(h, -d1 / 2.0));
    if is_spring {
        g.line(Layer::Thin, Vec2::new(0.0, -d2 / 2.0), Vec2::new(h, d2 / 2.0));
    }
    centre_axis(&mut g, -th, h + 1.0 * th);
    g.dim_h(0.0, h, d2 / 2.0 + 1.9 * th, d2 / 2.0, d2 / 2.0, &format!("h={}", fmt(h)));
    let below = -d2 / 2.0 - 1.9 * th;
    g.dim_h(cx - d2 / 2.0, cx + d2 / 2.0, below, -d2 / 2.0, -d2 / 2.0, &format!("d2={}", fmt(d2)));
    g.dim_h(cx - d1 / 2.0, cx + d1 / 2.0, below - 1.9 * th, -d1 / 2.0, -d1 / 2.0, &format!("d1={}", fmt(d1)));
    let left = cx - d2 / 2.0 - 1.0 * th;
    let lines = [res.title.clone(), res.subtitle.clone()];
    title_lines_spaced(&mut g, left, title_top(d2 / 2.0, th, lines.len()), &lines);
    g.finish()
}

fn build_socket_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let (d, p) = (part.d, part.p.unwrap_or(1.0));
    let dk = part.dk.unwrap_or(d * 1.6);
    let k = part.k.unwrap_or(d);
    let s = part.s.unwrap_or(d * 0.8);
    let l = res.input.length;
    let th = ((k + l).max(dk) / 32.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th);
    let l_end = k + l;
    g.rect(Layer::Outline, 0.0, -dk / 2.0, k, dk / 2.0);
    let dep = part.depth.unwrap_or(k * 0.4).min(k);
    let hs = s / 2.0;
    g.line(Layer::Thin, Vec2::new(0.0, hs), Vec2::new(dep, hs));
    g.line(Layer::Thin, Vec2::new(0.0, -hs), Vec2::new(dep, -hs));
    g.line(Layer::Thin, Vec2::new(dep, -hs), Vec2::new(dep, hs));
    shank_single(&mut g, k, l_end, d, p, res.thread_length, res.minor_d);
    centre_axis(&mut g, -1.2 * th, l_end + 1.6 * th);
    let below = -dk / 2.0 - 1.9 * th;
    g.dim_h(k, l_end, below, -d / 2.0, -d / 2.0, &format!("L={}", fmt(l)));
    if res.thread_length < l - 1e-6 {
        let xs = l_end - res.thread_length;
        g.dim_h(xs, l_end, below - 1.9 * th, -d / 2.0, -d / 2.0, &format!("b={}", fmt(res.thread_length)));
    }
    g.dim_h(0.0, k, dk / 2.0 + 1.9 * th, dk / 2.0, dk / 2.0, &format!("k={}", fmt(k)));
    g.dim_v(-dk / 2.0, dk / 2.0, -1.9 * th, 0.0, 0.0, &format!("dk={}", fmt(dk)));
    let gap = (0.10 * (k + l)).max(4.0 * th);
    let cx = -(gap + dk / 2.0);
    let c = Vec2::new(cx, 0.0);
    g.circle(Layer::Outline, c, dk / 2.0, 60);
    let rs = s / 3f64.sqrt();
    let verts: Vec<Vec2> = (0..6)
        .map(|i| {
            let a = (30.0 + 60.0 * i as f64).to_radians();
            Vec2::new(cx + rs * a.cos(), rs * a.sin())
        })
        .collect();
    g.closed(Layer::Outline, &verts);
    g.circle(Layer::Thin, c, d / 2.0, 48);
    if res.minor_d / 2.0 > 0.0 {
        g.arc(Layer::Thin, c, res.minor_d / 2.0, 30.0, 300.0, 40);
    }
    centre_cross(&mut g, c, dk / 2.0 + 0.9 * th);
    g.dim_h(cx - s / 2.0, cx + s / 2.0, -dk / 2.0 - 1.9 * th, -rs / 2.0, -rs / 2.0, &format!("s={}", fmt(s)));
    let left = cx - dk / 2.0 - 1.0 * th;
    let lines = [res.title.clone(), res.subtitle.clone()];
    title_lines_spaced(&mut g, left, title_top(dk / 2.0, th, lines.len()), &lines);
    g.finish()
}

/// 45° hatch lines inside a rectangle (thin solid).
fn hatch_rect(g: &mut Draw, x0: f64, y0: f64, x1: f64, y1: f64, spacing: f64) {
    let w = x1 - x0;
    if w <= 1e-9 || spacing <= 1e-9 {
        return;
    }
    let c_min = y0 - x1;
    let c_max = y1 - x0;
    let mut c = c_min + spacing * 0.35;
    let mut n = 0;
    while c < c_max && n < 4000 {
        let entry = x0.max(y0 - c);
        let exit = x1.min(y1 - c);
        if exit - entry > 1e-6 {
            g.line(Layer::Thin, Vec2::new(entry, entry + c), Vec2::new(exit, exit + c));
        }
        c += spacing;
        n += 1;
    }
}

fn warning_lines(checks: &[KsCheck]) -> Vec<String> {
    checks.iter().filter(|c| c.verdict != Verdict::Ok).map(|c| format!("[{}] {}", c.verdict.label(), c.message)).collect()
}

fn build_bolt_set(res: &FastenerResult, set: &SetParts) -> KsDrawing {
    let part = &res.part;
    let (d, p) = (part.d, part.p.unwrap_or(1.0));
    let s = part.s.unwrap_or(d * 1.5);
    let e = part.e.unwrap_or(d * 1.75);
    let k = part.k.unwrap_or(d * 0.7);
    let l = res.input.length;
    let t = res.input.plate_t;
    let hp = set.plain.h.unwrap_or(1.0);
    let hs = set.spring.h.unwrap_or(1.0);
    let d2p = set.plain.d2.unwrap_or(d * 2.0);
    let d1p = set.plain.d1.unwrap_or(d * 1.1);
    let d2s = set.spring.d2.unwrap_or(d * 1.8);
    let d1s = set.spring.d1.unwrap_or(d * 1.05);
    let m = set.nut.k.unwrap_or(d * 0.8);
    let plate_half = (e / 2.0).max(d2p / 2.0).max(d2s / 2.0).max(d / 2.0) + (0.55 * e).max(4.0);
    let stack = t + hp + hs + m;
    let total = (k + l).max(k + stack);
    let th = (total.max(plate_half * 2.0) / 34.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th);
    let (x_p0, x_p1) = (k, k + t);
    let (x_w0, x_w1) = (x_p1, x_p1 + hp);
    let (x_s0, x_s1) = (x_w1, x_w1 + hs);
    let (x_n0, x_n1) = (x_s1, x_s1 + m);
    let l_end = k + l;
    hex_head_elevation(&mut g, 0.0, k, s, e);
    g.rect(Layer::Outline, x_p0, -plate_half, x_p1, plate_half);
    hatch_rect(&mut g, x_p0, -plate_half, x_p1, plate_half, (plate_half * 0.28).max(1.2));
    // Bolt shank passing through the plate (hidden) and the thread root lines where visible.
    let r_th = res.minor_d / 2.0;
    let c = end_chamfer(d, p);
    let xs = l_end - res.thread_length;
    g.line(Layer::Thin, Vec2::new(x_p0, d / 2.0), Vec2::new(x_p1, d / 2.0));
    g.line(Layer::Thin, Vec2::new(x_p0, -d / 2.0), Vec2::new(x_p1, -d / 2.0));
    let hx0 = xs.max(x_p0);
    let hx1 = (l_end - c).min(x_p1);
    if hx1 > hx0 && r_th > 0.0 {
        g.line(Layer::Thin, Vec2::new(hx0, r_th), Vec2::new(hx1, r_th));
        g.line(Layer::Thin, Vec2::new(hx0, -r_th), Vec2::new(hx1, -r_th));
    }
    // Plain washer, spring washer.
    g.rect(Layer::Outline, x_w0, -d2p / 2.0, x_w1, d2p / 2.0);
    g.line(Layer::Thin, Vec2::new(x_w0, d1p / 2.0), Vec2::new(x_w1, d1p / 2.0));
    g.line(Layer::Thin, Vec2::new(x_w0, -d1p / 2.0), Vec2::new(x_w1, -d1p / 2.0));
    g.rect(Layer::Outline, x_s0, -d2s / 2.0, x_s1, d2s / 2.0);
    g.line(Layer::Thin, Vec2::new(x_s0, d1s / 2.0), Vec2::new(x_s1, d1s / 2.0));
    g.line(Layer::Thin, Vec2::new(x_s0, -d1s / 2.0), Vec2::new(x_s1, -d1s / 2.0));
    g.line(Layer::Thin, Vec2::new(x_s0, -d2s / 2.0), Vec2::new(x_s1, d2s / 2.0));
    // Nut, then the exposed threaded end beyond the nut.
    hex_nut_elevation(&mut g, x_n0, m, s, e);
    if l_end > x_n1 + 1e-6 {
        let d2 = d / 2.0;
        g.line(Layer::Outline, Vec2::new(x_n1, d2), Vec2::new(l_end - c, d2));
        g.line(Layer::Outline, Vec2::new(l_end - c, d2), Vec2::new(l_end, d2 - c));
        g.line(Layer::Outline, Vec2::new(l_end, d2 - c), Vec2::new(l_end, -d2 + c));
        g.line(Layer::Outline, Vec2::new(l_end, -d2 + c), Vec2::new(l_end - c, -d2));
        g.line(Layer::Outline, Vec2::new(l_end - c, -d2), Vec2::new(x_n1, -d2));
        if xs > x_n1 + 1e-6 {
            g.line(Layer::Outline, Vec2::new(xs, -d2), Vec2::new(xs, d2));
        }
        if r_th > 0.0 {
            let tx = xs.max(x_n1);
            g.line(Layer::Thin, Vec2::new(tx, r_th), Vec2::new(l_end - c, r_th));
            g.line(Layer::Thin, Vec2::new(tx, -r_th), Vec2::new(l_end - c, -r_th));
        }
    }
    centre_axis(&mut g, -1.2 * th, total + 1.6 * th);
    let below = -plate_half - 1.9 * th;
    g.dim_h(k, l_end, below, -d / 2.0, -d / 2.0, &format!("L={}", fmt(l)));
    let above = plate_half + 1.9 * th;
    g.dim_h(x_p0, x_p1, above, plate_half, plate_half, &format!("T={}", fmt(t)));
    if l_end > x_n1 + 1e-6 {
        g.dim_h(x_n1, l_end, above, d / 2.0, d / 2.0, &format!("돌출={}", fmt(l_end - x_n1)));
    }
    let mut lines = vec![
        res.title.clone(),
        format!(
            "세트: 볼트 {}×{} + 평와샤 {} (d2 {}×{}) + 스프링와샤 {} (d2 {}×{}) + 너트 {}",
            part.size,
            fmt(l),
            set.plain.size,
            fmt(d2p),
            fmt(hp),
            set.spring.size,
            fmt(d2s),
            fmt(hs),
            set.nut.size
        ),
        format!(
            "T={} · 조립 두께={} · 돌출={} · 최소 권장 L={}",
            fmt(t),
            fmt(stack),
            fmt(res.protrusion.unwrap_or(l - stack)),
            fmt(res.min_length.unwrap_or(stack + 2.0 * p))
        ),
    ];
    lines.extend(warning_lines(&res.checks));
    // Keep the text block clear of the T / 돌출 dimension labels above the plate (dim label tops
    // reach about plate_half + 3.35·th).
    let title_top = title_top(plate_half, th, lines.len());
    title_lines_spaced(&mut g, 0.0, title_top, &lines);
    g.finish()
}

// ---------------------------------------------------------------------------------------------
// H-beam drawing
// ---------------------------------------------------------------------------------------------

/// Build the 1:1 drawing of an H-beam (section with fillet arcs, optional length elevation).
pub(super) fn build_hbeam(res: &HBeamResult) -> KsDrawing {
    let b = &res.beam;
    let th = (b.h.max(b.b) / 26.0).clamp(2.5, 14.0);
    let mut g = Draw::new(th);
    let (x, y, w, r) = (b.b / 2.0, b.h / 2.0, b.t1 / 2.0, b.r);
    // Section outline with the four fillet arcs (r) at the web/flange junctions.
    let mut pts: Vec<Vec2> = vec![Vec2::new(-x, y), Vec2::new(x, y), Vec2::new(x, y - b.t2)];
    pts.extend(arc_pts(Vec2::new(w + r, y - b.t2 - r), r, 90.0, 180.0, 8));
    pts.extend(arc_pts(Vec2::new(w + r, -y + b.t2 + r), r, 180.0, 270.0, 8));
    pts.push(Vec2::new(x, -y + b.t2));
    pts.push(Vec2::new(x, -y));
    pts.push(Vec2::new(-x, -y));
    pts.push(Vec2::new(-x, -y + b.t2));
    pts.extend(arc_pts(Vec2::new(-w - r, -y + b.t2 + r), r, 270.0, 360.0, 8));
    pts.extend(arc_pts(Vec2::new(-w - r, y - b.t2 - r), r, 0.0, 90.0, 8));
    pts.push(Vec2::new(-x, y - b.t2));
    g.closed(Layer::Outline, &pts);
    g.dashed(Layer::Center, Vec2::new(-x - 1.5 * th, 0.0), Vec2::new(x + 1.5 * th, 0.0), 5.0 * th, 1.2 * th);
    g.dashed(Layer::Center, Vec2::new(0.0, -y - 1.5 * th), Vec2::new(0.0, y + 1.5 * th), 5.0 * th, 1.2 * th);
    hbeam_dims(&mut g, b, x, y, w, r, th);
    if res.input.length > 0.0 {
        hbeam_elevation(&mut g, b, x, y, res.input.length, th);
    }
    let left = -x - 2.9 * th;
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_lines_spaced(&mut g, left, y + 5.6 * th, &lines);
    g.finish()
}

fn hbeam_dims(g: &mut Draw, b: &HBeam, x: f64, y: f64, w: f64, r: f64, th: f64) {
    g.dim_v(-y, y, x + 2.6 * th, x, x, &format!("H={}", fmt(b.h)));
    g.dim_h(-x, x, -y - 1.9 * th, -y, -y, &format!("B={}", fmt(b.b)));
    g.dim_v(y - b.t2, y, -x - 1.9 * th, -x, -x, &format!("t2={}", fmt(b.t2)));
    let t1_from = Vec2::new(w, -0.22 * b.h);
    let t1_elbow = Vec2::new(w + r + 1.6 * th, -0.22 * b.h);
    g.leader(t1_from, t1_elbow, &format!("t1={}", fmt(b.t1)));
    let a = 135.0_f64.to_radians();
    let fillet = Vec2::new(w + r + r * a.cos(), y - b.t2 - r + r * a.sin());
    let r_elbow = Vec2::new(w + r + 1.6 * th, y - b.t2 - r - 0.9 * th);
    g.leader(fillet, r_elbow, &format!("r={}", fmt(b.r)));
}

fn hbeam_elevation(g: &mut Draw, b: &HBeam, x: f64, y: f64, length: f64, th: f64) {
    let lx0 = x + 4.2 * th;
    let lx1 = lx0 + length;
    g.rect(Layer::Outline, lx0, -y, lx1, y);
    g.dashed(Layer::Thin, Vec2::new(lx0, y - b.t2), Vec2::new(lx1, y - b.t2), 3.0 * th, 1.2 * th);
    g.dashed(Layer::Thin, Vec2::new(lx0, -y + b.t2), Vec2::new(lx1, -y + b.t2), 3.0 * th, 1.2 * th);
    g.dim_h(lx0, lx1, -y - 1.9 * th, -y, -y, &format!("L={}", fmt(length)));
}
