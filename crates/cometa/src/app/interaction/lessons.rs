use super::*;
use crate::studio::checks::Canvas;
use cometa_core::demo_guide::Task;
use cometa_core::demo_sim::SimProfile;

fn advance(app: &mut CometaApp) {
    app.note_frame(960, 600, Instant::now());
    let now = app.demo.as_ref().unwrap().sim_at + Duration::from_millis(50);
    app.tick_demo_at(now);
}

#[test]
fn rehearsal_requires_two_distinct_actions_and_never_uses_a_live_session() {
    let (mut app, ctx, _) = demo_app("lesson-isolated");
    key(&mut app, &ctx, Key::F9);
    assert!(app.demo.is_none());
    app.snapshot.stage = Stage::Live;
    app.prepare_lesson(&ctx, Task::Follow);
    assert!(app.demo.is_none());
    app.snapshot.stage = Stage::Idle;
    app.auto_connect = Some(AutoConnect::Udp);
    app.prepare_lesson(&ctx, Task::Follow);
    assert!(app.demo.is_none());
    app.auto_connect = None;
    key(&mut app, &ctx, Key::F10);
    assert_eq!(app.menu_tab, Tab::Autopilot);
    assert!(!app.guiding());
    let canvas = Canvas::new(732.);
    canvas.click("Sígueme", |ui| app.lesson_menu(ui));
    canvas.click("Preparar simulación", |ui| app.lesson_menu(ui));
    assert!(app.prepared_lesson() && !app.guiding() && !app.menu_open);
    advance(&mut app);
    assert!(!app.guiding());
    key(&mut app, &ctx, Key::Enter);
    assert!(app.guiding());
    assert!(app.controller.shared().is_none());
    let start = app.demo.as_ref().unwrap().virtual_pilot().unwrap();
    for _ in 0..40 {
        advance(&mut app);
    }
    assert_ne!(app.demo.as_ref().unwrap().virtual_pilot(), Some(start));
    assert!(app.controller.shared().is_none());
    app.stop_lesson(LessonEnd::Lost);
    assert!(app.demo.as_ref().unwrap().reference_lost());
    key(&mut app, &ctx, Key::F4);
    assert!(app.reviewing_lesson() && app.menu_open && app.menu_tab == Tab::Replay);
    let at = app.demo.as_ref().unwrap().sim.pose().time;
    advance(&mut app);
    assert_eq!(at, app.demo.as_ref().unwrap().sim.pose().time);
    key(&mut app, &ctx, Key::Escape);
    key(&mut app, &ctx, Key::Enter);
    assert!(!app.guiding());
    key(&mut app, &ctx, Key::F9);
    assert!(!app.has_lesson() && app.demo.is_none());
    assert!(app.dry && app.controller.shared().is_none());
}

#[test]
fn interruptions_are_terminal_and_focus_cancels_the_second_step() {
    let (mut app, ctx, _) = demo_app("lesson-focus");
    for task in [Task::Follow, Task::Watch, Task::Search] {
        app.prepare_lesson(&ctx, task);
        app.window_focused = false;
        advance(&mut app);
        app.window_focused = true;
        advance(&mut app);
        app.start_lesson();
        assert!(!app.guiding() && !app.prepared_lesson());
        app.prepare_lesson(&ctx, task);
        advance(&mut app);
        app.start_lesson();
        assert!(app.guiding());
        app.key_axes[2] = 0.7;
        advance(&mut app);
        assert!(!app.guiding() && app.has_lesson());
        app.key_axes = [0.; 5];
        advance(&mut app);
        assert!(!app.guiding());
        app.prepare_lesson(&ctx, task);
        advance(&mut app);
        app.start_lesson();
        key(&mut app, &ctx, Key::Space);
        assert!(!app.guiding());
        app.prepare_lesson(&ctx, task);
        advance(&mut app);
        app.start_lesson();
        key(&mut app, &ctx, Key::F10);
        advance(&mut app);
        assert!(app.menu_open && !app.guiding());
        key(&mut app, &ctx, Key::Escape);
        app.restart_demo(false);
        assert!(!app.has_lesson());
    }
}

