//! 5차 패치(v5) 통합 테스트:
//! - 설계 계산기 7탭(볼트·축·평행 키·베어링·평기어·V벨트·스프링)을 교과서 손계산과 대조하고,
//!   `kscalc` 명령의 요약표 삽입을 확인한다.
//! - `detailview`(ksdetail): 클리핑·확대, 지시 원·라벨·표제, `KSP_DETAIL` 레이어,
//!   DIMLFAC = 1/S 자동 보정(새 치수는 1:1 mm 로 표시, 기존 치수는 그대로).

use std::f64::consts::PI;

use cadcraft_doc::{EntityKind, LwPolyline};
use cadcraft_engine::Session;
use cadcraft_engine::cmd::ksparts::{
    CalcTab, DetailShape, DetailWindow, Verdict, bearing_rating, build_detail, calc_table_drawing, compute_calc_json, parse_detail_params, scan_bom,
};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::json;

fn new_session() -> Session {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    s
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
}

fn model_len(s: &Session) -> usize {
    s.doc().unwrap().model.iter().count()
}

fn layer_len(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(layer)).count()
}

#[test]
fn calc_tabs_match_textbook_hand_calculations() {
    // 1 · Bolt M12 8.8, K = 0.2, T = 50 N·m: F = 20.833 kN, As = 84.27 mm², σ = 247.2 MPa, n = 2.59.
    let r = compute_calc_json(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "K": 0.2, "T": 50 })).unwrap();
    assert_eq!(r.tab, CalcTab::Bolt);
    close(r.values["preloadKN"].as_f64().unwrap(), 50_000.0 / (0.2 * 12.0 * 1000.0), 1e-9);
    let as_mm2 = PI / 4.0 * ((12.0 - 0.649519 * 1.75 + 12.0 - 1.226869 * 1.75) / 2.0_f64).powi(2);
    close(r.values["stressArea"].as_f64().unwrap(), as_mm2, 1e-9);
    close(as_mm2, 84.27, 0.05);
    close(r.values["sigmaT"].as_f64().unwrap(), 20_833.333 / as_mm2, 0.02);
    close(r.values["safetyFactor"].as_f64().unwrap(), 640.0 / (20_833.333 / as_mm2), 0.01);
    assert_eq!(r.verdict, Verdict::Ok);
    // Shear V adds 3τ² to von Mises.
    let rv = compute_calc_json(&json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "T": 50, "V": 20 })).unwrap();
    let st = 20_833.333 / as_mm2;
    let tau = 20_000.0 / as_mm2;
    close(rv.values["sigmaVm"].as_f64().unwrap(), (st * st + 3.0 * tau * tau).sqrt(), 0.02);
    assert_eq!(rv.values["sigmaT"], r.values["sigmaT"]);

    // 2 · Shaft 15 kW, 1200 rpm, M = 300 N·m, τa = 44 MPa: T = 119.375, Te = 322.9 N·m, d_min = 33.5 mm.
    let sh = compute_calc_json(&json!({ "tab": "shaft", "P": 15, "N": 1200, "M": 300, "tauA": 44, "d": 40 })).unwrap();
    let t: f64 = 9550.0 * 15.0 / 1200.0;
    let te = (t * t + 300.0 * 300.0).sqrt();
    close(sh.values["torqueNm"].as_f64().unwrap(), t, 1e-9);
    close(sh.values["equivTorqueNm"].as_f64().unwrap(), te, 1e-9);
    close(sh.values["dMinMm"].as_f64().unwrap(), (16.0 * te * 1000.0 / (PI * 44.0)).cbrt(), 1e-9);
    close(sh.values["dMinMm"].as_f64().unwrap(), 33.5, 0.1);
    let tau40 = 16.0 * te * 1000.0 / (PI * 40.0_f64.powi(3));
    close(sh.values["tauActualMPa"].as_f64().unwrap(), tau40, 1e-9);
    close(sh.values["safetyFactor"].as_f64().unwrap(), 44.0 / tau40, 1e-9);
    assert_eq!(sh.verdict, Verdict::Ok);

    // 3 · Parallel key d = 40 → 12×8, L = 40, T = 119.4 N·m: Ft = 5970 N, τ = 12.4 MPa, σb = 37.3 MPa, L_min = 13.0 mm.
    let key = compute_calc_json(&json!({ "tab": "key", "T": 119.4, "d": 40, "L": 40 })).unwrap();
    assert_eq!(key.values["keySize"], json!("12×8"));
    let ft = 2.0 * 119_400.0 / 40.0;
    close(key.values["tangentialForceN"].as_f64().unwrap(), ft, 1e-9);
    close(key.values["tauMPa"].as_f64().unwrap(), ft / (12.0 * 40.0), 1e-9);
    close(key.values["sigmaBearingMPa"].as_f64().unwrap(), ft / (4.0 * 40.0), 1e-9);
    close(key.values["lMinShearMm"].as_f64().unwrap(), ft / (12.0 * 66.0), 1e-9);
    close(key.values["lMinBearingMm"].as_f64().unwrap(), ft / (4.0 * 115.0), 1e-9);
    close(key.values["lMinMm"].as_f64().unwrap(), ft / (4.0 * 115.0), 1e-9);
    assert_eq!(key.verdict, Verdict::Ok);

    // 4 · Bearing 6204 (Cr 14.1 kN, C0r 6.6 kN), Fr = 2 kN, fd = 1.2, N = 1450: Pd = 2.4 kN, L10 = 202.6, L10h = 2329 h.
    let br =
        compute_calc_json(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 2.0, "Fa": 0.0, "fd": 1.2, "N": 1450, "targetHours": 20000 })).unwrap();
    assert_eq!(bearing_rating("6204").unwrap().c, 14.1);
    assert_eq!(bearing_rating("6204").unwrap().c0, 6.6);
    let l10 = (14.1_f64 / 2.4).powi(3);
    let l10h = 1_000_000.0 / (60.0 * 1450.0) * l10;
    close(br.values["L10"].as_f64().unwrap(), l10, 1e-6);
    close(br.values["L10h"].as_f64().unwrap(), l10h, 1e-3);
    close(l10h, 2329.0, 2.0);
    assert_eq!(br.verdict, Verdict::Ng, "2329 h < 20000 h target");
    // Same bearing with a 2000 h target passes.
    let br_ok = compute_calc_json(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 2.0, "fd": 1.2, "N": 1450, "targetHours": 2000 })).unwrap();
    assert_eq!(br_ok.verdict, Verdict::Ok);
    // Axial: Fa/C0 = 1/6.6 = 0.1515 → e≈0.327, Y≈1.35; P = 0.56·1 + Y·1.
    let ax = compute_calc_json(&json!({ "tab": "bearing", "bearing": "6204", "Fr": 1.0, "Fa": 1.0, "fd": 1.0, "N": 1450 })).unwrap();
    let x = 1.0 / 6.6;
    let tt = (x - 0.11) / (0.17 - 0.11);
    let y = 1.45 + (1.31 - 1.45) * tt;
    close(ax.values["Y"].as_f64().unwrap(), y, 1e-9);
    close(ax.values["P"].as_f64().unwrap(), 0.56 * 1.0 + y * 1.0, 1e-9);

    // 5 · Spur gear m = 2, z1 = 20, z2 = 40, b = 20, T = 50 N·m: d1 = 40, da1 = 44, df1 = 35, a = 60, i = 2,
    //     Ft = 2500 N, Y = 0.3405, σ = 183.6 MPa > 76 → NG.
    let g = compute_calc_json(&json!({ "tab": "gear", "m": 2, "z1": 20, "z2": 40, "alpha": 20, "b": 20, "T": 50 })).unwrap();
    assert_eq!(g.values["d1"], json!(40.0));
    assert_eq!(g.values["d2"], json!(80.0));
    assert_eq!(g.values["da1"], json!(44.0));
    assert_eq!(g.values["da2"], json!(84.0));
    assert_eq!(g.values["df1"], json!(35.0));
    assert_eq!(g.values["df2"], json!(75.0));
    assert_eq!(g.values["centerDistance"], json!(60.0));
    assert_eq!(g.values["ratio"], json!(2.0));
    let y_lewis = 0.484 - 2.87 / 20.0;
    close(g.values["lewisY1"].as_f64().unwrap(), y_lewis, 1e-12);
    close(g.values["bendingMPa"].as_f64().unwrap(), 2500.0 / (20.0 * 2.0 * y_lewis), 1e-9);
    assert_eq!(g.verdict, Verdict::Ng);
    let g_ok = compute_calc_json(&json!({ "tab": "gear", "m": 4, "z1": 25, "z2": 50, "b": 50, "T": 50, "material": "SCM440" })).unwrap();
    assert_eq!(g_ok.verdict, Verdict::Ok);

    // 6 · V-belt A, D1 = 100, D2 = 200, C = 300, N1 = 1450: L = 1079.57 mm, θ1 = 160.8°, v = 7.59 m/s, i = 2.
    let vb = compute_calc_json(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "C": 300, "N1": 1450 })).unwrap();
    let l = 2.0 * 300.0 + PI * 300.0 / 2.0 + 100.0_f64.powi(2) / (4.0 * 300.0);
    let theta = 180.0 - 2.0 * (100.0_f64 / 600.0).asin().to_degrees();
    close(vb.values["L"].as_f64().unwrap(), l, 1e-9);
    close(l, 1079.57, 0.02);
    close(vb.values["theta1Deg"].as_f64().unwrap(), theta, 1e-9);
    close(theta, 160.8, 0.05);
    close(vb.values["beltSpeed"].as_f64().unwrap(), PI * 100.0 * 1450.0 / 60000.0, 1e-9);
    close(vb.values["ratio"].as_f64().unwrap(), 2.0, 1e-12);
    close(vb.values["N2"].as_f64().unwrap(), 725.0, 1e-9);
    assert_eq!(vb.verdict, Verdict::Ok);
    // Solving C from L recovers 300 mm.
    let solved = compute_calc_json(&json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "L": l, "N1": 1450 })).unwrap();
    close(solved.values["C"].as_f64().unwrap(), 300.0, 1e-9);
    // Section minimum pulley diameter warns (A min 71 mm).
    let small = compute_calc_json(&json!({ "tab": "vbelt", "section": "A", "D1": 63, "D2": 125, "C": 300, "N1": 900 })).unwrap();
    assert_eq!(small.verdict, Verdict::Warn);
}

