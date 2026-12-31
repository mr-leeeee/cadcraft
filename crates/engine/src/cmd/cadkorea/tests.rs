//! CADKOREA stage-1 command tests (behaviour, undo/redo, geometry).
//!
//! This file is attached as a test module under `cmd::ksparts::tests` (see `ksparts/tests.rs`)
//! so the fork's `ks-test.yml` workflow filter (`cmd::ksparts::`) runs it in CI.

use cadcraft_doc::{EntityKind, Handle, entity_bounds};
use serde_json::json;

use crate::Session;
use crate::cmd::cadkorea::*;
use crate::cmd::find_command;

fn text(s: &mut Session, at: [f64; 2], value: &str) -> Handle {
    let r = s.execute("text", &json!({ "at": at, "text": value, "height": 2.5 })).unwrap();
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

fn mtext(s: &mut Session, at: [f64; 2], value: &str) -> Handle {
    let r = s.execute("mtext", &json!({ "at": at, "text": value, "height": 2.5 })).unwrap();
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

fn contents(s: &Session, h: Handle) -> String {
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => t.value.clone(),
        EntityKind::MText(t) => t.contents.clone(),
        other => panic!("not a text: {}", other.type_name()),
    }
}

fn run(s: &mut Session, cmd: &str, p: serde_json::Value) -> serde_json::Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn select(s: &mut Session, hs: &[Handle]) {
    s.set_selection(hs.to_vec());
}

// ---- catalogue ----

#[test]
fn catalog_has_four_tabs_unique_ids_and_only_registered_commands() {
    assert_eq!(Tab::ALL.len(), 4);
    let mut ids = std::collections::BTreeSet::new();
    for a in ACTIONS {
        assert!(ids.insert(a.id), "duplicate action id {}", a.id);
        match a.invoke {
            Invoke::Ui => assert!(a.command.is_empty()),
            Invoke::Run | Invoke::Start => {
                assert!(find_command(a.command).is_some(), "{}: command `{}` is not registered", a.id, a.command);
            }
        }
    }
    for fav in DEFAULT_FAVORITES {
        assert!(action(fav).is_some(), "default favorite `{fav}` is not in the catalogue");
    }
    for tab in Tab::ALL {
        assert!(ACTIONS.iter().any(|a| a.tab == tab), "tab {} is empty", tab.label());
    }
    assert_eq!(Tab::parse("text"), Some(Tab::Text));
    assert_eq!(Tab::parse("nope"), None);
    // The JSON catalogue (automation) matches the constant.
    let mut s = Session::new();
    let v = run(&mut s, "cadkorea", json!({}));
    assert_eq!(v["version"], VERSION);
    assert_eq!(v["tabs"].as_array().unwrap().len(), 4);
    assert_eq!(v["actions"].as_array().unwrap().len(), ACTIONS.len());
    assert_eq!(v["defaultFavorites"].as_array().unwrap().len(), DEFAULT_FAVORITES.len());
}

#[test]
fn cadkorea_command_is_registered_with_f6_and_no_shortcut_conflict() {
    let spec = find_command("cadkorea").unwrap();
    assert_eq!(spec.shortcut, Some("F6"));
    assert_eq!(spec.menu, &["Util", "CADKOREA"][..]);
    // No other registered command shows F6.
    let taken: Vec<&str> = crate::cmd::command_specs().iter().filter(|c| c.shortcut == Some("F6")).map(|c| c.id).collect();
    assert_eq!(taken, vec!["cadkorea"]);
}

#[test]
fn visible_actions_filters_by_tab_and_by_korean_or_command_keywords() {
    let en = |s: &str| s.to_string();
    let text_tab: Vec<&str> = visible_actions("text", "", en).iter().map(|a| a.id).collect();
    assert!(text_tab.contains(&"cknum") && text_tab.contains(&"ckcomma"));
    assert!(!text_tab.contains(&"qselect"));
    let hits: Vec<&str> = visible_actions("text", "cknum", en).iter().map(|a| a.id).collect();
    assert_eq!(hits, vec!["cknum"], "command id search finds the action from any tab");
    let hits: Vec<&str> = visible_actions("text", "QSELECT", en).iter().map(|a| a.id).collect();
    assert_eq!(hits, vec!["qselect"]);
    let hits: Vec<&str> = visible_actions("text", "합계", en).iter().map(|a| a.id).collect();
    assert_eq!(hits, vec!["cksum"]);
    let hits: Vec<&str> = visible_actions("text", "천단위", en).iter().map(|a| a.id).collect();
    assert_eq!(hits, vec!["ckcomma"]);
}

// ---- number parsing ----

#[test]
fn numbers_parse_commas_signs_and_the_number_after_equals() {
    let vals = |s: &str| find_numbers(s).into_iter().map(|n| n.value).collect::<Vec<_>>();
    assert_eq!(vals("1,234.56"), vec![1234.56]);
    assert_eq!(vals("EL.=104.56"), vec![104.56]);
    assert_eq!(vals("EL.=+104.56"), vec![104.56]);
    assert_eq!(vals("1F EL.=104.56"), vec![104.56], "only the number after `=` counts");
    assert_eq!(vals("-5"), vec![-5.0]);
    assert_eq!(vals("Ø16"), vec![16.0]);
    assert_eq!(vals("10 20"), vec![10.0, 20.0]);
    assert_eq!(vals("A=1 B=2"), vec![2.0], "the last `=` gives the number");
    assert!(vals("ABC").is_empty());
    // Spans cut the token out exactly so text edits keep the rest.
    let s = "W=1,234.5 mm";
    let sp = find_numbers(s).remove(0);
    assert_eq!(&s[sp.start..sp.end], "1,234.5");
}

#[test]
fn padded_number_formatting_covers_ints_negatives_and_fractions() {
    assert_eq!(format_padded_number(1.0, 3), "001");
    assert_eq!(format_padded_number(10.0, 3), "010");
    assert_eq!(format_padded_number(1000.0, 3), "1000");
    assert_eq!(format_padded_number(-2.0, 3), "-002");
    assert_eq!(format_padded_number(1.5, 3), "001.5");
    assert_eq!(format_padded_number(7.0, 0), "7");
    assert_eq!(format_number(1334.06, 4), "1334.06");
    assert_eq!(format_number(2.5000, 4), "2.5");
    assert_eq!(format_number(-0.00001, 4), "0");
}

// ---- CKNUM ----

#[test]
fn cknum_numbers_texts_in_selection_order_with_prefix_pad_suffix() {
    let mut s = Session::new();
    let a = text(&mut s, [30.0, 0.0], "X");
    let b = text(&mut s, [0.0, 0.0], "X");
    let c = text(&mut s, [10.0, 0.0], "X");
    select(&mut s, &[a, b, c]);
    let r = run(&mut s, "cknum", json!({ "prefix": "M-", "suffix": "", "start": 1, "step": 2, "pad": 3 }));
    assert_eq!(r["updated"], 3);
    assert_eq!(contents(&s, a), "M-001");
    assert_eq!(contents(&s, b), "M-003");
    assert_eq!(contents(&s, c), "M-005");
    // Undo restores all three texts in one step, redo brings them back.
    s.undo().unwrap();
    assert_eq!(contents(&s, a), "X");
    assert_eq!(contents(&s, b), "X");
    s.redo().unwrap();
    assert_eq!(contents(&s, a), "M-001");
}

#[test]
fn cknum_order_x_sorts_left_to_right_and_y_top_to_bottom() {
    let mut s = Session::new();
    let right = text(&mut s, [30.0, 0.0], "X");
    let low = text(&mut s, [0.0, 0.0], "X");
    let high = text(&mut s, [10.0, 20.0], "X");
    select(&mut s, &[right, low, high]);
    run(&mut s, "cknum", json!({ "order": "x" }));
    assert_eq!(contents(&s, right), "3");
    assert_eq!(contents(&s, low), "1");
    assert_eq!(contents(&s, high), "2");
    run(&mut s, "cknum", json!({ "order": "y" }));
    assert_eq!(contents(&s, high), "1", "topmost first");
    assert_eq!(contents(&s, low), "2", "same Y, left before right");
    assert_eq!(contents(&s, right), "3");
}

#[test]
fn cknum_works_on_mtext_and_refuses_when_nothing_text_is_selected() {
    let mut s = Session::new();
    let m = mtext(&mut s, [0.0, 0.0], "OLD");
    select(&mut s, &[m]);
    run(&mut s, "cknum", json!({ "prefix": "", "suffix": "", "start": 10, "step": 5 }));
    assert_eq!(contents(&s, m), "10");
    // A line is not text: the command says so.
    let line = s.execute("line", &json!({ "points": [[0, 0], [1, 0]] })).unwrap();
    let lh = Handle::parse_hex(line["handles"][0].as_str().unwrap()).unwrap();
    select(&mut s, &[lh]);
    assert!(s.execute("cknum", &json!({})).is_err());
}

// ---- CKSUM / CKCALC ----

#[test]
fn cksum_sums_commas_and_elevation_numbers_and_places_a_result_text() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 10.0], "1,234.5");
    let b = text(&mut s, [0.0, 5.0], "EL.=104.56");
    let c = text(&mut s, [0.0, 0.0], "-5");
    select(&mut s, &[a, b, c]);
    let r = run(&mut s, "cksum", json!({}));
    assert_eq!(r["count"], 3);
    let sum = r["sum"].as_f64().unwrap();
    assert!((sum - 1334.06).abs() < 1e-9, "sum {sum}");
    assert!((r["average"].as_f64().unwrap() - 1334.06 / 3.0).abs() < 1e-9);
    assert_eq!(r["min"], -5.0);
    assert_eq!(r["max"], 1234.5);
    assert!(r["message"].as_str().unwrap().contains("합계"));
    // Placing the result adds a TEXT entity and keeps the selected texts untouched.
    let before = s.doc().unwrap().model.len();
    let r = run(&mut s, "cksum", json!({ "placeText": true, "at": [0.0, -10.0] }));
    assert_eq!(s.doc().unwrap().model.len(), before + 1);
    let ph = Handle::parse_hex(r["placedHandle"].as_str().unwrap()).unwrap();
    let placed = contents(&s, ph);
    assert!(placed.contains("1334.06") && placed.contains("3"), "placed text: {placed}");
    assert_eq!(contents(&s, a), "1,234.5");
}

