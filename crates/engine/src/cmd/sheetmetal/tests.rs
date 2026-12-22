//! Regression tests against the verified reference numbers (verify_formulas.py output) plus
//! input validation, command registration and drawing insertion.

use cadcraft_doc::EntityKind;
use cadcraft_geom::Vec2;
use serde_json::json;

use super::*;

fn close(actual: f64, expected: f64, tol: f64, name: &str) {
    assert!((actual - expected).abs() <= tol, "{name}: {actual} vs {expected} (tol {tol})");
}

fn row(p: &Pattern2D, symbol: &str) -> f64 {
    p.row(symbol).unwrap_or_else(|| panic!("no summary row `{symbol}`"))
}

fn elbow_input(n: u32, x: f64, d: f64, divisions: u32) -> ElbowInput {
    ElbowInput { n, d, x, t: 0.0, divisions, neutral: true }
}

fn cone_input(d1: f64, d2: f64, h: f64) -> ConeInput {
    ConeInput { d1, d2, h, t: 0.0, divisions: 12, neutral: true }
}

fn sq_input(h: f64, v1: f64, v2: f64, h1: f64, h2: f64, d: f64, divisions: u32) -> SquareToRoundInput {
    SquareToRoundInput { h, h1, v1, h2, v2, d, t: 0.0, divisions, neutral: true }
}

fn hopper_input(h: f64, v1: f64, v2: f64, h1: f64, h2: f64, x: f64, y: f64) -> RectHopperInput {
    RectHopperInput { h, h1, v1, h2, v2, x, y, t: 0.0, neutral: true }
}

fn ecc_input(h: f64, d1: f64, d2: f64, x: f64, y: f64) -> EccentricConeInput {
    EccentricConeInput { d1, d2, h, x, y, t: 0.0, divisions: 12, neutral: true }
}

fn screw_input(id: f64, od: f64, p: f64, l: f64) -> ScrewInput {
    ScrewInput { id, od, p, l, t: 0.0, neutral: true }
}

fn sscrew_input(id: f64, od: f64, p: f64, l: f64) -> SscrewInput {
    SscrewInput { id, od, p, l, t: 0.0, divisions: 12, neutral: true }
}

fn slope_input() -> SlopedHopperInput {
    // The verified base case: H1=80, H2=50, V1=50, V2=25, h1=100, h2=50, x=10, y=5.
    SlopedHopperInput { h1: 80.0, v1: 50.0, h2: 50.0, v2: 25.0, hh1: 100.0, hh2: 50.0, x: 10.0, y: 5.0, t: 0.0, neutral: true }
}

fn slope_input_big() -> SlopedHopperInput {
    // The verified large case: H1=500, H2=260, V1=400, V2=220, h1=300, h2=180, x=120, y=80.
    SlopedHopperInput { h1: 500.0, v1: 400.0, h2: 260.0, v2: 220.0, hh1: 300.0, hh2: 180.0, x: 120.0, y: 80.0, t: 0.0, neutral: true }
}

fn pipe_input(d: f64, big_d: f64, divisions: u32) -> PipeInsertInput {
    PipeInsertInput { d, big_d, t: 0.0, divisions, neutral: true }
}

// ---------------------------------------------------------------------------------------------
// Verified reference numbers
// ---------------------------------------------------------------------------------------------

