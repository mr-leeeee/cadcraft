//! KS 홀·탭 (3차 패치): M 미터나사 탭, PT/PF 관용나사 탭, 렌치볼트 카운터보어, 접시 카운터싱크,
//! 관통홀, 장공(Slot).
//!
//! 내장 데이터 `data/holes.tsv` (75행, `include_str!`, 런타임 네트워크 없음 — 출처는 `data/README.md`):
//! - `mtap` — M3~M36 미터 보통나사 탭 기초홀 (KS B 0201 / ISO 965 6H, 절삭탭, 드릴 = d − P).
//! - `pipetap` — PT(테이퍼)·PF(평행) 관용나사 1/8~2인치 탭 기초홀 (KS B 0222).
//! - `clearance` — 볼트 관통홀 정밀·보통·거친 (ISO 273).
//! - `cbore` — 렌치볼트(ISO 4762) 카운터보어 관용 치수 (JIS B 1176 발췌).
//! - `csink` — 접시머리볼트(ISO 10642) 90° 카운터싱크.
//! - `slot` — 구조용 볼트 장공 짧은/긴 (EN 1090-2 표 11 / AISC 360 표 J3.3M).

use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::{DrawOptions, KsCheck, KsDrawing, Verdict, draw_options_params, fmt, fopt, opt_f, show, str_param};

/// 홀·탭 데이터 TSV (75행).
pub const HOLES_TSV: &str = include_str!("data/holes.tsv");

/// 홀·탭 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HoleKind {
    /// M 미터나사 탭.
    MTap,
    /// PT/PF 관용나사 탭.
    PipeTap,
    /// 렌치볼트 카운터보어.
    Counterbore,
    /// 접시머리 카운터싱크 (90°).
    Countersink,
    /// 관통홀 (ISO 273).
    Through,
    /// 장공 (Slot).
    Slot,
}

impl HoleKind {
    /// Every kind, in dialog order.
    pub const ALL: [HoleKind; 6] =
        [HoleKind::MTap, HoleKind::PipeTap, HoleKind::Counterbore, HoleKind::Countersink, HoleKind::Through, HoleKind::Slot];

    /// JSON `kind` key.
    pub fn key(self) -> &'static str {
        match self {
            HoleKind::MTap => "mtap",
            HoleKind::PipeTap => "pipetap",
            HoleKind::Counterbore => "cbore",
            HoleKind::Countersink => "csink",
            HoleKind::Through => "through",
            HoleKind::Slot => "slot",
        }
    }

    /// Data `kind` key (the same except `pipetap`).
    fn data_kind(self) -> &'static str {
        match self {
            HoleKind::MTap => "mtap",
            HoleKind::PipeTap => "pipetap",
            HoleKind::Counterbore => "cbore",
            HoleKind::Countersink => "csink",
            HoleKind::Through => "clearance",
            HoleKind::Slot => "slot",
        }
    }

    /// Parse a kind key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace(['-', ' ', '_', '\''], "");
        Some(match k.as_str() {
            "mtap" | "tap" | "m탭" | "탭" | "미터탭" | "미터나사탭" => HoleKind::MTap,
            "pipetap" | "pt" | "pf" | "pttap" | "pftap" | "pt/pf" | "ptpf" | "관용나사" | "관용나사탭" | "pt탭" | "pf탭" => {
                HoleKind::PipeTap
            }
            "cbore" | "counterbore" | "c'bore" | "cardbore" | "카운터보어" | "자리파기" => HoleKind::Counterbore,
            "csink" | "countersink" | "c'sink" | "카운터싱크" => HoleKind::Countersink,
            "through" | "clearance" | "throughhole" | "hole" | "관통홀" | "통과홀" | "볼트구멍" => HoleKind::Through,
            "slot" | "slothole" | "장공" | "장홀" | "슬롯" => HoleKind::Slot,
            _ => return None,
        })
    }

    /// Korean dialog label.
    pub fn label(self) -> &'static str {
        match self {
            HoleKind::MTap => "M탭",
            HoleKind::PipeTap => "PT/PF탭",
            HoleKind::Counterbore => "C'Bore (카운터보어)",
            HoleKind::Countersink => "C'Sink (카운터싱크)",
            HoleKind::Through => "관통홀",
            HoleKind::Slot => "장공 (Slot)",
        }
    }

    /// Standard name cited in the title and the `KS_STD` attribute.
    pub fn standard(self) -> &'static str {
        match self {
            HoleKind::MTap => "KS B 0201",
            HoleKind::PipeTap => "KS B 0222",
            HoleKind::Counterbore => "JIS B 1176 참고",
            HoleKind::Countersink => "ISO 10642",
            HoleKind::Through => "ISO 273",
            HoleKind::Slot => "EN 1090-2",
        }
    }
}

