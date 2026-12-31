//! CADKOREA — the floating utility window for Korean drafting (v5.19 stage 1, v5.20 stage 2, fork
//! `feat/multiplot-v2` only).
//!
//! The window (`CADKOREA`, F6, or Util ▸ CADKOREA) floats freely over the drawing and can be
//! collapsed into a small pill bar that keeps the favorite buttons at hand. Both states are
//! dragged freely; the window position, pill position, folded state, opacity, active tab,
//! favorites, pinned flag and the last form values are kept in the interface settings
//! ([`CadKoreaState`] in `UiState`), so they survive closing and reopening the app.
//!
//! Every button names an action of the engine catalogue (`cadcraft_engine::cmd::cadkorea::ACTIONS`):
//! the stage-1 tools run their engine command through `app.run`, connected existing commands run or
//! start as they always do (`FIND`, `QSELECT`, `LAYOFF`, `REVCLOUD` …), and actions of the next
//! stages are only listed as a short "coming next" note — never as fake buttons.

use egui::{Color32, RichText, Stroke, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use cadcraft_engine::cmd::cadkorea::{ACTIONS, Action, DEFAULT_FAVORITES, Invoke, Tab, action, visible_actions};

use super::CadApp;
use crate::theme::Tokens;

const WINDOW_ID: &str = "cadkorea_window";
const AREA_ID: &str = "cadkorea_area";
const WINDOW_WIDTH: f32 = 372.0;
const MIN_OPACITY: f32 = 0.35;
const MAX_OPACITY: f32 = 1.0;
const DEFAULT_OPACITY: f32 = 0.92;
const ACTION_ROW_HEIGHT: f32 = 26.0;

/// Characters offered by the 특수문자 (Special Characters) panel, copied on click.
pub const SYMBOLS: &[&str] =
    &["Ø", "±", "°", "×", "÷", "≤", "≥", "≈", "≠", "∠", "⊥", "∥", "□", "△", "▽", "◇", "○", "●", "R", "t=", "µ", "Ω", "‰", "℄"];

/// The last values typed into the action parameter forms (kept with the interface settings).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CadKoreaParams {
    pub prefix: String,
    pub suffix: String,
    pub start: String,
    pub step: String,
    pub pad: String,
    pub order: String,
    pub sum_place: bool,
    pub calc_op: String,
    pub calc_value: String,
    pub comma_add: bool,
    pub comma_sep: String,
    pub trim_head: String,
    pub trim_tail: String,
    pub height: String,
    pub width_factor: String,
    pub text_style: String,
    pub align_axis: String,
    pub align_to: String,
    pub box_padding: String,
    pub dup_tolerance: String,
    pub dup_delete: bool,
    // ---- stage 2 (선·도형, v5.20) ----
    pub len_place: bool,
    pub radius: String,
    pub lw_width: String,
    pub lw_weight: String,
    pub join_tol: String,
    pub slope_ratio: String,
    pub slope_length: String,
    pub slope_dir: String,
    pub slope_base: String,
    pub bbox_margin: String,
    pub doffset_dist: String,
    pub doffset_delete: bool,
    pub mid_height: String,
    pub mid_decimals: String,
    pub xy_height: String,
    pub xy_decimals: String,
    pub hole_sort: String,
    pub hole_draw: bool,
    pub hole_height: String,
    pub hole_decimals: String,
    pub shadow_offset: String,
    pub arc_count: String,
    pub arc_spacing: String,
    // ---- stage 3 (도면·필터·레이어, v5.22) ----
    pub blk_exclude_hidden: bool,
    pub blk_exclude_anon: bool,
    pub blk_place_table: bool,
    pub blk_height: String,
    pub blk_from: String,
    pub blk_to: String,
    pub dwg_prefix: String,
    pub dwg_start: String,
    pub dwg_pad: String,
    pub dwg_tag: String,
    pub dwg_order: String,
    pub dwg_height: String,
    pub diff_area1: String,
    pub diff_area2: String,
    pub diff_offset: String,
    pub diff_tol: String,
    pub split_dir: String,
    pub split_prefix: String,
    pub lay_from: String,
    pub lay_to: String,
    pub lay_select: bool,
}

impl Default for CadKoreaParams {
    fn default() -> Self {
        CadKoreaParams {
            prefix: String::new(),
            suffix: String::new(),
            start: "1".into(),
            step: "1".into(),
            pad: "0".into(),
            order: "selection".into(),
            sum_place: false,
            calc_op: "add".into(),
            calc_value: "1".into(),
            comma_add: true,
            comma_sep: "comma".into(),
            trim_head: "0".into(),
            trim_tail: "0".into(),
            height: String::new(),
            width_factor: String::new(),
            text_style: String::new(),
            align_axis: "x".into(),
            align_to: "min".into(),
            box_padding: String::new(),
            dup_tolerance: "0.001".into(),
            dup_delete: false,
            len_place: false,
            radius: String::new(),
            lw_width: String::new(),
            lw_weight: String::new(),
            join_tol: "0.001".into(),
            slope_ratio: "1:1".into(),
            slope_length: "100".into(),
            slope_dir: "ur".into(),
            slope_base: "0,0".into(),
            bbox_margin: String::new(),
            doffset_dist: String::new(),
            doffset_delete: false,
            mid_height: String::new(),
            mid_decimals: "2".into(),
            xy_height: String::new(),
            xy_decimals: "2".into(),
            hole_sort: "xy".into(),
            hole_draw: true,
            hole_height: String::new(),
            hole_decimals: "2".into(),
            shadow_offset: String::new(),
            arc_count: String::new(),
            arc_spacing: String::new(),
            blk_exclude_hidden: true,
            blk_exclude_anon: true,
            blk_place_table: false,
            blk_height: String::new(),
            blk_from: String::new(),
            blk_to: String::new(),
            dwg_prefix: "DWG-".into(),
            dwg_start: "1".into(),
            dwg_pad: "3".into(),
            dwg_tag: String::new(),
            dwg_order: "rows".into(),
            dwg_height: String::new(),
            diff_area1: String::new(),
            diff_area2: String::new(),
            diff_offset: String::new(),
            diff_tol: "0.5".into(),
            split_dir: String::new(),
            split_prefix: "dwg".into(),
            lay_from: String::new(),
            lay_to: String::new(),
            lay_select: false,
        }
    }
}

/// The result line shown at the bottom of the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CadKoreaStatus {
    pub text: String,
    pub error: bool,
}

/// Persisted CADKOREA window state (saved with the interface settings).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CadKoreaState {
    /// The window (expanded or pill) is shown.
    pub open: bool,
    /// Folded into the one-line pill bar.
    pub collapsed: bool,
    /// Window position locked (dragging disabled).
    pub pinned: bool,
    /// Active tab key (`text`, `shape`, `drawing`, `filter`).
    pub tab: String,
    /// Window background opacity (0.35..=1.0).
    pub opacity: f32,
    /// Top-left corner of the expanded window, in screen points.
    pub expanded_pos: Option<[f32; 2]>,
    /// Top-left corner of the pill bar, in screen points.
    pub pill_pos: Option<[f32; 2]>,
    /// Action ids shown on the pill bar and in the ★ favorites row.
    pub favorites: Vec<String>,
    /// Last form values.
    pub params: CadKoreaParams,
    /// Search box text (not persisted).
    #[serde(skip)]
    pub query: String,
    /// Action whose form (or the symbol panel) is open (not persisted).
    #[serde(skip)]
    pub active: Option<String>,
    /// Last result / error line (not persisted).
    #[serde(skip)]
    pub status: Option<CadKoreaStatus>,
    /// CSV text of the last hole table result, offered for one-click copying (not persisted).
    #[serde(skip)]
    pub csv: Option<String>,
}

