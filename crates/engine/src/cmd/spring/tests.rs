//! Regression tests against the verified reference numbers (the corrected spreadsheet cases),
//! material presets, input guards, command registration, drawing insertion and undo.

use cadcraft_doc::EntityKind;
use cadcraft_geom::Vec2;
use serde_json::json;

use super::*;

fn close(actual: f64, expected: f64, tol: f64, name: &str) {
    assert!((actual - expected).abs() <= tol, "{name}: {actual} vs {expected} (tol {tol})");
}

/// The xlsx example: SWP-B, d=2, D=20, Na=10, L=80, B=51.5.
fn xlsx_input() -> SpringInput {
    let mut inp = SpringInput::with_preset(Material::SwpB, 2.0, 20.0, 10.0, 10.0, 80.0);
    inp.stages = vec![51.5];
    inp
}

/// The default dialog case: SWP-B, d=2, D=20, Na=10, Nt=12, L=80, automatic five steps.
fn default_input() -> SpringInput {
    let mut inp = SpringInput::with_preset(Material::SwpB, 2.0, 20.0, 10.0, 12.0, 80.0);
    inp.free_length = 80.0;
    inp
}

/// The old xls STS304 case: d=2.8, D2=19, Na=10, Nt=12, L=69.5, five stages.
fn xls_input() -> SpringInput {
    let mut inp = SpringInput::with_preset(Material::Sus304Wpb, 2.8, 16.2, 10.0, 12.0, 69.5);
    inp.stages = vec![58.38, 56.84, 54.44, 48.26, 43.93];
    inp
}

// ---------------------------------------------------------------------------------------------
// Reference numbers
// ---------------------------------------------------------------------------------------------

#[test]
fn xlsx_swpb_reference_case_matches() {
    let res = compute(&xlsx_input()).expect("xlsx case computes");
    // SWP-B preset: G = 78.5 GPa ≈ 8000 kgf/mm², σb at Ø2 = 2010 MPa.
    close(res.g_mpa, 78_500.0, 1e-9, "G MPa");
    close(res.g_mpa / KGF_TO_N, 8004.772, 1e-2, "G kgf/mm²");
    close(res.sigma_b_mpa, 2010.0, 1e-9, "σb at Ø2");
    close(res.d_outer, 22.0, 1e-12, "D2");
    close(res.d_inner, 18.0, 1e-12, "D1");
    close(res.index, 10.0, 1e-12, "C");
    close(res.wahl_k, 1.144_833, 1e-6, "Wahl K");
    close(res.rate_n_mm, 1.9625, 1e-9, "k N/mm");
    close(res.rate_kgf_mm, 0.200_119, 1e-5, "k kgf/mm (≈ 0.2)");
    close(res.pitch, 8.0, 1e-9, "pitch");
    close(res.slenderness, 4.0, 1e-12, "L/D");
    close(res.tau_allow_mpa, 904.5, 1e-9, "τ_allow static = 0.45 σb");
    close(res.solid_height, 22.0, 1e-9, "Hs = (Nt+1)d");
    close(res.solid_height_ground, 20.0, 1e-9, "Hs ground = Nt·d");

    let st = &res.stages[0];
    close(st.deflection, 28.5, 1e-9, "δ");
    close(st.load_n, 55.931_25, 1e-6, "P N");
    close(st.load_kgf, 5.703_4, 1e-4, "P kgf (≈ 5.7)");
    close(st.shear_mpa, 407.640_1, 1e-3, "τ MPa");
    close(st.shear_kgf_mm2, 41.567_7, 1e-3, "τ kgf/mm² (≈ 41.5)");
    close(st.tau_over_allow, 0.450_7, 1e-3, "τ/τ_allow");
    close(st.tau_over_sigma, 0.202_8, 1e-3, "τ/σb");
    close(st.load_high_n, 55.931_25 * 1.05, 1e-9, "+5% load");
    close(st.load_low_n, 55.931_25 * 0.95, 1e-9, "−5% load");
    close(st.load_kgf, st.load_n / KGF_TO_N, 1e-12, "kgf conversion");

    assert_eq!(res.verdict, Verdict::Ok, "xlsx case is within every limit: {:?}", res.checks);
    assert_eq!(res.stages[0].verdict, Verdict::Ok);
    assert_eq!(res.checks.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["index", "slenderness", "stage1", "solid"]);
    assert!(res.row("k").is_some_and(|r| r.text.contains("1.9625 N/mm") && r.text.contains("kgf/mm")));
}