/// 관용나사 계열: 테이퍼 PT 또는 평행 PF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipeThread {
    /// 관용 테이퍼 나사 (PT / Rc).
    Pt,
    /// 관용 평행 나사 (PF / G).
    Pf,
}

impl PipeThread {
    /// Both threads, in dialog order.
    pub const ALL: [PipeThread; 2] = [PipeThread::Pt, PipeThread::Pf];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            PipeThread::Pt => "pt",
            PipeThread::Pf => "pf",
        }
    }

    /// Parse a key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t', '/'], "");
        Some(match k.as_str() {
            "pt" | "rc" | "r" | "taper" | "테이퍼" => PipeThread::Pt,
            "pf" | "g" | "rp" | "parallel" | "평행" => PipeThread::Pf,
            _ => return None,
        })
    }

    /// Label.
    pub fn label(self) -> &'static str {
        match self {
            PipeThread::Pt => "PT (테이퍼)",
            PipeThread::Pf => "PF (평행)",
        }
    }
}

/// 관통홀 등급 (ISO 273).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HoleFit {
    /// 정밀 (fine).
    Fine,
    /// 보통 (medium).
    Medium,
    /// 거친 (coarse).
    Coarse,
}

impl HoleFit {
    /// All fits, in dialog order.
    pub const ALL: [HoleFit; 3] = [HoleFit::Fine, HoleFit::Medium, HoleFit::Coarse];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            HoleFit::Fine => "fine",
            HoleFit::Medium => "medium",
            HoleFit::Coarse => "coarse",
        }
    }

    /// Parse a key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase();
        Some(match k.as_str() {
            "fine" | "정밀" | "f" => HoleFit::Fine,
            "medium" | "mid" | "보통" | "중급" | "m" => HoleFit::Medium,
            "coarse" | "거친" | "거친급" | "c" => HoleFit::Coarse,
            _ => return None,
        })
    }

    /// Label.
    pub fn label(self) -> &'static str {
        match self {
            HoleFit::Fine => "정밀",
            HoleFit::Medium => "보통",
            HoleFit::Coarse => "거친",
        }
    }
}

/// 장공 길이 계열.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlotLength {
    /// 짧은 장공 (short slot).
    Short,
    /// 긴 장공 (long slot).
    Long,
}

impl SlotLength {
    /// Both lengths.
    pub const ALL: [SlotLength; 2] = [SlotLength::Short, SlotLength::Long];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            SlotLength::Short => "short",
            SlotLength::Long => "long",
        }
    }

    /// Parse a key.
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase();
        Some(match k.as_str() {
            "short" | "짧은" | "짧은장공" | "s" => SlotLength::Short,
            "long" | "긴" | "긴장공" | "l" => SlotLength::Long,
            _ => return None,
        })
    }

    /// Label.
    pub fn label(self) -> &'static str {
        match self {
            SlotLength::Short => "짧은 장공",
            SlotLength::Long => "긴 장공",
        }
    }
}

/// View of a hole drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HoleView {
    /// 평면 (looking at the surface).
    Plan,
    /// 단면 (cut through the plate thickness).
    Section,
    /// 평면 + 단면.
    Both,
}

impl HoleView {
    /// Every view, in dialog order.
    pub const ALL: [HoleView; 3] = [HoleView::Plan, HoleView::Section, HoleView::Both];

