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
    assert_eq!(r["counts"]["labels"].as_u64(), Some(1), "cone title label (dimension labels are separate)");
    assert_eq!(r["includeDims"], true, "dimensions are included by default");
    assert!(r["counts"]["dimLines"].as_u64().unwrap() > 0, "dimension lines generated");
    assert!(r["counts"]["dimLabels"].as_u64().unwrap() > 0, "dimension labels generated");
    assert_eq!(r["counts"]["ordinateLabels"].as_u64(), Some(0), "cone uses station numbers, not dense ordinates");
    assert_eq!(r["counts"]["tables"].as_u64(), Some(1), "cone coordinate table");
    assert!(r["counts"]["tableRows"].as_u64().unwrap() > 1);
    let summary = r["summary"].as_array().unwrap();
    assert!(summary.iter().any(|row| row["symbol"] == "R2" && (row["value"].as_f64().unwrap() - 316.2278).abs() < 1e-3));

    let d = s.doc().unwrap();
    for name in [LAYER_OUTLINE, LAYER_BEND, LAYER_TEXT, LAYER_DIM] {
        assert!(d.layer(name).is_some(), "layer {name} created");
    }
    let bend = d.layer(LAYER_BEND).unwrap();
    assert_eq!(bend.color, Color::Index(4), "SM_BEND is cyan");
    assert_eq!(bend.linetype, "DASHED", "SM_BEND uses the standard dashed linetype");
    assert_eq!(d.layer(LAYER_TEXT).unwrap().color, Color::Index(2), "SM_TEXT is yellow");
    assert_eq!(d.layer(LAYER_DIM).unwrap().color, Color::Index(3), "SM_DIM is green");
    assert_eq!(d.layer(LAYER_DIM).unwrap().linetype, "Continuous", "SM_DIM is continuous");
    assert!(matches!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7)));
    assert!(d.linetype("DASHED").is_some(), "DASHED linetype loaded for the drawing");

    // Entities sit on the right layers, and the insertion point translated them by [100, 50].
    let (outline, bend_lines, texts, dim_lines) = count_sheetmetal_layers(d, handles);
    assert_eq!((outline, bend_lines), (4, 11));
    assert!(
        texts as u64
            > r["counts"]["labels"].as_u64().unwrap() + r["counts"]["dimLabels"].as_u64().unwrap() + r["counts"]["ordinateLabels"].as_u64().unwrap(),
        "table cells are on SM_TEXT too"
    );
    assert!(dim_lines as u64 >= r["counts"]["dimLines"].as_u64().unwrap(), "table rules are on SM_DIM too");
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

/// Count the inserted handles per Sheet Metal layer, checking each entity kind.
fn count_sheetmetal_layers(doc: &cadcraft_doc::Drawing, handles: &[serde_json::Value]) -> (usize, usize, usize, usize) {
    let (mut outline, mut bend, mut text, mut dim) = (0usize, 0usize, 0usize, 0usize);
    for h in handles {
        let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
        let e = doc.entity(h).unwrap();
        match e.common.layer.as_str() {
            LAYER_OUTLINE => {
                assert!(matches!(e.kind, EntityKind::Arc(_) | EntityKind::LwPolyline(_)));
                outline += 1;
            }
            LAYER_TEXT => {
                assert!(matches!(e.kind, EntityKind::Text(_)));
                text += 1;
            }
            LAYER_BEND => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                bend += 1;
            }
            LAYER_DIM => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                dim += 1;
            }
            other => panic!("unexpected layer {other}"),
        }
    }
    (outline, bend, text, dim)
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

// ---------------------------------------------------------------------------------------------
// Outline geometry audit — no self-intersecting closed polylines in any of the nine shapes
// ---------------------------------------------------------------------------------------------

fn orient(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn on_segment(a: Vec2, b: Vec2, p: Vec2) -> bool {
    let eps = 1e-7;
    p.x >= a.x.min(b.x) - eps && p.x <= a.x.max(b.x) + eps && p.y >= a.y.min(b.y) - eps && p.y <= a.y.max(b.y) + eps
}

/// Whether two segments cross or touch (used for non-adjacent polygon edges).
fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let eps = 1e-7;
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    let proper = ((o1 > eps && o2 < -eps) || (o1 < -eps && o2 > eps)) && ((o3 > eps && o4 < -eps) || (o3 < -eps && o4 > eps));
    proper
        || (o1.abs() <= eps && on_segment(a, b, c))
        || (o2.abs() <= eps && on_segment(a, b, d))
        || (o3.abs() <= eps && on_segment(c, d, a))
        || (o4.abs() <= eps && on_segment(c, d, b))
}