#[test]
fn profile_change_dry_and_unplug_block_reactivation() {
    let (mut app, ctx, _) = demo_app("lesson-pad");
    app.set_demo_profile(SimProfile::WhoopAngle);
    app.prepare_lesson(&ctx, Task::Watch);
    assert!(!app.prepared_lesson());
    app.set_demo_profile(SimProfile::Assisted);
    app.restart_demo(false);
    app.set_dry(true);
    app.prepare_lesson(&ctx, Task::Follow);
    assert!(!app.prepared_lesson());
    app.set_dry(false);
    app.apply_pad_reading(Some(pad_reading(Some(0), 0., 0)), false, &ctx);
    advance(&mut app);
    app.prepare_lesson(&ctx, Task::Search);
    advance(&mut app);
    app.apply_pad_reading(Some(pad_reading(Some(0), 0., XINPUT_A)), false, &ctx);
    assert!(app.guiding());
    app.apply_pad_reading(None, false, &ctx);
    assert!(!app.guiding());
    app.apply_pad_reading(Some(pad_reading(Some(1), 0., XINPUT_A)), false, &ctx);
    advance(&mut app);
    assert!(!app.guiding());
    app.restart_demo(true);
    app.prepare_lesson(&ctx, Task::Follow);
    assert!(!app.prepared_lesson());
}

#[test]
fn mission_choices_can_be_reviewed_at_both_widths() {
    for width in [732., 998.] {
        let (mut app, ctx, _) = demo_app(&format!("lesson-{width}"));
        let canvas = Canvas::new(width);
        for (task, label) in [
            (Task::Watch, "Vigilar"),
            (Task::Search, "Buscar"),
            (Task::Follow, "Sígueme"),
        ] {
            key(&mut app, &ctx, Key::F10);
            canvas.click(label, |ui| app.lesson_menu(ui));
            assert!(!app.guiding());
            canvas.click("Preparar simulación", |ui| app.lesson_menu(ui));
            advance(&mut app);
            app.start_lesson();
            assert_eq!(app.guide_label(), Some(label), "{task:?}");
            app.stop_lesson(LessonEnd::Manual);
            advance(&mut app);
            assert!(!app.guiding());
        }
    }
}

#[test]
fn selected_search_area_survives_review_and_only_a_confirmed_delete_clears_the_trace() {
    use crate::i18n::t;
    for (width, size, total) in [(732., "6 × 12 m", 3), (998., "8 × 16 m", 4)] {
        let (mut app, ctx, _) = demo_app(&format!("lesson-search-{total}"));
        let canvas = Canvas::new(width);
        key(&mut app, &ctx, Key::F10);
        canvas.click("Buscar", |ui| app.lesson_menu(ui));
        canvas.click(size, |ui| app.lesson_menu(ui));
        canvas.click("Preparar simulación", |ui| app.lesson_menu(ui));
        assert!(app.prepared_lesson() && !app.guiding());
        advance(&mut app);
        app.start_lesson();
        assert_eq!(app.guide_label(), Some("Buscar"));
        advance(&mut app);
        app.stop_lesson(LessonEnd::Manual);
        let page = app.missions.page;
        key(&mut app, &ctx, Key::F4);
        let labels = canvas.render(vec![], |ui| app.draw_lesson_review(ui));
        for expected in [
            format!("{} · {size}", t("Zona de búsqueda")),
            format!("{}  0/{total}", t("Franjas recorridas")),
            format!("{}  {total}", t("Franjas pendientes")),
        ] {
            assert!(labels.iter().any(|(s, _)| *s == expected), "{expected}");
        }
        canvas.click("Borrar repetición", |ui| app.draw_lesson_review(ui));
        assert!(app.reviewing_lesson());
        canvas.click("Cancelar", |ui| app.draw_lesson_review(ui));
        assert!(app.reviewing_lesson());
        canvas.click("Borrar repetición", |ui| app.draw_lesson_review(ui));
        canvas.click("Confirmar borrado", |ui| app.draw_lesson_review(ui));
        assert!(!app.has_lesson() && !app.reviewing_lesson() && !app.guiding());
        assert!(app.demo.is_some() && app.controller.shared().is_none());
        assert!(app.missions.page == page && !app.menu_open);
    }
}

#[test]
fn connected_equipment_shows_only_observation_without_virtual_data() {
    let (mut app, ctx, _) = demo_app("lesson-observe");
    key(&mut app, &ctx, Key::F9);
    app.snapshot.stage = Stage::Live;
    key(&mut app, &ctx, Key::F10);
    for width in [732., 998.] {
        let canvas = Canvas::new(width);
        let text = canvas.render(vec![], |ui| app.lesson_menu(ui));
        let has = |label| text.iter().any(|(s, _)| s == crate::i18n::t(label));
        for label in ["Abrir Visión", "Solo observación", "Sin vídeo", "Sin datos"] {
            assert!(has(label), "{label}");
        }
        for label in [
            "Preparar simulación",
            "Iniciar simulación",
            "Recorrido previsto",
            "Sígueme",
            "Posición disponible",
        ] {
            assert!(!has(label), "{label}");
        }
        canvas.click("Abrir Visión", |ui| app.lesson_menu(ui));
        assert_eq!(app.menu_tab, Tab::Fauna);
        assert!(app.demo.is_none() && app.dry);
        key(&mut app, &ctx, Key::F10);
    }
}

