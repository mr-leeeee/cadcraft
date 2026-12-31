use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;

/// Serialises the tests: `KS_PARTS_GEN` and the open request are process-wide, so a parallel
/// `open_button` in one test would change another test's stored state.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Serialises the palette UI tests of this crate: they share the global `OPEN_REQUEST` flags and
/// the interface language, so running two at once lets one steal the other's request.
pub(crate) fn lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn app_new() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn app_with_drawing() -> CadApp {
    let mut app = app_new();
    app.session.execute("new", &json!({})).unwrap();
    app
}

fn headless_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    ctx
}

fn state_of(ctx: &egui::Context) -> State {
    temp::<State>(ctx, STATE_KEY).expect("palette state stored")
}

fn uid_of(app: &CadApp) -> Option<u64> {
    drawing_uid(app)
}

/// Run the palette for one frame at the given screen size.
fn run_palette(app: &mut CadApp, ctx: &egui::Context, w: f32, h: f32) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        palette(app, ui);
    });
    out.textures_delta.clear();
}

#[test]
fn part_buttons_open_the_palette_with_clean_defaults() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    open_button(&mut app, &ctx, PartButton::Bolt);
    let st = state_of(&ctx);
    assert!(st.open, "palette opens from the part button");
    assert_eq!((st.category, st.kind, st.series, st.size.as_str()), (Category::Fastener, PartKind::HexBoltPartial, Series::Ks, "M12"));
    assert_eq!(st.length, 30.0, "default length of M12 is 30 mm");
    assert_eq!(st.mode, InsertMode::Single);
    assert_eq!(st.view, FastenerView::Front, "default view is the single clean front view");
    assert_eq!(st.beam_view, BeamView::Section, "default H-beam view is the section only");
    assert!(st.include_center && !st.include_dims && !st.include_title && !st.include_plate, "clean part block defaults");
    assert_eq!(st.rotation_deg, 0.0);
    assert!(st.rotate_drag, "drag angle on insert is on by default");
    assert_eq!(active_button(&ctx), Some(PartButton::Bolt));

    let p = st.params();
    assert_eq!(p["category"], json!("fastener"));
    assert_eq!(p["view"], json!("front"));
    assert_eq!(p["include_center"], json!(true));
    assert_eq!(p["include_dims"], json!(false));
    assert_eq!(p["include_title"], json!(false));
    assert_eq!(p["include_plate"], json!(false));
    assert_eq!(p["rotation"], json!(0.0));
    assert_eq!(p["rotate_drag"], json!(true));
    assert!(p.get("T").is_none(), "single mode sends no T");
    let prev = compute_state(&st).expect("default state computes");
    assert_eq!(preview_verdict(&prev), Verdict::Ok);
    assert!(preview_parts(&prev).1.labels.is_empty(), "clean preview by default");
}

#[test]
fn part_buttons_switch_the_part_and_keep_the_other_choices() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    open_button(&mut app, &ctx, PartButton::Bolt);
    // Other choices (dims on, side view) stay when switching the part from the strip.
    let mut st = state_of(&ctx);
    st.include_dims = true;
    st.view = FastenerView::Side;
    set_temp(&ctx, STATE_KEY, st);
    for (btn, kind) in [
        (PartButton::Nut, PartKind::HexNut),
        (PartButton::PlainWasher, PartKind::PlainWasher),
        (PartButton::SpringWasher, PartKind::SpringWasher),
        (PartButton::SocketScrew, PartKind::SocketScrew),
        (PartButton::Bolt, PartKind::HexBoltPartial),
    ] {
        open_button(&mut app, &ctx, btn);
        let st = state_of(&ctx);
        assert_eq!((st.category, st.kind), (Category::Fastener, kind), "{btn:?}");
        assert_eq!(st.view, FastenerView::Side, "view choice kept when switching part");
        assert!(st.include_dims, "option kept when switching part");
        assert_eq!(active_button(&ctx), Some(btn));
        assert!(compute_state(&st).is_ok(), "{btn:?} computes");
    }
    // Back to the clean defaults before switching to the H-beam buttons.
    let mut st2 = state_of(&ctx);
    st2.include_dims = false;
    st2.view = FastenerView::Front;
    set_temp(&ctx, STATE_KEY, st2);
    open_button(&mut app, &ctx, PartButton::HBeam);
    let st = state_of(&ctx);
    assert_eq!(st.category, Category::HBeam);
    assert_eq!(st.beam_group, Some(HBeamGroup::Hw));
    assert_eq!(st.beam_name, "H-200×200×8×12");
    assert_eq!(active_button(&ctx), Some(PartButton::HBeam));
    let p = st.params();
    assert_eq!(p["category"], json!("hbeam"));
    assert_eq!(p["view"], json!("section"));
    assert_eq!(p["include_center"], json!(true));
    let hb = compute_state(&st).expect("hbeam computes");
    assert!(preview_parts(&hb).1.labels.is_empty(), "clean section preview");
    open_button(&mut app, &ctx, PartButton::IBeam);
    let st = state_of(&ctx);
    assert_eq!(st.category, Category::HBeam);
    assert_eq!(st.beam_group, Some(HBeamGroup::I));
    assert!(st.beam_name.starts_with("I-"), "I형강 picks an I-beam: {}", st.beam_name);
    assert_eq!(active_button(&ctx), Some(PartButton::IBeam));
}

/// Run the palette for one frame and return the root ui width left for the drawing.
fn run_palette_inner_width(app: &mut CadApp, ctx: &egui::Context, w: f32, h: f32) -> f32 {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut inner = 0.0_f32;
    let mut out = ctx.run_ui(input, |ui| {
        palette(app, ui);
        inner = ui.available_width();
    });
    out.textures_delta.clear();
    inner
}

#[test]
fn palette_draws_as_a_right_dock_panel_and_keeps_clean_defaults() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // Not open yet: nothing drawn, the drawing keeps the whole window width.
    let closed = run_palette_inner_width(&mut app, &ctx, 1280.0, 800.0);
    assert!(closed > 1270.0, "no panel while closed: {closed}");
    open_button(&mut app, &ctx, PartButton::Bolt);
    // The button opens the palette as a docked right panel 320 px wide, taking its width from the
    // drawing area (not a centred dialog window covering the drawing). The dock content width is
    // pinned to the panel (the panel must not shrink to its widest label), so both the first and
    // the following frame leave exactly the drawing width.
    let open = run_palette_inner_width(&mut app, &ctx, 1280.0, 800.0);
    assert!(open <= 1280.0 - PALETTE_WIDTH + 4.0, "right dock takes the palette width: {open}");
    assert!(open >= 1280.0 - PALETTE_WIDTH - 12.0, "panel is the palette width: {open}");
    let open2 = run_palette_inner_width(&mut app, &ctx, 1280.0, 800.0);
    assert!((open2 - open).abs() < 1.0, "the dock keeps its width on the next frame: {open2} vs {open}");
    let st = state_of(&ctx);
    assert!(st.open, "palette stays open after drawing");
}

#[test]
fn set_mode_toggle_plate_thickness_and_missing_parts_behaviour() {
    let _g = lock();
    let app = app_with_drawing();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid_of(&app));
    assert_eq!(min_set_length(st.kind, st.series, &st.size, st.plate_t), Some(38.5));
    st.mode = InsertMode::Set;
    assert_eq!(st.params()["mode"], json!("set"));
    assert_eq!(st.params()["T"], json!(20.0));
    assert_eq!(st.params()["include_plate"], json!(false), "the set plate stays off by default");
    // The default 30 mm length is too short for T=20; choosing the set raises it to 40 mm (≥ 38.5).
    assert_eq!(preview_verdict(&compute_state(&st).unwrap()), Verdict::Ng);
    st.bump_length_for_set();
    assert_eq!(st.length, 40.0);
    let ok = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&ok), Verdict::Ok);
    let lines = verdict_lines(&ok);
    assert!(lines.iter().any(|l| l.contains("38.5") && l.contains("5")), "recommended length and protrusion line (L=40, stack=35): {lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("Plain washer M12") && l.contains("Spring lock washer M12") && l.contains("Hex nut M12")),
        "set part list line: {lines:?}"
    );
    // A short bolt warns, a much shorter one is NG, and the warning message is shown.
    st.length = 37.0;
    let warn = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&warn), Verdict::Warn);
    assert!(verdict_lines(&warn).iter().any(|l| l.contains("돌출")));
    st.length = 34.0;
    let ng = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&ng), Verdict::Ng);
    assert!(preview_parts(&ng).2.iter().any(|c| c.verdict == Verdict::Ng));
    // T = 0 is refused by the engine and the palette state surfaces it as an Err.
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
fn set_grip_change_recomputes_the_recommended_length_in_params() {
    let _g = lock();
    let app = app_with_drawing();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid_of(&app));
    assert_eq!((st.kind, st.size.as_str()), (PartKind::HexBoltPartial, "M12"));
    st.mode = InsertMode::Set;
    st.apply_set_grip();
    assert_eq!(st.length, 40.0, "T=20 → L = ceil5(38.5) = 40");
    // T changed by the user: L follows the recommended 5 mm step at once, and params carry both.
    st.plate_t = 30.0;
    st.apply_set_grip();
    assert_eq!(st.length, 50.0, "T=30 → L = ceil5(48.5) = 50");
    let p = st.params();
    assert_eq!(p["T"], json!(30.0));
    assert_eq!(p["L"], json!(50.0));
    assert_eq!(p["mode"], json!("set"));
    st.plate_t = 21.5;
    st.apply_set_grip();
    assert_eq!(st.length, 40.0, "T=21.5 → min 40.0 exactly → 40");
    // The preview block the palette hands to the engine matches the new T and L.
    let ok = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&ok), Verdict::Ok, "T=21.5 with L=40 is the exact 2P protrusion (Ok)");
    // Single mode is untouched: L stays as the user typed it.
    st.mode = InsertMode::Single;
    st.length = 55.0;
    st.apply_set_grip();
    assert_eq!(st.length, 55.0);
    // A size with no complete set leaves the length alone.
    st.mode = InsertMode::Set;
    st.plate_t = 20.0;
    st.apply_set_grip();
    assert_eq!(st.length, 40.0);
    st.size = "M42".into();
    st.apply_set_grip();
    assert_eq!(st.length, 40.0, "M42 has no plain washer → no recommended length");
}

