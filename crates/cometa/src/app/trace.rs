//! The flight so far, kept small: the line of heights under the picture and the
//! trail of the minimap are drawn from here. It never reaches the disk.
use serde_json::{json, Value};
use std::time::Instant;

/// Points kept. When they fill up, every other one goes and the step doubles,
/// so an hour costs the same as a minute.
const MOST: usize = 300;
const FIRST_STEP_S: f64 = 0.5;

pub(super) struct Reading {
    pub flying: bool,
    pub height: Option<f64>,
    pub fix: Option<[f64; 2]>,
    pub recording: bool,
}

#[derive(Default)]
pub(crate) struct Trace {
    points: Vec<(f64, Option<[f64; 2]>)>,
    step_s: f64,
    /// Seconds of flight so far.
    clock_s: f64,
    last: Option<Instant>,
    flying: bool,
    recording: bool,
    height: f64,
    fix: Option<[f64; 2]>,
    photos: Vec<f64>,
    takes: Vec<(f64, f64)>,
}

impl Trace {
    /// Starts over at take-off and stays as it was after landing.
    pub(super) fn tick(&mut self, now: Instant, reading: Reading) {
        let since = self.last.replace(now);
        if !reading.flying {
            (self.flying, self.recording) = (false, false);
            return;
        }
        if self.flying {
            self.clock_s += since.map_or(0., |t| now.saturating_duration_since(t).as_secs_f64());
        } else {
            *self = Self {
                flying: true,
                step_s: FIRST_STEP_S,
                last: Some(now),
                ..Self::default()
            };
        }
        self.height = reading.height.unwrap_or(self.height);
        self.fix = reading.fix;
        while self.points.len() as f64 * self.step_s <= self.clock_s {
            self.points.push((self.height, self.fix));
            if self.points.len() == MOST {
                let mut keep = false;
                self.points.retain(|_| {
                    keep = !keep;
                    keep
                });
                self.step_s *= 2.;
            }
        }
        if reading.recording {
            match self.takes.last_mut().filter(|_| self.recording) {
                Some(take) => take.1 = self.clock_s,
                None => self.takes.push((self.clock_s, self.clock_s)),
            }
        }
        self.recording = reading.recording;
    }

    /// Time passes and the flight does not: the simulator is paused.
    pub(super) fn rest(&mut self, now: Instant) {
        self.last = Some(now);
    }

    pub(super) fn photo(&mut self) {
        if self.flying {
            self.photos.push(self.clock_s);
        }
    }

    pub(super) fn trail(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        let past = self.points.iter().filter_map(|(_, fix)| *fix);
        past.chain(self.fix.filter(|_| !self.points.is_empty()))
    }

    pub(super) fn view(&self) -> Value {
        let tenth = |h: f64| (h * 10.).round() / 10.;
        let share = |t: f64| (t / self.clock_s.max(FIRST_STEP_S) * 1000.).round() / 1000.;
        let mut heights: Vec<f64> = self.points.iter().map(|(h, _)| tenth(*h)).collect();
        if !heights.is_empty() {
            heights.push(tenth(self.height));
        }
        // In steps: the whole line must not breathe with every metre.
        let most = heights.iter().copied().fold(0., f64::max) * 1.1;
        let top = [5., 10., 20., 35., 60., 100., 150., 250., 500.];
        let top = top.into_iter().find(|top| *top >= most).unwrap_or(most);
        json!({
            "heights": heights,
            "top": top,
            "photos": self.photos.iter().map(|t| share(*t)).collect::<Vec<_>>(),
            "takes": self.takes.iter().map(|(a, b)| [share(*a), share(*b)]).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(height: f64) -> Reading {
        Reading {
            flying: true,
            height: Some(height),
            fix: Some([41., height / 1000.]),
            recording: false,
        }
    }

    #[test]
    fn a_long_flight_keeps_its_shape_and_a_new_one_starts_clean() {
        let mut trace = Trace::default();
        let start = Instant::now();
        // An hour climbing one metre per minute.
        for s in 0..=3600u64 {
            trace.tick(start + Duration::from_secs(s), at(s as f64 / 60.));
        }
        assert!(trace.points.len() < MOST);
        let middle = trace.points[trace.points.len() / 2].0;
        assert!((middle - 30.).abs() < 1., "{middle}");
        let view = trace.view();
        assert_eq!(view["heights"].as_array().unwrap().last().unwrap(), 60.);
        assert_eq!(view["top"], 100.);

        let landed = start + Duration::from_secs(3700);
        let ground = Reading {
            flying: false,
            ..at(0.)
        };
        trace.tick(landed, ground);
        assert_eq!(trace.view(), view, "landing keeps the flight on screen");
        trace.tick(landed + Duration::from_secs(9), at(2.));
        assert_eq!(trace.view()["heights"], json!([2., 2.]));
        assert_eq!(trace.trail().count(), 2);
    }

    #[test]
    fn takes_photos_and_pauses_fall_where_they_happened() {
        let mut trace = Trace::default();
        let start = Instant::now();
        let tick = |trace: &mut Trace, s: u64, recording| {
            trace.tick(
                start + Duration::from_secs(s),
                Reading {
                    recording,
                    ..at(10.)
                },
            );
        };
        tick(&mut trace, 0, false);
        tick(&mut trace, 2, true);
        tick(&mut trace, 5, true);
        trace.photo();
        tick(&mut trace, 6, false);
        tick(&mut trace, 8, true);
        // Half a minute looking at the pause of the simulator is not flight.
        trace.rest(start + Duration::from_secs(38));
        tick(&mut trace, 40, true);
        let view = trace.view();
        assert_eq!(view["takes"], json!([[0.2, 0.5], [0.8, 1.0]]));
        assert_eq!(view["photos"], json!([0.5]));
    }
}
