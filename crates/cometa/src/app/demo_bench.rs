//! A scripted run uses one clock for both the controls and the simulator.
//! Only the benchmark subdivides time. Interactive flight keeps its own timing.
use super::{Duration, Instant, Note, Sim, SimConfig};
use crate::gpu_world::BenchReport;

pub(super) struct DemoBench {
    target: Duration,
    elapsed: Duration,
    pending: Duration,
    dropped: Duration,
    last_tick: Option<Instant>,
    last_frame: Option<Instant>,
    paused: bool,
    finished: bool,
    render_ms: Vec<f64>,
    intervals_ms: Vec<f64>,
}

impl DemoBench {
    pub(super) fn new(seconds: f64) -> Self {
        Self {
            target: Duration::from_secs_f64(seconds),
            elapsed: Duration::ZERO,
            pending: Duration::ZERO,
            dropped: Duration::ZERO,
            last_tick: None,
            last_frame: None,
            paused: false,
            finished: false,
            render_ms: Vec::new(),
            intervals_ms: Vec::new(),
        }
    }

    pub(super) fn restart(&mut self) {
        *self = Self::new(self.target.as_secs_f64());
    }

    pub(super) fn advance(
        &mut self,
        now: Instant,
        paused: bool,
        sim: &mut Sim,
        cfg: &SimConfig,
    ) -> Vec<Note> {
        const STEP: Duration = Duration::from_millis(10);
        const LIMIT: Duration = Duration::from_millis(250);
        let mut notes = Vec::new();
        self.paused = paused;
        if paused {
            self.last_tick = None;
            self.last_frame = None;
        }
        let Some(previous) = self.last_tick else {
            // Wait for the first complete frame, also after loading or a pause.
            return notes;
        };
        if self.elapsed == self.target {
            return notes;
        }
        self.last_tick = Some(now);
        let dt = now.saturating_duration_since(previous);
        // Keep slow windows in sync without fast-forwarding through a suspension.
        self.dropped += dt.saturating_sub(LIMIT);
        self.pending += dt.min(LIMIT);
        while self.elapsed < self.target {
            let step = STEP.min(self.target - self.elapsed);
            if self.pending < step {
                break;
            }
            let input = cometa_core::demo_sim::bench_input(self.elapsed.as_secs_f64());
            notes.extend(sim.step(step.as_secs_f64(), &input, cfg));
            self.elapsed += step;
            self.pending -= step;
        }
        notes
    }

    /// Time complete images delivered to the UI, not monitor presentation.
    /// GPU work is timed independently. The CPU camera runs on another thread.
    pub(super) fn frame(&mut self, now: Instant, render_ms: Option<f64>) -> bool {
        if self.paused || self.finished {
            return false;
        }
        let Some(previous) = self.last_frame.replace(now) else {
            self.last_tick = Some(now);
            return false;
        };
        self.intervals_ms
            .push(now.saturating_duration_since(previous).as_secs_f64() * 1000.);
        if let Some(ms) = render_ms {
            self.render_ms.push(ms);
        }
        self.finished = self.elapsed == self.target;
        self.finished
    }

    pub(super) fn report(
        &self,
        gpu: String,
        renderer: String,
        resolution: [u32; 2],
    ) -> BenchReport {
        BenchReport::from_samples(
            gpu,
            renderer,
            resolution,
            (!self.render_ms.is_empty()).then_some(self.render_ms.as_slice()),
            &self.intervals_ms,
            self.elapsed.as_secs_f64(),
            self.dropped.as_secs_f64(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::DemoState;
    use cometa_core::{demo::demo_snapshot, demo_world::World, settings::Settings};

    #[test]
    fn bench_skips_warmup_and_pause_bounds_stalls_and_ends_on_a_partial_step() {
        let cfg = DemoState::sim_config(&Settings::default());
        let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
        sim.hover_at_home();
        let mut b = DemoBench::new(1.005);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        b.advance(at(500), false, &mut sim, &cfg);
        b.frame(at(501), None);
        b.advance(at(601), false, &mut sim, &cfg);
        b.frame(at(601), None);
        b.advance(at(701), true, &mut sim, &cfg);
        b.frame(at(701), None);
        b.advance(at(9000), false, &mut sim, &cfg);
        b.frame(at(9000), None);
        assert_eq!(b.elapsed, Duration::from_millis(100));
        b.advance(at(13000), false, &mut sim, &cfg);
        b.frame(at(13000), None);
        assert_eq!(b.elapsed, Duration::from_millis(350));
        for ms in [13200, 13400, 13600, 13654] {
            b.advance(at(ms), false, &mut sim, &cfg);
            assert!(!b.frame(at(ms), None));
        }
        assert_eq!(b.elapsed, Duration::from_secs(1));
        b.advance(at(13655), false, &mut sim, &cfg);
        assert!(b.frame(at(13655), None));
        assert!(!b.frame(at(13656), None));
        let report = b.report("none".into(), "cpu-fallback".into(), [960, 540]);
        assert_eq!(report.sample_kind, "cpu_frame_interval");
        assert_eq!(report.simulated_s, 1.005);
        assert_eq!(report.dropped_time_s, 3.75);
        assert_eq!(report.active_wall_s, 4.755);
        assert_eq!(report.frames, 7);
    }

    #[test]
    fn irregular_bench_frames_follow_the_clear_route_and_restart_cleanly() {
        let cfg = DemoState::sim_config(&Settings::default());
        let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
        sim.hover_at_home();
        let mut b = DemoBench::new(30.);
        let mut now = Instant::now();
        b.frame(now, Some(99.));
        for ms in [5, 125, 17, 100, 23, 200].into_iter().cycle().take(500) {
            now += Duration::from_millis(ms);
            let notes = b.advance(now, false, &mut sim, &cfg);
            assert!(notes.is_empty(), "{notes:?} at {:?}", b.elapsed);
            if b.frame(now, Some(4.)) {
                break;
            }
        }
        assert!(b.finished);
        assert!(sim.pose().up - sim.pose().ground > 10.);
        let report = b.report("test".into(), "gpu".into(), [10, 10]);
        assert_eq!(report.max_ms, 4.);
        assert_eq!(report.frame_interval_p95_ms, 200.);
        b.restart();
        assert_eq!(b.elapsed, Duration::ZERO);
        assert!(b.last_frame.is_none() && b.last_tick.is_none() && !b.finished);
        assert!(b.render_ms.is_empty() && b.intervals_ms.is_empty());
    }
}
