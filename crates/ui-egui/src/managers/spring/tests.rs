use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;
use cadcraft_engine::cmd::spring::parse_input;
use serde_json::Value;

fn app_new() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn state_of(ctx: &egui::Context) -> State {
    temp::<State>(ctx, STATE_KEY).expect("dialog state stored")
}

fn render_dialog(app: &mut CadApp) {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    open(app);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag, "dialog stays open");
}

#[test]
fn spring_route_opens_the_dialog_and_draws_headlessly() {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();

    // Typed SPRING / CSPRING without parameters opens the dialog.
    assert!(super::super::route(&mut app, "spring", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("spring"));
    app.ui.dialog = None;
    assert!(super::super::route(&mut app, "cspring", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("spring"));

    // JSON parameters are left to the engine command (never routed to the dialog).
    let params = json!({ "material": "swp_b", "d": 2, "D": 20, "Na": 10, "L": 80 });
    assert!(super::super::route(&mut app, "spring", &params).is_none());

    open(&mut app);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
    let st = state_of(&ctx);
    assert_eq!(st.material, Material::SwpB);
    assert_eq!(st.stage_count, MAX_STAGES);
    let res = compute(&st.input()).expect("default case computes");
    assert_eq!(res.verdict, Verdict::Ok, "default state is OK: {:?}", res.checks);
    assert!(res.stages.len() == MAX_STAGES);
    assert!(app.ui.dialog.as_deref() == Some("spring"));
}

#[test]
fn materials_stress_modes_and_the_params_round_trip_match_the_engine() {
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), None);
    assert_eq!(st.d, 2.0);
    assert!((st.g_mpa - 78_500.0).abs() < 1e-9);
    assert!((st.sigma_b_mpa - 2010.0).abs() < 1e-9);

    // Changing the material applies its preset G and σb(d); editing d re-applies the preset.
    st.material = Material::Pbw;
    st.apply_preset();
    assert!((st.g_mpa - 42_200.0).abs() < 1e-9, "PBW G = 42.2 GPa");
    assert!((st.sigma_b_mpa - 750.0).abs() < 1e-9, "PBW σb");
    st.material = Material::Sus304Wpb;
    st.d = 2.8;
    st.apply_preset();
    assert!((st.g_mpa - 68_500.0).abs() < 1e-9, "SUS304-WPB G = 68.5 GPa");
    assert!((st.sigma_b_mpa - 1_763.333_3).abs() < 1e-3, "SUS304 σb at Ø2.8");
    st.material = Material::SwpB;
    st.d = 3.2;
    st.apply_preset();
    assert!((st.sigma_b_mpa - 1860.0).abs() < 1e-9, "SWP-B σb at Ø3.2");

    // Static / dynamic / direct-allowable modes reach the engine through `input()`.
    st.d = 2.0;
    st.apply_preset();
    st.stress_mode = StressMode::Dynamic;
    st.stress_ratio = 0.30;
    assert!((compute(&st.input()).unwrap().tau_allow_mpa - 603.0).abs() < 1e-9);
    st.stress_mode = StressMode::Custom;
    st.tau_allow_custom = 500.0;
    assert!((compute(&st.input()).unwrap().tau_allow_mpa - 500.0).abs() < 1e-9);

    // Manual G and σb edits override the preset.
    let mut edited = State::new(SPRING_GEN.load(Ordering::Relaxed), None);
    edited.material = Material::Custom;
    edited.g_mpa = 75_000.0;
    edited.sigma_b_mpa = 1800.0;
    edited.stress_mode = StressMode::Static;
    edited.stress_ratio = 0.45;
    let res = compute(&edited.input()).unwrap();
    assert!((res.tau_allow_mpa - 810.0).abs() < 1e-9);

    // The dialog's JSON params parse back to the same engine input and results.
    edited.at_x = 12.5;
    edited.at_y = -4.0;
    let params = edited.params(false);
    let from_params = parse_input(&params).expect("dialog params parse");
    let a = compute(&edited.input()).unwrap();
    let b = compute(&from_params).unwrap();
    assert!((a.index - b.index).abs() < 1e-12 && (a.rate_n_mm - b.rate_n_mm).abs() < 1e-12);
    assert!((a.tau_allow_mpa - b.tau_allow_mpa).abs() < 1e-12);
    assert_eq!(a.stages.len(), b.stages.len());
    for (x, y) in a.stages.iter().zip(b.stages.iter()) {
        assert!((x.load_n - y.load_n).abs() < 1e-9 && (x.shear_mpa - y.shear_mpa).abs() < 1e-9);
    }
    assert_eq!(edited.params(true)["at"], json!([12.5, -4.0]));

    // Old sheet material name and the SUS304 correction survive the dialog → params → engine path.
    let mut sts = State::new(SPRING_GEN.load(Ordering::Relaxed), None);
    sts.material = Material::Sus304Wpb;
    sts.d = 2.8;
    sts.mean_d = 16.2;
    sts.n_active = 10.0;
    sts.n_total = 12.0;
    sts.free_length = 69.5;
    sts.apply_preset();
    sts.stages = [58.38, 56.84, 54.44, 48.26, 43.93];
    sts.auto_stages = false;
    let p = sts.params(false);
    let res = compute(&parse_input(&p).unwrap()).unwrap();
    assert_eq!(res.verdict, Verdict::Warn, "L/D 4.29 → 주의");
}

