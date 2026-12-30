//! 1:1 mm 도면 지오메트리 (KSPARTS): 체결류 단품/세트 조립과 H형강 단면·길이 입면.
//!
//! 기본값은 도면에 바로 꽂는 "깨끗한 부품 블록"이다 — 외형선·KS 나사 단순선·중심선만 그리고
//! 표제(`include_title`), 치수선(`include_dims`), 세트 판(`include_plate`)은 옵션을 켰을 때만
//! 그린다. 보기(`view`)로 정면/측면(또는 단면/입면) 하나만, 또는 둘 다 그릴 수 있다.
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
use super::{
    AngleSection, BeamView, ChannelSection, DrawOptions, FastenerResult, FastenerView, FlatBarSection, HBeam, HBeamResult, KsCheck, PartKind,
    PipeSection, RoundBarKind, RoundBarSection, SectionProfile, SectionResult, SetParts, TubeSection, Verdict,
};

/// A text placed on a KSPARTS drawing (baseline anchor, height in mm, CCW rotation).
#[derive(Clone, Debug, PartialEq)]
pub struct KsText {
    /// Baseline anchor: the left end, or the right end when `right` is set.
    pub at: Vec2,
    /// Text.
    pub text: String,
    /// Text height (mm).
    pub height: f64,
    /// Rotation in radians, counter-clockwise from +x (0 horizontal, π/2 reading bottom to top).
    pub rotation: f64,
    /// Right-aligned: `at` is the right end of the text (`HAlign::Right`), so a wide OS font
    /// grows leftwards inside the cell instead of past the border.
    pub right: bool,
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
pub(super) enum Layer {
    Outline,
    Thin,
    Center,
    Dims,
}

pub(super) struct Draw {
    pub(super) outline: Vec<Vec<Vec2>>,
    pub(super) thin: Vec<Vec<Vec2>>,
    pub(super) center: Vec<Vec<Vec2>>,
    pub(super) dims: Vec<Vec<Vec2>>,
    pub(super) labels: Vec<KsText>,
    pub(super) th: f64,
    pub(super) opts: DrawOptions,
}

pub(super) fn arc_pts(c: Vec2, r: f64, a0_deg: f64, a1_deg: f64, segs: usize) -> Vec<Vec2> {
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
    if t.right {
        [t.at - dir * w, t.at, t.at + up * t.height, t.at - dir * w + up * t.height]
    } else {
        [t.at, t.at + dir * w, t.at + dir * w + up * t.height, t.at + up * t.height]
    }
}

fn grow(min: &mut Vec2, max: &mut Vec2, p: Vec2) {
    min.x = min.x.min(p.x);
    min.y = min.y.min(p.y);
    max.x = max.x.max(p.x);
    max.y = max.y.max(p.y);
}

impl Draw {
    pub(super) fn new(th: f64, opts: DrawOptions) -> Self {
        Draw { outline: Vec::new(), thin: Vec::new(), center: Vec::new(), dims: Vec::new(), labels: Vec::new(), th, opts }
    }

    pub(super) fn push(&mut self, l: Layer, pts: Vec<Vec2>) {
        match l {
            Layer::Outline => self.outline.push(pts),
            Layer::Thin => self.thin.push(pts),
            Layer::Center => self.center.push(pts),
            Layer::Dims => self.dims.push(pts),
        }
    }

    pub(super) fn line(&mut self, l: Layer, a: Vec2, b: Vec2) {
        if (b - a).len() > 1e-12 {
            self.push(l, vec![a, b]);
        }
    }

    pub(super) fn closed(&mut self, l: Layer, pts: &[Vec2]) {
        let mut v = pts.to_vec();
        if let Some(first) = v.first().copied() {
            v.push(first);
            self.push(l, v);
        }
    }

    pub(super) fn rect(&mut self, l: Layer, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (xa, xb) = (x0.min(x1), x0.max(x1));
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        self.closed(l, &[Vec2::new(xa, ya), Vec2::new(xb, ya), Vec2::new(xb, yb), Vec2::new(xa, yb)]);
    }

    pub(super) fn circle(&mut self, l: Layer, c: Vec2, r: f64, segs: usize) {
        if r > 0.0 {
            self.push(l, arc_pts(c, r, 0.0, 360.0, segs));
        }
    }

    pub(super) fn arc(&mut self, l: Layer, c: Vec2, r: f64, a0: f64, a1: f64, segs: usize) {
        if r > 0.0 {
            self.push(l, arc_pts(c, r, a0, a1, segs));
        }
    }

    /// Dashed polyline from `a` to `b` (dash and gap lengths in mm).
    pub(super) fn dashed(&mut self, l: Layer, a: Vec2, b: Vec2, dash: f64, gap: f64) {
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

    pub(super) fn text_sized(&mut self, at: Vec2, s: &str, rot: f64, th: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: th, rotation: rot, right: false });
    }

    pub(super) fn label_h(&mut self, cx: f64, baseline: f64, s: &str) {
        let w = text_width(s, self.th);
        self.text_sized(Vec2::new(cx - w / 2.0, baseline), s, 0.0, self.th);
    }

    pub(super) fn label_v(&mut self, x: f64, cy: f64, s: &str) {
        let w = text_width(s, self.th);
        self.text_sized(Vec2::new(x, cy - w / 2.0), s, PI / 2.0, self.th);
    }

    /// Arrowhead with its tip at `tip`, pointing along the unit vector `dir`.
    pub(super) fn arrow(&mut self, tip: Vec2, dir: Vec2) {
        let len = (self.th * 0.9).max(1.2);
        let half = len * 0.16;
        let perp = Vec2::new(-dir.y, dir.x);
        let base = tip - dir * len;
        self.closed(Layer::Dims, &[tip, base + perp * half, base - perp * half]);
    }

