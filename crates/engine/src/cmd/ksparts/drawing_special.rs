//! 1:1 mm 도면 지오메트리 — 특수 볼트·너트 (3차 패치).
//!
//! 각 부품은 기본값에서 깨끗한 정면도 하나(외형선 + 중심선)이며, 치수선·표제는
//! [`DrawOptions`] 로 켤 때만 그립니다.

use std::f64::consts::PI;

use cadcraft_geom::Vec2;

use super::drawing::{Draw, Layer, centre_axis, centre_axis_v, centre_line_h, fmt, hex_nut_elevation, title_block, translated};
use super::{KsDrawing, Special, SpecialKind, SpecialResult};

/// Build the 1:1 drawing of a special bolt or nut.
pub(super) fn build_special(res: &SpecialResult) -> KsDrawing {
    let part = &res.part;
    let th = match part.kind {
        SpecialKind::ThreadedRod | SpecialKind::AnchorBolt => ((part.d * 5.0).max(60.0) / 32.0).clamp(2.5, 12.0),
        SpecialKind::EyeBolt => (part.e.unwrap_or(part.d * 6.0) / 14.0).clamp(2.5, 10.0),
        _ => (part.d * 3.0 / 14.0).clamp(2.5, 8.0),
    };
    let mut g = Draw::new(th, res.input.options);
    match part.kind {
        SpecialKind::Countersunk => countersunk(&mut g, part, res.length, th),
        SpecialKind::RoundHead => roundhead(&mut g, part, res.length, th),
        SpecialKind::SetScrew => setscrew(&mut g, part, res.length, th),
        SpecialKind::ThreadedRod => threadedrod(&mut g, part, res.length, th),
        SpecialKind::EyeBolt => eyebolt(&mut g, part, th),
        SpecialKind::AnchorBolt => anchor(&mut g, part, res.length, th),
        SpecialKind::FlangeNut => flangenut(&mut g, part, th),
        SpecialKind::CapNut => capnut(&mut g, part, th),
        SpecialKind::WingNut => wingnut(&mut g, part, th),
    }
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_block(&mut g, &lines);
    let draw = g.finish();
    // Basepoint `[0, 0]` = the bearing/seating face on the centreline. The round head bolt was drawn
    // from its crown (bearing face at x = k) and the flange nut from the top of its hexagon (flange
    // seating face at x = m), so those two shift left to put that face on the insertion point.
    match part.kind {
        SpecialKind::RoundHead => translated(&draw, -part.k.unwrap_or(0.6 * part.d), 0.0),
        SpecialKind::FlangeNut => translated(&draw, -part.m.unwrap_or(part.d), 0.0),
        _ => draw,
    }
}

/// Shank rectangle from `x0` to `x1`, half diameter `r`, with a small end chamfer at `x1`.
fn shank(g: &mut Draw, x0: f64, x1: f64, r: f64, chamfer: f64) {
    let c = chamfer.min((x1 - x0) * 0.2).max(0.0);
    let pts = vec![Vec2::new(x0, r), Vec2::new(x1 - c, r), Vec2::new(x1, r - c), Vec2::new(x1, -r + c), Vec2::new(x1 - c, -r), Vec2::new(x0, -r)];
    g.closed(Layer::Outline, &pts);
}

// ---- 접시머리볼트 (ISO 10642) ----------------------------------------------------------------