#[test]
fn calc_spring_tab_matches_hand_calculations() {
    // 7 · Compression SWP-B d=2, D=20, Na=10, L0=80, closed & ground, δ=15:
    //     k=1.9625 N/mm, Hs=26, P=29.4375 N, τ=214.6 MPa, n=4.21 (KS B 2402 / Wahl via cmd::spring).
    let c = compute_calc_json(&json!({ "tab": "spring", "kind": "compression", "d": 2, "D": 20, "Na": 10, "L0": 80, "delta": 15 })).unwrap();
    assert_eq!(c.tab, CalcTab::Spring);
    let kw = (4.0 * 10.0 - 1.0) / (4.0 * 10.0 - 4.0) + 0.615 / 10.0;
    close(c.values["k"].as_f64().unwrap(), 78500.0 * 16.0 / (8.0 * 10.0 * 8000.0), 1e-9);
    close(c.values["Hs"].as_f64().unwrap(), 26.0, 1e-9);
    let p = 1.9625 * 15.0;
    let tau = kw * 8.0 * p * 20.0 / (PI * 8.0);
    close(c.values["tauMPa"].as_f64().unwrap(), tau, 1e-9);
    close(c.values["safety"].as_f64().unwrap(), 0.45 * 2010.0 / tau, 1e-9);
    assert_eq!(c.verdict, Verdict::Ok);

    // Tension: P = Fi + k·δ = 10 + 29.4375 = 39.4375 N; τ=287.4 MPa; n=3.15.
    let t = compute_calc_json(&json!({ "tab": "spring", "kind": "tension", "d": 2, "D": 20, "Na": 10, "Fi": 10, "delta": 15 })).unwrap();
    let tp = 10.0 + 1.9625 * 15.0;
    close(t.values["P"].as_f64().unwrap(), tp, 1e-9);
    close(t.values["tauMPa"].as_f64().unwrap(), kw * 8.0 * tp * 20.0 / (PI * 8.0), 1e-9);
    assert_eq!(t.verdict, Verdict::Ok);

    // Torsion: kθ = 206000·16/(64·20·10) = 257.5 N·mm/rad; θ=90° -> M=404.49 N·mm; σ=556.4 MPa; n=1.81.
    let r = compute_calc_json(&json!({ "tab": "spring", "kind": "torsion", "d": 2, "D": 20, "Na": 10, "theta": 90 })).unwrap();
    let k_rad = 206_000.0 * 16.0 / (64.0 * 20.0 * 10.0);
    close(r.values["kRad"].as_f64().unwrap(), k_rad, 1e-9);
    let m = k_rad * 90.0_f64.to_radians();
    let ki = (4.0 * 100.0 - 10.0 - 1.0) / (4.0 * 10.0 * 9.0);
    close(r.values["sigmaMPa"].as_f64().unwrap(), ki * 32.0 * m / (PI * 8.0), 1e-9);
    assert_eq!(r.verdict, Verdict::Ok);
}