    /// JSON key.
    pub fn key(self) -> &'static str {
        match self {
            HoleView::Plan => "plan",
            HoleView::Section => "section",
            HoleView::Both => "both",
        }
    }

    /// Parse a key (Korean aliases accepted).
    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim().to_ascii_lowercase().replace([' ', '\t'], "");
        Some(match k.as_str() {
            "plan" | "top" | "평면" | "정면" => HoleView::Plan,
            "section" | "cut" | "단면" => HoleView::Section,
            "both" | "plan+section" | "평면+단면" | "단면+평면" => HoleView::Both,
            _ => return None,
        })
    }

    /// Label.
    pub fn label(self) -> &'static str {
        match self {
            HoleView::Plan => "평면",
            HoleView::Section => "단면",
            HoleView::Both => "평면+단면",
        }
    }
}

/// One row of `holes.tsv`.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleRow {
    /// Data kind key (`mtap`, `pipetap`, `clearance`, `cbore`, `csink`, `slot`).
    pub kind: &'static str,
    /// Call size: `M10`, `1/8`, `M12` …
    pub size: String,
    /// Nominal diameter (mm) — or the bolt diameter for clearance/slot rows.
    pub d: f64,
    /// Pitch (mm) for thread rows; 0 otherwise.
    pub p: f64,
    /// Main size: tap drill (mtap / PT), clearance medium (clearance / cbore / csink).
    pub drill: f64,
    /// Secondary: PF drill (pipetap), fine hole (clearance), counterbore/sink diameter (cbore/csink), slot width (slot).
    pub a: f64,
    /// Counterbore / countersink depth (cbore/csink), short slot length (slot).
    pub b: f64,
    /// Coarse hole (clearance), sink angle (csink), long slot length (slot).
    pub c: f64,
}

fn parse_holes() -> Vec<HoleRow> {
    HOLES_TSV
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 8 {
                return None;
            }
            let kind: &'static str = match c[0] {
                "mtap" => "mtap",
                "pipetap" => "pipetap",
                "clearance" => "clearance",
                "cbore" => "cbore",
                "csink" => "csink",
                "slot" => "slot",
                _ => return None,
            };
            Some(HoleRow {
                kind,
                size: c[1].trim().to_string(),
                d: opt_f(c[2])?,
                p: opt_f(c[3]).unwrap_or(0.0),
                drill: opt_f(c[4]).unwrap_or(0.0),
                a: opt_f(c[5]).unwrap_or(0.0),
                b: opt_f(c[6]).unwrap_or(0.0),
                c: opt_f(c[7]).unwrap_or(0.0),
            })
        })
        .collect()
}

/// All embedded hole rows (75), parsed once.
pub fn hole_rows() -> &'static [HoleRow] {
    static LIST: OnceLock<Vec<HoleRow>> = OnceLock::new();
    LIST.get_or_init(parse_holes)
}

/// Normalise a hole call size: `m10` → `M10`; pipe sizes `1 1/4`, `1-1/4"`, `PT1/8` → `1-1/4`, `1/8`.
pub fn normalize_hole_size(kind: HoleKind, s: &str) -> String {
    let t = s.trim();
    if kind == HoleKind::PipeTap {
        let t2 = t.to_ascii_uppercase().replace(['\u{2033}', '"', '′'], "");
        let mut x = t2.trim();
        for pre in ["PT", "PF", "PS", "RC", "RP", "G", "R"] {
            if let Some(rest) = x.strip_prefix(pre) {
                let rest = rest.trim_start();
                if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    x = rest;
                    break;
                }
            }
        }
        let x = x.trim();
        // Table sizes look like `1/8` and `1-1/4`; accept `1 1/4` and `1 1/4"` as the mixed size.
        return match x.split_once(char::is_whitespace) {
            Some((a, b)) => format!("{}-{}", a.trim(), b.trim()),
            None => x.to_string(),
        };
    }
    let up = t.to_ascii_uppercase().replace([' ', '\t'], "");
    let up = up.strip_prefix("Ø").or_else(|| up.strip_prefix('D')).unwrap_or(&up);
    if up.starts_with('M') { up.to_string() } else { format!("M{up}") }
}

