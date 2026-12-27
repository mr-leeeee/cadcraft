//! 1:1 mm 도면 지오메트리 — KS 기계요소 (4차 패치): O링·홈, 깊은 홈 볼 베어링, 평행 키·키홈, 리테이닝 링.
//!
//! 기본값은 깨끗한 부품 도면 하나(외형선 + 중심선)이며, 치수선·표제는 [`DrawOptions`] 로 켤 때만 그립니다.

use std::f64::consts::PI;

use cadcraft_geom::Vec2;

use super::drawing::{Draw, Layer, centre_cross, title_block};
use super::{Bearing, KeyWay, KsDrawing, MechKind, MechResult, MechView, ORing, SnapRing, SnapRingType};

/// Build the 1:1 drawing of a mechanical element.
pub(super) fn build_mech(res: &MechResult) -> std::result::Result<KsDrawing, String> {
    let view = res.input.view;
    let missing = |what: &str| format!("{what} 치수 데이터가 없어 도면을 그릴 수 없습니다");
    let mut g = match res.input.kind {
        MechKind::ORing => {
            let r = res.oring.as_ref().ok_or_else(|| missing("O링"))?;
            let th = (r.bore / 14.0).clamp(2.5, 8.0);
            let mut g = Draw::new(th, res.input.options);
            oring_view(&mut g, r, view);
            g
        }
        MechKind::Bearing => {
            let b = res.bearing.as_ref().ok_or_else(|| missing("베어링"))?;
            let th = (b.od / 20.0).clamp(2.5, 10.0);
            let mut g = Draw::new(th, res.input.options);
            bearing_view(&mut g, b, view);
            g
        }
        MechKind::Key => {
            let k = res.keyway.as_ref().ok_or_else(|| missing("평행 키"))?;
            let d = k.shaft_nominal();
            let th = (d / 8.0).clamp(2.0, 10.0);
            let mut g = Draw::new(th, res.input.options);
            key_view(&mut g, k, res.length, view);
            g
        }
        MechKind::SnapRing => {
            let s = res.snapring.as_ref().ok_or_else(|| missing("리테이닝 링"))?;
            let th = (s.d1 / 12.0).clamp(2.0, 8.0);
            let mut g = Draw::new(th, res.input.options);
            snapring(&mut g, s);
            g
        }
    };
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_block(&mut g, &lines);
    Ok(g.finish())
}

fn p(c: Vec2, r: f64, deg: f64) -> Vec2 {
    let a = deg.to_radians();
    Vec2::new(c.x + r * a.cos(), c.y + r * a.sin())
}

fn push_arc(pts: &mut Vec<Vec2>, c: Vec2, r: f64, a0: f64, a1: f64, segs: usize) {
    let n = segs.max(2);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let a = (a0 + (a1 - a0) * t).to_radians();
        pts.push(Vec2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
}

fn dashed_v(g: &mut Draw, x: f64, y0: f64, y1: f64) {
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(x, y0), Vec2::new(x, y1), 5.0 * g.th, 1.2 * g.th);
    }
}

fn dashed_h(g: &mut Draw, y: f64, x0: f64, x1: f64) {
    if g.opts.include_center {
        g.dashed(Layer::Center, Vec2::new(x0, y), Vec2::new(x1, y), 5.0 * g.th, 1.2 * g.th);
    }
}

fn ellipse(g: &mut Draw, layer: Layer, c: Vec2, rx: f64, ry: f64, segs: usize) {
    let n = segs.max(8);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = 2.0 * PI * i as f64 / n as f64;
        pts.push(Vec2::new(c.x + rx * a.cos(), c.y + ry * a.sin()));
    }
    g.push(layer, pts);
}

// ---------------------------------------------------------------------------------------------
// O-ring & groove
// ---------------------------------------------------------------------------------------------

fn oring_view(g: &mut Draw, r: &ORing, view: MechView) {
    let w = r.groove_w;
    let land = 0.55 * w + 0.4 * r.cs;
    let sec_half = w / 2.0 + land;
    let r_out = (r.bore / 2.0).max(r.od() / 2.0);
    match view {
        MechView::Section => oring_section(g, r, Vec2::new(0.0, 0.0)),
        MechView::Front => oring_front(g, r, Vec2::new(0.0, 0.0)),
        MechView::Both => {
            let gap = (0.55 * w).max(1.4 * g.th);
            oring_section(g, r, Vec2::new(0.0, 0.0));
            oring_front(g, r, Vec2::new(sec_half + gap + r_out, 0.0));
        }
    }
}