#[test]
fn kscalc_command_inserts_a_clean_summary_table_on_the_drawing() {
    let mut s = new_session();
    // Compute only: the drawing is not changed.
    let before = model_len(&s);
    let r = s.execute("kscalc", &json!({ "tab": "key", "T": 119.4, "d": 40, "L": 40 })).unwrap();
    assert_eq!(r["tab"], json!("key"));
    assert_eq!(r["verdict"], json!("ok"));
    assert_eq!(r["title"].as_str().unwrap(), "평행 키 검토 — 12×8×40 · d 40");
    assert!(r["inputs"].as_array().unwrap().len() >= 6 && r["results"].as_array().unwrap().len() >= 8);
    assert!(r["checks"].as_array().unwrap().iter().any(|c| c["id"] == json!("key_shear") && c["verdict"] == json!("ok")));
    assert_eq!(model_len(&s), before, "no `at` → no entities inserted");

    // With `at`: the table entities are inserted around the top-left corner.
    let r2 = s.execute("kscalc", &json!({ "tab": "bolt", "size": "M12", "grade": "8.8", "T": 50, "at": [0, 0], "textHeight": 3.0 })).unwrap();
    let handles = r2["handles"].as_array().unwrap();
    assert!(handles.len() > 20, "table handles: {}", handles.len());
    assert!(layer_len(&s, "KSP_OUTLINE") > 0 && layer_len(&s, "KSP_TEXT") > 0);
    // The title, column headers, a value and the verdict are on KSP_TEXT.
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
    assert!(texts.iter().any(|t| t.contains("볼트 체결력 계산 — M12 · 8.8")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "항목") && texts.iter().any(|t| t == "값"));
    assert!(texts.iter().any(|t| t == "입력") && texts.iter().any(|t| t == "계산 결과"));
    assert!(texts.iter().any(|t| t == "판정") && texts.iter().any(|t| t == "OK"));
    assert!(texts.iter().any(|t| t.contains("mm²")), "stress area value: {texts:?}");
    // The table is loose entities (no INSERT blocks) so the KS BOM scan ignores it.
    let bom = scan_bom(s.doc().unwrap());
    assert_eq!((bom.scanned, bom.rows.len()), (0, 0));
    // Table bounds: the table grows right and down from the given top-left corner.
    let b = r2["tableBounds"].as_array().unwrap();
    assert!(b[2].as_f64().unwrap() > b[0].as_f64().unwrap() && b[3].as_f64().unwrap() > b[1].as_f64().unwrap(), "{b:?}");

    // Invalid tab / impossible input are refused with a Korean message.
    assert!(s.execute("kscalc", &json!({ "tab": "nope" })).is_err());
    assert!(s.execute("kscalc", &json!({ "tab": "bearing", "bearing": "9999", "Fr": 1 })).is_err());
    assert!(s.execute("kscalc", &json!({ "tab": "vbelt", "section": "A", "D1": 100, "D2": 200, "L": 50 })).is_err());
    // Every tab's summary table builds cleanly as a drawing at text height 3.
    for tab in CalcTab::ALL {
        let res = match tab {
            CalcTab::Bolt => compute_calc_json(&json!({ "tab": "bolt" })).unwrap(),
            CalcTab::Shaft => compute_calc_json(&json!({ "tab": "shaft" })).unwrap(),
            CalcTab::Key => compute_calc_json(&json!({ "tab": "key" })).unwrap(),
            CalcTab::Bearing => compute_calc_json(&json!({ "tab": "bearing" })).unwrap(),
            CalcTab::Gear => compute_calc_json(&json!({ "tab": "gear" })).unwrap(),
            CalcTab::Vbelt => compute_calc_json(&json!({ "tab": "vbelt" })).unwrap(),
            CalcTab::Spring => compute_calc_json(&json!({ "tab": "spring" })).unwrap(),
            CalcTab::Duct => compute_calc_json(&json!({ "tab": "duct" })).unwrap(),
        };
        let d = calc_table_drawing(&res, 3.0).unwrap();
        assert!(d.check_finite().is_ok(), "{tab:?} table finite");
        assert!(!d.outline.is_empty() && d.labels.len() > 10, "{tab:?} table contents");
        assert!(d.labels.iter().any(|t| t.text.contains(res.verdict.label())), "{tab:?} verdict row");
    }
}