/// Assert a closed polygon is simple: no zero-length edge and no two non-adjacent edges that
/// cross or touch.
fn check_simple_polygon(points: &[Vec2], name: &str) {
    let n = points.len();
    assert!(n >= 3, "{name}: a closed outline needs at least 3 points (has {n})");
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        assert!((b - a).len() > 1e-7, "{name}: zero-length edge at vertex {i} ({a:?})");
    }
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue; // the closing edge is adjacent to the first edge
            }
            let c = points[j];
            let d = points[(j + 1) % n];
            assert!(!segments_intersect(a, b, c, d), "{name}: edges {i} ({a:?}→{b:?}) and {j} ({c:?}→{d:?}) intersect");
        }
    }
}

/// Reference and boundary cases across all nine shapes, including every division count.
fn audit_inputs() -> Vec<(String, ShapeInput)> {
    vec![
        ("elbow n3 div12".into(), ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 12))),
        ("elbow n3 div24".into(), ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 24))),
        ("elbow n3 div36".into(), ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 36))),
        ("elbow n4 div24".into(), ShapeInput::Elbow(elbow_input(4, 500.0, 300.0, 24))),
        ("elbow n2 div12".into(), ShapeInput::Elbow(elbow_input(2, 100.0, 100.0, 12))),
        ("elbow n5 div36".into(), ShapeInput::Elbow(elbow_input(5, 400.0, 250.0, 36))),
        ("cone d100/200".into(), ShapeInput::Cone(cone_input(100.0, 200.0, 150.0))),
        ("cone d50/300".into(), ShapeInput::Cone(cone_input(50.0, 300.0, 200.0))),
        ("cone d100/150".into(), ShapeInput::Cone(cone_input(100.0, 150.0, 400.0))),
        ("cone full".into(), ShapeInput::Cone(ConeInput { d1: 0.0, d2: 200.0, h: 150.0, t: 0.0, divisions: 12, neutral: true })),
        ("sq sym div12".into(), ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 12))),
        ("sq ecc div12".into(), ShapeInput::SquareToRound(sq_input(150.0, 200.0, 120.0, 300.0, 110.0, 120.0, 12))),
        ("sq sym div24".into(), ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 24))),
        ("sq sym div36".into(), ShapeInput::SquareToRound(sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 36))),
        ("hopper ecc".into(), ShapeInput::RectHopper(hopper_input(150.0, 200.0, 120.0, 300.0, 120.0, 100.0, 80.0))),
        ("hopper sym".into(), ShapeInput::RectHopper(hopper_input(150.0, 200.0, 100.0, 300.0, 150.0, 100.0, 80.0))),
        ("eccone div12".into(), ShapeInput::EccentricCone(ecc_input(150.0, 100.0, 200.0, 20.0, 15.0))),
        ("eccone div24".into(), ShapeInput::EccentricCone(EccentricConeInput { divisions: 24, ..ecc_input(150.0, 100.0, 200.0, 20.0, 15.0) })),
        ("screw 300/250".into(), ShapeInput::Screw(screw_input(100.0, 300.0, 250.0, 1000.0))),
        ("screw 200/140".into(), ShapeInput::Screw(screw_input(76.3, 200.0, 140.0, 1000.0))),
        ("sscrew div12".into(), ShapeInput::Sscrew(sscrew_input(100.0, 300.0, 200.0, 1000.0))),
        ("sscrew div24".into(), ShapeInput::Sscrew(SscrewInput { divisions: 24, ..sscrew_input(100.0, 300.0, 200.0, 1000.0) })),
        ("sloped base".into(), ShapeInput::SlopedHopper(slope_input())),
        ("sloped big".into(), ShapeInput::SlopedHopper(slope_input_big())),
        ("pipe div12".into(), ShapeInput::PipeInsert(pipe_input(10.0, 30.0, 12))),
        ("pipe div24".into(), ShapeInput::PipeInsert(pipe_input(10.0, 30.0, 24))),
        ("pipe div36".into(), ShapeInput::PipeInsert(pipe_input(10.0, 30.0, 36))),
        ("pipe 76.3/200".into(), ShapeInput::PipeInsert(pipe_input(76.3, 200.0, 12))),
    ]
}