/// Groove cross-section: a radial (piston/rod) groove with the O-ring compressed between the groove
/// bottom and the mating surface. Origin = groove mouth centre on the sealing face.
fn oring_section(g: &mut Draw, r: &ORing, c: Vec2) {
    let th = g.th;
    let w = r.groove_w;
    let t = r.t_radial();
    let land = 0.55 * w + 0.4 * r.cs;
    let (x0, x1) = (c.x - w / 2.0, c.x + w / 2.0);
    let y0 = c.y;
    let yb = c.y - t;
    // Groove walls and bottom.
    g.line(Layer::Outline, Vec2::new(x0, y0), Vec2::new(x0, yb));
    g.line(Layer::Outline, Vec2::new(x0, yb), Vec2::new(x1, yb));
    g.line(Layer::Outline, Vec2::new(x1, yb), Vec2::new(x1, y0));
    // Sealing face / mating surface across the groove mouth.
    g.line(Layer::Outline, Vec2::new(c.x - w / 2.0 - land, y0), Vec2::new(c.x + w / 2.0 + land, y0));
    // Short body edges of the grooved part.
    let depth = (t * 0.45).max(0.3 * r.cs);
    g.line(Layer::Outline, Vec2::new(c.x - w / 2.0 - land, y0), Vec2::new(c.x - w / 2.0 - land, yb - depth));
    g.line(Layer::Outline, Vec2::new(c.x + w / 2.0 + land, y0), Vec2::new(c.x + w / 2.0 + land, yb - depth));
    // Compressed O-ring cross-section: an ellipse filling the groove depth and bulging to ~CS.
    let rx = (0.5 * r.cs * 1.06).min(0.5 * w - 0.05 * r.cs).max(0.3 * r.cs);
    let ry = 0.5 * t;
    ellipse(g, Layer::Outline, Vec2::new(c.x, c.y - t / 2.0), rx, ry, 40);
    // Groove centre line (vertical symmetry axis of the section).
    dashed_v(g, c.x, yb - 1.0 * th, y0 + 0.75 * r.cs);
    // Optional dimensions.
    g.dim_h(x0, x1, yb - 1.9 * th, yb, yb, &format!("b={}", super::drawing::fmt(w)));
    g.dim_v(yb, y0, x0 - 1.9 * th, c.x - w / 2.0, c.x - w / 2.0, &format!("t={}", super::drawing::fmt(t)));
    g.dim_h(c.x - rx, c.x + rx, y0 + 0.75 * r.cs + 0.6 * th, c.y - t / 2.0, c.y - t / 2.0, &format!("CS={}", super::drawing::fmt(r.cs)));
    // Custom ring: the compression ratio (squeeze) from the calculated groove depth.
    if r.is_custom() && g.opts.include_dims {
        let squeeze = (1.0 - t / r.cs) * 100.0;
        g.label_h(c.x, y0 + 0.75 * r.cs + 2.1 * th, &format!("압축 {} %", super::drawing::fmt(squeeze)));
    }
}

/// Face view: groove circles (d, D) and the free O-ring (d1, d1 + 2·CS) with a centre cross.
fn oring_front(g: &mut Draw, r: &ORing, c: Vec2) {
    let th = g.th;
    let r_out = (r.bore / 2.0).max(r.od() / 2.0);
    g.circle(Layer::Outline, c, r.d / 2.0, 56);
    g.circle(Layer::Outline, c, r.bore / 2.0, 72);
    g.circle(Layer::Outline, c, r.d1 / 2.0, 56);
    g.circle(Layer::Outline, c, r.od() / 2.0, 72);
    centre_cross(g, c, r_out + 0.9 * th);
    g.dim_v(c.y - r_out, c.y + r_out, c.x - r_out - 1.9 * th, c.x, c.x, &format!("D={}", super::drawing::fmt(r.bore)));
    g.dim_h(c.x - r.d1 / 2.0, c.x + r.d1 / 2.0, c.y - r_out - 1.9 * th, c.y, c.y, &format!("d1={}", super::drawing::fmt(r.d1)));
    // Custom ring: the shaft (groove root) reference diameter.
    if r.is_custom() {
        g.dim_h(c.x - r.d / 2.0, c.x + r.d / 2.0, c.y + r_out + 1.9 * th, c.y, c.y, &format!("d={}", super::drawing::fmt(r.d)));
    }
}

// ---------------------------------------------------------------------------------------------
// Deep groove ball bearing
// ---------------------------------------------------------------------------------------------