#[test]
fn elbow_matches_verified_heights() {
    let p = elbow_input(3, 300.0, 200.0, 12).compute().unwrap();
    close(row(&p, "deg"), 22.5, 1e-9, "deg");
    close(row(&p, "L"), 628.3185, 1e-3, "L");
    close(row(&p, "step"), 52.3599, 1e-3, "step");
    let names = ["aa", "bb", "cc", "DD", "ee", "ff", "gg"];
    let expected = [82.8427, 88.3921, 103.5534, 124.2641, 144.9747, 160.1360, 165.6854];
    for (n, e) in names.iter().zip(expected) {
        close(row(&p, n), e, 1e-3, n);
    }
    // Middle gore heights are 2× the end template heights.
    close(row(&p, "midHmax"), 2.0 * 165.6854, 2e-3, "midHmax");
    close(row(&p, "midHmin"), 2.0 * 82.8427, 2e-3, "midHmin");
    close(row(&p, "midCount"), 1.0, 1e-9, "midCount");
    close(row(&p, "endCount"), 2.0, 1e-9, "endCount");

    // n=4, X=500, D=300 → deg=15°; n=2 → deg=45° with no middle gore; n=5, X=400, D=250.
    let p4 = elbow_input(4, 500.0, 300.0, 12).compute().unwrap();
    close(row(&p4, "deg"), 15.0, 1e-9, "n4 deg");
    let n4 = [93.7822, 99.1670, 113.8784, 133.9746, 154.0708, 168.7822, 174.1670];
    for (n, e) in names.iter().zip(n4) {
        close(row(&p4, n), e, 1e-3, n);
    }
    close(row(&p4, "midHmax"), 348.3340, 2e-3, "n4 midHmax");

    let p2 = elbow_input(2, 100.0, 100.0, 12).compute().unwrap();
    close(row(&p2, "deg"), 45.0, 1e-9, "n2 deg");
    let n2 = [50.0, 56.6987, 75.0, 100.0, 125.0, 143.3013, 150.0];
    for (n, e) in names.iter().zip(n2) {
        close(row(&p2, n), e, 1e-3, n);
    }
    assert_eq!(row(&p2, "midCount"), 0.0, "n=2 has no middle gore");
    // n=2: only the end gore's 11 division lines (12 divisions: i=1..11).
    assert_eq!(p2.bend_lines.len(), 11);

    let p5 = elbow_input(5, 400.0, 250.0, 12).compute().unwrap();
    close(row(&p5, "deg"), 11.25, 1e-9, "n5 deg");
    let n5 = [54.7009, 58.0321, 67.1329, 79.5649, 91.9970, 101.0978, 104.4290];
    for (n, e) in names.iter().zip(n5) {
        close(row(&p5, n), e, 1e-3, n);
    }
    close(row(&p5, "midHmax"), 208.8580, 2e-3, "n5 midHmax");
}

#[test]
fn cone_matches_verified() {
    let cases = [
        (100.0, 200.0, 150.0, 158.1139, 316.2278, 113.8420, 104.2419, 529.9464),
        (50.0, 300.0, 200.0, 47.1699, 283.0194, 190.7996, 155.0713, 563.5269),
        (100.0, 150.0, 400.0, 801.5610, 1202.3415, 22.4562, 78.5259, 468.2285),
    ];
    for (d1, d2, h, r1, r2, deg, f, l) in cases {
        let p = cone_input(d1, d2, h).compute().unwrap();
        close(row(&p, "R1"), r1, 1e-3, "R1");
        close(row(&p, "R2"), r2, 1e-3, "R2");
        close(row(&p, "deg"), deg, 1e-3, "deg");
        close(row(&p, "f"), f, 1e-3, "f");
        close(row(&p, "L"), l, 1e-3, "L");
    }
}

#[test]
fn square_to_round_matches_verified() {
    // Symmetric case.
    let p = sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 12).compute().unwrap();
    let sym = [
        ("A", 174.9286),
        ("b", 201.4944),
        ("c", 192.3838),
        ("DD", 198.0093),
        ("e", 215.8703),
        ("f", 215.8703),
        ("g", 198.0093),
        ("hh", 192.3838),
        ("i", 201.4944),
        ("z", 174.9286),
        ("j", 201.4944),
        ("k", 192.3838),
        ("L", 198.0093),
        ("m", 215.8703),
        ("n", 215.8703),
        ("o", 198.0093),
        ("p", 192.3838),
        ("q", 201.4944),
    ];
    for (n, e) in sym {
        close(row(&p, n), e, 1e-3, n);
    }
    close(row(&p, "chord"), 31.0583, 1e-3, "chord");
    // The two halves are mirror images about the seam line x = 0 in the symmetric case.
    let (OutlinePrim::Polyline { points: back, .. }, OutlinePrim::Polyline { points: front, .. }) = (&p.outline[0], &p.outline[1]) else {
        panic!("expected two outline polylines");
    };
    for b in back {
        let mirrored = Vec2::new(-b.x, b.y);
        assert!(front.iter().any(|f| (*f - mirrored).len() < 1e-6), "missing mirror of {b:?}");
    }

    // Eccentric case.
    let p = sq_input(150.0, 200.0, 120.0, 300.0, 110.0, 120.0, 12).compute().unwrap();
    let ecc = [
        ("A", 198.4943),
        ("b", 214.0093),
        ("c", 209.8919),
        ("DD", 221.1021),
        ("e", 242.8992),
        ("f", 187.0829),
        ("g", 172.2967),
        ("hh", 168.4294),
        ("i", 177.2005),
        ("z", 158.1139),
        ("j", 198.4943),
        ("k", 184.3054),
        ("L", 183.1099),
        ("m", 195.4482),
        ("n", 249.3993),
        ("o", 229.6285),
        ("p", 222.8332),
        ("q", 231.9483),
    ];
    for (n, e) in ecc {
        close(row(&p, n), e, 1e-3, n);
    }
}