#[test]
fn ckcalc_applies_operations_keeping_text_around_numbers_and_undoes() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "EL.=+100.0");
    let b = text(&mut s, [0.0, 5.0], "A 10 B");
    let c = text(&mut s, [0.0, 10.0], "1,000");
    select(&mut s, &[a, b, c]);
    let r = run(&mut s, "ckcalc", json!({ "op": "add", "value": 20.5 }));
    assert_eq!(r["replaced"], 3);
    assert_eq!(contents(&s, a), "EL.=+120.5");
    assert_eq!(contents(&s, b), "A 30.5 B");
    assert_eq!(contents(&s, c), "1,020.5", "thousands commas are kept");
    s.undo().unwrap();
    assert_eq!(contents(&s, a), "EL.=+100.0");
    // Undo leaves nothing selected, so select the texts again before the next operation.
    select(&mut s, &[a, b, c]);
    // Multiply and divide work too, and division by zero is refused.
    run(&mut s, "ckcalc", json!({ "op": "*", "value": 2 }));
    assert_eq!(contents(&s, b), "A 20 B");
    run(&mut s, "ckcalc", json!({ "op": "/", "value": 4 }));
    assert_eq!(contents(&s, b), "A 5 B");
    assert!(s.execute("ckcalc", &json!({ "op": "div", "value": 0 })).is_err());
}