fn countersunk(g: &mut Draw, part: &Special, length: f64, th: f64) {
    let d = part.d;
    let dk = part.dk.unwrap_or(2.0 * d);
    let k = part.k.unwrap_or(0.5 * d);
    // 90° cone head: top face at x=0 is dk wide, cone meets the shank (d) at x=k.
    g.closed(Layer::Outline, &[Vec2::new(0.0, dk / 2.0), Vec2::new(k, d / 2.0), Vec2::new(k, -d / 2.0), Vec2::new(0.0, -dk / 2.0)]);
    shank(g, k, length, d / 2.0, 0.15 * d);
    centre_axis(g, -1.2 * th, length + 1.4 * th);
    let below = -dk / 2.0 - 1.9 * th;
    g.dim_h(0.0, length, below, -dk / 2.0, -d / 2.0, &format!("L={}", fmt(length)));
    g.dim_h(0.0, k, dk / 2.0 + 1.9 * th, dk / 2.0, d / 2.0, &format!("k={}", fmt(k)));
    g.dim_v(-dk / 2.0, dk / 2.0, length + 2.0 * th, 0.0, length, &format!("dk={}", fmt(dk)));
}

// ---- 둥근머리볼트 (DIN 603) -------------------------------------------------------------------

fn roundhead(g: &mut Draw, part: &Special, length: f64, th: f64) {
    let d = part.d;
    let dk = part.dk.unwrap_or(2.4 * d);
    let k = part.k.unwrap_or(0.6 * d);
    let v = part.s.unwrap_or(d);
    let f = part.t.unwrap_or(0.6 * d);
    // Domed head: half-ellipse from the crown (x=0) to the bearing face (x=k).
    let mut pts = Vec::new();
    for i in 0..=24 {
        let a = PI / 2.0 + PI * (i as f64 / 24.0); // 90° → 270°: crown at +x, bearing face at x=k
        pts.push(Vec2::new(k + k * a.cos(), (dk / 2.0) * a.sin()));
    }
    g.closed(Layer::Outline, &pts);
    // Square neck (drawn as its across-flats width) then shank.
    g.rect(Layer::Outline, k, -v / 2.0, k + f, v / 2.0);
    shank(g, k + f, length, d / 2.0, 0.12 * d);
    centre_axis(g, -1.2 * th, length + 1.4 * th);
    let below = -dk.max(v) / 2.0 - 1.9 * th;
    g.dim_h(0.0, length, below, -d / 2.0, -d / 2.0, &format!("L={}", fmt(length)));
    g.dim_h(0.0, k, dk / 2.0 + 1.9 * th, dk / 2.0, dk / 2.0, &format!("k={}", fmt(k)));
    g.dim_v(-dk / 2.0, dk / 2.0, length + 2.0 * th, 0.0, length, &format!("dk={}", fmt(dk)));
    g.dim_h(k, k + f, v / 2.0 + 1.9 * th, v / 2.0, v / 2.0, &format!("f={}", fmt(f)));
}

// ---- 무두볼트 (KS B 1028 / ISO 4026~4029) -----------------------------------------------------

fn setscrew(g: &mut Draw, part: &Special, length: f64, th: f64) {
    let d = part.d;
    let t = part.t.unwrap_or(0.4 * d);
    let s = part.s.unwrap_or(0.5 * d);
    shank(g, 0.0, length, d / 2.0, 0.12 * d);
    // Hex socket at the left end (hidden: thin lines) with its 120° point.
    g.dashed(Layer::Thin, Vec2::new(0.0, s / 2.0), Vec2::new(t, s / 2.0), 1.2 * th, 0.5 * th);
    g.dashed(Layer::Thin, Vec2::new(0.0, -s / 2.0), Vec2::new(t, -s / 2.0), 1.2 * th, 0.5 * th);
    g.dashed(Layer::Thin, Vec2::new(t, s / 2.0), Vec2::new(t, -s / 2.0), 1.2 * th, 0.5 * th);
    g.dashed(Layer::Thin, Vec2::new(0.0, s / 2.0), Vec2::new(0.0, -s / 2.0), 1.2 * th, 0.5 * th);
    centre_axis(g, -1.2 * th, length + 1.4 * th);
    g.dim_h(0.0, length, -d / 2.0 - 1.9 * th, -d / 2.0, -d / 2.0, &format!("L={}", fmt(length)));
    g.dim_h(0.0, t, d / 2.0 + 1.9 * th, d / 2.0, d / 2.0, &format!("t={}", fmt(t)));
    g.dim_v(-d / 2.0, d / 2.0, length + 2.0 * th, length, length, &format!("d={}", fmt(d)));
}