#[test]
fn detailview_clips_scales_and_sets_dimlfac_on_new_dimensions() {
    let mut s = new_session();
    // Source geometry around the source region [0,0], radius 10:
    //  - horizontal line from (-20,0) to (20,0) → clipped to (-10,0)..(10,0) → scaled ×2 about target (60,0): 40..80.
    //  - small vertical line (0,-4)..(0,4) → scaled: (60,-8)..(60,8).
    //  - line entirely outside (30,30)..(40,40) → dropped.
    //  - circle r=3 at (0,0) inside → scaled circle r=6 at (60,0).
    //  - closed rectangle (-2,-2)..(2,2) inside → scaled box 4×4 → 8×8 around (60,0).
    s.add_entity_on(EntityKind::Line(cadcraft_doc::Line { a: Vec2::new(-20.0, 0.0).to3(0.0), b: Vec2::new(20.0, 0.0).to3(0.0) }), Some("0")).unwrap();
    s.add_entity_on(EntityKind::Line(cadcraft_doc::Line { a: Vec2::new(0.0, -4.0).to3(0.0), b: Vec2::new(0.0, 4.0).to3(0.0) }), Some("0")).unwrap();
    s.add_entity_on(EntityKind::Line(cadcraft_doc::Line { a: Vec2::new(30.0, 30.0).to3(0.0), b: Vec2::new(40.0, 40.0).to3(0.0) }), Some("0"))
        .unwrap();
    s.add_entity_on(EntityKind::Circle(cadcraft_doc::Circle { center: Vec2::new(0.0, 0.0).to3(0.0), radius: 3.0 }), Some("0")).unwrap();
    let vs = vec![Vec2::new(-2.0, -2.0), Vec2::new(2.0, -2.0), Vec2::new(2.0, 2.0), Vec2::new(-2.0, 2.0)].into_iter().map(PolyVertex::new).collect();
    s.add_entity_on(EntityKind::LwPolyline(LwPolyline { vertices: vs, closed: true, const_width: 0.0, elevation: 0.0, plinegen: false }), Some("0"))
        .unwrap();
    // A pre-existing 1:1 dimension keeps the Standard style after the detail view is made.
    s.execute("dimlinear", &json!({ "p1": [0, -6], "p2": [10, -6], "at": [5, -10] })).unwrap();

    let before = model_len(&s);
    let r = s.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [60, 0], "scale": 2, "label": "A" })).unwrap();
    assert_eq!(r["label"], json!("A"));
    assert_eq!(r["scale"], json!(2.0));
    assert_eq!(r["scaleLabel"], json!("2:1"));
    assert_eq!(r["title"], json!("상세 A (2:1)"));
    assert_eq!(r["dimlfac"], json!(0.5));
    assert_eq!(r["dimStyle"], json!("KS_DETAIL_A_2_1"));
    assert_eq!(r["window"], json!({ "kind": "circle", "radius": 10.0 }));
    assert_eq!(r["sourceShapes"], json!(5), "geometry only (dimension skipped; the outside line is still a source shape)");
    // Scaled shapes: clipped horizontal line, vertical line, circle, closed box, (the outside line clips to nothing).
    let scaled = r["scaledShapes"].as_u64().unwrap();
    assert!(scaled >= 4, "scaled shapes: {scaled}");
    assert!(model_len(&s) > before + 10);

    let d = s.doc().unwrap();
    // New dedicated layer holds the scaled geometry and the boundary.
    assert!(d.layer("KSP_DETAIL").is_some());
    let detail_entities: Vec<_> = d.model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case("KSP_DETAIL")).collect();
    assert!(detail_entities.len() >= 5);
    // The clipped horizontal line runs from x = 40 to 80 at y = 0 (length 40 = 20 true mm × 2).
    let has_h = detail_entities.iter().any(|e| match &e.kind {
        EntityKind::Line(l) => {
            let (a, b) = (l.a.xy(), l.b.xy());
            ((a.x - 40.0).abs() < 1e-6 && (b.x - 80.0).abs() < 1e-6 || (a.x - 80.0).abs() < 1e-6 && (b.x - 40.0).abs() < 1e-6)
                && a.y.abs() < 1e-6
                && b.y.abs() < 1e-6
        }
        _ => false,
    });
    assert!(has_h, "clipped + scaled horizontal line at 40..80");
    // Scaled circle r = 3 × 2 = 6 at (60,0).
    assert!(
        detail_entities.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if (c.center.x - 60.0).abs() < 1e-6 && c.radius.abs() - 6.0 < 1e-6))
    );
    // Boundary circle radius 10 × 2 = 20 at (60,0) also on KSP_DETAIL.
    assert!(
        detail_entities.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if (c.center.x - 60.0).abs() < 1e-6 && c.radius.abs() - 20.0 < 1e-6))
    );
    // Callout circle on the source: radius 10 at (0,0) on KSP_DIM.
    let dim_entities: Vec<_> = d.model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case("KSP_DIM")).collect();
    assert!(dim_entities.iter().any(|e| matches!(&e.kind, EntityKind::Circle(c) if c.center.x.abs() < 1e-6 && (c.radius - 10.0).abs() < 1e-6)));
    // Label A and title are on KSP_TEXT.
    let text_values: Vec<String> = d
        .model
        .iter()
        .filter(|e| e.common.layer.eq_ignore_ascii_case("KSP_TEXT"))
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert!(text_values.iter().any(|t| t == "A"), "{text_values:?}");
    assert!(text_values.iter().any(|t| t == "상세 A (2:1)"), "{text_values:?}");
    // The outside line was not copied.
    assert!(
        !detail_entities.iter().any(|e| match &e.kind {
            EntityKind::Line(l) => l.a.xy().x > 120.0 || l.b.xy().x > 120.0,
            _ => false,
        }),
        "outside geometry is clipped away"
    );

    // DIMLFAC: new KS_DETAIL_A_2_1 style with linearFactor 0.5 is current, and the header DIMLFAC is 0.5.
    assert_eq!(d.header.str("DIMSTYLE", ""), "KS_DETAIL_A_2_1");
    close(d.header.f64("DIMLFAC", 0.0), 0.5, 1e-12);
    let st = d.dim_style("KS_DETAIL_A_2_1").expect("detail dim style").clone();
    close(st.linear_factor, 0.5, 1e-12);
    assert_eq!(d.dim_style("Standard").unwrap().linear_factor, 1.0, "the base style itself is untouched");
    // A new dimension drawn on the detail view (20 drawing units = 10 true mm at 2:1) shows 10.
    s.execute("dimlinear", &json!({ "p1": [40, 0], "p2": [60, 0], "at": [50, 12] })).unwrap();
    let d = s.doc().unwrap();
    let dims: Vec<_> = d
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Dimension(dm) => Some(dm.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(dims.len(), 2);
    let old = dims.iter().find(|dm| (dm.measurement - 10.0).abs() < 1e-9 || (dm.measurement - 10.0).abs() < 1e-6).expect("old 1:1 dimension");
    assert_eq!(old.style, "Standard", "older dimension keeps its style");
    let new_dim = dims.iter().find(|dm| dm.style == "KS_DETAIL_A_2_1").expect("new dimension takes the detail style");
    close(new_dim.measurement, 20.0, 1e-9);
    let eff = st.with_overrides(&new_dim.overrides);
    close(eff.linear_factor_in(false), 0.5, 1e-12);
    // 20 drawing units × DIMLFAC 0.5 = true 10 mm (same formatting as a 10 mm measurement at 1:1).
    let mut unit = st.clone();
    unit.linear_factor = 1.0;
    let shown = cadcraft_render::format_linear_value(new_dim.measurement, &eff);
    let expected = cadcraft_render::format_linear_value(10.0, &unit);
    assert_eq!(shown, expected, "20 drawing units × DIMLFAC 0.5 shows as 10 mm: {shown}");
    close(shown.parse::<f64>().unwrap(), 10.0, 1e-9);
    assert_ne!(shown, cadcraft_render::format_linear_value(new_dim.measurement, &unit), "DIMLFAC was actually applied");

    // The detail view itself is excluded when making another detail view (no recursive copying).
    let shapes_before = r["sourceShapes"].as_u64().unwrap();
    let r2 = s.execute("detailview", &json!({ "source": [0, 0], "radius": 10, "target": [150, 0], "scale": "5:1", "label": "B" })).unwrap();
    assert_eq!(r2["sourceShapes"].as_u64().unwrap(), shapes_before, "KSP_DETAIL/KSP_DIM/KSP_TEXT entities are not source shapes");
    assert_eq!(r2["dimlfac"], json!(0.2));
    assert_eq!(r2["dimStyle"], json!("KS_DETAIL_B_5_1"));
    close(s.doc().unwrap().header.f64("DIMLFAC", 0.0), 0.2, 1e-12);
}