#[test]
fn square_to_round_other_divisions_use_chords() {
    for div in [12u32, 24, 36] {
        let p = sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, div).compute().unwrap();
        let chord = 2.0 * 60.0 * (std::f64::consts::PI / div as f64).sin();
        close(row(&p, "chord"), chord, 1e-9, "chord");
        // 18 classic names only for 12 divisions; other division counts use angle names.
        if div != 12 {
            assert!(p.row("A").is_some(), "seam A is always present");
            assert!(p.row("b").is_none());
            let step = 360.0 / div as f64;
            assert!(p.row(&format!("TR–P{step:.0}°")).is_some(), "first fan line at one division step");
            assert!(p.row(&format!("BR–P{:.0}°", 360.0 - step)).is_some(), "last fan line before P0");
        }
    }
}

#[test]
fn rect_hopper_matches_verified() {
    let p = hopper_input(150.0, 200.0, 120.0, 300.0, 120.0, 100.0, 80.0).compute().unwrap();
    let ecc = [
        ("A", 214.0093),
        ("B", 202.4846),
        ("c", 170.2939),
        ("d", 183.8478),
        ("r", 254.9510),
        ("s", 277.4887),
        ("t", 204.4505),
        ("u", 240.4163),
        ("ah", 198.4943),
        ("bh", 155.2417),
        ("ch", 165.5295),
        ("dh", 170.0000),
    ];
    for (n, e) in ecc {
        close(row(&p, n), e, 1e-3, n);
    }
    let p = hopper_input(150.0, 200.0, 100.0, 300.0, 150.0, 100.0, 80.0).compute().unwrap();
    let sym = [
        ("A", 190.0),
        ("B", 190.0),
        ("c", 190.0),
        ("d", 190.0),
        ("r", 228.2542),
        ("s", 257.0992),
        ("t", 228.2542),
        ("u", 257.0992),
        ("ah", 180.2776),
        ("bh", 161.5549),
        ("ch", 180.2776),
        ("dh", 161.5549),
    ];
    for (n, e) in sym {
        close(row(&p, n), e, 1e-3, n);
    }
    assert_eq!(p.outline.len(), 1, "the four faces form one net");
}

#[test]
fn eccentric_cone_matches_verified() {
    let p = ecc_input(150.0, 100.0, 200.0, 20.0, 15.0).compute().unwrap();
    let vals = [
        ("A", 153.7043),
        ("B", 152.1281),
        ("c", 152.7284),
        ("d", 155.3222),
        ("e", 159.1413),
        ("f", 163.1167),
        ("g", 166.2077),
        ("hh", 167.6516),
        ("i", 167.1049),
        ("j", 164.6967),
        ("k", 161.0094),
        ("L", 156.9807),
        ("a1", 159.5205),
        ("b1", 155.8836),
        ("cc1", 154.4884),
        ("dd1", 155.7684),
        ("e1", 159.3255),
        ("f1", 164.1001),
        ("g1", 168.7682),
        ("h1", 172.1331),
        ("i1", 173.3863),
        ("j1", 172.2374),
        ("k1", 168.9523),
        ("L1", 164.3187),
    ];
    for (n, e) in vals {
        close(row(&p, n), e, 1e-3, n);
    }
}

#[test]
fn screw_matches_standard_annular_sector() {
    let cases = [
        (100.0, 300.0, 250.0, 139.9954, 339.9954, 328.6367, 4.0),
        (100.0, 300.0, 150.0, 114.8558, 314.8558, 347.3313, 7.0),
        (100.0, 300.0, 500.0, 247.9083, 447.9083, 272.9513, 2.0),
        (76.3, 200.0, 140.0, 93.7860, 217.4860, 339.1743, 8.0),
    ];
    for (id, od, p, din, dout, deg, count) in cases {
        let pat = screw_input(id, od, p, 1000.0).compute().unwrap();
        close(row(&pat, "din"), din, 1e-3, "din");
        close(row(&pat, "dout"), dout, 1e-3, "dout");
        close(row(&pat, "deg"), deg, 1e-3, "deg");
        close(row(&pat, "count"), count, 1e-9, "count");
    }
}