#[test]
fn all_nine_shapes_have_simple_non_self_intersecting_closed_outlines() {
    let mut closed_per_shape = [0usize; 9];
    for (name, input) in audit_inputs() {
        let pat = input.compute().unwrap_or_else(|e| panic!("{name}: {e}"));
        let slot = SHAPES.iter().position(|s| *s == input.shape()).unwrap_or(0);
        for (oi, o) in pat.outline.iter().enumerate() {
            if let OutlinePrim::Polyline { points, closed } = o {
                for (k, w) in points.windows(2).enumerate() {
                    assert!((w[1] - w[0]).len() > 1e-7, "{name}: outline {oi} zero-length segment {k} at {:?}", w[0]);
                }
                if *closed {
                    closed_per_shape[slot] += 1;
                    assert!((points[0] - points[points.len() - 1]).len() > 1e-7, "{name}: outline {oi} repeats its first point at the end");
                    check_simple_polygon(points, &format!("{name} outline {oi}"));
                }
            }
        }
    }
    // Every shape whose outline is made of closed polylines was actually checked:
    // elbow, square_to_round, rect_hopper, eccentric_cone, sscrew, sloped_hopper, pipe_insert.
    for shape in [Shape::Elbow, Shape::SquareToRound, Shape::RectHopper, Shape::EccentricCone, Shape::Sscrew, Shape::SlopedHopper, Shape::PipeInsert]
    {
        let slot = SHAPES.iter().position(|s| *s == shape).unwrap();
        assert!(closed_per_shape[slot] > 0, "{}: no closed outline was audited", shape.key());
    }
}

#[test]
fn elbow_end_gore_outline_walks_the_top_edge_back_without_a_bow_tie() {
    let p = elbow_input(3, 300.0, 200.0, 12).compute().unwrap();
    let Some(OutlinePrim::Polyline { points, closed }) = p.outline.first() else {
        panic!("end gore polyline");
    };
    assert!(*closed);
    assert_eq!(points.len(), 2 + 13, "two baseline points and 13 top stations");
    let l = row(&p, "L");
    let step = row(&p, "step");
    assert!((points[0] - Vec2::new(0.0, 0.0)).len() < 1e-9);
    assert!((points[1] - Vec2::new(l, 0.0)).len() < 1e-9);
    // The top edge starts at the right end (station div) and walks left to station 0.
    assert!((points[2].x - l).abs() < 1e-9);
    assert!((points[2].y - row(&p, "aa")).abs() < 1e-6, "station div height is the inner height");
    assert!(points[2 + 6].x > 0.0, "peak is near the middle");
    assert!((points[2 + 6].y - row(&p, "gg")).abs() < 1e-6, "station div/2 height is the outer peak");
    assert!(points[points.len() - 1].x.abs() < 1e-9);
    assert!((points[points.len() - 1].y - row(&p, "aa")).abs() < 1e-6);
    for (k, w) in points[2..].windows(2).enumerate() {
        assert!(w[0].x > w[1].x, "top edge must run right-to-left (found a reversal at station {k})");
        assert!((points[2 + k].x - (l - k as f64 * step)).abs() < 1e-6, "station {k} x position");
    }
}

#[test]
fn elbow_old_bow_tie_diagonals_are_gone() {
    // The bug connected (L, 0) to (0, h0) and (L, h_div) to (0, 0); neither edge may exist now.
    let p = elbow_input(3, 300.0, 200.0, 12).compute().unwrap();
    let OutlinePrim::Polyline { points, .. } = &p.outline[0] else { panic!("end gore") };
    let l = row(&p, "L");
    let h0 = row(&p, "aa");
    let has_edge = |a: Vec2, b: Vec2| {
        points.windows(2).any(|w| (w[0] - a).len() < 1e-7 && (w[1] - b).len() < 1e-7)
            || points.windows(2).any(|w| (w[0] - b).len() < 1e-7 && (w[1] - a).len() < 1e-7)
            || ((points[points.len() - 1] - a).len() < 1e-7 && (points[0] - b).len() < 1e-7)
    };
    assert!(!has_edge(Vec2::new(l, 0.0), Vec2::new(0.0, h0)), "bow-tie diagonal (L,0)→(0,h0) must be gone");
    assert!(!has_edge(Vec2::new(l, h0), Vec2::new(0.0, 0.0)), "bow-tie diagonal (L,h)→(0,0) must be gone");
}

