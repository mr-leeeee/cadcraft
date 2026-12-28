//! The Multi-Plot dialog (MULTIPLOT): batch plotting several sheets to PDF or a system printer.
//!
//! The dialog lists layouts and sheet frames found in model space (`PDFBOOK`'s frame search),
//! lets the user pick the frames, check the sheets to plot and edit their paper, orientation and
//! device, preview a sheet in a large window, and save either one PDF per checked sheet or the
//! checked sheets as one merged multi-page PDF (layouts on their saved page setups, or model
//! sheets as pages of their frames). Print sends the checked sheets to a system printer, but
//! only after a confirmation that freezes the printer, copies, print paper and each sheet's plot
//! settings when Print is pressed and is refused when the drawing, the dialog, the print paper or
//! the sheets change in between. Every plot goes through the engine's `plot` command, so the
//! dialog only reads the drawing and changes it through the same commands.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_doc::{DevicePaper, PageSetup, PlotterConfig};
use cadcraft_engine::cmd::plotters::MAX_COPIES;
use cadcraft_engine::cmd::{Frame, FrameFindOptions, frame_books_with_options, publish_file_parts};
use cadcraft_geom::Bounds2;
use egui::TextureHandle;
use serde_json::{Value, json};

use super::{Action, CadApp, PageChoices, apply_page_change, device_label, no_drawing, set_temp, style_label, temp};
use crate::Pick;

/// Bumped each time MULTIPLOT opens its dialog, so it starts again with an empty sheet list.
static MULTIPLOT_GEN: AtomicU32 = AtomicU32::new(0);

const MULTIPLOT_STATE_KEY: &str = "multiplot_state";

/// Most sheet frames one "Find Frames" search lists.
const MAX_FRAME_SHEETS: usize = 200;

/// Where a sheet comes from.
#[derive(Clone)]
enum SheetSource {
    /// A paper-space layout, by name.
    Layout(String),
    /// A model-space rectangle: the whole model extents, a plot window or a sheet frame.
    ModelWindow(Bounds2),
    /// A sheet frame found in model space (closed polyline on a standard paper).
    ModelFrame(Bounds2),
}

/// One sheet entry in the Multi-Plot dialog.
#[derive(Clone)]
struct MultiPlotSheet {
    enabled: bool,
    source: SheetSource,
    /// The sheet's page setup (paper, orientation, margins, device, plot style).
    page: PageSetup,
    preview_texture: Option<TextureHandle>,
}

/// The Multi-Plot dialog's settings until it closes.
#[derive(Clone)]
struct MultiPlotState {
    generation: u32,
    /// The drawing it was opened on: another drawing opens the dialog afresh.
    uid: Option<u64>,
    sheets: Vec<MultiPlotSheet>,
    frame_height: f64,
    unit: f64,
    /// Only frames on this layer are found; empty searches every layer.
    layer_filter: String,
    /// One paper size for every sheet ("Paper for all"), applied to existing sheets and to
    /// frames found later; `None` ("Auto") matches each frame's own size.
    fixed_paper: Option<String>,
    output_path: String,
    /// Match only frames of exactly `frame_height` mm on a standard paper.
    exact_match: bool,
    aspect_tolerance: f64,
    /// Smallest frame side accepted (mm); 0 means no lower bound.
    min_size_mm: f64,
    /// Largest frame side accepted (mm); 0 means no upper bound (large sheets such as 60,000 mm are found too).
    max_size_mm: f64,
    /// The sheet row under the pointer in the dialog, highlighted on the canvas while hovered.
    hovered_sheet: Option<usize>,
    /// The help panel below the toolbar is open.
    show_help: bool,
    show_preview_modal: bool,
    preview_modal_sheet: Option<usize>,
    /// The system printer Print sends to (empty until one is chosen).
    print_printer: String,
    /// Copies of each sheet a print sends (1..=[`MAX_COPIES`]).
    print_copies: u32,
    /// Paper a print forces on every checked sheet (fitted to it), or `None` for "Sheet size"
    /// (each sheet's own paper, matched to the printer's paper of the same size).
    print_paper: Option<String>,
    /// A print waiting for its confirmation: Print froze it, Confirm Print or Cancel ends it.
    pending_print: Option<PendingPrint>,
}

/// The output button pressed in the dialog.
#[derive(Clone, Copy)]
enum MultiPlotOutput {
    /// One PDF file per checked sheet.
    Individual,
    /// One multi-page PDF of the checked layouts, or of the checked model-space sheets.
    Merged,
}

/// The paper-and-orientation summary and the fixed `plot` call of one checked sheet in a print
/// waiting for confirmation.
#[derive(Clone, Debug, PartialEq)]
struct PrintPlanSheet {
    /// The sheet's name in the list: its layout name or model-space rectangle.
    name: String,
    /// The paper as the confirmation shows it.
    paper: String,
    /// Landscape (else portrait).
    landscape: bool,
    /// The fixed `plot` parameters for this sheet: printer, copies, paper, window or layout.
    params: Value,
}

/// A print frozen when Print was pressed: the dialog, drawing and checked sheets it was made
/// from, the printer, copies and print paper chosen, and one fixed plot call per checked sheet.
/// Confirm Print prints it only while all of these still match; Cancel drops it.
#[derive(Clone, Debug, PartialEq)]
struct PendingPrint {
    generation: u32,
    uid: Option<u64>,
    revision: u64,
    printer: String,
    copies: u32,
    /// `None` for "Sheet size", else the printer paper every sheet was fitted to.
    print_paper: Option<String>,
    plan: Vec<PrintPlanSheet>,
}

/// Buttons pressed in a frame of the dialog, handled after it is drawn.
#[derive(Default)]
struct MultiPlotFlags {
    find_frames: bool,
    preview_all: bool,
    close: bool,
    save_each: bool,
    save_merged: bool,
    print: bool,
}

/// Serializes tests that open or draw the Multi-Plot dialog, because the dialog's generation
/// counter is process-wide; a concurrent `open` would reset another test's dialog state.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Open the Multi-Plot dialog from the command line, a menu or the Plot dialog.
pub(super) fn open(app: &mut CadApp) {
    MULTIPLOT_GEN.fetch_add(1, Ordering::Relaxed);
    app.ui.dialog = Some("multiplot".into());
}

/// The drawing the dialog is on, for its saved state.
fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

/// One frame's page setup: a plot window on the frame, fitted to its paper. A frame matching no
/// standard paper gets a sheet of its own size.
fn frame_page(frame: &Frame, unit: f64) -> PageSetup {
    let mut page = PageSetup {
        plot_area: "window".into(),
        scale_to_fit: true,
        center: true,
        paper: frame.paper.to_string(),
        landscape: frame.landscape,
        ..PageSetup::default()
    };
    if let Some(ps) = cadcraft_render::paper_size(frame.paper) {
        page.paper = ps.name.into();
        page.width_mm = ps.width_mm;
        page.height_mm = ps.height_mm;
        page.margins_mm = ps.margins_mm();
    } else {
        let (w, h) = ((frame.window.width() * unit).abs(), (frame.window.height() * unit).abs());
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            // The sheet is kept portrait with an orientation flag: a wide frame (500 x 100 mm)
            // keeps its landscape orientation instead of printing on portrait paper.
            page.landscape = w > h;
            let (w, h) = (w.min(h), w.max(h));
            page.paper = format!("User ({w:.2} x {h:.2} MM)");
            page.width_mm = w;
            page.height_mm = h;
        }
    }
    page
}

/// A layout's sheet.
fn layout_sheet(name: &str, page: &PageSetup) -> MultiPlotSheet {
    MultiPlotSheet { enabled: true, source: SheetSource::Layout(name.to_string()), page: page.clone(), preview_texture: None }
}

/// A model-space sheet (the model extents, a frame) with its rectangle in model space.
fn model_sheet(page: PageSetup, bounds: Bounds2, frame: bool) -> MultiPlotSheet {
    let source = if frame { SheetSource::ModelFrame(bounds) } else { SheetSource::ModelWindow(bounds) };
    MultiPlotSheet { enabled: true, source, page, preview_texture: None }
}

/// The state a new dialog starts with: no sheets yet. Find Frames lists the sheet frames found
/// in model space and Add Layouts lists the drawing's layouts.
fn default_state(generation: u32, uid: Option<u64>) -> MultiPlotState {
    MultiPlotState {
        generation,
        uid,
        sheets: Vec::new(),
        frame_height: 297.0,
        unit: 1.0,
        layer_filter: "paper".into(),
        fixed_paper: None,
        output_path: String::new(),
        exact_match: false,
        aspect_tolerance: 0.3,
        min_size_mm: 50.0,
        // 0 = no upper bound, so a large drawing (50,000 mm and over) is found without editing the limit.
        max_size_mm: 0.0,
        hovered_sheet: None,
        show_help: false,
        show_preview_modal: false,
        preview_modal_sheet: None,
        print_printer: String::new(),
        print_copies: 1,
        print_paper: None,
        pending_print: None,
    }
}

/// Set `paper` on every sheet in the list (the "Paper for all" choice) and drop previews drawn
/// on the old paper. `None` ("Auto") leaves the sheets as they are.
fn apply_paper_to_sheets(sheets: &mut [MultiPlotSheet], paper: Option<&str>) {
    let Some(paper) = paper else { return };
    for sheet in sheets.iter_mut() {
        if sheet.page.paper != paper {
            apply_page_change(&mut sheet.page, "paper", &json!(paper));
            sheet.preview_texture = None;
        }
    }
}

/// Add every layout not already listed as a sheet.
fn add_layout_sheets(sheets: &mut Vec<MultiPlotSheet>, layouts: &[(String, PageSetup)]) -> usize {
    let existing: std::collections::HashSet<String> = sheets
        .iter()
        .filter_map(|s| match &s.source {
            SheetSource::Layout(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut added = 0;
    for (name, page) in layouts {
        if !existing.contains(name) {
            sheets.push(layout_sheet(name, page));
            added += 1;
        }
    }
    added
}

/// Replace the frames of the last search with the found ones (so pressing Find Frames again
/// does not list every frame twice) and cap the list at [`MAX_FRAME_SHEETS`]. With a fixed paper
/// the found frames get that paper instead of the one matched to each frame. Returns how many
/// were added and whether the cap cut the search short.
fn add_frame_sheets(sheets: &mut Vec<MultiPlotSheet>, books: &[Vec<Frame>], unit: f64, fixed_paper: Option<&str>) -> (usize, bool) {
    sheets.retain(|s| !matches!(s.source, SheetSource::ModelFrame(_)));
    let mut added = 0;
    let mut capped = false;
    for f in books.iter().flatten() {
        if added >= MAX_FRAME_SHEETS {
            capped = true;
            break;
        }
        let mut page = frame_page(f, unit);
        // A fixed "Paper for all" sets the paper; the frame keeps its window and orientation.
        if let Some(paper) = fixed_paper {
            apply_page_change(&mut page, "paper", &json!(paper));
        }
        sheets.push(model_sheet(page, f.window, true));
        added += 1;
    }
    (added, capped)
}

/// Handle "Find Frames": search model space with the dialog's frame options and add what it finds.
fn handle_find_frames(app: &mut CadApp, st: &mut MultiPlotState) {
    let layer_filter = Some(st.layer_filter.trim().to_string()).filter(|l| !l.is_empty());
    let opts = FrameFindOptions {
        frame_height: st.exact_match.then_some(st.frame_height),
        height_tolerance: if st.exact_match { 0.0005 } else { 10.0 },
        // Exact size only ignores the flexible size range (the controls are hidden too).
        min_size_mm: if st.exact_match { 0.0 } else { st.min_size_mm },
        max_size_mm: if st.exact_match { 0.0 } else { st.max_size_mm },
        find_all_rectangles: !st.exact_match,
        aspect_tolerance: st.aspect_tolerance,
        unit: st.unit,
        layer_filter,
    };
    let unit = st.unit;
    let found = match app.session.doc() {
        Ok(d) => frame_books_with_options(d, opts),
        Err(e) => {
            app.session.echo(e.to_string());
            return;
        }
    };
    let (books, skipped) = found;
    let fixed_paper = st.fixed_paper.clone();
    let (added, capped) = add_frame_sheets(&mut st.sheets, &books, unit, fixed_paper.as_deref());
    if skipped > 0 {
        app.session.echo(crate::tf!("Skipped {n} frames (size/aspect mismatch)", n = skipped));
    }
    if capped {
        app.session.echo(crate::tf!("Only the first {n} frames are listed", n = MAX_FRAME_SHEETS));
    }
    app.session.echo(crate::tf!("Added {n} sheet(s)", n = added));
}

/// The name shown for a sheet's source in the sheet list.
fn sheet_source_label(source: &SheetSource) -> String {
    match source {
        SheetSource::Layout(name) => format!("📄 {name}"),
        SheetSource::ModelWindow(b) => crate::tf!(
            "🖼 Model: Window ({x0},{y0})-({x1},{y1})",
            x0 = format!("{:.0}", b.min.x),
            y0 = format!("{:.0}", b.min.y),
            x1 = format!("{:.0}", b.max.x),
            y1 = format!("{:.0}", b.max.y)
        ),
        SheetSource::ModelFrame(b) => crate::tf!(
            "📐 Model: Frame ({x0},{y0})-({x1},{y1})",
            x0 = format!("{:.0}", b.min.x),
            y0 = format!("{:.0}", b.min.y),
            x1 = format!("{:.0}", b.max.x),
            y1 = format!("{:.0}", b.max.y)
        ),
    }
}

/// Size (points) of a sheet's number badge on the canvas.
const BADGE_SIZE: f32 = 22.0;
/// Gap (points) between the visible corner of a sheet and its badge.
const BADGE_INSET: f32 = 4.0;

/// A model-space sheet drawn over the canvas while the Multi-Plot dialog is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SheetOverlay {
    /// Position in the dialog's sheet list.
    pub(crate) index: usize,
    /// 1-based badge number among the model-space sheets.
    pub(crate) number: usize,
    /// The sheet's rectangle in model space.
    pub(crate) bounds: Bounds2,
    /// Whether the sheet is checked for plotting.
    pub(crate) checked: bool,
    /// Whether the sheet's dialog row is hovered.
    pub(crate) highlighted: bool,
}

/// The model-space sheets to draw on the canvas while the dialog is open: every `ModelWindow`
/// and `ModelFrame` sheet, with a rectangle in model space, numbered 1.. among themselves.
pub(crate) fn canvas_overlays(ctx: &egui::Context) -> Vec<SheetOverlay> {
    let Some(st) = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY) else { return Vec::new() };
    let mut out = Vec::new();
    for (index, s) in st.sheets.iter().enumerate() {
        let bounds = match &s.source {
            SheetSource::Layout(_) => continue,
            SheetSource::ModelWindow(b) | SheetSource::ModelFrame(b) => *b,
        };
        out.push(SheetOverlay { index, number: out.len() + 1, bounds, checked: s.enabled, highlighted: st.hovered_sheet == Some(index) });
    }
    out
}

/// Toggle the checked state of a sheet of the open Multi-Plot dialog (a canvas badge click).
/// Returns the new state, or `None` when there is no such sheet.
pub(crate) fn toggle_sheet(ctx: &egui::Context, index: usize) -> Option<bool> {
    let mut st = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY)?;
    let sheet = st.sheets.get_mut(index)?;
    sheet.enabled = !sheet.enabled;
    let enabled = sheet.enabled;
    set_temp(ctx, MULTIPLOT_STATE_KEY, st);
    // The canvas is painted before the dialog in a frame; ask for the next frame at once so the
    // badge and the row checkbox show the new state without waiting for another input event.
    ctx.request_repaint();
    Some(enabled)
}