#[test]
fn sscrew_matches_verified_triangulation() {
    let cases = [
        (100.0, 300.0, 200.0, 80.2887, 31.0349, 102.8618, 122.5496, 5.0),
        (76.3, 200.0, 140.0, 53.6439, 23.1327, 64.1828, 79.7900, 8.0),
        (100.0, 300.0, 500.0, 88.9079, 49.2087, 104.6190, 135.2762, 2.0),
    ];
    for (id, od, p, p1, p2, d1, d2, count) in cases {
        let pat = sscrew_input(id, od, p, 1000.0).compute().unwrap();
        close(row(&pat, "p1"), p1, 1e-3, "p1");
        close(row(&pat, "p2"), p2, 1e-3, "p2");
        close(row(&pat, "d1"), d1, 1e-3, "d1");
        close(row(&pat, "d2"), d2, 1e-3, "d2");
        close(row(&pat, "count"), count, 1e-9, "count");
    }
}

#[test]
fn sloped_hopper_matches_verified() {
    let p = slope_input().compute().unwrap();
    let base_i = [
        ("I3", 62.2997),
        ("I4", 108.3109),
        ("I5", 113.0542),
        ("I6", 77.6611),
        ("I8", 62.2997),
        ("I9", 77.6611),
        ("I10", 113.0542),
        ("I11", 108.3109),
        ("I13", 60.2599),
        ("I14", 60.2599),
        ("I15", 111.9431),
        ("I16", 111.9431),
    ];
    for (n, e) in base_i {
        close(row(&p, n), e, 1e-3, n);
    }
    let base_f = [
        ("F3", 37.1652),
        ("F4", 41.6083),
        ("F5", 52.7376),
        ("F6", 59.4243),
        ("F8", 37.1652),
        ("F9", 59.4243),
        ("F10", 52.7376),
        ("F11", 41.6083),
        ("F13", 33.6341),
        ("F14", 33.6341),
        ("F15", 50.3115),
        ("F16", 50.3115),
    ];
    for (n, e) in base_f {
        close(row(&p, n), e, 1e-3, n);
    }

    let p = slope_input_big().compute().unwrap();
    let big_i = [
        ("I3", 363.8681),
        ("I4", 446.7662),
        ("I5", 422.3742),
        ("I6", 408.9010),
        ("I8", 336.4521),
        ("I9", 392.9377),
        ("I10", 444.5222),
        ("I11", 460.8687),
        ("I13", 311.7691),
        ("I14", 290.5168),
        ("I15", 386.7816),
        ("I16", 402.9888),
    ];
    for (n, e) in big_i {
        close(row(&p, n), e, 1e-3, n);
    }
    let big_f = [
        ("F3", 316.2278),
        ("F4", 331.0589),
        ("F5", 297.3214),
        ("F6", 367.1512),
        ("F8", 284.2534),
        ("F9", 349.2850),
        ("F10", 328.0244),
        ("F11", 349.8571),
        ("F13", 254.5584),
        ("F14", 228.0351),
        ("F15", 244.1311),
        ("F16", 269.0725),
    ];
    for (n, e) in big_f {
        close(row(&p, n), e, 1e-3, n);
    }
}

