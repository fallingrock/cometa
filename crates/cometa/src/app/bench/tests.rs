use super::super::interaction::isolated_app;
use super::*;
use cometa_core::bench::{
    blackbox::parse_bbl_headers, mock::Scenario, mock_state, BlackboxDownload,
};

fn plugged(scenario: Scenario) -> (CometaApp, egui::Context) {
    let (mut app, ctx) = isolated_app();
    app.connect_brand = "betaflight".into();
    app.banco.pretend = Some(mock_state(scenario));
    (app, ctx)
}

fn ask(app: &mut CometaApp, ctx: &egui::Context, name: &str, args: Value) {
    command(app, ctx, name, &Args::of(args)).unwrap().unwrap();
}

fn board(app: &mut CometaApp) -> &mut BenchState {
    app.banco.pretend.as_mut().unwrap()
}

/// The transmitter linked, its sticks where `throttle` says.
fn radio(app: &mut CometaApp, on: bool, throttle: u16) {
    let r = &mut board(app).reading;
    let status = r.status.as_mut().unwrap();
    status.arming_flags = if on { 0 } else { 1 << 2 };
    r.rc = Some(vec![1500, 1500, 1500, throttle]);
}

fn pad(rx: f64) -> cometa_core::sticks::GamepadReading {
    cometa_core::sticks::GamepadReading {
        lx: 0.,
        ly: 0.,
        rx,
        ry: 0.,
        lt: 0.,
        rt: 0.,
        buttons: 0,
        packet: 0,
        slot: None,
    }
}

pub(super) fn scenes() -> Vec<CometaApp> {
    let (mut idle, _) = isolated_app();
    idle.connect_brand = "betaflight".into();

    let (mut busy, ctx) = plugged(Scenario::cli_open());
    let state = board(&mut busy);
    let level = state.reading.attitude.unwrap_or_default();
    state.reading.axis_test.start(level);
    state.reading.power_age_s = 6.;
    state.blackbox = BlackboxState::Downloading {
        done: 4096,
        total: 400_000,
    };
    state.checks = bench::checks::run(&state.reading, &METEOR75_PRO);
    ask(&mut busy, &ctx, "bench.failsafe", json!({"do": "start"}));
    busy.pad_reading = Some(pad(0.));

    let (mut armed, _) = plugged(Scenario::armed());
    board(&mut armed).blackbox = BlackboxState::Failed("La flash está vacía (0 B).".into());
    armed.banco.failsafe.step = FailsafeStep::Failed;
    armed.banco.failsafe.detail = "Sin lectura del gas para confirmar el failsafe.".into();

    let (mut waiting, _) = plugged(Scenario::usb_only());
    let state = board(&mut waiting);
    state.phase = Phase::Waiting;
    state.reading = Reading::default();
    state.checks.clear();

    let (mut done, _) = plugged(Scenario::with_battery());
    let state = board(&mut done);
    state.reading.axis_test.phase = AxisTestPhase::Finished;
    state.reading.axis_test.outcomes = [
        AxisStepOutcome::Pass,
        AxisStepOutcome::Pass,
        AxisStepOutcome::Inverted,
        AxisStepOutcome::Crossed,
        AxisStepOutcome::NoResponse,
        AxisStepOutcome::Pass,
    ];
    state.checks = bench::checks::run(&state.reading, &METEOR75_PRO);
    state.blackbox = BlackboxState::Done(BlackboxDownload {
        path: "blackbox.bbl".into(),
        bytes: 400_000,
        sha256: "3f2a".repeat(16),
        verified: true,
        logs: parse_bbl_headers(&Scenario::demo().flash_data),
    });
    done.banco.failsafe.step = FailsafeStep::Passed;

    vec![idle, busy, armed, waiting, done]
}

#[test]
fn opening_the_bench_starts_no_flight_engine_and_a_flight_closes_it() {
    let (mut app, ctx) = plugged(Scenario::usb_only());
    ask(&mut app, &ctx, "bench.axes", json!({"do": "start"}));
    (crate::app::connect::ZONE.command)(&mut app, &ctx, "connect.go", &Args::of(json!({})))
        .unwrap();
    assert!(app.controller.last_connect_kind.is_none() && app.demo.is_none());
    app.snapshot.stage = Stage::Live;
    app.snapshot.method = "crsf".into();
    tick(&mut app);
    assert!(!app.banco.active(), "a flight session closes the bench");
}

