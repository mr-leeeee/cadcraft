//! CADKOREA command tests: stage 1 (text and numbers, v5.19) and stage 2 (lines and shapes, v5.20)
//! — behaviour, undo/redo, geometry.
//!
//! This file is attached as a test module under `cmd::ksparts::tests` (see `ksparts/tests.rs`)
//! so the fork's `ks-test.yml` workflow filter (`cmd::ksparts::`) runs it in CI.

use cadcraft_doc::{EntityKind, Handle, entity_bounds};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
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

// =============================================================================================
// Stage 2 (`선·도형`) — v5.20
// =============================================================================================

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn pts(list: &[(f64, f64)]) -> Vec<PolyVertex> {
    list.iter().map(|(x, y)| PolyVertex::new(v2(*x, *y))).collect()
}

fn add_line(s: &mut Session, a: (f64, f64), b: (f64, f64)) -> Handle {
    s.add_entity(EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(a.0, a.1, 0.0), b: Vec3::new(b.0, b.1, 0.0) })).unwrap()
}

fn add_circle(s: &mut Session, c: (f64, f64), r: f64) -> Handle {
    s.add_entity(EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::new(c.0, c.1, 0.0), radius: r })).unwrap()
}

fn add_arc(s: &mut Session, c: (f64, f64), r: f64, start_deg: f64, end_deg: f64) -> Handle {
    s.add_entity(EntityKind::Arc(cadcraft_doc::Arc {
        center: Vec3::new(c.0, c.1, 0.0),
        radius: r,
        start: start_deg.to_radians(),
        end: end_deg.to_radians(),
    }))
    .unwrap()
}

fn add_lwpoly(s: &mut Session, list: &[(f64, f64)], closed: bool) -> Handle {
    s.add_entity(EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: pts(list), closed, const_width: 0.0, elevation: 0.0, plinegen: false }))
        .unwrap()
}

fn close(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

fn texts_of(s: &Session, hs: &[Handle]) -> Vec<(String, f64, f64, f64)> {
    let d = s.doc().unwrap();
    hs.iter()
        .filter_map(|h| match &d.entity(*h)?.kind {
            EntityKind::Text(t) => Some((t.value.clone(), t.justify_point().x, t.justify_point().y, t.rotation)),
            _ => None,
        })
        .collect()
}

#[test]
fn stage2_actions_sit_on_the_shape_tab_and_are_searchable() {
    let en = |s: &str| s.to_string();
    let ids: Vec<&str> = visible_actions("shape", "", en).iter().map(|a| a.id).collect();
    for id in [
        "cklen",
        "ckflat",
        "ckrad",
        "cklwidth",
        "ckjoin",
        "ckslope",
        "ckbbox",
        "ckdoffset",
        "ckchain",
        "ckpbrk",
        "ckmidlen",
        "ckxy",
        "ckholetable",
        "ckshadow",
        "ckarclen",
    ] {
        assert!(ids.contains(&id), "{id} is on the 선·도형 tab");
        let a = action(id).unwrap();
        assert_eq!(a.tab, Tab::Shape);
        assert_eq!(a.invoke, Invoke::Run);
        assert!(find_command(a.command).is_some(), "{id}: command registered");
    }
    // English command names stay search keywords only.
    assert_eq!(visible_actions("text", "HOLETABLE", en).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["ckholetable"]);
    assert_eq!(visible_actions("text", "PBRK", en).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["ckpbrk"]);
}

// ---- CKLEN ----

#[test]
fn cklen_sums_lengths_of_lines_arcs_circles_and_polylines() {
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (3.0, 0.0));
    let c = add_circle(&mut s, (20.0, 0.0), 1.0);
    let a = add_arc(&mut s, (40.0, 0.0), 2.0, 0.0, 90.0);
    let p = add_lwpoly(&mut s, &[(0.0, 10.0), (3.0, 10.0), (3.0, 14.0)], false);
    let t = text(&mut s, [60.0, 0.0], "NOTE");
    select(&mut s, &[l, c, a, p, t]);
    let r = run(&mut s, "cklen", json!({}));
    let total = 3.0 + std::f64::consts::TAU + std::f64::consts::PI + 7.0;
    assert_eq!(r["count"], 4);
    assert_eq!(r["skipped"], 1, "a text has no length");
    assert!((r["total"].as_f64().unwrap() - total).abs() < 1e-9, "total {}", r["total"]);
    assert!((r["average"].as_f64().unwrap() - total / 4.0).abs() < 1e-9);
    assert!(r["placedHandle"].is_null());
    // The result can be written on the drawing as a text, and undo takes it away again.
    let before = s.doc().unwrap().model.len();
    let r = run(&mut s, "cklen", json!({ "placeText": true }));
    let ph = Handle::parse_hex(r["placedHandle"].as_str().unwrap()).unwrap();
    let d = s.doc().unwrap();
    match &d.entity(ph).unwrap().kind {
        EntityKind::Text(t) => {
            assert!(t.value.contains("총 길이"), "{}", t.value);
            assert!(t.value.contains("개수 4"), "{}", t.value);
        }
        other => panic!("text expected, got {}", other.type_name()),
    }
    assert_eq!(d.model.len(), before + 1);
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), before, "the placed text is undoable");
}

// ---- CKFLAT ----

#[test]
fn ckflat_sets_z_to_zero_on_supported_objects_and_is_undoable() {
    let mut s = Session::new();
    let l = s.add_entity(EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(0.0, 0.0, 5.0), b: Vec3::new(10.0, 0.0, 7.0) })).unwrap();
    let c = s.add_entity(EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::new(20.0, 0.0, 3.0), radius: 2.0 })).unwrap();
    let p = s.add_entity(EntityKind::Point(cadcraft_doc::Point { p: Vec3::new(30.0, 0.0, 1.5), angle: 0.0 })).unwrap();
    let pl = s
        .add_entity(EntityKind::LwPolyline(cadcraft_doc::LwPolyline {
            vertices: pts(&[(0.0, 20.0), (5.0, 20.0)]),
            closed: false,
            const_width: 0.0,
            elevation: 2.0,
            plinegen: false,
        }))
        .unwrap();
    let t = text(&mut s, [0.0, 30.0], "Z");
    let m = mtext(&mut s, [10.0, 30.0], "Z2");
    {
        let d = s.doc_mut().unwrap();
        d.modify_entity(t, |e| {
            if let EntityKind::Text(t) = &mut e.kind {
                t.insert.z = 4.0;
                t.align_pt = Some(Vec3::new(0.0, 30.0, 4.0));
            }
        })
        .unwrap();
        d.modify_entity(m, |e| {
            if let EntityKind::MText(t) = &mut e.kind {
                t.insert.z = 2.0;
            }
        })
        .unwrap();
    }
    select(&mut s, &[l, c, p, pl, t, m]);
    let r = run(&mut s, "ckflat", json!({}));
    assert_eq!(r["flattened"], 6);
    assert_eq!(r["changed"], 6);
    {
        let d = s.doc().unwrap();
        match &d.entity(l).unwrap().kind {
            EntityKind::Line(l) => assert!(l.a.z == 0.0 && l.b.z == 0.0),
            _ => panic!("line expected"),
        }
        match &d.entity(c).unwrap().kind {
            EntityKind::Circle(c) => assert_eq!(c.center.z, 0.0),
            _ => panic!("circle expected"),
        }
        match &d.entity(p).unwrap().kind {
            EntityKind::Point(p) => assert_eq!(p.p.z, 0.0),
            _ => panic!("point expected"),
        }
        match &d.entity(pl).unwrap().kind {
            EntityKind::LwPolyline(p) => assert_eq!(p.elevation, 0.0),
            _ => panic!("polyline expected"),
        }
        match &d.entity(t).unwrap().kind {
            EntityKind::Text(t) => assert!(t.insert.z == 0.0 && t.align_pt.unwrap().z == 0.0),
            _ => panic!("text expected"),
        }
        match &d.entity(m).unwrap().kind {
            EntityKind::MText(t) => assert_eq!(t.insert.z, 0.0),
            _ => panic!("mtext expected"),
        }
    }
    // A second run changes nothing and says so.
    let r = run(&mut s, "ckflat", json!({}));
    assert_eq!(r["changed"], 0);
    s.undo().unwrap();
    s.undo().unwrap();
    match &s.doc().unwrap().entity(l).unwrap().kind {
        EntityKind::Line(l) => assert_eq!(l.a.z, 5.0, "undo brings the heights back"),
        _ => panic!("line expected"),
    }
    // Nothing selected (and no `all`) is an error; `all: true` flattens the whole space.
    select(&mut s, &[]);
    assert!(s.execute("ckflat", &json!({})).is_err());
    assert!(s.execute("ckflat", &json!({ "handles": [] })).is_err());
    let r = run(&mut s, "ckflat", json!({ "all": true }));
    assert_eq!(r["changed"], 6);
}

// ---- CKRAD ----