#[test]
fn pipe_insert_matches_verified() {
    let p = pipe_input(10.0, 30.0, 12).compute().unwrap();
    close(row(&p, "a"), 4.3301, 1e-3, "a");
    close(row(&p, "b"), 2.5000, 1e-3, "b");
    close(row(&p, "x"), 0.2098, 1e-3, "x");
    close(row(&p, "y"), 0.4288, 1e-3, "y");
    close(row(&p, "z"), 0.2193, 1e-3, "z");
    close(row(&p, "e"), 2.61799, 1e-4, "e");
    close(row(&p, "f"), 0.2098, 1e-3, "f");
    close(row(&p, "g"), 0.6386, 1e-3, "g");
    close(row(&p, "h"), 0.8579, 1e-3, "h");
    close(row(&p, "p"), 2.50879, 1e-4, "p");
    close(row(&p, "q"), 4.38848, 1e-4, "q");
    close(row(&p, "s"), 5.09332, 1e-4, "s");

    let p = pipe_input(20.0, 60.0, 12).compute().unwrap();
    close(row(&p, "f"), 0.4196, 1e-3, "f");
    close(row(&p, "g"), 1.2772, 1e-3, "g");
    close(row(&p, "h"), 1.7157, 1e-3, "h");
    close(row(&p, "p"), 5.01758, 1e-4, "p");
    close(row(&p, "q"), 8.77695, 1e-4, "q");
    close(row(&p, "s"), 10.18665, 1e-4, "s");

    let p = pipe_input(76.3, 200.0, 12).compute().unwrap();
    close(row(&p, "f"), 1.8361, 1e-3, "f");
    close(row(&p, "g"), 5.6155, 1e-3, "g");
    close(row(&p, "h"), 7.5631, 1e-3, "h");
    close(row(&p, "p"), 19.16317, 1e-4, "p");
    close(row(&p, "q"), 33.62945, 1e-4, "q");
    close(row(&p, "s"), 39.09908, 1e-4, "s");
    close(row(&p, "e"), 19.97529, 1e-4, "e");

    // Cumulative chords stay slightly below the exact arc length (d=76.3 in D=200: R=100, r=38.15).
    let exact_arc = 100.0 * (38.15_f64 / 100.0).asin();
    assert!(row(&p, "s") < exact_arc, "cumulative chord {} < arc {exact_arc}", row(&p, "s"));
}

// ---------------------------------------------------------------------------------------------
// Thickness / neutral diameter
// ---------------------------------------------------------------------------------------------

#[test]
fn neutral_thickness_uses_mean_diameter() {
    // Cone D1=100, D2=200, H=150, t=6 → D2_eff=194, D1_eff=94: R2 = 97·S/A = 306.74 (−3%).
    let c = ConeInput { d1: 100.0, d2: 200.0, h: 150.0, t: 6.0, divisions: 12, neutral: true };
    let p = c.compute().unwrap();
    close(row(&p, "D2"), 194.0, 1e-9, "D2 eff");
    let s = 50.0_f64.hypot(150.0);
    close(row(&p, "R2"), 97.0 * s / 50.0, 1e-6, "R2 eff");
    assert!(row(&p, "R2") < 316.2278);

    // With neutral off, thickness is ignored.
    let c_off = ConeInput { neutral: false, ..c };
    let p_off = c_off.compute().unwrap();
    close(row(&p_off, "R2"), 316.2278, 1e-3, "R2 with neutral off");

    // Elbow: D_eff = D − t and X unchanged; inner height min shrinks with r.
    let e = ElbowInput { n: 3, d: 200.0, x: 300.0, t: 6.0, divisions: 12, neutral: true };
    let pe = e.compute().unwrap();
    close(row(&pe, "D"), 194.0, 1e-9, "elbow D eff");
    close(row(&pe, "L"), std::f64::consts::PI * 194.0, 1e-6, "elbow L eff");

    // Screw: D_eff = D − t on both diameters, blade width stays (od − id)/2.
    let sc = ScrewInput { id: 100.0, od: 300.0, p: 250.0, l: 1000.0, t: 6.0, neutral: true };
    let ps = sc.compute().unwrap();
    close(row(&ps, "id"), 94.0, 1e-9, "id eff");
    close(row(&ps, "od"), 294.0, 1e-9, "od eff");
    close(row(&ps, "b"), 100.0, 1e-9, "wing unchanged");
}

// ---------------------------------------------------------------------------------------------
// Validation — clear errors, no panics / NaN / Inf
// ---------------------------------------------------------------------------------------------

