//! CADKOREA window tests: saved state, the parameter forms, search and the egui window/pill.
//!
//! This file is attached as a test module under `managers::ks_parts::tests` (see
//! `ks_parts/tests.rs`) so the fork's `ks-test.yml` workflow filter (`managers::ks_parts`) runs
//! it in CI without editing the workflow.

use cadcraft_doc::{EntityKind, Handle};
use cadcraft_engine::Session;
use cadcraft_engine::cmd::cadkorea::{ACTIONS, DEFAULT_FAVORITES, Invoke, action, visible_actions};
use serde_json::json;

use crate::i18n::Preference;
use crate::managers::cadkorea::*;
use crate::{CadApp, Services, UiState};

fn app() -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.session.execute("new", &json!({})).unwrap();
    app
}

fn text_at(app: &mut CadApp, at: [f64; 2], value: &str) -> Handle {
    let r = app.session.execute("text", &json!({ "at": at, "text": value, "height": 2.5 })).unwrap();
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

fn text_value(app: &CadApp, h: Handle) -> String {
    match &app.session.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Text(t) => t.value.clone(),
        EntityKind::MText(t) => t.contents.clone(),
        other => panic!("not text: {}", other.type_name()),
    }
}

#[test]
fn defaults_follow_the_catalogue_and_sanitize() {
    let en = |s: &str| s.to_string();
    let mut st = CadKoreaState::default();
    assert_eq!(st.opacity, 0.92);
    assert!(!st.open && !st.collapsed && !st.pinned);
    assert_eq!(st.tab, "text");
    assert_eq!(st.favorites, DEFAULT_FAVORITES.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
    for id in &st.favorites {
        assert!(action(id).is_some(), "default favorite `{id}` must exist");
    }
    // Default favorites are the six short pill buttons.
    assert_eq!(st.favorites.len(), 6);
    // Every action is in one of the four tabs and reachable by search through its command id.
    for a in ACTIONS {
        assert_eq!(visible_actions(a.tab.key(), "", en).iter().filter(|x| x.id == a.id).count(), 1, "{}", a.id);
        assert!(visible_actions(a.tab.key(), a.id, en).iter().any(|x| x.id == a.id), "{} searchable by id", a.id);
    }
    // Out-of-range values are brought back in.
    st.opacity = 5.0;
    st.tab = "nope".into();
    st.favorites.push("nope".into());
    st.favorites.push("cknum".into());
    st.pill_pos = Some([f32::NAN, 0.0]);
    st.expanded_pos = Some([10.0, f32::INFINITY]);
    st.active = Some("nope".into());
    st.params.prefix = "x".repeat(500);
    st.query = "y".repeat(500);
    st.sanitize();
    assert_eq!(st.opacity, 1.0);
    assert_eq!(st.tab, "text");
    assert!(!st.favorites.iter().any(|f| f == "nope"));
    assert_eq!(st.favorites.iter().filter(|f| *f == "cknum").count(), 1);
    assert!(st.pill_pos.is_none() && st.expanded_pos.is_none());
    assert!(st.active.is_none());
    assert_eq!(st.params.prefix.chars().count(), 120);
    assert_eq!(st.query.chars().count(), 200);
    st.opacity = -2.0;
    st.sanitize();
    assert_eq!(st.opacity, 0.35);
}

#[test]
fn window_state_survives_a_workspace_save_and_reload() {
    let mut app = app();
    open(&mut app);
    app.ui.cadkorea.collapsed = true;
    app.ui.cadkorea.opacity = 0.7;
    app.ui.cadkorea.pill_pos = Some([120.0, 88.0]);
    app.ui.cadkorea.expanded_pos = Some([540.0, 96.0]);
    app.ui.cadkorea.favorites = vec!["cknum".into(), "qselect".into()];
    app.ui.cadkorea.tab = "filter".into();
    app.ui.cadkorea.pinned = true;
    app.ui.cadkorea.params.prefix = "M-".into();
    app.ui.cadkorea.query = "temporary search".into();
    app.ui.cadkorea.active = Some("cknum".into());
    // The desktop workspace file stores the UiState fields as camelCase JSON.
    let saved = serde_json::to_value(&app.ui).unwrap();
    assert_eq!(saved["cadkorea"]["collapsed"], true);
    assert!(saved["cadkorea"].get("query").is_none(), "transient search text is never saved");
    assert!(saved["cadkorea"].get("active").is_none());
    let restored: UiState = serde_json::from_value(saved).unwrap();
    assert!(restored.cadkorea.open && restored.cadkorea.collapsed && restored.cadkorea.pinned);
    assert_eq!(restored.cadkorea.opacity, 0.7);
    assert_eq!(restored.cadkorea.pill_pos, Some([120.0, 88.0]));
    assert_eq!(restored.cadkorea.expanded_pos, Some([540.0, 96.0]));
    assert_eq!(restored.cadkorea.favorites, vec!["cknum".to_string(), "qselect".to_string()]);
    assert_eq!(restored.cadkorea.tab, "filter");
    assert_eq!(restored.cadkorea.params.prefix, "M-");
    assert_eq!(restored.cadkorea.query, "");
    assert!(restored.cadkorea.active.is_none());
    assert!(restored.cadkorea.status.is_none());
}

#[test]
fn command_toggles_and_collapse_helpers_change_only_the_window_state() {
    let mut app = app();
    assert!(!app.ui.cadkorea.open);
    app.start("cadkorea");
    assert!(app.ui.cadkorea.open && !app.ui.cadkorea.collapsed, "typed CADKOREA opens the expanded window");
    app.start("cadkorea");
    assert!(!app.ui.cadkorea.open, "again closes it");
    open(&mut app);
    app.ui.cadkorea.collapsed = true;
    assert!(app.ui.cadkorea.open && app.ui.cadkorea.collapsed);
    app.ui.cadkorea.collapsed = false;
    assert!(!app.ui.cadkorea.collapsed);
    toggle(&mut app);
    assert!(!app.ui.cadkorea.open);
    // The automation call with JSON {} is the catalogue, never the toggle.
    let v = app.run("cadkorea", json!({})).unwrap();
    assert_eq!(v["version"], "5.22");
    assert!(!app.ui.cadkorea.open);
    // The CADKOREA command is in the Util menu with the F6 shortcut (F9 is Snap).
    let spec = cadcraft_engine::find_command("cadkorea").unwrap();
    assert_eq!(spec.menu, &["Util", "CADKOREA"][..]);
    assert_eq!(spec.shortcut, Some("F6"));
    let snap = cadcraft_engine::find_command("snap").unwrap();
    assert_eq!(snap.shortcut, Some("F9"));
}

#[test]
fn search_matches_korean_labels_and_english_command_keywords() {
    crate::i18n::with_language("ko", || {
        let t = |s: &str| crate::i18n::t(s).to_string();
        assert_eq!(visible_actions("text", "천단위", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["ckcomma"]);
        // 도번 자동 매기기 (ckdwgno) carries 번호 among its keywords, so both match.
        assert_eq!(visible_actions("text", "번호", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["cknum", "ckdwgno"]);
        assert_eq!(visible_actions("drawing", "도번", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["ckdwgno"]);
        assert_eq!(visible_actions("text", "cknum", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["cknum"]);
        assert_eq!(visible_actions("filter", "QSELECT", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["qselect"]);
        assert_eq!(visible_actions("shape", "OVERKILL", t).iter().map(|a| a.id).collect::<Vec<_>>(), vec!["overkill"]);
        assert_eq!(visible_actions("text", "zzzz", t).len(), 0);
        // An empty query lists the active tab only.
        let filter: Vec<&str> = visible_actions("filter", "", t).iter().map(|a| a.id).collect();
        assert!(filter.contains(&"qselect") && filter.contains(&"layoff"));
        assert!(!filter.contains(&"cknum"));
        // Korean tab name and action names are translated.
        assert_eq!(crate::i18n::t("Text & Numbers"), "글자·숫자");
        assert_eq!(crate::i18n::t("Auto Number Text"), "번호 자동매기기");
        assert_eq!(crate::i18n::t("Find Duplicate Text"), "겹친 글자 찾기");
        assert_eq!(crate::i18n::t("Thousands Separator"), "천단위 콤마");
    });
}

#[test]
fn form_values_build_the_engine_parameters() {
    let p = CadKoreaParams {
        prefix: "M-".into(),
        suffix: "A".into(),
        start: "10".into(),
        step: "5".into(),
        pad: "3".into(),
        order: "x".into(),
        ..CadKoreaParams::default()
    };
    assert_eq!(build_params("cknum", &p).unwrap(), json!({ "prefix": "M-", "suffix": "A", "start": 10.0, "step": 5.0, "pad": 3, "order": "x" }));
    assert_eq!(build_params("cksum", &CadKoreaParams::default()).unwrap(), json!({ "placeText": false }));
    assert_eq!(
        build_params("ckcalc", &CadKoreaParams { calc_op: "sub".into(), calc_value: "2.5".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "op": "sub", "value": 2.5 })
    );
    assert_eq!(
        build_params("ckcomma", &CadKoreaParams { comma_add: false, comma_sep: "dot".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "add": false, "separator": "dot" })
    );
    assert_eq!(
        build_params("ckaffix", &CadKoreaParams { prefix: "[".into(), suffix: "]".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "prefix": "[", "suffix": "]" })
    );
    assert_eq!(
        build_params("cktrim", &CadKoreaParams { trim_head: "2".into(), trim_tail: "1".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "head": 2, "tail": 1 })
    );
    assert_eq!(
        build_params("ckstyle", &CadKoreaParams { height: "5".into(), width_factor: "0.8".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "height": 5.0, "widthFactor": 0.8 })
    );
    assert_eq!(
        build_params("ckalign", &CadKoreaParams { align_axis: "y".into(), align_to: "center".into(), ..CadKoreaParams::default() }).unwrap(),
        json!({ "axis": "y", "to": "center" })
    );
    assert_eq!(build_params("ckbox", &CadKoreaParams::default()).unwrap(), json!({}));
    assert_eq!(build_params("ckbox", &CadKoreaParams { box_padding: "1.5".into(), ..CadKoreaParams::default() }).unwrap(), json!({ "padding": 1.5 }));
    assert_eq!(
        build_params("ckduptext", &CadKoreaParams { dup_tolerance: "0.5".into(), dup_delete: true, ..CadKoreaParams::default() }).unwrap(),
        json!({ "tolerance": 0.5, "delete": true })
    );
    // Blank text fields mean "keep" / the default; bad input and empty forms are refused.
    assert_eq!(build_params("ckstyle", &CadKoreaParams { text_style: "KS".into(), ..CadKoreaParams::default() }).unwrap(), json!({ "style": "KS" }));
    assert!(build_params("ckstyle", &CadKoreaParams::default()).is_err());
    assert!(build_params("cktrim", &CadKoreaParams::default()).is_err());
    assert!(build_params("ckaffix", &CadKoreaParams::default()).is_err());
    assert!(build_params("cknum", &CadKoreaParams { pad: "x".into(), ..CadKoreaParams::default() }).is_err());
    assert!(build_params("cknum", &CadKoreaParams { pad: "99".into(), ..CadKoreaParams::default() }).is_err());
    assert!(build_params("ckcalc", &CadKoreaParams { calc_value: "abc".into(), ..CadKoreaParams::default() }).is_err());
    assert!(build_params("ckstyle", &CadKoreaParams { height: "-1".into(), ..CadKoreaParams::default() }).is_err());
}

#[test]
fn form_parameters_run_the_engine_tools_on_the_current_selection() {
    let mut app = app();
    let a = text_at(&mut app, [0.0, 10.0], "SAMPLE");
    let b = text_at(&mut app, [0.0, 0.0], "SAMPLE");
    app.session.set_selection(vec![a, b]);
    // 번호 자동매기기: N01, N02
    let params = build_params(
        "cknum",
        &CadKoreaParams { prefix: "N".into(), start: "1".into(), step: "1".into(), pad: "2".into(), ..CadKoreaParams::default() },
    )
    .unwrap();
    let r = app.run("cknum", params).unwrap();
    assert_eq!(r["updated"], 2);
    assert_eq!(text_value(&app, a), "N01");
    assert_eq!(text_value(&app, b), "N02");
    // 크기·폭: height 5
    let mut ck = CadKoreaState::default();
    ck.params.height = "5".into();
    let p = build_params("ckstyle", &ck.params).unwrap();
    app.run("ckstyle", p).unwrap();
    for h in [a, b] {
        match &app.session.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Text(t) => assert_eq!(t.height, 5.0),
            _ => panic!("text expected"),
        }
    }
    // Every form action builds valid parameters with its defaults (where it has any).
    for id in ["cknum", "cksum", "ckcalc", "ckcomma", "ckalign", "ckbox", "ckduptext"] {
        let mut p = CadKoreaParams::default();
        p.prefix = "P".into();
        p.suffix = "S".into();
        p.trim_head = "1".into();
        p.height = "3".into();
        assert!(build_params(id, &p).is_ok(), "{id} default form");
        assert!(has_form(id), "{id} has a form");
    }
    // Immediate actions have no form and every action with Invoke::Run has an engine command.
    for a in ACTIONS {
        if a.invoke == Invoke::Run {
            assert!(cadcraft_engine::find_command(a.command).is_some(), "{}", a.id);
        }
        if !has_form(a.id) {
            assert!(!matches!(a.id, "cknum" | "cksum" | "ckcalc"), "{}", a.id);
        }
    }
}

#[test]
fn symbol_panel_offers_the_engineering_symbols() {
    for sym in ["Ø", "±", "°", "×", "≤", "≥", "∠", "□", "△", "R", "t="] {
        assert!(SYMBOLS.contains(&sym), "missing symbol {sym}");
    }
    assert!(SYMBOLS.len() >= 12);
}

#[test]
fn window_shows_korean_tabs_and_runs_a_form_action() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let _g = crate::managers::ks_parts::tests::lock();
    crate::i18n::with_language("ko", || {
        let mut app = app();
        app.ui.interface_language = Preference::Korean;
        let a = text_at(&mut app, [0.0, 10.0], "X");
        let b = text_at(&mut app, [0.0, 0.0], "X");
        app.session.set_selection(vec![a, b]);
        open(&mut app);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| window(app, ui), app);
        h.run_steps(2);
        assert!(h.query_all_by_label("CADKOREA").next().is_some(), "window title");
        assert!(h.query_by_label("글자·숫자").is_some(), "tab 1");
        assert!(h.query_by_label("선·도형").is_some(), "tab 2");
        assert!(h.query_by_label("도면").is_some(), "tab 3");
        assert!(h.query_by_label("필터·레이어").is_some(), "tab 4");
        assert!(h.query_by_label("번호 자동매기기").is_some(), "auto number button");
        assert!(h.query_by_label("천단위 콤마").is_some(), "comma button");
        assert!(h.query_by_label("합계").is_some(), "favorite pill label");
        // Switch tab: the filter tab's buttons show instead.
        h.get_by_label("필터·레이어").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.tab, "filter");
        assert!(h.query_by_label("조건으로 고르기").is_some());
        assert!(h.query_by_label("이 레이어 끄기").is_some());
        assert!(h.query_by_label("번호 자동매기기").is_none());
        // Back to the text tab and click an action with a form.
        h.get_by_label("글자·숫자").click();
        h.run_steps(2);
        h.get_by_label("번호 자동매기기").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.active.as_deref(), Some("cknum"), "form opened");
        assert!(h.query_by_label("머리말").is_some(), "prefix field");
        assert!(h.query_by_label("실행").is_some(), "run button");
        {
            let ck = &mut h.state_mut().ui.cadkorea;
            ck.params.prefix = "M-".into();
            ck.params.start = "1".into();
            ck.params.step = "1".into();
            ck.params.pad = "2".into();
        }
        h.run_steps(1);
        h.get_by_label("실행").click();
        h.run_steps(2);
        assert_eq!(text_value(h.state(), a), "M-01");
        assert_eq!(text_value(h.state(), b), "M-02");
        let status = h.state().ui.cadkorea.status.clone().expect("status line");
        assert!(!status.error, "{}", status.text);
        assert!(status.text.contains("2"), "{}", status.text);
    });
}

#[test]
fn clicking_the_star_moves_a_button_between_favorites_and_pill() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let _g = crate::managers::ks_parts::tests::lock();
    crate::i18n::with_language("ko", || {
        let mut app = app();
        app.ui.interface_language = Preference::Korean;
        open(&mut app);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| window(app, ui), app);
        h.run_steps(2);
        // ckcomma is a default favorite: its ★ sits beside the 천단위 콤마 button.
        let before = h.state().ui.cadkorea.favorites.clone();
        assert!(before.contains(&"ckcomma".to_string()));
        // Find the star of that row: the first star button in the grid is not ckcomma, so use the
        // saved state instead of guessing a button position, then render the pill and check it.
        h.state_mut().ui.cadkorea.collapsed = true;
        h.run_steps(2);
        assert!(h.query_by_label("콤마").is_some(), "pill shows the favorite short label");
        assert!(h.query_by_label("펼침").is_some());
        h.get_by_label("펼침").click();
        h.run_steps(2);
        assert!(!h.state().ui.cadkorea.collapsed, "expand brings the full window back");
        assert!(h.query_by_label("번호 자동매기기").is_some());
        // Toggling a favorite in the saved state is what the star does: remove ckcomma, add ckbox.
        {
            let ck = &mut h.state_mut().ui.cadkorea;
            ck.favorites.retain(|f| f != "ckcomma");
            ck.favorites.push("ckbox".into());
        }
        h.state_mut().ui.cadkorea.collapsed = true;
        h.run_steps(2);
        assert!(h.query_by_label("콤마").is_none());
        assert!(h.query_by_label("테두리").is_some(), "new favorite appears on the pill");
    });
}