#[test]
fn grip_drag_option_defaults_to_fixed_t_and_sends_the_flag_only_for_a_set() {
    let _g = lock();
    let app = app_with_drawing();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid_of(&app));
    assert!(!st.grip_drag, "고정 T is the default (grip_drag = false)");
    // Single mode sends neither T nor grip_drag: both belong to the set assembly.
    assert!(st.params().get("grip_drag").is_none());
    st.mode = InsertMode::Set;
    st.apply_set_grip();
    let p = st.params();
    assert_eq!(p["grip_drag"], json!(false), "set assembly defaults to 고정 T");
    assert_eq!((p["T"].clone(), p["L"].clone()), (json!(20.0), json!(40.0)));
    // Selecting 드래그 T sends grip_drag = true while the palette T and L stay as they were.
    st.grip_drag = true;
    let p = st.params();
    assert_eq!(p["grip_drag"], json!(true), "드래그 T sends grip_drag");
    assert_eq!((p["T"].clone(), p["L"].clone()), (json!(20.0), json!(40.0)), "the palette T and L are unchanged by the flag");
    // A part without a set leaves set mode and never sends grip_drag.
    st.mode = InsertMode::Set;
    st.size = "M42".into();
    st.normalize_fastener();
    assert_eq!(st.mode, InsertMode::Single, "M42 has no set");
    assert!(st.params().get("grip_drag").is_none());
    st.grip_drag = false;
}

#[test]
fn grip_t_choices_show_only_for_a_set_and_switch_the_drawing_hint() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let uid = uid_of(&app);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .with_accessibility_check(false)
        // The bolt summary lines carry Korean text; the headless test has no Korean face.
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    st.mode = InsertMode::Single;
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);
    assert!(h.query_by_label("Fixed T").is_none() && h.query_by_label("Drag T").is_none(), "the T option shows only in set mode");

    // Set mode: both choices appear, 고정 T is selected and the hint says the drag only sets the angle.
    let mut st = state_of(&h.ctx);
    st.mode = InsertMode::Set;
    st.apply_set_grip();
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);
    assert!(!state_of(&h.ctx).grip_drag, "고정 T is the default");
    h.get_by_label("Fixed T");
    h.get_by_label("Drag T");
    h.get_by_label("On the drawing: drag direction = angle (T fixed)");

    // Selecting 드래그 T switches the hint and the params JSON the engine receives.
    h.get_by_label("Drag T").click();
    h.run_steps(2);
    assert!(state_of(&h.ctx).grip_drag, "the click turned 드래그 T on");
    assert_eq!(state_of(&h.ctx).params()["grip_drag"], json!(true));
    h.get_by_label("On the drawing: drag direction = angle, drag distance = grip length T");
    assert!(h.query_by_label("On the drawing: drag direction = angle (T fixed)").is_none(), "the fixed-T hint is replaced");

    // Back to 고정 T.
    h.get_by_label("Fixed T").click();
    h.run_steps(2);
    assert!(!state_of(&h.ctx).grip_drag);
    assert_eq!(state_of(&h.ctx).params()["grip_drag"], json!(false));
    h.get_by_label("On the drawing: drag direction = angle (T fixed)");
}

#[test]
fn view_and_option_choices_flow_into_the_engine_params() {
    let _g = lock();
    let app = app_with_drawing();
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid_of(&app));
    st.view = FastenerView::Both;
    st.include_dims = true;
    st.include_title = true;
    st.include_center = false;
    let p = st.params();
    assert_eq!(p["view"], json!("both"));
    assert_eq!(p["include_dims"], json!(true));
    assert_eq!(p["include_title"], json!(true));
    assert_eq!(p["include_center"], json!(false));
    let fast = compute_state(&st).unwrap();
    let d = preview_parts(&fast).1;
    assert!(!d.dims.is_empty() && !d.labels.is_empty() && d.center.is_empty(), "params reach the drawing");
    st.rotation_deg = 90.0;
    assert_eq!(st.params()["rotation"], json!(90.0));
    let rot = compute_state(&st).unwrap();
    assert!(preview_parts(&rot).1.bounds.max.y > 49.0, "rotation turned the bolt up the +y axis");

    st.rotation_deg = 0.0;
    st.category = Category::HBeam;
    st.beam_view = BeamView::Elevation;
    st.beam_length = 600.0;
    let p = st.params();
    assert_eq!(p["view"], json!("elevation"));
    assert_eq!(p["length"], json!(600.0));
    let hb = compute_state(&st).unwrap();
    assert!(preview_parts(&hb).1.bounds.max.x >= 600.0, "elevation reaches the beam length");
    // An elevation without length is an error the palette shows instead of a drawing.
    st.beam_length = 0.0;
    assert!(compute_state(&st).is_err());
    let er = compute_state(&st);
    assert!(er.is_err());
}

#[test]
fn palette_route_and_command_open_the_palette() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // `ksparts` typed without parameters requests the palette; JSON parameters go to the engine.
    assert!(super::super::route(&mut app, "ksparts", &Value::Null).is_some());
    assert!(super::super::route(&mut app, "kspart", &Value::Null).is_some());
    assert!(super::super::route(&mut app, "ksparts", &json!({ "kind": "hex_nut", "size": "M12" })).is_none());
    OPEN_REQUEST.store(true, Ordering::Relaxed);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        palette(&mut app, ui);
    });
    out.textures_delta.clear();
    let st = state_of(&ctx);
    assert!(st.open, "the command request opened the palette");
    assert!(!OPEN_REQUEST.load(Ordering::Relaxed), "the request is consumed once");
}