#[test]
fn simulator_buttons_require_a_fresh_click_and_preserve_the_incident() {
    let (mut app, ctx, _) = demo_app("lesson-click");
    let canvas = Canvas::new(732.);
    let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(732., 456.));
    app.prepare_lesson(&ctx, Task::Follow);
    advance(&mut app);
    let render = |ui: &mut Ui| app.lesson_hud(ui, area, area);
    let text = canvas.render(vec![], render);
    let start = text
        .iter()
        .find(|(s, _)| s == crate::i18n::t("Iniciar simulación"))
        .unwrap()
        .1
        .center();
    for (pos, pressed) in [(start, true), (Pos2::new(10., 10.), false)] {
        canvas.render(
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ui| app.lesson_hud(ui, area, area),
        );
    }
    assert!(app.prepared_lesson() && !app.guiding());
    canvas.click("Iniciar simulación", |ui| app.lesson_hud(ui, area, area));
    assert!(app.guiding());
    for _ in 0..15 {
        advance(&mut app);
    }
    canvas.click("Simular pérdida", |ui| app.lesson_hud(ui, area, area));
    assert!(!app.guiding());
    assert!(app.demo.as_ref().unwrap().reference_lost());
    canvas.click("Ver qué pasó", |ui| app.lesson_hud(ui, area, area));
    assert!(app.menu_open && app.reviewing_lesson());
    canvas.click("Volver al simulador", |ui| app.draw_lesson_review(ui));
    assert!(!app.menu_open && !app.guiding());
    assert!(app.demo.as_ref().unwrap().reference_lost());
}

#[test]
fn the_viewer_must_be_live_and_a_stale_frame_ends_the_lesson() {
    let (mut app, ctx, _) = demo_app("lesson-stale");
    app.prepare_lesson(&ctx, Task::Follow);
    advance(&mut app);
    app.last_frame_at = Some(Instant::now() - Duration::from_secs(2));
    key(&mut app, &ctx, Key::Enter);
    assert!(app.prepared_lesson() && !app.guiding());
    advance(&mut app);
    assert!(!app.guiding());
    key(&mut app, &ctx, Key::Enter);
    assert!(app.guiding());
    advance(&mut app);
    app.last_frame_at = Some(Instant::now() - Duration::from_secs(2));
    let now = app.demo.as_ref().unwrap().sim_at + Duration::from_millis(50);
    app.tick_demo_at(now);
    assert!(!app.guiding() && app.has_lesson());
    assert!(app.demo.as_ref().unwrap().virtual_pilot().is_none());
    advance(&mut app);
    assert!(!app.guiding());
    app.prepare_lesson(&ctx, Task::Follow);
    advance(&mut app);
    app.start_lesson();
    advance(&mut app);
    let at = app.demo.as_ref().unwrap().virtual_pilot().unwrap();
    app.stop_lesson(LessonEnd::Manual);
    advance(&mut app);
    assert_eq!(app.demo.as_ref().unwrap().virtual_pilot(), Some(at));
}

#[test]
fn overlay_accepts_only_recent_detections_at_the_displayed_resolution() {
    let at = Instant::now();
    let result = cometa_core::detect::DetectionResult {
        sampled_at: at,
        seq: 1,
        boxes: Vec::new(),
        confirmed: Default::default(),
        ts: 1.,
        ips: 1.,
        rgb: Arc::new(vec![10; 16 * 12 * 3]),
        w: 16,
        h: 12,
    };
    let fits = |size, now| CometaApp::detection_fits(&result, size, now);
    assert!(fits((16, 12), at + Duration::from_millis(500)));
    assert!(!fits((16, 12), at + Duration::from_millis(501)));
    assert!(!fits((12, 16), at));
    assert!(!fits((16, 12), at - Duration::from_millis(1)));
}

