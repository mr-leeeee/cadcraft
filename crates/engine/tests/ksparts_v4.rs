//! 4차 패치(v4) 통합 테스트: KS 기계요소 4종(O링·홈, 깊은 홈 볼 베어링, 평행 키·키홈, 리테이닝 링) —
//! 블록+속성 삽입, `ksbom` 집계 호환, 중심선·지오메트리 기본값, 나비너트 DIN 315 날개 간극 수정.

use cadcraft_doc::EntityKind;
use cadcraft_engine::Session;
use cadcraft_engine::cmd::ksparts::{
    DrawOptions, MechInput, MechKind, MechView, ORingSeries, ORingService, SnapRingType, SpecialInput, SpecialKind, compute_mech, compute_special,
    default_key_length, find_bearing, find_key, find_oring, find_snapring, scan_bom,
};
use serde_json::json;

fn new_session() -> Session {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    s
}

fn inserts(s: &Session) -> usize {
    s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Insert(_))).count()
}

fn mech_input(kind: MechKind, size: &str, view: MechView) -> MechInput {
    MechInput {
        kind,
        size: size.into(),
        ring_type: SnapRingType::Shaft,
        service: ORingService::Static,
        oring_series: ORingSeries::from_size(size),
        oring_d1: 0.0,
        oring_cs: 0.0,
        oring_compression: 0.25,
        length: 0.0,
        view,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    }
}

#[test]
fn mech_parts_insert_blocks_with_mech_attributes_and_bom() {
    let mut s = new_session();
    let r1 = s.execute("ksparts", &json!({ "category": "mech", "kind": "oring", "size": "P-22A", "at": [0, 0], "material": "NBR" })).unwrap();
    let r2 = s.execute("ksparts", &json!({ "category": "mech", "kind": "bearing", "size": "6204", "at": [80, 0], "material": "SUJ2" })).unwrap();
    let r3 = s.execute("ksparts", &json!({ "category": "mech", "kind": "key", "size": "8×7", "at": [160, 0], "material": "S45C" })).unwrap();
    let r4 = s.execute("ksparts", &json!({ "category": "mech", "kind": "snapring", "size": "S-20", "at": [240, 0], "material": "SK5" })).unwrap();
    assert_eq!(inserts(&s), 4, "one INSERT per mechanical element");
    assert!(r1["blockName"].as_str().unwrap().starts_with("KSP_MECH_"), "{}", r1["blockName"]);
    assert!(r2["blockName"].as_str().unwrap().starts_with("KSP_MECH_6204_"), "{}", r2["blockName"]);
    assert!(r3["blockName"].as_str().unwrap().starts_with("KSP_MECH_"), "{}", r3["blockName"]);
    assert!(r4["blockName"].as_str().unwrap().starts_with("KSP_MECH_S_20_"), "{}", r4["blockName"]);
    for r in [&r1, &r2, &r3, &r4] {
        assert_eq!(r["category"], json!("mech"));
        assert_eq!(r["attribs"]["CATEGORY"], json!("기계요소"));
        assert_eq!(r["attribs"]["KS_STD"].as_str().unwrap().len() > 3, true);
        assert!(!r["attribs"]["PART_NAME"].as_str().unwrap().is_empty());
        assert!(!r["attribs"]["SPEC"].as_str().unwrap().is_empty());
        assert!(r["massKg"].as_f64().unwrap() > 0.0, "mass {}", r["title"]);
    }
    assert_eq!(r1["attribs"]["KS_STD"], json!("KS B 2805 / KS B 2799 (JIS B 2401)"));
    assert!(r1["attribs"]["PART_NAME"].as_str().unwrap().contains("정적"), "static/dynamic note in attributes: {}", r1["attribs"]["PART_NAME"]);
    assert_eq!(r2["attribs"]["KS_STD"], json!("KS B 2023 (ISO 15)"));
    assert_eq!(r2["attribs"]["LENGTH"], json!("14"));
    assert_eq!(r3["attribs"]["KS_STD"], json!("KS B 1311 (JIS B 1301)"));
    assert!(r3["attribs"]["SPEC"].as_str().unwrap().contains("8×7×40"), "{}", r3["attribs"]["SPEC"]);
    assert_eq!(r4["attribs"]["KS_STD"], json!("KS B 1336 (JIS B 2804)"));
    assert!(r4["attribs"]["PART_NAME"].as_str().unwrap().contains("축용"));

    // BOM aggregates the mechanical elements too (only hole/tap blocks are excluded).
    let table = scan_bom(s.doc().unwrap());
    assert_eq!((table.scanned, table.excluded_holes, table.total_qty), (4, 0, 4));
    assert!(table.rows.iter().any(|r| r.part_name.contains("볼 베어링") && r.spec == "6204 (20×47×14)"), "{:?}", table.rows);
    assert!(table.rows.iter().any(|r| r.category == "기계요소" && r.part_name == "평행 키"), "{:?}", table.rows);
    assert!(table.total_mass > 0.1);
}