impl Default for CadKoreaState {
    fn default() -> Self {
        CadKoreaState {
            open: false,
            collapsed: false,
            pinned: false,
            tab: Tab::Text.key().into(),
            opacity: DEFAULT_OPACITY,
            expanded_pos: None,
            pill_pos: None,
            favorites: DEFAULT_FAVORITES.iter().map(|s| (*s).to_string()).collect(),
            params: CadKoreaParams::default(),
            query: String::new(),
            active: None,
            status: None,
            csv: None,
        }
    }
}

impl CadKoreaState {
    /// Bring loaded or edited values back into range: a known tab, a finite opacity, favorites
    /// that exist in the catalogue, and bounded strings so a hand-edited workspace file stays
    /// small.
    pub fn sanitize(&mut self) {
        if Tab::parse(&self.tab).is_none() {
            self.tab = Tab::Text.key().into();
        }
        if !self.opacity.is_finite() {
            self.opacity = DEFAULT_OPACITY;
        }
        self.opacity = self.opacity.clamp(MIN_OPACITY, MAX_OPACITY);
        self.favorites.retain(|id| action(id).is_some());
        // Keep the order picked, drop repeats.
        let mut seen = std::collections::BTreeSet::new();
        self.favorites.retain(|id| seen.insert(id.clone()));
        self.favorites.truncate(ACTIONS.len());
        if self.pill_pos.is_some_and(|p| !(p[0].is_finite() && p[1].is_finite())) {
            self.pill_pos = None;
        }
        if self.expanded_pos.is_some_and(|p| !(p[0].is_finite() && p[1].is_finite())) {
            self.expanded_pos = None;
        }
        if let Some(active) = &self.active
            && action(active).is_none()
        {
            self.active = None;
        }
        cap(&mut self.query, 200);
        let p = &mut self.params;
        for s in [
            &mut p.prefix,
            &mut p.suffix,
            &mut p.start,
            &mut p.step,
            &mut p.pad,
            &mut p.order,
            &mut p.calc_op,
            &mut p.calc_value,
            &mut p.comma_sep,
            &mut p.trim_head,
            &mut p.trim_tail,
            &mut p.height,
            &mut p.width_factor,
            &mut p.text_style,
            &mut p.align_axis,
            &mut p.align_to,
            &mut p.box_padding,
            &mut p.dup_tolerance,
            &mut p.radius,
            &mut p.lw_width,
            &mut p.lw_weight,
            &mut p.join_tol,
            &mut p.slope_ratio,
            &mut p.slope_length,
            &mut p.slope_dir,
            &mut p.slope_base,
            &mut p.bbox_margin,
            &mut p.doffset_dist,
            &mut p.mid_height,
            &mut p.mid_decimals,
            &mut p.xy_height,
            &mut p.xy_decimals,
            &mut p.hole_sort,
            &mut p.hole_height,
            &mut p.hole_decimals,
            &mut p.shadow_offset,
            &mut p.arc_count,
            &mut p.arc_spacing,
            &mut p.blk_height,
            &mut p.blk_from,
            &mut p.blk_to,
            &mut p.dwg_prefix,
            &mut p.dwg_start,
            &mut p.dwg_pad,
            &mut p.dwg_tag,
            &mut p.dwg_order,
            &mut p.dwg_height,
            &mut p.diff_area1,
            &mut p.diff_area2,
            &mut p.diff_offset,
            &mut p.diff_tol,
            &mut p.split_dir,
            &mut p.split_prefix,
            &mut p.lay_from,
            &mut p.lay_to,
        ] {
            cap(s, 120);
        }
        if self.status.as_ref().is_some_and(|s| s.text.chars().count() > 600 || s.text.len() > 4000) {
            self.status = None;
        }
        if self.csv.as_ref().is_some_and(|c| c.len() > 400_000) {
            self.csv = None;
        }
    }
}

fn cap(s: &mut String, max_chars: usize) {
    if s.chars().count() > max_chars {
        *s = s.chars().take(max_chars).collect();
    }
}

/// Open the CADKOREA window (expanded).
pub(crate) fn open(app: &mut CadApp) {
    app.ui.cadkorea.open = true;
    app.ui.cadkorea.collapsed = false;
}

/// Close the CADKOREA window (its saved settings stay).
pub(crate) fn close(app: &mut CadApp) {
    app.ui.cadkorea.open = false;
}

/// Toggle the CADKOREA window: closed → open expanded; open → closed.
pub(crate) fn toggle(app: &mut CadApp) {
    if app.ui.cadkorea.open {
        close(app);
    } else {
        open(app);
    }
}

/// Whether the action has a parameter form (otherwise a click runs it right away).
pub fn has_form(id: &str) -> bool {
    matches!(
        id,
        "cknum"
            | "cksum"
            | "ckcalc"
            | "ckcomma"
            | "ckaffix"
            | "cktrim"
            | "ckstyle"
            | "ckalign"
            | "ckbox"
            | "ckduptext"
            | "cklen"
            | "ckrad"
            | "cklwidth"
            | "ckjoin"
            | "ckslope"
            | "ckbbox"
            | "ckdoffset"
            | "ckmidlen"
            | "ckxy"
            | "ckholetable"
            | "ckshadow"
            | "ckarclen"
            | "ckblkcount"
            | "ckblkrep"
            | "ckdwgno"
            | "ckrevdiff"
            | "cksplit"
            | "cklaymerge"
            | "cklaycheck"
    )
}

fn parse_number(text: &str, label_key: &str) -> Result<Option<f64>, String> {
    let s = text.trim();
    if s.is_empty() {
        return Ok(None);
    }
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(Some(v)),
        _ => Err(format!("{}: {}", crate::i18n::t(label_key), crate::i18n::t("Enter a number"))),
    }
}

fn parse_count(text: &str, label_key: &str) -> Result<u32, String> {
    let s = text.trim();
    if s.is_empty() {
        return Ok(0);
    }
    s.parse::<u32>().map_err(|_| format!("{}: {}", crate::i18n::t(label_key), crate::i18n::t("Enter a whole number")))
}

