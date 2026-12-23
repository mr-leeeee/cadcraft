//! Finished-part dimension schematics for the nine sheet metal shapes.
//!
//! Each builder is pure data: vector strokes and dimension spans in sketch millimetres (y up),
//! plus the text of every dimension label (`H1 = 300`, `h1 = 100`, …). The dialog's preview
//! painter fits these primitives into the preview rectangle, draws the dimension lines and
//! arrowheads in screen space and places the labels with their live, current values.
//!
//! The builders never fail: non-finite, zero, negative or extreme inputs are clamped to a
//! drawable range for the geometry while the labels still show the value the user typed.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use cadcraft_engine::cmd::sheetmetal::{Shape, format_number};
use cadcraft_geom::Vec2;
use egui::Align2;

use super::State;

/// Pixel gap between a feature and its dimension line, and the second (chained) gap.
pub(super) const DIM_GAP: f32 = 20.0;
pub(super) const DIM_FAR: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkLine {
    /// Visible part outline.
    Outline,
    /// Lighter visible edge (triangulation / division line, envelope).
    Thin,
    /// Centre line (dashed, red).
    Center,
    /// Angle dimension arc.
    Dim,
}

#[derive(Clone, Debug)]
pub(crate) struct SkPath {
    pub pts: Vec<Vec2>,
    pub closed: bool,
    pub kind: SkLine,
}

/// One dimension: `a`–`b` is the span of the part it measures (sketch coordinates, mm); the
/// dimension line sits `offset` screen pixels from it, perpendicular (positive = to the left
/// of `a → b` as seen on screen). `ext` optionally names the geometry points where the two
/// extension lines start (when the dimension line is drawn apart from the measured feature,
/// e.g. a nested opening dimension with extension lines crossing the outer outline).
#[derive(Clone, Debug)]
pub(crate) struct SketchDim {
    pub a: Vec2,
    pub b: Vec2,
    pub offset: f32,
    pub text: String,
    pub ext: Option<(Vec2, Vec2)>,
}

/// A free text label (no dimension line) such as the elbow angle, the piece count or the
/// divisions of the divided screw. `dx`/`dy` are screen pixel offsets from the anchor.
#[derive(Clone, Debug)]
pub(crate) struct SketchLabel {
    pub at: Vec2,
    pub dx: f32,
    pub dy: f32,
    pub align: Align2,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sketch {
    pub paths: Vec<SkPath>,
    pub dims: Vec<SketchDim>,
    pub labels: Vec<SketchLabel>,
    /// Corner notes (the plate thickness), drawn top-left inside the preview.
    pub notes: Vec<String>,
}

impl Sketch {
    fn line(&mut self, a: Vec2, b: Vec2, kind: SkLine) {
        self.paths.push(SkPath { pts: vec![a, b], closed: false, kind });
    }

    fn path(&mut self, pts: Vec<Vec2>, closed: bool, kind: SkLine) {
        self.paths.push(SkPath { pts, closed, kind });
    }

    fn arc(&mut self, c: Vec2, r: f64, a0: f64, a1: f64, kind: SkLine) {
        if !(r.is_finite() && r > 0.0 && a0.is_finite() && a1.is_finite()) {
            return;
        }
        let steps = (((a1 - a0).abs() * r * 0.6).ceil() as usize).clamp(12, 96);
        let pts = (0..=steps).map(|i| Vec2::polar(c, r, a0 + (a1 - a0) * i as f64 / steps as f64)).collect();
        self.path(pts, false, kind);
    }

    fn circle(&mut self, c: Vec2, r: f64, kind: SkLine) {
        if !(r.is_finite() && r > 0.0) {
            return;
        }
        let steps = 72;
        let pts = (0..steps).map(|i| Vec2::polar(c, r, TAU * i as f64 / steps as f64)).collect();
        self.path(pts, true, kind);
    }

    fn dim(&mut self, a: Vec2, b: Vec2, offset: f32, text: String) {
        self.dims.push(SketchDim { a, b, offset, text, ext: None });
    }

    fn dim_ext(&mut self, a: Vec2, b: Vec2, offset: f32, text: String, ext: (Vec2, Vec2)) {
        self.dims.push(SketchDim { a, b, offset, text, ext: Some(ext) });
    }

    fn label(&mut self, at: Vec2, dx: f32, dy: f32, align: Align2, text: String) {
        self.labels.push(SketchLabel { at, dx, dy, align, text });
    }

