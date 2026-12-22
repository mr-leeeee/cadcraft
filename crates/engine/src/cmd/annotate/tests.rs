use cadcraft_doc::{DimKind, Dimension, EntityKind, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use crate::{Input, Session};

fn h(v: &Value) -> Handle {
    Handle::parse_hex(v["handle"].as_str().unwrap()).unwrap()
}

fn dim(s: &Session, hd: Handle) -> Dimension {
    match &s.doc().unwrap().entity(hd).unwrap().kind {
        EntityKind::Dimension(d) => d.clone(),
        other => panic!("not a dimension: {other:?}"),
    }
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> Handle {
    s.execute("line", &json!({ "points": [a, b] })).unwrap();
    s.doc().unwrap().model.last().unwrap().handle
}

fn near(a: Vec2, b: Vec2) -> bool {
    a.dist(b) < 1e-9
}

#[test]
fn linear_dimension_follows_line_endpoint() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, -2] })).unwrap());
    let dm = dim(&s, d);
    assert_eq!(dm.assoc.len(), 2, "both origins attach to the line: {:?}", dm.assoc);
    assert!(dm.assoc.iter().all(|a| a.handle == l));
    // Move the line's end point: the dimension's second origin follows.
    s.execute("properties.set", &json!({ "handles": [l.hex()], "end": [12, 0] })).unwrap();
    let dm = dim(&s, d);
    assert!(near(dm.p14.xy(), Vec2::new(12.0, 0.0)), "{:?}", dm.p14);
    assert!(near(dm.p13.xy(), Vec2::ZERO));
    // The dimension line stays where it was.
    assert!(near(dm.defpt.xy(), Vec2::new(5.0, -2.0)));
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dm);
    assert_eq!(g.value, "12.0000");
    // Undo restores both in one step.
    s.undo().unwrap();
    assert!(near(dim(&s, d).p14.xy(), Vec2::new(10.0, 0.0)));
}

#[test]
fn moving_the_object_carries_the_dimension() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let d = h(&s.execute("dimaligned", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, -2] })).unwrap());
    s.execute("move", &json!({ "handles": [l.hex()], "from": [0, 0], "to": [3, 4] })).unwrap();
    let dm = dim(&s, d);
    assert!(near(dm.p13.xy(), Vec2::new(3.0, 4.0)) && near(dm.p14.xy(), Vec2::new(13.0, 4.0)), "{dm:?}");
    assert!(near(dm.defpt.xy(), Vec2::new(8.0, 2.0)), "rigid move carries the dimension line: {:?}", dm.defpt);
    // Moving both together keeps them attached and unchanged relative to each other.
    s.execute("move", &json!({ "handles": [l.hex(), d.hex()], "from": [0, 0], "to": [1, 0] })).unwrap();
    let dm = dim(&s, d);
    assert_eq!(dm.assoc.len(), 2);
    assert!(near(dm.p13.xy(), Vec2::new(4.0, 4.0)) && near(dm.defpt.xy(), Vec2::new(9.0, 2.0)), "{dm:?}");
}

#[test]
fn moving_the_object_keeps_the_ordinate_datum() {
    let mut s = Session::new();
    let l = line(&mut s, [5.0, 0.0], [5.0, 5.0]);
    let d = h(&s.execute("dimordinate", &json!({ "feature": [5, 5], "leader": [5, 8] })).unwrap());
    s.execute("move", &json!({ "handles": [l.hex()], "from": [5, 5], "to": [8, 5] })).unwrap();
    let dm = dim(&s, d);
    assert!(near(dm.p13.xy(), Vec2::new(8.0, 5.0)) && near(dm.p14.xy(), Vec2::new(8.0, 8.0)), "{dm:?}");
    assert!(near(dm.defpt.xy(), Vec2::ZERO), "datum must stay at the origin: {:?}", dm.defpt);
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dm);
    assert_eq!(g.value, "8.0000");
}

#[test]
fn moving_the_line_keeps_a_free_continued_origin() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, -2] })).unwrap();
    s.execute("dimcontinue", &json!({ "points": [[25, 0]] })).unwrap();
    let d = s.doc().unwrap().model.last().unwrap().handle;
    s.execute("move", &json!({ "handles": [l.hex()], "delta": [3, 0] })).unwrap();
    let dm = dim(&s, d);
    assert!(near(dm.p13.xy(), Vec2::new(13.0, 0.0)), "attached origin follows: {dm:?}");
    assert!(near(dm.p14.xy(), Vec2::new(25.0, 0.0)), "free origin stays: {dm:?}");
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "12.0000");
    s.execute("move", &json!({ "handles": [l.hex()], "delta": [3, 0] })).unwrap();
    let dm = dim(&s, d);
    assert!(near(dm.p13.xy(), Vec2::new(16.0, 0.0)) && near(dm.p14.xy(), Vec2::new(25.0, 0.0)), "{dm:?}");
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "9.0000");
}

#[test]
fn interactive_dimlinear_select_object_is_associative() {
    let mut s = Session::new();
    s.cmdline("line 0,0 6,0").unwrap();
    s.cmdline("").unwrap();
    let l = s.doc().unwrap().model.last().unwrap().handle;
    s.cmdline("dimlinear").unwrap();
    s.cmdline("").unwrap(); // <select object>
    s.cmdline("3,0").unwrap();
    s.cmdline("3,-1").unwrap();
    assert!(s.running.is_none());
    let d = s.last_dim.unwrap();
    assert_eq!(dim(&s, d).assoc.len(), 2);
    // A grip-style edit through properties.
    s.execute("properties.set", &json!({ "handles": [l.hex()], "start": [-1, 0] })).unwrap();
    assert!(near(dim(&s, d).p13.xy(), Vec2::new(-1.0, 0.0)));
}

#[test]
fn interactive_dimlinear_select_object_measures_the_picked_polyline_segment() {
    // #3014: picking the second segment of a polyline dimensioned the first one.
    let mut s = Session::new();
    s.execute("pline", &json!({ "points": [[0, 0], [10, 0], [10, 20]] })).unwrap();
    s.cmdline("dimlinear").unwrap();
    s.cmdline("").unwrap(); // <select object>
    s.cmdline("10,10").unwrap(); // on the second segment, (10,0)-(10,20)
    s.cmdline("13,10").unwrap();
    assert!(s.running.is_none());
    let dm = dim(&s, s.last_dim.unwrap());
    assert!(near(dm.p13.xy(), Vec2::new(10.0, 0.0)) && near(dm.p14.xy(), Vec2::new(10.0, 20.0)), "{dm:?}");
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "20.0000");
    assert_eq!(dm.assoc.len(), 2, "both origins attach to the polyline: {:?}", dm.assoc);
}

#[test]
fn radius_and_diameter_follow_circle() {
    let mut s = Session::new();
    s.execute("circle", &json!({ "center": [0, 0], "radius": 2 })).unwrap();
    let c = s.doc().unwrap().model.last().unwrap().handle;
    let r = h(&s.execute("dimradius", &json!({ "handle": c.hex(), "at": [5, 0] })).unwrap());
    let dd = h(&s.execute("dimdiameter", &json!({ "handle": c.hex(), "at": [0, 5] })).unwrap());
    assert_eq!(dim(&s, r).assoc.len(), 2);
    assert_eq!(dim(&s, dd).assoc.len(), 2);
    s.execute("properties.set", &json!({ "handles": [c.hex()], "radius": 3 })).unwrap();
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, r));
    assert_eq!(g.value, "R3.0000");
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, dd));
    assert_eq!(g.value, "⌀6.0000");
    s.execute("move", &json!({ "handles": [c.hex()], "from": [0, 0], "to": [10, 0] })).unwrap();
    assert!(near(dim(&s, r).defpt.xy(), Vec2::new(10.0, 0.0)));
}

#[test]
fn angular_between_lines_follows_rotation() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 0.0], [0.0, 10.0]);
    let d = h(&s.execute("dimangular", &json!({ "lines": [a.hex(), b.hex()], "at": [3, 3] })).unwrap());
    let dm = dim(&s, d);
    // Two picked lines make a two-line angular dimension (type 2), tied to both lines at all four points.
    assert_eq!(dm.kind, DimKind::Angular);
    assert_eq!(dm.assoc.len(), 4);
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "90°");
    // Swing the second line to 45°.
    s.execute("properties.set", &json!({ "handles": [b.hex()], "end": [10, 10] })).unwrap();
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, d)).value, "45°");
}

