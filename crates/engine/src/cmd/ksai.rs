//! CADCraft 내장 AI 도우미(`KSAI`, 별칭 `aichat`)의 실행 계획 파서·안전 검증·단일 Undo 실행기.
//!
//! AI(또는 사용자가 직접 붙여넣은 JSON)가 돌려준 **실행 계획**은 `[{ "cmd", "params", "label" }]`
//! 형식의 JSON 배열입니다. 펜스된 ```` ```json … ``` ```` 블록이나 `{"steps": [...]}` 객체도 받고,
//! 명령 이름은 별칭(`c`, `rec` 등)과 흔한 별칭(`rect`, `polyline`)을 정규 명령 id로 풀어 줍니다.
//!
//! 안전 장치는 두 겹입니다.
//!
//! - **허용 목록**: 도면 작성·수정·보기·KS 규격 도구([`ALLOWED_COMMANDS`])만 실행합니다. 파일 열기/
//!   저장/닫기, 셸·스크립트·AutoLISP, 내보내기·출력, 삭제·정리, 되돌리기 명령은 실행 전에 거부합니다.
//! - **파라미터 검사**: 파일·경로·셸을 가리키는 키(`path`, `csv`, `dir`, `script`, `url`, …)가
//!   파라미터 안(중첩 포함)에 있으면 거부합니다.
//!
//! 수락된 계획은 **한 턴 = 한 Undo 그룹**으로 실행합니다. 모든 단계를 검증한 뒤 `UNDO BEgin`과
//! 같은 그룹에서 순서대로 실행하고, 도중에 한 단계라도 실패하면 이번 턴에 이미 반영된 단계를 모두
//! 되돌려 도면을 건드리지 않습니다. 성공하면 Ctrl+Z 한 번으로 이번 턴 전체가 되돌아갑니다.
//!
//! `kspaper`·`kstitle`·`ksparts`·`detailview`·`kscalc`·`ksbom`처럼 보고서가 있는 KS 명령은 그
//! 결과를, 나머지는 빈 결과(`null`)를 반환합니다.

use serde_json::{Map, Value, json};

use super::{CommandSpec, bad, find_command, resolve_alias};
use crate::{Result, Session};

const CMD: &str = "ksai";

/// AI 실행 계획에서 허용하는 엔진 명령(정규 id). 도면 작성·수정·보기·KS 규격 도구만 있습니다.
pub const ALLOWED_COMMANDS: &[&str] = &[
    // 그리기
    "line",
    "pline",
    "circle",
    "arc",
    "rectang",
    "ellipse",
    "polygon",
    "donut",
    "point",
    "spline",
    "xline",
    "ray",
    "revcloud",
    "hatch",
    "gradient",
    "solid",
    "mline",
    "helix",
    "boundary",
    "region",
    // 문자·치수·주석
    "text",
    "mtext",
    "texts",
    "leader",
    "qleader",
    "mleader",
    "tolerance",
    "centerline",
    "centermark",
    "dim",
    "dimlinear",
    "dimaligned",
    "dimangular",
    "dimarc",
    "dimdiameter",
    "dimradius",
    "dimordinate",
    "dimcontinue",
    "dimbaseline",
    "dimjogged",
    "qdim",
    // 수정
    "move",
    "copy",
    "rotate",
    "scale",
    "mirror",
    "offset",
    "trim",
    "extend",
    "fillet",
    "chamfer",
    "array",
    "arrayrect",
    "arraypolar",
    "arraypath",
    "explode",
    "join",
    "stretch",
    "lengthen",
    "break",
    "reverse",
    "pedit",
    "splinedit",
    "change",
    "chprop",
    "matchprop",
    "scaletext",
    "align",
    "breakline",
    // 층·특성
    "layer",
    "layer.new",
    "layer.set",
    "layer.current",
    "layerstate.list",
    "color",
    "ltscale",
    "lweight",
    // 보기
    "zoom",
    "zoom.extents",
    "zoom.window",
    "zoom.all",
    "zoom.in",
    "zoom.out",
    "zoom.object",
    "zoom.previous",
    "pan",
    "regen",
    "regenall",
    "redraw",
    // KS 규격 도구
    "kspaper",
    "kstitle",
    "ksparts",
    "detailview",
    "kscalc",
    "ksbom",
    "ksholetable",
    "sheetmetal",
    "spring",
    "partno",
];

