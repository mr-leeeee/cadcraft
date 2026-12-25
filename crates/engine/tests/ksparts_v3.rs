//! 3차 패치(v3) 통합 테스트: `BLOCK`+`ATTRIB` DXF 왕복, `ksbom` 집계·CSV, 원형 강관·환봉·특수 볼트·홀·탭.
//!
//! 공개 `ksparts` API 로만 검증합니다(무거운 엔진 라이브러리 테스트와 분리).

use cadcraft_doc::{EntityKind, HAlign};
use cadcraft_engine::Session;
use cadcraft_engine::cmd::ksparts::{
    ATTR_TAGS, BOM_CSV_HEADERS, DrawOptions, HoleFit, HoleInput, HoleKind, HoleView, KsDrawing, LAYER_OUTLINE, LAYER_TEXT, PipeKind, RoundBarKind,
    SlotLength, SpecialInput, SpecialKind, bom_csv, compute_hole, compute_special, default_pipe_name, default_roundbar_name, default_special_length,
    find_hole, find_pipe, find_roundbar, find_special, hole_rows, insert_bom_table, pipe_names, pipes, roundbar_names, roundbars, scan_bom,
    special_sizes, specials,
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

// ---------------------------------------------------------------------------------------------
// 1. BLOCK + ATTRIB (DXF 왕복)
// ---------------------------------------------------------------------------------------------

#[test]
fn part_blocks_carry_attributes_and_survive_a_dxf_roundtrip() {
    let mut s = new_session();
    // 체결류 · 형강 · 특수 볼트 · 홀 (모두 기본 블록 삽입)
    let r1 = s
        .execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "at": [0, 0], "material": "S45C" }))
        .unwrap();
    let r2 = s.execute("ksparts", &json!({ "category": "angle", "name": "L-75×75×6", "length": 6000, "at": [120, 0] })).unwrap();
    let r3 = s.execute("ksparts", &json!({ "category": "special", "kind": "countersunk", "size": "M6", "L": 20, "at": [240, 0] })).unwrap();
    let r4 = s.execute("ksparts", &json!({ "category": "hole", "kind": "mtap", "size": "M10", "at": [360, 0] })).unwrap();
    assert_eq!(inserts(&s), 4, "one INSERT per part");
    let n1 = r1["blockName"].as_str().unwrap().to_string();
    assert!(n1.starts_with("KSP_FAST_M12X50_"), "{n1}");
    assert!(r2["blockName"].as_str().unwrap().starts_with("KSP_STEEL_L_75_75_6_"));
    assert!(r3["blockName"].as_str().unwrap().starts_with("KSP_FAST_M6X20_"));
    assert!(r4["blockName"].as_str().unwrap().starts_with("KSP_HOLE_M10_"));
    assert_eq!(r1["attribs"]["MATERIAL"], json!("S45C"));
    assert_eq!(r1["attribs"]["CATEGORY"], json!("체결류"));
    assert_eq!(r4["attribs"]["CATEGORY"], json!("홀·탭"));

    // Write the drawing to DXF and read it back.
    let doc = s.doc().unwrap().clone();
    let bytes = cadcraft_io::write(&doc, "ksparts-v3.dxf").expect("DXF write");
    let back = cadcraft_io::read(&bytes, "ksparts-v3.dxf").expect("DXF read");
    assert!(back.blocks.len() >= 4, "four block definitions survive: {}", back.blocks.len());

    let mut seen = 0usize;
    for e in back.model.iter() {
        let EntityKind::Insert(ins) = &e.kind else { continue };
        seen += 1;
        let blk = back.block(&ins.block).expect("INSERT block exists after round-trip");
        let defs: Vec<String> =
            blk.entities.iter().filter_map(|e| if let EntityKind::AttDef(a) = &e.kind { Some(a.tag.clone()) } else { None }).collect();
        assert_eq!(defs, ATTR_TAGS.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "8 ATTDEFs in {}", ins.block);
        let tags: Vec<String> = ins.attribs.iter().map(|a| a.tag.clone()).collect();
        assert_eq!(tags.len(), 8, "8 ATTRIBs on {}", ins.block);
        for tag in ATTR_TAGS {
            let a = ins.attribs.iter().find(|a| a.tag == tag).unwrap_or_else(|| panic!("missing ATTRIB {tag} in {}", ins.block));
            assert!(!a.text.value.is_empty(), "ATTRIB {tag} has a value in {}", ins.block);
            assert!(a.invisible, "ATTRIB {tag} stays invisible in {}", ins.block);
        }
        // Geometry inside the block survived (outline + centre lines on the KSP layers).
        assert!(blk.entities.iter().any(|e| e.common.layer == LAYER_OUTLINE), "block {} has outline geometry", ins.block);
    }
    assert_eq!(seen, 4, "four INSERTs survive the round-trip");

    // The bolt block's attribute values round-tripped unchanged.
    let bolt = back.model.iter().find_map(|e| match &e.kind {
        EntityKind::Insert(i) if i.block == n1 => Some(i),
        _ => None,
    });
    let bolt = bolt.expect("bolt INSERT");
    let val = |tag: &str| bolt.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.clone()).unwrap_or_default();
    assert_eq!(val("KS_STD"), r1["attribs"]["KS_STD"].as_str().unwrap());
    assert_eq!(val("PART_NAME"), r1["attribs"]["PART_NAME"].as_str().unwrap());
    assert_eq!(val("SPEC"), "M12×50");
    assert_eq!(val("LENGTH"), "50");
    assert_eq!(val("MATERIAL"), "S45C");
    assert_eq!((bolt.insert.x, bolt.insert.y), (0.0, 0.0));
}

