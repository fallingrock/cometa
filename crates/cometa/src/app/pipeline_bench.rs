//! Window-side flight pipeline timer.
//!
//! `COMETA_BENCH_FLIGHTS=<seconds>` records UI frame intervals and writes
//! `pipeline-p95.json`. That file is not `--demo-bench` and it is not a Legion
//! approval: `approved_on_legion` stays false until someone reviews a real run.
//!
//! Dry measurement, no drone and no capture card:
//! `cargo test --locked -p cometa-core --no-default-features pipeline_bench -- --nocapture`
//!
//! On a Legion Go or a Mac, with the window open (quit whenever you like; the
//! file appears when the requested time has elapsed):
//! `COMETA_BENCH_FLIGHTS=600 cargo run --release -p cometa -- --no-wifi`
//! A practice demo is accepted only as a UI sample:
//! `COMETA_BENCH_FLIGHTS=600 cargo run --release -p cometa -- --demo`
//! Do not combine it with `--demo-bench`. The 3D bench keeps its own JSON.

use std::path::Path;
use std::time::Instant;

use cometa_core::video::PipelineReport;

pub struct Monitor {
    requested_s: Option<f64>,
    started: Option<Instant>,
    last: Option<Instant>,
    intervals: Vec<f64>,
    wrote: bool,
}

impl Monitor {
    pub fn from_env() -> Self {
        let requested_s = std::env::var("COMETA_BENCH_FLIGHTS").ok().and_then(|raw| {
            let secs: f64 = raw.trim().parse().ok()?;
            secs.is_finite().then(|| secs.clamp(0.05, 1800.0))
        });
        Self::new(requested_s)
    }

    pub fn new(requested_s: Option<f64>) -> Self {
        Self {
            requested_s,
            started: None,
            last: None,
            intervals: Vec::new(),
            wrote: false,
        }
    }

    pub fn active(&self, demo_bench: bool) -> bool {
        !demo_bench && !self.wrote && self.requested_s.is_some()
    }

    /// One UI frame. `demo_bench` is the 3D bench and must not share this file.
    pub fn observe(
        &mut self,
        demo_bench: bool,
        demo_window: bool,
        decode_queue: u64,
        decode_drops: u64,
        out: &Path,
    ) {
        if !self.active(demo_bench) {
            return;
        }
        let requested = self.requested_s.unwrap_or(0.0);
        let now = Instant::now();
        let Some(started) = self.started else {
            self.started = Some(now);
            self.last = Some(now);
            cometa_core::logbuf::info(
                "bench",
                &format!("pipeline_start duration_s={requested:.2} separated_from=demo_bench_3d"),
            );
            return;
        };
        if let Some(previous) = self.last.replace(now) {
            if self.intervals.len() < 200_000 {
                self.intervals
                    .push(now.saturating_duration_since(previous).as_secs_f64() * 1000.0);
            }
        }
        if started.elapsed().as_secs_f64() < requested {
            return;
        }
        let report = PipelineReport::from_ui(
            requested,
            started.elapsed().as_secs_f64(),
            &self.intervals,
            decode_queue,
            decode_drops,
            demo_window,
        );
        let json = report.to_json();
        if std::fs::write(out, format!("{json}\n")).is_ok() {
            println!("{json}");
            cometa_core::logbuf::info(
                "bench",
                "pipeline_wrote file=pipeline-p95.json approved_on_legion=false",
            );
        } else {
            cometa_core::logbuf::warn("bench", "pipeline_write_failed");
        }
        self.wrote = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_short_dry_window_writes_an_unapproved_pipeline_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipeline-p95.json");
        let mut monitor = Monitor::new(Some(0.05));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) && !monitor.wrote {
            monitor.observe(false, false, 1, 0, &path);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(monitor.wrote);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"kind\":\"flight_pipeline\""));
        assert!(text.contains("\"separated_from\":\"demo_bench_3d\""));
        assert!(text.contains("\"approved_on_legion\":false"));
        assert!(text.contains("\"legion_p95_ms\":null"));
        assert!(text.contains("\"gpu_percent\":null"));
        assert!(!text.contains("gpu_render"));
        assert!(text.contains("Legion"));
    }

    #[test]
    fn the_3d_bench_does_not_write_a_pipeline_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pipeline-p95.json");
        let mut monitor = Monitor::new(Some(0.05));
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(80) {
            monitor.observe(true, true, 0, 0, &path);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!monitor.wrote);
        assert!(!path.exists());
    }
}