/// Sizes offered for one hole kind, in table order.
pub fn hole_sizes(kind: HoleKind) -> Vec<&'static str> {
    hole_rows().iter().filter(|r| r.kind == kind.data_kind()).map(|r| r.size.as_str()).collect()
}

/// Look up a hole row.
pub fn find_hole(kind: HoleKind, size: &str) -> Option<&'static HoleRow> {
    let size = normalize_hole_size(kind, size);
    hole_rows().iter().find(|r| r.kind == kind.data_kind() && r.size == size)
}

/// Default depth (mm) of a blind tapped hole: 2d for M tap, 1.5× major for pipe tap.
pub fn default_tap_depth(kind: HoleKind, d: f64) -> f64 {
    match kind {
        HoleKind::MTap => 2.0 * d,
        HoleKind::PipeTap => (1.5 * d * 10.0).round() / 10.0,
        _ => 0.0,
    }
}

/// Default plate thickness (mm) of a hole drawing: 10 mm (3×diameter for large sizes).
pub fn default_hole_thickness(d: f64) -> f64 {
    (3.0 * d).clamp(6.0, 80.0)
}

// ---------------------------------------------------------------------------------------------
// Inputs, results
// ---------------------------------------------------------------------------------------------

/// Input of a hole/tap drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleInput {
    /// Kind.
    pub kind: HoleKind,
    /// Pipe thread series (only for [`HoleKind::PipeTap`]).
    pub thread: PipeThread,
    /// Call size (`M10`, `1/8`, …).
    pub size: String,
    /// View (default plan).
    pub view: HoleView,
    /// Plate thickness (mm) for the section view.
    pub thickness: f64,
    /// Tapped / blind depth (mm) for taps (≤ thickness; equal means through).
    pub depth: f64,
    /// Fit for through holes (ISO 273).
    pub fit: HoleFit,
    /// Slot length series.
    pub slot_len: SlotLength,
    /// Annotation layers.
    pub options: DrawOptions,
    /// Rotation about the insertion point, degrees CCW.
    pub rotation_deg: f64,
}

/// Complete result of one hole drawing.
#[derive(Clone, Debug)]
pub struct HoleResult {
    /// Input (with defaults filled in).
    pub input: HoleInput,
    /// Resolved row.
    pub row: HoleRow,
    /// Title line.
    pub title: String,
    /// Sub line.
    pub subtitle: String,
    /// Finished hole diameter (drill / clearance / width) — drawn as the hole outline.
    pub hole_d: f64,
    /// Thread major diameter (taps) — drawn as the thin 3/4 circle.
    pub major_d: f64,
    /// Counterbore / countersink surface diameter (0 for others).
    pub top_d: f64,
    /// Counterbore / countersink depth (0 for others).
    pub top_depth: f64,
    /// Slot overall length (0 for others).
    pub slot_len_mm: f64,
    /// Effective tapped depth (mm), 0 for through-only kinds.
    pub depth: f64,
    /// Verdict.
    pub verdict: Verdict,
    /// Checks.
    pub checks: Vec<KsCheck>,
    /// Summary lines.
    pub summary: Vec<String>,
    /// 1:1 drawing.
    pub drawing: KsDrawing,
}