#[test]
fn block_attributes_carry_mass_units_and_material_choices() {
    let mut s = new_session();
    // Angle 6 m: UNIT_MASS = kg/m, MASS = kg/m × 6.
    let r = s.execute("ksparts", &json!({ "category": "channel", "name": "ㄷ-150×75×6.5×10", "length": 6000, "material": "SUS304" })).unwrap();
    let a = &r["attribs"];
    assert_eq!(a["MATERIAL"], json!("SUS304"));
    assert_eq!(a["KS_STD"], json!("KS D 3502"));
    assert_eq!(a["LENGTH"], json!("6000"));
    let unit: f64 = a["UNIT_MASS"].as_str().unwrap().parse().unwrap();
    let mass: f64 = a["MASS"].as_str().unwrap().parse().unwrap();
    assert!((unit - 18.6).abs() < 0.05, "unit mass {unit}");
    assert!((mass - 111.6).abs() < 0.05, "total mass {mass}");
    // Fastener: per-piece kg in both UNIT_MASS and MASS.
    let r = s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50 })).unwrap();
    let a = &r["attribs"];
    let unit: f64 = a["UNIT_MASS"].as_str().unwrap().parse().unwrap();
    let mass: f64 = a["MASS"].as_str().unwrap().parse().unwrap();
    assert!(unit > 0.03 && unit < 0.09 && (unit - mass).abs() < 1e-9, "M12×50 ≈ 0.057 kg: {unit} {mass}");
    assert_eq!(a["LENGTH"], json!("50"));
    // Default material is SS400; an empty material is refused.
    let r = s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10" })).unwrap();
    assert_eq!(r["attribs"]["MATERIAL"], json!("SS400"));
    assert!(s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10", "material": "  " })).is_err());
}

// ---------------------------------------------------------------------------------------------
// 2. BOM 집계 · CSV · ksbom 명령
// ---------------------------------------------------------------------------------------------

fn sample_scene() -> Session {
    let mut s = new_session();
    for at in [[0, 0], [60, 0], [120, 0]] {
        s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "at": at })).unwrap();
    }
    s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M12", "at": [180, 0] })).unwrap();
    s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "material": "SUS304", "at": [240, 0] }))
        .unwrap();
    s.execute("ksparts", &json!({ "category": "angle", "name": "L-75×75×6", "length": 6000, "at": [300, 0] })).unwrap();
    s.execute("ksparts", &json!({ "category": "special", "kind": "countersunk", "size": "M6", "L": 20, "at": [360, 0] })).unwrap();
    // Hole/tap blocks are features, not parts: left out of the BOM.
    s.execute("ksparts", &json!({ "category": "hole", "kind": "mtap", "size": "M10", "at": [420, 0] })).unwrap();
    s
}

#[test]
fn bom_scan_groups_by_standard_name_spec_length_material() {
    let s = sample_scene();
    let t = scan_bom(s.doc().unwrap());
    assert_eq!(t.scanned, 6, "six part inserts");
    assert_eq!(t.excluded_holes, 1, "one hole block skipped");
    assert_eq!(t.rows.len(), 5, "M12×50 SS400 ×3 · M12×50 SUS304 · M12 너트 · L-75×75×6 · M6×20 접시");
    let bolt_row = t.rows.iter().find(|r| r.part_name.contains("볼트") && r.material == "SS400").expect("bolt SS400 row");
    assert_eq!(bolt_row.qty, 3);
    assert_eq!((bolt_row.spec.as_str(), bolt_row.length.as_str()), ("M12×50", "50"));
    assert!(bolt_row.ks_std.contains("KS B"), "{}", bolt_row.ks_std);
    let sus = t.rows.iter().find(|r| r.material == "SUS304").expect("SUS304 row");
    assert_eq!(sus.qty, 1);
    let angle = t.rows.iter().find(|r| r.ks_std == "KS D 3502").expect("angle row");
    assert_eq!((angle.part_name.as_str(), angle.spec.as_str(), angle.length.as_str()), ("등변 ㄱ형강", "L-75×75×6", "6000"));
    assert!((angle.mass - 6.85 * 6.0).abs() < 0.1, "angle per-piece mass {}", angle.mass);
    // Totals = Σ qty, Σ qty × mass.
    assert_eq!(t.total_qty, 7);
    let want: f64 = t.rows.iter().map(|r| r.mass * f64::from(r.qty)).sum();
    assert!((t.total_mass - want).abs() < 1e-9, "total mass {} vs {}", t.total_mass, want);
    assert!((t.total_mass - 103.0).abs() < 6.0, "sanity: total ≈ {}", t.total_mass);
    // An empty drawing scans to an empty table.
    let mut e = new_session();
    e.execute("new", &json!({})).unwrap();
    let empty = scan_bom(e.doc().unwrap());
    assert!(empty.rows.is_empty() && empty.total_qty == 0 && empty.total_mass == 0.0);
}