#[test]
fn ckrad_sets_one_radius_on_every_selected_circle() {
    let mut s = Session::new();
    let c1 = add_circle(&mut s, (0.0, 0.0), 3.0);
    let c2 = add_circle(&mut s, (10.0, 0.0), 5.0);
    let l = add_line(&mut s, (0.0, 20.0), (10.0, 20.0));
    select(&mut s, &[c1, c2, l]);
    let r = run(&mut s, "ckrad", json!({ "radius": 10.0 }));
    assert_eq!(r["updated"], 2);
    assert_eq!(r["skipped"], 1);
    {
        let d = s.doc().unwrap();
        for h in [c1, c2] {
            match &d.entity(h).unwrap().kind {
                EntityKind::Circle(c) => assert_eq!(c.radius, 10.0),
                _ => panic!("circle expected"),
            }
        }
    }
    s.undo().unwrap();
    match &s.doc().unwrap().entity(c1).unwrap().kind {
        EntityKind::Circle(c) => assert_eq!(c.radius, 3.0, "undo restores the radius"),
        _ => panic!("circle expected"),
    }
    // No circle in the selection, or a bad radius: refused.
    select(&mut s, &[l]);
    assert!(s.execute("ckrad", &json!({ "radius": 2.0 })).is_err());
    select(&mut s, &[c1]);
    assert!(s.execute("ckrad", &json!({ "radius": 0.0 })).is_err());
    assert!(s.execute("ckrad", &json!({})).is_err());
}

// ---- CKLWIDTH ----

#[test]
fn cklwidth_sets_polyline_width_and_lineweight() {
    let mut s = Session::new();
    let pl = add_lwpoly(&mut s, &[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)], false);
    let l = add_line(&mut s, (0.0, 20.0), (10.0, 20.0));
    select(&mut s, &[pl, l]);
    let r = run(&mut s, "cklwidth", json!({ "width": 0.5, "lineweight": 0.3 }));
    assert_eq!(r["polylines"], 1);
    assert_eq!(r["lineweights"], 2);
    {
        let d = s.doc().unwrap();
        match &d.entity(pl).unwrap().kind {
            EntityKind::LwPolyline(p) => {
                assert_eq!(p.const_width, 0.5);
                assert!(p.vertices.iter().all(|v| v.start_width == 0.0 && v.end_width == 0.0));
            }
            _ => panic!("polyline expected"),
        }
        assert_eq!(d.entity(pl).unwrap().common.lineweight, cadcraft_doc::Lineweight::Mm100(30));
        assert_eq!(d.entity(l).unwrap().common.lineweight, cadcraft_doc::Lineweight::Mm100(30));
    }
    // A named lineweight.
    let r = run(&mut s, "cklwidth", json!({ "lineweight": "bylayer" }));
    assert_eq!(r["lineweights"], 2);
    assert_eq!(s.doc().unwrap().entity(l).unwrap().common.lineweight, cadcraft_doc::Lineweight::ByLayer);
    // Width only works on polylines; with none selected it is an error.
    select(&mut s, &[l]);
    assert!(s.execute("cklwidth", &json!({ "width": 1.0 })).is_err());
    // Nothing asked: refused.
    assert!(s.execute("cklwidth", &json!({})).is_err());
    assert!(s.execute("cklwidth", &json!({ "lineweight": 5.0 })).is_err());
    // Undo restores the polyline width.
    select(&mut s, &[pl]);
    run(&mut s, "cklwidth", json!({ "width": 2.0 }));
    s.undo().unwrap();
    match &s.doc().unwrap().entity(pl).unwrap().kind {
        EntityKind::LwPolyline(p) => assert_eq!(p.const_width, 0.5),
        _ => panic!("polyline expected"),
    }
}

// ---- CKJOIN ----

#[test]
fn ckjoin_joins_lines_into_one_closed_polyline_and_flips_directions() {
    let mut s = Session::new();
    let a = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    let b = add_line(&mut s, (10.0, 10.0), (10.0, 0.0)); // drawn backwards
    let c = add_line(&mut s, (10.0, 10.0), (0.0, 10.0));
    let d = add_line(&mut s, (0.0, 10.0), (0.0, 0.0));
    select(&mut s, &[a, b, c, d]);
    let r = run(&mut s, "ckjoin", json!({}));
    assert_eq!(r["joined"], 4);
    assert_eq!(r["chains"], 1);
    assert_eq!(r["closed"], 1);
    {
        let doc = s.doc().unwrap();
        assert!(doc.entity(b).is_none() && doc.entity(c).is_none() && doc.entity(d).is_none(), "the merged lines are gone");
        match &doc.entity(a).unwrap().kind {
            EntityKind::LwPolyline(p) => {
                assert!(p.closed, "the loop closes");
                assert_eq!(p.vertices.len(), 4);
                let want = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
                for (i, (x, y)) in want.iter().enumerate() {
                    assert!(p.vertices[i].p.near(v2(*x, *y), 1e-9), "vertex {i}: {:?}", p.vertices[i].p);
                }
                assert!(p.vertices.iter().all(|v| v.bulge == 0.0));
            }
            other => panic!("polyline expected, got {}", other.type_name()),
        }
    }
    s.undo().unwrap();
    {
        let doc = s.doc().unwrap();
        assert!(matches!(doc.entity(a).unwrap().kind, EntityKind::Line(_)), "undo brings the lines back");
        assert!(doc.entity(b).is_some() && doc.entity(c).is_some() && doc.entity(d).is_some());
    }
}

#[test]
fn ckjoin_chains_open_lines_and_respects_the_tolerance() {
    let mut s = Session::new();
    let l1 = add_line(&mut s, (0.0, 0.0), (5.0, 0.0));
    let l2 = add_line(&mut s, (5.0, 5.0), (5.0, 0.0)); // backwards, meeting at (5,0)
    let l3 = add_line(&mut s, (5.0, 5.0), (10.0, 5.0));
    select(&mut s, &[l1, l2, l3]);
    let r = run(&mut s, "ckjoin", json!({}));
    assert_eq!(r["joined"], 3);
    assert_eq!(r["chains"], 1);
    assert_eq!(r["closed"], 0);
    match &s.doc().unwrap().entity(l1).unwrap().kind {
        EntityKind::LwPolyline(p) => {
            assert!(!p.closed);
            assert_eq!(p.vertices.len(), 4);
            for (i, (x, y)) in [(0.0, 0.0), (5.0, 0.0), (5.0, 5.0), (10.0, 5.0)].iter().enumerate() {
                assert!(p.vertices[i].p.near(v2(*x, *y), 1e-9), "vertex {i}: {:?}", p.vertices[i].p);
            }
        }
        other => panic!("polyline expected, got {}", other.type_name()),
    }

    // A 0.05 gap is too wide at the default 0.001 tolerance, and joins at 0.1.
    let mut s = Session::new();
    let g1 = add_line(&mut s, (0.0, 0.0), (5.0, 0.0));
    let g2 = add_line(&mut s, (5.05, 0.0), (10.0, 0.0));
    select(&mut s, &[g1, g2]);
    let r = run(&mut s, "ckjoin", json!({}));
    assert_eq!(r["chains"], 0);
    assert!(r["message"].as_str().unwrap().contains("찾지 못했"));
    assert!(matches!(s.doc().unwrap().entity(g1).unwrap().kind, EntityKind::Line(_)));
    let r = run(&mut s, "ckjoin", json!({ "tolerance": 0.1 }));
    assert_eq!(r["chains"], 1);
    assert_eq!(r["joined"], 2);
    match &s.doc().unwrap().entity(g1).unwrap().kind {
        EntityKind::LwPolyline(p) => {
            assert_eq!(p.vertices.len(), 3);
            assert!(p.vertices[2].p.near(v2(10.0, 0.0), 1e-9));
        }
        other => panic!("polyline expected, got {}", other.type_name()),
    }
    // One object alone is not merged.
    let mut s = Session::new();
    let solo = add_line(&mut s, (0.0, 0.0), (5.0, 0.0));
    select(&mut s, &[solo]);
    assert!(s.execute("ckjoin", &json!({})).is_err());
}

// ---- CKSLOPE ----