    /// Horizontal dimension between `x1` and `x2` on the line `y`; extension lines start at the
    /// object points `(x1, y_from1)` and `(x2, y_from2)`. Nothing is drawn without `include_dims`.
    pub(super) fn dim_h(&mut self, x1: f64, x2: f64, y: f64, y_from1: f64, y_from2: f64, s: &str) {
        if !self.opts.include_dims {
            return;
        }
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
    /// object points `(x_from1, y1)` and `(x_from2, y2)`. Nothing is drawn without `include_dims`.
    pub(super) fn dim_v(&mut self, y1: f64, y2: f64, x: f64, x_from1: f64, x_from2: f64, s: &str) {
        if !self.opts.include_dims {
            return;
        }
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
    /// Nothing is drawn without `include_dims`.
    pub(super) fn leader(&mut self, from: Vec2, elbow: Vec2, s: &str) {
        if !self.opts.include_dims {
            return;
        }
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

    /// Bounding box of everything drawn so far (lines and text labels).
    pub(super) fn bounds_now(&self) -> (Vec2, Vec2) {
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
        (min, max)
    }

    pub(super) fn finish(self) -> KsDrawing {
        let (min, max) = self.bounds_now();
        let (min, max) =
            if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) { (Vec2::ZERO, Vec2::ZERO) } else { (min, max) };
        let b = Bounds2 { min, max };
        KsDrawing { outline: self.outline, thin: self.thin, center: self.center, dims: self.dims, labels: self.labels, bounds: b, preview_bounds: b }
    }
}

/// Rotate a drawing about its insertion point (origin) by `deg` degrees counter-clockwise.
pub(super) fn rotated(d: &KsDrawing, deg: f64) -> KsDrawing {
    let rem = deg.rem_euclid(360.0);
    if !deg.is_finite() || rem.abs() < 1e-12 || (rem - 360.0).abs() < 1e-12 {
        return d.clone();
    }
    let a = rem.to_radians();
    let (sn, cs) = a.sin_cos();
    let rot = |p: Vec2| Vec2::new(p.x * cs - p.y * sn, p.x * sn + p.y * cs);
    let lines = |ls: &[Vec<Vec2>]| ls.iter().map(|l| l.iter().map(|p| rot(*p)).collect::<Vec<_>>()).collect::<Vec<_>>();
    let outline = lines(&d.outline);
    let thin = lines(&d.thin);
    let center = lines(&d.center);
    let dims = lines(&d.dims);
    let labels: Vec<KsText> =
        d.labels.iter().map(|t| KsText { at: rot(t.at), text: t.text.clone(), height: t.height, rotation: t.rotation + a, right: t.right }).collect();
    let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for list in [&outline, &thin, &center, &dims] {
        for l in list {
            for p in l {
                grow(&mut min, &mut max, *p);
            }
        }
    }
    for t in &labels {
        for c in text_corners(t) {
            grow(&mut min, &mut max, c);
        }
    }
    let (min, max) =
        if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) { (Vec2::ZERO, Vec2::ZERO) } else { (min, max) };
    let b = Bounds2 { min, max };
    KsDrawing { outline, thin, center, dims, labels, bounds: b, preview_bounds: b }
}

/// Translate a drawing by `(dx, dy)` about the origin: shifts the geometry and its text so the part's
/// basepoint (e.g. a bolt head's bearing face on the centreline) sits at the insertion point `[0, 0]`.
pub(super) fn translated(d: &KsDrawing, dx: f64, dy: f64) -> KsDrawing {
    if !(dx.is_finite() && dy.is_finite()) || (dx.abs() < 1e-12 && dy.abs() < 1e-12) {
        return d.clone();
    }
    let mv = |p: Vec2| Vec2::new(p.x + dx, p.y + dy);
    let lines = |ls: &[Vec<Vec2>]| ls.iter().map(|l| l.iter().map(|p| mv(*p)).collect::<Vec<_>>()).collect::<Vec<_>>();
    let outline = lines(&d.outline);
    let thin = lines(&d.thin);
    let center = lines(&d.center);
    let dims = lines(&d.dims);
    let labels: Vec<KsText> =
        d.labels.iter().map(|t| KsText { at: mv(t.at), text: t.text.clone(), height: t.height, rotation: t.rotation, right: t.right }).collect();
    let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for list in [&outline, &thin, &center, &dims] {
        for l in list {
            for p in l {
                grow(&mut min, &mut max, *p);
            }
        }
    }
    for t in &labels {
        for c in text_corners(t) {
            grow(&mut min, &mut max, c);
        }
    }
    let (min, max) =
        if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) { (Vec2::ZERO, Vec2::ZERO) } else { (min, max) };
    let b = Bounds2 { min, max };
    KsDrawing { outline, thin, center, dims, labels, bounds: b, preview_bounds: b }
}

// ---------------------------------------------------------------------------------------------
// Shared fastener geometry
// ---------------------------------------------------------------------------------------------

pub(super) fn fmt(v: f64) -> String {
    format_number(v)
}

/// Chamfer at the free end of a threaded shank (mm).
pub(super) fn end_chamfer(d: f64, p: f64) -> f64 {
    (0.1 * d).clamp(0.25, p.max(0.25))
}

/// Bolt head elevation: hexagon profile `e` tall with the 30° chamfer arc at the bearing face
/// (`x + h`), flats edges at `±s/2`.
pub(super) fn hex_head_elevation(g: &mut Draw, x: f64, h: f64, s: f64, e: f64) {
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
pub(super) fn hex_nut_elevation(g: &mut Draw, x: f64, h: f64, s: f64, e: f64) {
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

pub(super) fn centre_axis(g: &mut Draw, x0: f64, x1: f64) {
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(x0, 0.0), Vec2::new(x1, 0.0), 5.0 * g.th, 1.2 * g.th);
    }
}

/// Vertical centre axis along `x = 0`, from `y0` to `y1` (for upright parts such as eye bolts and anchor bolts).
pub(super) fn centre_axis_v(g: &mut Draw, y0: f64, y1: f64) {
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(0.0, y0), Vec2::new(0.0, y1), 5.0 * g.th, 1.2 * g.th);
    }
}

/// Horizontal centre line at height `y` from `x0` to `x1` (for crosshairs off the origin, e.g. an eye-bolt ring centre).
pub(super) fn centre_line_h(g: &mut Draw, y: f64, x0: f64, x1: f64) {
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(x0, y), Vec2::new(x1, y), 5.0 * g.th, 1.2 * g.th);
    }
}

pub(super) fn centre_cross(g: &mut Draw, c: Vec2, r: f64) {
    if g.opts.include_center {
        let (dash, gap) = (5.0 * g.th, 1.2 * g.th);
        g.dashed(Layer::Center, Vec2::new(c.x - r, c.y), Vec2::new(c.x + r, c.y), dash, gap);
        g.dashed(Layer::Center, Vec2::new(c.x, c.y - r), Vec2::new(c.x, c.y + r), dash, gap);
    }
}

/// Thread end-view circles: thick circle at the crest (external) or root (internal) diameter and
/// a thin 3/4 circle for the other (KS simple thread representation).
pub(super) fn thread_circles(g: &mut Draw, c: Vec2, major_r: f64, minor_r: f64, internal: bool) {
    let (thick_r, thin_r) = if internal { (minor_r, major_r) } else { (major_r, minor_r) };
    g.circle(Layer::Outline, c, thick_r, 56);
    if thin_r > 0.0 {
        g.arc(Layer::Thin, c, thin_r, 30.0, 300.0, 44);
    }
}