#[test]
fn insert_button_action_inserts_the_spring_and_reports_invalid_dimensions() {
    let mut app = app_new();
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.at_x = 25.0;
    st.at_y = -10.0;
    assert!(insert_into_drawing(&mut app, &mut st), "insert succeeded");
    assert!(st.error.is_none());
    assert!(!app.session.doc().unwrap().model.is_empty());
    let layers: Vec<&str> = app.session.doc().unwrap().layers.iter().map(|l| l.name.as_str()).collect();
    for name in ["SPRING_OUTLINE", "SPRING_DIM", "SPRING_CENTER", "SPRING_TEXT"] {
        assert!(layers.contains(&name), "layer {name} created");
    }

    // Invalid geometry (mean diameter not above the wire diameter): stays open with a message
    // and inserts nothing more.
    let before = app.session.doc().unwrap().model.iter().count();
    let mut st_bad = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st_bad.mean_d = 2.0;
    assert!(!insert_into_drawing(&mut app, &mut st_bad));
    assert!(st_bad.error.as_deref().is_some_and(|e| e.contains("평균지름")), "{:?}", st_bad.error);
    assert_eq!(app.session.doc().unwrap().model.iter().count(), before);
}

#[test]
fn pick_point_hides_the_dialog_and_inserts_on_the_clicked_point() {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    app.ui.dialog = Some("spring".into());
    assert!(start_placement(&mut app, &ctx, &mut st));
    assert_eq!(app.ui.dialog, None, "hidden while picking");
    assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("spring"));

    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "still picking");
    app.session.input(cadcraft_engine::Input::Point(Vec2::new(7.0, 8.0))).unwrap();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "inserted: the dialog stays closed");
    assert!(!app.session.doc().unwrap().model.is_empty());
    let kept = state_of(&ctx);
    assert!(!kept.picking);

    // Esc during the pick reopens the dialog with the same state.
    let mut st2 = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st2.mean_d = 24.0;
    app.ui.dialog = None;
    assert!(start_placement(&mut app, &ctx, &mut st2));
    app.session.cancel();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog.as_deref(), Some("spring"));
    let kept = state_of(&ctx);
    assert!(!kept.picking);
    assert_eq!(kept.mean_d, 24.0, "the edited values are kept");
}