#[test]
fn ckslope_draws_a_line_from_ratio_length_and_direction() {
    let mut s = Session::new();
    let r = run(&mut s, "ckslope", json!({ "base": [1.0, 1.0], "ratio": "1:1.5", "length": 10.0, "dir": "ur" }));
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => {
            assert!(l.a.xy().near(v2(1.0, 1.0), 1e-9));
            assert!(l.b.xy().near(v2(11.0, 16.0), 1e-9), "{:?}", l.b);
        }
        other => panic!("line expected, got {}", other.type_name()),
    }
    assert!((r["length"].as_f64().unwrap() - 325f64.sqrt()).abs() < 1e-9);
    assert!((r["angle"].as_f64().unwrap() - 56.309_932_4).abs() < 1e-4, "angle {}", r["angle"]);
    // Default base (0,0), down-left, another ratio.
    let r = run(&mut s, "ckslope", json!({ "ratio": "2:1", "length": 4.0, "dir": "ll" }));
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => {
            assert!(l.a.xy().near(v2(0.0, 0.0), 1e-9));
            assert!(l.b.xy().near(v2(-4.0, -2.0), 1e-9), "{:?}", l.b);
        }
        other => panic!("line expected, got {}", other.type_name()),
    }
    // Up-left with slope 1:0 is horizontal.
    let r = run(&mut s, "ckslope", json!({ "base": [0.0, 5.0], "ratio": "1:0", "length": 6.0, "dir": "ul" }));
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => assert!(l.b.xy().near(v2(-6.0, 5.0), 1e-9)),
        other => panic!("line expected, got {}", other.type_name()),
    }
    // Bad ratio, missing length, unknown direction.
    assert!(s.execute("ckslope", &json!({ "ratio": "x:1", "length": 10.0 })).is_err());
    assert!(s.execute("ckslope", &json!({ "ratio": "1:1" })).is_err());
    assert!(s.execute("ckslope", &json!({ "ratio": "1:1", "length": 10.0, "dir": "sideways" })).is_err());
    // Undo removes the drawn line.
    let n = s.doc().unwrap().model.len();
    run(&mut s, "ckslope", json!({ "ratio": "1:1", "length": 5.0 }));
    assert_eq!(s.doc().unwrap().model.len(), n + 1);
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), n);
}

// ---- CKBBOX ----

#[test]
fn ckbbox_draws_one_rectangle_with_optional_margin() {
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    let c = add_circle(&mut s, (20.0, 5.0), 2.0);
    select(&mut s, &[l, c]);
    let r = run(&mut s, "ckbbox", json!({}));
    assert!((r["width"].as_f64().unwrap() - 22.0).abs() < 1e-9);
    assert!((r["height"].as_f64().unwrap() - 7.0).abs() < 1e-9);
    assert!(r["message"].as_str().unwrap().contains("가로 22"));
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::LwPolyline(p) => {
            assert!(p.closed);
            assert_eq!(p.vertices.len(), 4);
            assert!(p.vertices[0].p.near(v2(0.0, 0.0), 1e-9));
            assert!(p.vertices[2].p.near(v2(22.0, 7.0), 1e-9));
        }
        other => panic!("polyline expected, got {}", other.type_name()),
    }
    // Margin grows the box on every side.
    let r = run(&mut s, "ckbbox", json!({ "margin": 1.0 }));
    assert!((r["width"].as_f64().unwrap() - 24.0).abs() < 1e-9);
    assert!((r["height"].as_f64().unwrap() - 9.0).abs() < 1e-9);
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::LwPolyline(p) => {
            assert!(p.vertices[0].p.near(v2(-1.0, -1.0), 1e-9));
            assert!(p.vertices[2].p.near(v2(23.0, 8.0), 1e-9));
        }
        other => panic!("polyline expected, got {}", other.type_name()),
    }
    // Nothing selected: refused; a negative margin: refused.
    select(&mut s, &[]);
    assert!(s.execute("ckbbox", &json!({})).is_err());
    select(&mut s, &[l]);
    assert!(s.execute("ckbbox", &json!({ "margin": -1.0 })).is_err());
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 2, "both boxes are undoable");
}

// ---- CKDOFFSET ----

#[test]
fn ckdoffset_copies_lines_circles_and_polylines_to_both_sides() {
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    select(&mut s, &[l]);
    let r = run(&mut s, "ckdoffset", json!({ "distance": 2.0 }));
    assert_eq!(r["copies"], 2);
    let hs: Vec<Handle> = r["handles"].as_array().unwrap().iter().map(|v| Handle::parse_hex(v.as_str().unwrap()).unwrap()).collect();
    let ys: Vec<f64> = hs
        .iter()
        .map(|h| match &s.doc().unwrap().entity(*h).unwrap().kind {
            EntityKind::Line(l) => {
                assert!(l.a.xy().near(v2(0.0, l.a.y), 1e-9) && l.b.xy().near(v2(10.0, l.b.y), 1e-9));
                l.a.y
            }
            other => panic!("line expected, got {}", other.type_name()),
        })
        .collect();
    assert!(ys.iter().any(|y| (*y - 2.0).abs() < 1e-9) && ys.iter().any(|y| (*y + 2.0).abs() < 1e-9), "{ys:?}");
    assert!(s.doc().unwrap().entity(l).is_some(), "the original stays");
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1);

    // A circle gets a bigger and a smaller copy.
    let mut s = Session::new();
    let c = add_circle(&mut s, (0.0, 0.0), 5.0);
    select(&mut s, &[c]);
    let r = run(&mut s, "ckdoffset", json!({ "distance": 2.0 }));
    assert_eq!(r["copies"], 2);
    let mut radii: Vec<f64> = r["handles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| match &s.doc().unwrap().entity(Handle::parse_hex(v.as_str().unwrap()).unwrap()).unwrap().kind {
            EntityKind::Circle(c) => c.radius,
            _ => panic!("circle expected"),
        })
        .collect();
    radii.sort_by(|a, b| a.total_cmp(b));
    assert!(close(radii[0], 3.0, 1e-9) && close(radii[1], 7.0, 1e-9), "{radii:?}");

    // A closed square offsets outward (14 × 14) and inward (6 × 6).
    let mut s = Session::new();
    let sq = add_lwpoly(&mut s, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true);
    select(&mut s, &[sq]);
    let r = run(&mut s, "ckdoffset", json!({ "distance": 2.0 }));
    assert_eq!(r["copies"], 2);
    let mut widths: Vec<f64> = r["handles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let h = Handle::parse_hex(v.as_str().unwrap()).unwrap();
            match &s.doc().unwrap().entity(h).unwrap().kind {
                EntityKind::LwPolyline(p) => {
                    assert!(p.closed);
                    let xs: Vec<f64> = p.vertices.iter().map(|v| v.p.x).collect();
                    xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min)
                }
                other => panic!("polyline expected, got {}", other.type_name()),
            }
        })
        .collect();
    widths.sort_by(|a, b| a.total_cmp(b));
    assert!(close(widths[0], 6.0, 1e-9) && close(widths[1], 14.0, 1e-9), "{widths:?}");

    // `delete: true` erases the source.
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    select(&mut s, &[l]);
    let r = run(&mut s, "ckdoffset", json!({ "distance": 1.0, "delete": true }));
    assert_eq!(r["copies"], 2);
    assert!(s.doc().unwrap().entity(l).is_none());
    s.undo().unwrap();
    assert!(s.doc().unwrap().entity(l).is_some(), "undo brings the source back");

    // Text cannot be offset.
    let mut s = Session::new();
    let t = text(&mut s, [0.0, 0.0], "A");
    select(&mut s, &[t]);
    assert!(s.execute("ckdoffset", &json!({ "distance": 1.0 })).is_err());
    assert!(s.execute("ckdoffset", &json!({ "distance": -1.0 })).is_err());
}

// ---- CKCHAIN ----

#[test]
fn ckchain_selects_every_object_connected_to_the_selection() {
    let mut s = Session::new();
    let l1 = add_line(&mut s, (0.0, 0.0), (5.0, 0.0));
    let l2 = add_line(&mut s, (5.0, 0.0), (10.0, 0.0));
    let l3 = add_line(&mut s, (10.0, 0.0), (10.0, 5.0));
    let far = add_line(&mut s, (50.0, 50.0), (60.0, 50.0));
    select(&mut s, &[l1]);
    let r = run(&mut s, "ckchain", json!({}));
    assert_eq!(r["selected"], 3);
    assert_eq!(r["added"], 2);
    let sel = s.selection();
    assert!(sel.contains(&l1) && sel.contains(&l2) && sel.contains(&l3));
    assert!(!sel.contains(&far));
    // A line 0.3 away joins the chain at tolerance 0.5, not at 0.001.
    let near = add_line(&mut s, (10.3, 5.0), (20.0, 5.0));
    let r = run(&mut s, "ckchain", json!({}));
    assert_eq!(r["added"], 0, "0.3 is outside the default tolerance");
    let r = run(&mut s, "ckchain", json!({ "tolerance": 0.5 }));
    assert_eq!(r["selected"], 4);
    assert!(s.selection().contains(&near));
    // A closed polyline connects at its corners too.
    let sq = add_lwpoly(&mut s, &[(20.0, 5.0), (25.0, 5.0), (25.0, 10.0), (20.0, 10.0)], true);
    let r = run(&mut s, "ckchain", json!({ "handles": [near.hex()] }));
    assert_eq!(r["selected"], 2);
    assert!(s.selection().contains(&sq));
    // Nothing selected, or a text: refused.
    select(&mut s, &[]);
    assert!(s.execute("ckchain", &json!({})).is_err());
    let t = text(&mut s, [0.0, 30.0], "X");
    select(&mut s, &[t]);
    assert!(s.execute("ckchain", &json!({})).is_err());
}

