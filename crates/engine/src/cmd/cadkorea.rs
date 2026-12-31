//! CADKOREA — the floating utility palette's tools: stage 1 (text and numbers, v5.19) and stage 2
//! (lines and shapes, v5.20) and stage 3 (blocks, tables, drawing management and layers, v5.22;
//! fork `feat/multiplot-v2` only).
//!
//! Every button of the CADKOREA window runs one of these engine commands (or an existing command
//! such as `FIND`, `QSELECT`, `LAYOFF` …), so each tool also works headless through the automation
//! interface. The window's catalogue ([`ACTIONS`], [`TABS`]) lives here too, so the panel and the
//! headless `cadkorea` command describe the same tabs and buttons. The stage-2 and stage-3 commands
//! live in the `stage2` and `stage3` submodules.
//!
//! The text tools work on the selected `TEXT` and `MTEXT` objects (or explicit `handles`), change
//! them through the drawing so Undo (`U`) and Redo restore the whole step, and report what they
//! did in `message`. An `MTEXT` whose contents are rewritten keeps its text as plain text: inline
//! formatting codes (`\f…;`, `\H…;`, …) are dropped and `\P` line breaks are kept as typed lines.

use std::collections::BTreeMap;

use cadcraft_doc::{EntityKind, HAlign, Handle, VAlign, entity_bounds, mtext_literal};
use cadcraft_geom::{Bounds2, Vec2};
use serde_json::{Value, json};

mod stage2;
mod stage3;

use super::draw::make_text;
use super::{CommandSpec, bad, bool_or, f64_or, helpers, point_param, size_param, str_param, targets};
use crate::{Result, Session};

/// Version the CADKOREA window and its command catalogue belong to.
pub const VERSION: &str = "5.22";

// ---------------------------------------------------------------------------------------------
// The palette's tabs, actions and default favorites
// ---------------------------------------------------------------------------------------------

/// One of the four tabs of the CADKOREA window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Text,
    Shape,
    Drawing,
    Filter,
}

impl Tab {
    /// The tabs in display order.
    pub const ALL: [Tab; 4] = [Tab::Text, Tab::Shape, Tab::Drawing, Tab::Filter];

    /// Stable key stored in the interface settings.
    pub fn key(self) -> &'static str {
        match self {
            Tab::Text => "text",
            Tab::Shape => "shape",
            Tab::Drawing => "drawing",
            Tab::Filter => "filter",
        }
    }

    /// English i18n key of the tab label shown in the window.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Text => "Text & Numbers",
            Tab::Shape => "Lines & Shapes",
            Tab::Drawing => "Drawing",
            Tab::Filter => "Filter & Layers",
        }
    }

    /// The tab for a stored key; `None` when unknown.
    pub fn parse(key: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.key() == key)
    }
}

/// How the window invokes an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invoke {
    /// `app.run(command, params)` — a JSON command, with the form's parameters when it has a form.
    Run,
    /// `app.start(command)` — an interactive command or a dialog (`FIND`, `QSELECT`, `REVCLOUD` …).
    Start,
    /// UI-only: the symbols panel copies a character to the clipboard.
    Ui,
}

/// One button of the CADKOREA window.
#[derive(Clone, Copy, Debug)]
pub struct Action {
    /// Stable key (also the engine command id for the stage-1 tools).
    pub id: &'static str,
    /// The engine command that runs the action (empty for UI-only actions).
    pub command: &'static str,
    pub tab: Tab,
    pub invoke: Invoke,
    /// English i18n key of the full button label.
    pub label: &'static str,
    /// English i18n key of the short label shown on the collapsed pill bar.
    pub short: &'static str,
    /// English i18n key of the tooltip explaining the action.
    pub tip: &'static str,
    /// Search keywords: Korean words, English words and the AutoCAD-style command names (kept in
    /// the background for the search box only; never shown as a button name).
    pub keywords: &'static [&'static str],
}