/// End view of a hex head / nut: hexagon (across flats `s` horizontal, across corners `e`
/// vertical), chamfer circle `s/2`, and optional thread circles.
pub(super) fn hex_face(g: &mut Draw, c: Vec2, s: f64, e: f64, thread: Option<(f64, f64, bool)>) {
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

/// Dimensions of a hexagon end view centred at `c` with its lowest rim at `c.y - outer_r`:
/// `s` below the view and `e` at its left.
pub(super) fn hex_face_dims(g: &mut Draw, c: Vec2, s: f64, e: f64, outer_r: f64) {
    let th = g.th;
    g.dim_h(c.x - s / 2.0, c.x + s / 2.0, c.y - outer_r - 1.9 * th, c.y - e / 4.0, c.y - e / 4.0, &format!("s={}", fmt(s)));
    g.dim_v(c.y - e / 2.0, c.y + e / 2.0, c.x - outer_r - 1.9 * th, c.x, c.x, &format!("e={}", fmt(e)));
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

/// Place the title block above everything drawn so far (dimensions included), left-aligned with
/// it, so it never collides with dimension labels. Skipped unless `include_title` is on.
pub(super) fn title_block(g: &mut Draw, lines: &[String]) {
    if !g.opts.include_title || lines.is_empty() {
        return;
    }
    let (min, max) = g.bounds_now();
    if !(min.x.is_finite() && min.y.is_finite() && max.x.is_finite() && max.y.is_finite()) {
        return;
    }
    let n = lines.len() as f64;
    let gap = 1.2 * g.th;
    // First line 1.25·th tall; the following lines are 1.6·th apart (baselines), the first step 1.85·th.
    let block = 1.25 * g.th + 1.6 * g.th * (n - 1.0);
    let mut y = max.y + gap + block;
    let left = min.x;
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
    let mut g = Draw::new(th, res.input.options);
    let l_end = k + l;
    match res.input.view {
        FastenerView::Front => {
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
        }
        FastenerView::Side => {
            let c = Vec2::ZERO;
            hex_face(&mut g, c, s, e, Some((d / 2.0, res.minor_d / 2.0, false)));
            centre_cross(&mut g, c, e / 2.0 + 0.9 * th);
            hex_face_dims(&mut g, c, s, e, e / 2.0);
        }
        FastenerView::Both => {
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
            hex_face_dims(&mut g, c, s, e, e / 2.0);
        }
    }
    title_block(&mut g, &[res.title.clone(), res.subtitle.clone()]);
    let draw = g.finish();
    // Basepoint: the head underside bearing face (head span 0..k) on the centreline is `[0, 0]`.
    // The end view looks along the axis and stays centred on the origin.
    if res.input.view == FastenerView::Side { draw } else { translated(&draw, -k, 0.0) }
}

fn build_nut_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let (d, p) = (part.d, part.p.unwrap_or(1.0));
    let s = part.s.unwrap_or(d * 1.5);
    let e = part.e.unwrap_or(d * 1.75);
    let m = part.k.unwrap_or(d * 0.8);
    let th = (m.max(e) / 26.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th, res.input.options);
    match res.input.view {
        FastenerView::Front => {
            hex_nut_elevation(&mut g, 0.0, m, s, e);
            centre_axis(&mut g, -1.2 * th, m + 1.4 * th);
            g.dim_h(0.0, m, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("m={}", fmt(m)));
        }
        FastenerView::Side => {
            let c = Vec2::ZERO;
            let minor_r = (d - 1.0825 * p) / 2.0;
            hex_face(&mut g, c, s, e, Some((d / 2.0, minor_r.max(0.0), true)));
            centre_cross(&mut g, c, e / 2.0 + 0.9 * th);
            hex_face_dims(&mut g, c, s, e, e / 2.0);
        }
        FastenerView::Both => {
            hex_nut_elevation(&mut g, 0.0, m, s, e);
            centre_axis(&mut g, -1.2 * th, m + 1.4 * th);
            g.dim_h(0.0, m, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("m={}", fmt(m)));
            let gap = (0.35 * m).max(2.6 * th);
            let cx = -(gap + e / 2.0);
            let c = Vec2::new(cx, 0.0);
            let minor_r = (d - 1.0825 * p) / 2.0;
            hex_face(&mut g, c, s, e, Some((d / 2.0, minor_r.max(0.0), true)));
            centre_cross(&mut g, c, e / 2.0 + 0.9 * th);
            hex_face_dims(&mut g, c, s, e, e / 2.0);
        }
    }
    title_block(&mut g, &[res.title.clone(), res.subtitle.clone()]);
    g.finish()
}

/// Washer end view (circles) centred at `c`.
fn washer_face(g: &mut Draw, part: &super::Fastener, d1: f64, d2: f64, c: Vec2) {
    let is_spring = part.kind == PartKind::SpringWasher;
    if is_spring {
        g.arc(Layer::Outline, c, d2 / 2.0, 10.0, 350.0, 52);
        g.arc(Layer::Outline, c, d1 / 2.0, 10.0, 350.0, 40);
        for a in [10.0_f64, 350.0] {
            let (sn, cs) = a.to_radians().sin_cos();
            g.line(Layer::Outline, Vec2::new(c.x + d1 / 2.0 * cs, c.y + d1 / 2.0 * sn), Vec2::new(c.x + d2 / 2.0 * cs, c.y + d2 / 2.0 * sn));
        }
    } else {
        g.circle(Layer::Outline, c, d2 / 2.0, 60);
        g.circle(Layer::Outline, c, d1 / 2.0, 44);
    }
}

/// Washer side profile (edge view) spanning `x0 .. x0 + h`.
fn washer_profile(g: &mut Draw, part: &super::Fastener, x0: f64, h: f64, d1: f64, d2: f64) {
    g.rect(Layer::Outline, x0, -d2 / 2.0, x0 + h, d2 / 2.0);
    g.line(Layer::Thin, Vec2::new(x0, d1 / 2.0), Vec2::new(x0 + h, d1 / 2.0));
    g.line(Layer::Thin, Vec2::new(x0, -d1 / 2.0), Vec2::new(x0 + h, -d1 / 2.0));
    if part.kind == PartKind::SpringWasher {
        g.line(Layer::Thin, Vec2::new(x0, -d2 / 2.0), Vec2::new(x0 + h, d2 / 2.0));
    }
}

fn build_washer_single(res: &FastenerResult) -> KsDrawing {
    let part = &res.part;
    let d1 = part.d1.unwrap_or(part.d * 1.1);
    let d2 = part.d2.unwrap_or(part.d * 1.8);
    let h = part.h.unwrap_or(1.0);
    let th = (d2 / 26.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th, res.input.options);
    match res.input.view {
        FastenerView::Front => {
            washer_profile(&mut g, part, 0.0, h, d1, d2);
            centre_axis(&mut g, -1.2 * th, h + 1.6 * th);
            g.dim_h(0.0, h, d2 / 2.0 + 1.9 * th, d2 / 2.0, d2 / 2.0, &format!("h={}", fmt(h)));
            g.dim_v(-d2 / 2.0, d2 / 2.0, h + 2.0 * th, h, h, &format!("d2={}", fmt(d2)));
        }
        FastenerView::Side => {
            let c = Vec2::ZERO;
            washer_face(&mut g, part, d1, d2, c);
            centre_cross(&mut g, c, d2 / 2.0 + 0.9 * th);
            let below = -d2 / 2.0 - 1.9 * th;
            g.dim_h(-d2 / 2.0, d2 / 2.0, below, -d2 / 2.0, -d2 / 2.0, &format!("d2={}", fmt(d2)));
            g.dim_h(-d1 / 2.0, d1 / 2.0, below - 1.9 * th, -d1 / 2.0, -d1 / 2.0, &format!("d1={}", fmt(d1)));
        }
        FastenerView::Both => {
            let cx = -(1.8 * th + 0.12 * d2 + d2 / 2.0);
            let c = Vec2::new(cx, 0.0);
            washer_face(&mut g, part, d1, d2, c);
            centre_cross(&mut g, c, d2 / 2.0 + 0.9 * th);
            washer_profile(&mut g, part, 0.0, h, d1, d2);
            centre_axis(&mut g, -th, h + 1.0 * th);
            g.dim_h(0.0, h, d2 / 2.0 + 1.9 * th, d2 / 2.0, d2 / 2.0, &format!("h={}", fmt(h)));
            let below = -d2 / 2.0 - 1.9 * th;
            g.dim_h(cx - d2 / 2.0, cx + d2 / 2.0, below, -d2 / 2.0, -d2 / 2.0, &format!("d2={}", fmt(d2)));
            g.dim_h(cx - d1 / 2.0, cx + d1 / 2.0, below - 1.9 * th, -d1 / 2.0, -d1 / 2.0, &format!("d1={}", fmt(d1)));
        }
    }
    title_block(&mut g, &[res.title.clone(), res.subtitle.clone()]);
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
    let mut g = Draw::new(th, res.input.options);
    let l_end = k + l;
    let dep = part.depth.unwrap_or(k * 0.4).min(k);
    let hs = s / 2.0;
    match res.input.view {
        FastenerView::Front => {
            g.rect(Layer::Outline, 0.0, -dk / 2.0, k, dk / 2.0);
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
        }
        FastenerView::Side => {
            let c = Vec2::ZERO;
            socket_face(&mut g, c, dk, s, d, res.minor_d);
            centre_cross(&mut g, c, dk / 2.0 + 0.9 * th);
            let rs = s / 3f64.sqrt();
            g.dim_h(-s / 2.0, s / 2.0, -dk / 2.0 - 1.9 * th, -rs / 2.0, -rs / 2.0, &format!("s={}", fmt(s)));
            g.dim_v(-dk / 2.0, dk / 2.0, -dk / 2.0 - 1.9 * th, -dk / 2.0, -dk / 2.0, &format!("dk={}", fmt(dk)));
        }
        FastenerView::Both => {
            g.rect(Layer::Outline, 0.0, -dk / 2.0, k, dk / 2.0);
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
            socket_face(&mut g, c, dk, s, d, res.minor_d);
            centre_cross(&mut g, c, dk / 2.0 + 0.9 * th);
            let rs = s / 3f64.sqrt();
            g.dim_h(cx - s / 2.0, cx + s / 2.0, -dk / 2.0 - 1.9 * th, cx - rs / 2.0, cx - rs / 2.0, &format!("s={}", fmt(s)));
        }
    }
    title_block(&mut g, &[res.title.clone(), res.subtitle.clone()]);
    let draw = g.finish();
    // Basepoint: the head underside bearing face (head span 0..k) on the centreline is `[0, 0]`;
    // the end view stays centred on the origin.
    if res.input.view == FastenerView::Side { draw } else { translated(&draw, -k, 0.0) }
}

/// Socket head cap screw end view centred at `c`: head circle `dk`, hex socket, thread circles.
fn socket_face(g: &mut Draw, c: Vec2, dk: f64, s: f64, d: f64, minor_d: f64) {
    g.circle(Layer::Outline, c, dk / 2.0, 60);
    let rs = s / 3f64.sqrt();
    let verts: Vec<Vec2> = (0..6)
        .map(|i| {
            let a = (30.0 + 60.0 * i as f64).to_radians();
            Vec2::new(c.x + rs * a.cos(), c.y + rs * a.sin())
        })
        .collect();
    g.closed(Layer::Outline, &verts);
    g.circle(Layer::Thin, c, d / 2.0, 48);
    if minor_d / 2.0 > 0.0 {
        g.arc(Layer::Thin, c, minor_d / 2.0, 30.0, 300.0, 40);
    }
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

/// End view of a bolt + plain washer + spring washer + nut set, looking along the axis: the plain
/// washer rim, the spring washer rim when it stands proud of the nut corners, the nut hexagon and
/// the bolt end thread circles.
fn set_side_view(g: &mut Draw, res: &FastenerResult, set: &SetParts, c: Vec2, th: f64) {
    let d = res.part.d;
    let s = res.part.s.unwrap_or(d * 1.5);
    let e = res.part.e.unwrap_or(d * 1.75);
    let d2p = set.plain.d2.unwrap_or(d * 2.0);
    let d2s = set.spring.d2.unwrap_or(d * 1.8);
    g.circle(Layer::Outline, c, d2p / 2.0, 60);
    if (d2s - e).abs() > 0.5 {
        g.circle(Layer::Outline, c, d2s / 2.0, 56);
    }
    hex_face(g, c, s, e, Some((d / 2.0, res.minor_d / 2.0, false)));
    centre_cross(g, c, d2p / 2.0 + 0.9 * th);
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
    let part_half = (e / 2.0).max(d2p / 2.0).max(d2s / 2.0).max(d / 2.0);
    let plate_half = part_half + (0.55 * e).max(4.0);
    let stack = t + hp + hs + m;
    let total = (k + l).max(k + stack);
    let view = res.input.view;
    let with_plate = res.input.options.include_plate;
    let extent = if with_plate { plate_half } else { part_half };
    let th = (total.max(extent * 2.0) / 34.0).clamp(2.5, 20.0);
    let mut g = Draw::new(th, res.input.options);
    let (x_p0, x_p1) = (k, k + t);
    let (x_w0, x_w1) = (x_p1, x_p1 + hp);
    let (x_s0, x_s1) = (x_w1, x_w1 + hs);
    let (x_n0, x_n1) = (x_s1, x_s1 + m);
    let l_end = k + l;
    let r_th = res.minor_d / 2.0;
    let c = end_chamfer(d, p);
    let xs = l_end - res.thread_length;
    if view != FastenerView::Side {
        hex_head_elevation(&mut g, 0.0, k, s, e);
        if with_plate {
            g.rect(Layer::Outline, x_p0, -plate_half, x_p1, plate_half);
            hatch_rect(&mut g, x_p0, -plate_half, x_p1, plate_half, (plate_half * 0.28).max(1.2));
            // Bolt shank passing through the plate (hidden) and the thread root lines inside it.
            g.line(Layer::Thin, Vec2::new(x_p0, d / 2.0), Vec2::new(x_p1, d / 2.0));
            g.line(Layer::Thin, Vec2::new(x_p0, -d / 2.0), Vec2::new(x_p1, -d / 2.0));
            let hx0 = xs.max(x_p0);
            let hx1 = (l_end - c).min(x_p1);
            if hx1 > hx0 && r_th > 0.0 {
                g.line(Layer::Thin, Vec2::new(hx0, r_th), Vec2::new(hx1, r_th));
                g.line(Layer::Thin, Vec2::new(hx0, -r_th), Vec2::new(hx1, -r_th));
            }
        } else {
            // Plate not drawn: the bolt shank is visible between the head and the plain washer and
            // the washers and nut keep their spacing for the plate thickness T.
            g.line(Layer::Outline, Vec2::new(x_p0, d / 2.0), Vec2::new(x_w0, d / 2.0));
            g.line(Layer::Outline, Vec2::new(x_p0, -d / 2.0), Vec2::new(x_w0, -d / 2.0));
            if xs > x_p0 + 1e-9 && xs < x_w0 - 1e-9 {
                g.line(Layer::Outline, Vec2::new(xs, -d / 2.0), Vec2::new(xs, d / 2.0));
            }
            if r_th > 0.0 {
                let hx0 = xs.max(x_p0);
                if x_w0 > hx0 + 1e-9 {
                    g.line(Layer::Thin, Vec2::new(hx0, r_th), Vec2::new(x_w0, r_th));
                    g.line(Layer::Thin, Vec2::new(hx0, -r_th), Vec2::new(x_w0, -r_th));
                }
            }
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
        let below = -extent - 1.9 * th;
        g.dim_h(k, l_end, below, -d / 2.0, -d / 2.0, &format!("L={}", fmt(l)));
        let above = extent + 1.9 * th;
        if with_plate {
            g.dim_h(x_p0, x_p1, above, plate_half, plate_half, &format!("T={}", fmt(t)));
        }
        if l_end > x_n1 + 1e-6 {
            g.dim_h(x_n1, l_end, above, d / 2.0, d / 2.0, &format!("돌출={}", fmt(l_end - x_n1)));
        }
    }
    if view != FastenerView::Front {
        let cx = if view == FastenerView::Both {
            let gap = (0.10 * (k + l)).max(2.4 * th);
            -(gap + d2p / 2.0)
        } else {
            0.0
        };
        let cpt = Vec2::new(cx, 0.0);
        set_side_view(&mut g, res, set, cpt, th);
        hex_face_dims(&mut g, cpt, s, e, d2p / 2.0);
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
    title_block(&mut g, &lines);
    let draw = g.finish();
    // Basepoint: the bolt head underside bearing face (where the clamped plate starts, x = k) on
    // the centreline is `[0, 0]`, so the shank runs along +X from the insertion point. The end view
    // looks along the axis and stays centred on the origin.
    if res.input.view == FastenerView::Side { draw } else { translated(&draw, -k, 0.0) }
}

// ---------------------------------------------------------------------------------------------
// H-beam drawing
// ---------------------------------------------------------------------------------------------

/// H section with the four fillet arcs, centred on the origin.
fn hbeam_section(g: &mut Draw, b: &HBeam, x: f64, y: f64, w: f64, r: f64, th: f64) {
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
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(-x - 1.5 * th, 0.0), Vec2::new(x + 1.5 * th, 0.0), 5.0 * th, 1.2 * th);
        g.dashed(Layer::Center, Vec2::new(0.0, -y - 1.5 * th), Vec2::new(0.0, y + 1.5 * th), 5.0 * th, 1.2 * th);
    }
}

/// Build the 1:1 drawing of an H-beam (section, length elevation or both).
pub(super) fn build_hbeam(res: &HBeamResult) -> KsDrawing {
    let b = &res.beam;
    let th = (b.h.max(b.b) / 26.0).clamp(2.5, 14.0);
    let mut g = Draw::new(th, res.input.options);
    let (x, y, w, r) = (b.b / 2.0, b.h / 2.0, b.t1 / 2.0, b.r);
    match res.input.view {
        BeamView::Section => {
            hbeam_section(&mut g, b, x, y, w, r, th);
            hbeam_dims(&mut g, b, x, y, w, r);
        }
        BeamView::Elevation => {
            hbeam_elevation(&mut g, b, 0.0, y, res.input.length, th);
            g.dim_v(-y, y, -1.9 * th, 0.0, 0.0, &format!("H={}", fmt(b.h)));
        }
        BeamView::Both => {
            hbeam_section(&mut g, b, x, y, w, r, th);
            hbeam_dims(&mut g, b, x, y, w, r);
            hbeam_elevation(&mut g, b, x + 4.2 * th, y, res.input.length, th);
        }
    }
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_block(&mut g, &lines);
    g.finish()
}

fn hbeam_dims(g: &mut Draw, b: &HBeam, x: f64, y: f64, w: f64, r: f64) {
    let th = g.th;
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

fn hbeam_elevation(g: &mut Draw, b: &HBeam, lx0: f64, y: f64, length: f64, th: f64) {
    let lx1 = lx0 + length;
    g.rect(Layer::Outline, lx0, -y, lx1, y);
    g.dashed(Layer::Thin, Vec2::new(lx0, y - b.t2), Vec2::new(lx1, y - b.t2), 3.0 * th, 1.2 * th);
    g.dashed(Layer::Thin, Vec2::new(lx0, -y + b.t2), Vec2::new(lx1, -y + b.t2), 3.0 * th, 1.2 * th);
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(lx0 - 1.5 * th, 0.0), Vec2::new(lx1 + 1.5 * th, 0.0), 5.0 * th, 1.2 * th);
    }
    g.dim_h(lx0, lx1, -y - 1.9 * th, -y, -y, &format!("L={}", fmt(length)));
}

// ---------------------------------------------------------------------------------------------
// Steel sections (L형강 · ㄷ형강 · 평철 · 각관 — 2차 패치)
// ---------------------------------------------------------------------------------------------

/// Text height shared by the four steel-section drawings (same scale rule as the H-beam).
fn section_th(res: &SectionResult) -> f64 {
    (res.profile.width().max(res.profile.height()) / 26.0).clamp(2.5, 14.0)
}

/// Build the 1:1 drawing of a steel section (section, length elevation or both).
pub(super) fn build_section(res: &SectionResult) -> KsDrawing {
    let th = section_th(res);
    let mut g = Draw::new(th, res.options);
    match &res.profile {
        SectionProfile::Angle(a) => build_angle(&mut g, res, a, th),
        SectionProfile::Channel(c) => build_channel(&mut g, res, c, th),
        SectionProfile::FlatBar(f) => build_flatbar(&mut g, res, f, th),
        SectionProfile::Tube(t) => build_tube(&mut g, res, t, th),
        SectionProfile::Pipe(p) => build_pipe_section(&mut g, res, p, th),
        SectionProfile::RoundBar(r) => build_roundbar(&mut g, res, r, th),
    }
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_block(&mut g, &lines);
    g.finish()
}

/// Red crosshair centre lines through the section's bounding-box centre, slightly past it.
pub(super) fn section_center_cross(g: &mut Draw, hw: f64, hh: f64, th: f64) {
    if g.opts.include_center {
        let (dash, gap) = (5.0 * th, 1.2 * th);
        g.dashed(Layer::Center, Vec2::new(-hw - 1.5 * th, 0.0), Vec2::new(hw + 1.5 * th, 0.0), dash, gap);
        g.dashed(Layer::Center, Vec2::new(0.0, -hh - 1.5 * th), Vec2::new(0.0, hh + 1.5 * th), dash, gap);
    }
}

/// Length elevation box `L × 2·hh` at `lx0 .. lx0 + L`, with optional hidden lines at `inner` y and an `L` dimension below.
fn section_elevation_box(g: &mut Draw, lx0: f64, hh: f64, length: f64, th: f64, inner: &[f64]) {
    let lx1 = lx0 + length;
    g.rect(Layer::Outline, lx0, -hh, lx1, hh);
    for &y in inner {
        g.dashed(Layer::Thin, Vec2::new(lx0, y), Vec2::new(lx1, y), 3.0 * th, 1.2 * th);
    }
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(lx0 - 1.5 * th, 0.0), Vec2::new(lx1 + 1.5 * th, 0.0), 5.0 * th, 1.2 * th);
    }
    g.dim_h(lx0, lx1, -hh - 1.9 * th, -hh, -hh, &format!("L={}", fmt(length)));
}

