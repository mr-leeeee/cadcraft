use super::diagram::{self, Sketch};
use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;
use serde_json::Value;

fn new_state(shape: Shape) -> State {
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), None);
    st.tab = Tab::Shape(shape);
    st
}

/// Dialog state for `app` (carrying the current drawing uid) on `shape`.
fn dialog_state(app: &CadApp, shape: Shape) -> State {
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(app));
    st.tab = Tab::Shape(shape);
    st
}

fn state_texts(shape: Shape, st: &State) -> (Sketch, Vec<String>) {
    let sk = diagram::sketch(shape, st);
    let mut texts: Vec<String> = sk.dims.iter().map(|d| d.text.clone()).collect();
    texts.extend(sk.labels.iter().map(|l| l.text.clone()));
    texts.extend(sk.notes.iter().cloned());
    (sk, texts)
}

fn assert_finite_sketch(sk: &Sketch, what: &str) {
    assert!(!sk.paths.is_empty(), "{what}: geometry strokes");
    assert!(!sk.dims.is_empty(), "{what}: dimension lines");
    for path in &sk.paths {
        for p in &path.pts {
            assert!(p.x.is_finite() && p.y.is_finite(), "{what}: non-finite stroke point {p:?}");
        }
    }
    for d in &sk.dims {
        assert!(d.a.is_finite() && d.b.is_finite(), "{what}: non-finite dimension span");
        assert!(d.offset.is_finite() && d.text.contains(" = "), "{what}: dimension label {:?}", d.text);
    }
    for l in &sk.labels {
        assert!(l.at.is_finite() && l.dx.is_finite() && l.dy.is_finite(), "{what}: non-finite label anchor");
        assert!(!l.text.is_empty(), "{what}: empty label");
    }
    let (lo, hi) = sk.bounds().unwrap_or_else(|| panic!("{what}: no bounds"));
    assert!(lo.is_finite() && hi.is_finite(), "{what}: non-finite bounds");
    assert!(hi.x > lo.x && hi.y > lo.y, "{what}: collapsed bounds {lo:?}..{hi:?}");
}

fn app_new() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn state_of(ctx: &egui::Context) -> State {
    temp::<State>(ctx, STATE_KEY).expect("dialog state stored")
}

#[test]
fn sheetmetal_route_opens_the_dialog_and_draws_headlessly() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();

    // Typed SHEETMETAL / SM without parameters opens the dialog.
    assert!(super::super::route(&mut app, "sheetmetal", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("sheetmetal"));
    app.ui.dialog = None;
    assert!(super::super::route(&mut app, "sm", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("sheetmetal"));

    // JSON parameters are left to the engine command (never routed to the dialog).
    let params = json!({ "shape": "cone", "D1": 100, "D2": 200, "H": 150 });
    assert!(super::super::route(&mut app, "sheetmetal", &params).is_none());

    open(&mut app);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
    let st = state_of(&ctx);
    assert!(matches!(st.tab, Tab::Shape(Shape::Elbow)));
    assert!(st.input().compute().is_ok(), "default elbow pattern computes");
    assert!(app.ui.dialog.as_deref() == Some("sheetmetal"));
}

#[test]
fn every_shape_tab_and_the_ks_tab_draw_and_compute() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);

    for shape in SHAPES {
        let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        st.tab = Tab::Shape(shape);
        let pat = st.input().compute().unwrap_or_else(|e| panic!("{}: {e}", shape.key()));
        assert!(!pat.outline.is_empty());
        set_temp(&ctx, STATE_KEY, st);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag, "{}: stays open", shape.key());
    }

    // The KS material table tab draws too.
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.tab = Tab::Ks;
    set_temp(&ctx, STATE_KEY, st);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
    assert!(matches!(state_of(&ctx).tab, Tab::Ks));
}

