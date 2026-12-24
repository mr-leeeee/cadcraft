use super::*;
use serde_json::json;
use std::collections::BTreeSet;

fn bolt(kind: PartKind, series: Series, size: &str, length: f64, mode: InsertMode, plate_t: f64) -> FastenerResult {
    compute_fastener(&FastenerInput { kind, series, size: size.into(), length, mode, plate_t }).expect("fastener computes")
}

fn has_h_label(d: &KsDrawing, text: &str) -> bool {
    d.labels.iter().any(|l| l.text == text)
}

fn has_segment(d: &KsDrawing, a: (f64, f64), b: (f64, f64), tol: f64) -> bool {
    let near = |p: Vec2, x: f64, y: f64| (p.x - x).abs() <= tol && (p.y - y).abs() <= tol;
    for list in [&d.outline, &d.thin, &d.center, &d.dims] {
        for l in list {
            for w in l.windows(2) {
                if (near(w[0], a.0, a.1) && near(w[1], b.0, b.1)) || (near(w[0], b.0, b.1) && near(w[1], a.0, a.1)) {
                    return true;
                }
            }
        }
    }
    false
}

#[test]
fn embedded_data_counts_and_license_metadata() {
    assert_eq!(fasteners().len(), 320, "one row per kind × series × size");
    assert_eq!(hbeams().len(), 122);
    let count = |g: HBeamGroup| hbeams().iter().filter(|b| b.group == g).count();
    assert_eq!((count(HBeamGroup::Hw), count(HBeamGroup::Hm), count(HBeamGroup::Hn), count(HBeamGroup::I)), (39, 29, 34, 20));
    // CC BY 4.0 attribution travels with the embedded data.
    for needle in ["Longze Engineering", "CC BY 4.0", "longze-fastener-data", "10.5281/zenodo.23610421", "8ad5125516825b569c2c1e4d08ab4380f5602e83"] {
        assert!(FASTENERS_TSV.contains(needle), "attribution {needle} missing from fasteners.tsv");
    }
    assert!(HBEAM_TSV.contains("utilunit.com/ko/jis-h-beams"));
    assert!(HBEAM_TSV.contains("KS D 3502"));
    // Every row has finite positive dimensions, and every kind/series/size combination is unique.
    let mut seen = BTreeSet::new();
    for f in fasteners() {
        assert!(f.d > 0.0 && f.d.is_finite(), "{:?} {}", f.kind, f.size);
        assert!(seen.insert((f.kind.key(), f.series.key(), f.size.clone())), "duplicate {:?} {} {}", f.kind, f.series, f.size);
    }
    for b in hbeams() {
        assert!(b.h > 0.0 && b.b > 0.0 && b.t1 > 0.0 && b.t2 > 0.0 && b.r > 0.0 && b.area_cm2 > 0.0 && b.weight_kg_m > 0.0, "{}", b.name);
    }
}