/// Compute a hole/tap drawing and its geometry.
pub fn compute_hole(inp: &HoleInput) -> std::result::Result<HoleResult, String> {
    if !inp.rotation_deg.is_finite() {
        return Err(format!("회전 각도 rotation은(는) 유한한 숫자여야 합니다 (입력: {})", show(inp.rotation_deg)));
    }
    let row = find_hole(inp.kind, &inp.size)
        .ok_or_else(|| {
            let sizes = hole_sizes(inp.kind);
            let range = match (sizes.first(), sizes.last()) {
                (Some(a), Some(b)) if a == b => (*a).to_string(),
                (Some(a), Some(b)) => format!("{a}~{b}"),
                _ => "없음".to_string(),
            };
            format!("`{}`은(는) {} 데이터에 없습니다 (지원 호칭: {range}, {}종)", inp.size.trim(), inp.kind.label(), sizes.len())
        })?
        .clone();
    let t = inp.thickness;
    if !t.is_finite() || t <= 0.0 || t > 500.0 {
        return Err(format!("판 두께 thickness은(는) 0보다 크고 500 mm 이하여야 합니다 (입력: {})", show(t)));
    }
    let mut hole_d = row.drill;
    let mut major_d = 0.0;
    let mut top_d = 0.0;
    let mut top_depth = 0.0;
    let mut slot_len_mm = 0.0;
    let mut depth = 0.0;
    let title;
    let subtitle;
    let summary;
    let mut checks = Vec::new();
    match inp.kind {
        HoleKind::MTap => {
            major_d = row.d;
            let d = inp.depth;
            if !d.is_finite() || d <= 0.0 || d > t + 1e-9 {
                return Err(format!(
                    "탭 깊이 depth은(는) 0보다 크고 판 두께({}) 이하여야 합니다 (입력: {}); 관통 탭이면 깊이를 판 두께와 같게 두세요",
                    fmt(t),
                    show(d)
                ));
            }
            depth = d;
            title = format!("{}×{} 탭 · {} · 탭 드릴 Ø{}", row.size, fmt(row.p), inp.kind.standard(), fmt(hole_d));
            subtitle = format!("d={} P={} · 탭 드릴 Ø{} (= d−P) · 판 두께 {} · 탭 깊이 {}", fmt(row.d), fmt(row.p), fmt(hole_d), fmt(t), fmt(depth));
            summary = vec![
                format!("M 미터나사 탭 (KS B 0201 / ISO 965 6H, 절삭탭) · {}", row.size),
                format!("d {} · P {} · 탭 드릴 Ø{} · 6H 안지름 허용", fmt(row.d), fmt(row.p), fmt(hole_d)),
                format!("판 두께 {} mm · 탭 깊이 {} mm{}", fmt(t), fmt(depth), if (depth - t).abs() < 1e-9 { " (관통)" } else { "" }),
            ];
            checks.push(KsCheck {
                id: "drill",
                label: "탭 드릴",
                verdict: Verdict::Ok,
                message: format!("탭 드릴 Ø{} = d({}) − P({}) → {} mm", fmt(hole_d), fmt(row.d), fmt(row.p), fmt(row.d - row.p)),
            });
        }
        HoleKind::PipeTap => {
            major_d = row.d;
            hole_d = if inp.thread == PipeThread::Pt { row.drill } else { row.a };
            let d = if inp.depth > 0.0 { inp.depth } else { default_tap_depth(inp.kind, row.d) };
            if !d.is_finite() || d <= 0.0 || d > t + 1e-9 {
                return Err(format!("탭 깊이 depth은(는) 0보다 크고 판 두께({}) 이하여야 합니다 (입력: {})", fmt(t), show(d)));
            }
            depth = d;
            title = format!("{} {} 탭 · {} · 탭 드릴 Ø{}", inp.thread.key().to_ascii_uppercase(), row.size, inp.kind.standard(), fmt(hole_d));
            subtitle = format!(
                "{} · 기준 외경 {} · P {} · PT 드릴 Ø{} · PF 드릴 Ø{} · 판 두께 {} · 탭 깊이 {}",
                inp.thread.label(),
                fmt(row.d),
                fmt(row.p),
                fmt(row.drill),
                fmt(row.a),
                fmt(t),
                fmt(depth)
            );
            summary = vec![
                format!("관용나사 탭 (KS B 0222 / JIS B 0203) · {} {}", inp.thread.label(), row.size),
                format!("기준 외경 {} · P {} · PT 드릴 Ø{} · PF 드릴 Ø{}", fmt(row.d), fmt(row.p), fmt(row.drill), fmt(row.a)),
                format!("판 두께 {} mm · 탭 깊이 {} mm", fmt(t), fmt(depth)),
            ];
            checks.push(KsCheck {
                id: "drill",
                label: "탭 드릴",
                verdict: Verdict::Ok,
                message: format!("{} {} 드릴 Ø{} (제조사·규격판에 따라 ±0.2 mm 차이 있음)", inp.thread.label(), row.size, fmt(hole_d)),
            });
        }
        HoleKind::Counterbore => {
            top_d = row.a;
            top_depth = row.b;
            if top_depth > t {
                return Err(format!("카운터보어 깊이({})가 판 두께({})보다 깊습니다", fmt(top_depth), fmt(t)));
            }
            title = format!("{} 렌치볼트 C'Bore · ⌴Ø{} ↧{} · 관통 Ø{}", row.size, fmt(top_d), fmt(top_depth), fmt(hole_d));
            subtitle = format!(
                "ISO 4762 렌치볼트 자리 · 카운터보어 Ø{} 깊이 {} · 관통홀 Ø{} (ISO 273 보통) · 판 두께 {}",
                fmt(top_d),
                fmt(top_depth),
                fmt(hole_d),
                fmt(t)
            );
            summary = vec![
                format!("렌치볼트 카운터보어 관용 치수 (JIS B 1176 발췌, KS B 1176 / ISO 4762 머리) · {}", row.size),
                format!("관통홀 Ø{} (ISO 273 보통) · 카운터보어 Ø{} 깊이 {}", fmt(hole_d), fmt(top_d), fmt(top_depth)),
                format!("판 두께 {} mm (깊이보다 두꺼워야 함) · DIN 974-1 은 지름이 0.5~1 mm 더 큼", fmt(t)),
            ];
            checks.push(KsCheck {
                id: "cbore",
                label: "카운터보어",
                verdict: Verdict::Ok,
                message: format!("⌴Ø{} ↧{} · 통과 Ø{} · 판 두께 {} mm", fmt(top_d), fmt(top_depth), fmt(hole_d), fmt(t)),
            });
        }
        HoleKind::Countersink => {
            top_d = row.a;
            top_depth = row.b;
            if top_depth > t {
                return Err(format!("카운터싱크 깊이({})가 판 두께({})보다 깊습니다", fmt(top_depth), fmt(t)));
            }
            title = format!("{} 접시 C'Sink · ⌵Ø{} × 90° · 관통 Ø{}", row.size, fmt(top_d), fmt(hole_d));
            subtitle =
                format!("ISO 10642 접시머리볼트용 90° · 싱크 Ø{} 깊이 {} · 관통홀 Ø{} · 판 두께 {}", fmt(top_d), fmt(top_depth), fmt(hole_d), fmt(t));
            summary = vec![
                format!("접시머리 카운터싱크 90° (ISO 10642 이론 머리 지름) · {}", row.size),
                format!("관통홀 Ø{} · 싱크 Ø{} (90°) · 깊이 {}", fmt(hole_d), fmt(top_d), fmt(top_depth)),
                format!("판 두께 {} mm (싱크 깊이보다 두꺼워야 함) · 82° 인치 볼트와 혼용 금지", fmt(t)),
            ];
            checks.push(KsCheck {
                id: "csink",
                label: "카운터싱크",
                verdict: Verdict::Ok,
                message: format!("⌵Ø{} × 90° ↧{} · 통과 Ø{} (ISO 273 보통)", fmt(top_d), fmt(top_depth), fmt(hole_d)),
            });
        }
        HoleKind::Through => {
            hole_d = match inp.fit {
                HoleFit::Fine => row.a,
                HoleFit::Medium => row.drill,
                HoleFit::Coarse => row.c,
            };
            title = format!("{} 관통홀 ({}) · Ø{}", row.size, inp.fit.label(), fmt(hole_d));
            subtitle = format!(
                "ISO 273 {} 급 · 정밀 Ø{} · 보통 Ø{} · 거친 Ø{} · 판 두께 {}",
                inp.fit.label(),
                fmt(row.a),
                fmt(row.drill),
                fmt(row.c),
                fmt(t)
            );
            summary = vec![
                format!("볼트 관통홀 ISO 273 · {} · {} 급", row.size, inp.fit.label()),
                format!("정밀 Ø{} · 보통 Ø{} · 거친 Ø{}", fmt(row.a), fmt(row.drill), fmt(row.c)),
                format!("판 두께 {} mm", fmt(t)),
            ];
            checks.push(KsCheck {
                id: "clearance",
                label: "관통홀",
                verdict: Verdict::Ok,
                message: format!("{} 급 Ø{} (ISO 273, {} 볼트)", inp.fit.label(), fmt(hole_d), row.size),
            });
        }
        HoleKind::Slot => {
            let w = row.a;
            let l = if inp.slot_len == SlotLength::Long { row.c } else { row.b };
            hole_d = w;
            top_d = w;
            slot_len_mm = l;
            title = format!("{} 장공 ({} ) · {}×{}", row.size, inp.slot_len.label(), fmt(w), fmt(l));
            subtitle = format!(
                "EN 1090-2 표 11 / AISC 360 표 J3.3M · 폭 {} · 짧은 장공 {}×{} · 긴 장공 {}×{} · 판 두께 {}",
                fmt(w),
                fmt(row.a),
                fmt(row.b),
                fmt(row.a),
                fmt(row.c),
                fmt(t)
            );
            summary = vec![
                format!("구조용 볼트 장공 (EN 1090-2 / AISC 360) · {} · {}", row.size, inp.slot_len.label()),
                format!("폭 {} · 길이 {} (전장) · 중심간 거리 {}", fmt(w), fmt(l), fmt(l - w)),
                format!("판 두께 {} mm · 기계용 장공은 규격이 없어 싣지 않았습니다", fmt(t)),
            ];
            checks.push(KsCheck {
                id: "slot",
                label: "장공",
                verdict: Verdict::Ok,
                message: format!("{}×{} ({}), {} 볼트", fmt(w), fmt(l), inp.slot_len.label(), row.size),
            });
        }
    }
    let input = HoleInput { depth, ..inp.clone() };
    let mut res = HoleResult {
        input,
        row,
        title,
        subtitle,
        hole_d,
        major_d,
        top_d,
        top_depth,
        slot_len_mm,
        depth,
        verdict: Verdict::Ok,
        checks,
        summary,
        drawing: KsDrawing::empty(),
    };
    res.drawing = super::drawing_hole::build_hole(&res);
    res.drawing = super::drawing::rotated(&res.drawing, inp.rotation_deg);
    res.drawing.check_finite()?;
    Ok(res)
}