/// Run the dialog's "Find Frames" search on its stored state, as pressing the button does.
/// Used by the canvas test to list sheets without a pointer click on the dialog.
#[cfg(test)]
pub(crate) fn find_frames_on_stored_state(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY) else { return };
    handle_find_frames(app, &mut st);
    set_temp(ctx, MULTIPLOT_STATE_KEY, st);
}

/// A model-space sheet's rectangle on screen and the number badge at the top-left of the part
/// inside `canvas` (so the badge stays reachable when the sheet is panned partly off the view).
/// `None` when the sheet is off screen or its coordinates are not finite.
pub(crate) fn sheet_overlay_rects(xf: &crate::canvas::Xf, canvas: egui::Rect, bounds: Bounds2) -> Option<(egui::Rect, egui::Rect)> {
    let rect = egui::Rect::from_two_pos(
        xf.to_screen(cadcraft_geom::Vec2::new(bounds.min.x, bounds.max.y)),
        xf.to_screen(cadcraft_geom::Vec2::new(bounds.max.x, bounds.min.y)),
    );
    if !rect.is_finite() {
        return None;
    }
    let visible = rect.intersect(canvas);
    if visible.width() < 1.0 || visible.height() < 1.0 {
        return None;
    }
    let badge = egui::Rect::from_min_size(visible.left_top() + egui::vec2(BADGE_INSET, BADGE_INSET), egui::vec2(BADGE_SIZE, BADGE_SIZE));
    Some((rect, badge))
}

/// The `plot` parameters for one sheet: its page setup, and for a model-space sheet its window.
fn multiplot_sheet_params(sheet: &MultiPlotSheet) -> Option<Value> {
    let page = &sheet.page;
    let mut p = json!({
        "landscape": page.landscape,
        "fit": page.scale_to_fit,
        "lineweights": page.lineweights,
        "plotTransparency": page.plot_transparency,
        "device": device_label(page),
    });
    let o = p.as_object_mut()?;
    if super::custom_sheet(page) {
        // Its device, size and margins: no paper has its name.
        o.insert("width".into(), json!(page.width_mm));
        o.insert("height".into(), json!(page.height_mm));
        o.insert("margins".into(), json!(page.margins_mm));
    } else {
        o.insert("paper".into(), json!(page.paper));
    }
    match &sheet.source {
        SheetSource::Layout(name) => {
            o.insert("layout".into(), json!(name));
            if style_label(page) != "None" {
                o.insert("plotStyleTable".into(), json!(style_label(page)));
            }
            // The layout's saved fixed scale (fit: false only means 1:1 when no scale is given).
            if !page.scale_to_fit {
                o.insert("scale".into(), json!(page.scale));
            }
        }
        SheetSource::ModelWindow(b) | SheetSource::ModelFrame(b) => {
            o.insert("layout".into(), json!("Model"));
            o.insert("plotArea".into(), json!("window"));
            o.insert("window".into(), json!([[b.min.x, b.min.y], [b.max.x, b.max.y]]));
            o.insert("center".into(), json!(page.center));
            o.insert("plotStyleTable".into(), json!(style_label(page)));
            if !page.scale_to_fit {
                o.insert("scale".into(), json!(page.scale));
            }
        }
    }
    Some(p)
}

/// The preview resolution of `page`: `max_px` across the sheet's long side, within the PNG
/// plotter's 50–300 dpi range.
fn preview_dpi(page: &PageSetup, max_px: f64) -> f64 {
    let long_mm = if page.width_mm.is_finite() && page.height_mm.is_finite() && page.width_mm > 0.0 && page.height_mm > 0.0 {
        page.width_mm.max(page.height_mm)
    } else {
        297.0
    };
    (max_px / (long_mm / 25.4)).clamp(50.0, 300.0)
}

/// A preview image of one sheet (a PNG plotted through the engine), at most about `max_px` pixels
/// on its long side.
fn generate_preview(app: &mut CadApp, params: &Value, page: &PageSetup, max_px: f64) -> Result<egui::ColorImage, String> {
    let dpi = preview_dpi(page, max_px);
    let mut p = params.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("path");
        // The device is off for a preview, so the sheet goes by its own size and margins: a
        // plotter's paper has no standard paper name under "None".
        o.insert("device".into(), json!("None"));
        o.insert("output".into(), json!("png"));
        o.insert("resolution".into(), json!(dpi));
        o.remove("paper");
        o.insert("width".into(), json!(page.width_mm));
        o.insert("height".into(), json!(page.height_mm));
        o.insert("margins".into(), json!(page.margins_mm));
    }
    let r = app.session.execute("plot", &p).map_err(|e| e.to_string())?;
    let png = r
        .get("data")
        .and_then(Value::as_str)
        .and_then(cadcraft_engine::cmd::file::base64_decode)
        .ok_or_else(|| "the preview has no image".to_string())?;
    let img = cadcraft_io::raster::decode(&png).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    // The PNG plotter draws no lower than 50 dpi, so a very large sheet comes out bigger than
    // asked: shrink it to max_px on its long side, which is all the preview shows.
    if f64::from(w.max(h)) <= max_px {
        return Ok(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.rgba()));
    }
    let k = max_px / f64::from(w.max(h));
    let fit = |v: u32| ((f64::from(v) * k).round() as u32).clamp(1, u32::MAX);
    let full = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(w, h, img.rgba()).ok_or("the preview is not an image")?;
    let small = image::imageops::resize(&full, fit(w), fit(h), image::imageops::FilterType::Triangle);
    Ok(egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw()))
}

/// Generate (or regenerate) a sheet's preview texture.
fn refresh_preview(app: &mut CadApp, ctx: &egui::Context, sheet: &mut MultiPlotSheet, index: usize, max_px: f64) {
    let Some(params) = multiplot_sheet_params(sheet) else { return };
    match generate_preview(app, &params, &sheet.page, max_px) {
        Ok(image) => {
            sheet.preview_texture = Some(ctx.load_texture(format!("mp_preview_{index}"), image, egui::TextureOptions::LINEAR));
        }
        Err(e) => app.session.echo(crate::tf!("Preview failed: {error}", error = e)),
    }
}

/// One PDF path per checked sheet, named `<stem>_<part>.pdf` beside `base`. Each sheet's part
/// is its layout name, or `Model_1`, `Model_2`… for model-space sheets; PUBLISH's naming rules
/// (sanitized, reserved without case across the whole batch) keep a layout named `Model_1` and
/// the first Model sheet from sharing a file.
fn multiplot_individual_paths(base: &str, sheets: &[MultiPlotSheet]) -> Vec<String> {
    let pb = std::path::Path::new(base);
    let stem = pb.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("MultiPlot");
    let dir = pb.parent().filter(|p| !p.as_os_str().is_empty()).map(PathBuf::from).unwrap_or_default();
    let mut model_count = 0;
    let names: Vec<String> = sheets
        .iter()
        .filter(|s| s.enabled)
        .map(|s| match &s.source {
            SheetSource::Layout(name) => name.clone(),
            SheetSource::ModelWindow(_) | SheetSource::ModelFrame(_) => {
                model_count += 1;
                format!("Model_{model_count}")
            }
        })
        .collect();
    publish_file_parts(&names).into_iter().map(|part| dir.join(format!("{stem}_{part}.pdf")).to_string_lossy().to_string()).collect()
}

/// How the checked sheets go into one merged multi-page PDF.
#[derive(Debug, PartialEq)]
enum MergedPlan {
    /// All checked sheets are layouts: one page per layout name, on each layout's saved page setup.
    Layouts(Vec<String>),
    /// All checked sheets are model-space sheets: one `pages` entry per sheet (its window, paper
    /// and orientation), as PDFBOOK plots a row of frames into one PDF.
    ModelPages(Vec<Value>),
    /// Checked layouts and model-space sheets together: only one kind fits in one PDF.
    Mixed,
    /// A checked model sheet is on a paper of its own size, which the `pages` list has no name
    /// for: it saves individually (by its width and height) but not merged.
    CustomPaper,
    /// No sheet is checked.
    Nothing,
}

/// What the checked sheets make of one merged multi-page PDF.
fn merged_pdf_plan(sheets: &[MultiPlotSheet]) -> MergedPlan {
    let enabled: Vec<&MultiPlotSheet> = sheets.iter().filter(|s| s.enabled).collect();
    if enabled.is_empty() {
        return MergedPlan::Nothing;
    }
    let layouts: Vec<String> = enabled
        .iter()
        .filter_map(|s| match &s.source {
            SheetSource::Layout(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    if layouts.len() == enabled.len() {
        return MergedPlan::Layouts(layouts);
    }
    if !layouts.is_empty() {
        return MergedPlan::Mixed;
    }
    let mut pages = Vec::with_capacity(enabled.len());
    for s in &enabled {
        let bounds = match &s.source {
            SheetSource::ModelWindow(b) | SheetSource::ModelFrame(b) => *b,
            SheetSource::Layout(_) => return MergedPlan::Mixed,
        };
        // The `pages` list names each page by a standard paper; a sheet of the user's own size
        // has no such name (individual save plots it by its width and height instead).
        if cadcraft_render::paper_size(&s.page.paper).is_none() {
            return MergedPlan::CustomPaper;
        }
        pages.push(json!({
            "window": [[bounds.min.x, bounds.min.y], [bounds.max.x, bounds.max.y]],
            "paper": s.page.paper,
            "landscape": s.page.landscape,
        }));
    }
    MergedPlan::ModelPages(pages)
}

/// Why the checked sheets cannot go into one merged multi-page PDF; `None` when they can
/// (layouts only, or model-space sheets only on standard papers).
fn merged_refusal(plan: MergedPlan) -> Option<String> {
    match plan {
        MergedPlan::Mixed => Some(
            crate::tl!("Merged PDF cannot mix layouts and model sheets: check only layouts or only model sheets, or use Save Individual PDFs.")
                .to_string(),
        ),
        MergedPlan::CustomPaper => Some(
            crate::tl!("Merged model PDF needs a standard paper on every sheet: choose a standard paper for all sheets or use Save Individual PDFs.")
                .to_string(),
        ),
        MergedPlan::Nothing => Some(crate::tl!("No sheets to plot (none checked)").to_string()),
        MergedPlan::Layouts(_) | MergedPlan::ModelPages(_) => None,
    }
}

/// The `plot` parameters of one merged multi-page PDF of the checked sheets, or the message
/// saying why they cannot be merged.
fn merged_plot_params(base: &str, sheets: &[MultiPlotSheet]) -> Result<Value, String> {
    match merged_pdf_plan(sheets) {
        MergedPlan::Layouts(names) => Ok(json!({ "layouts": names, "path": base })),
        // Model sheets: one page per sheet, as PDFBOOK plots a row of frames — each frame fitted
        // to its own paper and centred, with the whole sheet printable.
        MergedPlan::ModelPages(pages) => Ok(json!({ "layout": "Model", "pages": pages, "margins": [0, 0, 0, 0], "path": base })),
        plan => Err(merged_refusal(plan).unwrap_or_default()),
    }
}

/// Whether `path` names a PDF file: Multi-Plot writes PDFs only, and `plot` takes its format
/// from the extension.
fn is_pdf_path(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Save the checked sheets through the `plot` command: one PDF each, or the checked sheets
/// merged (layouts on each layout's own saved page setup, or model sheets as pages of their
/// frames). Returns whether at least one file was written.
fn save_multiplot(app: &mut CadApp, base: &str, mode: MultiPlotOutput, sheets: &[MultiPlotSheet]) -> bool {
    if !is_pdf_path(base) {
        app.session.echo(crate::tl!("Multi-Plot saves PDF files only: choose a .pdf output file."));
        return false;
    }
    match mode {
        MultiPlotOutput::Individual => {
            let paths = multiplot_individual_paths(base, sheets);
            let checked: Vec<&MultiPlotSheet> = sheets.iter().filter(|s| s.enabled).collect();
            let (mut saved, mut failed) = (0, 0);
            for (sheet, path) in checked.iter().zip(paths) {
                let Some(mut params) = multiplot_sheet_params(sheet) else {
                    failed += 1;
                    continue;
                };
                params["path"] = Value::String(path.clone());
                match app.run("plot", params) {
                    Ok(_) => saved += 1,
                    Err(e) => {
                        app.session.echo(crate::tf!("Failed to save {name}: {error}", name = path, error = e));
                        failed += 1;
                    }
                }
            }
            app.session.echo(crate::tf!("Saved individual PDFs: {saved} succeeded, {failed} failed", saved = saved, failed = failed));
            saved > 0
        }
        MultiPlotOutput::Merged => {
            let params = match merged_plot_params(base, sheets) {
                Ok(p) => p,
                Err(msg) => {
                    app.session.echo(msg);
                    return false;
                }
            };
            match app.run("plot", params) {
                Ok(r) => {
                    if let Some(p) = r.get("path").and_then(Value::as_str) {
                        app.session.echo(crate::tf!("Saved multi-page PDF: {path}", path = p));
                    }
                    true
                }
                Err(e) => {
                    app.session.echo(crate::tf!("PDF save failed: {error}", error = e));
                    false
                }
            }
        }
    }
}

/// Ask where to save (when the path field is empty) and save the checked sheets. The dialog
/// stays open, with its settings, when nothing was saved (a refused mode, a bad path, a failed
/// or cancelled save).
fn finish_save(app: &mut CadApp, open: &mut bool, st: &MultiPlotState, mode: MultiPlotOutput) {
    let enabled: Vec<MultiPlotSheet> = st.sheets.iter().filter(|s| s.enabled).cloned().collect();
    if enabled.is_empty() {
        app.session.echo(crate::tl!("No sheets to plot (none checked)"));
        return;
    }
    // Refused before asking for a path: layouts and model sheets cannot mix, and a merged model
    // PDF takes standard papers only.
    if matches!(mode, MultiPlotOutput::Merged)
        && let Some(msg) = merged_refusal(merged_pdf_plan(&enabled))
    {
        app.session.echo(msg);
        return;
    }
    let path = st.output_path.trim().to_string();
    if !path.is_empty() {
        if save_multiplot(app, &path, mode, &enabled) {
            *open = false;
        }
        return;
    }
    let picked = app.pick_then(Pick::Save("MultiPlot.pdf".to_string()), move |app, path| {
        let saved = save_multiplot(app, &path, mode, &enabled);
        // A file dialog's answer arrives after this frame: close the Multi-Plot dialog only
        // when something was written, so a refused or failed save leaves it open.
        if saved && app.ui.dialog.as_deref() == Some("multiplot") {
            app.ui.dialog = None;
        }
        Ok(json!({ "saved": saved }))
    });
    match picked {
        None => app.session.echo(crate::tl!("A file dialog is not available in this build; type an output file path.")),
        Some(Ok(v)) if v.get("saved").and_then(Value::as_bool) == Some(true) => *open = false,
        // Pending (the answer comes later) or nothing saved: keep the dialog open.
        Some(Ok(_)) => {}
        Some(Err(e)) => app.session.echo(e),
    }
}

// ---------- Printing to a system printer ----------

/// The system printers the Print row offers: the devices the operating system lists (`system`).
fn system_printer_names(choices: &PageChoices) -> Vec<String> {
    choices.devices.iter().filter(|d| d.system).map(|d| d.name.clone()).collect()
}

/// The system printer of `choices` called `name` (any case).
fn find_system_printer<'a>(choices: &'a PageChoices, name: &str) -> Option<&'a PlotterConfig> {
    let name = name.trim();
    choices.devices.iter().find(|d| d.system && d.name.eq_ignore_ascii_case(name))
}

/// Copies of one print job within the engine's range, 1..=[`MAX_COPIES`].
fn clamp_copies(copies: u32) -> u32 {
    copies.clamp(1, u32::try_from(MAX_COPIES).unwrap_or(u32::MAX))
}

/// The papers the Print paper combo offers for a system printer: A4 then A3 when the printer
/// lists them, so the common sheet sizes are picked without scrolling, then the rest in the
/// printer's own order.
fn print_paper_names(dev: &PlotterConfig) -> Vec<String> {
    let standard_alias = |name: &str| cadcraft_render::paper_size(name).and_then(|p| p.aliases.first().copied());
    let mut names: Vec<String> = Vec::new();
    for common in ["A4", "A3"] {
        if let Some(p) = dev.papers.iter().find(|p| standard_alias(&p.name) == Some(common))
            && !names.iter().any(|n| n.eq_ignore_ascii_case(&p.name))
        {
            names.push(p.name.clone());
        }
    }
    for p in &dev.papers {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&p.name)) {
            names.push(p.name.clone());
        }
    }
    names
}