fn bearing_view(g: &mut Draw, b: &Bearing, view: MechView) {
    let r_out = b.od / 2.0;
    match view {
        MechView::Front => bearing_front(g, b, Vec2::new(0.0, 0.0)),
        MechView::Section => bearing_section(g, b, Vec2::new(0.0, 0.0)),
        MechView::Both => {
            let gap = (0.12 * b.od).max(1.5 * g.th);
            bearing_front(g, b, Vec2::new(0.0, 0.0));
            bearing_section(g, b, Vec2::new(r_out + gap + b.b / 2.0, 0.0));
        }
    }
}

fn bearing_front(g: &mut Draw, b: &Bearing, c: Vec2) {
    let th = g.th;
    let r_out = b.od / 2.0;
    let r_in = b.d / 2.0;
    let dm = b.pitch_dia() / 2.0;
    let dw = b.ball_dia() / 2.0;
    let n = b.ball_count();
    g.circle(Layer::Outline, c, r_out, 80);
    g.circle(Layer::Outline, c, r_in, 64);
    g.circle(Layer::Thin, c, dm, 72);
    for i in 0..n {
        let a = 360.0 * i as f64 / n as f64;
        g.circle(Layer::Outline, p(c, dm, a), dw, 20);
    }
    centre_cross(g, c, r_out + 0.9 * th);
    g.dim_v(c.y - r_out, c.y + r_out, c.x - r_out - 1.9 * th, c.x, c.x, &format!("D={}", super::drawing::fmt(b.od)));
    g.dim_h(c.x - r_in, c.x + r_in, c.y - r_out - 1.9 * th, c.y, c.y, &format!("d={}", super::drawing::fmt(b.d)));
}

/// Axial section: inner and outer rings, one ball top and bottom, axis + radial centre lines.
fn bearing_section(g: &mut Draw, b: &Bearing, c: Vec2) {
    let th = g.th;
    let r_out = b.od / 2.0;
    let r_in = b.d / 2.0;
    let dm = b.pitch_dia() / 2.0;
    let dw = b.ball_dia() / 2.0;
    let half_b = b.b / 2.0;
    let outer_ring_in = dm + 0.42 * dw;
    let inner_ring_out = dm - 0.42 * dw;
    // Outer ring (top and bottom).
    g.rect(Layer::Outline, c.x - half_b, c.y + outer_ring_in, c.x + half_b, c.y + r_out);
    g.rect(Layer::Outline, c.x - half_b, c.y - r_out, c.x + half_b, c.y - outer_ring_in);
    // Inner ring.
    g.rect(Layer::Outline, c.x - half_b, c.y + r_in, c.x + half_b, c.y + inner_ring_out);
    g.rect(Layer::Outline, c.x - half_b, c.y - inner_ring_out, c.x + half_b, c.y - r_in);
    // Balls in the section plane (top and bottom).
    g.circle(Layer::Outline, Vec2::new(c.x, c.y + dm), dw, 24);
    g.circle(Layer::Outline, Vec2::new(c.x, c.y - dm), dw, 24);
    // Centre lines: the bearing axis (horizontal) and the radial centre line through the balls.
    dashed_h(g, c.y, c.x - half_b - 1.2 * th, c.x + half_b + 1.2 * th);
    dashed_v(g, c.x, c.y - r_out - 0.8 * th, c.y + r_out + 0.8 * th);
    g.dim_h(c.x - half_b, c.x + half_b, c.y - r_out - 1.9 * th, c.y - r_out, c.y - r_out, &format!("B={}", super::drawing::fmt(b.b)));
    g.dim_v(c.y - r_out, c.y + r_out, c.x + half_b + 1.9 * th, c.x + half_b, c.x + half_b, &format!("D={}", super::drawing::fmt(b.od)));
}

// ---------------------------------------------------------------------------------------------
// Parallel key & keyway
// ---------------------------------------------------------------------------------------------

fn key_view(g: &mut Draw, k: &KeyWay, l: f64, view: MechView) {
    let d = k.shaft_nominal();
    let r = d / 2.0;
    let r_hub = r + k.t2 + (0.22 * d).max(0.5 * k.h);
    match view {
        MechView::Section => key_section(g, k, Vec2::new(0.0, 0.0)),
        MechView::Front => key_plan(g, k, l, Vec2::new(0.0, 0.0)),
        MechView::Both => {
            // Leave room for the section's right-hand dimension lines (t1) before the plan view.
            let gap = (0.35 * d).max(3.0 * g.th);
            let half_plan = l / 2.0 + 0.30 * d;
            key_section(g, k, Vec2::new(0.0, 0.0));
            key_plan(g, k, l, Vec2::new(r_hub + gap + half_plan, 0.0));
        }
    }
}