// ---------------------------------------------------------------------------------------------
// Automatic mark-out dimensions and coordinate table
// ---------------------------------------------------------------------------------------------

#[test]
fn every_shape_gets_markout_dimensions_and_a_coordinate_table() {
    for (name, input) in audit_inputs() {
        let p = input.compute().unwrap_or_else(|e| panic!("{name}: {e}"));
        p.check_finite().unwrap();
        assert!(!p.dim_lines.is_empty(), "{name}: dimension lines");
        assert!(!p.dim_labels.is_empty(), "{name}: dimension labels");
        if matches!(input.shape(), Shape::Elbow | Shape::PipeInsert) {
            assert!(!p.ordinate_labels.is_empty(), "{name}: per-station ordinate labels");
        }
        assert!(!p.tables.is_empty(), "{name}: coordinate table");
        for t in &p.tables {
            assert!(t.rows.len() >= 2, "{name}: table header and rows");
            assert!(!t.lines.is_empty() && !t.labels.is_empty(), "{name}: table grid and cells");
            assert!(t.bounds.width() > 0.0 && t.bounds.height() > 0.0, "{name}: table bounds");
            assert!(t.labels.iter().all(|l| l.height > 0.0 && l.at.is_finite()));
            assert_eq!(t.col_widths.len(), t.rows.iter().map(Vec::len).max().unwrap_or(0), "{name}: column widths");
        }
        // Full bounds contain the preview bounds, and the tables extend the full bounds.
        assert!(p.bounds.min.x <= p.preview_bounds.min.x + 1e-9 && p.bounds.min.y <= p.preview_bounds.min.y + 1e-9, "{name}: min bounds");
        assert!(p.bounds.max.y >= p.preview_bounds.max.y - 1e-9, "{name}: max y bounds");
        assert!(p.bounds.max.x > p.preview_bounds.max.x + 1.0, "{name}: the table sits right of the pattern");
        assert!(p.dim_labels.iter().all(|l| l.height > 0.0 && l.at.is_finite()), "{name}: dim label heights");
        assert!(p.ordinate_labels.iter().all(|l| l.height > 0.0 && l.at.is_finite()), "{name}: ordinate heights");
    }
}