// ---------------------------------------------------------------------------------------------
// JSON parameters and result
// ---------------------------------------------------------------------------------------------

/// Parse the `ksparts` hole parameters.
pub fn parse_hole_params(p: &Value) -> std::result::Result<HoleInput, String> {
    let kind_s = str_param(p, &["kind", "part"])
        .ok_or_else(|| "`kind` (홀 종류)가 필요합니다 (예: mtap, pipetap, cbore, csink, through, slot)".to_string())?;
    let kind = HoleKind::from_key(kind_s).ok_or_else(|| format!("알 수 없는 홀 종류 `{kind_s}`: mtap, pipetap, cbore, csink, through, slot"))?;
    let size_raw = str_param(p, &["size", "call"]).ok_or_else(|| "`size` (호칭, 예: M10, 1/8)가 필요합니다".to_string())?;
    let size = normalize_hole_size(kind, size_raw);
    let thread = match str_param(p, &["thread", "pipe"]) {
        None => PipeThread::Pt,
        Some(v) => PipeThread::from_key(v).ok_or_else(|| format!("알 수 없는 관용나사 계열 `{v}`: pt, pf"))?,
    };
    let view = match str_param(p, &["view"]) {
        None => HoleView::Plan,
        Some(v) => HoleView::from_key(v).ok_or_else(|| format!("알 수 없는 보기 `{v}`: plan, section, both"))?,
    };
    let row = find_hole(kind, &size);
    let d = row.map(|r| r.d).unwrap_or(10.0);
    let thickness = fopt(p, &["thickness", "T", "t", "plate"], "thickness")?.unwrap_or_else(|| default_hole_thickness(d));
    let depth = fopt(p, &["depth", "tapDepth", "D"], "depth")?.unwrap_or_else(|| default_tap_depth(kind, d));
    let fit = match str_param(p, &["fit", "class"]) {
        None => HoleFit::Medium,
        Some(v) => HoleFit::from_key(v).ok_or_else(|| format!("알 수 없는 공차 등급 `{v}`: fine, medium, coarse"))?,
    };
    let slot_len = match str_param(p, &["slotLen", "slot", "slotLength"]) {
        None => SlotLength::Short,
        Some(v) => SlotLength::from_key(v).ok_or_else(|| format!("알 수 없는 장공 길이 `{v}`: short, long"))?,
    };
    let options = draw_options_params(p)?;
    let rotation_deg = fopt(p, &["rotation", "rotation_deg", "rot"], "rotation")?.unwrap_or(0.0);
    Ok(HoleInput { kind, thread, size, view, thickness, depth, fit, slot_len, options, rotation_deg })
}