#[test]
fn ks_annex_and_iso_across_flats_differ_exactly_at_m10_m12_m14_m22() {
    let expected = [("M10", 17.0, 16.0), ("M12", 19.0, 18.0), ("M14", 22.0, 21.0), ("M22", 32.0, 34.0)];
    for kind in [PartKind::HexBoltPartial, PartKind::HexBoltFull, PartKind::HexNut] {
        let ks_sizes = sizes_of(kind, Series::Ks);
        let mut diffs = Vec::new();
        for size in &ks_sizes {
            let ks = find_fastener(kind, Series::Ks, size).unwrap();
            let iso = find_fastener(kind, Series::Iso, size).unwrap();
            let (s_ks, s_iso) = (ks.s.unwrap(), iso.s.unwrap());
            if (s_ks - s_iso).abs() > 1e-9 {
                diffs.push((size.to_string(), s_ks, s_iso));
            }
        }
        let want: Vec<(String, f64, f64)> = expected.iter().map(|(s, k, i)| (s.to_string(), *k, *i)).collect();
        assert_eq!(diffs, want, "{:?} KS-annex vs ISO widths across flats", kind);
    }
    // Across corners follows the same difference (DIN 931 e values from din-931.json).
    for (size, e_ks, e_iso) in [("M10", 18.9, 17.77), ("M12", 21.1, 20.03), ("M14", 24.49, 23.36), ("M22", 38.85, 37.72)] {
        for kind in [PartKind::HexBoltPartial, PartKind::HexBoltFull, PartKind::HexNut] {
            let ks = find_fastener(kind, Series::Ks, size).unwrap().e.unwrap();
            let iso = find_fastener(kind, Series::Iso, size).unwrap().e.unwrap();
            assert!((ks - e_ks).abs() < 1e-9 && (iso - e_iso).abs() < 1e-9, "{kind:?} {size}: e {ks} vs {iso}");
        }
    }
    // Sizes that differ only by standard family stay the same in both series.
    assert_eq!(find_fastener(PartKind::HexBoltPartial, Series::Ks, "M16").unwrap().s, Some(24.0));
    assert_eq!(find_fastener(PartKind::HexBoltPartial, Series::Iso, "M16").unwrap().s, Some(24.0));
    // Every bolt/nut row used by the drawing carries the dimensions the geometry needs.
    for f in fasteners() {
        match f.kind {
            PartKind::HexBoltPartial | PartKind::HexBoltFull | PartKind::HexNut => {
                assert!(f.p.is_some() && f.s.is_some() && f.e.is_some() && f.k.is_some(), "{:?} {} {} missing dims", f.kind, f.series, f.size);
            }
            PartKind::SocketScrew => {
                assert!(f.p.is_some() && f.s.is_some() && f.k.is_some() && f.dk.is_some() && f.depth.is_some(), "socket {}", f.size);
            }
            PartKind::PlainWasher | PartKind::SpringWasher => {
                assert!(f.d1.is_some() && f.d2.is_some() && f.h.is_some(), "washer {} {}", f.series, f.size);
            }
        }
    }
    assert_eq!(sizes_of(PartKind::HexBoltPartial, Series::Ks).len(), 20);
    assert_eq!(sizes_of(PartKind::HexBoltPartial, Series::Iso).len(), 30);
    assert_eq!(sizes_of(PartKind::HexNut, Series::Ks).len(), 29);
    assert_eq!(sizes_of(PartKind::PlainWasher, Series::Ks).len(), 29);
    assert_eq!(sizes_of(PartKind::SpringWasher, Series::Ks).len(), 27);
    assert_eq!(sizes_of(PartKind::SocketScrew, Series::Ks).len(), 20);
}

#[test]
fn washer_width_difference_reaches_the_geometry_of_a_set() {
    // M10 KS annex nut (s=17) vs ISO (s=16): the nut elevation flat edge sits at ±s/2.
    let ks = bolt(PartKind::HexBoltPartial, Series::Ks, "M10", 50.0, InsertMode::Set, 20.0);
    let iso = bolt(PartKind::HexBoltPartial, Series::Iso, "M10", 50.0, InsertMode::Set, 20.0);
    let nut_top = |r: &FastenerResult| -> f64 {
        // Top flat edge of the nut: a horizontal outline line at y = s/2 spanning the nut's x range.
        let k = r.part.k.unwrap();
        let t = r.input.plate_t;
        let sp = r.set_parts.as_ref().unwrap();
        let x_n0 = k + t + sp.plain.h.unwrap() + sp.spring.h.unwrap();
        let s = r.part.s.unwrap();
        let found = r
            .drawing
            .outline
            .iter()
            .any(|l| l.len() == 2 && (l[0].y - s / 2.0).abs() < 1e-9 && (l[1].y - s / 2.0).abs() < 1e-9 && l.iter().all(|p| p.x >= x_n0 - 1e-9));
        assert!(found, "nut flat edge at y={} not found", s / 2.0);
        s
    };
    assert_eq!(nut_top(&ks), 17.0);
    assert_eq!(nut_top(&iso), 16.0);
}

