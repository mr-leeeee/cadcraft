//! 원(Circle) 좌표표 (`KSHOLETABLE`).
//!
//! 도면의 원(선택한 원이 있으면 선택 우선, 없으면 모델 공간 전체 원)을 읽어 기준점 `origin`
//! (기본 `[0, 0]`)에서의 상대 좌표 `(dx, dy)` 와 지름 `Ø = 2r` 을 표로 그리고, 각 원의
//! 중심 근처(우상단 45° 방향, 중심에서 `r + 0.8·th` 떨어진 곳)에 번호 라벨(`H1, H2, …`)을
//! `KS_HOLETABLE` 레이어에 붙입니다. 표는 제목 띠(`원 좌표표` / 기준점이 원점이 아니면
//! `원 좌표표 (기준점 ox, oy)`) + 머리글(`번호 | X | Y | Ø`) + 데이터 행으로 이루어지고,
//! 숫자 칸은 네이티브 `HAlign::Right` 로 오른쪽 정렬합니다. 표 아래에는 지름별 수량 요약
//! 줄(`지름별 수량: Ø10×4, Ø18×8 · 합계 12개`)을 넣습니다.
//!
//! 선택 사항:
//! - `csv`: 자동화 루트([`crate::file_access::check_write`]) 안에 UTF-8 BOM CSV(`번호,X,Y,Ø`)를 씁니다.
//! - `replace_existing: true`: 이전에 `KSHOLETABLE` 이 만든 객체(`KS_HOLETABLE` xdata)만 지우고 다시 그립니다.
//! - `at`: 표 좌상단. 생략하면 원들(모델 공간 전체면 도면 전체)의 오른쪽에 여백 `3·th` 를 두고 자동 배치합니다.
//!
//! 모든 삽입 좌표·치수는 순수 함수([`compute_holetable`])에서 계산하고, 한 명령 실행이
//! 엔진의 한 Undo 단계가 됩니다.

use std::collections::BTreeMap;

use cadcraft_color::Color;
use cadcraft_doc::{Circle, Drawing, EntityKind, HAlign, Handle, RawTag, VAlign, set_xdata_app, xdata_of};
use cadcraft_geom::Vec2;
use serde_json::{Map, Value, json};

use super::{KsDrawing, KsText};
use crate::cmd::draw::make_text;
use crate::cmd::sheetmetal::{Bounds2, text_width};
use crate::{Result, Session};

/// 명령 id.
pub const CMD: &str = "ksholetable";
/// 원 좌표표가 들어가는 레이어.
pub const LAYER_HOLETABLE: &str = "KS_HOLETABLE";
/// 이 명령이 만든 객체를 알아보는 xdata 애플리케이션 이름.
pub const XDATA_APP: &str = "KS_HOLETABLE";
const XDATA_TAG: &str = "holetable";
/// 기본 번호 접두사 (`H1, H2, …`).
pub const DEFAULT_PREFIX: &str = "H";
/// 기본 소수 자리수.
pub const DEFAULT_DECIMALS: u8 = 2;
/// 기본 문자 높이(mm).
pub const DEFAULT_TEXT_HEIGHT: f64 = 3.0;
const MAX_PREFIX_CHARS: usize = 12;
/// 자동 배치 때 도면 오른쪽에 두는 여백 (문자 높이 배수).
const AUTO_MARGIN_FACTOR: f64 = 3.0;
/// 라벨을 원 중심에서 우상단 45° 방향으로 띄우는 거리 (`r + 0.8·th`).
const LABEL_OFFSET_FACTOR: f64 = 0.8;
/// 소수점 아래 이 자리까지는 같은 값으로 보고 정렬합니다(부동소수 오차로 동점이 흩어지지 않게).
const SORT_QUANT: f64 = 1e6;

/// 표 행 정렬 기준.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoleSort {
    /// X 오름차순(동점 시 Y 오름차순) — 기본.
    X,
    /// Y 오름차순(동점 시 X 오름차순).
    Y,
    /// 지름 오름차순, 그다음 X·Y.
    Diameter,
    /// handle 오름차순(도면에 만들어진 순서).
    Handle,
}

impl HoleSort {
    /// JSON `sort` 값.
    pub fn key(self) -> &'static str {
        match self {
            HoleSort::X => "x",
            HoleSort::Y => "y",
            HoleSort::Diameter => "diameter",
            HoleSort::Handle => "handle",
        }
    }

    /// Parse a `sort` key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match k.as_str() {
            "x" | "x축" | "x순" | "x_order" => HoleSort::X,
            "y" | "y축" | "y순" | "y_order" => HoleSort::Y,
            "diameter" | "dia" | "d" | "지름" | "지름순" => HoleSort::Diameter,
            "handle" | "핸들" | "핸들순" => HoleSort::Handle,
            _ => return None,
        })
    }
}

/// `ksholetable` parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleTableInput {
    /// 기준점 `[x, y]` (default `[0, 0]`).
    pub origin: [f64; 2],
    /// Row order (default [`HoleSort::X`]).
    pub sort: HoleSort,
    /// 번호 접두사 (default `"H"` → `H1, H2, …`).
    pub prefix: String,
    /// 표 좌상단 `[x, y]`; `None` = 자동 배치 (원들/도면 오른쪽).
    pub at: Option<[f64; 2]>,
    /// 소수 자리수 0~6 (default 2).
    pub decimals: u8,
    /// `true` 면 선택한 원만 사용하고, 선택에 원이 없으면 오류.
    pub only_selected: bool,
    /// 명시한 객체 handle 목록(원만 사용).
    pub handles: Option<Vec<Handle>>,
    /// 표·라벨 문자 높이(mm, default 3.0, 1~20).
    pub text_height: f64,
    /// 표 아래 지름별 수량 요약 줄을 그릴지 (default true).
    pub summary: bool,
    /// `true` 면 이전 `KSHOLETABLE` 객체를 지우고 다시 그린다.
    pub replace_existing: bool,
}

impl Default for HoleTableInput {
    fn default() -> Self {
        HoleTableInput {
            origin: [0.0, 0.0],
            sort: HoleSort::X,
            prefix: DEFAULT_PREFIX.to_string(),
            at: None,
            decimals: DEFAULT_DECIMALS,
            only_selected: false,
            handles: None,
            text_height: DEFAULT_TEXT_HEIGHT,
            summary: true,
            replace_existing: false,
        }
    }
}

/// One row of the hole coordinate table.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleTableRow {
    /// 번호 라벨 (`H1`, `H2`, …).
    pub label: String,
    /// Source circle handle.
    pub handle: Handle,
    /// Circle center (absolute, mm).
    pub cx: f64,
    /// Circle center (absolute, mm).
    pub cy: f64,
    /// Center relative to `origin`, `cx - ox`.
    pub dx: f64,
    /// Center relative to `origin`, `cy - oy`.
    pub dy: f64,
    /// Circle radius (mm).
    pub radius: f64,
    /// `Ø = 2·r` (mm).
    pub diameter: f64,
}

/// Count of circles of one diameter.
#[derive(Clone, Debug, PartialEq)]
pub struct DiameterCount {
    /// Diameter (mm).
    pub diameter: f64,
    /// Number of circles with this diameter.
    pub count: usize,
}