// ---- CKSWAP / CKCOPY ----

#[test]
fn ckswap_swaps_exactly_two_texts_and_undoes() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "HA");
    let b = text(&mut s, [10.0, 0.0], "HB");
    select(&mut s, &[a, b]);
    run(&mut s, "ckswap", json!({}));
    assert_eq!(contents(&s, a), "HB");
    assert_eq!(contents(&s, b), "HA");
    s.undo().unwrap();
    assert_eq!(contents(&s, a), "HA");
    // One or three texts are refused.
    select(&mut s, &[a]);
    assert!(s.execute("ckswap", &json!({})).is_err());
    let c = text(&mut s, [20.0, 0.0], "HC");
    select(&mut s, &[a, b, c]);
    assert!(s.execute("ckswap", &json!({})).is_err());
}

#[test]
fn ckcopy_copies_the_first_selected_text_to_the_others() {
    let mut s = Session::new();
    let src = text(&mut s, [0.0, 0.0], "원본");
    let t1 = text(&mut s, [10.0, 0.0], "대상1");
    let t2 = text(&mut s, [20.0, 0.0], "대상2");
    select(&mut s, &[src, t1, t2]);
    let r = run(&mut s, "ckcopy", json!({}));
    assert_eq!(r["copied"], 2);
    assert_eq!(contents(&s, t1), "원본");
    assert_eq!(contents(&s, t2), "원본");
    assert_eq!(contents(&s, src), "원본");
    // Explicit source and targets.
    let other = text(&mut s, [30.0, 0.0], "다른원본");
    let r = run(&mut s, "ckcopy", json!({ "source": other.hex(), "targets": [src.hex()] }));
    assert_eq!(r["copied"], 1);
    assert_eq!(contents(&s, src), "다른원본");
}