#[test]
fn single_bolt_draws_views_dims_and_thread_simple_lines() {
    let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    assert_eq!(r.verdict, Verdict::Ok);
    assert_eq!(r.thread_length, 30.0, "b = 2d+6 = 30 for L <= 125");
    assert!((r.minor_d - (12.0 - 1.2269 * 1.75)).abs() < 1e-9);
    assert!(r.title.contains("M12×50") && r.title.contains("KS B 1002 부속서"));
    let d = &r.drawing;
    assert!(d.outline.len() > 10 && d.thin.len() >= 3 && !d.center.is_empty() && d.dims.len() > 10 && d.labels.len() >= 8);
    for label in ["L=50", "b=30", "k=7.5", "d=12", "s=19", "e=21.1"] {
        assert!(has_h_label(d, label), "missing label {label}: {:?}", d.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    // Thread simple line: thin root lines at ±d3/2 running along the threaded 30 mm of the shank
    // (from the thread start x = 57.5 − 30 = 27.5 to the chamfer start x = 57.5 − 1.2 = 56.3).
    let root = r.minor_d / 2.0;
    for sign in [1.0_f64, -1.0] {
        let found = d.thin.iter().any(|l| {
            l.len() == 2
                && (l[0].y - sign * root).abs() < 1e-9
                && (l[1].y - sign * root).abs() < 1e-9
                && l.iter().all(|p| (p.x - 27.5).abs() < 1e-9 || (p.x - 56.3).abs() < 1e-6)
        });
        assert!(found, "thread root line at y={sign}*{root} missing");
    }
    // Outer shank outline at ±d/2 and the thread start line (thick) at x = 27.5.
    assert!(has_segment(d, (7.5, 6.0), (56.3, 6.0), 1e-6));
    assert!(has_segment(d, (27.5, -6.0), (27.5, 6.0), 1e-6));
    // Centre line on the centre layer along the axis (drawn as dashes spanning the drawing).
    let axis_x: Vec<f64> = d.center.iter().filter(|l| l.iter().all(|p| p.y.abs() < 1e-9)).flatten().map(|p| p.x).collect();
    assert!(axis_x.iter().any(|x| *x < 0.0) && axis_x.iter().any(|x| *x > 57.0), "axis centre line spans the views: {axis_x:?}");
    assert!(d.bounds.min.x < -19.0, "end view sits left of the head: {:?}", d.bounds);
}

#[test]
fn thread_length_classes_and_full_thread_bolts() {
    assert_eq!(thread_length_ref(12.0, 50.0), 30.0);
    assert_eq!(thread_length_ref(12.0, 125.0), 30.0);
    assert_eq!(thread_length_ref(12.0, 125.1), 36.0);
    assert_eq!(thread_length_ref(12.0, 200.0), 36.0);
    assert_eq!(thread_length_ref(12.0, 200.1), 49.0);
    let long = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 150.0, InsertMode::Single, 0.0);
    assert_eq!(long.thread_length, 36.0);
    assert!(has_h_label(&long.drawing, "b=36"));
    // L shorter than the reference b is drawn threaded to the end.
    let short = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0, InsertMode::Single, 0.0);
    assert_eq!(short.thread_length, 20.0);
    assert!(short.checks.iter().any(|c| c.id == "thread" && c.message.contains("전나사")), "{:?}", short.checks);
    assert!(!short.drawing.labels.iter().any(|l| l.text.starts_with("b=")), "full-length thread has no separate b dim");
    // Fully threaded bolt: b = L.
    let full = bolt(PartKind::HexBoltFull, Series::Iso, "M8", 30.0, InsertMode::Single, 0.0);
    assert_eq!(full.thread_length, 30.0);
    assert!(full.title.contains("ISO 4017"));
}