#[test]
fn interactive_angular_picks_polyline_segments() {
    // Rectangle sides are polyline segments, not lines (issue #10).
    let mut s = Session::new();
    s.cmdline("rectang 0,0 10,5").unwrap();
    s.cmdline("dimangular").unwrap();
    s.cmdline("5,0").unwrap();
    s.cmdline("0,2").unwrap();
    s.cmdline("2,2").unwrap();
    assert!(s.running.is_none());
    let d = s.last_dim.unwrap();
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, d)).value, "90°");
    // A polyline arc segment works like an arc.
    s.cmdline("pline 20,0 30,0 a 30,10").unwrap();
    s.cmdline("").unwrap();
    s.cmdline("dimangular").unwrap();
    let (cx, cy) = (30.0 + 5.0 * std::f64::consts::FRAC_1_SQRT_2, 5.0 - 5.0 * std::f64::consts::FRAC_1_SQRT_2);
    s.cmdline(&format!("{cx},{cy}")).unwrap();
    s.cmdline("40,5").unwrap();
    assert!(s.running.is_none());
    let d2 = s.last_dim.unwrap();
    assert_ne!(d, d2);
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, d2)).value, "180°");
}

#[test]
fn interactive_angular_picks_circle() {
    // Circle: the pick is the first endpoint, the center the vertex.
    let mut s = Session::new();
    s.cmdline("circle 0,0 5").unwrap();
    s.cmdline("dimangular").unwrap();
    s.cmdline("5,0").unwrap();
    assert!(s.current_prompt().unwrap().message.contains("Specify second angle endpoint"));
    s.cmdline("0,8").unwrap();
    s.cmdline("3,3").unwrap();
    assert!(s.running.is_none());
    let dm = dim(&s, s.last_dim.unwrap());
    assert!(near(dm.p15.xy(), Vec2::ZERO), "vertex at the center");
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "90°");
}

#[test]
fn erase_disassociate_and_reassociate() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [4.0, 0.0]);
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [4, 0], "at": [2, 1] })).unwrap());
    s.execute("dimdisassociate", &json!({ "handles": [d.hex()] })).unwrap();
    assert!(dim(&s, d).assoc.is_empty());
    s.execute("properties.set", &json!({ "handles": [l.hex()], "end": [5, 0] })).unwrap();
    assert!(near(dim(&s, d).p14.xy(), Vec2::new(4.0, 0.0)), "not associative any more");
    // Put the line back and reassociate.
    s.execute("properties.set", &json!({ "handles": [l.hex()], "end": [4, 0] })).unwrap();
    let r = s.execute("dimreassociate", &json!({ "handles": [d.hex()] })).unwrap();
    assert_eq!(r["associated"], 1);
    assert_eq!(dim(&s, d).assoc.len(), 2);
    // Erasing the object leaves the dimension where it is (and no longer attached).
    s.execute("erase", &json!({ "handles": [l.hex()] })).unwrap();
    let dm = dim(&s, d);
    assert!(dm.assoc.is_empty());
    assert!(near(dm.p14.xy(), Vec2::new(4.0, 0.0)));
}

#[test]
fn dimassoc_zero_makes_plain_dimensions() {
    let mut s = Session::new();
    line(&mut s, [0.0, 0.0], [4.0, 0.0]);
    s.doc_mut().unwrap().header.set_i64("DIMASSOC", 0);
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [4, 0], "at": [2, 1] })).unwrap());
    assert!(dim(&s, d).assoc.is_empty());
}

#[test]
fn dimstyle_commands() {
    let mut s = Session::new();
    let r = s.execute("dimstyle", &json!({ "name": "Arch", "DIMTSZ": 0.1, "DIMBLK": "_ARCHTICK", "DIMLUNIT": 4, "DIMTAD": 1, "bogus": 3 })).unwrap();
    assert_eq!(r["ignored"], json!(["bogus"]));
    let st = s.doc().unwrap().dim_style("Arch").unwrap().clone();
    assert_eq!(st.tick_size, 0.1);
    assert_eq!(st.arrow_block, "_ARCHTICK");
    assert_eq!(st.linear_unit, 4);
    assert_eq!(st.text_above, 1);
    let l = s.execute("dimstyle.list", &json!({ "name": "Arch" })).unwrap();
    assert_eq!(l["variables"]["DIMTSZ"], json!(0.1));
    assert_eq!(l["current"], "Arch");
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [18.5, 0], "at": [5, 2] })).unwrap());
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, d)).value, "1'-6 1/2\"");
    // In use: cannot delete; rename follows into dimensions.
    s.execute("dimstyle.current", &json!({ "name": "Standard" })).unwrap();
    assert!(s.execute("dimstyle.delete", &json!({ "name": "Arch" })).is_err());
    s.execute("dimstyle.rename", &json!({ "from": "Arch", "to": "Architectural" })).unwrap();
    assert_eq!(dim(&s, d).style, "Architectural");
    s.execute("erase", &json!({ "handles": [d.hex()] })).unwrap();
    s.execute("dimstyle.delete", &json!({ "name": "Architectural" })).unwrap();
    assert!(s.doc().unwrap().dim_style("Architectural").is_none());
    assert!(s.execute("dimstyle.delete", &json!({ "name": "Standard" })).is_err());
}

#[test]
fn dimstyle_rename_updates_block_dimensions() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "DS", "DIMTXT": 2 })).unwrap();
    s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 3] })).unwrap();
    s.execute("selectall", &json!({})).unwrap();
    s.execute("block", &json!({ "name": "BD", "base": [0, 0], "keep": "convert" })).unwrap();
    let in_block = |s: &Session| {
        let b = s.doc().unwrap().block("BD").unwrap().clone();
        b.entities.iter().find_map(|e| if let EntityKind::Dimension(d) = &e.kind { Some(d.style.clone()) } else { None }).unwrap()
    };
    assert_eq!(in_block(&s), "DS");
    assert!(s.execute("dimstyle.delete", &json!({ "name": "DS" })).is_err());
    s.execute("dimstyle.rename", &json!({ "from": "DS", "to": "DS2" })).unwrap();
    assert_eq!(in_block(&s), "DS2");
}

#[test]
fn dimension_overrides() {
    let mut s = Session::new();
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 2] })).unwrap());
    s.execute("dimoverride", &json!({ "handles": [d.hex()], "DIMDEC": 1, "DIMPOST": "<> mm" })).unwrap();
    let dm = dim(&s, d);
    assert_eq!(dm.overrides.get("decimals"), Some(&json!(1)));
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dm).value, "10.0 mm");
    // The interactive form.
    s.cmdline("dimoverride").unwrap();
    s.cmdline("DIMDEC").unwrap();
    s.cmdline("2").unwrap();
    s.cmdline("").unwrap();
    s.input(crate::Input::Pick(vec![d])).unwrap();
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, d)).value, "10.00 mm");
    s.execute("dimstyle.override", &json!({ "handles": [d.hex()], "clear": true })).unwrap();
    assert!(dim(&s, d).overrides.is_empty());
    assert!(s.execute("dimoverride", &json!({ "handles": [d.hex()], "nope": 1 })).is_err());
    // Plain text override keeps working.
    s.execute("dimoverride", &json!({ "handles": [d.hex()], "text": "<> TYP" })).unwrap();
    assert_eq!(dim(&s, d).text, "<> TYP");
}

#[test]
fn dimension_override_text_with_variables() {
    let mut s = Session::new();
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 2] })).unwrap());
    s.execute("dimoverride", &json!({ "handles": [d.hex()], "text": "<> OLD" })).unwrap();
    s.execute("dimoverride", &json!({ "handles": [d.hex()], "DIMTXT": 0.4 })).unwrap();
    let r = s.execute("dimoverride", &json!({ "handles": [d.hex()], "text": "<> TYP", "DIMDEC": 1 })).unwrap();
    assert_eq!(r["changed"], json!(1));
    let dm = dim(&s, d);
    assert_eq!(dm.text, "<> TYP");
    assert_eq!(dm.overrides.get("decimals"), Some(&json!(1)));
    assert!(dm.overrides.contains_key("textHeight"));
    // An unknown variable next to valid text is still an error and changes nothing.
    assert!(s.execute("dimoverride", &json!({ "handles": [d.hex()], "text": "X", "nope": 1 })).is_err());
    assert_eq!(dim(&s, d).text, "<> TYP");
}

