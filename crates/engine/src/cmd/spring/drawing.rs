//! Geometry of the 1:1 compression-spring drawing: the parametric helical wire silhouette with
//! front/back occlusion, the KS half section (hatched wire cross-sections with the back coils
//! running into them), and all mechanical-engineering dimensions (`L`, `Hs`, `ØD2`, `ØD1`, `ØD`,
//! `d`, `p`). Every curve is emitted in model millimetres so the same data drives both the CAD
//! insertion (`SPRING_OUTLINE`, `SPRING_DIM`, `SPRING_CENTER`, `SPRING_TEXT`) and the dialog
//! preview.

use super::{SpringDrawing, SpringResult, SpringText, SpringView};
use crate::cmd::sheetmetal::{Bounds2, format_number};
use cadcraft_geom::Vec2;

const TAU: f64 = std::f64::consts::TAU;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

/// Estimated text width in mm for left-aligned CAD text of height `h`.
pub(super) fn text_width(text: &str, h: f64) -> f64 {
    text.chars().map(|c| if c.is_ascii() { 0.62 } else { 1.0 }).sum::<f64>() * h
}

/// Shrink a rotated label's text height when it would otherwise run far past its dimension
/// span (keeps the label inside the span where possible without making it unreadable).
fn fit_height(text: &str, h: f64, max_w: f64) -> f64 {
    let w = text_width(text, h);
    if w > max_w && w > 0.0 && max_w > 0.0 { (h * max_w / w).max(h * 0.75) } else { h }
}

/// Bounding box accumulator.
struct Bb {
    min: Vec2,
    max: Vec2,
}

impl Bb {
    fn new() -> Self {
        Bb { min: Vec2::new(f64::INFINITY, f64::INFINITY), max: Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY) }
    }

    fn add(&mut self, p: Vec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    fn add_line(&mut self, line: &[Vec2]) {
        for p in line {
            self.add(*p);
        }
    }

    /// Add the box of a label: `at` is the baseline-left anchor; `rotation` is CCW in radians.
    fn add_text(&mut self, t: &SpringText) {
        let w = text_width(&t.text, t.height);
        let h = t.height;
        if t.rotation.abs() < 1e-9 {
            self.add(t.at);
            self.add(t.at + Vec2::new(w, h));
        } else {
            let dir = Vec2::new(t.rotation.cos(), t.rotation.sin());
            let up = Vec2::new(-t.rotation.sin(), t.rotation.cos());
            for (cx, cy) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
                self.add(t.at + dir * cx + up * cy);
            }
        }
    }

    fn bounds(&self) -> Bounds2 {
        Bounds2 { min: self.min, max: self.max }
    }
}

/// The curves and labels of one drawing, kept apart per CAD layer.
#[derive(Default)]
struct Builder {
    outline: Vec<Vec<Vec2>>,
    dims: Vec<Vec<Vec2>>,
    centerlines: Vec<Vec<Vec2>>,
    labels: Vec<SpringText>,
}

impl Builder {
    fn outline(&mut self, pts: Vec<Vec2>) {
        if pts.len() >= 2 {
            self.outline.push(pts);
        }
    }

    fn dim(&mut self, pts: Vec<Vec2>) {
        if pts.len() >= 2 {
            self.dims.push(pts);
        }
    }

    fn center(&mut self, pts: Vec<Vec2>) {
        if pts.len() >= 2 {
            self.centerlines.push(pts);
        }
    }

    fn label(&mut self, at: Vec2, text: impl Into<String>, height: f64, rotation: f64) {
        self.labels.push(SpringText { at, text: text.into(), height, rotation });
    }
}

// ---------------------------------------------------------------------------------------------
// Projected helix
// ---------------------------------------------------------------------------------------------

/// One sample of the projected helix centreline.
#[derive(Clone, Copy)]
struct CoilPoint {
    /// Projected centreline point (x across the spring, y along its axis).
    c: Vec2,
    /// Unit normal of the projected curve (the tangent rotated 90° counter-clockwise).
    n: Vec2,
}

/// Where the helix crosses the view plane (the plane through the axis): x = -R or x = +R.
#[derive(Clone, Copy)]
struct Crossing {
    /// Turn parameter (0..=Nt).
    t: f64,
    /// Height of the wire centre on the axis.
    y: f64,
    /// On the left silhouette (x = -R).
    left: bool,
}

/// The projected helix: sampled centreline, the two offset (wire surface) boundary curves and
/// the plane crossings used for dimensioning and for the half section.
struct Helix {
    points: Vec<CoilPoint>,
    /// Sample index ranges `(start, end, front)` of each half-turn (both ends inclusive).
    half_turns: Vec<(usize, usize, bool)>,
    crossings: Vec<Crossing>,
    r: f64,
}