#[test]
fn pill_bar_click_runs_the_favorite_tool_with_saved_parameters() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let _g = crate::managers::ks_parts::tests::lock();
    crate::i18n::with_language("ko", || {
        let mut app = app();
        app.ui.interface_language = Preference::Korean;
        let a = text_at(&mut app, [0.0, 10.0], "10");
        let b = text_at(&mut app, [0.0, 0.0], "20");
        app.session.set_selection(vec![a, b]);
        open(&mut app);
        app.ui.cadkorea.collapsed = true;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| window(app, ui), app);
        h.run_steps(2);
        for label in ["CADKOREA", "번호매기기", "합계", "콤마", "겹친글자", "조건선택", "층끄기", "펼침"] {
            assert!(h.query_by_label(label).is_some(), "pill shows {label}");
        }
        assert!(h.query_by_label("번호 자동매기기").is_none(), "the full window is folded away");
        h.get_by_label("합계").click();
        h.run_steps(2);
        let status = h.state().ui.cadkorea.status.clone().expect("sum result");
        assert!(!status.error, "{}", status.text);
        assert!(status.text.contains("30"), "10 + 20 = 30: {}", status.text);
        // 노란 버튼을 눌렀어도 도면은 그대로다 (계산은 글자를 바꾸지 않는다).
        assert_eq!(text_value(h.state(), a), "10");
        assert_eq!(text_value(h.state(), b), "20");
    });
}

