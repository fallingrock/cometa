//! Exercise the keyboard gate and the local keyboard mailbox.
//! The session has no worker, radio, controller or transport.
use super::*;

fn manual() -> CometaApp {
    use cometa_core::{
        session::{Session, SessionConfig},
        sticks::NullSticks,
    };
    let mut app = isolated_app();
    let session = Session::new(SessionConfig::new(
        app.controller.log.clone(),
        Arc::new(NullSticks),
    ));
    let shared = session.shared();
    app.controller.shared = Some(shared.clone());
    app.controller.session = Some(Box::new(session));
    app.settings.input_source = cometa_core::settings::InputSource::Keyboard;
    app.snapshot = cometa_core::demo::demo_snapshot();
    app.snapshot.input_source = cometa_core::settings::InputSource::Keyboard;
    app.snapshot.pad_connected = false;
    app.set_dry(false);
    *lock(&shared.snapshot) = app.snapshot.clone();
    app
}

/// One turn with these changes, in order. `typing`: a field took the keyboard
/// or gave it back during the turn.
fn frame(app: &mut CometaApp, events: &[(Key, bool)], typing: Option<bool>) -> f64 {
    for &(key, down) in events {
        if down {
            app.keys.press(key);
        } else {
            app.keys.release(key);
        }
    }
    app.handle_keys();
    if let Some(typing) = typing {
        app.page.typing = typing;
    }
    app.write_keyboard();
    app.controller.shared().unwrap().keyboard.read()[2]
}

#[test]
fn held_direction_never_restarts_on_return() {
    for case in [0, 1, 2, 4, 5] {
        let mut app = manual();
        frame(&mut app, &[], None);
        assert_eq!(frame(&mut app, &[(Key::ArrowRight, true)], None), 1.);
        match case {
            0 => app.menu_open = true,
            1 => app.keys.focused = false,
            2 => app.map_studio.open = true,
            4 => app.snapshot.authority = None,
            _ => {
                frame(&mut app, &[], Some(true));
            }
        }
        assert_eq!(frame(&mut app, &[], None), 0., "during {case}");
        app.menu_open = false;
        app.map_studio.open = false;
        app.keys.focused = true;
        app.snapshot.pad_connected = false;
        app.snapshot.authority = cometa_core::demo::demo_snapshot().authority;
        app.page.typing = false;
        assert_eq!(frame(&mut app, &[], None), 0., "after {case}");
        assert_eq!(frame(&mut app, &[(Key::ArrowRight, false)], None), 0.);
        assert_eq!(frame(&mut app, &[(Key::ArrowRight, true)], None), 1.);
    }
}

#[test]
fn tab_is_one_action_and_does_not_steal_the_next_flight_key() {
    let mut app = manual();
    frame(&mut app, &[], None);
    let shared = app.controller.shared().unwrap();
    let sport = || lock(&shared.controls).sport_mode;
    let before = sport();
    frame(&mut app, &[(Key::Tab, true)], None);
    assert_ne!(before, sport());
    frame(&mut app, &[(Key::Tab, true)], None);
    assert_ne!(before, sport(), "auto-repeat toggled SPORT");
    assert_eq!(
        frame(
            &mut app,
            &[(Key::Tab, false), (Key::ArrowRight, true)],
            None
        ),
        1.
    );
    app.map_studio.open = true;
    frame(&mut app, &[(Key::Tab, true)], None);
    assert_ne!(before, sport(), "Tab changed SPORT on the map");
    assert!(lock(&shared.controls).ui_modal);
    app.open_confirm("Exit", "", "", true, ConfirmAction::ExitInFlight);
    assert_eq!(frame(&mut app, &[(Key::Escape, true)], None), 0.);
    assert!(app.confirm.is_none());
    assert!(app.map_studio.open, "the question closed the map under it");
}

#[test]
fn home_asks_before_the_drone_comes_back_and_only_from_the_cockpit() {
    let mut app = manual();
    frame(&mut app, &[], None);
    for page in [true, false] {
        app.menu_open = page;
        app.map_studio.open = !page;
        frame(&mut app, &[(Key::Home, true)], None);
        frame(&mut app, &[(Key::Home, false)], None);
        assert!(app.confirm.is_none());
    }
    app.map_studio.open = false;
    frame(&mut app, &[(Key::Home, true)], None);
    let asked = app.confirm.as_ref().map(|ask| &ask.action);
    assert!(matches!(asked, Some(ConfirmAction::GoHome)));
}