// ---- L형강 (angles) -------------------------------------------------------------------------

/// L section: corner at the lower left, legs along +x (`A`) and +y (`B`), root fillet `r1`, toe fillets `r2`,
/// centred on the origin. Closed outer contour in one polyline.
fn angle_section(g: &mut Draw, a: &AngleSection, th: f64) {
    let (al, bl, t, r1, r2) = (a.a, a.b, a.t, a.r1, a.r2);
    let (hw, hh) = (al / 2.0, bl / 2.0);
    let p = |x: f64, y: f64| Vec2::new(x - hw, y - hh);
    let mut pts: Vec<Vec2> = Vec::new();
    pts.push(p(0.0, 0.0));
    pts.push(p(al, 0.0));
    // Horizontal leg tip fillet r2 (tip face x=A → inner face y=t).
    pts.extend(arc_pts(p(al - r2, t - r2), r2, 0.0, 90.0, 8));
    // Inner corner root fillet r1 (inner horizontal face → inner vertical face).
    pts.extend(arc_pts(p(t + r1, t + r1), r1, 270.0, 180.0, 10));
    // Vertical leg tip fillet r2 (inner face x=t → tip face y=B).
    pts.extend(arc_pts(p(t - r2, bl - r2), r2, 0.0, 90.0, 8));
    pts.push(p(0.0, bl));
    g.closed(Layer::Outline, &pts);
    section_center_cross(g, hw, hh, th);
}