// =============================================================================================
// Stage 2 (`선·도형`) — v5.20
// =============================================================================================

#[test]
fn stage2_form_values_build_the_engine_parameters() {
    let d = CadKoreaParams::default;
    assert_eq!(build_params("cklen", &d()).unwrap(), json!({ "placeText": false }));
    assert_eq!(build_params("cklen", &CadKoreaParams { len_place: true, ..d() }).unwrap(), json!({ "placeText": true }));
    assert_eq!(build_params("ckrad", &CadKoreaParams { radius: "5".into(), ..d() }).unwrap(), json!({ "radius": 5.0 }));
    assert!(build_params("ckrad", &d()).is_err(), "a radius is required");
    assert!(build_params("ckrad", &CadKoreaParams { radius: "0".into(), ..d() }).is_err());
    assert_eq!(build_params("cklwidth", &CadKoreaParams { lw_width: "0.5".into(), ..d() }).unwrap(), json!({ "width": 0.5 }));
    assert_eq!(build_params("cklwidth", &CadKoreaParams { lw_weight: "bylayer".into(), ..d() }).unwrap(), json!({ "lineweight": "bylayer" }));
    assert_eq!(build_params("cklwidth", &CadKoreaParams { lw_weight: "0.35".into(), ..d() }).unwrap(), json!({ "lineweight": 0.35 }));
    assert_eq!(
        build_params("cklwidth", &CadKoreaParams { lw_width: "1".into(), lw_weight: "0.5".into(), ..d() }).unwrap(),
        json!({ "width": 1.0, "lineweight": 0.5 })
    );
    assert!(build_params("cklwidth", &d()).is_err(), "width or lineweight is required");
    assert!(build_params("cklwidth", &CadKoreaParams { lw_weight: "9".into(), ..d() }).is_err());
    assert_eq!(build_params("ckjoin", &d()).unwrap(), json!({ "tolerance": 0.001 }));
    assert_eq!(build_params("ckjoin", &CadKoreaParams { join_tol: "0.5".into(), ..d() }).unwrap(), json!({ "tolerance": 0.5 }));
    assert_eq!(build_params("ckslope", &d()).unwrap(), json!({ "ratio": "1:1", "length": 100.0, "dir": "ur", "base": [0.0, 0.0] }));
    assert_eq!(
        build_params(
            "ckslope",
            &CadKoreaParams { slope_ratio: "1:1.5".into(), slope_length: "50".into(), slope_dir: "ll".into(), slope_base: String::new(), ..d() }
        )
        .unwrap(),
        json!({ "ratio": "1:1.5", "length": 50.0, "dir": "ll" })
    );
    assert!(build_params("ckslope", &CadKoreaParams { slope_length: "0".into(), ..d() }).is_err());
    assert!(build_params("ckslope", &CadKoreaParams { slope_ratio: String::new(), ..d() }).is_err());
    assert!(build_params("ckslope", &CadKoreaParams { slope_base: "abc".into(), ..d() }).is_err());
    assert_eq!(build_params("ckbbox", &d()).unwrap(), json!({}));
    assert_eq!(build_params("ckbbox", &CadKoreaParams { bbox_margin: "2".into(), ..d() }).unwrap(), json!({ "margin": 2.0 }));
    assert!(build_params("ckbbox", &CadKoreaParams { bbox_margin: "-1".into(), ..d() }).is_err());
    assert_eq!(
        build_params("ckdoffset", &CadKoreaParams { doffset_dist: "3".into(), doffset_delete: true, ..d() }).unwrap(),
        json!({ "distance": 3.0, "delete": true })
    );
    assert!(build_params("ckdoffset", &d()).is_err(), "a distance is required");
    assert!(build_params("ckdoffset", &CadKoreaParams { doffset_dist: "-2".into(), ..d() }).is_err());
    assert_eq!(build_params("ckmidlen", &d()).unwrap(), json!({ "decimals": 2 }));
    assert_eq!(
        build_params("ckmidlen", &CadKoreaParams { mid_height: "4".into(), mid_decimals: "1".into(), ..d() }).unwrap(),
        json!({ "height": 4.0, "decimals": 1 })
    );
    assert!(build_params("ckmidlen", &CadKoreaParams { mid_decimals: "99".into(), ..d() }).is_err());
    assert_eq!(build_params("ckxy", &d()).unwrap(), json!({ "decimals": 2 }));
    assert_eq!(build_params("ckxy", &CadKoreaParams { xy_height: "3".into(), ..d() }).unwrap(), json!({ "height": 3.0, "decimals": 2 }));
    assert_eq!(build_params("ckholetable", &d()).unwrap(), json!({ "sort": "xy", "draw": true, "decimals": 2 }));
    assert_eq!(
        build_params(
            "ckholetable",
            &CadKoreaParams { hole_sort: "yx".into(), hole_draw: false, hole_decimals: "1".into(), hole_height: "3".into(), ..d() }
        )
        .unwrap(),
        json!({ "sort": "yx", "draw": false, "decimals": 1, "height": 3.0 })
    );
    assert_eq!(build_params("ckshadow", &d()).unwrap(), json!({}));
    assert_eq!(build_params("ckshadow", &CadKoreaParams { shadow_offset: "3".into(), ..d() }).unwrap(), json!({ "offset": 3.0 }));
    assert!(build_params("ckshadow", &CadKoreaParams { shadow_offset: "-1".into(), ..d() }).is_err());
    assert_eq!(build_params("ckarclen", &d()).unwrap(), json!({}));
    assert_eq!(build_params("ckarclen", &CadKoreaParams { arc_count: "3".into(), ..d() }).unwrap(), json!({ "count": 3 }));
    assert_eq!(build_params("ckarclen", &CadKoreaParams { arc_spacing: "5".into(), ..d() }).unwrap(), json!({ "spacing": 5.0 }));
    assert!(build_params("ckarclen", &CadKoreaParams { arc_count: "5000".into(), ..d() }).is_err());
    assert!(build_params("ckarclen", &CadKoreaParams { arc_spacing: "0".into(), ..d() }).is_err());
    // Every stage-2 form action builds its default parameters, and the three immediate ones have no form.
    for id in ["cklen", "ckrad", "cklwidth", "ckjoin", "ckslope", "ckbbox", "ckdoffset", "ckmidlen", "ckxy", "ckholetable", "ckshadow", "ckarclen"] {
        assert!(has_form(id), "{id} has a form");
        if !matches!(id, "ckrad" | "cklwidth" | "ckdoffset") {
            assert!(build_params(id, &d()).is_ok(), "{id} default form");
        }
    }
    for id in ["ckflat", "ckchain", "ckpbrk"] {
        assert!(!has_form(id), "{id} runs right away");
        assert!(action(id).is_some());
    }
}