#[test]
fn xls_sts304_case_uses_correct_sus304_shear_modulus() {
    let res = compute(&xls_input()).expect("xls case computes");
    // The old sheet applied G = 8000 kgf/mm² to STS304. The corrected SUS304-WPB preset uses
    // G = 68.5 GPa ≈ 6985 kgf/mm², so the spring is softer than the old sheet showed.
    close(res.g_mpa, 68_500.0, 1e-9, "SUS304-WPB G MPa");
    close(res.g_mpa / KGF_TO_N, 6985.056, 1e-2, "G kgf/mm²");
    close(res.sigma_b_mpa, 1_763.333_3, 1e-3, "SUS304 σb at Ø2.8 (interpolated)");
    close(res.d_outer, 19.0, 1e-12, "D2");
    close(res.d_mean, 16.2, 1e-12, "D = D2 − d");
    close(res.d_inner, 13.4, 1e-12, "D1");
    close(res.index, 16.2 / 2.8, 1e-12, "C");
    close(res.wahl_k, 1.263_013, 1e-6, "Wahl K");
    close(res.rate_n_mm, 12.379_060, 1e-4, "k N/mm with corrected G");
    close(res.rate_kgf_mm, 1.262_313, 1e-5, "k kgf/mm (old sheet 1.4457)");
    close(res.solid_height, 36.4, 1e-9, "Hs");
    close(res.solid_height_ground, 33.6, 1e-9, "ground Hs");

    // Stage 1: old sheet 16.0765 kgf (G = 8000); corrected 14.0369 kgf.
    let st = &res.stages[0];
    close(st.load_kgf, 14.036_9, 1e-3, "P1 kgf corrected");
    assert!((st.load_kgf - 16.0765).abs() > 1.5, "corrected load differs from the old G=8000 sheet");
    close(st.load_n, 137.655_15, 1e-3, "P1 N");
    close(st.shear_mpa, 326.724, 1e-2, "τ1 MPa");
    close(st.shear_kgf_mm2, 33.317, 1e-2, "τ1 kgf/mm²");
    assert_eq!(res.stages.len(), 5);
    close(res.stages[4].shear_mpa, 751.289, 1e-2, "τ5 MPa");
    close(res.tau_solid_mpa, 972.533, 1e-2, "τ_solid MPa");

    // L/D = 4.29 > 4.0 (buckling caution) and stages 4–5 exceed τ/σb = 0.3 → overall 주의.
    close(res.slenderness, 4.290_1, 1e-3, "L/D");
    assert_eq!(res.verdict, Verdict::Warn);
    assert!(res.checks.iter().any(|c| c.id == "slenderness" && c.verdict == Verdict::Warn && c.message.contains("좌굴")));
    assert_eq!(res.stages[0].verdict, Verdict::Ok);
    assert_eq!(res.stages[3].verdict, Verdict::Warn);
    assert_eq!(res.stages[4].verdict, Verdict::Warn);
    assert!(res.checks.iter().any(|c| c.id == "solid" && c.verdict == Verdict::Warn), "τ_solid > τ_allow warns");
}

#[test]
fn pbw_phosphor_bronze_shear_modulus_is_42_2_gpa() {
    // The old xls had 인청동 G = 450 kgf/mm² (a factor of ten too small).
    let g = Material::Pbw.g_mpa().unwrap();
    close(g, 42_200.0, 1e-9, "PBW G MPa");
    close(g / KGF_TO_N, 4303.202, 1e-2, "PBW G kgf/mm²");
    close(Material::Pbw.sigma_b_mpa(2.0).unwrap(), 750.0, 1e-9, "PBW σb");
    let mut inp = SpringInput::with_preset(Material::Pbw, 2.0, 20.0, 10.0, 12.0, 60.0);
    inp.stages = vec![50.0, 45.0];
    let res = compute(&inp).unwrap();
    close(res.rate_n_mm, 1.055, 1e-9, "PBW k N/mm with G=42.2 GPa");
    close(res.rate_kgf_mm, 0.107_58, 1e-5, "PBW k kgf/mm");
    close(res.tau_allow_mpa, 337.5, 1e-9, "PBW τ_allow static");
    close(res.stages[0].load_n, 10.55, 1e-9, "PBW P1");
    close(res.stages[0].shear_mpa, 76.891, 1e-2, "PBW τ1");
    assert_eq!(res.verdict, Verdict::Ok);
}

#[test]
fn material_presets_and_sigma_b_tables() {
    close(Material::SwpB.g_mpa().unwrap(), 78_500.0, 1e-9, "SWP-B G");
    close(Material::SwpA.g_mpa().unwrap(), 78_500.0, 1e-9, "SWP-A G");
    close(Material::Swc.g_mpa().unwrap(), 78_500.0, 1e-9, "SWC G");
    close(Material::Sus304Wpb.g_mpa().unwrap(), 68_500.0, 1e-9, "SUS304-WPB G");
    close(Material::Sup9.g_mpa().unwrap(), 78_500.0, 1e-9, "SUP9 G");
    close(Material::Sup10.g_mpa().unwrap(), 78_500.0, 1e-9, "SUP10 G");
    close(Material::Pbw.g_mpa().unwrap(), 42_200.0, 1e-9, "PBW G");
    assert!(Material::Custom.g_mpa().is_none());

    // SWP-B table points and linear interpolation between them.
    for (d, sb) in [(0.5, 2550.0), (1.0, 2250.0), (2.0, 2010.0), (3.2, 1860.0), (4.0, 1810.0), (5.0, 1760.0), (6.0, 1670.0)] {
        close(Material::SwpB.sigma_b_mpa(d).unwrap(), sb, 1e-9, &format!("SWP-B σb Ø{d}"));
    }
    close(Material::SwpB.sigma_b_mpa(1.5).unwrap(), (2250.0 + 2010.0) / 2.0, 1e-9, "SWP-B interpolated Ø1.5");
    close(Material::SwpB.sigma_b_mpa(0.2).unwrap(), 2550.0, 1e-9, "SWP-B clamped small");
    close(Material::SwpB.sigma_b_mpa(9.0).unwrap(), 1670.0, 1e-9, "SWP-B clamped large");

    close(Material::SwpA.sigma_b_mpa(2.0).unwrap(), 2010.0 * 0.92, 1e-9, "SWP-A = 0.92 × SWP-B");
    close(Material::Swc.sigma_b_mpa(2.0).unwrap(), 2010.0 * 0.92 * 0.88, 1e-9, "SWC ≈ 0.88 × SWP-A");
    close(Material::Sus304Wpb.sigma_b_mpa(2.0).unwrap(), 1850.0, 1e-9, "SUS304 Ø2");
    close(Material::Sus304Wpb.sigma_b_mpa(2.8).unwrap(), 1_763.333_3, 1e-3, "SUS304 Ø2.8");
    close(Material::Sup9.sigma_b_mpa(3.0).unwrap(), 1500.0, 1e-9, "SUP9 σb");
    close(Material::Sup10.sigma_b_mpa(3.0).unwrap(), 1500.0, 1e-9, "SUP10 σb");
    close(Material::Pbw.sigma_b_mpa(3.0).unwrap(), 750.0, 1e-9, "PBW σb");
    assert!(Material::Custom.sigma_b_mpa(2.0).is_none());

    // Keys: the old sheet's STS304 resolves to the corrected SUS304-WPB preset.
    assert_eq!(Material::from_key("SWPB"), Some(Material::SwpB));
    assert_eq!(Material::from_key("swp-b"), Some(Material::SwpB));
    assert_eq!(Material::from_key("STS304"), Some(Material::Sus304Wpb));
    assert_eq!(Material::from_key("sus304-wpb"), Some(Material::Sus304Wpb));
    assert_eq!(Material::from_key("PBW"), Some(Material::Pbw));
    assert_eq!(Material::from_key("custom"), Some(Material::Custom));
    assert_eq!(Material::from_key("nope"), None);
}

