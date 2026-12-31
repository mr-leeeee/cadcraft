use super::*;
use serde_json::json;
use std::collections::BTreeSet;

fn clean() -> DrawOptions {
    DrawOptions::default()
}

fn annot(dims: bool, title: bool) -> DrawOptions {
    DrawOptions { include_center: true, include_dims: dims, include_title: title, include_plate: false, include_block: false }
}

fn fin(kind: PartKind, series: Series, size: &str, length: f64, mode: InsertMode, plate_t: f64) -> FastenerInput {
    FastenerInput { kind, series, size: size.into(), length, mode, plate_t, view: FastenerView::Front, options: clean(), rotation_deg: 0.0 }
}

fn bolt(kind: PartKind, series: Series, size: &str, length: f64, mode: InsertMode, plate_t: f64) -> FastenerResult {
    compute_fastener(&fin(kind, series, size, length, mode, plate_t)).expect("fastener computes")
}

#[allow(clippy::too_many_arguments)]
fn bolt_with(
    kind: PartKind,
    series: Series,
    size: &str,
    length: f64,
    mode: InsertMode,
    plate_t: f64,
    view: FastenerView,
    options: DrawOptions,
) -> FastenerResult {
    compute_fastener(&FastenerInput { kind, series, size: size.into(), length, mode, plate_t, view, options, rotation_deg: 0.0 })
        .expect("fastener computes")
}

fn hb(name: &str, length: f64, view: BeamView, options: DrawOptions) -> HBeamResult {
    compute_hbeam(&HBeamInput { name: name.into(), length, view, options, rotation_deg: 0.0 }).expect("hbeam computes")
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

/// Axis-aligned box of a label's extent (matches [`KsDrawing::bounds`]).
fn label_aabb(t: &KsText) -> (f64, f64, f64, f64) {
    let w = ksparts_text_width(&t.text, t.height);
    let dir = Vec2::new(t.rotation.cos(), t.rotation.sin());
    let up = Vec2::new(-t.rotation.sin(), t.rotation.cos());
    let pts = if t.right {
        [t.at - dir * w, t.at, t.at + up * t.height, t.at - dir * w + up * t.height]
    } else {
        [t.at, t.at + dir * w, t.at + dir * w + up * t.height, t.at + up * t.height]
    };
    let minx = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let maxx = pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    let miny = pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let maxy = pts.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    (minx, miny, maxx, maxy)
}

fn assert_no_label_overlap(name: &str, d: &KsDrawing) {
    let boxes: Vec<(&str, (f64, f64, f64, f64))> = d.labels.iter().map(|t| (t.text.as_str(), label_aabb(t))).collect();
    for i in 0..boxes.len() {
        for j in (i + 1)..boxes.len() {
            let a = boxes[i].1;
            let b = boxes[j].1;
            let eps = 1e-6;
            let overlap = a.0 < b.2 - eps && b.0 < a.2 - eps && a.1 < b.3 - eps && b.1 < a.3 - eps;
            assert!(!overlap, "{name}: labels overlap\n  {:?} {:?}\n  {:?} {:?}", boxes[i].0, a, boxes[j].0, b);
        }
    }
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
        // The set basepoint is the bolt head bearing face on the centreline, so x = 0 is the head
        // underside (the plate spans 0..T).
        let t = r.input.plate_t;
        let sp = r.set_parts.as_ref().unwrap();
        let x_n0 = t + sp.plain.h.unwrap() + sp.spring.h.unwrap();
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
fn default_drawing_is_the_clean_part_geometry_only() {
    // Single bolt, default: front view only, no title, no dimensions, centre line on.
    let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    let d = &r.drawing;
    assert!(d.dims.is_empty(), "no dimension lines by default");
    assert!(d.labels.is_empty(), "no title or dimension text by default");
    assert!(!d.outline.is_empty() && !d.thin.is_empty() && !d.center.is_empty(), "outer, thin and centre lines drawn");
    assert!(d.bounds.min.x < -7.0 && d.bounds.min.x > -11.0, "head top face at x = -k (k = 7.5) with the centre line just past it: {:?}", d.bounds);
    assert!(
        d.bounds.max.x > 50.0 && d.bounds.max.x < 55.0,
        "front view spans the bolt length from the head underside (x = 0) to x = L: {:?}",
        d.bounds
    );

    // Set assembly, default: the plate is not drawn, its thickness only spaces the washers and nut.
    let s = bolt(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0);
    let sd = &s.drawing;
    assert!(sd.dims.is_empty() && sd.labels.is_empty());
    assert!(!sd.outline.iter().any(|l| l.iter().any(|p| p.x.abs() < 1e-9 && (p.y.abs() - 19.0).abs() < 1e-9)), "no plate corner at the head face");
    // The visible shank bridges the T gap between the head underside (x=0) and the plain washer (x=20).
    assert!(has_segment(sd, (0.0, 6.0), (20.0, 6.0), 1e-6), "shank top line across the T gap");
    assert!(has_segment(sd, (0.0, -6.0), (20.0, -6.0), 1e-6), "shank bottom line across the T gap");
    // No hatch (45° thin lines) without include_plate.
    assert!(!sd.thin.iter().any(|l| l.len() == 2 && ((l[1].y - l[0].y) - (l[1].x - l[0].x)).abs() < 1e-6), "no plate hatch by default");
    // Washers and nut keep their T-based positions (plain washer 20..22.5, spring 22.5..25, nut 25..35).
    assert!(has_segment(sd, (20.0, -12.0), (22.5, -12.0), 1e-6));
    assert!(has_segment(sd, (25.0, -9.5), (25.0, 9.5), 1e-6));
    assert!(has_segment(sd, (35.0, -9.5), (35.0, 9.5), 1e-6));

    // H-beam, default: section only, no dimensions, no title, centre cross on.
    let h = hb("H-200×200×8×12", 1000.0, BeamView::Section, clean());
    let hd = &h.drawing;
    assert!(hd.dims.is_empty() && hd.labels.is_empty());
    assert_eq!(hd.outline.len(), 1, "only the section outline");
    assert!(!hd.center.is_empty(), "centre lines drawn as dashes");
    assert!(hd.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9)), "horizontal centre line");
    assert!(hd.center.iter().any(|l| l.iter().all(|p| p.x.abs() < 1e-9)), "vertical centre line");
    assert!(hd.bounds.max.x < 120.0 && hd.bounds.min.x > -120.0, "no elevation beside the section: {:?}", hd.bounds);
    assert!(hd.thin.is_empty(), "no elevation hidden lines in the section-only view");
}

#[test]
fn single_bolt_draws_views_dims_and_thread_simple_lines() {
    let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    assert_eq!(r.verdict, Verdict::Ok);
    assert_eq!(r.thread_length, 30.0, "b = 2d+6 = 30 for L <= 125");
    assert!((r.minor_d - (12.0 - 1.2269 * 1.75)).abs() < 1e-9);
    assert!(r.title.contains("M12×50") && r.title.contains("KS B 1002 부속서"));
    let d = &r.drawing;
    assert!(d.outline.len() > 10 && d.thin.len() >= 2 && !d.center.is_empty());
    // Thread simple line: thin root lines at ±d3/2 running along the threaded 30 mm of the shank
    // (from the thread start x = 50 − 30 = 20 to the chamfer start x = 50 − 1.2 = 48.8).
    let root = r.minor_d / 2.0;
    for sign in [1.0_f64, -1.0] {
        let found = d.thin.iter().any(|l| {
            l.len() == 2
                && (l[0].y - sign * root).abs() < 1e-9
                && (l[1].y - sign * root).abs() < 1e-9
                && l.iter().all(|p| (p.x - 20.0).abs() < 1e-9 || (p.x - 48.8).abs() < 1e-6)
        });
        assert!(found, "thread root line at y={sign}*{root} missing");
    }
    // Outer shank outline at ±d/2 and the thread start line (thick) at x = 20.
    assert!(has_segment(d, (0.0, 6.0), (48.8, 6.0), 1e-6));
    assert!(has_segment(d, (20.0, -6.0), (20.0, 6.0), 1e-6));
    // Centre line on the centre layer along the axis (drawn as dashes spanning the drawing).
    let axis_x: Vec<f64> = d.center.iter().filter(|l| l.iter().all(|p| p.y.abs() < 1e-9)).flatten().map(|p| p.x).collect();
    assert!(axis_x.iter().any(|x| *x < 0.0) && axis_x.iter().any(|x| *x > 49.0), "axis centre line spans the view: {axis_x:?}");

    // Front + dimensions + title: all labels present.
    let ann = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0, FastenerView::Front, annot(true, true));
    assert!(!ann.drawing.dims.is_empty());
    for label in ["L=50", "b=30", "k=7.5", "d=12"] {
        assert!(has_h_label(&ann.drawing, label), "missing label {label}: {:?}", ann.drawing.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    assert!(ann.drawing.labels.iter().any(|l| l.text.contains("M12×50 육각볼트")));

    // Both views: the end view sits left of the elevation, flush with the head.
    let both = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0, FastenerView::Both, annot(true, true));
    assert!(both.drawing.bounds.min.x < -19.0, "end view sits left of the head: {:?}", both.drawing.bounds);
    for label in ["L=50", "b=30", "k=7.5", "d=12", "s=19", "e=21.1"] {
        assert!(has_h_label(&both.drawing, label), "missing label {label}");
    }
    assert_no_label_overlap("bolt both annot", &both.drawing);

    // Side (end) view only: a hexagon face centred on the insertion point, no shank.
    let side = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0, FastenerView::Side, annot(false, false));
    let sd = &side.drawing;
    assert!(sd.labels.is_empty() && sd.dims.is_empty());
    assert!(sd.outline.iter().any(|l| l.len() == 7 && l.first() == l.last()), "closed hexagon outline");
    assert!(sd.bounds.max.x <= 13.0 && sd.bounds.min.x >= -13.0, "end view only around the origin: {:?}", sd.bounds);
    assert!(sd.center.iter().any(|l| l.iter().all(|p| p.y.abs() < 1e-9)), "horizontal centre line");
    assert!(sd.center.iter().any(|l| l.iter().all(|p| p.x.abs() < 1e-9)), "vertical centre line");
    let side_ann = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0, FastenerView::Side, annot(true, false));
    assert!(has_h_label(&side_ann.drawing, "s=19") && has_h_label(&side_ann.drawing, "e=21.1"));
}