#[test]
fn every_state_renders_in_the_palette() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    let uid = uid_of(&app);
    let base = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    let cases: Vec<(&str, Box<dyn Fn(&mut State)>)> = vec![
        ("clean bolt", Box::new(|_| {})),
        (
            "bolt side annot",
            Box::new(|s| {
                s.view = FastenerView::Side;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "bolt both annot",
            Box::new(|s| {
                s.view = FastenerView::Both;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "set ok",
            Box::new(|s| {
                s.mode = InsertMode::Set;
                s.length = 50.0;
            }),
        ),
        (
            "set warn",
            Box::new(|s| {
                s.mode = InsertMode::Set;
                s.length = 37.0;
            }),
        ),
        (
            "set ng",
            Box::new(|s| {
                s.mode = InsertMode::Set;
                s.length = 34.0;
            }),
        ),
        (
            "set plate annot",
            Box::new(|s| {
                s.mode = InsertMode::Set;
                s.length = 50.0;
                s.view = FastenerView::Both;
                s.include_dims = true;
                s.include_title = true;
                s.include_plate = true;
            }),
        ),
        (
            "set invalid T",
            Box::new(|s| {
                s.mode = InsertMode::Set;
                s.plate_t = 0.0;
            }),
        ),
        (
            "nut side",
            Box::new(|s| {
                s.kind = PartKind::HexNut;
                s.view = FastenerView::Side;
                s.size = "M10".into();
            }),
        ),
        (
            "washer front",
            Box::new(|s| {
                s.kind = PartKind::PlainWasher;
                s.size = "M12".into();
            }),
        ),
        (
            "spring washer both",
            Box::new(|s| {
                s.kind = PartKind::SpringWasher;
                s.view = FastenerView::Both;
            }),
        ),
        (
            "socket screw",
            Box::new(|s| {
                s.kind = PartKind::SocketScrew;
                s.length = 40.0;
                s.view = FastenerView::Both;
            }),
        ),
        (
            "hbeam section",
            Box::new(|s| {
                s.category = Category::HBeam;
            }),
        ),
        (
            "hbeam elevation annot",
            Box::new(|s| {
                s.category = Category::HBeam;
                s.beam_view = BeamView::Elevation;
                s.beam_length = 600.0;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "hbeam both",
            Box::new(|s| {
                s.category = Category::HBeam;
                s.beam_view = BeamView::Both;
                s.beam_length = 600.0;
            }),
        ),
        (
            "hbeam zero length elevation",
            Box::new(|s| {
                s.category = Category::HBeam;
                s.beam_view = BeamView::Elevation;
                s.beam_length = 0.0;
            }),
        ),
        (
            "angle equal section",
            Box::new(|s| {
                s.category = Category::Angle;
            }),
        ),
        (
            "angle unequal annot both",
            Box::new(|s| {
                s.category = Category::Angle;
                s.angle_kind = AngleKind::Unequal;
                s.angle_name = "L-100×75×7".into();
                s.beam_view = BeamView::Both;
                s.beam_length = 600.0;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "angle zero length elevation",
            Box::new(|s| {
                s.category = Category::Angle;
                s.beam_view = BeamView::Elevation;
                s.beam_length = 0.0;
            }),
        ),
        (
            "channel section",
            Box::new(|s| {
                s.category = Category::Channel;
            }),
        ),
        (
            "channel elevation annot",
            Box::new(|s| {
                s.category = Category::Channel;
                s.beam_view = BeamView::Elevation;
                s.beam_length = 600.0;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "flat bar section",
            Box::new(|s| {
                s.category = Category::FlatBar;
            }),
        ),
        (
            "flat bar custom",
            Box::new(|s| {
                s.category = Category::FlatBar;
                s.flatbar_custom = true;
                s.flatbar_b = 120.0;
                s.flatbar_t = 8.0;
            }),
        ),
        (
            "flat bar custom invalid",
            Box::new(|s| {
                s.category = Category::FlatBar;
                s.flatbar_custom = true;
                s.flatbar_b = 0.0;
            }),
        ),
        (
            "tube square section",
            Box::new(|s| {
                s.category = Category::Tube;
            }),
        ),
        (
            "tube rectangular both annot",
            Box::new(|s| {
                s.category = Category::Tube;
                s.tube_kind = TubeKind::Rectangular;
                s.tube_name = "□-200×100×6".into();
                s.beam_view = BeamView::Both;
                s.beam_length = 600.0;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech oring section",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_view = MechView::Section;
            }),
        ),
        (
            "mech oring front annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_view = MechView::Front;
                s.mech_service = ORingService::Dynamic;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech oring both",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_view = MechView::Both;
                s.mech_size = "G-70".into();
            }),
        ),
        (
            "mech oring s series annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_oring_series = ORingSeries::S;
                s.mech_size = "S-10".into();
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech oring an both",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_oring_series = ORingSeries::An;
                s.mech_size = "AS568-210".into();
                s.mech_view = MechView::Both;
            }),
        ),
        (
            "mech oring custom annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_oring_series = ORingSeries::Custom;
                s.mech_oring_d1 = 30.0;
                s.mech_oring_cs = 2.5;
                s.mech_oring_compression = 0.22;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech oring custom both",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::ORing;
                s.mech_oring_series = ORingSeries::Custom;
                s.mech_view = MechView::Both;
                s.mech_oring_compression = 0.40;
            }),
        ),
        (
            "mech bearing both annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::Bearing;
                s.mech_size = "6204".into();
                s.mech_view = MechView::Both;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech key both annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::Key;
                s.mech_size = "8×7".into();
                s.mech_length = 40.0;
                s.mech_view = MechView::Both;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech snap ring bore annot",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::SnapRing;
                s.mech_ring_type = SnapRingType::Bore;
                s.mech_size = "R-25".into();
                s.mech_view = MechView::Front;
                s.include_dims = true;
                s.include_title = true;
            }),
        ),
        (
            "mech invalid size",
            Box::new(|s| {
                s.category = Category::Mech;
                s.mech_kind = MechKind::Bearing;
                s.mech_size = "9999".into();
            }),
        ),
        (
            "rotated",
            Box::new(|s| {
                s.rotation_deg = 90.0;
                s.mode = InsertMode::Set;
                s.length = 50.0;
            }),
        ),
    ];
    for (name, setup) in cases {
        let mut st = base.clone();
        st.open = true;
        setup(&mut st);
        set_temp(&ctx, STATE_KEY, st);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            palette(&mut app, ui);
        });
        out.textures_delta.clear();
        let kept = state_of(&ctx);
        assert!(kept.open, "{name}: palette stays open");
    }
}

#[test]
fn narrow_screen_palette_still_fits() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    open_button(&mut app, &ctx, PartButton::Bolt);
    for (w, h) in [(1920.0_f32, 1040.0_f32), (1280.0, 680.0), (1024.0, 640.0)] {
        run_palette(&mut app, &ctx, w, h);
        let st = state_of(&ctx);
        assert!(st.open, "{w}x{h}");
    }
}

#[test]
fn part_buttons_open_the_palette_with_clean_defaults_and_section_defaults() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // Section buttons: default designation, kind, clean params and the 1000 mm length.
    for (btn, cat, kind_check) in [
        (PartButton::Angle, Category::Angle, 0),
        (PartButton::Channel, Category::Channel, 0),
        (PartButton::FlatBar, Category::FlatBar, 0),
        (PartButton::Tube, Category::Tube, 0),
    ] {
        open_button(&mut app, &ctx, btn);
        let st = state_of(&ctx);
        assert_eq!(st.category, cat, "{btn:?}");
        assert_eq!(active_button(&ctx), Some(btn));
        assert_eq!(st.beam_view, BeamView::Section);
        assert_eq!(st.beam_length, 1000.0);
        assert!(st.include_center && !st.include_dims && !st.include_title && !st.include_plate);
        let p = st.params();
        assert_eq!(p["category"], json!(st.section_category().key()));
        assert_eq!(p["view"], json!("section"));
        assert_eq!(p["length"], json!(1000.0));
        assert_eq!(p["include_center"], json!(true));
        assert_eq!(p["include_dims"], json!(false));
        assert_eq!(p["include_title"], json!(false));
        assert_eq!(p["rotation"], json!(0.0));
        let prev = compute_state(&st).expect("section computes");
        assert!(preview_parts(&prev).1.labels.is_empty(), "clean section preview");
        assert_eq!(preview_verdict(&prev), Verdict::Ok);
        assert!(kind_check == 0);
    }
    open_button(&mut app, &ctx, PartButton::Angle);
    let st = state_of(&ctx);
    assert_eq!((st.angle_kind, st.angle_name.as_str()), (AngleKind::Equal, "L-75×75×6"));
    assert_eq!(st.params()["name"], json!("L-75×75×6"));
    open_button(&mut app, &ctx, PartButton::Channel);
    assert_eq!(state_of(&ctx).channel_name.as_str(), "ㄷ-150×75×6.5×10");
    open_button(&mut app, &ctx, PartButton::FlatBar);
    let st = state_of(&ctx);
    assert_eq!((st.flatbar_custom, st.flatbar_name.as_str()), (false, "FB-100×9"));
    open_button(&mut app, &ctx, PartButton::Tube);
    let st = state_of(&ctx);
    assert_eq!((st.tube_kind, st.tube_name.as_str()), (TubeKind::Square, "□-100×100×4.5"));
}

#[test]
fn section_sub_kinds_custom_flatbar_and_params_flow() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    open_button(&mut app, &ctx, PartButton::Angle);
    let mut st = state_of(&ctx);
    // Switching to unequal picks that kind's default; switching back picks the equal default.
    st.angle_kind = AngleKind::Unequal;
    st.normalize_angle();
    assert_eq!(st.angle_name, "L-100×75×7");
    st.angle_kind = AngleKind::Equal;
    st.normalize_angle();
    assert_eq!(st.angle_name, "L-75×75×6");
    // A kept designation of the same kind survives a kind round trip.
    st.angle_name = "L-75×75×9".into();
    st.angle_kind = AngleKind::Unequal;
    st.normalize_angle();
    st.angle_kind = AngleKind::Equal;
    st.normalize_angle();
    assert_eq!(st.angle_name, "L-75×75×6", "unequal default did not belong to equal, so equal default is used");
    // Tube kinds.
    st.category = Category::Tube;
    st.tube_kind = TubeKind::Rectangular;
    st.normalize_tube();
    assert_eq!(st.tube_name, "□-150×100×4.5");
    st.tube_kind = TubeKind::Square;
    st.normalize_tube();
    assert_eq!(st.tube_name, "□-100×100×4.5");
    // Flat bar custom size: params carry b/t (no name), the engine names it FB-b×t.
    st.category = Category::FlatBar;
    st.flatbar_custom = true;
    st.flatbar_b = 120.0;
    st.flatbar_t = 8.0;
    let p = st.params();
    assert_eq!((p["b"].as_f64(), p["t"].as_f64()), (Some(120.0), Some(8.0)));
    assert!(p.get("name").is_none(), "custom size sends b/t instead of a table name");
    let prev = compute_state(&st).expect("custom flatbar computes");
    assert_eq!(preview_parts(&prev).0, "FB-120×8 · KS D 3052 · 평철(평강)");
    assert!(verdict_lines(&prev).iter().any(|l| l.contains("9.6") && l.contains("7.536")), "area/unit mass line: {:?}", verdict_lines(&prev));
    st.flatbar_b = 0.0;
    assert!(compute_state(&st).is_err(), "b = 0 is refused by the engine and shown in the palette");
    st.flatbar_b = 120.0;
    st.flatbar_custom = false;
    let p = st.params();
    assert_eq!(p["name"], json!("FB-100×9"));
    assert!(p.get("b").is_none());
    // Section views: elevation needs a length; both views span the length and total mass shows in the badge.
    st.category = Category::Channel;
    st.beam_length = 600.0;
    st.beam_view = BeamView::Elevation;
    st.include_dims = true;
    st.include_title = true;
    let p = st.params();
    assert_eq!((p["view"].as_str(), p["length"].as_f64()), (Some("elevation"), Some(600.0)));
    let ok = compute_state(&st).expect("channel elevation");
    assert!(preview_parts(&ok).1.bounds.max.x >= 300.0);
    assert!(preview_parts(&ok).1.dims.iter().any(|l| l.len() >= 2));
    assert!(verdict_lines(&ok).iter().any(|l| l.contains("총중량")), "{:?}", verdict_lines(&ok));
    st.beam_length = 0.0;
    assert!(compute_state(&st).is_err(), "elevation with L=0 is an error");
    st.beam_view = BeamView::Section;
    assert!(compute_state(&st).is_ok(), "section view does not need a length");
    // Rotation flows into the params.
    st.rotation_deg = 90.0;
    assert_eq!(st.params()["rotation"], json!(90.0));
}