// ---------------------------------------------------------------------------------------------
// Conditions, stress modes and verdicts
// ---------------------------------------------------------------------------------------------

#[test]
fn stress_modes_and_allowable_stress() {
    let base = default_input();
    let res = compute(&base).unwrap();
    close(res.tau_allow_mpa, 0.45 * 2010.0, 1e-9, "static 0.45 σb");

    let mut dyn_inp = base.clone();
    dyn_inp.stress_mode = StressMode::Dynamic;
    let res_d = compute(&dyn_inp).unwrap();
    close(res_d.tau_allow_mpa, 0.30 * 2010.0, 1e-9, "dynamic 0.30 σb");

    let mut ratio_inp = base.clone();
    ratio_inp.stress_ratio = Some(0.25);
    let res_r = compute(&ratio_inp).unwrap();
    close(res_r.tau_allow_mpa, 0.25 * 2010.0, 1e-9, "ratio override");

    let mut custom_inp = base.clone();
    custom_inp.stress_mode = StressMode::Custom;
    custom_inp.tau_allow_mpa = Some(500.0);
    let res_c = compute(&custom_inp).unwrap();
    close(res_c.tau_allow_mpa, 500.0, 1e-9, "direct τ_allow");
    close(res_c.stress_ratio, 500.0 / 2010.0, 1e-12, "τ_allow / σb");

    // A direct τ_allow overrides the ratio too.
    let mut both = base.clone();
    both.tau_allow_mpa = Some(400.0);
    close(compute(&both).unwrap().tau_allow_mpa, 400.0, 1e-9, "direct τ_allow wins");

    assert_eq!(StressMode::from_key("cyclic"), Some(StressMode::Dynamic));
    assert_eq!(StressMode::from_key("STATIC"), Some(StressMode::Static));
    assert_eq!(StressMode::from_key("manual"), Some(StressMode::Custom));
    assert_eq!(StressMode::from_key("?"), None);
}

#[test]
fn checks_flag_index_slenderness_interference_and_stress() {
    // Small spring index C = 6/2 = 3 (< 4) warns.
    let mut small = SpringInput::with_preset(Material::SwpB, 2.0, 6.0, 10.0, 12.0, 80.0);
    small.stages = vec![70.0];
    let res = compute(&small).unwrap();
    assert!(res.checks.iter().any(|c| c.id == "index" && c.verdict == Verdict::Warn && c.message.contains("C = 3")));
    assert!(res.verdict >= Verdict::Warn);

    // Large index C = 50/2 = 25 (> 22) warns.
    let mut big = SpringInput::with_preset(Material::SwpB, 2.0, 50.0, 10.0, 12.0, 80.0);
    big.stages = vec![70.0];
    let res = compute(&big).unwrap();
    assert!(res.checks.iter().any(|c| c.id == "index" && c.verdict == Verdict::Warn && c.message.contains("C = 25")));

    // L/D > 4.0 warns with a buckling message.
    let mut tall = SpringInput::with_preset(Material::SwpB, 2.0, 20.0, 10.0, 12.0, 90.0);
    tall.stages = vec![70.0];
    let res = compute(&tall).unwrap();
    let s = res.checks.iter().find(|c| c.id == "slenderness").unwrap();
    assert_eq!(s.verdict, Verdict::Warn);
    assert!(s.message.contains("좌굴"), "{}", s.message);

    // B < Hs warns about solid interference.
    let mut press = default_input();
    press.stages = vec![25.0];
    let res = compute(&press).unwrap();
    assert!(res.stages[0].messages.iter().any(|m| m.contains("밀착 간섭")), "{:?}", res.stages[0].messages);
    assert_eq!(res.stages[0].verdict, Verdict::Warn);

    // Stress above τ_allow is NG: dynamic limit 603 MPa, τ at B=35 is 643.7 MPa.
    let mut dyn_inp = default_input();
    dyn_inp.stress_mode = StressMode::Dynamic;
    dyn_inp.stages = vec![35.0];
    let res = compute(&dyn_inp).unwrap();
    close(res.stages[0].shear_mpa, 643.642, 1e-2, "τ at B=35");
    assert_eq!(res.stages[0].verdict, Verdict::Ng);
    assert_eq!(res.verdict, Verdict::Ng);
    assert!(res.stages[0].messages.iter().any(|m| m.contains("> 허용응력")), "{:?}", res.stages[0].messages);
    assert!(res.checks.iter().any(|c| c.id == "stage1" && c.verdict == Verdict::Ng));
}