#[test]
fn thread_length_classes_and_full_thread_bolts() {
    assert_eq!(thread_length_ref(12.0, 50.0), 30.0);
    assert_eq!(thread_length_ref(12.0, 125.0), 30.0);
    assert_eq!(thread_length_ref(12.0, 125.1), 36.0);
    assert_eq!(thread_length_ref(12.0, 200.0), 36.0);
    assert_eq!(thread_length_ref(12.0, 200.1), 49.0);
    let long = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 150.0, InsertMode::Single, 0.0, FastenerView::Front, annot(true, false));
    assert_eq!(long.thread_length, 36.0);
    assert!(has_h_label(&long.drawing, "b=36"));
    // L shorter than the reference b is drawn threaded to the end.
    let short = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0, InsertMode::Single, 0.0, FastenerView::Front, annot(true, false));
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
    let sc = bolt_with(PartKind::SocketScrew, Series::Ks, "M10", 40.0, InsertMode::Single, 0.0, FastenerView::Front, annot(true, true));
    assert!(sc.title.contains("KS B 1176"));
    assert!(has_h_label(&sc.drawing, "dk=16") && has_h_label(&sc.drawing, "L=40") && has_h_label(&sc.drawing, "k=10"));
    assert!(sc.checks.iter().all(|c| c.verdict == Verdict::Ok));

    let nut = bolt_with(PartKind::HexNut, Series::Ks, "M10", 0.0, InsertMode::Single, 0.0, FastenerView::Both, annot(true, true));
    assert!(nut.title.contains("M10 육각너트"));
    assert!(has_h_label(&nut.drawing, "m=8") && has_h_label(&nut.drawing, "s=17") && has_h_label(&nut.drawing, "e=18.9"));
    assert!(nut.drawing.thin.iter().any(|l| l.len() >= 30), "internal thread 3/4 circle (thin)");

    let plain = bolt_with(PartKind::PlainWasher, Series::Ks, "M12", 0.0, InsertMode::Single, 0.0, FastenerView::Both, annot(true, true));
    assert!(has_h_label(&plain.drawing, "d1=13") && has_h_label(&plain.drawing, "d2=24") && has_h_label(&plain.drawing, "h=2.5"));
    let spring = bolt_with(PartKind::SpringWasher, Series::Iso, "M12", 0.0, InsertMode::Single, 0.0, FastenerView::Both, annot(true, true));
    assert!(has_h_label(&spring.drawing, "d1=12.2") && has_h_label(&spring.drawing, "d2=21.1") && has_h_label(&spring.drawing, "h=2.5"));
    assert!(spring.title.contains("KS B 1324"), "spring washer uses KS B 1324 (DIN 127-A) in both series");

    // Clean defaults for each kind: no text, no dimension lines, centre lines only as annotation.
    for kind in KINDS {
        let r = bolt(kind, Series::Ks, "M12", 40.0, InsertMode::Single, 0.0);
        assert!(r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{kind:?} default is clean");
        assert!(!r.drawing.center.is_empty(), "{kind:?} has the centre line by default");
    }
    // Front and side views for the washer, nut and socket screw.
    let wf = bolt_with(PartKind::PlainWasher, Series::Ks, "M12", 0.0, InsertMode::Single, 0.0, FastenerView::Front, clean());
    assert!(wf.drawing.bounds.max.x <= 6.6 && wf.drawing.bounds.max.y <= 12.1, "washer edge view only: {:?}", wf.drawing.bounds);
    let ws = bolt_with(PartKind::PlainWasher, Series::Ks, "M12", 0.0, InsertMode::Single, 0.0, FastenerView::Side, clean());
    assert!(ws.drawing.outline.iter().any(|l| l.len() > 50), "washer face circles");
    let ns = bolt_with(PartKind::HexNut, Series::Ks, "M10", 0.0, InsertMode::Single, 0.0, FastenerView::Side, clean());
    assert!(ns.drawing.bounds.max.x <= 12.0 && ns.drawing.bounds.min.x >= -19.0, "nut end view only: {:?}", ns.drawing.bounds);
    let nf = bolt(PartKind::HexNut, Series::Ks, "M10", 0.0, InsertMode::Single, 0.0);
    assert!(nf.drawing.bounds.max.x <= 9.6 && nf.drawing.bounds.max.y <= 9.5, "nut elevation only: {:?}", nf.drawing.bounds);
    let ss = bolt_with(PartKind::SocketScrew, Series::Ks, "M10", 40.0, InsertMode::Single, 0.0, FastenerView::Side, annot(true, false));
    assert!(ss.drawing.bounds.max.x <= 10.3 && ss.drawing.bounds.min.x >= -17.0, "socket head face only: {:?}", ss.drawing.bounds);
    assert!(has_h_label(&ss.drawing, "dk=16") && has_h_label(&ss.drawing, "s=8"));
}

#[test]
fn set_assembly_stack_protrusion_and_warning_verdicts() {
    // M12 KS set: plain h=2.5, spring h=2.5, nut m=10 → stack = T + 15.
    let ok = bolt(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0);
    assert_eq!(ok.stack, Some(35.0));
    assert_eq!(ok.min_length, Some(38.5));
    assert_eq!(ok.protrusion, Some(15.0));
    assert_eq!(ok.verdict, Verdict::Ok, "{:?}", ok.checks);
    // The nut elevation sits at x = T + plain h + spring h = 20 + 2.5 + 2.5 = 25 (s/2 = 9.5 lines).
    assert!(has_segment(&ok.drawing, (25.0, -9.5), (25.0, 9.5), 1e-6), "nut left face at 25");
    assert!(has_segment(&ok.drawing, (35.0, -9.5), (35.0, 9.5), 1e-6), "nut right face at 35");
    // The plain washer spans 20..22.5 at its outside diameter 24.
    assert!(has_segment(&ok.drawing, (20.0, -12.0), (22.5, -12.0), 1e-6));
    assert!(has_segment(&ok.drawing, (22.5, -10.55), (25.0, -10.55), 1e-6), "spring washer od 21.1");
    assert!(ok.checks.iter().all(|c| !c.message.is_empty()));

    // Exactly two pitches of protrusion is OK; one tenth less is a warning.
    let edge = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 38.5, InsertMode::Set, 20.0);
    assert_eq!(edge.verdict, Verdict::Ok);
    let warn = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 38.0, InsertMode::Set, 20.0);
    assert_eq!(warn.verdict, Verdict::Warn);
    let pc = warn.checks.iter().find(|c| c.id == "protrusion").unwrap();
    assert_eq!(pc.verdict, Verdict::Warn);
    assert!(pc.message.contains("권장 2산 3.5"), "{}", pc.message);
    // The warning only enters the drawing with the title block switched on.
    assert!(!warn.drawing.labels.iter().any(|l| l.text.starts_with("[주의]")), "clean default has no title/warning text");
    let warn_titled = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 38.0, InsertMode::Set, 20.0, FastenerView::Front, annot(false, true));
    assert!(warn_titled.drawing.labels.iter().any(|l| l.text.starts_with("[주의]")));
    // A bolt that does not reach the nut's outer face is NG.
    let ng = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 34.0, InsertMode::Set, 20.0);
    assert_eq!(ng.verdict, Verdict::Ng);
    assert!(ng.checks.iter().any(|c| c.id == "engage" && c.verdict == Verdict::Ng && c.message.contains("너트 체결 부족")));
    assert!(ng.checks.iter().any(|c| c.verdict == Verdict::Ng && c.message.contains("닿지 못합니다")));
}

#[test]
fn set_annotation_plate_and_side_views() {
    // Dimensions (with the plate shown, so T is dimensioned too) and title.
    let plate_annot = DrawOptions { include_center: true, include_dims: true, include_title: true, include_plate: true, include_block: false };
    let ann = bolt_with(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0, FastenerView::Front, plate_annot);
    assert!(has_h_label(&ann.drawing, "T=20") && has_h_label(&ann.drawing, "돌출=15") && has_h_label(&ann.drawing, "L=50"));
    assert!(ann.drawing.labels.iter().any(|l| l.text.contains("평와샤 M12") && l.text.contains("스프링와샤 M12") && l.text.contains("너트 M12")));
    // Plate hatch (thin 45° lines) and the plate outline exist with include_plate.
    assert!(ann.drawing.thin.iter().any(|l| l.len() == 2 && ((l[1].y - l[0].y) - (l[1].x - l[0].x)).abs() < 1e-6));
    assert!(has_segment(&ann.drawing, (0.0, -23.605), (20.0, -23.605), 1e-3), "plate bottom edge");
    // Without the plate option, include_dims still adds L and 돌출 but not the T dimension.
    let dims_only = bolt_with(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0, FastenerView::Front, annot(true, false));
    assert!(has_h_label(&dims_only.drawing, "L=50") && has_h_label(&dims_only.drawing, "돌출=15"));
    assert!(!has_h_label(&dims_only.drawing, "T=20"), "no T dimension without the plate");
    assert!(!dims_only.drawing.thin.iter().any(|l| l.len() == 2 && ((l[1].y - l[0].y) - (l[1].x - l[0].x)).abs() < 1e-6));

    // Side view of the set: plain washer rim + nut hexagon + bolt end thread circles; Both = front + side.
    let side = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0, FastenerView::Side, clean());
    assert!(side.drawing.outline.iter().any(|l| l.len() == 61 && (l[0] - l[60]).len() < 1e-9), "plain washer rim circle");
    assert!(side.drawing.outline.iter().any(|l| l.len() == 7 && l.first() == l.last()), "nut hexagon");
    assert!(side.drawing.bounds.max.x <= 14.3 && side.drawing.bounds.min.x >= -14.3, "side view only around the origin: {:?}", side.drawing.bounds);
    let both = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0, FastenerView::Both, annot(true, true));
    assert!(both.drawing.bounds.min.x < -25.0 && both.drawing.bounds.max.x > 49.0, "front and side views: {:?}", both.drawing.bounds);
    for label in ["L=50", "돌출=15", "s=19"] {
        assert!(has_h_label(&both.drawing, label), "missing {label}");
    }
    assert_no_label_overlap("set both annot", &both.drawing);
}