/// Every action of the CADKOREA window, grouped by tab in display order.
pub const ACTIONS: &[Action] = &[
    // ---- 글자·숫자 (Text & Numbers) ----
    Action {
        id: "cknum",
        command: "cknum",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Auto Number Text",
        short: "Number",
        tip: "Number selected texts in order with a prefix, start, step, zero-pad and suffix",
        keywords: &["번호", "자동", "번호매기기", "번호매기기", "숫자증가", "일련번호", "TCOUNT", "CKNUM", "number", "increment"],
    },
    Action {
        id: "cksum",
        command: "cksum",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Number Sum & Average",
        short: "Sum",
        tip: "Sum, average, count, minimum and maximum of the numbers in selected texts",
        keywords: &["합계", "평균", "개수", "최소", "최대", "더하기", "합", "SUM", "CKSUM", "sum", "average"],
    },
    Action {
        id: "ckcalc",
        command: "ckcalc",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Number Calculator",
        short: "Calc",
        tip: "Add, subtract, multiply or divide the numbers in selected texts all at once",
        keywords: &["사칙연산", "계산", "연산", "더하기", "빼기", "곱하기", "나누기", "CKCALC", "calculate", "calc"],
    },
    Action {
        id: "ckswap",
        command: "ckswap",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Swap Text Contents",
        short: "Swap",
        tip: "Swap the contents of two selected texts",
        keywords: &["맞바꾸기", "스왑", "두글자", "바꾸기", "CKSWAP", "TSW", "swap"],
    },
    Action {
        id: "ckcopy",
        command: "ckcopy",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Copy Text Content",
        short: "Copy",
        tip: "Copy the first selected text's contents to the other selected texts",
        keywords: &["복사", "내용복사", "덮어쓰기", "CKCOPY", "copy"],
    },
    Action {
        id: "ckcomma",
        command: "ckcomma",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Thousands Separator",
        short: "Comma",
        tip: "Insert or remove thousands separators (, or .) in the numbers of selected texts",
        keywords: &["콤마", "천단위", "쉼표", "점", "자릿수", "CKCOMMA", "comma", "thousands"],
    },
    Action {
        id: "ckspace",
        command: "ckspace",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Space Between Characters",
        short: "Space",
        tip: "Put one space between the characters of selected texts",
        keywords: &["띄어쓰기", "자간", "글자사이", "간격", "CKSPACE", "space"],
    },
    Action {
        id: "ckaffix",
        command: "ckaffix",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Add Prefix / Suffix",
        short: "Affix",
        tip: "Add the same text in front and/or behind selected texts",
        keywords: &["머리말", "꼬리말", "접두사", "접미사", "앞뒤", "CKAFFIX", "prefix", "suffix"],
    },
    Action {
        id: "cktrim",
        command: "cktrim",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Trim Text Ends",
        short: "Trim",
        tip: "Delete characters from the start and/or the end of selected texts",
        keywords: &["앞뒤", "글자지우기", "삭제", "자르기", "특정위치", "CKTRIM", "trim"],
    },
    Action {
        id: "ckstyle",
        command: "ckstyle",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Text Size / Width",
        short: "Text Size",
        tip: "Change the height, width factor and style of selected texts",
        keywords: &["크기", "폭", "높이", "글자크기", "스타일", "글꼴", "CKTEXTSTYLE", "height", "width", "style"],
    },
    Action {
        id: "ckalign",
        command: "ckalign",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Align Texts",
        short: "Align",
        tip: "Line selected texts up on a common vertical (X) or horizontal (Y) line",
        keywords: &["정렬", "줄맞춤", "줄맞추기", "가운데", "수직", "수평", "CKALIGN", "align"],
    },
    Action {
        id: "ckbox",
        command: "ckbox",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Text Border Box",
        short: "Text Box",
        tip: "Draw a rectangle around each selected text with a small padding",
        keywords: &["테두리", "상자", "박스", "프레임", "사각", "CKBOX", "box"],
    },
    Action {
        id: "ckduptext",
        command: "ckduptext",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Find Duplicate Text",
        short: "Duplicates",
        tip: "Find texts with the same content at the same insertion point and select them (optionally delete extras)",
        keywords: &["중복", "겹친글자", "같은글자", "검출", "찾기", "CKDUPTEXT", "DUPTEXT", "duplicate"],
    },
    Action {
        id: "cksymbols",
        command: "",
        tab: Tab::Text,
        invoke: Invoke::Ui,
        label: "Special Characters",
        short: "Symbols",
        tip: "Click a symbol such as Ø, ±, °, ×, ≤, R, t= to copy it to the clipboard",
        keywords: &["특수문자", "기호", "심볼", "지름", "도수", "SYMBOLS", "symbol"],
    },
    Action {
        id: "ckcount",
        command: "ckcount",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Count Selected Objects",
        short: "Count",
        tip: "Count the selected objects by type right away",
        keywords: &["개수", "세기", "카운트", "집계", "갯수", "CKCOUNT", "count"],
    },
    Action {
        id: "find",
        command: "find",
        tab: Tab::Text,
        invoke: Invoke::Start,
        label: "Find & Replace",
        short: "Find",
        tip: "Open the Find and Replace dialog for drawing texts",
        keywords: &["찾기", "바꾸기", "치환", "검색", "FIND", "replace"],
    },
    Action {
        id: "txt2mtxt",
        command: "txt2mtxt",
        tab: Tab::Text,
        invoke: Invoke::Run,
        label: "Merge to MText",
        short: "Merge",
        tip: "Merge the selected single-line texts into one multiline text",
        keywords: &["여러줄", "합치기", "합치기", "문단", "MTEXT", "TXT2MTXT", "merge"],
    },
    // ---- 선·도형 (Lines & Shapes) — 2단계 (v5.20) ----
    Action {
        id: "cklen",
        command: "cklen",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Line Length Sum",
        short: "Length Sum",
        tip: "Total, count and average length of the selected lines, arcs, circles and polylines, with an optional text result",
        keywords: &["길이", "선길이", "총길이", "평균길이", "LEN", "cklen", "length", "total length"],
    },
    Action {
        id: "ckflat",
        command: "ckflat",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Flatten to Z = 0",
        short: "Z = 0",
        tip: "Set the Z height of the selected objects (lines, circles, arcs, text, polylines …) to 0",
        keywords: &["높이", "평면", "평면화", "높이0", "Z=0", "z0", "flatten", "ckflat", "FLATTEN"],
    },
    Action {
        id: "ckrad",
        command: "ckrad",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Circle Radius",
        short: "Radius",
        tip: "Change the radius of every selected circle to one value",
        keywords: &["반지름", "원", "라디우스", "radius", "ckrad"],
    },
    Action {
        id: "cklwidth",
        command: "cklwidth",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Line Width & Weight",
        short: "Line Width",
        tip: "Change the uniform width of selected polylines or the lineweight of selected objects in one go",
        keywords: &["두께", "폭", "선가중치", "굵기", "일정폭", "lineweight", "width", "cklwidth"],
    },
    Action {
        id: "ckjoin",
        command: "ckjoin",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Join Broken Lines",
        short: "Join Lines",
        tip: "Join lines and open polylines whose endpoints meet within the tolerance into one polyline (directions are reversed automatically)",
        keywords: &["잇기", "연결", "결합", "끊어진", "join", "ckjoin", "JOIN"],
    },
    Action {
        id: "ckslope",
        command: "ckslope",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Draw Slope Line",
        short: "Slope Line",
        tip: "Draw a line from a base point, a slope ratio such as 1:1.5, a horizontal distance and a direction",
        keywords: &["기울기", "경사", "구배", "비율", "slope", "ckslope"],
    },
    Action {
        id: "ckbbox",
        command: "ckbbox",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Bounding Box",
        short: "Bounding Box",
        tip: "Draw one rectangle around everything selected and show its width × height (optional margin)",
        keywords: &["외곽", "경계", "상자", "바운딩", "BBOX", "bounding box", "ckbbox"],
    },
    Action {
        id: "ckdoffset",
        command: "ckdoffset",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Double Offset",
        short: "Double Offset",
        tip: "Copy the selected line, circle, arc or polyline to both sides at the same distance (optionally erase the original)",
        keywords: &["오프셋", "양쪽", "대칭", "복제", "offset", "ckdoffset", "DOFFSET"],
    },
    Action {
        id: "ckchain",
        command: "ckchain",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Chain Selection",
        short: "Chain Select",
        tip: "Extend the selection to every line and polyline whose endpoints connect to the selected ones",
        keywords: &["연쇄", "연결선택", "체인", "선택확장", "chain", "ckchain"],
    },
    Action {
        id: "ckpbrk",
        command: "ckpbrk",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Break at Intersections",
        short: "Break Cross",
        tip: "Split the selected lines and polylines at every point where they cross each other",
        keywords: &["교차", "끊기", "분할", "자르기", "PBRK", "break", "intersection", "ckpbrk"],
    },
    Action {
        id: "ckmidlen",
        command: "ckmidlen",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Length at Midpoint",
        short: "Mid Length",
        tip: "Write the length of every line or polyline segment as text at its midpoint, turned to the segment",
        keywords: &["가운데", "중앙", "중간", "길이쓰기", "치수", "midpoint", "ckmidlen", "MIDLEN"],
    },
    Action {
        id: "ckxy",
        command: "ckxy",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Show Coordinates",
        short: "Coordinates",
        tip: "Place an X=…, Y=… text label at each selected point or circle centre, or at a typed coordinate",
        keywords: &["좌표", "엑스와이", "라벨", "xy", "ckxy", "coordinate", "COORD"],
    },
    Action {
        id: "ckholetable",
        command: "ckholetable",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Hole Coordinate Auto Table",
        short: "Hole Table",
        tip: "Make a numbered table (H1, H2 …) of the selected circles with diameter and X, Y, drawn on the drawing and copied as CSV",
        keywords: &["홀", "구멍", "좌표표", "구멍표", "HOLETABLE", "hole table", "ckholetable", "CSV"],
    },
    Action {
        id: "ckshadow",
        command: "ckshadow",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Shadow Box",
        short: "Shadow",
        tip: "Draw a shifted copy behind each selected closed rectangle or polyline (down-right by default)",
        keywords: &["그림자", "섀도", "음영", "shadow", "ckshadow"],
    },
    Action {
        id: "ckarclen",
        command: "ckarclen",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Arc Length & Copy",
        short: "Arc Length",
        tip: "Show the length, angle, radius and chord of the selected arc, and copy objects evenly along the arc",
        keywords: &["호", "원호", "호길이", "원호복사", "arc", "ARCLEN", "ARCCOPY", "ckarclen"],
    },
    // ---- 선·도형 (Lines & Shapes) — 기존 명령 연결 ----
    Action {
        id: "overkill",
        command: "overkill",
        tab: Tab::Shape,
        invoke: Invoke::Run,
        label: "Delete Overlapping Lines",
        short: "Overkill",
        tip: "Delete duplicate or overlapping lines and merge collinear ones (the selection, or the whole drawing when nothing is selected)",
        keywords: &["겹친선", "중복선", "선정리", "삭제", "OVERKILL", "overkill", "duplicate lines"],
    },
    Action {
        id: "revcloud",
        command: "revcloud",
        tab: Tab::Shape,
        invoke: Invoke::Start,
        label: "Draw Revision Cloud",
        short: "Cloud",
        tip: "Draw a rectangular revision cloud: click the first corner, then the opposite corner",
        keywords: &["구름", "리비전", "클라우드", "수정구름", "REVCLOUD", "revcloud", "cloud"],
    },
    Action {
        id: "area",
        command: "area",
        tab: Tab::Shape,
        invoke: Invoke::Start,
        label: "Measure Area",
        short: "Area",
        tip: "Measure the area of picked points or a selected closed object",
        keywords: &["면적", "넓이", "AREA", "area", "measure"],
    },
    // ---- 도면 (Drawing) — 3단계 (v5.22) ----
    Action {
        id: "ckblkcount",
        command: "ckblkcount",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Block Count",
        short: "Blk Count",
        tip: "Count the block references by block name, draw a count table and return it as CSV",
        keywords: &["블록", "개수", "세기", "집계", "블록집계", "수량표", "BCOUNT", "COUNTBLOCKS", "ckblkcount", "block count"],
    },
    Action {
        id: "ckburst",
        command: "ckburst",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Explode Keeping Attributes",
        short: "Burst",
        tip: "Explode the selected blocks with their attribute values kept as plain text",
        keywords: &["분해", "속성", "속성유지", "블록분해", "BURST", "EXPLODE", "ckburst", "attribute", "explode"],
    },
    Action {
        id: "cksameblk",
        command: "cksameblk",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Select Same Block",
        short: "Same Block",
        tip: "Select every block reference in the current space with the same block name",
        keywords: &["같은블록", "블록선택", "동일블록", "SELECTSIMILAR", "SAME", "cksameblk", "same block"],
    },
    Action {
        id: "ckblkrep",
        command: "ckblkrep",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Replace Blocks",
        short: "Block Swap",
        tip: "Replace the references of one block with another block, keeping position, rotation and scale",
        keywords: &["블록교체", "교체", "바꾸기", "일괄교체", "BLOCKREPLACE", "ckblkrep", "replace block"],
    },
    Action {
        id: "cktblcsv",
        command: "cktblcsv",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Export Table to Excel",
        short: "Table CSV",
        tip: "Turn the selected table or the selected texts (rows and columns) into CSV text to paste into Excel",
        keywords: &["표", "엑셀", "내보내기", "CSV", "TABLEEXPORT", "cktblcsv", "export table", "excel"],
    },
    Action {
        id: "ckdwgno",
        command: "ckdwgno",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Auto Drawing Number",
        short: "Dwg No.",
        tip: "Number the selected frames or blocks DWG-001, DWG-002 … in reading order (or fill an attribute tag)",
        keywords: &["도번", "도면번호", "번호", "매기기", "자동", "DWGNO", "ckdwgno", "drawing number"],
    },
    Action {
        id: "ckrevdiff",
        command: "ckrevdiff",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Revision Cloud on Changes",
        short: "Change Cloud",
        tip: "Compare two areas and draw a revision cloud around every added, deleted or changed object",
        keywords: &["변경", "변경점", "구름", "차이", "비교", "리비전", "REVDIFF", "REVCLOUD", "ckrevdiff", "revision cloud", "diff"],
    },
    Action {
        id: "cksplit",
        command: "cksplit",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Save Each Drawing Separately",
        short: "Split Save",
        tip: "Save the objects inside each selected closed frame as its own DXF file in the chosen folder",
        keywords: &["분할", "따로", "저장", "도면", "DXF", "SPLIT", "ck.split", "cksplit", "split", "save separately"],
    },
    // ---- 도면 (Drawing) — 기존 명령 연결 ----
    Action {
        id: "list",
        command: "list",
        tab: Tab::Drawing,
        invoke: Invoke::Run,
        label: "Object Details",
        short: "Info",
        tip: "List the properties and geometry of the selected objects",
        keywords: &["상세정보", "정보", "속성", "목록", "조회", "LIST", "list", "properties"],
    },
    // ---- 필터·레이어 (Filter & Layers) ----
    Action {
        id: "qselect",
        command: "qselect",
        tab: Tab::Filter,
        invoke: Invoke::Start,
        label: "Select by Condition",
        short: "Condition",
        tip: "Select objects by type, layer, colour and other conditions",
        keywords: &["조건", "고르기", "선택", "필터", "QSELECT", "filter", "select"],
    },
    Action {
        id: "layoff",
        command: "layoff",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Turn Layer Off",
        short: "Off Layer",
        tip: "Turn off the layer of the selected object",
        keywords: &["레이어끄기", "층끄기", "숨기기", "LAYOFF", "layer off"],
    },
    Action {
        id: "layiso",
        command: "layiso",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Keep Only This Layer",
        short: "Only Layer",
        tip: "Show only the layer of the selected object",
        keywords: &["레이어만", "격리", "분리", "숨기기", "LAYISO", "isolate"],
    },
    Action {
        id: "layuniso",
        command: "layuniso",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Restore Layers",
        short: "Restore",
        tip: "Restore the layers hidden by Keep Only This Layer",
        keywords: &["복원", "되돌리기", "해제", "LAYUNISO", "unisolate"],
    },
    Action {
        id: "layon",
        command: "layon",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "All Layers On",
        short: "All On",
        tip: "Turn every layer on",
        keywords: &["레이어켜기", "전체켜기", "층켜기", "LAYON", "layers on"],
    },
    // ---- 필터·레이어 (Filter & Layers) — 3단계 (v5.22) ----
    Action {
        id: "cklaymerge",
        command: "cklaymerge",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Merge Layers",
        short: "Merge Layer",
        tip: "Move every object of a layer into another layer and delete the emptied layer",
        keywords: &["레이어", "합치기", "합치기", "병합", "LAYMRG", "cklaymerge", "merge layer"],
    },
    Action {
        id: "cklaycheck",
        command: "cklaycheck",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Check Layer Mistakes",
        short: "Layer Check",
        tip: "Count objects on layer 0 and Defpoints and list off, frozen or locked layers, with an option to select them",
        keywords: &["레이어", "점검", "실수", "검사", "0 레이어", "Defpoints", "LAYERCHECK", "cklaycheck", "layer check"],
    },
    Action {
        id: "ckdeeppurge",
        command: "ckdeeppurge",
        tab: Tab::Filter,
        invoke: Invoke::Run,
        label: "Deep Purge",
        short: "Deep Clean",
        tip: "Repeatedly remove unused blocks, layers and styles, and report how many were removed",
        keywords: &["퍼지", "정리", "비우기", "청소", "깔끔", "PURGE", "ckdeeppurge", "deep purge"],
    },
    Action {
        id: "ckbg",
        command: "",
        tab: Tab::Filter,
        invoke: Invoke::Ui,
        label: "Toggle Background Colour",
        short: "Background",
        tip: "Switch the drawing area background between dark and white",
        keywords: &["배경", "배경색", "화이트", "검정", "다크", "라이트", "BGCOLOR", "ckbg", "background"],
    },
];