    /// Axis-aligned bounds of every stroke, dimension span and label anchor (finite points only).
    pub(crate) fn bounds(&self) -> Option<(Vec2, Vec2)> {
        let mut acc: Option<(Vec2, Vec2)> = None;
        let mut add = |p: Vec2| {
            if p.x.is_finite() && p.y.is_finite() {
                acc = Some(match acc {
                    None => (p, p),
                    Some((lo, hi)) => (lo.min(p), hi.max(p)),
                });
            }
        };
        for path in &self.paths {
            for p in &path.pts {
                add(*p);
            }
        }
        for d in &self.dims {
            add(d.a);
            add(d.b);
        }
        for l in &self.labels {
            add(l.at);
        }
        acc
    }
}

/// A finite number clamped to `[lo, hi]`.
fn clamp_finite(v: f64, lo: f64, hi: f64) -> f64 {
    let v = if v.is_finite() { v } else { lo };
    if hi <= lo { lo } else { v.clamp(lo, hi) }
}

/// A length used to draw geometry: finite, positive and bounded so no sum can overflow.
fn pos(v: f64) -> f64 {
    let v = if v.is_finite() { v } else { 1.0 };
    if v > 0.0 { v.min(1.0e6) } else { 1.0 }
}

/// A length that may be zero (e.g. a small cone diameter D1).
fn nonneg(v: f64) -> f64 {
    clamp_finite(v, 0.0, 1.0e6)
}

/// A signed coordinate (e.g. an eccentric offset).
fn signed(v: f64) -> f64 {
    if v.is_finite() { v.clamp(-1.0e6, 1.0e6) } else { 0.0 }
}

fn fmt(v: f64) -> String {
    format_number(v)
}

/// Build the finished-part dimension schematic of `shape` from the dialog state.
pub(crate) fn sketch(shape: Shape, st: &State) -> Sketch {
    let mut sk = match shape {
        Shape::Elbow => elbow(st),
        Shape::Cone => cone(st),
        Shape::SquareToRound => square_to_round(st),
        Shape::RectHopper => rect_hopper(st),
        Shape::EccentricCone => eccentric_cone(st),
        Shape::Screw => screw(st),
        Shape::Sscrew => sscrew(st),
        Shape::SlopedHopper => sloped_hopper(st),
        Shape::PipeInsert => pipe_insert(st),
    };
    sk.notes.push(format!("t = {}", fmt(st.t)));
    sk
}

// ---------------------------------------------------------------------------------------------
// 1. Elbow — quarter bend elevation with mitre joints
// ---------------------------------------------------------------------------------------------

fn elbow(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let d = pos(st.elbow_d);
    let r = d / 2.0;
    let x = pos(st.elbow_x).max(r * 1.25);
    let c = Vec2::ZERO;
    sk.arc(c, x + r, FRAC_PI_2, PI, SkLine::Outline);
    sk.arc(c, x - r, FRAC_PI_2, PI, SkLine::Outline);
    sk.line(Vec2::new(-(x - r), 0.0), Vec2::new(-(x + r), 0.0), SkLine::Outline);
    sk.line(Vec2::new(0.0, x - r), Vec2::new(0.0, x + r), SkLine::Outline);
    sk.arc(c, x, FRAC_PI_2, PI, SkLine::Center);
    // Mitre joints: n−1 cuts equally spaced over the 90° bend, each bisecting the turn.
    let joints = (st.elbow_n.max(2) - 1) as usize;
    let shown = joints.clamp(1, 24);
    for k in 0..shown {
        let theta = PI - (k as f64 + 0.5) * (FRAC_PI_2 / shown as f64);
        sk.line(Vec2::polar(c, x - r, theta), Vec2::polar(c, x + r, theta), SkLine::Thin);
    }
    // Bend angle marker and label inside the bend.
    sk.arc(c, x * 0.30, FRAC_PI_2, PI, SkLine::Dim);
    sk.label(Vec2::polar(c, x * 0.30, 0.75 * PI), -2.0, -3.0, Align2::RIGHT_BOTTOM, "90°".into());
    // Diameter of the lower opening and the centre radius X below it.
    sk.dim(Vec2::new(-(x + r), 0.0), Vec2::new(-(x - r), 0.0), -DIM_GAP, format!("D = {}", fmt(st.elbow_d)));
    sk.dim(Vec2::new(-x, 0.0), Vec2::new(0.0, 0.0), -DIM_FAR, format!("X = {}", fmt(st.elbow_x)));
    sk.label(Vec2::new(0.0, x + r), 8.0, -4.0, Align2::LEFT_BOTTOM, format!("n = {}", st.elbow_n));
    sk
}

// ---------------------------------------------------------------------------------------------
// 2. Cone — truncated cone front elevation
// ---------------------------------------------------------------------------------------------

fn cone(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let d1 = nonneg(st.cone_d1);
    let d2 = pos(st.cone_d2);
    let h = pos(st.cone_h);
    let (r1, r2) = (d1 / 2.0, d2 / 2.0);
    sk.line(Vec2::new(-r2, 0.0), Vec2::new(r2, 0.0), SkLine::Outline);
    if r1 > 0.0 {
        sk.line(Vec2::new(-r1, h), Vec2::new(r1, h), SkLine::Outline);
    }
    sk.line(Vec2::new(-r2, 0.0), Vec2::new(-r1, h), SkLine::Outline);
    sk.line(Vec2::new(r2, 0.0), Vec2::new(r1, h), SkLine::Outline);
    sk.line(Vec2::new(0.0, -h * 0.10), Vec2::new(0.0, h * 1.10), SkLine::Center);
    sk.dim(Vec2::new(-r2, 0.0), Vec2::new(r2, 0.0), -DIM_GAP, format!("D2 = {}", fmt(st.cone_d2)));
    sk.dim(Vec2::new(-r1, h), Vec2::new(r1, h), DIM_GAP, format!("D1 = {}", fmt(st.cone_d1)));
    let xr = r1.max(r2);
    sk.dim_ext(Vec2::new(xr, 0.0), Vec2::new(xr, h), -DIM_GAP, format!("H = {}", fmt(st.cone_h)), (Vec2::new(r2, 0.0), Vec2::new(r1, h)));
    sk
}

// ---------------------------------------------------------------------------------------------
// 3. Square to round — front elevation over plan
// ---------------------------------------------------------------------------------------------

fn square_to_round(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let h = pos(st.sq_h);
    let h1 = pos(st.sq_h1);
    let v1 = pos(st.sq_v1);
    let h2 = signed(st.sq_h2);
    let v2 = signed(st.sq_v2);
    let r = (pos(st.sq_d) / 2.0).min(h1.min(v1) * 0.45);
    let cx = h2.clamp(r, (h1 - r).max(r));
    let cy = v2.clamp(r, (v1 - r).max(r));

    // Plan: base rectangle and the round top opening, with its centre marks.
    sk.path(vec![Vec2::new(0.0, 0.0), Vec2::new(h1, 0.0), Vec2::new(h1, v1), Vec2::new(0.0, v1)], true, SkLine::Outline);
    sk.circle(Vec2::new(cx, cy), r, SkLine::Outline);
    let mark = (r * 0.30).min(r);
    sk.line(Vec2::new(cx - mark, cy), Vec2::new(cx + mark, cy), SkLine::Center);
    sk.line(Vec2::new(cx, cy - mark), Vec2::new(cx, cy + mark), SkLine::Center);
    sk.dim(Vec2::new(0.0, 0.0), Vec2::new(h1, 0.0), -DIM_GAP, format!("H1 = {}", fmt(st.sq_h1)));
    sk.dim_ext(Vec2::new(0.0, 0.0), Vec2::new(cx, 0.0), -DIM_FAR, format!("H2 = {}", fmt(st.sq_h2)), (Vec2::new(0.0, 0.0), Vec2::new(cx, cy - r)));
    sk.dim(Vec2::new(h1, 0.0), Vec2::new(h1, v1), -DIM_GAP, format!("V1 = {}", fmt(st.sq_v1)));
    sk.dim(Vec2::new(0.0, 0.0), Vec2::new(0.0, cy), DIM_GAP, format!("V2 = {}", fmt(st.sq_v2)));

    // Front elevation above the plan: base H1 wide, top opening d wide at height H,
    // horizontally at the circle centre H2.
    let gap = 0.30 * h1.max(v1).max(h);
    let ey = v1 + gap;
    let top = ey + h;
    sk.path(vec![Vec2::new(0.0, ey), Vec2::new(h1, ey), Vec2::new(cx + r, top), Vec2::new(cx - r, top)], true, SkLine::Outline);
    sk.line(Vec2::new(cx, ey - 0.10 * h), Vec2::new(cx, top + 0.10 * h), SkLine::Center);
    sk.dim(Vec2::new(cx - r, top), Vec2::new(cx + r, top), DIM_GAP, format!("d = {}", fmt(st.sq_d)));
    let xref = h1.max(cx + r);
    sk.dim_ext(Vec2::new(xref, ey), Vec2::new(xref, top), -DIM_GAP, format!("H = {}", fmt(st.sq_h)), (Vec2::new(h1, ey), Vec2::new(cx + r, top)));
    sk
}

// ---------------------------------------------------------------------------------------------
// 4. Rectangular hopper — front elevation over plan
// ---------------------------------------------------------------------------------------------

/// Clamp the opening rectangle (`width × depth`, centred at `(cx, cy)`) inside the base
/// `w × d` for drawing. Returns `(left, bottom, right, top, centre_x, centre_y)`.
fn opening_rect(cx: f64, cy: f64, width: f64, depth: f64, w: f64, d: f64) -> (f64, f64, f64, f64, f64, f64) {
    let xl = (cx - width / 2.0).clamp(0.0, w);
    let xr = (cx + width / 2.0).clamp(0.0, w);
    let yb = (cy - depth / 2.0).clamp(0.0, d);
    let yt = (cy + depth / 2.0).clamp(0.0, d);
    let mx = cx.clamp(0.0, w);
    let my = cy.clamp(0.0, d);
    (xl.min(xr), yb.min(yt), xl.max(xr), yb.max(yt), mx, my)
}

fn rect_hopper(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let h = pos(st.hop_h);
    let h1 = pos(st.hop_h1);
    let v1 = pos(st.hop_v1);
    let (xl, yb, xr, yt, mx, my) = opening_rect(signed(st.hop_h2), signed(st.hop_v2), pos(st.hop_x), pos(st.hop_y), h1, v1);

    // Plan: base rectangle and the top opening.
    sk.path(vec![Vec2::new(0.0, 0.0), Vec2::new(h1, 0.0), Vec2::new(h1, v1), Vec2::new(0.0, v1)], true, SkLine::Outline);
    sk.path(vec![Vec2::new(xl, yb), Vec2::new(xr, yb), Vec2::new(xr, yt), Vec2::new(xl, yt)], true, SkLine::Outline);
    sk.dim(Vec2::new(0.0, 0.0), Vec2::new(h1, 0.0), -DIM_GAP, format!("H1 = {}", fmt(st.hop_h1)));
    sk.dim_ext(Vec2::new(0.0, 0.0), Vec2::new(mx, 0.0), -DIM_FAR, format!("H2 = {}", fmt(st.hop_h2)), (Vec2::new(0.0, 0.0), Vec2::new(mx, yb)));
    sk.dim(Vec2::new(0.0, 0.0), Vec2::new(0.0, v1), DIM_GAP, format!("V1 = {}", fmt(st.hop_v1)));
    sk.dim_ext(Vec2::new(0.0, 0.0), Vec2::new(0.0, my), DIM_FAR, format!("V2 = {}", fmt(st.hop_v2)), (Vec2::new(0.0, 0.0), Vec2::new(xl, my)));
    // X and Y: the top opening dimensions, dimensioned outside the base with extension lines.
    sk.dim_ext(Vec2::new(xl, v1), Vec2::new(xr, v1), DIM_GAP, format!("X = {}", fmt(st.hop_x)), (Vec2::new(xl, yt), Vec2::new(xr, yt)));
    sk.dim_ext(Vec2::new(h1, yb), Vec2::new(h1, yt), -DIM_GAP, format!("Y = {}", fmt(st.hop_y)), (Vec2::new(xr, yb), Vec2::new(xr, yt)));

    // Front elevation above the plan.
    let gap = 0.30 * h1.max(v1).max(h);
    let ey = v1 + gap;
    let top = ey + h;
    sk.path(vec![Vec2::new(0.0, ey), Vec2::new(h1, ey), Vec2::new(xr, top), Vec2::new(xl, top)], true, SkLine::Outline);
    sk.line(Vec2::new(mx, ey - 0.10 * h), Vec2::new(mx, top + 0.10 * h), SkLine::Center);
    let xref = h1.max(xr);
    sk.dim_ext(Vec2::new(xref, ey), Vec2::new(xref, top), -DIM_GAP, format!("H = {}", fmt(st.hop_h)), (Vec2::new(h1, ey), Vec2::new(xr, top)));
    sk
}

// ---------------------------------------------------------------------------------------------
// 5. Eccentric cone — plan beside front elevation
// ---------------------------------------------------------------------------------------------

fn eccentric_cone(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let d2 = pos(st.ecc_d2);
    let big_r = d2 / 2.0;
    let small_r = (pos(st.ecc_d1) / 2.0).min(big_r * 0.92);
    let h = pos(st.ecc_h);
    let xc = signed(st.ecc_x).clamp(-(big_r - small_r), big_r - small_r);
    let yc = signed(st.ecc_y).clamp(-(big_r - small_r), big_r - small_r);

    // Plan on the left: the large bottom circle and the eccentric small top circle.
    sk.circle(Vec2::ZERO, big_r, SkLine::Outline);
    sk.circle(Vec2::new(xc, yc), small_r, SkLine::Outline);
    let big_mark = big_r * 0.62;
    let small_mark = small_r * 0.35;
    sk.line(Vec2::new(-big_mark, 0.0), Vec2::new(big_mark, 0.0), SkLine::Center);
    sk.line(Vec2::new(0.0, -big_mark), Vec2::new(0.0, big_mark), SkLine::Center);
    sk.line(Vec2::new(xc - small_mark, yc), Vec2::new(xc + small_mark, yc), SkLine::Center);
    sk.line(Vec2::new(xc, yc - small_mark), Vec2::new(xc, yc + small_mark), SkLine::Center);
    sk.dim_ext(
        Vec2::new(-big_r, -big_r),
        Vec2::new(big_r, -big_r),
        -DIM_GAP,
        format!("D2 = {}", fmt(st.ecc_d2)),
        (Vec2::new(-big_r, 0.0), Vec2::new(big_r, 0.0)),
    );
    sk.dim_ext(
        Vec2::new(xc - small_r, yc - small_r),
        Vec2::new(xc + small_r, yc - small_r),
        -DIM_GAP,
        format!("D1 = {}", fmt(st.ecc_d1)),
        (Vec2::new(xc - small_r, yc), Vec2::new(xc + small_r, yc)),
    );
    sk.dim_ext(Vec2::new(-big_r, 0.0), Vec2::new(-big_r, yc), DIM_GAP, format!("y = {}", fmt(st.ecc_y)), (Vec2::new(0.0, 0.0), Vec2::new(xc, yc)));

    // Front elevation on the right: bottom D2, top D1 shifted by x, height H.
    let gap = 0.32 * d2.max(h);
    let ex = 2.0 * big_r + gap;
    let x_hi = (ex + xc + small_r).max(ex + big_r);
    sk.path(
        vec![Vec2::new(ex - big_r, 0.0), Vec2::new(ex + big_r, 0.0), Vec2::new(ex + xc + small_r, h), Vec2::new(ex + xc - small_r, h)],
        true,
        SkLine::Outline,
    );
    sk.dim_ext(
        Vec2::new(x_hi, 0.0),
        Vec2::new(x_hi, h),
        -DIM_GAP,
        format!("H = {}", fmt(st.ecc_h)),
        (Vec2::new(ex + big_r, 0.0), Vec2::new(ex + xc + small_r, h)),
    );
    // Horizontal eccentricity x between the two centre lines, above the top.
    if xc >= 0.0 {
        sk.dim_ext(Vec2::new(ex, h), Vec2::new(ex + xc, h), DIM_GAP, format!("x = {}", fmt(st.ecc_x)), (Vec2::new(ex, 0.0), Vec2::new(ex + xc, h)));
    } else {
        sk.dim_ext(Vec2::new(ex + xc, h), Vec2::new(ex, h), DIM_GAP, format!("x = {}", fmt(st.ecc_x)), (Vec2::new(ex + xc, h), Vec2::new(ex, 0.0)));
    }
    sk
}

// ---------------------------------------------------------------------------------------------
// 6 & 7. Screw flights — side elevation of the shaft and the helical vane
// ---------------------------------------------------------------------------------------------

fn screw_like(id_v: f64, od_v: f64, p_v: f64, l_v: f64) -> (Sketch, f64) {
    let mut sk = Sketch::default();
    let id = pos(id_v);
    let r = id / 2.0;
    let rr = (pos(od_v) / 2.0).max(r * 1.10);
    let p = pos(p_v);
    let l = pos(l_v);
    let turns = (l / p).ceil().max(1.0);
    // Cap the displayed turns so an extreme L/p still yields a light, finite drawing.
    let len = if turns > 16.0 { p * 16.0 } else { l };

    // Shaft outline and the outside-diameter envelope.
    sk.path(vec![Vec2::new(0.0, -r), Vec2::new(len, -r), Vec2::new(len, r), Vec2::new(0.0, r)], true, SkLine::Outline);
    sk.line(Vec2::new(0.0, rr), Vec2::new(len, rr), SkLine::Thin);
    sk.line(Vec2::new(0.0, -rr), Vec2::new(len, -rr), SkLine::Thin);
    sk.line(Vec2::new(-0.03 * len, 0.0), Vec2::new(1.03 * len, 0.0), SkLine::Center);

    // Outer helical edge: one continuous projected sine wave.
    let steps = (((len / p) * 24.0).ceil() as usize).clamp(24, 384);
    let wave: Vec<Vec2> = (0..=steps)
        .map(|i| {
            let x = len * i as f64 / steps as f64;
            Vec2::new(x, rr * (TAU * x / p).sin())
        })
        .collect();
    sk.path(wave, false, SkLine::Outline);
    // Visible radial vane strokes on the near half of the helix, once per division of every
    // displayed turn.
    let turns_drawn = len / p;
    let samples = ((turns_drawn * 16.0).ceil() as usize).clamp(16, 256);
    for k in 0..=samples {
        let theta = TAU * turns_drawn * k as f64 / samples as f64;
        if theta.cos() <= 0.05 {
            continue;
        }
        let x = p * theta / TAU;
        if x > len + 1e-9 {
            continue;
        }
        let s = theta.sin();
        sk.line(Vec2::new(x, r * s), Vec2::new(x, rr * s), SkLine::Thin);
    }

    // Diameters: od on the left, id on the right end; length below, pitch above.
    sk.dim(Vec2::new(0.0, -rr), Vec2::new(0.0, rr), DIM_GAP, format!("od = {}", fmt(od_v)));
    sk.dim(Vec2::new(len, -r), Vec2::new(len, r), -DIM_GAP, format!("id = {}", fmt(id_v)));
    sk.dim(Vec2::new(0.0, -rr), Vec2::new(len, -rr), -DIM_GAP, format!("L = {}", fmt(l_v)));
    sk.dim(Vec2::new(0.0, rr), Vec2::new(p, rr), DIM_GAP, format!("p = {}", fmt(p_v)));
    (sk, rr)
}

fn screw(st: &State) -> Sketch {
    screw_like(st.screw_id, st.screw_od, st.screw_p, st.screw_l).0
}

fn sscrew(st: &State) -> Sketch {
    let (mut sk, rr) = screw_like(st.sscrew_id, st.sscrew_od, st.sscrew_p, st.sscrew_l);
    let max_x = sk.bounds().map_or(0.0, |(_, hi)| hi.x);
    // Division count of the divided screw, labelled at the top-right of the flight.
    sk.label(Vec2::new(max_x, rr), -4.0, -8.0, Align2::RIGHT_BOTTOM, format!("n = {}", st.divisions));
    sk
}

// ---------------------------------------------------------------------------------------------
// 8. Sloped hopper — plan beside front elevation
// ---------------------------------------------------------------------------------------------

fn sloped_hopper(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let h1 = pos(st.slope_h1);
    let v1 = pos(st.slope_v1);
    let oh1 = pos(st.slope_hh1);
    let oh2 = pos(st.slope_hh2);
    let (xl, yb, xr, yt, mx, my) = opening_rect(signed(st.slope_h2), signed(st.slope_v2), pos(st.slope_x), pos(st.slope_y), h1, v1);

    // Plan on the left: base rectangle and the tilted opening footprint.
    sk.path(vec![Vec2::new(0.0, 0.0), Vec2::new(h1, 0.0), Vec2::new(h1, v1), Vec2::new(0.0, v1)], true, SkLine::Outline);
    sk.path(vec![Vec2::new(xl, yb), Vec2::new(xr, yb), Vec2::new(xr, yt), Vec2::new(xl, yt)], true, SkLine::Outline);
    sk.dim(Vec2::new(0.0, 0.0), Vec2::new(0.0, my), DIM_GAP, format!("V2 = {}", fmt(st.slope_v2)));
    sk.dim(Vec2::new(h1, 0.0), Vec2::new(h1, v1), -DIM_GAP, format!("V1 = {}", fmt(st.slope_v1)));
    sk.dim_ext(Vec2::new(0.0, 0.0), Vec2::new(mx, 0.0), -DIM_GAP, format!("H2 = {}", fmt(st.slope_h2)), (Vec2::new(0.0, 0.0), Vec2::new(mx, yb)));
    sk.dim(Vec2::new(xr, yb), Vec2::new(xr, yt), -14.0, format!("y = {}", fmt(st.slope_y)));

    // Front elevation on the right: base H1, left opening height h1, right opening height h2.
    let gap = 0.80 * h1.max(v1).max(oh1).max(oh2);
    let ex = h1 + gap;
    let exl = ex + xl;
    let exr = ex + xr;
    let exm = ex + mx;
    sk.path(vec![Vec2::new(ex, 0.0), Vec2::new(ex + h1, 0.0), Vec2::new(exr, oh2), Vec2::new(exl, oh1)], true, SkLine::Outline);
    sk.line(Vec2::new(exm, -0.06 * oh1.max(oh2)), Vec2::new(exm, oh1.max(oh2) * 1.06), SkLine::Center);
    sk.dim(Vec2::new(ex, 0.0), Vec2::new(ex + h1, 0.0), -DIM_GAP, format!("H1 = {}", fmt(st.slope_h1)));
    sk.dim_ext(Vec2::new(ex, 0.0), Vec2::new(ex, oh1), DIM_GAP, format!("h1 = {}", fmt(st.slope_hh1)), (Vec2::new(ex, 0.0), Vec2::new(exl, oh1)));
    sk.dim_ext(
        Vec2::new(ex + h1, 0.0),
        Vec2::new(ex + h1, oh2),
        -DIM_GAP,
        format!("h2 = {}", fmt(st.slope_hh2)),
        (Vec2::new(ex + h1, 0.0), Vec2::new(exr, oh2)),
    );
    let topmost = oh1.max(oh2);
    let pad = topmost * 0.10;
    sk.dim_ext(
        Vec2::new(exl, topmost + pad),
        Vec2::new(exr, topmost + pad),
        0.0,
        format!("x = {}", fmt(st.slope_x)),
        (Vec2::new(exl, oh1), Vec2::new(exr, oh2)),
    );
    sk
}

// ---------------------------------------------------------------------------------------------
// 9. Pipe insert — 90° branch pipe on the main pipe (section across the main pipe axis)
// ---------------------------------------------------------------------------------------------

fn pipe_insert(st: &State) -> Sketch {
    let mut sk = Sketch::default();
    let d = pos(st.pipe_d);
    let big_d = pos(st.pipe_big_d).max(d * 1.05);
    let r = d / 2.0;
    let big_r = big_d / 2.0;
    let y_int = (big_r * big_r - r * r).max(0.0).sqrt();
    let y_top = big_r + big_d * 0.75;

    sk.circle(Vec2::ZERO, big_r, SkLine::Outline);
    sk.line(Vec2::new(-r, y_int), Vec2::new(-r, y_top), SkLine::Outline);
    sk.line(Vec2::new(r, y_int), Vec2::new(r, y_top), SkLine::Outline);
    sk.line(Vec2::new(-r, y_top), Vec2::new(r, y_top), SkLine::Outline);
    sk.line(Vec2::new(-big_r * 1.15, 0.0), Vec2::new(big_r * 1.15, 0.0), SkLine::Center);
    sk.line(Vec2::new(0.0, -big_r * 1.15), Vec2::new(0.0, y_top + big_r * 0.12), SkLine::Center);

    // 90° between the main pipe axis and the branch axis.
    let arc_r = big_r * 0.72;
    sk.arc(Vec2::ZERO, arc_r, 0.0, FRAC_PI_2, SkLine::Dim);
    sk.label(Vec2::polar(Vec2::ZERO, arc_r, PI / 4.0), 5.0, -5.0, Align2::LEFT_BOTTOM, "90°".into());

    sk.dim(Vec2::new(-r, y_top), Vec2::new(r, y_top), DIM_GAP, format!("d = {}", fmt(st.pipe_d)));
    sk.dim_ext(
        Vec2::new(-big_r, -big_r),
        Vec2::new(big_r, -big_r),
        -DIM_GAP,
        format!("D = {}", fmt(st.pipe_big_d)),
        (Vec2::new(-big_r, 0.0), Vec2::new(big_r, 0.0)),
    );
    sk
}