#[test]
fn a_pulled_cable_never_passes_the_failsafe_check() {
    let (mut app, ctx) = plugged(Scenario::with_battery());
    radio(&mut app, true, 900);
    ask(&mut app, &ctx, "bench.failsafe", json!({"do": "start"}));
    tick(&mut app);
    assert_eq!(app.banco.failsafe.step, FailsafeStep::TurnOffTx);
    // The cable comes out: the reading empties, as a lost transmitter would.
    let state = board(&mut app);
    state.phase = Phase::Waiting;
    state.reading = Reading::default();
    tick(&mut app);
    assert_eq!(app.banco.failsafe.step, FailsafeStep::Failed);
    let page = bench(&mut app);
    assert_eq!(page["failsafe"]["steps"][1]["state"], "failed");
}

#[test]
fn the_failsafe_check_advances_off_screen_and_dies_with_the_board() {
    let (mut app, ctx) = plugged(Scenario::with_battery());
    radio(&mut app, true, 1500);
    tick(&mut app);
    ask(&mut app, &ctx, "bench.failsafe", json!({"do": "start"}));
    tick(&mut app);
    for (on, throttle) in [(false, 885), (false, 885), (true, 900)] {
        radio(&mut app, on, throttle);
        tick(&mut app);
    }
    assert_eq!(app.banco.failsafe.step, FailsafeStep::Passed);
    board(&mut app).reading.uid_hash = Some("another".into());
    tick(&mut app);
    assert_eq!(app.banco.failsafe.step, FailsafeStep::Idle);

    ask(&mut app, &ctx, "bench.failsafe", json!({"do": "start"}));
    (crate::app::connect::ZONE.command)(&mut app, &ctx, "connect.stop", &Args::of(json!({})))
        .unwrap();
    tick(&mut app);
    assert!(!app.banco.active());
    assert_eq!(app.banco.failsafe.step, FailsafeStep::Idle);
}

#[test]
fn recorded_flights_are_only_read_from_a_disarmed_board() {
    let (mut app, ctx) = plugged(Scenario::armed());
    let page = bench(&mut app);
    assert_eq!(page["blackbox"]["start"]["can"], false);
    assert!(page["blackbox"]["start"]["why"]
        .as_str()
        .unwrap()
        .contains("armado"));
    ask(&mut app, &ctx, "bench.blackbox", json!({"do": "download"}));
    assert!(app.toasts.iter().any(|t| t.text.contains("armado")));

    board(&mut app).reading.v2 = Some(false);
    assert_eq!(bench(&mut app)["blackbox"]["start"]["can"], false);
    let (mut app, _) = plugged(Scenario::usb_only());
    assert_eq!(bench(&mut app)["blackbox"]["start"]["can"], true);
}

#[test]
fn the_page_says_what_to_look_at_first() {
    let (mut app, _) = plugged(Scenario::cli_open());
    let page = bench(&mut app);
    assert_eq!(page["review"][0]["tone"], "warn");
    let all = ["review", "good", "skipped"]
        .map(|list| page[list].as_array().unwrap().len())
        .iter()
        .sum::<usize>();
    assert_eq!(all, 22);
    let flags = page["review"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "B08")
        .unwrap();
    assert!(flags["flags"].as_array().unwrap().len() >= 2);
    assert_eq!(page["rc"]["channels"].as_array().unwrap().len(), 12);
    assert_eq!(page["rc"]["channels"][3]["name"], "Gas");
    assert!(page["rc"]["channels"][4]["does"].as_str().unwrap() == "ARM");
}

#[test]
fn the_dry_run_shows_the_radio_response_and_nothing_while_flying() {
    let (mut app, _) = isolated_app();
    assert!(sticks(&mut app)["pad"].is_null());
    app.pad_reading = Some(pad(0.5));
    let axes = sticks(&mut app)["pad"]["axes"].clone();
    assert!(axes[0]["plain"].as_f64().unwrap() > 0.);
    assert_ne!(axes[0]["plain"], axes[0]["angle"]);

    app.snapshot.stage = Stage::Live;
    app.snapshot.method = "crsf".into();
    app.snapshot.dry = false;
    assert!(app.is_elrs());
    assert!(sticks(&mut app).is_null());
}