/// JSON info for one hole result (without `at`/handles).
pub(super) fn hole_json(res: &HoleResult, handles: &[cadcraft_doc::Handle]) -> Value {
    let mut m = Map::new();
    m.insert("title".into(), json!(res.title));
    m.insert("subtitle".into(), json!(res.subtitle));
    m.insert("category".into(), json!("hole"));
    m.insert("kind".into(), json!(res.input.kind.key()));
    m.insert("label".into(), json!(res.input.kind.label()));
    m.insert("standard".into(), json!(res.input.kind.standard()));
    m.insert("size".into(), json!(res.row.size));
    m.insert("view".into(), json!(res.input.view.key()));
    m.insert("thread".into(), json!(res.input.thread.key()));
    m.insert("fit".into(), json!(res.input.fit.key()));
    m.insert("slotLen".into(), json!(res.input.slot_len.key()));
    m.insert("thickness".into(), json!(res.input.thickness));
    m.insert("depth".into(), json!(res.input.depth));
    m.insert("d".into(), json!(res.row.d));
    m.insert("p".into(), json!(res.row.p));
    m.insert("holeD".into(), json!(res.hole_d));
    m.insert("majorD".into(), json!(res.major_d));
    m.insert("topD".into(), json!(res.top_d));
    m.insert("topDepth".into(), json!(res.top_depth));
    m.insert("slotLength".into(), json!(res.slot_len_mm));
    m.insert("drillPt".into(), json!(res.row.drill));
    m.insert("drillPf".into(), json!(res.row.a));
    m.insert("options".into(), res.input.options.to_json());
    m.insert("rotation".into(), json!(res.input.rotation_deg.rem_euclid(360.0)));
    m.insert("verdict".into(), json!(res.verdict.key()));
    m.insert(
        "checks".into(),
        json!(
            res.checks.iter().map(|c| json!({ "id": c.id, "label": c.label, "verdict": c.verdict.key(), "message": c.message })).collect::<Vec<_>>()
        ),
    );
    m.insert("summary".into(), json!(res.summary));
    m.insert("counts".into(), super::drawing_counts(&res.drawing));
    m.insert("bounds".into(), super::bounds_json(&res.drawing));
    m.insert("handles".into(), json!(handles.iter().map(|h| h.hex()).collect::<Vec<_>>()));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hole_table_counts_and_lookup_aliases() {
        assert_eq!(hole_rows().len(), 75, "17 mtap + 9 pipetap + 15 clearance + 15 cbore + 10 csink + 9 slot");
        assert_eq!(find_hole(HoleKind::MTap, "m10").unwrap().drill, 8.5);
        assert_eq!(find_hole(HoleKind::MTap, "M36").unwrap().drill, 32.0);
        assert_eq!(find_hole(HoleKind::PipeTap, "PT 1/4").unwrap().size, "1/4");
        assert_eq!(find_hole(HoleKind::PipeTap, "1 1/4\"").unwrap().size, "1-1/4");
        assert_eq!(find_hole(HoleKind::Through, "10").unwrap().drill, 11.0);
        assert_eq!(find_hole(HoleKind::Counterbore, "M8").unwrap().a, 14.0);
        assert_eq!(find_hole(HoleKind::Countersink, "M6").unwrap().a, 13.44);
        assert_eq!(find_hole(HoleKind::Slot, "M20").unwrap().c, 50.0);
        assert_eq!(normalize_hole_size(HoleKind::MTap, "6"), "M6");
        assert_eq!(normalize_hole_size(HoleKind::PipeTap, "PF1/8"), "1/8");
    }
}