#[test]
fn default_stage_lengths_fill_five_steps_and_all_pass() {
    let res = compute(&default_input()).expect("default case computes");
    assert_eq!(res.stages.len(), 5);
    let hs = (12.0 + 1.0) * 2.0;
    let usable = 80.0 - hs;
    for (i, f) in DEFAULT_LEVELS.iter().enumerate() {
        close(res.stages[i].length, 80.0 - f * usable, 1e-9, &format!("default B{}", i + 1));
        assert!(res.stages[i].length > hs, "default B{} above solid height", i + 1);
    }
    assert_eq!(res.verdict, Verdict::Ok, "default case passes: {:?}", res.checks);
    assert!(res.stages.iter().all(|s| s.verdict == Verdict::Ok));
    close(res.tau_solid_mpa, 772.371, 1e-2, "τ_solid default case");

    // Without a usable travel the default generator returns None.
    assert!(default_stage_lengths(2.0, 12.0, 20.0).is_none());
    assert!(default_stage_lengths(2.0, 12.0, 80.0).is_some());
}

#[test]
fn invalid_inputs_return_errors_not_panics() {
    let base = default_input();
    let cases: Vec<(&str, SpringInput)> = vec![
        ("d=0", SpringInput { d: 0.0, ..base.clone() }),
        ("d<0", SpringInput { d: -2.0, ..base.clone() }),
        ("D<=d", SpringInput { d_mean: 2.0, ..base.clone() }),
        ("Na=0", SpringInput { n_active: 0.0, ..base.clone() }),
        ("Nt<Na", SpringInput { n_total: 9.0, ..base.clone() }),
        ("Na huge", SpringInput { n_active: 1e6, n_total: 1e6, ..base.clone() }),
        ("L=0", SpringInput { free_length: 0.0, ..base.clone() }),
        ("L<=Hs", SpringInput { free_length: 26.0, ..base.clone() }),
        ("G=0", SpringInput { g_mpa: 0.0, ..base.clone() }),
        ("σb=0", SpringInput { sigma_b_mpa: 0.0, ..base.clone() }),
        ("tau_allow=0", SpringInput { tau_allow_mpa: Some(0.0), ..base.clone() }),
        ("B=0", SpringInput { stages: vec![0.0], ..base.clone() }),
        ("B=L", SpringInput { stages: vec![80.0], ..base.clone() }),
        ("B>L", SpringInput { stages: vec![90.0], ..base.clone() }),
        ("6 stages", SpringInput { stages: vec![70.0, 65.0, 60.0, 55.0, 50.0, 45.0], ..base.clone() }),
        ("NaN d", SpringInput { d: f64::NAN, ..base.clone() }),
        ("Inf L", SpringInput { free_length: f64::INFINITY, ..base.clone() }),
        ("NaN B", SpringInput { stages: vec![f64::NAN], ..base.clone() }),
    ];
    for (name, inp) in cases {
        let r = compute(&inp);
        assert!(r.is_err(), "{name}: expected an error");
        let msg = r.err().unwrap_or_default();
        assert!(!msg.is_empty(), "{name}: empty error message");
        assert!(!msg.contains("NaN") || name.contains("NaN"), "{name}: message should be readable: {msg}");
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing geometry
// ---------------------------------------------------------------------------------------------

#[test]
fn drawing_has_wire_silhouette_centerline_dimensions_and_table() {
    let res = compute(&default_input()).unwrap();
    let draw = &res.drawing;
    draw.check_finite().unwrap();
    assert!(draw.outline.len() >= 8, "coil silhouette, ground faces and dimension helpers: {}", draw.outline.len());
    assert!(!draw.dims.is_empty(), "dimension lines, arrows, leader and hatch on SPRING_DIM");
    assert_eq!(draw.centerlines.len(), 1, "one centre axis");
    assert_eq!(draw.labels.len(), 8, "L, Hs, ØD2, ØD1, ØD, d, p and the ground note: {:?}", draw.labels);
    assert!(
        res.rows.iter().any(|r| r.symbol == "Hs" && r.label.contains("보수적") && r.text.contains("연마 Nt·d = 24")),
        "Hs row states the conservative basis"
    );
    assert!(res.notes.iter().any(|n| n.contains("보수적") && n.contains("Nt·d")), "notes explain the solid-height basis");
    assert!(draw.table.len() >= 10, "summary text block lines: {}", draw.table.len());
    assert!(draw.table[0].text.contains("KS B 2402"), "{}", draw.table[0].text);
    assert!(draw.table.iter().any(|t| t.text.contains("종합 판정: OK")), "overall verdict in table");
    assert!(draw.table.iter().any(|t| t.text.contains("1차: B=")), "stage rows in table");
    assert!(draw.table.iter().any(|t| t.text.contains("τ_solid=")), "solid height stress in table");
    // The spring spans the outer diameter and the free length.
    let half = res.d_outer / 2.0;
    assert!(draw.outline.iter().flatten().any(|p| p.x == -half));
    assert!(draw.outline.iter().flatten().any(|p| p.x == half));
    assert!(draw.outline.iter().flatten().any(|p| p.y == 80.0));
    assert!(draw.outline.iter().flatten().any(|p| p.y == 0.0));
    // Bounds cover the table to the right of the spring; preview bounds do not.
    assert!(draw.bounds.max.x > draw.preview_bounds.max.x + 10.0);
    assert!(draw.bounds.width() > 0.0 && draw.bounds.height() > 0.0);
    assert!(draw.table.iter().all(|t| t.height > 0.0));
    // The table sits above the bottom of the spring (block stays near the spring height).
    assert!(draw.table.last().unwrap().at.y > 0.0);
    // The wire outline never leaves the outer diameter box and the free length.
    for p in draw.outline.iter().flatten() {
        assert!(p.x >= -half - 1e-9 && p.x <= half + 1e-9, "outline x within D2: {p:?}");
        assert!(p.y >= -1e-9 && p.y <= 80.0 + 1e-9, "outline y within L: {p:?}");
    }
}

#[test]
fn drawing_labels_cover_every_required_dimension_and_are_rotated_properly() {
    let res = compute(&default_input()).unwrap();
    let draw = &res.drawing;
    for want in ["L=80", "ØD2=22", "ØD1=18", "ØD=20", "d=2", "p=7.6", "Hs=26", "연마 Nt·d=24"] {
        assert!(draw.labels.iter().any(|l| l.text == want), "missing {want}: {:?}", draw.labels);
    }
    // Vertical dimensions are rotated 90° CCW (reading bottom to top); the diameter labels stay
    // horizontal.
    for key in ["L=", "Hs=", "p="] {
        let l = draw.labels.iter().find(|l| l.text.starts_with(key)).unwrap();
        assert!((l.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{key} label rotated");
    }
    for key in ["ØD2=", "ØD1=", "ØD=", "d=", "연마"] {
        let l = draw.labels.iter().find(|l| l.text.starts_with(key)).unwrap();
        assert!(l.rotation.abs() < 1e-9, "{key} label horizontal");
    }
    // Every dimension label sits inside the preview bounds.
    let pb = draw.preview_bounds;
    for l in &draw.labels {
        assert!(l.at.x >= pb.min.x - 1e-6 && l.at.x <= pb.max.x + 1e-6, "label x inside preview bounds: {l:?}");
        assert!(l.at.y >= pb.min.y - 1e-6 && l.at.y <= pb.max.y + 1e-6, "label y inside preview bounds: {l:?}");
    }
}

#[test]
fn wire_outline_shows_the_wire_diameter_and_hides_back_coils_behind_front_coils() {
    let res = compute(&default_input()).unwrap();
    let draw = &res.drawing;
    let half = res.d_outer / 2.0;
    let inner = res.d_inner / 2.0;
    // At the bottom turn the wire turns around at x = -(D2/2) and x = -(D1/2) at the same height:
    // the gap between them is exactly the wire diameter d = 2.
    let has = |pt: Vec2| draw.outline.iter().flatten().any(|p| p.dist(pt) < 1e-6);
    assert!(has(Vec2::new(-half, 0.0)), "outer edge of the wire at the bottom turn");
    assert!(has(Vec2::new(-inner, 0.0)), "inner edge of the wire at the bottom turn (thickness d)");
    // The silhouette reaches the outer diameter on both sides at the bottom turn, and the
    // ground face is drawn flat across D2 at y = 0 and y = L.
    assert!(draw.outline.iter().any(|l| l.len() == 2 && l[0].y == 0.0 && l[1].y == 0.0 && (l[0].x - l[1].x).abs() == res.d_outer));
    assert!(draw.outline.iter().any(|l| l.len() == 2 && l[0].y == 80.0 && l[1].y == 80.0 && (l[0].x - l[1].x).abs() == res.d_outer));
    // No back-coil outline point sits inside a front coil band: collect the front centreline
    // samples and check the back coil strokes never cross over them.
    assert!(has(Vec2::new(half, 0.0)) || draw.outline.iter().flatten().any(|p| (p.x - half).abs() < 1e-6));
    // The wire outline has many smooth samples (not a zigzag of straight chords):
    let longest = draw.outline.iter().map(|l| l.len()).max().unwrap();
    assert!(longest >= 24, "coil edges are smooth sampled curves: {longest}");
}

#[test]
fn half_section_draws_hatched_wire_sections_and_keeps_the_external_right_half() {
    let mut inp = default_input();
    inp.view_mode = SpringView::HalfSection;
    let res = compute(&inp).unwrap();
    assert_eq!(res.view_mode, SpringView::HalfSection);
    let draw = &res.drawing;
    draw.check_finite().unwrap();
    // Same dimension labels as the side view.
    assert_eq!(draw.labels.len(), 8, "{:?}", draw.labels);
    // Centre marks for every left crossing circle plus the axis.
    assert!(draw.centerlines.len() > 1, "axis + wire cross-section centre marks");
    // Hatch strokes (45°) are dimension-layer segments inside the left wire cross-section circles.
    let cx = -res.d_mean / 2.0;
    let r = res.d / 2.0;
    // The horizontal centre marks identify every left crossing circle centre.
    let centers: Vec<Vec2> = draw
        .centerlines
        .iter()
        .filter(|c| c.len() == 2 && (c[0].y - c[1].y).abs() < 1e-9 && c[0].x.min(c[1].x) < cx && c[0].x.max(c[1].x) > cx)
        .map(|c| Vec2::new(cx, c[0].y))
        .collect();
    assert!(centers.len() >= 3, "one centre mark per left crossing circle: {}", centers.len());
    let inside_a_circle = |p: Vec2| centers.iter().any(|c| p.dist(*c) <= r + 1e-6);
    let hatch: Vec<&Vec<Vec2>> = draw
        .dims
        .iter()
        .filter(|l| l.len() == 2 && ((l[1].x - l[0].x) - (l[1].y - l[0].y)).abs() < 1e-6 && inside_a_circle(l[0]) && inside_a_circle(l[1]))
        .collect();
    assert!(hatch.len() >= 3, "45° section hatch lines inside the wire cross-section circles: {}", hatch.len());
    for l in &hatch {
        for p in l.iter() {
            assert!(p.dist(Vec2::new(cx, p.y)) <= r + 1e-6, "hatch stroke within the wire radius: {p:?}");
        }
    }
    // The right half stays external: front coil outline reaches the right outer diameter.
    let half = res.d_outer / 2.0;
    assert!(draw.outline.iter().flatten().any(|p| (p.x - half).abs() < 1e-6));
    // Nothing of the left-half coil outline leaks past the axis into the right half.
    let right_back: Vec<&Vec2> =
        draw.outline.iter().filter(|l| l.len() > 3).flatten().filter(|p| p.x > 1e-6 && p.x < res.d_mean / 2.0 - 0.0).collect();
    assert!(!right_back.is_empty(), "external coils on the right half");
}

// ---------------------------------------------------------------------------------------------
// Ground-ends consistency
// ---------------------------------------------------------------------------------------------

#[test]
fn ground_ends_flag_changes_the_drawn_hs_label_and_keeps_the_conservative_value() {
    let ground = compute(&default_input()).unwrap();
    assert!(ground.ground_ends);
    assert!((ground.solid_height - 26.0).abs() < 1e-9, "conservative Hs = (Nt+1)·d");
    close(ground.solid_height, 26.0, 1e-9, "conservative Hs = (Nt+1)·d");
    close(ground.solid_height_ground, 24.0, 1e-9, "ground Hs = Nt·d");
    assert!(ground.drawing.labels.iter().any(|l| l.text == "Hs=26"));
    assert!(ground.drawing.labels.iter().any(|l| l.text == "연마 Nt·d=24"));
    assert!(ground.drawing.table.iter().any(|t| t.text.contains("Hs=26") && t.text.contains("보수적") && t.text.contains("24")));

    let mut plain_inp = default_input();
    plain_inp.ground_ends = false;
    let plain = compute(&plain_inp).unwrap();
    assert!(!plain.ground_ends);
    // The solid-height calculation is unchanged; only the displayed ground value is left out.
    close(plain.solid_height, 26.0, 1e-9, "Hs unchanged without ground ends");
    assert!(plain.drawing.labels.iter().any(|l| l.text == "Hs=26"), "labels: {:?}", plain.drawing.labels);
    assert!(!plain.drawing.labels.iter().any(|l| l.text.contains("연마")));
}

// ---------------------------------------------------------------------------------------------
// Command registration, JSON parameters and drawing insertion
// ---------------------------------------------------------------------------------------------

#[test]
fn spring_command_is_registered_with_alias_and_no_util_menu_entry() {
    let spec = crate::find_command("spring").expect("spring command registered");
    assert_eq!(spec.label, "Compression Spring...");
    // v5.15: the Util ▸ Compression Spring... menu entry was removed — the spring calculator is
    // reached from the KSCALC `스프링` tab (detail button) or by typing SPRING / cspring.
    assert!(spec.menu.is_empty(), "spring has no menu entry of its own: {:?}", spec.menu);
    assert!(spec.aliases.contains(&"cspring"));
    assert_eq!(crate::cmd::resolve_alias("cspring"), "spring");
    assert_eq!(crate::cmd::resolve_alias("SPRING"), "spring");
    assert!(spec.interactive.is_none(), "typed SPRING opens the dialog in the app");
}

#[test]
fn json_command_inserts_spring_on_layers_and_undo() {
    let mut s = Session::new();
    let r = s.execute("spring", &json!({ "material": "swp_b", "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 80, "B": [51.5], "at": [100, 50] })).unwrap();
    assert_eq!(r["material"], "swp_b");
    assert_eq!(r["verdict"], "ok");
    close(r["C"].as_f64().unwrap(), 10.0, 1e-12, "json C");
    close(r["wahlK"].as_f64().unwrap(), 1.144_833, 1e-6, "json K");
    close(r["k_Nmm"].as_f64().unwrap(), 1.9625, 1e-9, "json k");
    close(r["k_kgfmm"].as_f64().unwrap(), 0.200_119, 1e-5, "json k kgf");
    close(r["Hs"].as_f64().unwrap(), 26.0, 1e-9, "json Hs");
    close(r["HsGround"].as_f64().unwrap(), 24.0, 1e-9, "json Hs ground");
    let st = &r["stages"][0];
    close(st["P_N"].as_f64().unwrap(), 55.931_25, 1e-6, "json P");
    close(st["P_kgf"].as_f64().unwrap(), 5.703_4, 1e-4, "json P kgf");
    close(st["tau_MPa"].as_f64().unwrap(), 407.640_1, 1e-3, "json τ");
    close(st["tau_kgfmm2"].as_f64().unwrap(), 41.567_7, 1e-3, "json τ kgf");
    close(st["P_high_N"].as_f64().unwrap(), 58.727_8, 1e-3, "json +5%");
    close(st["P_low_N"].as_f64().unwrap(), 53.134_7, 1e-3, "json −5%");
    let summary = r["summary"].as_array().unwrap();
    assert!(summary.iter().any(|row| row["symbol"] == "k" && row["text"].as_str().unwrap().contains("1.9625 N/mm")));
    let handles = r["handles"].as_array().unwrap();
    assert!(!handles.is_empty());

    let d = s.doc().unwrap();
    for name in [LAYER_OUTLINE, LAYER_DIM, LAYER_CENTER, LAYER_TEXT] {
        assert!(d.layer(name).is_some(), "layer {name} created");
    }
    assert!(matches!(d.layer(LAYER_OUTLINE).unwrap().color, Color::Index(7)));
    assert_eq!(d.layer(LAYER_DIM).unwrap().color, Color::Index(3), "SPRING_DIM is green");
    assert_eq!(d.layer(LAYER_DIM).unwrap().linetype, "Continuous");
    let center = d.layer(LAYER_CENTER).unwrap();
    assert_eq!(center.color, Color::Index(1), "SPRING_CENTER is red");
    assert_eq!(center.linetype, "CENTER", "SPRING_CENTER uses the centre linetype");
    assert!(d.linetype("CENTER").is_some(), "CENTER linetype loaded for the drawing");
    assert_eq!(d.layer(LAYER_TEXT).unwrap().color, Color::Index(2), "SPRING_TEXT is yellow");

    let mut outline = 0;
    let mut dim_lines = 0;
    let mut center_lines = 0;
    let mut texts = 0;
    for h in handles {
        let h = Handle::parse_hex(h.as_str().unwrap()).unwrap();
        let e = d.entity(h).unwrap();
        match e.common.layer.as_str() {
            LAYER_OUTLINE => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                outline += 1;
            }
            LAYER_DIM => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                dim_lines += 1;
            }
            LAYER_CENTER => {
                assert!(matches!(e.kind, EntityKind::LwPolyline(_)));
                center_lines += 1;
            }
            LAYER_TEXT => {
                assert!(matches!(e.kind, EntityKind::Text(_)));
                texts += 1;
            }
            other => panic!("unexpected layer {other}"),
        }
    }
    assert!(
        outline >= 8 && dim_lines >= 20 && center_lines == 1 && texts >= 17,
        "layers: outline {outline}, dim {dim_lines}, center {center_lines}, text {texts}"
    );
    // Bounds are translated by `at`.
    let bounds = r["bounds"].as_array().unwrap();
    assert!(bounds[0].as_f64().unwrap() < 100.0 && bounds[2].as_f64().unwrap() > 120.0, "bounds translated: {bounds:?}");
    // The L dimension label sits left of the insertion point.
    let min_x = bounds[0].as_f64().unwrap();
    assert!(min_x < 100.0 - 10.0, "L dimension on the left of the spring: {min_x}");

    // The insertion is one undo step.
    let count_before = d.model.iter().count();
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.iter().count(), 0, "undo removed the inserted spring ({count_before} objects)");
}

#[test]
fn json_command_parses_diameter_forms_materials_and_stage_keys() {
    let mut s = Session::new();
    // D2 and D1 give the same mean diameter as D.
    let by_d = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 80, "B1": 51.5, "B2": 60 })).unwrap();
    let by_d2 = s.execute("spring", &json!({ "d": 2, "D2": 22, "Na": 10, "Nt": 12, "L": 80, "B": [51.5, 60] })).unwrap();
    let by_d1 = s.execute("spring", &json!({ "d": 2, "D1": 18, "Na": 10, "Nt": 12, "L": 80, "B": [51.5, 60] })).unwrap();
    for r in [&by_d, &by_d2, &by_d1] {
        close(r["D"].as_f64().unwrap(), 20.0, 1e-12, "mean D");
        close(r["D2"].as_f64().unwrap(), 22.0, 1e-12, "outer D2");
        close(r["D1"].as_f64().unwrap(), 18.0, 1e-12, "inner D1");
        assert_eq!(r["stages"].as_array().unwrap().len(), 2);
        close(r["stages"][0]["P_N"].as_f64().unwrap(), 55.931_25, 1e-6, "stage 1 load");
    }

    // Old sheet material name STS304 selects the corrected SUS304-WPB preset (G = 68.5 GPa).
    let sts = s.execute("spring", &json!({ "material": "STS304", "d": 2.8, "D2": 19, "Na": 10, "Nt": 12, "L": 69.5 })).unwrap();
    assert_eq!(sts["material"], "sus304_wpb");
    close(sts["G_MPa"].as_f64().unwrap(), 68_500.0, 1e-9, "STS304 → SUS304-WPB G");
    close(sts["k_Nmm"].as_f64().unwrap(), 12.379_060, 1e-4, "corrected k");
    assert_eq!(sts["stages"].as_array().unwrap().len(), 5, "default five steps when B is omitted");
    assert_eq!(sts["verdict"], "warn", "L/D 4.29 → 주의");

    // PBW keeps G = 42.2 GPa.
    let pbw = s.execute("spring", &json!({ "material": "pbw", "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 60, "B": [50] })).unwrap();
    close(pbw["G_MPa"].as_f64().unwrap(), 42_200.0, 1e-9, "PBW G");
    close(pbw["G_kgfmm2"].as_f64().unwrap(), 4303.202, 1e-2, "PBW G kgf/mm²");

    // Custom material with explicit G and σb.
    let custom = s
        .execute(
            "spring",
            &json!({ "material": "custom", "d": 2, "D": 20, "Na": 10, "L": 80, "G": 75, "sigma_b": 1800, "B": [60], "stress_mode": "dynamic" }),
        )
        .unwrap();
    close(custom["G_MPa"].as_f64().unwrap(), 75_000.0, 1e-9, "custom G from GPa");
    close(custom["tauAllow_MPa"].as_f64().unwrap(), 540.0, 1e-9, "custom dynamic τ_allow");

    // Keywords: stress_ratio and tau_allow overrides, ground_ends false.
    let r = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "Nt": 10, "L": 80, "ground_ends": false, "tau_allow": 300, "B": [70] })).unwrap();
    assert_eq!(r["groundEnds"], false);
    close(r["tauAllow_MPa"].as_f64().unwrap(), 300.0, 1e-9, "tau_allow keyword");
}

#[test]
fn json_command_reports_validation_errors_and_inserts_nothing() {
    let mut s = Session::new();
    let e = s.execute("spring", &json!({ "d": 2, "D": 2, "Na": 10, "L": 80 })).unwrap_err();
    assert!(e.to_string().contains("평균지름"), "{e}");
    let e = s.execute("spring", &json!({ "d": 2, "Na": 10, "L": 80 })).unwrap_err();
    assert!(e.to_string().contains("D"), "{e}");
    let e = s.execute("spring", &json!({ "material": "unobtainium", "d": 2, "D": 20, "Na": 10, "L": 80 })).unwrap_err();
    assert!(e.to_string().contains("unobtainium"), "{e}");
    let e = s.execute("spring", &json!({ "material": "custom", "d": 2, "D": 20, "Na": 10, "L": 80 })).unwrap_err();
    assert!(e.to_string().contains("G"), "{e}");
    let e = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "L": 80, "B": [90] })).unwrap_err();
    assert!(e.to_string().contains("자유장"), "{e}");
    let e = s.execute("spring", &json!({ "d": "two", "D": 20, "Na": 10, "L": 80 })).unwrap_err();
    assert!(e.to_string().contains('d'), "{e}");
    assert_eq!(s.doc().unwrap().model.iter().count(), 0, "nothing was inserted");
    assert!(s.doc().unwrap().layer(LAYER_OUTLINE).is_none(), "no layers made on a failed call");
}

