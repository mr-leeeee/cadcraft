//! The Multi-Plot dialog (MULTIPLOT): batch plotting several sheets to PDF.
//!
//! The dialog lists layouts and sheet frames found in model space (`PDFBOOK`'s frame search),
//! lets the user pick the frames, check the sheets to plot and edit their paper, orientation and
//! device, preview a sheet in a large window, and save either one PDF per checked sheet or the
//! checked layouts as one merged multi-page PDF. Every plot goes through the engine's `plot`
//! command, so the dialog only reads the drawing and changes it through the same commands.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use cadcraft_doc::{Drawing, PageSetup, PlotterConfig, Space};
use cadcraft_engine::cmd::{Frame, FrameFindOptions, frame_books_with_options, publish_file_parts};
use cadcraft_geom::Bounds2;
use egui::TextureHandle;
use serde_json::{Value, json};

use super::{Action, CadApp, PageChoices, apply_page_change, device_label, no_drawing, plot_page, set_temp, style_label, temp};
use crate::Pick;

/// Bumped each time MULTIPLOT opens its dialog, so it starts again from the drawing's sheets.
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
    output_path: String,
    /// Match only frames of exactly `frame_height` mm on a standard paper.
    exact_match: bool,
    aspect_tolerance: f64,
    min_size_mm: f64,
    max_size_mm: f64,
    /// The sheet row under the pointer in the dialog, highlighted on the canvas.
    hovered_sheet: Option<usize>,
    /// The sheet row last clicked in the dialog, highlighted on the canvas.
    selected_sheet: Option<usize>,
    show_preview_modal: bool,
    preview_modal_sheet: Option<usize>,
}

/// The output button pressed in the dialog.
#[derive(Clone, Copy)]
enum MultiPlotOutput {
    /// One PDF file per checked sheet.
    Individual,
    /// One multi-page PDF of the checked layouts.
    Merged,
}