/// The favorites shown on the collapsed pill bar until the user picks others.
pub const DEFAULT_FAVORITES: &[&str] = &["cknum", "cksum", "ckcomma", "ckduptext", "qselect", "layoff"];

/// The action with `id`, if the catalogue has one.
pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// The actions of the catalogue matching an active tab or a search query: with an empty `query`
/// the tab's actions in display order, otherwise every action (any tab) whose id, command,
/// English or translated label, or keywords contain `query` (case-insensitive).
pub fn visible_actions(tab: &str, query: &str, translated: impl Fn(&str) -> String) -> Vec<&'static Action> {
    let q = query.trim().to_lowercase();
    ACTIONS
        .iter()
        .filter(|a| {
            if q.is_empty() {
                return a.tab.key() == tab;
            }
            let mut hay = String::new();
            hay.push_str(a.id);
            hay.push(' ');
            hay.push_str(a.command);
            hay.push(' ');
            hay.push_str(a.label);
            hay.push(' ');
            hay.push_str(&translated(a.label));
            hay.push(' ');
            hay.push_str(a.short);
            hay.push(' ');
            hay.push_str(&translated(a.short));
            for k in a.keywords {
                hay.push(' ');
                hay.push_str(k);
            }
            hay.to_lowercase().contains(&q)
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Number extraction and formatting
// ---------------------------------------------------------------------------------------------

/// A number found inside a text: its byte span in the string and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct NumSpan {
    pub start: usize,
    pub end: usize,
    pub value: f64,
}

/// Numbers in `s`, as numbers people put in drawings: `1,234.5` (commas allowed), `-5`, `Ø16`
/// (digits inside a word), and — when the text holds an `=` — the number right after the last
/// `=` (`EL.=104.56` gives `104.56` only). A sign counts when it sits directly before the digits
/// and does not continue another number.
pub fn find_numbers(s: &str) -> Vec<NumSpan> {
    if let Some(eq) = s.rfind('=') {
        if let Some(mut first) = scan_numbers(&s[eq + 1..]).into_iter().next() {
            first.start += eq + 1;
            first.end += eq + 1;
            return vec![first];
        }
    }
    scan_numbers(s)
}

fn scan_numbers(s: &str) -> Vec<NumSpan> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let joined = i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.' || b[i - 1] == b',');
        let sign_here = (c == b'+' || c == b'-') && !joined && i + 1 < b.len() && b[i + 1].is_ascii_digit();
        let digit_here = c.is_ascii_digit() && !(i > 0 && (b[i - 1] == b'.' || b[i - 1] == b','));
        if !(digit_here || sign_here) {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = if sign_here { i + 1 } else { i };
        let mut digits = String::new();
        while j < b.len() {
            let d = b[j];
            if d.is_ascii_digit() {
                digits.push(d as char);
                j += 1;
            } else if d == b',' && j + 1 < b.len() && b[j + 1].is_ascii_digit() && !digits.is_empty() {
                // A comma between digits groups them (`1,234`); it is not part of the value.
                j += 1;
            } else {
                break;
            }
        }
        if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() && !digits.is_empty() {
            digits.push('.');
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                digits.push(b[j] as char);
                j += 1;
            }
        }
        if let Ok(mut value) = digits.parse::<f64>() {
            if !value.is_finite() {
                value = 0.0;
            }
            if sign_here && c == b'-' {
                value = -value;
            }
            out.push(NumSpan { start, end: j, value });
        }
        i = j.max(start + 1);
    }
    out
}

