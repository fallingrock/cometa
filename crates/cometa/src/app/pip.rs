//! Picture-in-picture for a Neo session plus an HDMI capture card.
//!
//! The open file, photo, vision and flight instruments stay on the source that
//! was current when both pictures appeared. V or a tap only exchanges which
//! picture is large. The inset never carries the horizon or the altitude tape.
//! A single source, including the practice demo, does not arm this.

use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2};

use crate::theme::SPACE_2;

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

/// Upper bound for a caption at the label size, used before egui measures it.
pub fn caption_px(text: &str) -> f32 {
    let font = crate::theme::FONT_LABEL;
    text.chars()
        .map(|c| {
            if ('\u{2E80}'..='\u{9FFF}').contains(&c) {
                font
            } else {
                font * 0.62
            }
        })
        .sum::<f32>()
        + SPACE_2 * 2.0
}

fn zones(video: Rect) -> [Rect; 4] {
    let layout = crate::layout::Layout::default();
    let k = (video.height() / 740.).clamp(0.9, 1.0);
    let horizon = layout.at(crate::layout::HORIZON, video);
    let wing = (video.width() * 0.235).min(164.0);
    let tape = |index: usize| {
        let c = layout.at(index, video);
        let reach = video.height() * crate::hud::TAPE_REACH;
        Rect::from_center_size(c, Vec2::new(120. * k, reach * 2. + 36.))
    };
    let map = layout.at(crate::layout::MAP, video);
    [
        Rect::from_center_size(horizon, Vec2::new(wing * 2. + 24., 72. * k)),
        tape(crate::layout::ALT),
        tape(crate::layout::SPEED),
        Rect::from_center_size(map, Vec2::splat(120. * k)),
    ]
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.min.x >= outer.min.x
        && inner.min.y >= outer.min.y
        && inner.max.x <= outer.max.x
        && inner.max.y <= outer.max.y
}

/// Where the inset can sit without covering the horizon, altitude, speed tape
/// or map. `None` means this window or this caption does not get a PiP.
pub fn place(video: Rect, caption: f32) -> Option<Rect> {
    if video.width() < 320. || video.height() < 180. || !caption.is_finite() || caption <= 0. {
        return None;
    }
    let inner = video.shrink(SPACE_2);
    if caption > inner.width() * 0.46 {
        return None;
    }
    let blocked = zones(video);
    let mut w = (cometa_core::video::PIP_MAX_W as f32).min(inner.width() * 0.46);
    if w < caption {
        return None;
    }
    for _ in 0..14 {
        let h = (w * 9. / 16.)
            .min(cometa_core::video::PIP_MAX_H as f32)
            .min(inner.height() * 0.34);
        if w < caption || h < 72. {
            return None;
        }
        let corners = [
            Pos2::new(inner.left(), inner.bottom() - h),
            Pos2::new(inner.right() - w, inner.bottom() - h),
            Pos2::new(inner.left(), inner.top()),
            Pos2::new(inner.right() - w, inner.top()),
        ];
        for origin in corners {
            let rect = Rect::from_min_size(origin, Vec2::new(w, h));
            if contains(inner, rect) && blocked.iter().all(|zone| !zone.intersects(rect)) {
                return Some(rect);
            }
        }
        w *= 0.86;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck;
    use cometa_core::video::{fit_rgb, NullDecoder, VideoWorker, PIP_MAX_H, PIP_MAX_W};
    use egui::{Pos2, Rect, Vec2};

    fn video_at(w: f32, h: f32) -> Rect {
        deck::Frame::new(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))).video
    }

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
                    rgb: vec![4; 12],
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

    #[test]
    fn inset_fits_both_windows_in_seven_languages_and_hides_when_the_caption_does_not() {
        let row = include_str!("../../assets/i18n/ui.tsv")
            .lines()
            .find(|line| line.starts_with("Intercambiar (V)\t"))
            .expect("caption row");
        let cells: Vec<&str> = row.split('\t').collect();
        assert_eq!(cells.len(), 7, "{row}");
        for (w, h) in [(960.0, 600.0), (1280.0, 800.0)] {
            let video = video_at(w, h);
            let blocked = zones(video);
            for cell in &cells {
                let caption = caption_px(cell);
                let inset = place(video, caption).unwrap_or_else(|| {
                    panic!("{w}x{h} hid PiP for {cell:?} ({caption} px)");
                });
                assert!(inset.width() <= PIP_MAX_W as f32 + 0.5);
                assert!(inset.height() <= PIP_MAX_H as f32 + 0.5);
                assert!(inset.width() + 0.5 >= caption);
                for zone in &blocked {
                    assert!(
                        !zone.intersects(inset),
                        "{w}x{h} {cell:?} overlaps {zone:?} {inset:?}"
                    );
                }
            }
        }
        for (w, h) in [(960.0, 600.0), (1280.0, 800.0)] {
            assert!(place(video_at(w, h), 4_000.0).is_none());
        }
    }
}