#[test]
fn set_missing_parts_and_input_guards() {
    // M42 has no plain washer (washers end at M36), spring washer and nut exist.
    assert_eq!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M42"), vec!["평와샤"]);
    assert_eq!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M4"), vec!["스프링와샤"]);
    assert!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M12").is_empty());
    let e = compute_fastener(&fin(PartKind::HexBoltPartial, Series::Ks, "M42", 100.0, InsertMode::Set, 20.0)).unwrap_err();
    assert!(e.contains("평와샤") && e.contains("세트 조립"), "{e}");
    assert!(min_set_length(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0).is_some());
    assert!(min_set_length(PartKind::HexBoltPartial, Series::Ks, "M42", 20.0).is_none());
    // Set mode is only for hex bolts.
    for kind in [PartKind::HexNut, PartKind::PlainWasher, PartKind::SpringWasher, PartKind::SocketScrew] {
        let e = compute_fastener(&fin(kind, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0)).unwrap_err();
        assert!(e.contains("세트 조립을 지원하지 않습니다"), "{kind:?}: {e}");
    }
    // Plate thickness T: 0, negative, NaN, > 1000 refused.
    for t in [0.0, -5.0, f64::NAN, 1000.5, f64::INFINITY] {
        let e = compute_fastener(&fin(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, t)).unwrap_err();
        assert!(e.contains("판 두께 T"), "T={t}: {e}");
    }
    // Bolt length L: 0, negative, NaN, > 5000 refused.
    for l in [0.0, -10.0, f64::NAN, 5000.1, f64::INFINITY] {
        let e = compute_fastener(&fin(PartKind::HexBoltPartial, Series::Ks, "M12", l, InsertMode::Single, 0.0)).unwrap_err();
        assert!(e.contains("볼트 길이 L"), "L={l}: {e}");
    }
    // Rotation must be a finite number.
    let e = compute_fastener(&FastenerInput {
        rotation_deg: f64::NAN,
        ..fin(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0)
    })
    .unwrap_err();
    assert!(e.contains("회전 각도"), "{e}");
    // Unknown size and unknown kind.
    let e = compute_fastener(&fin(PartKind::HexBoltPartial, Series::Ks, "M99", 50.0, InsertMode::Single, 0.0)).unwrap_err();
    assert!(e.contains("규격에 없습니다") && e.contains("M3~M64"), "{e}");
    assert!(!fastener_exists(PartKind::HexBoltPartial, Series::Ks, "M33"), "M33 is not a KS annex partial-thread size");
    assert!(fastener_exists(PartKind::HexBoltPartial, Series::Iso, "M33"));
    let e = parse_fastener_params(&json!({ "kind": "wing_nut", "size": "M12" })).unwrap_err();
    assert!(e.contains("알 수 없는 부품 종류"), "{e}");
    let e = parse_fastener_params(&json!({ "kind": "hex_bolt_partial" })).unwrap_err();
    assert!(e.contains("`size`"), "{e}");
    // H-beam guards.
    for l in [-1.0, 30000.5, f64::NAN, f64::INFINITY] {
        let e =
            compute_hbeam(&HBeamInput { name: "H-200×200×8×12".into(), length: l, view: BeamView::Section, options: clean(), rotation_deg: 0.0 })
                .unwrap_err();
        assert!(e.contains("길이 L"), "L={l}: {e}");
    }
    let e =
        compute_hbeam(&HBeamInput { name: "H-999×999×1×1".into(), length: 1000.0, view: BeamView::Section, options: clean(), rotation_deg: 0.0 })
            .unwrap_err();
    assert!(e.contains("데이터에 없습니다"), "{e}");
    // Elevation views need a positive length.
    for view in [BeamView::Elevation, BeamView::Both] {
        let e = compute_hbeam(&HBeamInput { name: "H-200×200×8×12".into(), length: 0.0, view, options: clean(), rotation_deg: 0.0 }).unwrap_err();
        assert!(e.contains("길이 L이 0보다 커야"), "{view:?}: {e}");
    }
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
    let res = hb("h-200x200x8x12", 1000.0, BeamView::Both, annot(true, true));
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
    assert_no_label_overlap("hbeam both annot", d);

    // Section only (default view = section) ignores the length for geometry: no L label, no elevation.
    let sec = hb("H-200×200×8×12", 1000.0, BeamView::Section, annot(true, true));
    assert!(sec.total_kg.is_some(), "total mass still computed for the summary panel");
    assert!(has_h_label(&sec.drawing, "H=200") && has_h_label(&sec.drawing, "t2=12"));
    assert!(!sec.drawing.labels.iter().any(|l| l.text.starts_with("L=")), "no length elevation in the section view");
    assert!(sec.drawing.bounds.max.x < 160.0, "no elevation beside the section: {:?}", sec.drawing.bounds);
    assert!(sec.drawing.labels.iter().any(|l| l.text.contains("단위중량")));
    assert_no_label_overlap("hbeam section annot", &sec.drawing);

    // Elevation view only: the rectangle starts at the insertion point, H dimension on the left.
    let elev = hb("H-200×200×8×12", 600.0, BeamView::Elevation, annot(true, true));
    let ed = &elev.drawing;
    assert!(
        ed.outline.iter().any(|l| l.iter().any(|p| p.x.abs() < 1e-9 && (p.y - 100.0).abs() < 1e-6) && l.iter().any(|p| (p.x - 600.0).abs() < 1e-6)),
        "elevation from x=0 to L"
    );
    assert!(has_h_label(ed, "H=200") && has_h_label(ed, "L=600"));
    assert!(!has_h_label(ed, "B=200") && !has_h_label(ed, "t2=12"), "no section dimensions in the elevation view");
    assert_no_label_overlap("hbeam elevation annot", ed);
    // Elevation without dimensions/title is a plain rectangle with hidden flange lines and a centre line.
    let elev_clean = hb("H-200×200×8×12", 600.0, BeamView::Elevation, clean());
    assert!(elev_clean.drawing.labels.is_empty() && elev_clean.drawing.dims.is_empty());
    assert_eq!(elev_clean.drawing.outline.len(), 1);
    assert!(elev_clean.drawing.bounds.min.x >= -13.0 && elev_clean.drawing.bounds.min.x <= -10.0);
    assert!(elev_clean.drawing.bounds.max.x >= 600.0 + 10.0 && elev_clean.drawing.bounds.max.x <= 600.0 + 13.0);
}

#[test]
fn rotation_turns_the_drawing_about_the_insertion_point() {
    let base = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    let rot90 =
        compute_fastener(&FastenerInput { rotation_deg: 90.0, ..fin(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0) })
            .unwrap();
    // (x, y) → (−y, x): the shank now runs up the +y axis from the bearing face at the origin.
    assert!(has_segment(&rot90.drawing, (-6.0, 0.0), (-6.0, 48.8), 1e-6), "shank top line rotated to the left side");
    assert!(has_segment(&rot90.drawing, (6.0, 0.0), (6.0, 48.8), 1e-6), "shank bottom line rotated to the right side");
    assert!(
        rot90.drawing.bounds.max.y > 49.0 && rot90.drawing.bounds.min.y < -7.0 && rot90.drawing.bounds.min.y > -12.0,
        "{:?}",
        rot90.drawing.bounds
    );
    assert!((rot90.drawing.bounds.max.x - base.drawing.bounds.max.y).abs() < 1e-9);
    // Rotating four times by 90° returns to the start.
    let r270 =
        compute_fastener(&FastenerInput { rotation_deg: 270.0, ..fin(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0) })
            .unwrap();
    let full =
        compute_fastener(&FastenerInput { rotation_deg: 360.0, ..fin(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0) })
            .unwrap();
    let set0 = bolt(PartKind::HexBoltPartial, Series::Ks, "12", 50.0, InsertMode::Set, 20.0);
    assert_eq!(full.drawing, set0.drawing, "360° is the identity");
    assert!(!r270.drawing.outline.is_empty() && r270.drawing.bounds.min.x < 0.0 && r270.drawing.bounds.min.x > -60.0);
    // Rotation carries labels with the geometry (text turns with the drawing).
    let ann = compute_fastener(&FastenerInput {
        rotation_deg: 90.0,
        view: FastenerView::Both,
        options: annot(true, true),
        ..fin(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0)
    })
    .unwrap();
    let l = ann.drawing.labels.iter().find(|l| l.text == "L=50").unwrap();
    assert!((l.rotation - (std::f64::consts::FRAC_PI_2)).abs() < 1e-9);
    assert_no_label_overlap("bolt both rotated annot", &ann.drawing);
    // H-beam rotation too.
    let hb90 =
        compute_hbeam(&HBeamInput {
            name: "H-200×200×8×12".into(), length: 600.0, view: BeamView::Elevation, options: clean(), rotation_deg: 90.0
        })
        .unwrap();
    let hb = hb90.drawing.bounds;
    assert!(hb.min.x >= -101.0 && hb.min.x <= -99.0 && hb.max.x >= 99.0 && hb.max.x <= 101.0, "rotated elevation spans x ±H/2: {:?}", hb);
    assert!(hb.min.y < 0.0 && hb.min.y > -13.0 && hb.max.y > 610.0, "rotated elevation runs up the +y axis: {:?}", hb);
}