/// The drawing's revision, which changes with every edit recorded in it.
fn drawing_revision(app: &CadApp) -> u64 {
    app.session.state().map(|s| s.revision).unwrap_or(0)
}

/// The printer's own name for the paper of `page`: the sheet's paper when the printer lists
/// that name, else the printer's paper of the same size (a bordered one first). `None` when the
/// printer has no paper of that size (the plot then refuses it with its own message).
fn printer_paper_name(dev: &PlotterConfig, page: &PageSetup) -> Option<String> {
    const SAME_MM: f64 = 0.5;
    if let Some(p) = dev.papers.iter().find(|p| p.name.eq_ignore_ascii_case(page.paper.trim())) {
        return Some(p.name.clone());
    }
    let near = |a: f64, b: f64| (a - b).abs() <= SAME_MM;
    let (w, h) = (page.width_mm.min(page.height_mm), page.width_mm.max(page.height_mm));
    let same = |p: &&DevicePaper| near(p.width.min(p.height), w) && near(p.width.max(p.height), h);
    let papers = &dev.papers;
    papers.iter().filter(same).find(|p| p.margins.iter().any(|m| *m > 0.0)).or_else(|| papers.iter().find(same)).map(|p| p.name.clone())
}

/// The paper as the print confirmation lists it: the paper's name, or a sheet of the user's own
/// size in millimetres.
fn sheet_paper_summary(page: &PageSetup) -> String {
    if super::custom_sheet(page) {
        let (w, h) = (page.width_mm.min(page.height_mm), page.width_mm.max(page.height_mm));
        format!("{w:.1} × {h:.1} mm")
    } else {
        page.paper.clone()
    }
}

/// One sheet's fixed `plot` call for printing on `printer`: the sheet's page setup on that
/// system printer with `copies`. With `print_paper`, every sheet is printed on that printer paper
/// fitted to it in the sheet's own orientation; `None` keeps "Sheet size": the sheet's own size
/// matched to the printer's paper (a PPD may call A4 "A4"). A model-space sheet's page has no
/// plot style table or lineweights of its own here, so its default values are left out instead
/// of overwriting the Model page setup the drawing remembers.
fn print_plan_sheet(sheet: &MultiPlotSheet, printer: &PlotterConfig, copies: u32, print_paper: Option<&str>) -> Option<PrintPlanSheet> {
    let page = &sheet.page;
    let mut params = multiplot_sheet_params(sheet)?;
    let o = params.as_object_mut()?;
    o.remove("path");
    o.insert("device".into(), json!(printer.name));
    o.insert("copies".into(), json!(clamp_copies(copies)));
    let paper_summary = if let Some(selected) = print_paper {
        // A chosen Print paper replaces every sheet's own paper (including a custom sheet's
        // width/height/margins) and fits the drawing to it without turning the sheet.
        let paper = printer.paper(selected)?;
        o.remove("width");
        o.remove("height");
        o.remove("margins");
        o.remove("scale");
        o.insert("paper".into(), json!(paper.name));
        o.insert("fit".into(), json!(true));
        crate::tf!("{paper} (fit)", paper = paper.name)
    } else {
        // A printer prints on its own paper of the sheet's size (a PPD may call A4 "A4").
        if !super::custom_sheet(page)
            && let Some(name) = printer_paper_name(printer, page)
        {
            o.insert("paper".into(), json!(name));
        }
        sheet_paper_summary(page)
    };
    if matches!(sheet.source, SheetSource::ModelWindow(_) | SheetSource::ModelFrame(_)) {
        if style_label(page) == "None" {
            o.remove("plotStyleTable");
        }
        if page.lineweights == PageSetup::default().lineweights {
            o.remove("lineweights");
        }
    }
    Some(PrintPlanSheet { name: sheet_source_label(&sheet.source), paper: paper_summary, landscape: page.landscape, params })
}

/// Freeze the print of the checked sheets from `st`: the printer, copies and print paper, and
/// each checked sheet's fixed `plot` call. Refused when the printer is not a system printer in
/// `choices`, when a chosen print paper is not one of its papers, or when no sheet is checked.
fn freeze_pending_print(st: &MultiPlotState, uid: Option<u64>, revision: u64, printer: &str, choices: &PageChoices) -> Result<PendingPrint, String> {
    let generation = st.generation;
    let printer_name = printer.trim();
    let dev = find_system_printer(choices, printer_name).ok_or_else(|| {
        crate::tf!("Printer {printer} is not available: choose a system printer or save PDFs instead.", printer = printer_name).to_string()
    })?;
    let copies = clamp_copies(st.print_copies);
    let print_paper = st.print_paper.as_deref().map(str::trim).filter(|p| !p.is_empty());
    if let Some(paper) = print_paper
        && dev.paper(paper).is_none()
    {
        return Err(crate::tf!(
            "Printer {printer} has no paper {paper}: choose another print paper or Sheet size.",
            printer = dev.name,
            paper = paper
        )
        .to_string());
    }
    let mut plan = Vec::new();
    for sheet in st.sheets.iter().filter(|s| s.enabled) {
        let entry = print_plan_sheet(sheet, dev, copies, print_paper)
            .ok_or_else(|| crate::tl!("Cannot build the print settings for a sheet.").to_string())?;
        plan.push(entry);
    }
    if plan.is_empty() {
        return Err(crate::tl!("No sheets to plot (none checked)").to_string());
    }
    Ok(PendingPrint { generation, uid, revision, printer: dev.name.clone(), copies, print_paper: print_paper.map(str::to_string), plan })
}

/// Check a frozen print against what is true now: the same dialog generation, drawing (`uid`)
/// and revision, print paper, a printer still listed as a system printer, and the same checked
/// sheets with the same fixed parameters. Returns the print to send, or why nothing may be
/// printed.
fn validate_pending_print(app: &CadApp, st: &MultiPlotState, choices: &PageChoices) -> Result<PendingPrint, String> {
    let pending = st.pending_print.clone().ok_or_else(|| crate::tl!("No print is waiting for confirmation.").to_string())?;
    let changed =
        crate::tl!("Nothing was printed: the drawing or sheets changed after you pressed Print. Press Print again to confirm the current sheets.")
            .to_string();
    if pending.generation != st.generation || pending.generation != MULTIPLOT_GEN.load(Ordering::Relaxed) {
        return Err(changed);
    }
    if pending.uid != drawing_uid(app) || pending.revision != drawing_revision(app) {
        return Err(changed);
    }
    if pending.print_paper.as_deref() != st.print_paper.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        return Err(changed);
    }
    let Some(dev) = find_system_printer(choices, &pending.printer) else {
        return Err(crate::tf!(
            "Nothing was printed: the printer {printer} is no longer available. Press Print again to choose a printer.",
            printer = pending.printer
        ));
    };
    let mut current = Vec::new();
    for sheet in st.sheets.iter().filter(|s| s.enabled) {
        match print_plan_sheet(sheet, dev, pending.copies, pending.print_paper.as_deref()) {
            Some(entry) => current.push(entry),
            None => return Err(changed),
        }
    }
    if current != pending.plan {
        return Err(changed);
    }
    Ok(pending)
}

/// Confirm Print: print only while the frozen print still matches everything; otherwise echo
/// why and print nothing. Each checked sheet goes through the `plot` command on the printer.
fn confirm_pending_print(app: &mut CadApp, st: &mut MultiPlotState, choices: &PageChoices) {
    let pending = match validate_pending_print(app, st, choices) {
        Ok(p) => p,
        Err(msg) => {
            st.pending_print = None;
            app.session.echo(msg);
            return;
        }
    };
    st.pending_print = None;
    let (mut succeeded, mut failed) = (0u32, 0u32);
    for sheet in &pending.plan {
        match app.run("plot", sheet.params.clone()) {
            Ok(_) => succeeded += 1,
            Err(e) => {
                app.session.echo(crate::tf!("Failed to print {name}: {error}", name = sheet.name, error = e));
                failed += 1;
            }
        }
    }
    app.session.echo(crate::tf!(
        "Sent to printer {printer}: {succeeded} succeeded, {failed} failed",
        printer = pending.printer,
        succeeded = succeeded,
        failed = failed
    ));
}

/// The printer Print sends to: the chosen one when the list still offers it, else the first
/// system printer (the choice is updated to it). `None` when there is no system printer.
fn selected_print_printer(st: &mut MultiPlotState, choices: &PageChoices) -> Option<String> {
    let printers = system_printer_names(choices);
    if !printers.iter().any(|n| n.eq_ignore_ascii_case(&st.print_printer)) {
        st.print_printer = printers.first().cloned()?;
    }
    Some(st.print_printer.clone())
}

/// Pressing Print: freeze the checked sheets, printer, copies and print paper and open the
/// confirmation instead of sending anything to the printer yet.
fn start_pending_print(app: &mut CadApp, ctx: &egui::Context, st: &mut MultiPlotState, choices: &PageChoices) {
    let Some(printer) = selected_print_printer(st, choices) else {
        app.session.echo(crate::tl!("No system printer found. Install or connect a printer, or save PDFs instead."));
        return;
    };
    let uid = drawing_uid(app);
    let revision = drawing_revision(app);
    match freeze_pending_print(st, uid, revision, &printer, choices) {
        Ok(pending) => {
            st.pending_print = Some(pending);
            ctx.request_repaint();
        }
        Err(msg) => app.session.echo(msg),
    }
}

/// The confirmation window a frozen print waits in: printer, sheet count, copies and each
/// sheet's paper and orientation, with Confirm Print and Cancel.
fn draw_pending_print_modal(app: &mut CadApp, ctx: &egui::Context, st: &mut MultiPlotState, choices: &PageChoices) {
    let Some(pending) = st.pending_print.clone() else { return };
    let (mut confirm, mut cancel) = (false, false);
    crate::modal::instant(ctx, egui::Id::unique("cc_multiplot_confirm_print")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(egui::RichText::new(crate::tl!("Check before printing")).strong());
        ui.add_space(4.0);
        egui::Grid::new("multiplot_confirm_print_summary").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label(crate::tl!("Printer:"));
            ui.label(&pending.printer);
            ui.end_row();
            ui.label(crate::tl!("Sheets:"));
            ui.label(pending.plan.len().to_string());
            ui.end_row();
            ui.label(crate::tl!("Copies:"));
            ui.label(pending.copies.to_string());
            ui.end_row();
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("multiplot_confirm_print_sheets").max_height(220.0).show(ui, |ui| {
            for (i, sheet) in pending.plan.iter().enumerate() {
                let orientation = if sheet.landscape { crate::tl!("Landscape") } else { crate::tl!("Portrait") };
                ui.label(crate::tf!(
                    "{n}. {name} — {paper} ({orientation})",
                    n = i + 1,
                    name = sheet.name,
                    paper = sheet.paper,
                    orientation = orientation
                ));
            }
        });
        ui.separator();
        ui.label(egui::RichText::new(crate::tl!("Nothing is sent to the printer until you press Confirm Print.")).weak());
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if ui.button(crate::tl!("Confirm Print")).clicked() {
                confirm = true;
            }
            if ui.button(crate::tl!("Cancel")).clicked() {
                cancel = true;
            }
        });
    });
    if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.pending_print = None;
        return;
    }
    if confirm {
        confirm_pending_print(app, st, choices);
    }
}

