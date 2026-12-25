//! Steel sections of the KS parts library (2차 패치): L형강 · ㄷ형강 · 평철 · 각관.
//! Integration tests against the public `ksparts` API (kept out of the large engine lib test crate).

use cadcraft_engine::cmd::ksparts::{
    ANGLES_TSV, AngleKind, BeamView, CHANNEL_TSV, DrawOptions, FLATBAR_TSV, KsDrawing, KsText, LAYER_CENTER, LAYER_DIM, LAYER_OUTLINE, LAYER_TEXT,
    SectionCategory, SectionInput, SectionProfile, SectionResult, TUBE_TSV, TubeKind, angle_names, angles, channel_names, channels, compute_section,
    default_angle_name, default_channel_name, default_flatbar_name, default_tube_name, find_angle, find_channel, find_flatbar, find_tube,
    flatbar_names, flatbars, guess_section_category, ksparts_text_width, parse_section_params, tube_names, tubes,
};
use cadcraft_engine::{Input, Session};
use cadcraft_geom::Vec2;
use serde_json::json;

fn clean() -> DrawOptions {
    DrawOptions::default()
}

fn annot(dims: bool, title: bool) -> DrawOptions {
    DrawOptions { include_center: true, include_dims: dims, include_title: title, include_plate: false, include_block: false }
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

/// Axis-aligned box of a label's extent (matches `KsDrawing::bounds`).
fn label_aabb(t: &KsText) -> (f64, f64, f64, f64) {
    let w = ksparts_text_width(&t.text, t.height);
    let dir = Vec2::new(t.rotation.cos(), t.rotation.sin());
    let up = Vec2::new(-t.rotation.sin(), t.rotation.cos());
    let pts = [t.at, t.at + dir * w, t.at + dir * w + up * t.height, t.at + up * t.height];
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

// ---------------------------------------------------------------------------------------------
// Steel sections (2차 패치): L형강 · ㄷ형강 · 평철 · 각관
// ---------------------------------------------------------------------------------------------

fn sec_input(category: SectionCategory, name: &str, length: f64, view: BeamView, options: DrawOptions) -> SectionInput {
    SectionInput { category, name: Some(name.into()), b: None, t: None, length, view, options, rotation_deg: 0.0 }
}

fn sect(category: SectionCategory, name: &str) -> SectionResult {
    compute_section(&sec_input(category, name, 0.0, BeamView::Section, clean())).expect("section computes")
}

fn outline_bounds(d: &KsDrawing) -> (f64, f64, f64, f64) {
    let mut b = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for line in &d.outline {
        for p in line {
            b.0 = b.0.min(p.x);
            b.1 = b.1.min(p.y);
            b.2 = b.2.max(p.x);
            b.3 = b.3.max(p.y);
        }
    }
    b
}

fn assert_close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b} (tol {tol})");
}