#[test]
fn toolbar_has_four_part_menus_and_a_bom_button() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    assert_eq!(PartButton::ALL.len(), 32, "체결류 14 + 형강 8 + 홀·탭 6 + 기계요소 4");
    assert_eq!(PartButton::FASTENER_MENU.len(), 14);
    assert_eq!(PartButton::STEEL_MENU.len(), 8);
    assert_eq!(PartButton::HOLE_MENU.len(), 6);
    assert_eq!(PartButton::MECH_MENU.len(), 4);
    // The button → menu mapping is consistent: every menu item belongs to its group, and every
    // button is in exactly one menu.
    for (group, menu) in [
        (PartGroup::Fastener, &PartButton::FASTENER_MENU[..]),
        (PartGroup::Steel, &PartButton::STEEL_MENU[..]),
        (PartGroup::Hole, &PartButton::HOLE_MENU[..]),
        (PartGroup::Mech, &PartButton::MECH_MENU[..]),
    ] {
        for b in menu {
            assert_eq!(b.group(), group, "{b:?} belongs to {group:?}");
        }
    }
    for b in PartButton::ALL {
        let listed = [&PartButton::FASTENER_MENU[..], &PartButton::STEEL_MENU[..], &PartButton::HOLE_MENU[..], &PartButton::MECH_MENU[..]]
            .iter()
            .filter(|m| m.contains(&b))
            .count();
        assert_eq!(listed, 1, "{b:?} is listed in exactly one menu");
    }
    let app = app_with_drawing();
    // A tall enough harness: the steel menu has eight items, and kittest clicks land only inside
    // the harness window — a 140 px window cut off the lower items (pipe / round bar).
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 480.0))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut CadApp| crate::chrome::ks_paper::toolbar(app, ui), app);
    h.run_steps(2);
    // Labels are localized (tests run in the English source locale) and the dropdown indicator is
    // ASCII `v`: egui's default font has no glyph for U+25BE, which used to abort the frame.
    let menu = |key: &str| format!("{} v", crate::i18n::t(key));
    let item = |key: &str| crate::i18n::t(key).to_string();
    let bom = item("BOM");
    // The old eleven individual buttons are replaced by four category menus and the BOM button.
    // v5 adds the detail-view and design-calculator buttons.
    for label in [
        menu("KS menu fasteners"),
        menu("KS menu steel"),
        menu("KS menu hole tap"),
        menu("KS menu mech"),
        bom.clone(),
        item("Detail view"),
        item("Design calculator"),
    ] {
        let r = h.get_by_label(label.as_str()).rect();
        assert!(r.right() <= 1280.5 && r.left() >= 0.0, "{label} stays on screen: {r:?}");
        assert!(r.bottom() <= 480.5, "{label} is not clipped vertically: {r:?}");
    }
    // 체결류 v → 볼트
    h.get_by_label(menu("KS menu fasteners").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part bolt").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(st.open && st.kind == PartKind::HexBoltPartial, "bolt item opened the palette");
    assert_eq!(active_button(&h.ctx), Some(PartButton::Bolt));
    // 체결류 v → 접시머리볼트 (special)
    h.get_by_label(menu("KS menu fasteners").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part countersunk bolt").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.category, st.special_kind), (Category::Special, SpecialKind::Countersunk));
    // 형강 v → 각관 / 원형 강관 / 환봉·육각봉
    h.get_by_label(menu("KS menu steel").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part tube").as_str()).click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).category, Category::Tube);
    h.get_by_label(menu("KS menu steel").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part pipe").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.category, st.pipe_name.as_str()), (Category::Pipe, "SPP-15A"));
    h.get_by_label(menu("KS menu steel").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part round bar").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.category, st.roundbar_name.as_str()), (Category::RoundBar, "Ø16"));
    // 홀·탭 v → M탭 / 장공
    h.get_by_label(menu("KS menu hole tap").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part M tap").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.category, st.hole_kind), (Category::Hole, HoleKind::MTap));
    h.get_by_label(menu("KS menu hole tap").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part slot").as_str()).click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.category, st.hole_kind), (Category::Hole, HoleKind::Slot));
    assert_eq!(active_button(&h.ctx), Some(PartButton::HoleSlot));
    // 기계요소 v → O링 / 볼베어링 / 평행키 / 스냅링
    for (key, kind) in [
        ("KS part O-ring", MechKind::ORing),
        ("KS part bearing", MechKind::Bearing),
        ("KS part parallel key", MechKind::Key),
        ("KS part snap ring", MechKind::SnapRing),
    ] {
        h.get_by_label(menu("KS menu mech").as_str()).click();
        h.run_steps(2);
        h.get_by_label(item(key).as_str()).click();
        h.run_steps(2);
        let st = state_of(&h.ctx);
        assert_eq!((st.category, st.mech_kind), (Category::Mech, kind), "{key}");
    }
    // BOM button requests the palette's BOM view.
    h.get_by_label(bom.as_str()).click();
    h.run_steps(1);
    assert!(OPEN_BOM_REQUEST.swap(false, Ordering::Relaxed), "BOM button requests the BOM view");
}

#[test]
fn toolbar_strip_wraps_on_a_narrow_window_without_losing_menus() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 140.0))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut CadApp| crate::chrome::ks_paper::toolbar(app, ui), app);
    h.run_steps(2);
    let menu = |key: &str| format!("{} v", crate::i18n::t(key));
    let item = |key: &str| crate::i18n::t(key).to_string();
    for label in [
        menu("KS menu fasteners"),
        menu("KS menu steel"),
        menu("KS menu hole tap"),
        menu("KS menu mech"),
        item("BOM"),
        item("Detail view"),
        item("Design calculator"),
    ] {
        let r = h.get_by_label(label.as_str()).rect();
        assert!(r.right() <= 900.5 && r.bottom() <= 140.5, "{label} visible on the narrow strip: {r:?}");
        assert!(r.height() <= 28.0, "{label} stays on one line (no tall wrapped label): {r:?}");
    }
    h.get_by_label(menu("KS menu steel").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part H-beam").as_str()).click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).category, Category::HBeam);
    h.get_by_label(menu("KS menu steel").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part angle").as_str()).click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).category, Category::Angle);
    h.get_by_label(menu("KS menu mech").as_str()).click();
    h.run_steps(2);
    h.get_by_label(item("KS part bearing").as_str()).click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).mech_kind, MechKind::Bearing);
}

#[test]
fn palette_buttons_insert_continuously_rotate_and_close() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let uid = uid_of(&app);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    st.mode = InsertMode::Set;
    st.length = 50.0;
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);

    // Rotate 90° adds 90° each click.
    h.get_by_label("Rotate 90°").click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).rotation_deg, 90.0);
    h.get_by_label("Rotate 90°").click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).rotation_deg, 180.0);

    // Insert (continuous) starts the interactive placement; each point inserts and it keeps running.
    h.get_by_label("Insert into Drawing (continuous)").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(st.picking, "placement started");
    assert_eq!(h.state().session.running.as_ref().map(|r| r.id.as_str()), Some("ksparts"));
    // Switching the part from the strip while placing restarts the placement with the new part.
    let ctx = h.ctx.clone();
    open_button(h.state_mut(), &ctx, PartButton::Nut);
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(st.picking && st.kind == PartKind::HexNut, "still placing with the nut selected");
    assert!(st.active_params.as_ref().is_some_and(|p| p["kind"] == json!("hex_nut")), "placement restarted with the nut: {:?}", st.active_params);
    assert_eq!(h.state().session.running.as_ref().map(|r| r.id.as_str()), Some("ksparts"));
    let refs = |app: &CadApp| app.session.doc().unwrap().model.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::Insert(_))).count();
    let before = refs(h.state());
    // Drag rotation is on by default: the first point fixes the insertion point and the second
    // sets the angle and places (10, 10) at 0°.
    h.state_mut().session.input(cadcraft_engine::Input::Point(Vec2::new(10.0, 10.0))).unwrap();
    h.run_steps(2);
    assert_eq!(refs(h.state()), before, "the first point only fixes the insertion point");
    assert!(h.state().session.running.is_some(), "still placing after the first point");
    assert!(h.state().session.prompt_text().contains("Specify rotation angle"), "{}", h.state().session.prompt_text());
    h.state_mut().session.input(cadcraft_engine::Input::Point(Vec2::new(80.0, 10.0))).unwrap();
    h.run_steps(2);
    let after1 = refs(h.state());
    assert_eq!(after1, before + 1, "the second point inserted one block reference: {after1} vs {before}");
    assert!(h.state().session.running.is_some(), "still placing after the block");
    assert!(h.state().session.prompt_text().contains("Specify insertion point"), "{}", h.state().session.prompt_text());
    // Enter while the angle is being set places at the fixed palette angle (180° here).
    h.state_mut().session.input(cadcraft_engine::Input::Point(Vec2::new(80.0, 50.0))).unwrap();
    h.run_steps(2);
    assert_eq!(refs(h.state()), after1, "the fixed point alone inserts nothing");
    h.state_mut().session.input(cadcraft_engine::Input::Enter).unwrap();
    h.run_steps(2);
    let after2 = refs(h.state());
    assert_eq!(after2, after1 + 1, "Enter inserted the block at the fixed angle");
    assert!(h.state().session.running.is_some(), "still placing after Enter");
    // Esc / cancel ends the placement and the palette clears its placing flag.
    h.state_mut().session.cancel();
    h.run_steps(2);
    let ctx = h.ctx.clone();
    resume(h.state_mut(), &ctx);
    h.run_steps(2);
    assert!(!state_of(&h.ctx).picking, "placing flag cleared after Esc");
    assert!(state_of(&h.ctx).open, "palette stays open");

    // The × button closes the palette.
    h.get_by_label("Close").click();
    h.run_steps(2);
    assert!(!state_of(&h.ctx).open, "× closed the palette");
}