#[test]
fn invalid_inputs_are_rejected_with_clear_errors() {
    let bad_cases: Vec<(&str, ShapeInput)> = vec![
        ("elbow n<2", ShapeInput::Elbow(elbow_input(1, 300.0, 200.0, 12))),
        ("elbow X<=r", ShapeInput::Elbow(elbow_input(3, 100.0, 200.0, 12))),
        ("elbow D<=0", ShapeInput::Elbow(elbow_input(3, 300.0, 0.0, 12))),
        ("elbow divisions", ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 13))),
        ("cone D1>=D2", ShapeInput::Cone(cone_input(200.0, 200.0, 150.0))),
        ("cone H<=0", ShapeInput::Cone(cone_input(100.0, 200.0, 0.0))),
        ("sqround circle outside", ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 40.0, 120.0, 12))),
        ("sqround d<=0", ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 0.0, 12))),
        ("hopper opening outside", ShapeInput::RectHopper(hopper_input(150.0, 200.0, 120.0, 300.0, 290.0, 100.0, 80.0))),
        ("hopper X<=0", ShapeInput::RectHopper(hopper_input(150.0, 200.0, 120.0, 300.0, 120.0, 0.0, 80.0))),
        ("eccone D1>=D2", ShapeInput::EccentricCone(ecc_input(150.0, 200.0, 200.0, 20.0, 15.0))),
        ("eccone D1=0", ShapeInput::EccentricCone(ecc_input(150.0, 0.0, 200.0, 20.0, 15.0))),
        ("screw od<=id", ShapeInput::Screw(screw_input(300.0, 300.0, 250.0, 1000.0))),
        ("screw p<=0", ShapeInput::Screw(screw_input(100.0, 300.0, 0.0, 1000.0))),
        ("screw L<=0", ShapeInput::Screw(screw_input(100.0, 300.0, 250.0, 0.0))),
        ("sscrew od<=id", ShapeInput::Sscrew(sscrew_input(300.0, 100.0, 200.0, 1000.0))),
        ("sscrew divisions", ShapeInput::Sscrew(SscrewInput { divisions: 10, ..sscrew_input(100.0, 300.0, 200.0, 1000.0) })),
        ("sloped opening outside", ShapeInput::SlopedHopper(SlopedHopperInput { y: 60.0, ..slope_input() })),
        ("sloped h1<=0", ShapeInput::SlopedHopper(SlopedHopperInput { hh1: 0.0, ..slope_input() })),
        ("pipe d>=D", ShapeInput::PipeInsert(pipe_input(30.0, 30.0, 12))),
        ("pipe divisions", ShapeInput::PipeInsert(pipe_input(10.0, 30.0, 14))),
        ("negative thickness", ShapeInput::Cone(ConeInput { d1: 100.0, d2: 200.0, h: 150.0, t: -1.0, divisions: 12, neutral: true })),
        ("thickness >= D", ShapeInput::Cone(ConeInput { d1: 100.0, d2: 200.0, h: 150.0, t: 200.0, divisions: 12, neutral: true })),
        ("NaN", ShapeInput::Cone(ConeInput { d1: f64::NAN, d2: 200.0, h: 150.0, t: 0.0, divisions: 12, neutral: true })),
        ("Inf", ShapeInput::Screw(ScrewInput { id: 100.0, od: 300.0, p: f64::INFINITY, l: 1000.0, t: 0.0, neutral: true })),
    ];
    for (name, input) in bad_cases {
        let r = input.compute();
        assert!(r.is_err(), "{name}: expected an error, got a pattern");
        let msg = r.err().unwrap_or_default();
        assert!(!msg.is_empty(), "{name}: empty error message");
    }
}

#[test]
fn every_shape_produces_a_finite_pattern_for_its_defaults() {
    let inputs: Vec<ShapeInput> = vec![
        ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 24)),
        ShapeInput::Cone(cone_input(100.0, 200.0, 150.0)),
        ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 24)),
        ShapeInput::RectHopper(hopper_input(150.0, 200.0, 120.0, 300.0, 120.0, 100.0, 80.0)),
        ShapeInput::EccentricCone(EccentricConeInput { divisions: 24, ..ecc_input(150.0, 100.0, 200.0, 20.0, 15.0) }),
        ShapeInput::Screw(screw_input(100.0, 300.0, 250.0, 1000.0)),
        ShapeInput::Sscrew(sscrew_input(100.0, 300.0, 200.0, 1000.0)),
        ShapeInput::SlopedHopper(slope_input()),
        ShapeInput::PipeInsert(pipe_input(10.0, 30.0, 24)),
    ];
    assert_eq!(inputs.len(), SHAPES.len());
    for input in inputs {
        let p = input.compute().unwrap_or_else(|e| panic!("{}: {e}", input.shape().key()));
        p.check_finite().unwrap();
        assert!(!p.outline.is_empty(), "{}: outline", input.shape().key());
        assert!(!p.bend_lines.is_empty(), "{}: bend lines", input.shape().key());
        assert!(!p.labels.is_empty(), "{}: labels", input.shape().key());
        assert!(!p.summary_rows.is_empty(), "{}: summary rows", input.shape().key());
        assert!(p.bounds.width() > 0.0 && p.bounds.height() > 0.0, "{}: bounds", input.shape().key());
        assert!(p.labels.iter().all(|l| l.height > 0.0), "{}: label heights", input.shape().key());
    }
}