#[test]
fn ks_material_table_lists_the_current_grades_and_allowable_stresses() {
    let grades: Vec<&str> = KS_MATERIALS.iter().map(|m| m.grade).collect();
    for g in ["SS275", "SS235", "SM355", "SM275", "SM420", "STS304", "SC360", "SC410", "SC450", "SC480", "GC100~GC350"] {
        assert!(grades.contains(&g), "KS table has {g}");
    }
    let ss275 = KS_MATERIALS.iter().find(|m| m.grade == "SS275").unwrap();
    assert_eq!(ss275.standard, "KS D 3503");
    assert_eq!(ss275.fy, "275 / 265 / 245");
    assert_eq!(ss275.fu, "410~550");
    let sm355 = KS_MATERIALS.iter().find(|m| m.grade == "SM355").unwrap();
    assert_eq!(sm355.standard, "KS D 3515");
    assert_eq!(sm355.fy, "355 / 345 / 335");
    assert_eq!(sm355.fu, "490~630");
    let sts304 = KS_MATERIALS.iter().find(|m| m.grade == "STS304").unwrap();
    assert!(sts304.fy.contains("205") && sts304.fu.contains("520"));

    // KDS 14 30 10 reference values for Fy = 275: Ft = 0.6 Fy = 165, Fv = 110, Fb = 0.66 Fy = 181.5;
    // short-term ×1.33: 219.45, 146.3, 241.395.
    let [(ft, ft_s), (fv, fv_s), (fb, fb_s)] = allowable_stresses(275.0);
    assert!((ft - 165.0).abs() < 1e-9 && (ft_s - 219.45).abs() < 1e-9);
    assert!((fv - 110.0).abs() < 1e-9 && (fv_s - 146.3).abs() < 1e-9);
    assert!((fb - 181.5).abs() < 1e-9 && (fb_s - 241.395).abs() < 1e-9);
    assert!(ALLOWABLE_BASES.iter().any(|(n, fy)| *n == "SS275" && *fy == 275.0));
    assert!(ALLOWABLE_BASES.iter().any(|(n, fy)| *n == "STS304" && *fy == 205.0));
}

#[test]
fn insert_button_action_inserts_the_pattern_and_reports_invalid_dimensions() {
    let mut app = app_new();
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.tab = Tab::Shape(Shape::Cone);
    st.at_x = 25.0;
    st.at_y = -10.0;
    assert!(insert_into_drawing(&mut app, &mut st), "insert succeeded");
    assert!(st.error.is_none());
    assert!(!app.session.doc().unwrap().model.is_empty());
    let layers: Vec<&str> = app.session.doc().unwrap().layers.iter().map(|l| l.name.as_str()).collect();
    for name in ["SM_OUTLINE", "SM_BEND", "SM_TEXT"] {
        assert!(layers.contains(&name), "layer {name} created");
    }

    // Invalid cone: the dialog stays open with a message and inserts nothing more.
    let before = app.session.doc().unwrap().model.iter().count();
    let mut st_bad = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st_bad.tab = Tab::Shape(Shape::Cone);
    st_bad.cone_d1 = 300.0;
    assert!(!insert_into_drawing(&mut app, &mut st_bad));
    assert!(st_bad.error.as_deref().is_some_and(|e| e.contains("D1")));
    assert_eq!(app.session.doc().unwrap().model.iter().count(), before);
}

#[test]
fn pick_point_hides_the_dialog_and_inserts_on_the_clicked_point() {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.tab = Tab::Shape(Shape::PipeInsert);
    st.divisions = 12;
    app.ui.dialog = Some("sheetmetal".into());
    assert!(start_placement(&mut app, &ctx, &mut st));
    assert_eq!(app.ui.dialog, None, "hidden while picking");
    assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("sheetmetal"));

    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "still picking");
    app.session.input(cadcraft_engine::Input::Point(Vec2::new(7.0, 8.0))).unwrap();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "inserted: the dialog stays closed");
    assert!(!app.session.doc().unwrap().model.is_empty());
    let kept = state_of(&ctx);
    assert!(!kept.picking);

    // Esc during the pick reopens the dialog with the same state.
    let mut st2 = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st2.tab = Tab::Shape(Shape::Elbow);
    st2.elbow_n = 4;
    app.ui.dialog = None;
    assert!(start_placement(&mut app, &ctx, &mut st2));
    app.session.cancel();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog.as_deref(), Some("sheetmetal"));
    let kept = state_of(&ctx);
    assert!(!kept.picking);
    assert_eq!(kept.elbow_n, 4, "the edited values are kept");
}

