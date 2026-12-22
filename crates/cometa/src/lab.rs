//! Passive USB inventory. Only the explicit controls on the equipment page open devices.
use crate::{app::CometaApp, devices::DeviceKind};
use cometa_core::session::Stage;
use std::time::Instant;

#[derive(Default)]
pub struct Lab {
    pub open: bool,
    started: Option<Instant>,
    first: Option<u128>,
    intervals: std::collections::VecDeque<u128>,
    last: Option<Instant>,
}

impl Lab {
    pub fn new() -> Self {
        Self {
            open: false,
            ..Default::default()
        }
    }
    pub fn reset(&mut self, capture: bool) {
        *self = Self {
            open: self.open,
            started: capture.then(Instant::now),
            ..Default::default()
        };
    }
    pub fn frame(&mut self, now: Instant, prev: Option<Instant>) {
        if let Some(start) = self.started.take() {
            self.first = Some(now.duration_since(start).as_millis())
        }
        if let Some(prev) = prev {
            if self.intervals.len() >= 120 {
                self.intervals.pop_front();
            }
            self.intervals
                .push_back(now.duration_since(prev).as_millis());
        }
        self.last = Some(now);
    }
    fn p95(&self) -> Option<u128> {
        let mut v: Vec<_> = self.intervals.iter().copied().collect();
        v.sort_unstable();
        v.get(v.len().saturating_mul(95).div_ceil(100).saturating_sub(1))
            .copied()
    }
}
pub fn radio(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    !flight_controller(label)
        && ["elrs", "expresslrs", "crsf", "micro tx"]
            .iter()
            .any(|key| l.contains(key))
}
pub fn flight_controller(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    [
        "betaflight",
        "flight controller",
        "stm32 virtual com",
        "inav",
    ]
    .iter()
    .any(|key| l.contains(key))
        || cometa_core::ports::FC_VCP
            .iter()
            .any(|(vid, pid)| l.contains(&format!("{vid:04x}:{pid:04x}")))
}

pub fn discover(app: &mut CometaApp) {
    let idle = app.demo.is_none()
        && matches!(
            app.snapshot.stage,
            Stage::Idle | Stage::Error | Stage::Disconnected
        );
    let showing = app.on_connect_page();
    if !showing
        || app.connect_brand != "betafpv"
        || app.lab.open
        || app.demo.is_some()
        || app.capture.is_some()
    {
        app.capture_devices.cancel_auto_open();
    }
    app.crsf_ports.discover(
        DeviceKind::Serial,
        idle && (cfg!(windows) || showing),
        if showing { 1 } else { 4 },
    );
    // On macOS listing devices launches the FFmpeg CLI. Only do this on demand.
    app.capture_devices.discover(
        DeviceKind::Video,
        app.capture.is_none()
            && ((idle && (cfg!(windows) || (showing && matches!(app.connect_brand.as_str(), "" | "betafpv"))))
                // Windows: ELRS may already be live when the dongle is plugged in.
                || (cfg!(windows) && showing)),
        4,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_times_are_per_source() {
        let mut l = Lab::default();
        l.reset(true);
        let t = l.started.unwrap();
        l.frame(t, None);
        for n in 1..=140 {
            l.frame(t + std::time::Duration::from_millis(n), Some(t));
        }
        assert_eq!(l.p95(), Some(134));
        l.reset(false);
        assert_eq!(l.p95(), None);
        assert!(l.first.is_none());
    }
}