// ---- CKCOMMA ----

#[test]
fn ckcomma_inserts_and_removes_thousands_separators() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "1234567.89");
    let b = text(&mut s, [0.0, 5.0], "W=1234.5 mm");
    select(&mut s, &[a, b]);
    run(&mut s, "ckcomma", json!({ "add": true, "separator": "comma" }));
    assert_eq!(contents(&s, a), "1,234,567.89");
    assert_eq!(contents(&s, b), "W=1,234.5 mm");
    // Remove puts the plain digits back.
    run(&mut s, "ckcomma", json!({ "add": false, "separator": "comma" }));
    assert_eq!(contents(&s, a), "1234567.89");
    assert_eq!(contents(&s, b), "W=1234.5 mm");
    // Dot separator groups with dots and writes the decimal mark as a comma.
    let c = text(&mut s, [0.0, 10.0], "1234567,5");
    select(&mut s, &[c]);
    run(&mut s, "ckcomma", json!({ "add": true, "separator": "dot" }));
    assert_eq!(contents(&s, c), "1.234.567,5");
    run(&mut s, "ckcomma", json!({ "add": false, "separator": "dot" }));
    assert_eq!(contents(&s, c), "1234567,5");
    // Short numbers are left alone (no separator needed).
    let d = text(&mut s, [0.0, 15.0], "250");
    select(&mut s, &[d]);
    let r = s.execute("ckcomma", &json!({}));
    assert!(r.is_err(), "nothing to group: reported, not silently rewritten");
    assert_eq!(contents(&s, d), "250");
}

// ---- CKSPACE / CKAFFIX / CKTRIM ----

#[test]
fn ckspace_puts_one_space_between_characters() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "집진기");
    let b = text(&mut s, [0.0, 5.0], "AB  CD");
    select(&mut s, &[a, b]);
    run(&mut s, "ckspace", json!({}));
    assert_eq!(contents(&s, a), "집 진 기");
    assert_eq!(contents(&s, b), "A B C D");
    assert_eq!(spaced_text("A B"), "A B", "already spaced text stays as it is");
    assert_eq!(spaced_text("X\nY"), "X\nY", "lines are kept apart");
}

#[test]
fn ckaffix_and_cktrim_edit_the_ends_of_texts() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "BOLT");
    let b = text(&mut s, [0.0, 5.0], "NUT");
    select(&mut s, &[a, b]);
    run(&mut s, "ckaffix", json!({ "prefix": "[", "suffix": "]" }));
    assert_eq!(contents(&s, a), "[BOLT]");
    assert_eq!(contents(&s, b), "[NUT]");
    run(&mut s, "cktrim", json!({ "head": 1, "tail": 1 }));
    assert_eq!(contents(&s, a), "BOLT");
    assert_eq!(contents(&s, b), "NUT");
    // Trimming more characters than the text has leaves it empty, not an error.
    run(&mut s, "cktrim", json!({ "head": 10, "tail": 10 }));
    assert_eq!(contents(&s, a), "");
    // A multi-byte Korean string is trimmed by characters, not bytes.
    let k = text(&mut s, [0.0, 10.0], "집진기하우징");
    select(&mut s, &[k]);
    run(&mut s, "cktrim", json!({ "head": 2, "tail": 2 }));
    assert_eq!(contents(&s, k), "기하");
}

// ---- CKSTYLE / CKALIGN ----