// ---- CKPBRK ----

#[test]
fn ckpbrk_splits_crossing_lines_and_polylines_at_every_intersection() {
    // Two crossing lines: each splits in two.
    let mut s = Session::new();
    let h = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    let v = add_line(&mut s, (5.0, -5.0), (5.0, 5.0));
    select(&mut s, &[h, v]);
    let r = run(&mut s, "ckpbrk", json!({}));
    assert_eq!(r["split"], 2);
    assert_eq!(r["pieces"], 4);
    {
        let d = s.doc().unwrap();
        match &d.entity(h).unwrap().kind {
            EntityKind::Line(l) => {
                assert!(l.a.xy().near(v2(0.0, 0.0), 1e-9) && l.b.xy().near(v2(5.0, 0.0), 1e-9), "first piece keeps the handle: {:?}", l.b);
            }
            other => panic!("line expected, got {}", other.type_name()),
        }
        match &d.entity(v).unwrap().kind {
            EntityKind::Line(l) => assert!(l.a.xy().near(v2(5.0, -5.0), 1e-9) && l.b.xy().near(v2(5.0, 0.0), 1e-9)),
            other => panic!("line expected, got {}", other.type_name()),
        }
        // Every piece is a line, and they add up to the two original lengths.
        let mut total = 0.0;
        for hh in r["handles"].as_array().unwrap() {
            let hh = Handle::parse_hex(hh.as_str().unwrap()).unwrap();
            match &d.entity(hh).unwrap().kind {
                EntityKind::Line(l) => total += l.a.xy().dist(l.b.xy()),
                other => panic!("line expected, got {}", other.type_name()),
            }
        }
        assert!((total - 20.0).abs() < 1e-9, "total length {total}");
    }
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 2);
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => assert!(l.b.xy().near(v2(10.0, 0.0), 1e-9), "undo restores the whole line"),
        _ => panic!("line expected"),
    }

    // A T junction splits only the line that the other ends on.
    let mut s = Session::new();
    let h = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    let v = add_line(&mut s, (5.0, 0.0), (5.0, 5.0));
    select(&mut s, &[h, v]);
    let r = run(&mut s, "ckpbrk", json!({}));
    assert_eq!(r["split"], 1);
    assert_eq!(r["pieces"], 2);
    assert!(matches!(&s.doc().unwrap().entity(v).unwrap().kind, EntityKind::Line(l) if l.b.y == 5.0), "the ending line is untouched");

    // A polyline is cut along its segments: the L shape splits at (5,0) on its first segment.
    let mut s = Session::new();
    let pl = add_lwpoly(&mut s, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], false);
    let v = add_line(&mut s, (5.0, -5.0), (5.0, 5.0));
    select(&mut s, &[pl, v]);
    let r = run(&mut s, "ckpbrk", json!({}));
    assert_eq!(r["split"], 2);
    assert_eq!(r["pieces"], 4);
    {
        let d = s.doc().unwrap();
        match &d.entity(pl).unwrap().kind {
            EntityKind::LwPolyline(p) => {
                assert!(!p.closed);
                assert_eq!(p.vertices.len(), 2, "first piece is (0,0)-(5,0)");
                assert!(p.vertices[0].p.near(v2(0.0, 0.0), 1e-9));
                assert!(p.vertices[1].p.near(v2(5.0, 0.0), 1e-9));
            }
            other => panic!("polyline expected, got {}", other.type_name()),
        }
    }
    let polys: Vec<usize> = r["handles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|hh| {
            let hh = Handle::parse_hex(hh.as_str().unwrap()).unwrap();
            match &s.doc().unwrap().entity(hh).unwrap().kind {
                EntityKind::LwPolyline(p) => Some(p.vertices.len()),
                _ => None,
            }
        })
        .collect();
    assert_eq!(polys.len(), 2, "two polyline pieces");
    assert!(polys.contains(&2) && polys.contains(&3), "{polys:?}");

    // Parallel lines cross nowhere: nothing changes.
    let mut s = Session::new();
    let a = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    let b = add_line(&mut s, (0.0, 5.0), (10.0, 5.0));
    select(&mut s, &[a, b]);
    let r = run(&mut s, "ckpbrk", json!({}));
    assert_eq!(r["split"], 0);
    assert_eq!(r["pieces"], 0);
    assert!(r["message"].as_str().unwrap().contains("교차하는 점이 없어"));
    // One object alone: refused.
    select(&mut s, &[a]);
    assert!(s.execute("ckpbrk", &json!({})).is_err());
}

// ---- CKMIDLEN ----

#[test]
fn ckmidlen_writes_the_length_as_turned_text_at_each_midpoint() {
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    select(&mut s, &[l]);
    let r = run(&mut s, "ckmidlen", json!({}));
    assert_eq!(r["texts"], 1);
    let h = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    let d = s.doc().unwrap();
    match &d.entity(h).unwrap().kind {
        EntityKind::Text(t) => {
            assert_eq!(t.value, "10");
            assert_eq!(t.height, 2.5);
            assert_eq!(t.rotation, 0.0);
            assert!(t.justify_point().near(v2(5.0, 0.0), 1e-9), "{:?}", t.justify_point());
        }
        other => panic!("text expected, got {}", other.type_name()),
    }
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1);

    // A polyline gets one text per segment, turned to each segment.
    let mut s = Session::new();
    let pl = add_lwpoly(&mut s, &[(0.0, 0.0), (3.0, 0.0), (3.0, 4.0)], false);
    select(&mut s, &[pl]);
    let r = run(&mut s, "ckmidlen", json!({ "height": 5.0, "decimals": 1 }));
    assert_eq!(r["texts"], 2);
    let hs: Vec<Handle> = r["handles"].as_array().unwrap().iter().map(|v| Handle::parse_hex(v.as_str().unwrap()).unwrap()).collect();
    let texts = texts_of(&s, &hs);
    assert_eq!(texts.len(), 2);
    assert!(texts.iter().any(|(v, x, y, rot)| v == "3" && close(*x, 1.5, 1e-9) && close(*y, 0.0, 1e-9) && close(*rot, 0.0, 1e-9)), "{texts:?}");
    assert!(
        texts.iter().any(|(v, x, y, rot)| v == "4" && close(*x, 3.0, 1e-9) && close(*y, 2.0, 1e-9) && close(*rot, std::f64::consts::FRAC_PI_2, 1e-9)),
        "{texts:?}"
    );
    // All texts take the height given.
    assert!(s.doc().unwrap().entity(hs[0]).unwrap().kind.clone().type_name() == "Text");
    match &s.doc().unwrap().entity(hs[0]).unwrap().kind {
        EntityKind::Text(t) => assert_eq!(t.height, 5.0),
        _ => panic!("text expected"),
    }

    // A line drawn right to left still gets readable (0°) text, rounded to the decimals asked.
    let mut s = Session::new();
    let back = add_line(&mut s, (10.0, 0.0), (0.0, 0.0));
    select(&mut s, &[back]);
    let r = run(&mut s, "ckmidlen", json!({}));
    let h = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => assert_eq!(t.rotation, 0.0, "upside-down text is turned right way up"),
        _ => panic!("text expected"),
    }
    let mut s = Session::new();
    let diag = add_line(&mut s, (0.0, 0.0), (10.0, 10.0));
    select(&mut s, &[diag]);
    let r = run(&mut s, "ckmidlen", json!({ "decimals": 1 }));
    let h = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => {
            assert_eq!(t.value, "14.1");
            assert!(close(t.rotation, std::f64::consts::FRAC_PI_4, 1e-9));
        }
        _ => panic!("text expected"),
    }
    // A circle has no segment to label.
    let mut s = Session::new();
    let c = add_circle(&mut s, (0.0, 0.0), 5.0);
    select(&mut s, &[c]);
    assert!(s.execute("ckmidlen", &json!({})).is_err());
}

// ---- CKXY ----