fn angle_dims(g: &mut Draw, a: &AngleSection, th: f64) {
    let (al, bl, t, r1, r2) = (a.a, a.b, a.t, a.r1, a.r2);
    let (hw, hh) = (al / 2.0, bl / 2.0);
    let p = |x: f64, y: f64| Vec2::new(x - hw, y - hh);
    g.dim_h(-hw, hw, -hh - 1.9 * th, -hh, -hh, &format!("A={}", fmt(al)));
    g.dim_v(-hh, hh, -hw - 1.9 * th, -hw, -hw, &format!("B={}", fmt(bl)));
    g.dim_v(-hh, -hh + t, hw + 1.9 * th, hw, hw, &format!("t={}", fmt(t)));
    // Root fillet leader inside the open corner, up-right.
    let c_r = p(t + r1, t + r1);
    let a1 = 135.0_f64.to_radians();
    let from_r1 = Vec2::new(c_r.x + r1 * a1.cos(), c_r.y + r1 * a1.sin());
    let elbow_r1 = Vec2::new(from_r1.x + 2.0 * th, from_r1.y + 1.0 * th);
    g.leader(from_r1, elbow_r1, &format!("r1={}", fmt(r1)));
    // Toe fillet leader under the horizontal leg, left of the t dimension.
    let c_h = p(al - r2, t - r2);
    let a2 = 45.0_f64.to_radians();
    let from_r2 = Vec2::new(c_h.x + r2 * a2.cos(), c_h.y + r2 * a2.sin());
    let elbow_r2 = Vec2::new(from_r2.x - 2.4 * th, -hh - 0.15 * th);
    g.leader(from_r2, elbow_r2, &format!("r2={}", fmt(r2)));
}