/// 파라미터 안에 파일·경로·셸 접근을 가리키는 키가 있으면 거부한다(중첩 객체 포함).
const FORBIDDEN_PARAM_KEYS: &[&str] =
    &["path", "file", "filename", "filepath", "csv", "output", "out", "dir", "folder", "script", "shell", "url", "command"];

/// 파일·세션·셸 명령: 도면 밖(파일 시스템·프로세스·세션)을 건드린다.
const BLOCKED_FILE: &[&str] = &[
    "open",
    "new",
    "qsave",
    "save",
    "saveas",
    "bsave",
    "bsaveas",
    "close",
    "closeall",
    "quit",
    "exit",
    "revert",
    "recover",
    "drawingrecovery",
    "wblock",
    "wblockpick",
    "xopen",
    "xattach",
    "attach",
    "xref",
    "-xref",
    "xbind",
    "xclip",
    "xclipframe",
    "imageattach",
    "image",
    "imageframe",
    "datalink",
    "datalinkupdate",
    "share",
    "import",
    "pdfimport",
    "refedit",
    "refclose",
    "refset",
    "bedit",
    "bclose",
    "appload",
    "reinit",
    "script",
    "lisp",
    "-lisp",
    "shell",
    "options",
    "dsettings",
    "menubar",
    "toolbar",
    "sysvars",
    "document.switch",
    "document.next",
    "document.prev",
];

/// 내보내기·출력 명령.
const BLOCKED_EXPORT: &[&str] = &["preview", "publish", "pdfbook", "tableexport", "compareexport"];

/// 삭제·정리·클립보드·되돌리기 명령.
const BLOCKED_DESTRUCTIVE: &[&str] = &["erase", "erase.selection", "purge", "overkill", "cutclip", "cutbase", "undo", "u", "redo", "mredo"];

/// 허용 목록을 벗어난 명령을 막은 이유. 막힌 명령이 아니면 `None`.
fn blocked_reason(name: &str) -> Option<&'static str> {
    let l = name.to_ascii_lowercase();
    if BLOCKED_FILE.contains(&l.as_str()) || l.starts_with("datalink") || l.starts_with("xref") || l.starts_with("xattach") {
        return Some("파일·세션·셸 명령은 AI 실행 계획에서 막혀 있습니다");
    }
    if BLOCKED_EXPORT.contains(&l.as_str()) || l.starts_with("export") || l.starts_with("plot") || l.starts_with("save") {
        return Some("내보내기·출력 명령은 AI 실행 계획에서 막혀 있습니다");
    }
    if BLOCKED_DESTRUCTIVE.contains(&l.as_str()) || l.starts_with("erase") || l.ends_with(".delete") {
        return Some("삭제·정리·되돌리기 명령은 AI 실행 계획에서 막혀 있습니다");
    }
    if l == "shell" || l.starts_with("shell.") {
        return Some("셸 명령은 AI 실행 계획에서 막혀 있습니다");
    }
    None
}

/// AI가 흔히 쓰는 명령 이름을 엔진 id로 맞춰 준다(`rect` → `rectang`, `polyline` → `pline`).
fn ai_synonym(name: &str) -> &str {
    match name {
        "rect" => "rectang",
        "polyline" => "pline",
        other => other,
    }
}

/// 명령 이름(별칭 포함)을 검증해 정규 명령 id로 푼다. 허용 목록에 없거나 막힌 명령이면 이유를 적은
/// 오류를 돌려준다.
pub fn validate_cmd(name: &str) -> std::result::Result<String, String> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err("명령 이름이 비어 있습니다".into());
    }
    if let Some(why) = blocked_reason(&lower) {
        return Err(format!("`{}` 명령은 허용되지 않습니다 — {why}", name.trim()));
    }
    let id = resolve_alias(ai_synonym(&lower));
    if let Some(why) = blocked_reason(&id) {
        return Err(format!("`{}` 명령은 허용되지 않습니다 — {why}", name.trim()));
    }
    if ALLOWED_COMMANDS.contains(&id.as_str()) {
        return Ok(id);
    }
    if find_command(&id).is_none() {
        return Err(format!("알 수 없는 명령입니다: `{}`", name.trim()));
    }
    Err(format!("`{}` 명령은 AI 실행 계획에서 허용되지 않습니다 (안전 목록에 없음)", name.trim()))
}