#[test]
fn socket_screw_and_single_nut_and_washers_draw() {
    let sc = bolt(PartKind::SocketScrew, Series::Ks, "M10", 40.0, InsertMode::Single, 0.0);
    assert!(sc.title.contains("KS B 1176"));
    assert!(has_h_label(&sc.drawing, "dk=16") && has_h_label(&sc.drawing, "L=40") && has_h_label(&sc.drawing, "k=10"));
    assert!(sc.checks.iter().all(|c| c.verdict == Verdict::Ok));

    let nut = bolt(PartKind::HexNut, Series::Ks, "M10", 0.0, InsertMode::Single, 0.0);
    assert!(nut.title.contains("M10 육각너트"));
    assert!(has_h_label(&nut.drawing, "m=8") && has_h_label(&nut.drawing, "s=17") && has_h_label(&nut.drawing, "e=18.9"));
    assert!(nut.drawing.thin.iter().any(|l| l.len() >= 30), "internal thread 3/4 circle (thin)");

    let plain = bolt(PartKind::PlainWasher, Series::Ks, "M12", 0.0, InsertMode::Single, 0.0);
    assert!(has_h_label(&plain.drawing, "d1=13") && has_h_label(&plain.drawing, "d2=24") && has_h_label(&plain.drawing, "h=2.5"));
    let spring = bolt(PartKind::SpringWasher, Series::Iso, "M12", 0.0, InsertMode::Single, 0.0);
    assert!(has_h_label(&spring.drawing, "d1=12.2") && has_h_label(&spring.drawing, "d2=21.1") && has_h_label(&spring.drawing, "h=2.5"));
    assert!(spring.title.contains("KS B 1324"), "spring washer uses KS B 1324 (DIN 127-A) in both series");
}

#[test]
fn set_assembly_stack_protrusion_and_warning_verdicts() {
    // M12 KS set: plain h=2.5, spring h=2.5, nut m=10 → stack = T + 15.
    let ok = bolt(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0);
    assert_eq!(ok.stack, Some(35.0));
    assert_eq!(ok.min_length, Some(38.5));
    assert_eq!(ok.protrusion, Some(15.0));
    assert_eq!(ok.verdict, Verdict::Ok, "{:?}", ok.checks);
    assert!(has_h_label(&ok.drawing, "T=20") && has_h_label(&ok.drawing, "돌출=15") && has_h_label(&ok.drawing, "L=50"));
    assert!(ok.drawing.labels.iter().any(|l| l.text.contains("평와샤 M12") && l.text.contains("스프링와샤 M12") && l.text.contains("너트 M12")));
    // Exactly two pitches of protrusion is OK; one tenth less is a warning.
    let edge = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 38.5, InsertMode::Set, 20.0);
    assert_eq!(edge.verdict, Verdict::Ok);
    let warn = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 38.0, InsertMode::Set, 20.0);
    assert_eq!(warn.verdict, Verdict::Warn);
    let pc = warn.checks.iter().find(|c| c.id == "protrusion").unwrap();
    assert_eq!(pc.verdict, Verdict::Warn);
    assert!(pc.message.contains("권장 2산 3.5"), "{}", pc.message);
    assert!(warn.drawing.labels.iter().any(|l| l.text.starts_with("[주의]")));
    // A bolt that does not reach the nut's outer face is NG.
    let ng = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 34.0, InsertMode::Set, 20.0);
    assert_eq!(ng.verdict, Verdict::Ng);
    assert!(ng.checks.iter().any(|c| c.id == "engage" && c.verdict == Verdict::Ng && c.message.contains("너트 체결 부족")));
    assert!(ng.checks.iter().any(|c| c.verdict == Verdict::Ng && c.message.contains("닿지 못합니다")));
    // The nut elevation sits at x = k + T + plain h + spring h = 7.5 + 20 + 2.5 + 2.5 = 32.5 (s/2 = 9.5 lines).
    assert!(has_segment(&ok.drawing, (32.5, -9.5), (32.5, 9.5), 1e-6), "nut left face at 32.5");
    assert!(has_segment(&ok.drawing, (42.5, -9.5), (42.5, 9.5), 1e-6), "nut right face at 42.5");
    // The plain washer spans 27.5..30.0 at its outside diameter 24.
    assert!(has_segment(&ok.drawing, (27.5, -12.0), (30.0, -12.0), 1e-6));
    assert!(has_segment(&ok.drawing, (30.0, -10.55), (32.5, -10.55), 1e-6), "spring washer od 21.1");
    // Length and plate hatch (thin 45° lines) exist.
    assert!(ok.drawing.thin.iter().any(|l| l.len() == 2 && ((l[1].y - l[0].y) - (l[1].x - l[0].x)).abs() < 1e-6));
    assert!(ok.checks.iter().all(|c| !c.message.is_empty()));
}