#[test]
fn every_verdict_renders_in_the_dialog() {
    // OK: the default state.
    let mut app = app_new();
    render_dialog(&mut app);

    // 주의: small spring index C = 3.
    let mut warn_app = app_new();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    open(&mut warn_app);
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&warn_app));
    st.mean_d = 6.0;
    st.auto_stages = false;
    st.stages[0] = 78.0;
    st.stage_count = 1;
    assert_eq!(compute(&st.input()).unwrap().verdict, Verdict::Warn);
    set_temp(&ctx, STATE_KEY, st);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut warn_app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);

    // NG: dynamic limit exceeded.
    let mut ng_app = app_new();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    open(&mut ng_app);
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&ng_app));
    st.stress_mode = StressMode::Dynamic;
    st.stress_ratio = 0.30;
    st.auto_stages = false;
    st.stages[0] = 35.0;
    st.stage_count = 1;
    assert_eq!(compute(&st.input()).unwrap().verdict, Verdict::Ng);
    set_temp(&ctx, STATE_KEY, st);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut ng_app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
}

#[test]
fn spring_menu_was_removed_from_util_and_korean_labels_are_translated() {
    let app = app_new();
    let util = crate::menus::tree(&app).into_iter().find(|(m, _)| m == "Util").expect("Util menu").1;
    // v5.15: the spring calculator now lives in the KSCALC `스프링` tab (with the `상세 도면` button
    // that opens this SPRING dialog); the duplicate Util ▸ Compression Spring... entry was removed.
    assert!(
        !util.iter().any(|e| matches!(e, crate::menus::Entry::Item { label, id, .. } if label == "Compression Spring..." || id == "spring")),
        "Util no longer lists Compression Spring..."
    );
    let calc = crate::menus::tree(&app);
    assert!(
        calc.iter().all(|(_, entries)| !entries.iter().any(|e| matches!(e, crate::menus::Entry::Item { id, .. } if id == "spring"))),
        "no top-level menu lists the spring command"
    );
    assert_eq!(crate::i18n::tr_menu("ko", "Util"), "유틸");
    assert_eq!(crate::i18n::tr("ko", "Compression Spring..."), "압축 스프링 설계·계산기...");
    assert_eq!(crate::i18n::tr("ko", "Compression Spring"), "압축 스프링 설계·계산기");
    assert_eq!(crate::i18n::t("Compression Spring..."), "Compression Spring...", "English default");
    // Material names.
    for (en, ko) in [
        ("SWP-B (Piano wire B)", "SWP-B (피아노선 B종)"),
        ("SWP-A (Piano wire A)", "SWP-A (피아노선 A종)"),
        ("SWC (Hard-drawn wire)", "SWC (경강선)"),
        ("SUS304-WPB (Stainless spring wire)", "SUS304-WPB (스테인리스 스프링강선)"),
        ("SUP9 (Alloy spring steel)", "SUP9 (스프링강)"),
        ("SUP10 (Alloy spring steel)", "SUP10 (스프링강)"),
        ("PBW (Phosphor bronze)", "PBW (인청동선)"),
        ("User defined", "사용자 지정"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "material name {en}");
    }
    // Dialog labels.
    for (en, ko) in [
        ("Material", "재질"),
        ("Wire diameter d (mm)", "선경 d (mm)"),
        ("Outer diameter D2 (mm)", "외경 D2 (mm)"),
        ("Mean diameter D (mm)", "평균지름 D (mm)"),
        ("Inner diameter D1 (mm)", "내경 D1 (mm)"),
        ("Effective turns Na", "유효권수 Na"),
        ("Total turns Nt", "총권수 Nt"),
        ("Free length L (mm)", "자유장 L (mm)"),
        ("Ground ends", "양단 연마"),
        ("Stress condition", "허용응력 조건"),
        ("Load stages", "하중 단계"),
        ("Overall verdict", "종합 판정"),
        ("Design checks", "설계 검사"),
        ("Spring Preview", "스프링 미리보기"),
        ("Drawing view", "도면 보기"),
        ("Side view (external)", "외형도"),
        ("Half section (KS)", "반단면도 (KS)"),
        ("Insert into Drawing", "도면에 넣기"),
        ("Pick Point on Canvas", "캔버스에서 위치 찍기"),
        ("Close", "닫기"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "dialog label {en}");
    }
    // Chinese menu/command label for the completeness test.
    assert_eq!(crate::i18n::tr("zh", "Compression Spring..."), "压缩弹簧设计·计算器...");
}