fn build_angle(g: &mut Draw, res: &SectionResult, a: &AngleSection, th: f64) {
    let (hw, hh) = (a.a / 2.0, a.b / 2.0);
    match res.view {
        BeamView::Section => {
            angle_section(g, a, th);
            angle_dims(g, a, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, hh, res.length, th, &[-hh + a.t]);
            g.dim_v(-hh, hh, -1.9 * th, 0.0, 0.0, &format!("B={}", fmt(a.b)));
        }
        BeamView::Both => {
            angle_section(g, a, th);
            angle_dims(g, a, th);
            section_elevation_box(g, hw + 4.2 * th, hh, res.length, th, &[-hh + a.t]);
        }
    }
}

// ---- ㄷ형강 (channels) ----------------------------------------------------------------------

/// Channel contour (web on the left, flanges to the right), centred on the origin.
/// The inner flange face slopes 5° (`slope_pct` = 8.749%): thickness `t2` sits at `(B − t1)/2` from the
/// inner web face, thicker at the root and thinner at the toe. Root fillets `r1`, toe fillets `r2`.
fn channel_contour(c: &ChannelSection) -> Vec<Vec2> {
    let (h, b, t1, t2, r1, r2) = (c.h, c.b, c.t1, c.t2, c.r1, c.r2);
    let s = c.slope_pct / 100.0;
    let q = (1.0 + s * s).sqrt();
    let xc = 0.5 * (t1 + b);
    let y_in = |x: f64| h - (t2 + s * (xc - x));
    let p = |x: f64, y: f64| Vec2::new(x - b / 2.0, y - h / 2.0);
    let my = |y: f64| h - y;
    let c1x = t1 + r1;
    let c1y = y_in(c1x) - r1 * q;
    let c2x = b - r2;
    let c2y = y_in(c2x) + r2 * q;
    let mut pts: Vec<Vec2> = Vec::new();
    pts.push(p(0.0, h));
    pts.push(p(b, h));
    // Top tip fillet: tip face (0°) → sloped inner face (−85°).
    pts.extend(arc_pts(p(c2x, c2y), r2, 0.0, -85.0, 10));
    // Top root fillet: sloped inner face (95°) → inner web face (180°).
    pts.extend(arc_pts(p(c1x, c1y), r1, 95.0, 180.0, 10));
    // Bottom root fillet: inner web face (180°) → bottom sloped inner face (265°).
    pts.extend(arc_pts(p(c1x, my(c1y)), r1, 180.0, 265.0, 10));
    // Bottom tip fillet: bottom sloped inner face (85°) → tip face (0°).
    pts.extend(arc_pts(p(c2x, my(c2y)), r2, 85.0, 0.0, 10));
    pts.push(p(b, 0.0));
    pts.push(p(0.0, 0.0));
    pts
}