#[test]
fn dimtedit_and_dimspace() {
    let mut s = Session::new();
    let a = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 1] })).unwrap());
    let b = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [6, 0], "at": [3, 1.3] })).unwrap());
    s.execute("dimtedit.left", &json!({ "handles": [a.hex()] })).unwrap();
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, a));
    assert!(g.text_pos.x < 5.0);
    s.execute("dimtedit.angle", &json!({ "handles": [a.hex()], "angle": 30 })).unwrap();
    let g = cadcraft_render::dimension_in(s.doc().unwrap(), &dim(&s, a));
    assert!((g.text_angle - 30f64.to_radians()).abs() < 1e-9);
    s.execute("dimtedit.home", &json!({ "handles": [a.hex()] })).unwrap();
    assert!(dim(&s, a).overrides.is_empty() && dim(&s, a).text_rotation == 0.0);
    s.execute("dimspace", &json!({ "base": a.hex(), "handles": [b.hex()], "spacing": 0.5 })).unwrap();
    assert!((dim(&s, b).defpt.y - 1.5).abs() < 1e-9, "{:?}", dim(&s, b).defpt);
}

#[test]
fn dimspace_auto_uses_the_base_dimension_text_height_and_scale() {
    let mut s = Session::new();
    let text_height = 3.0;
    let scale = 1.5;
    s.execute("dimstyle", &json!({ "name": "Base", "DIMTXT": 2, "DIMDLI": 7, "DIMSCALE": scale })).unwrap();
    let base = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 4] })).unwrap());
    s.execute("dimoverride", &json!({ "handles": [base.hex()], "DIMTXT": text_height })).unwrap();
    s.execute("dimstyle.current", &json!({ "name": "Standard" })).unwrap();
    let first = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [20, 0], "at": [10, 20] })).unwrap());
    let second = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [30, 0], "at": [15, 36] })).unwrap());

    s.execute("dimspace", &json!({ "base": base.hex(), "handles": [first.hex(), second.hex()] })).unwrap();

    let positions = [base, first, second].map(|handle| dim(&s, handle).defpt.y);
    let expected_spacing = 2.0 * text_height * scale;
    assert!((positions[0] - 4.0).abs() < 1e-9, "positions: {positions:?}");
    assert!(positions.windows(2).all(|pair| (pair[1] - pair[0] - expected_spacing).abs() < 1e-9), "positions: {positions:?}");
}

#[test]
fn dimspace_auto_uses_the_base_dimension_fixed_text_style_height() {
    let mut s = Session::new();
    let fixed_height = 2.5;
    s.execute("style", &json!({ "name": "Fixed", "height": fixed_height })).unwrap();
    s.execute("dimstyle", &json!({ "name": "Base", "DIMTXSTY": "Fixed", "DIMTXT": 3, "DIMDLI": 7, "DIMSCALE": 2 })).unwrap();
    let base = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 4] })).unwrap());
    s.execute("dimstyle.current", &json!({ "name": "Standard" })).unwrap();
    let target = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [20, 0], "at": [10, 20] })).unwrap());

    s.start("dimspace").unwrap();
    s.input(Input::Pick(vec![base])).unwrap();
    s.input(Input::Pick(vec![target])).unwrap();
    s.input(Input::Enter).unwrap();
    s.input(Input::Text("Auto".into())).unwrap();

    let spacing = dim(&s, target).defpt.y - dim(&s, base).defpt.y;
    assert!((spacing - 2.0 * fixed_height).abs() < 1e-9, "spacing: {spacing}");
}

#[test]
fn dimspace_counts_only_parallel_dimension_lines() {
    let mut s = Session::new();
    let base = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [12, 0], "at": [6, 4] })).unwrap());
    let angled = h(&s.execute("dimaligned", &json!({ "p1": [20, 0], "p2": [30, 10], "at": [20, 10] })).unwrap());
    let reversed = h(&s.execute("dimaligned", &json!({ "p1": [20, 0], "p2": [0, 0], "at": [10, 12] })).unwrap());
    let rotated = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [30, 5], "at": [15, 16], "rotation": 180 })).unwrap());
    let original = dim(&s, angled);
    let spacing = 2.0;
    let result =
        s.execute("dimspace", &json!({ "base": base.hex(), "handles": [rotated.hex(), angled.hex(), reversed.hex()], "spacing": spacing })).unwrap();

    assert_eq!(dim(&s, angled), original);
    assert_eq!(result["spaced"], json!(2));
    let base_y = dim(&s, base).defpt.y;
    assert_eq!(dim(&s, reversed).defpt.y - base_y, spacing);
    assert_eq!(dim(&s, rotated).defpt.y - base_y, 2.0 * spacing);
}

fn angular_3p(s: &mut Session, vertex: [f64; 2], p1: [f64; 2], p2: [f64; 2], at: [f64; 2]) -> Handle {
    h(&s.execute("dimangular", &json!({ "vertex": vertex, "p1": p1, "p2": p2, "at": at })).unwrap())
}

#[test]
fn dimspace_spaces_common_vertex_arcs_in_radius_order() {
    let mut s = Session::new();
    let vertex = [1.0, -2.0];
    let base = angular_3p(&mut s, vertex, [11.0, -2.0], [1.0, 8.0], [4.0, 2.0]);
    let inner = angular_3p(&mut s, vertex, [11.0, -2.0], [11.0, 8.0], [9.0, 1.0]);
    let outer = angular_3p(&mut s, vertex, [11.0, -2.0], [1.0, 8.0], [-11.0, -7.0]);
    let shifted = angular_3p(&mut s, [1.0, -1.0], [11.0, -1.0], [1.0, 9.0], [4.0, 3.0]);
    let linear = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 9] })).unwrap());
    let controls = [base, shifted, linear].map(|handle| dim(&s, handle));
    let original = [inner, outer].map(|handle| dim(&s, handle));
    let measured = original.each_ref().map(|dm| cadcraft_render::dimension_in(s.doc().unwrap(), dm).measurement);
    let result = s
        .execute(
            "dimspace",
            &json!({ "base": base.hex(), "handles": [outer.hex(), shifted.hex(), base.hex(), inner.hex(), linear.hex(), inner.hex()], "spacing": 2 }),
        )
        .unwrap();

    assert_eq!(result["spaced"], 2);
    assert_eq!([base, shifted, linear].map(|handle| dim(&s, handle)), controls);
    for (i, handle) in [inner, outer].into_iter().enumerate() {
        let after = dim(&s, handle);
        let center = after.p15.xy();
        let direction = (original[i].defpt.xy() - center).normalized();
        assert!(near(after.defpt.xy(), center + direction * (7.0 + i as f64 * 2.0)));
        assert_eq!([after.p13, after.p14, after.p15], [original[i].p13, original[i].p14, original[i].p15]);
        assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &after).measurement, measured[i]);
    }
    let spaced = [inner, outer].map(|handle| dim(&s, handle));
    assert!(s.execute("dimspace", &json!({ "base": base.hex(), "handles": [inner.hex(), outer.hex()], "spacing": 1e308 })).is_err());
    assert_eq!([inner, outer].map(|handle| dim(&s, handle)), spaced);
}