#[test]
fn set_missing_parts_and_input_guards() {
    // M42 has no plain washer (washers end at M36), spring washer and nut exist.
    assert_eq!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M42"), vec!["평와샤"]);
    assert_eq!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M4"), vec!["스프링와샤"]);
    assert!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M12").is_empty());
    let e = compute_fastener(&FastenerInput {
        kind: PartKind::HexBoltPartial,
        series: Series::Ks,
        size: "M42".into(),
        length: 100.0,
        mode: InsertMode::Set,
        plate_t: 20.0,
    })
    .unwrap_err();
    assert!(e.contains("평와샤") && e.contains("세트 조립"), "{e}");
    assert!(min_set_length(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0).is_some());
    assert!(min_set_length(PartKind::HexBoltPartial, Series::Ks, "M42", 20.0).is_none());
    // Set mode is only for hex bolts.
    for kind in [PartKind::HexNut, PartKind::PlainWasher, PartKind::SpringWasher, PartKind::SocketScrew] {
        let e = compute_fastener(&FastenerInput { kind, series: Series::Ks, size: "M12".into(), length: 50.0, mode: InsertMode::Set, plate_t: 20.0 })
            .unwrap_err();
        assert!(e.contains("세트 조립을 지원하지 않습니다"), "{kind:?}: {e}");
    }
    // Plate thickness T: 0, negative, NaN, > 1000 refused.
    for t in [0.0, -5.0, f64::NAN, 1000.5, f64::INFINITY] {
        let e = compute_fastener(&FastenerInput {
            kind: PartKind::HexBoltPartial,
            series: Series::Ks,
            size: "M12".into(),
            length: 50.0,
            mode: InsertMode::Set,
            plate_t: t,
        })
        .unwrap_err();
        assert!(e.contains("판 두께 T"), "T={t}: {e}");
    }
    // Bolt length L: 0, negative, NaN, > 5000 refused.
    for l in [0.0, -10.0, f64::NAN, 5000.1, f64::INFINITY] {
        let e = compute_fastener(&FastenerInput {
            kind: PartKind::HexBoltPartial,
            series: Series::Ks,
            size: "M12".into(),
            length: l,
            mode: InsertMode::Single,
            plate_t: 0.0,
        })
        .unwrap_err();
        assert!(e.contains("볼트 길이 L"), "L={l}: {e}");
    }
    // Unknown size and unknown kind.
    let e = compute_fastener(&FastenerInput {
        kind: PartKind::HexBoltPartial,
        series: Series::Ks,
        size: "M99".into(),
        length: 50.0,
        mode: InsertMode::Single,
        plate_t: 0.0,
    })
    .unwrap_err();
    assert!(e.contains("규격에 없습니다") && e.contains("M3~M64"), "{e}");
    assert!(!fastener_exists(PartKind::HexBoltPartial, Series::Ks, "M33"), "M33 is not a KS annex partial-thread size");
    assert!(fastener_exists(PartKind::HexBoltPartial, Series::Iso, "M33"));
    let e = parse_fastener_params(&json!({ "kind": "wing_nut", "size": "M12" })).unwrap_err();
    assert!(e.contains("알 수 없는 부품 종류"), "{e}");
    let e = parse_fastener_params(&json!({ "kind": "hex_bolt_partial" })).unwrap_err();
    assert!(e.contains("`size`"), "{e}");
    // H-beam guards.
    for l in [-1.0, 30000.5, f64::NAN, f64::INFINITY] {
        let e = compute_hbeam(&HBeamInput { name: "H-200×200×8×12".into(), length: l }).unwrap_err();
        assert!(e.contains("길이 L"), "L={l}: {e}");
    }
    let e = compute_hbeam(&HBeamInput { name: "H-999×999×1×1".into(), length: 1000.0 }).unwrap_err();
    assert!(e.contains("데이터에 없습니다"), "{e}");
}