/// The Print row: the system printer, the paper every checked sheet is printed on ("Sheet size"
/// keeps each sheet's own paper) and how many copies of each sheet. With no system printer it
/// says why Print is off.
fn draw_print_row(ui: &mut egui::Ui, st: &mut MultiPlotState, choices: &PageChoices) {
    let printers = system_printer_names(choices);
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::tl!("Printer:"));
        if printers.is_empty() {
            ui.label(egui::RichText::new(crate::tl!("No system printer found. Install or connect a printer, or save PDFs instead.")).weak());
            return;
        }
        if !printers.iter().any(|n| n.eq_ignore_ascii_case(&st.print_printer)) {
            st.print_printer = printers[0].clone();
        }
        egui::ComboBox::from_id_salt("mp_print_printer")
            .selected_text(&st.print_printer)
            .width(220.0)
            .show_ui(ui, |ui| {
                for name in &printers {
                    ui.selectable_value(&mut st.print_printer, name.clone(), name);
                }
            })
            .response
            .on_hover_text(crate::tl!("The checked sheets are printed on this system printer after you confirm"));
        let papers = find_system_printer(choices, &st.print_printer).map(print_paper_names).unwrap_or_default();
        // A paper the newly chosen printer does not list goes back to "Sheet size".
        if let Some(chosen) = st.print_paper.as_deref()
            && !papers.iter().any(|name| name == chosen)
        {
            st.print_paper = None;
        }
        ui.label(crate::tl!("Print paper:"));
        let sheet_size = crate::tl!("Sheet size");
        let shown = st.print_paper.as_deref().unwrap_or(sheet_size);
        egui::ComboBox::from_id_salt("mp_print_paper")
            .selected_text(shown)
            .width(190.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.print_paper, None, sheet_size);
                if !papers.is_empty() {
                    ui.separator();
                }
                for name in &papers {
                    ui.selectable_value(&mut st.print_paper, Some(name.clone()), name);
                }
            })
            .response
            .on_hover_text(crate::tl!(
                "Sheet size prints each sheet on its own paper; a chosen paper fits every checked sheet to it in the sheet's own orientation"
            ));
        ui.label(crate::tl!("Copies:"));
        ui.add(egui::DragValue::new(&mut st.print_copies).speed(1.0).range(1..=clamp_copies(u32::MAX)))
            .on_hover_text(crate::tl!("Number of copies of each sheet (1 to 999)"));
        st.print_copies = clamp_copies(st.print_copies);
    });
}

/// The paper names a device offers (the standard sizes for "None").
fn sheet_paper_names(choices: &PageChoices, device: &str) -> Vec<String> {
    if let Some(dev) = choices.devices.iter().find(|d| d.name.eq_ignore_ascii_case(device)) {
        dev.papers.iter().map(|p| p.name.clone()).collect()
    } else {
        cadcraft_render::PAPER_SIZES.iter().map(|p| p.name.to_string()).collect()
    }
}

/// The device names the sheet list offers: "None" and every plotter.
fn sheet_device_names(choices: &PageChoices) -> Vec<String> {
    std::iter::once("None".to_string()).chain(choices.devices.iter().map(|d: &PlotterConfig| d.name.clone())).collect()
}

fn draw_toolbar(ui: &mut egui::Ui, st: &mut MultiPlotState, layouts: &[(String, PageSetup)], choices: &PageChoices, flags: &mut MultiPlotFlags) {
    ui.horizontal(|ui| {
        flags.find_frames =
            ui.button(crate::tl!("Find Frames")).on_hover_text(crate::tl!("Add sheet frames (closed polylines) found in model space")).clicked();
        if ui.button(crate::tl!("Add Layouts")).on_hover_text(crate::tl!("Add layouts not already in the list as sheets")).clicked()
            && add_layout_sheets(&mut st.sheets, layouts) > 0
        {
            let fixed_paper = st.fixed_paper.clone();
            apply_paper_to_sheets(&mut st.sheets, fixed_paper.as_deref());
            ui.ctx().request_repaint();
        }
        if ui.button(crate::tl!("Clear All")).clicked() {
            st.sheets.clear();
            ui.ctx().request_repaint();
        }
        ui.separator();
        draw_fixed_paper_combo(ui, st, choices);
        ui.separator();
        flags.preview_all = ui.button(crate::tl!("Preview All")).on_hover_text(crate::tl!("Generate previews for each sheet")).clicked();
        ui.separator();
        ui.toggle_value(&mut st.show_help, crate::tl!("? Help")).on_hover_text(crate::tl!("Show or hide the Multi-Plot help panel"));
    });
}

/// A short framed guide shown below the toolbar so a first-time user can follow the four steps.
fn draw_help_panel(ui: &mut egui::Ui) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(crate::tl!("How to use Multi-Plot")).strong());
        for step in [
            crate::tl!("1. Draw rectangular frames on the paper layer (or enter another layer name; leave Layer empty to search all layers)."),
            crate::tl!("2. Choose Paper for all (Auto matches each frame's size, or pick a fixed paper such as ISO A3/ISO A4) and click Find Frames."),
            crate::tl!("3. Check the highlighted frames on the canvas: click a number badge on the canvas, or the row checkbox, to select or deselect a frame."),
            crate::tl!("4. Click Save Individual PDFs (one file per checked sheet) or Save Merged PDF (combines the checked layouts or model sheets into one PDF)."),
        ] {
            ui.label(step);
        }
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(crate::tl!("Exact size only: checked matches exact standard paper dimensions; unchecked allows flexible rectangle sizes.")).weak(),
        );
    });
}

/// The "Paper for all" combo: one paper size set on every sheet in the list and on every frame
/// found later, or "Auto" to match each frame's own paper size. Picking a paper updates the
/// existing sheets at once.
fn draw_fixed_paper_combo(ui: &mut egui::Ui, st: &mut MultiPlotState, choices: &PageChoices) {
    ui.label(crate::tl!("Paper for all:"));
    let auto = crate::tl!("Auto");
    let shown = st.fixed_paper.as_deref().unwrap_or(auto);
    let mut picked = st.fixed_paper.clone();
    let names = sheet_paper_names(choices, "None");
    let combo = egui::ComboBox::from_id_salt("mp_paper_for_all").selected_text(shown).width(140.0).show_ui(ui, |ui| {
        ui.selectable_value(&mut picked, None, auto);
        for name in &names {
            ui.selectable_value(&mut picked, Some(name.clone()), name);
        }
    });
    combo.response.on_hover_text(crate::tl!("All sheets and frames found later use this paper; Auto matches each frame's size"));
    if picked == st.fixed_paper {
        return;
    }
    // Back on "Auto", existing sheets keep their paper; frames found from now on are matched to
    // their own size again.
    apply_paper_to_sheets(&mut st.sheets, picked.as_deref());
    st.fixed_paper = picked;
}

fn draw_frame_options(ui: &mut egui::Ui, st: &mut MultiPlotState) {
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::tl!("Frame height (mm):"));
        ui.add(egui::DragValue::new(&mut st.frame_height).speed(1.0).suffix(" mm"));
        ui.label(crate::tl!("Unit (mm/unit):"));
        ui.add(egui::DragValue::new(&mut st.unit).speed(0.1).range(0.001..=10000.0));
        ui.label(crate::tl!("Layer:"));
        ui.add(egui::TextEdit::singleline(&mut st.layer_filter).desired_width(110.0).hint_text(crate::tl!("All layers")))
            .on_hover_text(crate::tl!("Only frames on this layer are found; leave empty for all layers"));
        ui.separator();
        ui.checkbox(&mut st.exact_match, crate::tl!("Exact size only"));
        if !st.exact_match {
            ui.label(crate::tl!("Aspect tolerance:"));
            ui.add(egui::DragValue::new(&mut st.aspect_tolerance).speed(0.01).range(0.0..=1.0).suffix("x"));
            ui.label(crate::tl!("Min (mm):"));
            ui.add(egui::DragValue::new(&mut st.min_size_mm).speed(1.0).range(0.0..=1_000_000.0)).on_hover_text(crate::tl!("0 means no lower bound"));
            ui.label(crate::tl!("Max (mm):"));
            ui.add(egui::DragValue::new(&mut st.max_size_mm).speed(1.0).range(0.0..=10_000_000.0))
                .on_hover_text(crate::tl!("0 means no upper bound (large sheets over 50,000 mm are found too)"));
        }
    });
}

fn draw_paper_combo(ui: &mut egui::Ui, index: usize, sheet: &mut MultiPlotSheet, choices: &PageChoices) {
    let mut paper = sheet.page.paper.clone();
    let names = sheet_paper_names(choices, device_label(&sheet.page));
    egui::ComboBox::from_id_salt(("mp_paper", index)).selected_text(&paper).width(140.0).show_ui(ui, |ui| {
        for name in &names {
            ui.selectable_value(&mut paper, name.clone(), name);
        }
    });
    if paper != sheet.page.paper {
        apply_page_change(&mut sheet.page, "paper", &json!(paper));
        sheet.preview_texture = None;
    }
}

fn draw_device_combo(ui: &mut egui::Ui, index: usize, sheet: &mut MultiPlotSheet, choices: &PageChoices) {
    let mut device = device_label(&sheet.page).to_string();
    let names = sheet_device_names(choices);
    egui::ComboBox::from_id_salt(("mp_device", index)).selected_text(&device).width(140.0).show_ui(ui, |ui| {
        for name in &names {
            ui.selectable_value(&mut device, name.clone(), name);
        }
    });
    if !device.eq_ignore_ascii_case(device_label(&sheet.page)) {
        apply_page_change(&mut sheet.page, "device", &json!(device));
        sheet.preview_texture = None;
    }
}

fn draw_orientation(ui: &mut egui::Ui, sheet: &mut MultiPlotSheet) {
    let mut landscape = sheet.page.landscape;
    let label = if landscape { crate::tl!("Landscape") } else { crate::tl!("Portrait") };
    if ui.checkbox(&mut landscape, label).changed() {
        apply_page_change(&mut sheet.page, "landscape", &json!(landscape));
        sheet.preview_texture = None;
    }
}

/// One row of the sheet list: check box, source, paper, orientation, device and the preview and
/// remove buttons. Returns the sheet to preview, the sheet to remove, and whether the row is
/// under the pointer this frame (to highlight its sheet on the canvas).
fn draw_sheet_row(
    ui: &mut egui::Ui,
    app: &mut CadApp,
    ctx: &egui::Context,
    index: usize,
    sheet: &mut MultiPlotSheet,
    choices: &PageChoices,
) -> (Option<usize>, Option<usize>, bool) {
    let name = sheet_source_label(&sheet.source);
    let check = ui.checkbox(&mut sheet.enabled, "");
    if check.changed() {
        ctx.request_repaint();
    }
    let (enabled, checked) = (check.enabled(), sheet.enabled);
    check.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, checked, crate::tf!("Plot {name}", name = &name)));
    ui.label(&name);
    draw_paper_combo(ui, index, sheet, choices);
    draw_orientation(ui, sheet);
    draw_device_combo(ui, index, sheet, choices);
    let mut preview = None;
    if ui.button(crate::tl!("Preview")).on_hover_text(crate::tl!("Open a large preview (ESC closes)")).clicked() {
        if sheet.preview_texture.is_none() {
            refresh_preview(app, ctx, sheet, index, 800.0);
        }
        preview = Some(index);
    }
    let mut remove = None;
    let remove_button = ui.small_button("✕").on_hover_text(crate::tl!("Remove"));
    let enabled = remove_button.enabled();
    remove_button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, crate::tf!("✕ Remove {name}", name = &name)));
    if remove_button.clicked() {
        remove = Some(index);
    }
    let row_rect = check.rect.union(remove_button.rect);
    // A plain rectangle hit test: no widget over the row's controls, so none of them lose a click.
    let hovered = ui.rect_contains_pointer(row_rect);
    ui.end_row();
    (preview, remove, hovered)
}

fn draw_sheet_grid(ui: &mut egui::Ui, app: &mut CadApp, ctx: &egui::Context, st: &mut MultiPlotState, choices: &PageChoices) {
    egui::ScrollArea::vertical().id_salt("multiplot_sheets_scroll").max_height(300.0).show(ui, |ui| {
        if st.sheets.is_empty() {
            if st.hovered_sheet.take().is_some() {
                ui.ctx().request_repaint();
            }
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(egui::RichText::new(crate::tl!("No sheets yet. Click Find Frames to load sheets.")).weak());
                ui.add_space(24.0);
            });
            return;
        }
        let previous_hovered = st.hovered_sheet;
        egui::Grid::new("multiplot_sheets").num_columns(6).spacing([10.0, 4.0]).striped(true).min_row_height(50.0).show(ui, |ui| {
            for heading in [
                crate::tl!("Plot"),
                crate::tl!("Name / Source"),
                crate::tl!("Paper"),
                crate::tl!("Orientation"),
                crate::tl!("Device"),
                crate::tl!("Preview"),
            ] {
                ui.strong(heading);
            }
            ui.end_row();
            let (mut to_remove, mut to_preview) = (None, None);
            let mut hovered_row = None;
            for (i, sheet) in st.sheets.iter_mut().enumerate() {
                let (preview, remove, hovered) = draw_sheet_row(ui, app, ctx, i, sheet, choices);
                to_preview = to_preview.or(preview);
                to_remove = to_remove.or(remove);
                if hovered {
                    hovered_row = Some(i);
                }
            }
            let mut removed = false;
            if let Some(i) = to_remove {
                st.sheets.remove(i);
                removed = true;
                hovered_row = match hovered_row {
                    Some(h) if h == i => None,
                    Some(h) if h > i => Some(h - 1),
                    other => other,
                };
            }
            let hovered = hovered_row.filter(|&h| h < st.sheets.len());
            // The canvas is painted before the dialog in a frame: when hover or the list changed,
            // ask for the next frame at once so the highlight updates (or clears) without lag.
            if removed || hovered != previous_hovered {
                ctx.request_repaint();
            }
            st.hovered_sheet = hovered;
            if let Some(i) = to_preview {
                st.show_preview_modal = true;
                st.preview_modal_sheet = Some(i);
            }
        });
    });
}

fn draw_output_row(ui: &mut egui::Ui, st: &mut MultiPlotState) {
    ui.horizontal(|ui| {
        ui.label(crate::tl!("Output file:"));
        ui.add(egui::TextEdit::singleline(&mut st.output_path).desired_width(280.0)).on_hover_text(crate::tl!("Leave empty to choose when saving"));
    });
}

fn draw_preview_modal(ctx: &egui::Context, st: &mut MultiPlotState) {
    if !st.show_preview_modal {
        return;
    }
    let Some(sheet) = st.preview_modal_sheet.and_then(|i| st.sheets.get(i)).cloned() else {
        st.show_preview_modal = false;
        st.preview_modal_sheet = None;
        return;
    };
    let mut show = st.show_preview_modal;
    let mut close = false;
    egui::Window::new(crate::tl!("Preview"))
        .id(egui::Id::unique("multiplot_preview"))
        .open(&mut show)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::Vec2::new(800.0, 600.0))
        .show(ctx, |ui| {
            if let Some(tex) = &sheet.preview_texture {
                let available = ui.available_size();
                let size = egui::Vec2::new(tex.size()[0] as f32, tex.size()[1] as f32);
                let scale = (available.x / size.x.max(1.0)).min(available.y / size.y.max(1.0)).min(1.0);
                if scale.is_finite() && scale > 0.0 {
                    ui.add(egui::Image::new((tex.id(), size * scale)));
                }
            } else {
                ui.label(crate::tl!("No preview yet. Press Preview to generate one."));
            }
            ui.separator();
            if ui.button(crate::tl!("Close")).clicked() {
                close = true;
            }
        });
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        show = false;
    }
    st.show_preview_modal = show;
    if !show {
        st.preview_modal_sheet = None;
    }
}