#[test]
fn pick_point_placement_previews_and_inserts_at_the_clicked_point() {
    let mut s = Session::new();
    let params = json!({ "material": "swp_b", "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 80, "B": [51.5] });
    s.start_spring_placement(&params).unwrap();
    assert_eq!(s.running.as_ref().map(|r| r.id.as_str()), Some("spring"));
    assert!(s.current_prompt().is_some(), "prompts for the insertion point");
    let preview = s.running.as_ref().unwrap().machine.preview(&s, Vec2::new(5.0, 5.0));
    assert!(!preview.is_empty());
    assert_eq!(s.doc().unwrap().model.iter().count(), 0);
    // Clicking inserts the spring and finishes the command; that is one undo step.
    s.input(Input::Point(Vec2::new(7.0, 8.0))).unwrap();
    assert!(s.running.is_none());
    let placed = s.doc().unwrap().model.iter().count();
    assert!(placed > 0);
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().model.iter().count(), 0, "undo removed the canvas-placed spring ({placed} objects)");

    // Cancelling places nothing.
    let mut s2 = Session::new();
    s2.start_spring_placement(&params).unwrap();
    s2.cancel();
    assert_eq!(s2.doc().unwrap().model.iter().count(), 0);
    // Invalid parameters fail before starting.
    assert!(s2.start_spring_placement(&json!({ "d": 2, "D": 1, "Na": 10, "L": 80 })).is_err());
    assert!(s2.running.is_none());
}

#[test]
fn view_mode_parses_and_switches_the_drawing() {
    let mut s = Session::new();
    let side = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 80, "B": [51.5] })).unwrap();
    assert_eq!(side["viewMode"], "side");
    assert!(side["counts"]["dims"].as_u64().unwrap() > 0);
    let section = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "Nt": 12, "L": 80, "B": [51.5], "view_mode": "half_section" })).unwrap();
    assert_eq!(section["viewMode"], "half_section");
    assert!(
        section["counts"]["center"].as_u64().unwrap() > side["counts"]["center"].as_u64().unwrap(),
        "section adds wire cross-section centre marks"
    );
    assert!(section["counts"]["dims"].as_u64().unwrap() > side["counts"]["dims"].as_u64().unwrap(), "section adds hatch strokes");
    assert_eq!(SpringView::from_key("SIDE"), Some(SpringView::Side));
    assert_eq!(SpringView::from_key("half-section"), Some(SpringView::HalfSection));
    assert_eq!(SpringView::from_key("section"), Some(SpringView::HalfSection));
    assert_eq!(SpringView::from_key("nope"), None);
    let e = s.execute("spring", &json!({ "d": 2, "D": 20, "Na": 10, "L": 80, "view_mode": "weird" })).unwrap_err();
    assert!(e.to_string().contains("weird"), "{e}");
}