/// `v` with up to `decimals` decimals, trailing zeros removed (`12.5`, `3`, `-0` → `0`).
pub fn format_number(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let p = 10f64.powi(decimals.min(12) as i32);
    let x = (v * p).round() / p;
    if x == 0.0 {
        return "0".into();
    }
    let s = format!("{x:.decimals$}", decimals = decimals.min(12));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn group_digits(int: &str, sep: char) -> String {
    let mut out = String::with_capacity(int.len() + int.len() / 3);
    let n = int.len();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// `v` with thousands groups of `sep` when `grouped` is true (`1,234.5`).
fn format_number_grouped(v: f64, decimals: usize, grouped: bool) -> String {
    let plain = format_number(v, decimals);
    if !grouped || plain == "—" {
        return plain;
    }
    let (sign, rest) = split_sign(&plain);
    let (int, frac) = match rest.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let g = group_digits(int, ',');
    match frac {
        Some(f) => format!("{sign}{g}.{f}"),
        None => format!("{sign}{g}"),
    }
}

fn split_sign(s: &str) -> (&str, &str) {
    if let Some(rest) = s.strip_prefix('-') { ("-", rest) } else { ("", s) }
}

/// `n` as the auto-numbering prints it: an integer when whole, padded with leading zeros on the
/// integer digits to `pad` places (`1` with pad 3 → `001`, `-1` → `-001`), otherwise up to four
/// decimals also padded.
pub fn format_padded_number(n: f64, pad: u32) -> String {
    let body = if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 { format!("{}", n.round() as i64) } else { format_number(n, 4) };
    if pad == 0 {
        return body;
    }
    let (sign, rest) = split_sign(&body);
    let (int, frac) = match rest.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let width = pad as usize;
    let padded = if int.len() < width { format!("{}{int}", "0".repeat(width - int.len())) } else { int.to_string() };
    match frac {
        Some(f) => format!("{sign}{padded}.{f}"),
        None => format!("{sign}{padded}"),
    }
}

// ---------------------------------------------------------------------------------------------
// MTEXT plain text
// ---------------------------------------------------------------------------------------------

/// The plain text of an MTEXT `contents`: `\P` as a newline, `\~` as a space, escaped `\\`, `\{`
/// and `\}` as themselves, and inline formatting codes (`\f…;`, `\H…;`, `\C…;`, toggles `\L`,
/// `\l`, `\O`, `\o`, `\K`, `\k` and braces) removed.
pub fn mtext_plain(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                let n = chars[i + 1];
                match n {
                    'P' => {
                        out.push('\n');
                        i += 2;
                    }
                    '~' => {
                        out.push(' ');
                        i += 2;
                    }
                    '\\' | '{' | '}' => {
                        out.push(n);
                        i += 2;
                    }
                    'L' | 'l' | 'O' | 'o' | 'K' | 'k' => i += 2,
                    _ => {
                        // A parameter code runs to its `;` (`\H2.5x;`, `\fArial|b1;`, `\C1;`); a code
                        // with no `;` before the next backslash or the end is dropped as two chars.
                        let mut j = i + 2;
                        while j < chars.len() && chars[j] != ';' && chars[j] != '\\' {
                            j += 1;
                        }
                        if j < chars.len() && chars[j] == ';' {
                            i = j + 1;
                        } else {
                            i += 2;
                        }
                    }
                }
            }
            '{' | '}' => i += 1,
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The plain text of a `TEXT` or `MTEXT` entity; `None` for any other entity.
fn plain_of(k: &EntityKind) -> Option<String> {
    match k {
        EntityKind::Text(t) => Some(t.value.clone()),
        EntityKind::MText(t) => Some(mtext_plain(&t.contents)),
        _ => None,
    }
}

/// Write `plain` into a `TEXT` or `MTEXT`: a `TEXT` takes it as its value, an `MTEXT` as plain
/// MTEXT contents (`\n` lines as `\P`, braces and backslashes escaped). False for any other kind.
fn write_plain(k: &mut EntityKind, plain: &str) -> bool {
    match k {
        EntityKind::Text(t) => {
            t.value = plain.to_string();
            true
        }
        EntityKind::MText(t) => {
            t.contents = mtext_literal(plain);
            true
        }
        _ => false,
    }
}

/// Where a `TEXT` or `MTEXT` sits: the justification point of a TEXT, the insertion point of an
/// MTEXT.
fn text_anchor(k: &EntityKind) -> Option<Vec2> {
    match k {
        EntityKind::Text(t) => Some(t.justify_point()),
        EntityKind::MText(t) => Some(t.insert.xy()),
        _ => None,
    }
}

/// Move a `TEXT` or `MTEXT` by `delta` keeping its justification (both of a justified TEXT's
/// points move together).
fn shift_anchor(k: &mut EntityKind, delta: Vec2) {
    match k {
        EntityKind::Text(t) => {
            t.insert.x += delta.x;
            t.insert.y += delta.y;
            if let Some(a) = &mut t.align_pt {
                a.x += delta.x;
                a.y += delta.y;
            }
        }
        EntityKind::MText(t) => {
            t.insert.x += delta.x;
            t.insert.y += delta.y;
        }
        _ => {}
    }
}

/// The text height of a `TEXT` or `MTEXT`.
fn text_height(k: &EntityKind) -> Option<f64> {
    match k {
        EntityKind::Text(t) => Some(t.height),
        EntityKind::MText(t) => Some(t.height),
        _ => None,
    }
}

/// Write every `(handle, new plain text)` edit into the drawing.
fn apply_text_edits(s: &mut Session, edits: Vec<(Handle, String)>) -> Result<usize> {
    let n = edits.len();
    let d = s.doc_mut()?;
    for (h, plain) in edits {
        d.modify_entity(h, |e| {
            write_plain(&mut e.kind, &plain);
        })?;
    }
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Command specs
// ---------------------------------------------------------------------------------------------

/// The CADKOREA commands and the window's own `CADKOREA` command.
pub fn specs() -> Vec<CommandSpec> {
    let mut v = vec![
        CommandSpec::new("cadkorea", "CADKOREA", run_palette)
            .menu(&["Util", "CADKOREA"])
            .key("F6")
            .alias(&["ck"])
            .params(
                "{} → {version, tabs: [{id, label}], actions: [{id, command, tab, label, short, tip, invoke, keywords}], defaultFavorites, message}: the CADKOREA floating utility window's catalogue (typed CADKOREA, F6 or Util ▸ CADKOREA opens the window; every action runs as its own command: cknum, cksum, ckcalc, ckswap, ckcopy, ckcomma, ckspace, ckaffix, cktrim, ckstyle, ckalign, ckbox, ckduptext, ckcount, cklen, ckflat, ckrad, cklwidth, ckjoin, ckslope, ckbbox, ckdoffset, ckchain, ckpbrk, ckmidlen, ckxy, ckholetable, ckshadow, ckarclen, ckblkcount, ckburst, cksameblk, ckblkrep, cktblcsv, ckdwgno, ckrevdiff, cksplit, cklaymerge, cklaycheck, ckdeeppurge)",
            )
            .noundo(),
        CommandSpec::new("cknum", "Auto Number Text", run_cknum).alias(&["tcount"]).params(
            "{handles? (default: selection), prefix?: string, suffix?: string, start?: number (default 1), step?: number (default 1), pad?: integer 0..12 (zero-pad width, default 0), order?: selection|x|y (default selection; x = left to right, y = top to bottom)} → {updated, message}: replaces each selected TEXT/MTEXT with prefix + number + suffix",
        ),
        CommandSpec::new("cksum", "Number Sum & Average", run_cksum).params(
            "{handles? (default: selection), placeText?: bool (default false; also place the result as a TEXT), at?: [x, y] (default just below the selection), height?: number (default the largest selected text height)} → {count, sum, average, min, max, placedHandle, message}: sums the numbers found in the selected TEXT/MTEXT (commas allowed; the number after `=` of a text such as EL.=104.56)",
        ),
        CommandSpec::new("ckcalc", "Number Calculator", run_ckcalc).params(
            "{handles? (default: selection), op: add|sub|mul|div (+ - * /), value: number, decimals?: integer 0..10 (default 4)} → {updated, replaced, message}: applies op to every number in the selected TEXT/MTEXT, keeping the text around it",
        ),
        CommandSpec::new("ckswap", "Swap Text Contents", run_ckswap)
            .params("{handles? (default: selection; exactly two TEXT/MTEXT)} → {swapped: [hex, hex], message}: swaps the contents of the two texts"),
        CommandSpec::new("ckcopy", "Copy Text Content", run_ckcopy).params(
            "{handles? (default: selection), source?: handle (default the first selected text), targets?: [handles] (default the other selected texts)} → {copied, source, message}: copies the source text's contents to every target TEXT/MTEXT",
        ),
        CommandSpec::new("ckcomma", "Thousands Separator", run_ckcomma).params(
            "{handles? (default: selection), add?: bool (default true; false removes), separator?: comma|dot (default comma), mode?: add|remove} → {updated, message}: inserts thousands separators into the numbers of the selected TEXT/MTEXT (comma mode 1,234.5; dot mode 1.234,5) or removes them",
        ),
        CommandSpec::new("ckspace", "Space Between Characters", run_ckspace)
            .params("{handles? (default: selection)} → {updated, message}: puts one space between the characters of each selected TEXT/MTEXT"),
        CommandSpec::new("ckaffix", "Add Prefix / Suffix", run_ckaffix)
            .params("{handles? (default: selection), prefix?: string, suffix?: string} → {updated, message}: adds the prefix and/or suffix to each selected TEXT/MTEXT"),
        CommandSpec::new("cktrim", "Trim Text Ends", run_cktrim)
            .params("{handles? (default: selection), head?: integer (characters removed from the start, default 0), tail?: integer (characters removed from the end, default 0)} → {updated, message}"),
        CommandSpec::new("ckstyle", "Text Size / Width", run_ckstyle).params(
            "{handles? (default: selection), height?: number > 0, widthFactor?: number > 0 (TEXT only; MTEXT has no width factor), style?: existing text style name} → {updated, skipped, message}: changes text height, width factor and style in one go",
        ),
        CommandSpec::new("ckalign", "Align Texts", run_ckalign).params(
            "{handles? (default: selection), axis?: x|y (default x: one vertical line at the same X; y: one horizontal row at the same Y), to?: min|center|max|average|first (default min)} → {aligned, coordinate, message}",
        ),
        CommandSpec::new("ckbox", "Text Border Box", run_ckbox).params(
            "{handles? (default: selection), padding?: number >= 0 (default each text's height × 0.35)} → {boxes, handles, message}: draws a closed rectangular LWPOLYLINE around every selected TEXT/MTEXT",
        ),
        CommandSpec::new("ckduptext", "Find Duplicate Text", run_ckduptext).params(
            "{handles? (default: the selection; the whole current space when nothing is selected), tolerance?: number >= 0 (insertion point distance, default 0.001), delete?: bool (default false; keeps the first copy)} → {groups, duplicates, handles, remaining, deleted, message}: finds TEXT/MTEXT with the same content at the same insertion point, selects them, and optionally deletes the extra copies",
        ),
        CommandSpec::new("ckcount", "Count Selected Objects", run_ckcount)
            .params("{handles? (default: selection)} → {total, counts: {type: n}, message}: counts the selected objects by type (Line, Circle, Arc, Text, MText, Insert, …)")
            .noundo(),
    ];
    // Stage 2 (v5.20): the 선·도형 tools (`cklen`, `ckflat`, `ckrad`, `cklwidth`, `ckjoin`, `ckslope`,
    // `ckbbox`, `ckdoffset`, `ckchain`, `ckpbrk`, `ckmidlen`, `ckxy`, `ckholetable`, `ckshadow`,
    // `ckarclen`).
    v.extend(stage2::specs());
    // Stage 3 (v5.22): the 도면 tools (`ckblkcount`, `ckburst`, `cksameblk`, `ckblkrep`, `cktblcsv`,
    // `ckdwgno`, `ckrevdiff`, `cksplit`) and 필터·레이어 tools (`cklaymerge`, `cklaycheck`,
    // `ckdeeppurge`).
    v.extend(stage3::specs());
    v
}

/// The `cadkorea` JSON call: the window's catalogue, for automation and tests. Typed `CADKOREA`
/// (or F6, or Util ▸ CADKOREA) opens the floating window through the interface instead.
fn run_palette(s: &mut Session, _p: &Value) -> Result<Value> {
    let _ = s;
    let tabs: Vec<Value> = Tab::ALL.iter().map(|t| json!({ "id": t.key(), "label": t.label() })).collect();
    let actions: Vec<Value> = ACTIONS
        .iter()
        .map(|a| {
            let invoke = match a.invoke {
                Invoke::Run => "run",
                Invoke::Start => "start",
                Invoke::Ui => "ui",
            };
            json!({
                "id": a.id,
                "command": a.command,
                "tab": a.tab.key(),
                "label": a.label,
                "short": a.short,
                "tip": a.tip,
                "invoke": invoke,
                "keywords": a.keywords,
            })
        })
        .collect();
    Ok(json!({
        "version": VERSION,
        "tabs": tabs,
        "actions": actions,
        "defaultFavorites": DEFAULT_FAVORITES,
        "message": format!("CADKOREA: {}개 탭, 기능 {}개. 창은 메뉴의 CADKOREA 또는 F6으로 엽니다.", Tab::ALL.len(), ACTIONS.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKNUM — auto number
// ---------------------------------------------------------------------------------------------

fn run_cknum(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cknum";
    let hs = targets(s, p)?;
    let order = str_param(p, "order").unwrap_or("selection").trim().to_ascii_lowercase();
    let prefix = str_param(p, "prefix").unwrap_or_default().to_string();
    let suffix = str_param(p, "suffix").unwrap_or_default().to_string();
    let start = f64_or(p, "start", 1.0);
    let step = f64_or(p, "step", 1.0);
    if !start.is_finite() || !step.is_finite() {
        return Err(bad(cmd, "`start`와 `step`은 유한한 숫자여야 합니다."));
    }
    let pad = match p.get("pad") {
        None | Some(Value::Null) => 0,
        Some(v) => v.as_u64().filter(|n| *n <= 12).ok_or_else(|| bad(cmd, "`pad`는 0~12 정수여야 합니다."))? as u32,
    };
    let mut items: Vec<(Handle, Vec2)> = {
        let d = s.doc()?;
        hs.iter().filter_map(|h| Some((*h, text_anchor(&d.entity(*h)?.kind)?))).collect()
    };
    if items.is_empty() {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다. 도면에서 글자를 먼저 선택하세요."));
    }
    match order.as_str() {
        "" | "selection" | "pick" | "pickorder" => {}
        "x" | "lr" | "left" | "좌우" => items.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then_with(|| b.1.y.total_cmp(&a.1.y))),
        "y" | "tb" | "top" | "위아래" => items.sort_by(|a, b| b.1.y.total_cmp(&a.1.y).then_with(|| a.1.x.total_cmp(&b.1.x))),
        other => return Err(bad(cmd, format!("알 수 없는 `order` `{other}` (selection, x, y)"))),
    }
    let edits: Vec<(Handle, String)> =
        items.iter().enumerate().map(|(i, (h, _))| (*h, format!("{prefix}{}{suffix}", format_padded_number(start + step * i as f64, pad)))).collect();
    let updated = apply_text_edits(s, edits)?;
    Ok(json!({ "updated": updated, "message": format!("글자 {updated}개에 번호를 매겼습니다.") }))
}

// ---------------------------------------------------------------------------------------------
// CKSUM — sum, average, count, min, max
// ---------------------------------------------------------------------------------------------

fn run_cksum(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cksum";
    let hs = targets(s, p)?;
    let (nums, max_h, bounds, style) = {
        let d = s.doc()?;
        let mut nums: Vec<f64> = Vec::new();
        let mut max_h = 0.0f64;
        let mut bounds = Bounds2::EMPTY;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            let Some(plain) = plain_of(&e.kind) else { continue };
            for sp in find_numbers(&plain) {
                nums.push(sp.value);
            }
            if let Some(hh) = text_height(&e.kind)
                && hh.is_finite()
            {
                max_h = max_h.max(hh);
            }
            bounds = bounds.union(&entity_bounds(d, e, 0));
        }
        (nums, max_h, bounds, d.header.str("TEXTSTYLE", "Standard"))
    };
    if nums.is_empty() {
        return Err(bad(cmd, "선택한 글자에서 숫자를 찾지 못했습니다."));
    }
    let count = nums.len();
    let sum: f64 = nums.iter().sum();
    let average = sum / count as f64;
    let min = nums.iter().copied().fold(f64::INFINITY, f64::min);
    let max = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let place = bool_or(p, "placeText", false) || bool_or(p, "place", false);
    let mut placed: Option<Handle> = None;
    if place {
        let height = p.get("height").and_then(Value::as_f64).filter(|h| h.is_finite() && *h > 0.0).unwrap_or(if max_h > 0.0 { max_h } else { 2.5 });
        let at = point_param(p, "at").unwrap_or_else(|| {
            if bounds.is_empty() || !bounds.min.x.is_finite() { Vec2::ZERO } else { Vec2::new(bounds.min.x, bounds.min.y - height * 2.0) }
        });
        let text = format!("합계 {} · 평균 {} · 개수 {}", format_number(sum, 4), format_number(average, 4), count);
        let kind = make_text(s, &style, at, &text, height, 0.0, (HAlign::Left, VAlign::Baseline));
        placed = Some(s.add_entity(kind)?);
    }
    let message = format!(
        "합계 {} · 평균 {} · 개수 {count} · 최소 {} · 최대 {}",
        format_number(sum, 4),
        format_number(average, 4),
        format_number(min, 4),
        format_number(max, 4)
    );
    Ok(json!({
        "count": count,
        "sum": sum,
        "average": average,
        "min": min,
        "max": max,
        "placedHandle": placed.map(|h| h.hex()),
        "message": message,
    }))
}

// ---------------------------------------------------------------------------------------------
// CKCALC — arithmetic on numbers inside texts
// ---------------------------------------------------------------------------------------------

fn run_ckcalc(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckcalc";
    let op_name = str_param(p, "op").unwrap_or("add").trim().to_ascii_lowercase();
    let op = match op_name.as_str() {
        "add" | "+" | "더하기" => '+',
        "sub" | "subtract" | "-" | "빼기" => '-',
        "mul" | "multiply" | "*" | "x" | "×" | "곱하기" => '*',
        "div" | "divide" | "/" | "÷" | "나누기" => '/',
        other => return Err(bad(cmd, format!("알 수 없는 연산 `{other}` (add, sub, mul, div)"))),
    };
    let value = match p.get("value") {
        None | Some(Value::Null) => 1.0,
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(cmd, "`value`는 숫자여야 합니다."))?,
    };
    if op == '/' && value == 0.0 {
        return Err(bad(cmd, "0으로 나눌 수 없습니다."));
    }
    let decimals = match p.get("decimals") {
        None | Some(Value::Null) => 4,
        Some(v) => v.as_u64().filter(|n| *n <= 10).ok_or_else(|| bad(cmd, "`decimals`는 0~10 정수여야 합니다."))? as usize,
    };
    let hs = targets(s, p)?;
    let mut edits: Vec<(Handle, String)> = Vec::new();
    let mut replaced = 0usize;
    {
        let d = s.doc()?;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            let Some(plain) = plain_of(&e.kind) else { continue };
            let spans = find_numbers(&plain);
            if spans.is_empty() {
                continue;
            }
            let mut out = String::with_capacity(plain.len() + 8);
            let mut last = 0;
            for sp in spans {
                out.push_str(&plain[last..sp.start]);
                let v = match op {
                    '+' => sp.value + value,
                    '-' => sp.value - value,
                    '*' => sp.value * value,
                    _ => sp.value / value,
                };
                if !v.is_finite() {
                    return Err(bad(cmd, "계산 결과가 유한한 숫자가 아닙니다."));
                }
                let token = &plain[sp.start..sp.end];
                let grouped = token.contains(',');
                let formatted = format_number_grouped(v, decimals, grouped);
                // An elevation-style `+` in front of the number stays when the result is positive.
                if token.starts_with('+') && v > 0.0 {
                    out.push('+');
                }
                out.push_str(&formatted);
                replaced += 1;
                last = sp.end;
            }
            out.push_str(&plain[last..]);
            edits.push((*h, out));
        }
    }
    if edits.is_empty() {
        return Err(bad(cmd, "선택한 글자에서 숫자를 찾지 못했습니다."));
    }
    let updated = apply_text_edits(s, edits)?;
    Ok(json!({
        "updated": updated,
        "replaced": replaced,
        "op": op.to_string(),
        "value": value,
        "message": format!("글자 {updated}개, 숫자 {replaced}개에 `{op} {value}` 연산을 적용했습니다."),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKSWAP / CKCOPY — swap two texts, copy one text to many
// ---------------------------------------------------------------------------------------------

fn run_ckswap(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckswap";
    let hs = targets(s, p)?;
    if hs.len() != 2 {
        return Err(bad(cmd, format!("글자 2개를 선택해야 맞바꿀 수 있습니다. (지금 {}개)", hs.len())));
    }
    let (a, b) = (hs[0], hs[1]);
    let (ka, kb) = {
        let d = s.doc()?;
        let ka = d.entity(a).map(|e| e.kind.clone()).ok_or_else(|| bad(cmd, "선택한 객체를 찾을 수 없습니다."))?;
        let kb = d.entity(b).map(|e| e.kind.clone()).ok_or_else(|| bad(cmd, "선택한 객체를 찾을 수 없습니다."))?;
        (ka, kb)
    };
    let (Some(pa), Some(pb)) = (plain_of(&ka), plain_of(&kb)) else {
        return Err(bad(cmd, "글자(TEXT/MTEXT) 2개를 선택하세요."));
    };
    let d = s.doc_mut()?;
    d.modify_entity(a, |e| {
        write_plain(&mut e.kind, &pb);
    })?;
    d.modify_entity(b, |e| {
        write_plain(&mut e.kind, &pa);
    })?;
    Ok(json!({ "swapped": [a.hex(), b.hex()], "message": "두 글자의 내용을 맞바꿨습니다." }))
}

fn run_ckcopy(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckcopy";
    let explicit_source = p.get("source").and_then(Value::as_str).and_then(Handle::parse_hex);
    let list: Vec<Handle> = match p.get("targets").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(|v| v.as_str().and_then(Handle::parse_hex)).collect(),
        None => targets(s, p)?,
    };
    let (source, targets_list): (Handle, Vec<Handle>) = match explicit_source {
        Some(src) => (src, list),
        None => {
            let Some((first, rest)) = list.split_first() else {
                return Err(bad(cmd, "원본 글자와 대상을 선택하세요. (첫 번째로 선택한 글자의 내용을 나머지에 복사합니다)"));
            };
            (*first, rest.to_vec())
        }
    };
    if targets_list.is_empty() {
        return Err(bad(cmd, "내용을 복사할 대상 글자를 하나 이상 선택하세요."));
    }
    let (content, target_texts) = {
        let d = s.doc()?;
        let content = d.entity(source).and_then(|e| plain_of(&e.kind)).ok_or_else(|| bad(cmd, "원본이 글자(TEXT/MTEXT)가 아닙니다."))?;
        let texts: Vec<Handle> = targets_list.iter().filter(|h| d.entity(**h).is_some_and(|e| plain_of(&e.kind).is_some())).copied().collect();
        (content, texts)
    };
    if target_texts.is_empty() {
        return Err(bad(cmd, "대상 중 글자(TEXT/MTEXT)가 없습니다."));
    }
    let edits: Vec<(Handle, String)> = target_texts.iter().map(|h| (*h, content.clone())).collect();
    let copied = apply_text_edits(s, edits)?;
    Ok(json!({ "copied": copied, "source": source.hex(), "message": format!("글자 {copied}개에 내용을 복사했습니다.") }))
}

// ---------------------------------------------------------------------------------------------
// CKCOMMA — thousands separators
// ---------------------------------------------------------------------------------------------

/// Reformats one number token with `sep` as its thousands separator: `13` (`1,234.5`) when `sep`
/// is `,` (decimal point `.`), `1.234,5` when `sep` is `.` (decimal mark `,`). Returns `None`
/// when the text is already in that form.
pub fn regroup_number(token: &str, sep: char) -> Option<String> {
    let (sign, rest) = split_sign(token);
    let decimal_mark = if sep == '.' { ',' } else { '.' };
    let mut int = String::new();
    let mut frac = String::new();
    let mut in_frac = false;
    let mut had_group = false;
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            if in_frac {
                frac.push(ch);
            } else {
                int.push(ch);
            }
        } else if !in_frac && ch == sep {
            had_group = true;
        } else if !in_frac && ch == decimal_mark {
            in_frac = true;
        } else {
            return None;
        }
    }
    if int.is_empty() || int.len() > 15 {
        return None;
    }
    let grouped = if int.len() > 3 {
        group_digits(&int, sep)
    } else if had_group {
        int.clone()
    } else {
        // Three digits or fewer need no separator: the text stays as it is.
        return None;
    };
    let out = if frac.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}{decimal_mark}{frac}") };
    (out != token).then_some(out)
}

/// Removes `sep` wherever it groups digits of three: `1,234,567.89` → `1234567.89` with `,`.
pub fn strip_grouping(token: &str, sep: char) -> Option<String> {
    let chars: Vec<char> = token.chars().collect();
    let mut out = String::with_capacity(token.len());
    let mut changed = false;
    for (i, ch) in chars.iter().enumerate() {
        if *ch == sep && i > 0 && chars[i - 1].is_ascii_digit() {
            // Exactly three digits after the separator, then a non-digit or the end.
            let three = (i + 3 < chars.len() || i + 3 == chars.len())
                && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                && chars.get(i + 2).is_some_and(char::is_ascii_digit)
                && chars.get(i + 3).is_some_and(char::is_ascii_digit)
                && !chars.get(i + 4).is_some_and(char::is_ascii_digit);
            if three {
                changed = true;
                continue;
            }
        }
        out.push(*ch);
    }
    changed.then_some(out)
}

fn run_ckcomma(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckcomma";
    let mut add = bool_or(p, "add", true);
    if let Some(mode) = str_param(p, "mode").or_else(|| str_param(p, "action")) {
        match mode.trim().to_ascii_lowercase().as_str() {
            "add" | "insert" | "넣기" => add = true,
            "remove" | "delete" | "빼기" => add = false,
            other => return Err(bad(cmd, format!("알 수 없는 `mode` `{other}` (add, remove)"))),
        }
    }
    let sep_name = str_param(p, "separator").unwrap_or("comma").trim().to_ascii_lowercase();
    let sep = match sep_name.as_str() {
        "comma" | "," | "쉼표" => ',',
        "dot" | "." | "점" => '.',
        other => return Err(bad(cmd, format!("알 수 없는 구분 `{other}` (comma, dot)"))),
    };
    let hs = targets(s, p)?;
    let mut edits: Vec<(Handle, String)> = Vec::new();
    {
        let d = s.doc()?;
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            let Some(plain) = plain_of(&e.kind) else { continue };
            let out = if add {
                let spans = find_numbers(&plain);
                if spans.is_empty() {
                    continue;
                }
                let mut out = String::with_capacity(plain.len() + 8);
                let mut last = 0;
                let mut touched = false;
                for sp in spans {
                    out.push_str(&plain[last..sp.start]);
                    let token = &plain[sp.start..sp.end];
                    match regroup_number(token, sep) {
                        Some(t) => {
                            out.push_str(&t);
                            touched = true;
                        }
                        None => out.push_str(token),
                    }
                    last = sp.end;
                }
                out.push_str(&plain[last..]);
                if !touched {
                    continue;
                }
                out
            } else {
                // Removing works on the whole string: a dot-grouped number such as `1.234.567,5` is
                // several number spans to `find_numbers`, but each grouping separator is removed by
                // its own "digit before, exactly three digits after" rule.
                match strip_grouping(&plain, sep) {
                    Some(t) => t,
                    None => continue,
                }
            };
            edits.push((*h, out));
        }
    }
    if edits.is_empty() {
        return Err(bad(cmd, "천단위 구분을 바꿀 숫자가 있는 글자가 없습니다."));
    }
    let updated = apply_text_edits(s, edits)?;
    let what = if add { "넣었습니다" } else { "뺐습니다" };
    Ok(
        json!({ "updated": updated, "add": add, "separator": if sep == ',' { "comma" } else { "dot" }, "message": format!("글자 {updated}개에서 천단위 구분을 {what}.") }),
    )
}

// ---------------------------------------------------------------------------------------------
// CKSPACE / CKAFFIX / CKTRIM — compact text cleanups
// ---------------------------------------------------------------------------------------------

/// One line with a space between every pair of neighbouring characters; existing spaces and
/// tabs collapse to one, and no trailing space is left.
fn spaced_line(line: &str) -> String {
    let mut out = String::new();
    let mut prev_word = false;
    for ch in line.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            prev_word = false;
            continue;
        }
        if prev_word {
            out.push(' ');
        }
        out.push(ch);
        prev_word = true;
    }
    out.trim_end().to_string()
}

/// `s` with one space between the characters of every line (lines separated by `\n`).
pub fn spaced_text(s: &str) -> String {
    s.split('\n').map(spaced_line).collect::<Vec<_>>().join("\n")
}

fn run_ckspace(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckspace";
    let hs = targets(s, p)?;
    let edits: Vec<(Handle, String)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let plain = plain_of(&e.kind)?;
                let out = spaced_text(&plain);
                (out != plain).then_some((*h, out))
            })
            .collect()
    };
    if edits.is_empty() {
        return Err(bad(cmd, "글자 사이에 띄어쓸 선택 글자가 없습니다."));
    }
    let updated = apply_text_edits(s, edits)?;
    Ok(json!({ "updated": updated, "message": format!("글자 {updated}개에 띄어쓰기를 넣었습니다.") }))
}

