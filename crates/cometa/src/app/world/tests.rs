use super::super::interaction::{demo_app, isolated_app, key};
use super::*;
use crate::bridge::Outbox;
use crate::keys::Key;

fn connected() -> CometaApp {
    let mut app = isolated_app();
    app.auto_connect = None;
    app.page.out = Some(Arc::new(Outbox::default()));
    app
}

fn say(app: &mut CometaApp, report: &str) {
    message(app, &[&[1u8][..], report.as_bytes()].concat());
}

const DRAWS: &str = r#"{"state":"on","w":1280,"h":720,"fps":60,"gpu":"test","ms":[16.7]}"#;

fn picture(age_ms: u32, shade: u8, bytes: usize) -> Vec<u8> {
    let mut out = vec![2, 0, 0, 0];
    out.extend(age_ms.to_le_bytes());
    out.resize(8 + bytes, shade);
    out
}

fn on_core(app: &CometaApp) -> bool {
    matches!(app.demo.as_ref().unwrap().fpv, Some(DemoFeed::Cpu(_)))
}

#[test]
fn the_first_demo_waits_for_the_page_but_not_for_ever() {
    let mut app = connected();
    key(&mut app, Key::F9);
    assert!(app.page_draws() && !app.scene_ready());
    say(&mut app, r#"{"state":"loading"}"#);
    app.tend_camera();
    assert!(app.page_draws());
    // A page that keeps loading does not keep the pilot waiting.
    app.renderer.waiting = Some(Instant::now() - PATIENCE);
    say(&mut app, r#"{"state":"loading"}"#);
    app.tend_camera();
    assert!(on_core(&app) && app.scene_ready());
    // And the good one comes back as soon as it can.
    say(&mut app, DRAWS);
    app.tend_camera();
    assert!(app.page_draws());
    // Letting go of the core's camera can take a while on a busy machine; the
    // page reports again in the meantime.
    say(&mut app, DRAWS);
    assert!(app.scene_ready());
}

#[test]
fn a_page_that_cannot_draw_hands_the_camera_to_the_core() {
    let mut app = connected();
    key(&mut app, Key::F9);
    say(&mut app, DRAWS);
    app.tend_camera();
    let pose = app.demo.as_ref().unwrap().pose.clone();
    say(&mut app, r#"{"state":"off","why":"context lost"}"#);
    app.tend_camera();
    assert!(on_core(&app), "the core paints now");
    assert!(Arc::ptr_eq(&pose, &app.demo.as_ref().unwrap().pose));
    // A page that has gone away is one that cannot draw either.
    say(&mut app, DRAWS);
    app.tend_camera();
    assert!(app.page_draws());
    app.page = Default::default();
    app.tend_camera();
    assert!(on_core(&app));
}

#[test]
fn changing_renderer_starts_the_benchmark_over() {
    let mut app = connected();
    key(&mut app, Key::F9);
    say(&mut app, DRAWS);
    assert_eq!(stage(&mut app)["rest"], 14.);
    app.bench = Some(DemoBench::new(30.));
    assert_eq!(stage(&mut app)["rest"], 0., "it measures the computer");
    let now = Instant::now();
    app.bench.as_mut().unwrap().frame(now);
    app.bench
        .as_mut()
        .unwrap()
        .page_frames(now + Duration::from_millis(16), &[16.]);
    say(&mut app, r#"{"state":"off"}"#);
    app.tend_camera();
    let report = app.bench.as_ref().unwrap();
    let json = report
        .report(String::new(), String::new(), [1, 1])
        .to_json();
    assert!(json.contains(r#""frames":0"#), "{json}");
}

#[test]
fn the_picture_is_live_only_while_the_page_says_it_draws() {
    let mut app = connected();
    key(&mut app, Key::F9);
    assert!(!app.video_live);
    say(&mut app, DRAWS);
    assert!(app.video_live && app.recent_frame());
    assert_eq!(app.shown, Some((1280, 720)));
    app.last_frame_at = Some(Instant::now() - CometaApp::FRAME_MAX_AGE);
    say(&mut app, r#"{"state":"off"}"#);
    assert!(!app.recent_frame(), "nothing is pretended");
}

#[test]
fn pictures_of_the_page_are_only_taken_whole_in_order_and_recent() {
    let mut app = connected();
    key(&mut app, Key::F9);
    say(&mut app, DRAWS);
    app.renderer.since = None;
    let whole = PICTURE_BYTES;
    let taken = |app: &CometaApp| app.last_rgb.as_ref().map(|f| f.rgb[0]);
    message(&mut app, &picture(0, 1, whole));
    assert_eq!(taken(&app), None, "nobody asked for pictures");
    app.settings.detect = true;
    message(&mut app, &picture(0, 2, whole - 4));
    message(&mut app, &picture(0, 2, whole + 4));
    message(&mut app, &picture(5_000, 3, whole));
    message(&mut app, &[2, 0, 0]);
    assert_eq!(taken(&app), None);
    message(&mut app, &picture(10, 4, whole));
    assert_eq!(taken(&app), Some(4));
    let arrives = |app: &mut CometaApp, now: Instant, age: u64, shade: u8| {
        app.page_picture(now, Duration::from_millis(age), &vec![shade; whole]);
    };
    let frame = app.last_rgb.as_ref().unwrap();
    assert_eq!((frame.width, frame.height), FPV_SIZE);
    // One drawn before the one already taken arrives late.
    let newest = app.renderer.newest.unwrap();
    arrives(&mut app, newest + TRANSIT, 1, 5);
    assert_eq!(taken(&app), Some(4));
    // One drawn before the flight started again shows another flight.
    app.restart_demo(false);
    app.last_rgb = None;
    let start = app.renderer.since.unwrap();
    arrives(&mut app, start + TRANSIT, 1, 6);
    assert_eq!(taken(&app), None);
    arrives(&mut app, start + TRANSIT, 0, 6);
    assert_eq!(taken(&app), Some(6));
    // The core camera takes over: the page's pictures no longer count.
    say(&mut app, r#"{"state":"off"}"#);
    app.tend_camera();
    app.last_rgb = None;
    arrives(&mut app, Instant::now() + TRANSIT * 2, 0, 7);
    assert_eq!(taken(&app), None);
}

#[test]
fn a_picture_keeps_its_rows_and_colours_without_the_alpha() {
    let mut rgba = vec![0u8; PICTURE_BYTES];
    rgba[..8].copy_from_slice(&[10, 20, 30, 255, 40, 50, 60, 128]);
    let frame = rgb(&rgba);
    assert_eq!(frame.rgb[..6], [10, 20, 30, 40, 50, 60]);
    assert_eq!(frame.rgb.len(), PICTURE_BYTES / 4 * 3);
}

#[test]
fn the_cpu_override_keeps_the_camera_in_the_core() {
    for renderer in [None, Some(""), Some(" gpu "), Some("Auto")] {
        assert!(allowed(renderer));
    }
    assert!(!allowed(Some(" Cpu ")));
}

/// The page projects with its own code what the core projects with `View`: these
/// are the core's answers, and `ui/test/world.test.ts` must find the same.
#[test]
fn the_page_and_the_core_put_the_same_point_on_the_same_pixel() {
    use cometa_core::demo_guide::Task;
    let (mut app, _dir) = demo_app("world-camera");
    app.prepare_lesson(Task::Watch);
    app.note_frame(FPV_SIZE.0, FPV_SIZE.1, Instant::now());
    app.sticks_hold = false;
    app.start_lesson();
    app.shown = Some(FPV_SIZE);
    let round = |v: f64| (v * 1e6).round() / 1e6;
    let mut cases = Vec::new();
    let mut see = |app: &mut CometaApp| {
        let pose = pose(app);
        let aim = app.lesson_aim().expect("the point is in front");
        let guide = app.demo.as_ref().unwrap().lesson.guide().unwrap();
        let [e, n] = guide.target();
        let ground = cometa_core::demo_world::World::bundled().ground_h(e, n);
        let pose = serde_json::to_string(&pose).unwrap();
        let mut pose: Value = serde_json::from_str(&pose).unwrap();
        for key in ["at", "f", "r", "u"] {
            for v in pose[key].as_array_mut().unwrap() {
                *v = json!(round(v.as_f64().unwrap()));
            }
        }
        cases.push(json!({
            "pose": {"at": pose["at"], "f": pose["f"], "r": pose["r"], "u": pose["u"], "tan": round(pose["tan"].as_f64().unwrap())},
            "point": [round(e), round(n), round(ground)],
            "x": aim["x"],
            "y": aim["y"],
        }));
    };
    see(&mut app);
    // The same from a banked, tilted whoop camera.
    let sim = &mut app.demo.as_mut().unwrap().sim;
    sim.set_profile(cometa_core::demo_sim::SimProfile::WhoopAcro);
    sim.set_whoop_cam_tilt(15.);
    sim.set_whoop_fov(120.);
    see(&mut app);
    let body = format!("{}\n", serde_json::to_string_pretty(&cases).unwrap());
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/test/camera.json");
    // Compared as values: the formatter of the page lays the file out its own way.
    let known = std::fs::read_to_string(path).unwrap_or_default();
    if serde_json::from_str::<Value>(&known).ok() != Some(Value::Array(cases)) {
        std::fs::write(path, body).unwrap();
        panic!("ui/test/camera.json was old and has been written again: run `pnpm test` in ui/");
    }
}