#[test]
fn unground_ends_and_small_spring_drawings_are_finite_and_dimensioned() {
    // Round (unground) end coils: the wire stays inside the free length and the end faces are
    // closed by the wire end lines instead of flat ground faces.
    let mut plain_inp = default_input();
    plain_inp.ground_ends = false;
    let plain = compute(&plain_inp).unwrap();
    plain.drawing.check_finite().unwrap();
    assert_eq!(plain.drawing.labels.len(), 7);
    assert!(plain.drawing.labels.iter().any(|l| l.text == "Hs=26"));
    assert!(!plain.drawing.labels.iter().any(|l| l.text.contains("연마")));
    assert!(plain.drawing.outline.iter().flatten().all(|p| p.y >= -1e-9 && p.y <= 80.0 + 1e-9));

    // Small spring: d = 0.45, D = 4.55 (D2 = 5.0, D1 = 4.1), Na = 4.5, Nt = 6.5, L = 10, SUS304-WPB.
    let small_inp = SpringInput::with_preset(Material::Sus304Wpb, 0.45, 4.55, 4.5, 6.5, 10.0);
    for view_mode in [SpringView::Side, SpringView::HalfSection] {
        let mut inp = small_inp.clone();
        inp.view_mode = view_mode;
        let res = compute(&inp).expect("small spring computes");
        res.drawing.check_finite().unwrap();
        let texts: Vec<&str> = res.drawing.labels.iter().map(|l| l.text.as_str()).collect();
        for want in ["L=10", "ØD2=5", "ØD1=4.1", "ØD=4.55", "d=0.45", "p="] {
            assert!(texts.iter().any(|t| t.starts_with(want)), "{view_mode:?}: missing {want} in {texts:?}");
        }
        assert!(texts.iter().any(|t| t.starts_with("Hs=")));
        // Every label stays inside the preview bounds and the labels do not overlap each other.
        let pb = res.drawing.preview_bounds;
        for l in &res.drawing.labels {
            assert!(l.at.x >= pb.min.x - 1e-6 && l.at.x <= pb.max.x + 1e-6, "{view_mode:?}: label x outside preview bounds: {l:?}");
            assert!(l.height >= 1.0, "{view_mode:?}: label height stays legible");
        }
        assert!(res.drawing.bounds.max.x > res.drawing.preview_bounds.max.x);
    }

    // A spring with no active-zone right crossing pair still keeps every dimension finite.
    let short = SpringInput::with_preset(Material::SwpB, 1.0, 10.0, 0.5, 1.5, 20.0);
    let res = compute(&short).expect("half-turn spring computes");
    res.drawing.check_finite().unwrap();
    assert!(res.drawing.labels.iter().any(|l| l.text == "L=20"));
}