// ---- 전산볼트 (DIN 975) -----------------------------------------------------------------------

fn threadedrod(g: &mut Draw, part: &Special, length: f64, th: f64) {
    let d = part.d;
    shank(g, 0.0, length, d / 2.0, 0.1 * d);
    centre_axis(g, -1.2 * th, length + 1.4 * th);
    // Broken-out length marks for long rods.
    if length > 300.0 {
        let xm = length * 0.5;
        for dy in [-d / 2.0, d / 2.0] {
            g.line(Layer::Thin, Vec2::new(xm - 1.5 * th, dy - 0.6 * th), Vec2::new(xm + 1.5 * th, dy + 0.6 * th));
        }
    }
    g.dim_h(0.0, length, -d / 2.0 - 1.9 * th, -d / 2.0, -d / 2.0, &format!("L={}", fmt(length)));
    g.dim_v(-d / 2.0, d / 2.0, length + 2.0 * th, length, length, &format!("d={}", fmt(d)));
}

// ---- 아이볼트 (DIN 580) ----------------------------------------------------------------------

fn eyebolt(g: &mut Draw, part: &Special, th: f64) {
    let d = part.d;
    let d2 = part.dk.unwrap_or(3.3 * d);
    let d3 = part.e.unwrap_or(6.0 * d);
    let d4 = part.dc.unwrap_or(d2);
    let e = part.w.unwrap_or(d);
    let h = part.h.unwrap_or(6.0 * d);
    let l = part.l.unwrap_or(2.2 * d);
    // Upright part: bearing face at y=0, threaded shank below, collar (d2 × e) on the face, eye ring
    // (outer d3, inner d4) centred at (0, cy) with its top at y = h. The ring is in the plane of the
    // view; only its arc outside the collar silhouette is drawn (the collar is in front of it).
    let cy = h - d3 / 2.0;
    let r3 = d3 / 2.0;
    let c = Vec2::new(0.0, cy);
    let collar_half = d2 / 2.0;
    let collar_top = e.min(h);
    // The ring outline disappears behind the collar where it passes inside the collar rectangle.
    let y_hidden_end = if collar_half < r3 { (cy - (r3 * r3 - collar_half * collar_half).sqrt()).min(collar_top) } else { collar_top };
    if cy - r3 < y_hidden_end - 1e-9 {
        let s = ((y_hidden_end - cy) / r3).clamp(-1.0, 1.0);
        let psi = s.asin().to_degrees();
        g.arc(Layer::Outline, c, r3, psi, 180.0 - psi, 60);
    } else {
        g.circle(Layer::Outline, c, r3, 60);
    }
    g.circle(Layer::Outline, c, d4 / 2.0, 48);
    // Collar: rectangle d2 wide, e tall, resting on the bearing face; its top edge is the visible
    // shoulder line where the eye emerges.
    g.rect(Layer::Outline, -collar_half, 0.0, collar_half, collar_top);
    // Threaded shank below the bearing face.
    g.rect(Layer::Outline, -d / 2.0, -l, d / 2.0, 0.0);
    // Centre lines: vertical bolt axis from below the shank tip to above the ring, plus a horizontal
    // crosshair through the ring centre.
    centre_axis_v(g, -l - 1.2 * th, h + 1.2 * th);
    centre_line_h(g, cy, -r3 - 1.2 * th, r3 + 1.2 * th);
    g.dim_v(-l, h, d3.max(d2) / 2.0 + 2.0 * th, 0.0, 0.0, &format!("h={}", fmt(h)));
    g.dim_v(-l, 0.0, -d3.max(d2) / 2.0 - 2.0 * th, -d / 2.0, 0.0, &format!("l={}", fmt(l)));
    g.dim_h(-d3 / 2.0, d3 / 2.0, h + 1.9 * th, cy, cy, &format!("d3={}", fmt(d3)));
}

