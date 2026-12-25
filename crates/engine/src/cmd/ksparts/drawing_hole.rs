//! 1:1 mm 도면 지오메트리 — 홀·탭 (3차 패치): 평면도와 판 단면도.
//!
//! 평면도는 구멍을 원(또는 장공 윤곽)으로, 탭은 드릴 지름 실선 + 나사 바깥지름 가는 3/4 원(KS 내부나사
//! 제도)으로 그린다. 단면도는 판 두께 `T` 안의 구멍 단면(관통·블라인드 탭·카운터보어·카운터싱크·장공)을
//! 그린다. 기본값은 깨끗한 평면도 하나(외형선 + 중심선)이다.

use std::f64::consts::PI;

use cadcraft_geom::Vec2;

use super::drawing::{Draw, Layer, fmt, title_block};
use super::{HoleKind, HoleResult, HoleView};

/// Build the 1:1 drawing of a hole/tap.
pub(super) fn build_hole(res: &HoleResult) -> super::KsDrawing {
    let size = res.slot_len_mm.max(res.top_d).max(res.major_d).max(res.hole_d);
    let th = (size / 22.0).clamp(2.5, 8.0);
    let mut g = Draw::new(th, res.input.options);
    let plate_w = (res.hole_d.max(res.major_d).max(res.top_d) * 1.6).max(res.slot_len_mm.max(res.hole_d) * 0.9).max(20.0) / 2.0;
    match res.input.view {
        HoleView::Plan => plan(&mut g, res, 0.0, th, plate_w),
        HoleView::Section => section(&mut g, res, 0.0, th, plate_w),
        HoleView::Both => {
            let plan_r = res.slot_len_mm.max(res.hole_d).max(res.top_d).max(res.major_d) / 2.0;
            let gap = 2.5 * th + 0.15 * plan_r;
            plan(&mut g, res, 0.0, th, plate_w);
            section(&mut g, res, plan_r + gap + plate_w, th, plate_w);
        }
    }
    let mut lines = vec![res.title.clone()];
    lines.extend(res.summary.iter().skip(1).cloned());
    title_block(&mut g, &lines);
    g.finish()
}

/// Stadium outline (slot) centred at `(cx, 0)`, length `l` (overall) along x, width `w`.
fn slot_outline(g: &mut Draw, layer: Layer, cx: f64, w: f64, l: f64) {
    let r = w / 2.0;
    let half_centres = ((l - w) / 2.0).max(0.0);
    let mut pts = Vec::new();
    for i in 0..=16 {
        let a = -PI / 2.0 + PI * (i as f64 / 16.0);
        pts.push(Vec2::new(cx + half_centres + r * a.cos(), r * a.sin()));
    }
    for i in 0..=16 {
        let a = PI / 2.0 + PI * (i as f64 / 16.0);
        pts.push(Vec2::new(cx - half_centres + r * a.cos(), r * a.sin()));
    }
    g.closed(layer, &pts);
}

fn plan(g: &mut Draw, res: &HoleResult, cx: f64, th: f64, plate_w: f64) {
    let c = Vec2::new(cx, 0.0);
    if res.input.kind == HoleKind::Slot {
        slot_outline(g, Layer::Outline, cx, res.hole_d, res.slot_len_mm);
        if g.opts.include_center {
            let l2 = res.slot_len_mm / 2.0 + 1.2 * th;
            g.dashed(Layer::Center, Vec2::new(cx - l2, 0.0), Vec2::new(cx + l2, 0.0), 5.0 * th, 1.2 * th);
            g.dashed(Layer::Center, Vec2::new(cx, -res.hole_d / 2.0 - 1.2 * th), Vec2::new(cx, res.hole_d / 2.0 + 1.2 * th), 5.0 * th, 1.2 * th);
        }
        let below = -res.hole_d / 2.0 - 1.9 * th;
        g.dim_v(-res.hole_d / 2.0, res.hole_d / 2.0, cx + res.slot_len_mm / 2.0 + 2.0 * th, cx, cx, &format!("w={}", fmt(res.hole_d)));
        g.dim_h(cx - res.slot_len_mm / 2.0, cx + res.slot_len_mm / 2.0, below, 0.0, 0.0, &format!("L={}", fmt(res.slot_len_mm)));
        return;
    }
    let r = res.hole_d / 2.0;
    match res.input.kind {
        HoleKind::MTap | HoleKind::PipeTap => {
            g.circle(Layer::Outline, c, r, 48);
            // Internal thread: major diameter thin 3/4 circle (KS drawing practice).
            g.arc(Layer::Thin, c, res.major_d / 2.0, 0.0, 270.0, 48);
            // One crosshair covering the full major (thread) diameter.
            section_center_lines(g, cx, res.major_d / 2.0, th);
            g.dim_h(cx - r, cx + r, -res.major_d / 2.0 - 1.9 * th, -r, -r, &format!("drill Ø{}", fmt(res.hole_d)));
        }
        HoleKind::Counterbore | HoleKind::Countersink => {
            g.circle(Layer::Outline, c, res.top_d / 2.0, 56);
            g.circle(Layer::Thin, c, r, 48);
            section_center_lines(g, cx, res.top_d / 2.0, th);
            g.dim_h(cx - res.top_d / 2.0, cx + res.top_d / 2.0, -res.top_d / 2.0 - 1.9 * th, 0.0, 0.0, &format!("Ø{}", fmt(res.top_d)));
        }
        _ => {
            g.circle(Layer::Outline, c, r, 48);
            section_center_lines(g, cx, r, th);
            g.dim_h(cx - r, cx + r, -r - 1.9 * th, -r, -r, &format!("Ø{}", fmt(res.hole_d)));
        }
    }
    let _ = plate_w;
}