#[test]
fn ckxy_labels_points_circle_centres_and_a_given_coordinate() {
    let mut s = Session::new();
    let p = s.add_entity(EntityKind::Point(cadcraft_doc::Point { p: Vec3::new(1.5, 2.25, 0.0), angle: 0.0 })).unwrap();
    let c = add_circle(&mut s, (10.0, 20.0), 2.0);
    let l = add_line(&mut s, (0.0, 0.0), (1.0, 0.0));
    select(&mut s, &[p, c, l]);
    let r = run(&mut s, "ckxy", json!({}));
    assert_eq!(r["labels"], 2);
    let hs: Vec<Handle> = r["handles"].as_array().unwrap().iter().map(|v| Handle::parse_hex(v.as_str().unwrap()).unwrap()).collect();
    let texts = texts_of(&s, &hs);
    assert!(texts.iter().any(|(v, ..)| v == "X=1.5, Y=2.25"), "{texts:?}");
    assert!(texts.iter().any(|(v, ..)| v == "X=10, Y=20"), "{texts:?}");
    // The circle's label sits beside the circle, not on its centre.
    assert!(texts.iter().any(|(v, x, y, _)| v == "X=10, Y=20" && *x > 10.0 && close(*y, 21.25, 1e-9)), "{texts:?}");
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 3);

    // An explicit coordinate, with its own decimals and height.
    select(&mut s, &[]);
    let r = run(&mut s, "ckxy", json!({ "at": [7.4, 8.6], "decimals": 0, "height": 3.0 }));
    assert_eq!(r["labels"], 1);
    let h = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => {
            assert_eq!(t.value, "X=7, Y=9");
            assert_eq!(t.height, 3.0);
        }
        other => panic!("text expected, got {}", other.type_name()),
    }
    // Neither a point nor a coordinate: refused.
    let t = text(&mut s, [0.0, 0.0], "X");
    select(&mut s, &[t]);
    assert!(s.execute("ckxy", &json!({})).is_err());
}

// ---- CKHOLETABLE ----

#[test]
fn ckholetable_numbers_sorted_circles_draws_the_table_and_returns_csv() {
    let mut s = Session::new();
    let c1 = add_circle(&mut s, (20.0, 5.0), 2.0); // Ø4
    let c2 = add_circle(&mut s, (10.0, 5.0), 1.5); // Ø3
    let c3 = add_circle(&mut s, (10.0, 15.0), 1.0); // Ø2
    select(&mut s, &[c1, c2, c3]);
    let r = run(&mut s, "ckholetable", json!({}));
    assert_eq!(r["count"], 3);
    // Sorted X then Y: (10,5) H1, (10,15) H2, (20,5) H3.
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows[0]["label"], "H1");
    assert!(close(rows[0]["x"].as_f64().unwrap(), 10.0, 1e-9) && close(rows[0]["y"].as_f64().unwrap(), 5.0, 1e-9));
    assert!(close(rows[0]["diameter"].as_f64().unwrap(), 3.0, 1e-9));
    assert_eq!(rows[1]["label"], "H2");
    assert!(close(rows[1]["y"].as_f64().unwrap(), 15.0, 1e-9));
    assert_eq!(rows[2]["label"], "H3");
    assert!(close(rows[2]["x"].as_f64().unwrap(), 20.0, 1e-9) && close(rows[2]["diameter"].as_f64().unwrap(), 4.0, 1e-9));
    assert_eq!(r["csv"].as_str().unwrap(), "번호,지름,X,Y\nH1,3,10,5\nH2,2,10,15\nH3,4,20,5");
    // Drawn: 4 rows × 4 texts = 16 texts, 5 horizontal + 5 vertical lines.
    assert_eq!(r["drawn"], true);
    let hs: Vec<Handle> = r["handles"].as_array().unwrap().iter().map(|v| Handle::parse_hex(v.as_str().unwrap()).unwrap()).collect();
    let d = s.doc().unwrap();
    let mut n_text = 0usize;
    let mut n_line = 0usize;
    let mut values: Vec<String> = Vec::new();
    for h in &hs {
        match &d.entity(*h).unwrap().kind {
            EntityKind::Text(t) => {
                n_text += 1;
                values.push(t.value.clone());
            }
            EntityKind::Line(_) => n_line += 1,
            other => panic!("unexpected {}", other.type_name()),
        }
    }
    assert_eq!(n_text, 16, "header + 3 rows of 4 cells");
    assert_eq!(n_line, 10, "grid 4 columns x 4 rows");
    for want in ["번호", "지름", "H1", "Ø3", "H3", "Ø4", "15"] {
        assert!(values.iter().any(|v| v == want), "table has {want}: {values:?}");
    }
    // Undo removes the whole table (and clears the selection).
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 3, "the drawn table is undoable");

    // Sort Y then X, no drawing: (10,5) H1, (20,5) H2, (10,15) H3.
    select(&mut s, &[c1, c2, c3]);
    let r = run(&mut s, "ckholetable", json!({ "sort": "yx", "draw": false, "prefix": "P" }));
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows[0]["label"], "P1");
    assert_eq!(rows[1]["label"], "P2");
    assert!(close(rows[1]["x"].as_f64().unwrap(), 20.0, 1e-9));
    assert_eq!(rows[2]["label"], "P3");
    assert!(close(rows[2]["y"].as_f64().unwrap(), 15.0, 1e-9));
    assert_eq!(r["drawn"], false);
    assert!(r["handles"].as_array().unwrap().is_empty());
    assert!(r["csv"].as_str().unwrap().starts_with("번호,지름,X,Y\nP1,"));
    // The decimals setting rounds the diameter and the coordinates in the CSV.
    let mut s2 = Session::new();
    let f = s2.add_entity(EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::new(10.25, 5.5, 0.0), radius: 1.125 })).unwrap();
    select(&mut s2, &[f]);
    let r = run(&mut s2, "ckholetable", json!({ "draw": false, "decimals": 1 }));
    assert_eq!(r["csv"].as_str().unwrap(), "번호,지름,X,Y\nH1,2.3,10.3,5.5");

    // No circle selected, or an unknown sort: refused.
    let l = add_line(&mut s, (0.0, 50.0), (5.0, 50.0));
    select(&mut s, &[l]);
    assert!(s.execute("ckholetable", &json!({})).is_err());
    select(&mut s, &[c1]);
    assert!(s.execute("ckholetable", &json!({ "sort": "zigzag" })).is_err());
}

// ---- CKSHADOW ----

#[test]
fn ckshadow_draws_a_shifted_copy_behind_a_closed_polyline() {
    let mut s = Session::new();
    let sq = add_lwpoly(&mut s, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true);
    select(&mut s, &[sq]);
    let r = run(&mut s, "ckshadow", json!({}));
    assert_eq!(r["shadows"], 1);
    let sh = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    {
        let d = s.doc().unwrap();
        match &d.entity(sh).unwrap().kind {
            EntityKind::LwPolyline(p) => {
                assert!(p.closed);
                assert_eq!(p.vertices.len(), 4);
                for (i, (x, y)) in [(2.0, -2.0), (12.0, -2.0), (12.0, 8.0), (2.0, 8.0)].iter().enumerate() {
                    assert!(p.vertices[i].p.near(v2(*x, *y), 1e-9), "vertex {i}: {:?}", p.vertices[i].p);
                }
            }
            other => panic!("polyline expected, got {}", other.type_name()),
        }
        // Behind the shape: at the back of the draw order.
        let space = s.space();
        let first = d.space(&space).unwrap().iter().next().unwrap().handle;
        assert_eq!(first, sh, "the shadow is drawn behind");
    }
    // Explicit dx, dy.
    let r = run(&mut s, "ckshadow", json!({ "dx": 5.0, "dy": 3.0 }));
    let sh2 = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(sh2).unwrap().kind {
        EntityKind::LwPolyline(p) => assert!(p.vertices[0].p.near(v2(5.0, 3.0), 1e-9)),
        other => panic!("polyline expected, got {}", other.type_name()),
    }
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1, "shadows are undoable");

    // An open polyline or a line has no closed shape to shadow.
    let open = add_lwpoly(&mut s, &[(0.0, 20.0), (10.0, 20.0), (10.0, 30.0)], false);
    select(&mut s, &[open]);
    assert!(s.execute("ckshadow", &json!({})).is_err());
    let l = add_line(&mut s, (0.0, 40.0), (10.0, 40.0));
    select(&mut s, &[l]);
    assert!(s.execute("ckshadow", &json!({})).is_err());
    select(&mut s, &[sq]);
    assert!(s.execute("ckshadow", &json!({ "dx": 0.0, "dy": 0.0 })).is_err());
}

// ---- CKARCLEN ----