#[test]
fn observation_with_an_empty_installation_opens_live_models_without_starting_anything() {
    let (mut app, ctx) = isolated_app();
    app.library.catalog = Arc::new(cometa_core::detect::Catalog {
        models: vec![],
        warning: String::new(),
    });
    app.library.detail = Some("previous".to_string());
    app.snapshot.stage = Stage::Live;
    app.settings.detect = false;
    for width in [732., 998.] {
        key(&mut app, &ctx, Key::F10);
        let canvas = Canvas::new(width);
        let labels = canvas.render(vec![], |ui| app.lesson_menu(ui));
        assert!(labels
            .iter()
            .any(|(s, _)| s == crate::i18n::t("Falta un modelo")));
        canvas.click("Tienda de modelos", |ui| app.lesson_menu(ui));
        assert_eq!(app.menu_tab, Tab::Fauna);
        assert!(app.library.open && !app.library.examples_open && app.library.detail.is_none());
        assert_eq!(app.library.filter, crate::models::StoreFilter::Live);
        assert!(!app.settings.detect && app.demo.is_none() && app.controller.shared().is_none());
    }
}

/// Local event delivery only. The driver, OS event queue and display are not
/// timed here. Do not use CI machine speed as a physical safety threshold.
#[test]
fn repeated_space_takeovers_stop_the_exercise_in_the_input_frame() {
    let (mut app, ctx, dir) = demo_app("lesson-intervention");
    let mut elapsed = Vec::new();
    let mut missed = 0;
    for _ in 0..100 {
        for task in [Task::Follow, Task::Watch, Task::Search] {
            app.prepare_lesson(&ctx, task);
            advance(&mut app);
            app.start_lesson();
            assert!(app.guiding());
            advance(&mut app);
            assert!(app.guiding());
            let start = Instant::now();
            key(&mut app, &ctx, Key::Space);
            let delay = start.elapsed();
            if app.guiding() {
                missed += 1;
            } else {
                elapsed.push(delay.as_secs_f64() * 1000.);
            }
            advance(&mut app);
            assert!(!app.guiding() && app.has_lesson());
            assert!(app.controller.shared().is_none());
        }
    }
    assert_eq!(missed, 0);
    elapsed.sort_by(f64::total_cmp);
    let percentile = |pct: usize| elapsed[(elapsed.len() * pct).div_ceil(100) - 1];
    eprintln!(
        "simulated Space to stop: n={} p50={:.3} p95={:.3} p99={:.3} max={:.3} ms missed={missed}",
        elapsed.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100)
    );
    key(&mut app, &ctx, Key::F9);
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn resizing_a_replayed_area_changes_only_the_draft_until_confirmed() {
    for width in [732., 998.] {
        let (mut app, ctx, _) = demo_app(&format!("lesson-edit-{width}"));
        let canvas = Canvas::new(width);
        key(&mut app, &ctx, Key::F10);
        canvas.click("Buscar", |ui| app.lesson_menu(ui));
        canvas.click("Ajustar zona", |ui| app.lesson_menu(ui));
        canvas.click("−", |ui| app.lesson_menu(ui));
        canvas.click("Cancelar", |ui| app.lesson_menu(ui));
        assert_eq!(app.autopilot.search_area().dimensions(), (9, 20));
        canvas.click("Ajustar zona", |ui| app.lesson_menu(ui));
        canvas.click("−", |ui| app.lesson_menu(ui));
        canvas.click("Aplicar", |ui| app.lesson_menu(ui));
        assert_eq!(app.autopilot.search_area().dimensions(), (8, 20));
        assert!(!app.prepared_lesson() && !app.guiding());
        canvas.click("Preparar simulación", |ui| app.lesson_menu(ui));
        advance(&mut app);
        app.start_lesson();
        assert!(app.guiding());
        advance(&mut app);
        app.stop_lesson(LessonEnd::Manual);
        key(&mut app, &ctx, Key::F4);
        canvas.click("Ajustar zona", |ui| app.draw_lesson_review(ui));
        assert!(app.menu_tab == Tab::Autopilot && !app.reviewing_lesson());
        canvas.click("−", |ui| app.lesson_menu(ui));
        canvas.click("Aplicar", |ui| app.lesson_menu(ui));
        assert_eq!(app.autopilot.search_area().dimensions(), (7, 20));
        assert!(app.has_lesson() && !app.prepared_lesson() && !app.guiding());
        canvas.click("Repetición", |ui| app.lesson_menu(ui));
        let labels = canvas.render(vec![], |ui| app.draw_lesson_review(ui));
        assert!(labels.iter().any(|(s, _)| s.contains("8 × 20 m")));
        assert!(app.controller.shared().is_none());
    }
}
