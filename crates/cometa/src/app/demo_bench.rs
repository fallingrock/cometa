//! A scripted run uses one clock for both the controls and the simulator.
//! Only the benchmark subdivides time. Interactive flight keeps its own timing.
use super::{Duration, Instant, Note, Sim, SimConfig};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(super) struct BenchReport {
    gpu: String,
    renderer: String,
    resolution: [u32; 2],
    sample_kind: &'static str,
    pub(super) simulated_s: f64,
    dropped_time_s: f64,
    active_wall_s: f64,
    observed_fps: f64,
    frames: usize,
    p50_ms: f64,
    p95_ms: f64,
    max_ms: f64,
    stalls_over_50ms: usize,
}

impl BenchReport {
    fn from_samples(
        gpu: String,
        renderer: String,
        resolution: [u32; 2],
        intervals_ms: &[f64],
        simulated_s: f64,
        dropped_time_s: f64,
    ) -> Self {
        fn ordered(samples: &[f64]) -> Vec<f64> {
            let mut sorted: Vec<_> = samples
                .iter()
                .copied()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .collect();
            sorted.sort_by(f64::total_cmp);
            sorted
        }
        fn pct(sorted: &[f64], p: f64) -> f64 {
            let idx = (sorted.len().saturating_sub(1) as f64 * p).round() as usize;
            sorted.get(idx).map_or(0.0, |v| (v * 100.0).round() / 100.0)
        }
        let intervals = ordered(intervals_ms);
        let sorted = &intervals;
        let active_wall_s = intervals.iter().sum::<f64>() / 1000.;
        let max_ms = pct(sorted, 1.);
        let stalls_over_50ms = sorted.iter().filter(|&&v| v > 50.0).count();
        Self {
            gpu,
            resolution,
            sample_kind: if renderer == "webgl2" {
                "page_frame_interval"
            } else {
                "cpu_frame_interval"
            },
            renderer,
            simulated_s,
            dropped_time_s,
            active_wall_s,
            observed_fps: if active_wall_s > 0. {
                intervals.len() as f64 / active_wall_s
            } else {
                0.
            },
            frames: sorted.len(),
            p50_ms: pct(sorted, 0.50),
            p95_ms: pct(sorted, 0.95),
            max_ms,
            stalls_over_50ms,
        }
    }

    pub(super) fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

pub(super) struct DemoBench {
    target: Duration,
    elapsed: Duration,
    pending: Duration,
    dropped: Duration,
    last_tick: Option<Instant>,
    last_frame: Option<Instant>,
    paused: bool,
    finished: bool,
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

    /// One complete picture painted by the core. The first one starts the clock.
    pub(super) fn frame(&mut self, now: Instant) -> bool {
        let interval = self
            .last_frame
            .map(|previous| now.saturating_duration_since(previous).as_secs_f64() * 1000.);
        self.page_frames(now, interval.as_slice())
    }

    /// The pictures the page drew since it last reported, timed by itself.
    pub(super) fn page_frames(&mut self, now: Instant, ms: &[f64]) -> bool {
        if self.paused || self.finished {
            return false;
        }
        if self.last_frame.replace(now).is_none() {
            self.last_tick = Some(now);
            return false;
        }
        self.intervals_ms.extend_from_slice(ms);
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
    fn bench_report_computes_percentiles_stalls_and_valid_json() {
        let samples = [4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 12.0, 55.0, 62.5];
        let r = BenchReport::from_samples(
            "AMD 780M".into(),
            "webgl2".into(),
            [1440, 900],
            &samples,
            1.,
            0.,
        );
        assert_eq!((r.frames, r.stalls_over_50ms), (10, 2));
        assert_eq!(r.sample_kind, "page_frame_interval");
        assert!((r.max_ms - 62.5).abs() < 1e-6 && r.p95_ms >= 55.0);
        assert!((r.observed_fps - 10. / 0.1785).abs() < 0.1);
        let parsed: serde_json::Value = serde_json::from_str(&r.to_json()).unwrap();
        for key in [
            "gpu",
            "renderer",
            "resolution",
            "frames",
            "p50_ms",
            "p95_ms",
            "max_ms",
        ] {
            assert!(parsed.get(key).is_some(), "falta clave {key}");
        }
    }

    #[test]
    fn bench_skips_warmup_and_pause_bounds_stalls_and_ends_on_a_partial_step() {
        let cfg = DemoState::sim_config(&Settings::default());
        let mut sim = Sim::with_world(&demo_snapshot(), World::bundled());
        sim.hover_at_home();
        let mut b = DemoBench::new(1.005);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        b.advance(at(500), false, &mut sim, &cfg);
        b.frame(at(501));
        b.advance(at(601), false, &mut sim, &cfg);
        b.frame(at(601));
        b.advance(at(701), true, &mut sim, &cfg);
        b.frame(at(701));
        b.advance(at(9000), false, &mut sim, &cfg);
        b.frame(at(9000));
        assert_eq!(b.elapsed, Duration::from_millis(100));
        b.advance(at(13000), false, &mut sim, &cfg);
        b.frame(at(13000));
        assert_eq!(b.elapsed, Duration::from_millis(350));
        for ms in [13200, 13400, 13600, 13654] {
            b.advance(at(ms), false, &mut sim, &cfg);
            assert!(!b.frame(at(ms)));
        }
        assert_eq!(b.elapsed, Duration::from_secs(1));
        b.advance(at(13655), false, &mut sim, &cfg);
        assert!(b.frame(at(13655)));
        assert!(!b.frame(at(13656)));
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
        b.frame(now);
        for ms in [5, 125, 17, 100, 23, 200].into_iter().cycle().take(500) {
            now += Duration::from_millis(ms);
            let notes = b.advance(now, false, &mut sim, &cfg);
            assert!(notes.is_empty(), "{notes:?} at {:?}", b.elapsed);
            if b.page_frames(now, &[4.]) {
                break;
            }
        }
        assert!(b.finished);
        assert!(sim.pose().up - sim.pose().ground > 10.);
        let report = b.report("test".into(), "webgl2".into(), [10, 10]);
        assert_eq!(report.max_ms, 4.);
        assert_eq!(report.p95_ms, 4.);
        b.restart();
        assert_eq!(b.elapsed, Duration::ZERO);
        assert!(b.last_frame.is_none() && b.last_tick.is_none() && !b.finished);
        assert!(b.intervals_ms.is_empty());
    }
}