/// Cross-section: shaft circle with the keyway notch (depth t1), the key b×h, and the hub with its
/// keyway (depth t2). Origin = shaft centre.
fn key_section(g: &mut Draw, k: &KeyWay, c: Vec2) {
    let th = g.th;
    let d = k.shaft_nominal();
    let r = d / 2.0;
    let b = k.b;
    let half_b = b / 2.0;
    let r_hub = r + k.t2 + (0.22 * d).max(0.5 * k.h);
    let alpha = (half_b / r).clamp(0.0, 0.999).asin().to_degrees();
    let y_notch = (r * r - half_b * half_b).max(0.0).sqrt();
    // Shaft circle with the top keyway notch: a single closed outline.
    let mut shaft = vec![
        Vec2::new(c.x - half_b, c.y + y_notch),
        Vec2::new(c.x - half_b, c.y + r - k.t1),
        Vec2::new(c.x + half_b, c.y + r - k.t1),
        Vec2::new(c.x + half_b, c.y + y_notch),
    ];
    push_arc(&mut shaft, c, r, 90.0 - alpha, 90.0 + alpha - 360.0, 64);
    if let Some(first) = shaft.first().copied() {
        shaft.push(first);
    }
    g.push(Layer::Outline, shaft);
    // Hub outer circle and the hub keyway notch (depth t2 above the bore top).
    g.circle(Layer::Outline, c, r_hub, 80);
    g.line(Layer::Outline, Vec2::new(c.x - half_b, c.y + y_notch), Vec2::new(c.x - half_b, c.y + r + k.t2));
    g.line(Layer::Outline, Vec2::new(c.x - half_b, c.y + r + k.t2), Vec2::new(c.x + half_b, c.y + r + k.t2));
    g.line(Layer::Outline, Vec2::new(c.x + half_b, c.y + r + k.t2), Vec2::new(c.x + half_b, c.y + y_notch));
    // The key b × h sits in the groove: its sides are the keyway walls drawn above and its bottom is
    // the shaft groove bottom (r − t1); only its top face (r − t1 + h) is an extra line, just below
    // the hub keyway top (r + t2) by the clearance t1 + t2 − h.
    g.line(Layer::Outline, Vec2::new(c.x - half_b, c.y + r - k.t1 + k.h), Vec2::new(c.x + half_b, c.y + r - k.t1 + k.h));
    centre_cross(g, c, r_hub + 0.9 * th);
    // Optional dimensions.
    g.dim_v(c.y - r, c.y + r, c.x - r_hub - 1.9 * th, c.x, c.x, &format!("d={}", super::drawing::fmt(d)));
    g.dim_h(c.x - half_b, c.x + half_b, c.y + r + k.t2 + 1.9 * th, c.y + r + k.t2, c.y + r + k.t2, &format!("b={}", super::drawing::fmt(b)));
    g.dim_v(c.y + r - k.t1, c.y + r, c.x + r_hub + 1.9 * th, c.x + half_b, c.x + half_b, &format!("t1={}", super::drawing::fmt(k.t1)));
}

/// Plan view along the shaft: shaft segment with the round-ended key (series A) on top.
fn key_plan(g: &mut Draw, k: &KeyWay, l: f64, c: Vec2) {
    let th = g.th;
    let d = k.shaft_nominal();
    let r = d / 2.0;
    let half_shaft = l / 2.0 + 0.30 * d;
    g.rect(Layer::Outline, c.x - half_shaft, c.y - r, c.x + half_shaft, c.y + r);
    // Key: series A (both ends rounded) — overall length L, width b.
    let half_b = k.b / 2.0;
    if l > k.b + 1e-9 {
        let cxr = c.x + l / 2.0 - half_b;
        let cxl = c.x - l / 2.0 + half_b;
        let mut pts = Vec::new();
        for i in 0..=12 {
            let a = (-90.0 + 180.0 * i as f64 / 12.0).to_radians();
            pts.push(Vec2::new(cxr + half_b * a.cos(), c.y + half_b * a.sin()));
        }
        for i in 0..=12 {
            let a = (90.0 + 180.0 * i as f64 / 12.0).to_radians();
            pts.push(Vec2::new(cxl + half_b * a.cos(), c.y + half_b * a.sin()));
        }
        if let Some(first) = pts.first().copied() {
            pts.push(first);
        }
        g.push(Layer::Outline, pts);
    } else {
        g.rect(Layer::Outline, c.x - l / 2.0, c.y - half_b, c.x + l / 2.0, c.y + half_b);
    }
    // Centre lines: shaft axis (horizontal) and the key centre line (vertical).
    dashed_h(g, c.y, c.x - half_shaft - 1.0 * th, c.x + half_shaft + 1.0 * th);
    dashed_v(g, c.x, c.y - r - 0.8 * th, c.y + r + 0.8 * th);
    g.dim_h(c.x - l / 2.0, c.x + l / 2.0, c.y - r - 1.9 * th, c.y - half_b, c.y - half_b, &format!("L={}", super::drawing::fmt(l)));
    g.dim_v(c.y - half_b, c.y + half_b, c.x + half_shaft + 1.9 * th, c.x + l / 2.0, c.x + l / 2.0, &format!("b={}", super::drawing::fmt(k.b)));
}