fn channel_section(g: &mut Draw, c: &ChannelSection, th: f64) {
    g.closed(Layer::Outline, &channel_contour(c));
    section_center_cross(g, c.b / 2.0, c.h / 2.0, th);
}

fn channel_dims(g: &mut Draw, c: &ChannelSection, th: f64) {
    let (h, b, t1, t2, r1, r2) = (c.h, c.b, c.t1, c.t2, c.r1, c.r2);
    let s = c.slope_pct / 100.0;
    let q = (1.0 + s * s).sqrt();
    let (hw, hh) = (b / 2.0, h / 2.0);
    let xc = 0.5 * (t1 + b);
    let y_in = |x: f64| h - (t2 + s * (xc - x));
    let p = |x: f64, y: f64| Vec2::new(x - hw, y - hh);
    g.dim_v(-hh, hh, -hw - 1.9 * th, -hw, -hw, &format!("H={}", fmt(h)));
    g.dim_h(-hw, hw, -hh - 1.9 * th, -hh, -hh, &format!("B={}", fmt(b)));
    g.dim_h(-hw, -hw + t1, hh + 1.9 * th, hh, hh, &format!("t1={}", fmt(t1)));
    // r1: inside the cavity at the top root fillet.
    let c1x = t1 + r1;
    let c1y = y_in(c1x) - r1 * q;
    let a1 = 135.0_f64.to_radians();
    let from_r1 = p(c1x + r1 * a1.cos(), c1y + r1 * a1.sin());
    let elbow_r1 = Vec2::new(from_r1.x + 1.0 * th, from_r1.y - 2.3 * th);
    g.leader(from_r1, elbow_r1, &format!("r1={}", fmt(r1)));
    // t2: leader to the top flange at mid span, where the thickness is t2 by definition.
    let from_t2 = p(xc, y_in(xc));
    let elbow_t2 = Vec2::new(from_t2.x + 1.5 * th, from_t2.y - 2.2 * th);
    g.leader(from_t2, elbow_t2, &format!("t2={}", fmt(t2)));
    // r2: inside the cavity at the top flange toe fillet.
    let c2x = b - r2;
    let c2y = y_in(c2x) + r2 * q;
    let a2 = -42.5_f64.to_radians();
    let from_r2 = p(c2x + r2 * a2.cos(), c2y + r2 * a2.sin());
    let elbow_r2 = Vec2::new(from_r2.x - 3.0 * th, from_r2.y - 1.8 * th);
    g.leader(from_r2, elbow_r2, &format!("r2={}", fmt(r2)));
}

fn build_channel(g: &mut Draw, res: &SectionResult, c: &ChannelSection, th: f64) {
    let (hw, hh) = (c.b / 2.0, c.h / 2.0);
    let inner = [hh - c.t2, -hh + c.t2];
    match res.view {
        BeamView::Section => {
            channel_section(g, c, th);
            channel_dims(g, c, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, hh, res.length, th, &inner);
            g.dim_v(-hh, hh, -1.9 * th, 0.0, 0.0, &format!("H={}", fmt(c.h)));
        }
        BeamView::Both => {
            channel_section(g, c, th);
            channel_dims(g, c, th);
            section_elevation_box(g, hw + 4.2 * th, hh, res.length, th, &inner);
        }
    }
}

// ---- 평철 (flat bars) -----------------------------------------------------------------------

fn flatbar_section(g: &mut Draw, f: &FlatBarSection, th: f64) {
    let (hw, hh) = (f.b / 2.0, f.t / 2.0);
    g.rect(Layer::Outline, -hw, -hh, hw, hh);
    section_center_cross(g, hw, hh, th);
}

fn flatbar_dims(g: &mut Draw, f: &FlatBarSection, th: f64) {
    let (hw, hh) = (f.b / 2.0, f.t / 2.0);
    g.dim_h(-hw, hw, -hh - 1.9 * th, -hh, -hh, &format!("b={}", fmt(f.b)));
    g.dim_v(-hh, hh, hw + 1.9 * th, hw, hw, &format!("t={}", fmt(f.t)));
}

fn build_flatbar(g: &mut Draw, res: &SectionResult, f: &FlatBarSection, th: f64) {
    let (hw, hh) = (f.b / 2.0, f.t / 2.0);
    match res.view {
        BeamView::Section => {
            flatbar_section(g, f, th);
            flatbar_dims(g, f, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, hh, res.length, th, &[]);
            g.dim_v(-hh, hh, -1.9 * th, 0.0, 0.0, &format!("t={}", fmt(f.t)));
        }
        BeamView::Both => {
            flatbar_section(g, f, th);
            flatbar_dims(g, f, th);
            section_elevation_box(g, hw + 4.2 * th, hh, res.length, th, &[]);
        }
    }
}

// ---- 각관 (hollow structural sections) ------------------------------------------------------

/// Closed rounded-rectangle contour centred on the origin: corner arcs 0→90 (TR), 90→180 (TL),
/// 180→270 (BL), 270→360 (BR); the closing segment is the right wall.
fn rounded_rect_contour(hw: f64, hh: f64, r: f64) -> Vec<Vec2> {
    let r = r.min(hw).min(hh).max(0.0);
    if r <= 1e-9 {
        return vec![Vec2::new(hw, hh), Vec2::new(-hw, hh), Vec2::new(-hw, -hh), Vec2::new(hw, -hh)];
    }
    let mut pts = Vec::new();
    pts.extend(arc_pts(Vec2::new(hw - r, hh - r), r, 0.0, 90.0, 8));
    pts.extend(arc_pts(Vec2::new(-hw + r, hh - r), r, 90.0, 180.0, 8));
    pts.extend(arc_pts(Vec2::new(-hw + r, -hh + r), r, 180.0, 270.0, 8));
    pts.extend(arc_pts(Vec2::new(hw - r, -hh + r), r, 270.0, 360.0, 8));
    pts
}