#[test]
fn hbeam_area_weight_samples_checked_by_hand_formula() {
    // A(cm²) = [2·B·t2 + (H − 2·t2)·t1 + (4 − π)·r²] / 100, unit mass = A × 0.785 (or the source KS value).
    let samples: [(&str, HBeamGroup, f64, f64, f64, f64, f64, f64, f64); 5] = [
        ("H-100×100×6×8", HBeamGroup::Hw, 100.0, 100.0, 6.0, 8.0, 10.0, 21.8984, 17.2),
        ("H-200×200×8×12", HBeamGroup::Hw, 200.0, 200.0, 8.0, 12.0, 13.0, 63.5307, 49.9),
        ("H-400×400×13×21", HBeamGroup::Hw, 400.0, 400.0, 13.0, 21.0, 22.0, 218.6948, 172.0),
        ("H-582×300×12×17", HBeamGroup::Hm, 582.0, 300.0, 12.0, 17.0, 28.0, 174.4857, 137.0),
        ("H-918×303×19×37", HBeamGroup::Hm, 918.0, 303.0, 19.0, 37.0, 28.0, 391.3100, 307.0),
    ];
    for (name, group, h, b, t1, t2, r, area, weight) in samples {
        let beam = find_hbeam(name).unwrap_or_else(|| panic!("{name} missing"));
        assert_eq!(beam.group, group, "{name}");
        assert_eq!((beam.h, beam.b, beam.t1, beam.t2, beam.r), (h, b, t1, t2, r), "{name}");
        let calc = hbeam_area_cm2(h, b, t1, t2, r);
        assert!((calc - area).abs() < 0.01, "{name}: area {calc} vs {area}");
        assert!((beam.area_cm2 - area).abs() < 0.01, "{name}: {:?}", beam.area_cm2);
        assert!((beam.weight_kg_m - weight).abs() < 0.05, "{name}: weight {} vs {weight}", beam.weight_kg_m);
        assert!((beam.weight_kg_m - beam.area_cm2 * 0.785).abs() <= 0.01 * weight, "{name}: source weight vs area×0.785");
    }
    // Every parallel-flange row agrees with the 0.785 kg/m per cm² density within 0.5%.
    for b in hbeams().iter().filter(|b| b.group != HBeamGroup::I) {
        let w = b.area_cm2 * 0.785;
        assert!((w - b.weight_kg_m).abs() <= 0.005 * b.weight_kg_m + 0.05, "{}: {w:.2} vs {}", b.name, b.weight_kg_m);
    }
    // I-beams keep the source table area/weight (tapered flanges: the formula would miss the slope).
    let i = find_hbeam("I-100×75×5×8").unwrap();
    assert_eq!(i.group, HBeamGroup::I);
    assert!((i.area_cm2 - 16.43).abs() < 1e-9 && (i.weight_kg_m - 12.9).abs() < 1e-9);
}