#[test]
fn ckarclen_measures_an_arc_and_copies_evenly_along_it() {
    let mut s = Session::new();
    let a = add_arc(&mut s, (0.0, 0.0), 10.0, 0.0, 90.0);
    select(&mut s, &[a]);
    let r = run(&mut s, "ckarclen", json!({}));
    assert_eq!(r["arcs"].as_array().unwrap().len(), 1);
    assert!(close(r["length"].as_f64().unwrap(), 10.0 * std::f64::consts::FRAC_PI_2, 1e-9));
    assert!(close(r["angle"].as_f64().unwrap(), 90.0, 1e-9));
    assert!(close(r["radius"].as_f64().unwrap(), 10.0, 1e-9));
    assert!(close(r["chord"].as_f64().unwrap(), 200f64.sqrt(), 1e-9));
    assert_eq!(r["copies"], 0, "measuring alone copies nothing");
    // 3 copies: the arc copied along itself at 22.5°, 45° and 67.5°.
    let r = run(&mut s, "ckarclen", json!({ "count": 3 }));
    assert_eq!(r["copies"], 3);
    assert_eq!(r["handles"].as_array().unwrap().len(), 3);
    assert!(r["message"].as_str().unwrap().contains("복사 3개"), "{}", r["message"]);
    assert_eq!(s.doc().unwrap().model.len(), 4);
    // A spacing of 5 along a radius-10 arc is 0.5 rad: floor(1.5708 / 0.5) = 3 copies.
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1);
    select(&mut s, &[a]);
    let r = run(&mut s, "ckarclen", json!({ "spacing": 5.0 }));
    assert_eq!(r["copies"], 3);
    s.undo().unwrap();

    // Objects are copied along the arc: the line at the arc's start turns by 45° for one copy.
    let mut s = Session::new();
    let arc = add_arc(&mut s, (0.0, 0.0), 10.0, 0.0, 90.0);
    let l = add_line(&mut s, (10.0, 0.0), (15.0, 0.0));
    select(&mut s, &[arc, l]);
    let r = run(&mut s, "ckarclen", json!({ "count": 1 }));
    assert_eq!(r["copies"], 1);
    match &s.doc().unwrap().entity(l).unwrap().kind {
        EntityKind::Line(l) => assert!(l.a.xy().near(v2(10.0, 0.0), 1e-9), "the original stays put"),
        _ => panic!("line expected"),
    }
    let created = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    match &s.doc().unwrap().entity(created).unwrap().kind {
        EntityKind::Line(l) => {
            let c = std::f64::consts::FRAC_PI_4.cos();
            let sn = std::f64::consts::FRAC_PI_4.sin();
            assert!(l.a.xy().near(v2(10.0 * c, 10.0 * sn), 1e-9), "{:?}", l.a);
            assert!(l.b.xy().near(v2(15.0 * c, 15.0 * sn), 1e-9), "{:?}", l.b);
        }
        other => panic!("line expected, got {}", other.type_name()),
    }
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 2, "the copies are undoable");

    // No arc selected, bad count, bad spacing: refused.
    let mut s = Session::new();
    let l = add_line(&mut s, (0.0, 0.0), (10.0, 0.0));
    select(&mut s, &[l]);
    assert!(s.execute("ckarclen", &json!({})).is_err());
    let arc = add_arc(&mut s, (0.0, 0.0), 10.0, 0.0, 90.0);
    select(&mut s, &[arc]);
    assert!(s.execute("ckarclen", &json!({ "count": 5000 })).is_err());
    assert!(s.execute("ckarclen", &json!({ "spacing": -1.0 })).is_err());
}

// =============================================================================================
// Stage 3 (`도면` + `필터·레이어`) — v5.22
// =============================================================================================

fn block_of(s: &mut Session, name: &str, handles: &[Handle]) {
    let hs: Vec<String> = handles.iter().map(|h| h.hex()).collect();
    run(s, "block", json!({ "name": name, "base": [0, 0], "handles": hs, "keep": "delete" }));
}

fn insert_at(s: &mut Session, name: &str, at: [f64; 2], extra: serde_json::Value) -> Handle {
    let mut p = json!({ "name": name, "at": at });
    if let Some(o) = extra.as_object() {
        for (k, v) in o {
            p[k] = v.clone();
        }
    }
    let r = run(s, "insert", p);
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

fn rect_frame(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> Handle {
    let r = run(s, "rectang", json!({ "p1": a, "p2": b }));
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

#[test]
fn stage3_catalog_lists_drawing_and_filter_tools() {
    let ids: Vec<&str> = ACTIONS.iter().map(|a| a.id).collect();
    for id in [
        "ckblkcount",
        "ckburst",
        "cksameblk",
        "ckblkrep",
        "cktblcsv",
        "ckdwgno",
        "ckrevdiff",
        "cksplit",
        "cklaymerge",
        "cklaycheck",
        "ckdeeppurge",
        "ckbg",
    ] {
        assert!(ids.contains(&id), "{id} missing from the catalogue");
    }
    let drawing: Vec<&str> = ACTIONS.iter().filter(|a| a.tab == Tab::Drawing).map(|a| a.id).collect();
    for id in ["ckblkcount", "ckburst", "cksameblk", "ckblkrep", "cktblcsv", "ckdwgno", "ckrevdiff", "cksplit"] {
        assert!(drawing.contains(&id), "{id} on the 도면 tab");
    }
    let filter: Vec<&str> = ACTIONS.iter().filter(|a| a.tab == Tab::Filter).map(|a| a.id).collect();
    for id in ["cklaymerge", "cklaycheck", "ckdeeppurge", "ckbg"] {
        assert!(filter.contains(&id), "{id} on the 필터·레이어 tab");
    }
    // Every Run action has its engine command; the background toggle is UI-only.
    for a in ACTIONS.iter().filter(|a| a.tab == Tab::Drawing || a.tab == Tab::Filter) {
        match a.invoke {
            Invoke::Ui => assert!(a.command.is_empty()),
            Invoke::Run | Invoke::Start => assert!(find_command(a.command).is_some(), "{}: `{}` not registered", a.id, a.command),
        }
    }
    assert_eq!(action("ckbg").unwrap().invoke, Invoke::Ui);
    assert!(find_command("ckbg").is_none(), "the background toggle is a UI action");
}

#[test]
fn stage3_command_specs_are_registered() {
    for id in
        ["ckblkcount", "ckburst", "cksameblk", "ckblkrep", "cktblcsv", "ckdwgno", "ckrevdiff", "cksplit", "cklaymerge", "cklaycheck", "ckdeeppurge"]
    {
        assert!(find_command(id).is_some(), "{id} not registered");
    }
    let v = run(&mut Session::new(), "cadkorea", json!({}));
    assert_eq!(v["version"], "5.22");
    assert!(v["message"].as_str().unwrap().contains("CADKOREA"));
    let listed = v["actions"].as_array().unwrap().iter().filter_map(|a| a["id"].as_str()).collect::<Vec<_>>();
    for id in ["ckblkcount", "ckbg", "ckdeeppurge"] {
        assert!(listed.contains(&id), "{id} in the JSON catalogue");
    }
}

#[test]
fn ckblkcount_counts_by_block_name_returns_csv_and_places_a_table() {
    let mut s = Session::new();
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "BOLT", &[c]);
    let c2 = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 2 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "NUT", &[c2]);
    insert_at(&mut s, "BOLT", [0.0, 0.0], json!({}));
    insert_at(&mut s, "BOLT", [10.0, 0.0], json!({}));
    insert_at(&mut s, "NUT", [20.0, 0.0], json!({}));
    // A reference on a layer that is turned off is skipped by default.
    run(&mut s, "layer.new", json!({ "name": "HIDDEN" }));
    let h_ref = insert_at(&mut s, "BOLT", [30.0, 0.0], json!({}));
    s.doc_mut().unwrap().modify_entity(h_ref, |e| e.common.layer = "HIDDEN".into()).unwrap();
    run(&mut s, "layer.set", json!({ "name": "HIDDEN", "on": false }));
    let r = run(&mut s, "ckblkcount", json!({}));
    assert_eq!(r["count"], 3);
    assert_eq!(r["kinds"], 2);
    assert_eq!(r["excluded"], 1);
    assert_eq!(r["blocks"][0]["name"], "BOLT");
    assert_eq!(r["blocks"][0]["count"], 2);
    let csv = r["csv"].as_str().unwrap();
    assert_eq!(csv, "블록명,개수\nBOLT,2\nNUT,1\n합계,3");
    // With hidden blocks included all four references count.
    let r = run(&mut s, "ckblkcount", json!({ "excludeHidden": false }));
    assert_eq!(r["count"], 4);
    assert_eq!(r["excluded"], 0);
    // Drawing the count table creates lines and texts, and Undo takes them away in one step.
    let before = s.doc().unwrap().model.len();
    let r = run(&mut s, "ckblkcount", json!({ "placeTable": true, "at": [0, 50] }));
    assert_eq!(r["drawn"], true);
    let created = r["handles"].as_array().unwrap().len();
    assert!(created >= 10, "table lines and texts, got {created}");
    assert_eq!(s.doc().unwrap().model.len(), before + created);
    assert!(r["message"].as_str().unwrap().contains("수량표"));
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.len(), before);
}

#[test]
fn ckburst_explodes_blocks_keeping_attribute_values_as_text() {
    let mut s = Session::new();
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    let a =
        Handle::parse_hex(run(&mut s, "attdef", json!({ "tag": "SPEC", "default": "M10", "at": [0, 2], "height": 2.5 }))["handle"].as_str().unwrap())
            .unwrap();
    block_of(&mut s, "TAGB", &[c, a]);
    let h = insert_at(&mut s, "TAGB", [10.0, 10.0], json!({ "attribs": { "SPEC": "M12x40" } }));
    let r = run(&mut s, "ckburst", json!({ "handles": [h.hex()] }));
    assert_eq!(r["exploded"], 1);
    assert!(s.doc().unwrap().entity(h).is_none(), "the reference is gone");
    let texts: Vec<String> = s
        .doc()
        .unwrap()
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "M12x40"), "attribute value kept as text: {texts:?}");
    assert!(!texts.iter().any(|t| t == "M10"), "the definition's default is not written");
    assert!(!s.doc().unwrap().model.iter().any(|e| matches!(e.kind, EntityKind::AttDef(_))), "no attribute definition left");
    s.undo().unwrap();
    assert!(s.doc().unwrap().entity(h).is_some(), "undo restores the reference");
    // A non-block selection is refused.
    select(&mut s, &[c]);
    assert!(s.execute("ckburst", &json!({})).is_err());
}