#[test]
fn ckstyle_changes_height_width_and_style() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "ABC");
    let m = mtext(&mut s, [0.0, 5.0], "MT");
    select(&mut s, &[a, m]);
    let r = run(&mut s, "ckstyle", json!({ "height": 5.0, "widthFactor": 0.8 }));
    assert_eq!(r["updated"], 2);
    assert_eq!(r["skipped"], 1, "MTEXT has no width factor");
    match &s.doc().unwrap().entity(a).unwrap().kind {
        EntityKind::Text(t) => {
            assert_eq!(t.height, 5.0);
            assert_eq!(t.width_factor, 0.8);
        }
        _ => panic!("text expected"),
    }
    match &s.doc().unwrap().entity(m).unwrap().kind {
        EntityKind::MText(t) => assert_eq!(t.height, 5.0),
        _ => panic!("mtext expected"),
    }
    assert!(s.execute("ckstyle", &json!({ "style": "없는스타일" })).is_err());
    assert!(s.execute("ckstyle", &json!({})).is_err());
}

#[test]
fn ckalign_lines_up_texts_on_x_and_y() {
    let mut s = Session::new();
    let a = text(&mut s, [0.0, 0.0], "A");
    let b = text(&mut s, [10.0, 5.0], "B");
    let c = text(&mut s, [20.0, 20.0], "C");
    select(&mut s, &[a, b, c]);
    let r = run(&mut s, "ckalign", json!({ "axis": "x", "to": "min" }));
    assert_eq!(r["aligned"], 3);
    assert!((r["coordinate"].as_f64().unwrap() - 0.0).abs() < 1e-9);
    for (h, y) in [(a, 0.0), (b, 5.0), (c, 20.0)] {
        match &s.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Text(t) => {
                assert!((t.insert.x - 0.0).abs() < 1e-9);
                assert!((t.insert.y - y).abs() < 1e-9, "Y is untouched");
            }
            _ => panic!("text expected"),
        }
    }
    let r = run(&mut s, "ckalign", json!({ "axis": "y", "to": "average" }));
    let y = r["coordinate"].as_f64().unwrap();
    assert!((y - 25.0 / 3.0).abs() < 1e-9);
    for h in [a, b, c] {
        match &s.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Text(t) => assert!((t.insert.y - y).abs() < 1e-9),
            _ => panic!("text expected"),
        }
    }
    s.undo().unwrap();
    match &s.doc().unwrap().entity(a).unwrap().kind {
        EntityKind::Text(t) => assert!((t.insert.y - 0.0).abs() < 1e-9),
        _ => panic!("text expected"),
    }
}

// ---- CKBOX ----

#[test]
fn ckbox_draws_a_closed_rectangle_around_each_text_with_padding() {
    let mut s = Session::new();
    let a = text(&mut s, [10.0, 10.0], "ABC");
    let h = 2.5;
    let b = {
        let d = s.doc().unwrap();
        entity_bounds(d, d.entity(a).unwrap(), 0)
    };
    select(&mut s, &[a]);
    let r = run(&mut s, "ckbox", json!({}));
    assert_eq!(r["boxes"], 1);
    let bh = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    let pad = h * 0.35;
    match &s.doc().unwrap().entity(bh).unwrap().kind {
        EntityKind::LwPolyline(pl) => {
            assert!(pl.closed, "the border is a closed polyline");
            assert_eq!(pl.vertices.len(), 4);
            let xs: Vec<f64> = pl.vertices.iter().map(|v| v.p.x).collect();
            let ys: Vec<f64> = pl.vertices.iter().map(|v| v.p.y).collect();
            let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
            let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
            let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            assert!((min_x - (b.min.x - pad)).abs() < 1e-9, "left {min_x} vs {}", b.min.x - pad);
            assert!((max_x - (b.max.x + pad)).abs() < 1e-9, "right {max_x} vs {}", b.max.x + pad);
            assert!((min_y - (b.min.y - pad)).abs() < 1e-9, "bottom {min_y} vs {}", b.min.y - pad);
            assert!((max_y - (b.max.y + pad)).abs() < 1e-9, "top {max_y} vs {}", b.max.y + pad);
        }
        other => panic!("polyline expected, got {}", other.type_name()),
    }
    // An explicit padding overrides the default.
    let r = run(&mut s, "ckbox", json!({ "padding": 2.0 }));
    let bh = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(bh).unwrap().kind {
        EntityKind::LwPolyline(pl) => {
            let min_x = pl.vertices.iter().map(|v| v.p.x).fold(f64::INFINITY, f64::min);
            assert!((min_x - (b.min.x - 2.0)).abs() < 1e-9);
        }
        _ => panic!("polyline expected"),
    }
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1, "boxes are undoable");
}