impl Helix {
    fn build(res: &SpringResult) -> Helix {
        let d = res.d;
        let r = d / 2.0;
        let r_mean = res.d_mean / 2.0;
        let l = res.free_length;
        let nt = res.n_total;
        let na = res.n_active;
        let nd = ((nt - na) / 2.0).max(0.0);
        // Ground ends are cut flat at y = 0 and y = L (the wire centre reaches both planes);
        // round, unground ends keep the whole wire inside [0, L].
        let y0 = if res.ground_ends { 0.0 } else { r };
        let p_dead = d;
        let p_active = if res.ground_ends {
            res.pitch
        } else {
            let pa = (l - 2.0 * r - (nt - na) * p_dead) / na;
            if pa.is_finite() && pa > 0.0 { pa } else { res.pitch }
        };
        let y_at = |t: f64| -> f64 {
            let t = t.clamp(0.0, nt);
            if t <= nd {
                y0 + t * p_dead
            } else if t <= nt - nd {
                y0 + nd * p_dead + (t - nd) * p_active
            } else {
                y0 + nd * p_dead + na * p_active + (t - (nt - nd)) * p_dead
            }
        };
        let pitch_at = |t: f64| -> f64 { if t < nd || t > nt - nd { p_dead } else { p_active } };

        let half_count = (nt * 2.0).ceil().max(1.0) as usize;
        let m = (4000 / half_count).clamp(12, 48);
        let mut points: Vec<CoilPoint> = Vec::new();
        let mut half_turns: Vec<(usize, usize, bool)> = Vec::new();
        let mut h = 0usize;
        while 0.5 * (h as f64) < nt - 1e-12 {
            let t0 = 0.5 * h as f64;
            let t1 = (t0 + 0.5).min(nt);
            let start = points.len();
            for i in 0..=m {
                let u = i as f64 / m as f64;
                // Denser sampling around the silhouette turns (u = 0 and 1) so the round wire
                // bend is drawn smoothly.
                let s = u - 0.6 * (TAU * u).sin() / TAU;
                let t = t0 + (t1 - t0) * s;
                let theta = TAU * t;
                let x = -r_mean * theta.cos();
                let y = y_at(t);
                // d(x, y)/d(theta): the projected tangent of the right-hand helix.
                let dx = r_mean * theta.sin();
                let dy = pitch_at(t) / TAU;
                let len = dx.hypot(dy);
                let n = if len > 1e-12 { Vec2::new(-dy / len, dx / len) } else { Vec2::new(-1.0, 0.0) };
                points.push(CoilPoint { c: Vec2::new(x, y), n });
            }
            half_turns.push((start, points.len() - 1, h.is_multiple_of(2)));
            h += 1;
        }

        let mut crossings: Vec<Crossing> = Vec::new();
        let k_max = (2.0 * nt + 1e-9).floor() as usize;
        for k in 0..=k_max {
            let t = 0.5 * k as f64;
            if t > nt + 1e-9 {
                break;
            }
            crossings.push(Crossing { t, y: y_at(t), left: k % 2 == 0 });
        }

        Helix { points, half_turns, crossings, r }
    }

    /// The two wire-surface boundary curves of half-turn `h` (offset +r and -r along the normal).
    fn edges(&self, h: usize) -> (Vec<Vec2>, Vec<Vec2>) {
        let (a, b, _) = self.half_turns[h];
        let mut ea = Vec::with_capacity(b - a + 1);
        let mut eb = Vec::with_capacity(b - a + 1);
        for p in &self.points[a..=b] {
            ea.push(p.c + p.n * self.r);
            eb.push(p.c - p.n * self.r);
        }
        (ea, eb)
    }

    /// The front-half centreline curves, ordered by height, used to hide back coils behind them.
    fn front_curves(&self) -> Vec<FrontCurve> {
        self.half_turns
            .iter()
            .filter(|(_, _, front)| *front)
            .map(|&(a, b, _)| {
                let pts: Vec<Vec2> = self.points[a..=b].iter().map(|p| p.c).collect();
                FrontCurve { y_min: pts[0].y.min(pts[pts.len() - 1].y), y_max: pts[0].y.max(pts[pts.len() - 1].y), pts }
            })
            .collect()
    }
}

/// A front half-turn centreline (y increases monotonically along its points).
struct FrontCurve {
    y_min: f64,
    y_max: f64,
    pts: Vec<Vec2>,
}