#[test]
fn the_keys_of_the_menu_work_over_the_map_too() {
    for (key, page) in [
        (Key::F1, Some("connect")),
        (Key::F2, Some("vision")),
        (Key::F4, Some("flights")),
        (Key::F7, Some("settings")),
        (Key::F10, Some("autopilot")),
        (Key::M, None),
        (Key::F8, None),
    ] {
        let mut app = manual();
        app.video_live = true;
        app.map_studio.open = true;
        frame(&mut app, &[(key, true)], None);
        assert_eq!(app.page_shown(), page, "{key:?}");
    }
}

#[test]
fn quitting_with_an_unsaved_plan_asks_first() {
    let mut app = isolated_app();
    app.map_studio.add_point(40., -3.).unwrap();
    app.map_studio.open = true;
    assert!(app.update_action_blocker().is_some());
    app.request_exit();
    assert!(!app.leaving && app.map_studio.open);
    let ask = app.confirm.take().unwrap();
    assert!(ask.text.contains(&app.map_studio.active_plan.name));
    app.run_confirm(ask.action);
    assert!(app.leaving);
    // In flight there is one question, and it says both things.
    let mut app = manual();
    app.map_studio.add_point(40., -3.).unwrap();
    app.request_exit();
    let ask = app.confirm.take().unwrap();
    assert!(matches!(ask.action, ConfirmAction::ExitInFlight) && ask.text.lines().count() == 2);
}

#[test]
fn held_force_key_cannot_outlive_focus_release_or_a_dialog() {
    for case in 0..4 {
        let mut app = manual();
        frame(&mut app, &[], None);
        frame(&mut app, &[(Key::F, true)], None);
        assert!(app.f_hold.is_some());
        app.f_hold = Some(Instant::now() - Duration::from_secs(2));
        match case {
            0 => app.keys.focused = false,
            1 => app.open_confirm("Exit", "", "", true, ConfirmAction::ExitInFlight),
            2 => {
                frame(&mut app, &[(Key::F, false)], None);
            }
            _ => {
                app.snapshot.back_hold = 1.;
                frame(&mut app, &[(Key::F, false)], None);
            }
        }
        frame(&mut app, &[], None);
        app.tick_force_hold();
        assert!(app.f_hold.is_none() && !app.f_fired);
        app.keys.focused = true;
        app.confirm = None;
        frame(&mut app, &[], None);
        assert!(app.f_hold.is_none());
        assert!(lock(&app.controller.shared().unwrap().controls)
            .pending
            .is_empty());
    }
}

#[test]
fn an_interrupted_press_of_the_landing_button_does_not_count_later() {
    let mut app = manual();
    let counts = |app: &mut CometaApp, held: bool| {
        app.page.force = held;
        app.hold_force_button();
        app.force_btn_hold.is_some()
    };
    assert!(counts(&mut app, true));
    // The menu covers the button, and the page may never say that it was let go.
    app.menu_open = true;
    assert!(!counts(&mut app, true));
    app.menu_open = false;
    assert!(!counts(&mut app, true));
    assert!(!counts(&mut app, false));
    assert!(counts(&mut app, true));
}

#[test]
fn a_dead_page_does_not_take_the_gamepad_with_it() {
    let mut app = manual();
    let blocked = |app: &CometaApp| {
        app.sync_modal();
        lock(&app.controller.shared().unwrap().controls).ui_modal
    };
    assert!(!blocked(&app));
    app.keys.focused = false;
    assert!(blocked(&app), "another window is in front");
    app.keys.front = true;
    assert!(!blocked(&app));
    app.keys.focused = true;
    app.menu_open = true;
    assert!(blocked(&app));
}

#[test]
fn opposing_keys_are_not_equivalent_to_releasing_the_controls() {
    let mut app = manual();
    let osd = app.snapshot.osd.as_mut().unwrap();
    osd.motor_on = false;
    osd.in_air = false;
    app.snapshot.batt.as_mut().unwrap().soc = 75;
    frame(&mut app, &[], None);
    frame(
        &mut app,
        &[(Key::W, true), (Key::S, true), (Key::T, true)],
        None,
    );
    assert_eq!(app.key_axes, [0.; 5]);
    assert!(app.controls.held);
    assert!(!matches!(
        app.confirm.as_ref().map(|c| &c.action),
        Some(ConfirmAction::Takeoff {
            keyboard_verified: true,
            ..
        })
    ));
    assert!(lock(&app.controller.shared().unwrap().controls)
        .pending
        .is_empty());
}