#[test]
fn typed_dimspace_aligns_two_line_and_three_point_arcs_and_restores_undo() {
    let mut s = Session::new();
    let a = line(&mut s, [-4.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, -4.0], [0.0, 10.0]);
    let base = h(&s.execute("dimangular", &json!({ "lines": [a.hex(), b.hex()], "at": [3, 4] })).unwrap());
    let two_line = h(&s.execute("dimangular", &json!({ "lines": [a.hex(), b.hex()], "at": [12, 5] })).unwrap());
    let three_point = angular_3p(&mut s, [0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [8.0, 2.0]);
    s.doc_mut()
        .unwrap()
        .modify_entity(two_line, |entity| {
            if let EntityKind::Dimension(dm) = &mut entity.kind {
                dm.block = Some("*D990".into());
                dm.user_text_pos = true;
            }
        })
        .unwrap();
    let original = [base, two_line, three_point].map(|handle| dim(&s, handle));
    assert_eq!(original[0].kind, DimKind::Angular);
    assert_eq!(original[1].assoc.len(), 4);

    s.start("dimspace").unwrap();
    s.input(Input::Pick(vec![base])).unwrap();
    s.input(Input::Pick(vec![two_line, three_point])).unwrap();
    s.input(Input::Enter).unwrap();
    s.input(Input::Text("0".into())).unwrap();

    let moved = [base, two_line, three_point].map(|handle| dim(&s, handle));
    assert_eq!(moved[0], original[0]);
    assert_eq!([moved[1].defpt, moved[1].p13, moved[1].p14, moved[1].p15], [original[1].defpt, original[1].p13, original[1].p14, original[1].p15]);
    assert_eq!(moved[1].assoc, original[1].assoc);
    assert!(near(moved[1].p16.xy(), original[1].p16.xy().normalized() * 5.0));
    assert!(near(moved[2].defpt.xy(), original[2].defpt.xy().normalized() * 5.0));
    assert!(moved[1].block.is_none() && !moved[1].user_text_pos);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!([base, two_line, three_point].map(|handle| dim(&s, handle)), original);
    s.execute("redo", &json!({})).unwrap();
    assert_eq!([base, two_line, three_point].map(|handle| dim(&s, handle)), moved);

    assert_eq!(s.execute("dimspace", &json!({ "base": base.hex(), "handles": [two_line.hex()], "spacing": 2 })).unwrap()["spaced"], 1);
    let dxf = cadcraft_io::write_dxf(s.doc().unwrap());
    let reopened = cadcraft_io::read_dxf(dxf.as_bytes()).unwrap();
    let EntityKind::Dimension(two_line_saved) = &reopened.entity(two_line).unwrap().kind else { panic!("missing two-line dimension") };
    let EntityKind::Dimension(three_point_saved) = &reopened.entity(three_point).unwrap().kind else { panic!("missing three-point dimension") };
    assert!(near(two_line_saved.p16.xy(), original[1].p16.xy().normalized() * 7.0));
    assert_eq!(two_line_saved.assoc, original[1].assoc);
    assert!(near(three_point_saved.defpt.xy(), moved[2].defpt.xy()));
}

#[test]
fn dimspace_does_not_move_angular_dimensions_in_another_space() {
    let mut s = Session::new();
    let base = angular_3p(&mut s, [0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [3.0, 4.0]);
    s.execute("layout.new", &json!({ "name": "Spacing sheet", "viewport": false })).unwrap();
    let mut other = dim(&s, base);
    other.defpt = Vec2::new(6.0, 8.0).to3(0.0);
    let space = cadcraft_doc::Space::Paper("Spacing sheet".into());
    let target = s.doc_mut().unwrap().add(&space, Default::default(), EntityKind::Dimension(other.clone())).unwrap();
    let mut elevated = other.clone();
    elevated.defpt.z = 10.0;
    elevated.p13.z = 10.0;
    elevated.p14.z = 10.0;
    elevated.p15.z = 10.0;
    let other_plane = s.doc_mut().unwrap().add(&cadcraft_doc::Space::Model, Default::default(), EntityKind::Dimension(elevated.clone())).unwrap();
    let marker = line(&mut s, [30.0, 2.0], [40.0, 2.0]);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc().unwrap().entity(marker).is_none());

    assert_eq!(
        s.execute("dimspace", &json!({ "base": base.hex(), "handles": [target.hex(), other_plane.hex()], "spacing": 2 })).unwrap()["spaced"],
        0
    );
    assert_eq!(dim(&s, target), other);
    assert_eq!(dim(&s, other_plane), elevated);
    s.execute("redo", &json!({})).unwrap();
    assert!(s.doc().unwrap().entity(marker).is_some());
}

#[test]
fn dimspace_auto_spaces_angular_arcs_by_the_base_text_height() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Arc base", "DIMTXT": 3, "DIMSCALE": 1.5, "DIMDLI": 99 })).unwrap();
    let base = angular_3p(&mut s, [0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [3.0, 4.0]);
    s.execute("dimstyle.current", &json!({ "name": "Standard" })).unwrap();
    let target = angular_3p(&mut s, [0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [6.0, 8.0]);

    assert_eq!(s.execute("dimspace", &json!({ "base": base.hex(), "handles": [target.hex()] })).unwrap()["spaced"], 1);
    let gap = dim(&s, target).defpt.xy().len() - dim(&s, base).defpt.xy().len();
    assert!((gap - 2.0 * 3.0 * 1.5).abs() < cadcraft_geom::EPS);
}

#[test]
fn typed_dimspace_with_only_nonparallel_targets_preserves_redo() {
    let mut s = Session::new();
    let base = h(&s.execute("dimaligned", &json!({ "p1": [0, 0], "p2": [12, 12], "at": [3, 6] })).unwrap());
    let target = h(&s.execute("dimlinear", &json!({ "p1": [20, 0], "p2": [30, 10], "at": [20, 10], "rotation": 0 })).unwrap());
    let original = dim(&s, target);
    let line = line(&mut s, [30.0, 2.0], [40.0, 2.0]);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc().unwrap().entity(line).is_none());

    s.start("dimspace").unwrap();
    s.input(Input::Pick(vec![base])).unwrap();
    s.input(Input::Pick(vec![target])).unwrap();
    s.input(Input::Enter).unwrap();
    s.input(Input::Text("2".into())).unwrap();

    assert_eq!(dim(&s, target), original);
    s.execute("redo", &json!({})).unwrap();
    assert!(s.doc().unwrap().entity(line).is_some());
}

#[test]
fn text_style_rename_follows_block_definition_text() {
    let mut s = Session::new();
    s.execute("style", &json!({ "name": "SRC", "height": 1, "backwards": true })).unwrap();
    let t = h(&s.execute("text", &json!({ "at": [0, 0], "text": "abc" })).unwrap());
    let m = h(&s.execute("mtext", &json!({ "at": [0, 2], "text": "def", "style": "SRC" })).unwrap());
    let a = h(&s.execute("attdef", &json!({ "tag": "TAG", "at": [0, 4] })).unwrap());
    let hs = [t.hex(), m.hex(), a.hex()];
    s.execute("block", &json!({ "name": "Label", "base": [0, 0], "handles": hs, "keep": "delete" })).unwrap();
    s.execute("style.current", &json!({ "name": "Standard" })).unwrap();
    s.execute("style.rename", &json!({ "from": "SRC", "to": "DST" })).unwrap();
    let d = s.doc().unwrap();
    let mut styles: Vec<String> = d
        .block("Label")
        .unwrap()
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some(format!("text {}", t.style)),
            EntityKind::MText(t) => Some(format!("mtext {}", t.style)),
            EntityKind::AttDef(a) => Some(format!("attdef {}", a.text.style)),
            _ => None,
        })
        .collect();
    styles.sort();
    assert_eq!(styles, ["attdef DST", "mtext DST", "text DST"]);
    assert!(d.text_style("DST").is_some_and(|st| st.backwards));
}

#[test]
fn dimspace_prompts_for_its_inputs() {
    let mut s = Session::new();
    let a = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [0, 5] })).unwrap());
    let b = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [20, 0], "at": [0, 9] })).unwrap());
    // The menu / typed start used to fail with "`base` dimension is required".
    s.start("dimspace").unwrap();
    assert!(s.prompt_text().contains("Select base dimension"), "{}", s.prompt_text());
    s.input(Input::Pick(vec![a])).unwrap();
    assert!(s.prompt_text().contains("Select dimensions to space"), "{}", s.prompt_text());
    s.input(Input::Pick(vec![b])).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(s.prompt_text().contains("Enter value"), "{}", s.prompt_text());
    s.input(Input::Text("2".into())).unwrap();
    assert!(s.running.is_none());
    assert!((dim(&s, a).defpt.y - 5.0).abs() < 1e-9, "{:?}", dim(&s, a).defpt);
    assert!((dim(&s, b).defpt.y - 7.0).abs() < 1e-9, "{:?}", dim(&s, b).defpt);
}