/// Distance from `p` to the polyline `fc` (only the segments around the height band `p.y ± r`
/// can be nearer than `r`).
fn dist_to_curve(fc: &FrontCurve, p: Vec2, r: f64) -> f64 {
    let pts = &fc.pts;
    let n = pts.len();
    if n == 0 {
        return f64::INFINITY;
    }
    if n == 1 {
        return pts[0].dist(p);
    }
    let y_lo = p.y - r;
    let mut lo = 0usize;
    let mut hi = n;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if pts[mid].y < y_lo { lo = mid + 1 } else { hi = mid }
    }
    let start = lo.saturating_sub(2);
    let y_hi = p.y + r;
    let mut best = pts[start].dist(p);
    let mut i = start;
    while i + 1 < n {
        best = best.min(dist_point_segment(p, pts[i], pts[i + 1]));
        if pts[i].y > y_hi && pts[i + 1].y > y_hi {
            break;
        }
        i += 1;
    }
    best.min(pts[i.min(n - 1)].dist(p))
}

/// Is `p` covered by the ribbon of one of the front coils (tube of radius `r` around the front
/// half-turn centrelines)?
fn hidden_by_front(front: &[FrontCurve], p: Vec2, r: f64) -> bool {
    if front.is_empty() {
        return false;
    }
    let mut lo = 0usize;
    let mut hi = front.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if front[mid].y_max < p.y - r { lo = mid + 1 } else { hi = mid }
    }
    let mut i = lo;
    while i < front.len() && front[i].y_min <= p.y + r {
        if dist_to_curve(&front[i], p, r) <= r + 1e-9 {
            return true;
        }
        i += 1;
    }
    false
}

fn dist_point_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = b - a;
    let len2 = ab.len2();
    if len2 <= 1e-24 {
        return p.dist(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.dist(a + ab * t)
}

// ---------------------------------------------------------------------------------------------
// Clipping and visibility
// ---------------------------------------------------------------------------------------------

/// Liang–Barsky segment clip against the axis-aligned box `[min, max]`.
fn clip_segment(a: Vec2, b: Vec2, min: Vec2, max: Vec2) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let p = [-d.x, d.x, -d.y, d.y];
    let q = [a.x - min.x, max.x - a.x, a.y - min.y, max.y - a.y];
    for i in 0..4 {
        if p[i].abs() < 1e-15 {
            if q[i] < 0.0 {
                return None;
            }
        } else {
            let ratio = q[i] / p[i];
            if p[i] < 0.0 {
                if ratio > t1 {
                    return None;
                }
                if ratio > t0 {
                    t0 = ratio;
                }
            } else {
                if ratio < t0 {
                    return None;
                }
                if ratio < t1 {
                    t1 = ratio;
                }
            }
        }
    }
    Some((a + d * t0, a + d * t1))
}

