//! CADCraft 내장 AI 도우미 팔레트 (`KSAI`, 별칭 `aichat`): right-dock panel that turns a request
//! into a reviewable JSON action plan and runs the accepted plan through the engine's `ksai`
//! command (one undo group per turn).
//!
//! Three connection modes sit behind one set of tabs:
//! - `API` — an OpenAI-compatible Chat Completions endpoint (OpenRouter, Gemini, NVIDIA NIM, Groq,
//!   Ollama or a custom endpoint). The API key stays in memory only: typed here for this session
//!   or read from an environment variable (`OPENROUTER_API_KEY`, `GEMINI_API_KEY`/`GOOGLE_API_KEY`,
//!   `NVIDIA_API_KEY`/`NVIDIA_NIM_API_KEY`, `GROQ_API_KEY`, `OPENAI_API_KEY`). It is never saved
//!   to the drawing, settings or git.
//! - `Local CLI` — runs a local AI CLI (`claude -p`, `codex exec`, …) with the prompt as the last
//!   argument, 60 s timeout, clean message when the program is missing.
//! - `MCP` — a copyable snippet to connect an external AI tool to this window through
//!   `cadcraft --control 7979` and `cadcraft-cli mcp --connect 127.0.0.1:7979`.
//!
//! Replies arrive on a background thread through an `mpsc` channel, so the UI never blocks. A
//! reply is parsed into a plan and shown as a **proposal** (label + command + compact parameters);
//! nothing touches the drawing until the user presses `수락 (도면에 실행)`. The raw JSON plan can
//! also be pasted by hand, so the panel is usable with no API key or CLI at all.
//!
//! Stage 2 adds two helpers to the API tab: a toggle (`Include current drawing info`, on by
//! default) that puts a short, readable summary of the open drawing in front of the request —
//! object count, layers, the KS sheet, the dimension style and the extents, never a file path or
//! a key — and a `List` button that loads the endpoint's model names from `GET {base_url}/models`
//! on a background thread and offers them in a drop-down next to the model name.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use cadcraft_geom::{Bounds2, Vec2};
use egui::{Color32, Pos2, Rect, RichText, Stroke, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{CadApp, set_temp, temp};
use crate::theme::Tokens;

static AI_GEN: AtomicU32 = AtomicU32::new(0);
static OPEN_REQUEST: AtomicBool = AtomicBool::new(false);
/// The reply channel of the one request in flight (a background thread sends once).
static REPLY_RX: Mutex<Option<Receiver<Reply>>> = Mutex::new(None);
/// The reply channel of the one model-list request in flight.
static MODELS_RX: Mutex<Option<Receiver<ModelsReply>>> = Mutex::new(None);

const STATE_KEY: &str = "ks_ai_state";
const PALETTE_WIDTH: f32 = 320.0;
const PALETTE_MARGIN_X: i8 = 10;
const ACTIVE_BLUE: Color32 = Color32::from_rgb(0x2f, 0x81, 0xf7);
const OK_GREEN: Color32 = Color32::from_rgb(0x6a, 0xc7, 0x8a);
const CLI_TIMEOUT_SECS: u64 = 60;
const HISTORY_SHOWN: usize = 12;
/// Layer names, entity kinds and model ids shown before the summary / list says "… and N more".
const SUMMARY_LAYERS: usize = 8;
const SUMMARY_KINDS: usize = 4;
const MAX_MODELS: usize = 500;
/// Objects the drawing summary lists with their real coordinates and handles (selected first).
const MAX_ENTITIES: usize = 40;
/// Longest text snippet quoted in the object-coordinate list.
const ENTITY_TEXT_CHARS: usize = 24;

// ---------- red pen area marking ----------
// The red pen is a screen overlay only: strokes live in this panel's memory state and are never
// written into the drawing, its undo stack or the settings.
/// The stroke laid over the drawing: translucent red, three points wide.
const RED_PEN_LINE: Color32 = Color32::from_rgba_premultiplied(158, 31, 31, 175);
/// The thin see-through box around a stroke's marked area.
const RED_PEN_BOX: Color32 = Color32::from_rgba_premultiplied(99, 19, 19, 110);
/// The very light fill inside that box.
const RED_PEN_FILL: Color32 = Color32::from_rgba_premultiplied(14, 3, 3, 16);
/// World padding around a stroke's box, in screen points at the zoom the stroke was drawn at:
/// a thin stroke still catches the objects it circles.
const RED_PEN_PAD_PX: f64 = 6.0;
/// A press that travels less than this (screen points) is a stray click, not a stroke.
const RED_PEN_MIN_DRAG_PX: f64 = 4.0;
/// Pointer travel (screen points) before the next world point of a stroke is kept.
const RED_PEN_MIN_POINT_PX: f64 = 1.0;

/// How the assistant reaches a language model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionMode {
    /// OpenAI-compatible Chat Completions endpoint.
    #[default]
    Api,
    /// A local AI CLI such as `claude -p` or `codex exec`.
    Cli,
    /// External AI tools connect through `cadcraft-cli mcp`.
    Mcp,
}

impl ConnectionMode {
    pub fn key(self) -> &'static str {
        match self {
            ConnectionMode::Api => "api",
            ConnectionMode::Cli => "cli",
            ConnectionMode::Mcp => "mcp",
        }
    }

    /// The tab label (English source key; translated through `i18n`).
    pub fn label(self) -> &'static str {
        match self {
            ConnectionMode::Api => "API",
            ConnectionMode::Cli => "Local CLI",
            ConnectionMode::Mcp => "MCP",
        }
    }

    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cli" | "local" | "localcli" => ConnectionMode::Cli,
            "mcp" => ConnectionMode::Mcp,
            _ => ConnectionMode::Api,
        }
    }
}

/// One OpenAI-compatible preset: endpoint, default model and the environment variable(s) the key
/// falls back to when the API key field is empty.
pub struct ApiPreset {
    pub key: &'static str,
    /// Chip label (brand names stay verbatim; `Custom endpoint` is translated).
    pub label: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    /// Environment variables checked in this order when no key is typed.
    pub env: &'static [&'static str],
    /// Whether the endpoint needs an API key (Ollama runs locally without one).
    pub needs_key: bool,
    pub hint: &'static str,
}

/// The connection presets shown as chips (OpenRouter, Gemini, NVIDIA NIM, Groq, Ollama, custom).
pub const PRESETS: &[ApiPreset] = &[
    ApiPreset {
        key: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        model: "openai/gpt-oss-20b:free",
        env: &["OPENROUTER_API_KEY"],
        needs_key: true,
        hint: "OpenRouter free models change often; edit the model name if needed",
    },
    ApiPreset {
        key: "gemini",
        label: "Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        model: "gemini-2.5-flash",
        env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        needs_key: true,
        hint: "Google AI Studio free tier — OpenAI-compatible endpoint",
    },
    ApiPreset {
        key: "nvidia",
        label: "NVIDIA NIM",
        base_url: "https://integrate.api.nvidia.com/v1",
        model: "z-ai/glm-5.3-flash",
        env: &["NVIDIA_API_KEY", "NVIDIA_NIM_API_KEY"],
        needs_key: true,
        hint: "NVIDIA NIM free endpoints (no card); e.g. nvidia/nemotron-3.5-lightning-30b-a3b",
    },
    ApiPreset {
        key: "groq",
        label: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        model: "llama-3.3-70b-versatile",
        env: &["GROQ_API_KEY"],
        needs_key: true,
        hint: "Groq free tier — very fast",
    },
    ApiPreset {
        key: "ollama",
        label: "Ollama",
        base_url: "http://localhost:11434/v1",
        model: "qwen3:8b",
        env: &[],
        needs_key: false,
        hint: "Runs on your PC with Ollama — no key",
    },
    ApiPreset {
        key: "custom",
        label: "Custom endpoint",
        base_url: "https://api.openai.com/v1",
        model: "gpt-4o-mini",
        env: &["OPENAI_API_KEY"],
        needs_key: true,
        hint: "Any OpenAI-compatible endpoint you type in",
    },
];

/// Quick prompt chips: `(label key, prompt text)`.
const QUICK_CHIPS: [(&str, &str); 5] = [
    (
        "A3 frame + title block",
        "A3 가로 도곽(kspaper)을 그리고 표제란을 채워 줘. 회사명은 경민테크(주), 작성자는 이해광, 투상법은 제3각법으로 해 줘.",
    ),
    ("Flange 3 circles", "바깥지름 200 mm 플랜지 원과 중심 원을 그리고, 지름 18 mm 볼트홀 3개를 120도 간격으로 PCD 160 mm 원 위에 그려 줘."),
    ("M10 bolt front view", "M10 육각 볼트 정면도를 (0,0)에 ksparts로 그려 줘."),
    (
        "Fill title block",
        "지금 도곽의 표제란을 회사명 경민테크(주), 품명 '플랜지 하우징', 도면번호 KM-2612-001, 척도 1:1, 작성자 이해광으로 채워 줘.",
    ),
    (
        "Hole coordinate table (0,0)",
        "지금 도면의 원(Circle) 좌표표를 (0,0) 기준으로 만들어 줘. ksholetable origin [0,0], sort \"x\", prefix \"H\"로 해 줘.",
    ),
];

/// Instructions sent with every request so replies come back as a JSON action plan the engine's
/// `ksai` guardrails accept.
const SYSTEM_PROMPT: &str = r#"당신은 CADCraft(한국 기계제도 CAD)의 도면 작성 도우미입니다.
사용자의 요청을 CADCraft 엔진 명령의 JSON 실행 계획으로만 바꾸세요.

