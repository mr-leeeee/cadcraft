//! The Multi-Plot sheet overlay on the model-space canvas: while the Multi-Plot dialog is open,
//! every model-space sheet of the dialog is outlined over the drawing with a translucent box and
//! a numbered badge at its visible top-left corner.
//!
//! The look tells the sheet's state apart: the row under the pointer or last clicked in the
//! dialog is highlighted in amber, a checked sheet has a teal outline and fill, and an unchecked
//! sheet stays in grey so it can be found and clicked again. A primary-button click on a badge
//! toggles that sheet's check box. Everything here is a screen overlay over the sheet list's
//! state: nothing touches the drawing, the selection or the undo history.

use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke};

use super::Xf;
use crate::CadApp;
use crate::managers::multiplot::{canvas_overlays, sheet_overlay_rects, toggle_sheet};

/// Outline and translucent fill of the sheet row under the pointer or last clicked in the dialog.
const HIGHLIGHT: Color32 = Color32::from_rgb(255, 170, 40);
fn highlight_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 170, 40, 44)
}
/// Outline and translucent fill of a checked sheet.
const CHECKED: Color32 = Color32::from_rgb(46, 196, 143);
fn checked_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(46, 196, 143, 26)
}
/// Outline and translucent fill of an unchecked sheet: still shown, but faint.
const UNCHECKED: Color32 = Color32::from_rgb(150, 154, 160);
fn unchecked_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(150, 154, 160, 16)
}
/// The number on a bright (amber or teal) badge.
const BADGE_INK: Color32 = Color32::from_rgb(20, 22, 26);
/// The number on a grey badge.
const BADGE_INK_MUTED: Color32 = Color32::from_rgb(236, 238, 240);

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
        let (stroke, fill, width, badge_fill, ink) = if o.highlighted {
            (HIGHLIGHT, highlight_fill(), 2.5, HIGHLIGHT, BADGE_INK)
        } else if o.checked {
            (CHECKED, checked_fill(), 1.5, CHECKED, BADGE_INK)
        } else {
            (UNCHECKED, unchecked_fill(), 1.0, UNCHECKED, BADGE_INK_MUTED)
        };
        p.rect_filled(rect, 2.0, fill);
        p.rect_stroke(rect, 2.0, Stroke::new(width, stroke), egui::StrokeKind::Middle);
        badges.push((badge, o.number, badge_fill, ink, o.highlighted));
    }
    // Badges after every box, so no sheet's fill covers another sheet's number.
    for (badge, number, fill, ink, highlighted) in badges {
        p.rect_filled(badge, 5.0, fill);
        if highlighted {
            p.rect_stroke(badge.expand(1.5), 6.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Outside);
        }
        p.text(badge.center(), Align2::CENTER_CENTER, number.to_string(), FontId::proportional(13.0), ink);
    }
}