#[test]
fn section_tables_counts_and_formula_accuracy() {
    assert_eq!(angles().len(), 53, "등변 40 + 부등변 13");
    assert_eq!(
        (angles().iter().filter(|a| a.kind == AngleKind::Equal).count(), angles().iter().filter(|a| a.kind == AngleKind::Unequal).count()),
        (40, 13)
    );
    assert_eq!(channels().len(), 16);
    assert_eq!(flatbars().len(), 125);
    assert_eq!(tubes().len(), 77, "정사각 45 + 직사각 32");
    assert_eq!(
        (tubes().iter().filter(|t| t.kind == TubeKind::Square).count(), tubes().iter().filter(|t| t.kind == TubeKind::Rectangular).count()),
        (45, 32)
    );
    // Data provenance travels with the embedded tables.
    for needle in ["KS D 3502", "excone.co.kr", "JIS G 3192"] {
        assert!(ANGLES_TSV.contains(needle) && CHANNEL_TSV.contains(needle), "attribution {needle}");
    }
    assert!(CHANNEL_TSV.contains("95°") && CHANNEL_TSV.contains("8.749"));
    assert!(FLATBAR_TSV.contains("KS D 3052") && FLATBAR_TSV.contains("JIS G 3194"));
    assert!(TUBE_TSV.contains("KS D 3568") && TUBE_TSV.contains("JIS G 3466") && TUBE_TSV.contains("2t"));

    // Angles: A = t(A+B−t) + 0.2146(r1² − 2r2²) mm² ; unit weight = area × 0.785.
    for a in angles() {
        assert!(a.a >= a.b && a.t > 0.0 && a.r1 > 0.0 && a.r2 > 0.0, "{}", a.name);
        assert_eq!(a.kind == AngleKind::Equal, (a.a - a.b).abs() < 1e-9, "{}", a.name);
        let calc = a.t * (a.a + a.b - a.t) + 0.2146 * (a.r1 * a.r1 - 2.0 * a.r2 * a.r2);
        assert_close(calc / 100.0, a.area_cm2, a.area_cm2 * 0.008, &format!("angle area {}", a.name));
        assert_close(a.area_cm2 * 0.785, a.weight_kg_m, a.weight_kg_m * 0.012, &format!("angle weight {}", a.name));
    }
    // Channels: A = H·t1 + 2·t2(B − t1) + 0.349(r1² − r2²) mm² ; inner flange face 95° (slope tan 5° = 8.749%).
    for c in channels() {
        assert!(c.h > c.b && c.t1 > 0.0 && c.t2 > 0.0, "{}", c.name);
        assert_close(c.slope_pct, 8.749, 1e-9, &format!("channel slope {}", c.name));
        let calc = c.h * c.t1 + 2.0 * c.t2 * (c.b - c.t1) + 0.349 * (c.r1 * c.r1 - c.r2 * c.r2);
        assert_close(calc / 100.0, c.area_cm2, c.area_cm2 * 0.003, &format!("channel area {}", c.name));
        assert_close(c.area_cm2 * 0.785, c.weight_kg_m, c.weight_kg_m * 0.012, &format!("channel weight {}", c.name));
    }
    // Flat bars: area = b·t/100, weight = area × 0.785 exactly.
    for f in flatbars() {
        assert!(f.b > 0.0 && f.t > 0.0, "{}", f.name);
        assert_close(f.b * f.t / 100.0, f.area_cm2, 1e-6, &format!("flatbar area {}", f.name));
        assert_close(f.area_cm2 * 0.785, f.weight_kg_m, 1e-3, &format!("flatbar weight {}", f.name));
    }
    // Tubes: A = 2t(H+B−3.287t) mm² ; corner radius outer 2t, inner t.
    for t in tubes() {
        assert!(t.h >= t.b && t.t > 0.0, "{}", t.name);
        assert_eq!(t.kind == TubeKind::Square, (t.h - t.b).abs() < 1e-9, "{}", t.name);
        assert_close(t.r_out, 2.0 * t.t, 1e-9, &format!("r_out {}", t.name));
        assert_close(t.r_in, t.t, 1e-9, &format!("r_in {}", t.name));
        let calc = 2.0 * t.t * (t.h + t.b - 3.287 * t.t) / 100.0;
        assert_close(calc, t.area_cm2, t.area_cm2.max(1.0) * 0.004, &format!("tube area {}", t.name));
        assert_close(t.area_cm2 * 0.785, t.weight_kg_m, t.weight_kg_m * 0.012, &format!("tube weight {}", t.name));
    }
    // Hand-checked samples against published table values.
    let l75 = find_angle("L-75×75×6").unwrap();
    assert_eq!((l75.r1, l75.r2, l75.area_cm2, l75.weight_kg_m), (8.5, 4.0, 8.727, 6.85));
    let l100u = find_angle("L-100×75×10").unwrap();
    assert_eq!((l100u.kind, l100u.area_cm2, l100u.weight_kg_m), (AngleKind::Unequal, 16.5, 13.0));
    let ch = find_channel("ㄷ-150×75×6.5×10").unwrap();
    assert_eq!((ch.r1, ch.r2, ch.area_cm2, ch.weight_kg_m), (10.0, 5.0, 23.71, 18.6));
    let fb = find_flatbar("FB-100×9").unwrap();
    assert_eq!((fb.area_cm2, fb.weight_kg_m), (9.0, 7.065));
    let tb = find_tube("□-100×100×4.5").unwrap();
    assert_eq!((tb.r_out, tb.r_in, tb.area_cm2, tb.weight_kg_m), (9.0, 4.5, 16.669, 13.1));
}