fn run_ckaffix(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckaffix";
    let prefix = str_param(p, "prefix").unwrap_or_default().to_string();
    let suffix = str_param(p, "suffix").unwrap_or_default().to_string();
    if prefix.is_empty() && suffix.is_empty() {
        return Err(bad(cmd, "`prefix` 또는 `suffix`를 하나 이상 주세요."));
    }
    let hs = targets(s, p)?;
    let edits: Vec<(Handle, String)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let plain = plain_of(&e.kind)?;
                Some((*h, format!("{prefix}{plain}{suffix}")))
            })
            .collect()
    };
    if edits.is_empty() {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다."));
    }
    let updated = apply_text_edits(s, edits)?;
    Ok(json!({ "updated": updated, "prefix": prefix, "suffix": suffix, "message": format!("글자 {updated}개에 머리말·꼬리말을 붙였습니다.") }))
}

fn run_cktrim(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "cktrim";
    let count = |key: &str| -> Result<usize> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(0),
            Some(v) => {
                v.as_u64().filter(|n| *n <= 100_000).map(|n| n as usize).ok_or_else(|| bad(cmd, format!("`{key}`는 0 이상의 정수여야 합니다.")))
            }
        }
    };
    let head = count("head")?;
    let tail = count("tail")?;
    if head == 0 && tail == 0 {
        return Err(bad(cmd, "`head` 또는 `tail`을 하나 이상 주세요."));
    }
    let hs = targets(s, p)?;
    let edits: Vec<(Handle, String)> = {
        let d = s.doc()?;
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let plain = plain_of(&e.kind)?;
                let chars: Vec<char> = plain.chars().collect();
                let start = head.min(chars.len());
                let end = chars.len().saturating_sub(tail).max(start);
                Some((*h, chars[start..end].iter().collect::<String>()))
            })
            .collect()
    };
    if edits.is_empty() {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다."));
    }
    let updated = apply_text_edits(s, edits)?;
    Ok(json!({ "updated": updated, "head": head, "tail": tail, "message": format!("글자 {updated}개에서 앞뒤 글자를 지웠습니다.") }))
}