/// Complete result of one `ksholetable` calculation (drawing built at its final position).
#[derive(Clone, Debug)]
pub struct HoleTableResult {
    /// Input.
    pub input: HoleTableInput,
    /// Sorted rows.
    pub rows: Vec<HoleTableRow>,
    /// Counts by diameter, ascending.
    pub by_diameter: Vec<DiameterCount>,
    /// Table title (`원 좌표표` / `원 좌표표 (기준점 10, 20)`).
    pub title: String,
    /// Summary line drawn below the table.
    pub summary_line: String,
    /// Top-left corner of the table.
    pub at: [f64; 2],
    /// Table rectangle `[min_x, min_y, max_x, max_y]`.
    pub table_bounds: [f64; 4],
    /// Everything to insert (table + circle labels + short leaders).
    pub drawing: KsDrawing,
}

// ---------------------------------------------------------------------------------------------
// Number formatting
// ---------------------------------------------------------------------------------------------

/// Round `v` to `decimals` decimal places (half away from zero), turning `-0.0` into `0.0`.
fn round_to(v: f64, decimals: u8) -> f64 {
    let p = 10f64.powi(i32::from(decimals));
    let r = (v * p).round() / p;
    if r == 0.0 { 0.0 } else { r }
}

/// Fixed-point text with exactly `decimals` decimal places, without a negative zero.
pub fn fmt_fixed(v: f64, decimals: u8) -> String {
    format!("{:.*}", usize::from(decimals), round_to(v, decimals))
}

/// Fixed-point text with trailing zeros (and a trailing point) trimmed: `18.00` → `18`.
pub fn fmt_trim(v: f64, decimals: u8) -> String {
    let s = fmt_fixed(v, decimals);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn round6(v: f64) -> f64 {
    (v * SORT_QUANT).round() / SORT_QUANT
}

fn show(v: f64) -> String {
    fmt_trim(v, 4)
}

fn table_title(origin: [f64; 2], decimals: u8) -> String {
    if round6(origin[0]) == 0.0 && round6(origin[1]) == 0.0 {
        "원 좌표표".to_string()
    } else {
        format!("원 좌표표 (기준점 {}, {})", fmt_trim(origin[0], decimals), fmt_trim(origin[1], decimals))
    }
}

fn diameter_counts(rows: &[HoleTableRow]) -> Vec<DiameterCount> {
    let mut map: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
    for r in rows {
        let key = (r.diameter * SORT_QUANT).round() as i64;
        let e = map.entry(key).or_insert((round6(r.diameter), 0));
        e.1 += 1;
    }
    map.into_values().map(|(diameter, count)| DiameterCount { diameter, count }).collect()
}

/// `지름별 수량: Ø10×4, Ø18×8 · 합계 12개`.
pub fn summary_line(counts: &[DiameterCount], total: usize, decimals: u8) -> String {
    let parts: Vec<String> = counts.iter().map(|c| format!("Ø{}×{}", fmt_trim(c.diameter, decimals), c.count)).collect();
    format!("지름별 수량: {} · 합계 {}개", parts.join(", "), total)
}

// ---------------------------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------------------------

fn get<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| p.get(*k)).filter(|v| !v.is_null())
}

fn str_param<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a str> {
    get(p, keys).and_then(Value::as_str)
}

fn fopt(p: &Value, keys: &[&str], name: &str) -> std::result::Result<Option<f64>, String> {
    match get(p, keys) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| format!("`{name}`은(는) 숫자여야 합니다")),
    }
}