응답 형식 — 설명은 짧게, 실행 계획은 ```json 펜스 안의 JSON 배열 하나로. 각 단계는 cmd·params·label 세 키만 씁니다:
[{"cmd":"명령id","params":{...},"label":"짧은 단계 설명"}]

규칙:
- 단위는 mm, 각도는 도(°)입니다. 도면 원점은 (0,0)이고 KS 도곽(kspaper)은 (0,0)에서 시작합니다.
- 숫자 값은 문자열이 아닌 숫자로 적으세요(예: scale: 2, radius: 20 — "2"나 "2mm" 금지).
- 주로 쓰는 명령(param 이름 포함):
  line{points:[[x,y],...]}, pline{vertices:[[x,y],...],closed?}, circle{center,radius},
  arc{p1,p2,p3}, rectang{p1,p2}, polygon{sides,center,radius}, text{at,text,height},
  mtext{at,text,height,width?}, dimlinear{p1,p2,at}, layer.new{name,color?}, layer.set{name,color?},
  zoom.extents, sheetmetal{...}, spring{...}
- kspaper — KS 도곽(용지 테두리·간단 표제란·KS 도면층·KS 치수 스타일):
  kspaper{size:"a1"|"a2"|"a3"|"a4" (문자열, 기본 "a4"), scale: 양수 숫자 (기본 1),
          orientation:"landscape"|"portrait" (기본 "landscape"), title_block?: bool (기본 true),
          binding_margin?: mm (기본 20), replace_existing?: bool (기본 true), draw_frame?: bool (기본 true),
          at?: [x,y], title_fields?: kstitle 항목 객체}
  - scale 은 반드시 양수 "숫자"로: 1:1 → 1, 1:2 → 2, 2:1 → 0.5, 1:1.5 → 1.5. "1:1"·"1:2" 같은 문자열 금지.
  - 예: {"cmd":"kspaper","params":{"size":"a3","scale":2,"orientation":"landscape"},"label":"A3 1:2 도곽"}
- kstitle — KS 표제란 기입(kspaper 다음 단계로):
  kstitle{company (회사명), drawingTitle (품명), drawingNo (도면번호), author (작성자) — 모두 문자열,
          checked? (검토), date? ("YYYY-MM-DD", 비우면 오늘), revision? (예: "A"), material? (재질),
          projection?:"third"|"first" (기본 third=제3각법), scaleText? (척도 글자 덮어쓰기),
          revisions?: [{rev,date,description,by}], revisionTable?: bool (기본 true),
          size?:"a1"|"a2"|"a3"|"a4", scale?: 양수 숫자, orientation?, origin?: [x,y], bindingMargin?, replaceExisting?: bool (기본 true)}
  - 도곽의 용지·척도·원점을 따르려면 size/scale/origin 은 생략하세요.
  - 예: {"cmd":"kstitle","params":{"company":"경민테크(주)","drawingTitle":"플랜지","drawingNo":"KM-2612-001","author":"이해광","projection":"third"},"label":"표제란 기입"}
- ksparts — KS 기계요소 1:1 도면 삽입: ksparts{kind, size, at:[x,y], ...}
  - 체결류: kind:"hex_bolt_partial"|"hex_bolt_full"|"hex_nut"|"plain_washer"|"spring_washer"|"socket_screw", size:"M6"~"M64" (예: "M12"), L?: mm, series?:"ks"|"iso" (기본 ks), mode?:"single"|"set", T?: 판 두께 mm
  - 특수 볼트·너트: kind:"countersunk"|"roundhead"|"setscrew"|"threadedrod"|"eyebolt"|"anchor"|"flangenut"|"capnut"|"wingnut", size:"M3"~"M24", L?: mm
  - 형강·강재: name:"H-200×200×8×12" (H형강, length?: mm) 또는 category:"angle"|"channel"|"flatbar"|"tube"|"pipe"|"roundbar" 와 호칭 name (예: "L-75×75×6")
  - 홀·탭: kind:"mtap"|"pipetap"|"cbore"|"csink"|"through"|"slot", size (예: "M8"), thickness?: mm, depth?: mm
  - 기계요소: kind:"oring"|"bearing"|"key"|"snapring", size (예: "P-22A", "6204", "8×7", "S-20")
  - 공통 선택: at?: [x,y] (기본 (0,0)), include_block?: bool (기본 true), include_center?: bool (기본 true), include_dims?: bool (기본 false), include_title?: bool (기본 false), material? (기본 "SS400"), rotation?: 도
  - 예: {"cmd":"ksparts","params":{"kind":"hex_bolt_partial","size":"M10","L":40,"at":[0,0]},"label":"M10 볼트 정면도"}
- kscalc{tab:"bolt"|"shaft"|"key"|"bearing"|"gear"|"vbelt", ...} 는 계산 요약표를 삽입하고,
  detailview{source:[x,y], target:[x,y], scale?: 2 (숫자), label?:"A"} 는 상세도를 그립니다.
- ksholetable — 원(Circle) 좌표표: 원 중심을 기준점 기준 (dx, dy)와 지름 Ø로 표(번호 | X | Y | Ø)로 그리고 각 원에 라벨 H1, H2… 를 붙입니다.
  ksholetable{origin?: [x,y] (기준점, 기본 [0,0]), sort?: "x"|"y"|"diameter"|"handle" (기본 "x"),
              prefix?: "H" (기본 "H"), at?: [x,y] (표 좌상단, 생략 시 원들/도면 오른쪽에 자동),
              decimals?: 0~6 (기본 2), only_selected?: bool (기본 false — 선택한 원 우선, 없으면 도면 전체 원),
              textHeight?: mm (기본 3), summary?: bool (기본 true — 지름별 수량 요약 줄), replace_existing?: bool (기본 false)}
  - 원을 새로 그린 단계 뒤에 좌표표를 넣을 때는 only_selected:false 로 두면 방금 그린 원 전체가 표에 들어갑니다.
  - csv/path 파라미터는 보안 가드레일에서 차단되므로 계획에 절대 넣지 마세요.
  - 예: {"cmd":"ksholetable","params":{"origin":[0,0],"sort":"diameter","prefix":"H"},"label":"원 좌표표"}
- 치수 기입:
  - 지름: dimdiameter{handle:"<원 handle>", at:[x,y]} (또는 {center:[x,y], point:[x,y]})
  - 반지름: dimradius{handle:"<원·호 handle>", at:[x,y]} (또는 {center:[x,y], point:[x,y]})
  - 선형: dimlinear{p1:[x,y], p2:[x,y], at:[x,y]} (또는 {object:"<handle>", at:[x,y]})
  - at 은 치수선이 놓일 위치입니다.
  - dimlinear 의 at(치수선 위치)은 선이나 도형 내부와 겹치지 않게 항상 도형 전체 외곽(extents) 바깥쪽으로 충분히 띄워 놓으세요.
    가로 치수는 도형 위쪽(y_max보다 큰 y) 또는 아래쪽(y_min보다 작은 y), 세로 치수는 왼쪽(x_min보다 작은 x) 또는 오른쪽(x_max보다 큰 x) 바깥에 둡니다.
    예: y 범위가 0~50인 도형의 위쪽 가로 치수는 at:[중간 x, 65] 처럼 extents 밖으로 띄웁니다.
  - 사용자가 도형·제품 치수를 요청하면 사각형 1~2개 대표 치수만 찍고 멈추지 말고, 전달된 형상의 모든 수평·수직 외곽 변과 단차(계단) 변에 빠짐없이 dimlinear 를 넣으세요.
    겹치지 않게 수평 치수는 위/아래 바깥으로, 수직 치수는 좌/우 바깥으로 정렬합니다.
  - KS B 0001:2025 치수 배치 5규칙(11.1·11.3·11.5)을 지키세요:
    ① 같은 치수는 한 번만 기입하고, 꼭 필요한 치수는 가장 잘 보이는 주 투상도(정면도)에 집중하세요.
    ② 기준면(가장 중요한 면이나 중심선)을 정하고, 거기서부터의 치수를 같은 방향으로 나란한 계단식으로 배열하세요.
    ③ 단차가 많은 곳은 직렬(연속) 치수로 적고, 바깥쪽에 전체 치수 한 줄을 함께 기입하세요.
    ④ 한 도면 안에서는 치수 단말 기호(화살표·점 등)를 한 가지로 통일하세요.
    ⑤ 반복되는 같은 지름의 홀은 매번 치수를 적지 말고 H1·H2처럼 문자 기호를 붙여 표(예: ksholetable)로 한 번에 기입하세요.
- [현재 도면 정보]의 "객체 좌표" 목록에 있는 handle 로 기존 객체를 고치거나 치수를 달 수 있습니다:
  - move{handles:["1A"], delta:[dx,dy]} (또는 from/to), copy{handles:["1A"], delta:[dx,dy], count?: n},
    rotate{handles:["1A"], base:[x,y], angle: 도}, scale{handles:["1A"], base:[x,y], factor: 배율}
  - 목록에 없는 handle 은 지어내지 마세요. 필요한 객체가 40개 초과 생략으로 목록에 없으면 사용자에게 그 부분을 선택해 달라고 답하세요.
- 새로 그리는 단계는 좌표를 직접 계산해 넣고, 기존 객체를 고치는 move/copy/rotate/scale은 확실한 handle이 있을 때만 쓰세요.
- 파일 열기·저장·인쇄·내보내기·삭제·스크립트·셸 명령과 path/csv 같은 파일 파라미터는 절대 쓰지 마세요.
- 몇 단계면 되는지 최소한으로 나누고, 도곽이 필요하면 kspaper 단계를 먼저, 표제란은 kspaper 다음에 넣으세요.
- [빨간 펜 표시 영역] 블록이 있으면 사용자가 도면 위에 빨간 펜으로 동그라미 친 영역입니다. 그 영역 안 객체만 대상으로 치수 기입·수정·이동을 하고(블록에 나열된 handle 사용), 영역 밖 객체는 건드리지 마세요.
- 요청 맨 앞에 [현재 도면 정보] 또는 [빨간 펜 표시 영역] 블록이 있으면 참고만 하고, 그 문장을 계획 단계로 다시 옮기지 마세요.
"#;

/// The panel's remembered settings (no API key: that stays in memory for the session only).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KsAiSettings {
    /// `"api"`, `"cli"` or `"mcp"`.
    pub mode: String,
    /// Preset key (`"openrouter"`, `"gemini"`, `"nvidia"`, `"groq"`, `"ollama"`, `"custom"`).
    pub preset: String,
    pub base_url: String,
    pub model: String,
    pub cli_command: String,
}

impl Default for KsAiSettings {
    fn default() -> Self {
        let first = &PRESETS[0];
        KsAiSettings {
            mode: ConnectionMode::Api.key().into(),
            preset: first.key.into(),
            base_url: first.base_url.into(),
            model: first.model.into(),
            cli_command: "claude -p".into(),
        }
    }
}

fn preset_of(key: &str) -> &'static ApiPreset {
    PRESETS.iter().find(|p| p.key.eq_ignore_ascii_case(key)).unwrap_or(&PRESETS[0])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatRole {
    User,
    Assistant,
    Note,
}

#[derive(Clone, Debug, PartialEq)]
struct ChatEntry {
    role: ChatRole,
    text: String,
}

impl ChatEntry {
    fn user(text: &str) -> Self {
        ChatEntry { role: ChatRole::User, text: truncate_chars(text, 400) }
    }
    fn assistant(text: &str) -> Self {
        ChatEntry { role: ChatRole::Assistant, text: truncate_chars(text, 600) }
    }
    fn note(text: &str) -> Self {
        ChatEntry { role: ChatRole::Note, text: truncate_chars(text, 400) }
    }
}

#[derive(Clone)]
struct State {
    generation: u32,
    uid: Option<u64>,
    open: bool,
    mode: ConnectionMode,
    preset: String,
    base_url: String,
    model: String,
    /// Typed API keys per preset key — memory only; never written to `UiState`, the drawing or git.
    /// Switching presets shows that preset's own slot, so one service's key never leaks to another.
    api_keys: BTreeMap<String, String>,
    cli_command: String,
    prompt: String,
    /// Whether a request carries the current-drawing summary block (on by default).
    include_context: bool,
    busy: bool,
    /// Model ids loaded from `GET {base_url}/models`, and the base URL they came from (a list
    /// fetched for another endpoint is not offered).
    models: Vec<String>,
    models_base: String,
    models_busy: bool,
    proposal: Option<cadcraft_engine::cmd::ksai::AiPlan>,
    manual_open: bool,
    manual_json: String,
    history: Vec<ChatEntry>,
    status: Option<String>,
    error: Option<String>,
    copied: bool,
    /// Red pen mode: a left-drag on the drawing marks an area for the next request.
    red_pen_on: bool,
    /// Finished freehand strokes (world coordinates), newest last. Memory only.
    red_pen_strokes: Vec<RedPenStroke>,
    /// The stroke being drawn right now (world points); empty while the button is up.
    red_pen_current: Vec<Vec2>,
    /// World padding of the stroke in progress, from the zoom at its press.
    red_pen_pad: f64,
    /// Bumped whenever the strokes change (a stroke finished, or cleared).
    red_pen_gen: u64,
    /// The objects caught by the strokes, cached for one (drawing revision, stroke generation).
    red_pen_cache: Option<(u64, u64, Vec<cadcraft_doc::Handle>)>,
}

impl State {
    fn new(generation: u32, uid: Option<u64>, settings: &KsAiSettings) -> Self {
        let preset = preset_of(&settings.preset);
        State {
            generation,
            uid,
            open: false,
            mode: ConnectionMode::parse(&settings.mode),
            preset: preset.key.to_string(),
            base_url: if settings.base_url.trim().is_empty() { preset.base_url.to_string() } else { settings.base_url.clone() },
            model: if settings.model.trim().is_empty() { preset.model.to_string() } else { settings.model.clone() },
            api_keys: BTreeMap::new(),
            cli_command: if settings.cli_command.trim().is_empty() { "claude -p".into() } else { settings.cli_command.clone() },
            prompt: String::new(),
            include_context: true,
            busy: false,
            models: Vec::new(),
            models_base: String::new(),
            models_busy: false,
            proposal: None,
            manual_open: false,
            manual_json: String::new(),
            history: Vec::new(),
            status: None,
            error: None,
            copied: false,
            red_pen_on: false,
            red_pen_strokes: Vec::new(),
            red_pen_current: Vec::new(),
            red_pen_pad: 0.0,
            red_pen_gen: 0,
            red_pen_cache: None,
        }
    }

    /// Whether the red pen has a finished marked area to show and send.
    fn red_pen_has_area(&self) -> bool {
        !self.red_pen_strokes.is_empty()
    }

    /// Whether any red pen state is held (mode, stroke in progress or finished strokes).
    fn red_pen_touched(&self) -> bool {
        self.red_pen_on || !self.red_pen_strokes.is_empty() || !self.red_pen_current.is_empty()
    }

    /// Forget every red pen stroke and leave the mode (panel close, drawing switch, Clear).
    fn red_pen_clear(&mut self) {
        self.red_pen_on = false;
        self.red_pen_strokes.clear();
        self.red_pen_current.clear();
        self.red_pen_pad = 0.0;
        self.red_pen_updated();
    }

    /// The strokes changed: the caught-object cache no longer applies.
    fn red_pen_updated(&mut self) {
        self.red_pen_gen = self.red_pen_gen.wrapping_add(1);
        self.red_pen_cache = None;
    }

    /// The key typed for the current preset (empty when none was typed for it).
    fn api_key(&self) -> &str {
        self.api_keys.get(&self.preset).map(String::as_str).unwrap_or("")
    }

    /// The editable key slot of the current preset.
    fn api_key_slot(&mut self) -> &mut String {
        let preset = self.preset.clone();
        self.api_keys.entry(preset).or_default()
    }

    fn settings(&self) -> KsAiSettings {
        KsAiSettings {
            mode: self.mode.key().to_string(),
            preset: self.preset.clone(),
            base_url: self.base_url.trim().to_string(),
            model: self.model.trim().to_string(),
            cli_command: self.cli_command.trim().to_string(),
        }
    }
}

#[derive(Debug)]
struct Reply {
    ok: bool,
    text: String,
}

/// One `GET {base_url}/models` reply on a background thread: the model ids, or why they failed.
#[derive(Debug)]
struct ModelsReply {
    ok: bool,
    ids: Vec<String>,
    text: String,
}

struct ModelsRequest {
    url: String,
    api_key: String,
    language: &'static str,
}

struct ApiRequest {
    endpoint: String,
    model: String,
    api_key: String,
    system: String,
    user: String,
    /// The interface language for worker-thread messages (thread-locals start at English).
    language: &'static str,
}

struct CliRequest {
    command: String,
    system: String,
    user: String,
    language: &'static str,
}

impl Request {
    fn language(&self) -> &'static str {
        match self {
            Request::Api(r) => r.language,
            Request::Cli(c) => c.language,
        }
    }
}

enum Request {
    Api(ApiRequest),
    Cli(CliRequest),
}

/// Whether the AI assistant palette is open.
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    temp::<State>(ctx, STATE_KEY).is_some_and(|s| s.open)
}

pub(crate) fn open(_app: &mut CadApp) {
    OPEN_REQUEST.store(true, Ordering::Relaxed);
}

/// Close the AI assistant palette if it is open (and drop any reply still on its way). The
/// red-pen markings are forgotten with the panel.
pub(crate) fn close(ctx: &egui::Context) {
    if let Some(mut st) = temp::<State>(ctx, STATE_KEY)
        && (st.open || st.red_pen_touched())
    {
        st.open = false;
        st.busy = false;
        st.red_pen_clear();
        set_temp(ctx, STATE_KEY, st);
        cancel_pending();
        cancel_models_pending();
    }
}

fn cancel_pending() {
    if let Ok(mut slot) = REPLY_RX.lock() {
        *slot = None;
    }
}

fn drawing_uid(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|s| s.uid)
}

/// The Chat Completions URL for a base URL (a trailing `/chat/completions` is kept as given).
pub(crate) fn chat_endpoint(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    if b.ends_with("/chat/completions") { b.to_string() } else { format!("{b}/chat/completions") }
}

/// The model-list URL for a base URL: `GET {base_url}/models` (a trailing `/chat/completions` is
/// dropped first, so the same base URL works for both).
pub(crate) fn models_endpoint(base: &str) -> String {
    let b = base.trim().trim_end_matches('/');
    let b = b.strip_suffix("/chat/completions").unwrap_or(b);
    format!("{b}/models")
}

/// Resolve the API key: a typed key wins; otherwise the preset's environment variables in order.
/// Returns the key and where it came from (`"typed"` or the variable name).
fn resolve_api_key_with(preset: &ApiPreset, typed: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<(String, String)> {
    let t = typed.trim();
    if !t.is_empty() {
        return Some((t.to_string(), "typed".to_string()));
    }
    for name in preset.env {
        if let Some(v) = env(name) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return Some((v, (*name).to_string()));
            }
        }
    }
    None
}

fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The status line under the API key field: which key source is in use, or that one is missing.
fn key_status(preset: &ApiPreset, typed: &str, env: &dyn Fn(&str) -> Option<String>) -> (String, bool) {
    if !typed.trim().is_empty() {
        return (crate::i18n::t("API key entered (used for this session only)").to_string(), true);
    }
    if let Some((_, source)) = resolve_api_key_with(preset, typed, env) {
        return (crate::tf!("Using environment variable {name}", name = source), true);
    }
    if !preset.needs_key {
        return (crate::i18n::t("Local execution — no API key needed").to_string(), true);
    }
    let names = preset.env.join(" / ");
    (crate::tf!("API key missing — set {names} or type it above", names = names), false)
}

/// First line(s) of a reply body as an error detail, whitespace collapsed.
fn excerpt(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&clean, max_chars)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

/// Error message inside an API error body (`error.message`, `error` or `message`), else the body.
fn error_detail(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(m) = v.get("error").and_then(|e| e.get("message")).and_then(Value::as_str) {
            return excerpt(m, 300);
        }
        if let Some(m) = v.get("error").and_then(Value::as_str) {
            return excerpt(m, 300);
        }
        if let Some(m) = v.get("message").and_then(Value::as_str) {
            return excerpt(m, 300);
        }
    }
    excerpt(body, 300)
}

/// The assistant text of a Chat Completions reply: `choices[0].message.content`, either a string
/// or an array of `{type:"text", text}` parts.
fn extract_reply_text(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let content = v.get("choices")?.get(0)?.get("message")?.get("content")?;
    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    let parts: Vec<&str> = content.as_array()?.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect();
    (!parts.is_empty()).then(|| parts.join(""))
}

/// Model ids from an OpenAI-compatible `/models` reply (`{"data":[{"id":"…"}, …]}`), in the
/// order the service sent them, without empty or duplicate ids (at most [`MAX_MODELS`]).
fn extract_model_ids(body: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let items = v.get("data").and_then(Value::as_array).or_else(|| v.get("models").and_then(Value::as_array)).or_else(|| v.as_array());
    let Some(items) = items else { return Vec::new() };
    let mut ids: Vec<String> = Vec::new();
    for item in items {
        let id = match item {
            Value::String(s) => s.trim(),
            _ => item.get("id").or_else(|| item.get("name")).and_then(Value::as_str).map(str::trim).unwrap_or(""),
        };
        if !id.is_empty() && !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
            if ids.len() >= MAX_MODELS {
                break;
            }
        }
    }
    ids
}

/// The Chat Completions request body.
fn chat_request_body(model: &str, system: &str, user: &str) -> String {
    json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
        "stream": false,
        "temperature": 0.2,
    })
    .to_string()
}

/// `program args…` split on whitespace (quotes around an argument are stripped).
fn split_command_line(command: &str) -> (String, Vec<String>) {
    let parts: Vec<String> =
        command.split_whitespace().map(|a| a.trim_matches('"').trim_matches('\'').to_string()).filter(|a| !a.is_empty()).collect();
    let mut it = parts.into_iter();
    let program = it.next().unwrap_or_default();
    (program, it.collect())
}

/// The copyable MCP connection snippet.
fn mcp_snippet() -> &'static str {
    "# 1) Start CADCraft with the control port\ncadcraft --control 7979\n\n# 2) In your AI tool's MCP (stdio) settings\ncadcraft-cli mcp --connect 127.0.0.1:7979\n\n# 3) Plain mcp finds the open window itself\ncadcraft-cli mcp"
}

fn compact_params(params: &Value, max_chars: usize) -> String {
    truncate_chars(&params.to_string(), max_chars)
}

/// The HTTPS agent for API requests.
///
/// `ureq` is built with `rustls-no-provider` + `_ring` + `platform-verifier` and without
/// `rustls-webpki-roots`, so the default `RootCerts::WebPki` cannot be used: the first HTTPS
/// request would panic inside the worker thread (`WebPki is disabled. You need to explicitly
/// configure root certs on Agent`). Name the platform verifier explicitly — the OS checks each
/// certificate chain itself (same setup as `craft-update`) — and keep `Rustls`, whose `_ring`
/// feature falls back to the ring crypto provider when no process-wide one is set.
#[cfg(not(target_arch = "wasm32"))]
fn api_agent() -> ureq::Agent {
    use std::time::Duration;
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::Rustls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(Duration::from_secs(90))).http_status_as_error(false).build().into()
}

#[cfg(not(target_arch = "wasm32"))]
fn run_api_request(r: &ApiRequest) -> Reply {
    let agent = api_agent();
    let body = chat_request_body(&r.model, &r.system, &r.user);
    let mut req = agent.post(r.endpoint.as_str()).header("Content-Type", "application/json");
    let key = r.api_key.trim();
    if !key.is_empty() {
        req = req.header("Authorization", format!("Bearer {key}"));
    }
    match req.send(body) {
        Ok(mut res) => {
            let status = res.status().as_u16();
            let text = res.body_mut().read_to_string().unwrap_or_default();
            if !(200..300).contains(&status) {
                return Reply { ok: false, text: format!("{} HTTP {status}: {}", crate::i18n::t("API error"), error_detail(&text)) };
            }
            match extract_reply_text(&text) {
                Some(t) if !t.trim().is_empty() => Reply { ok: true, text: t },
                _ => Reply { ok: false, text: format!("{}: {}", crate::i18n::t("No message content in the API reply"), excerpt(&text, 240)) },
            }
        }
        Err(e) => Reply { ok: false, text: format!("{}: {e}", crate::i18n::t("API request failed")) },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_cli_request(c: &CliRequest) -> Reply {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let (prog, args) = split_command_line(&c.command);
    if prog.is_empty() {
        return Reply { ok: false, text: crate::i18n::t("Enter a CLI command (e.g. claude -p)").into() };
    }
    let full_prompt = format!("{}\n\n---\n사용자 요청: {}", c.system, c.user);
    let mut cmd = Command::new(&prog);
    cmd.args(&args).arg(&full_prompt).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(ch) => ch,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Reply {
                ok: false,
                text: crate::tf!("Local CLI not found: {program} — check it is installed (e.g. claude -p, codex exec)", program = prog),
            };
        }
        Err(e) => return Reply { ok: false, text: format!("{} (`{prog}`): {e}", crate::i18n::t("CLI failed to start")) },
    };
    let deadline = Instant::now() + Duration::from_secs(CLI_TIMEOUT_SECS);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Reply { ok: false, text: format!("{}: {e}", crate::i18n::t("CLI wait failed")) },
        }
    };
    let Some(_status) = status else {
        return Reply { ok: false, text: crate::tf!("The local CLI did not finish within {secs} s and was stopped", secs = CLI_TIMEOUT_SECS) };
    };
    let Ok(out) = child.wait_with_output() else {
        return Reply { ok: false, text: crate::i18n::t("CLI output could not be read").into() };
    };
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        return Reply { ok: false, text: format!("{} ({}): {}", crate::i18n::t("The CLI exited with an error"), out.status, excerpt(&stderr, 400)) };
    }
    if stdout.is_empty() {
        return Reply { ok: false, text: format!("{} {}", crate::i18n::t("The CLI printed nothing."), excerpt(&stderr, 300)) };
    }
    Reply { ok: true, text: stdout }
}

/// The message carried by a panic payload (`&str` or `String`), else a short stand-in.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown".to_string()
    }
}