// ---------------------------------------------------------------------------------------------
// CKSTYLE / CKALIGN — text properties and alignment
// ---------------------------------------------------------------------------------------------

fn run_ckstyle(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckstyle";
    let height = size_param(cmd, p, "height", false)?;
    let width = match size_param(cmd, p, "widthFactor", false)? {
        Some(w) => Some(w),
        None => size_param(cmd, p, "width_factor", false)?,
    };
    let style = str_param(p, "style").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if height.is_none() && width.is_none() && style.is_none() {
        return Err(bad(cmd, "`height`, `widthFactor` 또는 `style` 중 하나는 필요합니다."));
    }
    let hs = targets(s, p)?;
    let mut updated = 0usize;
    let mut skipped = 0usize;
    let d = s.doc_mut()?;
    if let Some(st) = &style
        && d.text_style(st).is_none()
    {
        return Err(bad(cmd, format!("글자 스타일 `{st}`이(가) 없습니다.")));
    }
    for h in hs {
        let Some(kind) = d.entity(h).map(|e| e.kind.clone()) else { continue };
        match kind {
            EntityKind::Text(_) => {
                d.modify_entity(h, |e| {
                    if let EntityKind::Text(t) = &mut e.kind {
                        if let Some(hh) = height {
                            t.height = hh;
                        }
                        if let Some(w) = width {
                            t.width_factor = w;
                        }
                        if let Some(st) = &style {
                            t.style = st.clone();
                        }
                    }
                })?;
                updated += 1;
            }
            EntityKind::MText(_) => {
                if height.is_none() && style.is_none() {
                    // An MTEXT has no width factor.
                    skipped += 1;
                    continue;
                }
                d.modify_entity(h, |e| {
                    if let EntityKind::MText(t) = &mut e.kind {
                        if let Some(hh) = height {
                            t.height = hh;
                        }
                        if let Some(st) = &style {
                            t.style = st.clone();
                        }
                    }
                })?;
                updated += 1;
                if width.is_some() {
                    skipped += 1;
                }
            }
            _ => skipped += 1,
        }
    }
    if updated == 0 {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다."));
    }
    let message = if skipped > 0 {
        format!("글자 {updated}개를 바꿨습니다. (적용 못 한 항목 {skipped}개)")
    } else {
        format!("글자 {updated}개를 바꿨습니다.")
    };
    Ok(json!({ "updated": updated, "skipped": skipped, "message": message }))
}