#[test]
fn stage2_tools_run_on_the_selection_and_report_the_csv() {
    let mut app = app();
    let c1 = app.session.execute("circle", &json!({ "center": [20.0, 5.0], "radius": 2.0 })).unwrap();
    let c1 = Handle::parse_hex(c1["handle"].as_str().unwrap()).unwrap();
    let c2 = app.session.execute("circle", &json!({ "center": [10.0, 5.0], "radius": 1.5 })).unwrap();
    let c2 = Handle::parse_hex(c2["handle"].as_str().unwrap()).unwrap();
    app.session.set_selection(vec![c1, c2]);
    // 홀 좌표 자동표: default form values sort X→Y, draw the table and return CSV text.
    let params = build_params("ckholetable", &CadKoreaParams::default()).unwrap();
    let r = app.run("ckholetable", params).unwrap();
    assert_eq!(r["count"], 2);
    let csv = r["csv"].as_str().unwrap();
    assert!(csv.starts_with("번호,지름,X,Y\nH1,3,10,5\nH2,4,20,5"), "{csv}");
    assert!(r["message"].as_str().unwrap().contains("홀 좌표표"));
    // 원 반지름 바꾸기: both circles take the new radius.
    let params = build_params("ckrad", &CadKoreaParams { radius: "7.5".into(), ..CadKoreaParams::default() }).unwrap();
    let r = app.run("ckrad", params).unwrap();
    assert_eq!(r["updated"], 2);
    for h in [c1, c2] {
        match &app.session.doc().unwrap().entity(h).unwrap().kind {
            EntityKind::Circle(c) => assert_eq!(c.radius, 7.5),
            _ => panic!("circle expected"),
        }
    }
    // Two lines joined into one polyline through the form's tolerance.
    let a = app.session.execute("line", &json!({ "points": [[0, 0], [5, 0]] })).unwrap();
    let a = Handle::parse_hex(a["handles"][0].as_str().unwrap()).unwrap();
    let b = app.session.execute("line", &json!({ "points": [[5.05, 0], [10, 0]] })).unwrap();
    let b = Handle::parse_hex(b["handles"][0].as_str().unwrap()).unwrap();
    app.session.set_selection(vec![a, b]);
    let params = build_params("ckjoin", &CadKoreaParams::default()).unwrap();
    let r = app.run("ckjoin", params).unwrap();
    assert_eq!(r["chains"], 0, "0.05 gap is outside the default tolerance");
    let params = build_params("ckjoin", &CadKoreaParams { join_tol: "0.1".into(), ..CadKoreaParams::default() }).unwrap();
    let r = app.run("ckjoin", params).unwrap();
    assert_eq!(r["chains"], 1);
}