/// The engine parameters for an action's form values. Actions without a form take `{}` (the
/// engine works on the current selection; `overkill` adds the selection when there is one).
pub fn build_params(id: &str, p: &CadKoreaParams) -> Result<Value, String> {
    Ok(match id {
        "cknum" => {
            let start = parse_number(&p.start, "Start number")?.unwrap_or(1.0);
            let step = parse_number(&p.step, "Step")?.unwrap_or(1.0);
            let pad = parse_count(&p.pad, "Digits (zero-pad)")?;
            if pad > 12 {
                return Err(format!("{}: 0–12", crate::i18n::t("Digits (zero-pad)")));
            }
            let order = match p.order.as_str() {
                "x" | "y" => p.order.as_str(),
                _ => "selection",
            };
            json!({ "prefix": p.prefix, "suffix": p.suffix, "start": start, "step": step, "pad": pad, "order": order })
        }
        "cksum" => json!({ "placeText": p.sum_place }),
        "ckcalc" => {
            let value = parse_number(&p.calc_value, "Value")?.unwrap_or(1.0);
            let op = match p.calc_op.as_str() {
                "sub" | "mul" | "div" => p.calc_op.as_str(),
                _ => "add",
            };
            json!({ "op": op, "value": value })
        }
        "ckcomma" => {
            let separator = if p.comma_sep == "dot" { "dot" } else { "comma" };
            json!({ "add": p.comma_add, "separator": separator })
        }
        "ckaffix" => {
            if p.prefix.is_empty() && p.suffix.is_empty() {
                return Err(crate::i18n::t("Enter a prefix or a suffix.").to_string());
            }
            json!({ "prefix": p.prefix, "suffix": p.suffix })
        }
        "cktrim" => {
            let head = parse_count(&p.trim_head, "Characters from start")?;
            let tail = parse_count(&p.trim_tail, "Characters from end")?;
            if head == 0 && tail == 0 {
                return Err(crate::i18n::t("Enter the number of characters to remove.").to_string());
            }
            json!({ "head": head, "tail": tail })
        }
        "ckstyle" => {
            let mut v = serde_json::Map::new();
            if let Some(h) = parse_number(&p.height, "Height (blank = keep)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Height (blank = keep)")));
                }
                v.insert("height".into(), json!(h));
            }
            if let Some(w) = parse_number(&p.width_factor, "Width factor (blank = keep)")? {
                if w <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Width factor (blank = keep)")));
                }
                v.insert("widthFactor".into(), json!(w));
            }
            let style = p.text_style.trim();
            if !style.is_empty() {
                v.insert("style".into(), json!(style));
            }
            if v.is_empty() {
                return Err(crate::i18n::t("Enter a height, a width factor or a style.").to_string());
            }
            Value::Object(v)
        }
        "ckalign" => {
            let axis = if p.align_axis == "y" { "y" } else { "x" };
            let to = match p.align_to.as_str() {
                "center" | "max" | "average" | "first" => p.align_to.as_str(),
                _ => "min",
            };
            json!({ "axis": axis, "to": to })
        }
        "ckbox" => match parse_number(&p.box_padding, "Padding (blank = height × 0.35)")? {
            Some(v) if v >= 0.0 => json!({ "padding": v }),
            Some(_) => return Err(format!("{}: ≥ 0", crate::i18n::t("Padding (blank = height × 0.35)"))),
            None => json!({}),
        },
        "ckduptext" => {
            let tolerance = parse_number(&p.dup_tolerance, "Tolerance")?.unwrap_or(0.001);
            if tolerance < 0.0 {
                return Err(format!("{}: ≥ 0", crate::i18n::t("Tolerance")));
            }
            json!({ "tolerance": tolerance, "delete": p.dup_delete })
        }
        // ---- stage 2 (선·도형, v5.20) ----
        "cklen" => json!({ "placeText": p.len_place }),
        "ckrad" => {
            let r = parse_number(&p.radius, "Radius")?.ok_or_else(|| crate::i18n::t("Enter the circle radius.").to_string())?;
            if r <= 0.0 {
                return Err(format!("{}: > 0", crate::i18n::t("Radius")));
            }
            json!({ "radius": r })
        }
        "cklwidth" => {
            let mut v = serde_json::Map::new();
            if let Some(w) = parse_number(&p.lw_width, "Polyline width (mm)")? {
                if w < 0.0 {
                    return Err(format!("{}: ≥ 0", crate::i18n::t("Polyline width (mm)")));
                }
                v.insert("width".into(), json!(w));
            }
            let lw = p.lw_weight.trim();
            if !lw.is_empty() {
                let lower = lw.to_ascii_lowercase();
                if matches!(lower.as_str(), "bylayer" | "byblock" | "default") {
                    v.insert("lineweight".into(), json!(lower));
                } else {
                    let mm: f64 = lw
                        .parse()
                        .ok()
                        .filter(|x: &f64| x.is_finite() && *x >= 0.0 && *x <= 2.11)
                        .ok_or_else(|| format!("{}: 0–2.11", crate::i18n::t("Lineweight (mm, blank = keep)")))?;
                    v.insert("lineweight".into(), json!(mm));
                }
            }
            if v.is_empty() {
                return Err(crate::i18n::t("Enter a polyline width or a lineweight.").to_string());
            }
            Value::Object(v)
        }
        "ckjoin" => {
            let tolerance = parse_number(&p.join_tol, "Tolerance")?.unwrap_or(0.001);
            if tolerance < 0.0 {
                return Err(format!("{}: ≥ 0", crate::i18n::t("Tolerance")));
            }
            json!({ "tolerance": tolerance })
        }
        "ckslope" => {
            let ratio = p.slope_ratio.trim();
            if ratio.is_empty() {
                return Err(crate::i18n::t("Enter a slope ratio such as 1:1.5.").to_string());
            }
            let length = match parse_number(&p.slope_length, "Horizontal distance")? {
                Some(v) if v > 0.0 => v,
                _ => return Err(format!("{}: > 0", crate::i18n::t("Horizontal distance"))),
            };
            let dir = match p.slope_dir.as_str() {
                "ul" | "lr" | "ll" => p.slope_dir.as_str(),
                _ => "ur",
            };
            let mut v = serde_json::Map::new();
            v.insert("ratio".into(), json!(ratio));
            v.insert("length".into(), json!(length));
            v.insert("dir".into(), json!(dir));
            let base = p.slope_base.trim();
            if !base.is_empty() {
                let (x, y) = parse_point(base).ok_or_else(|| format!("{}: x,y", crate::i18n::t("Base point (x,y)")))?;
                v.insert("base".into(), json!([x, y]));
            }
            Value::Object(v)
        }
        "ckbbox" => match parse_number(&p.bbox_margin, "Margin (blank = 0)")? {
            Some(m) if m >= 0.0 => json!({ "margin": m }),
            Some(_) => return Err(format!("{}: ≥ 0", crate::i18n::t("Margin (blank = 0)"))),
            None => json!({}),
        },
        "ckdoffset" => {
            let d = parse_number(&p.doffset_dist, "Distance")?.ok_or_else(|| crate::i18n::t("Enter the offset distance.").to_string())?;
            if d <= 0.0 {
                return Err(format!("{}: > 0", crate::i18n::t("Distance")));
            }
            json!({ "distance": d, "delete": p.doffset_delete })
        }
        "ckmidlen" => {
            let mut v = serde_json::Map::new();
            if let Some(h) = parse_number(&p.mid_height, "Text height (blank = 2.5)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Text height (blank = 2.5)")));
                }
                v.insert("height".into(), json!(h));
            }
            let dec = parse_count(&p.mid_decimals, "Decimals")?;
            if dec > 10 {
                return Err(format!("{}: 0–10", crate::i18n::t("Decimals")));
            }
            v.insert("decimals".into(), json!(dec));
            Value::Object(v)
        }
        "ckxy" => {
            let mut v = serde_json::Map::new();
            if let Some(h) = parse_number(&p.xy_height, "Text height (blank = 2.5)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Text height (blank = 2.5)")));
                }
                v.insert("height".into(), json!(h));
            }
            let dec = parse_count(&p.xy_decimals, "Decimals")?;
            if dec > 10 {
                return Err(format!("{}: 0–10", crate::i18n::t("Decimals")));
            }
            v.insert("decimals".into(), json!(dec));
            Value::Object(v)
        }
        "ckholetable" => {
            let sort = if p.hole_sort == "yx" { "yx" } else { "xy" };
            let mut v = serde_json::Map::new();
            v.insert("sort".into(), json!(sort));
            v.insert("draw".into(), json!(p.hole_draw));
            if let Some(h) = parse_number(&p.hole_height, "Text height (blank = 2.5)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Text height (blank = 2.5)")));
                }
                v.insert("height".into(), json!(h));
            }
            let dec = parse_count(&p.hole_decimals, "Decimals")?;
            if dec > 10 {
                return Err(format!("{}: 0–10", crate::i18n::t("Decimals")));
            }
            v.insert("decimals".into(), json!(dec));
            Value::Object(v)
        }
        "ckshadow" => match parse_number(&p.shadow_offset, "Shadow offset (blank = 2)")? {
            Some(o) if o >= 0.0 => json!({ "offset": o }),
            Some(_) => return Err(format!("{}: ≥ 0", crate::i18n::t("Shadow offset (blank = 2)"))),
            None => json!({}),
        },
        "ckarclen" => {
            let mut v = serde_json::Map::new();
            let count = parse_count(&p.arc_count, "Copies (blank = 0)")?;
            if count > 1000 {
                return Err(format!("{}: 0–1000", crate::i18n::t("Copies (blank = 0)")));
            }
            if count > 0 {
                v.insert("count".into(), json!(count));
            }
            if let Some(sp) = parse_number(&p.arc_spacing, "Spacing (distance along arc)")? {
                if sp <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Spacing (distance along arc)")));
                }
                v.insert("spacing".into(), json!(sp));
            }
            Value::Object(v)
        }
        // ---- stage 3 (도면·필터·레이어, v5.22) ----
        "ckblkcount" => {
            let mut v = serde_json::Map::new();
            v.insert("excludeHidden".into(), json!(p.blk_exclude_hidden));
            v.insert("excludeAnonymous".into(), json!(p.blk_exclude_anon));
            v.insert("placeTable".into(), json!(p.blk_place_table));
            if let Some(h) = parse_number(&p.blk_height, "Text height (blank = 2.5)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Text height (blank = 2.5)")));
                }
                v.insert("height".into(), json!(h));
            }
            Value::Object(v)
        }
        "ckblkrep" => {
            let to = p.blk_to.trim();
            if to.is_empty() {
                return Err(crate::i18n::t("Enter the block name to replace with.").to_string());
            }
            let mut v = serde_json::Map::new();
            v.insert("to".into(), json!(to));
            let from = p.blk_from.trim();
            if !from.is_empty() {
                v.insert("from".into(), json!(from));
            }
            Value::Object(v)
        }
        "ckdwgno" => {
            let start = parse_number(&p.dwg_start, "Start number")?.unwrap_or(1.0);
            let pad = parse_count(&p.dwg_pad, "Digits (zero-pad)")?;
            if pad > 12 {
                return Err(format!("{}: 0–12", crate::i18n::t("Digits (zero-pad)")));
            }
            let order = if p.dwg_order == "cols" { "cols" } else { "rows" };
            let mut v = serde_json::Map::new();
            v.insert("prefix".into(), json!(p.dwg_prefix));
            v.insert("start".into(), json!(start));
            v.insert("step".into(), json!(1));
            v.insert("pad".into(), json!(pad));
            v.insert("order".into(), json!(order));
            let tag = p.dwg_tag.trim();
            if !tag.is_empty() {
                v.insert("tag".into(), json!(tag));
            }
            if let Some(h) = parse_number(&p.dwg_height, "Text height (blank = 2.5)")? {
                if h <= 0.0 {
                    return Err(format!("{}: > 0", crate::i18n::t("Text height (blank = 2.5)")));
                }
                v.insert("height".into(), json!(h));
            }
            Value::Object(v)
        }
        "ckrevdiff" => {
            let area1 = parse_rect(&p.diff_area1, "Area 1 (x1,y1,x2,y2)")?;
            let area2 = parse_rect(&p.diff_area2, "Area 2 (x1,y1,x2,y2)")?;
            let offset = parse_point(&p.diff_offset);
            if area1.is_none() || (area2.is_none() && offset.is_none()) {
                return Err(crate::i18n::t("Enter a comparison area or an offset.").to_string());
            }
            let mut v = serde_json::Map::new();
            if let Some(a) = area1 {
                v.insert("area1".into(), json!([a.0, a.1, a.2, a.3]));
            }
            if let Some(a) = area2 {
                v.insert("area2".into(), json!([a.0, a.1, a.2, a.3]));
            }
            if let Some((dx, dy)) = offset {
                v.insert("offset".into(), json!([dx, dy]));
            }
            let tol = parse_number(&p.diff_tol, "Tolerance")?.unwrap_or(0.5);
            if tol < 0.0 {
                return Err(format!("{}: ≥ 0", crate::i18n::t("Tolerance")));
            }
            v.insert("tolerance".into(), json!(tol));
            Value::Object(v)
        }
        "cksplit" => {
            let dir = p.split_dir.trim();
            if dir.is_empty() {
                return Err(crate::i18n::t("Enter a folder to save to.").to_string());
            }
            let prefix = p.split_prefix.trim();
            let prefix = if prefix.is_empty() { "dwg" } else { prefix };
            json!({ "dir": dir, "prefix": prefix })
        }
        "cklaymerge" => {
            let to = p.lay_to.trim();
            if to.is_empty() {
                return Err(crate::i18n::t("Enter the target layer name.").to_string());
            }
            let mut v = serde_json::Map::new();
            v.insert("to".into(), json!(to));
            let from = p.lay_from.trim();
            if !from.is_empty() {
                v.insert("from".into(), json!(from));
            }
            Value::Object(v)
        }
        "cklaycheck" => json!({ "select": p.lay_select }),
        _ => json!({}),
    })
}