#[test]
fn drag_angle_toggle_off_places_in_one_click_and_toggling_restarts_placement() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let uid = uid_of(&app);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_accessibility_check(false)
        // The bolt summary lines carry Korean text; the headless test has no Korean face.
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    assert!(st.rotate_drag, "drag angle on insert is on by default");
    st.rotate_drag = false;
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);

    // Toggle off: the placement starts with `rotate_drag: false` and one click places.
    h.get_by_label("Insert into Drawing (continuous)").click();
    h.run_steps(2);
    assert!(state_of(&h.ctx).picking);
    assert_eq!(state_of(&h.ctx).active_params.as_ref().and_then(|p| p["rotate_drag"].as_bool()), Some(false));
    let refs = |app: &CadApp| app.session.doc().unwrap().model.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::Insert(_))).count();
    h.state_mut().session.input(cadcraft_engine::Input::Point(Vec2::new(15.0, 20.0))).unwrap();
    h.run_steps(2);
    assert_eq!(refs(h.state()), 1, "toggle off places on the first click");

    // The checkbox turns drag angle back on and the palette restarts the placement with it.
    h.get_by_label("Drag angle on insert").click();
    h.run_steps(2);
    assert!(state_of(&h.ctx).rotate_drag, "the checkbox turned drag angle on");
    assert_eq!(state_of(&h.ctx).active_params.as_ref().and_then(|p| p["rotate_drag"].as_bool()), Some(true));
    assert!(state_of(&h.ctx).picking, "placement restarted and is still picking");
    let before = refs(h.state());
    h.state_mut().session.input(cadcraft_engine::Input::Point(Vec2::new(30.0, 30.0))).unwrap();
    h.run_steps(2);
    assert_eq!(refs(h.state()), before, "with drag on the first click only fixes the point");
    assert!(h.state().session.prompt_text().contains("Specify rotation angle"), "{}", h.state().session.prompt_text());
    // The angle field normalizes its value to 0–360°.
    assert_eq!(ksparts::normalize_angle_deg(360.0), 0.0);
    assert_eq!(ksparts::normalize_angle_deg(370.0), 10.0);
    assert_eq!(ksparts::normalize_angle_deg(-90.0), 270.0);
    h.state_mut().session.cancel();
    h.run_steps(2);
}

#[test]
fn palette_labels_are_translated_to_korean() {
    let _g = lock();
    for (en, ko) in [
        ("KS parts:", "KS 부품:"),
        ("KS part bolt", "볼트"),
        ("KS part nut", "너트"),
        ("KS part plain washer", "평와샤"),
        ("KS part spring washer", "스프링와샤"),
        ("KS part socket screw", "렌치볼트"),
        ("KS part H-beam", "H형강"),
        ("KS part I-beam", "I형강"),
        ("KS part angle", "L형강"),
        ("KS part channel", "ㄷ형강"),
        ("KS part flat bar", "평철"),
        ("KS part tube", "각관"),
        ("KS part pipe", "원형 강관"),
        ("KS part round bar", "환봉·육각봉"),
        ("KS part countersunk bolt", "접시머리볼트"),
        ("KS part wing nut", "나비너트"),
        ("KS part M tap", "M탭"),
        ("KS part slot", "장공"),
        ("KS menu fasteners", "체결류"),
        ("KS menu steel", "형강"),
        ("KS menu hole tap", "홀·탭"),
        ("KS menu mech", "기계요소"),
        ("KS part O-ring", "O링"),
        ("KS part bearing", "볼베어링"),
        ("KS part parallel key", "평행키"),
        ("KS part snap ring", "스냅링"),
        ("Mechanical element", "기계요소"),
        ("Snap ring type", "스냅링 종류"),
        ("Shaft ring (S)", "축용 (S)"),
        ("Bore ring (R)", "구멍용 (R)"),
        ("O-ring service", "O링 사용 조건"),
        ("Static (fixed)", "정적 (고정)"),
        ("Dynamic (moving)", "동적 (운동)"),
        ("Key length L (mm)", "키 길이 L (mm)"),
        ("Front + section view", "정면+단면"),
        ("Plan + section", "평면+단면"),
        ("Group into a block (with attributes)", "블록으로 묶기 (속성 포함)"),
        ("Material", "재질"),
        ("Special part", "특수 볼트·너트"),
        ("Hole kind", "홀·탭 종류"),
        ("Insert BOM table into drawing", "도면에 BOM 표 삽입"),
        ("Export BOM CSV (Excel)", "CSV 내보내기 (Excel)"),
        ("BOM (parts list)", "BOM (부품표)"),
        ("Angle kind", "L형강 종류"),
        ("Equal angle", "등변"),
        ("Unequal angle", "부등변"),
        ("Tube kind", "각관 종류"),
        ("Square tube", "정사각"),
        ("Rectangular tube", "직사각"),
        ("Custom size (width · thickness)", "사용자 치수 (폭·두께 직접 입력)"),
        ("Enter width b and thickness t directly instead of picking a table size", "표의 호칭 대신 폭 b와 두께 t를 직접 입력합니다"),
        ("Width b (mm)", "폭 b (mm)"),
        ("Thickness t (mm)", "두께 t (mm)"),
        ("Select this part and open the KS parts palette", "이 부품을 선택하고 KS 부품 팔레트를 엽니다"),
        ("KS Parts Palette", "KS 부품 팔레트"),
        ("KS Annex (DIN)", "KS 부속서 (DIN)"),
        ("Set (washer+nut)", "세트 (와셔+너트)"),
        ("View direction", "뷰 방향"),
        ("Front view", "정면"),
        ("Side view", "측면"),
        ("Front + side view", "정면+측면"),
        ("Section view", "단면"),
        ("Elevation view", "입면"),
        ("Section + elevation", "단면+입면"),
        ("Drawing elements (default: clean part only)", "도면 포함 요소 (기본: 깨끗한 부품만)"),
        ("Center Line", "중심선"),
        ("Dimensions", "치수선"),
        ("Title", "표제"),
        ("Show set plate", "세트 판 표시"),
        ("Protrusion", "돌출"),
        ("Draw centre lines on the inserted part", "삽입 부품에 중심선을 그립니다"),
        ("Include dimension lines and labels (off = clean part geometry only)", "치수선과 치수 문자를 함께 삽입합니다 (끄면 부품 형상만)"),
        ("Include the title and summary text block", "표제와 요약 문자를 함께 삽입합니다"),
        ("Draw the clamped plate section (hatch) in the set assembly", "세트 조립에서 판 단면(해치)을 함께 그립니다"),
        ("Live preview", "실시간 미리보기"),
        ("Insert into Drawing (continuous)", "도면 삽입 (연속)"),
        ("Inserting... (Esc ends)", "삽입 중… (Esc 종료)"),
        ("Click points in the drawing to place 1:1 blocks; Esc ends the placement", "도면 위를 클릭할 때마다 1:1로 배치합니다 · Esc로 종료"),
        ("Rotate 90°", "회전 90°"),
        ("Rotate the inserted block by 90° counter-clockwise (current {deg}°)", "삽입 방향을 90°씩 반시계 방향으로 회전합니다 (현재 {deg}°)"),
        ("Drag angle on insert", "삽입 시 각도 드래그"),
        (
            "Rotation angle of the inserted part (0–360°): type or drag to set any angle",
            "삽입 부품의 회전 각도 (0–360°): 직접 입력하거나 끌어 원하는 각도로 지정",
        ),
        (
            "After clicking the insertion point, move the mouse to set the angle: click to place, Shift = 15° steps, Enter = fixed angle, Esc = cancel",
            "삽입점을 클릭한 뒤 마우스로 각도를 지정합니다: 클릭 확정 · Shift = 15° 단위 · Enter = 고정 각도 · Esc = 취소",
        ),
        // Existing labels the palette reuses.
        ("Standard series", "규격 계열"),
        ("KS Annex", "KS 부속서"),
        ("Insert mode", "삽입 모드"),
        ("Single part", "단품"),
        ("Set assembly", "세트 조립"),
        ("Call size", "호칭"),
        ("Length L (mm)", "길이 L (mm)"),
        ("Plate thickness T (mm)", "판 두께 T (mm)"),
        ("Min recommended L = {l} mm", "최소 권장 L = {l} mm"),
        ("Thread: KS simple line", "나사산: KS 제도 단순선"),
        ("Group", "그룹"),
        ("All", "모두"),
        ("Section", "호칭"),
        ("Beam length (mm, 0 = section only)", "길이 L (mm, 0 = 단면만)"),
        ("Wheel: zoom · Drag: pan · Double-click: fit", "휠: 확대·축소 · 드래그: 이동 · 더블클릭: 맞춤"),
        ("Plain washer", "평와샤"),
        ("Spring lock washer", "스프링와샤"),
        ("Hex nut", "육각너트"),
        ("Close", "닫기"),
        ("Rotation", "회전 각도"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "label {en}");
    }
    // Chinese catalog covers the new palette labels too.
    for (en, zh) in [
        ("KS Parts Palette", "KS 零件面板"),
        ("Insert into Drawing (continuous)", "插入图纸 (连续)"),
        ("Show set plate", "显示装配板"),
        ("Rotate 90°", "旋转 90°"),
        ("Drag angle on insert", "插入时拖动角度"),
        ("KS part angle", "L型钢"),
        ("KS part channel", "槽钢"),
        ("KS part flat bar", "扁钢"),
        ("KS part tube", "方矩管"),
        ("KS part pipe", "圆管"),
        ("KS part round bar", "圆钢·六角钢"),
        ("KS part countersunk bolt", "沉头螺栓"),
        ("KS menu fasteners", "紧固件"),
        ("KS menu steel", "型钢"),
        ("KS menu hole tap", "孔·攻丝"),
        ("KS menu mech", "机械要素"),
        ("KS part O-ring", "O型圈"),
        ("KS part bearing", "球轴承"),
        ("KS part parallel key", "平键"),
        ("KS part snap ring", "卡簧"),
        ("Group into a block (with attributes)", "合并为块（含属性）"),
        ("Equal angle", "等边"),
        ("Unequal angle", "不等边"),
        ("Custom size (width · thickness)", "自定义尺寸 (宽·厚)"),
    ] {
        assert_eq!(crate::i18n::tr("zh", en), zh, "zh label {en}");
    }
}