// ---------------------------------------------------------------------------------------------
// Command registration, JSON parameters and drawing insertion
// ---------------------------------------------------------------------------------------------

#[test]
fn sheetmetal_command_is_registered_with_menu_and_alias() {
    let spec = crate::find_command("sheetmetal").expect("sheetmetal command registered");
    assert_eq!(spec.label, "Sheet Metal Patterns...");
    assert_eq!(spec.menu, &["Util", "Sheet Metal Patterns..."]);
    assert!(spec.aliases.contains(&"sm"));
    assert_eq!(crate::cmd::resolve_alias("sm"), "sheetmetal");
    assert_eq!(crate::cmd::resolve_alias("SHEETMETAL"), "sheetmetal");
    assert!(spec.interactive.is_none(), "typed SHEETMETAL opens the dialog in the app");
}

#[test]
fn json_command_inserts_pattern_on_sheetmetal_layers() {
    let mut s = Session::new();
    let r = s.execute("sheetmetal", &json!({ "shape": "cone", "D1": 100, "D2": 200, "H": 150, "at": [100, 50] })).unwrap();
    assert_eq!(r["shape"], "cone");
    assert_eq!(r["title"], "원뿔 콘 (Cone)");
    let handles = r["handles"].as_array().unwrap();
    assert!(!handles.is_empty());
    assert_eq!(r["counts"]["outline"].as_u64(), Some(4), "outer arc, inner arc and two radial edges");
    assert_eq!(r["counts"]["bendLines"].as_u64(), Some(11), "12 divisions → 11 generator lines");
    assert_eq!(r["counts"]["labels"].as_u64(), Some(4));
    let summary = r["summary"].as_array().unwrap();
    assert!(summary.iter().any(|row| row["symbol"] == "R2" && (row["value"].as_f64().unwrap() - 316.2278).abs() < 1e-3));

    let d = s.doc().unwrap();
    for name in [LAYER_OUTLINE, LAYER_BEND, LAYER_TEXT] {
        assert!(d.layer(name).is_some(), "layer {name} created");
    }
    let bend = d.layer(LAYER_BEND).unwrap();
    assert_eq!(bend.color, Color::Index(4), "SM_BEND is cyan");
    assert_eq!(bend.linetype, "DASHED", "SM_BEND uses the standard dashed linetype");
    assert_eq!(d.layer(LAYER_TEXT).unwrap().color, Color::Index(2), "SM_TEXT is yellow");
    assert!(matches!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7)));
    assert!(d.linetype("DASHED").is_some(), "DASHED linetype loaded for the drawing");

    // Entities sit on the right layers, and the insertion point translated them by [100, 50].
    let mut outline = 0;
    let mut bend_lines = 0;
    let mut texts = 0;
    for h in handles {
        let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
        let e = d.entity(h).unwrap();
        match e.common.layer.as_str() {
            LAYER_OUTLINE => {
                assert!(matches!(e.kind, EntityKind::Arc(_) | EntityKind::LwPolyline(_)));
                outline += 1;
            }
            LAYER_TEXT => {
                assert!(matches!(e.kind, EntityKind::Text(_)));
                texts += 1;
            }
            LAYER_BEND => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                bend_lines += 1;
            }
            other => panic!("unexpected layer {other}"),
        }
    }
    assert_eq!((outline, bend_lines, texts), (4, 11, 4));
    // Bounds are translated by `at`.
    let bounds = r["bounds"].as_array().unwrap();
    let min_x = bounds[0].as_f64().unwrap();
    let max_x = bounds[2].as_f64().unwrap();
    // A full cone sector of radius 316.23 centred at (100, 50) spans less than 2·R2 in x.
    assert!(min_x < 100.0 + 316.23 && max_x > 100.0 + 100.0, "bounds translated by at: {bounds:?}");

    // The insertion is one undo step.
    let count_before = d.model.iter().count();
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.iter().count(), 0, "undo removed the inserted pattern ({count_before} objects)");
}