/// `"x,y"` (comma or space separated) as two finite numbers; `None` when unreadable.
fn parse_point(text: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = text.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
    if parts.len() != 2 {
        return None;
    }
    let x: f64 = parts[0].parse().ok()?;
    let y: f64 = parts[1].parse().ok()?;
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// `"x1,y1,x2,y2"` (commas or spaces) as four finite numbers; `None` when blank.
fn parse_rect(text: &str, label_key: &str) -> Result<Option<(f64, f64, f64, f64)>, String> {
    let s = text.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let parts: Vec<&str> = s.split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()).collect();
    if parts.len() == 4
        && let (Ok(x1), Ok(y1), Ok(x2), Ok(y2)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>(), parts[2].parse::<f64>(), parts[3].parse::<f64>())
        && x1.is_finite()
        && y1.is_finite()
        && x2.is_finite()
        && y2.is_finite()
    {
        return Ok(Some((x1, y1, x2, y2)));
    }
    Err(format!("{}: x1,y1,x2,y2", crate::i18n::t(label_key)))
}

/// Parameters for an action without a form: the engine takes the current selection; `overkill`
/// gets the selection explicitly when there is one (otherwise it works on the whole drawing).
fn immediate_params(id: &str, app: &CadApp) -> Value {
    if id == "overkill" {
        let sel = app.session.selection();
        if !sel.is_empty() {
            return json!({ "handles": sel.iter().map(|h| h.hex()).collect::<Vec<_>>() });
        }
    }
    json!({})
}

/// Run an action from a button click (form actions run with the saved form values, `Start`
/// actions start their command or dialog, `Ui` opens the symbols panel).
fn execute(app: &mut CadApp, ck: &mut CadKoreaState, id: &str) {
    let Some(a) = action(id) else { return };
    match a.invoke {
        Invoke::Ui if id == "ckbg" => {
            toggle_background(app, ck);
        }
        Invoke::Ui => {
            ck.active = Some(id.to_string());
            ck.collapsed = false;
        }
        Invoke::Start => {
            app.cmd.buffer.clear();
            app.start(a.command);
            ck.status = None;
        }
        Invoke::Run => {
            let params = if has_form(id) { build_params(id, &ck.params) } else { Ok(immediate_params(id, app)) };
            match params {
                Err(e) => ck.status = Some(CadKoreaStatus { text: e, error: true }),
                Ok(p) => match app.run(a.command, p) {
                    Ok(v) => {
                        let msg = v.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
                        let text = if msg.is_empty() { format!("{} — {}", crate::i18n::t(a.label), crate::i18n::t("Done")) } else { msg };
                        ck.csv = v.get("csv").and_then(Value::as_str).map(str::to_string);
                        ck.status = Some(CadKoreaStatus { text, error: false });
                    }
                    Err(e) => {
                        ck.csv = None;
                        ck.status = Some(CadKoreaStatus { text: e, error: true });
                    }
                },
            }
        }
    }
}