fn section_center_lines(g: &mut Draw, cx: f64, r: f64, th: f64) {
    if g.opts.include_center {
        let (dash, gap) = (5.0 * th, 1.2 * th);
        g.dashed(Layer::Center, Vec2::new(cx - r - 1.4 * th, 0.0), Vec2::new(cx + r + 1.4 * th, 0.0), dash, gap);
        g.dashed(Layer::Center, Vec2::new(cx, -r - 1.4 * th), Vec2::new(cx, r + 1.4 * th), dash, gap);
    }
}

/// Plate top/bottom outline interrupted at the opening half-width `r_top` (top) and `r_bot` (bottom).
#[allow(clippy::too_many_arguments)]
fn plate_outline(g: &mut Draw, cx: f64, w: f64, t: f64, r_top: f64, r_bot: f64) {
    let (x0, x1) = (cx - w, cx + w);
    // Top face (y = 0).
    g.line(Layer::Outline, Vec2::new(x0, 0.0), Vec2::new(cx - r_top, 0.0));
    g.line(Layer::Outline, Vec2::new(cx + r_top, 0.0), Vec2::new(x1, 0.0));
    // Bottom face (y = −t).
    g.line(Layer::Outline, Vec2::new(x0, -t), Vec2::new(cx - r_bot, -t));
    g.line(Layer::Outline, Vec2::new(cx + r_bot, -t), Vec2::new(x1, -t));
    // Cut faces at the plate edges.
    g.line(Layer::Outline, Vec2::new(x0, 0.0), Vec2::new(x0, -t));
    g.line(Layer::Outline, Vec2::new(x1, 0.0), Vec2::new(x1, -t));
}