#[test]
fn cksameblk_selects_every_reference_of_the_same_block_in_the_current_space() {
    let mut s = Session::new();
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "BOLT", &[c]);
    let c2 = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 2 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "NUT", &[c2]);
    let b1 = insert_at(&mut s, "BOLT", [0.0, 0.0], json!({}));
    let _n = insert_at(&mut s, "NUT", [5.0, 0.0], json!({}));
    let b2 = insert_at(&mut s, "BOLT", [10.0, 0.0], json!({}));
    let b3 = insert_at(&mut s, "BOLT", [15.0, 0.0], json!({}));
    select(&mut s, &[b1]);
    let r = run(&mut s, "cksameblk", json!({}));
    assert_eq!(r["selected"], 3);
    let sel = s.selection();
    assert!(sel.contains(&b1) && sel.contains(&b2) && sel.contains(&b3));
    assert_eq!(sel.len(), 3);
    // Nothing selected: an explanation, not a panic.
    select(&mut s, &[]);
    assert!(s.execute("cksameblk", &json!({})).is_err());
}

#[test]
fn ckblkrep_replaces_references_keeping_position_rotation_and_scale() {
    let mut s = Session::new();
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "OLD", &[c]);
    let c2 = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 2 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "NEW", &[c2]);
    let a = insert_at(&mut s, "OLD", [5.0, 6.0], json!({ "rotation": 30, "scale": 2 }));
    let b = insert_at(&mut s, "OLD", [8.0, 6.0], json!({}));
    let keep = insert_at(&mut s, "NEW", [20.0, 0.0], json!({}));
    // The source block name comes from the selected block reference.
    select(&mut s, &[a]);
    let r = run(&mut s, "ckblkrep", json!({ "to": "NEW" }));
    assert_eq!(r["replaced"], 2);
    for h in [a, b] {
        match &s.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Insert(i) => assert_eq!(i.block, "NEW"),
            _ => panic!("insert expected"),
        }
    }
    match &s.doc().unwrap().entity(a).unwrap().kind {
        EntityKind::Insert(i) => {
            assert_eq!(i.insert.xy(), Vec2::new(5.0, 6.0));
            assert!((i.rotation.to_degrees() - 30.0).abs() < 1e-6);
            assert_eq!(i.scale.x, 2.0);
        }
        _ => unreachable!(),
    }
    assert!(s.doc().unwrap().entity(keep).is_some());
    s.undo().unwrap();
    match &s.doc().unwrap().entity(a).unwrap().kind {
        EntityKind::Insert(i) => assert_eq!(i.block, "OLD"),
        _ => panic!("insert expected"),
    }
    // Unknown target block and the same block are refused.
    assert!(s.execute("ckblkrep", &json!({ "to": "NOPE" })).is_err());
    assert!(s.execute("ckblkrep", &json!({ "from": "OLD", "to": "OLD" })).is_err());
}

#[test]
fn cktblcsv_exports_a_table_and_text_rows() {
    let mut s = Session::new();
    let r = run(&mut s, "table", json!({ "at": [0, 10], "cells": [["품명", "수량"], ["볼트", "10"], ["너트", "20"]] }));
    let t = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    select(&mut s, &[t]);
    let out = run(&mut s, "cktblcsv", json!({}));
    assert_eq!(out["source"], "table");
    assert_eq!(out["rows"], 3);
    assert_eq!(out["cols"], 2);
    assert_eq!(out["csv"], "품명,수량\n볼트,10\n너트,20");
    // Two rows of three texts, the lower row slightly off the line but within the tolerance.
    let _t1 = text(&mut s, [0.0, 20.0], "A");
    let _t2 = text(&mut s, [10.0, 20.2], "B,C");
    let _t3 = text(&mut s, [20.0, 19.9], "세");
    let _t4 = text(&mut s, [0.0, 10.0], "1");
    let _t5 = text(&mut s, [10.0, 10.0], "2");
    let _t6 = text(&mut s, [20.0, 10.0], "3");
    let hs: Vec<Handle> = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Text(_))).map(|e| e.handle).collect();
    select(&mut s, &hs);
    let out = run(&mut s, "cktblcsv", json!({}));
    assert_eq!(out["source"], "text");
    assert_eq!(out["rows"], 2);
    assert_eq!(out["cols"], 3);
    assert_eq!(out["csv"], "A,\"B,C\",세\n1,2,3");
    // Nothing to export: a clear message.
    select(&mut s, &[]);
    assert!(s.execute("cktblcsv", &json!({})).is_err());
}

#[test]
fn ckdwgno_numbers_frames_in_reading_order_and_can_fill_an_attribute() {
    let mut s = Session::new();
    // Two frames on the top row and one below: DWG-001 top-left, 002 top-right, 003 bottom.
    let top_left = rect_frame(&mut s, [0.0, 100.0], [10.0, 90.0]);
    let top_right = rect_frame(&mut s, [20.0, 100.0], [30.0, 90.0]);
    let bottom = rect_frame(&mut s, [0.0, 50.0], [10.0, 40.0]);
    select(&mut s, &[bottom, top_right, top_left]);
    let r = run(&mut s, "ckdwgno", json!({ "prefix": "DWG-", "start": 1, "pad": 3 }));
    assert_eq!(r["numbered"], 3);
    assert_eq!(r["codes"], json!(["DWG-001", "DWG-002", "DWG-003"]));
    assert_eq!(r["created"], 3);
    let mut placed: Vec<(String, Vec2)> = s
        .doc()
        .unwrap()
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some((t.value.clone(), t.justify_point())),
            _ => None,
        })
        .collect();
    placed.sort_by(|a, b| b.1.y.total_cmp(&a.1.y).then_with(|| a.1.x.total_cmp(&b.1.x)));
    assert_eq!(placed[0], ("DWG-001".to_string(), Vec2::new(5.0, 95.0)));
    assert_eq!(placed[1], ("DWG-002".to_string(), Vec2::new(25.0, 95.0)));
    assert_eq!(placed[2], ("DWG-003".to_string(), Vec2::new(5.0, 45.0)));
    s.undo().unwrap();
    assert!(!s.doc().unwrap().model.iter().any(|e| matches!(e.kind, EntityKind::Text(_))));
    // Column order goes down the left column first.
    select(&mut s, &[top_left, top_right, bottom]);
    let r = run(&mut s, "ckdwgno", json!({ "order": "cols", "pad": 2, "prefix": "A" }));
    assert_eq!(r["codes"], json!(["A01", "A02", "A03"]));
    assert_eq!(r["created"], 3);
    s.undo().unwrap();
    // Attribute tag: a block reference with the tag gets the number in its attribute.
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    let a = Handle::parse_hex(run(&mut s, "attdef", json!({ "tag": "DWGNO", "at": [0, 0], "height": 2.5 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "FRAME", &[c, a]);
    let f1 = insert_at(&mut s, "FRAME", [100.0, 0.0], json!({}));
    let f2 = insert_at(&mut s, "FRAME", [50.0, 0.0], json!({}));
    select(&mut s, &[f1, f2]);
    let r = run(&mut s, "ckdwgno", json!({ "tag": "DWGNO", "order": "cols" }));
    assert_eq!(r["updated"], 2);
    let value = |h: Handle| match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Insert(i) => i.attribs.iter().find(|a| a.tag.eq_ignore_ascii_case("DWGNO")).map(|a| a.text.value.clone()),
        _ => None,
    };
    assert_eq!(value(f2).as_deref(), Some("DWG-001"), "left reference first");
    assert_eq!(value(f1).as_deref(), Some("DWG-002"));
}

#[test]
fn ckrevdiff_clouds_added_deleted_and_changed_objects() {
    let mut s = Session::new();
    // Area 1: a line and a circle. Area 2 (offset +100 in X): the same circle moved over unchanged,
    // the line moved a little (changed) and an extra line (added). Nothing deleted.
    run(&mut s, "line", json!({ "points": [[0, 0], [10, 0]] }));
    run(&mut s, "circle", json!({ "center": [5, 5], "radius": 2 }));
    run(&mut s, "line", json!({ "points": [[100, 0], [110.5, 0]] }));
    run(&mut s, "circle", json!({ "center": [105, 5], "radius": 2 }));
    run(&mut s, "line", json!({ "points": [[100, 8], [110, 8]] }));
    let r = run(&mut s, "ckrevdiff", json!({ "area1": [0, 0, 10, 10], "offset": [100, 0], "tolerance": 0.5 }));
    assert_eq!(r["added"], 1);
    assert_eq!(r["changed"], 1);
    assert_eq!(r["deleted"], 0);
    assert_eq!(r["clouds"], 2);
    let clouds = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::LwPolyline(_))).count();
    assert_eq!(clouds, 2, "two revision cloud polylines added");
    assert!(r["message"].as_str().unwrap().contains("구름"));
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::LwPolyline(_))).count(), 0);
    // A deleted object: the circle exists only in area 1.
    let mut s = Session::new();
    run(&mut s, "circle", json!({ "center": [5, 5], "radius": 2 }));
    let r = run(&mut s, "ckrevdiff", json!({ "area1": [0, 0, 10, 10], "area2": [100, 0, 110, 10], "tolerance": 0.5 }));
    assert_eq!(r["deleted"], 1);
    assert_eq!(r["clouds"], 1);
    // Identical areas: no change, no cloud.
    let r = run(&mut s, "ckrevdiff", json!({ "area1": [0, 0, 10, 10], "area2": [0, 0, 10, 10] }));
    assert_eq!(r["clouds"], 0);
    assert!(r["message"].as_str().unwrap().contains("변경점 없음"));
    // Missing areas: an explanation.
    assert!(s.execute("ckrevdiff", &json!({})).is_err());
}