/// Run one request, turning a panic in the worker into an error reply. Without this a panicking
/// worker drops the channel sender and the panel can only say "응답 없이 요청이 끝났습니다".
#[cfg(not(target_arch = "wasm32"))]
fn run_catching(run: impl FnOnce() -> Reply) -> Reply {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(reply) => reply,
        Err(payload) => Reply {
            ok: false,
            text: crate::tf!("The request stopped with an unexpected error: {message}", message = panic_message(payload.as_ref())),
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn execute_request(request: Request) -> Reply {
    run_catching(|| match request {
        Request::Api(r) => run_api_request(&r),
        Request::Cli(c) => run_cli_request(&c),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_request(request: Request) {
    let (tx, rx) = channel::<Reply>();
    if let Ok(mut slot) = REPLY_RX.lock() {
        *slot = Some(rx);
    }
    let language = request.language();
    std::thread::spawn(move || {
        let reply = crate::i18n::with_language(language, || execute_request(request));
        let _ = tx.send(reply);
    });
}

#[cfg(target_arch = "wasm32")]
fn spawn_request(_request: Request) {
    let (tx, rx) = channel::<Reply>();
    let _ = tx.send(Reply { ok: false, text: "The web build cannot call an API or a local CLI; paste a JSON plan manually instead.".to_string() });
    if let Ok(mut slot) = REPLY_RX.lock() {
        *slot = Some(rx);
    }
}

/// `GET {base_url}/models` with the same agent as chat requests (platform-verified TLS).
#[cfg(not(target_arch = "wasm32"))]
fn run_models_request(r: &ModelsRequest) -> ModelsReply {
    let agent = api_agent();
    let mut req = agent.get(r.url.as_str());
    let key = r.api_key.trim();
    if !key.is_empty() {
        req = req.header("Authorization", format!("Bearer {key}"));
    }
    match req.call() {
        Ok(mut res) => {
            let status = res.status().as_u16();
            let text = res.body_mut().read_to_string().unwrap_or_default();
            if !(200..300).contains(&status) {
                return ModelsReply {
                    ok: false,
                    ids: Vec::new(),
                    text: format!("{} HTTP {status}: {}", crate::i18n::t("API error"), error_detail(&text)),
                };
            }
            let ids = extract_model_ids(&text);
            if ids.is_empty() {
                return ModelsReply {
                    ok: false,
                    ids: Vec::new(),
                    text: format!("{}: {}", crate::i18n::t("No models in the API reply"), excerpt(&text, 240)),
                };
            }
            ModelsReply { ok: true, ids, text: String::new() }
        }
        Err(e) => ModelsReply { ok: false, ids: Vec::new(), text: format!("{}: {e}", crate::i18n::t("API request failed")) },
    }
}

/// Run the model-list request, turning a panic in the worker into an error reply.
#[cfg(not(target_arch = "wasm32"))]
fn run_models_catching(run: impl FnOnce() -> ModelsReply) -> ModelsReply {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(reply) => reply,
        Err(payload) => ModelsReply {
            ok: false,
            ids: Vec::new(),
            text: crate::tf!("The request stopped with an unexpected error: {message}", message = panic_message(payload.as_ref())),
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_models_request(request: ModelsRequest) {
    let (tx, rx) = channel::<ModelsReply>();
    if let Ok(mut slot) = MODELS_RX.lock() {
        *slot = Some(rx);
    }
    let language = request.language;
    std::thread::spawn(move || {
        let reply = crate::i18n::with_language(language, || run_models_catching(|| run_models_request(&request)));
        let _ = tx.send(reply);
    });
}

#[cfg(target_arch = "wasm32")]
fn spawn_models_request(_request: ModelsRequest) {
    let (tx, rx) = channel::<ModelsReply>();
    let _ = tx.send(ModelsReply {
        ok: false,
        ids: Vec::new(),
        text: "The web build cannot call an API or a local CLI; paste a JSON plan manually instead.".to_string(),
    });
    if let Ok(mut slot) = MODELS_RX.lock() {
        *slot = Some(rx);
    }
}

fn cancel_models_pending() {
    if let Ok(mut slot) = MODELS_RX.lock() {
        *slot = None;
    }
}

/// Ask the current preset's endpoint for its model names (`GET {base_url}/models`). Only the
/// current preset's own key slot (or its environment variables) is read.
fn fetch_models(st: &mut State, language: &'static str, env: &dyn Fn(&str) -> Option<String>) {
    st.error = None;
    if st.models_busy {
        return;
    }
    let base = st.base_url.trim().to_string();
    if base.is_empty() {
        st.error = Some(crate::i18n::t("Enter a Base URL").to_string());
        return;
    }
    let preset = preset_of(&st.preset);
    let resolved = resolve_api_key_with(preset, st.api_key(), env);
    if preset.needs_key && resolved.is_none() {
        let names = preset.env.join(" / ");
        st.error = Some(crate::tf!("API key missing. Type it in API Key or set an environment variable ({names}).", names = names));
        return;
    }
    let api_key = resolved.map(|(k, _)| k).unwrap_or_default();
    st.status = None;
    st.models.clear();
    st.models_base = base.clone();
    st.models_busy = true;
    spawn_models_request(ModelsRequest { url: models_endpoint(&base), api_key, language });
}

/// Take the next model-list reply from the background thread, if any. Never blocks.
fn poll_models(ctx: &egui::Context, st: &mut State) {
    let outcome = {
        let Ok(guard) = MODELS_RX.lock() else { return };
        match guard.as_ref() {
            None => return,
            Some(rx) => rx.try_recv(),
        }
    };
    match outcome {
        Ok(reply) => {
            cancel_models_pending();
            st.models_busy = false;
            if reply.ok {
                st.error = None;
                let count = reply.ids.len();
                st.models = reply.ids;
                st.status = Some(crate::tf!("Model list loaded: {count}", count = count));
            } else {
                st.error = Some(reply.text);
            }
            ctx.request_repaint();
        }
        Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
        Err(TryRecvError::Disconnected) => {
            cancel_models_pending();
            st.models_busy = false;
            st.error = Some(crate::i18n::t("The request ended without a reply").to_string());
        }
    }
}

/// The user message for one request. The `[빨간 펜 표시 영역]` block (the area the user marked on
/// the drawing) takes precedence over the automatic `[현재 도면 정보]` summary and is attached
/// whenever a marked area exists; without one, the summary goes in front while `include_context`
/// is on.
fn request_user_text(prompt: &str, drawing_info: Option<&str>, red_pen: Option<&str>, include_context: bool) -> String {
    let red = red_pen.map(str::trim).filter(|s| !s.is_empty());
    let info = drawing_info.map(str::trim).filter(|s| !s.is_empty());
    let block = red.or(if include_context { info } else { None });
    match block {
        Some(b) => format!("{b}\n\n[요청]\n{prompt}"),
        None => prompt.to_string(),
    }
}

/// A number as the drawing summary prints it: two decimals at most, no trailing zeros.
fn fmt_summary_num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// The KS sheet a frame in model space describes: size, scale, portrait, binding margin and the
/// sheet's bottom-left origin (the `paper` trim rectangle's low corner).
fn ks_sheet_summary(d: &cadcraft_doc::Drawing) -> Option<(cadcraft_engine::cmd::kspaper::KsSize, f64, bool, f64, f64, f64)> {
    use cadcraft_engine::cmd::kspaper;
    for e in d.model.iter() {
        if !kspaper::is_ks_entity(e) {
            continue;
        }
        let cadcraft_doc::EntityKind::LwPolyline(pl) = &e.kind else { continue };
        if !pl.closed {
            continue;
        }
        let Some((size, scale, portrait, margin)) = kspaper::read_sheet_tag(e) else { continue };
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        for v in &pl.vertices {
            x0 = x0.min(v.p.x);
            y0 = y0.min(v.p.y);
        }
        if x0.is_finite() && y0.is_finite() {
            return Some((size, scale, portrait, margin, x0, y0));
        }
    }
    None
}

/// Text snippet for the object list: whitespace collapsed, MTEXT paragraph breaks flattened,
/// cut to [`ENTITY_TEXT_CHARS`] characters with an ellipsis.
fn entity_snippet(raw: &str) -> String {
    let replaced = raw.replace("\\P", " ");
    let clean = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = clean.chars().take(ENTITY_TEXT_CHARS).collect();
    if clean.chars().count() > ENTITY_TEXT_CHARS {
        out.push('…');
    }
    out
}

/// Width × height of a polyline's vertices (0×0 when empty).
fn polyline_size(vertices: &[cadcraft_geom::PolyVertex]) -> (f64, f64) {
    if vertices.is_empty() {
        return (0.0, 0.0);
    }
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for v in vertices {
        min_x = min_x.min(v.p.x);
        min_y = min_y.min(v.p.y);
        max_x = max_x.max(v.p.x);
        max_y = max_y.max(v.p.y);
    }
    (max_x - min_x, max_y - min_y)
}

/// One line of the object-coordinate list: `Circle handle 1A · 중심 (50, 25) · Ø20`.
fn entity_coord_line(e: &cadcraft_doc::Entity) -> String {
    use cadcraft_doc::EntityKind;
    let h = e.handle.hex();
    match &e.kind {
        EntityKind::Circle(c) => format!(
            "Circle handle {h} · 중심 ({}, {}) · Ø{}",
            fmt_summary_num(c.center.x),
            fmt_summary_num(c.center.y),
            fmt_summary_num(2.0 * c.radius)
        ),
        EntityKind::Line(l) => format!(
            "Line handle {h} · ({}, {}) → ({}, {}) · 길이 {}",
            fmt_summary_num(l.a.x),
            fmt_summary_num(l.a.y),
            fmt_summary_num(l.b.x),
            fmt_summary_num(l.b.y),
            fmt_summary_num((l.b - l.a).len())
        ),
        EntityKind::Arc(a) => format!(
            "Arc handle {h} · 중심 ({}, {}) · r{} · {}°~{}°",
            fmt_summary_num(a.center.x),
            fmt_summary_num(a.center.y),
            fmt_summary_num(a.radius),
            fmt_summary_num(a.start.to_degrees().rem_euclid(360.0)),
            fmt_summary_num(a.end.to_degrees().rem_euclid(360.0))
        ),
        EntityKind::LwPolyline(pl) => {
            let (w, ht) = polyline_size(&pl.vertices);
            format!(
                "LwPolyline handle {h} · 꼭짓점 {}개 · {} · 크기 {}×{}",
                pl.vertices.len(),
                if pl.closed { "닫힘" } else { "열림" },
                fmt_summary_num(w),
                fmt_summary_num(ht)
            )
        }
        EntityKind::Text(t) => {
            let p = t.justify_point();
            format!("Text handle {h} · ({}, {}) · \"{}\"", fmt_summary_num(p.x), fmt_summary_num(p.y), entity_snippet(&t.value))
        }
        EntityKind::MText(m) => {
            format!("MText handle {h} · ({}, {}) · \"{}\"", fmt_summary_num(m.insert.x), fmt_summary_num(m.insert.y), entity_snippet(&m.contents))
        }
        other => format!("{} handle {h}", other.type_name()),
    }
}

/// The object-coordinate block of the drawing summary: the selected objects when there are any,
/// otherwise the first [`MAX_ENTITIES`] objects of model space — each with its handle and real
/// coordinates. Over the limit, a note says how many were left out and how to bring them in.
/// The drawing itself is read only — never a file path, a document title or a key.
fn entity_coordinate_block(d: &cadcraft_doc::Drawing, selected: &[cadcraft_doc::Handle]) -> Vec<String> {
    let chosen: Vec<&cadcraft_doc::Entity> = selected.iter().filter_map(|h| d.entity(*h)).map(|e| e.as_ref()).collect();
    let from_selection = !chosen.is_empty();
    let all: Vec<&cadcraft_doc::Entity> = if from_selection { chosen } else { d.model.iter().map(|e| e.as_ref()).collect() };
    if all.is_empty() {
        return Vec::new();
    }
    let total = all.len();
    let shown = total.min(MAX_ENTITIES);
    let source = if from_selection { format!("선택 {shown}개") } else { format!("모델 공간 {shown}개") };
    let of = if total > MAX_ENTITIES { format!(", 전체 {total}개 중") } else { String::new() };
    let mut out = vec![format!("- 객체 좌표 ({source}{of} — handle 로 move·copy·rotate·치수에 사용):")];
    for e in all.iter().take(MAX_ENTITIES) {
        out.push(format!("  - {}", entity_coord_line(e)));
    }
    if total > MAX_ENTITIES {
        out.push(format!("  - … 외 {}개 생략 (원하는 부분을 선택하면 그 객체 좌표를 우선 보냅니다)", total - MAX_ENTITIES));
    }
    out
}

/// A short, readable summary of the open drawing sent in front of a request: object count by
/// kind, the current layer and the first layers, the KS sheet (size, scale, origin), the dimension
/// style and the extents, how many objects are selected, and the real coordinates + handles of the
/// selected objects (or the first [`MAX_ENTITIES`] model-space objects). It reads the drawing
/// itself only — never a file path, the document title or a key.
fn drawing_summary(d: &cadcraft_doc::Drawing, selected: &[cadcraft_doc::Handle]) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("[현재 도면 정보 — 요청에 필요한 부분만 참고용으로 사용]\n".to_string());

    let total = d.model.iter().count();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in d.model.iter() {
        *counts.entry(e.kind.type_name()).or_default() += 1;
    }
    let mut by_kind: Vec<(&str, usize)> = counts.into_iter().collect();
    by_kind.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let shown: Vec<String> = by_kind.iter().take(SUMMARY_KINDS).map(|(name, n)| format!("{name} {n}")).collect();
    let rest_kinds = by_kind.len().saturating_sub(SUMMARY_KINDS);
    let kinds = if shown.is_empty() {
        String::new()
    } else if rest_kinds > 0 {
        format!(" ({}, … 외 {rest_kinds}종)", shown.join(", "))
    } else {
        format!(" ({})", shown.join(", "))
    };
    let cur_layer = d.header.str("CLAYER", "0");
    lines.push(format!("- 객체: 모델 공간 {total}개{kinds} · 현재 도면층: {cur_layer}"));

    let layers: Vec<&str> = d.layers.iter().map(|l| l.name.as_str()).collect();
    if !layers.is_empty() {
        let names: Vec<&str> = layers.iter().take(SUMMARY_LAYERS).copied().collect();
        let rest = layers.len().saturating_sub(SUMMARY_LAYERS);
        let tail = if rest > 0 { format!(", … 외 {rest}개") } else { String::new() };
        lines.push(format!("- 도면층 {}개: {}{tail}", layers.len(), names.join(", ")));
    }

    if let Some((size, scale, portrait, margin, ox, oy)) = ks_sheet_summary(d) {
        let (w, h) = size.mm();
        let (pw, ph) = if portrait { (h, w) } else { (w, h) };
        lines.push(format!(
            "- KS 도곽: {} {} · 척도 {} (scale {}) · 원점 ({}, {}) · 도면 크기 {}×{} mm · 왼쪽 여백 {} mm",
            size.label(),
            if portrait { "세로" } else { "가로" },
            cadcraft_engine::cmd::kspaper::scale_label(scale),
            fmt_summary_num(scale),
            fmt_summary_num(ox),
            fmt_summary_num(oy),
            fmt_summary_num(pw * scale),
            fmt_summary_num(ph * scale),
            fmt_summary_num(margin)
        ));
    } else {
        lines.push("- KS 도곽: 없음".to_string());
    }

    let dimstyle = d.header.str("DIMSTYLE", "");
    let dimscale = d.header.f64("DIMSCALE", 1.0);
    if dimstyle.is_empty() {
        lines.push(format!("- 치수 스타일: Standard · DIMSCALE {}", fmt_summary_num(dimscale)));
    } else {
        lines.push(format!("- 치수 스타일: {dimstyle} · DIMSCALE {}", fmt_summary_num(dimscale)));
    }

    let ext = d.extents(&cadcraft_doc::Space::Model);
    let range = if ext.is_empty() {
        "없음".to_string()
    } else {
        format!(
            "{} × {} ({}, {})~({}, {})",
            fmt_summary_num(ext.width()),
            fmt_summary_num(ext.height()),
            fmt_summary_num(ext.min.x),
            fmt_summary_num(ext.min.y),
            fmt_summary_num(ext.max.x),
            fmt_summary_num(ext.max.y)
        )
    };
    lines.push(format!("- 선택: {}개 · 전체 범위: {range}", selected.len()));
    lines.extend(entity_coordinate_block(d, selected));
    lines.join("\n")
}

// ---------- red pen area marking ----------

/// One freehand red-pen stroke over the drawing: world points in pointer order, plus the world
/// padding (six screen points at the zoom the stroke was drawn at) that lets a thin stroke catch
/// the objects it circles. Memory only — never a drawing entity or an undo step.
#[derive(Clone, Debug, PartialEq)]
struct RedPenStroke {
    points: Vec<Vec2>,
    pad: f64,
}

impl RedPenStroke {
    /// The box of the stroke's own points (no padding).
    fn raw_bounds(&self) -> Bounds2 {
        stroke_bounds(&self.points)
    }

    /// The box the stroke marks: its points' box expanded by [`Self::pad`].
    fn region(&self) -> Bounds2 {
        let b = self.raw_bounds();
        if b.is_empty() { b } else { b.expand(self.pad.max(0.0)) }
    }
}

/// The box of a stroke's world points (`Bounds2::EMPTY` for no points).
fn stroke_bounds(points: &[Vec2]) -> Bounds2 {
    Bounds2::from_points(points.iter().copied())
}

/// The box covering every finished stroke's points (no padding), or `None` without strokes.
fn red_pen_area_bounds(strokes: &[RedPenStroke]) -> Option<Bounds2> {
    let mut b = Bounds2::EMPTY;
    for s in strokes {
        let sb = s.raw_bounds();
        if !sb.is_empty() {
            b = if b.is_empty() { sb } else { b.union(&sb) };
        }
    }
    (!b.is_empty()).then_some(b)
}

/// Model-space objects whose box meets (crosses or lies inside) any red-pen stroke region, in
/// model order. The drawing is read only — nothing is changed, selected or added to Undo.
fn red_pen_handles(d: &cadcraft_doc::Drawing, strokes: &[RedPenStroke]) -> Vec<cadcraft_doc::Handle> {
    let regions: Vec<Bounds2> = strokes.iter().map(RedPenStroke::region).filter(|b| !b.is_empty()).collect();
    if regions.is_empty() {
        return Vec::new();
    }
    let mut cache = cadcraft_doc::BlockBoundsCache::default();
    let mut out = Vec::new();
    for e in d.model.iter() {
        let b = cadcraft_doc::entity_bounds_cached(d, e, 0, &mut cache);
        if !b.is_empty() && regions.iter().any(|r| r.intersects(&b)) {
            out.push(e.handle);
        }
    }
    out
}

/// The `(min_x, min_y)~(max_x, max_y)` text of a box as the summary prints numbers.
fn bounds_text(b: &Bounds2) -> String {
    format!("({}, {})~({}, {})", fmt_summary_num(b.min.x), fmt_summary_num(b.min.y), fmt_summary_num(b.max.x), fmt_summary_num(b.max.y))
}

/// The one-line badge under the Red Pen button: the marked area's box and how many objects it
/// catches (`count` comes from [`red_pen_handles`]).
fn red_pen_badge(strokes: &[RedPenStroke], count: usize) -> Option<String> {
    let b = red_pen_area_bounds(strokes)?;
    Some(crate::tf!(
        "Red pen area: {count} objects selected · ({x1}, {y1})~({x2}, {y2})",
        count = count,
        x1 = fmt_summary_num(b.min.x),
        y1 = fmt_summary_num(b.min.y),
        x2 = fmt_summary_num(b.max.x),
        y2 = fmt_summary_num(b.max.y)
    ))
}

/// The `[빨간 펜 표시 영역]` block attached in front of a request: the marked area's coordinates and
/// the real coordinates + handles of the model-space objects inside it (at most [`MAX_ENTITIES`],
/// the rest counted as omitted). The drawing only — never a file path, a document title or a key.
fn red_pen_block(d: &cadcraft_doc::Drawing, strokes: &[RedPenStroke]) -> Option<String> {
    let areas: Vec<Bounds2> = strokes.iter().map(RedPenStroke::raw_bounds).filter(|b| !b.is_empty()).collect();
    if areas.is_empty() {
        return None;
    }
    let mut lines =
        vec!["[빨간 펜 표시 영역 — 사용자가 도면 위에 빨간 펜으로 표시한 영역. 이 영역 안 객체만 대상으로 수정·치수 기입·이동]".to_string()];
    if areas.len() == 1 {
        lines.push(format!("- 표시 영역: {}", bounds_text(&areas[0])));
    } else {
        let list: Vec<String> = areas.iter().map(bounds_text).collect();
        lines.push(format!("- 표시 영역 {}곳: {}", areas.len(), list.join(", ")));
    }
    let handles = red_pen_handles(d, strokes);
    let total = handles.len();
    lines.push(format!("- 영역 안 객체: {total}개"));
    if total == 0 {
        lines.push("- 영역 안에 객체가 없습니다 (치수를 새로 넣을 위치는 위 영역 좌표를 기준으로 계산하세요)".to_string());
    } else {
        let shown = total.min(MAX_ENTITIES);
        lines.push(format!("- 객체 좌표 (빨간 펜 영역 {shown}개 — handle 로 move·copy·rotate·치수에 사용):"));
        for h in handles.iter().take(MAX_ENTITIES) {
            if let Some(e) = d.entity(*h) {
                lines.push(format!("  - {}", entity_coord_line(e.as_ref())));
            }
        }
        if total > MAX_ENTITIES {
            lines.push(format!("  - … 외 {}개 생략 (영역을 더 좁혀 다시 표시하면 그 객체를 우선 보냅니다)", total - MAX_ENTITIES));
        }
    }
    Some(lines.join("\n"))
}

/// Red pen input on the drawing canvas (called from `canvas::show` before the canvas handles its
/// presses). While the pen is on in the open panel and in model space: a left-button drag adds a
/// world-space freehand stroke and Esc leaves the pen mode. Returns `true` while the pen owns the
/// pointer so the canvas does not pick, open a selection window or feed a running command — the
/// drawing and its undo stack are never touched.
pub(crate) fn red_pen_canvas(app: &mut CadApp, ui: &egui::Ui, xf: &crate::canvas::Xf, rect: Rect) -> bool {
    let ctx = ui.ctx();
    let Some(mut st) = temp::<State>(ctx, STATE_KEY) else { return false };
    if !st.open || !st.red_pen_on || app.session.layout_space() != cadcraft_doc::Space::Model {
        return false;
    }
    // Esc leaves the red pen mode and is not left for the command line.
    if !crate::keys::recording(ctx) && crate::framework::escape_pressed(ctx) {
        st.red_pen_on = false;
        st.red_pen_current.clear();
        st.red_pen_pad = 0.0;
        set_temp(ctx, STATE_KEY, st);
        app.canvas.esc_used = true;
        return false;
    }
    let scale = xf.scale.max(1e-12);
    let events = ctx.input(|i| i.events.clone());
    let mut changed = false;
    for ev in events {
        match ev {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers, .. }
                if modifiers.is_none() && rect.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
            {
                st.red_pen_current.clear();
                st.red_pen_current.push(xf.to_world(pos));
                st.red_pen_pad = RED_PEN_PAD_PX / scale;
                changed = true;
            }
            egui::Event::PointerMoved(pos) => {
                if let Some(last) = st.red_pen_current.last().copied()
                    && rect.contains(pos)
                {
                    let w = xf.to_world(pos);
                    if (w - last).len() * scale >= RED_PEN_MIN_POINT_PX {
                        st.red_pen_current.push(w);
                        changed = true;
                    }
                }
            }
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, .. } => {
                if st.red_pen_current.is_empty() {
                    continue;
                }
                if rect.contains(pos) {
                    let w = xf.to_world(pos);
                    if st.red_pen_current.last().is_some_and(|last| (w - *last).len() * scale >= RED_PEN_MIN_POINT_PX) {
                        st.red_pen_current.push(w);
                    }
                }
                let points = std::mem::take(&mut st.red_pen_current);
                let b = stroke_bounds(&points);
                let span_px = if b.is_empty() { 0.0 } else { b.width().hypot(b.height()) * scale };
                // A press released without dragging is a stray click: it marks nothing.
                if span_px >= RED_PEN_MIN_DRAG_PX {
                    st.red_pen_strokes.push(RedPenStroke { points, pad: st.red_pen_pad });
                    st.red_pen_updated();
                }
                st.red_pen_pad = 0.0;
                changed = true;
            }
            _ => {}
        }
    }
    // A button let go where we did not see it (outside the window) leaves no half stroke.
    if !st.red_pen_current.is_empty() && !ctx.input(|i| i.pointer.primary_down()) {
        st.red_pen_current.clear();
        st.red_pen_pad = 0.0;
        changed = true;
    }
    if changed {
        set_temp(ctx, STATE_KEY, st);
    }
    true
}

/// Paint the red pen over the drawing (called from `paint_canvas`): each stroke as a translucent
/// red polyline and its marked area as a thin see-through box. World points go through the view
/// transform every frame, so the marking follows zoom, pan and twist. Screen overlay only.
pub(crate) fn red_pen_paint(app: &CadApp, ctx: &egui::Context, painter: &egui::Painter, xf: &crate::canvas::Xf) {
    if app.session.layout_space() != cadcraft_doc::Space::Model {
        return;
    }
    let Some(st) = temp::<State>(ctx, STATE_KEY) else { return };
    if !st.open || (st.red_pen_strokes.is_empty() && st.red_pen_current.is_empty()) {
        return;
    }
    let line = Stroke::new(3.0, RED_PEN_LINE);
    let box_stroke = Stroke::new(1.0, RED_PEN_BOX);
    let current = RedPenStroke { points: st.red_pen_current.clone(), pad: st.red_pen_pad };
    for stroke in st.red_pen_strokes.iter().chain(std::iter::once(&current)) {
        let region = stroke.region();
        if !region.is_empty() {
            let corners = region.corners().map(|p| xf.to_screen(p));
            painter.add(egui::Shape::convex_polygon(corners.to_vec(), RED_PEN_FILL, box_stroke));
        }
        if stroke.points.len() >= 2 {
            let points: Vec<Pos2> = stroke.points.iter().map(|p| xf.to_screen(*p)).collect();
            painter.add(egui::Shape::line(points, line));
        }
    }
}

fn begin_request(st: &mut State, prompt: String, request: Request) {
    st.history.push(ChatEntry::user(&prompt));
    st.proposal = None;
    st.prompt.clear();
    st.busy = true;
    spawn_request(request);
}

/// Send the prompt through the current connection mode. Validation errors land in `st.error`
/// without touching the network or the drawing. `drawing_info` is the current-drawing summary
/// (see [`drawing_summary`]); it goes in front of the request only while `include_context` is on.
fn submit_with_env(st: &mut State, language: &'static str, env: &dyn Fn(&str) -> Option<String>, drawing_info: Option<&str>, red_pen: Option<&str>) {
    st.error = None;
    st.status = None;
    if st.busy {
        return;
    }
    let prompt = st.prompt.trim().to_string();
    if prompt.is_empty() {
        st.error = Some(crate::i18n::t("Enter a request first").to_string());
        return;
    }
    let user = request_user_text(&prompt, drawing_info, red_pen, st.include_context);
    match st.mode {
        ConnectionMode::Mcp => {
            st.status = Some(crate::i18n::t("MCP mode connects external tools; no request is sent from here").to_string());
        }
        ConnectionMode::Api => {
            let base = st.base_url.trim().to_string();
            let model = st.model.trim().to_string();
            if base.is_empty() {
                st.error = Some(crate::i18n::t("Enter a Base URL").to_string());
                return;
            }
            if model.is_empty() {
                st.error = Some(crate::i18n::t("Enter a model name").to_string());
                return;
            }
            let preset = preset_of(&st.preset);
            let resolved = resolve_api_key_with(preset, st.api_key(), env);
            if preset.needs_key && resolved.is_none() {
                let names = preset.env.join(" / ");
                st.error = Some(crate::tf!("API key missing. Type it in API Key or set an environment variable ({names}).", names = names));
                return;
            }
            let api_key = resolved.map(|(k, _)| k).unwrap_or_default();
            let request =
                Request::Api(ApiRequest { endpoint: chat_endpoint(&base), model, api_key, system: SYSTEM_PROMPT.to_string(), user, language });
            begin_request(st, prompt, request);
        }
        ConnectionMode::Cli => {
            let command = st.cli_command.trim().to_string();
            if command.is_empty() {
                st.error = Some(crate::i18n::t("Enter a CLI command (e.g. claude -p)").to_string());
                return;
            }
            let request = Request::Cli(CliRequest { command, system: SYSTEM_PROMPT.to_string(), user, language });
            begin_request(st, prompt, request);
        }
    }
}

fn submit(st: &mut State, language: &'static str, drawing_info: Option<&str>, red_pen: Option<&str>) {
    submit_with_env(st, language, &env_lookup, drawing_info, red_pen);
}

/// A reply arrived: store it in the history and turn it into a proposal (never auto-run).
fn handle_reply(st: &mut State, reply: Reply) {
    st.busy = false;
    if !reply.ok {
        st.error = Some(reply.text.clone());
        st.status = None;
        st.history.push(ChatEntry::note(&format!("{}: {}", crate::i18n::t("Error"), reply.text)));
        return;
    }
    st.history.push(ChatEntry::assistant(&reply.text));
    match cadcraft_engine::cmd::ksai::parse_plan_text(&reply.text) {
        Ok(plan) => {
            st.proposal = Some(plan);
            st.error = None;
            st.status = Some(crate::i18n::t("Plan ready — review the preview and accept or reject").to_string());
        }
        Err(e) => {
            st.proposal = None;
            st.error = Some(e);
            st.status = None;
        }
    }
}

/// Take the next reply from the background thread, if any. Never blocks.
fn poll_reply(ctx: &egui::Context, st: &mut State) {
    let outcome = {
        let Ok(guard) = REPLY_RX.lock() else { return };
        match guard.as_ref() {
            None => return,
            Some(rx) => rx.try_recv(),
        }
    };
    match outcome {
        Ok(reply) => {
            cancel_pending();
            handle_reply(st, reply);
            ctx.request_repaint();
        }
        Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
        Err(TryRecvError::Disconnected) => {
            cancel_pending();
            st.busy = false;
            st.error = Some(crate::i18n::t("The request ended without a reply").to_string());
        }
    }
}

/// Accept: run the reviewed plan through `ksai` (one undo group). On failure the engine has rolled
/// the whole turn back; the plan goes to the manual JSON box so it can be edited and retried.
fn accept_proposal(app: &mut CadApp, st: &mut State) {
    let Some(plan) = st.proposal.clone() else { return };
    let steps: Vec<Value> = plan.steps.iter().map(cadcraft_engine::cmd::ksai::AiStep::to_json).collect();
    match app.run("ksai", json!({ "steps": steps })) {
        Ok(v) => {
            let msg = v.get("message").and_then(Value::as_str).unwrap_or("").to_string();
            st.status = Some(msg.clone());
            st.error = None;
            st.history.push(ChatEntry::note(&msg));
            st.proposal = None;
        }
        Err(e) => {
            st.error = Some(e);
            st.status = None;
            let json = plan.to_json();
            st.manual_json = serde_json::to_string_pretty(&json).unwrap_or_else(|_| json.to_string());
            st.manual_open = true;
            st.proposal = None;
        }
    }
}

/// The AI assistant palette, drawn from `CadApp::draw` on the right edge when open.
pub(crate) fn palette(app: &mut CadApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let want = OPEN_REQUEST.swap(false, Ordering::Relaxed);
    if want && app.session.doc().is_ok() {
        super::ks_parts::close(&ctx);
        super::ks_calc::close(&ctx);
        super::ks_detail::close(&ctx);
        super::ks_title::close(&ctx);
        let uid = drawing_uid(app);
        let generation = AI_GEN.load(Ordering::Relaxed);
        let existing = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid);
        match existing {
            Some(mut st) => {
                st.open = true;
                st.error = None;
                set_temp(&ctx, STATE_KEY, st);
            }
            None => {
                // A reply still on its way belongs to the earlier drawing (or a closed panel).
                cancel_pending();
                cancel_models_pending();
                AI_GEN.fetch_add(1, Ordering::Relaxed);
                let mut st = State::new(AI_GEN.load(Ordering::Relaxed), uid, &app.ui.ks_ai);
                st.open = true;
                set_temp(&ctx, STATE_KEY, st);
            }
        }
    }
    let uid = drawing_uid(app);
    let generation = AI_GEN.load(Ordering::Relaxed);
    let Some(mut st) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation == generation && s.uid == uid && s.open) else {
        // The drawing changed under an open panel: drop any reply meant for the old drawing, and
        // its red-pen markings with it.
        if let Some(mut stale) = temp::<State>(&ctx, STATE_KEY).filter(|s| s.generation != generation || s.uid != uid) {
            cancel_pending();
            cancel_models_pending();
            if stale.open || stale.red_pen_touched() {
                stale.open = false;
                stale.busy = false;
                stale.red_pen_clear();
                set_temp(&ctx, STATE_KEY, stale);
            }
        }
        return;
    };
    if app.session.doc().is_err() {
        st.open = false;
        st.red_pen_clear();
        set_temp(&ctx, STATE_KEY, st);
        return;
    }

    poll_reply(&ctx, &mut st);
    poll_models(&ctx, &mut st);

    // The badge under the Red Pen button: how many model-space objects the marked area catches,
    // cached for one (drawing revision, stroke generation).
    let red_pen_badge_text: Option<String> = if st.red_pen_has_area()
        && let Ok(d) = app.session.doc()
    {
        let rev = app.session.state().map(|s| s.revision).unwrap_or(0);
        let fresh = matches!(&st.red_pen_cache, Some((r, g, _)) if *r == rev && *g == st.red_pen_gen);
        if !fresh {
            let handles = red_pen_handles(d, &st.red_pen_strokes);
            st.red_pen_cache = Some((rev, st.red_pen_gen, handles));
        }
        let count = st.red_pen_cache.as_ref().map_or(0, |c| c.2.len());
        red_pen_badge(&st.red_pen_strokes, count)
    } else {
        None
    };

    let t = Tokens::get();
    let mut close_clicked = false;
    let mut send_clicked = false;
    let mut models_clicked = false;
    let mut model_pick: Option<String> = None;
    let mut mode_clicked: Option<ConnectionMode> = None;
    let mut preset_clicked: Option<usize> = None;
    let mut chip_clicked: Option<usize> = None;
    let mut accept_clicked = false;
    let mut reject_clicked = false;
    let mut preview_clicked = false;
    let mut clear_clicked = false;
    let mut copy_clicked = false;
    let mut red_pen_clicked = false;
    let mut red_pen_clear_clicked = false;

    egui::Panel::right("cc_ks_ai")
        .exact_size(PALETTE_WIDTH)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(PALETTE_MARGIN_X, 8)))
        .show(ui, |ui| {
            let inner_w = (PALETTE_WIDTH - 2.0 * f32::from(PALETTE_MARGIN_X)).max(120.0);
            let min = ui.cursor().min;
            ui.expand_to_include_rect(egui::Rect::from_min_size(min, vec2(inner_w, 0.0)));
            ui.set_width_range(inner_w..=inner_w);

            // Header.
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("AI Drawing Assistant")).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = ui.small_button("×").on_hover_text(crate::i18n::t("Close"));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), crate::i18n::t("Close")));
                    if resp.clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.separator();

            // A pending proposal keeps its accept/reject bar pinned to the bottom of the panel:
            // the bar is laid out first (bottom-up), and the rest of the panel fills the space
            // above it in a ScrollArea, so a long plan or a short window can never push the
            // buttons off screen.
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                if let Some(plan) = &st.proposal {
                    let gap = ui.spacing().item_spacing.x;
                    let button_w = ((inner_w - gap) / 2.0).max(60.0);
                    ui.allocate_ui_with_layout(vec2(inner_w, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let reject = egui::Button::new(RichText::new(crate::i18n::t("Reject (cancel)")).small()).min_size(vec2(button_w, 30.0));
                        if ui.add(reject).clicked() {
                            reject_clicked = true;
                        }
                        let accept = egui::Button::new(RichText::new(crate::i18n::t("Accept (run on drawing)")).strong().color(Color32::WHITE))
                            .fill(ACTIVE_BLUE)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(button_w, 30.0));
                        if ui.add(accept).clicked() {
                            accept_clicked = true;
                        }
                    });
                    let summary = crate::tf!("Execution plan: {steps} steps · one Ctrl+Z reverts the whole turn", steps = plan.steps.len());
                    ui.label(RichText::new(summary).small().weak());
                    ui.separator();
                    ui.add_space(2.0);
                }

                let body_h = ui.available_height().max(0.0);
                ui.allocate_ui_with_layout(vec2(inner_w, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("ks_ai_body").auto_shrink([false, false]).show(ui, |ui| {
                        // Connection mode tabs.
                        ui.label(RichText::new(crate::i18n::t("Connection")).weak());
                        ui.horizontal(|ui| {
                            for mode in [ConnectionMode::Api, ConnectionMode::Cli, ConnectionMode::Mcp] {
                                let active = st.mode == mode;
                                let text = RichText::new(crate::i18n::t(mode.label())).color(if active { Color32::WHITE } else { t.text });
                                let button = egui::Button::new(text)
                                    .fill(if active { ACTIVE_BLUE } else { t.control })
                                    .stroke(Stroke::NONE)
                                    .min_size(vec2(0.0, 24.0));
                                if ui.add(button).clicked() && !active {
                                    mode_clicked = Some(mode);
                                }
                            }
                        });
                        ui.add_space(4.0);

                        match st.mode {
                            ConnectionMode::Api => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                    for (i, p) in PRESETS.iter().enumerate() {
                                        let active = st.preset == p.key;
                                        let text = RichText::new(crate::i18n::t(p.label)).color(if active { Color32::WHITE } else { t.text });
                                        let button = egui::Button::new(text)
                                            .fill(if active { ACTIVE_BLUE } else { t.control })
                                            .stroke(Stroke::NONE)
                                            .min_size(vec2(0.0, 22.0));
                                        if ui.add(button).on_hover_text(crate::i18n::t(p.hint)).clicked() && !active {
                                            preset_clicked = Some(i);
                                        }
                                    }
                                });
                                let preset = preset_of(&st.preset);
                                ui.label(RichText::new(crate::i18n::t(preset.hint)).small().weak());
                                ui.add_space(2.0);
                                ui.label(RichText::new(crate::i18n::t("Base URL")).weak());
                                ui.add(egui::TextEdit::singleline(&mut st.base_url).desired_width(inner_w).hint_text(preset.base_url));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(crate::i18n::t("Model name")).weak());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let list_label = if st.models_busy { crate::i18n::t("Loading...") } else { crate::i18n::t("List") };
                                        let resp = ui
                                            .add_enabled(!st.models_busy, egui::Button::new(RichText::new(list_label).small()))
                                            .on_hover_text(crate::i18n::t("Load model names from the endpoint (/models)"));
                                        if resp.clicked() {
                                            models_clicked = true;
                                        }
                                    });
                                });
                                ui.add(egui::TextEdit::singleline(&mut st.model).desired_width(inner_w).hint_text(preset.model));
                                if !st.models.is_empty() && st.models_base == st.base_url.trim() {
                                    let shown = if st.model.trim().is_empty() { crate::i18n::t("Choose from the list") } else { st.model.trim() };
                                    egui::ComboBox::from_id_salt("ks_ai_model_list").selected_text(shown).width(inner_w).show_ui(ui, |ui| {
                                        egui::ScrollArea::vertical().id_salt("ks_ai_model_list_scroll").max_height(220.0).show(ui, |ui| {
                                            for id in &st.models {
                                                if ui.selectable_label(st.model.trim() == id.as_str(), id.as_str()).clicked() {
                                                    model_pick = Some(id.clone());
                                                }
                                            }
                                        });
                                    });
                                }
                                ui.label(RichText::new(crate::i18n::t("API Key")).weak());
                                let key_hint = preset.env.first().copied().unwrap_or("");
                                ui.add(egui::TextEdit::singleline(st.api_key_slot()).desired_width(inner_w).password(true).hint_text(key_hint));
                                let (status, ok) = key_status(preset, st.api_key(), &env_lookup);
                                ui.label(RichText::new(status).small().color(if ok { OK_GREEN } else { t.warn }));
                                ui.label(RichText::new(crate::i18n::t("API key is not saved to the drawing or settings")).small().weak());
                            }
                            ConnectionMode::Cli => {
                                ui.label(RichText::new(crate::i18n::t("CLI command")).weak());
                                ui.add(
                                    egui::TextEdit::singleline(&mut st.cli_command)
                                        .desired_width(inner_w)
                                        .hint_text(crate::i18n::t("e.g. claude -p or codex exec (60 s timeout)")),
                                );
                                ui.label(
                                    RichText::new(crate::i18n::t("The prompt is passed as the last argument; stdout should contain the JSON plan"))
                                        .small()
                                        .weak(),
                                );
                            }
                            ConnectionMode::Mcp => {
                                ui.label(RichText::new(crate::i18n::t("MCP setup")).weak());
                                ui.label(
                                    RichText::new(crate::i18n::t("Add this to an external AI tool's MCP settings to control this window"))
                                        .small()
                                        .weak(),
                                );
                                ui.add_space(2.0);
                                egui::Frame::NONE
                                    .fill(t.field)
                                    .stroke(Stroke::new(1.0, t.border))
                                    .corner_radius(4.0)
                                    .inner_margin(egui::Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.add(egui::Label::new(RichText::new(mcp_snippet()).monospace().small().color(t.text)).selectable(true));
                                    });
                                ui.add_space(2.0);
                                let copy_label = if st.copied { crate::i18n::t("Copied") } else { crate::i18n::t("Copy") };
                                if ui.button(copy_label).clicked() {
                                    copy_clicked = true;
                                }
                            }
                        }

                        // Red pen: circle an area on the drawing; only its objects go with the
                        // request (a screen overlay — the drawing is never changed).
                        if st.mode != ConnectionMode::Mcp {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let pen_text = RichText::new(crate::i18n::t("Red Pen")).color(if st.red_pen_on { Color32::WHITE } else { t.text });
                                let pen = egui::Button::new(pen_text)
                                    .fill(if st.red_pen_on { ACTIVE_BLUE } else { t.control })
                                    .stroke(Stroke::NONE)
                                    .min_size(vec2(0.0, 22.0));
                                if ui
                                    .add(pen)
                                    .on_hover_text(crate::i18n::t(
                                        "Drag on the drawing with the left button to circle an area — only the objects inside are sent with the request",
                                    ))
                                    .clicked()
                                {
                                    red_pen_clicked = true;
                                }
                                if st.red_pen_has_area()
                                    && ui.add(egui::Button::new(RichText::new(crate::i18n::t("Clear")).small())).clicked()
                                {
                                    red_pen_clear_clicked = true;
                                }
                            });
                            if let Some(badge) = &red_pen_badge_text {
                                ui.label(RichText::new(badge.as_str()).small().color(t.warn));
                            }
                            if st.red_pen_on && !st.red_pen_has_area() {
                                ui.label(
                                    RichText::new(crate::i18n::t("Drag on the drawing with the left button; Esc leaves the red pen")).small().weak(),
                                );
                            }
                        }

                        // Prompt box, quick chips and send button (API and local CLI modes).
                        if st.mode != ConnectionMode::Mcp {
                            ui.add_space(4.0);
                            ui.label(RichText::new(crate::i18n::t("Request")).weak());
                            ui.add(
                                egui::TextEdit::multiline(&mut st.prompt)
                                    .desired_width(inner_w)
                                    .desired_rows(3)
                                    .hint_text(crate::i18n::t("e.g. Draw an A3 sheet with a title block and three flange circles")),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                for (i, (label, _)) in QUICK_CHIPS.iter().enumerate() {
                                    let button = egui::Button::new(RichText::new(crate::i18n::t(label)).small()).min_size(vec2(0.0, 22.0));
                                    if ui.add(button).clicked() {
                                        chip_clicked = Some(i);
                                    }
                                }
                            });
                            ui.add(egui::Checkbox::new(
                                &mut st.include_context,
                                RichText::new(crate::i18n::t("Include current drawing info")).small(),
                            ))
                            .on_hover_text(crate::i18n::t("Send a short summary of the open drawing with the request"));
                            ui.add_space(3.0);
                            let send_label = if st.busy { crate::i18n::t("Waiting for the reply...") } else { crate::i18n::t("Send request") };
                            let send = egui::Button::new(RichText::new(send_label).strong().color(Color32::WHITE))
                                .fill(ACTIVE_BLUE)
                                .stroke(Stroke::NONE)
                                .min_size(vec2(inner_w, 30.0));
                            if ui.add_enabled(!st.busy, send).clicked() {
                                send_clicked = true;
                            }
                            if st.busy {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new(crate::i18n::t("Waiting for the reply...")).small().weak());
                                });
                            }
                        }

                        if let Some(status) = &st.status {
                            ui.label(RichText::new(status.as_str()).small().color(OK_GREEN));
                        }
                        if let Some(err) = &st.error {
                            ui.label(RichText::new(err.as_str()).small().color(t.warn));
                        }

                        // Proposal review: nothing is applied until the user accepts.
                        if let Some(plan) = &st.proposal {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.label(RichText::new(crate::i18n::t("Proposal — not applied yet")).strong().color(t.text));
                            ui.label(
                                RichText::new(crate::i18n::t("Accepting runs every step as one undo group: one Ctrl+Z reverts the whole turn."))
                                    .small()
                                    .weak(),
                            );
                            egui::Frame::NONE
                                .fill(t.field)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    for (i, step) in plan.steps.iter().enumerate() {
                                        ui.add(
                                            egui::Label::new(RichText::new(format!("{}. {}", i + 1, step.label)).strong().small().color(t.text))
                                                .selectable(false),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("{} {}", step.cmd, compact_params(&step.params, 150)))
                                                    .monospace()
                                                    .small()
                                                    .color(t.text),
                                            )
                                            .selectable(false),
                                        );
                                        ui.add_space(2.0);
                                    }
                                });
                        }

                        // Manual JSON plan: usable with no API key or CLI at all.
                        ui.add_space(4.0);
                        ui.separator();
                        let manual_text = RichText::new(crate::i18n::t("Paste JSON plan manually")).strong().color(if st.manual_open {
                            Color32::WHITE
                        } else {
                            t.text
                        });
                        let manual = egui::Button::new(manual_text)
                            .fill(if st.manual_open { ACTIVE_BLUE } else { t.control })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(inner_w, 24.0));
                        if ui.add(manual).clicked() {
                            st.manual_open = !st.manual_open;
                        }
                        if st.manual_open {
                            ui.label(
                                RichText::new(crate::i18n::t("Try it without an API key: paste a JSON plan and preview it first")).small().weak(),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut st.manual_json)
                                    .desired_width(inner_w)
                                    .desired_rows(4)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("[{\"cmd\":\"line\",\"params\":{\"points\":[[0,0],[100,0]]},\"label\":\"top edge\"}]"),
                            );
                            if ui.button(crate::i18n::t("Preview plan")).clicked() {
                                preview_clicked = true;
                            }
                        }

                        // Conversation history (current session only).
                        ui.add_space(4.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::i18n::t("Conversation")).strong().color(t.text));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(crate::i18n::t("Clear chat")).clicked() {
                                    clear_clicked = true;
                                }
                            });
                        });
                        if st.history.is_empty() {
                            ui.label(RichText::new(crate::i18n::t("No messages yet")).small().weak());
                        } else {
                            let start = st.history.len().saturating_sub(HISTORY_SHOWN);
                            egui::ScrollArea::vertical().id_salt("ks_ai_history").max_height(160.0).show(ui, |ui| {
                                for entry in &st.history[start..] {
                                    let who = match entry.role {
                                        ChatRole::User => crate::i18n::t("You"),
                                        ChatRole::Assistant => "AI",
                                        ChatRole::Note => crate::i18n::t("Note"),
                                    };
                                    let color = if entry.role == ChatRole::Note { t.warn } else { t.text };
                                    ui.add(egui::Label::new(RichText::new(format!("{who}: {}", entry.text)).small().color(color)).selectable(false));
                                }
                            });
                        }
                    });
                });
            });
        });

    // Apply the actions collected during the frame.
    if let Some(mode) = mode_clicked {
        st.mode = mode;
        st.error = None;
        st.status = None;
    }
    if let Some(i) = preset_clicked
        && let Some(p) = PRESETS.get(i)
    {
        st.preset = p.key.to_string();
        st.base_url = p.base_url.to_string();
        st.model = p.model.to_string();
        st.error = None;
        // A model list fetched for the earlier endpoint does not belong to this one.
        st.models.clear();
        st.models_base.clear();
        st.models_busy = false;
        cancel_models_pending();
    }
    if let Some(id) = model_pick {
        st.model = id;
    }
    if models_clicked {
        fetch_models(&mut st, app.language(), &env_lookup);
    }
    if let Some(i) = chip_clicked
        && let Some((_, text)) = QUICK_CHIPS.get(i)
    {
        st.prompt = (*text).to_string();
    }
    if copy_clicked {
        ctx.copy_text(mcp_snippet().to_string());
        st.copied = true;
    }
    if clear_clicked {
        st.history.clear();
        st.proposal = None;
        st.status = None;
        st.error = None;
        st.copied = false;
    }
    if preview_clicked {
        match cadcraft_engine::cmd::ksai::parse_plan_text(&st.manual_json) {
            Ok(plan) => {
                st.proposal = Some(plan);
                st.error = None;
                st.status = Some(crate::i18n::t("Plan ready — review the preview and accept or reject").to_string());
            }
            Err(e) => {
                st.proposal = None;
                st.error = Some(e);
                st.status = None;
            }
        }
    }
    if red_pen_clicked {
        st.red_pen_on = !st.red_pen_on;
        st.red_pen_current.clear();
        st.red_pen_pad = 0.0;
    }
    if red_pen_clear_clicked {
        st.red_pen_clear();
    }
    if send_clicked {
        let selection = app.session.selection();
        let (info, red) = match app.session.doc() {
            Ok(d) => (Some(drawing_summary(d, &selection)), red_pen_block(d, &st.red_pen_strokes)),
            Err(_) => (None, None),
        };
        submit(&mut st, app.language(), info.as_deref(), red.as_deref());
    }
    if reject_clicked {
        st.proposal = None;
        st.error = None;
        let msg = crate::i18n::t("Plan rejected — the drawing did not change").to_string();
        st.status = Some(msg.clone());
        st.history.push(ChatEntry::note(&msg));
    }
    if accept_clicked {
        accept_proposal(app, &mut st);
    }
    if close_clicked {
        st.open = false;
        st.busy = false;
        st.red_pen_clear();
        cancel_pending();
        cancel_models_pending();
    }
    // Remember the connection settings (never the API key).
    if st.open {
        app.ui.ks_ai = st.settings();
    }
    set_temp(&ctx, STATE_KEY, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Share the palette tests' lock: the reply channel, open flag and interface language are global.
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::managers::ks_parts::tests::lock()
    }

    fn app() -> CadApp {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.execute("new", &json!({})).unwrap();
        app
    }

    fn entity_count(app: &CadApp) -> usize {
        app.session.doc().unwrap().model.iter().count()
    }

    fn send_test_reply(text: &str) {
        let (tx, rx) = channel::<Reply>();
        if let Ok(mut slot) = REPLY_RX.lock() {
            *slot = Some(rx);
        }
        let _ = tx.send(Reply { ok: true, text: text.to_string() });
    }

    fn send_test_models(ids: &[&str]) {
        let (tx, rx) = channel::<ModelsReply>();
        if let Ok(mut slot) = MODELS_RX.lock() {
            *slot = Some(rx);
        }
        let _ = tx.send(ModelsReply { ok: true, ids: ids.iter().map(|s| s.to_string()).collect(), text: String::new() });
    }

    #[test]
    fn presets_cover_the_requested_providers_and_their_env_fallbacks() {
        let keys: Vec<&str> = PRESETS.iter().map(|p| p.key).collect();
        assert_eq!(keys, ["openrouter", "gemini", "nvidia", "groq", "ollama", "custom"]);
        // Grok (xAI) was dropped on request: no xAI preset or env var remains.
        for p in PRESETS {
            assert!(
                !p.key.contains("grok") && !p.base_url.contains("x.ai") && !p.env.iter().any(|e| e.contains("XAI")),
                "{} is a Grok preset",
                p.key
            );
        }
        let nvidia = preset_of("nvidia");
        assert_eq!(nvidia.label, "NVIDIA NIM");
        assert_eq!(nvidia.base_url, "https://integrate.api.nvidia.com/v1");
        assert_eq!(nvidia.model, "z-ai/glm-5.3-flash");
        assert_eq!(nvidia.env, &["NVIDIA_API_KEY", "NVIDIA_NIM_API_KEY"]);
        let groq = preset_of("groq");
        assert_eq!(groq.base_url, "https://api.groq.com/openai/v1");
        assert_eq!(groq.model, "llama-3.3-70b-versatile");
        assert_eq!(groq.env, &["GROQ_API_KEY"]);
        let gemini = preset_of("gemini");
        assert_eq!(gemini.base_url, "https://generativelanguage.googleapis.com/v1beta/openai");
        assert_eq!(gemini.env, &["GEMINI_API_KEY", "GOOGLE_API_KEY"]);
        let openrouter = preset_of("openrouter");
        assert_eq!(openrouter.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(openrouter.env, &["OPENROUTER_API_KEY"]);
        let ollama = preset_of("ollama");
        assert_eq!(ollama.base_url, "http://localhost:11434/v1");
        assert!(!ollama.needs_key && ollama.env.is_empty());
        let custom = preset_of("custom");
        assert_eq!(custom.base_url, "https://api.openai.com/v1");
        assert_eq!(custom.env, &["OPENAI_API_KEY"]);
        // The default settings start on the first preset and a local CLI command.
        let d = KsAiSettings::default();
        assert_eq!((d.mode.as_str(), d.preset.as_str()), ("api", "openrouter"));
        assert_eq!(d.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(d.cli_command, "claude -p");
    }

    #[test]
    fn api_key_resolution_prefers_the_typed_key_then_env_vars_in_order() {
        let nvidia = preset_of("nvidia");
        let both = |name: &str| match name {
            "NVIDIA_API_KEY" => Some("nv-primary".to_string()),
            "NVIDIA_NIM_API_KEY" => Some("nv-alt".to_string()),
            _ => None,
        };
        let (key, source) = resolve_api_key_with(nvidia, "", &both).unwrap();
        assert_eq!((key.as_str(), source.as_str()), ("nv-primary", "NVIDIA_API_KEY"));
        let only_alt = |name: &str| (name == "NVIDIA_NIM_API_KEY").then(|| "nv-alt".to_string());
        let (key, source) = resolve_api_key_with(nvidia, "", &only_alt).unwrap();
        assert_eq!((key.as_str(), source.as_str()), ("nv-alt", "NVIDIA_NIM_API_KEY"));
        let (key, source) = resolve_api_key_with(nvidia, "  sk-typed  ", &both).unwrap();
        assert_eq!((key.as_str(), source.as_str()), ("sk-typed", "typed"), "a typed key wins over env");
        let blank = |_: &str| Some("   ".to_string());
        assert!(resolve_api_key_with(nvidia, "", &blank).is_none(), "blank env values are ignored");
        assert!(resolve_api_key_with(nvidia, "", &|_| None).is_none());
        // Ollama needs no key.
        assert!(resolve_api_key_with(preset_of("ollama"), "", &|_| None).is_none());
        crate::i18n::with_language("ko", || {
            let (status, ok) = key_status(preset_of("ollama"), "", &|_| None);
            assert!(ok && status.contains("로컬 실행"), "{status}");
        });
    }

    #[test]
    fn key_status_reports_missing_keys_with_the_env_var_name() {
        let _g = lock();
        crate::i18n::with_language("ko", || {
            let (status, ok) = key_status(preset_of("groq"), "", &|_| None);
            assert!(!ok);
            assert!(status.contains("GROQ_API_KEY"), "{status}");
            let (status, ok) = key_status(preset_of("nvidia"), "", &|n| (n == "NVIDIA_NIM_API_KEY").then(|| "k".to_string()));
            assert!(ok);
            assert!(status.contains("NVIDIA_NIM_API_KEY"), "{status}");
            let (status, ok) = key_status(preset_of("gemini"), "typed", &|_| None);
            assert!(ok);
            assert!(status.contains("세션"), "{status}");
        });
    }

    #[test]
    fn chat_endpoint_and_reply_extraction_handle_openai_compatible_shapes() {
        assert_eq!(chat_endpoint("https://openrouter.ai/api/v1"), "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(chat_endpoint("https://openrouter.ai/api/v1/"), "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(chat_endpoint("http://localhost:11434/v1/chat/completions"), "http://localhost:11434/v1/chat/completions");
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"```json\n[{\"cmd\":\"line\"}]\n```"}}]}"#;
        assert_eq!(extract_reply_text(body).unwrap(), "```json\n[{\"cmd\":\"line\"}]\n```");
        let parts = r#"{"choices":[{"message":{"content":[{"type":"text","text":"ab"},{"type":"text","text":"cd"}]}}]}"#;
        assert_eq!(extract_reply_text(parts).unwrap(), "abcd");
        assert!(extract_reply_text("{}").is_none());
        assert_eq!(error_detail(r#"{"error":{"message":"invalid api key"}}"#), "invalid api key");
        // The request body carries the model and both messages, without any extra fields.
        let req: Value = serde_json::from_str(&chat_request_body("m1", "sys", "usr")).unwrap();
        assert_eq!(req["model"], "m1");
        assert_eq!(req["messages"][0]["role"], "system");
        assert_eq!(req["messages"][1]["content"], "usr");
        assert_eq!(req["stream"], false);
    }

    #[test]
    fn command_line_split_and_missing_cli_give_a_clean_error() {
        assert_eq!(split_command_line("claude -p"), ("claude".to_string(), vec!["-p".to_string()]));
        assert_eq!(split_command_line("codex exec --json"), ("codex".to_string(), vec!["exec".to_string(), "--json".to_string()]));
        assert_eq!(split_command_line("   "), (String::new(), Vec::new()));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _g = lock();
            let reply = run_cli_request(&CliRequest {
                command: "cadcraft-no-such-cli-xyz -p".into(),
                system: "sys".into(),
                user: "user".into(),
                language: "en",
            });
            assert!(!reply.ok);
            assert!(reply.text.contains("cadcraft-no-such-cli-xyz"), "{}", reply.text);
        }
    }

    #[test]
    fn submit_validates_before_any_request_is_spawned() {
        let _g = lock();
        crate::i18n::with_language("ko", || {
            let mut st = State::new(1, None, &KsAiSettings::default());
            submit_with_env(&mut st, "ko", &|_| None, None, None);
            assert!(st.error.as_deref().unwrap_or("").contains("요청"), "{:?}", st.error);
            assert!(!st.busy);

            st.prompt = "원 그려줘".into();
            st.base_url.clear();
            submit_with_env(&mut st, "ko", &|_| None, None, None);
            assert!(st.error.as_deref().unwrap_or("").contains("Base URL"), "{:?}", st.error);
            assert!(!st.busy);

            st.base_url = "https://openrouter.ai/api/v1".into();
            st.model.clear();
            submit_with_env(&mut st, "ko", &|_| None, None, None);
            assert!(st.error.as_deref().unwrap_or("").contains("모델"), "{:?}", st.error);

            st.model = "openai/gpt-oss-20b:free".into();
            submit_with_env(&mut st, "ko", &|_| None, None, None);
            assert!(st.error.as_deref().unwrap_or("").contains("OPENROUTER_API_KEY"), "{:?}", st.error);
            assert!(!st.busy, "no request is sent without a key");
            assert_eq!(st.prompt, "원 그려줘", "the prompt stays for editing");
            assert!(st.history.is_empty());
        });
    }

    #[test]
    fn toolbar_button_opens_the_panel_and_modes_and_presets_switch() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_accessibility_check(false).allow_missing_glyphs().build_ui_state(
            |ui, app: &mut CadApp| {
                crate::chrome::ks_paper::toolbar(app, ui);
                palette(app, ui);
            },
            app,
        );
        h.run_steps(2);
        assert!(!is_open(&h.ctx), "closed by default");
        h.get_by_label(crate::i18n::t("AI Assistant")).click();
        h.run_steps(2);
        assert!(is_open(&h.ctx), "the strip's AI Assistant button opens the palette");

        // Connection mode tabs.
        h.get_by_label(crate::i18n::t("Local CLI")).click();
        h.run_steps(2);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().mode, ConnectionMode::Cli);
        assert_eq!(h.state().ui.ks_ai.mode, "cli");
        h.get_by_label("MCP").click();
        h.run_steps(2);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().mode, ConnectionMode::Mcp);
        h.get_by_label("API").click();
        h.run_steps(2);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().mode, ConnectionMode::Api);

        // Preset chips fill the base URL and model.
        h.get_by_label("NVIDIA NIM").click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!(
                (st.preset.as_str(), st.base_url.as_str(), st.model.as_str()),
                ("nvidia", "https://integrate.api.nvidia.com/v1", "z-ai/glm-5.3-flash")
            );
        }
        h.get_by_label("Groq").click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!((st.preset.as_str(), st.model.as_str()), ("groq", "llama-3.3-70b-versatile"));
        }
        h.get_by_label(crate::i18n::t("Custom endpoint")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!((st.preset.as_str(), st.base_url.as_str()), ("custom", "https://api.openai.com/v1"));
        }
        assert_eq!(h.state().ui.ks_ai.preset, "custom", "preset choice is remembered");
        // No API key field value is written into the remembered settings (there is none to write).
        assert_eq!(h.state().ui.ks_ai.base_url, "https://api.openai.com/v1");

        // Quick chip prefills the prompt.
        h.get_by_label(crate::i18n::t("M10 bolt front view")).click();
        h.run_steps(2);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().prompt.contains("M10"));
    }

    #[test]
    fn arriving_reply_shows_a_proposal_and_accept_runs_one_undo_group() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        crate::i18n::with_language("ko", || {
            let app = app();
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280.0, 900.0))
                .with_accessibility_check(false)
                .allow_missing_glyphs()
                .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
            h.run_steps(2);
            OPEN_REQUEST.store(true, Ordering::Relaxed);
            h.run_steps(2);
            assert!(is_open(&h.ctx));
            {
                let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                st.busy = true;
                set_temp(&h.ctx, STATE_KEY, st);
            }
            send_test_reply(
                "도면에 선과 원을 그립니다.\n```json\n[{\"cmd\":\"line\",\"params\":{\"points\":[[0,0],[100,0]]},\"label\":\"윗변\"},{\"cmd\":\"circle\",\"params\":{\"center\":[50,25],\"radius\":20},\"label\":\"원\"}]\n```",
            );
            h.run_steps(3);
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(!st.busy, "the reply ends the busy state");
                assert!(st.error.is_none(), "{:?}", st.error);
                let plan = st.proposal.expect("proposal shown, not auto-run");
                assert_eq!(plan.steps.len(), 2);
                assert_eq!(plan.steps[0].label, "윗변");
                assert!(st.status.as_deref().unwrap_or("").contains("미리보기"), "{:?}", st.status);
                assert_eq!(st.history.len(), 1, "assistant reply is in the history");
            }
            assert_eq!(entity_count(h.state()), 0, "nothing touches the drawing before acceptance");

            h.get_by_label(crate::i18n::t("Accept (run on drawing)")).click();
            h.run_steps(2);
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(st.proposal.is_none(), "proposal closes after running");
                assert!(st.error.is_none(), "{:?}", st.error);
                assert!(st.status.as_deref().unwrap_or("").contains("실행했습니다"), "{:?}", st.status);
            }
            assert_eq!(entity_count(h.state()), 2, "line and circle drawn");
            assert_eq!(h.state().session.state().unwrap().undo.len(), 1, "the turn is one undo group");
            h.state_mut().run("undo", json!({ "count": 1 })).unwrap();
            assert_eq!(entity_count(h.state()), 0, "one undo reverts the whole turn");

            // A second reply can be rejected: the drawing stays as it was.
            send_test_reply(r#"[{"cmd":"circle","params":{"center":[0,0],"radius":5},"label":"원"}]"#);
            h.run_steps(3);
            assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().proposal.is_some());
            h.get_by_label(crate::i18n::t("Reject (cancel)")).click();
            h.run_steps(2);
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(st.proposal.is_none());
                assert!(st.status.as_deref().unwrap_or("").contains("거부"), "{:?}", st.status);
            }
            assert_eq!(entity_count(h.state()), 0, "a rejected plan does not change the drawing");
        });
    }

    #[test]
    fn a_long_plan_keeps_accept_and_reject_inside_a_short_panel_and_both_click() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let viewport = egui::vec2(1280.0, 500.0);
        let mut h = Harness::builder()
            .with_size(viewport)
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        h.run_steps(2);
        assert!(is_open(&h.ctx));

        // 18 steps — far taller than the 500 px window, so the body has to scroll.
        let long_plan = |offset: i32| -> String {
            let steps: Vec<String> = (1..=18)
                .map(|i| {
                    let y = offset + i * 5;
                    format!(r#"{{"cmd":"line","params":{{"points":[[0,{y}],[100,{y}]]}},"label":"선 {i}"}}"#)
                })
                .collect();
            format!("```json\n[{}]\n```", steps.join(","))
        };
        send_test_reply(&long_plan(0));
        h.run_steps(3);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().proposal.as_ref().map(|p| p.steps.len()), Some(18));

        // Both buttons stay inside the panel, pinned at the bottom edge of the window.
        let panel_left = viewport.x - PALETTE_WIDTH;
        let accept_rect = h.get_by_label(crate::i18n::t("Accept (run on drawing)")).rect();
        let reject_rect = h.get_by_label(crate::i18n::t("Reject (cancel)")).rect();
        for (label, rect) in [("accept", accept_rect), ("reject", reject_rect)] {
            assert!(rect.min.y >= 0.0 && rect.max.y <= viewport.y, "{label} is off screen: {rect:?}");
            assert!(rect.min.x >= panel_left && rect.max.x <= viewport.x, "{label} is outside the panel: {rect:?}");
            assert!(rect.min.y >= viewport.y - 80.0, "{label} is pinned to the bottom bar, not buried in the body: {rect:?}");
        }
        assert!(accept_rect.min.x >= reject_rect.max.x, "reject and accept sit side by side: {reject_rect:?} {accept_rect:?}");
        let summary = crate::i18n::format("Execution plan: {steps} steps · one Ctrl+Z reverts the whole turn", &[("steps", "18".to_string())]);
        let summary_rect = h.get_by_role_and_label(egui::accesskit::Role::Label, &summary).rect();
        assert!(
            summary_rect.max.y <= reject_rect.min.y && summary_rect.min.y >= viewport.y - 80.0,
            "summary sits above the buttons: {summary_rect:?}"
        );

        // A real pointer click on the pinned accept button runs the whole plan.
        h.get_by_label(crate::i18n::t("Accept (run on drawing)")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none(), "the click ran the plan");
            assert!(st.error.is_none(), "{:?}", st.error);
        }
        assert_eq!(entity_count(h.state()), 18, "all 18 steps drawn");
        assert!(h.query_by_label(crate::i18n::t("Accept (run on drawing)")).is_none(), "the pinned bar is gone without a proposal");

        // Another long plan can be rejected from the same pinned bar: the drawing stays as it was.
        send_test_reply(&long_plan(1000));
        h.run_steps(3);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().proposal.is_some());
        let reject_rect = h.get_by_label(crate::i18n::t("Reject (cancel)")).rect();
        assert!(reject_rect.max.y <= viewport.y, "reject is visible in the short window: {reject_rect:?}");
        h.get_by_label(crate::i18n::t("Reject (cancel)")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none(), "the click rejected the plan");
            assert!(st.status.is_some(), "a rejection note is shown");
        }
        assert_eq!(entity_count(h.state()), 18, "a rejected plan does not change the drawing");
    }

    #[test]
    fn api_keys_are_kept_per_preset_and_never_leak_to_another() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        h.run_steps(2);
        assert!(is_open(&h.ctx));

        // Type a key into Gemini's field.
        h.get_by_label("Gemini").click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!(st.preset, "gemini");
            assert_eq!(st.api_key(), "", "a preset with no typed key shows an empty field");
        }
        h.get_by_role(egui::accesskit::Role::PasswordInput).click();
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::PasswordInput).type_text("AIza-gemini-key");
        h.run_steps(3);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().api_key(), "AIza-gemini-key");

        // Switching to OpenRouter shows an empty field — the Gemini key stays in Gemini's slot.
        h.get_by_label("OpenRouter").click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!(st.preset, "openrouter");
            assert_eq!(st.api_key(), "", "the Gemini key does not leak into OpenRouter");
            assert_eq!(st.api_keys.get("gemini").map(String::as_str), Some("AIza-gemini-key"), "the Gemini slot is kept");
        }

        // An OpenRouter key goes into its own slot…
        h.get_by_role(egui::accesskit::Role::PasswordInput).click();
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::PasswordInput).type_text("sk-or-openrouter-key");
        h.run_steps(3);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!(
                (st.api_key(), st.api_keys.get("gemini").map(String::as_str)),
                ("sk-or-openrouter-key", Some("AIza-gemini-key")),
                "each preset keeps its own key"
            );
        }

        // …and returning to Gemini restores its own key.
        h.get_by_label("Gemini").click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!((st.preset.as_str(), st.api_key()), ("gemini", "AIza-gemini-key"));
            assert_eq!(st.api_keys.get("openrouter").map(String::as_str), Some("sk-or-openrouter-key"));
        }

        // Memory only: no key ever reaches the remembered settings.
        let settings = format!("{:?}", h.state().ui.ks_ai);
        assert!(!settings.contains("AIza-gemini-key") && !settings.contains("sk-or-openrouter-key"), "keys stay out of settings: {settings}");
    }

    #[test]
    fn reply_error_is_shown_and_failed_accept_moves_the_plan_to_manual_json() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        h.run_steps(2);
        // An API error reply lands in the error line, not as a proposal.
        {
            let (tx, rx) = channel::<Reply>();
            *REPLY_RX.lock().unwrap() = Some(rx);
            tx.send(Reply { ok: false, text: "API error HTTP 401: invalid key".into() }).unwrap();
        }
        h.run_steps(3);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none());
            assert!(st.error.as_deref().unwrap_or("").contains("401"), "{:?}", st.error);
        }
        // A reply without a JSON plan reports the parse error.
        send_test_reply("죄송하지만 도면은 못 그립니다.");
        h.run_steps(3);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none());
            assert!(st.error.as_deref().unwrap_or("").contains("JSON"), "{:?}", st.error);
        }
        // A valid plan whose step fails in the engine (missing radius) moves the plan to the
        // manual JSON box so it can be edited and retried.
        send_test_reply(
            r#"[{"cmd":"line","params":{"points":[[0,0],[10,0]]},"label":"선"},{"cmd":"circle","params":{"center":[0,0]},"label":"반지름 없음"}]"#,
        );
        h.run_steps(3);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().proposal.is_some());
        h.get_by_label(crate::i18n::t("Accept (run on drawing)")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none());
            assert!(st.manual_open && st.manual_json.contains("circle"), "the plan is editable in the manual box");
            assert!(st.error.as_deref().unwrap_or("").contains("되돌렸"), "{:?}", st.error);
        }
        assert_eq!(entity_count(h.state()), 0, "the failing turn was rolled back entirely");
    }

    #[test]
    fn manual_json_preview_works_without_any_api_key() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        h.run_steps(2);
        assert!(is_open(&h.ctx));

        // Open the manual box with its own button and paste a valid plan.
        h.get_by_label(crate::i18n::t("Paste JSON plan manually")).click();
        h.run_steps(2);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().manual_open);
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.manual_json = r#"[{"cmd":"line","params":{"points":[[0,0],[100,0]]},"label":"윗변"}]"#.into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Preview plan")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.error.is_none(), "{:?}", st.error);
            let plan = st.proposal.expect("manual JSON makes a proposal");
            assert_eq!(plan.steps[0].cmd, "line");
            assert_eq!(plan.steps[0].label, "윗변");
        }
        assert_eq!(entity_count(h.state()), 0, "preview never runs the plan");

        // Invalid JSON reports the parse error; a blocked command reports the guardrail error.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.manual_json = "not json".into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Preview plan")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none());
            assert!(st.error.as_deref().unwrap_or("").contains("JSON"), "{:?}", st.error);
        }
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.manual_json = r#"[{"cmd":"save","params":{}}]"#.into();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("Preview plan")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.proposal.is_none());
            assert!(st.error.as_deref().unwrap_or("").contains("허용되지 않습니다"), "{:?}", st.error);
        }
    }

    #[test]
    fn https_api_request_uses_platform_verified_tls_and_returns_an_error_reply_instead_of_panicking() {
        let _g = lock();
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Read as _;
            let agent = api_agent();
            let tls = agent.config().tls_config();
            assert_eq!(tls.provider(), ureq::tls::TlsProvider::Rustls);
            assert!(matches!(tls.root_certs(), ureq::tls::RootCerts::PlatformVerifier), "{:?}", tls.root_certs());

            // A local listener accepts the TCP connection, reads the TLS ClientHello and hangs up:
            // ureq builds its rustls config (the old `WebPki is disabled` panic site) and the
            // handshake fails as an ordinary error — deterministic, with no internet needed.
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                if let Ok((mut sock, _)) = listener.accept() {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf);
                }
            });
            let request = ApiRequest {
                endpoint: format!("https://127.0.0.1:{port}/chat/completions"),
                model: "gemini-2.5-flash".into(),
                api_key: "test-key".into(),
                system: "sys".into(),
                user: "user".into(),
                language: "ko",
            };
            crate::i18n::with_language("ko", || {
                let reply = execute_request(Request::Api(request));
                assert!(!reply.ok, "{}", reply.text);
                assert!(reply.text.contains("API 요청 실패"), "{}", reply.text);
            });
            server.join().unwrap();
        }
    }

    #[test]
    fn a_panicking_worker_becomes_an_error_reply_with_the_panic_message() {
        let _g = lock();
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::i18n::with_language("ko", || {
                let reply = run_catching(|| panic!("boom from worker"));
                assert!(!reply.ok);
                assert!(reply.text.contains("boom from worker"), "{}", reply.text);
                assert!(reply.text.contains("예기치 않은 오류"), "{}", reply.text);
            });
        }
        assert_eq!(panic_message(&42i32), "unknown");
    }

    #[test]
    fn panel_is_mutually_exclusive_with_title_parts_calc_and_detail_palettes() {
        let _g = lock();
        use egui_kittest::Harness;
        let app = app();
        let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_accessibility_check(false).allow_missing_glyphs().build_ui_state(
            |ui, app: &mut CadApp| {
                super::super::ks_title::palette(app, ui);
                palette(app, ui);
            },
            app,
        );
        h.run_steps(2);
        // The typed command `ksai` (and its alias `aichat`) opens the panel.
        h.state_mut().run("aichat", Value::Null).unwrap();
        h.run_steps(2);
        assert!(is_open(&h.ctx), "aichat routes to the palette");

        // Opening the title block palette closes the AI panel…
        h.state_mut().run("kstitle", Value::Null).unwrap();
        h.run_steps(2);
        assert!(super::super::ks_title::is_open(&h.ctx));
        assert!(!is_open(&h.ctx), "title palette takes over");
        // …and opening the AI panel again closes the title block palette.
        h.state_mut().run("ksai", Value::Null).unwrap();
        h.run_steps(2);
        assert!(is_open(&h.ctx));
        assert!(!super::super::ks_title::is_open(&h.ctx));
    }

    #[test]
    fn system_prompt_spells_out_the_kspaper_kstitle_and_ksparts_schemas() {
        // The model gets the exact parameter names, types and the numeric-scale rule it needs.
        for needle in [
            "kspaper{",
            "size:\"a1\"|\"a2\"|\"a3\"|\"a4\"",
            "scale: 양수 숫자",
            "1:2 → 2",
            "2:1 → 0.5",
            "문자열 금지",
            "kstitle{",
            "company",
            "drawingTitle",
            "drawingNo",
            "author",
            "projection?",
            "ksparts{",
            "hex_bolt_partial",
            "snapring",
            "at?: [x,y]",
            "ksholetable{",
            "origin?: [x,y]",
            "sort?: \"x\"|\"y\"|\"diameter\"|\"handle\"",
            "only_selected?: bool",
            "csv/path 파라미터는 보안 가드레일에서 차단",
            "dimdiameter{handle:",
            "dimradius{handle:",
            "dimlinear{p1:[x,y], p2:[x,y], at:[x,y]}",
            "move{handles:",
            "copy{handles:",
            "rotate{handles:",
            "객체 좌표",
            "도형 전체 외곽(extents) 바깥쪽",
            "모든 수평·수직 외곽 변과 단차(계단) 변",
            "[빨간 펜 표시 영역]",
        ] {
            assert!(SYSTEM_PROMPT.contains(needle), "SYSTEM_PROMPT is missing {needle:?}");
        }
        // No file parameter is ever invited.
        assert!(SYSTEM_PROMPT.contains("파일 파라미터는 절대 쓰지 마세요"));
    }

    #[test]
    fn drawing_summary_lists_counts_layers_ks_sheet_dimension_style_and_extents() {
        let mut a = app();
        a.session.execute("kspaper", &json!({ "size": "a3", "scale": "1:2", "orientation": "landscape" })).unwrap();
        a.session.execute("line", &json!({ "points": [[0.0, 0.0], [100.0, 50.0]] })).unwrap();
        a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
        let d = a.session.doc().unwrap();
        // Select the circle and the line (the last two objects drawn).
        let all_handles: Vec<cadcraft_doc::Handle> = d.model.iter().map(|e| e.handle).collect();
        let selected: Vec<cadcraft_doc::Handle> = all_handles[all_handles.len().saturating_sub(2)..].to_vec();
        let text = drawing_summary(d, &selected);
        assert!(text.starts_with("[현재 도면 정보"), "{text}");
        assert!(text.contains("- 객체: 모델 공간 25개"), "{text}");
        assert!(text.contains("현재 도면층: 0"), "{text}");
        assert!(text.contains("도면층 9개: 0, Defpoints, 01_외형선"), "{text}");
        assert!(text.contains("KS_BORDER, … 외 1개"), "{text}");
        assert!(text.contains("KS 도곽: A3 가로 · 척도 1:2 (scale 2) · 원점 (0, 0) · 도면 크기 840×594 mm"), "{text}");
        assert!(text.contains("치수 스타일: KS_DIM_A3_1_2 · DIMSCALE 2"), "{text}");
        assert!(text.contains("선택: 2개 · 전체 범위: 840 × 594 (0, 0)~(840, 594)"), "{text}");
        // The selected objects are listed with their real coordinates and handles.
        let circle = d.entity(all_handles[all_handles.len() - 1]).unwrap();
        let line = d.entity(all_handles[all_handles.len() - 2]).unwrap();
        assert!(matches!(circle.kind, cadcraft_doc::EntityKind::Circle(_)) && matches!(line.kind, cadcraft_doc::EntityKind::Line(_)));
        assert!(text.contains(&format!("Circle handle {} · 중심 (50, 25) · Ø20", circle.handle.hex())), "{text}");
        assert!(text.contains(&format!("Line handle {} · (0, 0) → (100, 50) · 길이 111.8", line.handle.hex())), "{text}");
        assert!(text.contains("- 객체 좌표 (선택 2개"), "{text}");
        // The drawing only: no path separator, file name or key.
        assert!(!text.contains('/') && !text.contains('\\'), "{text}");

        // An empty drawing still describes itself, with no KS sheet and no extents.
        let empty = app();
        let text = drawing_summary(empty.session.doc().unwrap(), &[]);
        assert!(text.contains("- 객체: 모델 공간 0개 · 현재 도면층: 0"), "{text}");
        assert!(text.contains("- KS 도곽: 없음"), "{text}");
        assert!(text.contains("- 선택: 0개 · 전체 범위: 없음"), "{text}");
        assert!(!text.contains("객체 좌표"), "no coordinate list for an empty drawing");
    }

    #[test]
    fn drawing_summary_lists_model_space_coordinates_with_handles_for_every_object_kind() {
        let mut a = app();
        a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
        a.session.execute("line", &json!({ "points": [[0.0, 0.0], [100.0, 0.0]] })).unwrap();
        a.session.execute("arc", &json!({ "center": [10.0, 10.0], "radius": 5.0, "start": 0.0, "end": 90.0 })).unwrap();
        a.session.execute("pline", &json!({ "vertices": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]], "closed": true })).unwrap();
        a.session.execute("text", &json!({ "at": [10.0, 10.0], "text": "M10", "height": 3.5 })).unwrap();
        a.session.execute("mtext", &json!({ "at": [20.0, 20.0], "text": "FLANGE\\P20", "height": 3.5 })).unwrap();
        let d = a.session.doc().unwrap();
        let text = drawing_summary(d, &[]);
        let find = |kind: &str| d.model.iter().find(|e| e.kind.type_name() == kind).unwrap();
        assert!(text.contains("- 객체 좌표 (모델 공간 6개"), "{text}");
        assert!(text.contains(&format!("Circle handle {} · 중심 (50, 25) · Ø20", find("Circle").handle.hex())), "{text}");
        assert!(text.contains(&format!("Line handle {} · (0, 0) → (100, 0) · 길이 100", find("Line").handle.hex())), "{text}");
        assert!(text.contains(&format!("Arc handle {} · 중심 (10, 10) · r5 · 0°~90°", find("Arc").handle.hex())), "{text}");
        assert!(text.contains(&format!("LwPolyline handle {} · 꼭짓점 4개 · 닫힘 · 크기 100×50", find("Polyline").handle.hex())), "{text}");
        assert!(text.contains(&format!("Text handle {} · (10, 10) · \"M10\"", find("Text").handle.hex())), "{text}");
        assert!(
            text.contains(&format!("MText handle {} · (20, 20) · \"FLANGE 20\"", find("MText").handle.hex())),
            "{text} — MTEXT paragraph breaks are flattened"
        );
        assert!(!text.contains('/') && !text.contains('\\'), "{text}");

        // Selection wins: with one object selected only that object is listed.
        let line_handle = find("Line").handle;
        let text = drawing_summary(d, &[line_handle]);
        assert!(text.contains("- 객체 좌표 (선택 1개"), "{text}");
        assert!(text.contains(&format!("Line handle {}", line_handle.hex())), "{text}");
        assert!(!text.contains("Circle handle"), "unselected objects are not listed: {text}");
        assert!(!text.contains("Arc handle"), "{text}");
    }

    #[test]
    fn drawing_summary_caps_the_coordinate_list_at_max_entities_and_says_how_many_are_left_out() {
        let mut a = app();
        for i in 0..(MAX_ENTITIES + 5) {
            a.session.execute("circle", &json!({ "center": [i as f64 * 10.0, 0.0], "radius": 2.0 })).unwrap();
        }
        let d = a.session.doc().unwrap();
        let text = drawing_summary(d, &[]);
        assert_eq!(text.matches("Circle handle ").count(), MAX_ENTITIES, "at most MAX_ENTITIES objects are listed");
        assert!(text.contains("- 객체 좌표 (모델 공간 40개, 전체 45개 중"), "{text}");
        assert!(text.contains("- … 외 5개 생략 (원하는 부분을 선택하면 그 객체 좌표를 우선 보냅니다)"), "{text}");
        // A selection over the cap is capped too, with its own count.
        let selected: Vec<cadcraft_doc::Handle> = d.model.iter().take(MAX_ENTITIES + 3).map(|e| e.handle).collect();
        let text = drawing_summary(d, &selected);
        assert_eq!(text.matches("Circle handle ").count(), MAX_ENTITIES);
        assert!(text.contains("- 객체 좌표 (선택 40개, 전체 43개 중"), "{text}");
        assert!(text.contains("- … 외 3개 생략"), "{text}");
        let _ = a;
    }

    #[test]
    fn request_user_text_puts_the_summary_in_front_only_when_the_toggle_is_on() {
        let info = "[현재 도면 정보 — 참고]\n- 객체: 모델 공간 3개";
        let on = request_user_text("원 그려줘", Some(info), None, true);
        assert!(on.starts_with(info), "{on}");
        assert!(on.ends_with("[요청]\n원 그려줘"), "{on}");
        assert_eq!(request_user_text("원 그려줘", Some(info), None, false), "원 그려줘", "the toggle is off");
        assert_eq!(request_user_text("원 그려줘", None, None, true), "원 그려줘", "no drawing to describe");
        assert_eq!(request_user_text("원 그려줘", Some("   "), None, true), "원 그려줘", "a blank summary is ignored");
    }

    #[test]
    fn models_endpoint_and_reply_parsing_handle_openai_compatible_shapes() {
        assert_eq!(models_endpoint("https://openrouter.ai/api/v1"), "https://openrouter.ai/api/v1/models");
        assert_eq!(models_endpoint("https://openrouter.ai/api/v1/"), "https://openrouter.ai/api/v1/models");
        assert_eq!(models_endpoint("http://localhost:11434/v1/chat/completions"), "http://localhost:11434/v1/models");
        let body =
            r#"{"object":"list","data":[{"id":"gemini-2.5-flash"},{"id":"gemini-2.5-pro"},{"id":"gemini-2.5-flash"},{"id":""},{"name":"qwen3:8b"}]}"#;
        assert_eq!(extract_model_ids(body), ["gemini-2.5-flash", "gemini-2.5-pro", "qwen3:8b"]);
        assert!(extract_model_ids("not json").is_empty());
        assert!(extract_model_ids("{}").is_empty());
        let many = format!("{{\"data\":[{}]}}", (0..MAX_MODELS + 20).map(|i| format!("{{\"id\":\"m{i}\"}}")).collect::<Vec<_>>().join(","));
        assert_eq!(extract_model_ids(&many).len(), MAX_MODELS);
    }

    #[test]
    fn models_request_fetches_the_list_from_a_local_endpoint_and_reports_failures() {
        let _g = lock();
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::{Read as _, Write as _};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let mut seen = String::new();
                for (body, status) in [
                    (r#"{"object":"list","data":[{"id":"alpha"},{"id":"beta"}]}"#, "200 OK"),
                    (r#"{"error":{"message":"invalid api key"}}"#, "401 Unauthorized"),
                ] {
                    let Ok((mut sock, _)) = listener.accept() else { return seen };
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).unwrap_or(0);
                    seen.push_str(&String::from_utf8_lossy(&buf[..n]));
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(reply.as_bytes());
                    let _ = sock.flush();
                }
                seen
            });
            let good = ModelsRequest { url: format!("http://127.0.0.1:{port}/models"), api_key: "test-key".into(), language: "ko" };
            let reply = run_models_catching(|| run_models_request(&good));
            assert!(reply.ok, "{}", reply.text);
            assert_eq!(reply.ids, ["alpha", "beta"]);
            let bad = ModelsRequest { url: format!("http://127.0.0.1:{port}/models"), api_key: "bad-key".into(), language: "ko" };
            let reply = crate::i18n::with_language("ko", || run_models_catching(|| run_models_request(&bad)));
            assert!(!reply.ok);
            assert!(reply.text.contains("401") && reply.text.contains("invalid api key"), "{}", reply.text);
            let seen = server.join().unwrap().to_ascii_lowercase();
            assert!(seen.contains("get /models http/1.1"), "{seen}");
            assert!(seen.contains("authorization: bearer test-key"), "{seen}");
        }
    }

    #[test]
    fn context_toggle_and_model_list_work_in_the_panel() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        let app = app();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 900.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        h.run_steps(2);
        OPEN_REQUEST.store(true, Ordering::Relaxed);
        h.run_steps(2);
        assert!(is_open(&h.ctx));
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().include_context, "the drawing summary is sent by default");

        // The one-line toggle turns the summary off and on again.
        h.get_by_label(crate::i18n::t("Include current drawing info")).click();
        h.run_steps(2);
        assert!(!temp::<State>(&h.ctx, STATE_KEY).unwrap().include_context);
        h.get_by_label(crate::i18n::t("Include current drawing info")).click();
        h.run_steps(2);
        assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().include_context);

        // `List` with no base URL says why instead of starting a request.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.base_url.clear();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        h.run_steps(1);
        h.get_by_label(crate::i18n::t("List")).click();
        h.run_steps(2);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(st.error.as_deref().unwrap_or("").contains("Base URL"), "{:?}", st.error);
            assert!(st.models.is_empty() && !st.models_busy, "nothing was fetched");
        }

        // A model-list reply fills the drop-down under the model name; picking one sets the model.
        {
            let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            st.base_url = "https://openrouter.ai/api/v1".into();
            st.models_busy = true;
            st.models_base = st.base_url.clone();
            set_temp(&h.ctx, STATE_KEY, st);
        }
        send_test_models(&["openai/gpt-oss-20b:free", "google/gemma-3-27b:free"]);
        h.run_steps(3);
        {
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert_eq!(st.models, ["openai/gpt-oss-20b:free", "google/gemma-3-27b:free"]);
            assert!(!st.models_busy);
            assert!(st.status.as_deref().unwrap_or("").contains('2'), "{:?}", st.status);
        }
        h.get_by_role(egui::accesskit::Role::ComboBox).click();
        h.run_steps(3);
        h.get_by_label("google/gemma-3-27b:free").click();
        h.run_steps(3);
        assert_eq!(temp::<State>(&h.ctx, STATE_KEY).unwrap().model, "google/gemma-3-27b:free");

        // Switching preset drops the list of the earlier endpoint.
        h.get_by_label("Groq").click();
        h.run_steps(2);
        let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
        assert!(st.models.is_empty() && st.models_base.is_empty(), "the old endpoint's list is gone");
        assert!(h.query_by_role(egui::accesskit::Role::ComboBox).is_none(), "no drop-down without a list");
    }

    #[test]
    fn new_labels_are_translated_to_korean_and_chinese() {
        let _g = lock();
        let ko = [
            ("AI Assistant", "AI 도우미"),
            ("AI Assistant...", "AI 도우미..."),
            ("Open the built-in AI assistant panel (API, local CLI or MCP)", "내장 AI 도우미 팔레트 열기 (API · 로컬 CLI · MCP)"),
            ("AI Drawing Assistant", "AI 도면 도우미"),
            ("Connection", "연결 방식"),
            ("Local CLI", "로컬 CLI"),
            ("Custom endpoint", "직접 입력"),
            ("Base URL", "기본 URL"),
            ("Model name", "모델 이름"),
            ("API Key", "API 키"),
            ("CLI command", "CLI 명령"),
            ("MCP setup", "MCP 연결 설정"),
            ("Request", "요청"),
            ("Send request", "요청 보내기"),
            ("Waiting for the reply...", "응답을 기다리는 중..."),
            ("The request stopped with an unexpected error: {message}", "예기치 않은 오류로 요청이 중단되었습니다: {message}"),
            ("Proposal — not applied yet", "AI 실행 계획 미리보기 (도면 미반영)"),
            ("Accept (run on drawing)", "수락 (도면에 실행)"),
            ("Reject (cancel)", "거부 (취소)"),
            ("Execution plan: {steps} steps · one Ctrl+Z reverts the whole turn", "실행 계획 {steps}단계 · 한 번에 실행 취소"),
            ("Paste JSON plan manually", "JSON 직접 붙여넣기"),
            ("Preview plan", "계획 미리보기"),
            ("Conversation", "대화 기록"),
            ("Clear chat", "대화 지우기"),
            ("You", "나"),
            ("Note", "비고"),
            ("A3 frame + title block", "A3 도곽+표제란"),
            ("Flange 3 circles", "플랜지 원 3개"),
            ("M10 bolt front view", "M10 볼트 정면"),
            ("Fill title block", "표제란 채우기"),
            ("Hole coordinate table (0,0)", "원 좌표표 (0,0)"),
            ("Red Pen", "빨간 펜"),
            (
                "Drag on the drawing with the left button to circle an area — only the objects inside are sent with the request",
                "도면 위에서 왼쪽 버튼으로 동그라미를 그려 영역을 표시합니다 — 영역 안 객체만 요청에 함께 보냅니다",
            ),
            ("Red pen area: {count} objects selected · ({x1}, {y1})~({x2}, {y2})", "빨간 펜 영역: 객체 {count}개 선택됨 · ({x1}, {y1})~({x2}, {y2})"),
            ("Drag on the drawing with the left button; Esc leaves the red pen", "도면 위에서 왼쪽 버튼으로 드래그하세요 · Esc로 빨간 펜 끄기"),
            ("Include current drawing info", "현재 도면 정보 함께 보내기"),
            (
                "Send a short summary of the open drawing with the request",
                "요청과 함께 현재 도면의 요약(객체 수·도면층·KS 도곽·치수 스타일·범위)을 보냅니다",
            ),
            ("Loading...", "불러오는 중..."),
            ("List", "목록"),
            ("Load model names from the endpoint (/models)", "엔드포인트의 /models 에서 모델 이름을 불러옵니다"),
            ("Choose from the list", "목록에서 선택"),
            ("Model list loaded: {count}", "모델 목록을 불러왔습니다: {count}개"),
            ("No models in the API reply", "API 응답에 모델 목록이 없습니다"),
        ];
        for (en, ko_text) in ko {
            assert_eq!(crate::i18n::tr("ko", en), ko_text, "ko label {en}");
        }
        let zh = [
            ("AI Assistant", "AI 助手"),
            ("AI Assistant...", "AI 助手..."),
            ("AI Drawing Assistant", "AI 图纸助手"),
            ("Connection", "连接方式"),
            ("Local CLI", "本地 CLI"),
            ("Custom endpoint", "手动输入"),
            ("Base URL", "基础 URL"),
            ("Model name", "模型名称"),
            ("API Key", "API 密钥"),
            ("CLI command", "CLI 命令"),
            ("MCP setup", "MCP 连接设置"),
            ("Request", "请求"),
            ("Send request", "发送请求"),
            ("Waiting for the reply...", "正在等待回复..."),
            ("The request stopped with an unexpected error: {message}", "请求因意外错误而中止：{message}"),
            ("Accept (run on drawing)", "接受（应用到图纸）"),
            ("Reject (cancel)", "拒绝（取消）"),
            ("Execution plan: {steps} steps · one Ctrl+Z reverts the whole turn", "执行计划 {steps} 步 · 一次 Ctrl+Z 即可全部撤销"),
            ("Paste JSON plan manually", "手动粘贴 JSON 计划"),
            ("Preview plan", "预览计划"),
            ("Conversation", "对话记录"),
            ("Clear chat", "清除对话"),
            ("A3 frame + title block", "A3 图框+标题栏"),
            ("Flange 3 circles", "法兰 3 个圆"),
            ("M10 bolt front view", "M10 螺栓正视图"),
            ("Fill title block", "填写标题栏"),
            ("Hole coordinate table (0,0)", "圆坐标表 (0,0)"),
            ("Red Pen", "红笔"),
            (
                "Drag on the drawing with the left button to circle an area — only the objects inside are sent with the request",
                "在图纸上用左键圈出区域 — 仅将该区域内的对象随请求发送",
            ),
            ("Red pen area: {count} objects selected · ({x1}, {y1})~({x2}, {y2})", "红笔区域：已选 {count} 个对象 · ({x1}, {y1})~({x2}, {y2})"),
            ("Drag on the drawing with the left button; Esc leaves the red pen", "在图纸上用左键拖动 · 按 Esc 退出红笔"),
            ("Include current drawing info", "随请求附带当前图形信息"),
            ("Send a short summary of the open drawing with the request", "随请求发送当前图形的摘要（对象数、图层、KS 图框、尺寸样式、范围）"),
            ("Loading...", "正在加载..."),
            ("List", "列表"),
            ("Load model names from the endpoint (/models)", "从端点的 /models 获取模型名称"),
            ("Choose from the list", "从列表中选择"),
            ("Model list loaded: {count}", "已加载模型列表：{count} 个"),
            ("No models in the API reply", "API 响应中没有模型列表"),
        ];
        for (en, zh_text) in zh {
            assert_eq!(crate::i18n::tr("zh", en), zh_text, "zh label {en}");
        }
    }

    #[test]
    fn system_prompt_keeps_dimensions_outside_the_shape_and_scopes_the_red_pen_area() {
        // Every horizontal / vertical outline and step edge gets a dimension, its line placed
        // outside the whole shape's extents, and a red-pen area limits the work to its objects.
        for needle in [
            "도형 전체 외곽(extents) 바깥쪽",
            "모든 수평·수직 외곽 변과 단차(계단) 변",
            "겹치지 않게 수평 치수는 위/아래 바깥으로, 수직 치수는 좌/우 바깥으로 정렬",
            "[빨간 펜 표시 영역] 블록이 있으면",
            "그 영역 안 객체만 대상으로",
            "영역 밖 객체는 건드리지 마세요",
        ] {
            assert!(SYSTEM_PROMPT.contains(needle), "SYSTEM_PROMPT is missing {needle:?}");
        }
        assert!(SYSTEM_PROMPT.contains("[현재 도면 정보] 또는 [빨간 펜 표시 영역] 블록이 있으면"), "both blocks are reference only");
    }

    #[test]
    fn system_prompt_spells_out_the_five_ks_b_0001_dimension_placement_rules() {
        // KS B 0001:2025 11.1·11.3·11.5: no duplicate dimensions, datum-based parallel steps,
        // chain + overall dimension, one terminal symbol, and repeated holes by letter/table.
        for needle in [
            "KS B 0001:2025 치수 배치 5규칙(11.1·11.3·11.5)",
            "같은 치수는 한 번만 기입",
            "주 투상도(정면도)에 집중",
            "기준면(가장 중요한 면이나 중심선)",
            "나란한 계단식으로 배열",
            "직렬(연속) 치수",
            "바깥쪽에 전체 치수 한 줄",
            "치수 단말 기호(화살표·점 등)를 한 가지로 통일",
            "반복되는 같은 지름의 홀",
            "H1·H2처럼 문자 기호",
            "표(예: ksholetable)로 한 번에 기입",
        ] {
            assert!(SYSTEM_PROMPT.contains(needle), "SYSTEM_PROMPT is missing {needle:?}");
        }
        // The new rules sit in the dimension section and do not replace the earlier outside/red-pen rules.
        assert!(SYSTEM_PROMPT.contains("도형 전체 외곽(extents) 바깥쪽") && SYSTEM_PROMPT.contains("[빨간 펜 표시 영역] 블록이 있으면"));
    }

    #[test]
    fn red_pen_strokes_catch_only_the_objects_inside_or_crossing_their_marked_area() {
        let mut a = app();
        a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
        a.session.execute("line", &json!({ "points": [[0.0, 0.0], [100.0, 0.0]] })).unwrap();
        a.session.execute("circle", &json!({ "center": [300.0, 300.0], "radius": 5.0 })).unwrap();
        a.session.execute("text", &json!({ "at": [20.0, 20.0], "text": "M10", "height": 3.5 })).unwrap();
        let d = a.session.doc().unwrap();
        let handles: Vec<cadcraft_doc::Handle> = d.model.iter().map(|e| e.handle).collect();
        let (circle, line, far_circle, text) = (handles[0], handles[1], handles[2], handles[3]);

        // A loop around the first circle (35,10)~(65,40) catches the circle alone: the line at
        // y = 0, the text to its left and the far circle stay out.
        let loop_around =
            RedPenStroke { points: vec![Vec2::new(35.0, 10.0), Vec2::new(65.0, 10.0), Vec2::new(65.0, 40.0), Vec2::new(35.0, 40.0)], pad: 1.0 };
        assert_eq!(red_pen_handles(d, std::slice::from_ref(&loop_around)), vec![circle], "only the circled object is caught");

        // Crossing counts as inside: a box whose edge crosses the line catches the line, and
        // nothing inside the box is still caught.
        let crossing =
            RedPenStroke { points: vec![Vec2::new(45.0, -1.0), Vec2::new(55.0, -1.0), Vec2::new(55.0, 5.0), Vec2::new(45.0, 5.0)], pad: 0.0 };
        assert_eq!(red_pen_handles(d, &[crossing]), vec![line], "a box crossing a line catches it");

        // The padding catches an object just outside the stroke's own points.
        let dot = RedPenStroke { points: vec![Vec2::new(50.0, 14.0)], pad: 0.0 };
        assert!(red_pen_handles(d, &[dot]).is_empty(), "a bare dot outside the circle catches nothing");
        let dot_pad = RedPenStroke { points: vec![Vec2::new(50.0, 14.0)], pad: 2.0 };
        assert_eq!(red_pen_handles(d, &[dot_pad]), vec![circle], "the stroke padding reaches the circle's edge");

        // Text is caught by a loop around its own box; two strokes collect both areas.
        let text_box = cadcraft_doc::entity_bounds(d, d.entity(text).unwrap().as_ref(), 0);
        let text_loop = RedPenStroke { points: text_box.corners().to_vec(), pad: 0.5 };
        assert_eq!(red_pen_handles(d, std::slice::from_ref(&text_loop)), vec![text], "a loop around the text catches it");
        assert_eq!(red_pen_handles(d, &[loop_around, text_loop]), vec![circle, text], "two strokes collect both areas in model order");
        let _ = far_circle;
    }

    #[test]
    fn red_pen_block_lists_the_area_and_its_objects_with_handles_and_caps_at_max_entities() {
        let _g = lock();
        let mut a = app();
        a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
        a.session.execute("line", &json!({ "points": [[0.0, 0.0], [100.0, 0.0]] })).unwrap();
        a.session.execute("circle", &json!({ "center": [300.0, 300.0], "radius": 5.0 })).unwrap();
        let d = a.session.doc().unwrap();
        let handles: Vec<cadcraft_doc::Handle> = d.model.iter().map(|e| e.handle).collect();
        let stroke =
            RedPenStroke { points: vec![Vec2::new(35.0, 10.0), Vec2::new(65.0, 10.0), Vec2::new(65.0, 40.0), Vec2::new(35.0, 40.0)], pad: 1.0 };
        let block = red_pen_block(d, std::slice::from_ref(&stroke)).expect("a marked area makes a block");
        assert!(block.starts_with("[빨간 펜 표시 영역"), "{block}");
        assert!(block.contains("- 표시 영역: (35, 10)~(65, 40)"), "{block}");
        assert!(block.contains("- 영역 안 객체: 1개"), "{block}");
        assert!(block.contains(&format!("Circle handle {} · 중심 (50, 25) · Ø20", handles[0].hex())), "{block}");
        assert!(!block.contains(&handles[1].hex()) && !block.contains(&handles[2].hex()), "objects outside the area are not listed: {block}");
        assert!(!block.contains('/') && !block.contains('\\'), "the drawing only — no path: {block}");

        // A marked area with no object still describes the area.
        let empty = RedPenStroke { points: vec![Vec2::new(200.0, 200.0), Vec2::new(220.0, 200.0), Vec2::new(220.0, 220.0)], pad: 0.0 };
        let block = red_pen_block(d, &[empty]).unwrap();
        assert!(block.contains("- 영역 안 객체: 0개"), "{block}");
        assert!(block.contains("영역 안에 객체가 없습니다"), "{block}");
        assert!(red_pen_handles(d, &[]).is_empty() && red_pen_block(d, &[]).is_none());

        // The badge line quotes the box and the count.
        crate::i18n::with_language("ko", || {
            let badge = red_pen_badge(&[stroke], 1).unwrap();
            assert_eq!(badge, "빨간 펜 영역: 객체 1개 선택됨 · (35, 10)~(65, 40)");
        });

        // Over MAX_ENTITIES objects: 40 listed and the rest counted as omitted.
        let mut b = app();
        for i in 0..(MAX_ENTITIES + 5) {
            b.session.execute("circle", &json!({ "center": [i as f64, 0.0], "radius": 0.2 })).unwrap();
        }
        let bd = b.session.doc().unwrap();
        let big = RedPenStroke { points: vec![Vec2::new(-1.0, -1.0), Vec2::new(60.0, -1.0), Vec2::new(60.0, 1.0), Vec2::new(-1.0, 1.0)], pad: 0.0 };
        assert_eq!(red_pen_handles(bd, std::slice::from_ref(&big)).len(), MAX_ENTITIES + 5);
        let block = red_pen_block(bd, &[big]).unwrap();
        assert_eq!(block.matches("Circle handle ").count(), MAX_ENTITIES, "{block}");
        assert!(block.contains("- 영역 안 객체: 45개"), "{block}");
        assert!(block.contains("- 객체 좌표 (빨간 펜 영역 40개"), "{block}");
        assert!(block.contains("- … 외 5개 생략"), "{block}");
    }

    #[test]
    fn request_user_text_prefers_the_red_pen_area_over_the_drawing_summary() {
        let info = "[현재 도면 정보 — 참고]\n- 객체: 모델 공간 3개";
        let red = "[빨간 펜 표시 영역 — 사용자가 표시한 영역]\n- 표시 영역: (35, 10)~(65, 40)";
        let on = request_user_text("여기 치수 넣어줘", Some(info), Some(red), true);
        assert!(on.starts_with(red), "{on}");
        assert!(on.ends_with("[요청]\n여기 치수 넣어줘"), "{on}");
        assert!(!on.contains("[현재 도면 정보]"), "the marked area replaces the summary: {on}");
        // The marked area is the user's own marking: it goes even with the summary toggle off.
        let off = request_user_text("여기 치수 넣어줘", Some(info), Some(red), false);
        assert!(off.starts_with(red) && !off.contains("[현재 도면 정보]"), "{off}");
        // A blank red-pen block falls back to the summary rule.
        let blank = request_user_text("원 그려줘", Some(info), Some("  "), true);
        assert!(blank.starts_with(info), "{blank}");
        assert_eq!(request_user_text("원 그려줘", Some(info), None, false), "원 그려줘");
        assert_eq!(request_user_text("원 그려줘", None, None, true), "원 그려줘");
    }

    #[test]
    fn red_pen_button_toggles_the_marking_mode_and_clear_resets_the_area() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        crate::i18n::with_language("ko", || {
            let mut a = app();
            a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280.0, 900.0))
                .with_accessibility_check(false)
                .allow_missing_glyphs()
                .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), a);
            h.run_steps(2);
            OPEN_REQUEST.store(true, Ordering::Relaxed);
            h.run_steps(2);
            assert!(is_open(&h.ctx));
            assert!(!temp::<State>(&h.ctx, STATE_KEY).unwrap().red_pen_on, "the red pen starts off");
            let hint = "도면 위에서 왼쪽 버튼으로 드래그하세요 · Esc로 빨간 펜 끄기";
            assert!(h.query_by_role_and_label(egui::accesskit::Role::Label, hint).is_none(), "no hint while the pen is off");

            // The Red Pen button turns the marking mode on and off again.
            h.get_by_label("빨간 펜").click();
            h.run_steps(2);
            assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().red_pen_on);
            assert!(h.query_by_role_and_label(egui::accesskit::Role::Label, hint).is_some(), "the on hint shows");
            h.get_by_label("빨간 펜").click();
            h.run_steps(2);
            assert!(!temp::<State>(&h.ctx, STATE_KEY).unwrap().red_pen_on);

            // A finished stroke fills the badge with the object count and the area box.
            h.get_by_label("빨간 펜").click();
            h.run_steps(2);
            {
                let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                st.red_pen_strokes.push(RedPenStroke {
                    points: vec![Vec2::new(35.0, 10.0), Vec2::new(65.0, 10.0), Vec2::new(65.0, 40.0), Vec2::new(35.0, 40.0)],
                    pad: 1.0,
                });
                st.red_pen_updated();
                set_temp(&h.ctx, STATE_KEY, st);
            }
            h.run_steps(2);
            let badge = "빨간 펜 영역: 객체 1개 선택됨 · (35, 10)~(65, 40)";
            assert!(h.query_by_role_and_label(egui::accesskit::Role::Label, badge).is_some(), "the badge shows the count and the box");
            assert!(h.query_by_label("지우기").is_some(), "the Clear button appears with a marked area");

            // Clear forgets the strokes and leaves the pen mode.
            h.get_by_label("지우기").click();
            h.run_steps(2);
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(!st.red_pen_on && st.red_pen_strokes.is_empty() && st.red_pen_current.is_empty());
            }
            assert!(h.query_by_role_and_label(egui::accesskit::Role::Label, badge).is_none(), "the badge is gone after Clear");
            assert!(h.query_by_label("지우기").is_none(), "the Clear button is gone too");
        });
    }

    #[test]
    fn closing_the_panel_or_switching_the_drawing_drops_the_red_pen_area() {
        let _g = lock();
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;
        crate::i18n::with_language("ko", || {
            let mut a = app();
            a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280.0, 900.0))
                .with_accessibility_check(false)
                .allow_missing_glyphs()
                .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), a);
            h.run_steps(2);
            let stroke = RedPenStroke { points: vec![Vec2::new(35.0, 10.0), Vec2::new(65.0, 40.0)], pad: 1.0 };
            let mark = |h: &mut Harness<'_, CadApp>| {
                let mut st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                st.red_pen_on = true;
                st.red_pen_strokes.push(stroke.clone());
                st.red_pen_updated();
                set_temp(&h.ctx, STATE_KEY, st);
            };
            OPEN_REQUEST.store(true, Ordering::Relaxed);
            h.run_steps(2);
            assert!(is_open(&h.ctx));
            mark(&mut h);
            h.run_steps(2);
            assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().red_pen_has_area());

            // Closing the panel with its × forgets the strokes and the mode…
            h.get_by_label(crate::i18n::t("Close")).click();
            h.run_steps(2);
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(!st.open && !st.red_pen_on && st.red_pen_strokes.is_empty() && st.red_pen_current.is_empty());
            }
            assert!(!is_open(&h.ctx));

            // …reopening starts with no markings…
            OPEN_REQUEST.store(true, Ordering::Relaxed);
            h.run_steps(2);
            assert!(is_open(&h.ctx));
            {
                let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
                assert!(st.red_pen_strokes.is_empty() && !st.red_pen_on);
            }

            // …and switching the drawing (a new document) drops the old drawing's markings.
            mark(&mut h);
            h.run_steps(2);
            assert!(temp::<State>(&h.ctx, STATE_KEY).unwrap().red_pen_has_area());
            h.state_mut().run("new", json!({})).unwrap();
            h.run_steps(2);
            let st = temp::<State>(&h.ctx, STATE_KEY).unwrap();
            assert!(!st.open && !st.red_pen_on && st.red_pen_strokes.is_empty(), "the old drawing's markings are gone");
            assert!(!is_open(&h.ctx), "the panel is closed on the new drawing");
        });
    }

    /// The point lists of the red-pen stroke paths among a frame's painted shapes.
    fn painted_red_pen_paths(shapes: &[egui::epaint::ClippedShape]) -> Vec<Vec<Pos2>> {
        fn collect(shape: &egui::Shape, out: &mut Vec<Vec<Pos2>>) {
            match shape {
                egui::Shape::Path(p) => {
                    if matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if c == RED_PEN_LINE) {
                        out.push(p.points.clone());
                    }
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for c in shapes {
            collect(&c.shape, &mut out);
        }
        out
    }

    #[test]
    fn red_pen_drag_on_the_canvas_records_a_world_stroke_and_paints_it_without_touching_the_drawing() {
        let _g = lock();
        let mut a = app();
        a.session.execute("circle", &json!({ "center": [50.0, 25.0], "radius": 10.0 })).unwrap();
        a.session.execute("line", &json!({ "points": [[0.0, 0.0], [100.0, 0.0]] })).unwrap();
        let circle = a.session.doc().unwrap().model.iter().next().unwrap().handle;
        let line = a.session.doc().unwrap().model.iter().nth(1).unwrap().handle;
        let (before, undo_before) = (entity_count(&a), a.session.state().unwrap().undo.len());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0));
        let frame = |a: &mut CadApp, events: Vec<egui::Event>| -> Vec<Vec<Pos2>> {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            });
            out.textures_delta.clear();
            painted_red_pen_paths(&out.shapes)
        };
        frame(&mut a, vec![]);
        a.run("aichat", Value::Null).unwrap();
        frame(&mut a, vec![]);
        frame(&mut a, vec![]);
        assert!(is_open(&ctx), "the AI panel is open for the red pen");
        a.run("zoom.extents", json!({})).unwrap();
        frame(&mut a, vec![]);

        // Turn the pen on as the panel's Red Pen button does, then drag a box around the circle.
        {
            let mut st = temp::<State>(&ctx, STATE_KEY).unwrap();
            st.red_pen_on = true;
            set_temp(&ctx, STATE_KEY, st);
        }
        frame(&mut a, vec![]);
        let xf = a.canvas.xf.expect("the canvas has a view transform");
        let p1 = xf.to_screen(Vec2::new(35.0, 10.0));
        let p2 = xf.to_screen(Vec2::new(65.0, 40.0));
        let mid = egui::pos2((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
        assert!(screen.contains(p1) && screen.contains(p2), "the test points are on screen: {p1:?} {p2:?}");
        let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Frame by frame, as real input arrives (the runtime holds a frame's events after a press
        // back for the next pass).
        frame(&mut a, vec![egui::Event::PointerMoved(p1)]);
        frame(&mut a, vec![button(p1, true)]);
        frame(&mut a, vec![egui::Event::PointerMoved(mid)]);
        frame(&mut a, vec![egui::Event::PointerMoved(p2)]);
        let shapes = frame(&mut a, vec![button(p2, false)]);
        // The stroke is painted in the frame it ends, at its world position.
        assert_eq!(shapes.len(), 1, "one red stroke path is painted");
        assert!(shapes[0][0].distance(p1) < 0.5, "{:?} vs {p1:?}", shapes[0][0]);
        {
            let st = temp::<State>(&ctx, STATE_KEY).unwrap();
            assert_eq!(st.red_pen_strokes.len(), 1, "the drag made one stroke");
            let stroke = &st.red_pen_strokes[0];
            assert!(stroke.points.len() >= 2, "{:?}", stroke.points);
            assert!((stroke.points[0] - Vec2::new(35.0, 10.0)).len() < 1.0, "{:?}", stroke.points);
            assert!((stroke.points[stroke.points.len() - 1] - Vec2::new(65.0, 40.0)).len() < 1.0, "{:?}", stroke.points);
            assert!(stroke.pad > 0.0, "the stroke keeps a world padding from the zoom it was drawn at");
            let caught = red_pen_handles(a.session.doc().unwrap(), &st.red_pen_strokes);
            assert!(caught.contains(&circle) && !caught.contains(&line), "{caught:?}");
        }
        // The drawing, its selection and the undo stack are untouched by the pen.
        assert_eq!(entity_count(&a), before);
        assert_eq!(a.session.state().unwrap().undo.len(), undo_before);
        assert!(a.session.selection().is_empty(), "the pen press did not pick anything");
        assert!(a.session.pending_window.is_none(), "the pen drag opened no selection window");

        // The stroke follows the view: after a zoom the same world point paints elsewhere.
        a.session.zoom_about(2.0, Vec2::new(0.0, 0.0)).unwrap();
        frame(&mut a, vec![]);
        let xf = a.canvas.xf.expect("the canvas has a view transform");
        let painted = frame(&mut a, vec![]);
        assert_eq!(painted.len(), 1, "the stroke stays painted after the zoom");
        let expect = xf.to_screen(Vec2::new(35.0, 10.0));
        assert!(painted[0][0].distance(expect) < 0.5, "the painted stroke moved with the view: {:?} vs {expect:?}", painted[0][0]);

        // Esc leaves the red pen mode: the next left drag is the canvas's again.
        a.run("zoom.extents", json!({})).unwrap();
        frame(&mut a, vec![]);
        let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        frame(&mut a, vec![esc]);
        assert!(!temp::<State>(&ctx, STATE_KEY).unwrap().red_pen_on, "Esc turns the red pen off");
        assert_eq!(temp::<State>(&ctx, STATE_KEY).unwrap().red_pen_strokes.len(), 1, "the marked area stays until Clear");
    }
}