#[test]
#[allow(clippy::cognitive_complexity)]
fn v3_parts_flow_from_buttons_into_engine_params_and_previews() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // Every part button opens its category with clean defaults and an engine-computable preview.
    for btn in PartButton::ALL {
        open_button(&mut app, &ctx, btn);
        let st = state_of(&ctx);
        assert_eq!(active_button(&ctx), Some(btn), "{btn:?}");
        assert!(st.include_block, "{btn:?}: block + attributes is ON by default");
        let expected_material = match btn {
            PartButton::ORing => "NBR",
            PartButton::Bearing => "SUJ2",
            PartButton::ParallelKey => "S45C",
            PartButton::SnapRing => "SK5",
            _ => "SS400",
        };
        assert_eq!(st.material, expected_material, "{btn:?}");
        let p = st.params();
        assert_eq!(p["include_block"], json!(true), "{btn:?}");
        assert_eq!(p["material"], json!(expected_material), "{btn:?}");
        assert_eq!(p["include_center"], json!(true), "{btn:?}");
        assert_eq!(p["include_dims"], json!(false), "{btn:?}");
        assert_eq!(p["include_title"], json!(false), "{btn:?}");
        let prev = compute_state(&st).unwrap_or_else(|e| panic!("{btn:?}: {e}"));
        assert!(!preview_parts(&prev).1.outline.is_empty(), "{btn:?} preview geometry");
        assert!(preview_parts(&prev).1.labels.is_empty(), "{btn:?} clean preview");
        assert_eq!(preview_verdict(&prev), Verdict::Ok, "{btn:?}");
    }
    // Pipe: SPP / STK toggle and name list.
    open_button(&mut app, &ctx, PartButton::Pipe);
    let mut st = state_of(&ctx);
    assert_eq!(st.params()["category"], json!("pipe"));
    assert_eq!(st.params()["name"], json!("SPP-15A"));
    st.pipe_kind = PipeKind::Sgt;
    st.pipe_name = default_pipe_name(PipeKind::Sgt).to_string();
    let p = st.params();
    assert_eq!((p["category"].as_str(), p["name"].as_str()), (Some("pipe"), Some("STK-48.6×2.3")));
    // Round bar: hex switch.
    st.category = Category::RoundBar;
    st.roundbar_kind = RoundBarKind::Hex;
    st.roundbar_name = default_roundbar_name(RoundBarKind::Hex).to_string();
    assert_eq!(st.params()["name"], json!("HEX-19"));
    // Material and block toggle flow.
    st.material = "SUS304".to_string();
    st.include_block = false;
    let prev = compute_state(&st).expect("round bar computes");
    assert!(matches!(prev, Preview::Section(_)));
    let p = st.params();
    assert_eq!((p["material"].as_str(), p["include_block"].as_bool()), (Some("SUS304"), Some(false)));
    // Special: kind/size/length flow into the params and mass.
    open_button(&mut app, &ctx, PartButton::Special(SpecialKind::Countersunk));
    let mut st = state_of(&ctx);
    let p = st.params();
    assert_eq!((p["category"].as_str(), p["kind"].as_str()), (Some("special"), Some("countersunk")));
    assert!(p.get("L").is_some());
    st.special_kind = SpecialKind::CapNut;
    st.normalize_special();
    let p = st.params();
    assert_eq!(p["kind"], json!("capnut"));
    assert!(p.get("L").is_none(), "cap nut has no length");
    // Hole: mtap → slot switch resets the size and toggles the extra params.
    open_button(&mut app, &ctx, PartButton::HoleMTap);
    let mut st = state_of(&ctx);
    let p = st.params();
    assert_eq!((p["category"].as_str(), p["kind"].as_str(), p["view"].as_str()), (Some("hole"), Some("mtap"), Some("plan")));
    assert!(p.get("depth").is_some() && p.get("thickness").is_some());
    st.hole_kind = HoleKind::Slot;
    st.normalize_hole();
    let p = st.params();
    assert_eq!(p["kind"], json!("slot"));
    assert!(p.get("depth").is_none() && p.get("slotLen").is_some());
    st.hole_kind = HoleKind::PipeTap;
    st.normalize_hole();
    st.hole_thread = PipeThread::Pf;
    let p = st.params();
    assert_eq!(p["thread"], json!("pf"));
    st.hole_kind = HoleKind::Through;
    st.normalize_hole();
    st.hole_fit = HoleFit::Coarse;
    assert_eq!(st.params()["fit"], json!("coarse"));
    // Hole drawing view switch.
    st.hole_view = HoleView::Both;
    assert!(compute_state(&st).is_ok());
    // Mechanical elements (4th patch): kind/size/view/service params and previews.
    open_button(&mut app, &ctx, PartButton::ORing);
    let mut st = state_of(&ctx);
    let p = st.params();
    assert_eq!((p["category"].as_str(), p["kind"].as_str(), p["size"].as_str()), (Some("mech"), Some("oring"), Some("P-22A")));
    assert_eq!((p["view"].as_str(), p["service"].as_str()), (Some("section"), Some("static")));
    assert!(p.get("L").is_none());
    st.mech_service = ORingService::Dynamic;
    st.mech_view = MechView::Front;
    let p = st.params();
    assert_eq!((p["service"].as_str(), p["view"].as_str()), (Some("dynamic"), Some("front")));
    assert!(compute_state(&st).is_ok());
    st.mech_kind = MechKind::Bearing;
    st.mech_size = default_mech_size(MechKind::Bearing).to_string();
    st.mech_view = MechView::Both;
    st.normalize_mech();
    let p = st.params();
    assert_eq!((p["kind"].as_str(), p["size"].as_str(), p["view"].as_str()), (Some("bearing"), Some("6204"), Some("both")));
    assert!(p.get("service").is_none() && p.get("ringType").is_none());
    let prev = compute_state(&st).expect("bearing preview");
    assert!(matches!(prev, Preview::Mech(_)));
    // Key: default key length follows the table and flows into L.
    st.mech_kind = MechKind::Key;
    st.mech_size = "8×7".to_string();
    st.mech_view = MechView::Both;
    st.normalize_mech();
    assert_eq!(st.mech_length, 40.0, "8×7 default L");
    assert_eq!(st.params()["L"], json!(40.0));
    // Snap ring: front-only view; shaft/bore switch resets to that type's default size.
    st.mech_kind = MechKind::SnapRing;
    st.mech_ring_type = SnapRingType::Shaft;
    st.mech_size = default_snapring_size(SnapRingType::Shaft).to_string();
    st.mech_view = MechView::Both;
    st.normalize_mech();
    assert_eq!((st.mech_size.as_str(), st.mech_view), ("S-20", MechView::Front));
    let p = st.params();
    assert_eq!((p["kind"].as_str(), p["ringType"].as_str(), p["view"].as_str()), (Some("snapring"), Some("shaft"), Some("front")));
    st.mech_ring_type = SnapRingType::Bore;
    st.mech_size = default_snapring_size(SnapRingType::Bore).to_string();
    st.normalize_mech();
    assert_eq!(st.mech_size, "R-20");
    assert!(compute_state(&st).is_ok());
    // A size the table does not have is an error the palette shows.
    st.mech_size = "R-999".to_string();
    assert!(compute_state(&st).is_err());
}