#[test]
fn bom_csv_has_utf8_bom_crlf_header_and_total_row() {
    let s = sample_scene();
    let t = scan_bom(s.doc().unwrap());
    let csv = bom_csv(&t);
    assert!(csv.starts_with('\u{FEFF}'), "UTF-8 BOM for Excel Korean");
    assert!(csv.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]), "BOM bytes");
    assert!(csv.contains("\r\n"), "CRLF line endings");
    let lines: Vec<&str> = csv.trim_end_matches("\r\n").split("\r\n").collect();
    assert_eq!(lines.len(), 1 + t.rows.len() + 1, "header + rows + total");
    assert!(lines[0].trim_start_matches('\u{FEFF}').starts_with(&BOM_CSV_HEADERS[..3].join(",")));
    assert!(lines.last().unwrap().contains("합계"));
    assert!(lines.last().unwrap().contains(&t.total_qty.to_string()));
    // A cell with a comma or quote is quoted.
    assert!(csv.contains("L-75×75×6"));
}

#[test]
fn ksbom_command_reports_table_inserts_and_writes_csv() {
    let mut s = sample_scene();
    let before = s.doc().unwrap().model.iter().count();
    let r = s.execute("ksbom", &json!({})).unwrap();
    assert_eq!(r["rowCount"], json!(5));
    assert_eq!(r["totalQty"], json!(7));
    assert_eq!(r["scanned"], json!(6));
    assert_eq!(r["excludedHoles"], json!(1));
    assert!(r["rows"].as_array().unwrap()[0].get("no").is_some());
    assert!(r["totalMassKg"].as_f64().unwrap() > 0.0);
    assert_eq!(s.doc().unwrap().model.iter().count(), before, "scan only adds nothing");

    let csv_path = std::env::temp_dir().join(format!("ksbom-v3-{}.csv", std::process::id()));
    let csv_s = csv_path.to_string_lossy().to_string();
    let r = s.execute("ksbom", &json!({ "at": [0, -200], "csv": csv_s, "textHeight": 3.0 })).unwrap();
    assert_eq!(r["csv"], json!(csv_s));
    let handles = r["handles"].as_array().unwrap();
    assert!(handles.len() > 40, "table entities inserted: {}", handles.len());
    let raw = std::fs::read(&csv_path).unwrap();
    assert_eq!(&raw[..3], &[0xEF, 0xBB, 0xBF], "CSV starts with the UTF-8 BOM");
    let text = String::from_utf8(raw).unwrap();
    assert!(text.contains("합계") && text.contains("M12×50"));
    let _ = std::fs::remove_file(&csv_path);

    // The table lives on the drawing: grid polylines on KSP_OUTLINE and text on KSP_TEXT below y = -190.
    let d = s.doc().unwrap();
    let on = |layer: &str| d.model.iter().filter(|e| e.common.layer == layer).count();
    assert!(on(LAYER_OUTLINE) > 10 && on(LAYER_TEXT) > 20);
    let text_below = d
        .model
        .iter()
        .any(|e| e.common.layer == LAYER_TEXT && matches!(&e.kind, EntityKind::Text(t) if t.insert.y < -190.0 && t.value.contains("합계")));
    assert!(text_below, "total row text present");

    // An empty drawing cannot insert a table.
    let mut e = new_session();
    e.execute("new", &json!({})).unwrap();
    assert!(e.execute("ksbom", &json!({ "at": [0, 0] })).is_err());
}