#[test]
fn hbeam_drawing_has_fillet_arcs_section_dims_and_elevation() {
    let res = compute_hbeam(&HBeamInput { name: "h-200x200x8x12".into(), length: 1000.0 }).unwrap();
    assert_eq!(res.beam.name, "H-200×200×8×12");
    let total = res.total_kg.unwrap();
    assert!((total - 49.9).abs() < 0.05, "total {total}");
    let d = &res.drawing;
    for label in ["H=200", "B=200", "t1=8", "t2=12", "r=13", "L=1000"] {
        assert!(has_h_label(d, label), "missing {label}: {:?}", d.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    // Fillet arcs: outline vertices at radius r around all four fillet centres (8 segments → 9 points each).
    let (w, y, r) = (4.0, 100.0, 13.0);
    let centres = [(w + r, y - 12.0 - r), (w + r, -y + 12.0 + r), (-w - r, -y + 12.0 + r), (-w - r, y - 12.0 - r)];
    let outline: Vec<Vec2> = d.outline.iter().flatten().copied().collect();
    for (cx, cy) in centres {
        let n = outline.iter().filter(|p| ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt() - r < 1e-6).count();
        assert!(n >= 9, "fillet arc around ({cx},{cy}) has {n} points");
    }
    // Length elevation: rectangle from x = 100 + 4.2·th to + 1000, top line at y = 100.
    let th = (200.0_f64 / 26.0).clamp(2.5, 14.0);
    let lx0 = 100.0 + 4.2 * th;
    let top_edge = d.outline.iter().any(|l| {
        l.iter().any(|p| (p.x - lx0).abs() < 1e-6 && (p.y - 100.0).abs() < 1e-6)
            && l.iter().any(|p| (p.x - (lx0 + 1000.0)).abs() < 1e-6 && (p.y - 100.0).abs() < 1e-6)
    });
    assert!(top_edge, "length elevation top line missing: {:?}", d.bounds);
    assert!(d.dashed_count_like() > 0);
    // Section only (length 0): no length label, no elevation, total mass None.
    let sec = compute_hbeam(&HBeamInput { name: "H-200×200×8×12".into(), length: 0.0 }).unwrap();
    assert!(sec.total_kg.is_none());
    assert!(!sec.drawing.labels.iter().any(|l| l.text.starts_with("L=")));
    assert!(sec.drawing.bounds.max.x < 260.0, "no elevation when length is 0: {:?}", sec.drawing.bounds);
    assert!(sec.summary.iter().any(|s| s.contains("단면만")));
}

#[test]
fn command_inserts_entities_on_ksparts_layers_and_placement_runs() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    let r = s
        .execute(
            "ksparts",
            &json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "mode": "set", "T": 20, "at": [10, 20] }),
        )
        .unwrap();
    assert_eq!(r["kind"], json!("hex_bolt_partial"));
    assert_eq!(r["verdict"], json!("ok"));
    assert!((r["stack"].as_f64().unwrap() - 35.0).abs() < 1e-9);
    let handles = r["handles"].as_array().unwrap();
    assert!(handles.len() > 40, "entities inserted: {}", handles.len());
    let d = s.doc().unwrap();
    for layer in [LAYER_OUTLINE, LAYER_THIN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT] {
        assert!(d.layer(layer).is_some(), "layer {layer} created");
    }
    assert_eq!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7));
    assert_eq!(d.layer(LAYER_CENTER).unwrap().linetype, "CENTER");
    // Everything landed shifted by the insertion point [10, 20].
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    for e in d.model.iter() {
        if let cadcraft_doc::EntityKind::LwPolyline(p) = &e.kind {
            for v in &p.vertices {
                min_x = min_x.min(v.p.x);
                max_x = max_x.max(v.p.x);
            }
        }
    }
    assert!(min_x > 0.0 && min_x < 15.0, "shifted min x {min_x}");
    assert!(max_x > 50.0, "shifted max x {max_x}");

    // H-beam through the same command defaults to category hbeam when `name` is given.
    let hb = s.execute("ksparts", &json!({ "name": "H-200×200×8×12", "length": 2000 })).unwrap();
    assert_eq!(hb["category"], json!("hbeam"));
    assert!((hb["totalKg"].as_f64().unwrap() - 99.8).abs() < 0.1);

    // Interactive placement: preview follows the cursor, click inserts, Esc cancels.
    let before = s.doc().unwrap().model.iter().count();
    let params = json!({ "category": "fastener", "kind": "hex_nut", "series": "ks", "size": "M10" });
    s.start_ksparts_placement(&params).unwrap();
    assert!(s.running.is_some());
    let preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(preview.len() > 5);
    s.cmdline("5,5").unwrap();
    assert!(s.running.is_none());
    let after = s.doc().unwrap().model.iter().count();
    assert!(after > before + 5, "placed entities: {after} > {before}");
    assert!(s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "size": "M99", "L": 50 })).is_err());
    s.start_ksparts_placement(&json!({ "kind": "hex_bolt_partial", "size": "M99" })).unwrap_err();
    s.start_ksparts_placement(&params).unwrap();
    s.input(Input::Cancel).ok();
    assert!(s.running.is_none());
}

#[test]
fn existing_ksparts_layer_settings_are_kept_and_missing_layers_get_the_defaults() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    {
        let d = s.doc_mut().unwrap();
        d.ensure_layer(LAYER_OUTLINE);
        if let Some(l) = d.layer_mut(LAYER_OUTLINE) {
            l.color = Color::Index(4);
            l.linetype = "HIDDEN".into();
        }
    }
    s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10" })).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(4), "a user-set layer colour is kept");
    assert_eq!(d.layer(LAYER_OUTLINE).unwrap().linetype, "HIDDEN", "a user-set linetype is kept");
    assert_eq!(d.layer(LAYER_THIN).unwrap().color, Color::Index(8), "new layers get the KSPARTS defaults");
    assert_eq!(d.layer(LAYER_CENTER).unwrap().linetype, "CENTER");
}