#[test]
fn trace_is_bounded_redacted_and_distinguishes_video_from_a_send() {
    use cometa_core::session::{ControlTx, StickSend};
    let mut app = manual();
    app.snapshot.serial_hex = "PRIVATE_SERIAL".into();
    app.psk = "PRIVATE_KEY".into();
    app.snapshot.status_text = "sensitive text".into();
    app.last_frame_at = Some(Instant::now());
    app.snapshot.control_tx = Some(ControlTx {
        attempts: 7,
        sent: 6,
        dropped: 1,
        last: StickSend::WindowFull,
        ..Default::default()
    });
    frame(&mut app, &[], None);
    frame(&mut app, &[], None);
    assert_eq!(app.control_warning().unwrap().0, "Cola de envío llena");
    app.alerts.test(Instant::now(), false, 0.);
    let text = app.diagnostics_text();
    assert_eq!(
        text.lines().filter(|l| l.starts_with("control +")).count(),
        1
    );
    for expected in [
        "audio +",
        "local=WindowFull",
        "attempts=7 sent=6 dropped=1",
        "execution=unknown",
        "frame_ms=",
        "osd_ms=",
        "transport_progress_ms=-",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
    for secret in ["PRIVATE", "sensitive", "ArrowRight"] {
        assert!(!text.contains(secret));
    }
    app.snapshot.control_tx.as_mut().unwrap().last = StickSend::Sent;
    app.snapshot.authority = None;
    assert_eq!(app.control_warning().unwrap().0, "Control sin confirmar");
    for i in 0..150 {
        app.keys.focused = i % 2 == 0;
        app.write_keyboard();
    }
    assert_eq!(app.controls.diagnostics(app.started).len(), 128);
    app.clear_log();
    assert!(
        app.controls.diagnostics(app.started).is_empty() && app.alerts.history().next().is_none()
    );
}

#[test]
fn footer_and_visor_never_display_old_axes_as_a_fresh_send() {
    use cometa_core::session::{ControlTx, StickSend, KEYBOARD_STALE};
    let mut app = manual();
    frame(&mut app, &[], None);
    app.snapshot.last_sticks[0] += 330;
    let now = Instant::now();
    for (last, sent_at, expected) in [
        (
            StickSend::WindowFull,
            Some(now),
            Some("Cola de envío llena"),
        ),
        (StickSend::IoError, Some(now), Some("Error de envío")),
        (
            StickSend::Sent,
            Some(now - KEYBOARD_STALE - Duration::from_millis(1)),
            Some("Control sin confirmar"),
        ),
        (StickSend::Idle, None, None),
        (StickSend::Sent, Some(now), None),
    ] {
        app.snapshot.control_tx = Some(ControlTx {
            last,
            sent_at,
            ..Default::default()
        });
        let axes = format::sticks_view(&app.snapshot, None, [1.; 5], false);
        assert_eq!(
            axes[2],
            if last == StickSend::Sent && expected.is_none() {
                0.5
            } else {
                0.
            }
        );
        if last != StickSend::Idle {
            assert_eq!(app.control_warning().map(|(why, _)| why), expected);
        }
    }
}

#[test]
fn closing_one_layer_cannot_unlock_another_shortcut_in_the_same_frame() {
    for (layer, exit, other) in [
        ("dialog", Key::Escape, Key::L),
        ("dialog", Key::Escape, Key::F),
        ("menu", Key::M, Key::Tab),
        ("menu", Key::Escape, Key::T),
        ("map", Key::Escape, Key::Tab),
    ] {
        for reversed in [false, true] {
            let mut app = manual();
            frame(&mut app, &[], None);
            match layer {
                "menu" => app.menu_open = true,
                "dialog" => app.open_confirm("Close", "", "", true, ConfirmAction::ExitInFlight),
                _ => app.map_studio.open = true,
            }
            let shared = app.controller.shared().unwrap();
            let sport = lock(&shared.controls).sport_mode;
            let mut keys = [(exit, true), (other, true)];
            if reversed {
                keys.reverse();
            }
            frame(&mut app, &keys, None);
            assert!(
                app.confirm.is_none() && !app.menu_open && !app.map_studio.open,
                "reopened via {keys:?}"
            );
            assert!(app.f_hold.is_none(), "started a hold via {keys:?}");
            let state = lock(&shared.controls);
            assert!(state.pending.is_empty(), "queued an action via {keys:?}");
            assert_eq!(sport, state.sport_mode, "changed mode via {keys:?}");
        }
    }
}