/// 배경색 바꾸기: flip the drawing-area model background between dark (the theme's default) and
/// white through the options command, so the choice is kept as any Options change is.
fn toggle_background(app: &mut CadApp, ck: &mut CadKoreaState) {
    let light_now = app.options.model_background.is_some_and(|c| crate::theme::luminance(c) > 0.5);
    let arg = if light_now { Value::Null } else { json!("#ffffff") };
    match app.run("options", json!({ "modelBackground": arg })) {
        Ok(_) => {
            crate::theme::set_canvas(app.options.canvas());
            app.session.touch();
            let key = if light_now { "Background switched to dark." } else { "Background switched to white." };
            ck.status = Some(CadKoreaStatus { text: crate::i18n::t(key).to_string(), error: false });
        }
        Err(e) => ck.status = Some(CadKoreaStatus { text: e, error: true }),
    }
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn pt(pos: Option<[f32; 2]>) -> Option<egui::Pos2> {
    pos.map(|p| egui::pos2(p[0], p[1]))
}

fn store_pos(rect: egui::Rect) -> Option<[f32; 2]> {
    (rect.min.x.is_finite() && rect.min.y.is_finite()).then_some([rect.min.x, rect.min.y])
}

/// What the window asked for during a frame; applied after drawing with the app at hand.
#[derive(Default)]
struct Requests {
    clicked: Option<String>,
    set_active: Option<String>,
    form_run: Option<String>,
    form_cancel: bool,
    toggle_favorite: Option<String>,
    set_tab: Option<String>,
    collapse: bool,
    close: bool,
    expand: bool,
    copied: Option<&'static str>,
    copy_csv: bool,
}

/// Draw the CADKOREA window (or its pill bar) when it is open and a drawing is in view.
pub(crate) fn window(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.ui.cadkorea.open || app.session.doc().is_err() {
        return;
    }
    let ctx = ui.ctx().clone();
    let t = Tokens::get();
    let mut ck = app.ui.cadkorea.clone();
    ck.sanitize();
    let sel_count = app.session.selection().len();
    let mut req = Requests::default();

    if ck.collapsed {
        draw_pill(&ctx, &t, &mut ck, &mut req);
    } else {
        draw_expanded(&ctx, &t, &mut ck, sel_count, &mut req);
    }

    // Apply the frame's requests in a fixed order.
    if let Some(id) = req.toggle_favorite {
        if let Some(pos) = ck.favorites.iter().position(|f| *f == id) {
            ck.favorites.remove(pos);
        } else if action(&id).is_some() {
            ck.favorites.push(id);
        }
    }
    if let Some(tab) = req.set_tab {
        ck.tab = tab;
        ck.active = None;
    }
    if let Some(id) = req.set_active {
        ck.active = Some(id);
    }
    if req.form_cancel {
        ck.active = None;
    }
    if let Some(sym) = req.copied {
        ctx.copy_text(sym.to_string());
        ck.status = Some(CadKoreaStatus { text: crate::tf!("Copied '{sym}' to the clipboard", sym = sym), error: false });
    }
    if req.copy_csv
        && let Some(csv) = &ck.csv
    {
        ctx.copy_text(csv.clone());
        ck.status = Some(CadKoreaStatus { text: crate::i18n::t("CSV copied to the clipboard").to_string(), error: false });
    }
    if let Some(id) = req.form_run {
        ck.status = None;
        run_form(app, &mut ck, &id);
    } else if let Some(id) = req.clicked {
        execute(app, &mut ck, &id);
    }
    if req.collapse {
        ck.collapsed = true;
    }
    if req.expand {
        ck.collapsed = false;
    }
    if req.close {
        ck.open = false;
        ck.active = None;
    }

    app.ui.cadkorea = ck;
}

/// Run a form action with its form values and put the result line into the window.
fn run_form(app: &mut CadApp, ck: &mut CadKoreaState, id: &str) {
    let Some(a) = action(id) else { return };
    let params = match build_params(id, &ck.params) {
        Ok(p) => p,
        Err(e) => {
            ck.status = Some(CadKoreaStatus { text: e, error: true });
            return;
        }
    };
    match app.run(a.command, params) {
        Ok(v) => {
            let msg = v.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let text = if msg.is_empty() { format!("{} — {}", crate::i18n::t(a.label), crate::i18n::t("Done")) } else { msg };
            ck.csv = v.get("csv").and_then(Value::as_str).map(str::to_string);
            ck.status = Some(CadKoreaStatus { text, error: false });
        }
        Err(e) => {
            ck.csv = None;
            ck.status = Some(CadKoreaStatus { text: e, error: true });
        }
    }
}

fn draw_pill(ctx: &egui::Context, t: &Tokens, ck: &mut CadKoreaState, req: &mut Requests) {
    let screen = ctx.content_rect();
    let default_pos = egui::pos2(screen.left() + 48.0, screen.top() + 96.0);
    let mut area =
        egui::Area::new(egui::Id::unique(AREA_ID)).order(egui::Order::Middle).movable(!ck.pinned).default_pos(default_pos).constrain_to(screen);
    if let Some(p) = pt(ck.pill_pos) {
        area = area.current_pos(p);
    }
    let frame = egui::Frame::NONE
        .fill(with_alpha(t.panel, ck.opacity))
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(16.0)
        .inner_margin(egui::Margin::symmetric(12, 5));
    let resp = area.show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("CADKOREA").strong().color(t.text));
                for id in &ck.favorites {
                    let Some(a) = action(id) else { continue };
                    let label = crate::i18n::t(a.short);
                    let btn = ui.small_button(label);
                    if btn.on_hover_text(crate::i18n::t(a.tip)).clicked() {
                        req.clicked = Some(a.id.to_string());
                    }
                }
                if ui
                    .button(RichText::new(crate::i18n::t("Expand")).strong())
                    .on_hover_text(crate::i18n::t("Open the full CADKOREA window"))
                    .clicked()
                {
                    req.expand = true;
                }
            });
        });
    });
    if let Some(p) = store_pos(resp.response.rect) {
        ck.pill_pos = Some(p);
    }
}