#[test]
#[allow(clippy::cognitive_complexity)]
fn clean_command_inserts_one_block_with_attributes_by_default() {
    use cadcraft_doc::EntityKind;
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    // Default call (3rd patch): one INSERT on KSP_PART whose block holds the clean geometry and the
    // eight invisible ATTDEF/ATTRIB values.
    let clean_r = s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10", "at": [10, 20] })).unwrap();
    assert_eq!(clean_r["view"], json!("front"));
    assert_eq!(clean_r["options"], json!({ "center": true, "dims": false, "title": false, "plate": false, "block": true }));
    assert_eq!(clean_r["rotation"], json!(0.0));
    assert_eq!(clean_r["block"], json!(true));
    assert_eq!(clean_r["material"], json!("SS400"));
    let name = clean_r["blockName"].as_str().unwrap();
    assert!(name.starts_with("KSP_FAST_M10_"), "block name: {name}");
    let d = s.doc().unwrap();
    let handles = clean_r["handles"].as_array().unwrap();
    assert_eq!(handles.len(), 1, "one INSERT only");
    assert_eq!(d.model.iter().count(), 1);
    let e = d.model.iter().next().unwrap();
    assert_eq!(e.common.layer, LAYER_PART);
    let EntityKind::Insert(ins) = &e.kind else { panic!("expected INSERT, got {:?}", e.kind) };
    assert_eq!(ins.block, name);
    assert_eq!((ins.insert.x, ins.insert.y), (10.0, 20.0));
    assert_eq!(ins.attribs.len(), 8, "eight ATTRIBs");
    let attr = |tag: &str| ins.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
    assert_eq!(attr("CATEGORY"), "체결류");
    assert_eq!(attr("SPEC"), "M10");
    assert_eq!(attr("LENGTH"), "0");
    assert_eq!(attr("MATERIAL"), "SS400");
    assert!(!attr("KS_STD").is_empty() && !attr("PART_NAME").is_empty() && !attr("MASS").is_empty());
    assert!(ins.attribs.iter().all(|a| a.invisible), "ATTRIBs are hidden on the drawing");
    // The block definition carries the clean geometry: outline + centre only, no text/dim geometry.
    let b = d.block(name).expect("block defined");
    let on_blk = |layer: &str| b.entities.iter().filter(|e| e.common.layer == layer).count();
    assert!(on_blk(LAYER_OUTLINE) > 0 && on_blk(LAYER_CENTER) > 0);
    assert_eq!(on_blk(LAYER_THIN), 0, "no hidden/thread thin lines on a clean nut elevation");
    assert_eq!(on_blk(LAYER_DIM), 0, "no dimension entities by default");
    let attdefs: Vec<&str> =
        b.entities.iter().filter_map(|e| if let EntityKind::AttDef(a) = &e.kind { Some(a.tag.as_str()) } else { None }).collect();
    assert_eq!(attdefs, vec!["KS_STD", "CATEGORY", "PART_NAME", "SPEC", "LENGTH", "MATERIAL", "UNIT_MASS", "MASS"]);
    // A second identical insertion reuses the block definition.
    let r2 = s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10", "at": [80, 20] })).unwrap();
    assert_eq!(r2["blockName"], clean_r["blockName"]);
    assert_eq!(s.doc().unwrap().blocks.len(), 1, "same part reuses the same block");

    // include_block = false keeps the 1st/2nd patch behaviour: loose geometry on the KSP layers.
    let loose = s.execute("ksparts", &json!({ "kind": "hex_nut", "series": "ks", "size": "M10", "at": [150, 20], "include_block": false })).unwrap();
    assert_eq!(loose["block"], json!(false));
    assert_eq!(loose["options"], json!({ "center": true, "dims": false, "title": false, "plate": false, "block": false }));
    let d = s.doc().unwrap();
    let on = |layer: &str| d.model.iter().filter(|e| e.common.layer == layer).count();
    assert!(on(LAYER_OUTLINE) > 0 && on(LAYER_CENTER) > 0, "outline and centre line inserted loose");
    assert_eq!(on(LAYER_THIN), 0);
    assert_eq!(on(LAYER_DIM), 0);
    assert_eq!(on(LAYER_TEXT), 0);
    assert_eq!(on(LAYER_PART), 2, "only the two block INSERTs stay on KSP_PART");
}

#[test]
fn command_inserts_entities_on_ksparts_layers_and_placement_runs() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    // Options on: dimensions and title text land on their layers.
    let r = s
        .execute(
            "ksparts",
            &json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "mode": "set", "T": 20,
                     "include_dims": true, "include_title": true, "include_plate": true, "view": "both", "at": [200, 20], "include_block": false }),
        )
        .unwrap();
    assert_eq!(r["kind"], json!("hex_bolt_partial"));
    assert_eq!(r["verdict"], json!("ok"));
    assert_eq!(r["view"], json!("both"));
    assert_eq!(r["options"], json!({ "center": true, "dims": true, "title": true, "plate": true, "block": false }));
    assert!((r["stack"].as_f64().unwrap() - 35.0).abs() < 1e-9);
    let handles = r["handles"].as_array().unwrap();
    assert!(handles.len() > 40, "entities inserted: {}", handles.len());
    let d = s.doc().unwrap();
    for layer in [LAYER_OUTLINE, LAYER_THIN, LAYER_CENTER, LAYER_DIM, LAYER_TEXT] {
        assert!(d.layer(layer).is_some(), "layer {layer} created");
    }
    assert_eq!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7));
    assert_eq!(d.layer(LAYER_CENTER).unwrap().linetype, "CENTER");
    let on = |layer: &str| d.model.iter().filter(|e| e.common.layer == layer).count();
    assert!(on(LAYER_DIM) > 0 && on(LAYER_TEXT) > 0, "dimensions and labels inserted when switched on");
    // Everything landed shifted by the insertion point [200, 20].
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    for e in d.model.iter() {
        if let cadcraft_doc::EntityKind::LwPolyline(p) = &e.kind {
            for v in &p.vertices {
                if v.p.x > 150.0 {
                    min_x = min_x.min(v.p.x);
                    max_x = max_x.max(v.p.x);
                }
            }
        }
    }
    assert!(min_x > 150.0 && min_x < 200.0, "shifted min x {min_x}");
    assert!(max_x > 250.0, "shifted max x {max_x}");

    // H-beam through the same command defaults to category hbeam when `name` is given (section only).
    let hb_r = s.execute("ksparts", &json!({ "name": "H-200×200×8×12", "length": 2000 })).unwrap();
    assert_eq!(hb_r["category"], json!("hbeam"));
    assert_eq!(hb_r["view"], json!("section"));
    assert!((hb_r["totalKg"].as_f64().unwrap() - 99.8).abs() < 0.1);
    assert!(s.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "size": "M99", "L": 50 })).is_err());
    s.start_ksparts_placement(&json!({ "kind": "hex_bolt_partial", "size": "M99" })).unwrap_err();
}

#[test]
fn continuous_placement_inserts_per_point_until_esc() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    let inserts = |s: &Session| s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::Insert(_))).count();
    let before = inserts(&s);
    let params = json!({ "category": "fastener", "kind": "hex_nut", "series": "ks", "size": "M10" });
    s.start_ksparts_placement(&params).unwrap();
    assert!(s.running.is_some());
    let preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(preview.len() > 5, "preview shows the loose preview geometry");
    s.cmdline("5,5").unwrap();
    let after1 = inserts(&s);
    assert_eq!(after1, before + 1, "first click places one block reference");
    assert!(s.running.is_some(), "placement stays active after the first point");
    s.cmdline("40,5").unwrap();
    let after2 = inserts(&s);
    assert_eq!(after2, after1 + 1, "second point inserts the same block again");
    assert_eq!(s.doc().unwrap().blocks.len(), 1, "one shared block definition");
    assert!(s.running.is_some());
    s.input(Input::Cancel).ok();
    assert!(s.running.is_none(), "Esc ends the continuous placement");
    assert_eq!(inserts(&s), after2, "ending inserts nothing more");
}

/// Number of `INSERT` references in the model.
fn insert_count(s: &Session) -> usize {
    s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::Insert(_))).count()
}

/// LwPolyline vertices of preview/block entities relative to `at`, in emission order.
fn polys(kinds: &[EntityKind], at: Vec2) -> Vec<Vec<(f64, f64)>> {
    kinds
        .iter()
        .filter_map(|k| match k {
            EntityKind::LwPolyline(p) => Some(p.vertices.iter().map(|v| (v.p.x - at.x, v.p.y - at.y)).collect()),
            _ => None,
        })
        .collect()
}

/// LwPolyline vertices of the `index`-th inserted block's definition (block base = origin).
fn inserted_block_polys(s: &Session, index: usize) -> Vec<Vec<(f64, f64)>> {
    let d = s.doc().unwrap();
    let ins = d
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .nth(index)
        .expect("an INSERT in the model");
    let blk = d.block(&ins.block).expect("the inserted block is defined");
    blk.entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::LwPolyline(p) => Some(p.vertices.iter().map(|v| (v.p.x, v.p.y)).collect()),
            _ => None,
        })
        .collect()
}