// ---- 앵커볼트 (웨지 앵커) ---------------------------------------------------------------------

fn anchor(g: &mut Draw, part: &Special, length: f64, th: f64) {
    let d = part.d;
    let s = part.s.unwrap_or(1.8 * d);
    let ins = part.t.unwrap_or(3.0 * d);
    // Bolt head (nut + washer) at the top, shank down, expansion clip at the embedded end.
    g.rect(Layer::Outline, -s / 2.0, 0.0, s / 2.0, 0.8 * d);
    g.rect(Layer::Outline, -s * 0.6, -0.15 * d, s * 0.6, 0.0);
    g.rect(Layer::Outline, -d / 2.0, -length, d / 2.0, -0.15 * d);
    // Wedge cone + clip sleeve near the bottom.
    let y_top = -length + ins.min(length * 0.5);
    g.closed(
        Layer::Outline,
        &[
            Vec2::new(-d / 2.0, y_top),
            Vec2::new(d * 0.75, -length + 0.6 * d),
            Vec2::new(d * 0.75, -length + 0.2 * d),
            Vec2::new(-d / 2.0, -length + 0.2 * d),
        ],
    );
    // Upright part: vertical axis through the head (top at y = 0.8 d) and the embedded end.
    centre_axis_v(g, -length - 1.2 * th, 0.8 * d + 1.2 * th);
    g.dim_v(-length, 0.0, s * 0.6 + 2.0 * th, 0.0, 0.0, &format!("L={}", fmt(length)));
    g.dim_h(-s / 2.0, s / 2.0, 0.8 * d + 1.9 * th, 0.8 * d, 0.8 * d, &format!("s={}", fmt(s)));
}

// ---- 플랜지너트 (ISO 4161) -------------------------------------------------------------------

fn flangenut(g: &mut Draw, part: &Special, th: f64) {
    let d = part.d;
    let s = part.s.unwrap_or(1.6 * d);
    let e = part.e.unwrap_or(s * 1.16);
    let dc = part.dc.unwrap_or(2.2 * d);
    let m = part.m.unwrap_or(d);
    let c = part.t.unwrap_or(0.15 * d);
    let hex_h = (m - c).max(0.0);
    hex_nut_elevation(g, 0.0, hex_h, s, e);
    // Flange ring (across-flat height dc, thickness c) at the bearing end.
    g.rect(Layer::Outline, hex_h, -dc / 2.0, m, dc / 2.0);
    // Bore lines through the nut, hidden.
    let di = (d - 1.0825 * part.p) / 2.0;
    g.line(Layer::Thin, Vec2::new(-0.2 * th, di), Vec2::new(m + 0.2 * th, di));
    g.line(Layer::Thin, Vec2::new(-0.2 * th, -di), Vec2::new(m + 0.2 * th, -di));
    centre_axis(g, -1.2 * th, m + 1.4 * th);
    g.dim_h(0.0, m, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("m={}", fmt(m)));
    g.dim_v(-dc / 2.0, dc / 2.0, m + 2.0 * th, m, m, &format!("dc={}", fmt(dc)));
    g.dim_h(hex_h, m, -dc / 2.0 - 1.9 * th, -dc / 2.0, -dc / 2.0, &format!("c={}", fmt(c)));
}

// ---- 캡너트 (DIN 917) ------------------------------------------------------------------------

