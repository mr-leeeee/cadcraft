use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;

/// Serialises the tests: `KS_PARTS_GEN` is process-wide, so a parallel `open()` in one test
/// would bump the generation another test's stored state carries.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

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
fn ksparts_route_opens_the_dialog_and_draws_headlessly() {
    let _g = lock();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    assert!(super::super::route(&mut app, "ksparts", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("ksparts"));
    app.ui.dialog = None;
    assert!(super::super::route(&mut app, "kspart", &Value::Null).is_some());
    assert_eq!(app.ui.dialog.as_deref(), Some("ksparts"));
    // JSON parameters are left to the engine command.
    assert!(super::super::route(&mut app, "ksparts", &json!({ "kind": "hex_nut", "size": "M12" })).is_none());

    open(&mut app);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
    let st = state_of(&ctx);
    assert_eq!(st.category, Category::Fastener);
    assert_eq!(st.kind, PartKind::HexBoltPartial);
    assert_eq!(st.series, Series::Ks);
    assert_eq!(st.size, "M12");
    assert_eq!(st.mode, InsertMode::Single);
    assert_eq!(st.length, 30.0, "default length of M12 is 30 mm");
    let p = compute_state(&st).expect("default state computes");
    assert_eq!(preview_verdict(&p), Verdict::Ok);
    assert!(preview_summary(&p).iter().any(|s| s.contains("KS B 1002 부속서")));
    assert_eq!(st.params()["kind"], json!("hex_bolt_partial"));
    assert_eq!(st.params()["series"], json!("ks"));
    assert!(st.params().get("T").is_none(), "single mode sends no T");

    // The H-beam tab computes and renders too.
    let mut hb = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    hb.category = Category::HBeam;
    set_temp(&ctx, STATE_KEY, hb);
    let mut open_flag = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        dialog(&mut app, ui.ctx(), &mut open_flag);
    });
    out.textures_delta.clear();
    assert!(open_flag);
    let kept = state_of(&ctx);
    assert_eq!(kept.category, Category::HBeam);
    let p = compute_state(&kept).expect("hbeam computes");
    assert!(preview_summary(&p).iter().any(|s| s.contains("단위중량 49.9 kg/m")));
}

#[test]
fn series_and_kind_changes_normalize_size_and_show_ks_vs_iso_widths() {
    let _g = lock();
    let app = app_new();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.size = "M10".into();
    let ks = compute_state(&st).unwrap();
    assert!(preview_summary(&ks).iter().any(|s| s.contains("s 17")), "KS annex M10 s=17: {:?}", preview_summary(&ks));
    st.series = Series::Iso;
    st.normalize_fastener();
    let iso = compute_state(&st).unwrap();
    assert!(preview_summary(&iso).iter().any(|s| s.contains("s 16")), "ISO M10 s=16: {:?}", preview_summary(&iso));
    assert_eq!(st.params()["series"], json!("iso"));

    // ISO-only size M33 falls back to a KS size that exists.
    st.series = Series::Iso;
    st.kind = PartKind::HexBoltFull;
    st.size = "M33".into();
    st.series = Series::Ks;
    st.normalize_fastener();
    assert!(st.sizes().contains(&st.size.as_str()), "size {} exists in KS", st.size);

    // Full-thread bolt M22: KS 32 vs ISO 34, and the length resets to the default for the size.
    st.kind = PartKind::HexBoltFull;
    st.series = Series::Ks;
    st.size = "M22".into();
    st.normalize_fastener();
    assert_eq!(st.length, 55.0, "default length = ceil(2.5·22 / 5)·5");
    let k22 = compute_state(&st).unwrap();
    assert!(preview_summary(&k22).iter().any(|s| s.contains("s 32")));
    st.series = Series::Iso;
    st.normalize_fastener();
    let i22 = compute_state(&st).unwrap();
    assert!(preview_summary(&i22).iter().any(|s| s.contains("s 34")));
}

#[test]
fn set_mode_toggle_plate_thickness_and_missing_parts_behaviour() {
    let _g = lock();
    let app = app_new();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    assert_eq!(min_set_length(st.kind, st.series, &st.size, st.plate_t), Some(38.5));
    st.mode = InsertMode::Set;
    assert_eq!(st.params()["mode"], json!("set"));
    assert_eq!(st.params()["T"], json!(20.0));
    // The default 30 mm length is too short for T=20; choosing the set raises it to 40 mm (≥ 38.5).
    assert_eq!(preview_verdict(&compute_state(&st).unwrap()), Verdict::Ng);
    st.bump_length_for_set();
    assert_eq!(st.length, 40.0);
    let ok = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&ok), Verdict::Ok);
    assert!(preview_summary(&ok).iter().any(|s| s.contains("최소 권장 L 38.5")));
    // A short bolt warns, a much shorter one is NG.
    st.length = 37.0;
    assert_eq!(preview_verdict(&compute_state(&st).unwrap()), Verdict::Warn);
    st.length = 34.0;
    let ng = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&ng), Verdict::Ng);
    assert!(preview_parts(&ng).2.iter().any(|c| c.verdict == Verdict::Ng));
    // T = 0 is refused by the engine and the dialog state surfaces it as an Err.
    st.plate_t = 0.0;
    assert!(compute_state(&st).is_err());

    // M42 has no plain washer: set mode is unavailable and normalization leaves set mode.
    st.plate_t = 20.0;
    st.mode = InsertMode::Set;
    st.size = "M42".into();
    st.length = 100.0;
    st.normalize_fastener();
    assert_eq!(st.mode, InsertMode::Single, "M42 cannot build a set");
    assert_eq!(set_missing(PartKind::HexBoltPartial, Series::Ks, "M42"), vec!["평와샤"]);
    // Non-bolt kinds never send set mode.
    st.kind = PartKind::HexNut;
    st.normalize_fastener();
    assert_eq!(st.mode, InsertMode::Single);
    assert!(st.params().get("mode").is_some_and(|m| m == "single"));
    assert!(st.params().get("L").is_none());
}