#[test]
fn cksplit_refuses_safely_without_a_folder_or_valid_frames() {
    let mut s = Session::new();
    let f1 = rect_frame(&mut s, [0.0, 0.0], [10.0, 10.0]);
    let f2 = rect_frame(&mut s, [20.0, 0.0], [30.0, 10.0]);
    let l1 = Handle::parse_hex(run(&mut s, "line", json!({ "points": [[2, 5], [8, 5]] }))["handles"][0].as_str().unwrap()).unwrap();
    let _outside = Handle::parse_hex(run(&mut s, "line", json!({ "points": [[40, 5], [48, 5]] }))["handles"][0].as_str().unwrap()).unwrap();
    select(&mut s, &[f1, f2]);
    // No folder: a safe message, never a write somewhere guessed.
    let err = s.execute("cksplit", &json!({})).unwrap_err().to_string();
    assert!(err.contains("폴더"), "{err}");
    // A prefix with a path separator or parent reference is refused.
    assert!(s.execute("cksplit", &json!({ "dir": "/tmp/x", "prefix": "../evil" })).is_err());
    assert!(s.execute("cksplit", &json!({ "dir": "/tmp/x", "prefix": "a/b" })).is_err());
    // Without a closed frame: a clear message.
    select(&mut s, &[l1]);
    assert!(s.execute("cksplit", &json!({ "dir": "/tmp/x" })).is_err());
    // A frame around empty space only: nothing to save, a clear message.
    let _ = f2;
    let empty = rect_frame(&mut s, [60.0, 0.0], [70.0, 10.0]);
    select(&mut s, &[empty]);
    assert!(s.execute("cksplit", &json!({ "dir": "/tmp/x" })).is_err());
}

#[test]
fn cklaymerge_moves_every_object_and_protects_layer_zero_and_the_current_layer() {
    let mut s = Session::new();
    run(&mut s, "layer.new", json!({ "name": "OLD" }));
    run(&mut s, "layer.new", json!({ "name": "NEW" }));
    let l = Handle::parse_hex(run(&mut s, "line", json!({ "points": [[0, 0], [5, 0]] }))["handles"][0].as_str().unwrap()).unwrap();
    s.doc_mut().unwrap().modify_entity(l, |e| e.common.layer = "OLD".into()).unwrap();
    let r = run(&mut s, "cklaymerge", json!({ "from": "OLD", "to": "NEW" }));
    assert_eq!(r["moved"], 1);
    assert_eq!(s.doc().unwrap().entity(l).unwrap().common.layer, "NEW");
    assert!(s.doc().unwrap().layer("OLD").is_none(), "the emptied source layer is deleted");
    assert!(s.doc().unwrap().layer("NEW").is_some());
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().entity(l).unwrap().common.layer, "OLD");
    assert!(s.doc().unwrap().layer("OLD").is_some());
    // Protected layers and bad names.
    let err = s.execute("cklaymerge", &json!({ "from": "0", "to": "NEW" })).unwrap_err().to_string();
    assert!(err.contains("보호"), "{err}");
    // The current layer (0 by default) is protected; make NEW current and try to merge it away.
    run(&mut s, "layer.current", json!({ "name": "NEW" }));
    let err = s.execute("cklaymerge", &json!({ "from": "NEW", "to": "OLD" })).unwrap_err().to_string();
    assert!(err.contains("현재 레이어"), "{err}");
    assert!(s.execute("cklaymerge", &json!({ "from": "OLD", "to": "NOPE" })).is_err());
    // From the selection's layer when `from` is left out.
    run(&mut s, "layer.current", json!({ "name": "0" }));
    select(&mut s, &[l]);
    let r = run(&mut s, "cklaymerge", json!({ "to": "NEW" }));
    assert_eq!(r["moved"], 1);
    assert_eq!(s.doc().unwrap().entity(l).unwrap().common.layer, "NEW");
}

#[test]
fn cklaycheck_counts_layer_zero_and_lists_off_frozen_and_locked_layers() {
    let mut s = Session::new();
    let _l0 = run(&mut s, "line", json!({ "points": [[0, 0], [5, 0]] }));
    run(&mut s, "layer.new", json!({ "name": "OFFL" }));
    run(&mut s, "layer.new", json!({ "name": "LOCKL" }));
    run(&mut s, "layer.set", json!({ "name": "OFFL", "on": false }));
    run(&mut s, "layer.set", json!({ "name": "LOCKL", "locked": true }));
    let l = Handle::parse_hex(run(&mut s, "line", json!({ "points": [[0, 5], [5, 5]] }))["handles"][0].as_str().unwrap()).unwrap();
    s.doc_mut().unwrap().modify_entity(l, |e| e.common.layer = "Defpoints".into()).unwrap();
    let r = run(&mut s, "cklaycheck", json!({ "select": true }));
    assert_eq!(r["zeroLayer"], 1);
    assert_eq!(r["defpoints"], 1);
    assert_eq!(r["offLayers"], json!(["OFFL"]));
    assert_eq!(r["frozenLayers"], json!([]));
    assert_eq!(r["lockedLayers"], json!(["LOCKL"]));
    assert_eq!(r["selected"], 2, "the objects on 0 and Defpoints are selected");
    let sel = s.selection();
    assert_eq!(sel.len(), 2);
    let msg = r["message"].as_str().unwrap();
    assert!(msg.contains("OFFL") && msg.contains("LOCKL"), "{msg}");
    // Without `select` the selection stays as it was.
    select(&mut s, &[]);
    let r = run(&mut s, "cklaycheck", json!({}));
    assert_eq!(r["selected"], 0);
    assert!(s.selection().is_empty());
}

#[test]
fn ckdeeppurge_removes_unused_blocks_layers_and_styles_and_reports_counts() {
    let mut s = Session::new();
    let c = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [0, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    // An unused block, and an empty layer nothing sits on.
    let c2 = Handle::parse_hex(run(&mut s, "circle", json!({ "center": [10, 0], "radius": 1 }))["handle"].as_str().unwrap()).unwrap();
    block_of(&mut s, "UNUSED", &[c2]);
    run(&mut s, "layer.new", json!({ "name": "EMPTYLAY" }));
    run(&mut s, "layer.new", json!({ "name": "USEDLAY" }));
    s.doc_mut().unwrap().modify_entity(c, |e| e.common.layer = "USEDLAY".into()).unwrap();
    let before_layers = s.doc().unwrap().layers.len();
    let r = run(&mut s, "ckdeeppurge", json!({}));
    assert_eq!(r["removed"]["blocks"], 1, "UNUSED removed");
    assert_eq!(r["removed"]["layers"], 1, "EMPTYLAY removed");
    assert!(r["total"].as_u64().unwrap() >= 2);
    assert!(s.doc().unwrap().block("UNUSED").is_none());
    assert!(s.doc().unwrap().layer("EMPTYLAY").is_none());
    assert!(s.doc().unwrap().layer("USEDLAY").is_some(), "a layer with objects stays");
    assert_eq!(s.doc().unwrap().layers.len(), before_layers - 1);
    assert!(r["message"].as_str().unwrap().contains("제거"));
    s.undo().unwrap();
    assert!(s.doc().unwrap().block("UNUSED").is_some(), "undo brings the purged items back");
    // Running it again on the restored-then-cleaned drawing: nothing left to remove.
    let r = run(&mut s, "ckdeeppurge", json!({}));
    let r2 = run(&mut s, "ckdeeppurge", json!({}));
    assert_eq!(r2["total"], 0);
    assert!(r2["message"].as_str().unwrap().contains("깔끔"));
    let _ = r;
}