#[test]
fn text_style_commands() {
    let mut s = Session::new();
    let r = s
        .execute(
            "style",
            &json!({ "name": "Notes", "font": "Arial", "height": 0.25, "widthFactor": 0.8, "oblique": 15, "backwards": true, "upsideDown": true }),
        )
        .unwrap();
    assert_eq!(r["current"], "Notes");
    let st = s.doc().unwrap().text_style("Notes").unwrap().clone();
    assert!(st.backwards && st.upside_down);
    assert!((st.oblique.to_degrees() - 15.0).abs() < 1e-9);
    s.execute("text", &json!({ "at": [0, 0], "height": 0.25, "text": "X" })).unwrap();
    let l = s.execute("style.list", &json!({})).unwrap();
    assert_eq!(l["styles"].as_array().unwrap().len(), 2);
    s.execute("style.rename", &json!({ "from": "Notes", "to": "Labels" })).unwrap();
    assert_eq!(s.doc().unwrap().header.str("TEXTSTYLE", ""), "Labels");
    assert!(s.execute("style.delete", &json!({ "name": "Labels" })).is_err(), "current style");
    s.execute("style.current", &json!({ "name": "Standard" })).unwrap();
    let used = s.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.style == "Labels"));
    if used {
        assert!(s.execute("style.delete", &json!({ "name": "Labels" })).is_err(), "in use");
    } else {
        s.execute("style.delete", &json!({ "name": "Labels" })).unwrap();
    }
    assert!(s.execute("style.delete", &json!({ "name": "Standard" })).is_err());
}

#[test]
fn table_create_edit_merge() {
    let mut s = Session::new();
    let t = h(&s
        .execute(
            "table",
            &json!({ "at": [0, 10], "rows": 2, "cols": 3, "title": "Parts", "header": ["No", "Name", "Qty"], "cells": [["1", "Bolt", "4"]] }),
        )
        .unwrap());
    let get = |s: &Session| match &s.doc().unwrap().entity(t).unwrap().kind {
        EntityKind::Table(x) => x.clone(),
        _ => panic!(),
    };
    let tb = get(&s);
    assert_eq!(tb.row_heights.len(), 4);
    assert_eq!(tb.col_widths.len(), 3);
    assert_eq!(tb.cells[0][0].merged, Some((1, 3)));
    assert_eq!(tb.cells[2][1].text, "Bolt");
    s.execute("table.set", &json!({ "handle": t.hex(), "row": 3, "col": 1, "text": "Nut" })).unwrap();
    assert_eq!(get(&s).cells[3][1].text, "Nut");
    // Writing into a covered title cell writes the title.
    s.execute("table.set", &json!({ "handle": t.hex(), "row": 0, "col": 2, "text": "Bill of materials" })).unwrap();
    assert_eq!(get(&s).cells[0][0].text, "Bill of materials");
    s.execute("table.insertcol", &json!({ "handle": t.hex(), "col": 1 })).unwrap();
    let tb = get(&s);
    assert_eq!(tb.col_widths.len(), 4);
    assert_eq!(tb.cells[0][0].merged, Some((1, 4)), "title merge grows");
    assert_eq!(tb.cells[2][2].text, "Bolt");
    s.execute("table.deletecol", &json!({ "handle": t.hex(), "col": 1 })).unwrap();
    s.execute("table.insertrow", &json!({ "handle": t.hex() })).unwrap();
    assert_eq!(get(&s).row_heights.len(), 5);
    s.execute("table.merge", &json!({ "handle": t.hex(), "row": 2, "col": 0, "rows": 2, "cols": 1 })).unwrap();
    let tb = get(&s);
    assert_eq!(tb.cells[2][0].merged, Some((2, 1)));
    assert!(s.execute("table.deleterow", &json!({ "handle": t.hex(), "row": 2 })).is_ok());
    assert_eq!(get(&s).cells[2][0].merged, None, "a one-row merge is no merge");
    s.execute("table.unmerge", &json!({ "handle": t.hex(), "row": 0, "col": 1 })).unwrap();
    assert_eq!(get(&s).cells[0][0].merged, None);
    assert!(s.execute("table.set", &json!({ "handle": t.hex(), "row": 99, "col": 0, "text": "x" })).is_err());
    assert!(s.execute("table", &json!({ "at": [0, 0], "rows": 1_000_000, "cols": 3 })).is_err());
    // It renders: grid lines plus text.
    let dl = cadcraft_render::build(s.doc().unwrap(), &cadcraft_doc::Space::Model, &cadcraft_render::Options::default());
    assert!(dl.prims.len() > 10);
}

#[test]
fn covered_text_survives_save_and_unmerge() {
    let text = "CoveredText".repeat(30);
    let table = cadcraft_doc::Table {
        col_widths: vec![2.0, 2.0],
        row_heights: vec![0.5],
        cells: vec![vec![
            cadcraft_doc::TableCell { text: "Title".into(), merged: Some((1, 2)), ..Default::default() },
            cadcraft_doc::TableCell { text: text.clone(), ..Default::default() },
        ]],
        ..Default::default()
    };
    let mut drawing = cadcraft_doc::Drawing::new_imperial();
    drawing.add(&cadcraft_doc::Space::Model, cadcraft_doc::Common::default(), EntityKind::Table(table)).unwrap();
    let bytes = cadcraft_io::write(&drawing, "table.dxf").unwrap();
    let drawing = cadcraft_io::read(&bytes, "table.dxf").unwrap();
    let handle = drawing.model.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).unwrap().handle;
    let mut session = Session::new();
    session.open_drawing(drawing, "table.dxf", None);
    session.execute("table.unmerge", &json!({ "handle": handle.hex(), "row": 0, "col": 1 })).unwrap();
    let EntityKind::Table(table) = &session.doc().unwrap().entity(handle).unwrap().kind else { panic!("expected table") };
    assert_eq!(table.cells[0][0].merged, None);
    assert_eq!(table.cells[0][1].text, text);
}

#[test]
fn table_interactive() {
    let mut s = Session::new();
    s.cmdline("table").unwrap();
    s.cmdline("3").unwrap();
    s.cmdline("2").unwrap();
    s.cmdline("0,0").unwrap();
    assert!(s.running.is_none());
    match &s.doc().unwrap().model.last().unwrap().kind {
        EntityKind::Table(t) => {
            assert_eq!(t.col_widths.len(), 3);
            assert_eq!(t.row_heights.len(), 4, "title + header + 2 data rows");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn hostile_annotation_params_never_panic() {
    let mut s = Session::new();
    for (id, p) in [
        ("dimstyle", json!({ "name": "X", "DIMDEC": -5, "DIMTAD": 1e300, "DIMCLRD": "nonsense", "DIMBLK": 7 })),
        ("dimoverride", json!({ "handles": ["zz"], "DIMDEC": 1 })),
        ("dimreassociate", json!({ "handles": [1, 2, 3] })),
        ("dimangular", json!({ "lines": ["1"], "at": [0, 0] })),
        ("dimlinear", json!({ "object": "ffff", "at": [0, 0] })),
        ("table.merge", json!({ "handle": "1", "row": 0, "col": 0, "rows": 1e9, "cols": -1 })),
        ("table", json!({ "at": [0, 0], "cols": 0 })),
        ("style", json!({ "name": "" })),
        ("style.rename", json!({ "from": "Standard", "to": "Y" })),
        ("dimspace", json!({ "base": "1", "handles": [] })),
        ("dimtedit", json!({ "handles": [], "mode": "angle" })),
    ] {
        let _ = s.execute(id, &p);
    }
    let d = h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [1, 0], "at": [0, 1] })).unwrap());
    let _ = s.execute("dimoverride", &json!({ "handles": [d.hex()], "DIMTXT": -1, "DIMSCALE": 0, "DIMLUNIT": 99 }));
    let _ = cadcraft_render::build(s.doc().unwrap(), &cadcraft_doc::Space::Model, &cadcraft_render::Options::default());
    assert!(matches!(dim(&s, d).kind, DimKind::Linear { .. }));
}

#[test]
fn mtext_rejects_nonpositive_height() {
    let mut s = Session::new();
    for height in [0.0, -2.0] {
        assert!(s.execute("mtext", &json!({ "at": [0, 0], "text": "hi", "height": height })).is_err(), "height {height}");
    }
    assert!(s.doc().unwrap().model.is_empty());
    s.execute("mtext", &json!({ "at": [0, 0], "text": "hi", "height": 2 })).unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 1);
}