fn run_ckalign(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckalign";
    let axis = str_param(p, "axis").unwrap_or("x").trim().to_ascii_lowercase();
    let x_axis = match axis.as_str() {
        "x" | "v" | "vertical" | "세로" => true,
        "y" | "h" | "horizontal" | "가로" => false,
        other => return Err(bad(cmd, format!("알 수 없는 `axis` `{other}` (x, y)"))),
    };
    let to = str_param(p, "to").unwrap_or("min").trim().to_ascii_lowercase();
    let items: Vec<(Handle, Vec2)> = {
        let d = s.doc()?;
        let hs = targets(s, p)?;
        hs.iter().filter_map(|h| Some((*h, text_anchor(&d.entity(*h)?.kind)?))).collect()
    };
    if items.is_empty() {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다."));
    }
    let coord = |a: Vec2| if x_axis { a.x } else { a.y };
    let vals: Vec<f64> = items.iter().map(|(_, a)| coord(*a)).collect();
    let min = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let target = match to.as_str() {
        "min" | "최소" | "start" | "시작" => min,
        "max" | "최대" | "end" | "끝" => max,
        "center" | "centre" | "가운데" | "중앙" => (min + max) / 2.0,
        "average" | "avg" | "mean" | "평균" => vals.iter().sum::<f64>() / vals.len() as f64,
        "first" | "첫번째" => vals[0],
        other => return Err(bad(cmd, format!("알 수 없는 `to` `{other}` (min, center, max, average, first)"))),
    };
    if !target.is_finite() {
        return Err(bad(cmd, "정렬 기준 위치를 계산할 수 없습니다."));
    }
    let d = s.doc_mut()?;
    for (h, a) in &items {
        let delta = if x_axis { Vec2::new(target - a.x, 0.0) } else { Vec2::new(0.0, target - a.y) };
        if delta.x == 0.0 && delta.y == 0.0 {
            continue;
        }
        d.modify_entity(*h, |e| shift_anchor(&mut e.kind, delta))?;
    }
    let aligned = items.len();
    let (where_, label) = if x_axis { ("세로줄", "X") } else { ("가로줄", "Y") };
    Ok(json!({
        "aligned": aligned,
        "axis": if x_axis { "x" } else { "y" },
        "to": to,
        "coordinate": target,
        "message": format!("글자 {aligned}개의 {where_}을(를) 맞췄습니다 ({label} = {}).", format_number(target, 4)),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKBOX — border box around each text
// ---------------------------------------------------------------------------------------------

fn run_ckbox(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckbox";
    let padding = match p.get("padding") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| bad(cmd, "`padding`은 0 이상의 숫자여야 합니다."))?),
    };
    let hs = targets(s, p)?;
    let boxes: Vec<(Vec2, Vec2)> = {
        let d = s.doc()?;
        let mut out = Vec::new();
        for h in &hs {
            let Some(e) = d.entity(*h) else { continue };
            let Some(plain) = plain_of(&e.kind) else { continue };
            let height = text_height(&e.kind).unwrap_or(0.0);
            let b = entity_bounds(d, e, 0);
            let b = if b.is_empty() || !(b.min.x.is_finite() && b.max.x.is_finite() && b.min.y.is_finite() && b.max.y.is_finite()) {
                let a = text_anchor(&e.kind).unwrap_or(Vec2::ZERO);
                let hh = if height > 0.0 { height } else { 2.5 };
                let w = plain.lines().map(str::chars).map(Iterator::count).max().unwrap_or(1).max(1) as f64 * hh * 0.65;
                Bounds2::new(a, a + Vec2::new(w, hh))
            } else {
                b
            };
            let pad = padding.unwrap_or(if height > 0.0 { height * 0.35 } else { 0.0 });
            out.push((Vec2::new(b.min.x - pad, b.min.y - pad), Vec2::new(b.max.x + pad, b.max.y + pad)));
        }
        out
    };
    if boxes.is_empty() {
        return Err(bad(cmd, "선택한 글자(TEXT/MTEXT)가 없습니다."));
    }
    let mut handles = Vec::with_capacity(boxes.len());
    for (min, max) in &boxes {
        let kind = helpers::lwpoly(helpers::rect_vertices(*min, *max), true);
        handles.push(s.add_entity(kind)?);
    }
    Ok(json!({
        "boxes": handles.len(),
        "handles": handles.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("글자 {}개 둘레에 테두리 상자 {}개를 그렸습니다.", boxes.len(), handles.len()),
    }))
}

// ---------------------------------------------------------------------------------------------
// CKDUPTEXT — find duplicate texts
// ---------------------------------------------------------------------------------------------

fn run_ckduptext(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckduptext";
    let tolerance = match p.get("tolerance") {
        None | Some(Value::Null) => 1e-3,
        Some(v) => v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).ok_or_else(|| bad(cmd, "`tolerance`은 0 이상의 숫자여야 합니다."))?,
    };
    let delete = bool_or(p, "delete", false);
    let explicit: Option<Vec<Handle>> =
        p.get("handles").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().and_then(Handle::parse_hex)).collect());
    // (handle, plain text, anchor) of every TEXT/MTEXT in scope.
    let items: Vec<(Handle, String, Vec2)> = {
        let d = s.doc()?;
        let hs: Vec<Handle> = match explicit {
            Some(list) => list,
            None => {
                let sel = s.selection();
                if !sel.is_empty() {
                    sel
                } else {
                    let space = s.space();
                    d.space(&space).map(|st| st.handles()).unwrap_or_default()
                }
            }
        };
        hs.iter()
            .filter_map(|h| {
                let e = d.entity(*h)?;
                let plain = plain_of(&e.kind)?;
                let anchor = text_anchor(&e.kind)?;
                Some((*h, plain, anchor))
            })
            .collect()
    };
    if items.is_empty() {
        return Err(bad(cmd, "검사할 글자(TEXT/MTEXT)가 없습니다."));
    }
    // Group by content, then cluster by insertion point within the tolerance. The first text of a
    // cluster (in drawing/selection order) is kept; the others are duplicates.
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, (_, text, _)) in items.iter().enumerate() {
        groups.entry(text.trim().to_string()).or_default().push(i);
    }
    let mut found: Vec<Handle> = Vec::new();
    let mut extras: Vec<Handle> = Vec::new();
    let mut group_count = 0usize;
    for idxs in groups.values() {
        if idxs.len() < 2 {
            continue;
        }
        let mut assigned = vec![false; idxs.len()];
        for a in 0..idxs.len() {
            if assigned[a] {
                continue;
            }
            assigned[a] = true;
            let mut cluster = vec![idxs[a]];
            for b in (a + 1)..idxs.len() {
                if assigned[b] {
                    continue;
                }
                let pa = items[idxs[a]].2;
                let pb = items[idxs[b]].2;
                if pa.dist(pb) <= tolerance + 1e-12 {
                    assigned[b] = true;
                    cluster.push(idxs[b]);
                }
            }
            if cluster.len() >= 2 {
                group_count += 1;
                for (n, i) in cluster.iter().enumerate() {
                    found.push(items[*i].0);
                    if n > 0 {
                        extras.push(items[*i].0);
                    }
                }
            }
        }
    }
    if found.is_empty() {
        return Ok(json!({ "groups": 0, "duplicates": 0, "handles": [], "remaining": 0, "deleted": 0, "message": "겹친 글자가 없습니다." }));
    }
    let mut deleted = 0usize;
    if delete {
        let d = s.doc_mut()?;
        for h in &extras {
            if d.remove_entity(*h).is_some() {
                deleted += 1;
            }
        }
        let kept: Vec<Handle> = found.iter().filter(|h| !extras.contains(h)).copied().collect();
        s.set_selection(kept.clone());
        let message = format!("겹친 글자 {group_count}곳에서 중복 {}개를 찾아 {deleted}개를 지웠습니다.", extras.len());
        Ok(json!({
            "groups": group_count,
            "duplicates": extras.len(),
            "handles": found.iter().map(|h| h.hex()).collect::<Vec<_>>(),
            "remaining": kept.len(),
            "deleted": deleted,
            "message": message,
        }))
    } else {
        s.set_selection(found.clone());
        let message = format!("겹친 글자 {group_count}곳에서 중복 {}개를 찾아 선택했습니다.", extras.len());
        Ok(json!({
            "groups": group_count,
            "duplicates": extras.len(),
            "handles": found.iter().map(|h| h.hex()).collect::<Vec<_>>(),
            "remaining": found.len(),
            "deleted": 0,
            "message": message,
        }))
    }
}

// ---------------------------------------------------------------------------------------------
// CKCOUNT — selection counter
// ---------------------------------------------------------------------------------------------

fn run_ckcount(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "ckcount";
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "선택한 객체가 없습니다."));
    }
    let d = s.doc()?;
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut total = 0usize;
    for h in &hs {
        if let Some(e) = d.entity(*h) {
            *counts.entry(e.kind.type_name()).or_default() += 1;
            total += 1;
        }
    }
    let parts: Vec<String> = counts.iter().map(|(k, v)| format!("{k} {v}")).collect();
    let message = format!("객체 {total}개: {}", parts.join(" · "));
    Ok(json!({ "total": total, "counts": counts, "message": message }))
}