/// Whether two polygon lists match within 1e-6 mm.
fn same_polys(a: &[Vec<(f64, f64)>], b: &[Vec<(f64, f64)>]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| p.len() == q.len() && p.iter().zip(q).all(|((x1, y1), (x2, y2))| (x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6))
}

#[test]
fn drag_angle_helpers_normalize_and_snap_to_15_degrees() {
    assert_eq!(DRAG_ANGLE_SNAP_DEG, 15.0);
    for (raw, want) in [(0.0, 0.0), (30.0, 30.0), (360.0, 0.0), (370.0, 10.0), (-90.0, 270.0), (720.0, 0.0), (-1e-12, 0.0)] {
        assert!((normalize_angle_deg(raw) - want).abs() < 1e-9, "normalize {raw} → {}", normalize_angle_deg(raw));
    }
    assert_eq!(normalize_angle_deg(f64::NAN), 0.0);
    assert_eq!(normalize_angle_deg(f64::INFINITY), 0.0);
    // Direction from the anchor: 0°, 30°, 45°, 135°, 180°, 270°, 315°.
    let o = Vec2::new(10.0, 5.0);
    let at = |deg: f64| o + Vec2::from_angle(deg.to_radians()) * 7.0;
    for deg in [0.0, 30.0, 45.0, 135.0, 180.0, 270.0, 315.0] {
        assert!((drag_angle_deg(o, at(deg)) - deg).abs() < 1e-9, "{deg}: {}", drag_angle_deg(o, at(deg)));
        assert!((drag_rotation_deg(o, at(deg), false) - deg).abs() < 1e-9);
    }
    // Shift snaps to 15° steps; without Shift the exact direction is kept.
    assert!((drag_rotation_deg(o, at(44.0), true) - 45.0).abs() < 1e-9);
    assert!((drag_rotation_deg(o, at(44.0), false) - 44.0).abs() < 1e-9);
    assert!(drag_rotation_deg(o, at(7.0), true).abs() < 1e-9);
    assert!((drag_rotation_deg(o, at(8.0), true) - 15.0).abs() < 1e-9);
    assert!(drag_rotation_deg(o, at(354.0), true).abs() < 1e-9, "354° rounds to 360° → 0°");
    assert!((drag_rotation_deg(o, at(352.0), true) - 345.0).abs() < 1e-9, "352° rounds to 345°");
    assert!((snap_angle_deg(135.0, 15.0) - 135.0).abs() < 1e-9);
    assert!((snap_angle_deg(100.0, 15.0) - 105.0).abs() < 1e-9);
    assert!((snap_angle_deg(30.0, 0.0) - 30.0).abs() < 1e-9, "a bad step only normalizes");
    assert_eq!(format_angle_deg(30.0), "30°");
    assert_eq!(format_angle_deg(22.5), "22.5°");
    assert_eq!(format_angle_deg(359.99), "0°");
    assert_eq!(format_angle_deg(-90.0), "270°");
    assert_eq!(format_angle_deg(f64::NAN), "0°");
}

#[test]
fn drag_rotation_fixes_the_point_then_places_the_preview_angle() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    let before = insert_count(&s);
    let params = json!({ "category": "fastener", "kind": "hex_nut", "series": "ks", "size": "M10", "rotation": 0, "rotate_drag": true });
    s.start_ksparts_placement(&params).unwrap();
    let anchor = Vec2::new(10.0, 10.0);
    // First click fixes the insertion point: nothing is inserted yet, the angle prompt is next.
    s.input(Input::Point(anchor)).unwrap();
    assert_eq!(insert_count(&s), before, "the first click only fixes the insertion point");
    assert!(s.running.is_some());
    assert_eq!(s.current_prompt().unwrap().message, "Specify rotation angle");
    // Preview at 0° and at 30° (40 mm from the anchor).
    let cursor = anchor + Vec2::from_angle(30f64.to_radians()) * 40.0;
    let m = &s.running.as_ref().unwrap().machine;
    let pv0 = m.preview(&s, anchor + Vec2::new(40.0, 0.0));
    let pv30 = m.preview(&s, cursor);
    assert!(pv30.iter().any(|k| matches!(k, EntityKind::Text(t) if t.value == "30°")), "the angle label shows 30°");
    let dashes = pv30.iter().filter(|k| matches!(k, EntityKind::Line(_))).count();
    assert!(dashes >= 2, "dashed reference line from the anchor: {dashes} dashes");
    assert_eq!(m.live_value(&s, cursor).as_deref(), Some("30°"));
    // The 30° preview is the 0° preview turned 30° about the anchor.
    let p0 = polys(&pv0, anchor);
    let p30 = polys(&pv30, anchor);
    assert!(!p0.is_empty());
    let a = 30f64.to_radians();
    let turned: Vec<Vec<(f64, f64)>> =
        p0.iter().map(|poly| poly.iter().map(|(x, y)| (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())).collect()).collect();
    assert!(same_polys(&turned, &p30), "the 30° preview is the part turned 30°");
    // Second click places the block at the anchor, exactly the preview geometry.
    s.input(Input::Point(cursor)).unwrap();
    assert_eq!(insert_count(&s), before + 1);
    assert!(same_polys(&p30, &inserted_block_polys(&s, 0)), "the placed block matches the 30° preview");
    assert!(s.running.is_some(), "continuous placement goes back to the insertion point");
    assert_eq!(s.current_prompt().unwrap().message, "Specify insertion point (Esc to finish)");
}

#[test]
fn drag_rotation_shift_snap_enter_fixed_angle_and_esc() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    let params = json!({ "category": "fastener", "kind": "hex_nut", "series": "ks", "size": "M10", "rotation": 90, "rotate_drag": true });
    s.start_ksparts_placement(&params).unwrap();
    // 135° drag: anchor (0,0), cursor 40 mm at 135°.
    s.input(Input::Point(Vec2::ZERO)).unwrap();
    let cursor = Vec2::from_angle(135f64.to_radians()) * 40.0;
    let m = &s.running.as_ref().unwrap().machine;
    let pv135 = m.preview(&s, cursor);
    assert!(pv135.iter().any(|k| matches!(k, EntityKind::Text(t) if t.value == "135°")));
    assert_eq!(m.live_value(&s, cursor).as_deref(), Some("135°"));
    // Shift snaps a 130° cursor to the 135° step in the preview and the angle box.
    s.shift_down = true;
    let off = Vec2::from_angle(130f64.to_radians()) * 40.0;
    let pv_snap = s.running.as_ref().unwrap().machine.preview(&s, off);
    assert!(pv_snap.iter().any(|k| matches!(k, EntityKind::Text(t) if t.value == "135°")), "Shift snapped 130° to 135°");
    assert_eq!(s.running.as_ref().unwrap().machine.live_value(&s, off).as_deref(), Some("135°"));
    assert!(same_polys(&polys(&pv135, Vec2::ZERO), &polys(&pv_snap, Vec2::ZERO)), "Shift keeps the snapped preview");
    // A Shift click places at the snapped angle (s.shift_down is what the canvas sets on Shift+click).
    s.input(Input::Point(off)).unwrap();
    assert_eq!(insert_count(&s), 1);
    assert!(same_polys(&polys(&pv135, Vec2::ZERO), &inserted_block_polys(&s, 0)), "the placed block is the 135° preview");
    s.shift_down = false;
    // Enter while the angle is being set places at the fixed palette angle (90°) and keeps placing.
    s.input(Input::Point(Vec2::new(100.0, 50.0))).unwrap();
    assert_eq!(insert_count(&s), 1);
    s.input(Input::Enter).unwrap();
    assert_eq!(insert_count(&s), 2, "Enter placed at the fixed angle");
    assert!(s.running.is_some(), "placement continues after Enter");
    let fixed_preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(same_polys(&polys(&fixed_preview, Vec2::new(5.0, 5.0)), &inserted_block_polys(&s, 1)), "Enter used the fixed 90° part");
    // A typed angle places at that angle.
    s.input(Input::Point(Vec2::new(0.0, 0.0))).unwrap();
    s.input(Input::Text("30".into())).unwrap();
    assert_eq!(insert_count(&s), 3, "a typed 30° placed the block");
    assert!(s.running.is_some());
    // Esc in the angle phase cancels the fixed point and ends the placement, inserting nothing.
    s.input(Input::Point(Vec2::new(200.0, 200.0))).unwrap();
    assert_eq!(s.current_prompt().unwrap().message, "Specify rotation angle");
    s.input(Input::Cancel).unwrap();
    assert_eq!(insert_count(&s), 3, "Esc inserted nothing");
    assert!(s.running.is_none(), "Esc ends the placement");
}