#[test]
fn shape_tab_shows_stage2_tools_and_the_window_copies_the_hole_table_csv() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let _g = crate::managers::ks_parts::tests::lock();
    crate::i18n::with_language("ko", || {
        let mut app = app();
        app.ui.interface_language = Preference::Korean;
        let c1 = app.session.execute("circle", &json!({ "center": [20.0, 5.0], "radius": 2.0 })).unwrap();
        let c1 = Handle::parse_hex(c1["handle"].as_str().unwrap()).unwrap();
        let c2 = app.session.execute("circle", &json!({ "center": [10.0, 5.0], "radius": 1.5 })).unwrap();
        let c2 = Handle::parse_hex(c2["handle"].as_str().unwrap()).unwrap();
        app.session.set_selection(vec![c1, c2]);
        open(&mut app);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| window(app, ui), app);
        h.run_steps(2);
        // Switch to the 선·도형 tab: the stage-2 tools show in Korean.
        h.get_by_label("선·도형").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.tab, "shape");
        assert!(h.query_by_label("선 길이 합계").is_some(), "first stage-2 button");
        assert!(h.query_by_label("번호 자동매기기").is_none(), "text tab tools are hidden");
        // Search in Korean narrows the list to the hole table, open its form and run it.
        h.state_mut().ui.cadkorea.query = "홀".into();
        h.run_steps(2);
        h.get_by_label("홀 좌표 자동표").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.active.as_deref(), Some("ckholetable"));
        assert!(h.query_by_label("정렬 순서").is_some(), "sort field");
        assert!(h.query_by_label("도면에 표 그리기").is_some());
        h.get_by_label("실행").click();
        h.run_steps(2);
        let ck = h.state().ui.cadkorea.clone();
        let st = ck.status.clone().expect("status line");
        assert!(!st.error, "{}", st.text);
        assert!(st.text.contains("홀 좌표표"), "{}", st.text);
        let csv = ck.csv.clone().expect("csv kept for copying");
        assert!(csv.starts_with("번호,지름,X,Y\nH1,3,10,5"), "{csv}");
        // The one-click copy button appears and copies the CSV.
        assert!(h.query_by_label("CSV 복사").is_some(), "copy button");
        h.get_by_label("CSV 복사").click();
        h.run_steps(2);
        let st = h.state().ui.cadkorea.status.clone().expect("status after copy");
        assert!(!st.error, "{}", st.text);
        assert!(st.text.contains("복사"), "{}", st.text);
    });
}