// ---- CKDUPTEXT ----

#[test]
fn ckduptext_finds_selects_and_optionally_deletes_duplicate_texts() {
    let mut s = Session::new();
    let a = text(&mut s, [5.0, 5.0], "NOTE");
    let b = text(&mut s, [5.0, 5.0], "NOTE");
    let c = text(&mut s, [50.0, 5.0], "NOTE");
    let d = text(&mut s, [5.0, 5.0], "OTHER");
    let r = run(&mut s, "ckduptext", json!({}));
    assert_eq!(r["groups"], 1);
    assert_eq!(r["duplicates"], 1);
    let sel = s.selection();
    assert_eq!(sel.len(), 2);
    assert!(sel.contains(&a) && sel.contains(&b));
    // Deleting keeps the first copy and removes the extra.
    let r = run(&mut s, "ckduptext", json!({ "delete": true }));
    assert_eq!(r["deleted"], 1);
    let d0 = s.doc().unwrap();
    assert!(d0.entity(a).is_some(), "first copy stays");
    assert!(d0.entity(b).is_none(), "duplicate removed");
    assert!(d0.entity(c).is_some(), "same text at another place is not a duplicate");
    assert!(d0.entity(d).is_some());
    s.undo().unwrap();
    assert!(s.doc().unwrap().entity(b).is_some(), "delete is undoable");
    // A wider tolerance catches near-coincident copies.
    let near = text(&mut s, [5.0, 5.2], "NOTE");
    select(&mut s, &[a, near]);
    let r = run(&mut s, "ckduptext", json!({ "tolerance": 0.001 }));
    assert_eq!(r["duplicates"], 0, "0.2 apart is outside 0.001");
    let r = run(&mut s, "ckduptext", json!({ "tolerance": 0.5 }));
    assert_eq!(r["duplicates"], 1);
    assert!(s.selection().contains(&near) && s.selection().contains(&a));
    // Nothing duplicated: a clear zero result, not an error.
    let e = text(&mut s, [99.0, 99.0], "SOLO");
    let r = run(&mut s, "ckduptext", json!({ "handles": [e.hex()] }));
    assert_eq!(r["groups"], 0);
    assert_eq!(r["duplicates"], 0);
}

// ---- CKCOUNT ----

#[test]
fn ckcount_counts_selected_objects_by_type() {
    let mut s = Session::new();
    let l1 = s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    let l1 = Handle::parse_hex(l1["handles"][0].as_str().unwrap()).unwrap();
    let l2 = s.execute("line", &json!({ "points": [[0, 5], [10, 5]] })).unwrap();
    let l2 = Handle::parse_hex(l2["handles"][0].as_str().unwrap()).unwrap();
    let c = s.execute("circle", &json!({ "center": [0, 0], "radius": 3 })).unwrap();
    let c = Handle::parse_hex(c["handle"].as_str().unwrap()).unwrap();
    let t = text(&mut s, [0.0, 0.0], "A");
    select(&mut s, &[l1, l2, c, t]);
    let r = run(&mut s, "ckcount", json!({}));
    assert_eq!(r["total"], 4);
    assert_eq!(r["counts"]["Line"], 2);
    assert_eq!(r["counts"]["Circle"], 1);
    assert_eq!(r["counts"]["Text"], 1);
    assert!(r["message"].as_str().unwrap().contains("Line 2"));
    // No selection: the command says so.
    select(&mut s, &[]);
    assert!(s.execute("ckcount", &json!({})).is_err());
}

// ---- MTEXT plain text helper ----

#[test]
fn mtext_plain_strips_format_codes_and_keeps_lines() {
    assert_eq!(mtext_plain("\\P1234.5"), "\n1234.5");
    assert_eq!(mtext_plain("{\\fArial|b1;SUM}=1,200"), "SUM=1,200");
    assert_eq!(mtext_plain("\\H2.5x;EL.=104.56"), "EL.=104.56");
    assert_eq!(mtext_plain("A\\~B"), "A B");
}