fn draw_expanded(ctx: &egui::Context, t: &Tokens, ck: &mut CadKoreaState, sel_count: usize, req: &mut Requests) {
    let screen = ctx.content_rect();
    let default_pos = egui::pos2((screen.right() - WINDOW_WIDTH - 36.0).max(screen.left() + 12.0), screen.top() + 96.0);
    let mut win = egui::Window::new("CADKOREA")
        .id(egui::Id::unique(WINDOW_ID))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(!ck.pinned)
        .default_width(WINDOW_WIDTH)
        .constrain_to(screen);
    if let Some(p) = pt(ck.expanded_pos) {
        win = win.current_pos(p);
    } else {
        win = win.default_pos(default_pos);
    }
    let frame = egui::Frame::NONE
        .fill(with_alpha(t.panel, ck.opacity))
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(10));
    win = win.frame(frame);

    let shown = win.show(ctx, |ui| {
        ui.set_width(WINDOW_WIDTH - 20.0);
        // ---- title bar ----
        ui.horizontal(|ui| {
            ui.label(RichText::new("CADKOREA").size(15.0).strong().color(t.text));
            if !ck.pinned {
                ui.label(RichText::new(crate::i18n::t("Drag to move")).size(10.0).color(t.text_faint));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, close.enabled(), crate::i18n::t("Close")));
                if close.clicked() {
                    req.close = true;
                }
                let collapse = ui.small_button(crate::i18n::t("Collapse")).on_hover_text(crate::i18n::t("Fold into the small pill bar"));
                if collapse.clicked() {
                    req.collapse = true;
                }
                let pin_text = crate::i18n::t("Pin");
                let pin = ui.add(egui::Button::new(pin_text).selected(ck.pinned)).on_hover_text(crate::i18n::t("Lock the window position"));
                if pin.clicked() {
                    ck.pinned = !ck.pinned;
                }
            });
        });
        ui.add_space(4.0);
        // ---- search ----
        ui.add(egui::TextEdit::singleline(&mut ck.query).hint_text(crate::i18n::t("Search (e.g. sum, comma, number)")).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        // ---- tabs ----
        ui.horizontal(|ui| {
            for tab in Tab::ALL {
                let selected = ck.query.trim().is_empty() && ck.tab == tab.key();
                let r = ui.selectable_label(selected, crate::i18n::t(tab.label()));
                if r.clicked() && !selected {
                    req.set_tab = Some(tab.key().to_string());
                }
            }
        });
        ui.add_space(4.0);
        // ---- active form or symbol panel ----
        if let Some(active) = ck.active.clone() {
            if active == "cksymbols" {
                symbols_panel(ui, t, req);
            } else if has_form(&active) && action(&active).is_some() {
                form_panel(ui, t, &mut ck.params, &active, req);
            }
        }
        // ---- favorites ----
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::t("★ Favorites")).strong().color(t.text));
            ui.label(RichText::new(crate::i18n::t("shown on the pill bar")).weak().color(t.text_faint));
        });
        if ck.favorites.is_empty() {
            ui.label(RichText::new(crate::i18n::t("Press ☆ on a button to add it here.")).weak().color(t.text_dim));
        } else {
            ui.horizontal_wrapped(|ui| {
                for id in ck.favorites.clone() {
                    let Some(a) = action(&id) else { continue };
                    let label = crate::i18n::t(a.short);
                    let r = ui.add(egui::Button::new(label).min_size(vec2(0.0, 22.0))).on_hover_text(crate::i18n::t(a.tip));
                    if r.clicked() {
                        req.clicked = Some(a.id.to_string());
                    }
                }
            });
        }
        ui.separator();
        // ---- actions of the tab (or search hits across every tab) ----
        let visible = visible_actions(&ck.tab, &ck.query, |s| crate::i18n::t(s).to_string());
        let searching = !ck.query.trim().is_empty();
        let action_area = egui::ScrollArea::vertical().max_height(if searching { 340.0 } else { 300.0 }).auto_shrink([false, true]);
        action_area.show(ui, |ui| {
            if visible.is_empty() {
                ui.label(RichText::new(crate::i18n::t("No matching tool.")).weak().color(t.text_dim));
            }
            for a in &visible {
                action_row(ui, t, ck, a, req);
            }
        });
        ui.separator();
        // ---- opacity + selection + status ----
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::t("Opacity")).size(11.0).color(t.text_dim));
            ui.add(egui::Slider::new(&mut ck.opacity, MIN_OPACITY..=MAX_OPACITY).show_value(false));
            ui.label(RichText::new(format!("{:.0}%", ck.opacity * 100.0)).size(11.0).color(t.text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(crate::tf!("Selected: {n}", n = sel_count)).size(11.0).color(t.text_dim));
            });
        });
        if let Some(st) = &ck.status {
            let color = if st.error { t.warn } else { t.text_dim };
            ui.add(egui::Label::new(RichText::new(&st.text).size(11.0).color(color)).wrap());
        }
        if ck.csv.is_some() {
            ui.horizontal(|ui| {
                let copy = ui.small_button(crate::i18n::t("Copy CSV")).on_hover_text(crate::i18n::t("Copy the result as CSV text to the clipboard"));
                if copy.clicked() {
                    req.copy_csv = true;
                }
                ui.label(RichText::new(crate::i18n::t("CSV ready")).size(11.0).color(t.text_dim));
            });
        }
    });
    if let Some(inner) = shown
        && let Some(p) = store_pos(inner.response.rect)
    {
        ck.expanded_pos = Some(p);
    }
}

fn action_row(ui: &mut egui::Ui, t: &Tokens, ck: &CadKoreaState, a: &Action, req: &mut Requests) {
    ui.horizontal(|ui| {
        let active = ck.active.as_deref() == Some(a.id);
        let width = (ui.available_width() - 34.0).max(80.0);
        let label = crate::i18n::t(a.label);
        let mut btn = egui::Button::new(RichText::new(label).color(t.text)).min_size(vec2(width, ACTION_ROW_HEIGHT)).selected(active);
        if a.invoke == Invoke::Run || a.invoke == Invoke::Ui {
            btn = btn.fill(with_alpha(t.control, 0.9));
        }
        let r = ui.add(btn).on_hover_text(crate::i18n::t(a.tip));
        if r.clicked() {
            if has_form(a.id) {
                if !active {
                    // Opening the form (or switching to another action's form).
                    req.set_active = Some(a.id.to_string());
                }
            } else if a.invoke == Invoke::Ui && a.id != "ckbg" {
                req.set_active = Some(a.id.to_string());
            } else {
                req.clicked = Some(a.id.to_string());
            }
        }
        let fav = ck.favorites.iter().any(|f| f == a.id);
        let star_label = if fav { "★" } else { "☆" };
        let tip = if fav { crate::i18n::t("Remove from favorites") } else { crate::i18n::t("Add to favorites (shown on the pill bar)") };
        let star = ui.add(egui::Button::new(star_label).min_size(vec2(26.0, ACTION_ROW_HEIGHT))).on_hover_text(tip);
        star.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, star.enabled(), fav, tip));
        if star.clicked() {
            req.toggle_favorite = Some(a.id.to_string());
        }
    });
}

fn field_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(label).size(12.0));
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    ui.end_row();
}