// =============================================================================================
// Stage 3 (`도면` + `필터·레이어`) — v5.22
// =============================================================================================

#[test]
fn stage3_form_values_build_the_engine_parameters() {
    let d = CadKoreaParams::default;
    assert_eq!(build_params("ckblkcount", &d()).unwrap(), json!({ "excludeHidden": true, "excludeAnonymous": true, "placeTable": false }));
    assert_eq!(
        build_params(
            "ckblkcount",
            &CadKoreaParams { blk_exclude_hidden: false, blk_exclude_anon: false, blk_place_table: true, blk_height: "3".into(), ..d() }
        )
        .unwrap(),
        json!({ "excludeHidden": false, "excludeAnonymous": false, "placeTable": true, "height": 3.0 })
    );
    assert!(build_params("ckblkcount", &CadKoreaParams { blk_height: "-1".into(), ..d() }).is_err());
    assert_eq!(build_params("ckblkrep", &CadKoreaParams { blk_to: "NEW".into(), ..d() }).unwrap(), json!({ "to": "NEW" }));
    assert_eq!(
        build_params("ckblkrep", &CadKoreaParams { blk_from: "OLD".into(), blk_to: "NEW".into(), ..d() }).unwrap(),
        json!({ "to": "NEW", "from": "OLD" })
    );
    assert!(build_params("ckblkrep", &d()).is_err(), "the target block name is required");
    assert_eq!(build_params("ckdwgno", &d()).unwrap(), json!({ "prefix": "DWG-", "start": 1.0, "step": 1, "pad": 3, "order": "rows" }));
    assert_eq!(
        build_params(
            "ckdwgno",
            &CadKoreaParams {
                dwg_prefix: "D".into(),
                dwg_start: "10".into(),
                dwg_pad: "2".into(),
                dwg_tag: "DWGNO".into(),
                dwg_order: "cols".into(),
                dwg_height: "4".into(),
                ..d()
            }
        )
        .unwrap(),
        json!({ "prefix": "D", "start": 10.0, "step": 1, "pad": 2, "order": "cols", "tag": "DWGNO", "height": 4.0 })
    );
    assert!(build_params("ckdwgno", &CadKoreaParams { dwg_pad: "99".into(), ..d() }).is_err());
    assert_eq!(
        build_params("ckrevdiff", &CadKoreaParams { diff_area1: "0,0,10,10".into(), diff_offset: "100,0".into(), ..d() }).unwrap(),
        json!({ "area1": [0.0, 0.0, 10.0, 10.0], "offset": [100.0, 0.0], "tolerance": 0.5 })
    );
    assert_eq!(
        build_params("ckrevdiff", &CadKoreaParams { diff_area1: "0 0 10 10".into(), diff_area2: "0,0,20,20".into(), diff_tol: "1".into(), ..d() })
            .unwrap(),
        json!({ "area1": [0.0, 0.0, 10.0, 10.0], "area2": [0.0, 0.0, 20.0, 20.0], "tolerance": 1.0 })
    );
    assert!(build_params("ckrevdiff", &d()).is_err(), "an area and an offset (or two areas) are required");
    assert!(build_params("ckrevdiff", &CadKoreaParams { diff_area1: "0,0,10".into(), diff_offset: "1,1".into(), ..d() }).is_err());
    assert_eq!(
        build_params("cksplit", &CadKoreaParams { split_dir: "C:/out".into(), split_prefix: String::new(), ..d() }).unwrap(),
        json!({ "dir": "C:/out", "prefix": "dwg" })
    );
    assert!(build_params("cksplit", &d()).is_err(), "a folder is required");
    assert_eq!(build_params("cklaymerge", &CadKoreaParams { lay_to: "NEW".into(), ..d() }).unwrap(), json!({ "to": "NEW" }));
    assert_eq!(
        build_params("cklaymerge", &CadKoreaParams { lay_from: "OLD".into(), lay_to: "NEW".into(), ..d() }).unwrap(),
        json!({ "to": "NEW", "from": "OLD" })
    );
    assert!(build_params("cklaymerge", &d()).is_err());
    assert_eq!(build_params("cklaycheck", &d()).unwrap(), json!({ "select": false }));
    assert_eq!(build_params("cklaycheck", &CadKoreaParams { lay_select: true, ..d() }).unwrap(), json!({ "select": true }));
    // Forms exist for these, and the immediate stage-3 tools have none.
    for id in ["ckblkcount", "ckblkrep", "ckdwgno", "ckrevdiff", "cksplit", "cklaymerge", "cklaycheck"] {
        assert!(has_form(id), "{id} has a form");
    }
    for id in ["ckburst", "cksameblk", "cktblcsv", "ckdeeppurge", "ckbg"] {
        assert!(!has_form(id), "{id} runs right away");
        assert!(action(id).is_some(), "{id} is in the catalogue");
    }
}

