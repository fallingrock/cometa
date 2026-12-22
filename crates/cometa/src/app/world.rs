//! The simulated world: who draws it, what the page needs to do so, and the
//! pictures it hands back.
//!
//! The page draws El Encinar with the graphics card and says so while it does.
//! Without that word the core paints it itself, as it always could.

use super::*;
use crate::bridge::{slice, Answer, Args, Zone};
use cometa_core::demo_sim::View;
use serde_json::{json, Value};

mod scene;

pub(crate) const ZONE: Zone = Zone {
    open: |app| app.host.lend("scene", scene::lend),
    slices: &[slice("scene", 100, stage), slice("pose", 0, pose)],
    command,
    #[cfg(test)]
    scenes,
};

/// How long the core waits for a page that has not drawn yet.
const PATIENCE: Duration = Duration::from_secs(4);
/// A page that draws says so four times a second.
const SILENT: Duration = Duration::from_millis(1500);
/// From drawing to arrival, at least: reading the pixels back, the link and a turn.
const TRANSIT: Duration = Duration::from_millis(40);
const PICTURE_BYTES: usize = (FPV_SIZE.0 * FPV_SIZE.1 * 4) as usize;

/// What the core knows about the page as a renderer.
#[derive(Default)]
pub(crate) struct Renderer {
    /// Whether it can draw; `None` until it says.
    able: Option<bool>,
    drew: Option<Instant>,
    waiting: Option<Instant>,
    /// Pictures from before this belong to another flight.
    since: Option<Instant>,
    /// When the newest picture accepted from the page was drawn.
    newest: Option<Instant>,
    /// Its graphics card and the size it draws at, for the benchmark.
    card: String,
    size: [u32; 2],
}

impl Renderer {
    fn willing(&self, now: Instant) -> bool {
        let quiet_since =
            |at: Option<Instant>, limit| at.map(|at| now.saturating_duration_since(at) < limit);
        match self.able {
            Some(true) => quiet_since(self.drew, SILENT) == Some(true),
            Some(false) => false,
            None => quiet_since(self.waiting, PATIENCE) != Some(false),
        }
    }

    /// Another flight starts here: nothing drawn before it counts.
    pub(super) fn cut(&mut self) {
        self.since = Some(Instant::now());
    }
}

/// `COMETA_RENDERER=cpu` keeps the camera in the core.
fn allowed(renderer: Option<&str>) -> bool {
    !renderer.is_some_and(|s| s.trim().eq_ignore_ascii_case("cpu"))
}

pub(super) fn renders_in_page() -> bool {
    allowed(std::env::var("COMETA_RENDERER").ok().as_deref())
}