/// AI 실행 계획의 한 단계.
#[derive(Clone, Debug, PartialEq)]
pub struct AiStep {
    /// 정규 엔진 명령 id (별칭을 푼 값).
    pub cmd: String,
    /// 계획에 적혀 있던 원래 이름.
    pub raw_cmd: String,
    /// 명령 파라미터(항상 JSON 객체).
    pub params: Value,
    /// 미리보기에 보여 줄 짧은 설명(없으면 명령 id).
    pub label: String,
}

impl AiStep {
    /// 미리보기·재실행용 JSON(`{ "cmd", "params", "label" }`).
    pub fn to_json(&self) -> Value {
        json!({ "cmd": self.cmd, "params": self.params, "label": self.label })
    }
}

/// 검증을 마친 AI 실행 계획.
#[derive(Clone, Debug, PartialEq)]
pub struct AiPlan {
    pub steps: Vec<AiStep>,
}

impl AiPlan {
    /// 단계 배열 JSON(`[{ "cmd", "params", "label" }]`).
    pub fn to_json(&self) -> Value {
        Value::Array(self.steps.iter().map(AiStep::to_json).collect())
    }
}

/// 파라미터 안(중첩 객체·배열 포함)에 파일·경로·셸 키가 있는지 검사한다.
fn param_violation(v: &Value, at: &str) -> Option<String> {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                if FORBIDDEN_PARAM_KEYS.contains(&k.to_ascii_lowercase().as_str()) {
                    return Some(format!("`{at}{k}` 파라미터는 허용되지 않습니다 (파일·경로·셸 접근 차단)"));
                }
                if let Some(why) = param_violation(val, &format!("{at}{k}.")) {
                    return Some(why);
                }
            }
            None
        }
        Value::Array(a) => a.iter().enumerate().find_map(|(i, val)| param_violation(val, &format!("{at}{i}."))),
        _ => None,
    }
}