fn bool_alias(p: &Value, keys: &[&str], name: &str, default: bool) -> std::result::Result<bool, String> {
    match get(p, keys) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{name}`은(는) true 또는 false여야 합니다")),
    }
}

fn vec2_param(p: &Value, key: &str) -> std::result::Result<Option<Vec2>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => crate::cmd::point_param(p, key).map(Some).ok_or_else(|| format!("`{key}`은(는) [x, y] 좌표여야 합니다")),
    }
}

fn decimals_param(p: &Value) -> std::result::Result<u8, String> {
    match p.get("decimals").filter(|v| !v.is_null()) {
        None => Ok(DEFAULT_DECIMALS),
        Some(v) => {
            let ok = v.as_f64().filter(|x| x.is_finite() && x.fract() == 0.0 && (0.0..=6.0).contains(x));
            match ok {
                Some(n) => Ok(n as u8),
                None => Err(format!("`decimals`은(는) 0~6 사이의 정수여야 합니다 (입력: {v})")),
            }
        }
    }
}

fn handles_param(p: &Value) -> std::result::Result<Option<Vec<Handle>>, String> {
    match p.get("handles") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) => {
            let mut hs = Vec::with_capacity(a.len());
            for v in a {
                let h = v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle));
                match h {
                    Some(h) => hs.push(h),
                    None => return Err(format!("`handles`: {v}은(는) 객체 handle(16진 문자열, 예: \"1A2\")이 아닙니다")),
                }
            }
            Ok(Some(hs))
        }
        Some(v) => Err(format!("`handles`은(는) handle 배열이어야 합니다 (입력: {v})")),
    }
}

fn csv_param(p: &Value) -> Option<&str> {
    // Only the documented `csv` key: `path` and `csv` are blocked by the ksai guardrail, and no
    // unlisted alias is accepted here either.
    p.get("csv").and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Parse the `ksholetable` parameters.
pub fn parse_holetable_params(p: &Value) -> std::result::Result<HoleTableInput, String> {
    let d = HoleTableInput::default();
    let origin = vec2_param(p, "origin")?.unwrap_or(Vec2::new(d.origin[0], d.origin[1]));
    let sort = match str_param(p, &["sort"]) {
        None => d.sort,
        Some(v) => HoleSort::from_key(v).ok_or_else(|| format!("알 수 없는 정렬 `{v}`: x, y, diameter, handle"))?,
    };
    let prefix = match str_param(p, &["prefix"]) {
        None => d.prefix.clone(),
        Some(raw) => {
            let t = raw.trim();
            if t.is_empty() || t.chars().count() > MAX_PREFIX_CHARS {
                return Err(format!("`prefix`은(는) 1~{MAX_PREFIX_CHARS}자여야 합니다 (입력: {raw:?})"));
            }
            t.to_string()
        }
    };
    let at = vec2_param(p, "at")?.map(|v| [v.x, v.y]);
    let decimals = decimals_param(p)?;
    let only_selected = bool_alias(p, &["only_selected", "onlySelected"], "only_selected", d.only_selected)?;
    let handles = handles_param(p)?;
    let text_height = fopt(p, &["textHeight", "height", "th"], "textHeight")?.unwrap_or(d.text_height);
    if !(1.0..=20.0).contains(&text_height) {
        return Err(format!("`textHeight`은(는) 1~20 mm여야 합니다 (입력: {})", show(text_height)));
    }
    let summary = bool_alias(p, &["summary", "include_summary", "includeSummary"], "summary", d.summary)?;
    let replace_existing = bool_alias(p, &["replace_existing", "replaceExisting"], "replace_existing", d.replace_existing)?;
    Ok(HoleTableInput { origin: [origin.x, origin.y], sort, prefix, at, decimals, only_selected, handles, text_height, summary, replace_existing })
}

// ---------------------------------------------------------------------------------------------
// Circle collection
// ---------------------------------------------------------------------------------------------

fn push_circle(out: &mut Vec<(Handle, Circle)>, d: &Drawing, h: Handle) {
    if let Some(e) = d.entity(h)
        && let EntityKind::Circle(c) = &e.kind
    {
        out.push((h, c.clone()));
    }
}

/// Where an automatically placed table goes: the right edge (top) of what was read.
fn circles_top_right(circles: &[(Handle, Circle)]) -> Vec2 {
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (_, c) in circles {
        max_x = max_x.max(c.center.x + c.radius);
        max_y = max_y.max(c.center.y + c.radius);
    }
    Vec2::new(max_x, max_y)
}

/// Read the circles to tabulate: explicit `handles` first, else the selected circles when there are
/// any (only selected ones with `only_selected`), else every circle in model space.
/// Returns the circles and the top-right corner of what was read (for automatic placement).
fn collect_circles(s: &Session, input: &HoleTableInput) -> std::result::Result<(Vec<(Handle, Circle)>, Vec2), String> {
    let d = s.doc().map_err(|e| e.to_string())?;
    let mut out: Vec<(Handle, Circle)> = Vec::new();
    if let Some(hs) = &input.handles {
        for h in hs {
            push_circle(&mut out, d, *h);
        }
        if out.is_empty() {
            return Err("`handles`에 해당하는 원(Circle)이 없습니다".into());
        }
        let top = circles_top_right(&out);
        return Ok((out, top));
    }
    for h in s.selection() {
        push_circle(&mut out, d, h);
    }
    if input.only_selected {
        if out.is_empty() {
            return Err("선택한 원(Circle)이 없습니다 (`only_selected: true`)".into());
        }
        let top = circles_top_right(&out);
        return Ok((out, top));
    }
    if !out.is_empty() {
        let top = circles_top_right(&out);
        return Ok((out, top));
    }
    for e in d.model.iter() {
        if let EntityKind::Circle(c) = &e.kind {
            out.push((e.handle, c.clone()));
        }
    }
    if out.is_empty() {
        return Err("도면에 원(Circle)이 없어 좌표표를 만들 수 없습니다".into());
    }
    // 모델 공간 전체를 읽었으면 도면 전체의 오른쪽에 놓는다(가능하면).
    let ext = d.extents(&cadcraft_doc::Space::Model);
    let top = if ext.is_empty() { circles_top_right(&out) } else { ext.max };
    Ok((out, top))
}

// ---------------------------------------------------------------------------------------------
// Calculation
// ---------------------------------------------------------------------------------------------

fn sort_rows(rows: &mut [HoleTableRow], sort: HoleSort) {
    let by_x = |a: &HoleTableRow, b: &HoleTableRow| round6(a.dx).total_cmp(&round6(b.dx));
    let by_y = |a: &HoleTableRow, b: &HoleTableRow| round6(a.dy).total_cmp(&round6(b.dy));
    let by_d = |a: &HoleTableRow, b: &HoleTableRow| round6(a.diameter).total_cmp(&round6(b.diameter));
    let by_h = |a: &HoleTableRow, b: &HoleTableRow| a.handle.0.cmp(&b.handle.0);
    rows.sort_by(|a, b| match sort {
        HoleSort::X => by_x(a, b).then_with(|| by_y(a, b)).then_with(|| by_h(a, b)),
        HoleSort::Y => by_y(a, b).then_with(|| by_x(a, b)).then_with(|| by_h(a, b)),
        HoleSort::Diameter => by_d(a, b).then_with(|| by_x(a, b)).then_with(|| by_y(a, b)).then_with(|| by_h(a, b)),
        HoleSort::Handle => by_h(a, b),
    });
}

/// Text width estimate for one table cell (Korean-capable fonts: ASCII 0.78·h, other 1.3·h, 15% slack).
fn cell_w(text: &str, h: f64) -> f64 {
    let units: f64 = text.chars().map(|c| if c.is_ascii() { 0.78 } else { 1.3 }).sum();
    (units * h * 1.15).max(h)
}

struct TableSheet {
    outline: Vec<Vec<Vec2>>,
    labels: Vec<KsText>,
}

impl TableSheet {
    fn line(&mut self, a: Vec2, b: Vec2) {
        if (b - a).len() > 1e-9 {
            self.outline.push(vec![a, b]);
        }
    }
    fn text(&mut self, at: Vec2, s: &str, h: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: h, rotation: 0.0, right: false });
    }
    fn right_text(&mut self, at: Vec2, s: &str, h: f64) {
        self.labels.push(KsText { at, text: s.to_string(), height: h, rotation: 0.0, right: true });
    }
}

/// Build the table itself (title band + header `번호 | X | Y | Ø` + rows + summary line) with its
/// top-left corner at `at`; the table grows to the right (+x) and down (−y). Returns the drawing
/// and the table rectangle `[min_x, min_y, max_x, max_y]` (summary line excluded).
fn build_table(rows: &[HoleTableRow], input: &HoleTableInput, title: &str, summary: &str, at: Vec2) -> (KsDrawing, [f64; 4]) {
    let th = input.text_height;
    let pad_x = 1.2 * th;
    let row_h = 2.6 * th;
    let title_h = 1.25 * th;
    let title_band = 2.8 * th;
    let headers = ["번호", "X", "Y", "Ø"];
    let cells: Vec<[String; 4]> = rows
        .iter()
        .map(|r| [r.label.clone(), fmt_fixed(r.dx, input.decimals), fmt_fixed(r.dy, input.decimals), fmt_fixed(r.diameter, input.decimals)])
        .collect();
    let mut widths = [0.0_f64; 4];
    for (c, h) in headers.iter().enumerate() {
        widths[c] = cell_w(h, th);
    }
    for row in &cells {
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(cell_w(cell, th));
        }
    }
    for w in widths.iter_mut() {
        *w += 2.0 * pad_x;
    }
    let title_w = cell_w(title, title_h) + 2.0 * pad_x;
    let total_w = widths.iter().sum::<f64>().max(title_w);
    let n = rows.len() as f64;
    let total_h = title_band + row_h * (n + 1.0);
    let (x0, y0) = (at.x, at.y);
    let x1 = x0 + total_w;
    let yb = y0 - total_h;
    let mut sh = TableSheet { outline: Vec::new(), labels: Vec::new() };
    // Outer border.
    sh.line(Vec2::new(x0, y0), Vec2::new(x1, y0));
    sh.line(Vec2::new(x1, y0), Vec2::new(x1, yb));
    sh.line(Vec2::new(x1, yb), Vec2::new(x0, yb));
    sh.line(Vec2::new(x0, yb), Vec2::new(x0, y0));
    // Title band.
    let y_tb = y0 - title_band;
    sh.line(Vec2::new(x0, y_tb), Vec2::new(x1, y_tb));
    sh.text(Vec2::new(x0 + pad_x, y_tb + (title_band - title_h) * 0.5), title, title_h);
    // Columns: 번호 (left) | X | Y | Ø (right-aligned numbers).
    let mut xs = [x0; 5];
    for c in 0..4 {
        xs[c + 1] = xs[c] + widths[c];
    }
    let base_of = |top: f64| top - row_h + (row_h - th) * 0.5;
    // Header row.
    let bottom_header = y_tb - row_h;
    sh.line(Vec2::new(x0, bottom_header), Vec2::new(x1, bottom_header));
    sh.text(Vec2::new(x0 + pad_x, base_of(y_tb)), headers[0], th);
    for c in 1..4 {
        sh.right_text(Vec2::new(xs[c + 1] - pad_x, base_of(y_tb)), headers[c], th);
    }
    // Data rows.
    for (i, row) in cells.iter().enumerate() {
        let top = bottom_header - row_h * i as f64;
        let bottom = top - row_h;
        sh.line(Vec2::new(x0, bottom), Vec2::new(x1, bottom));
        let base = base_of(top);
        sh.text(Vec2::new(x0 + pad_x, base), &row[0], th);
        for c in 1..4 {
            sh.right_text(Vec2::new(xs[c + 1] - pad_x, base), &row[c], th);
        }
    }
    // Column dividers from the title band down to the bottom.
    for &x in &xs[1..4] {
        sh.line(Vec2::new(x, y_tb), Vec2::new(x, yb));
    }
    // Diameter summary line below the table.
    let summary_base = yb - 1.0 * th - th;
    let mut bottom_y = yb;
    if input.summary && !summary.is_empty() {
        sh.text(Vec2::new(x0, summary_base), summary, th);
        bottom_y = summary_base - 0.3 * th;
    }
    let pad = 2.0 * th;
    let bounds = Bounds2 { min: Vec2::new(x0 - pad, bottom_y - pad), max: Vec2::new(x1 + pad, y0 + pad) };
    let drawing =
        KsDrawing { outline: sh.outline, thin: Vec::new(), center: Vec::new(), dims: Vec::new(), labels: sh.labels, bounds, preview_bounds: bounds };
    (drawing, [x0, yb, x1, y0])
}

/// Add `H1, H2, …` labels at the upper-right (45°) of each circle center, at distance
/// `r + 0.8·th` from the center, with a short leader line from the circle edge to the label.
fn add_circle_labels(drawing: &mut KsDrawing, rows: &[HoleTableRow], th: f64) {
    let dir = Vec2::new(std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2);
    for r in rows {
        let c = Vec2::new(r.cx, r.cy);
        let edge = c + dir * r.radius;
        let anchor = c + dir * (r.radius + LABEL_OFFSET_FACTOR * th);
        let text_at = anchor + Vec2::new(0.3 * th, 0.0);
        drawing.thin.push(vec![edge, anchor]);
        drawing.labels.push(KsText { at: text_at, text: r.label.clone(), height: th, rotation: 0.0, right: false });
        let tw = text_width(&r.label, th);
        let min_x = drawing.bounds.min.x.min(edge.x).min(text_at.x);
        let min_y = drawing.bounds.min.y.min(edge.y).min(text_at.y);
        let max_x = drawing.bounds.max.x.max(text_at.x + tw);
        let max_y = drawing.bounds.max.y.max(text_at.y + th);
        drawing.bounds = Bounds2 { min: Vec2::new(min_x, min_y), max: Vec2::new(max_x, max_y) };
    }
    drawing.preview_bounds = drawing.bounds;
}

/// Compute the hole coordinate table and its drawing.
///
/// `circles` are the (handle, circle) pairs read from the drawing; `auto_top_right` is the
/// top-right corner of what was read, used when `input.at` is absent.
pub fn compute_holetable(circles: &[(Handle, Circle)], input: &HoleTableInput, auto_top_right: Vec2) -> std::result::Result<HoleTableResult, String> {
    if circles.is_empty() {
        return Err("도면에 원(Circle)이 없어 좌표표를 만들 수 없습니다".into());
    }
    let th = input.text_height;
    if !th.is_finite() || !(1.0..=20.0).contains(&th) {
        return Err(format!("`textHeight`은(는) 1~20 mm여야 합니다 (입력: {})", show(th)));
    }
    let [ox, oy] = input.origin;
    if !ox.is_finite() || !oy.is_finite() {
        return Err(format!("`origin`은(는) 유한한 숫자여야 합니다 (입력: [{ox}, {oy}])"));
    }
    let mut rows: Vec<HoleTableRow> = circles
        .iter()
        .map(|(h, c)| HoleTableRow {
            label: String::new(),
            handle: *h,
            cx: c.center.x,
            cy: c.center.y,
            dx: c.center.x - ox,
            dy: c.center.y - oy,
            radius: c.radius,
            diameter: 2.0 * c.radius,
        })
        .collect();
    for r in &rows {
        let ok = [r.cx, r.cy, r.dx, r.dy, r.radius, r.diameter].iter().all(|v| v.is_finite()) && r.radius > 0.0;
        if !ok {
            return Err(format!("원 handle {}의 좌표·반지름이 유효하지 않습니다", r.handle.hex()));
        }
    }
    sort_rows(&mut rows, input.sort);
    for (i, r) in rows.iter_mut().enumerate() {
        r.label = format!("{}{}", input.prefix, i + 1);
    }
    let by_diameter = diameter_counts(&rows);
    let title = table_title(input.origin, input.decimals);
    let summary = if input.summary { summary_line(&by_diameter, rows.len(), input.decimals) } else { String::new() };
    let at = match input.at {
        Some([x, y]) => Vec2::new(x, y),
        None => Vec2::new(auto_top_right.x + AUTO_MARGIN_FACTOR * th, auto_top_right.y),
    };
    if !at.is_finite() {
        return Err("표 위치(`at`)가 유효하지 않습니다".into());
    }
    let (mut drawing, table_bounds) = build_table(&rows, input, &title, &summary, at);
    add_circle_labels(&mut drawing, &rows, th);
    drawing.check_finite()?;
    Ok(HoleTableResult { input: input.clone(), rows, by_diameter, title, summary_line: summary, at: [at.x, at.y], table_bounds, drawing })
}

// ---------------------------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------------------------

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// CSV text of the table: UTF-8 BOM (Excel reads Korean correctly) and CRLF endings,
/// header `번호,X,Y,Ø` followed by one row per circle.
pub fn holetable_csv(rows: &[HoleTableRow], decimals: u8) -> String {
    let mut out = String::new();
    out.push('\u{FEFF}');
    out.push_str("번호,X,Y,Ø\r\n");
    for r in rows {
        let fields = [csv_field(&r.label), fmt_fixed(r.dx, decimals), fmt_fixed(r.dy, decimals), fmt_fixed(r.diameter, decimals)];
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Insertion
// ---------------------------------------------------------------------------------------------

/// Whether `e` was drawn by an earlier `KSHOLETABLE` call (it carries the [`XDATA_APP`] xdata).
pub fn is_holetable_entity(e: &cadcraft_doc::Entity) -> bool {
    xdata_of(&e.common.xdata, XDATA_APP).is_some()
}

/// Remove every entity an earlier `KSHOLETABLE` call inserted; returns how many were removed.
fn remove_holetable_entities(d: &mut Drawing) -> usize {
    let old: Vec<Handle> = d.model.iter().filter(|e| is_holetable_entity(e)).map(|e| e.handle).collect();
    let mut removed = 0;
    for h in old {
        if d.remove_entity(h).is_some() {
            removed += 1;
        }
    }
    removed
}

fn ensure_holetable_layer(s: &mut Session) -> Result<()> {
    let d = s.doc_mut()?;
    if d.layer(LAYER_HOLETABLE).is_none() {
        d.ensure_layer(LAYER_HOLETABLE);
        if let Some(l) = d.layer_mut(LAYER_HOLETABLE) {
            l.color = Color::Index(4);
            l.linetype = "Continuous".into();
        }
    }
    Ok(())
}

fn tag_entity(s: &mut Session, h: Handle) -> Result<()> {
    let d = s.doc_mut()?;
    d.modify_entity(h, |e| set_xdata_app(&mut e.common.xdata, XDATA_APP, Some(&[RawTag { code: 1000, value: XDATA_TAG.into() }])))?;
    Ok(())
}

/// Insert the table, labels and leaders on the `KS_HOLETABLE` layer, tagging each entity with
/// the [`XDATA_APP`] xdata so a later call with `replace_existing` can find them.
fn insert_holetable(s: &mut Session, draw: &KsDrawing) -> Result<Vec<Handle>> {
    ensure_holetable_layer(s)?;
    let style = s.doc().map(|d| d.header.str("TEXTSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
    let mut handles: Vec<Handle> = Vec::new();
    for t in &draw.labels {
        let align = if t.right { HAlign::Right } else { HAlign::Left };
        let kind = make_text(s, &style, t.at, &t.text, t.height, t.rotation, (align, VAlign::Baseline));
        let h = s.add_entity_on(kind, Some(LAYER_HOLETABLE))?;
        tag_entity(s, h)?;
        handles.push(h);
    }
    for lines in [&draw.outline, &draw.thin, &draw.dims] {
        for line in lines {
            if line.len() >= 2 {
                let kind = super::poly_kind(line, Vec2::ZERO);
                let h = s.add_entity_on(kind, Some(LAYER_HOLETABLE))?;
                tag_entity(s, h)?;
                handles.push(h);
            }
        }
    }
    Ok(handles)
}

// ---------------------------------------------------------------------------------------------
// JSON output
// ---------------------------------------------------------------------------------------------

fn holetable_json(res: &HoleTableResult, handles: &[Handle], removed: usize, csv: Option<(&str, usize)>) -> Value {
    let rows: Vec<Value> = res
        .rows
        .iter()
        .map(|r| {
            json!({
                "label": r.label,
                "handle": r.handle.hex(),
                "cx": r.cx,
                "cy": r.cy,
                "dx": r.dx,
                "dy": r.dy,
                "radius": r.radius,
                "diameter": r.diameter,
                "xText": fmt_fixed(r.dx, res.input.decimals),
                "yText": fmt_fixed(r.dy, res.input.decimals),
                "dText": fmt_fixed(r.diameter, res.input.decimals),
            })
        })
        .collect();
    let by_diameter: Vec<Value> = res.by_diameter.iter().map(|c| json!({ "diameter": c.diameter, "count": c.count })).collect();
    let b = res.drawing.bounds;
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("count".into(), json!(res.rows.len()));
    m.insert("origin".into(), json!(res.input.origin));
    m.insert("sort".into(), json!(res.input.sort.key()));
    m.insert("prefix".into(), json!(res.input.prefix));
    m.insert("decimals".into(), json!(res.input.decimals));
    m.insert("at".into(), json!(res.at));
    m.insert("rows".into(), json!(rows));
    m.insert("byDiameter".into(), json!(by_diameter));
    m.insert("summary".into(), json!(res.summary_line));
    m.insert("tableBounds".into(), json!(res.table_bounds));
    m.insert("bounds".into(), json!([b.min.x, b.min.y, b.max.x, b.max.y]));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    m.insert("removed".into(), json!(removed));
    if let Some((path, bytes)) = csv {
        m.insert("csv".into(), json!(path));
        m.insert("csvBytes".into(), json!(bytes));
    }
    Value::Object(m)
}

// ---------------------------------------------------------------------------------------------
// Command
// ---------------------------------------------------------------------------------------------

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let input = parse_holetable_params(p).map_err(|m| crate::cmd::bad(CMD, m))?;
    let (circles, auto_top_right) = collect_circles(s, &input).map_err(|m| crate::cmd::bad(CMD, m))?;
    let res = compute_holetable(&circles, &input, auto_top_right).map_err(|m| crate::cmd::bad(CMD, m))?;
    let csv_path = csv_param(p).map(str::to_string);
    let mut csv_bytes = 0usize;
    if let Some(path) = &csv_path {
        crate::file_access::check_write(path).map_err(|e| crate::cmd::bad(CMD, e))?;
        let text = holetable_csv(&res.rows, res.input.decimals);
        std::fs::write(path, text.as_bytes()).map_err(|e| crate::cmd::bad(CMD, format!("CSV를 쓰지 못했습니다 ({path}): {e}")))?;
        csv_bytes = text.len();
    }
    let removed = if input.replace_existing {
        let d = s.doc_mut()?;
        remove_holetable_entities(d)
    } else {
        0
    };
    let handles = insert_holetable(s, &res.drawing)?;
    s.echo(format!(
        "원 좌표표: 원 {}개 · 라벨·표 객체 {}개 삽입{}",
        res.rows.len(),
        handles.len(),
        if removed > 0 { format!(" · 이전 표 {removed}개 제거") } else { String::new() }
    ));
    Ok(holetable_json(&res, &handles, removed, csv_path.as_deref().map(|p| (p, csv_bytes))))
}

/// The `KSHOLETABLE` command description.
pub fn specs() -> Vec<crate::cmd::CommandSpec> {
    vec![crate::cmd::CommandSpec::new(CMD, "Hole Coordinate Table", run)
        .alias(&["ksholetbl", "ksht"])
        .params(
            "{origin?: [x, y] (datum for dx, dy; default [0, 0]), sort?: \"x\"|\"y\"|\"diameter\"|\"handle\" (default \"x\" — x ascending, ties by y; diameter ascending then x, y), prefix?: string (default \"H\" → H1, H2, …), at?: [x, y] (table top-left; default: to the right of the selected circles / drawing with a 3·textHeight margin), decimals?: 0..6 (default 2), only_selected?: bool (default false — selected circles first, else every circle in model space; true fails when no circle is selected), handles?: [hex] (only these circles), textHeight?: mm (default 3, 1..20), summary?: bool (default true — diameter count line under the table, e.g. \"지름별 수량: Ø10×4, Ø18×8 · 합계 12개\"), replace_existing?: bool (default false — true removes earlier KSHOLETABLE entities, tagged with the KS_HOLETABLE xdata), csv?: file path (write UTF-8 BOM CSV: 번호,X,Y,Ø; checked with the automation write root)} → {title, count, origin, sort, prefix, decimals, at, rows: [{label, handle, cx, cy, dx, dy, radius, diameter, xText, yText, dText}], byDiameter: [{diameter, count}], summary, tableBounds: [minx, miny, maxx, maxy], bounds: [minx, miny, maxx, maxy], handles, removed, csv?, csvBytes?, message}. Reads Circle entities (selection first, else model space) and draws, on layer KS_HOLETABLE: a label H1, H2, … at the upper-right (45°) of each circle at distance r + 0.8·textHeight with a short leader from the circle edge, and a ruled table with a title band (title shows the datum when origin is not [0, 0]), a header 번호 | X | Y | Ø with right-aligned numbers (HAlign::Right), row height 2.6·textHeight, and the diameter-count summary line. Values are computed without rounding drift (Ø = 2r, dx = cx − ox, dy = cy − oy) and printed with `decimals` places. One undo reverts the whole table",
        )]
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn run_json(s: &mut Session, p: &Value) -> Value {
        s.execute(CMD, p).expect("ksholetable runs")
    }

    fn add_circle(s: &mut Session, x: f64, y: f64, r: f64) -> Handle {
        let r = s.execute("circle", &json!({ "center": [x, y], "radius": r })).expect("circle");
        let h = r["handle"].as_str().unwrap_or("");
        if let Some(h) = Handle::parse_hex(h) {
            return h;
        }
        // Fall back to the last model-space entity.
        s.doc().unwrap().model.iter().last().map(|e| e.handle).expect("circle handle")
    }

    fn labels_of(s: &Session) -> Vec<String> {
        s.doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect()
    }

    fn right_texts(s: &Session) -> Vec<String> {
        s.doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) if t.halign == HAlign::Right => Some(t.value.clone()),
                _ => None,
            })
            .collect()
    }

    fn four_circles() -> Session {
        let mut s = Session::new();
        // (x, y, r): centers chosen so x-sort ties on x exercise the y tie-breaker.
        add_circle(&mut s, 50.0, 30.0, 9.0); // Ø18
        add_circle(&mut s, 10.0, 20.0, 5.0); // Ø10
        add_circle(&mut s, 10.0, 10.0, 5.0); // Ø10, same x as above, lower y
        add_circle(&mut s, 30.0, 40.0, 4.0); // Ø8
        s
    }

    #[test]
    fn command_is_registered_and_classified_as_a_file_command() {
        assert!(crate::find_command(CMD).is_some());
        assert!(crate::file_access::commands::FILES.contains(&CMD), "ksholetable must be on FILES (its CSV path is checked)");
        assert!(crate::cmd::ksai::ALLOWED_COMMANDS.contains(&CMD), "ksai may call ksholetable (csv/path params stay blocked)");
    }

    #[test]
    fn origin_zero_gives_relative_coordinates_and_diameter_from_2r() {
        let mut s = four_circles();
        let r = run_json(&mut s, &json!({ "origin": [0, 0], "sort": "x" }));
        assert_eq!(r["count"], 4);
        let rows = r["rows"].as_array().unwrap();
        // x ascending, ties by y ascending: (10,10), (10,20), (30,40), (50,30)
        assert_eq!(rows[0]["label"], "H1");
        assert_eq!(rows[0]["dx"], 10.0);
        assert_eq!(rows[0]["dy"], 10.0);
        assert_eq!(rows[0]["diameter"], 10.0);
        assert_eq!(rows[1]["dx"], 10.0);
        assert_eq!(rows[1]["dy"], 20.0);
        assert_eq!(rows[2]["dx"], 30.0);
        assert_eq!(rows[2]["dy"], 40.0);
        assert_eq!(rows[2]["diameter"], 8.0);
        assert_eq!(rows[3]["dx"], 50.0);
        assert_eq!(rows[3]["dy"], 30.0);
        assert_eq!(rows[3]["diameter"], 18.0, "Ø = 2·r exactly");
        assert_eq!(rows[3]["xText"], "50.00");
        assert_eq!(rows[3]["yText"], "30.00");
        assert_eq!(rows[3]["dText"], "18.00");
        assert_eq!(r["title"], "원 좌표표");
        assert_eq!(r["origin"], json!([0.0, 0.0]));
        // The circles themselves are untouched; labels H1..H4 and the table are added.
        let d = s.doc().unwrap();
        assert_eq!(d.model.iter().filter(|e| matches!(e.kind, EntityKind::Circle(_))).count(), 4);
        let texts = labels_of(&s);
        for l in ["H1", "H2", "H3", "H4", "원 좌표표", "번호", "X", "Y", "Ø"] {
            assert!(texts.iter().any(|t| t == l), "missing text {l:?} in {texts:?}");
        }
        // Every inserted entity lives on KS_HOLETABLE and carries the xdata tag.
        let inserted: Vec<_> = d.model.iter().filter(|e| e.common.layer == LAYER_HOLETABLE).collect();
        assert!(!inserted.is_empty());
        assert!(inserted.iter().all(|e| is_holetable_entity(e)), "all KS_HOLETABLE entities carry the xdata tag");
        assert_eq!(inserted.len(), r["handles"].as_array().unwrap().len());
    }

    #[test]
    fn non_zero_origin_shifts_dx_dy_and_shows_the_datum_in_the_title() {
        let mut s = four_circles();
        let r = run_json(&mut s, &json!({ "origin": [10, 20], "sort": "x" }));
        let rows = r["rows"].as_array().unwrap();
        // (10,10) -> (0,-10); (10,20) -> (0,0); (30,40) -> (20,20); (50,30) -> (40,10)
        assert_eq!((rows[0]["dx"].as_f64().unwrap(), rows[0]["dy"].as_f64().unwrap()), (0.0, -10.0));
        assert_eq!((rows[1]["dx"].as_f64().unwrap(), rows[1]["dy"].as_f64().unwrap()), (0.0, 0.0));
        assert_eq!((rows[2]["dx"].as_f64().unwrap(), rows[2]["dy"].as_f64().unwrap()), (20.0, 20.0));
        assert_eq!((rows[3]["dx"].as_f64().unwrap(), rows[3]["dy"].as_f64().unwrap()), (40.0, 10.0));
        assert_eq!(rows[2]["cx"], 30.0, "absolute center is still reported");
        assert_eq!(rows[2]["cy"], 40.0);
        assert_eq!(r["title"], "원 좌표표 (기준점 10, 20)");
        assert!(labels_of(&s).iter().any(|t| t == "원 좌표표 (기준점 10, 20)"));
    }

    #[test]
    fn sort_y_diameter_and_handle_orders_are_honoured() {
        let mut s = four_circles();
        let r = run_json(&mut s, &json!({ "sort": "y" }));
        let ys: Vec<f64> = r["rows"].as_array().unwrap().iter().map(|v| v["dy"].as_f64().unwrap()).collect();
        assert_eq!(ys, vec![10.0, 20.0, 30.0, 40.0]);

        let r = run_json(&mut s, &json!({ "sort": "diameter" }));
        let rows = r["rows"].as_array().unwrap();
        let ds: Vec<f64> = rows.iter().map(|v| v["diameter"].as_f64().unwrap()).collect();
        assert_eq!(ds, vec![8.0, 10.0, 10.0, 18.0], "diameter ascending, ties by x then y");
        assert_eq!(rows[0]["dx"], 30.0);
        assert_eq!(rows[1]["dx"], 10.0);
        assert_eq!(rows[1]["dy"], 10.0);
        assert_eq!(rows[2]["dy"], 20.0);
        assert_eq!(rows[3]["dx"], 50.0);

        let r = run_json(&mut s, &json!({ "sort": "handle" }));
        let hs: Vec<u64> = r["rows"].as_array().unwrap().iter().map(|v| Handle::parse_hex(v["handle"].as_str().unwrap()).unwrap().0).collect();
        assert!(hs.windows(2).all(|w| w[0] < w[1]), "handle ascending: {hs:?}");
    }

    #[test]
    fn diameter_summary_line_counts_and_formats_by_diameter() {
        let mut s = four_circles();
        let r = run_json(&mut s, &json!({ "sort": "x" }));
        assert_eq!(r["byDiameter"], json!([{ "diameter": 8.0, "count": 1 }, { "diameter": 10.0, "count": 2 }, { "diameter": 18.0, "count": 1 }]));
        let expected = "지름별 수량: Ø8×1, Ø10×2, Ø18×1 · 합계 4개";
        assert_eq!(r["summary"], expected);
        assert!(labels_of(&s).iter().any(|t| t == expected), "summary line drawn below the table");
        // summary: false leaves the line out.
        let mut s = four_circles();
        let r = run_json(&mut s, &json!({ "summary": false }));
        assert_eq!(r["summary"], "");
        assert!(!labels_of(&s).iter().any(|t| t.contains("지름별 수량")));
    }

    #[test]
    fn labels_are_placed_at_the_upper_right_of_each_circle_matching_the_table_numbers() {
        let mut s = Session::new();
        let h_a = add_circle(&mut s, 20.0, 20.0, 10.0);
        let h_b = add_circle(&mut s, 60.0, 20.0, 5.0);
        let r = run_json(&mut s, &json!({ "at": [100, 100], "textHeight": 4.0, "prefix": "P" }));
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows[0]["label"], "P1");
        assert_eq!(rows[0]["handle"], h_a.hex());
        assert_eq!(rows[1]["label"], "P2");
        assert_eq!(rows[1]["handle"], h_b.hex());
        let d = s.doc().unwrap();
        let th = 4.0;
        let dir = std::f64::consts::FRAC_1_SQRT_2;
        let texts_of = |value: &str| -> Vec<cadcraft_doc::Text> {
            d.model
                .iter()
                .filter_map(|e| match &e.kind {
                    EntityKind::Text(t) if t.value == value => Some(t.clone()),
                    _ => None,
                })
                .collect()
        };
        // P1 belongs to the Ø20 circle at (20, 20): anchor = center + dir·(r + 0.8·th) on both axes.
        // (The table's 번호 column also holds the text "P1"; the circle label is the one at the anchor.)
        let anchor1 = 20.0 + dir * (10.0 + 0.8 * th);
        let p1 = texts_of("P1")
            .into_iter()
            .find(|t| (t.insert.x - (anchor1 + 0.3 * th)).abs() < 1e-6 && (t.insert.y - anchor1).abs() < 1e-6)
            .unwrap_or_else(|| panic!("P1 circle label at ({}, {}) not found: {:?}", anchor1 + 0.3 * th, anchor1, texts_of("P1")));
        assert!((p1.insert.x - (anchor1 + 0.3 * th)).abs() < 1e-6, "{:?}", p1.insert);
        assert!((p1.insert.y - anchor1).abs() < 1e-6, "{:?}", p1.insert);
        let anchor2 = 20.0 + dir * (5.0 + 0.8 * th);
        let p2 = texts_of("P2")
            .into_iter()
            .find(|t| (t.insert.x - (60.0 + dir * (5.0 + 0.8 * th) + 0.3 * th)).abs() < 1e-6 && (t.insert.y - anchor2).abs() < 1e-6)
            .unwrap_or_else(|| panic!("P2 circle label not found: {:?}", texts_of("P2")));
        assert!((p2.insert.x - (60.0 + dir * 5.0 + dir * 0.8 * th + 0.3 * th)).abs() < 1e-6, "{:?}", p2.insert);
        assert!((p2.insert.y - anchor2).abs() < 1e-6, "{:?}", p2.insert);
        // A short leader joins the circle edge to the label anchor.
        let edge1 = 20.0 + dir * 10.0;
        let has_leader = d.model.iter().any(|e| match &e.kind {
            EntityKind::LwPolyline(pl) if pl.vertices.len() == 2 => {
                let a = pl.vertices[0].p;
                let b = pl.vertices[1].p;
                ((a.x - edge1).abs() < 1e-6 && (a.y - edge1).abs() < 1e-6 && (b.x - anchor1).abs() < 1e-6 && (b.y - anchor1).abs() < 1e-6)
                    || ((b.x - edge1).abs() < 1e-6 && (b.y - edge1).abs() < 1e-6 && (a.x - anchor1).abs() < 1e-6 && (a.y - anchor1).abs() < 1e-6)
            }
            _ => false,
        });
        assert!(has_leader, "leader line from the circle edge to the P1 anchor");
        assert_eq!(r["at"], json!([100.0, 100.0]));
    }

    #[test]
    fn numbers_are_right_aligned_and_rows_use_generous_height_and_title_band() {
        let mut s = Session::new();
        add_circle(&mut s, 12.345, 67.891, 4.0);
        let r = run_json(&mut s, &json!({ "at": [0, 0], "textHeight": 3.0, "decimals": 1 }));
        // 3.0 text height → row height 2.6·th = 7.8, title band 2.8·th = 8.4.
        let d = s.doc().unwrap();
        let right = right_texts(&s);
        for v in ["X", "Y", "Ø", "12.3", "67.9", "8.0"] {
            assert!(right.iter().any(|t| t == v), "right-aligned {v:?} missing in {right:?}");
        }
        assert!(!right.iter().any(|t| t == "번호" || t == "H1"), "번호 column stays left-aligned");
        // The X value sits on the header/row baseline inside a 7.8 mm row below the title band.
        let x_text = d
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Text(t) if t.value == "12.3" => Some(t.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(x_text.halign, HAlign::Right);
        // Header baseline: top(0) − title_band(8.4) − row_h(7.8) + (7.8 − 3.0)/2 = −13.8
        let header = d
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Text(t) if t.value == "X" => Some(t.clone()),
                _ => None,
            })
            .unwrap();
        assert!((header.insert.y - (-13.8)).abs() < 1e-6, "header baseline {:?}", header.insert);
        // Row 1 baseline is one 7.8 mm row lower.
        assert!((x_text.insert.y - (-21.6)).abs() < 1e-6, "row baseline {:?}", x_text.insert);
        let tb = r["tableBounds"].as_array().unwrap();
        let (minx, miny, maxx, maxy) = (tb[0].as_f64().unwrap(), tb[1].as_f64().unwrap(), tb[2].as_f64().unwrap(), tb[3].as_f64().unwrap());
        assert_eq!((minx, maxy), (0.0, 0.0));
        assert!(maxx > 0.0);
        // title band (8.4) + header (7.8) + 1 row (7.8) = 24.0 → bottom −24.0
        assert!((miny - (-24.0)).abs() < 1e-6, "table bottom {miny}");
    }

    #[test]
    fn decimal_places_format_without_negative_zero_and_trim_summary() {
        assert_eq!(fmt_fixed(-0.004, 2), "0.00");
        assert_eq!(fmt_fixed(18.0, 2), "18.00");
        assert_eq!(fmt_fixed(12.345, 2), "12.35");
        assert_eq!(fmt_fixed(18.0, 0), "18");
        assert_eq!(fmt_trim(18.0, 2), "18");
        assert_eq!(fmt_trim(18.5, 2), "18.5");
        assert_eq!(fmt_trim(-0.004, 2), "0");
        let mut s = Session::new();
        add_circle(&mut s, 0.004, -0.004, 4.0);
        let r = run_json(&mut s, &json!({ "decimals": 2 }));
        assert_eq!(r["rows"][0]["xText"], "0.00", "no -0.00 in the table");
        assert_eq!(r["rows"][0]["yText"], "0.00");
        assert_eq!(r["rows"][0]["diameter"], 8.0);
        assert_eq!(r["decimals"], 2);
        // Bad decimals are refused before anything is drawn.
        let mut s2 = four_circles();
        let before = s2.doc().unwrap().model.iter().count();
        assert!(s2.execute(CMD, &json!({ "decimals": 7 })).is_err());
        assert!(s2.execute(CMD, &json!({ "textHeight": 0.5 })).is_err());
        assert!(s2.execute(CMD, &json!({ "sort": "z" })).is_err());
        assert!(s2.execute(CMD, &json!({ "prefix": "" })).is_err());
        assert_eq!(s2.doc().unwrap().model.iter().count(), before, "failed calls draw nothing");
    }

    #[test]
    fn selected_circles_come_first_and_only_selected_requires_a_circle() {
        let mut s = four_circles();
        let d = s.doc().unwrap();
        let hs: Vec<Handle> = d.model.iter().filter(|e| matches!(e.kind, EntityKind::Circle(_))).map(|e| e.handle).collect();
        // Select the 3rd and 4th circles only.
        s.set_selection(vec![hs[2], hs[3]]);
        let r = run_json(&mut s, &json!({ "origin": [0, 0] }));
        assert_eq!(r["count"], 2, "selected circles are used, not the whole model");
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows[0]["handle"], hs[2].hex());
        assert_eq!(rows[1]["handle"], hs[3].hex());

        // A selection without circles falls back to the whole model unless only_selected is true.
        let line = s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
        let lh = Handle::parse_hex(line["handles"][0].as_str().unwrap()).unwrap();
        s.set_selection(vec![lh]);
        let r = run_json(&mut s, &json!({}));
        assert_eq!(r["count"], 4);
        let e = s.execute(CMD, &json!({ "only_selected": true })).unwrap_err().to_string();
        assert!(e.contains("only_selected"), "{e}");

        // Explicit handles pick circles; non-circle handles are ignored.
        let r = run_json(&mut s, &json!({ "handles": [hs[0].hex(), lh.hex()], "replace_existing": true }));
        assert_eq!(r["count"], 1);
        assert!(r["removed"].as_u64().unwrap() > 0, "the earlier table was replaced");
    }

    #[test]
    fn auto_placement_puts_the_table_to_the_right_of_the_circles_and_drawing() {
        let mut s = Session::new();
        add_circle(&mut s, 100.0, 50.0, 10.0); // right edge 110, top 60
        let r = run_json(&mut s, &json!({ "textHeight": 3.0 }));
        let at = r["at"].as_array().unwrap();
        assert_eq!(at[0].as_f64().unwrap(), 110.0 + 3.0 * 3.0, "3·th margin right of the circles");
        assert_eq!(at[1].as_f64().unwrap(), 60.0, "aligned with the top of the circles");

        // With other geometry in model space the whole drawing's extents set the right edge.
        let mut s = Session::new();
        add_circle(&mut s, 100.0, 50.0, 10.0);
        s.execute("line", &json!({ "points": [[0, 0], [400, 0]] })).unwrap();
        let r = run_json(&mut s, &json!({ "textHeight": 3.0 }));
        let at = r["at"].as_array().unwrap();
        assert!(at[0].as_f64().unwrap() >= 400.0 + 9.0 - 1e-6, "right of the whole drawing: {:?}", at);
    }

    #[test]
    fn replace_existing_removes_only_previous_holetable_entities() {
        let mut s = four_circles();
        let first = run_json(&mut s, &json!({}));
        let n_first = first["handles"].as_array().unwrap().len();
        assert!(n_first > 0);
        let count_all = s.doc().unwrap().model.iter().count();
        assert_eq!(count_all, 4 + n_first);

        let second = run_json(&mut s, &json!({ "replace_existing": true }));
        assert_eq!(second["removed"], n_first);
        assert_eq!(s.doc().unwrap().model.iter().count(), 4 + second["handles"].as_array().unwrap().len(), "old table gone, circles kept");

        // Without replace_existing the second table is added beside the first.
        let third = run_json(&mut s, &json!({}));
        assert_eq!(third["removed"], 0);
        assert_eq!(
            s.doc().unwrap().model.iter().filter(|e| is_holetable_entity(e)).count(),
            second["handles"].as_array().unwrap().len() + third["handles"].as_array().unwrap().len()
        );
        // One undo takes the whole table back.
        let before_undo = s.doc().unwrap().model.iter().count();
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(
            s.doc().unwrap().model.iter().count(),
            before_undo - third["handles"].as_array().unwrap().len(),
            "single undo reverts the whole command"
        );
    }

    #[test]
    fn csv_lists_number_x_y_diameter_and_respects_the_write_root() {
        let mut s = four_circles();
        let base = std::env::temp_dir().join(format!(
            "cc-holetable-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let out = base.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let roots = crate::file_access::AutomationRoots::new(None, Some(&out)).unwrap();
        let outside = base.join("outside.csv");
        crate::file_access::confine(roots.as_ref(), || {
            let e = s.execute(CMD, &json!({ "csv": outside.to_string_lossy() })).unwrap_err().to_string();
            assert!(e.contains("automation path rejected"), "{e}");
        });
        assert!(!outside.exists(), "no CSV outside the write root");
        assert_eq!(s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Circle(_))).count(), 4, "nothing drawn on the refused call");

        let inside = out.join("holes.csv");
        let r = crate::file_access::confine(roots.as_ref(), || run_json(&mut s, &json!({ "csv": inside.to_string_lossy(), "origin": [10, 20] })));
        assert_eq!(r["csv"], inside.to_string_lossy().as_ref());
        assert!(inside.exists());
        let text = std::fs::read_to_string(&inside).unwrap();
        assert!(text.starts_with('\u{FEFF}'), "UTF-8 BOM for Excel");
        let lines: Vec<&str> = text.trim_start_matches('\u{FEFF}').lines().map(|l| l.trim_end_matches('\r')).collect();
        assert_eq!(lines[0], "번호,X,Y,Ø");
        assert_eq!(lines.len(), 5);
        // Sorted by x: (10,10)->(0,-10); (10,20)->(0,0); (30,40)->(20,20); (50,30)->(40,10)
        assert_eq!(lines[1], "H1,0.00,-10.00,10.00");
        assert_eq!(lines[3], "H3,20.00,20.00,8.00");
        assert_eq!(lines[4], "H4,40.00,10.00,18.00");
        assert_eq!(r["csvBytes"], text.len());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_circles_gives_a_clear_error_and_empty_call_refuses() {
        let mut s = Session::new();
        s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
        let e = s.execute(CMD, &json!({})).unwrap_err().to_string();
        assert!(e.contains("원(Circle)"), "{e}");
        assert_eq!(s.doc().unwrap().model.iter().count(), 1, "nothing was drawn");
    }
}