#[test]
fn setvar_dim_variables_apply_to_new_dimensions() {
    // Issue #66: a DIM* variable set with SETVAR is a style override that new dimensions take on.
    let mut s = Session::new();
    let linear = |s: &mut Session, y: f64| h(&s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [100, 0], "at": [50, y] })).unwrap());
    let text_height = |s: &Session, hd: Handle| {
        let d = s.doc().unwrap();
        let dm = dim(s, hd);
        let st = d.dim_style(&dm.style).cloned().unwrap();
        cadcraft_render::dimension_geometry(&dm, &st, d.header.f64("DIMSCALE", 1.0)).text_height
    };
    let first = linear(&mut s, -20.0);
    let base = text_height(&s, first);
    s.execute("setvar", &json!({ "name": "DIMSCALE", "value": 24 })).unwrap();
    let scaled = linear(&mut s, -40.0);
    assert!((text_height(&s, scaled) / base - 24.0).abs() < 1e-9);
    assert_eq!(dim(&s, scaled).overrides.get("scale"), Some(&json!(24.0)));
    assert!(dim(&s, first).overrides.is_empty(), "existing dimensions keep their size");
    assert!((text_height(&s, first) - base).abs() < 1e-12);
    // Extents use the same scale as the geometry: room for 2.5 text heights beyond the points.
    let d = s.doc().unwrap();
    let margin = |hd: Handle, span: f64| (cadcraft_doc::entity_bounds(d, d.entity(hd).unwrap(), 0).height() - span) / 2.0;
    assert!((margin(first, 20.0) - 2.5 * base).abs() < 1e-9);
    assert!((margin(scaled, 40.0) - 2.5 * text_height(&s, scaled)).abs() < 1e-9);

    // Making a style current clears the overrides.
    s.execute("dimstyle.current", &json!({ "name": "Standard" })).unwrap();
    assert_eq!(crate::sysvars::get(&s, "DIMSCALE"), Some(json!(1.0)));
    let plain = linear(&mut s, -60.0);
    assert!(dim(&s, plain).overrides.is_empty());

    // Editing the current style updates the variables, so the issue's workaround keeps working.
    s.execute("dimstyle", &json!({ "name": "Standard", "DIMSCALE": 24 })).unwrap();
    assert_eq!(crate::sysvars::get(&s, "DIMSCALE"), Some(json!(24.0)));
    let restyled = linear(&mut s, -80.0);
    assert!(dim(&s, restyled).overrides.is_empty());
    assert!((text_height(&s, restyled) / base - 24.0).abs() < 1e-9);

    // A DIM* variable the header doesn't carry reads from the style and can be overridden too.
    let dec = crate::sysvars::get(&s, "DIMDEC").unwrap();
    assert_eq!(dec, json!(s.doc().unwrap().dim_style("Standard").unwrap().decimals));
    s.execute("setvar", &json!({ "name": "DIMDEC", "value": 1 })).unwrap();
    let one = linear(&mut s, -100.0);
    let one = dim(&s, one);
    assert_eq!(one.overrides.get("decimals"), Some(&json!(1)));
    assert_eq!(cadcraft_render::dimension_in(s.doc().unwrap(), &one).value, "100.0");

    // DIMSCALE 0 (AutoCAD: scale to the layout viewport) never shrinks a dimension to nothing.
    s.execute("setvar", &json!({ "name": "DIMSCALE", "value": 0 })).unwrap();
    let zero = linear(&mut s, -120.0);
    assert!((text_height(&s, zero) - base).abs() < 1e-12);
}

#[test]
fn linetype_rename_updates_references() {
    fn line(s: &mut Session, y: f64) -> Handle {
        let r = s.execute("line", &json!({ "points": [[0.0, y], [10.0, y]] })).unwrap();
        Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap()
    }
    let mut s = Session::new();
    s.execute("linetype", &json!({ "load": "DASHED" })).unwrap();
    s.execute("layer.new", &json!({ "name": "A", "linetype": "DASHED", "current": true })).unwrap();
    let by_layer = line(&mut s, 0.0);
    s.execute("linetype", &json!({ "current": "DASHED" })).unwrap();
    let explicit = line(&mut s, 2.0);
    let in_block = line(&mut s, 4.0);
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [in_block.hex()], "keep": "delete" })).unwrap();
    s.execute("rename", &json!({ "table": "linetype", "from": "DASHED", "to": "MYDASH" })).unwrap();
    let d = s.doc().unwrap();
    assert!(d.linetype("DASHED").is_none());
    assert!(d.linetype("MYDASH").is_some());
    assert_eq!(d.layers.iter().find(|l| l.name == "A").unwrap().linetype, "MYDASH");
    assert_eq!(d.layers.iter().find(|l| l.name == "0").unwrap().linetype, "Continuous");
    assert_eq!(d.entity(by_layer).unwrap().common.linetype, "ByLayer");
    assert_eq!(d.entity(explicit).unwrap().common.linetype, "MYDASH");
    let block: Vec<&str> = d.blocks["B"].entities.iter().map(|e| e.common.linetype.as_str()).collect();
    assert_eq!(block, ["MYDASH"]);
    assert_eq!(d.header.str("CELTYPE", ""), "MYDASH");
    // An existing target name and the reserved linetypes are refused.
    assert!(s.execute("rename", &json!({ "table": "linetype", "from": "MYDASH", "to": "Continuous" })).is_err());
    assert!(s.execute("rename", &json!({ "table": "linetype", "from": "ByLayer", "to": "X" })).is_err());
    assert_eq!(s.doc().unwrap().entity(by_layer).unwrap().common.linetype, "ByLayer");
}

fn partno_handles(v: &Value) -> Vec<Handle> {
    v["handles"].as_array().unwrap().iter().map(|x| Handle::parse_hex(x.as_str().unwrap()).unwrap()).collect()
}