/// JSON 객체 하나(단계)를 검증해 [`AiStep`]으로 바꾼다.
fn parse_step(n: usize, item: &Value) -> std::result::Result<AiStep, String> {
    let obj = item.as_object().ok_or_else(|| format!("{n}번째 단계가 JSON 객체가 아닙니다"))?;
    let raw_cmd = obj
        .get("cmd")
        .or_else(|| obj.get("command"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{n}번째 단계에 `cmd` 문자열이 없습니다"))?;
    let cmd = validate_cmd(raw_cmd).map_err(|e| format!("{n}번째 단계: {e}"))?;
    let params = match obj.get("params").or_else(|| obj.get("parameters")).or_else(|| obj.get("arguments")).or_else(|| obj.get("args")) {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(p @ Value::Object(_)) => p.clone(),
        Some(_) => return Err(format!("{n}번째 단계 `{raw_cmd}`의 `params`는 JSON 객체여야 합니다")),
    };
    if let Some(why) = param_violation(&params, "") {
        return Err(format!("{n}번째 단계 `{raw_cmd}`: {why}"));
    }
    let label = obj
        .get("label")
        .or_else(|| obj.get("description"))
        .or_else(|| obj.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| cmd.clone());
    Ok(AiStep { cmd, raw_cmd: raw_cmd.to_string(), params, label })
}

/// 단계 배열을 검증해 계획으로 만든다.
fn plan_from_steps(steps: &[Value]) -> std::result::Result<AiPlan, String> {
    if steps.is_empty() {
        return Err("실행 계획이 비어 있습니다 (`steps: []`)".into());
    }
    let mut out = Vec::with_capacity(steps.len());
    for (i, item) in steps.iter().enumerate() {
        out.push(parse_step(i + 1, item)?);
    }
    Ok(AiPlan { steps: out })
}

/// 실행 계획 JSON 값(배열, `{steps: [...]}` 객체, 또는 단계 객체 하나)을 검증해 계획으로 만든다.
pub fn parse_plan_value(v: &Value) -> std::result::Result<AiPlan, String> {
    match v {
        Value::Array(a) => plan_from_steps(a),
        Value::Object(m) => {
            if m.contains_key("cmd") || m.contains_key("command") {
                return plan_from_steps(std::slice::from_ref(v));
            }
            let steps = ["steps", "plan", "actions", "commands"]
                .iter()
                .find_map(|k| m.get(*k).and_then(Value::as_array))
                .ok_or_else(|| "JSON 객체에 `steps` 배열이 없습니다".to_string())?;
            plan_from_steps(steps)
        }
        _ => Err("실행 계획은 JSON 배열이어야 합니다".into()),
    }
}

/// 응답 글에서 JSON 후보(펜스 블록 → 전체 글 → 첫 `[`/`{`부터 마지막 `]`/`}`까지)를 순서대로 모은다.
fn extract_candidates(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut buf = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if in_fence {
            if t.starts_with("```") {
                in_fence = false;
                let b = buf.trim();
                if !b.is_empty() {
                    out.push(b.to_string());
                }
            } else {
                buf.push_str(line);
                buf.push('\n');
            }
        } else if t.starts_with("```") {
            in_fence = true;
            buf.clear();
        }
    }
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    if let Some(start) = trimmed.find(['[', '{'])
        && let Some(end) = trimmed.rfind([']', '}'])
        && end > start
    {
        let span = &trimmed[start..=end];
        if span != trimmed {
            out.push(span.to_string());
        }
    }
    out
}

/// AI 응답 글(마크다운 펜스·설명 섞임 포함)이나 붙여넣은 글에서 실행 계획을 뽑아 검증한다.
pub fn parse_plan_text(text: &str) -> std::result::Result<AiPlan, String> {
    let mut first_err: Option<String> = None;
    for candidate in extract_candidates(text) {
        let Ok(v) = serde_json::from_str::<Value>(&candidate) else { continue };
        match parse_plan_value(&v) {
            Ok(plan) => return Ok(plan),
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    Err("AI 응답에서 JSON 실행 계획을 찾지 못했습니다. ```json [...] ``` 블록이나 [...] 배열이 필요합니다".into())
}

/// 검증된 계획을 한 Undo 그룹으로 실행한다. 도중에 실패하면 이번 턴에 반영된 단계를 모두 되돌리고
/// 오류를 돌려준다.
pub fn execute_plan(s: &mut Session, plan: &AiPlan) -> Result<Value> {
    if plan.steps.is_empty() {
        return Err(bad(CMD, "실행 계획이 비어 있습니다"));
    }
    // 실행 전에 모든 단계를 다시 검증한다(어떤 경로로 만든 계획이든 허용 목록 밖은 실행하지 않는다).
    for (i, step) in plan.steps.iter().enumerate() {
        if !ALLOWED_COMMANDS.contains(&step.cmd.as_str()) {
            return Err(bad(CMD, format!("{}번째 단계 `{}`는 허용되지 않습니다", i + 1, step.cmd)));
        }
        if let Some(why) = param_violation(&step.params, "") {
            return Err(bad(CMD, format!("{}번째 단계: {why}", i + 1)));
        }
    }
    let depth_before = s.state()?.undo.len();
    let mut outcomes = Vec::with_capacity(plan.steps.len());
    let mut failure: Option<(usize, String)> = None;
    s.state_mut()?.begin_undo_group();
    for (i, step) in plan.steps.iter().enumerate() {
        match s.execute(&step.cmd, &step.params) {
            Ok(v) => {
                let message = v.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                outcomes.push(json!({ "cmd": step.cmd, "label": step.label, "ok": true, "message": message }));
            }
            Err(e) => {
                failure = Some((i, e.to_string()));
                break;
            }
        }
    }
    s.state_mut()?.end_undo_group();
    if let Some((i, err)) = failure {
        // 한 단계라도 실패하면 이번 턴 전체를 되돌린다 — 도면에 반쯤 그린 상태를 남기지 않는다.
        let mut undone = 0;
        while s.state()?.undo.len() > depth_before && undone <= plan.steps.len() + 2 {
            match s.undo()? {
                Some(_) => undone += 1,
                None => break,
            }
        }
        let st = &plan.steps[i];
        return Err(bad(CMD, format!("{}번째 단계({}: {}) 실행 실패 — 이번 턴 전체를 되돌렸습니다: {err}", i + 1, st.cmd, st.label)));
    }
    let n = outcomes.len();
    let labels: Vec<&str> = plan.steps.iter().map(|st| st.label.as_str()).collect();
    Ok(json!({
        "executed": n,
        "steps": outcomes,
        "undoGroup": true,
        "message": format!("AI 실행 계획 {n}단계를 실행했습니다. (Ctrl+Z 한 번으로 전체 취소) — {}", labels.join(", ")),
    }))
}

/// `KSAI` 명령: `plan`(문자열 또는 단계 배열)이나 `steps`를 받아 검증(`dryRun`) 또는 한 Undo 그룹으로
/// 실행한다.
fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let plan_value = p.get("plan").or_else(|| p.get("steps")).or_else(|| p.get("json"));
    let Some(plan_value) = plan_value.filter(|v| !v.is_null()) else {
        return Err(bad(CMD, "`plan`(응답 글 또는 단계 배열) 또는 `steps`가 필요합니다"));
    };
    let plan = match plan_value.as_str() {
        Some(text) => parse_plan_text(text).map_err(|e| bad(CMD, e))?,
        None => parse_plan_value(plan_value).map_err(|e| bad(CMD, e))?,
    };
    if p.get("dryRun").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(json!({
            "valid": true,
            "count": plan.steps.len(),
            "steps": plan.to_json(),
            "message": format!("AI 실행 계획 {}단계가 유효합니다. (미리보기만, 실행 안 함)", plan.steps.len()),
        }));
    }
    execute_plan(s, &plan)
}

/// The `KSAI` command description.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "AI Assistant...", run)
            .menu(&["Util", "AI Assistant..."])
            .alias(&["aichat", "aiassistant"])
            .noundo()
            .params(
                "{plan?: string (markdown fenced JSON or raw JSON reply) | [{cmd, params?, label?}], steps?: [{cmd, params?, label?}], dryRun?: bool (validate only)} → {executed, steps: [{cmd, label, ok, message}], undoGroup: true, message} or with dryRun {valid: true, count, steps, message}: runs an AI action plan — a JSON array of {cmd, params, label} steps using allowlisted drawing, modify, view and KS commands (line, circle, arc, rectang, pline, text, mtext, dimlinear, layer, move, copy, rotate, scale, offset, fillet, chamfer, zoom, kspaper, kstitle, ksparts, detailview, kscalc, ksbom, ksholetable, sheetmetal, spring, etc.); blocks file, session, shell, export, delete and undo commands and file-like parameters; validates every step first and runs the accepted plan in one undo group (a failing step rolls the whole turn back; one Ctrl+Z reverts the whole turn). Without parameters the app opens the built-in AI assistant palette",
            ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> Session {
        Session::new()
    }

    fn entity_count(s: &Session) -> usize {
        s.doc().unwrap().model.iter().count()
    }

    #[test]
    fn allowed_commands_all_exist_in_the_registry_and_are_never_blocked() {
        for id in ALLOWED_COMMANDS {
            assert!(find_command(id).is_some(), "allowed command `{id}` is not in the registry");
            assert!(blocked_reason(id).is_none(), "allowed command `{id}` is also on the blocked list");
            assert_eq!(validate_cmd(id).as_deref(), Ok(*id));
        }
    }

    #[test]
    fn parses_a_raw_json_array_plan_with_defaults_and_aliases() {
        let plan = parse_plan_text(
            r#"[{"cmd":"line","params":{"points":[[0,0],[100,0]]},"label":"윗변"},{"command":"c","args":{"center":[50,50],"radius":20}}]"#,
        )
        .unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[0].cmd, "line");
        assert_eq!(plan.steps[0].label, "윗변");
        assert_eq!(plan.steps[0].params["points"], json!([[0, 0], [100, 0]]));
        assert_eq!(plan.steps[1].cmd, "circle", "alias c resolves to circle");
        assert_eq!(plan.steps[1].label, "circle", "missing label defaults to the canonical command id");
        assert_eq!(plan.steps[1].params["radius"], 20);
    }

    #[test]
    fn parses_a_fenced_json_block_inside_a_markdown_reply() {
        let reply = "도면에 A3 도곽과 원 하나를 그리겠습니다.\n\n```json\n[\n  {\"cmd\": \"kspaper\", \"params\": {\"size\": \"a3\", \"scale\": 1.0, \"orientation\": \"landscape\", \"title_block\": false}, \"label\": \"A3 도곽\"},\n  {\"cmd\": \"circle\", \"params\": {\"center\": [50, 50], \"radius\": 20}, \"label\": \"플랜지 원\"}\n]\n```\n\n수락하시면 실행합니다.";
        let plan = parse_plan_text(reply).unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[0].cmd, "kspaper");
        assert_eq!(plan.steps[1].label, "플랜지 원");
    }

    #[test]
    fn parses_an_object_with_a_steps_array_and_single_step_object() {
        let plan =
            parse_plan_text(r#"{"message":"확인용","steps":[{"cmd":"rect","params":{"p1":[0,0],"p2":[100,60]},"description":"외곽 사각형"}]}"#)
                .unwrap();
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].cmd, "rectang", "AI synonym rect resolves to rectang");
        assert_eq!(plan.steps[0].label, "외곽 사각형");
        let single = parse_plan_text(r#"{"cmd":"text","params":{"at":[10,10],"text":"M10","height":3.5}}"#).unwrap();
        assert_eq!(single.steps[0].cmd, "text");
    }

    #[test]
    fn rejects_invalid_json_empty_plans_and_malformed_steps() {
        let e = parse_plan_text("죄송합니다, 무엇을 그릴지 알려 주세요.").unwrap_err();
        assert!(e.contains("JSON"), "{e}");
        let e = parse_plan_text("[]").unwrap_err();
        assert!(e.contains("비어"), "{e}");
        let e = parse_plan_text(r#"{"steps":[]}"#).unwrap_err();
        assert!(e.contains("비어"), "{e}");
        let e = parse_plan_text(r#"[{"params":{"radius":5}}]"#).unwrap_err();
        assert!(e.contains("cmd"), "{e}");
        let e = parse_plan_text(r#"[{"cmd":"line","params":[1,2]}]"#).unwrap_err();
        assert!(e.contains("params"), "{e}");
        let e = parse_plan_text(r#"[{"cmd":"line","params":{}}, 42]"#).unwrap_err();
        assert!(e.contains("2번째"), "{e}");
        // A fenced block that parses as JSON but fails validation reports why instead of falling through.
        let e = parse_plan_text("```json\n[{\"cmd\":\"quit\"}]\n```").unwrap_err();
        assert!(e.contains("허용되지 않습니다"), "{e}");
    }

    #[test]
    fn allowlist_blocks_file_shell_export_and_destructive_commands() {
        for (cmd, needle) in [
            ("quit", "파일"),
            ("save", "막혀"),
            ("open", "파일"),
            ("script", "파일"),
            ("shell", "셸"),
            ("plot", "내보내기"),
            ("exportpdf", "내보내기"),
            ("export", "내보내기"),
            ("erase", "삭제"),
            ("purge", "삭제"),
            ("layer.delete", "삭제"),
            ("undo", "삭제"),
        ] {
            let e = validate_cmd(cmd).unwrap_err();
            assert!(e.contains(needle), "{cmd}: {e}");
        }
        // A blocked command anywhere in a plan refuses the whole plan before any step runs.
        let e = parse_plan_text(r#"[{"cmd":"line","params":{"points":[[0,0],[1,1]]}},{"cmd":"save","params":{}}]"#).unwrap_err();
        assert!(e.contains("2번째"), "{e}");
        assert!(e.contains("허용되지 않습니다"), "{e}");
        let e = validate_cmd("definitelynotacommand").unwrap_err();
        assert!(e.contains("알 수 없는"), "{e}");
    }

    #[test]
    fn allowlist_covers_the_drawing_and_ks_commands_the_brief_lists() {
        for cmd in [
            "line",
            "circle",
            "arc",
            "rectang",
            "rect",
            "polyline",
            "pl",
            "text",
            "mtext",
            "dim",
            "dimlinear",
            "layer",
            "kspaper",
            "kstitle",
            "ksparts",
            "detailview",
            "kscalc",
            "ksbom",
            "ksholetable",
            "zoom.extents",
            "move",
            "copy",
            "rotate",
            "scale",
            "offset",
            "fillet",
            "chamfer",
        ] {
            assert!(validate_cmd(cmd).is_ok(), "`{cmd}` should be allowed: {:?}", validate_cmd(cmd));
        }
    }

    #[test]
    fn forbidden_parameter_keys_are_blocked_at_any_depth() {
        let e = parse_plan_text(r#"[{"cmd":"ksbom","params":{"csv":"C:\\temp\\bom.csv"}}]"#).unwrap_err();
        assert!(e.contains("csv"), "{e}");
        let e = parse_plan_text(r#"[{"cmd":"line","params":{"points":[[0,0],[1,1]],"meta":{"path":"x"}}}]"#).unwrap_err();
        assert!(e.contains("path"), "{e}");
        let e = parse_plan_text(r#"[{"cmd":"line","params":{"script":"rm -rf /"}}]"#).unwrap_err();
        assert!(e.contains("script"), "{e}");
    }

    #[test]
    fn ksholetable_is_allowed_in_ai_plans_but_its_csv_and_path_parameters_stay_blocked() {
        assert_eq!(validate_cmd("ksholetable").as_deref(), Ok("ksholetable"));
        // The safe parameters pass and the step runs inside the AI turn's undo group.
        let plan = parse_plan_text(
            r#"[{"cmd":"ksholetable","params":{"origin":[10,20],"sort":"diameter","prefix":"H","only_selected":false},"label":"원 좌표표"}]"#,
        )
        .unwrap();
        assert_eq!(plan.steps[0].cmd, "ksholetable");
        assert_eq!(plan.steps[0].params["origin"], json!([10, 20]));
        // csv and path are still refused by the existing guardrail, wherever they appear.
        for params in [r#"{"csv":"C:\\temp\\holes.csv"}"#, r#"{"path":"holes.csv"}"#, r#"{"origin":[0,0],"meta":{"csv":"holes.csv"}}"#] {
            let e = parse_plan_text(&format!(r#"[{{"cmd":"ksholetable","params":{params}}}]"#)).unwrap_err();
            assert!(e.contains("허용되지 않습니다") && (e.contains("csv") || e.contains("path")), "{params}: {e}");
        }

        let mut s = session();
        let steps = json!([
            { "cmd": "circle", "params": { "center": [10, 10], "radius": 5 }, "label": "원 1" },
            { "cmd": "circle", "params": { "center": [30, 20], "radius": 9 }, "label": "원 2" },
            { "cmd": "ksholetable", "params": { "origin": [0, 0], "sort": "x" }, "label": "원 좌표표" }
        ]);
        let r = s.execute("ksai", &json!({ "steps": steps })).unwrap();
        assert_eq!(r["executed"], 3);
        let d = s.doc().unwrap();
        assert!(d.model.iter().any(|e| e.common.layer == "KS_HOLETABLE"), "the hole table was drawn");
        assert!(d.model.iter().any(|e| matches!(&e.kind, cadcraft_doc::EntityKind::Text(t) if t.value == "H2")), "labels were drawn");
        // One Ctrl+Z reverts the whole AI turn (circles, labels and the table).
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(entity_count(&s), 0);
    }

    #[test]
    fn plan_executes_in_one_undo_group_and_a_single_undo_reverts_the_whole_turn() {
        let mut s = session();
        let steps = json!([
            { "cmd": "line", "params": { "points": [[0, 0], [100, 0]] }, "label": "윗변" },
            { "cmd": "circle", "params": { "center": [50, 25], "radius": 20 }, "label": "원" },
            { "cmd": "text", "params": { "at": [10, 10], "text": "TEST", "height": 3.5 }, "label": "문자" }
        ]);
        let r = s.execute("ksai", &json!({ "steps": steps })).unwrap();
        assert_eq!(r["executed"], 3);
        assert_eq!(r["undoGroup"], true);
        assert_eq!(r["steps"][0]["cmd"], "line");
        assert_eq!(r["steps"][0]["ok"], true);
        assert!(r["message"].as_str().unwrap().contains("3단계"));
        assert_eq!(entity_count(&s), 3);
        let undo_depth = s.state().unwrap().undo.len();
        assert_eq!(undo_depth, 1, "the whole plan is one undo step");
        assert_eq!(s.state().unwrap().undo[0].label, "Group");
        // One Ctrl+Z (undo count 1) reverts all three steps.
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(entity_count(&s), 0);
        assert!(s.state().unwrap().undo.is_empty());
    }

    #[test]
    fn ks_plan_runs_through_kspaper_and_kstitle_in_the_same_group() {
        let mut s = session();
        let steps = json!([
            { "cmd": "kspaper", "params": { "size": "a4", "scale": 1.0, "orientation": "landscape", "title_block": false }, "label": "A4 도곽" },
            { "cmd": "kstitle", "params": { "company": "경민테크(주)", "drawingTitle": "테스트 도면", "drawingNo": "KM-0001", "author": "이해광" }, "label": "표제란" }
        ]);
        let r = s.execute("ksai", &json!({ "steps": steps })).unwrap();
        assert_eq!(r["executed"], 2);
        let d = s.doc().unwrap();
        assert!(d.model.iter().any(|e| e.common.xdata.iter().any(|t| t.code == 1001 && t.value == "KS_TITLE")), "title block drawn");
        let before = entity_count(&s);
        assert!(before > 0);
        s.execute("undo", &json!({ "count": 1 })).unwrap();
        assert_eq!(entity_count(&s), 0, "one undo removes the frame, the title block and everything");
    }

    #[test]
    fn a_failing_step_rolls_back_the_whole_turn_and_leaves_the_drawing_untouched() {
        let mut s = session();
        s.execute("line", &json!({ "points": [[0, 0], [10, 10]] })).unwrap();
        let before_count = entity_count(&s);
        let before_undo = s.state().unwrap().undo.len();
        let steps = json!([
            { "cmd": "line", "params": { "points": [[0, 0], [100, 0]] }, "label": "윗변" },
            { "cmd": "circle", "params": { "center": [50, 25] }, "label": "반지름 없는 원" }
        ]);
        let e = s.execute("ksai", &json!({ "steps": steps })).unwrap_err().to_string();
        assert!(e.contains("2번째"), "{e}");
        assert!(e.contains("되돌렸"), "{e}");
        assert_eq!(entity_count(&s), before_count, "the first step was rolled back too");
        assert_eq!(s.state().unwrap().undo.len(), before_undo, "a failed turn leaves no undo step");
    }

    #[test]
    fn blocked_plans_are_refused_before_any_step_runs() {
        let mut s = session();
        let steps = json!([
            { "cmd": "line", "params": { "points": [[0, 0], [100, 0]] } },
            { "cmd": "quit", "params": {} }
        ]);
        let e = s.execute("ksai", &json!({ "steps": steps })).unwrap_err().to_string();
        assert!(e.contains("허용되지 않습니다"), "{e}");
        assert_eq!(entity_count(&s), 0);
        assert!(s.state().unwrap().undo.is_empty());
    }

    #[test]
    fn dry_run_validates_a_plan_without_touching_the_drawing() {
        let mut s = session();
        let steps = json!([{ "cmd": "line", "params": { "points": [[0, 0], [100, 0]] }, "label": "윗변" }]);
        let r = s.execute("ksai", &json!({ "steps": steps, "dryRun": true })).unwrap();
        assert_eq!(r["valid"], true);
        assert_eq!(r["count"], 1);
        assert_eq!(r["steps"][0]["cmd"], "line");
        assert_eq!(entity_count(&s), 0);
        assert!(s.state().unwrap().undo.is_empty());
    }

    #[test]
    fn plan_accepts_a_fenced_string_and_reports_missing_parameters() {
        let mut s = session();
        let text = "```json\n[{\"cmd\":\"circle\",\"params\":{\"center\":[10,10],\"radius\":5},\"label\":\"원\"}]\n```";
        let r = s.execute("ksai", &json!({ "plan": text })).unwrap();
        assert_eq!(r["executed"], 1);
        assert_eq!(entity_count(&s), 1);
        let e = s.execute("ksai", &json!({})).unwrap_err().to_string();
        assert!(e.contains("plan"), "{e}");
    }
}