// ---------------------------------------------------------------------------------------------
// Retaining ring (snap ring, C type)
// ---------------------------------------------------------------------------------------------

fn snapring(g: &mut Draw, s: &SnapRing) {
    let c = Vec2::new(0.0, 0.0);
    let th = g.th;
    let (r_i, r_o, r_lug, r_h) = match s.ring_type {
        SnapRingType::Shaft => {
            let r_i = s.d3 / 2.0;
            let r_o = r_i + s.b;
            let r_lug = (r_i + s.a).max(r_o + 0.2 * th);
            (r_i, r_o, r_lug, (r_i + r_lug) / 2.0)
        }
        SnapRingType::Bore => {
            let r_o = s.d3 / 2.0;
            let r_i = (r_o - s.b).max(0.1);
            let r_lug = (r_o - s.a).min(r_i - 0.2 * th).max(0.05);
            (r_i, r_o, r_lug, (r_o + r_lug) / 2.0)
        }
    };
    // Opening half-angle (gap half-width at the lug hole radius) and the lug angular span.
    let gap_half = (0.65 * s.d5).max(0.08 * s.d1);
    let alpha = (gap_half / r_h).clamp(0.0, 0.5).asin().to_degrees();
    let lug_half_w = s.d5 / 2.0 + 0.35 * s.b;
    let beta = (2.0 * (lug_half_w / r_h).clamp(0.0, 0.8).asin().to_degrees()).min(60.0 - alpha);
    // C-shaped outline with both lugs: one simple boundary, no interior (overlapping) lines.
    //   Shaft ring: the band is r_i..r_o and the lugs reach outward to r_lug (r_lug > r_o).
    //   Bore ring:  the band is r_i..r_o and the lugs reach inward to r_lug (r_lug < r_i).
    let mut pts = Vec::new();
    match s.ring_type {
        SnapRingType::Shaft => {
            pts.push(p(c, r_i, alpha));
            pts.push(p(c, r_lug, alpha));
            push_arc(&mut pts, c, r_lug, alpha, alpha + beta, 12);
            pts.push(p(c, r_o, alpha + beta));
            push_arc(&mut pts, c, r_o, alpha + beta, 360.0 - alpha - beta, 72);
            pts.push(p(c, r_lug, 360.0 - alpha - beta));
            push_arc(&mut pts, c, r_lug, 360.0 - alpha - beta, 360.0 - alpha, 12);
            pts.push(p(c, r_i, 360.0 - alpha));
            push_arc(&mut pts, c, r_i, 360.0 - alpha, alpha, 72);
        }
        SnapRingType::Bore => {
            pts.push(p(c, r_lug, alpha));
            push_arc(&mut pts, c, r_lug, alpha, alpha + beta, 12);
            pts.push(p(c, r_i, alpha + beta));
            push_arc(&mut pts, c, r_i, alpha + beta, 360.0 - alpha - beta, 72);
            pts.push(p(c, r_lug, 360.0 - alpha - beta));
            push_arc(&mut pts, c, r_lug, 360.0 - alpha - beta, 360.0 - alpha, 12);
            pts.push(p(c, r_o, 360.0 - alpha));
            push_arc(&mut pts, c, r_o, 360.0 - alpha, alpha, 72);
        }
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    g.push(Layer::Outline, pts);
    // Lug holes (pliers holes) at the middle of each lug.
    let hole_r = s.d5 / 2.0;
    let theta = alpha + beta / 2.0;
    g.circle(Layer::Outline, p(c, r_h, theta), hole_r, 20);
    g.circle(Layer::Outline, p(c, r_h, 360.0 - theta), hole_r, 20);
    // Centre cross through the ring centre.
    let r_max = r_o.max(r_lug);
    centre_cross(g, c, r_max + 0.9 * th);
    // Optional dimension: the free diameter d3 (lug hole d5 stays in the title block so its
    // extension lines do not run through the ring).
    g.dim_v(c.y - r_max, c.y + r_max, c.x - r_max - 1.9 * th, c.x, c.x, &format!("d3={}", super::drawing::fmt(s.d3)));
}