fn partno_text(s: &Session, h: Handle) -> String {
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => t.value.clone(),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn partno_places_a_numbered_balloon_and_advances_the_counter() {
    let mut s = Session::new();
    let v = s.execute("partno", &json!({ "arrow": [0.0, 0.0], "balloon": [10.0, 0.0] })).unwrap();
    let hs = partno_handles(&v);
    assert_eq!(hs.len(), 3, "leader, circle and text");
    let (l, c, t) = match (
        &s.doc().unwrap().entity(hs[0]).unwrap().kind,
        &s.doc().unwrap().entity(hs[1]).unwrap().kind,
        &s.doc().unwrap().entity(hs[2]).unwrap().kind,
    ) {
        (EntityKind::Leader(l), EntityKind::Circle(c), EntityKind::Text(t)) => (l.clone(), c.clone(), t.clone()),
        other => panic!("not a balloon: {other:?}"),
    };
    assert!(near(l.vertices[0].xy(), Vec2::new(0.0, 0.0)));
    // The leader runs from the arrow to the circle's edge, not its centre.
    assert!(near(l.vertices[1].xy(), Vec2::new(10.0 - c.radius, 0.0)));
    assert!(near(c.center.xy(), Vec2::new(10.0, 0.0)));
    assert!(c.radius > 0.0);
    assert_eq!(t.value, "1");
    assert!(near(t.insert.xy(), Vec2::new(10.0, 0.0)));
    assert_eq!((t.halign, t.valign), (cadcraft_doc::HAlign::Center, cadcraft_doc::VAlign::Middle));
    // The next balloon is 2; a given number jumps and continues from it.
    assert_eq!(s.last_used.partno_next, 2);
    let v = s.execute("partno", &json!({ "arrow": [0.0, 5.0], "balloon": [10.0, 5.0] })).unwrap();
    let t = partno_handles(&v);
    assert_eq!(partno_text(&s, t[2]), "2");
    assert_eq!(s.last_used.partno_next, 3);
    let v = s.execute("partno", &json!({ "arrow": [0.0, 10.0], "balloon": [10.0, 10.0], "number": 9 })).unwrap();
    let t = partno_handles(&v);
    assert_eq!(partno_text(&s, t[2]), "9");
    assert_eq!(s.last_used.partno_next, 10);
}

#[test]
fn partno_repeats_and_takes_a_typed_number() {
    let mut s = Session::new();
    s.start("partno").unwrap();
    s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
    s.input(Input::Point(Vec2::new(10.0, 0.0))).unwrap();
    // A typed whole number is the next balloon's number.
    s.input(Input::Text("7".into())).unwrap();
    s.input(Input::Point(Vec2::new(0.0, 5.0))).unwrap();
    s.input(Input::Point(Vec2::new(10.0, 5.0))).unwrap();
    s.input(Input::Enter).unwrap();
    let texts: Vec<&str> = s
        .doc()
        .unwrap()
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some(t.value.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["1", "7"]);
    assert_eq!(s.doc().unwrap().model.len(), 6, "two balloons of three entities");
    assert_eq!(s.last_used.partno_next, 8);
}

/// One part-number balloon's leader, circle and text, with its arrow point.
fn balloon_of(s: &Session, v: &Value) -> (Handle, Handle, Handle, Vec2) {
    let hs = partno_handles(v);
    assert_eq!(hs.len(), 3);
    let arrow = match &s.doc().unwrap().entity(hs[0]).unwrap().kind {
        EntityKind::Leader(l) => l.vertices[0].xy(),
        other => panic!("not a leader: {other:?}"),
    };
    (hs[0], hs[1], hs[2], arrow)
}

fn center_of(s: &Session, circle: Handle) -> (Vec2, f64) {
    match &s.doc().unwrap().entity(circle).unwrap().kind {
        EntityKind::Circle(c) => (c.center.xy(), c.radius),
        other => panic!("not a circle: {other:?}"),
    }
}

fn leader_ends(s: &Session, leader: Handle) -> (Vec2, Vec2) {
    match &s.doc().unwrap().entity(leader).unwrap().kind {
        EntityKind::Leader(l) => (l.vertices[0].xy(), l.vertices.last().unwrap().xy()),
        other => panic!("not a leader: {other:?}"),
    }
}

fn text_insert(s: &Session, text: Handle) -> Vec2 {
    match &s.doc().unwrap().entity(text).unwrap().kind {
        EntityKind::Text(t) => t.insert.xy(),
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn partno_align_horizontal_moves_circles_and_texts_and_reaims_leaders() {
    let mut s = Session::new();
    let b1 = s.execute("partno", &json!({ "arrow": [0.0, 0.0], "balloon": [10.0, 1.0], "number": 1 })).unwrap();
    let b2 = s.execute("partno", &json!({ "arrow": [0.0, 5.0], "balloon": [12.0, 4.0], "number": 2 })).unwrap();
    let (l1, c1, t1, a1) = balloon_of(&s, &b1);
    let (l2, c2, t2, a2) = balloon_of(&s, &b2);
    let (_, r1) = center_of(&s, c1);
    let (_, r2) = center_of(&s, c2);
    let handles: Vec<String> = partno_handles(&b1).into_iter().chain(partno_handles(&b2)).map(|h| h.hex()).collect();
    let res = s.execute("partno.align", &json!({ "handles": handles, "mode": "horizontal" })).unwrap();
    assert_eq!(res["aligned"], json!(2));
    // No `at`: the mean of the balloon centres' Y (1 and 4 → 2.5).
    assert_eq!(res["reference"], json!(2.5));
    assert!((center_of(&s, c1).0 - Vec2::new(10.0, 2.5)).len() < 1e-9);
    assert!((center_of(&s, c2).0 - Vec2::new(12.0, 2.5)).len() < 1e-9, "X stays");
    assert!((text_insert(&s, t1) - Vec2::new(10.0, 2.5)).len() < 1e-9);
    assert!((text_insert(&s, t2) - Vec2::new(12.0, 2.5)).len() < 1e-9);
    for (leader, circle, arrow, radius) in [(l1, c1, a1, r1), (l2, c2, a2, r2)] {
        let (start, end) = leader_ends(&s, leader);
        let center = center_of(&s, circle).0;
        assert!((start - arrow).len() < 1e-12, "the arrow end stays on the part");
        assert!((end.dist(center) - radius).abs() < 1e-9, "the leader meets the moved rim");
        assert!((start.dist(end) - (start.dist(center) - radius)).abs() < 1e-9, "straight to the rim");
    }
    // One undo restores circles, texts and leaders together.
    s.undo().unwrap();
    assert!((center_of(&s, c1).0 - Vec2::new(10.0, 1.0)).len() < 1e-9);
    assert!((center_of(&s, c2).0 - Vec2::new(12.0, 4.0)).len() < 1e-9);
    assert!((text_insert(&s, t1) - Vec2::new(10.0, 1.0)).len() < 1e-9);
    let (_, end1) = leader_ends(&s, l1);
    assert!((end1.dist(Vec2::new(10.0, 1.0)) - r1).abs() < 1e-9);
}

#[test]
fn partno_align_vertical_uses_the_point_and_a_selected_circle_finds_its_companions() {
    let mut s = Session::new();
    let b1 = s.execute("partno", &json!({ "arrow": [0.0, 0.0], "balloon": [10.0, 1.0], "number": 1 })).unwrap();
    let b2 = s.execute("partno", &json!({ "arrow": [0.0, 5.0], "balloon": [12.0, 4.0], "number": 2 })).unwrap();
    let (l1, c1, t1, _) = balloon_of(&s, &b1);
    let (l2, c2, t2, a2) = balloon_of(&s, &b2);
    // Only the two circles are selected: their texts and leaders still move with them.
    let res = s.execute("partno.align", &json!({ "handles": [c1.hex(), c2.hex()], "mode": "vertical", "at": [50.0, 0.0] })).unwrap();
    assert_eq!(res["aligned"], json!(2));
    assert!((center_of(&s, c1).0 - Vec2::new(50.0, 1.0)).len() < 1e-9, "Y stays");
    assert!((center_of(&s, c2).0 - Vec2::new(50.0, 4.0)).len() < 1e-9);
    assert!((text_insert(&s, t1) - Vec2::new(50.0, 1.0)).len() < 1e-9);
    assert!((text_insert(&s, t2) - Vec2::new(50.0, 4.0)).len() < 1e-9);
    assert!((leader_ends(&s, l2).0 - a2).len() < 1e-12);
    let (_, end1) = leader_ends(&s, l1);
    let (_, r1) = center_of(&s, c1);
    assert!((end1.dist(Vec2::new(50.0, 1.0)) - r1).abs() < 1e-9);
    assert!((leader_ends(&s, l2).1.dist(Vec2::new(50.0, 4.0)) - center_of(&s, c2).1).abs() < 1e-9);
    // Bad parameters and a selection without balloons.
    assert!(s.execute("partno.align", &json!({ "handles": [c1.hex()], "mode": "diagonal" })).is_err());
    s.set_selection(Vec::new());
    let line = s.execute("line", &json!({ "points": [[0, 0], [1, 1]] })).unwrap();
    assert!(s.execute("partno.align", &json!({ "handles": line["handles"], "mode": "horizontal" })).is_err());
}

#[test]
fn partno_align_interactive_selects_direction_and_reference_point() {
    let mut s = Session::new();
    let b1 = s.execute("partno", &json!({ "arrow": [0.0, 0.0], "balloon": [10.0, 1.0], "number": 1 })).unwrap();
    let b2 = s.execute("partno", &json!({ "arrow": [0.0, 5.0], "balloon": [12.0, 4.0], "number": 2 })).unwrap();
    let (_, c1, _, _) = balloon_of(&s, &b1);
    let (_, c2, _, _) = balloon_of(&s, &b2);
    let all: Vec<Handle> = partno_handles(&b1).into_iter().chain(partno_handles(&b2)).collect();
    s.start("partno.align").unwrap();
    assert!(s.prompt_text().contains("Select objects"), "{}", s.prompt_text());
    s.input(Input::Pick(all.clone())).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(s.prompt_text().contains("Select alignment direction"), "{}", s.prompt_text());
    s.input(Input::Keyword("Vertical".into())).unwrap();
    assert!(s.prompt_text().contains("Specify alignment point"), "{}", s.prompt_text());
    s.input(Input::Point(Vec2::new(30.0, 0.0))).unwrap();
    assert!(s.running.is_none());
    assert!((center_of(&s, c1).0 - Vec2::new(30.0, 1.0)).len() < 1e-9);
    assert!((center_of(&s, c2).0 - Vec2::new(30.0, 4.0)).len() < 1e-9);
    // With a pickfirst selection the direction is asked at once; Enter keeps Horizontal and the
    // next Enter aligns to the mean Y. Both circles were left on X = 30 by the vertical align, so
    // the overlap check pushes the second one clear along X instead of stacking them.
    s.set_selection(all);
    s.start("partno.align").unwrap();
    assert!(s.prompt_text().contains("Select alignment direction"), "{}", s.prompt_text());
    s.input(Input::Enter).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(s.running.is_none());
    let (p1, r1) = center_of(&s, c1);
    let (p2, r2) = center_of(&s, c2);
    assert!((p1 - Vec2::new(30.0, 2.5)).len() < 1e-9);
    let min_gap = r1 + r2 + r1.max(r2) * 0.4;
    assert!((p2.y - 2.5).abs() < 1e-9, "same Y: {p2:?}");
    assert!((p2.x - p1.x - min_gap).abs() < 1e-9, "pushed to the minimum gap: {p1:?} {p2:?}");
}

/// The balloon circles and radii of a few placed balloons, with their circles in creation order.
fn balloons_of(s: &Session, vs: &[&Value]) -> Vec<(Handle, Handle, Handle, Vec2)> {
    vs.iter().map(|v| balloon_of(s, v)).collect()
}

/// Every adjacent pair in `centers` (already in order along the line) is clear of one another:
/// its distance is at least the two radii plus the 40% margin.
fn assert_no_overlap(centers: &[(Vec2, f64)]) {
    for w in centers.windows(2) {
        let ((a, ra), (b, rb)) = (w[0], w[1]);
        let min_gap = ra + rb + ra.max(rb) * 0.4;
        assert!(a.dist(b) >= min_gap - 1e-9, "overlap: {a:?} ({ra}) and {b:?} ({rb}), gap {}", a.dist(b));
    }
}

#[test]
fn partno_align_horizontal_spreads_balloons_stacked_on_one_x() {
    let mut s = Session::new();
    let v1 = s.execute("partno", &json!({ "arrow": [0.0, 5.0], "balloon": [10.0, 5.0], "number": 1 })).unwrap();
    let v2 = s.execute("partno", &json!({ "arrow": [1.0, 20.0], "balloon": [10.0, 20.0], "number": 2 })).unwrap();
    let v3 = s.execute("partno", &json!({ "arrow": [2.0, 35.0], "balloon": [10.0, 35.0], "number": 3 })).unwrap();
    let bs = balloons_of(&s, &[&v1, &v2, &v3]);
    let handles: Vec<String> = [&v1, &v2, &v3].iter().flat_map(|v| partno_handles(v)).map(|h| h.hex()).collect();
    let res = s.execute("partno.align", &json!({ "handles": handles, "mode": "horizontal" })).unwrap();
    assert_eq!(res["aligned"], json!(3));
    assert_eq!(res["reference"], json!(20.0), "mean of 5, 20 and 35");
    // All on Y = 20, in X order (equal X broken by the arrow's X), with no two circles overlapping.
    let centers: Vec<(Vec2, f64)> = bs.iter().map(|(_, c, _, _)| center_of(&s, *c)).collect();
    for (p, _) in &centers {
        assert!((p.y - 20.0).abs() < 1e-9, "{p:?}");
    }
    assert!(centers[0].0.x < centers[1].0.x && centers[1].0.x < centers[2].0.x, "{centers:?}");
    assert!((centers[0].0.x - 10.0).abs() < 1e-9, "the first balloon stays at its X");
    assert_no_overlap(&centers);
    // Each number text sits at its circle's centre, and each leader still starts on its part and
    // ends on the moved rim.
    for ((l, c, t, arrow), (p, r)) in bs.iter().zip(&centers) {
        assert!((center_of(&s, *c).0 - *p).len() < 1e-9);
        assert!((text_insert(&s, *t) - *p).len() < 1e-9);
        let (start, end) = leader_ends(&s, *l);
        assert!((start - *arrow).len() < 1e-12, "the arrow end stays on the part");
        assert!((end.dist(*p) - r).abs() < 1e-9, "the leader meets the moved rim");
    }
}

#[test]
fn partno_align_vertical_spreads_balloons_stacked_on_one_y() {
    let mut s = Session::new();
    let v1 = s.execute("partno", &json!({ "arrow": [10.0, 0.0], "balloon": [10.0, 10.0], "number": 1 })).unwrap();
    let v2 = s.execute("partno", &json!({ "arrow": [20.0, 1.0], "balloon": [20.0, 10.0], "number": 2 })).unwrap();
    let v3 = s.execute("partno", &json!({ "arrow": [30.0, 2.0], "balloon": [30.0, 10.0], "number": 3 })).unwrap();
    let bs = balloons_of(&s, &[&v1, &v2, &v3]);
    let handles: Vec<String> = [&v1, &v2, &v3].iter().flat_map(|v| partno_handles(v)).map(|h| h.hex()).collect();
    let res = s.execute("partno.align", &json!({ "handles": handles, "mode": "vertical" })).unwrap();
    assert_eq!(res["aligned"], json!(3));
    assert!((res["reference"].as_f64().unwrap() - 20.0).abs() < 1e-9, "mean of 10, 20 and 30");
    // All on X = 20, in Y order (equal Y broken by the arrow's Y), with no two circles overlapping.
    let centers: Vec<(Vec2, f64)> = bs.iter().map(|(_, c, _, _)| center_of(&s, *c)).collect();
    for (p, _) in &centers {
        assert!((p.x - 20.0).abs() < 1e-9, "{p:?}");
    }
    assert!(centers[0].0.y < centers[1].0.y && centers[1].0.y < centers[2].0.y, "{centers:?}");
    assert!((centers[0].0.y - 10.0).abs() < 1e-9, "the first balloon stays at its Y");
    assert_no_overlap(&centers);
    for ((l, c, t, arrow), (p, r)) in bs.iter().zip(&centers) {
        assert!((center_of(&s, *c).0 - *p).len() < 1e-9);
        assert!((text_insert(&s, *t) - *p).len() < 1e-9);
        let (start, end) = leader_ends(&s, *l);
        assert!((start - *arrow).len() < 1e-12);
        assert!((end.dist(*p) - r).abs() < 1e-9);
    }
}

#[test]
fn partno_align_keeps_balloons_that_already_have_room() {
    let mut s = Session::new();
    // Two balloons all but on top of each other, and a third far down the line.
    let v1 = s.execute("partno", &json!({ "arrow": [0.0, 0.0], "balloon": [10.0, 1.0], "number": 1 })).unwrap();
    let v2 = s.execute("partno", &json!({ "arrow": [1.0, 5.0], "balloon": [10.1, 2.0], "number": 2 })).unwrap();
    let v3 = s.execute("partno", &json!({ "arrow": [2.0, 9.0], "balloon": [50.0, 3.0], "number": 3 })).unwrap();
    let (_, c1, _, _) = balloon_of(&s, &v1);
    let (_, c2, _, _) = balloon_of(&s, &v2);
    let (_, c3, _, _) = balloon_of(&s, &v3);
    let (_, r1) = center_of(&s, c1);
    let (_, r2) = center_of(&s, c2);
    let handles: Vec<String> = [&v1, &v2, &v3].iter().flat_map(|v| partno_handles(v)).map(|h| h.hex()).collect();
    s.execute("partno.align", &json!({ "handles": handles, "mode": "horizontal" })).unwrap();
    let (p1, _) = center_of(&s, c1);
    let (p2, _) = center_of(&s, c2);
    let (p3, _) = center_of(&s, c3);
    // The first stays, the second is pushed just clear of it, the distant third is untouched.
    assert!((p1.x - 10.0).abs() < 1e-9, "{p1:?}");
    let min_gap = r1 + r2 + r1.max(r2) * 0.4;
    assert!((p2.x - (10.0 + min_gap)).abs() < 1e-9, "{p2:?}");
    assert!((p3 - Vec2::new(50.0, 2.0)).len() < 1e-9, "a balloon with room keeps its X: {p3:?}");
    // Aligning again changes nothing: the balloons are already clear of one another.
    let all: Vec<String> = [&v1, &v2, &v3].iter().flat_map(|v| partno_handles(v)).map(|h| h.hex()).collect();
    s.execute("partno.align", &json!({ "handles": all, "mode": "horizontal" })).unwrap();
    assert!((center_of(&s, c1).0 - p1).len() < 1e-9);
    assert!((center_of(&s, c2).0 - p2).len() < 1e-9);
    assert!((center_of(&s, c3).0 - p3).len() < 1e-9);
}