#[test]
fn elbow_dims_show_overall_pitch_stations_and_ordinate_table() {
    let p = elbow_input(3, 300.0, 200.0, 24).compute().unwrap();
    let labels: Vec<&str> = p.dim_labels.iter().map(|l| l.text.as_str()).collect();
    for wanted in ["L=628.3185", "s=26.1799", "hmax=165.6854", "hmin=82.8427", "midHmax=331.3708"] {
        assert!(labels.contains(&wanted), "missing dim label {wanted}: {labels:?}");
    }
    // Station numbers 0..=24 appear for the end gore and again for the middle gore.
    assert!(labels.iter().filter(|t| **t == "0").count() >= 2, "station 0 on both pieces");
    assert!(labels.iter().filter(|t| **t == "24").count() >= 2, "station 24 on both pieces");
    // One ordinate height per end-gore station and two (lower, upper) per middle-gore station.
    assert_eq!(p.ordinate_labels.len(), (24 + 1) + 2 * (24 + 1));
    assert!(p.ordinate_labels.iter().all(|l| (l.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9));
    // Table: header + 25 rows; i, x, end h, middle lower, middle upper.
    assert_eq!(p.tables.len(), 1);
    let t = &p.tables[0];
    assert_eq!(t.rows.len(), 26);
    assert_eq!(t.rows[0].len(), 5);
    assert_eq!(t.rows[1][0], "0");
    assert_eq!(t.rows[2][1], "26.1799");
    assert_eq!(t.rows[25][0], "24");
    assert_eq!(t.rows[25][2], format_number(row(&p, "hmin")));
    assert_eq!(t.rows[13][4], format_number(row(&p, "midHmax")), "middle upper peak at station 12");
    // The two title lines above the end gore no longer overlap.
    let t0 = p.labels.iter().find(|l| l.text.contains("끝편 2개")).unwrap();
    let t1 = p.labels.iter().find(|l| l.text.contains("deg=")).unwrap();
    assert!((t1.at.y - t0.at.y).abs() >= t0.height.max(t1.height), "title lines overlap: {t0:?} vs {t1:?}");
    // n = 2 has no middle gore: 3-column table and one set of ordinates.
    let p2 = elbow_input(2, 100.0, 100.0, 12).compute().unwrap();
    assert_eq!(p2.ordinate_labels.len(), 13);
    assert!(p2.tables[0].rows.iter().all(|r| r.len() == 3));
    assert_eq!(p2.dim_labels.iter().filter(|l| l.text.starts_with("L=")).count(), 1);
}

#[test]
fn cone_and_screw_have_radius_angle_and_arc_tables() {
    // Cone: R1, R2, angle, arc lengths and cumulative arc table.
    let cone = cone_input(100.0, 200.0, 150.0).compute().unwrap();
    let cl: Vec<&str> = cone.dim_labels.iter().map(|l| l.text.as_str()).collect();
    assert!(cl.iter().any(|t| t.starts_with("R1=")), "{cl:?}");
    assert!(cl.iter().any(|t| t.starts_with("R2=")));
    assert!(cl.iter().any(|t| t.starts_with("deg=")));
    assert!(cl.iter().any(|t| t.starts_with("외호=")));
    assert!(cl.iter().any(|t| t.starts_with("내호=")));
    assert_eq!(cone.tables[0].rows.len(), 14, "header + stations 0..=12");
    assert_eq!(cone.tables[0].rows[13][1], format_number(std::f64::consts::PI * 200.0));
    assert_eq!(cone.tables[0].rows[13][2], format_number(std::f64::consts::PI * 100.0));

    // Screw: r, R, angle and the 12-division arc table.
    let screw = screw_input(100.0, 300.0, 250.0, 1000.0).compute().unwrap();
    let sl: Vec<&str> = screw.dim_labels.iter().map(|l| l.text.as_str()).collect();
    assert!(sl.iter().any(|t| t.starts_with("r=")), "{sl:?}");
    assert!(sl.iter().any(|t| t.starts_with("R=")));
    assert!(sl.iter().any(|t| t.starts_with("deg=")));
    assert_eq!(screw.tables[0].rows.len(), 14, "header + 13 division stations");
    assert!(screw.tables[0].rows[13][3].parse::<f64>().is_ok());
}

#[test]
fn square_to_round_and_hoppers_have_sizes_and_face_tables() {
    // Square-to-round: overall width/height labels of both halves and two fan tables.
    let sq = sq_input(150.0, 200.0, 100.0, 300.0, 150.0, 120.0, 12).compute().unwrap();
    assert!(sq.dim_labels.iter().any(|l| l.text.starts_with("폭=")));
    assert!(sq.dim_labels.iter().any(|l| l.text.starts_with("높이=")));
    assert_eq!(sq.tables.len(), 2, "back and front fan tables");
    for t in &sq.tables {
        assert_eq!(t.rows.len(), 1 + 7, "header + stations 0..=6");
    }

    // Rectangular / sloped hopper: width, height and the four-face length table.
    for (name, h) in [
        ("rect_hopper", ShapeInput::RectHopper(hopper_input(150.0, 200.0, 120.0, 300.0, 120.0, 100.0, 80.0))),
        ("sloped_hopper", ShapeInput::SlopedHopper(slope_input())),
    ] {
        let hp = h.compute().unwrap();
        assert!(hp.dim_labels.iter().any(|l| l.text.starts_with("폭=")), "{name}: width dim");
        assert!(hp.dim_labels.iter().any(|l| l.text.starts_with("높이=")), "{name}: height dim");
        let t = &hp.tables[0];
        assert_eq!(t.rows.len(), 5, "{name}: header + 4 faces");
        assert_eq!(t.rows[0].len(), 6, "{name}: 6 columns");
        assert_eq!(t.rows[1][0], "1");
    }
}

#[test]
fn eccentric_sscrew_and_pipe_have_coordinate_tables() {
    // Eccentric cone: width/height labels and the B/T coordinate table.
    let ecc = ecc_input(150.0, 100.0, 200.0, 20.0, 15.0).compute().unwrap();
    assert!(ecc.dim_labels.iter().any(|l| l.text.starts_with("폭=")));
    assert!(ecc.dim_labels.iter().any(|l| l.text.starts_with("높이=")));
    let et = &ecc.tables[0];
    assert_eq!(et.rows.len(), 14, "header + stations 0..=12");
    assert_eq!(et.rows[0].len(), 6);
    assert_eq!(et.rows[1][0], "0");
    assert_eq!(et.rows[13][1], "360");

    // Staggered screw: width/height labels and the O/I coordinate table.
    let ss = sscrew_input(100.0, 300.0, 200.0, 1000.0).compute().unwrap();
    assert!(ss.dim_labels.iter().any(|l| l.text.starts_with("폭=")));
    assert!(ss.dim_labels.iter().any(|l| l.text.starts_with("높이=")));
    assert_eq!(ss.tables[0].rows.len(), 14);
    assert_eq!(ss.tables[0].rows[0].len(), 5);

    // Pipe insert: branch pitch/width/height dims, hole 2s/2r and the combined table.
    let pi = pipe_input(10.0, 30.0, 12).compute().unwrap();
    let pl: Vec<&str> = pi.dim_labels.iter().map(|l| l.text.as_str()).collect();
    assert!(pl.iter().any(|t| t.starts_with("e=")), "{pl:?}");
    assert!(pl.iter().any(|t| t.starts_with("πd=")));
    assert!(pl.iter().any(|t| t.starts_with("높이=")));
    assert!(pl.iter().any(|t| t.starts_with("2s=")));
    assert!(pl.iter().any(|t| t.starts_with("2r=")));
    assert_eq!(pi.tables[0].rows.len(), 14, "header + stations 0..=12");
    assert_eq!(pi.tables[0].rows[0].len(), 6);
    // The hole outline no longer repeats its first point as a zero-length closing edge.
    let OutlinePrim::Polyline { points: hole_pts, closed } = &pi.outline[1] else { panic!("hole outline") };
    assert!(*closed);
    assert_eq!(hole_pts.len(), 12);
}

#[test]
fn include_dims_false_omits_dimensions_and_the_sm_dim_layer() {
    let mut s = Session::new();
    let r = s.execute("sheetmetal", &json!({ "shape": "elbow", "n": 3, "D": 200, "X": 300, "divisions": 12, "include_dims": false })).unwrap();
    assert_eq!(r["includeDims"], false);
    assert_eq!(r["counts"]["dimLines"].as_u64(), Some(0));
    assert_eq!(r["counts"]["dimLabels"].as_u64(), Some(0));
    assert_eq!(r["counts"]["ordinateLabels"].as_u64(), Some(0));
    assert_eq!(r["counts"]["tables"].as_u64(), Some(0));
    assert_eq!(r["counts"]["tableRows"].as_u64(), Some(0));
    assert_eq!(r["counts"]["labels"].as_u64(), Some(3), "title labels are kept");
    let d = s.doc().unwrap();
    assert!(d.layer(LAYER_DIM).is_none(), "no SM_DIM layer when dimensions are off");
    assert!(d.layer(LAYER_OUTLINE).is_some());
    for h in r["handles"].as_array().unwrap() {
        let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
        assert_ne!(d.entity(h).unwrap().common.layer.as_str(), LAYER_DIM);
    }
    // compute_opts(false) equals the stripped pattern; bounds shrink to geometry + labels.
    let pat = ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 12)).compute_opts(false).unwrap();
    assert!(pat.dim_lines.is_empty() && pat.dim_labels.is_empty() && pat.ordinate_labels.is_empty() && pat.tables.is_empty());
    assert_eq!(pat.bounds, pat.preview_bounds);
    assert_eq!(pat.labels.len(), 3);
    let full = ShapeInput::Elbow(elbow_input(3, 300.0, 200.0, 12)).compute_opts(true).unwrap();
    assert!(full.bounds.max.x > pat.bounds.max.x + 10.0, "full pattern extends to its table");
    // An explicit true restores the dimensions.
    let r2 = s.execute("sheetmetal", &json!({ "shape": "cone", "D1": 100, "D2": 200, "H": 150, "include_dims": true })).unwrap();
    assert_eq!(r2["includeDims"], true);
    assert!(s.doc().unwrap().layer(LAYER_DIM).is_some());
}