#[test]
fn json_defaults_aliases_and_summary_lines() {
    let p = parse_fastener_params(&json!({ "kind": "bolt", "series": "iso", "size": "12" })).unwrap();
    assert_eq!(p.kind, PartKind::HexBoltPartial);
    assert_eq!(p.series, Series::Iso);
    assert_eq!(p.size, "M12");
    assert_eq!(p.length, 30.0, "default length is 5 mm steps of 2.5d");
    assert_eq!(p.mode, InsertMode::Single);
    let p = parse_fastener_params(&json!({ "kind": "hex_bolt_full", "size": "m16", "L": 60, "mode": "세트", "T": 12 })).unwrap();
    assert_eq!((p.size.as_str(), p.length, p.mode, p.plate_t), ("M16", 60.0, InsertMode::Set, 12.0));
    let h = parse_hbeam_params(&json!({ "name": "H-200×200×8×12" })).unwrap();
    assert_eq!(h.length, 1000.0);
    let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0);
    assert!(r.summary.iter().any(|s| s.contains("KS B 1002 부속서")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1326 부속서")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1324")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1012 부속서") && s.contains("m 10")));
    // Every listed size builds a valid drawing (all kinds, both series).
    for kind in KINDS {
        for series in [Series::Ks, Series::Iso] {
            for size in sizes_of(kind, series) {
                let l = if kind.is_bolt_like() { 60.0 } else { 0.0 };
                let res = compute_fastener(&FastenerInput { kind, series, size: size.into(), length: l, mode: InsertMode::Single, plate_t: 0.0 })
                    .unwrap_or_else(|e| panic!("{kind:?} {series:?} {size}: {e}"));
                assert!(res.drawing.outline.len() >= 3 && res.drawing.labels.len() >= 4, "{kind:?} {series:?} {size}");
            }
        }
    }
    // Every H-beam builds with a section only; the whole table stays finite.
    for name in hbeam_names(None) {
        let res = compute_hbeam(&HBeamInput { name: name.into(), length: 0.0 }).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!res.drawing.outline.is_empty() && res.drawing.labels.len() >= 4, "{name}");
    }
    assert_eq!(hbeam_names(Some(HBeamGroup::Hw)).len(), 39);
    assert_eq!(hbeam_names(None).len(), 122);
}

trait DashedCount {
    fn dashed_count_like(&self) -> usize;
}

impl DashedCount for KsDrawing {
    /// Thin polylines in the H-beam elevation are dashes (2-point lines): count them.
    fn dashed_count_like(&self) -> usize {
        self.thin.iter().filter(|l| l.len() == 2 && (l[1].x - l[0].x).abs() > (l[1].y - l[0].y).abs()).count()
    }
}

/// Writes the actual engine geometry to `$KSPARTS_DUMP_DIR/{fastener_set,hbeam}.json` for the
/// review PNGs (skipped when the variable is unset).
#[test]
fn dump_geometry_for_review_images_when_requested() {
    let Ok(dir) = std::env::var("KSPARTS_DUMP_DIR") else { return };
    let _ = std::fs::create_dir_all(&dir);
    let set = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0);
    let single = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    let hb = compute_hbeam(&HBeamInput { name: "H-200×200×8×12".into(), length: 600.0 }).unwrap();
    for (file, title, d, checks) in [
        ("fastener_set.json", set.title.clone(), set.drawing.clone(), set.checks.clone()),
        ("fastener_single.json", single.title.clone(), single.drawing.clone(), single.checks.clone()),
        ("hbeam.json", hb.title.clone(), hb.drawing.clone(), hb.checks.clone()),
    ] {
        let v = json!({
            "title": title,
            "outline": d.outline.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "thin": d.thin.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "center": d.center.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "dims": d.dims.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "labels": d.labels.iter().map(|t| json!({ "at": [t.at.x, t.at.y], "text": t.text, "height": t.height, "rotation": t.rotation })).collect::<Vec<_>>(),
            "checks": checks.iter().map(|c| json!({ "label": c.label, "verdict": c.verdict.label(), "message": c.message })).collect::<Vec<_>>(),
        });
        std::fs::write(std::path::Path::new(&dir).join(file), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    }
}