#[test]
fn mech_kind_without_category_routes_to_mech() {
    let mut s = new_session();
    let r = s.execute("ksparts", &json!({ "kind": "oring", "size": "p-22a" })).unwrap();
    assert_eq!(r["category"], json!("mech"));
    assert_eq!(r["kind"], json!("oring"));
    assert_eq!(r["size"], json!("P-22A"));
    assert_eq!(r["view"], json!("section"), "oring defaults to the groove section");
    assert_eq!(r["service"], json!("static"));
    assert_eq!(r["series"], json!("P"));
    assert_eq!(r["d1"], json!(21.7));
    assert_eq!(r["cs"], json!(3.5));
    assert_eq!(r["grooveWidth"], json!(4.7));
    assert!((r["grooveDepth"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert!((r["grooveDepthPlane"].as_f64().unwrap() - 2.7).abs() < 1e-9);

    let b = s.execute("ksparts", &json!({ "kind": "bearing", "size": "6204" })).unwrap();
    assert_eq!((b["category"].as_str(), b["kind"].as_str()), (Some("mech"), Some("bearing")));
    assert_eq!((b["d"].as_f64(), b["D"].as_f64(), b["B"].as_f64()), (Some(20.0), Some(47.0), Some(14.0)));
    assert!(b["ballCount"].as_u64().unwrap() >= 6 && b["ballDia"].as_f64().unwrap() > 0.0, "schematic balls: {}", b["ballCount"]);

    let k = s.execute("ksparts", &json!({ "kind": "key", "size": "8x7" })).unwrap();
    assert_eq!((k["category"].as_str(), k["kind"].as_str(), k["size"].as_str()), (Some("mech"), Some("key"), Some("8×7")));
    assert_eq!((k["b"].as_f64(), k["h"].as_f64(), k["t1"].as_f64(), k["t2"].as_f64()), (Some(8.0), Some(7.0), Some(4.0), Some(3.3)));
    assert_eq!(k["L"], json!(40.0), "default key length");
    assert_eq!(k["view"], json!("section"));

    let sp = s.execute("ksparts", &json!({ "kind": "snapring", "size": "R-25" })).unwrap();
    assert_eq!((sp["category"].as_str(), sp["kind"].as_str(), sp["ringType"].as_str()), (Some("mech"), Some("snapring"), Some("bore")));
    assert_eq!(sp["view"], json!("front"));
    assert_eq!((sp["d1"].as_f64(), sp["d3"].as_f64(), sp["grooveD"].as_f64()), (Some(25.0), Some(26.5), Some(26.2)));

    // Invalid kind/size are refused with a Korean message.
    assert!(s.execute("ksparts", &json!({ "category": "mech", "kind": "gear", "size": "x" })).is_err());
    assert!(s.execute("ksparts", &json!({ "category": "mech", "kind": "bearing", "size": "9999" })).is_err());
}

#[test]
fn mech_geometry_defaults_centerlines_and_options() {
    // O-ring section: groove section outline + vertical centre line at x = 0; no labels by default.
    let r = find_oring("P-22A").unwrap();
    let mut inp = mech_input(MechKind::ORing, "P-22A", MechView::Section);
    let sec = compute_mech(&inp).unwrap();
    assert!(!sec.drawing.outline.is_empty() && !sec.drawing.center.is_empty());
    assert!(sec.drawing.labels.is_empty() && sec.drawing.dims.is_empty(), "clean defaults");
    assert!(sec.drawing.center.iter().all(|l| l.iter().all(|p| p.x.abs() < 1e-9)), "O-ring section centre line is vertical at x = 0");
    let (min_y, max_y) = sec.drawing.center.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.y), b.max(p.y)));
    assert!(min_y < -r.t_radial() && max_y > 0.0, "centre line spans the groove: {min_y}..{max_y}");

    // include_center = false drops every centre line; dims/title add their layers only when asked.
    inp.options.include_center = false;
    let no_center = compute_mech(&inp).unwrap();
    assert!(no_center.drawing.center.is_empty());
    assert!(!no_center.drawing.outline.is_empty());
    inp.options.include_dims = true;
    inp.options.include_title = true;
    let annot = compute_mech(&inp).unwrap();
    assert!(!annot.drawing.dims.is_empty() && !annot.drawing.labels.is_empty());
    assert!(annot.drawing.center.is_empty(), "no centre lines with include_center=false");
    assert!(annot.drawing.labels.iter().any(|t| t.text.contains("O링")));

    // Bearing front: crosshair through the origin (radial crosshairs) for every centre line pair.
    let b = find_bearing("6204").unwrap();
    let front = compute_mech(&mech_input(MechKind::Bearing, "6204", MechView::Front)).unwrap();
    assert!(!front.drawing.outline.is_empty());
    assert!(front.drawing.center.len() >= 2);
    let (mut has_h, mut has_v) = (false, false);
    for l in &front.drawing.center {
        if l.iter().all(|p| p.y.abs() < 1e-9) && l.iter().any(|p| p.x.abs() > b.od / 2.0) {
            has_h = true;
        }
        if l.iter().all(|p| p.x.abs() < 1e-9) && l.iter().any(|p| p.y.abs() > b.od / 2.0) {
            has_v = true;
        }
    }
    assert!(has_h && has_v, "bearing front radial crosshairs through the centre");
    // Section view: horizontal axis (y = 0) + vertical radial centre line through the balls (x = 0).
    let bsec = compute_mech(&mech_input(MechKind::Bearing, "6204", MechView::Both)).unwrap();
    let has_axis = bsec.drawing.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9) && l.iter().any(|p| p.x.abs() > b.b / 2.0 + 0.5));
    let has_radial = bsec.drawing.center.iter().any(|l| l.iter().all(|p| p.x.abs() < 1e-9) && l.iter().any(|p| p.y.abs() > b.od / 2.0));
    assert!(has_axis && has_radial, "bearing section axis + radial centre line");
    assert!(bsec.drawing.bounds.max.x > b.od, "both views are side by side");

    // Key section: crosshair at the shaft centre; the key spans b × h in the groove (t1 below the top).
    let k = find_key("8×7").unwrap();
    let mut kinp = mech_input(MechKind::Key, "8×7", MechView::Section);
    kinp.length = default_key_length(k);
    let ksec = compute_mech(&kinp).unwrap();
    let has_h = ksec.drawing.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9) && l.iter().any(|p| p.x.abs() > k.d_max / 2.0));
    let has_v = ksec.drawing.center.iter().any(|l| l.iter().all(|p| p.x.abs() < 1e-9) && l.iter().any(|p| p.y.abs() > k.d_max / 2.0));
    assert!(has_h && has_v, "key section centre cross");
    let r = k.d_max / 2.0;
    assert!(
        ksec.drawing.outline.iter().flatten().any(|p| (p.x.abs() - k.b / 2.0).abs() < 1e-9 && (p.y - (r - k.t1)).abs() < 1e-9),
        "key bottom at r − t1"
    );
    assert!(
        ksec.drawing.outline.iter().flatten().any(|p| (p.x.abs() - k.b / 2.0).abs() < 1e-9 && (p.y - (r + k.t2)).abs() < 1e-9),
        "hub keyway top at r + t2"
    );
    // Plan view: round-ended key of overall length L, horizontal axis + vertical key centre line.
    let kplan = compute_mech(&mech_input(MechKind::Key, "8×7", MechView::Both)).unwrap();
    let plan_h = kplan.drawing.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9) && l.iter().any(|p| p.x.abs() > kplan.length / 2.0));
    assert!(plan_h, "key plan shaft axis");
    // Key length warn outside the recommended range, error for non-positive.
    kinp.length = 5.0;
    let short = compute_mech(&kinp).unwrap();
    assert_eq!(short.verdict.key(), "warn");
    kinp.length = 0.0;
    assert!((compute_mech(&kinp).unwrap().length - default_key_length(k)).abs() < 1e-9, "L=0 uses the table default");
    kinp.length = -3.0;
    assert!(compute_mech(&kinp).is_err());

    // Snap ring: centre cross at the origin and two lug holes; only the front view is offered.
    let srow = find_snapring(SnapRingType::Shaft, "S-20").unwrap();
    let ring = compute_mech(&mech_input(MechKind::SnapRing, "S-20", MechView::Section)).unwrap();
    assert_eq!(ring.input.view, MechView::Front, "snap ring is drawn in the front view only");
    let rg_h = ring.drawing.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9) && l.iter().any(|p| p.x.abs() > srow.d3 / 2.0));
    let rg_v = ring.drawing.center.iter().any(|l| l.iter().all(|p| p.x.abs() < 1e-9) && l.iter().any(|p| p.y.abs() > srow.d3 / 2.0));
    assert!(rg_h && rg_v, "snap ring centre cross");
    // Lug hole circles: two small closed outlines of radius d5/2 away from the centre.
    let hole_r = srow.d5 / 2.0;
    let holes: Vec<_> = ring
        .drawing
        .outline
        .iter()
        .filter(|l| {
            let xs: Vec<f64> = l.iter().map(|p| p.x).collect();
            let ys: Vec<f64> = l.iter().map(|p| p.y).collect();
            let w = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min);
            let h = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - ys.iter().cloned().fold(f64::INFINITY, f64::min);
            (w - 2.0 * hole_r).abs() < 0.05 && (h - 2.0 * hole_r).abs() < 0.05
        })
        .collect();
    assert_eq!(holes.len(), 2, "two lug holes (front view)");
    // Bore ring renders as well and has a crosshair.
    let bore = compute_mech(&mech_input(MechKind::SnapRing, "R-25", MechView::Front)).unwrap();
    assert!(!bore.drawing.outline.is_empty() && !bore.drawing.center.is_empty());

    // Rotation turns the drawing about the insertion point.
    let mut rot = mech_input(MechKind::Bearing, "6204", MechView::Front);
    rot.rotation_deg = 90.0;
    let turned = compute_mech(&rot).unwrap();
    assert!(turned.drawing.bounds.max.y > 23.0, "rotated bearing extends up the +y axis");
}