#[test]
fn results_label_and_ground_ends_help_are_translated_to_korean() {
    assert_eq!(crate::i18n::tr("ko", "Results"), "계산 결과");
    assert_eq!(
        crate::i18n::tr("ko", "Flatten the end coils (ground ends: theoretical Hs = Nt·d; calculated and drawn conservatively as (Nt+1)·d)"),
        "양단을 연마해 평탄하게 함 (양단 연마 시 이론 밀착장 Hs = Nt·d, 계산·표시는 보수적으로 (Nt+1)·d 적용)"
    );
    // The engine draws Hs consistently with the checked ground-ends state.
    let st = State::new(SPRING_GEN.load(Ordering::Relaxed), None);
    assert!(st.ground_ends);
    let res = compute(&st.input()).unwrap();
    assert!(res.drawing.labels.iter().any(|l| l.text == "Hs=26"), "labels: {:?}", res.drawing.labels);
    assert!(res.drawing.labels.iter().any(|l| l.text == "연마 Nt·d=24"), "labels: {:?}", res.drawing.labels);
}

#[test]
fn view_mode_round_trips_through_the_dialog_params_and_renders_both_views() {
    let app = app_new();
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    assert_eq!(st.view_mode, SpringView::Side);
    assert_eq!(st.params(true)["view_mode"], json!("side"));
    st.view_mode = SpringView::HalfSection;
    assert_eq!(st.params(false)["view_mode"], json!("half_section"));
    let parsed = parse_input(&st.params(false)).expect("params parse");
    assert_eq!(parsed.view_mode, SpringView::HalfSection);
    let res = compute(&parsed).expect("half section computes");
    assert_eq!(res.view_mode, SpringView::HalfSection);
    assert!(res.drawing.labels.iter().any(|l| l.text == "ØD2=22"));
    assert!(res.drawing.labels.iter().any(|l| l.text == "d=2"));
    assert!(!res.drawing.dims.is_empty());

    // Both views paint headlessly in the dialog without panicking.
    for view in [SpringView::Side, SpringView::HalfSection] {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = app_new();
        open(&mut app);
        let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        st.view_mode = view;
        set_temp(&ctx, STATE_KEY, st);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag);
        let kept = state_of(&ctx);
        assert_eq!(kept.view_mode, view);
    }
}

#[test]
fn spring_dialog_window_fits_the_screen_with_room_for_title_bar_and_bottom_buttons() {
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
        let rect = ctx.memory(|m| m.area_rect(egui::Id::unique("spring_window"))).unwrap_or_else(|| panic!("{w}x{h}: window rect"));
        assert!(rect.top() >= screen.top() - 0.5, "{w}x{h}: title bar stays on screen: {rect:?}");
        assert!(rect.bottom() <= screen.bottom() + 0.5, "{w}x{h}: bottom action bar stays on screen: {rect:?}");
        assert!(rect.left() >= screen.left() - 0.5 && rect.right() <= screen.right() + 0.5, "{w}x{h}: window stays on screen: {rect:?}");
        // The limits helper never asks for more than the content rect minus the margin, and the
        // dialog is the smaller default size (952×612 vs the earlier 1120×720) filling at most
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
fn opening_the_sheetmetal_dialog_cancels_a_running_spring_preview() {
    let _serial = super::super::sheetmetal::DIALOG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    let mut st = State::new(SPRING_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    app.ui.dialog = Some("spring".into());
    assert!(start_placement(&mut app, &ctx, &mut st));
    assert!(app.session.running.is_some());
    super::super::sheetmetal::open(&mut app);
    assert!(app.session.running.is_none(), "running spring placement cancelled when the sheetmetal dialog opens");
    assert_eq!(app.ui.dialog.as_deref(), Some("sheetmetal"));
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog.as_deref(), Some("sheetmetal"));
}
