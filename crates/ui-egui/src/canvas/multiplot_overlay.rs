//! The Multi-Plot sheet overlay on the model-space canvas: while the Multi-Plot dialog is open,
//! every model-space sheet of the dialog is outlined over the drawing with a translucent box and
//! a numbered badge at its visible top-left corner.
//!
//! The look tells the sheet's state apart: a checked sheet is a bright teal outline, fill and
//! badge, while an unchecked sheet is a dim grey outline and badge with almost no fill, so a
//! toggle is obvious on the canvas itself. The row under the pointer in the dialog gets an amber
//! ring around the sheet and its badge without hiding that checked/unchecked look; the ring goes
//! as soon as the pointer leaves the sheet list. A primary-button click on a badge toggles that
//! sheet's check box. Everything here is a screen overlay over the sheet list's state: nothing
//! touches the drawing, the selection or the undo history.

use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke};

use super::Xf;
use crate::CadApp;
use crate::managers::multiplot::{canvas_overlays, sheet_overlay_rects, toggle_sheet};

/// Amber ring around the sheet row under the pointer in the dialog (kept outside the outline so
/// the checked/unchecked look inside stays readable).
const HOVER: Color32 = Color32::from_rgb(255, 170, 40);
/// Outline, fill and badge of a checked sheet: bright teal.
const CHECKED: Color32 = Color32::from_rgb(0, 196, 140);
fn checked_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(0, 196, 140, 64)
}
/// Outline of an unchecked sheet: muted grey.
const UNCHECKED: Color32 = Color32::from_rgb(130, 134, 140);
fn unchecked_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(130, 134, 140, 10)
}
/// Badge of an unchecked sheet: dark muted grey, clearly unlike the bright teal checked badge.
const UNCHECKED_BADGE: Color32 = Color32::from_rgb(76, 80, 88);
/// The number on a bright teal badge.
const BADGE_INK: Color32 = Color32::from_rgb(8, 24, 18);
/// The number on a muted grey badge.
const BADGE_INK_MUTED: Color32 = Color32::from_rgb(205, 209, 214);

/// Whether the Multi-Plot overlay is drawn on the canvas now: the dialog is open and the Model
/// tab (not a layout or a layout viewport) is shown.
fn active(app: &CadApp) -> bool {
    app.ui.dialog.as_deref() == Some("multiplot") && app.session.layout_space() == cadcraft_doc::Space::Model
}

/// The sheet whose number badge is at `pos`, or `None`.
pub(super) fn badge_at(app: &CadApp, ctx: &egui::Context, xf: &Xf, canvas: Rect, pos: Pos2) -> Option<usize> {
    if !active(app) {
        return None;
    }
    canvas_overlays(ctx).iter().rev().find_map(|o| {
        let (_, badge) = sheet_overlay_rects(xf, canvas, o.bounds)?;
        badge.contains(pos).then_some(o.index)
    })
}

/// A primary-button press on a badge: toggle that sheet's checked state. True when the press
/// landed on a badge and was used up here, so it never reaches the drawing, a drag or a command.
pub(super) fn click_badge(app: &CadApp, ctx: &egui::Context, xf: &Xf, canvas: Rect, pos: Pos2) -> bool {
    let Some(index) = badge_at(app, ctx, xf, canvas, pos) else { return false };
    toggle_sheet(ctx, index).is_some()
}

/// Whether a sheet badge is under `pos` (a double-click there must not start an edit).
pub(super) fn over_badge(app: &CadApp, ctx: &egui::Context, xf: &Xf, canvas: Rect, pos: Pos2) -> bool {
    badge_at(app, ctx, xf, canvas, pos).is_some()
}

/// Paint the Multi-Plot sheet boxes and their number badges over the model-space drawing.
pub(super) fn paint(app: &CadApp, ctx: &egui::Context, p: &egui::Painter, xf: &Xf, canvas: Rect) {
    if !active(app) {
        return;
    }
    let overlays = canvas_overlays(ctx);
    let mut badges = Vec::new();
    for o in &overlays {
        let Some((rect, badge)) = sheet_overlay_rects(xf, canvas, o.bounds) else { continue };
        let (stroke, fill, width, badge_fill, ink) = if o.checked {
            (CHECKED, checked_fill(), 2.5, CHECKED, BADGE_INK)
        } else {
            (UNCHECKED, unchecked_fill(), 1.0, UNCHECKED_BADGE, BADGE_INK_MUTED)
        };
        p.rect_filled(rect, 2.0, fill);
        p.rect_stroke(rect, 2.0, Stroke::new(width, stroke), egui::StrokeKind::Middle);
        if o.highlighted {
            p.rect_stroke(rect.expand(3.0), 4.0, Stroke::new(3.0, HOVER), egui::StrokeKind::Outside);
        }
        badges.push((badge, o.number, badge_fill, ink, o.highlighted));
    }
    // Badges after every box, so no sheet's fill covers another sheet's number.
    for (badge, number, fill, ink, highlighted) in badges {
        p.rect_filled(badge, 5.0, fill);
        if highlighted {
            p.rect_stroke(badge.expand(2.0), 6.0, Stroke::new(2.0, HOVER), egui::StrokeKind::Outside);
        }
        p.text(badge.center(), Align2::CENTER_CENTER, number.to_string(), FontId::proportional(13.0), ink);
    }
}