#[test]
fn wingnut_din315_wings_attach_to_the_body_without_a_gap() {
    // M10: body half width m/2 = 6 mm, old wing root sat at d2/2 = 10 mm (4 mm gap).
    let res = compute_special(&SpecialInput {
        kind: SpecialKind::WingNut,
        size: "M10".into(),
        length: 0.0,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    })
    .unwrap();
    let m_half = res.part.m.unwrap() / 2.0;
    // The wing outlines are the closed polylines that reach the wing span e/2.
    let e_half = res.part.e.unwrap() / 2.0;
    let wings: Vec<&Vec<cadcraft_geom::Vec2>> = res.drawing.outline.iter().filter(|l| l.iter().any(|p| (p.x.abs() - e_half).abs() < 1e-6)).collect();
    assert_eq!(wings.len(), 2, "two wing outlines");
    for w in wings {
        let root: Vec<_> = w.iter().filter(|p| p.x.abs() <= m_half + 1e-6).collect();
        assert!(!root.is_empty(), "wing root reaches the body edge x = ±m/2 = {m_half}: {w:?}");
        assert!(root.iter().any(|p| (p.x.abs() - m_half).abs() < 1e-6), "wing root sits exactly on the body side: {w:?}");
        assert!(w.iter().all(|p| p.x.abs() <= e_half + 1e-6), "wing stays inside span e");
    }
    // No wing outline vertex in the old gap band (m/2, d2/2) at the root side.
    let d2_half = res.part.dk.unwrap() / 2.0;
    assert!(d2_half > m_half + 1.0, "M10 body is narrower than the boss diameter (the bug condition)");
    for l in &res.drawing.outline {
        let reaches_span = l.iter().any(|p| (p.x.abs() - e_half).abs() < 1e-6);
        if reaches_span {
            assert!(!l.iter().any(|p| p.x.abs() > m_half + 1e-6 && p.x.abs() < d2_half - 1e-6), "no wing line inside the old gap: {l:?}");
        }
    }
}