/// Clip a polyline to the box, returning its inside runs.
fn clip_polyline(pts: &[Vec2], min: Vec2, max: Vec2) -> Vec<Vec<Vec2>> {
    let mut runs: Vec<Vec<Vec2>> = Vec::new();
    let mut cur: Vec<Vec2> = Vec::new();
    for w in pts.windows(2) {
        if let Some((a, b)) = clip_segment(w[0], w[1], min, max) {
            if let Some(&last) = cur.last()
                && last.dist(a) > 1e-9
            {
                if cur.len() >= 2 {
                    runs.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
            }
            if cur.is_empty() {
                cur.push(a);
            }
            cur.push(b);
        } else if cur.len() >= 2 {
            runs.push(std::mem::take(&mut cur));
        } else {
            cur.clear();
        }
    }
    if cur.len() >= 2 {
        runs.push(cur);
    }
    runs
}

/// Split a polyline into the runs where `hidden` is false, bisecting the transitions so the
/// occlusion cuts land right on the covering coil's edge.
fn visible_runs(pts: &[Vec2], hidden: &dyn Fn(Vec2) -> bool) -> Vec<Vec<Vec2>> {
    let mut runs: Vec<Vec<Vec2>> = Vec::new();
    if pts.len() < 2 {
        return runs;
    }
    let mut cur: Vec<Vec2> = Vec::new();
    let mut prev = pts[0];
    let mut prev_hidden = hidden(prev);
    if !prev_hidden {
        cur.push(prev);
    }
    for &q in &pts[1..] {
        let q_hidden = hidden(q);
        if !q_hidden {
            if prev_hidden {
                // hidden → visible: start the run at the cut point.
                let (mut a, mut b) = (0.0_f64, 1.0_f64);
                for _ in 0..16 {
                    let m = 0.5 * (a + b);
                    if hidden(prev + (q - prev) * m) { a = m } else { b = m }
                }
                cur.clear();
                cur.push(prev + (q - prev) * ((a + b) * 0.5));
            }
            cur.push(q);
        } else if !prev_hidden {
            // visible → hidden: close the run at the cut point.
            let (mut a, mut b) = (0.0_f64, 1.0_f64);
            for _ in 0..16 {
                let m = 0.5 * (a + b);
                if hidden(prev + (q - prev) * m) { b = m } else { a = m }
            }
            cur.push(prev + (q - prev) * ((a + b) * 0.5));
            if cur.len() >= 2 {
                runs.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
        prev = q;
        prev_hidden = q_hidden;
    }
    if cur.len() >= 2 {
        runs.push(cur);
    }
    runs
}

// ---------------------------------------------------------------------------------------------
// Section hatch
// ---------------------------------------------------------------------------------------------

/// 45° section hatch inside a circle of radius `r` centred on `c`, clipped to the ground planes.
fn hatch_circle(b: &mut Builder, c: Vec2, r: f64, ymin: f64, ymax: f64, text_h: f64) {
    let step = (r * 0.42).max(text_h * 0.22);
    if step <= 0.0 || r <= 0.0 {
        return;
    }
    let dir = Vec2::new(std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2);
    let nrm = Vec2::new(-dir.y, dir.x);
    let margin = r * 0.14;
    let mut k = 0i32;
    loop {
        let off = match k {
            0 => 0.0,
            n => {
                let m = ((n + 1) / 2) as f64 * step;
                if n % 2 == 1 { m } else { -m }
            }
        };
        if off.abs() >= r {
            break;
        }
        let span = r * r - off * off;
        if span > 0.0 {
            let half_len = span.sqrt() - margin;
            if half_len > 0.0 {
                let mid = c + nrm * off;
                if let Some((p0, p1)) = clip_segment(mid - dir * half_len, mid + dir * half_len, Vec2::new(-1e9, ymin), Vec2::new(1e9, ymax))
                    && p0.dist(p1) > 1e-9
                {
                    b.dim(vec![p0, p1]);
                }
            }
        }
        k += 1;
    }
}

// ---------------------------------------------------------------------------------------------
// Dimension helpers
// ---------------------------------------------------------------------------------------------

/// Shared sizes of the dimension lines, arrows and labels (all proportional to the text height).
struct DimStyle {
    /// Text height (mm).
    h: f64,
    /// Arrowhead length.
    al: f64,
    /// Arrowhead half-width.
    aw: f64,
    /// Gap between the spring and its extension lines.
    gap: f64,
    /// Extension line overhang beyond the dimension line.
    over: f64,
    /// Gap between a dimension line and its text.
    pad: f64,
}

impl DimStyle {
    fn new(h: f64) -> Self {
        DimStyle { h, al: h * 1.15, aw: h * 0.28, gap: h * 0.4, over: h * 0.7, pad: h * 0.35 }
    }

    /// Closed triangular arrowhead with its tip at `tip`; `back` is the unit vector from the tip
    /// along the dimension line toward the middle of the dimension.
    fn arrow(&self, b: &mut Builder, tip: Vec2, back: Vec2) {
        let perp = Vec2::new(-back.y, back.x);
        let base = tip + back * self.al;
        b.dim(vec![tip, base + perp * self.aw, base - perp * self.aw, tip]);
    }

    /// Horizontal dimension line between `x1` and `x2` at height `y`, with the text above it.
    fn hdim(&self, b: &mut Builder, x1: f64, x2: f64, y: f64, text: &str) {
        let (lo, hi) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
        b.dim(vec![Vec2::new(lo, y), Vec2::new(hi, y)]);
        if hi - lo >= 2.6 * self.al {
            self.arrow(b, Vec2::new(lo, y), Vec2::new(1.0, 0.0));
            self.arrow(b, Vec2::new(hi, y), Vec2::new(-1.0, 0.0));
        } else {
            let stub = self.al * 1.5;
            b.dim(vec![Vec2::new(lo - stub, y), Vec2::new(lo, y)]);
            b.dim(vec![Vec2::new(hi, y), Vec2::new(hi + stub, y)]);
            self.arrow(b, Vec2::new(lo, y), Vec2::new(-1.0, 0.0));
            self.arrow(b, Vec2::new(hi, y), Vec2::new(1.0, 0.0));
        }
        let w = text_width(text, self.h);
        b.label(Vec2::new((lo + hi) / 2.0 - w / 2.0, y + self.pad), text, self.h, 0.0);
    }

    /// Vertical dimension line at `x` between `y1` and `y2`, with the label rotated 90° CCW
    /// (`on_left`: the label sits left of the line, reading bottom to top).
    fn vdim(&self, b: &mut Builder, x: f64, y1: f64, y2: f64, text: &str, on_left: bool) {
        let (lo, hi) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
        b.dim(vec![Vec2::new(x, lo), Vec2::new(x, hi)]);
        if hi - lo >= 2.6 * self.al {
            self.arrow(b, Vec2::new(x, lo), Vec2::new(0.0, 1.0));
            self.arrow(b, Vec2::new(x, hi), Vec2::new(0.0, -1.0));
        } else {
            let stub = self.al * 1.5;
            b.dim(vec![Vec2::new(x, lo - stub), Vec2::new(x, lo)]);
            b.dim(vec![Vec2::new(x, hi), Vec2::new(x, hi + stub)]);
            self.arrow(b, Vec2::new(x, lo), Vec2::new(0.0, -1.0));
            self.arrow(b, Vec2::new(x, hi), Vec2::new(0.0, 1.0));
        }
        let h_lbl = fit_height(text, self.h, (hi - lo) * 0.95);
        let w = text_width(text, h_lbl);
        let y_at = (lo + hi) / 2.0 - w / 2.0;
        let x_at = if on_left { x - self.pad } else { x + self.pad + h_lbl };
        b.label(Vec2::new(x_at, y_at), text, h_lbl, HALF_PI);
    }
}

// ---------------------------------------------------------------------------------------------
// The drawing
// ---------------------------------------------------------------------------------------------

/// Everything the coil and dimension builders need about one spring.
struct Ctx<'a> {
    res: &'a SpringResult,
    helix: &'a Helix,
    front: &'a [FrontCurve],
    r: f64,
    r_mean: f64,
    half: f64,
    ymin: f64,
    ymax: f64,
}

impl Ctx<'_> {
    /// Visible runs of one wire boundary curve, clipped to `[xmin, xmax]` and the spring height.
    fn edge_runs(&self, edge: Vec<Vec2>, front_half: bool, xmin: f64, xmax: f64) -> Vec<Vec<Vec2>> {
        let runs = if front_half { vec![edge] } else { visible_runs(&edge, &|p| hidden_by_front(self.front, p, self.r)) };
        let min = Vec2::new(xmin, self.ymin);
        let max = Vec2::new(xmax, self.ymax);
        let mut out = Vec::new();
        for run in runs {
            out.extend(clip_polyline(&run, min, max));
        }
        out
    }
}

/// Draw the coil silhouette (or the half section) and return the left wire-section circles.
fn draw_coils(b: &mut Builder, ctx: &Ctx, text_h: f64) -> Vec<Vec2> {
    let wide = 4.0 * ctx.half + 2.0;
    let mut left_circles = Vec::new();
    match ctx.res.view_mode {
        SpringView::Side => {
            for h in 0..ctx.helix.half_turns.len() {
                let (ea, eb) = ctx.helix.edges(h);
                let front_half = ctx.helix.half_turns[h].2;
                for e in [ea, eb] {
                    for c in ctx.edge_runs(e, front_half, -wide, wide) {
                        b.outline(c);
                    }
                }
            }
        }
        SpringView::HalfSection => {
            // Right half: the external side view of the coils.
            for h in 0..ctx.helix.half_turns.len() {
                let (ea, eb) = ctx.helix.edges(h);
                let front_half = ctx.helix.half_turns[h].2;
                for e in [ea, eb] {
                    for c in ctx.edge_runs(e, front_half, 0.0, wide) {
                        b.outline(c);
                    }
                }
            }
            // Left half: the section through the axial plane. The cutting plane crosses the wire
            // at every left crossing (x = -R): hatched wire cross-section circles, with the back
            // coils running into them.
            left_circles = ctx.helix.crossings.iter().filter(|c| c.left).map(|c| Vec2::new(-ctx.r_mean, c.y)).collect();
            let r = ctx.r;
            for h in (1..ctx.helix.half_turns.len()).step_by(2) {
                let (ea, eb) = ctx.helix.edges(h);
                let inside = |p: Vec2| left_circles.iter().any(|c| p.dist(*c) < r - 1e-9);
                for e in [ea, eb] {
                    let runs = visible_runs(&e, &inside);
                    for run in runs {
                        for c in clip_polyline(&run, Vec2::new(-wide, ctx.ymin), Vec2::new(0.0, ctx.ymax)) {
                            b.outline(c);
                        }
                    }
                }
            }
            for &c in &left_circles {
                draw_section_circle(b, c, r, ctx.ymin, ctx.ymax, text_h);
            }
        }
    }
    left_circles
}

/// One wire cross-section circle with its 45° hatch, clipped to the ground planes.
fn draw_section_circle(b: &mut Builder, c: Vec2, r: f64, ymin: f64, ymax: f64, text_h: f64) {
    let mut circle = Vec::with_capacity(49);
    for i in 0..=48 {
        let a = TAU * i as f64 / 48.0;
        circle.push(c + Vec2::new(r * a.cos(), r * a.sin()));
    }
    for run in clip_polyline(&circle, Vec2::new(-1e9, ymin), Vec2::new(1e9, ymax)) {
        b.outline(run);
    }
    hatch_circle(b, c, r, ymin, ymax, text_h);
}

/// Flat ground faces (or the round wire end faces) at the two ends of the helix.
fn draw_ends(b: &mut Builder, res: &SpringResult, helix: &Helix, r: f64, half: f64) {
    if res.ground_ends {
        b.outline(vec![Vec2::new(-half, 0.0), Vec2::new(half, 0.0)]);
        b.outline(vec![Vec2::new(-half, res.free_length), Vec2::new(half, res.free_length)]);
    } else if let (Some(p0), Some(pn)) = (helix.points.first(), helix.points.last()) {
        b.outline(vec![p0.c + p0.n * r, p0.c - p0.n * r]);
        b.outline(vec![pn.c + pn.n * r, pn.c - pn.n * r]);
    }
}

/// Two adjacent right-hand turn crossings in the active zone for the pitch dimension; the
/// preferred pair sits above the Hs dimension so its extension lines stay clear of it.
fn pitch_pair(ctx: &Ctx, hs: f64, pad: f64) -> Option<(f64, f64)> {
    let nt = ctx.res.n_total;
    let nd = ((nt - ctx.res.n_active) / 2.0).max(0.0);
    let right: Vec<f64> = ctx.helix.crossings.iter().filter(|c| !c.left).map(|c| c.y).collect();
    let active: Vec<f64> = ctx.helix.crossings.iter().filter(|c| !c.left && c.t >= nd - 1e-9 && c.t <= nt - nd + 1e-9).map(|c| c.y).collect();
    let pairs = |ys: &[f64]| -> Vec<(f64, f64)> { ys.windows(2).filter(|w| w[1] > w[0] + 1e-9).map(|w| (w[0], w[1])).collect() };
    let active_pairs = pairs(&active);
    active_pairs
        .iter()
        .rev()
        .find(|(ya, _)| *ya > hs + pad)
        .copied()
        .or_else(|| active_pairs.last().copied())
        .or_else(|| pairs(&right).into_iter().next_back())
}

/// The linear dimension lines around the spring: L (left), ØD2 (top), ØD1 and ØD (bottom),
/// Hs with its thin reference height line (right) and p (right). Returns the chosen pitch pair.
fn draw_linear_dims(b: &mut Builder, ctx: &Ctx, ds: &DimStyle) -> Option<(f64, f64)> {
    let res = ctx.res;
    let r_mean = ctx.r_mean;
    let half = ctx.half;
    let l = res.free_length;
    let hs = res.solid_height;
    let d1 = res.d_inner;
    let d2 = res.d_outer;
    let h = ds.h;
    let gap = ds.gap;
    let over = ds.over;
    let pad = ds.pad;

    // L (free length) on the left.
    let x_l = -half - (h + 2.0 * gap);
    b.dim(vec![Vec2::new(-half - gap, 0.0), Vec2::new(x_l - over, 0.0)]);
    b.dim(vec![Vec2::new(-half - gap, l), Vec2::new(x_l - over, l)]);
    ds.vdim(b, x_l, 0.0, l, &format!("L={}", format_number(l)), true);

    // ØD2 (outer diameter) across the top.
    let y_t = l + h + 2.0 * gap;
    b.dim(vec![Vec2::new(-half, l + gap), Vec2::new(-half, y_t + over)]);
    b.dim(vec![Vec2::new(half, l + gap), Vec2::new(half, y_t + over)]);
    ds.hdim(b, -half, half, y_t, &format!("ØD2={}", format_number(d2)));

    // ØD1 (inner diameter) and ØD (mean diameter) stacked below.
    let y_d1 = -(gap + pad + h);
    let y_dm = y_d1 - (2.0 * pad + h);
    b.dim(vec![Vec2::new(-d1 / 2.0, -gap), Vec2::new(-d1 / 2.0, y_d1 - over)]);
    b.dim(vec![Vec2::new(d1 / 2.0, -gap), Vec2::new(d1 / 2.0, y_d1 - over)]);
    ds.hdim(b, -d1 / 2.0, d1 / 2.0, y_d1, &format!("ØD1={}", format_number(d1)));
    b.dim(vec![Vec2::new(-r_mean, -gap), Vec2::new(-r_mean, y_dm - over)]);
    b.dim(vec![Vec2::new(r_mean, -gap), Vec2::new(r_mean, y_dm - over)]);
    ds.hdim(b, -r_mean, r_mean, y_dm, &format!("ØD={}", format_number(res.d_mean)));

    // Hs (solid height) on the right, carried across by its thin reference height line.
    let x_h = half + (h + 2.0 * gap);
    b.dim(vec![Vec2::new(half + gap, 0.0), Vec2::new(x_h + over, 0.0)]);
    let hs_ref_from = if res.view_mode == SpringView::HalfSection { 0.0 } else { -half };
    b.dim(vec![Vec2::new(hs_ref_from, hs), Vec2::new(x_h + over, hs)]);
    ds.vdim(b, x_h, 0.0, hs, &format!("Hs={}", format_number(hs)), true);
    if res.ground_ends {
        // Ground value shown alongside the conservative Hs, below the right-hand dimension.
        b.label(Vec2::new(x_h, y_d1 - gap), format!("연마 Nt·d={}", format_number(res.solid_height_ground)), h * 0.9, 0.0);
    }

    // p (pitch) between two adjacent active coils on the right.
    let pair = pitch_pair(ctx, hs, pad);
    if let Some((ya, yb)) = pair {
        let x_p = x_h + 1.8 * h;
        b.dim(vec![Vec2::new(half + gap, ya), Vec2::new(x_p + over, ya)]);
        b.dim(vec![Vec2::new(half + gap, yb), Vec2::new(x_p + over, yb)]);
        ds.vdim(b, x_p, ya, yb, &format!("p={}", format_number(res.pitch)), false);
    }
    pair
}

/// The wire diameter `d` leader: points at the outer silhouette of a right-hand turn in the
/// side view, or at a hatched wire cross-section circle in the half section.
fn draw_wire_leader(b: &mut Builder, ctx: &Ctx, left_circles: &[Vec2], ds: &DimStyle, pair: Option<(f64, f64)>) {
    let res = ctx.res;
    let d = res.d;
    let r = ctx.r;
    let half = ctx.half;
    let l = res.free_length;
    let hs = res.solid_height;
    let h = ds.h;
    let pad = ds.pad;
    let d_text = format!("d={}", format_number(d));
    let shoulder_len = text_width(&d_text, h) + h * 0.6;
    match res.view_mode {
        SpringView::Side => {
            let right: Vec<f64> = ctx.helix.crossings.iter().filter(|c| !c.left).map(|c| c.y).collect();
            let pick = |min_y: f64, below: f64| {
                right.iter().copied().filter(|y| *y > min_y && *y < below).min_by(|a, b| (a - l * 0.5).abs().total_cmp(&(b - l * 0.5).abs()))
            };
            let below = pair.map(|(ya, _)| ya - 1.6 * h).unwrap_or(f64::INFINITY);
            let y = pick(hs + 1.5 * h, below)
                .or_else(|| pick(hs + h, f64::INFINITY))
                .or_else(|| pick(f64::NEG_INFINITY, f64::INFINITY))
                .unwrap_or(l * 0.5);
            let dir = Vec2::new(1.0, -1.0).normalized();
            let tip = Vec2::new(half, y);
            let elbow = tip + dir * (h * 2.4);
            b.dim(vec![tip, elbow]);
            b.dim(vec![elbow, elbow + Vec2::new(shoulder_len, 0.0)]);
            ds.arrow(b, tip, -dir);
            b.label(Vec2::new(elbow.x, elbow.y + pad), d_text, h, 0.0);
        }
        SpringView::HalfSection => {
            let dir = Vec2::new(-1.0, -1.0).normalized();
            let c =
                left_circles.iter().copied().filter(|c| c.y >= d - 1e-9).min_by(|a, b| a.y.total_cmp(&b.y)).or_else(|| left_circles.first().copied());
            let tip = match c {
                Some(c) => c + dir * r,
                None => Vec2::new(-half, 0.0),
            };
            let elbow = tip + dir * (h * 2.4);
            let shoulder_end = elbow + Vec2::new(-shoulder_len, 0.0);
            b.dim(vec![tip, elbow]);
            b.dim(vec![elbow, shoulder_end]);
            ds.arrow(b, tip, -dir);
            b.label(Vec2::new(shoulder_end.x, elbow.y + pad), d_text, h, 0.0);
        }
    }
}

/// The summary table text block to the right of the drawing.
fn build_table(res: &SpringResult, x0: f64, y_top: f64, text_h: f64, title_h: f64) -> Vec<SpringText> {
    let d = res.d;
    let d2 = res.d_outer;
    let d1 = res.d_inner;
    let l = res.free_length;
    let hs = res.solid_height;
    let nt = res.n_total;
    let mut table: Vec<SpringText> = Vec::new();
    let mut y = y_top;
    let mut line = |text: String, h: f64| {
        table.push(SpringText { at: Vec2::new(x0, y), text, height: h, rotation: 0.0 });
        y -= h * 1.7;
    };
    line("압축코일스프링 설계 (KS B 2402 / Wahl)".into(), title_h);
    line(
        format!("재질: {}  G={} GPa ({} kgf/mm²)", res.material_label, format_number(res.g_mpa / 1000.0), format_number(res.g_mpa / super::KGF_TO_N)),
        text_h,
    );
    line(
        format!("선경 d={}  외경 D2={}  평균 D={}  내경 D1={}", format_number(d), format_number(d2), format_number(res.d_mean), format_number(d1)),
        text_h,
    );
    line(format!("유효권수 Na={}  총권수 Nt={}  자유장 L={}", format_number(res.n_active), format_number(nt), format_number(l)), text_h);
    line(
        format!(
            "밀착장 Hs={} (보수적 (Nt+1)·d; 연마 Nt·d={})  피치 p={} (L/Na={})",
            format_number(hs),
            format_number(res.solid_height_ground),
            format_number(res.pitch),
            format_number(res.pitch_simple)
        ),
        text_h,
    );
    line(format!("스프링 지수 C={}  Wahl K={}  L/D={}", format_number(res.index), format_number(res.wahl_k), format_number(res.slenderness)), text_h);
    line(format!("스프링상수 k={} N/mm ({} kgf/mm)", format_number(res.rate_n_mm), format_number(res.rate_kgf_mm)), text_h);
    line(
        format!(
            "σb={} MPa ({} kgf/mm²)  τ_allow={} MPa ({} σb)",
            format_number(res.sigma_b_mpa),
            format_number(res.sigma_b_mpa / super::KGF_TO_N),
            format_number(res.tau_allow_mpa),
            format_number(res.stress_ratio)
        ),
        text_h,
    );
    line("---- 하중 단계 (±5%) ----".into(), text_h);
    for st in &res.stages {
        line(
            format!(
                "{}차: B={} δ={} P={} N ({} kgf) τ={} MPa {}",
                st.index,
                format_number(st.length),
                format_number(st.deflection),
                format_number(st.load_n),
                format_number(st.load_kgf),
                format_number(st.shear_mpa),
                st.verdict.label()
            ),
            text_h,
        );
    }
    line(
        format!(
            "밀착: Hs={} δ={} P={} N  τ_solid={} MPa {}",
            format_number(hs),
            format_number(res.solid_deflection),
            format_number(res.solid_load_n),
            format_number(res.tau_solid_mpa),
            res.checks.iter().find(|c| c.id == "solid").map_or("OK", |c| c.verdict.label())
        ),
        text_h,
    );
    line(format!("종합 판정: {}", res.verdict.label()), title_h * 0.9);
    table
}

/// Build the 1:1 spring drawing (side view or KS half section) with all dimensions and the
/// summary table to the right.
pub(super) fn build_drawing(res: &SpringResult) -> SpringDrawing {
    let d = res.d;
    let r = d / 2.0;
    let d2 = res.d_outer;
    let half = d2 / 2.0;
    let l = res.free_length;
    let scale_ref = l.max(d2).max(1.0);
    let text_h = (0.03 * scale_ref).clamp(1.4, 4.5);
    let title_h = text_h * 1.3;
    let ds = DimStyle::new(text_h);
    let ext = (0.08 * l).clamp(2.5, 8.0);

    let helix = Helix::build(res);
    let front = helix.front_curves();
    let ctx = Ctx {
        res,
        helix: &helix,
        front: &front,
        r,
        r_mean: res.d_mean / 2.0,
        half,
        ymin: if res.ground_ends { 0.0 } else { -1e9 },
        ymax: if res.ground_ends { l } else { 1e9 },
    };
    let mut b = Builder::default();
    let left_circles = draw_coils(&mut b, &ctx, text_h);
    draw_ends(&mut b, res, &helix, r, half);
    b.center(vec![Vec2::new(0.0, -ext), Vec2::new(0.0, l + ext)]);
    if res.view_mode == SpringView::HalfSection {
        for &c in &left_circles {
            let over_c = text_h * 0.7;
            b.center(vec![Vec2::new(c.x - r - over_c, c.y), Vec2::new(c.x + r + over_c, c.y)]);
        }
    }
    let pair = draw_linear_dims(&mut b, &ctx, &ds);
    draw_wire_leader(&mut b, &ctx, &left_circles, &ds, pair);

    let mut pb = Bb::new();
    for line in b.outline.iter().chain(b.dims.iter()).chain(b.centerlines.iter()) {
        pb.add_line(line);
    }
    for t in &b.labels {
        pb.add_text(t);
    }
    let preview_bounds = pb.bounds();
    let table = build_table(res, preview_bounds.max.x + text_h * 2.0, l, text_h, title_h);

    let mut bb = Bb::new();
    for line in b.outline.iter().chain(b.dims.iter()).chain(b.centerlines.iter()) {
        bb.add_line(line);
    }
    for t in b.labels.iter().chain(table.iter()) {
        bb.add_text(t);
    }
    SpringDrawing { outline: b.outline, dims: b.dims, centerlines: b.centerlines, labels: b.labels, table, bounds: bb.bounds(), preview_bounds }
}