#[test]
fn sheetmetal_menu_and_korean_labels_are_translated() {
    let app = app_new();
    let util = crate::menus::tree(&app).into_iter().find(|(m, _)| m == "Util").expect("Util menu").1;
    assert!(
        util.iter().any(|e| matches!(e, crate::menus::Entry::Item { label, id, .. } if label == "Sheet Metal Patterns..." && id == "sheetmetal")),
        "Util has Sheet Metal Patterns..."
    );
    assert_eq!(crate::i18n::tr_menu("ko", "Util"), "유틸");
    assert_eq!(crate::i18n::tr("ko", "Sheet Metal Patterns..."), "판금·제관 전개도...");
    assert_eq!(crate::i18n::tr("ko", "Sheet Metal Patterns"), "판금·제관 전개도");
    assert_eq!(crate::i18n::t("Sheet Metal Patterns..."), "Sheet Metal Patterns...", "English default");
    // Shape names.
    for (en, ko) in [
        ("Elbow", "엘보"),
        ("Cone", "원뿔"),
        ("Square to Round", "각마루"),
        ("Rectangular Hopper", "사각호퍼"),
        ("Eccentric Cone", "편심콘"),
        ("Screw", "스크류 일반"),
        ("Screw Divisions", "스크류 등분"),
        ("Sloped Hopper", "경사호퍼"),
        ("Pipe Insert", "파이프삽입"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "shape name {en}");
    }
    // Dialog labels.
    assert_eq!(crate::i18n::tr("ko", "KS Material Table"), "최신 KS 물성표");
    assert_eq!(crate::i18n::tr("ko", "Plate thickness t (mm)"), "판두께 t (mm)");
    assert_eq!(crate::i18n::tr("ko", "Mean diameter (neutral axis) correction"), "평균지름(중립축) 보정");
    assert_eq!(crate::i18n::tr("ko", "Divisions"), "등분 수");
    assert_eq!(crate::i18n::tr("ko", "Insert into Drawing"), "도면에 넣기");
    assert_eq!(crate::i18n::tr("ko", "Pick Point on Canvas"), "캔버스에서 위치 찍기");
    assert_eq!(crate::i18n::tr("ko", "Close"), "닫기");
    assert_eq!(crate::i18n::tr("ko", "Diameter D (mm)"), "직경 D (mm)");
    assert_eq!(crate::i18n::tr("ko", "Centre radius X (mm)"), "중심 반경 X (mm)");
    // Dimensions checkbox and its tooltip.
    assert_eq!(crate::i18n::tr("ko", "Include dimensions and coordinate table"), "치수·좌표표 포함");
    assert_eq!(
        crate::i18n::tr("ko", "Add overall dimensions, division pitch, station numbers and a mark-out coordinate table (layer SM_DIM)"),
        "전체 치수, 등분 간격, 스테이션 번호와 표시용 좌표표를 추가합니다 (도면층 SM_DIM)"
    );
}

#[test]
fn include_dims_checkbox_reaches_params_and_drawing_insertion() {
    let mut app = app_new();
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.tab = Tab::Shape(Shape::Elbow);
    assert!(st.include_dims, "dimensions are included by default");
    assert_eq!(st.params(false)["include_dims"], json!(true));
    st.include_dims = false;
    assert_eq!(st.params(true)["include_dims"], json!(false));
    // With the box unchecked no SM_DIM layer or dimension entities are created.
    assert!(insert_into_drawing(&mut app, &mut st), "insert without dims succeeded");
    let doc = app.session.doc().unwrap();
    assert!(doc.layer("SM_OUTLINE").is_some());
    assert!(doc.layer("SM_DIM").is_none(), "no SM_DIM layer with dimensions off");
    let h_texts = doc.model.iter().filter(|e| e.common.layer == "SM_TEXT").count();
    assert_eq!(h_texts, 3, "only the three elbow title labels (no dimension or table text)");

    // With the box checked the SM_DIM layer and the dimension entities are inserted.
    let mut app2 = app_new();
    let mut st2 = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app2));
    st2.tab = Tab::Shape(Shape::Elbow);
    assert!(insert_into_drawing(&mut app2, &mut st2));
    let doc2 = app2.session.doc().unwrap();
    assert!(doc2.layer("SM_DIM").is_some());
    assert!(doc2.model.iter().any(|e| e.common.layer == "SM_DIM"));
    assert!(doc2.model.iter().filter(|e| e.common.layer == "SM_TEXT").count() > 3);
}

