//! Picture-in-picture for a Neo session plus an HDMI capture card.
//!
//! The open file, photo, vision and flight instruments stay on the source that
//! was current when both pictures appeared. V or a tap only exchanges which
//! picture is large. The inset never carries the horizon or the altitude tape.
//! A single source, including the practice demo, does not arm this.

use std::time::{Duration, Instant};

/// How long vision must stay paused before the inset hides, and how long it
/// must stay on before the inset returns. The sticks are not an input.
pub const HYSTERESIS: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Neo,
    Capture,
}

impl Source {
    pub fn other(self) -> Self {
        match self {
            Self::Neo => Self::Capture,
            Self::Capture => Self::Neo,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Neo => "neo",
            Self::Capture => "capture",
        }
    }

    pub fn archive(self) -> &'static str {
        match self {
            Self::Neo => "LIVE",
            Self::Capture => "HDMI",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    Started,
    Stopped,
}

#[derive(Debug, Default)]
pub struct Pip {
    file: Option<Source>,
    swapped: bool,
    hidden: bool,
    pending_hide: Option<Instant>,
    pending_show: Option<Instant>,
}

impl Pip {
    pub fn armed(&self) -> bool {
        self.file.is_some()
    }

    pub fn file(&self) -> Option<Source> {
        self.file
    }

    /// Large picture. `None` when PiP is not armed.
    pub fn view(&self) -> Option<Source> {
        let file = self.file?;
        Some(if self.swapped { file.other() } else { file })
    }

    pub fn inset(&self) -> Option<Source> {
        self.view().map(Source::other)
    }

    /// Horizon and altitude stay on the Neo file, and only while that file is
    /// the large picture. They are never drawn on the inset or on HDMI.
    pub fn instruments_on_main(&self) -> bool {
        match self.file {
            None => true,
            Some(Source::Neo) => !self.swapped,
            Some(Source::Capture) => false,
        }
    }

    pub fn sync(&mut self, eligible: bool, file: Source) -> Change {
        if !eligible {
            let was = self.file.take().is_some();
            self.swapped = false;
            self.hidden = false;
            self.pending_hide = None;
            self.pending_show = None;
            return if was { Change::Stopped } else { Change::None };
        }
        if self.file.is_none() {
            self.file = Some(file);
            self.swapped = false;
            self.hidden = false;
            self.pending_hide = None;
            self.pending_show = None;
            return Change::Started;
        }
        Change::None
    }

    /// Exchange the pictures. The file source is unchanged.
    pub fn swap(&mut self) -> bool {
        if self.file.is_none() {
            return false;
        }
        self.swapped = !self.swapped;
        true
    }

    /// Hide the inset after vision has been paused for [`HYSTERESIS`].
    /// The returned sticks are the same values: this path does not fly.
    pub fn tick_vision(&mut self, vision_on: bool, now: Instant, sticks: [f64; 5]) -> [f64; 5] {
        if self.file.is_none() {
            return sticks;
        }
        if vision_on {
            self.pending_hide = None;
            if self.hidden {
                let since = *self.pending_show.get_or_insert(now);
                if now.saturating_duration_since(since) >= HYSTERESIS {
                    self.hidden = false;
                    self.pending_show = None;
                }
            }
        } else {
            self.pending_show = None;
            if !self.hidden {
                let since = *self.pending_hide.get_or_insert(now);
                if now.saturating_duration_since(since) >= HYSTERESIS {
                    self.hidden = true;
                    self.pending_hide = None;
                }
            }
        }
        sticks
    }

    pub fn inset_visible(&self) -> bool {
        self.armed() && !self.hidden
    }
}

/// Both a live Neo session and an open capture card, never the practice demo
/// or a real flight before a Legion Go p95 run is reviewed.
pub fn eligible(neo: bool, capture: bool, demo: bool, in_flight: bool) -> bool {
    neo && capture && !demo && !in_flight
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::video::{fit_rgb, NullDecoder, VideoWorker, PIP_MAX_H, PIP_MAX_W};

    #[test]
    fn single_source_and_demo_do_not_arm() {
        assert!(!eligible(true, false, false, false));
        assert!(!eligible(false, true, false, false));
        assert!(!eligible(true, true, true, false));
        assert!(!eligible(true, true, false, true));
        assert!(eligible(true, true, false, false));
        let mut pip = Pip::default();
        assert_eq!(pip.sync(false, Source::Neo), Change::None);
        assert!(!pip.armed());
        assert!(pip.instruments_on_main());
    }

    #[test]
    fn swap_keeps_the_open_file_and_hides_instruments_on_the_inset() {
        let mut pip = Pip::default();
        assert_eq!(pip.sync(true, Source::Neo), Change::Started);
        assert_eq!(pip.sync(true, Source::Capture), Change::None);
        assert_eq!(pip.file(), Some(Source::Neo));
        assert_eq!(pip.view(), Some(Source::Neo));
        assert_eq!(pip.inset(), Some(Source::Capture));
        assert!(pip.instruments_on_main());
        assert!(pip.swap());
        assert_eq!(pip.file(), Some(Source::Neo));
        assert_eq!(pip.file().unwrap().archive(), "LIVE");
        assert_eq!(pip.view(), Some(Source::Capture));
        assert_eq!(pip.inset(), Some(Source::Neo));
        assert!(!pip.instruments_on_main());
        let mut again = Pip::default();
        again.sync(true, Source::Capture);
        assert!(!again.instruments_on_main());
        again.swap();
        assert_eq!(again.file(), Some(Source::Capture));
        assert_eq!(again.file().unwrap().archive(), "HDMI");
        assert!(!again.instruments_on_main());
    }

    #[test]
    fn pausing_vision_hides_the_inset_without_changing_sticks_or_the_worker() {
        let sticks = [0.2, -0.1, 0.0, 0.4, 0.05];
        let mut pip = Pip::default();
        pip.sync(true, Source::Neo);
        let t0 = Instant::now();
        assert_eq!(pip.tick_vision(true, t0, sticks), sticks);
        assert!(pip.inset_visible());
        assert_eq!(pip.tick_vision(false, t0, sticks), sticks);
        assert!(pip.inset_visible());
        let later = t0 + HYSTERESIS;
        assert_eq!(pip.tick_vision(false, later, sticks), sticks);
        assert!(!pip.inset_visible());
        assert_eq!(pip.tick_vision(true, later, sticks), sticks);
        assert!(!pip.inset_visible());
        assert_eq!(pip.tick_vision(true, later + HYSTERESIS, sticks), sticks);
        assert!(pip.inset_visible());

        let worker = VideoWorker::new(|stats| Box::new(NullDecoder { stats }), 2);
        worker.publish_capture_frame(
            fit_rgb(
                cometa_core::video::RgbFrame {
                    rgb: vec![4; 12].into(),
                    width: 2,
                    height: 2,
                },
                PIP_MAX_W,
                PIP_MAX_H,
            ),
            Instant::now(),
        );
        assert!(worker.frame_slot.lock().unwrap().is_some());
        assert_eq!(sticks, [0.2, -0.1, 0.0, 0.4, 0.05]);
    }
}
