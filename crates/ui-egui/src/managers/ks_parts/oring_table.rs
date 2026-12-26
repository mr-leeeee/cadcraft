//! O-ring spec table (`규격표`) — a floating, resizable window that lists every embedded O-ring
//! row (P · G · S · AN, 618 sizes) with a series filter, quick search and click-to-select.
//!
//! The window is drawn from [`palette`](super::palette) with the egui context, so the right-dock
//! palette keeps its 320 px width. Clicking a row selects that O-ring in the palette immediately
//! (series and call size, switching off `Custom`); the window stays open so another size can be
//! picked right away. `닫기` and the window's × close it.
//!
//! Table body rows are virtualized with `egui_extras::TableBody::rows`, so scrolling 618 rows
//! (or any search result) stays smooth.

use cadcraft_engine::cmd::ksparts::{self, MechKind, ORingSeries};
use egui::{RichText, vec2};
use egui_extras::{Column, TableBuilder};

use super::{State, selectable};

/// Number shown in a table cell: up to 3 decimals, trailing zeros trimmed.
fn cell_num(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Series filter buttons offered in the window header (`전체 | P | G | S | AN`).
const FILTERS: [(Option<ORingSeries>, &str); 5] =
    [(None, "All"), (Some(ORingSeries::P), "P"), (Some(ORingSeries::G), "G"), (Some(ORingSeries::S), "S"), (Some(ORingSeries::An), "AN")];

/// Filter button text: only `All` (and a worded series such as 사용자 지정) is translated; the
/// series letters P · G · S · AN stay verbatim (`S` must not become the compass `남` from ko.tsv).
fn filter_label(filter: Option<ORingSeries>, label: &'static str) -> &'static str {
    match filter {
        None | Some(ORingSeries::Custom) => crate::i18n::t(label),
        Some(_) => label,
    }
}

/// Table column headers, in order.
const HEADERS: [&str; 8] = ["Size", "Series", "ID d1", "CS", "Shaft d", "Bore", "Groove width", "Groove depth"];

/// Draw the floating O-ring spec table window.
///
/// Runs after the right-dock palette in the same frame. A row click updates `st.mech_oring_series`
/// / `st.mech_size` (and `mech_kind = ORing`), normalises and resets the preview; the row highlight
/// follows the palette's current selection on the next frame.
pub(super) fn show(ctx: &egui::Context, st: &mut State) {
    let mut open = st.oring_table_open;
    let mut close_clicked = false;
    let title = crate::i18n::t("O-ring spec table");
    egui::Window::new(title)
        .id(egui::Id::unique("ks_parts_oring_spec_table"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(780.0, 520.0))
        .min_size(vec2(480.0, 280.0))
        .show(ctx, |ui| {
            // Series filter: 전체 | P | G | S | AN
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::t("Series")).weak());
                for (value, label) in FILTERS {
                    let active = st.oring_table_filter == value;
                    if selectable(ui, active, filter_label(value, label)).clicked() && !active {
                        st.oring_table_filter = value;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(crate::i18n::t("Close")).clicked() {
                        close_clicked = true;
                    }
                });
            });
            // Quick search: designation (P-22A, AS568-110) or a d1 / CS / bore number (2.62).
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Search")).weak());
                ui.add(
                    egui::TextEdit::singleline(&mut st.oring_table_query)
                        .hint_text(crate::i18n::t("Size, d1, CS or bore (e.g. P-22A, 2.62)"))
                        .desired_width(300.0),
                );
                if !st.oring_table_query.is_empty() && ui.small_button("×").clicked() {
                    st.oring_table_query.clear();
                }
            });
            let rows = ksparts::oring_table_rows(st.oring_table_filter, &st.oring_table_query);
            let total = ksparts::orings().len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::tf!("Showing {n} of {total} sizes", n = rows.len(), total = total)).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(crate::i18n::t("Click a row to select")).weak());
                });
            });

            let selected_series = st.mech_oring_series.row_key();
            let selected_size = st.mech_size.clone();
            let table_h = (ui.available_height() - 72.0).max(160.0);
            let mut picked: Option<&'static ksparts::ORing> = None;
            TableBuilder::new(ui)
                .id_salt("ks_oring_spec_table")
                .striped(true)
                .resizable(true)
                .sense(egui::Sense::click())
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .max_scroll_height(table_h)
                .column(Column::initial(96.0).at_least(70.0).clip(true))
                .column(Column::initial(46.0).at_least(36.0).clip(true))
                .column(Column::initial(80.0).at_least(60.0).clip(true))
                .column(Column::initial(70.0).at_least(56.0).clip(true))
                .column(Column::initial(80.0).at_least(60.0).clip(true))
                .column(Column::initial(86.0).at_least(60.0).clip(true))
                .column(Column::initial(74.0).at_least(56.0).clip(true))
                .column(Column::remainder().at_least(70.0).clip(true))
                .header(22.0, |mut header| {
                    for key in HEADERS {
                        header.col(|ui| {
                            ui.label(RichText::new(crate::i18n::t(key)).strong());
                        });
                    }
                })
                .body(|body| {
                    body.rows(20.0, rows.len(), |mut row| {
                        let r = rows[row.index()];
                        let selected = selected_series == Some(r.series.as_str()) && r.size == selected_size;
                        row.set_selected(selected);
                        // `selectable(false)` keeps the labels from sensing clicks: the click
                        // falls through to the cell's `Sense::click()` so the whole row selects.
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(r.size.as_str()).monospace().strong()).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(r.series_label()).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.d1)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.cs)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.d)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.bore)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.groove_w)).selectable(false));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(cell_num(r.t_plane)).selectable(false));
                        });
                        if row.response().clicked() {
                            picked = Some(r);
                        }
                    });
                });

            if let Some(r) = picked {
                // Single click selects immediately; the window stays open for the next pick.
                st.mech_kind = MechKind::ORing;
                st.mech_oring_series = ksparts::oring_row_series(r);
                st.mech_size = r.size.clone();
                st.normalize_mech();
                st.reset_view();
                st.error = None;
            }

            ui.add_space(2.0);
            ui.label(
                RichText::new(crate::i18n::t(
                    "P·G original 36 rows: KS standard groove values. All other rows: oring formula (wall clearance 0.05 mm/side, 25 % compression: d=d1, bore=d1+1.5·CS, groove_w=CS+0.1, t_plane=0.75·CS).",
                ))
                .small()
                .weak(),
            );
        });
    if !open || close_clicked {
        st.oring_table_open = false;
    }
}