#[test]
fn dialog_window_fits_the_screen_with_room_for_title_bar_and_bottom_buttons() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (w, h) in [(1920.0_f32, 1040.0_f32), (1366.0, 700.0), (1280.0, 680.0)] {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut app = app_new();
        open(&mut app);
        let mut open_flag = true;
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                dialog(&mut app, ui.ctx(), &mut open_flag);
            });
            out.textures_delta.clear();
        }
        assert!(open_flag, "{w}x{h}: dialog stays open");
        let rect = ctx.memory(|m| m.area_rect(egui::Id::unique("sheetmetal_window"))).unwrap_or_else(|| panic!("{w}x{h}: window rect"));
        assert!(rect.top() >= screen.top() - 0.5, "{w}x{h}: title bar stays on screen: {rect:?}");
        assert!(rect.bottom() <= screen.bottom() + 0.5, "{w}x{h}: bottom action bar stays on screen: {rect:?}");
        assert!(rect.left() >= screen.left() - 0.5 && rect.right() <= screen.right() + 0.5, "{w}x{h}: window stays on screen: {rect:?}");
        // The limits helper never asks for more than the content rect minus the margin, and the
        // dialog is the smaller default size (880×576 vs the earlier 1040×680) filling at most
        // 85% of the screen in either direction.
        let (constrain, max_size) = window_limits(&ctx);
        assert!(max_size.x <= constrain.width() && max_size.y <= constrain.height(), "{w}x{h}: limits within the content rect");
        assert!(
            max_size.x <= w * DIALOG_MAX_SCREEN_SHARE && max_size.y <= h * DIALOG_MAX_SCREEN_SHARE,
            "{w}x{h}: limits cap the dialog at 85% of the screen: {max_size:?}"
        );
        assert!(rect.width() <= DIALOG_DEFAULT_SIZE.x + 0.5, "{w}x{h}: smaller default width: {rect:?}");
        assert!(
            rect.width() <= w * DIALOG_MAX_SCREEN_SHARE && rect.height() <= h * DIALOG_MAX_SCREEN_SHARE,
            "{w}x{h}: dialog fills at most 85% of the screen: {rect:?}"
        );
    }
}

#[test]
fn opening_the_spring_dialog_cancels_a_running_sheetmetal_preview() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    let mut st = State::new(SHEETMETAL_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    app.ui.dialog = Some("sheetmetal".into());
    assert!(start_placement(&mut app, &ctx, &mut st));
    assert!(app.session.running.is_some(), "sheetmetal placement preview is running");
    // Switching to the spring dialog must clear the dangling canvas preview state.
    super::super::spring::open(&mut app);
    assert!(app.session.running.is_none(), "running sheetmetal placement cancelled when the spring dialog opens");
    assert_eq!(app.ui.dialog.as_deref(), Some("spring"));
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog.as_deref(), Some("spring"), "the old sheetmetal state must not reopen its dialog");
}

// ---------------------------------------------------------------------------------------------
// Finished-part dimension schematic tests
// ---------------------------------------------------------------------------------------------

/// Default labels (symbol, value) of every shape's finished-part schematic.
fn default_expected(shape: Shape) -> Vec<(&'static str, &'static str)> {
    match shape {
        Shape::Elbow => vec![("n", "3"), ("D", "200"), ("X", "300"), ("90°", "")],
        Shape::Cone => vec![("D1", "100"), ("D2", "200"), ("H", "150")],
        Shape::SquareToRound => vec![("H", "150"), ("H1", "300"), ("V1", "200"), ("H2", "150"), ("V2", "100"), ("d", "120")],
        Shape::RectHopper => vec![("H", "150"), ("H1", "300"), ("V1", "200"), ("H2", "120"), ("V2", "120"), ("X", "100"), ("Y", "80")],
        Shape::EccentricCone => vec![("D1", "100"), ("D2", "200"), ("H", "150"), ("x", "20"), ("y", "15")],
        Shape::Screw => vec![("id", "100"), ("od", "300"), ("p", "250"), ("L", "1000")],
        Shape::Sscrew => vec![("id", "100"), ("od", "300"), ("p", "200"), ("L", "1000"), ("n", "24")],
        Shape::SlopedHopper => vec![("H1", "80"), ("V1", "50"), ("H2", "50"), ("V2", "25"), ("h1", "100"), ("h2", "50"), ("x", "10"), ("y", "5")],
        Shape::PipeInsert => vec![("d", "10"), ("D", "30")],
    }
}

fn has_label(texts: &[String], symbol: &str, value: &str) -> bool {
    if symbol == "90°" {
        return texts.iter().any(|t| t.contains("90°"));
    }
    texts.iter().any(|t| t.contains(&format!("{symbol} = {value}")))
}

#[test]
fn finished_diagram_has_every_variable_with_its_live_value_for_all_nine_shapes() {
    for shape in SHAPES {
        let st = new_state(shape);
        let (sk, texts) = state_texts(shape, &st);
        assert_finite_sketch(&sk, shape.key());
        for (symbol, value) in default_expected(shape) {
            assert!(has_label(&texts, symbol, value), "{}: missing `{symbol} = {value}` in {texts:?}", shape.key());
        }
        // Every diagram also names the plate thickness t.
        assert!(texts.iter().any(|t| t.starts_with("t = 0")), "{}: thickness note in {texts:?}", shape.key());
        // Dimension text must match the input fields rather than stale copies.
        assert!(sk.dims.iter().all(|d| d.text.contains(" = ")), "{}", shape.key());
    }
}