#[test]
#[allow(clippy::cognitive_complexity)]
fn section_defaults_aliases_and_category_guess() {
    for k in AngleKind::ALL {
        assert!(find_angle(default_angle_name(k)).is_some(), "{k:?} default");
    }
    assert!(find_channel(default_channel_name()).is_some());
    assert!(find_flatbar(default_flatbar_name()).is_some());
    for k in TubeKind::ALL {
        assert!(find_tube(default_tube_name(k)).is_some(), "{k:?} default");
    }
    assert_eq!(angle_names(Some(AngleKind::Equal)).len(), 40);
    assert_eq!(angle_names(Some(AngleKind::Unequal)).len(), 13);
    assert_eq!(angle_names(None).len(), 53);
    assert_eq!(channel_names().len(), 16);
    assert_eq!(flatbar_names().len(), 125);
    assert_eq!(tube_names(Some(TubeKind::Square)).len(), 45);
    assert_eq!(tube_names(Some(TubeKind::Rectangular)).len(), 32);
    assert_eq!(tube_names(None).len(), 77);

    // Angle aliases, including swapped legs.
    for s in ["L-75×75×6", "l75x75x6", "L-75*75*6", "ㄱ-75×75×6", "ㄱ형강 75×75×6", "L 75 x 75 x 6"] {
        assert_eq!(find_angle(s).map(|a| a.name.as_str()), Some("L-75×75×6"), "{s}");
    }
    assert_eq!(find_angle("L-75×100×7").map(|a| a.name.as_str()), Some("L-100×75×7"), "swapped legs");
    // Channel aliases, including the shape symbol `[`.
    for s in ["ㄷ-150×75×6.5×10", "[-150×75×6.5×10", "ㄷ150x75x6.5x10", "channel-150*75*6.5*10", "찬넬 150×75×6.5×10"] {
        assert_eq!(find_channel(s).map(|c| c.name.as_str()), Some("ㄷ-150×75×6.5×10"), "{s}");
    }
    // Flat bar aliases, including the conventional thickness×width order.
    for s in ["FB-100×9", "fb 100x9", "FB-9×100", "평철 100×9", "flatbar-100*9"] {
        assert_eq!(find_flatbar(s).map(|f| f.name.as_str()), Some("FB-100×9"), "{s}");
    }
    // Tube aliases, trailing T and swapped sides.
    for s in ["□-100×100×4.5", "100×100×4.5T", "shs-100x100x4.5", "□ 100*100*4.5"] {
        assert_eq!(find_tube(s).map(|t| t.name.as_str()), Some("□-100×100×4.5"), "{s}");
    }
    assert_eq!(find_tube("RHS-100×150×4.5").map(|t| t.name.as_str()), Some("□-150×100×4.5"), "swapped sides");
    assert!(find_angle("L-99×99×9").is_none());
    assert!(find_channel("ㄷ-99×99×9×9").is_none());
    assert!(find_flatbar("FB-101×9").is_none());
    assert!(find_tube("□-101×101×4.5").is_none());

    assert_eq!(guess_section_category("L-75×75×6"), Some(SectionCategory::Angle));
    assert_eq!(guess_section_category("ㄷ-150×75×6.5×10"), Some(SectionCategory::Channel));
    assert_eq!(guess_section_category("FB-100×9"), Some(SectionCategory::FlatBar));
    assert_eq!(guess_section_category("□-100×100×4.5"), Some(SectionCategory::Tube));
    assert_eq!(guess_section_category("L-999×999×99"), Some(SectionCategory::Angle), "prefix guess for unknown L");
    assert_eq!(guess_section_category("H-200×200×8×12"), None, "H-beams stay in the hbeam category");
    assert_eq!(guess_section_category("I-200×100×7×11"), None);
    assert_eq!(SectionCategory::from_key("ㄷ형강"), Some(SectionCategory::Channel));
    assert_eq!(SectionCategory::from_key("각관"), Some(SectionCategory::Tube));
    assert_eq!(SectionCategory::from_key("평철"), Some(SectionCategory::FlatBar));
    assert_eq!(SectionCategory::from_key("L형강"), Some(SectionCategory::Angle));
}