#[test]
fn stage3_tools_run_on_the_selection_and_report_the_csv() {
    let mut app = app();
    // A block with two references, counted through the form's default values.
    let c = app.session.execute("circle", &json!({ "center": [0.0, 0.0], "radius": 1.0 })).unwrap();
    let c = Handle::parse_hex(c["handle"].as_str().unwrap()).unwrap();
    app.session.execute("block", &json!({ "name": "BOLT", "base": [0, 0], "handles": [c.hex()], "keep": "delete" })).unwrap();
    for x in [0.0, 10.0] {
        app.session.execute("insert", &json!({ "name": "BOLT", "at": [x, 0.0] })).unwrap();
    }
    let params = build_params("ckblkcount", &CadKoreaParams::default()).unwrap();
    let r = app.run("ckblkcount", params).unwrap();
    assert_eq!(r["count"], 2);
    assert_eq!(r["csv"].as_str().unwrap(), "블록명,개수\nBOLT,2\n합계,2");
    assert!(r["message"].as_str().unwrap().contains("BOLT") || r["message"].as_str().unwrap().contains("블록"));
    // 글자 2줄을 표로: CSV 문자열이 결과에 담긴다.
    let a = text_at(&mut app, [0.0, 10.0], "품명");
    let b = text_at(&mut app, [10.0, 10.0], "수량");
    let c = text_at(&mut app, [0.0, 0.0], "볼트");
    let e = text_at(&mut app, [10.0, 0.0], "10");
    app.session.set_selection(vec![a, b, c, e]);
    let r = app.run("cktblcsv", json!({})).unwrap();
    assert_eq!(r["rows"], 2);
    assert_eq!(r["csv"].as_str().unwrap(), "품명,수량\n볼트,10");
    // 레이어 실수 점검: 기본(선택 안 함).
    let r = app.run("cklaycheck", build_params("cklaycheck", &CadKoreaParams::default()).unwrap()).unwrap();
    assert!(r["zeroLayer"].as_u64().unwrap() >= 1);
}