#[test]
fn finished_diagram_labels_track_changed_inputs_immediately() {
    // Sloped hopper: the h1 / v1 symbols the user asked about follow their fields.
    let mut st = new_state(Shape::SlopedHopper);
    st.slope_hh1 = 123.5;
    st.slope_hh2 = 77.25;
    st.slope_v1 = 66.0;
    st.slope_h1 = 95.0;
    st.slope_h2 = 44.0;
    st.slope_v2 = 22.0;
    st.slope_x = 14.0;
    st.slope_y = 6.5;
    st.t = 3.0;
    let (sk, texts) = state_texts(Shape::SlopedHopper, &st);
    assert_finite_sketch(&sk, "sloped hopper live");
    for expected in ["h1 = 123.5", "h2 = 77.25", "V1 = 66", "H1 = 95", "H2 = 44", "V2 = 22", "x = 14", "y = 6.5", "t = 3"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "sloped hopper: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::Elbow);
    st.elbow_n = 5;
    st.elbow_d = 250.5;
    st.elbow_x = 410.0;
    let (_, texts) = state_texts(Shape::Elbow, &st);
    for expected in ["n = 5", "D = 250.5", "X = 410"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "elbow: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::Cone);
    st.cone_d1 = 55.0;
    st.cone_d2 = 180.0;
    st.cone_h = 220.0;
    let (_, texts) = state_texts(Shape::Cone, &st);
    for expected in ["D1 = 55", "D2 = 180", "H = 220"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "cone: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::SquareToRound);
    st.sq_h = 175.0;
    st.sq_h1 = 400.0;
    st.sq_v1 = 260.0;
    st.sq_h2 = 180.0;
    st.sq_v2 = 120.0;
    st.sq_d = 140.0;
    let (_, texts) = state_texts(Shape::SquareToRound, &st);
    for expected in ["H = 175", "H1 = 400", "V1 = 260", "H2 = 180", "V2 = 120", "d = 140"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "square-to-round: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::RectHopper);
    st.hop_h = 210.0;
    st.hop_h1 = 360.0;
    st.hop_v1 = 240.0;
    st.hop_h2 = 120.0;
    st.hop_v2 = 90.0;
    st.hop_x = 150.0;
    st.hop_y = 130.0;
    let (_, texts) = state_texts(Shape::RectHopper, &st);
    for expected in ["H = 210", "H1 = 360", "V1 = 240", "H2 = 120", "V2 = 90", "X = 150", "Y = 130"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "rect hopper: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::EccentricCone);
    st.ecc_d1 = 90.0;
    st.ecc_d2 = 240.0;
    st.ecc_h = 185.0;
    st.ecc_x = -25.0;
    st.ecc_y = 30.0;
    let (_, texts) = state_texts(Shape::EccentricCone, &st);
    for expected in ["D1 = 90", "D2 = 240", "H = 185", "x = -25", "y = 30"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "eccentric cone: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::Screw);
    st.screw_id = 80.0;
    st.screw_od = 280.0;
    st.screw_p = 310.0;
    st.screw_l = 1250.0;
    let (_, texts) = state_texts(Shape::Screw, &st);
    for expected in ["id = 80", "od = 280", "p = 310", "L = 1250"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "screw: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::Sscrew);
    st.sscrew_id = 85.0;
    st.sscrew_od = 310.0;
    st.sscrew_p = 190.0;
    st.sscrew_l = 950.0;
    st.divisions = 32;
    let (_, texts) = state_texts(Shape::Sscrew, &st);
    for expected in ["id = 85", "od = 310", "p = 190", "L = 950", "n = 32"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "sscrew: missing {expected:?} in {texts:?}");
    }

    let mut st = new_state(Shape::PipeInsert);
    st.pipe_d = 12.0;
    st.pipe_big_d = 48.0;
    let (_, texts) = state_texts(Shape::PipeInsert, &st);
    for expected in ["d = 12", "D = 48"] {
        assert!(texts.iter().any(|t| t.contains(expected)), "pipe insert: missing {expected:?} in {texts:?}");
    }
}

/// Assign `v` to every numeric input the given shape's schematic reads.
fn poison_shape(st: &mut State, shape: Shape, v: f64) {
    st.t = v;
    match shape {
        Shape::Elbow => {
            st.elbow_n = 3;
            st.elbow_d = v;
            st.elbow_x = v;
        }
        Shape::Cone => {
            st.cone_d1 = v;
            st.cone_d2 = v;
            st.cone_h = v;
        }
        Shape::SquareToRound => {
            st.sq_h = v;
            st.sq_h1 = v;
            st.sq_v1 = v;
            st.sq_h2 = v;
            st.sq_v2 = v;
            st.sq_d = v;
        }
        Shape::RectHopper => {
            st.hop_h = v;
            st.hop_h1 = v;
            st.hop_v1 = v;
            st.hop_h2 = v;
            st.hop_v2 = v;
            st.hop_x = v;
            st.hop_y = v;
        }
        Shape::EccentricCone => {
            st.ecc_d1 = v;
            st.ecc_d2 = v;
            st.ecc_h = v;
            st.ecc_x = v;
            st.ecc_y = v;
        }
        Shape::Screw => {
            st.screw_id = v;
            st.screw_od = v;
            st.screw_p = v;
            st.screw_l = v;
        }
        Shape::Sscrew => {
            st.sscrew_id = v;
            st.sscrew_od = v;
            st.sscrew_p = v;
            st.sscrew_l = v;
        }
        Shape::SlopedHopper => {
            st.slope_h1 = v;
            st.slope_v1 = v;
            st.slope_h2 = v;
            st.slope_v2 = v;
            st.slope_hh1 = v;
            st.slope_hh2 = v;
            st.slope_x = v;
            st.slope_y = v;
        }
        Shape::PipeInsert => {
            st.pipe_d = v;
            st.pipe_big_d = v;
        }
    }
}

#[test]
fn finished_diagram_is_total_for_zero_negative_huge_and_non_finite_inputs() {
    for shape in SHAPES {
        for v in [0.0_f64, -50.0, 1.0e-9, 1.0e9, 1.0e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut st = new_state(shape);
            poison_shape(&mut st, shape, v);
            let (sk, texts) = state_texts(shape, &st);
            assert_finite_sketch(&sk, &format!("{} v={v}", shape.key()));
            assert!(!texts.is_empty(), "{}: labels for v={v}", shape.key());
        }
        // Equal diameters (the usual invalid pair) still give a drawable outline for every
        // shape that compares them.
        let mut st = new_state(shape);
        st.cone_d1 = 150.0;
        st.cone_d2 = 150.0;
        st.ecc_d1 = 150.0;
        st.ecc_d2 = 150.0;
        st.screw_id = 150.0;
        st.screw_od = 150.0;
        st.sscrew_id = 150.0;
        st.sscrew_od = 150.0;
        st.pipe_d = 30.0;
        st.pipe_big_d = 30.0;
        let (sk, _) = state_texts(shape, &st);
        assert_finite_sketch(&sk, &format!("{} equal dimensions", shape.key()));
    }
    // The elbow piece count: minimum and maximum (mitre joints are capped for drawing).
    for n in [2_u32, 3, 1000] {
        let mut st = new_state(Shape::Elbow);
        st.elbow_n = n;
        let (sk, texts) = state_texts(Shape::Elbow, &st);
        assert_finite_sketch(&sk, &format!("elbow n={n}"));
        assert!(texts.iter().any(|t| t == &format!("n = {n}")));
        assert!(sk.paths.iter().filter(|p| p.kind == diagram::SkLine::Thin).count() <= 24);
    }
    // Screw with an extreme length/pitch ratio caps the displayed turns.
    let mut st = new_state(Shape::Screw);
    st.screw_l = 1.0e6;
    st.screw_p = 1.0;
    let (sk, _) = state_texts(Shape::Screw, &st);
    assert_finite_sketch(&sk, "screw extreme turns");
    assert!(sk.paths.iter().map(|p| p.pts.len()).sum::<usize>() < 5000);
}

fn painted_text(shapes: &[egui::epaint::ClippedShape]) -> String {
    fn walk(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    for clipped in shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Render the dialog twice (windows fade in) and return the painted text of the last pass.
fn render_dialog_text(ctx: &egui::Context, app: &mut CadApp, open_flag: &mut bool, input: egui::RawInput) -> String {
    let mut text = String::new();
    for _ in 0..2 {
        let mut out = ctx.run_ui(input.clone(), |ui| {
            dialog(app, ui.ctx(), open_flag);
        });
        text = painted_text(&out.shapes);
        out.textures_delta.clear();
    }
    text
}

#[test]
fn preview_tab_switcher_defaults_to_flat_pattern_and_keeps_its_choice_across_shapes() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);
    let mut open_flag = true;
    let text = render_dialog_text(&ctx, &mut app, &mut open_flag, Default::default());
    assert!(text.contains("Flat Pattern"), "preview tabs are shown: {text}");
    assert!(text.contains("Finished Part Diagram"), "second preview tab is shown: {text}");
    assert_eq!(state_of(&ctx).preview_view, PreviewView::Flat, "the flat pattern preview is the default");
    assert!(open_flag);

    // Switch to the finished-part diagram on the sloped hopper: the labels show h1 / v1.
    let mut st = dialog_state(&app, Shape::SlopedHopper);
    st.preview_view = PreviewView::Finished;
    set_temp(&ctx, STATE_KEY, st);
    let text = render_dialog_text(&ctx, &mut app, &mut open_flag, Default::default());
    for expected in ["H1 = 80", "V1 = 50", "h1 = 100", "h2 = 50", "x = 10", "y = 5", "t = 0"] {
        assert!(text.contains(expected), "finished diagram shows {expected:?}: {text}");
    }
    assert_eq!(state_of(&ctx).preview_view, PreviewView::Finished);

    // Switching the shape keeps the finished-part preview tab.
    let mut st = state_of(&ctx);
    st.tab = Tab::Shape(Shape::Cone);
    set_temp(&ctx, STATE_KEY, st);
    let text = render_dialog_text(&ctx, &mut app, &mut open_flag, Default::default());
    for expected in ["D1 = 100", "D2 = 200", "H = 150"] {
        assert!(text.contains(expected), "cone finished diagram after shape switch shows {expected:?}: {text}");
    }
    assert_eq!(state_of(&ctx).preview_view, PreviewView::Finished, "tab choice survives a shape switch");
    assert!(open_flag);
}

#[test]
fn finished_diagram_still_draws_for_invalid_dimensions_with_the_error_below() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);
    let mut st = dialog_state(&app, Shape::Cone);
    st.cone_d1 = 300.0;
    let err = match st.input().compute() {
        Err(e) => e,
        Ok(_) => panic!("D1 larger than D2 must be invalid"),
    };
    st.preview_view = PreviewView::Finished;
    set_temp(&ctx, STATE_KEY, st);
    let mut open_flag = true;
    let text = render_dialog_text(&ctx, &mut app, &mut open_flag, Default::default());
    assert!(text.contains("D1 = 300"), "diagram still shows the typed value: {text}");
    assert!(text.contains("D2 = 200"));
    assert!(text.contains(err.as_str()), "the validation message stays visible: {text}");
}

#[test]
fn finished_diagram_labels_stay_inside_the_preview_and_never_overlap() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    for shape in SHAPES {
        let mut st = dialog_state(&app, shape);
        st.preview_view = PreviewView::Finished;
        set_temp(&ctx, STATE_KEY, st);
        let mut open_flag = true;
        let mut out = None;
        for _ in 0..2 {
            let mut pass = ctx.run_ui(input.clone(), |ui| {
                dialog(&mut app, ui.ctx(), &mut open_flag);
            });
            pass.textures_delta.clear();
            out = Some(pass);
        }
        let out = out.unwrap();
        // Collect the diagram value labels (they contain " = ") and the angle label.
        let mut labels: Vec<(String, egui::Rect, egui::Rect)> = Vec::new();
        fn collect(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    let text = t.galley.text();
                    if text.contains(" = ") || text == "90°" {
                        out.push((text.to_string(), shape.visual_bounding_rect(), clip));
                    }
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        collect(s, clip, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect(&clipped.shape, clipped.clip_rect, &mut labels);
        }
        let expected = default_expected(shape).len();
        assert!(labels.len() >= expected, "{}: only {} diagram labels in {:?}", shape.key(), labels.len(), labels);
        for (text, rect, clip) in &labels {
            assert!(clip.contains_rect(rect.expand(0.5)), "{}: label {text:?} {rect:?} is clipped by {clip:?}", shape.key());
        }
        for (i, (ta, ra, _)) in labels.iter().enumerate() {
            for (tb, rb, _) in labels.iter().skip(i + 1) {
                assert!(!ra.intersects(*rb), "{}: label {ta:?} {ra:?} overlaps {tb:?} {rb:?}", shape.key());
            }
        }
        assert!(open_flag);
    }
}

#[test]
fn finished_diagram_tab_labels_are_translated() {
    assert_eq!(crate::i18n::tr("ko", "Flat Pattern"), "전개도");
    assert_eq!(crate::i18n::tr("ko", "Finished Part Diagram"), "완제품 치수 도식");
    assert_eq!(crate::i18n::tr("ko", "Live 2D flat pattern development"), "실시간 2D 전개도");
    assert_eq!(
        crate::i18n::tr("ko", "Finished part schematic showing each dimension symbol and its current value"),
        "완제품 치수 기호와 현재 값을 표시한 도식"
    );
    assert_eq!(crate::i18n::tr("zh", "Flat Pattern"), "展开图");
    assert_eq!(crate::i18n::tr("zh", "Finished Part Diagram"), "成品尺寸示意图");
    assert_eq!(crate::i18n::tr("en", "Flat Pattern"), "Flat Pattern");
}

/// Centre of the first painted text equal to `needle` in the output shapes.
fn painted_text_center(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect().center()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|c| walk(&c.shape, needle))
}

#[test]
fn clicking_the_preview_tabs_switches_the_painted_preview() {
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    let base = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut open_flag = true;
    let frame = |ctx: &egui::Context, app: &mut CadApp, open_flag: &mut bool, input: egui::RawInput| {
        let mut out = ctx.run_ui(input, |ui| {
            dialog(app, ui.ctx(), open_flag);
        });
        out.textures_delta.clear();
        out
    };
    let _ = frame(&ctx, &mut app, &mut open_flag, base.clone());
    let mut out = frame(&ctx, &mut app, &mut open_flag, base.clone());
    let flat = painted_text(&out.shapes);
    assert!(flat.contains("Flat Pattern") && flat.contains("Finished Part Diagram"));
    assert!(!flat.contains("D = 200"), "the flat pattern preview is the default: {flat}");

    // Click the second tab with a real pointer press and release at its painted label.
    let pos = painted_text_center(&out.shapes, "Finished Part Diagram").expect("the finished tab is painted");
    let modifiers = egui::Modifiers::NONE;
    let _ = frame(
        &ctx,
        &mut app,
        &mut open_flag,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers },
            ],
            ..Default::default()
        },
    );
    let _ = frame(
        &ctx,
        &mut app,
        &mut open_flag,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers }],
            ..Default::default()
        },
    );
    let mut finished = String::new();
    for _ in 0..2 {
        out = frame(&ctx, &mut app, &mut open_flag, base.clone());
        finished = painted_text(&out.shapes);
    }
    for expected in ["D = 200", "X = 300", "n = 3", "90°", "t = 0"] {
        assert!(finished.contains(expected), "finished preview shows {expected:?}: {finished}");
    }
    assert_eq!(state_of(&ctx).preview_view, PreviewView::Finished);

    // And back to the flat pattern.
    let pos = painted_text_center(&out.shapes, "Flat Pattern").expect("the flat tab is painted");
    let _ = frame(
        &ctx,
        &mut app,
        &mut open_flag,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers },
            ],
            ..Default::default()
        },
    );
    let _ = frame(
        &ctx,
        &mut app,
        &mut open_flag,
        egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers }],
            ..Default::default()
        },
    );
    let mut flat_again = String::new();
    for _ in 0..2 {
        out = frame(&ctx, &mut app, &mut open_flag, base.clone());
        flat_again = painted_text(&out.shapes);
    }
    assert!(!flat_again.contains("n = 3"), "the flat preview is back: {flat_again}");
    assert_eq!(state_of(&ctx).preview_view, PreviewView::Flat);
}

/// With `CADCRAFT_SHEETMETAL_SHOTS=<directory>`, pictures of every finished-part diagram at
/// the preview pane's size for a visual check (not run otherwise).
#[test]
fn pictures_of_the_finished_diagrams() {
    let Some(directory) = std::env::var_os("CADCRAFT_SHEETMETAL_SHOTS").map(std::path::PathBuf::from) else { return };
    let _serial = DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(&directory).unwrap();
    use egui_kittest::Harness;
    for shape in SHAPES {
        let sk = diagram::sketch(shape, &new_state(shape));
        let mut h = Harness::builder().with_size(egui::vec2(520.0, 400.0)).with_context_setup(crate::framework::install_headless).wgpu().build_ui(
            move |ui| {
                crate::theme::apply(ui.ctx(), egui::Theme::Dark, false);
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    draw_sketch(ui, &sk, 400.0);
                });
            },
        );
        h.run_steps(3);
        h.render().unwrap().save(directory.join(format!("diagram-{}.png", shape.key()))).unwrap();
    }
}