#[test]
fn beam_inputs_switch_group_and_keep_a_valid_section() {
    let _g = lock();
    let app = app_new();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.category = Category::HBeam;
    st.beam_group = Some(HBeamGroup::Hn);
    st.normalize_beam();
    assert!(st.beam_name.starts_with("H-") || st.beam_name.starts_with("I-"));
    assert!(hbeam_names(Some(HBeamGroup::Hn)).contains(&st.beam_name.as_str()));
    let p = compute_state(&st).unwrap();
    assert!(preview_summary(&p).iter().any(|s| s.contains("총중량")));
    st.beam_length = 0.0;
    let sec = compute_state(&st).unwrap();
    assert!(preview_summary(&sec).iter().any(|s| s.contains("단면만")));
    assert_eq!(st.params()["category"], json!("hbeam"));
    assert_eq!(st.params()["length"], json!(0.0));
    // An invalid length reaches the dialog as an error, not a panic.
    st.beam_length = -5.0;
    assert!(compute_state(&st).is_err());
}

#[test]
fn pick_point_hides_the_dialog_and_inserts_on_the_clicked_point() {
    let _g = lock();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    app.ui.dialog = Some("ksparts".into());
    assert!(start_placement(&mut app, &ctx, &mut st));
    assert_eq!(app.ui.dialog, None, "hidden while picking");
    assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("ksparts"));

    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "still picking");
    app.session.input(cadcraft_engine::Input::Point(Vec2::new(7.0, 8.0))).unwrap();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog, None, "placed: the dialog stays closed");
    assert!(!app.session.doc().unwrap().model.is_empty());
    let names: Vec<String> = app.session.doc().unwrap().layers.iter().map(|l| l.name.clone()).collect();
    for layer in ["KSP_OUTLINE", "KSP_THIN", "KSP_CENTER", "KSP_DIM", "KSP_TEXT"] {
        assert!(names.iter().any(|n| n == layer), "layer {layer} created: {names:?}");
    }
    let kept = state_of(&ctx);
    assert!(!kept.picking);

    // Esc during the pick reopens the dialog with the edited values kept.
    let mut st2 = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st2.mode = InsertMode::Set;
    st2.plate_t = 25.0;
    app.ui.dialog = None;
    assert!(start_placement(&mut app, &ctx, &mut st2));
    app.session.cancel();
    resume(&mut app, &ctx);
    assert_eq!(app.ui.dialog.as_deref(), Some("ksparts"));
    let kept = state_of(&ctx);
    assert!(!kept.picking);
    assert_eq!(kept.mode, InsertMode::Set);
    assert_eq!(kept.plate_t, 25.0);

    // Invalid state (T = 0) keeps the dialog open with the engine's message.
    let mut bad = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    bad.mode = InsertMode::Set;
    bad.plate_t = 0.0;
    assert!(!start_placement(&mut app, &ctx, &mut bad));
    assert_eq!(app.ui.dialog.as_deref(), Some("ksparts"));
    assert!(bad.error.as_deref().is_some_and(|e| e.contains("판 두께 T")));
}

#[test]
fn view_reset_and_fit_behaviour() {
    let _g = lock();
    let app = app_new();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
    st.zoom = 3.5;
    st.pan = egui::vec2(20.0, -8.0);
    st.reset_view();
    assert_eq!(st.zoom, 1.0);
    assert_eq!(st.pan, egui::Vec2::ZERO);
}

#[test]
fn every_state_renders_in_the_dialog() {
    let _g = lock();
    // OK single bolt (default).
    render_dialog(&mut app_new());

    // 주의 / NG set assembly and an invalid plate thickness render without panicking.
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = app_new();
    open(&mut app);
    for (length, plate_t, category, kind) in [
        (37.0, 20.0, Category::Fastener, PartKind::HexBoltPartial),
        (34.0, 20.0, Category::Fastener, PartKind::HexBoltPartial),
        (50.0, 0.0, Category::Fastener, PartKind::HexBoltPartial),
        (1000.0, 0.0, Category::HBeam, PartKind::HexBoltPartial),
    ] {
        let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), drawing_uid(&app));
        st.category = category;
        st.kind = kind;
        st.mode = InsertMode::Set;
        st.length = length;
        st.plate_t = plate_t;
        set_temp(&ctx, STATE_KEY, st);
        let mut open_flag = true;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            dialog(&mut app, ui.ctx(), &mut open_flag);
        });
        out.textures_delta.clear();
        assert!(open_flag);
    }
}