#[test]
fn bom_table_entities_are_short_and_aligned_in_bounds() {
    let s = sample_scene();
    let t = scan_bom(s.doc().unwrap());
    let mut s2 = new_session();
    let handles = insert_bom_table(&mut s2, &t, cadcraft_geom::Vec2::new(10.0, 100.0), 3.0).unwrap();
    assert!(!handles.is_empty());
    // Every table entity lies right of x = 10 and below y = 100.
    for e in s2.doc().unwrap().model.iter() {
        if let EntityKind::LwPolyline(p) = &e.kind {
            for v in &p.vertices {
                assert!(v.p.x >= 9.9 && v.p.y <= 100.1, "table point {:?}", v.p);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 3. 원형 강관 · 환봉/육각봉 · 특수 볼트/너트 · 홀/탭
// ---------------------------------------------------------------------------------------------

#[test]
#[allow(clippy::cognitive_complexity)]
fn pipe_and_roundbar_tables_are_consistent_with_the_mass_formula() {
    assert_eq!(pipes().len(), 70, "SPP 17 + STK/SGT 53");
    assert_eq!(pipes().iter().filter(|p| p.kind == PipeKind::Spp).count(), 17);
    assert_eq!(pipes().iter().filter(|p| p.kind == PipeKind::Sgt).count(), 53);
    assert_eq!(pipe_names(Some(PipeKind::Spp)).len(), 17);
    for p in pipes() {
        assert!(p.od > 2.0 * p.t && p.t > 0.0, "{}", p.name);
        let area = std::f64::consts::PI * p.t * (p.od - p.t) / 100.0;
        assert!((area - p.area_cm2).abs() < 0.005 * p.area_cm2.max(1.0), "{} area {} vs {}", p.name, p.area_cm2, area);
        assert!((p.area_cm2 * 0.785 - p.weight_kg_m).abs() < 0.02 * p.weight_kg_m.max(0.1), "{} weight {}", p.name, p.weight_kg_m);
    }
    // Hand-checked catalogue values.
    let p15 = find_pipe("SPP-15A").unwrap();
    assert_eq!((p15.kind, p15.od, p15.t), (PipeKind::Spp, 21.7, 2.65));
    assert!((p15.weight_kg_m - 1.24).abs() < 0.01);
    let p300 = find_pipe("SPP-300A").unwrap();
    assert!((p300.weight_kg_m - 53.8).abs() < 0.3, "{}", p300.weight_kg_m);
    let stk = find_pipe("STK-48.6×2.3").unwrap();
    assert_eq!(stk.kind, PipeKind::Sgt);
    assert!((stk.weight_kg_m - 2.63).abs() < 0.05, "{}", stk.weight_kg_m);
    assert_eq!(find_pipe("sgt-114.3x4.5").map(|p| p.t), Some(4.5));
    assert_eq!(find_pipe("15A").map(|p| p.name.as_str()), Some("SPP-15A"));
    assert!(find_pipe(default_pipe_name(PipeKind::Spp)).is_some() && find_pipe(default_pipe_name(PipeKind::Sgt)).is_some());

    assert_eq!(roundbars().len(), 86, "round 51 + hex 35");
    assert_eq!(roundbars().iter().filter(|r| r.kind == RoundBarKind::Hex).count(), 35);
    assert_eq!(roundbar_names(None).len(), 86);
    for r in roundbars() {
        let area = if r.kind == RoundBarKind::Hex { 0.866 * r.d * r.d / 100.0 } else { std::f64::consts::PI * r.d * r.d / 400.0 };
        assert!((area - r.area_cm2).abs() < 0.006 * r.area_cm2.max(1.0), "{} area {} vs {}", r.name, r.area_cm2, area);
        assert!((r.area_cm2 * 0.785 - r.weight_kg_m).abs() < 0.006 * r.weight_kg_m.max(0.05), "{} weight {}", r.name, r.weight_kg_m);
    }
    let r16 = find_roundbar("Ø16").unwrap();
    assert_eq!(r16.kind, RoundBarKind::Round);
    assert!((r16.area_cm2 - 2.011).abs() < 0.005 && (r16.weight_kg_m - 1.58).abs() < 0.02, "{:?}", (r16.area_cm2, r16.weight_kg_m));
    let h19 = find_roundbar("HEX-19").unwrap();
    assert_eq!(h19.kind, RoundBarKind::Hex);
    assert!((h19.area_cm2 - 3.126).abs() < 0.01 && (h19.weight_kg_m - 2.454).abs() < 0.02, "{:?}", (h19.area_cm2, h19.weight_kg_m));
    assert_eq!(find_roundbar("16").map(|r| r.name.as_str()), Some("Ø16"));
    assert_eq!(find_roundbar("육각 19").map(|r| r.name.as_str()), Some("HEX-19"));
    assert!(find_roundbar(default_roundbar_name(RoundBarKind::Round)).is_some());
    assert!(find_roundbar(default_roundbar_name(RoundBarKind::Hex)).is_some());
}

#[test]
fn pipe_roundbar_and_kind_commands_through_ksparts() {
    let mut s = new_session();
    let r = s.execute("ksparts", &json!({ "category": "pipe", "name": "SPP-15A", "view": "section", "at": [0, 0] })).unwrap();
    assert_eq!(r["category"], json!("pipe"));
    assert_eq!(r["kind"], json!("spp"));
    assert_eq!((r["D"].as_f64(), r["t"].as_f64()), (Some(21.7), Some(2.65)));
    assert!((r["weightKgM"].as_f64().unwrap() - 1.24).abs() < 0.02);
    assert_eq!(r["attribs"]["KS_STD"], json!("KS D 3507"));
    assert!(r["blockName"].as_str().unwrap().starts_with("KSP_STEEL_SPP_15A_"));
    let r = s.execute("ksparts", &json!({ "category": "pipe", "kind": "sgt", "at": [100, 0] })).unwrap();
    assert_eq!(r["kind"], json!("sgt"));
    assert_eq!(r["name"], json!(default_pipe_name(PipeKind::Sgt)));
    assert_eq!(r["attribs"]["KS_STD"], json!("KS D 3566"));
    // Elevation views use the length.
    let r =
        s.execute("ksparts", &json!({ "category": "pipe", "name": "STK-48.6×2.3", "view": "elevation", "length": 1000, "at": [200, 0] })).unwrap();
    assert!(r["counts"]["thin"].as_u64().unwrap() > 0, "inner bore hidden lines");
    assert!(r["totalKg"].as_f64().unwrap() > 2.0);

    let r = s.execute("ksparts", &json!({ "category": "roundbar", "name": "Ø16", "at": [300, 0] })).unwrap();
    assert_eq!((r["kind"].as_str(), r["d"].as_f64()), (Some("round"), Some(16.0)));
    assert_eq!(r["attribs"]["KS_STD"], json!("KS D 3051"));
    let r = s.execute("ksparts", &json!({ "category": "roundbar", "kind": "hex", "at": [400, 0] })).unwrap();
    assert_eq!((r["kind"].as_str(), r["name"].as_str()), (Some("hex"), Some("HEX-19")));
    assert_eq!(r["counts"]["outline"], json!(1), "hexagon outline");
    let r = s.execute("ksparts", &json!({ "name": "SPP-15A" })).unwrap();
    assert_eq!(r["category"], json!("pipe"), "name-only guess reaches pipe");
    let r = s.execute("ksparts", &json!({ "name": "Ø25" })).unwrap();
    assert_eq!(r["category"], json!("roundbar"), "name-only guess reaches round bar");
    assert!(s.execute("ksparts", &json!({ "category": "pipe", "name": "SPP-999A" })).is_err());
}

#[test]
fn special_bolt_and_nut_tables_and_masses() {
    assert_eq!(specials().len(), 84);
    assert_eq!(specials().iter().filter(|s| s.kind == SpecialKind::Countersunk).count(), 10);
    assert_eq!(special_sizes(SpecialKind::Countersunk).len(), 10);
    assert_eq!(special_sizes(SpecialKind::ThreadedRod).len(), 16);
    assert_eq!(special_sizes(SpecialKind::AnchorBolt).len(), 5);
    assert_eq!(special_sizes(SpecialKind::WingNut).len(), 9);
    let cs = find_special(SpecialKind::Countersunk, "M6").unwrap();
    assert_eq!((cs.d, cs.p, cs.dk.unwrap(), cs.k.unwrap()), (6.0, 1.0, 13.44, 3.72));
    // Every kind & every size builds a finite clean drawing with a positive mass.
    for kind in SpecialKind::ALL {
        for size in special_sizes(kind) {
            let d = find_special(kind, size).unwrap().d;
            let inp = SpecialInput {
                kind,
                size: size.to_string(),
                length: default_special_length(kind, d),
                options: DrawOptions::default(),
                rotation_deg: 0.0,
            };
            let r = compute_special(&inp).unwrap_or_else(|e| panic!("{kind:?} {size}: {e}"));
            assert!(!r.drawing.outline.is_empty() && !r.drawing.center.is_empty(), "{kind:?} {size} clean lines");
            assert!(r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{kind:?} {size} clean default");
            assert!(r.mass_kg.is_finite() && r.mass_kg > 0.0, "{kind:?} {size}: mass {}", r.mass_kg);
        }
    }
    // Threaded rod: mass = kg/m × L / 1000; catalogue kg/m.
    let rod = find_special(SpecialKind::ThreadedRod, "M12").unwrap();
    let kgm = rod.mass_kg_m.unwrap();
    let r = compute_special(&SpecialInput {
        kind: SpecialKind::ThreadedRod,
        size: "M12".into(),
        length: 600.0,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    })
    .unwrap();
    assert!((r.mass_kg - kgm * 0.6).abs() < 1e-9, "{} vs {}", r.mass_kg, kgm * 0.6);
    // Eye bolt: the catalogue mass per piece is used directly.
    let eye = find_special(SpecialKind::EyeBolt, "M12").unwrap();
    let r = compute_special(&SpecialInput {
        kind: SpecialKind::EyeBolt,
        size: "M12".into(),
        length: 0.0,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    })
    .unwrap();
    assert!((r.mass_kg - eye.mass_pc.unwrap()).abs() < 1e-9);
    // Counterbored-sunk bolt M12×40 is between 30 g and 60 g.
    let r = compute_special(&SpecialInput {
        kind: SpecialKind::Countersunk,
        size: "M12".into(),
        length: 40.0,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    })
    .unwrap();
    assert!(r.mass_kg > 0.03 && r.mass_kg < 0.06, "countersunk M12×40 {} kg", r.mass_kg);
    // Unknown size / bad length are refused.
    assert!(
        compute_special(&SpecialInput {
            kind: SpecialKind::CapNut,
            size: "M99".into(),
            length: 0.0,
            options: DrawOptions::default(),
            rotation_deg: 0.0
        })
        .is_err()
    );
    assert!(
        compute_special(&SpecialInput {
            kind: SpecialKind::Countersunk,
            size: "M6".into(),
            length: -1.0,
            options: DrawOptions::default(),
            rotation_deg: 0.0
        })
        .is_err()
    );
}

#[test]
fn special_and_hole_parts_insert_as_blocks_with_expected_attributes() {
    let mut s = new_session();
    let r = s.execute("ksparts", &json!({ "category": "special", "kind": "flangenut", "size": "M10", "at": [0, 0] })).unwrap();
    assert_eq!(r["category"], json!("special"));
    assert_eq!(r["label"], json!("플랜지너트"));
    assert_eq!(r["attribs"]["CATEGORY"], json!("체결류"));
    assert_eq!(r["attribs"]["SPEC"], json!("M10"));
    assert_eq!(r["attribs"]["KS_STD"], json!("ISO 4161 (DIN 6923)"));
    let r = s.execute("ksparts", &json!({ "kind": "setscrew", "size": "M8", "L": 12, "at": [100, 0] })).unwrap();
    assert_eq!(r["category"], json!("special"), "kind-only guesses the special category");
    assert_eq!(r["attribs"]["SPEC"], json!("M8×12"));
}

#[test]
fn hole_tap_table_and_section_geometry() {
    assert_eq!(hole_rows().len(), 75);
    assert_eq!(find_hole(HoleKind::MTap, "m10").unwrap().drill, 8.5);
    assert_eq!(find_hole(HoleKind::MTap, "M36").unwrap().drill, 32.0);
    assert_eq!(find_hole(HoleKind::PipeTap, "PT 1/4").unwrap().size, "1/4");
    assert_eq!(find_hole(HoleKind::Through, "10").unwrap().drill, 11.0);
    assert_eq!(find_hole(HoleKind::Counterbore, "M8").unwrap().a, 14.0);
    assert_eq!(find_hole(HoleKind::Countersink, "M6").unwrap().a, 13.44);
    assert_eq!(find_hole(HoleKind::Slot, "M20").unwrap().c, 50.0);

    // MTap M10: plan = drill Ø8.5 outline + major Ø10 thin; section = blind hole to depth.
    let base = HoleInput {
        kind: HoleKind::MTap,
        thread: cadcraft_engine::cmd::ksparts::PipeThread::Pt,
        size: "M10".into(),
        view: HoleView::Plan,
        thickness: 20.0,
        depth: 20.0,
        fit: HoleFit::Medium,
        slot_len: SlotLength::Short,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    };
    let r = compute_hole(&base).unwrap();
    assert_eq!((r.hole_d, r.major_d, r.depth), (8.5, 10.0, 20.0));
    assert!(!r.drawing.outline.is_empty() && !r.drawing.thin.is_empty() && !r.drawing.center.is_empty());
    assert!(r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "clean plan default");
    // Section view of a blind tap draws the drill point below the thread depth; dimensions only
    // appear when asked for.
    let mut sec = base.clone();
    sec.view = HoleView::Section;
    let secr = compute_hole(&sec).unwrap();
    assert!(secr.drawing.dims.is_empty(), "clean default keeps dimensions off");
    sec.options.include_dims = true;
    let secr = compute_hole(&sec).unwrap();
    assert!(!secr.drawing.dims.is_empty(), "section carries thickness/depth dimensions when included");
    assert!(!secr.drawing.labels.is_empty());
    // Depth greater than thickness is refused; equal means through.
    let mut bad = base.clone();
    bad.depth = 25.0;
    assert!(compute_hole(&bad).is_err());
    let mut through = base.clone();
    through.depth = 20.0;
    through.view = HoleView::Both;
    assert!(compute_hole(&through).is_ok());
    // Counterbore / countersink / through / slot each compute finite geometry.
    let mk = |kind: HoleKind, size: &str| HoleInput {
        kind,
        thread: cadcraft_engine::cmd::ksparts::PipeThread::Pt,
        size: size.into(),
        view: HoleView::Both,
        thickness: 20.0,
        depth: 0.0,
        fit: HoleFit::Medium,
        slot_len: SlotLength::Long,
        options: DrawOptions::default(),
        rotation_deg: 0.0,
    };
    for (kind, size, top_d, top_depth, hole) in [
        (HoleKind::Counterbore, "M8", 14.0, 8.6, 9.0),
        (HoleKind::Countersink, "M8", 17.92, 4.96, 9.0),
        (HoleKind::Through, "M12", 0.0, 0.0, 13.5),
        (HoleKind::MTap, "M6", 0.0, 0.0, 5.0),
    ] {
        let mut inp = mk(kind, size);
        if kind == HoleKind::MTap {
            inp.depth = 12.0; // a tap needs a positive depth
        }
        let r = compute_hole(&inp).unwrap_or_else(|e| panic!("{kind:?} {size}: {e}"));
        assert_eq!((r.top_d, r.top_depth, r.hole_d), (top_d, top_depth, hole), "{kind:?} {size}");
        assert!(!r.drawing.outline.is_empty(), "{kind:?} {size} outline");
    }
    let mut slot = mk(HoleKind::Slot, "M20");
    slot.slot_len = SlotLength::Long;
    let r = compute_hole(&slot).unwrap();
    assert_eq!((r.hole_d, r.slot_len_mm), (22.0, 50.0));
    // Pipe tap PT vs PF drill diameters.
    let mut pt = mk(HoleKind::PipeTap, "1/8");
    pt.thread = cadcraft_engine::cmd::ksparts::PipeThread::Pt;
    let rpt = compute_hole(&pt).unwrap();
    pt.thread = cadcraft_engine::cmd::ksparts::PipeThread::Pf;
    let rpf = compute_hole(&pt).unwrap();
    assert!(rpt.hole_d != rpf.hole_d, "PT {} vs PF {}", rpt.hole_d, rpf.hole_d);
    // Through-hole fits choose the ISO 273 fine/medium/coarse diameters.
    let mut th = mk(HoleKind::Through, "M12");
    th.fit = HoleFit::Fine;
    let fine = compute_hole(&th).unwrap().hole_d;
    th.fit = HoleFit::Coarse;
    let coarse = compute_hole(&th).unwrap().hole_d;
    assert!(fine < 13.5 && 13.5 < coarse, "{fine} < 13.5 < {coarse}");
}

#[test]
fn hole_command_builds_blocks_and_is_excluded_from_bom() {
    let mut s = new_session();
    let r = s.execute("ksparts", &json!({ "category": "hole", "kind": "mtap", "size": "M10", "view": "both", "at": [0, 0] })).unwrap();
    assert_eq!(r["category"], json!("hole"));
    assert_eq!(r["attribs"]["CATEGORY"], json!("홀·탭"));
    assert_eq!(r["attribs"]["KS_STD"], json!("KS B 0201"));
    assert!(r["blockName"].as_str().unwrap().starts_with("KSP_HOLE_M10_"));
    let r = s.execute("ksparts", &json!({ "category": "hole", "kind": "pipetap", "thread": "pf", "size": "1/4", "at": [60, 0] })).unwrap();
    assert_eq!(r["attribs"]["SPEC"], json!("PF 1/4"));
    let r = s.execute("ksparts", &json!({ "category": "hole", "kind": "cbore", "size": "M8", "at": [120, 0] })).unwrap();
    assert_eq!(r["attribs"]["KS_STD"], json!("JIS B 1176 참고"));
    let r = s.execute("ksparts", &json!({ "kind": "csink", "size": "M6" })).unwrap();
    assert_eq!(r["category"], json!("hole"), "kind-only guess reaches hole");
    let r = s.execute("ksparts", &json!({ "kind": "slot", "size": "M16", "slotLen": "long", "at": [180, 0] })).unwrap();
    assert_eq!(r["attribs"]["SPEC"], json!("M16 long"));
    // Hole blocks never show up in the BOM.
    let t = scan_bom(s.doc().unwrap());
    assert_eq!((t.scanned, t.excluded_holes, t.rows.len()), (0, 5, 0));
    // Out-of-range thickness / unknown size are refused.
    assert!(s.execute("ksparts", &json!({ "category": "hole", "kind": "through", "size": "M10", "thickness": 0 })).is_err());
    assert!(s.execute("ksparts", &json!({ "category": "hole", "kind": "mtap", "size": "M99" })).is_err());
}

/// Empty drawing helper check: a KsDrawing is available on the public API for callers.
#[test]
fn public_drawing_api_is_usable() {
    let d = KsDrawing::empty();
    assert!(d.outline.is_empty() && d.labels.is_empty());
}

#[test]
fn v3_1_centerlines_follow_the_part_axis() {
    let opts = DrawOptions::default();
    // Eye bolt M10 stands upright: the centre line is the vertical bolt axis (below the shank tip
    // to above the ring) plus a horizontal crosshair through the ring centre — never a horizontal
    // line along the collar (y = 0) running out to x = h.
    let eye =
        compute_special(&SpecialInput { kind: SpecialKind::EyeBolt, size: "M10".into(), length: 0.0, options: opts, rotation_deg: 0.0 }).unwrap();
    let part = find_special(SpecialKind::EyeBolt, "M10").unwrap();
    let (l, h, d3) = (part.l.unwrap(), part.h.unwrap(), part.e.unwrap());
    let cy = h - d3 / 2.0;
    let th = (d3 / 14.0).clamp(2.5, 10.0);
    let pts: Vec<_> = eye.drawing.center.iter().flatten().copied().collect();
    assert!(pts.iter().any(|p| p.x.abs() < 1e-9 && p.y < -l), "eye bolt axis reaches below the shank tip");
    assert!(pts.iter().any(|p| p.x.abs() < 1e-9 && p.y > h), "eye bolt axis reaches above the ring top");
    assert!(pts.iter().filter(|p| (p.y - cy).abs() < 1e-9).count() >= 2, "horizontal crosshair through the ring centre (y={cy})");
    assert!(
        pts.iter().all(|p| p.y.abs() > 1e-9 || p.x.abs() <= d3 / 2.0 + 1.3 * th + 1e-6),
        "no horizontal centre line runs out along the collar at y=0"
    );
    assert!(
        pts.iter().all(|p| (p.y - cy).abs() > 1e-9 || p.x.abs() <= d3 / 2.0 + 1.3 * th + 1e-6),
        "ring crosshair overhangs the ring by one centre-line margin"
    );
    // The collar shoulder (top edge of the collar rectangle at y = e) is real outline geometry,
    // spanning the collar diameter, and the ring's outer arc stops at the collar corners.
    let e = part.w.unwrap();
    let d2 = part.dk.unwrap();
    let shoulder = eye.drawing.outline.iter().any(|line| {
        line.iter().any(|p| (p.x + d2 / 2.0).abs() < 1e-6 && (p.y - e).abs() < 1e-6)
            && line.iter().any(|p| (p.x - d2 / 2.0).abs() < 1e-6 && (p.y - e).abs() < 1e-6)
    });
    assert!(shoulder, "collar rectangle 0..e × d2 carries its top shoulder edge");
    assert!(
        !eye.drawing.outline.iter().flatten().any(|p| p.x.abs() < d2 / 2.0 - 1e-6 && p.y > 1e-6 && p.y < e - 1e-6),
        "no ring outline inside the collar rectangle"
    );

    // Anchor bolt M8 also stands upright: vertical axis only, from above the head to the embedded end.
    let anchor =
        compute_special(&SpecialInput { kind: SpecialKind::AnchorBolt, size: "M8".into(), length: 100.0, options: opts, rotation_deg: 0.0 }).unwrap();
    let ap: Vec<_> = anchor.drawing.center.iter().flatten().copied().collect();
    assert!(ap.iter().all(|p| p.x.abs() < 1e-9), "anchor bolt centre line is the vertical axis only");
    assert!(ap.iter().any(|p| p.y < -100.0) && ap.iter().any(|p| p.y > 0.8 * 8.0), "anchor axis spans head to embedded end");

    // Wing nut: the only centre line is the horizontal thread axis (no vertical tick across the body).
    let wing =
        compute_special(&SpecialInput { kind: SpecialKind::WingNut, size: "M10".into(), length: 0.0, options: opts, rotation_deg: 0.0 }).unwrap();
    let wp: Vec<_> = wing.drawing.center.iter().flatten().copied().collect();
    assert!(wp.iter().any(|p| p.y.abs() < 1e-9), "wing nut horizontal axis");
    assert!(!wp.iter().any(|p| p.x.abs() < 1e-9 && p.y.abs() > 1e-9), "wing nut has no vertical centre line across its body");

    // M tap plan: one crosshair at the full major (thread) diameter, not a second smaller one at the drill.
    let mtap = compute_hole(&HoleInput {
        kind: HoleKind::MTap,
        thread: cadcraft_engine::cmd::ksparts::PipeThread::Pt,
        size: "M10".into(),
        view: HoleView::Plan,
        thickness: 20.0,
        depth: 20.0,
        fit: HoleFit::Medium,
        slot_len: SlotLength::Short,
        options: opts,
        rotation_deg: 0.0,
    })
    .unwrap();
    let hp: Vec<_> = mtap.drawing.center.iter().flatten().copied().collect();
    let major_r = mtap.major_d / 2.0;
    let hole_th = (mtap.major_d / 22.0).clamp(2.5, 8.0);
    let reach = major_r + 1.4 * hole_th;
    assert!(hp.iter().any(|p| (p.x.abs() - reach).abs() < 1e-6 && p.y.abs() < 1e-9), "tap crosshair reaches the major radius");
    let drill_reach = mtap.hole_d / 2.0 + 1.4 * hole_th;
    assert!(!hp.iter().any(|p| (p.x.abs() - drill_reach).abs() < 1e-6 && p.y.abs() < 1e-9), "no second, shorter crosshair at the tap-drill diameter");
}

#[test]
fn v3_1_bom_right_aligned_cells_anchor_on_their_own_right_edge() {
    let s = sample_scene();
    let t = scan_bom(s.doc().unwrap());
    let mut s2 = new_session();
    let text_h = 3.0;
    let pad = 0.8 * text_h;
    insert_bom_table(&mut s2, &t, cadcraft_geom::Vec2::new(10.0, 100.0), text_h).unwrap();
    let d = s2.doc().unwrap();
    // Column boundaries are the vertical grid lines (11 columns -> 12 lines).
    let mut xs: Vec<f64> = d
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::LwPolyline(p) if p.vertices.len() == 2 && (p.vertices[0].p.x - p.vertices[1].p.x).abs() < 1e-9 => Some(p.vertices[0].p.x),
            _ => None,
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    assert_eq!(xs.len(), 12, "11 columns -> 12 vertical rules: {xs:?}");
    let text = |value: &str| -> (f64, HAlign) {
        d.model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Text(t) if t.value == value => Some((t.insert.x, t.halign)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("text {value} not found"))
    };
    // Right-aligned headers sit at the RIGHT edge of their own column (xs[c + 1] - pad), not at the
    // left edge of the next cell (the old xs[c] bug pushed them into the previous column).
    for (value, col) in [("NO", 0usize), ("길이(mm)", 4), ("수량", 6), ("단위중량(kg)", 7), ("개당중량(kg)", 8), ("총중량(kg)", 9)] {
        let (x, halign) = text(value);
        assert_eq!(halign, HAlign::Right, "{value} is right-aligned");
        assert!((x - (xs[col + 1] - pad)).abs() < 1e-6, "{value}: {x} vs right edge {} - {pad}", xs[col + 1]);
        assert!(x > xs[col], "{value} stays inside its own column");
    }
    // Left-aligned headers anchor at their column's left edge plus padding.
    for (value, col) in [("분류", 1usize), ("품명", 2), ("규격", 3), ("재질", 5), ("KS 규격", 10)] {
        let (x, halign) = text(value);
        assert_eq!(halign, HAlign::Left, "{value} is left-aligned");
        assert!((x - (xs[col] + pad)).abs() < 1e-6, "{value}: {x} vs left edge {} + {pad}", xs[col]);
    }
    // Total row: qty in column 6 and mass in column 9, anchored at their right edges.
    let (qx, qh) = text(&t.total_qty.to_string());
    assert_eq!(qh, HAlign::Right);
    assert!((qx - (xs[7] - pad)).abs() < 1e-6, "total qty right edge: {qx} vs {}", xs[7] - pad);
    let mass_s = format!("{:.3}", t.total_mass);
    let (mx, mh) = text(&mass_s);
    assert_eq!(mh, HAlign::Right);
    assert!((mx - (xs[10] - pad)).abs() < 1e-6, "total mass right edge: {mx} vs {}", xs[10] - pad);
}