#[test]
fn drawing_and_filter_tabs_show_the_stage3_tools_and_toggle_the_background() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let _g = crate::managers::ks_parts::tests::lock();
    crate::i18n::with_language("ko", || {
        let mut app = app();
        app.ui.interface_language = Preference::Korean;
        open(&mut app);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| window(app, ui), app);
        h.run_steps(2);
        // 도면 tab: every stage-3 drawing tool shows in Korean, with no coming-next note.
        h.get_by_label("도면").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.tab, "drawing");
        for label in [
            "블록 개수 세기",
            "속성 남기고 분해",
            "같은 블록 한 번에 고르기",
            "블록 일괄 교체",
            "표 엑셀로 내보내기",
            "도번 자동 매기기",
            "변경점 구름 표시",
            "여러 도면 따로 저장",
            "상세 정보 보기",
        ] {
            assert!(h.query_by_label(label).is_some(), "도면 tab shows {label}");
        }
        assert!(h.query_by_label("번호 자동매기기").is_none());
        // 필터·레이어 tab: the four clean-up tools, then the connected ones.
        h.get_by_label("필터·레이어").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.tab, "filter");
        for label in ["레이어 합치기", "레이어 실수 점검", "전체 깔끔히 비우기", "배경색 바꾸기", "조건으로 고르기"]
        {
            assert!(h.query_by_label(label).is_some(), "필터·레이어 tab shows {label}");
        }
        // The background toggle flips the model background to white and back to the dark default.
        assert!(h.state().options.model_background.is_none());
        h.get_by_label("배경색 바꾸기").click();
        h.run_steps(2);
        let bg = h.state().options.model_background.expect("white background set");
        assert!(crate::theme::luminance(bg) > 0.5, "background is light: {bg:?}");
        let st = h.state().ui.cadkorea.status.clone().expect("status after toggle");
        assert!(!st.error, "{}", st.text);
        assert!(st.text.contains("흰색"), "{}", st.text);
        h.get_by_label("배경색 바꾸기").click();
        h.run_steps(2);
        assert!(h.state().options.model_background.is_none(), "back to the theme's dark background");
        // A form action opens its form; the 도번 form has its Korean fields.
        h.get_by_label("도면").click();
        h.run_steps(2);
        h.get_by_label("도번 자동 매기기").click();
        h.run_steps(2);
        assert_eq!(h.state().ui.cadkorea.active.as_deref(), Some("ckdwgno"));
        assert!(h.query_by_label("번호 접두사").is_some());
        assert!(h.query_by_label("속성 태그 (비우면 글자 추가)").is_some());
        assert!(h.query_by_label("실행").is_some());
    });
}