#[test]
fn bom_view_scans_inserted_parts_and_renders_in_the_palette() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    for _ in 0..2 {
        app.session.execute("ksparts", &json!({ "kind": "hex_bolt_partial", "series": "ks", "size": "12", "L": 50 })).unwrap();
    }
    app.session.execute("ksparts", &json!({ "category": "angle", "name": "L-75×75×6", "length": 6000 })).unwrap();
    app.session.execute("ksparts", &json!({ "category": "hole", "kind": "mtap", "size": "M10" })).unwrap();
    let table = ksparts::scan_bom(app.session.doc().unwrap());
    assert_eq!((table.scanned, table.excluded_holes, table.total_qty), (3, 1, 3));

    // The BOM button path: open_bom → palette reads the request → BOM view state.
    open_bom(&mut app);
    run_palette(&mut app, &ctx, 1280.0, 800.0);
    let st = state_of(&ctx);
    assert!(st.open && st.bom_view, "palette opened on its BOM view");
    assert!(bom_view_active(&ctx));
    // Run a few frames on the BOM view (draws the grid) without panicking.
    for _ in 0..3 {
        run_palette(&mut app, &ctx, 1280.0, 800.0);
    }
    assert!(state_of(&ctx).bom_view);
    // The BOM view's insert action starts the interactive table placement.
    app.session.start_ksbom_placement(&json!({ "textHeight": 3.0 })).unwrap();
    assert_eq!(app.session.running.as_ref().map(|r| r.id.as_str()), Some("ksbom"));
    let before = app.session.doc().unwrap().model.iter().count();
    app.session.input(cadcraft_engine::Input::Point(Vec2::new(0.0, -100.0))).unwrap();
    assert!(app.session.doc().unwrap().model.iter().count() > before + 20, "BOM table entities inserted");
    // Switching back to the Parts tab restores the part inputs.
    let mut st = state_of(&ctx);
    st.bom_view = false;
    set_temp(&ctx, STATE_KEY, st);
    run_palette(&mut app, &ctx, 1280.0, 800.0);
    assert!(!state_of(&ctx).bom_view);
}

#[test]
fn ksbom_command_route_opens_the_palette_bom_view() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // Typed commands reach `route` with null params (like `multiplot`, `spring`): JSON/script calls
    // carrying parameters go to the engine command instead.
    let r = crate::managers::route(&mut app, "ksbom", &Value::Null).expect("ksbom route exists");
    assert!(r.is_ok(), "ksbom palette route succeeds");
    assert!(crate::managers::route(&mut app, "ksbom", &json!({ "csv": "x.csv" })).is_none(), "parameterized ksbom runs the engine command");
    run_palette(&mut app, &ctx, 1280.0, 800.0);
    let st = state_of(&ctx);
    assert!(st.open && st.bom_view, "ksbom route opened the BOM view");
}

#[test]
fn kscalc_and_ksdetail_routes_open_the_new_palettes_and_parameters_go_to_the_engine() {
    let _g = lock();
    let ctx = headless_ctx();
    let mut app = app_with_drawing();
    // Typed commands without parameters request their docked palette.
    assert!(crate::managers::route(&mut app, "kscalc", &Value::Null).expect("kscalc route").is_ok());
    assert!(crate::managers::route(&mut app, "kscalc", &json!({ "tab": "shaft" })).is_none(), "parameterized kscalc runs the engine command");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        crate::managers::ks_calc::palette(&mut app, ui);
    });
    out.textures_delta.clear();
    assert!(crate::managers::ks_calc::is_open(&ctx), "kscalc opened the design-calculator palette");

    // The detail route opens the detail palette and closes the calculator palette.
    for cmd in ["detailview", "ksdetail", "detail"] {
        assert!(crate::managers::route(&mut app, cmd, &Value::Null).expect("detail route").is_ok(), "{cmd}");
    }
    assert!(crate::managers::route(&mut app, "detailview", &json!({ "source": [0, 0], "radius": 5, "target": [30, 0] })).is_none());
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        crate::managers::ks_detail::palette(&mut app, ui);
    });
    out.textures_delta.clear();
    assert!(crate::managers::ks_detail::is_open(&ctx), "detailview/ksdetail opened the detail-view palette");
    assert!(!crate::managers::ks_calc::is_open(&ctx), "opening the detail palette closes the calculator palette");

    // Running the calculator palette closes the detail palette.
    crate::managers::ks_calc::open(&mut app);
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        crate::managers::ks_calc::palette(&mut app, ui);
    });
    out.textures_delta.clear();
    assert!(crate::managers::ks_calc::is_open(&ctx) && !crate::managers::ks_detail::is_open(&ctx));
}

#[test]
fn v5_ui_labels_are_translated_to_korean_and_chinese() {
    let _g = lock();
    for (en, ko) in [
        ("Design Calculator", "설계 계산기"),
        ("Design calculator", "설계 계산기"),
        ("Detail View", "상세도"),
        ("Detail view", "상세도"),
        ("Create Detail View", "상세도 작성"),
        ("Calc tab bolt", "볼트"),
        ("Calc tab shaft", "축"),
        ("Calc tab key", "키"),
        ("Calc tab bearing", "베어링"),
        ("Calc tab gear", "기어"),
        ("Calc tab vbelt", "V벨트"),
        ("Insert Summary to Drawing", "도면에 계산 결과표 삽입"),
        ("Property class", "강도등급"),
        ("Friction coefficient K", "마찰계수 K"),
        ("Tightening torque T", "체결 토크 T"),
        ("Allowable shear stress τa", "허용 전단응력 τa"),
        ("Allowable bearing stress σa", "허용 지압응력 σa"),
        ("Allowable bending stress σa", "허용 굽힘응력 σa"),
        ("Bearing designation", "베어링 호칭"),
        ("Basic dynamic rating C", "기본 동정격하중 C"),
        ("Belt section", "벨트 형"),
        ("Magnification", "배율"),
        ("Window radius", "창 반지름"),
        ("Rectangular window", "직사각형 창"),
        ("Source region", "원본 영역"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "ko label {en}");
    }
    for (en, zh) in [
        ("Design Calculator", "设计计算器"),
        ("Detail View", "详图"),
        ("Create Detail View", "创建详图"),
        ("Calc tab bolt", "螺栓"),
        ("Calc tab shaft", "轴"),
        ("Calc tab key", "键"),
        ("Calc tab bearing", "轴承"),
        ("Calc tab gear", "齿轮"),
        ("Calc tab vbelt", "V带"),
        ("Insert Summary to Drawing", "将结果表插入图纸"),
        ("Magnification", "放大倍数"),
        ("Source region", "源区域"),
    ] {
        assert_eq!(crate::i18n::tr("zh", en), zh, "zh label {en}");
    }
}

#[test]
fn oring_series_buttons_filter_sizes_and_custom_mode_computes_groove() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let uid = uid_of(&app);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_accessibility_check(false)
        // The mech summaries carry Korean text (치수·홈 폭·압축률); the headless test has no Korean face.
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    st.category = Category::Mech;
    st.mech_kind = MechKind::ORing;
    st.mech_view = MechView::Section;
    st.mech_oring_series = ORingSeries::P;
    st.mech_size = "P-22A".to_string();
    st.material = "NBR".to_string();
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);

    // Opening the O-ring stays on the P series with the P-22A default.
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::P, "P-22A"));
    assert!(st.params().get("d1").is_none(), "standard rows carry no custom fields: {:?}", st.params());
    // Series buttons filter the call sizes and pick each series' representative default.
    h.get_by_label("G").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::G, "G-25"));
    assert_eq!((st.params()["size"].as_str(), st.params()["oringSeries"].as_str()), (Some("G-25"), Some("g")));
    h.get_by_label("S").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::S, "S-3"));
    assert_eq!((st.params()["size"].as_str(), st.params()["oringSeries"].as_str()), (Some("S-3"), Some("s")));
    let prev = compute_state(&st).unwrap();
    assert_eq!(preview_verdict(&prev), Verdict::Ok);
    assert!(preview_parts(&prev).1.labels.is_empty(), "clean S series preview");
    h.get_by_label("AN").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::An, "AS568-006"));
    let prev = compute_state(&st).unwrap();
    assert!(matches!(prev, Preview::Mech(_)));
    // Custom: d1 / CS / compression inputs replace the size dropdown and flow into the engine.
    h.get_by_label("Custom").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!(st.mech_oring_series, ORingSeries::Custom);
    let p = st.params();
    assert_eq!((p["size"].as_str(), p["oringSeries"].as_str()), (Some("CUSTOM"), Some("custom")));
    assert_eq!((p["d1"].as_f64(), p["cs"].as_f64(), p["compression"].as_f64()), (Some(21.7), Some(3.5), Some(0.25)));
    let prev = compute_state(&st).expect("custom preview computes");
    let Preview::Mech(res) = &prev else { panic!("mech preview") };
    assert!(res.title.contains("사용자 지정"), "{}", res.title);
    assert!(res.summary.iter().any(|s| s.contains("3.6") && s.contains("2.625")), "{:?}", res.summary);
    assert_eq!(preview_verdict(&prev), Verdict::Ok);
    // Wide compression warns; an invalid CS is an engine error shown in the preview box.
    let mut wide = st.clone();
    wide.mech_oring_compression = 0.40;
    assert_eq!(preview_verdict(&compute_state(&wide).unwrap()), Verdict::Warn);
    let mut bad = st.clone();
    bad.mech_oring_cs = 0.0;
    assert!(compute_state(&bad).is_err());
    // Back to P restores the P-22A default.
    h.get_by_label("P").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::P, "P-22A"));
    assert_eq!(st.params()["size"], json!("P-22A"));
}