fn section(g: &mut Draw, res: &HoleResult, cx: f64, th: f64, w: f64) {
    let t = res.input.thickness;
    let rd = res.hole_d / 2.0;
    match res.input.kind {
        HoleKind::MTap | HoleKind::PipeTap => {
            let rm = res.major_d / 2.0;
            let depth = res.depth.min(t);
            let through = (t - depth).abs() < 1e-9;
            if through {
                plate_outline(g, cx, w, t, rm, rm);
                // Tooth crest lines at the major diameter, hole walls at the tap drill.
                g.line(Layer::Outline, Vec2::new(cx - rm, 0.0), Vec2::new(cx - rm, -t));
                g.line(Layer::Outline, Vec2::new(cx + rm, 0.0), Vec2::new(cx + rm, -t));
                g.line(Layer::Thin, Vec2::new(cx - rd, 0.0), Vec2::new(cx - rd, -t));
                g.line(Layer::Thin, Vec2::new(cx + rd, 0.0), Vec2::new(cx + rd, -t));
            } else {
                plate_outline(g, cx, w, t, rm, 0.0);
                // Tap drill hole with its 118° point.
                let tip = 0.3 * res.hole_d;
                g.line(Layer::Outline, Vec2::new(cx - rd, 0.0), Vec2::new(cx - rd, -depth));
                g.line(Layer::Outline, Vec2::new(cx + rd, 0.0), Vec2::new(cx + rd, -depth));
                g.line(Layer::Outline, Vec2::new(cx - rd, -depth), Vec2::new(cx, -depth - tip));
                g.line(Layer::Outline, Vec2::new(cx + rd, -depth), Vec2::new(cx, -depth - tip));
                // Thread: major diameter thin lines and the end of thread.
                g.line(Layer::Thin, Vec2::new(cx - rm, 0.0), Vec2::new(cx - rm, -depth));
                g.line(Layer::Thin, Vec2::new(cx + rm, 0.0), Vec2::new(cx + rm, -depth));
                g.line(Layer::Thin, Vec2::new(cx - rm, -depth), Vec2::new(cx + rm, -depth));
            }
            let below = -t - 1.9 * th;
            g.dim_h(cx - w, cx + w, below, -t, -t, &format!("T={}", fmt(t)));
            if !through {
                g.dim_v(-depth, 0.0, cx + w + 2.0 * th, cx, cx, &format!("탭 깊이 {}", fmt(depth)));
            }
        }
        HoleKind::Counterbore => {
            let rt = res.top_d / 2.0;
            plate_outline(g, cx, w, t, rt, rd);
            g.line(Layer::Outline, Vec2::new(cx - rt, 0.0), Vec2::new(cx - rt, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx + rt, 0.0), Vec2::new(cx + rt, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx - rt, -res.top_depth), Vec2::new(cx - rd, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx + rt, -res.top_depth), Vec2::new(cx + rd, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx - rd, -res.top_depth), Vec2::new(cx - rd, -t));
            g.line(Layer::Outline, Vec2::new(cx + rd, -res.top_depth), Vec2::new(cx + rd, -t));
            let below = -t - 1.9 * th;
            g.dim_h(cx - w, cx + w, below, -t, -t, &format!("T={}", fmt(t)));
            g.dim_v(-res.top_depth, 0.0, cx + w + 2.0 * th, cx, cx, &format!("↧{}", fmt(res.top_depth)));
            g.dim_h(cx - rt, cx + rt, 1.9 * th, 0.0, 0.0, &format!("Ø{}", fmt(res.top_d)));
        }
        HoleKind::Countersink => {
            let rt = res.top_d / 2.0;
            plate_outline(g, cx, w, t, rt, rd);
            g.line(Layer::Outline, Vec2::new(cx - rt, 0.0), Vec2::new(cx - rd, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx + rt, 0.0), Vec2::new(cx + rd, -res.top_depth));
            g.line(Layer::Outline, Vec2::new(cx - rd, -res.top_depth), Vec2::new(cx - rd, -t));
            g.line(Layer::Outline, Vec2::new(cx + rd, -res.top_depth), Vec2::new(cx + rd, -t));
            let below = -t - 1.9 * th;
            g.dim_h(cx - w, cx + w, below, -t, -t, &format!("T={}", fmt(t)));
            g.dim_h(cx - rt, cx + rt, 1.9 * th, 0.0, 0.0, &format!("Ø{}×90°", fmt(res.top_d)));
        }
        HoleKind::Slot => {
            let r = res.hole_d / 2.0;
            plate_outline(g, cx, w, t, r, r);
            g.line(Layer::Outline, Vec2::new(cx - r, 0.0), Vec2::new(cx - r, -t));
            g.line(Layer::Outline, Vec2::new(cx + r, 0.0), Vec2::new(cx + r, -t));
            let below = -t - 1.9 * th;
            g.dim_h(cx - w, cx + w, below, -t, -t, &format!("T={}", fmt(t)));
            g.dim_h(cx - r, cx + r, 1.9 * th, 0.0, 0.0, &format!("w={}", fmt(res.hole_d)));
        }
        HoleKind::Through => {
            plate_outline(g, cx, w, t, rd, rd);
            g.line(Layer::Outline, Vec2::new(cx - rd, 0.0), Vec2::new(cx - rd, -t));
            g.line(Layer::Outline, Vec2::new(cx + rd, 0.0), Vec2::new(cx + rd, -t));
            let below = -t - 1.9 * th;
            g.dim_h(cx - w, cx + w, below, -t, -t, &format!("T={}", fmt(t)));
            g.dim_h(cx - rd, cx + rd, 1.9 * th, 0.0, 0.0, &format!("Ø{}", fmt(res.hole_d)));
        }
    }
    // Break-line marks at the plate edges (local detail section).
    let _ = PI;
}