#[test]
fn json_command_accepts_every_shape_key() {
    let mut s = Session::new();
    let cases = [
        json!({ "shape": "elbow", "n": 3, "D": 200, "X": 300 }),
        json!({ "shape": "cone", "D1": 100, "D2": 200, "H": 150 }),
        json!({ "shape": "square_to_round", "H1": 300, "V1": 200, "H2": 150, "V2": 100, "d": 120, "H": 150 }),
        json!({ "shape": "rect_hopper", "H1": 300, "V1": 200, "H2": 120, "V2": 120, "X": 100, "Y": 80, "H": 150 }),
        json!({ "shape": "eccentric_cone", "D1": 100, "D2": 200, "H": 150, "x": 20, "y": 15 }),
        json!({ "shape": "screw", "id": 100, "od": 300, "p": 250, "L": 1000 }),
        json!({ "shape": "sscrew", "id": 100, "od": 300, "p": 200, "L": 1000 }),
        json!({ "shape": "sloped_hopper", "H1": 80, "V1": 50, "H2": 50, "V2": 25, "h1": 100, "h2": 50, "x": 10, "y": 5 }),
        json!({ "shape": "pipe_insert", "d": 10, "D": 30 }),
    ];
    for p in cases {
        let r = s.execute("sheetmetal", &p).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert_eq!(r["shape"], p["shape"]);
        assert!(r["handles"].as_array().is_some_and(|h| !h.is_empty()));
    }
    // Legacy short parameter names from the verified VBA reference also parse.
    let legacy = s
        .execute(
            "sheetmetal",
            &json!({ "shape": "square_to_round", "h": 150, "v1": 200, "V2": 100, "h1": 300, "h2": 150, "d": 120, "divisions": 12 }),
        )
        .unwrap();
    let row_a = legacy["summary"].as_array().unwrap().iter().find(|r| r["symbol"] == "A").unwrap();
    close(row_a["value"].as_f64().unwrap(), 174.9286, 1e-3, "legacy A");
}

#[test]
fn json_command_reports_validation_errors_and_inserts_nothing() {
    let mut s = Session::new();
    let e = s.execute("sheetmetal", &json!({ "shape": "cone", "D1": 300, "D2": 200, "H": 150 })).unwrap_err();
    let msg = e.to_string();
    assert!(msg.contains("D1") && msg.contains("D2"), "clear error: {msg}");
    let e = s.execute("sheetmetal", &json!({ "shape": "unknown_shape" })).unwrap_err();
    assert!(e.to_string().contains("unknown_shape"));
    let e = s.execute("sheetmetal", &json!({ "D1": 100, "D2": 200, "H": 150 })).unwrap_err();
    assert!(e.to_string().contains("shape"));
    assert_eq!(s.doc().unwrap().model.iter().count(), 0, "nothing was inserted");
    assert!(s.doc().unwrap().layer(LAYER_OUTLINE).is_none(), "no layers made on a failed call");
}

#[test]
fn pick_point_placement_previews_and_inserts_at_the_clicked_point() {
    let mut s = Session::new();
    s.start_sheetmetal_placement(&json!({ "shape": "pipe_insert", "d": 10, "D": 30, "divisions": 12 })).unwrap();
    assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("sheetmetal"));
    assert!(s.current_prompt().is_some(), "prompts for the insertion point");
    // Preview at the cursor returns the pattern's entities.
    let preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(!preview.is_empty());
    assert_eq!(s.doc().unwrap().model.iter().count(), 0);
    // Clicking inserts the pattern; the command finishes.
    s.input(Input::Point(Vec2::new(7.0, 8.0))).unwrap();
    assert!(s.running.is_none());
    assert!(!s.doc().unwrap().model.is_empty());
    let r = s.execute("sheetmetal", &json!({ "shape": "pipe_insert", "d": 10, "D": 30, "divisions": 12, "at": [7, 8] })).unwrap();
    let n = s.doc().unwrap().model.iter().count();
    assert_eq!(n, 2 * r["handles"].as_array().unwrap().len(), "same pattern inserted twice");

    // Cancelling places nothing.
    let mut s2 = Session::new();
    s2.start_sheetmetal_placement(&json!({ "shape": "elbow", "n": 3, "D": 200, "X": 300 })).unwrap();
    s2.cancel();
    assert!(s2.doc().unwrap().model.iter().count() == 0);
    // Invalid parameters fail before starting.
    assert!(s2.start_sheetmetal_placement(&json!({ "shape": "elbow", "n": 1, "D": 200, "X": 300 })).is_err());
    assert!(s2.running.is_none());
}