#[test]
fn v52_oring_series_and_custom_labels_are_translated() {
    let _g = lock();
    for (en, ko) in [
        ("O-ring series", "O링 계열"),
        ("Custom", "사용자 지정"),
        ("Inner diameter d1 (mm)", "내경 d1 (mm)"),
        ("Cross-section CS (mm)", "단면 CS (mm)"),
        ("Compression ratio (%)", "압축률 (%)"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "ko label {en}");
    }
    for (en, zh) in [
        ("O-ring series", "O型圈系列"),
        ("Custom", "自定义"),
        ("Inner diameter d1 (mm)", "内径 d1 (mm)"),
        ("Cross-section CS (mm)", "截面 CS (mm)"),
        ("Compression ratio (%)", "压缩率 (%)"),
    ] {
        assert_eq!(crate::i18n::tr("zh", en), zh, "zh label {en}");
    }
}

#[test]
fn v54_oring_spec_table_filters_searches_and_selects_rows() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    let app = app_with_drawing();
    let uid = uid_of(&app);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_accessibility_check(false)
        // The table carries Korean/Chinese labels and the mech summary is Korean.
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
    let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
    st.open = true;
    st.category = Category::Mech;
    st.mech_kind = MechKind::ORing;
    st.mech_view = MechView::Section;
    st.mech_oring_series = ORingSeries::P;
    st.mech_size = "P-22A".to_string();
    st.material = "NBR".to_string();
    set_temp(&h.ctx, STATE_KEY, st);
    h.run_steps(2);

    // `규격표` sits next to the series selector and opens the floating table (closed by default).
    assert!(!state_of(&h.ctx).oring_table_open, "spec table closed by default");
    h.get_by_label("Spec table").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(st.oring_table_open, "spec table window opens from the button");
    assert_eq!(st.oring_table_filter, Some(ORingSeries::P), "filter syncs with the current series");
    assert!(st.oring_table_query.is_empty());
    // P rows are shown (P-3 is first) and AN rows are filtered out.
    assert!(h.query_by_label("P-3").is_some(), "P-3 row visible");
    assert!(h.query_by_label("AS568-110").is_none(), "AN row filtered out on the P filter");

    // Series filter G (window button, left of the 320 px right-dock palette): 56 rows, G-25 first.
    let g_filter = h.get_all_by_label("G").find(|n| n.rect().left() < 900.0).expect("spec table G filter button");
    g_filter.click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).oring_table_filter, Some(ORingSeries::G));
    assert!(h.query_by_label("G-25").is_some(), "G-25 row visible");
    assert!(h.query_by_label("P-3").is_none(), "P rows hidden on the G filter");
    // Single click selects the row immediately; the window stays open.
    h.get_by_label("G-25").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::G, "G-25"));
    assert!(st.oring_table_open, "window stays open after selecting a row");
    assert_eq!((st.params()["size"].as_str(), st.params()["oringSeries"].as_str()), (Some("G-25"), Some("g")));

    // 전체 + numeric search (d1 / CS / bore): "2.62" finds the AS568 1xx cross-section rows.
    h.get_by_label("All").click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).oring_table_filter, None);
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("2.62");
    h.run_steps(3);
    assert_eq!(state_of(&h.ctx).oring_table_query, "2.62");
    assert!(h.query_by_label("AS568-102").is_some(), "CS 2.62 row visible after numeric search");
    assert!(h.query_by_label("P-3").is_none(), "other rows filtered out by the search");
    h.get_by_label("AS568-102").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::An, "AS568-102"));
    assert_eq!(st.params()["oringSeries"], json!("an"));

    // Clear the search from the window's × button and search by designation.
    let clear = h.get_all_by_label("×").find(|n| n.rect().left() < 900.0).expect("spec table clear search button");
    clear.click();
    h.run_steps(2);
    assert!(state_of(&h.ctx).oring_table_query.is_empty());
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("AS568-110");
    h.run_steps(3);
    assert!(h.query_by_label("AS568-110").is_some(), "designation search finds AS568-110");
    h.get_by_label("AS568-110").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::An, "AS568-110"));
    assert_eq!(st.params()["size"], json!("AS568-110"));

    // Flipping the palette to 사용자 지정 and reopening the table resets the filter to 전체.
    h.get_by_label("Spec table").click();
    h.run_steps(2);
    assert!(!state_of(&h.ctx).oring_table_open, "Spec table button toggles the window closed");
    h.get_by_label("Custom").click();
    h.run_steps(2);
    assert_eq!(state_of(&h.ctx).mech_oring_series, ORingSeries::Custom);
    h.get_by_label("Spec table").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(st.oring_table_open);
    assert_eq!(st.oring_table_filter, None, "Custom has no series filter → 전체");
    assert!(st.oring_table_query.is_empty(), "opening clears the old search");
    // Clicking a row switches off Custom and picks that series/size.
    assert!(h.query_by_label("P-3").is_some(), "P-3 row visible under 전체");
    h.get_by_label("P-3").click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert_eq!((st.mech_oring_series, st.mech_size.as_str()), (ORingSeries::P, "P-3"));
    assert_eq!((st.params()["size"].as_str(), st.params()["oringSeries"].as_str()), (Some("P-3"), Some("p")));
    assert!(st.oring_table_open, "row click leaves the window open for browsing");

    // The window's 닫기 button closes it without closing the palette.
    let close = h.get_all_by_label("Close").find(|n| n.rect().left() < 900.0).expect("spec table close button");
    close.click();
    h.run_steps(2);
    let st = state_of(&h.ctx);
    assert!(!st.oring_table_open, "닫기 closes the spec table window");
    assert!(st.open, "palette stays open");
}

#[test]
fn v54_oring_spec_table_labels_are_translated() {
    let _g = lock();
    for (en, ko) in [
        ("Spec table", "규격표"),
        ("O-ring spec table", "O링 규격표"),
        ("Size", "호칭"),
        ("Series", "계열"),
        ("ID d1", "안지름 d1"),
        ("CS", "굵기 CS"),
        ("Shaft d", "축 d"),
        ("Bore", "구멍 bore"),
        ("Groove width", "홈 폭"),
        ("Groove depth", "홈 깊이"),
        ("Search", "검색"),
        ("Click a row to select", "행을 클릭하면 선택됩니다"),
        ("Showing {n} of {total} sizes", "전체 {total}종 중 {n}종"),
    ] {
        assert_eq!(crate::i18n::tr("ko", en), ko, "ko label {en}");
    }
    for (en, zh) in [
        ("Spec table", "规格表"),
        ("O-ring spec table", "O型圈规格表"),
        ("Size", "公称"),
        ("Series", "系列"),
        ("ID d1", "内径 d1"),
        ("CS", "截面 CS"),
        ("Shaft d", "轴 d"),
        ("Bore", "孔 bore"),
        ("Groove width", "沟槽宽"),
        ("Groove depth", "沟槽深"),
        ("Search", "搜索"),
        ("Click a row to select", "单击行即可选择"),
        ("Showing {n} of {total} sizes", "共 {total} 种，显示 {n} 种"),
    ] {
        assert_eq!(crate::i18n::tr("zh", en), zh, "zh label {en}");
    }
}

#[test]
fn korean_ui_keeps_the_oring_series_letters_verbatim() {
    let _g = lock();
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    // ko.tsv maps `S` to `남` for compass directions; that entry stays, but the O-ring series
    // letters P · G · S · AN must be drawn verbatim (never `남`) in the palette and the spec table.
    assert_eq!(crate::i18n::tr("ko", "S"), "남", "the compass translation stays in the catalog");
    crate::i18n::with_language("ko", || {
        let app = app_with_drawing();
        let uid = uid_of(&app);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .build_ui_state(|ui, app: &mut CadApp| palette(app, ui), app);
        let mut st = State::new(KS_PARTS_GEN.load(Ordering::Relaxed), uid);
        st.open = true;
        st.category = Category::Mech;
        st.mech_kind = MechKind::ORing;
        st.mech_view = MechView::Section;
        st.mech_oring_series = ORingSeries::P;
        st.mech_size = "P-22A".to_string();
        set_temp(&h.ctx, STATE_KEY, st);
        h.run_steps(2);
        // The palette's S series button (right dock, x > 900) reads `S`, and no `남` is drawn.
        assert!(h.query_by_label("남").is_none(), "the S series button must not show the compass 남");
        let s_button = h.get_all_by_label("S").find(|n| n.rect().left() > 900.0).expect("palette S series button");
        s_button.click();
        h.run_steps(2);
        assert_eq!(state_of(&h.ctx).mech_oring_series, ORingSeries::S);
        // The spec table's S filter button (window, x < 900) reads `S` as well.
        h.get_by_label("규격표").click();
        h.run_steps(2);
        assert_eq!(state_of(&h.ctx).oring_table_filter, Some(ORingSeries::S));
        assert!(h.query_by_label("남").is_none(), "the spec table S filter must not show the compass 남");
        let table_s = h.get_all_by_label("S").find(|n| n.rect().left() < 900.0).expect("spec table S filter button");
        table_s.click();
        h.run_steps(2);
        assert_eq!(state_of(&h.ctx).oring_table_filter, Some(ORingSeries::S));
    });
}

/// The CADKOREA window tests live in `managers/cadkorea/tests.rs`; attached here so the fork's
/// `ks-test.yml` workflow filter (`managers::ks_parts`) runs them in CI without editing the workflow.
#[path = "../cadkorea/tests.rs"]
mod cadkorea_ui;