fn tube_section(g: &mut Draw, t: &TubeSection, th: f64) {
    let (hw, hh) = (t.b / 2.0, t.h / 2.0);
    g.closed(Layer::Outline, &rounded_rect_contour(hw, hh, t.r_out));
    let (ihw, ihh) = (hw - t.t, hh - t.t);
    if ihw > 0.0 && ihh > 0.0 {
        g.closed(Layer::Outline, &rounded_rect_contour(ihw, ihh, t.r_in));
    }
    section_center_cross(g, hw, hh, th);
}

fn tube_dims(g: &mut Draw, t: &TubeSection, th: f64) {
    let (hw, hh) = (t.b / 2.0, t.h / 2.0);
    g.dim_v(-hh, hh, -hw - 1.9 * th, -hw, -hw, &format!("H={}", fmt(t.h)));
    g.dim_h(-hw, hw, -hh - 1.9 * th, -hh, -hh, &format!("B={}", fmt(t.b)));
    // Wall thickness leader from the middle of the top wall.
    let from_t = Vec2::new(0.0, hh - t.t / 2.0);
    let elbow_t = Vec2::new(from_t.x + 2.2 * th, hh + 2.2 * th);
    g.leader(from_t, elbow_t, &format!("t={}", fmt(t.t)));
    // Outer corner radius leader from the top-right corner arc at 45°.
    let a = 45.0_f64.to_radians();
    let from_r = Vec2::new((hw - t.r_out) + t.r_out * a.cos(), (hh - t.r_out) + t.r_out * a.sin());
    let elbow_r = Vec2::new(from_r.x + 2.4 * th, from_r.y + 2.0 * th);
    g.leader(from_r, elbow_r, &format!("R={}", fmt(t.r_out)));
}

fn build_tube(g: &mut Draw, res: &SectionResult, t: &TubeSection, th: f64) {
    let (hw, hh) = (t.b / 2.0, t.h / 2.0);
    let inner = [hh - t.t, -hh + t.t];
    match res.view {
        BeamView::Section => {
            tube_section(g, t, th);
            tube_dims(g, t, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, hh, res.length, th, &inner);
            g.dim_v(-hh, hh, -1.9 * th, 0.0, 0.0, &format!("H={}", fmt(t.h)));
        }
        BeamView::Both => {
            tube_section(g, t, th);
            tube_dims(g, t, th);
            section_elevation_box(g, hw + 4.2 * th, hh, res.length, th, &inner);
        }
    }
}

// ---- 원형 강관 (pipes — 3차 패치) -----------------------------------------------------------------

fn pipe_section(g: &mut Draw, p: &PipeSection, th: f64) {
    let r = p.od / 2.0;
    g.circle(Layer::Outline, Vec2::ZERO, r, 72);
    g.circle(Layer::Outline, Vec2::ZERO, r - p.t, 72);
    section_center_cross(g, r, r, th);
}

fn pipe_dims(g: &mut Draw, p: &PipeSection, th: f64) {
    let r = p.od / 2.0;
    g.dim_h(-r, r, -r - 1.9 * th, -r, -r, &format!("D={}", fmt(p.od)));
    // Wall thickness leader from the middle of the top wall.
    let from_t = Vec2::new(0.0, r - p.t / 2.0);
    let elbow_t = Vec2::new(from_t.x + 2.2 * th, r + 2.2 * th);
    g.leader(from_t, elbow_t, &format!("t={}", fmt(p.t)));
}

fn build_pipe_section(g: &mut Draw, res: &SectionResult, p: &PipeSection, th: f64) {
    let r = p.od / 2.0;
    let inner = [r - p.t, -r + p.t];
    match res.view {
        BeamView::Section => {
            pipe_section(g, p, th);
            pipe_dims(g, p, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, r, res.length, th, &inner);
            g.dim_v(-r, r, -1.9 * th, 0.0, 0.0, &format!("D={}", fmt(p.od)));
        }
        BeamView::Both => {
            pipe_section(g, p, th);
            pipe_dims(g, p, th);
            section_elevation_box(g, r + 4.2 * th, r, res.length, th, &inner);
        }
    }
}

// ---- 환봉·육각봉 (round & hex bars — 3차 패치) --------------------------------------------------

/// Hexagon with across-flats `s`, flats horizontal (vertices at 0°, 60° …), centred on the origin.
fn hexbar_contour(s: f64) -> Vec<Vec2> {
    let r = s / 3.0_f64.sqrt();
    (0..6).map(|i| Vec2::new(r * (i as f64 * 60.0).to_radians().cos(), r * (i as f64 * 60.0).to_radians().sin())).collect()
}

fn roundbar_section(g: &mut Draw, r: &RoundBarSection, th: f64) {
    let half = r.d / 2.0;
    match r.kind {
        RoundBarKind::Round => g.circle(Layer::Outline, Vec2::ZERO, half, 72),
        RoundBarKind::Hex => g.closed(Layer::Outline, &hexbar_contour(r.d)),
    }
    section_center_cross(g, half, half, th);
}

fn roundbar_dims(g: &mut Draw, r: &RoundBarSection, th: f64) {
    let half = r.d / 2.0;
    match r.kind {
        RoundBarKind::Round => g.dim_h(-half, half, -half - 1.9 * th, -half, -half, &format!("Ø{}", fmt(r.d))),
        RoundBarKind::Hex => g.dim_v(-half, half, -half - 1.9 * th, -half, -half, &format!("s={}", fmt(r.d))),
    }
}

fn build_roundbar(g: &mut Draw, res: &SectionResult, r: &RoundBarSection, th: f64) {
    let half = r.d / 2.0;
    match res.view {
        BeamView::Section => {
            roundbar_section(g, r, th);
            roundbar_dims(g, r, th);
        }
        BeamView::Elevation => {
            section_elevation_box(g, 0.0, half, res.length, th, &[]);
            let dim = match r.kind {
                RoundBarKind::Round => format!("Ø{}", fmt(r.d)),
                RoundBarKind::Hex => format!("s={}", fmt(r.d)),
            };
            g.dim_v(-half, half, -1.9 * th, 0.0, 0.0, &dim);
        }
        BeamView::Both => {
            roundbar_section(g, r, th);
            roundbar_dims(g, r, th);
            section_elevation_box(g, half + 4.2 * th, half, res.length, th, &[]);
        }
    }
}