#[test]
fn rotate_drag_off_keeps_single_click_fixed_angle_placement() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    let base = json!({ "category": "fastener", "kind": "hex_nut", "series": "ks", "size": "M10" });
    // The 45° fixed placement (toggle off): one click places, no angle prompt.
    let mut p45 = base.clone();
    p45["rotation"] = json!(45);
    p45["rotate_drag"] = json!(false);
    s.start_ksparts_placement(&p45).unwrap();
    let pv45 = polys(&s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(80.0, 40.0)), Vec2::new(80.0, 40.0));
    s.input(Input::Point(Vec2::new(80.0, 40.0))).unwrap();
    assert_eq!(insert_count(&s), 1, "one click places with the toggle off");
    assert!(s.running.is_some() && s.current_prompt().unwrap().message == "Specify insertion point (Esc to finish)");
    assert!(same_polys(&pv45, &inserted_block_polys(&s, 0)), "the placed block is the 45° preview");
    // It is the 0° drawing turned 45°.
    s.start_ksparts_placement(&base).unwrap();
    let pv0 = polys(&s.running.as_ref().unwrap().machine.preview(&s, Vec2::ZERO), Vec2::ZERO);
    let a = 45f64.to_radians();
    let turned: Vec<Vec<(f64, f64)>> =
        pv0.iter().map(|poly| poly.iter().map(|(x, y)| (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())).collect()).collect();
    assert!(same_polys(&turned, &pv45), "the fixed 45° part is the 0° part turned 45°");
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
    assert_eq!(p.view, FastenerView::Front, "default view is the single clean front view");
    assert_eq!(p.options, DrawOptions::default());
    assert!(p.options.include_center && !p.options.include_dims && !p.options.include_title && !p.options.include_plate);
    assert_eq!(p.rotation_deg, 0.0);
    let p = parse_fastener_params(&json!({ "kind": "hex_bolt_full", "size": "m16", "L": 60, "mode": "세트", "T": 12 })).unwrap();
    assert_eq!((p.size.as_str(), p.length, p.mode, p.plate_t), ("M16", 60.0, InsertMode::Set, 12.0));
    // View and option parameters, including Korean aliases.
    let p = parse_fastener_params(&json!({ "kind": "hex_nut", "size": "M12", "view": "side", "include_center": false, "include_dims": true, "include_title": true, "rotation": 90 })).unwrap();
    assert_eq!(p.view, FastenerView::Side);
    assert!(!p.options.include_center && p.options.include_dims && p.options.include_title);
    assert_eq!(p.rotation_deg, 90.0);
    for (v, want) in [
        ("front", FastenerView::Front),
        ("정면", FastenerView::Front),
        ("both", FastenerView::Both),
        ("정면+측면", FastenerView::Both),
        ("side", FastenerView::Side),
        ("측면", FastenerView::Side),
    ] {
        assert_eq!(FastenerView::from_key(v), Some(want), "fastener view {v}");
    }
    let e = parse_fastener_params(&json!({ "kind": "hex_nut", "size": "M12", "view": "section" })).unwrap_err();
    assert!(e.contains("알 수 없는 보기") && e.contains("front, side, both"), "{e}");
    let e = parse_fastener_params(&json!({ "kind": "hex_nut", "size": "M12", "include_dims": "yes" })).unwrap_err();
    assert!(e.contains("true 또는 false"), "{e}");
    let h = parse_hbeam_params(&json!({ "name": "H-200×200×8×12" })).unwrap();
    assert_eq!(h.length, 1000.0);
    assert_eq!(h.view, BeamView::Section, "default H-beam view is the section only");
    for (v, want) in [
        ("section", BeamView::Section),
        ("단면", BeamView::Section),
        ("elevation", BeamView::Elevation),
        ("입면", BeamView::Elevation),
        ("both", BeamView::Both),
        ("단면+입면", BeamView::Both),
    ] {
        assert_eq!(BeamView::from_key(v), Some(want), "beam view {v}");
    }
    assert_eq!(BeamView::from_key("side"), Some(BeamView::Elevation), "the mockup's 정면(입면) alias is accepted");
    let e = parse_hbeam_params(&json!({ "name": "H-200×200×8×12", "view": "front_x" })).unwrap_err();
    assert!(e.contains("알 수 없는 보기") && e.contains("section, elevation, both"), "{e}");
    let plate_param = parse_hbeam_params(&json!({ "name": "H-200×200×8×12", "view": "both", "include_title": true, "include_plate": true })).unwrap();
    assert!(plate_param.options.include_plate && plate_param.options.include_title);
    let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0);
    assert!(r.summary.iter().any(|s| s.contains("KS B 1002 부속서")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1326 부속서")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1324")));
    assert!(r.summary.iter().any(|s| s.contains("KS B 1012 부속서") && s.contains("m 10")));
}

#[test]
fn every_size_and_section_builds_a_clean_drawing() {
    // Every listed size builds a valid clean drawing (all kinds, both series, all views).
    for kind in KINDS {
        for series in [Series::Ks, Series::Iso] {
            for size in sizes_of(kind, series) {
                let l = if kind.is_bolt_like() { 60.0 } else { 0.0 };
                for view in FastenerView::ALL {
                    let res = compute_fastener(&FastenerInput {
                        kind,
                        series,
                        size: size.into(),
                        length: l,
                        mode: InsertMode::Single,
                        plate_t: 0.0,
                        view,
                        options: clean(),
                        rotation_deg: 0.0,
                    })
                    .unwrap_or_else(|e| panic!("{kind:?} {series:?} {size} {view:?}: {e}"));
                    assert!(!res.drawing.outline.is_empty(), "{kind:?} {series:?} {size} {view:?}");
                    assert!(res.drawing.labels.is_empty() && res.drawing.dims.is_empty(), "clean default");
                }
            }
        }
    }
    // Every H-beam builds with the default clean section; the whole table stays finite.
    for name in hbeam_names(None) {
        let res = compute_hbeam(&HBeamInput { name: name.into(), length: 0.0, view: BeamView::Section, options: clean(), rotation_deg: 0.0 })
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!res.drawing.outline.is_empty() && res.drawing.labels.is_empty(), "{name}");
        let titled =
            compute_hbeam(&HBeamInput { name: name.into(), length: 0.0, view: BeamView::Section, options: annot(false, true), rotation_deg: 0.0 })
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(titled.drawing.labels.len() >= 4, "{name}");
    }
    assert_eq!(hbeam_names(Some(HBeamGroup::Hw)).len(), 39);
    assert_eq!(hbeam_names(None).len(), 122);
}

#[test]
fn dimension_and_title_labels_never_overlap_in_any_annotated_view() {
    // The H-beam t2 dimension label used to collide with the title block.
    for view in BeamView::ALL {
        let res = hb("H-200×200×8×12", 600.0, view, annot(true, true));
        assert_no_label_overlap(&format!("hbeam {view:?}"), &res.drawing);
        let res = hb("H-100×100×6×8", 300.0, view, annot(true, true));
        assert_no_label_overlap(&format!("hbeam small {view:?}"), &res.drawing);
    }
    for view in FastenerView::ALL {
        let opts = DrawOptions { include_center: true, include_dims: true, include_title: true, include_plate: true, include_block: false };
        for (kind, len, mode) in [
            (PartKind::HexBoltPartial, 50.0, InsertMode::Single),
            (PartKind::HexBoltFull, 40.0, InsertMode::Single),
            (PartKind::SocketScrew, 40.0, InsertMode::Single),
            (PartKind::HexNut, 0.0, InsertMode::Single),
            (PartKind::PlainWasher, 0.0, InsertMode::Single),
            (PartKind::SpringWasher, 0.0, InsertMode::Single),
            (PartKind::HexBoltPartial, 50.0, InsertMode::Set),
            (PartKind::HexBoltFull, 40.0, InsertMode::Set),
        ] {
            let r = bolt_with(kind, Series::Ks, "M12", len, mode, if mode == InsertMode::Set { 20.0 } else { 0.0 }, view, opts);
            assert_no_label_overlap(&format!("{kind:?} {mode:?} {view:?}"), &r.drawing);
        }
    }
}

#[test]
fn centre_line_option_removes_every_centre_line() {
    let off = DrawOptions { include_center: false, ..clean() };
    for kind in KINDS {
        let r = bolt_with(kind, Series::Ks, "M12", if kind.is_bolt_like() { 40.0 } else { 0.0 }, InsertMode::Single, 0.0, FastenerView::Both, off);
        assert!(r.drawing.center.is_empty(), "{kind:?} has no centre line with include_center off");
        assert!(!r.drawing.outline.is_empty());
    }
    let set = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0, FastenerView::Both, off);
    assert!(set.drawing.center.is_empty());
    let h = hb("H-200×200×8×12", 600.0, BeamView::Both, off);
    assert!(h.drawing.center.is_empty());
    let e = hb("H-200×200×8×12", 600.0, BeamView::Elevation, off);
    assert!(e.drawing.center.is_empty());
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

// ---------------------------------------------------------------------------------------------
// v5.18: basepoints (bearing / seating face on the centreline) and the grip length T drag
// ---------------------------------------------------------------------------------------------

/// Minimum and maximum x of the outline polylines (ignores centre lines, dimensions and text).
fn outline_x(d: &KsDrawing) -> (f64, f64) {
    let xs = d.outline.iter().flatten().map(|p| p.x);
    (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max))
}

/// Whether the centre lines run along the horizontal centreline (`y = 0`) on both sides of the origin.
fn centreline_through_origin(d: &KsDrawing) -> bool {
    let left = d.center.iter().any(|l| l.iter().any(|p| p.y.abs() < 1e-9 && p.x < 0.0));
    let right = d.center.iter().any(|l| l.iter().any(|p| p.y.abs() < 1e-9 && p.x > 0.0));
    left && right
}

fn special(kind: SpecialKind, size: &str, length: f64) -> SpecialResult {
    compute_special(&SpecialInput { kind, size: size.into(), length, options: clean(), rotation_deg: 0.0 }).expect("special computes")
}