#[test]
fn detailview_rect_window_and_validation() {
    let mut s = new_session();
    // A 20×10 rectangle window centered at (0,0), scale 3, target (80,0): boundary box 60×30 on KSP_DETAIL.
    s.add_entity_on(EntityKind::Line(cadcraft_doc::Line { a: Vec2::new(-30.0, 0.0).to3(0.0), b: Vec2::new(30.0, 0.0).to3(0.0) }), Some("0")).unwrap();
    let r = s
        .execute(
            "detailview",
            &json!({ "source": [0, 0], "width": 20, "height": 10, "target": [80, 0], "scale": 3, "label": "B", "textHeight": 4.0 }),
        )
        .unwrap();
    assert_eq!(r["window"], json!({ "kind": "rect", "width": 20.0, "height": 10.0 }));
    assert_eq!(r["title"], json!("상세 B (3:1)"));
    assert_eq!(r["dimlfac"], json!(1.0 / 3.0));
    assert_eq!(r["dimStyle"], json!("KS_DETAIL_B_3_1"));
    let d = s.doc().unwrap();
    // Clipped line: x = −10..10 (window ±10) → scaled ×3 → 50..110 at y = 0.
    assert!(d.model.iter().any(|e| match &e.kind {
        EntityKind::Line(l) => {
            let (a, b) = (l.a.xy(), l.b.xy());
            ((a.x - 50.0).abs() < 1e-6 && (b.x - 110.0).abs() < 1e-6 || (a.x - 110.0).abs() < 1e-6 && (b.x - 50.0).abs() < 1e-6)
                && a.y.abs() < 1e-6
                && b.y.abs() < 1e-6
                && e.common.layer.eq_ignore_ascii_case("KSP_DETAIL")
        }
        _ => false,
    }));
    // Boundary box: a closed polyline spanning x = 50..110 and y = −15..15 on KSP_DETAIL.
    let boundary = d.model.iter().find_map(|e| match &e.kind {
        EntityKind::LwPolyline(pl) if pl.closed && e.common.layer.eq_ignore_ascii_case("KSP_DETAIL") => {
            let xs: Vec<f64> = pl.vertices.iter().map(|v| v.p.x).collect();
            let ys: Vec<f64> = pl.vertices.iter().map(|v| v.p.y).collect();
            let (minx, maxx) = (xs.iter().cloned().fold(f64::INFINITY, f64::min), xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            let (miny, maxy) = (ys.iter().cloned().fold(f64::INFINITY, f64::min), ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            ((minx - 50.0).abs() < 1e-6 && (maxx - 110.0).abs() < 1e-6 && (miny + 15.0).abs() < 1e-6 && (maxy - 15.0).abs() < 1e-6)
                .then_some(pl.clone())
        }
        _ => None,
    });
    assert!(boundary.is_some(), "scaled boundary box 60×30 at (80,0)");

    // Refusals use Korean messages.
    let e = s.execute("detailview", &json!({ "source": [0, 0], "target": [10, 0] })).unwrap_err().to_string();
    assert!(e.contains("radius") || e.contains("width"), "{e}");
    assert!(s.execute("detailview", &json!({ "source": [0, 0], "radius": 5, "target": [10, 0], "scale": 0 })).is_err());
    assert!(s.execute("detailview", &json!({ "source": [0, 0], "radius": -1, "target": [10, 0] })).is_err());
    assert!(s.execute("detailview", &json!({ "source": [0, 0], "radius": 5, "target": [10, 0], "scale": "abc" })).is_err());
}

#[test]
fn detail_pure_geometry_handles_polyline_and_rect_circle_clipping() {
    // Pure path used by the dialog preview and the PNG harness.
    let input = parse_detail_params(&json!({ "source": [0, 0], "radius": 10, "target": [50, 0], "scale": 2, "label": "A" })).unwrap();
    let shapes = vec![
        DetailShape::Line { a: Vec2::new(-20.0, 0.0), b: Vec2::new(20.0, 0.0) },
        DetailShape::Circle { c: Vec2::new(8.0, 0.0), r: 4.0 },
        DetailShape::Arc { c: Vec2::new(0.0, 0.0), r: 5.0, a0: 0.0, a1: PI / 2.0 },
        DetailShape::Polyline { pts: vec![Vec2::new(-2.0, -1.0), Vec2::new(2.0, -1.0), Vec2::new(2.0, 1.0)], closed: false },
    ];
    let res = build_detail(&input, &shapes).unwrap();
    assert_eq!(res.dimlfac, 0.5);
    assert_eq!(res.dim_style, "KS_DETAIL_A_2_1");
    assert_eq!(res.text, "상세 A (2:1)");
    assert_eq!(res.input.window, DetailWindow::Circle { radius: 10.0 });
    // Circle cutting the window becomes an arc inside it.
    assert!(res.scaled.iter().any(|s| matches!(s, DetailShape::Arc { .. })));
    // Everything scaled lies inside the boundary circle (half-size 20 around the target).
    for s in &res.scaled {
        match s {
            DetailShape::Line { a, b } => {
                assert!((*a - Vec2::new(50.0, 0.0)).len() <= 20.0 + 1e-6 && (*b - Vec2::new(50.0, 0.0)).len() <= 20.0 + 1e-6)
            }
            DetailShape::Circle { c, r } => assert!((*c - Vec2::new(50.0, 0.0)).len() + r <= 20.0 + 1e-6),
            // The cut circle keeps its scaled centre (8,0)→(66,0) and radius 4→8; only its inside arc is drawn.
            DetailShape::Arc { c, r, .. } => assert!((*c - Vec2::new(66.0, 0.0)).len() < 1e-6 && (r - 8.0).abs() < 1e-6),
            DetailShape::Polyline { pts, .. } => assert!(pts.iter().all(|p| (*p - Vec2::new(50.0, 0.0)).len() <= 20.0 + 1e-6)),
        }
    }
    assert!(res.drawing.labels.iter().any(|t| t.text == "상세 A (2:1)"));
    assert!(res.drawing.check_finite().is_ok());
    assert!(!res.scaled.is_empty());
}