/// The Multi-Plot dialog: list and edit sheets, find frames, preview and batch plot to PDF or
/// print the checked sheets on a system printer.
pub(super) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) -> Action {
    let choices = {
        let Ok(d) = app.session.doc() else {
            // No drawing: a pending confirmation goes with the drawing it was frozen on.
            if let Some(mut st) = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY) {
                st.pending_print = None;
                set_temp(ctx, MULTIPLOT_STATE_KEY, st);
            }
            no_drawing(ctx, crate::tl!("Multi-Plot"), open);
            return None;
        };
        PageChoices::new(ctx, d)
    };
    dialog_with_choices(app, ctx, open, &choices)
}

/// The Multi-Plot dialog with its device list `choices` (tests pass their own printers).
fn dialog_with_choices(app: &mut CadApp, ctx: &egui::Context, open: &mut bool, choices: &PageChoices) -> Action {
    let uid = drawing_uid(app);
    let Ok(d) = app.session.doc() else {
        no_drawing(ctx, crate::tl!("Multi-Plot"), open);
        return None;
    };
    let generation = MULTIPLOT_GEN.load(Ordering::Relaxed);
    let layouts: Vec<(String, PageSetup)> = {
        let mut v: Vec<(u32, String, PageSetup)> = d.layouts.iter().map(|l| (l.tab_order, l.name.clone(), l.page.clone())).collect();
        v.sort_by_key(|l| l.0);
        v.into_iter().map(|l| (l.1, l.2)).collect()
    };
    let mut st = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY)
        .filter(|s| s.generation == generation && s.uid == uid)
        .unwrap_or_else(|| default_state(generation, uid));
    let mut flags = MultiPlotFlags::default();
    let has_printer = choices.devices.iter().any(|d| d.system);
    egui::Window::new(crate::tl!("Multi-Plot"))
        .id(egui::Id::unique("multiplot_window"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_width(760.0)
        .show(ctx, |ui| {
            draw_toolbar(ui, &mut st, &layouts, choices, &mut flags);
            if st.show_help {
                draw_help_panel(ui);
            }
            ui.separator();
            draw_frame_options(ui, &mut st);
            ui.separator();
            draw_sheet_grid(ui, app, ctx, &mut st, choices);
            ui.separator();
            draw_output_row(ui, &mut st);
            draw_print_row(ui, &mut st, choices);
            ui.label(
                egui::RichText::new(crate::tl!("Merged PDF: layouts use their saved page setup; model sheets fit each frame to its paper.")).weak(),
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    flags.close = ui.button(crate::tl!("Close")).clicked();
                    flags.save_each = ui
                        .button(crate::tl!("Save Individual PDFs"))
                        .on_hover_text(crate::tl!("Save each checked sheet as a separate PDF file"))
                        .clicked();
                    flags.save_merged = ui
                        .button(crate::tl!("Save Merged PDF"))
                        .on_hover_text(crate::tl!("Save the checked layouts or model sheets as one multi-page PDF"))
                        .clicked();
                    flags.print = ui
                        .add_enabled(has_printer, egui::Button::new(crate::tl!("Print")))
                        .on_hover_text(crate::tl!("Print the checked sheets on the chosen system printer (asks for confirmation first)"))
                        .on_disabled_hover_text(crate::tl!("No system printer found. Install or connect a printer, or save PDFs instead."))
                        .clicked();
                });
            });
        });
    if flags.close {
        *open = false;
    }
    if !*open {
        // Closing the dialog drops a print waiting for confirmation with it.
        st.pending_print = None;
        set_temp(ctx, MULTIPLOT_STATE_KEY, st);
        return None;
    }
    if flags.find_frames {
        handle_find_frames(app, &mut st);
        ctx.request_repaint();
    }
    if flags.preview_all {
        for (i, sheet) in st.sheets.iter_mut().enumerate() {
            if sheet.enabled && sheet.preview_texture.is_none() {
                refresh_preview(app, ctx, sheet, i, 800.0);
            }
        }
    }
    if flags.save_each || flags.save_merged {
        finish_save(app, open, &st, if flags.save_each { MultiPlotOutput::Individual } else { MultiPlotOutput::Merged });
    }
    if flags.print {
        start_pending_print(app, ctx, &mut st, choices);
    }
    draw_pending_print_modal(app, ctx, &mut st, choices);
    draw_preview_modal(ctx, &mut st);
    set_temp(ctx, MULTIPLOT_STATE_KEY, st);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::Session;

    fn bounds(x0: f64, y0: f64, x1: f64, y1: f64) -> Bounds2 {
        Bounds2::new(cadcraft_geom::Vec2::new(x0, y0), cadcraft_geom::Vec2::new(x1, y1))
    }

    fn sheet(enabled: bool, source: SheetSource) -> MultiPlotSheet {
        MultiPlotSheet { enabled, source, page: PageSetup::default(), preview_texture: None }
    }

    #[test]
    fn individual_pdfs_name_layouts_and_number_model_sheets_apart() {
        let sheets = vec![
            sheet(true, SheetSource::Layout("Sheet A".into())),
            sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 100.0, 100.0))),
            sheet(true, SheetSource::ModelFrame(bounds(300.0, 0.0, 510.0, 297.0))),
        ];
        // Build the expected paths with Path::join so the test passes with either separator.
        let dir = std::path::Path::new("out");
        let base = dir.join("Plan.pdf");
        let expected: Vec<String> = ["Plan_Sheet A.pdf", "Plan_Model_1.pdf", "Plan_Model_2.pdf", "Plan_Model_3.pdf"]
            .iter()
            .map(|name| dir.join(name).to_string_lossy().to_string())
            .collect();
        assert_eq!(multiplot_individual_paths(&base.to_string_lossy(), &sheets), expected);
        // Disabled sheets get no file, and no number.
        let sheets = vec![
            sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
        ];
        let dir = std::path::Path::new("work");
        let base = dir.join("Plan.pdf");
        assert_eq!(multiplot_individual_paths(&base.to_string_lossy(), &sheets), vec![dir.join("Plan_Model_1.pdf").to_string_lossy().to_string()]);
    }

    #[test]
    fn individual_pdfs_sanitize_layout_names_and_use_a_default_stem() {
        let sheets = vec![sheet(true, SheetSource::Layout("A:B/C*D?\"E<F>G|H".into()))];
        assert_eq!(multiplot_individual_paths("Plan.pdf", &sheets), vec!["Plan_A_B_C_D__E_F_G_H.pdf"]);
        let dir = std::path::Path::new("out");
        let base = dir.join("Plan.pdf");
        assert_eq!(
            multiplot_individual_paths(&base.to_string_lossy(), &[sheet(true, SheetSource::Layout("L1".into()))]),
            vec![dir.join("Plan_L1.pdf").to_string_lossy().to_string()]
        );
    }

    #[test]
    fn individual_pdfs_reserve_names_across_the_batch() {
        // A layout named Model_1 and the first Model sheet would share Plan_Model_1.pdf; the
        // later one is numbered. Layouts differing only by case never share a file either.
        let sheets = vec![
            sheet(true, SheetSource::Layout("Model_1".into())),
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::Layout("Sheet A".into())),
            sheet(true, SheetSource::Layout("sheet a".into())),
        ];
        assert_eq!(
            multiplot_individual_paths("Plan.pdf", &sheets),
            vec!["Plan_Model_1.pdf", "Plan_Model_1-2.pdf", "Plan_Sheet A.pdf", "Plan_sheet a-2.pdf"]
        );
    }

    #[test]
    fn merged_pdf_takes_only_layouts_or_only_model_sheets() {
        // Layouts only: one page per layout name, on each layout's saved page setup.
        let layouts = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(true, SheetSource::Layout("Layout2".into()))];
        assert_eq!(merged_pdf_plan(&layouts), MergedPlan::Layouts(vec!["Layout1".to_string(), "Layout2".to_string()]));
        // A disabled model sheet is ignored; an enabled one beside a layout blocks the merge.
        let mixed = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))];
        assert_eq!(merged_pdf_plan(&mixed), MergedPlan::Layouts(vec!["Layout1".to_string()]));
        let mixed = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 100.0, 100.0)))];
        assert_eq!(merged_pdf_plan(&mixed), MergedPlan::Mixed);
        let mixed = vec![sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))), sheet(true, SheetSource::Layout("Layout1".into()))];
        assert_eq!(merged_pdf_plan(&mixed), MergedPlan::Mixed, "order does not matter");
        assert_eq!(merged_pdf_plan(&[]), MergedPlan::Nothing, "nothing checked: nothing to merge");
    }

    #[test]
    fn merged_model_pages_carry_each_sheet_window_paper_and_orientation() {
        let a3 = "ISO A3 (297.00 x 420.00 MM)";
        let page = PageSetup { paper: a3.into(), width_mm: 297.0, height_mm: 420.0, landscape: true, ..PageSetup::default() };
        let sheets = vec![
            sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))), // unchecked: no page
            MultiPlotSheet { page, ..sheet(true, SheetSource::ModelFrame(bounds(1.0, 2.0, 421.0, 299.0))) },
            sheet(true, SheetSource::ModelWindow(bounds(10.0, 20.0, 110.0, 120.0))),
        ];
        let MergedPlan::ModelPages(pages) = merged_pdf_plan(&sheets) else { panic!("two checked model sheets make two pages") };
        assert_eq!(pages.len(), 2);
        assert_eq!(
            pages[0],
            json!({ "window": [[1.0, 2.0], [421.0, 299.0]], "paper": a3, "landscape": true }),
            "the frame plots its own window on its chosen paper and orientation"
        );
        assert_eq!(pages[1]["window"], json!([[10.0, 20.0], [110.0, 120.0]]));
        assert_eq!(pages[1]["paper"], json!(sheets[2].page.paper));
        // Save Merged PDF asks `plot` for a Model-space book, as PDFBOOK does: one page per sheet,
        // the whole sheet printable so each frame fills its paper.
        let params = merged_plot_params("/out/Plan.pdf", &sheets).unwrap();
        assert_eq!(params["layout"], "Model");
        assert_eq!(params["path"], "/out/Plan.pdf");
        assert_eq!(params["margins"], json!([0, 0, 0, 0]));
        assert_eq!(params["pages"], json!(pages));
        assert!(params.get("layouts").is_none(), "model sheets do not use the layout list");
    }

    #[test]
    fn merged_pdf_refuses_a_user_sized_model_sheet_and_mixed_kinds() {
        // A frame matched to no standard paper has a paper of the user's own size, named
        // `User (W x H MM)`; the `pages` list takes only standard paper names.
        let custom =
            PageSetup { paper: "User (300.00 x 900.00 MM)".into(), width_mm: 300.0, height_mm: 900.0, landscape: false, ..PageSetup::default() };
        let sheets = vec![
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            MultiPlotSheet { page: custom, ..sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 300.0, 900.0))) },
        ];
        assert_eq!(merged_pdf_plan(&sheets), MergedPlan::CustomPaper);
        assert!(merged_plot_params("/out/Plan.pdf", &sheets).is_err(), "a user-sized sheet cannot be merged");
        assert!(merged_refusal(merged_pdf_plan(&sheets)).is_some());
        // Layouts and model sheets checked together are refused too.
        let mixed = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))];
        assert!(merged_plot_params("/out/Plan.pdf", &mixed).is_err());
        assert!(merged_refusal(merged_pdf_plan(&mixed)).is_some());
        // Layouts still merge by name (their own saved page setup), and nothing checked is refused.
        let layouts = vec![sheet(true, SheetSource::Layout("Layout1".into()))];
        assert_eq!(merged_plot_params("/out/Plan.pdf", &layouts).unwrap(), json!({ "layouts": ["Layout1"], "path": "/out/Plan.pdf" }));
        assert!(merged_plot_params("/out/Plan.pdf", &[]).is_err());
    }

    #[test]
    fn the_dialog_opens_empty_with_exact_size_unchecked_and_find_frames_populates_it() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [420.0, 0.0], "p2": [630.0, 297.0] })).unwrap();
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        assert_eq!(app.ui.dialog.as_deref(), Some("multiplot"));
        let mut open = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open);
        });
        out.textures_delta.clear();
        assert!(open, "the dialog stays open while drawing");
        let mut st = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap();
        assert!(st.sheets.is_empty(), "the dialog opens with an empty sheet list");
        assert!(!st.exact_match, "Exact size only starts unchecked");
        assert_eq!(st.fixed_paper, None, "Paper for all starts on Auto");
        assert_eq!(st.layer_filter, "paper");
        // Find Frames is what lists the sheets.
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 2);
        assert!(st.sheets.iter().all(|s| matches!(s.source, SheetSource::ModelFrame(_))));
        // The command's JSON form returns the frames the dialog's search finds for scripts.
        let r = app.session.execute("multiplot", &json!({})).unwrap();
        assert!(r["frames"].is_array() && r["skipped"].is_number());
        assert!(r["message"].as_str().is_some_and(|m| m.contains("Multi-Plot")));
    }

    #[test]
    fn default_size_range_finds_a_large_frame_of_60_000_by_40_000_mm_with_unit_1() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [60000.0, 40000.0] })).unwrap();
        let mut st = default_state(1, None);
        assert_eq!(st.max_size_mm, 0.0, "the default upper bound is unlimited");
        assert_eq!(st.unit, 1.0);
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 1, "a sheet over 50,000 mm is found with the default limits");
        let SheetSource::ModelFrame(b) = st.sheets[0].source else { panic!("expected a model frame") };
        assert_eq!((b.width(), b.height()), (60000.0, 40000.0));
    }

    #[test]
    fn a_fixed_paper_updates_existing_and_newly_found_sheets() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [420.0, 0.0], "p2": [630.0, 297.0] })).unwrap();
        let a4 = "ISO A4 (210.00 x 297.00 MM)";
        let a3 = "ISO A3 (297.00 x 420.00 MM)";
        let mut st = default_state(1, None);
        // A sheet already in the list takes the fixed paper at once.
        st.sheets.push(layout_sheet("Layout1", &PageSetup { paper: a4.into(), width_mm: 210.0, height_mm: 297.0, ..PageSetup::default() }));
        apply_paper_to_sheets(&mut st.sheets, Some(a3));
        assert_eq!((st.sheets[0].page.paper.as_str(), st.sheets[0].page.width_mm, st.sheets[0].page.height_mm), (a3, 297.0, 420.0));
        // With a fixed paper, frames found by Find Frames get that paper, not their matched size.
        st.fixed_paper = Some(a3.into());
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.iter().filter(|s| matches!(s.source, SheetSource::ModelFrame(_))).count(), 2);
        for s in &st.sheets {
            assert_eq!(s.page.paper, a3);
            assert_eq!((s.page.width_mm, s.page.height_mm), (297.0, 420.0));
        }
        // The frame's window and orientation stay as found (here portrait on A3).
        assert!(matches!(st.sheets[1].source, SheetSource::ModelFrame(b) if b.min.x == 0.0 && b.max.y == 297.0));
        assert!(!st.sheets[1].page.landscape);
        // Back on Auto, newly found frames match their own size again.
        st.fixed_paper = None;
        st.sheets.clear();
        st.layer_filter.clear();
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 2);
        assert!(st.sheets.iter().all(|s| s.page.paper == a4), "an Auto search matches each frame's own paper");
    }

    #[test]
    fn frame_page_uses_the_matched_paper_or_the_frame_size() {
        let paper = Frame { window: bounds(0.0, 0.0, 420.0, 297.0), paper: "ISO A3 (297.00 x 420.00 MM)", landscape: true };
        let page = frame_page(&paper, 1.0);
        assert_eq!((page.paper.as_str(), page.width_mm, page.height_mm, page.landscape), ("ISO A3 (297.00 x 420.00 MM)", 297.0, 420.0, true));
        assert_eq!((page.plot_area.as_str(), page.scale_to_fit), ("window", true));
        // A frame that matched no standard paper gets a sheet of its own measured size.
        let custom = Frame { window: bounds(0.0, 0.0, 500.0, 1000.0), paper: "Unknown", landscape: false };
        let page = frame_page(&custom, 0.1);
        assert!(page.paper.starts_with("User (") && page.paper.contains("50.00 x 100.00"), "{}", page.paper);
        assert_eq!((page.width_mm, page.height_mm, page.landscape), (50.0, 100.0, false));
        // A wide frame keeps its landscape orientation instead of printing on portrait paper.
        let wide = Frame { window: bounds(0.0, 0.0, 500.0, 100.0), paper: "Custom", landscape: false };
        let page = frame_page(&wide, 1.0);
        assert!(page.paper.starts_with("User (") && page.paper.contains("100.00 x 500.00"), "{}", page.paper);
        assert!(page.landscape, "a 500 x 100 frame is landscape");
    }

    #[test]
    fn find_frames_replaces_its_frames_and_caps_the_list() {
        let mut sheets = vec![sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 10.0, 10.0)))];
        let found = vec![vec![
            Frame { window: bounds(0.0, 0.0, 210.0, 297.0), paper: "ISO A4 (210.00 x 297.00 MM)", landscape: false },
            Frame { window: bounds(300.0, 0.0, 510.0, 297.0), paper: "ISO A4 (210.00 x 297.00 MM)", landscape: false },
        ]];
        let (added, capped) = add_frame_sheets(&mut sheets, &found, 1.0, None);
        assert_eq!((added, capped), (2, false));
        // Pressing Find Frames again replaces the two frames rather than adding them twice.
        let (added, _) = add_frame_sheets(&mut sheets, &found, 1.0, None);
        assert_eq!(added, 2);
        assert_eq!(sheets.iter().filter(|s| matches!(s.source, SheetSource::ModelFrame(_))).count(), 2);
        assert_eq!(sheets.iter().filter(|s| matches!(s.source, SheetSource::ModelWindow(_))).count(), 1, "other sheets stay");
        // More frames than the cap are cut to MAX_FRAME_SHEETS.
        let many = vec![
            (0..MAX_FRAME_SHEETS + 5)
                .map(|i| Frame {
                    window: bounds(i as f64 * 300.0, 0.0, i as f64 * 300.0 + 210.0, 297.0),
                    paper: "ISO A4 (210.00 x 297.00 MM)",
                    landscape: false,
                })
                .collect::<Vec<_>>(),
        ];
        let (added, capped) = add_frame_sheets(&mut sheets, &many, 1.0, None);
        assert_eq!((added, capped), (MAX_FRAME_SHEETS, true));
    }

    #[test]
    fn preview_resolution_follows_the_sheet_size() {
        let a4 = PageSetup { width_mm: 210.0, height_mm: 297.0, ..PageSetup::default() };
        // 800 px across A4's 297 mm (11.7 in) is about 68 dpi, not 300.
        let dpi = preview_dpi(&a4, 800.0);
        assert!((dpi - 800.0 / (297.0 / 25.4)).abs() < 1e-9, "{dpi}");
        // Small sheets cap at 300 dpi; very large ones floor at the plotter's 50 dpi.
        let small = PageSetup { width_mm: 40.0, height_mm: 50.0, ..PageSetup::default() };
        assert_eq!(preview_dpi(&small, 800.0), 300.0);
        let big = PageSetup { width_mm: 1000.0, height_mm: 2000.0, ..PageSetup::default() };
        assert_eq!(preview_dpi(&big, 800.0), 50.0);
    }

    #[test]
    fn only_pdf_output_paths_are_accepted() {
        assert!(is_pdf_path("/tmp/out.pdf") && is_pdf_path("C:\\out\\Plan.PDF"));
        assert!(!is_pdf_path("/tmp/out.png") && !is_pdf_path("/tmp/out") && !is_pdf_path(""));
    }

    #[test]
    fn sheet_params_carry_the_window_and_page_setup() {
        let mut p = PageSetup {
            paper: "ISO A3 (297.00 x 420.00 MM)".into(),
            width_mm: 297.0,
            height_mm: 420.0,
            landscape: true,
            scale_to_fit: false,
            scale: 0.5,
            center: true,
            plot_style_table: "monochrome.ctb".into(),
            ..PageSetup::default()
        };
        p.device = "CADCraft PDF".into();
        let base = sheet(true, SheetSource::ModelFrame(bounds(1.0, 2.0, 421.0, 299.0)));
        let mut sheet = MultiPlotSheet { page: p.clone(), ..base };
        let params = multiplot_sheet_params(&sheet).unwrap();
        assert_eq!(params["layout"], "Model");
        assert_eq!(params["plotArea"], "window");
        assert_eq!(params["window"], json!([[1.0, 2.0], [421.0, 299.0]]));
        assert_eq!(params["device"], "CADCraft PDF");
        assert_eq!(params["paper"], "ISO A3 (297.00 x 420.00 MM)");
        assert_eq!(params["landscape"], json!(true));
        assert_eq!(params["fit"], json!(false));
        assert_eq!(params["scale"], json!(0.5));
        assert_eq!(params["center"], json!(true));
        assert_eq!(params["plotStyleTable"], "monochrome.ctb");
        // A layout sheet plots by its layout name and keeps its saved fixed scale.
        sheet.source = SheetSource::Layout("Layout1".into());
        let params = multiplot_sheet_params(&sheet).unwrap();
        assert_eq!(params["layout"], "Layout1");
        assert_eq!(params["scale"], json!(0.5));
        assert!(params.get("window").is_none() && params.get("plotArea").is_none());
    }

    fn overlay_state(sheets: Vec<MultiPlotSheet>, hovered: Option<usize>) -> MultiPlotState {
        let mut st = default_state(1, None);
        st.sheets = sheets;
        st.hovered_sheet = hovered;
        st
    }

    #[test]
    fn canvas_overlays_list_model_sheets_numbered_with_their_state() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        assert!(canvas_overlays(&ctx).is_empty(), "no dialog state: nothing to draw");
        let sheets = vec![
            sheet(true, SheetSource::Layout("Layout1".into())),
            sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 100.0, 100.0))),
            sheet(false, SheetSource::ModelFrame(bounds(200.0, 0.0, 410.0, 297.0))),
            sheet(true, SheetSource::ModelFrame(bounds(500.0, 0.0, 710.0, 297.0))),
        ];
        set_temp(&ctx, MULTIPLOT_STATE_KEY, overlay_state(sheets, Some(2)));
        let ov = canvas_overlays(&ctx);
        // Layouts have no rectangle in model space: only the three model sheets are drawn.
        assert_eq!(
            ov.iter().map(|o| (o.index, o.number, o.checked, o.highlighted)).collect::<Vec<_>>(),
            vec![(1, 1, true, false), (2, 2, false, true), (3, 3, true, false),]
        );
        assert_eq!(ov[0].bounds, bounds(0.0, 0.0, 100.0, 100.0));
        // With the pointer off the list no row is highlighted.
        set_temp(&ctx, MULTIPLOT_STATE_KEY, overlay_state(vec![sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))], None));
        let ov = canvas_overlays(&ctx);
        assert_eq!((ov[0].number, ov[0].checked, ov[0].highlighted), (1, false, false));
    }

    #[test]
    fn badge_sits_at_the_visible_corner_and_a_click_toggles_the_sheet() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let sheets = vec![
            sheet(true, SheetSource::Layout("L".into())),
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::ModelFrame(bounds(300.0, 0.0, 510.0, 297.0))),
        ];
        set_temp(&ctx, MULTIPLOT_STATE_KEY, overlay_state(sheets, None));
        let canvas = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let xf = crate::canvas::Xf { rect: canvas, center: cadcraft_geom::Vec2::new(255.0, 148.5), scale: 1.0, twist: 0.0 };
        let ov = canvas_overlays(&ctx);
        let (rect, badge) = sheet_overlay_rects(&xf, canvas, ov[0].bounds).unwrap();
        assert!((rect.left() - 145.0).abs() < 1e-3 && (rect.top() - 151.5).abs() < 1e-3, "{rect:?}");
        assert!((rect.right() - 355.0).abs() < 1e-3 && (rect.bottom() - 448.5).abs() < 1e-3, "{rect:?}");
        assert!((badge.left() - 149.0).abs() < 1e-3 && (badge.top() - 155.5).abs() < 1e-3, "{badge:?}");
        assert_eq!((badge.width(), badge.height()), (BADGE_SIZE, BADGE_SIZE));
        assert!(rect.contains(badge.center()) && canvas.contains(badge.center()));
        // A sheet wholly off the view has no box or badge.
        assert!(sheet_overlay_rects(&xf, canvas, bounds(2000.0, 0.0, 2210.0, 297.0)).is_none());
        // A sheet panned partly off keeps its badge inside the canvas, at the visible corner.
        let (_, clipped) = sheet_overlay_rects(&xf, canvas, bounds(-300.0, 0.0, 10.0, 297.0)).unwrap();
        assert!(canvas.contains(clipped.center()) && (clipped.left() - 4.0).abs() < 1e-3, "{clipped:?}");
        // The badge toggles that sheet alone, both ways; a missing index changes nothing.
        assert_eq!(toggle_sheet(&ctx, ov[0].index), Some(false));
        let after = canvas_overlays(&ctx);
        assert_eq!((after[0].checked, after[1].checked), (false, true));
        assert_eq!(toggle_sheet(&ctx, ov[0].index), Some(true));
        assert!(canvas_overlays(&ctx)[0].checked);
        assert_eq!(toggle_sheet(&ctx, 99), None);
        // A badge toggle asks for the next frame at once so the canvas and dialog stay in step.
        let mut out = ctx.run_ui(Default::default(), |_| {
            assert_eq!(toggle_sheet(&ctx, ov[0].index), Some(false));
        });
        out.textures_delta.clear();
        let delay = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
        assert!(delay.is_zero(), "a badge toggle requests an immediate repaint ({delay:?})");
    }

    #[test]
    fn find_frames_uses_the_layer_filter_and_an_empty_filter_searches_every_layer() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        app.session.execute("layer.new", &json!({ "name": "WALLS", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [420.0, 0.0], "p2": [630.0, 297.0] })).unwrap();
        let mut st = default_state(7, drawing_uid(&app));
        st.sheets.clear();
        assert_eq!(st.layer_filter, "paper", "the dialog starts on the paper layer");
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 1, "only the frame on layer paper is found");
        assert!(matches!(&st.sheets[0].source, SheetSource::ModelFrame(b) if b.min.x == 0.0));
        // Case and surrounding blanks are ignored; a new search replaces the old frames.
        st.layer_filter = " WALLS ".into();
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 1);
        assert!(matches!(&st.sheets[0].source, SheetSource::ModelFrame(b) if b.min.x == 420.0));
        // An empty filter searches every layer.
        st.sheets.clear();
        st.layer_filter = "  ".into();
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 2);
    }

    fn text_rect(shape: &egui::Shape, needle: &str, out: &mut Option<egui::Rect>) {
        match shape {
            egui::Shape::Text(t) if out.is_none() && t.galley.text().contains(needle) => *out = Some(t.visual_bounding_rect()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| text_rect(s, needle, out)),
            _ => {}
        }
    }

    fn find_text_rect(out: &egui::FullOutput, needle: &str) -> Option<egui::Rect> {
        let mut rect = None;
        out.shapes.iter().for_each(|s| text_rect(&s.shape, needle, &mut rect));
        rect
    }

    #[test]
    fn show_help_starts_hidden_and_the_toolbar_toggle_opens_and_closes_the_help_panel() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        assert!(!default_state(1, None).show_help, "the help panel starts hidden");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let mut open = true;
        let mut frame = |events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                dialog(&mut app, ui.ctx(), &mut open);
            });
            out.textures_delta.clear();
            out
        };
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let toggle_label = crate::tl!("? Help");
        let help_title = crate::tl!("How to use Multi-Plot");
        // An egui window settles its size on the second frame of a fresh context.
        let _ = frame(Vec::new());
        let out = frame(Vec::new());
        assert!(!temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().show_help);
        assert!(find_text_rect(&out, help_title).is_none(), "no help panel before pressing ? Help");
        let toggle = find_text_rect(&out, toggle_label).expect("the toolbar has a ? Help toggle");
        let at = toggle.center();
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true)]);
        let out = frame(vec![button(at, false)]);
        assert!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().show_help, "clicking ? Help opens the panel");
        assert!(find_text_rect(&out, help_title).is_some(), "the open panel shows its how-to title");
        let step1 =
            crate::tl!("1. Draw rectangular frames on the paper layer (or enter another layer name; leave Layer empty to search all layers).");
        assert!(find_text_rect(&out, step1).is_some(), "the open panel shows step 1");
        // Clicking the toggle again hides the panel.
        let toggle = find_text_rect(&out, toggle_label).expect("the toggle stays in the toolbar");
        let at = toggle.center();
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true)]);
        let out = frame(vec![button(at, false)]);
        assert!(!temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().show_help, "a second click hides the help panel");
        assert!(find_text_rect(&out, help_title).is_none());
        assert!(open, "toggling the help panel leaves the dialog open");
    }

    #[test]
    fn hovering_a_sheet_row_highlights_it_and_leaving_the_list_clears_the_highlight() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let draw = |app: &mut CadApp, open: &mut bool, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                dialog(app, ui.ctx(), open);
            });
            out.textures_delta.clear();
            out
        };
        let mut open = true;
        draw(&mut app, &mut open, Vec::new());
        find_frames_on_stored_state(&mut app, &ctx);
        let out = draw(&mut app, &mut open, Vec::new());
        let st = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap();
        assert_eq!(st.sheets.len(), 1);
        assert_eq!(st.hovered_sheet, None);
        let label = sheet_source_label(&st.sheets[0].source);
        let row = find_text_rect(&out, &label).expect("the sheet row is drawn in the list");
        // Hovering the row highlights its sheet on the canvas.
        draw(&mut app, &mut open, vec![egui::Event::PointerMoved(row.center())]);
        assert_eq!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().hovered_sheet, Some(0));
        assert!(canvas_overlays(&ctx)[0].highlighted);
        // Moving the pointer off the sheet list clears the highlight at once and asks for a repaint.
        let out = draw(&mut app, &mut open, vec![egui::Event::PointerMoved(egui::pos2(4.0, 4.0))]);
        assert_eq!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().hovered_sheet, None);
        assert!(!canvas_overlays(&ctx)[0].highlighted, "no row is hovered: the orange highlight is gone");
        let delay = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
        assert!(delay.is_zero(), "clearing the hover requests an immediate repaint ({delay:?})");
    }

    // ---------- printing to a system printer ----------

    fn paper(name: &str, width: f64, height: f64, margins: [f64; 4]) -> DevicePaper {
        DevicePaper { name: name.into(), width, height, margins }
    }

    fn printer_device(name: &str, papers: Vec<DevicePaper>, system: bool) -> PlotterConfig {
        PlotterConfig {
            name: name.into(),
            description: "Test printer".into(),
            output: cadcraft_doc::PlotOutput::Pdf,
            resolution: 300,
            orientation: cadcraft_doc::Orientation::Landscape,
            default_paper: papers.first().map(|p| p.name.clone()).unwrap_or_default(),
            papers,
            system,
        }
    }

    /// A CUPS/PPD-like system printer: its own paper names ("A4", "A3") for the standard sizes.
    fn test_printer() -> PlotterConfig {
        printer_device("Test LaserJet", vec![paper("A4", 210.0, 297.0, [5.0, 5.0, 5.0, 5.0]), paper("A3", 297.0, 420.0, [5.0, 5.0, 5.0, 5.0])], true)
    }

    fn choices_with(devices: Vec<PlotterConfig>) -> PageChoices {
        PageChoices { devices: std::sync::Arc::new(devices), styles: Vec::new() }
    }

    fn text_rect_exact(shape: &egui::Shape, needle: &str, out: &mut Option<egui::Rect>) {
        match shape {
            egui::Shape::Text(t) if out.is_none() && t.galley.text() == needle => *out = Some(t.visual_bounding_rect()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| text_rect_exact(s, needle, out)),
            _ => {}
        }
    }

    fn find_text_rect_exact(out: &egui::FullOutput, needle: &str) -> Option<egui::Rect> {
        let mut rect = None;
        out.shapes.iter().for_each(|s| text_rect_exact(&s.shape, needle, &mut rect));
        rect
    }

    fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    #[test]
    fn print_is_disabled_and_explained_without_a_system_printer() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        // Only file devices (no system printer): Print is off and the row says why.
        let choices = choices_with(vec![printer_device("CADCraft PDF", vec![paper("A4", 210.0, 297.0, [5.0; 4])], false)]);
        assert!(system_printer_names(&choices).is_empty());
        assert!(find_system_printer(&choices, "Test LaserJet").is_none());
        let mut st = default_state(MULTIPLOT_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        st.sheets = vec![sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))];
        // Freezing without a system printer is refused: nothing is frozen or sent.
        assert!(freeze_pending_print(&st, drawing_uid(&app), 1, "Test LaserJet", &choices).is_err());
        assert!(selected_print_printer(&mut st, &choices).is_none());
        start_pending_print(&mut app, &ctx, &mut st, &choices);
        assert!(st.pending_print.is_none());
        assert!(app.session.log.iter().any(|l| l.contains("No system printer found")));

        // The dialog's Print button is disabled: clicking it freezes nothing.
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let mut open = true;
        let draw = |app: &mut CadApp, open: &mut bool, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                dialog_with_choices(app, ui.ctx(), open, &choices);
            });
            out.textures_delta.clear();
            out
        };
        draw(&mut app, &mut open, Vec::new());
        find_frames_on_stored_state(&mut app, &ctx);
        let out = draw(&mut app, &mut open, Vec::new());
        assert_eq!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().sheets.len(), 1);
        let why = crate::tl!("No system printer found. Install or connect a printer, or save PDFs instead.");
        assert!(find_text_rect(&out, why).is_some(), "the Print row explains that no system printer was found");
        let print_label = crate::tl!("Print");
        let at = find_text_rect_exact(&out, print_label).expect("the action bar has a Print button").center();
        draw(&mut app, &mut open, vec![egui::Event::PointerMoved(at)]);
        draw(&mut app, &mut open, vec![pointer_button(at, true)]);
        draw(&mut app, &mut open, vec![pointer_button(at, false)]);
        assert!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().pending_print.is_none(), "a disabled Print button freezes nothing");
        assert!(!app.session.log.iter().any(|l| l.contains("Sent to printer") || l.contains("Failed to print")));
    }

    fn print_plan_fixture_sheets() -> Vec<MultiPlotSheet> {
        let layout_page = PageSetup {
            paper: "ISO A3 (297.00 x 420.00 MM)".into(),
            width_mm: 297.0,
            height_mm: 420.0,
            landscape: true,
            scale_to_fit: false,
            scale: 0.5,
            plot_style_table: "monochrome.ctb".into(),
            ..PageSetup::default()
        };
        let frame_page = PageSetup {
            paper: "ISO A4 (210.00 x 297.00 MM)".into(),
            width_mm: 210.0,
            height_mm: 297.0,
            landscape: false,
            plot_area: "window".into(),
            scale_to_fit: true,
            center: true,
            ..PageSetup::default()
        };
        vec![
            MultiPlotSheet { enabled: true, source: SheetSource::Layout("Layout1".into()), page: layout_page, preview_texture: None },
            MultiPlotSheet {
                enabled: true,
                source: SheetSource::ModelFrame(bounds(1.0, 2.0, 421.0, 299.0)),
                page: frame_page,
                preview_texture: None,
            },
            sheet(false, SheetSource::Layout("Unchecked".into())),
        ]
    }

    /// A model-space frame whose size matches no standard paper: its sheet keeps its own size
    /// in millimetres and its landscape orientation comes from the frame's width and height.
    fn custom_frame_sheet(width_mm: f64, height_mm: f64) -> MultiPlotSheet {
        let (short, long) = (width_mm.min(height_mm), width_mm.max(height_mm));
        let page = PageSetup {
            paper: format!("User ({short:.2} x {long:.2} MM)"),
            width_mm: short,
            height_mm: long,
            margins_mm: [5.0; 4],
            landscape: width_mm > height_mm,
            plot_area: "window".into(),
            scale_to_fit: true,
            center: true,
            ..PageSetup::default()
        };
        MultiPlotSheet { enabled: true, source: SheetSource::ModelFrame(bounds(0.0, 0.0, width_mm, height_mm)), page, preview_texture: None }
    }

    /// The layout prints by its layout name, on the printer's own name for A3.
    fn assert_layout_print_plan(sheet: &PrintPlanSheet) {
        assert_eq!(sheet.name, "📄 Layout1");
        assert_eq!(sheet.paper, "ISO A3 (297.00 x 420.00 MM)");
        assert!(sheet.landscape);
        let p = &sheet.params;
        assert_eq!(p["device"], "Test LaserJet");
        assert_eq!(p["copies"], 3);
        assert_eq!(p["layout"], "Layout1");
        assert_eq!(p["paper"], "A3", "the printer's paper of the sheet's size is used");
        assert_eq!(p["landscape"], json!(true));
        assert_eq!(p["fit"], json!(false));
        assert_eq!(p["scale"], json!(0.5));
        assert_eq!(p["plotStyleTable"], "monochrome.ctb");
        assert!(p.get("path").is_none() && p.get("window").is_none());
    }

    /// The model-space frame prints its window fitted to A4, without overwriting Model's saved
    /// plot style table or lineweights with the page's default "None" and default true.
    fn assert_model_frame_print_plan(sheet: &PrintPlanSheet) {
        assert_eq!(sheet.paper, "ISO A4 (210.00 x 297.00 MM)");
        assert!(!sheet.landscape);
        let p = &sheet.params;
        assert_eq!(p["device"], "Test LaserJet");
        assert_eq!(p["copies"], 3);
        assert_eq!(p["layout"], "Model");
        assert_eq!(p["plotArea"], "window");
        assert_eq!(p["window"], json!([[1.0, 2.0], [421.0, 299.0]]));
        assert_eq!(p["paper"], "A4");
        assert_eq!(p["landscape"], json!(false));
        assert_eq!(p["fit"], json!(true));
        assert_eq!(p["center"], json!(true));
        assert!(p.get("plotStyleTable").is_none(), "Model's saved plot style table stays in effect");
        assert!(p.get("lineweights").is_none(), "Model's saved lineweights stay in effect");
        assert!(p.get("path").is_none());
    }

    /// A model sheet that sets its own plot style table and lineweights passes them on.
    fn assert_model_own_plot_settings_pass_through() {
        let mut own = sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 100.0, 100.0)));
        own.page.plot_style_table = "acad.ctb".into();
        own.page.lineweights = false;
        let one = print_plan_sheet(&own, &test_printer(), 1, None).unwrap();
        assert_eq!(one.params["plotStyleTable"], "acad.ctb");
        assert_eq!(one.params["lineweights"], json!(false));
    }

    /// A paper the printer lists by the sheet's own name is kept as it is.
    fn assert_a_printer_paper_of_the_same_name_is_kept() {
        let a4 = "ISO A4 (210.00 x 297.00 MM)";
        let named = printer_device("Named", vec![paper(a4, 210.0, 297.0, [5.0; 4])], true);
        let mut named_sheet = sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 210.0, 297.0)));
        named_sheet.page.paper = a4.into();
        named_sheet.page.width_mm = 210.0;
        named_sheet.page.height_mm = 297.0;
        named_sheet.page.landscape = false;
        assert_eq!(print_plan_sheet(&named_sheet, &named, 1, None).unwrap().params["paper"], a4);
    }

    #[test]
    fn a_print_plan_carries_the_printer_copies_and_each_sheets_page_settings() {
        let choices = choices_with(vec![test_printer()]);
        let sheets = print_plan_fixture_sheets();
        let mut st = default_state(4, Some(9));
        st.sheets = sheets;
        st.print_copies = 3;
        let pending = freeze_pending_print(&st, Some(9), 12, "test laserjet", &choices).unwrap();
        assert_eq!(pending.printer, "Test LaserJet", "the printer keeps the device's own name");
        assert_eq!(pending.copies, 3);
        assert_eq!((pending.generation, pending.uid, pending.revision), (4, Some(9), 12));
        assert_eq!(pending.plan.len(), 2, "only the checked sheets are planned");
        assert_layout_print_plan(&pending.plan[0]);
        assert_model_frame_print_plan(&pending.plan[1]);
        assert_model_own_plot_settings_pass_through();
        assert_a_printer_paper_of_the_same_name_is_kept();
    }

    #[test]
    fn print_paper_choices_put_a4_and_a3_first_for_windows_style_names() {
        let dev = printer_device(
            "Windows",
            vec![
                paper("Printer default (128 x 182 mm)", 128.0, 182.0, [0.0; 4]),
                paper("ANSI A (8.50 x 11.00 Inches)", 215.9, 279.4, [6.35; 4]),
                paper("ISO A3 (297.00 x 420.00 MM)", 297.0, 420.0, [5.0; 4]),
                paper("ISO A4 (210.00 x 297.00 MM)", 210.0, 297.0, [5.0; 4]),
                paper("ISO A5 (148.00 x 210.00 MM)", 148.0, 210.0, [5.0; 4]),
            ],
            true,
        );
        assert_eq!(
            print_paper_names(&dev),
            vec![
                "ISO A4 (210.00 x 297.00 MM)",
                "ISO A3 (297.00 x 420.00 MM)",
                "Printer default (128 x 182 mm)",
                "ANSI A (8.50 x 11.00 Inches)",
                "ISO A5 (148.00 x 210.00 MM)",
            ]
        );
    }

    #[test]
    fn print_paper_a4_fits_every_nonstandard_frame_in_its_own_orientation() {
        let choices = choices_with(vec![test_printer()]);
        let sheets = vec![custom_frame_sheet(5.04 * 25.4, 7.17 * 25.4), custom_frame_sheet(19.69 * 25.4, 13.90 * 25.4)];
        assert_eq!((sheets[0].page.landscape, sheets[1].page.landscape), (false, true), "frame orientation comes from its dimensions");
        let mut st = default_state(2, Some(7));
        st.sheets = sheets;
        st.print_paper = Some("A4".into());
        let pending = freeze_pending_print(&st, Some(7), 3, "Test LaserJet", &choices).unwrap();
        assert_eq!(pending.print_paper.as_deref(), Some("A4"));
        assert_eq!(pending.plan.len(), 2);
        for (entry, original) in pending.plan.iter().zip(&st.sheets) {
            assert_eq!(entry.paper, "A4 (fit)", "the confirmation shows the fitted printer paper");
            assert_eq!(entry.landscape, original.page.landscape, "the sheet keeps its own orientation");
            let p = &entry.params;
            assert_eq!(p["device"], "Test LaserJet");
            assert_eq!(p["paper"], "A4", "the chosen printer paper overrides the custom sheet size");
            assert_eq!(p["fit"], json!(true), "every checked sheet is fitted to the chosen paper");
            assert_eq!(p["landscape"], json!(original.page.landscape));
            assert!(
                p.get("width").is_none() && p.get("height").is_none() && p.get("margins").is_none(),
                "the custom width/height/margins do not override the chosen paper: {p}"
            );
            assert!(p.get("scale").is_none(), "fitting replaces a fixed scale");
        }
        assert_eq!(pending.plan[0].params["landscape"], json!(false));
        assert_eq!(pending.plan[1].params["landscape"], json!(true));
    }

    #[test]
    fn sheet_size_is_the_default_and_keeps_the_v510_print_plan() {
        let choices = choices_with(vec![test_printer()]);
        let mut st = default_state(1, None);
        assert_eq!(st.print_paper, None, "Print paper starts on Sheet size");
        st.sheets = print_plan_fixture_sheets();
        st.print_copies = 3;
        let pending = freeze_pending_print(&st, None, 1, "Test LaserJet", &choices).unwrap();
        assert_eq!(pending.print_paper, None);
        assert_layout_print_plan(&pending.plan[0]);
        assert_model_frame_print_plan(&pending.plan[1]);
        // In Sheet size mode a non-standard frame keeps its own size and is not forced onto a
        // standard printer paper, just as v5.10 printed it.
        st.sheets = vec![custom_frame_sheet(5.04 * 25.4, 7.17 * 25.4)];
        st.print_copies = 1;
        let pending = freeze_pending_print(&st, None, 1, "Test LaserJet", &choices).unwrap();
        assert_eq!(pending.plan[0].paper, "128.0 × 182.1 mm");
        let p = &pending.plan[0].params;
        assert!(p.get("paper").is_none(), "Sheet size does not force a printer paper on a custom sheet");
        let w = p["width"].as_f64().unwrap();
        let h = p["height"].as_f64().unwrap();
        assert!((w - 5.04 * 25.4).abs() < 1e-6 && (h - 7.17 * 25.4).abs() < 1e-6, "{p}");
        assert_eq!(p["margins"], json!([5.0, 5.0, 5.0, 5.0]));
        assert_eq!(p["fit"], json!(true), "the frame's own fit stays");
        assert_eq!(p["landscape"], json!(false));
    }

    #[test]
    fn a_frozen_print_is_refused_when_the_print_paper_changes() {
        let _guard = super::test_lock();
        let choices = choices_with(vec![test_printer()]);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        let generation = MULTIPLOT_GEN.load(Ordering::Relaxed);
        let mut st = default_state(generation, drawing_uid(&app));
        st.sheets = vec![custom_frame_sheet(5.04 * 25.4, 7.17 * 25.4)];
        st.print_paper = Some("A4".into());
        let freeze = |st: &mut MultiPlotState, app: &CadApp| {
            let p = freeze_pending_print(st, drawing_uid(app), drawing_revision(app), "Test LaserJet", &choices).unwrap();
            st.pending_print = Some(p);
        };
        freeze(&mut st, &app);
        assert_eq!(st.pending_print.as_ref().unwrap().plan[0].params["paper"], "A4");
        assert_eq!(st.pending_print.as_ref().unwrap().plan[0].params["fit"], json!(true));
        assert!(validate_pending_print(&app, &st, &choices).is_ok(), "an unchanged dialog still matches");
        // Print paper changed to A3 after Print: Confirm Print refuses and runs no plot command.
        st.print_paper = Some("A3".into());
        let err = validate_pending_print(&app, &st, &choices).unwrap_err();
        assert!(err.contains("Nothing was printed"), "{err}");
        let mark = app.session.log_mark();
        confirm_pending_print(&mut app, &mut st, &choices);
        let log = app.session.log_since(mark);
        assert!(log.iter().any(|l| l.contains("Nothing was printed")), "{log:?}");
        assert!(!log.iter().any(|l| l.contains("Failed to print") || l.contains("Sent to printer")), "no plot command ran: {log:?}");
        assert!(st.pending_print.is_none(), "a refused confirmation closes");
        // Switching back to Sheet size after Print is refused just the same.
        st.print_paper = Some("A4".into());
        freeze(&mut st, &app);
        st.print_paper = None;
        let err = validate_pending_print(&app, &st, &choices).unwrap_err();
        assert!(err.contains("Nothing was printed"), "{err}");
    }

    #[test]
    fn copies_are_clamped_to_the_engine_range() {
        assert_eq!(clamp_copies(0), 1);
        assert_eq!(clamp_copies(1), 1);
        assert_eq!(clamp_copies(5), 5);
        assert_eq!(clamp_copies(MAX_COPIES as u32), MAX_COPIES as u32);
        assert_eq!(clamp_copies(u32::MAX), MAX_COPIES as u32);
        let choices = choices_with(vec![test_printer()]);
        let mut st = default_state(1, None);
        st.sheets = vec![sheet(true, SheetSource::Layout("Layout1".into()))];
        st.print_copies = 0;
        let low = freeze_pending_print(&st, None, 1, "Test LaserJet", &choices).unwrap();
        assert_eq!((low.copies, low.plan[0].params["copies"].clone()), (1, json!(1)));
        st.print_copies = u32::MAX;
        let high = freeze_pending_print(&st, None, 1, "Test LaserJet", &choices).unwrap();
        assert_eq!((high.copies, high.plan[0].params["copies"].clone()), (MAX_COPIES as u32, json!(MAX_COPIES)));
        // No checked sheet: nothing to freeze.
        st.print_copies = 1;
        st.sheets = vec![sheet(false, SheetSource::Layout("Layout1".into()))];
        let err = freeze_pending_print(&st, None, 1, "Test LaserJet", &choices).unwrap_err();
        assert!(err.contains("No sheets to plot"), "{err}");
        // An unknown device name is not a printer to print on.
        st.sheets = vec![sheet(true, SheetSource::Layout("Layout1".into()))];
        let err = freeze_pending_print(&st, None, 1, "No Such Printer", &choices).unwrap_err();
        assert!(err.contains("not available"), "{err}");
        // A file device is not a system printer either.
        let file_only = choices_with(vec![printer_device("CADCraft PDF", vec![paper("A4", 210.0, 297.0, [5.0; 4])], false)]);
        assert!(freeze_pending_print(&st, None, 1, "CADCraft PDF", &file_only).is_err());
    }

    #[test]
    fn a_frozen_print_is_refused_when_the_sheets_drawing_generation_or_printer_changes() {
        let _guard = super::test_lock();
        let choices = choices_with(vec![test_printer()]);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        let generation = MULTIPLOT_GEN.load(Ordering::Relaxed);
        let mut st = default_state(generation, drawing_uid(&app));
        handle_find_frames(&mut app, &mut st);
        let layout = sheet(true, SheetSource::Layout("Layout1".into()));
        st.sheets.push(layout);
        st.print_copies = 2;
        assert_eq!(st.sheets.iter().filter(|s| s.enabled).count(), 2);
        // Freeze, exactly as pressing Print does.
        let freeze = |st: &mut MultiPlotState, app: &CadApp| {
            let p = freeze_pending_print(st, drawing_uid(app), drawing_revision(app), "Test LaserJet", &choices).unwrap();
            st.pending_print = Some(p);
        };
        freeze(&mut st, &app);
        assert_eq!(validate_pending_print(&app, &st, &choices).unwrap().plan.len(), 2, "an unchanged dialog still matches");

        // 1. A checked sheet's paper changed after Print: refused, and Confirm Print prints nothing.
        let old = st.sheets[0].page.clone();
        st.sheets[0].page.paper = "ISO A3 (297.00 x 420.00 MM)".into();
        st.sheets[0].page.width_mm = 297.0;
        st.sheets[0].page.height_mm = 420.0;
        let err = validate_pending_print(&app, &st, &choices).unwrap_err();
        assert!(err.contains("Nothing was printed"), "{err}");
        let mark = app.session.log_mark();
        confirm_pending_print(&mut app, &mut st, &choices);
        let log = app.session.log_since(mark);
        assert!(log.iter().any(|l| l.contains("Nothing was printed")), "{log:?}");
        assert!(!log.iter().any(|l| l.contains("Failed to print") || l.contains("Sent to printer")), "no plot command ran: {log:?}");
        assert!(st.pending_print.is_none(), "a refused confirmation closes");
        st.sheets[0].page = old;

        // 2. A sheet was unchecked after Print: the plan no longer matches.
        freeze(&mut st, &app);
        st.sheets[1].enabled = false;
        assert!(validate_pending_print(&app, &st, &choices).is_err());
        st.sheets[1].enabled = true;

        // 3. The drawing was edited after Print (its revision changed).
        freeze(&mut st, &app);
        app.session.execute("rectang", &json!({ "p1": [500.0, 0.0], "p2": [600.0, 100.0] })).unwrap();
        let err = validate_pending_print(&app, &st, &choices).unwrap_err();
        assert!(err.contains("Nothing was printed"), "{err}");

        // 4. The dialog was opened again (another generation).
        let mut st_new = default_state(generation, drawing_uid(&app));
        st_new.sheets = st.sheets.clone();
        freeze(&mut st_new, &app);
        MULTIPLOT_GEN.fetch_add(1, Ordering::Relaxed);
        assert!(validate_pending_print(&app, &st_new, &choices).is_err());
        st_new.generation = MULTIPLOT_GEN.load(Ordering::Relaxed);

        // 5. Another drawing became active (another uid).
        freeze(&mut st_new, &app);
        app.session.execute("new", &json!({})).unwrap();
        assert_ne!(drawing_uid(&app), st_new.uid);
        assert!(validate_pending_print(&app, &st_new, &choices).is_err());

        // 6. The printer is no longer listed: refused before anything is printed.
        let mut app2 = CadApp::new(Session::new(), crate::Services::default());
        app2.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app2.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        let mut st2 = default_state(MULTIPLOT_GEN.load(Ordering::Relaxed), drawing_uid(&app2));
        handle_find_frames(&mut app2, &mut st2);
        let p = freeze_pending_print(&st2, drawing_uid(&app2), drawing_revision(&app2), "Test LaserJet", &choices).unwrap();
        st2.pending_print = Some(p);
        let without = choices_with(vec![]);
        let err = validate_pending_print(&app2, &st2, &without).unwrap_err();
        assert!(err.contains("no longer available"), "{err}");
        let mark = app2.session.log_mark();
        confirm_pending_print(&mut app2, &mut st2, &without);
        assert!(st2.pending_print.is_none());
        let log = app2.session.log_since(mark);
        assert!(log.iter().any(|l| l.contains("no longer available")), "{log:?}");
        assert!(!log.iter().any(|l| l.contains("Failed to print") || l.contains("Sent to printer")), "no plot command ran: {log:?}");
    }

    #[test]
    fn pressing_print_freezes_a_confirmation_that_cancel_drops() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        let choices = choices_with(vec![test_printer()]);
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let mut open = true;
        let draw = |app: &mut CadApp, open: &mut bool, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                dialog_with_choices(app, ui.ctx(), open, &choices);
            });
            out.textures_delta.clear();
            out
        };
        draw(&mut app, &mut open, Vec::new());
        find_frames_on_stored_state(&mut app, &ctx);
        // Two copies to print.
        let mut st = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap();
        st.print_copies = 2;
        set_temp(&ctx, MULTIPLOT_STATE_KEY, st);
        let out = draw(&mut app, &mut open, Vec::new());
        assert!(find_text_rect_exact(&out, crate::tl!("Print paper:")).is_some(), "the Print row has a Print paper combo");
        assert!(find_text_rect_exact(&out, crate::tl!("Sheet size")).is_some(), "Print paper starts on Sheet size");
        // Press Print: nothing is sent; the confirmation freezes the printer, copies and sheet.
        let at = find_text_rect_exact(&out, crate::tl!("Print")).expect("the action bar has a Print button").center();
        draw(&mut app, &mut open, vec![egui::Event::PointerMoved(at)]);
        draw(&mut app, &mut open, vec![pointer_button(at, true)]);
        draw(&mut app, &mut open, vec![pointer_button(at, false)]);
        draw(&mut app, &mut open, Vec::new());
        let out = draw(&mut app, &mut open, Vec::new());
        let pending = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().pending_print.clone().expect("Print opens a confirmation");
        assert_eq!(pending.printer, "Test LaserJet");
        assert_eq!(pending.copies, 2);
        assert_eq!(pending.print_paper, None, "Sheet size was frozen as the print paper");
        assert_eq!(pending.plan.len(), 1);
        assert_eq!(pending.plan[0].params["device"], "Test LaserJet");
        assert_eq!(pending.plan[0].params["copies"], 2);
        assert!(
            !app.session.log.iter().any(|l| l.contains("Sent to printer") || l.contains("Failed to print")),
            "nothing went to the printer before confirming"
        );
        // The confirmation shows the printer, sheet count, copies, paper and orientation.
        assert!(find_text_rect_exact(&out, crate::tl!("Check before printing")).is_some(), "the confirmation window is open");
        assert!(find_text_rect(&out, "Test LaserJet").is_some(), "the printer is shown");
        assert!(find_text_rect_exact(&out, "2").is_some(), "the copies count is shown");
        let sheet_line = crate::tf!(
            "{n}. {name} — {paper} ({orientation})",
            n = 1,
            name = pending.plan[0].name,
            paper = pending.plan[0].paper,
            orientation = crate::tl!("Portrait")
        );
        assert!(find_text_rect_exact(&out, &sheet_line).is_some(), "the sheet's paper and orientation are shown: {sheet_line}");
        // Cancel drops it: nothing is printed and the confirmation closes.
        let cancel_at = find_text_rect_exact(&out, crate::tl!("Cancel")).expect("Cancel button").center();
        draw(&mut app, &mut open, vec![egui::Event::PointerMoved(cancel_at)]);
        draw(&mut app, &mut open, vec![pointer_button(cancel_at, true)]);
        let _ = draw(&mut app, &mut open, vec![pointer_button(cancel_at, false)]);
        assert!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().pending_print.is_none(), "Cancel clears the pending print");
        // The confirmation closes from the next frame on.
        let out = draw(&mut app, &mut open, Vec::new());
        assert!(find_text_rect_exact(&out, crate::tl!("Check before printing")).is_none(), "the confirmation window is gone");
        assert!(!app.session.log.iter().any(|l| l.contains("Sent to printer") || l.contains("Failed to print")));
    }

    #[test]
    fn closing_the_dialog_or_switching_drawings_drops_a_pending_print() {
        let _guard = super::test_lock();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        let choices = choices_with(vec![test_printer()]);
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0));
        let mut st = default_state(MULTIPLOT_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        handle_find_frames(&mut app, &mut st);
        st.pending_print = Some(freeze_pending_print(&st, drawing_uid(&app), drawing_revision(&app), "Test LaserJet", &choices).unwrap());
        set_temp(&ctx, MULTIPLOT_STATE_KEY, st);
        // Closing the dialog (its window's X or Close) clears a pending confirmation.
        let mut open = false;
        let raw = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            dialog_with_choices(&mut app, ui.ctx(), &mut open, &choices);
        });
        out.textures_delta.clear();
        assert!(temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap().pending_print.is_none(), "closing the dialog drops the pending print");
        // Switching to another drawing starts the dialog afresh: no pending print from the old drawing.
        let mut open = true;
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        let mut st = default_state(MULTIPLOT_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        handle_find_frames(&mut app, &mut st);
        st.pending_print = Some(freeze_pending_print(&st, drawing_uid(&app), drawing_revision(&app), "Test LaserJet", &choices).unwrap());
        set_temp(&ctx, MULTIPLOT_STATE_KEY, st);
        app.session.execute("new", &json!({})).unwrap();
        let raw = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            dialog_with_choices(&mut app, ui.ctx(), &mut open, &choices);
        });
        out.textures_delta.clear();
        let st = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap();
        assert!(st.pending_print.is_none(), "the new drawing's dialog has no pending print");
        assert_eq!(st.uid, drawing_uid(&app));
    }
}