/// 75 % on Windows (Legion Go: a small screen and a shared graphics card).
pub(super) fn default_quality_scale() -> f32 {
    std::env::var("COMETA_GPU_SCALE")
        .ok()
        .and_then(|raw| raw.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .map_or(if cfg!(windows) { 0.75 } else { 1.0 }, |v| {
            v.clamp(0.4, 1.0)
        })
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Report {
    /// «on», «loading» or «off».
    state: String,
    w: u32,
    h: u32,
    fps: f32,
    gpu: String,
    /// Milliseconds between the frames drawn since the last report.
    ms: Vec<f64>,
    why: String,
}

/// What arrives in binary from the page: a report of its renderer (1, then JSON)
/// or a picture (2, three bytes of padding, its age in milliseconds and RGBA).
pub(crate) fn message(app: &mut CometaApp, bytes: &[u8]) {
    match bytes {
        [1, json @ ..] => {
            if let Ok(report) = serde_json::from_slice(json) {
                app.page_report(report);
            }
        }
        [2, _, _, _, a, b, c, d, rgba @ ..] => {
            let age = u32::from_le_bytes([*a, *b, *c, *d]);
            app.page_picture(Instant::now(), Duration::from_millis(age.into()), rgba);
        }
        _ => {}
    }
}

fn rgb(rgba: &[u8]) -> RgbFrame {
    RgbFrame {
        rgb: rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect(),
        width: FPV_SIZE.0,
        height: FPV_SIZE.1,
    }
}

impl CometaApp {
    /// Whether the page should be the simulator's camera right now.
    pub(super) fn page_wanted(&self) -> bool {
        renders_in_page() && self.page.out.is_some() && self.renderer.willing(Instant::now())
    }

    /// The simulator's camera is the page.
    pub(super) fn page_draws(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| matches!(d.fpv, Some(DemoFeed::Page)))
    }

    pub(super) fn scene_ready(&self) -> bool {
        !self.page_draws()
            || (self.renderer.able == Some(true) && self.renderer.willing(Instant::now()))
    }

    /// Someone needs the pixels on this side.
    pub fn need_gpu_readback(&self) -> bool {
        self.recorder.active() || self.settings.detect || self.stream.emit_phase().is_some()
    }

    /// Once a turn: hands the camera to whoever can paint.
    pub(super) fn tend_camera(&mut self) {
        let now = Instant::now();
        if self.page.out.is_none() {
            // A page that comes back starts over.
            self.renderer.able = None;
            self.renderer.waiting = None;
        }
        let Some(demo) = &self.demo else { return };
        let Some(feed) = &demo.fpv else { return };
        let page = matches!(feed, DemoFeed::Page);
        if self.page.out.is_some() && self.renderer.able.is_none() {
            self.renderer.waiting.get_or_insert(now);
        }
        if page != self.page_wanted() {
            self.hand_camera(!page);
        } else if page && !self.need_gpu_readback() && self.last_rgb.is_some() {
            // Nobody gets an old picture as if it were this moment's.
            self.last_rgb = None;
            *lock(&self.detect_frame) = None;
        }
    }

    fn hand_camera(&mut self, page: bool) {
        let Some(demo) = &mut self.demo else { return };
        demo.fpv = Some(demo.camera(page));
        *lock(&demo.worker.frame_slot) = None;
        self.renderer.cut();
        self.controller.log.info(&format!(
            "[demo] renderer={}",
            if page { "page" } else { "core" }
        ));
        // A pilot keeps their position. A benchmark must start the script and
        // the simulator together, without mixing the two renderers.
        if let Some(bench) = &mut self.bench {
            bench.restart();
            self.restart_demo(false);
        }
    }

    fn page_report(&mut self, report: Report) {
        let now = Instant::now();
        match report.state.as_str() {
            "on" if (1..=8192).contains(&report.w) && (1..=8192).contains(&report.h) => {
                self.renderer.able = Some(true);
                self.renderer.drew = Some(now);
                self.renderer.waiting = None;
                self.renderer.card = report.gpu.chars().take(120).collect();
                self.renderer.size = [report.w, report.h];
                if !self.page_draws() {
                    return;
                }
                self.note_frame(report.w, report.h, now);
                self.shown = Some((report.w, report.h));
                if report.fps.is_finite() {
                    self.fps = report.fps.clamp(0., 1000.);
                }
                self.bench_page(now, &report.ms);
            }
            "loading" => {
                self.renderer.able = None;
                self.renderer.waiting.get_or_insert(now);
            }
            "off" => {
                if self.renderer.able != Some(false) {
                    let why: String = report.why.chars().take(200).collect();
                    self.controller
                        .log
                        .info(&format!("[demo] page renderer off: {why:?}"));
                }
                self.renderer.able = Some(false);
            }
            _ => {}
        }
    }

    fn bench_page(&mut self, now: Instant, ms: &[f64]) {
        let report = self.bench.as_mut().and_then(|bench| {
            bench.page_frames(now, &ms[..ms.len().min(600)]).then(|| {
                let card = self.renderer.card.clone();
                bench.report(card, "webgl2".into(), self.renderer.size)
            })
        });
        if let (Some(report), Some(ctx)) = (report, self.pending_ctx.clone()) {
            self.finish_bench(&ctx, report);
        }
    }

    /// A picture drawn by the page, for recording, detection or streaming. It
    /// counts as taken when it was drawn, never later.
    fn page_picture(&mut self, now: Instant, age: Duration, rgba: &[u8]) {
        let fits = rgba.len() == PICTURE_BYTES && age < Duration::from_secs(1);
        if !(fits && self.page_draws() && self.need_gpu_readback()) {
            return;
        }
        let Some(at) = now.checked_sub(age + TRANSIT) else {
            return;
        };
        let renderer = &mut self.renderer;
        if renderer.since.is_some_and(|since| at < since)
            || renderer.newest.is_some_and(|newest| at <= newest)
        {
            return;
        }
        renderer.newest = Some(at);
        self.publish_rgb(rgb(rgba), at);
    }
}

/// The simulator's camera is what is on screen.
fn simulator(app: &CometaApp) -> Option<&DemoState> {
    app.demo.as_ref().filter(|demo| demo.video.is_none())
}

fn stage(app: &mut CometaApp) -> Value {
    if simulator(app).is_none() || !renders_in_page() {
        return Value::Null;
    }
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "quality": app.gpu_quality_scale,
        "readback": app.page_draws() && app.need_gpu_readback(),
        "fast": app.settings.fast_render,
    })
}

/// The camera and whatever moves, as the simulator has them now.
fn pose(app: &mut CometaApp) -> Value {
    let Some(demo) = simulator(app) else {
        return Value::Null;
    };
    let pose = demo.sim.pose();
    let view = View::new(&pose);
    let walker = demo
        .lesson
        .guide()
        .and_then(|guide| walker::hiker(guide, [pose.e, pose.n]));
    json!({
        "at": view.pos,
        "f": view.f,
        "r": view.r,
        "u": view.u,
        "tan": pose.hfov_tan(),
        "drone": [pose.e, pose.n, pose.up],
        "walker": walker,
    })
}

fn command(_app: &mut CometaApp, _ctx: &egui::Context, _name: &str, _args: &Args) -> Answer {
    Ok(None)
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    use super::interaction::{demo_app, isolated_app};
    let flying = demo_app("world-scene").0;
    let (mut followed, ctx, _) = demo_app("world-walker");
    followed.prepare_lesson(&ctx, cometa_core::demo_guide::Task::Follow);
    followed.demo.as_mut().unwrap().sim_at = Instant::now();
    followed.note_frame(FPV_SIZE.0, FPV_SIZE.1, Instant::now());
    followed.sticks_hold = false;
    followed.start_lesson();
    assert!(followed.guiding(), "the hiker is walking");
    vec![isolated_app().0, flying, followed]
}

#[cfg(test)]
mod tests;