#[test]
fn roundhead_screw_basepoint_is_the_head_bearing_face_on_the_centreline() {
    // Every call size: the square neck starts at the bearing face x = 0 (spanning ±v/2), the domed
    // head reaches left to its crown at x = −k, and the shank tip sits at L − k (L measured from the crown).
    for size in special_sizes(SpecialKind::RoundHead) {
        let r = special(SpecialKind::RoundHead, size, 40.0);
        let p = &r.part;
        let (k, v, l) = (p.k.unwrap(), p.s.unwrap(), r.length);
        let dr = &r.drawing;
        assert!(has_segment(dr, (0.0, -v / 2.0), (0.0, v / 2.0), 1e-6), "{size}: bearing face at x = 0: {:?}", outline_x(dr));
        let (min_x, max_x) = outline_x(dr);
        assert!((min_x + k).abs() < 1e-6, "{size}: crown at -k ({min_x} vs -{k})");
        assert!((max_x - (l - k)).abs() < 1e-6, "{size}: shank tip at L - k ({max_x} vs {})", l - k);
        assert!(centreline_through_origin(dr), "{size}: centre line on y = 0 through the origin");
        assert!(dr.outline.iter().all(|l| l.iter().all(|q| q.x >= -k - 1e-6)), "{size}: nothing left of the crown");
    }
    // M10: k = 5.38, square neck 6.6 tall (f) → the bearing face sits at x = 0, the crown at -5.38.
    let m10 = special(SpecialKind::RoundHead, "M10", 40.0);
    let (k, f, v) = (m10.part.k.unwrap(), m10.part.t.unwrap(), m10.part.s.unwrap());
    assert!(has_segment(&m10.drawing, (0.0, v / 2.0), (f, v / 2.0), 1e-6), "neck top edge from the bearing face");
    assert_eq!(k, 5.38);
    assert_eq!(f, 6.6);
}

#[test]
fn flangenut_basepoint_is_the_flange_seating_face_on_the_centreline() {
    // Every call size: the flange bottom face sits at x = 0 spanning ±dc/2, the hexagon reaches left
    // to x = −m; nothing of the outline is right of the seating face.
    for size in special_sizes(SpecialKind::FlangeNut) {
        let r = special(SpecialKind::FlangeNut, size, 0.0);
        let p = &r.part;
        let (m, dc) = (p.m.unwrap(), p.dc.unwrap());
        let dr = &r.drawing;
        assert!(has_segment(dr, (0.0, -dc / 2.0), (0.0, dc / 2.0), 1e-6), "{size}: flange seating face at x = 0: {:?}", outline_x(dr));
        let (min_x, max_x) = outline_x(dr);
        assert!((min_x + m).abs() < 1e-6, "{size}: hexagon top at -m ({min_x} vs -{m})");
        assert!(max_x.abs() < 1e-6, "{size}: nothing right of the seating face ({max_x})");
        assert!(centreline_through_origin(dr), "{size}: centre line on y = 0 through the origin");
    }
    // M10: m = 10, flange thickness c = 1.5, dc = 21.8 → flange spans -1.5..0, hexagon -10..-1.5.
    let m10 = special(SpecialKind::FlangeNut, "M10", 0.0);
    let c = m10.part.t.unwrap();
    assert_eq!((m10.part.m.unwrap(), c, m10.part.dc.unwrap()), (10.0, 1.5, 21.8));
    assert!(has_segment(&m10.drawing, (-c, -21.8 / 2.0), (-c, 21.8 / 2.0), 1e-6), "flange top edge at -c");
}

#[test]
fn hex_bolt_set_single_and_socket_screw_basepoints_are_the_head_bearing_face() {
    // Single hex bolt and set assembly M12 (k = 7.5): head spans −k..0, the shank starts at x = 0
    // on the centreline and the bolt ends at x = L.
    for (mode, plate_t, length) in [(InsertMode::Single, 0.0, 50.0), (InsertMode::Set, 20.0, 40.0)] {
        let r = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", length, mode, plate_t);
        let k = r.part.k.unwrap();
        let s = r.part.s.unwrap();
        let d = &r.drawing;
        assert!(has_segment(d, (0.0, -s / 2.0), (0.0, s / 2.0), 1e-6), "{mode:?}: head face at the bearing plane x = 0");
        let (min_x, max_x) = outline_x(d);
        assert!((min_x + k).abs() < 1e-6, "{mode:?}: head top at -k ({min_x} vs -{k})");
        assert!((max_x - length).abs() < 1e-6, "{mode:?}: bolt end at L ({max_x} vs {length})");
        assert!(centreline_through_origin(d), "{mode:?}: centre line on y = 0 through the origin");
    }
    // Set: the visible shank starts right at the basepoint (no plate drawn, T = 20 gap) and the head
    // face spans ±s/2 at x = 0.
    let set = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 40.0, InsertMode::Set, 20.0);
    assert!(has_segment(&set.drawing, (0.0, 6.0), (20.0, 6.0), 1e-6), "shank from the bearing face across T");
    assert!(has_segment(&set.drawing, (20.0, -12.0), (22.5, -12.0), 1e-6), "plain washer at T = 20");
    // Every hex bolt / socket screw size (KS and ISO): outline min = −k, max = L on the front view.
    for series in [Series::Ks, Series::Iso] {
        for kind in [PartKind::HexBoltPartial, PartKind::HexBoltFull, PartKind::SocketScrew] {
            for size in sizes_of(kind, series) {
                let r = bolt(kind, series, size, 50.0, InsertMode::Single, 0.0);
                let k = r.part.k.unwrap();
                let (min_x, max_x) = outline_x(&r.drawing);
                assert!((min_x + k).abs() < 1e-6 && (max_x - 50.0).abs() < 1e-6, "{kind:?} {series:?} {size}: {min_x}..{max_x}");
            }
        }
    }
    // The end view looks along the axis and stays centred on the origin.
    let side = bolt_with(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0, FastenerView::Side, clean());
    assert!(side.drawing.bounds.min.x >= -13.0 && side.drawing.bounds.max.x <= 13.0, "side view at the origin: {:?}", side.drawing.bounds);
}

#[test]
fn grip_length_helpers_round_clamp_and_give_the_recommended_five_mm_length() {
    // M12 KS set: plain 2.5 + spring 2.5 + nut 10 + 2P (3.5) = 18.5 over T.
    assert_eq!(min_set_length(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0), Some(38.5));
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M12", 20.0), Some(40.0));
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M12", 21.5), Some(40.0), "40.0 exactly stays 40");
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M12", 22.0), Some(45.0), "40.5 rounds up to the next 5 mm step");
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M12", 30.0), Some(50.0));
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M42", 20.0), None, "M42 has no set");
    assert_eq!(set_length_for_grip(PartKind::HexNut, Series::Ks, "M12", 20.0), None);
    assert_eq!(set_length_for_grip(PartKind::HexBoltPartial, Series::Ks, "M12", 0.0), None);

    let o = Vec2::new(5.0, 5.0);
    let at = |len: f64, deg: f64| o + Vec2::from_angle(deg.to_radians()) * len;
    assert!((drag_grip_mm(o, at(20.0, 180.0), false) - 20.0).abs() < 1e-9);
    assert!((drag_grip_mm(o, at(20.4, 30.0), false) - 20.5).abs() < 1e-9, "0.5 mm steps");
    assert!((drag_grip_mm(o, at(20.4, 30.0), true) - 20.0).abs() < 1e-9, "Shift snaps T to 1 mm");
    assert!((drag_grip_mm(o, at(20.6, 30.0), true) - 21.0).abs() < 1e-9);
    assert_eq!(drag_grip_mm(o, o, false), MIN_GRIP_MM, "zero distance clamps to the minimum");
    assert_eq!(drag_grip_mm(o, at(0.2, 45.0), false), MIN_GRIP_MM);
    assert_eq!(drag_grip_mm(o, at(5000.0, 0.0), false), MAX_GRIP_MM);
    assert_eq!(format_grip_label(20.0, 40.0, 180.0), "T=20 · L=40 · 180°");
    assert_eq!(format_grip_label(20.5, 45.0, 22.5), "T=20.5 · L=45 · 22.5°");
}