fn capnut(g: &mut Draw, part: &Special, th: f64) {
    let d = part.d;
    let s = part.s.unwrap_or(1.6 * d);
    let e = part.e.unwrap_or(s * 1.16);
    let dw = part.dw.unwrap_or(1.4 * d);
    let h = part.h.unwrap_or(1.5 * d);
    let t = part.t.unwrap_or(d).min(h);
    let hex_h = t;
    hex_nut_elevation(g, 0.0, hex_h, s, e);
    // Dome cap: half dome from the hex top (x=hex_h) to the crown at x=h.
    let dome_h = (h - hex_h).max(0.05 * d);
    let r = dw / 2.0;
    let mut pts = Vec::new();
    for i in 0..=20 {
        let a = PI / 2.0 + PI * (i as f64 / 20.0);
        pts.push(Vec2::new(hex_h + dome_h + dome_h * a.cos(), r * a.sin()));
    }
    g.closed(Layer::Outline, &pts);
    let di = (d - 1.0825 * part.p) / 2.0;
    g.line(Layer::Thin, Vec2::new(-0.2 * th, di), Vec2::new(t + 0.2 * th, di));
    g.line(Layer::Thin, Vec2::new(-0.2 * th, -di), Vec2::new(t + 0.2 * th, -di));
    centre_axis(g, -1.2 * th, h + 1.4 * th);
    g.dim_h(0.0, h, e / 2.0 + 1.9 * th, e / 2.0, e / 2.0, &format!("h={}", fmt(h)));
    g.dim_v(-e / 2.0, e / 2.0, h + 2.0 * th, 0.0, 0.0, &format!("e={}", fmt(e)));
}

// ---- 나비너트 (DIN 315) ----------------------------------------------------------------------

fn wingnut(g: &mut Draw, part: &Special, th: f64) {
    let d = part.d;
    let d2 = part.dk.unwrap_or(2.0 * d);
    let d3 = part.dc.unwrap_or(1.5 * d);
    let e = part.e.unwrap_or(5.0 * d);
    let g1 = part.t.unwrap_or(0.3 * d);
    let m = part.m.unwrap_or(d);
    let h = part.h.unwrap_or(1.8 * m);
    // Body: boss (d2 × m) with the collar (d3) at its base.
    let body_h = m.min(h);
    g.rect(Layer::Outline, -body_h / 2.0, -d2 / 2.0, body_h / 2.0, d2 / 2.0);
    g.rect(Layer::Outline, -h * 0.08, -d3 / 2.0, h * 0.08, d3 / 2.0);
    // Two wings: trapezoids from the boss side (x = ±m/2) out to the span e, thick g1.
    // The wing roots attach to the boss rectangle edge (body_h/2), not to the larger boss
    // diameter d2/2 — d2/2 left a 4 mm gap on M10 between body and wings.
    for sign in [-1.0_f64, 1.0] {
        let x0 = sign * body_h / 2.0;
        let x1 = sign * e / 2.0;
        let top = (h / 2.0) - 0.1 * h;
        let bot = top - m * 0.75;
        g.closed(Layer::Outline, &[Vec2::new(x0, top), Vec2::new(x1, top + 0.05 * h), Vec2::new(x1, top + 0.05 * h - g1 * 1.6), Vec2::new(x0, bot)]);
    }
    let di = (d - 1.0825 * part.p) / 2.0;
    g.line(Layer::Thin, Vec2::new(-body_h / 2.0 - 0.2 * th, di), Vec2::new(body_h / 2.0 + 0.2 * th, di));
    g.line(Layer::Thin, Vec2::new(-body_h / 2.0 - 0.2 * th, -di), Vec2::new(body_h / 2.0 + 0.2 * th, -di));
    // Thread axis runs horizontally through the body; only the axis is a centre line here.
    centre_axis(g, -e / 2.0 - 1.2 * th, e / 2.0 + 1.2 * th);
    g.dim_h(-e / 2.0, e / 2.0, -d2 / 2.0 - 1.9 * th, -d2 / 2.0, -d2 / 2.0, &format!("e={}", fmt(e)));
    g.dim_v(-d2 / 2.0, h / 2.0, e / 2.0 + 2.0 * th, 0.0, 0.0, &format!("h={}", fmt(h)));
}