fn form_panel(ui: &mut egui::Ui, t: &Tokens, p: &mut CadKoreaParams, id: &str, req: &mut Requests) {
    let Some(a) = action(id) else { return };
    egui::Frame::NONE
        .fill(with_alpha(t.control, 0.75))
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::t(a.label)).strong().color(t.text));
            ui.add(egui::Label::new(RichText::new(crate::i18n::t(a.tip)).size(10.5).color(t.text_dim)).wrap());
            ui.add_space(4.0);
            egui::Grid::new("cadkorea_form_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                let text_field = |ui: &mut egui::Ui, v: &mut String, w: f32| {
                    ui.add(egui::TextEdit::singleline(v).desired_width(w));
                };
                match id {
                    "cknum" => {
                        field_row(ui, &crate::i18n::t("Prefix"), |ui| text_field(ui, &mut p.prefix, 110.0));
                        field_row(ui, &crate::i18n::t("Suffix"), |ui| text_field(ui, &mut p.suffix, 110.0));
                        field_row(ui, &crate::i18n::t("Start number"), |ui| text_field(ui, &mut p.start, 110.0));
                        field_row(ui, &crate::i18n::t("Step"), |ui| text_field(ui, &mut p.step, 110.0));
                        field_row(ui, &crate::i18n::t("Digits (zero-pad)"), |ui| text_field(ui, &mut p.pad, 110.0));
                        ui.label(RichText::new(crate::i18n::t("Order")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_order").selected_text(order_label(&p.order)).width(110.0).show_ui(ui, |ui| {
                                ui.selectable_value(&mut p.order, "selection".into(), crate::i18n::t("Selection order"));
                                ui.selectable_value(&mut p.order, "x".into(), crate::i18n::t("Left → Right"));
                                ui.selectable_value(&mut p.order, "y".into(), crate::i18n::t("Top → Bottom"));
                            });
                        });
                        ui.end_row();
                    }
                    "cksum" => {
                        ui.label(RichText::new(crate::i18n::t("Place result as text")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.sum_place, "");
                        });
                        ui.end_row();
                    }
                    "ckcalc" => {
                        ui.label(RichText::new(crate::i18n::t("Operation")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_calc_op").selected_text(calc_op_label(&p.calc_op)).width(110.0).show_ui(
                                ui,
                                |ui| {
                                    ui.selectable_value(&mut p.calc_op, "add".into(), crate::i18n::t("Add (+)"));
                                    ui.selectable_value(&mut p.calc_op, "sub".into(), crate::i18n::t("Subtract (-)"));
                                    ui.selectable_value(&mut p.calc_op, "mul".into(), crate::i18n::t("Multiply (×)"));
                                    ui.selectable_value(&mut p.calc_op, "div".into(), crate::i18n::t("Divide (÷)"));
                                },
                            );
                        });
                        ui.end_row();
                        field_row(ui, &crate::i18n::t("Value"), |ui| text_field(ui, &mut p.calc_value, 110.0));
                    }
                    "ckcomma" => {
                        ui.label(RichText::new(crate::i18n::t("Separator action")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_comma_add")
                                .selected_text(if p.comma_add { crate::i18n::t("Insert separator") } else { crate::i18n::t("Remove separator") })
                                .width(130.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut p.comma_add, true, crate::i18n::t("Insert separator"));
                                    ui.selectable_value(&mut p.comma_add, false, crate::i18n::t("Remove separator"));
                                });
                        });
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::t("Thousands separator")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_comma_sep")
                                .selected_text(if p.comma_sep == "dot" { crate::i18n::t("Dot (.)") } else { crate::i18n::t("Comma (,)") })
                                .width(130.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut p.comma_sep, "comma".into(), crate::i18n::t("Comma (,)"));
                                    ui.selectable_value(&mut p.comma_sep, "dot".into(), crate::i18n::t("Dot (.)"));
                                });
                        });
                        ui.end_row();
                    }
                    "ckaffix" => {
                        field_row(ui, &crate::i18n::t("Prefix"), |ui| text_field(ui, &mut p.prefix, 110.0));
                        field_row(ui, &crate::i18n::t("Suffix"), |ui| text_field(ui, &mut p.suffix, 110.0));
                    }
                    "cktrim" => {
                        field_row(ui, &crate::i18n::t("Characters from start"), |ui| text_field(ui, &mut p.trim_head, 110.0));
                        field_row(ui, &crate::i18n::t("Characters from end"), |ui| text_field(ui, &mut p.trim_tail, 110.0));
                    }
                    "ckstyle" => {
                        field_row(ui, &crate::i18n::t("Height (blank = keep)"), |ui| text_field(ui, &mut p.height, 110.0));
                        field_row(ui, &crate::i18n::t("Width factor (blank = keep)"), |ui| text_field(ui, &mut p.width_factor, 110.0));
                        field_row(ui, &crate::i18n::t("Text style (blank = keep)"), |ui| text_field(ui, &mut p.text_style, 110.0));
                    }
                    "ckalign" => {
                        ui.label(RichText::new(crate::i18n::t("Align axis")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_align_axis")
                                .selected_text(if p.align_axis == "y" {
                                    crate::i18n::t("Horizontal row (Y)")
                                } else {
                                    crate::i18n::t("Vertical line (X)")
                                })
                                .width(140.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut p.align_axis, "x".into(), crate::i18n::t("Vertical line (X)"));
                                    ui.selectable_value(&mut p.align_axis, "y".into(), crate::i18n::t("Horizontal row (Y)"));
                                });
                        });
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::t("Align to")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_align_to").selected_text(align_to_label(&p.align_to)).width(140.0).show_ui(
                                ui,
                                |ui| {
                                    ui.selectable_value(&mut p.align_to, "min".into(), crate::i18n::t("Min"));
                                    ui.selectable_value(&mut p.align_to, "center".into(), crate::i18n::t("Center"));
                                    ui.selectable_value(&mut p.align_to, "max".into(), crate::i18n::t("Max"));
                                    ui.selectable_value(&mut p.align_to, "average".into(), crate::i18n::t("Average"));
                                    ui.selectable_value(&mut p.align_to, "first".into(), crate::i18n::t("First"));
                                },
                            );
                        });
                        ui.end_row();
                    }
                    "ckbox" => {
                        field_row(ui, &crate::i18n::t("Padding (blank = height × 0.35)"), |ui| text_field(ui, &mut p.box_padding, 90.0));
                    }
                    "ckduptext" => {
                        field_row(ui, &crate::i18n::t("Tolerance"), |ui| text_field(ui, &mut p.dup_tolerance, 90.0));
                        ui.label(RichText::new(crate::i18n::t("Delete duplicates (keep one)")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.dup_delete, "");
                        });
                        ui.end_row();
                    }
                    // ---- stage 2 (선·도형, v5.20) ----
                    "cklen" => {
                        ui.label(RichText::new(crate::i18n::t("Place result as text")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.len_place, "");
                        });
                        ui.end_row();
                    }
                    "ckrad" => {
                        field_row(ui, &crate::i18n::t("Radius"), |ui| text_field(ui, &mut p.radius, 110.0));
                    }
                    "cklwidth" => {
                        field_row(ui, &crate::i18n::t("Polyline width (mm)"), |ui| text_field(ui, &mut p.lw_width, 110.0));
                        field_row(ui, &crate::i18n::t("Lineweight (mm, blank = keep)"), |ui| text_field(ui, &mut p.lw_weight, 110.0));
                    }
                    "ckjoin" => {
                        field_row(ui, &crate::i18n::t("Tolerance"), |ui| text_field(ui, &mut p.join_tol, 90.0));
                    }
                    "ckslope" => {
                        field_row(ui, &crate::i18n::t("Ratio (horizontal:vertical)"), |ui| text_field(ui, &mut p.slope_ratio, 110.0));
                        field_row(ui, &crate::i18n::t("Horizontal distance"), |ui| text_field(ui, &mut p.slope_length, 110.0));
                        ui.label(RichText::new(crate::i18n::t("Direction")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_slope_dir").selected_text(slope_dir_label(&p.slope_dir)).width(140.0).show_ui(
                                ui,
                                |ui| {
                                    ui.selectable_value(&mut p.slope_dir, "ur".into(), crate::i18n::t("Up-right"));
                                    ui.selectable_value(&mut p.slope_dir, "ul".into(), crate::i18n::t("Up-left"));
                                    ui.selectable_value(&mut p.slope_dir, "lr".into(), crate::i18n::t("Down-right"));
                                    ui.selectable_value(&mut p.slope_dir, "ll".into(), crate::i18n::t("Down-left"));
                                },
                            );
                        });
                        ui.end_row();
                        field_row(ui, &crate::i18n::t("Base point (x,y)"), |ui| text_field(ui, &mut p.slope_base, 110.0));
                    }
                    "ckbbox" => {
                        field_row(ui, &crate::i18n::t("Margin (blank = 0)"), |ui| text_field(ui, &mut p.bbox_margin, 90.0));
                    }
                    "ckdoffset" => {
                        field_row(ui, &crate::i18n::t("Distance"), |ui| text_field(ui, &mut p.doffset_dist, 90.0));
                        ui.label(RichText::new(crate::i18n::t("Delete original")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.doffset_delete, "");
                        });
                        ui.end_row();
                    }
                    "ckmidlen" => {
                        field_row(ui, &crate::i18n::t("Text height (blank = 2.5)"), |ui| text_field(ui, &mut p.mid_height, 90.0));
                        field_row(ui, &crate::i18n::t("Decimals"), |ui| text_field(ui, &mut p.mid_decimals, 90.0));
                    }
                    "ckxy" => {
                        field_row(ui, &crate::i18n::t("Text height (blank = 2.5)"), |ui| text_field(ui, &mut p.xy_height, 90.0));
                        field_row(ui, &crate::i18n::t("Decimals"), |ui| text_field(ui, &mut p.xy_decimals, 90.0));
                    }
                    "ckholetable" => {
                        ui.label(RichText::new(crate::i18n::t("Sort order")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_hole_sort")
                                .selected_text(if p.hole_sort == "yx" {
                                    crate::i18n::t("Y → X (bottom to top)")
                                } else {
                                    crate::i18n::t("X → Y (left to right)")
                                })
                                .width(150.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut p.hole_sort, "xy".into(), crate::i18n::t("X → Y (left to right)"));
                                    ui.selectable_value(&mut p.hole_sort, "yx".into(), crate::i18n::t("Y → X (bottom to top)"));
                                });
                        });
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::t("Draw table on drawing")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.hole_draw, "");
                        });
                        ui.end_row();
                        field_row(ui, &crate::i18n::t("Text height (blank = 2.5)"), |ui| text_field(ui, &mut p.hole_height, 90.0));
                        field_row(ui, &crate::i18n::t("Decimals"), |ui| text_field(ui, &mut p.hole_decimals, 90.0));
                    }
                    "ckshadow" => {
                        field_row(ui, &crate::i18n::t("Shadow offset (blank = 2)"), |ui| text_field(ui, &mut p.shadow_offset, 90.0));
                    }
                    "ckarclen" => {
                        field_row(ui, &crate::i18n::t("Copies (blank = 0)"), |ui| text_field(ui, &mut p.arc_count, 90.0));
                        field_row(ui, &crate::i18n::t("Spacing (distance along arc)"), |ui| text_field(ui, &mut p.arc_spacing, 90.0));
                    }
                    // ---- stage 3 (도면·필터·레이어, v5.22) ----
                    "ckblkcount" => {
                        ui.label(RichText::new(crate::i18n::t("Exclude hidden blocks")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.blk_exclude_hidden, "");
                        });
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::t("Exclude anonymous blocks (*…)")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.blk_exclude_anon, "");
                        });
                        ui.end_row();
                        ui.label(RichText::new(crate::i18n::t("Draw count table")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.blk_place_table, "");
                        });
                        ui.end_row();
                        field_row(ui, &crate::i18n::t("Text height (blank = 2.5)"), |ui| text_field(ui, &mut p.blk_height, 90.0));
                    }
                    "ckblkrep" => {
                        field_row(ui, &crate::i18n::t("Source block name (blank = selected block)"), |ui| text_field(ui, &mut p.blk_from, 130.0));
                        field_row(ui, &crate::i18n::t("Target block name"), |ui| text_field(ui, &mut p.blk_to, 130.0));
                    }
                    "ckdwgno" => {
                        field_row(ui, &crate::i18n::t("Number prefix"), |ui| text_field(ui, &mut p.dwg_prefix, 100.0));
                        field_row(ui, &crate::i18n::t("Start number"), |ui| text_field(ui, &mut p.dwg_start, 90.0));
                        field_row(ui, &crate::i18n::t("Digits (zero-pad)"), |ui| text_field(ui, &mut p.dwg_pad, 90.0));
                        field_row(ui, &crate::i18n::t("Attribute tag (blank = add text)"), |ui| text_field(ui, &mut p.dwg_tag, 110.0));
                        ui.label(RichText::new(crate::i18n::t("Order")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("cadkorea_dwg_order").selected_text(dwg_order_label(&p.dwg_order)).width(170.0).show_ui(
                                ui,
                                |ui| {
                                    ui.selectable_value(&mut p.dwg_order, "rows".into(), crate::i18n::t("Row by row (top → bottom)"));
                                    ui.selectable_value(&mut p.dwg_order, "cols".into(), crate::i18n::t("Column by column (left → right)"));
                                },
                            );
                        });
                        ui.end_row();
                        field_row(ui, &crate::i18n::t("Text height (blank = 2.5)"), |ui| text_field(ui, &mut p.dwg_height, 90.0));
                    }
                    "ckrevdiff" => {
                        field_row(ui, &crate::i18n::t("Area 1 (x1,y1,x2,y2)"), |ui| text_field(ui, &mut p.diff_area1, 150.0));
                        field_row(ui, &crate::i18n::t("Area 2 (x1,y1,x2,y2)"), |ui| text_field(ui, &mut p.diff_area2, 150.0));
                        field_row(ui, &crate::i18n::t("Offset (dx,dy)"), |ui| text_field(ui, &mut p.diff_offset, 110.0));
                        field_row(ui, &crate::i18n::t("Tolerance"), |ui| text_field(ui, &mut p.diff_tol, 90.0));
                    }
                    "cksplit" => {
                        field_row(ui, &crate::i18n::t("Save folder"), |ui| text_field(ui, &mut p.split_dir, 150.0));
                        field_row(ui, &crate::i18n::t("File name prefix (blank = dwg)"), |ui| text_field(ui, &mut p.split_prefix, 110.0));
                    }
                    "cklaymerge" => {
                        field_row(ui, &crate::i18n::t("Source layer (blank = layer of selection)"), |ui| text_field(ui, &mut p.lay_from, 130.0));
                        field_row(ui, &crate::i18n::t("Target layer"), |ui| text_field(ui, &mut p.lay_to, 130.0));
                    }
                    "cklaycheck" => {
                        ui.label(RichText::new(crate::i18n::t("Select problem objects")).size(12.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.checkbox(&mut p.lay_select, "");
                        });
                        ui.end_row();
                    }
                    _ => {}
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(crate::i18n::t("Run")).fill(t.accent)).clicked() {
                    req.form_run = Some(id.to_string());
                }
                if ui.button(crate::i18n::t("Cancel")).clicked() {
                    req.form_cancel = true;
                }
            });
        });
    ui.add_space(4.0);
}