#[test]
fn set_grip_drag_sets_t_the_bolt_length_geometry_and_all_eight_attributes() {
    use cadcraft_doc::EntityKind;
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    // Palette set assembly: M12×40 at T = 20 (recommended), rotation 0, drag on, drag T on.
    let params = json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 40, "T": 20, "mode": "set", "rotation": 0, "rotate_drag": true, "grip_drag": true });
    s.start_ksparts_placement(&params).unwrap();
    let anchor = Vec2::new(100.0, 50.0);
    s.input(Input::Point(anchor)).unwrap();
    assert_eq!(insert_count(&s), 0, "the first click only fixes the basepoint (bolt head bearing face)");
    assert!(s.running.is_some());
    // Drag 30.2 mm to 180° (left): T rounds to 30.0 and L = ceil_5(30 + 2.5 + 2.5 + 10 + 3.5) = 50.
    let cursor = anchor + Vec2::from_angle(std::f64::consts::PI) * 30.2;
    let m = &s.running.as_ref().unwrap().machine;
    let pv = m.preview(&s, cursor);
    let texts: Vec<&str> = pv.iter().filter_map(|k| if let EntityKind::Text(t) = k { Some(t.value.as_str()) } else { None }).collect();
    assert!(texts.contains(&"T=30 · L=50 · 180°"), "drag readout: {texts:?}");
    assert_eq!(m.live_value(&s, cursor).as_deref(), Some("T=30 · L=50 · 180°"), "the value box shows T, L and the angle");
    let pv_polys = polys(&pv, anchor);
    // Shift: the angle snaps to 15° steps and T to 1 mm (30.4 mm at 179° → T=30, 180°).
    s.shift_down = true;
    let off = anchor + Vec2::from_angle(179f64.to_radians()) * 30.4;
    let pv_snap = s.running.as_ref().unwrap().machine.preview(&s, off);
    assert!(pv_snap.iter().any(|k| matches!(k, EntityKind::Text(t) if t.value == "T=30 · L=50 · 180°")), "Shift snapped to T=30, 180°");
    assert!(same_polys(&pv_polys, &polys(&pv_snap, anchor)), "Shift keeps the snapped set assembly");
    s.shift_down = false;
    // Second click places exactly the previewed geometry at the anchor (180° set, bolt end 50 mm to the left).
    s.input(Input::Point(cursor)).unwrap();
    assert_eq!(insert_count(&s), 1);
    assert!(same_polys(&pv_polys, &inserted_block_polys(&s, 0)), "the placed block is the dragged T=30 / L=50 assembly");
    let doc = s.doc().unwrap();
    let ins = doc
        .model
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    let attr = |tag: &str| ins.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
    assert!((ins.insert.x - anchor.x).abs() < 1e-9 && (ins.insert.y - anchor.y).abs() < 1e-9, "inserted at the basepoint");
    let dragged = compute_fastener(&FastenerInput {
        kind: PartKind::HexBoltPartial,
        series: Series::Ks,
        size: "M12".into(),
        length: 50.0,
        mode: InsertMode::Set,
        plate_t: 30.0,
        view: FastenerView::Front,
        options: clean(),
        rotation_deg: 0.0,
    })
    .unwrap();
    assert_eq!(attr("SPEC"), "M12×50");
    assert_eq!(attr("LENGTH"), "50");
    assert_eq!(attr("UNIT_MASS"), fmt_mass_attr(dragged.mass_kg));
    assert_eq!(attr("MASS"), fmt_mass_attr(dragged.mass_kg));
    assert_eq!(attr("PART_NAME"), "육각볼트 (부분나사) 세트 조립");
    // The BOM follows the dragged T and L.
    let table = scan_bom(s.doc().unwrap());
    assert_eq!(table.rows.len(), 1);
    assert_eq!((table.rows[0].spec.as_str(), table.rows[0].length.as_str()), ("M12×50", "50"));
    // The palette's fixed L = 40 gives a different mass: the drag really changed the attributes.
    let fixed = compute_fastener(&FastenerInput {
        kind: PartKind::HexBoltPartial,
        series: Series::Ks,
        size: "M12".into(),
        length: 40.0,
        mode: InsertMode::Set,
        plate_t: 20.0,
        view: FastenerView::Front,
        options: clean(),
        rotation_deg: 0.0,
    })
    .unwrap();
    assert_ne!(attr("MASS"), fmt_mass_attr(fixed.mass_kg));
    assert!(s.running.is_some(), "continuous placement goes back to the basepoint");
    // Enter places the palette's fixed T=20 / L=40 set at its fixed angle (0°), attributes included.
    s.input(Input::Point(Vec2::new(300.0, 50.0))).unwrap();
    s.input(Input::Enter).unwrap();
    assert_eq!(insert_count(&s), 2);
    let doc = s.doc().unwrap();
    let ins2 = doc
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .nth(1)
        .unwrap();
    let attr2 = |tag: &str| ins2.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
    assert_eq!(attr2("SPEC"), "M12×40");
    assert_eq!(attr2("LENGTH"), "40");
    assert_eq!(attr2("MASS"), fmt_mass_attr(fixed.mass_kg));
    // Esc cancels without inserting.
    s.input(Input::Point(Vec2::new(400.0, 50.0))).unwrap();
    s.input(Input::Cancel).unwrap();
    assert_eq!(insert_count(&s), 2, "Esc inserted nothing");
    assert!(s.running.is_none(), "Esc ends the placement");
}

#[test]
fn set_grip_drag_off_keeps_the_palette_t_and_only_drags_the_angle() {
    use cadcraft_doc::EntityKind;
    // v5.18.2 `고정 T` (grip_drag missing or false): the drag direction is the angle only; the
    // distance dragged (30 mm here) never overwrites the palette grip length T=20 and L=40.
    for params in [
        json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 40, "T": 20, "mode": "set", "rotation": 0, "rotate_drag": true }),
        json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 40, "T": 20, "mode": "set", "rotation": 0, "rotate_drag": true, "grip_drag": false }),
    ] {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s.start_ksparts_placement(&params).unwrap();
        let anchor = Vec2::new(100.0, 50.0);
        s.input(Input::Point(anchor)).unwrap();
        assert_eq!(insert_count(&s), 0, "the first click only fixes the basepoint");
        // Drag 30.2 mm to 180° (left): a grip drag would give T=30 / L=50, `고정 T` keeps T=20 / L=40.
        let cursor = anchor + Vec2::from_angle(std::f64::consts::PI) * 30.2;
        let m = &s.running.as_ref().unwrap().machine;
        let pv = m.preview(&s, cursor);
        let texts: Vec<&str> = pv.iter().filter_map(|k| if let EntityKind::Text(t) = k { Some(t.value.as_str()) } else { None }).collect();
        assert!(texts.contains(&"180°"), "angle-only drag readout: {texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("T=")), "no grip length readout with `고정 T`: {texts:?}");
        assert_eq!(m.live_value(&s, cursor).as_deref(), Some("180°"), "the value box shows only the dragged angle");
        // The preview is the palette set (T=20, L=40) turned to 180°.
        let expected = compute_fastener(&FastenerInput {
            kind: PartKind::HexBoltPartial,
            series: Series::Ks,
            size: "M12".into(),
            length: 40.0,
            mode: InsertMode::Set,
            plate_t: 20.0,
            view: FastenerView::Front,
            options: clean(),
            rotation_deg: 180.0,
        })
        .unwrap();
        let pv_polys = polys(&pv, anchor);
        // The second click places that same set at the anchor: attributes and BOM keep T=20 / L=40.
        s.input(Input::Point(cursor)).unwrap();
        assert_eq!(insert_count(&s), 1);
        assert!(same_polys(&pv_polys, &inserted_block_polys(&s, 0)), "the placed block is the fixed T=20 / L=40 assembly");
        let doc = s.doc().unwrap();
        let ins = doc
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Insert(i) => Some(i.clone()),
                _ => None,
            })
            .unwrap();
        let attr = |tag: &str| ins.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
        assert_eq!((attr("SPEC"), attr("LENGTH")), ("M12×40", "40"), "`고정 T` keeps the palette T=20 / L=40");
        assert_eq!(attr("MASS"), fmt_mass_attr(expected.mass_kg));
        let table = scan_bom(s.doc().unwrap());
        assert_eq!(table.rows.len(), 1);
        assert_eq!((table.rows[0].spec.as_str(), table.rows[0].length.as_str()), ("M12×40", "40"));
        // A drag at another angle still leaves T and L alone (45° over 60 mm).
        s.input(Input::Point(Vec2::new(200.0, 50.0))).unwrap();
        let far = Vec2::new(200.0, 50.0) + Vec2::from_angle(45f64.to_radians()) * 60.0;
        assert_eq!(s.running.as_ref().unwrap().machine.live_value(&s, far).as_deref(), Some("45°"));
        s.input(Input::Point(far)).unwrap();
        assert_eq!(insert_count(&s), 2);
        let last = s
            .doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Insert(i) => Some(i.clone()),
                _ => None,
            })
            .nth(1)
            .unwrap();
        let attr2 = |tag: &str| last.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
        assert_eq!((attr2("SPEC"), attr2("LENGTH")), ("M12×40", "40"), "60 mm drag still keeps T=20 / L=40");
        s.input(Input::Cancel).unwrap();
        assert!(s.running.is_none());
    }
}

#[test]
fn single_part_drag_stays_angle_only_without_a_grip_length() {
    use cadcraft_doc::EntityKind;
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    // A single (non-set) hex bolt with drag on: the distance dragged is not a grip length.
    let params = json!({ "category": "fastener", "kind": "hex_bolt_partial", "series": "ks", "size": "M12", "L": 50, "mode": "single", "rotation": 0, "rotate_drag": true });
    s.start_ksparts_placement(&params).unwrap();
    let anchor = Vec2::new(10.0, 10.0);
    s.input(Input::Point(anchor)).unwrap();
    let m = &s.running.as_ref().unwrap().machine;
    let cursor = anchor + Vec2::new(30.0, 0.0);
    let pv = m.preview(&s, cursor);
    assert!(pv.iter().any(|k| matches!(k, EntityKind::Text(t) if t.value == "0°")), "angle-only readout");
    assert_eq!(m.live_value(&s, cursor).as_deref(), Some("0°"));
    s.input(Input::Point(cursor)).unwrap();
    assert_eq!(insert_count(&s), 1);
    let doc = s.doc().unwrap();
    let ins = doc
        .model
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::Insert(i) => Some(i.clone()),
            _ => None,
        })
        .unwrap();
    let attr = |tag: &str| ins.attribs.iter().find(|a| a.tag == tag).map(|a| a.text.value.as_str()).unwrap_or("");
    assert_eq!((attr("SPEC"), attr("LENGTH")), ("M12×50", "50"), "single bolt keeps the palette length L = 50");
}

/// Writes the actual engine geometry of the clean default blocks to
/// `$KSPARTS_DUMP_DIR/{fastener_set,fastener_single,hbeam}.json` for the review PNGs (skipped when
/// the variable is unset).
#[test]
fn dump_geometry_for_review_images_when_requested() {
    let Ok(dir) = std::env::var("KSPARTS_DUMP_DIR") else { return };
    let _ = std::fs::create_dir_all(&dir);
    let set = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Set, 20.0);
    let single = bolt(PartKind::HexBoltPartial, Series::Ks, "M12", 50.0, InsertMode::Single, 0.0);
    let hb_sec = hb("H-200×200×8×12", 1000.0, BeamView::Section, clean());
    for (file, title, d, checks) in [
        ("fastener_set.json", set.title.clone(), set.drawing.clone(), set.checks.clone()),
        ("fastener_single.json", single.title.clone(), single.drawing.clone(), single.checks.clone()),
        ("hbeam.json", hb_sec.title.clone(), hb_sec.drawing.clone(), hb_sec.checks.clone()),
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

/// The CADKOREA stage-1 command tests live in `cmd/cadkorea/tests.rs`; attached here so the fork's
/// `ks-test.yml` workflow filter (`cmd::ksparts::`) runs them in CI without editing the workflow.
#[path = "../cadkorea/tests.rs"]
mod cadkorea;