#[test]
fn ksparts_dialog_window_fits_the_screen_with_room_for_title_bar_and_bottom_buttons() {
    let _g = lock();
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
        let rect = ctx.memory(|m| m.area_rect(egui::Id::unique("ks_parts_window"))).unwrap_or_else(|| panic!("{w}x{h}: window rect"));
        assert!(rect.top() >= screen.top() - 0.5, "{w}x{h}: title bar stays on screen: {rect:?}");
        assert!(rect.bottom() <= screen.bottom() + 0.5, "{w}x{h}: bottom action bar stays on screen: {rect:?}");
        assert!(rect.left() >= screen.left() - 0.5 && rect.right() <= screen.right() + 0.5, "{w}x{h}: window stays on screen: {rect:?}");
        let (constrain, max_size) = window_limits(&ctx);
        assert!(max_size.x <= constrain.width() && max_size.y <= constrain.height(), "{w}x{h}: limits within the content rect");
        assert!(max_size.x <= w * DIALOG_MAX_SCREEN_SHARE && max_size.y <= h * DIALOG_MAX_SCREEN_SHARE, "{w}x{h}: limits cap the dialog at 85%");
        assert!(rect.width() <= DIALOG_DEFAULT_SIZE.x + 0.5, "{w}x{h}: default width: {rect:?}");
    }
}

#[test]
fn ksparts_labels_are_translated_to_korean() {
    let _g = lock();
    for (en, ko) in [
        ("KS Parts Library", "KS 기계요소·형강 라이브러리"),
        ("KS Parts", "KS 부품"),
        ("Category", "분류"),
        ("Fasteners", "체결류"),
        ("H-Beam", "H형강"),
        ("Standard series", "규격 계열"),
        ("KS Annex", "KS 부속서"),
        ("Part kind", "부품 종류"),
        ("Hex bolt (part thread)", "육각볼트 (부분나사)"),
        ("Hex bolt (full thread)", "육각볼트 (전나사)"),
        ("Hex nut", "육각너트"),
        ("Plain washer", "평와샤"),
        ("Spring lock washer", "스프링와샤"),
        ("Socket head cap screw (L-wrench bolt)", "렌치볼트 (육각구멍붙이)"),
        ("Call size", "호칭"),
        ("Length L (mm)", "길이 L (mm)"),
        ("Thread: KS simple line", "나사산: KS 제도 단순선"),
        ("Insert mode", "삽입 모드"),
        ("Single part", "단품"),
        ("Set assembly", "세트 조립"),
        ("Plate thickness T (mm)", "판 두께 T (mm)"),
        ("Use min L", "최소 권장 L 적용"),
        ("Group", "그룹"),
        ("All", "모두"),
        ("Section", "호칭"),
        ("Beam length (mm, 0 = section only)", "길이 L (mm, 0 = 단면만)"),
        ("KS D 3502 section with fillet arcs, 1:1 mm", "KS D 3502 단면(필릿 원호 포함)·1:1 mm"),
        ("Preview", "미리보기"),
        ("Fit", "맞춤"),
        ("Zoom in", "확대"),
        ("Zoom out", "축소"),
        ("Wheel: zoom · Drag: pan · Double-click: fit", "휠: 확대·축소 · 드래그: 이동 · 더블클릭: 맞춤"),
        ("Summary", "요약"),
        ("Design checks", "설계 검사"),
        ("Insert into Drawing (1:1)", "도면 삽입"),
        (
            "Hide this dialog and click the base point in the drawing to place it 1:1 (Esc cancels)",
            "대화상자를 숨기고 도면 위 기준점을 클릭해 1:1로 배치합니다 (Esc 취소)",
        ),
        ("Fix the input first", "입력값을 먼저 고쳐 주세요"),
        ("Close", "닫기"),
        ("Open the KS parts library: bolts, nuts, washers and H-beams 1:1", "KS 규격 기계요소·형강 라이브러리 열기 (볼트·너트·와샤·H형강 1:1 도면)"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "label {en}");
    }
}

#[test]
fn ks_paper_toolbar_has_one_parts_button_that_opens_the_dialog() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let mut app = app_new();
    app.session.execute("new", &json!({})).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 60.0))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut CadApp| crate::chrome::ks_paper::toolbar(app, ui), app);
    h.run_steps(2);
    h.get_by_label("KS Parts").click();
    h.run_steps(2);
    assert_eq!(h.state().ui.dialog.as_deref(), Some("ksparts"));
}