fn dwg_order_label(v: &str) -> String {
    match v {
        "cols" => crate::i18n::t("Column by column (left → right)").to_string(),
        _ => crate::i18n::t("Row by row (top → bottom)").to_string(),
    }
}

fn order_label(v: &str) -> String {
    match v {
        "x" => crate::i18n::t("Left → Right").to_string(),
        "y" => crate::i18n::t("Top → Bottom").to_string(),
        _ => crate::i18n::t("Selection order").to_string(),
    }
}

fn calc_op_label(v: &str) -> String {
    match v {
        "sub" => crate::i18n::t("Subtract (-)").to_string(),
        "mul" => crate::i18n::t("Multiply (×)").to_string(),
        "div" => crate::i18n::t("Divide (÷)").to_string(),
        _ => crate::i18n::t("Add (+)").to_string(),
    }
}

fn align_to_label(v: &str) -> String {
    match v {
        "center" => crate::i18n::t("Center").to_string(),
        "max" => crate::i18n::t("Max").to_string(),
        "average" => crate::i18n::t("Average").to_string(),
        "first" => crate::i18n::t("First").to_string(),
        _ => crate::i18n::t("Min").to_string(),
    }
}

fn slope_dir_label(v: &str) -> String {
    match v {
        "ul" => crate::i18n::t("Up-left").to_string(),
        "lr" => crate::i18n::t("Down-right").to_string(),
        "ll" => crate::i18n::t("Down-left").to_string(),
        _ => crate::i18n::t("Up-right").to_string(),
    }
}

fn symbols_panel(ui: &mut egui::Ui, t: &Tokens, req: &mut Requests) {
    egui::Frame::NONE
        .fill(with_alpha(t.control, 0.75))
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::t("Special Characters")).strong().color(t.text));
            ui.add(
                egui::Label::new(RichText::new(crate::i18n::t("Click a symbol to copy it to the clipboard.")).size(10.5).color(t.text_dim)).wrap(),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for sym in SYMBOLS {
                    let r = ui.add(egui::Button::new(RichText::new(*sym).size(15.0)).min_size(vec2(32.0, 28.0)));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), *sym));
                    if r.clicked() {
                        req.copied = Some(sym);
                    }
                }
            });
            ui.add_space(4.0);
            if ui.button(crate::i18n::t("Close")).clicked() {
                req.form_cancel = true;
            }
        });
    ui.add_space(4.0);
}