#[test]
fn section_geometry_contours_centres_and_clean_defaults() {
    // L-75×75×6: bbox 75×75 centred, corner arc present, clean section has centre cross only.
    let l = sect(SectionCategory::Angle, "L-75×75×6");
    assert!(l.drawing.labels.is_empty() && l.drawing.dims.is_empty(), "clean default");
    assert!(!l.drawing.center.is_empty());
    let (x0, y0, x1, y1) = outline_bounds(&l.drawing);
    assert_close(x0, -37.5, 1e-6, "angle min x");
    assert_close(x1, 37.5, 1e-6, "angle max x");
    assert_close(y0, -37.5, 1e-6, "angle min y");
    assert_close(y1, 37.5, 1e-6, "angle max y");
    // The outer heel corner (−37.5, −37.5) is sharp and the two leg tips reach the bbox.
    assert!(has_segment(&l.drawing, (-37.5, -37.5), (-37.5, 37.5), 1e-6), "outer vertical leg");
    assert!(has_segment(&l.drawing, (-37.5, -37.5), (37.5, -37.5), 1e-6), "outer bottom leg");
    let l_pts: usize = l.drawing.outline.iter().map(Vec::len).sum();
    assert!(l_pts >= 30, "root + two toe fillet arcs are drawn ({l_pts} points)");

    // Channel ㄷ-150×75×6.5×10: bbox 75×150 centred; outline has the flanges to the right.
    let c = sect(SectionCategory::Channel, "ㄷ-150×75×6.5×10");
    assert!(c.drawing.labels.is_empty() && c.drawing.dims.is_empty());
    let (x0, y0, x1, y1) = outline_bounds(&c.drawing);
    assert_close(x0, -37.5, 1e-6, "channel min x (web outer)");
    assert_close(x1, 37.5, 1e-6, "channel max x (flange tip)");
    assert_close(y0, -75.0, 1e-6, "channel min y");
    assert_close(y1, 75.0, 1e-6, "channel max y");
    assert!(has_segment(&c.drawing, (-37.5, -75.0), (-37.5, 75.0), 1e-6), "outer web face");
    assert!(has_segment(&c.drawing, (-37.5, 75.0), (37.5, 75.0), 1e-6), "top outer flange face");
    let c_pts: usize = c.drawing.outline.iter().map(Vec::len).sum();
    assert!(c_pts >= 40, "root + toe fillets and sloped flange faces are drawn ({c_pts} points)");
    // The inner flange face is sloped: the top tip-fillet tangent on the tip face is below y = 75 − t_tip.
    let tip_face_x = 37.5;
    let tip_face_pts: Vec<f64> = c.drawing.outline.iter().flatten().filter(|p| (p.x - tip_face_x).abs() < 1e-6 && p.y > 0.0).map(|p| p.y).collect();
    assert!(tip_face_pts.iter().any(|y| y < &75.0 && *y > 60.0), "top tip face tangent found: {tip_face_pts:?}");

    // Flat bar FB-100×9: single closed rectangle, bbox 100×9.
    let f = sect(SectionCategory::FlatBar, "FB-100×9");
    assert!(f.drawing.labels.is_empty() && f.drawing.dims.is_empty());
    assert_eq!(f.drawing.outline.len(), 1, "one closed rectangle polyline");
    assert_eq!(f.drawing.outline[0].len(), 5, "closed rectangle has 5 vertices");
    let (x0, y0, x1, y1) = outline_bounds(&f.drawing);
    assert_close(x0, -50.0, 1e-6, "fb min x");
    assert_close(x1, 50.0, 1e-6, "fb max x");
    assert_close(y0, -4.5, 1e-6, "fb min y");
    assert_close(y1, 4.5, 1e-6, "fb max y");

    // Tube □-100×100×4.5: outer + inner rounded loops, 100×100 and 91×91, rounded corners (no square corner point).
    let t = sect(SectionCategory::Tube, "□-100×100×4.5");
    assert!(t.drawing.labels.is_empty() && t.drawing.dims.is_empty());
    assert_eq!(t.drawing.outline.len(), 2, "outer + inner rounded rectangle");
    let outer = &t.drawing.outline[0];
    let inner = &t.drawing.outline[1];
    let bb = |line: &[Vec2]| {
        let mut b = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in line {
            b.0 = b.0.min(p.x);
            b.1 = b.1.min(p.y);
            b.2 = b.2.max(p.x);
            b.3 = b.3.max(p.y);
        }
        b
    };
    let ob = bb(outer);
    assert_close(ob.0, -50.0, 1e-6, "tube outer min x");
    assert_close(ob.2, 50.0, 1e-6, "tube outer max x");
    assert_close(ob.1, -50.0, 1e-6, "tube outer min y");
    assert_close(ob.3, 50.0, 1e-6, "tube outer max y");
    let ib = bb(inner);
    assert_close(ib.0, -45.5, 1e-6, "tube inner min x");
    assert_close(ib.2, 45.5, 1e-6, "tube inner max x");
    // Corner radius 2t = 9: the square corner (50, 50) is cut off and the 45° arc point is (41 + 9/√2, same).
    assert!(outer.iter().all(|p| p.x + p.y < 99.0), "outer corners rounded with R=9 (no square corner point)");
    let diag = 41.0 + 9.0 / 2f64.sqrt();
    assert!(outer.iter().any(|p| (p.x - diag).abs() < 1e-6 && (p.y - diag).abs() < 1e-6), "45° point of the R=9 corner arc: {diag}");
    assert!(outer.iter().any(|p| (p.x - 50.0).abs() < 1e-6 && p.y > 40.9), "right wall of outer loop reaches the corner arc start");

    // Every row builds a clean section drawing with no labels or dimension lines.
    for name in angle_names(None) {
        let r = sect(SectionCategory::Angle, name);
        assert!(!r.drawing.outline.is_empty() && r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{name}");
    }
    for name in channel_names() {
        let r = sect(SectionCategory::Channel, name);
        assert!(!r.drawing.outline.is_empty() && r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{name}");
    }
    for name in flatbar_names() {
        let r = sect(SectionCategory::FlatBar, name);
        assert!(!r.drawing.outline.is_empty() && r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{name}");
    }
    for name in tube_names(None) {
        let r = sect(SectionCategory::Tube, name);
        assert!(!r.drawing.outline.is_empty() && r.drawing.labels.is_empty() && r.drawing.dims.is_empty(), "{name}");
    }
}

#[test]
fn section_views_length_rotation_and_clean_option_toggles() {
    // Clean defaults: centre on, dims/title/plate off.
    let d = DrawOptions::default();
    assert!(d.include_center && !d.include_dims && !d.include_title && !d.include_plate);
    let off = DrawOptions { include_center: false, ..clean() };
    for (cat, name) in [
        (SectionCategory::Angle, "L-75×75×6"),
        (SectionCategory::Channel, "ㄷ-150×75×6.5×10"),
        (SectionCategory::FlatBar, "FB-100×9"),
        (SectionCategory::Tube, "□-100×100×4.5"),
    ] {
        let clean_r = compute_section(&sec_input(cat, name, 0.0, BeamView::Section, clean())).unwrap();
        assert!(!clean_r.drawing.center.is_empty(), "{name} centre cross on by default");
        assert!(clean_r.drawing.labels.is_empty() && clean_r.drawing.dims.is_empty());
        let no_center = compute_section(&sec_input(cat, name, 0.0, BeamView::Section, off)).unwrap();
        assert!(no_center.drawing.center.is_empty(), "{name} centre off removes every centre line");
        // Elevation needs a positive length.
        let err = compute_section(&sec_input(cat, name, 0.0, BeamView::Elevation, clean())).unwrap_err();
        assert!(err.contains("길이 L이 0보다 커야"), "{name}: {err}");
        let err = compute_section(&sec_input(cat, name, 0.0, BeamView::Both, clean())).unwrap_err();
        assert!(err.contains("단면+입면"), "{name}: {err}");
        // Elevation and both views reach the length and add the total mass.
        for view in [BeamView::Elevation, BeamView::Both] {
            let r = compute_section(&sec_input(cat, name, 600.0, view, clean())).unwrap();
            assert!(r.drawing.bounds.max.x >= 300.0, "{name} {view:?} spans the length: {:?}", r.drawing.bounds);
            assert!(r.total_kg.is_some());
            assert_close(r.total_kg.unwrap(), r.profile.weight_kg_m() * 0.6, 1e-9, &format!("{name} total kg"));
        }
        // Invalid lengths.
        for bad_l in [-1.0, f64::NAN, f64::INFINITY, 30000.1] {
            assert!(compute_section(&sec_input(cat, name, bad_l, BeamView::Section, clean())).is_err(), "{name} L={bad_l}");
        }
        // 360° rotation is the identity; 0° and 360° drawings match.
        let base = compute_section(&sec_input(cat, name, 0.0, BeamView::Section, clean())).unwrap();
        let mut rot = sec_input(cat, name, 0.0, BeamView::Section, clean());
        rot.rotation_deg = 360.0;
        let r360 = compute_section(&rot).unwrap();
        assert_eq!(r360.drawing.outline, base.drawing.outline, "{name} 360° identity");
        assert_close(r360.drawing.bounds.min.x, base.drawing.bounds.min.x, 1e-9, "360 bounds");
    }
    // 90° turns the flat bar upright: FB-100×9 becomes 9 wide and 100 tall (outline bbox).
    let mut rot = sec_input(SectionCategory::FlatBar, "FB-100×9", 0.0, BeamView::Section, clean());
    rot.rotation_deg = 90.0;
    let r = compute_section(&rot).unwrap();
    let (x0, y0, x1, y1) = outline_bounds(&r.drawing);
    assert_close(x1 - x0, 9.0, 1e-6, "rotated flatbar width");
    assert_close(y1 - y0, 100.0, 1e-6, "rotated flatbar height");
    // NaN rotation is refused.
    let mut nan = sec_input(SectionCategory::Tube, "□-100×100×4.5", 0.0, BeamView::Section, clean());
    nan.rotation_deg = f64::NAN;
    let e = compute_section(&nan).unwrap_err();
    assert!(e.contains("회전 각도"), "{e}");
    // Section summary lists area, unit mass, total mass and the standard.
    let r = compute_section(&sec_input(SectionCategory::Channel, "ㄷ-150×75×6.5×10", 6000.0, BeamView::Section, clean())).unwrap();
    assert!(r.summary.iter().any(|s| s.contains("KS D 3502") && s.contains("경사두께")));
    assert!(r.summary.iter().any(|s| s.contains("23.71") && s.contains("18.6")));
    assert!(r.summary.iter().any(|s| s.contains("총중량") && s.contains("111.6")));
    assert!(r.summary.iter().any(|s| s.contains("플랜지 경사 8.749%")));
}

#[test]
fn section_edge_cases_custom_flatbar_and_param_errors() {
    // Missing / unknown names name the category and examples.
    let e = compute_section(&SectionInput { name: None, ..sec_input(SectionCategory::Angle, "", 0.0, BeamView::Section, clean()) }).unwrap_err();
    assert!(e.contains("L형강 호칭") && e.contains("L-75×75×6"), "{e}");
    let e = compute_section(&sec_input(SectionCategory::Angle, "L-999×999×9", 0.0, BeamView::Section, clean())).unwrap_err();
    assert!(e.contains("L형강") && e.contains("L-999×999×9") && e.contains("53종"), "{e}");
    let e = compute_section(&sec_input(SectionCategory::Channel, "ㄷ-999×999×9×9", 0.0, BeamView::Section, clean())).unwrap_err();
    assert!(e.contains("ㄷ형강") && e.contains("16종"), "{e}");
    let e = compute_section(&sec_input(SectionCategory::FlatBar, "FB-999×9", 0.0, BeamView::Section, clean())).unwrap_err();
    assert!(e.contains("평철") && e.contains("125종") && e.contains("b`·`t"), "{e}");
    let e = compute_section(&sec_input(SectionCategory::Tube, "□-999×999×9", 0.0, BeamView::Section, clean())).unwrap_err();
    assert!(e.contains("각관") && e.contains("77종"), "{e}");

    // Custom flat bar: valid bounds and the boundary values (JIS G 3194: b ≤ 500, t ≤ 100).
    let mk = |b: f64, t: f64| SectionInput {
        category: SectionCategory::FlatBar,
        name: None,
        b: Some(b),
        t: Some(t),
        length: 2000.0,
        view: BeamView::Section,
        options: clean(),
        rotation_deg: 0.0,
    };
    let r = compute_section(&mk(120.0, 8.0)).unwrap();
    assert_eq!(r.name, "FB-120×8");
    assert!(matches!(&r.profile, SectionProfile::FlatBar(f) if f.custom && f.b == 120.0 && f.t == 8.0));
    assert_close(r.profile.area_cm2(), 9.6, 1e-9, "custom FB area");
    assert_close(r.profile.weight_kg_m(), 9.6 * 0.785, 1e-9, "custom FB weight");
    assert_close(r.total_kg.unwrap(), 9.6 * 0.785 * 2.0, 1e-9, "custom FB total");
    assert!(r.summary.iter().any(|s| s.contains("사용자 치수")));
    let edge = compute_section(&mk(500.0, 100.0)).unwrap();
    assert_eq!(edge.name, "FB-500×100");
    let tiny = compute_section(&mk(0.1, 0.1)).unwrap();
    assert_eq!(tiny.name, "FB-0.1×0.1");
    for (b, t) in [
        (0.0, 9.0),
        (-5.0, 9.0),
        (500.1, 9.0),
        (f64::NAN, 9.0),
        (f64::INFINITY, 9.0),
        (100.0, 0.0),
        (100.0, -1.0),
        (100.0, 100.1),
        (100.0, f64::NAN),
        (100.0, f64::INFINITY),
    ] {
        let e = compute_section(&mk(b, t)).unwrap_err();
        assert!(e.contains("평철"), "b={b} t={t}: {e}");
    }
    let e = compute_section(&SectionInput { b: Some(100.0), t: None, ..mk(100.0, 9.0) }).unwrap_err();
    assert!(e.contains("`b`(폭)와 `t`(두께)가 모두"), "{e}");
    // A custom flat bar still needs a length when the view has an elevation.
    let mut el = mk(120.0, 8.0);
    el.view = BeamView::Elevation;
    el.length = 0.0;
    assert!(compute_section(&el).unwrap_err().contains("길이 L이 0보다 커야"));

    // JSON parameter guards.
    let e = parse_section_params(SectionCategory::Angle, &json!({ "name": "L-75×75×6", "view": "front_x" })).unwrap_err();
    assert!(e.contains("알 수 없는 보기") && e.contains("section, elevation, both"), "{e}");
    let e = parse_section_params(SectionCategory::Tube, &json!({ "name": "□-100×100×4.5", "include_dims": "yes" })).unwrap_err();
    assert!(e.contains("true 또는 false"), "{e}");
    let e = parse_section_params(SectionCategory::FlatBar, &json!({ "name": "FB-100×9", "b": "wide" })).unwrap_err();
    assert!(e.contains("숫자"), "{e}");
    let p =
        parse_section_params(SectionCategory::FlatBar, &json!({ "b": 120, "t": 8, "view": "입면", "include_title": true, "rotation": 90 })).unwrap();
    assert_eq!(
        (p.b, p.t, p.length, p.view, p.options.include_title, p.rotation_deg),
        (Some(120.0), Some(8.0), 1000.0, BeamView::Elevation, true, 90.0)
    );
    // Defaults: section view, clean options, 1000 mm length, rotation 0.
    let p = parse_section_params(SectionCategory::Channel, &json!({ "name": "ㄷ-150×75×6.5×10" })).unwrap();
    assert_eq!((p.length, p.view, p.options, p.rotation_deg), (1000.0, BeamView::Section, DrawOptions::default(), 0.0));
}

#[test]
fn section_dimension_and_title_labels_never_overlap_in_any_annotated_view() {
    let opts = annot(true, true);
    for name in angle_names(None) {
        for view in BeamView::ALL {
            let r = compute_section(&sec_input(SectionCategory::Angle, name, 600.0, view, opts)).unwrap();
            assert_no_label_overlap(&format!("angle {name} {view:?}"), &r.drawing);
        }
    }
    for name in channel_names() {
        for view in BeamView::ALL {
            let r = compute_section(&sec_input(SectionCategory::Channel, name, 600.0, view, opts)).unwrap();
            assert_no_label_overlap(&format!("channel {name} {view:?}"), &r.drawing);
        }
    }
    for name in flatbar_names() {
        for view in BeamView::ALL {
            let r = compute_section(&sec_input(SectionCategory::FlatBar, name, 600.0, view, opts)).unwrap();
            assert_no_label_overlap(&format!("flatbar {name} {view:?}"), &r.drawing);
        }
    }
    for name in tube_names(None) {
        for view in BeamView::ALL {
            let r = compute_section(&sec_input(SectionCategory::Tube, name, 600.0, view, opts)).unwrap();
            assert_no_label_overlap(&format!("tube {name} {view:?}"), &r.drawing);
        }
    }
    // A custom flat bar with a small thickness and title + dims also stays clean.
    let r = compute_section(&SectionInput {
        category: SectionCategory::FlatBar,
        name: None,
        b: Some(33.0),
        t: Some(2.5),
        length: 600.0,
        view: BeamView::Both,
        options: opts,
        rotation_deg: 0.0,
    })
    .unwrap();
    assert_no_label_overlap("custom flatbar", &r.drawing);
}

#[test]
#[allow(clippy::cognitive_complexity)]
fn section_command_json_and_continuous_placement() {
    let mut s = Session::new();
    s.execute("new", &json!({})).unwrap();
    // Angle inserted by category as loose entities (include_block: false); clean default leaves no text/dim entities.
    let r = s.execute("ksparts", &json!({ "category": "angle", "name": "L-75×75×6", "at": [10, 20], "include_block": false })).unwrap();
    assert_eq!(r["category"], json!("angle"));
    assert_eq!(r["kind"], json!("equal"));
    assert_eq!(r["name"], json!("L-75×75×6"));
    assert_eq!((r["A"].as_f64(), r["B"].as_f64(), r["t"].as_f64()), (Some(75.0), Some(75.0), Some(6.0)));
    assert_eq!((r["r1"].as_f64(), r["r2"].as_f64()), (Some(8.5), Some(4.0)));
    assert_eq!(r["view"], json!("section"));
    assert_eq!(r["options"], json!({"center": true, "dims": false, "title": false, "plate": false, "block": false}));
    assert_eq!(r["verdict"], json!("ok"));
    assert!(!r["totalKg"].is_null(), "a default length still reports the total mass");
    let d = s.doc().unwrap();
    assert!(d.model.iter().any(|e| e.common.layer == LAYER_OUTLINE));
    assert!(d.model.iter().any(|e| e.common.layer == LAYER_CENTER));
    assert!(!d.model.iter().any(|e| e.common.layer == LAYER_TEXT || e.common.layer == LAYER_DIM), "clean block has no annotation entities");
    let n_before = d.model.iter().count();

    // `[` shape symbol and the name-only category guess.
    let r = s.execute("ksparts", &json!({ "category": "channel", "name": "[-150×75×6.5×10", "length": 6000 })).unwrap();
    assert_eq!(r["category"], json!("channel"));
    assert_eq!(r["name"], json!("ㄷ-150×75×6.5×10"));
    assert!((r["totalKg"].as_f64().unwrap() - 111.6).abs() < 0.05, "{}", r["totalKg"]);
    let r = s.execute("ksparts", &json!({ "name": "L-100×75×7" })).unwrap();
    assert_eq!((r["category"].as_str(), r["kind"].as_str()), (Some("angle"), Some("unequal")));
    assert_eq!((r["A"].as_f64(), r["B"].as_f64()), (Some(100.0), Some(75.0)));
    // Flat bar by table name and by custom b/t.
    let r = s.execute("ksparts", &json!({ "category": "flatbar", "name": "FB-100×9", "length": 1000 })).unwrap();
    assert_eq!((r["b"].as_f64(), r["t"].as_f64(), r["custom"].as_bool()), (Some(100.0), Some(9.0), Some(false)));
    assert!((r["totalKg"].as_f64().unwrap() - 7.065).abs() < 1e-6);
    let r = s.execute("ksparts", &json!({ "category": "flatbar", "b": 120, "t": 8, "length": 2000 })).unwrap();
    assert_eq!((r["name"].as_str(), r["custom"].as_bool()), (Some("FB-120×8"), Some(true)));
    assert!((r["totalKg"].as_f64().unwrap() - 15.072).abs() < 1e-3);
    // Tube elevation includes the length and hidden wall lines (thin layer).
    let r = s.execute("ksparts", &json!({ "category": "tube", "name": "□-100×100×4.5", "view": "elevation", "length": 1000 })).unwrap();
    assert_eq!(r["category"], json!("tube"));
    assert_eq!(r["kind"], json!("shs"));
    assert_eq!((r["rOut"].as_f64(), r["rIn"].as_f64()), (Some(9.0), Some(4.5)));
    assert_eq!(r["view"], json!("elevation"));
    assert!((r["totalKg"].as_f64().unwrap() - 13.1).abs() < 0.05);
    assert!(r["counts"]["thin"].as_u64().unwrap() > 0, "hidden inner walls in the elevation");

    // Errors through the command.
    let e = s.execute("ksparts", &json!({ "category": "tube", "name": "□-100×100×4.5", "view": "elevation", "length": 0 })).unwrap_err().to_string();
    assert!(e.contains("길이 L이 0보다 커야"), "{e}");
    let e = s.execute("ksparts", &json!({ "category": "flatbar", "b": -1, "t": 9 })).unwrap_err().to_string();
    assert!(e.contains("평철 폭 b"), "{e}");
    let e = s.execute("ksparts", &json!({ "category": "mystery" })).unwrap_err().to_string();
    assert!(e.contains("알 수 없는 `category`") && e.contains("tube"), "{e}");

    // Continuous placement of a section: two clicks insert two block references, Esc ends it.
    let inserts = |s: &Session| s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::Insert(_))).count();
    let before_refs = inserts(&s);
    let before = s.doc().unwrap().model.iter().count();
    assert!(before > n_before);
    s.start_ksparts_placement(&json!({ "category": "angle", "name": "L-75×75×6" })).unwrap();
    let preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(preview.len() > 5);
    s.cmdline("100,100").unwrap();
    let a1 = inserts(&s);
    assert_eq!(a1, before_refs + 1);
    assert!(s.running.is_some(), "continuous placement stays active");
    s.cmdline("400,100").unwrap();
    let a2 = inserts(&s);
    assert_eq!(a2, a1 + 1, "second point inserts the same block again");
    s.input(Input::Cancel).ok();
    assert!(s.running.is_none(), "Esc ends the continuous placement");
}

/// Dump the clean default section geometry to `$KSPARTS_DUMP_DIR/{angle,channel,flatbar,tube}.json`
/// for the review PNG renders (skipped when the variable is unset).
#[test]
fn dump_section_geometry_for_review_images_when_requested() {
    let Ok(dir) = std::env::var("KSPARTS_DUMP_DIR") else { return };
    let _ = std::fs::create_dir_all(&dir);
    let items = [
        ("angle.json", sect(SectionCategory::Angle, "L-75×75×6")),
        ("channel.json", sect(SectionCategory::Channel, "ㄷ-150×75×6.5×10")),
        ("flatbar.json", sect(SectionCategory::FlatBar, "FB-100×9")),
        ("tube.json", sect(SectionCategory::Tube, "□-100×100×4.5")),
    ];
    for (file, res) in items {
        let d = &res.drawing;
        let v = json!({
            "title": res.title,
            "outline": d.outline.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "thin": d.thin.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "center": d.center.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "dims": d.dims.iter().map(|l| l.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "labels": d.labels.iter().map(|t| json!({ "at": [t.at.x, t.at.y], "text": t.text, "height": t.height, "rotation": t.rotation })).collect::<Vec<_>>(),
            "checks": res.checks.iter().map(|c| json!({ "label": c.label, "verdict": c.verdict.label(), "message": c.message })).collect::<Vec<_>>(),
        });
        std::fs::write(std::path::Path::new(&dir).join(file), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    }
}
