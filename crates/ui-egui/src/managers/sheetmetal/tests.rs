use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;
use serde_json::Value;

fn app_new() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn state_of(ctx: &egui::Context) -> State {
    temp::<State>(ctx, STATE_KEY).expect("dialog state stored")
}

#[test]
fn sheetmetal_route_opens_the_dialog_and_draws_headlessly() {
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
}