/// Buttons pressed in a frame of the dialog, handled after it is drawn.
#[derive(Default)]
struct MultiPlotFlags {
    find_frames: bool,
    preview_all: bool,
    close: bool,
    save_each: bool,
    save_merged: bool,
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

/// The sheets a new dialog lists: Model (its extents) and every layout in tab order.
fn default_state(d: &Drawing, generation: u32, uid: Option<u64>) -> MultiPlotState {
    let mut ext = d.extents(&Space::Model);
    if ext.is_empty() {
        ext = Bounds2::new(cadcraft_geom::Vec2::ZERO, cadcraft_geom::Vec2::new(12.0, 9.0));
    }
    let mut model_page = plot_page(d, "Model");
    model_page.plot_area = "window".into();
    model_page.plot_window = [ext.min.x, ext.min.y, ext.max.x, ext.max.y];
    model_page.center = true;
    let mut sheets = vec![model_sheet(model_page, ext, false)];
    let mut layouts: Vec<&cadcraft_doc::Layout> = d.layouts.iter().collect();
    layouts.sort_by_key(|l| l.tab_order);
    sheets.extend(layouts.into_iter().map(|l| layout_sheet(&l.name, &l.page)));
    MultiPlotState {
        generation,
        uid,
        sheets,
        frame_height: 297.0,
        unit: 1.0,
        layer_filter: "paper".into(),
        output_path: String::new(),
        exact_match: true,
        aspect_tolerance: 0.3,
        min_size_mm: 50.0,
        max_size_mm: 2000.0,
        hovered_sheet: None,
        selected_sheet: None,
        show_preview_modal: false,
        preview_modal_sheet: None,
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
/// does not list every frame twice) and cap the list at [`MAX_FRAME_SHEETS`]. Returns how many
/// were added and whether the cap cut the search short.
fn add_frame_sheets(sheets: &mut Vec<MultiPlotSheet>, books: &[Vec<Frame>], unit: f64) -> (usize, bool) {
    sheets.retain(|s| !matches!(s.source, SheetSource::ModelFrame(_)));
    let mut added = 0;
    let mut capped = false;
    for f in books.iter().flatten() {
        if added >= MAX_FRAME_SHEETS {
            capped = true;
            break;
        }
        sheets.push(model_sheet(frame_page(f, unit), f.window, true));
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
    let (added, capped) = add_frame_sheets(&mut st.sheets, &books, unit);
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
    /// Whether the sheet's dialog row is hovered or was clicked.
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
        out.push(SheetOverlay {
            index,
            number: out.len() + 1,
            bounds,
            checked: s.enabled,
            highlighted: st.hovered_sheet == Some(index) || st.selected_sheet == Some(index),
        });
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
    Some(enabled)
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

/// The checked sheets as layout names for one merged multi-page PDF, or `None` when a checked
/// sheet is a model window or frame: only layouts merge into one PDF.
fn merged_pdf_layouts(sheets: &[MultiPlotSheet]) -> Option<Vec<String>> {
    let enabled: Vec<&MultiPlotSheet> = sheets.iter().filter(|s| s.enabled).collect();
    if enabled.is_empty() {
        return None;
    }
    enabled
        .iter()
        .map(|s| match &s.source {
            SheetSource::Layout(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// Whether `path` names a PDF file: Multi-Plot writes PDFs only, and `plot` takes its format
/// from the extension.
fn is_pdf_path(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Save the checked sheets through the `plot` command: one PDF each, or the layouts merged (on
/// each layout's own saved page setup). Returns whether at least one file was written.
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
            let Some(names) = merged_pdf_layouts(sheets) else {
                app.session
                    .echo(crate::tl!("Merged PDF supports layouts only. Use Save Individual PDFs when frame or model window sheets are included."));
                return false;
            };
            match app.run("plot", json!({ "layouts": names, "path": base })) {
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
    // Refused before asking for a path: merged output takes layouts only.
    if matches!(mode, MultiPlotOutput::Merged) && merged_pdf_layouts(&enabled).is_none() {
        app.session.echo(crate::tl!("Merged PDF supports layouts only. Use Save Individual PDFs when frame or model window sheets are included."));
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

fn draw_toolbar(ui: &mut egui::Ui, st: &mut MultiPlotState, layouts: &[(String, PageSetup)], flags: &mut MultiPlotFlags) {
    ui.horizontal(|ui| {
        flags.find_frames =
            ui.button(crate::tl!("Find Frames")).on_hover_text(crate::tl!("Add sheet frames (closed polylines) found in model space")).clicked();
        if ui.button(crate::tl!("Add Layouts")).on_hover_text(crate::tl!("Add layouts not already in the list as sheets")).clicked() {
            add_layout_sheets(&mut st.sheets, layouts);
        }
        if ui.button(crate::tl!("Clear All")).clicked() {
            st.sheets.clear();
        }
        ui.separator();
        flags.preview_all = ui.button(crate::tl!("Preview All")).on_hover_text(crate::tl!("Generate previews for each sheet")).clicked();
    });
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
            ui.add(egui::DragValue::new(&mut st.min_size_mm).speed(1.0).range(10.0..=5000.0));
            ui.label(crate::tl!("Max (mm):"));
            ui.add(egui::DragValue::new(&mut st.max_size_mm).speed(1.0).range(100.0..=10000.0));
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
/// under the pointer or was clicked this frame (to highlight its sheet on the canvas).
fn draw_sheet_row(
    ui: &mut egui::Ui,
    app: &mut CadApp,
    ctx: &egui::Context,
    index: usize,
    sheet: &mut MultiPlotSheet,
    choices: &PageChoices,
) -> (Option<usize>, Option<usize>, bool, bool) {
    let name = sheet_source_label(&sheet.source);
    let check = ui.checkbox(&mut sheet.enabled, "");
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
    let clicked = hovered && ui.input(|i| i.pointer.primary_clicked());
    ui.end_row();
    (preview, remove, hovered, clicked)
}

fn draw_sheet_grid(ui: &mut egui::Ui, app: &mut CadApp, ctx: &egui::Context, st: &mut MultiPlotState, choices: &PageChoices) {
    egui::ScrollArea::vertical().id_salt("multiplot_sheets_scroll").max_height(300.0).show(ui, |ui| {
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
            let (mut hovered_row, mut clicked_row) = (None, None);
            for (i, sheet) in st.sheets.iter_mut().enumerate() {
                let (preview, remove, hovered, clicked) = draw_sheet_row(ui, app, ctx, i, sheet, choices);
                to_preview = to_preview.or(preview);
                to_remove = to_remove.or(remove);
                if hovered {
                    hovered_row = Some(i);
                }
                if clicked {
                    clicked_row = Some(i);
                }
            }
            if let Some(i) = clicked_row {
                st.selected_sheet = Some(i);
            }
            if let Some(i) = to_remove {
                st.sheets.remove(i);
                st.selected_sheet = match st.selected_sheet {
                    Some(s) if s == i => None,
                    Some(s) if s > i => Some(s - 1),
                    other => other,
                };
                hovered_row = match hovered_row {
                    Some(h) if h == i => None,
                    Some(h) if h > i => Some(h - 1),
                    other => other,
                };
            }
            st.hovered_sheet = hovered_row.filter(|&h| h < st.sheets.len());
            st.selected_sheet = st.selected_sheet.filter(|&s| s < st.sheets.len());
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

/// The Multi-Plot dialog: list and edit sheets, find frames, preview and batch plot to PDF.
pub(super) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) -> Action {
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
    let choices = PageChoices::new(ctx, d);
    let mut st = temp::<MultiPlotState>(ctx, MULTIPLOT_STATE_KEY)
        .filter(|s| s.generation == generation && s.uid == uid)
        .unwrap_or_else(|| default_state(d, generation, uid));
    let mut flags = MultiPlotFlags::default();
    egui::Window::new(crate::tl!("Multi-Plot"))
        .id(egui::Id::unique("multiplot_window"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_width(760.0)
        .show(ctx, |ui| {
            draw_toolbar(ui, &mut st, &layouts, &mut flags);
            ui.separator();
            draw_frame_options(ui, &mut st);
            ui.separator();
            draw_sheet_grid(ui, app, ctx, &mut st, &choices);
            ui.separator();
            draw_output_row(ui, &mut st);
            ui.label(egui::RichText::new(crate::tl!("Merged PDF uses each layout's own saved page setup.")).weak());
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
                        .on_hover_text(crate::tl!("Save the checked layouts as one multi-page PDF"))
                        .clicked();
                });
            });
        });
    if flags.close {
        *open = false;
    }
    if flags.find_frames {
        handle_find_frames(app, &mut st);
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
        assert_eq!(
            multiplot_individual_paths("/tmp/out/Plan.pdf", &sheets),
            vec!["/tmp/out/Plan_Sheet A.pdf", "/tmp/out/Plan_Model_1.pdf", "/tmp/out/Plan_Model_2.pdf", "/tmp/out/Plan_Model_3.pdf"]
        );
        // Disabled sheets get no file, and no number.
        let sheets = vec![
            sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
            sheet(true, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0))),
        ];
        assert_eq!(multiplot_individual_paths("C:\\work\\Plan.pdf", &sheets), vec!["C:\\work\\Plan_Model_1.pdf"]);
    }

    #[test]
    fn individual_pdfs_sanitize_layout_names_and_use_a_default_stem() {
        let sheets = vec![sheet(true, SheetSource::Layout("A:B/C*D?\"E<F>G|H".into()))];
        assert_eq!(multiplot_individual_paths("Plan.pdf", &sheets), vec!["Plan_A_B_C_D__E_F_G_H.pdf"]);
        assert_eq!(multiplot_individual_paths("/out/Plan.pdf", &[sheet(true, SheetSource::Layout("L1".into()))]), vec!["/out/Plan_L1.pdf"]);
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
    fn merged_pdf_takes_only_layouts() {
        let layouts = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(true, SheetSource::Layout("Layout2".into()))];
        assert_eq!(merged_pdf_layouts(&layouts), Some(vec!["Layout1".to_string(), "Layout2".to_string()]));
        // A disabled model sheet is ignored; an enabled one blocks the merge.
        let mixed = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))];
        assert_eq!(merged_pdf_layouts(&mixed), Some(vec!["Layout1".to_string()]));
        let mixed = vec![sheet(true, SheetSource::Layout("Layout1".into())), sheet(true, SheetSource::ModelWindow(bounds(0.0, 0.0, 100.0, 100.0)))];
        assert_eq!(merged_pdf_layouts(&mixed), None);
        assert_eq!(merged_pdf_layouts(&[]), None, "nothing checked: nothing to merge");
    }

    #[test]
    fn the_dialog_draws_the_model_and_layouts_and_the_command_opens_it() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        assert!(super::super::route(&mut app, "multiplot", &Value::Null).is_some());
        assert_eq!(app.ui.dialog.as_deref(), Some("multiplot"));
        let mut open = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open);
        });
        out.textures_delta.clear();
        assert!(open, "the dialog stays open while drawing");
        let st = temp::<MultiPlotState>(&ctx, MULTIPLOT_STATE_KEY).unwrap();
        assert!(st.sheets.iter().any(|s| matches!(s.source, SheetSource::ModelWindow(_))), "Model is listed first");
        assert!(st.sheets.iter().filter(|s| matches!(s.source, SheetSource::Layout(_))).count() >= 1, "layouts are listed");
        // The command's JSON form returns the frames the dialog's search finds for scripts.
        let r = app.session.execute("multiplot", &json!({})).unwrap();
        assert!(r["frames"].is_array() && r["skipped"].is_number());
        assert!(r["message"].as_str().is_some_and(|m| m.contains("Multi-Plot")));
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
        let (added, capped) = add_frame_sheets(&mut sheets, &found, 1.0);
        assert_eq!((added, capped), (2, false));
        // Pressing Find Frames again replaces the two frames rather than adding them twice.
        let (added, _) = add_frame_sheets(&mut sheets, &found, 1.0);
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
        let (added, capped) = add_frame_sheets(&mut sheets, &many, 1.0);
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

    fn overlay_state(sheets: Vec<MultiPlotSheet>, hovered: Option<usize>, selected: Option<usize>) -> MultiPlotState {
        let d = Drawing::new_metric();
        let mut st = default_state(&d, 1, None);
        st.sheets = sheets;
        st.hovered_sheet = hovered;
        st.selected_sheet = selected;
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
        set_temp(&ctx, MULTIPLOT_STATE_KEY, overlay_state(sheets, Some(1), Some(2)));
        let ov = canvas_overlays(&ctx);
        // Layouts have no rectangle in model space: only the three model sheets are drawn.
        assert_eq!(
            ov.iter().map(|o| (o.index, o.number, o.checked, o.highlighted)).collect::<Vec<_>>(),
            vec![(1, 1, true, true), (2, 2, false, true), (3, 3, true, false),]
        );
        assert_eq!(ov[0].bounds, bounds(0.0, 0.0, 100.0, 100.0));
        // A row clicked in the dialog is highlighted until another row is clicked.
        set_temp(
            &ctx,
            MULTIPLOT_STATE_KEY,
            overlay_state(vec![sheet(false, SheetSource::ModelFrame(bounds(0.0, 0.0, 210.0, 297.0)))], None, Some(0)),
        );
        let ov = canvas_overlays(&ctx);
        assert_eq!((ov[0].number, ov[0].checked, ov[0].highlighted), (1, false, true));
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
        set_temp(&ctx, MULTIPLOT_STATE_KEY, overlay_state(sheets, None, None));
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
    }

    #[test]
    fn find_frames_uses_the_layer_filter_and_an_empty_filter_searches_every_layer() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.execute("layer.new", &json!({ "name": "paper", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [0.0, 0.0], "p2": [210.0, 297.0] })).unwrap();
        app.session.execute("layer.new", &json!({ "name": "WALLS", "current": true })).unwrap();
        app.session.execute("rectang", &json!({ "p1": [420.0, 0.0], "p2": [630.0, 297.0] })).unwrap();
        let mut st = default_state(app.session.doc().unwrap(), 7, drawing_uid(&app));
        st.sheets.clear();
        assert_eq!(st.layer_filter, "paper", "the dialog starts on the paper layer");
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 1, "only the frame on layer paper is found");
        assert!(matches!(&st.sheets[0].source, SheetSource::ModelFrame(b) if b.min.x == 0.0));
        // Case and surrounding blanks are ignored.
        st.layer_filter = " WALLS ".into();
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 2);
        assert!(matches!(&st.sheets[1].source, SheetSource::ModelFrame(b) if b.min.x == 420.0));
        // An empty filter searches every layer.
        st.sheets.clear();
        st.layer_filter = "  ".into();
        handle_find_frames(&mut app, &mut st);
        assert_eq!(st.sheets.len(), 2);
    }
}
