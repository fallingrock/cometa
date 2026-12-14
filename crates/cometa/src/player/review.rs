//! Observations on the mission clock. Missing media is not proof of a link failure.
use super::Mission;
use cometa_core::replay::MAX_GAP_S;
use serde::Serialize;

// Same age boundary as the live link indicator. It describes sample age, not RTT.
const STALE_MS: f64 = 1000.;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Cause {
    NoVideo,
    NoTelemetry,
    StaleTelemetry,
}

impl Cause {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoVideo => "Sin vídeo en este intervalo",
            Self::NoTelemetry => "Intervalo sin telemetría",
            Self::StaleTelemetry => "Telemetría con más de 1 s de antigüedad",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Event {
    pub kind: Cause,
    pub start_s: f64,
    pub end_s: f64,
}

impl Event {
    pub fn active(self, time: f64) -> bool {
        match self.kind {
            Cause::StaleTelemetry => (self.start_s..=self.end_s).contains(&time),
            Cause::NoTelemetry => self.start_s < time && time < self.end_s,
            Cause::NoVideo => (self.start_s..self.end_s).contains(&time),
        }
    }

    // A telemetry gap lies *between* two good samples. Seeking to the last
    // valid sample would misleadingly show a reading during the gap.
    pub fn inspect(self) -> f64 {
        match self.kind {
            Cause::StaleTelemetry => self.start_s,
            _ => self.start_s.midpoint(self.end_s),
        }
    }
}

#[derive(Default, Debug, Serialize)]
pub(super) struct Review {
    pub duration_s: f64,
    pub readable_clips: usize,
    pub unreadable_clips: usize,
    pub partial_clips: usize,
    pub estimated_clocks: usize,
    pub age_samples: usize,
    pub peak_age_ms: Option<f64>,
    pub events: Vec<Event>,
}

impl Review {
    pub fn new(m: &Mission) -> Self {
        let duration_s = m.playback_duration();
        let mut r = Self {
            duration_s,
            ..Default::default()
        };
        let mut media = Vec::new();
        for clip in &m.videos {
            if clip.primary().is_none() {
                r.unreadable_clips += 1;
                continue;
            }
            r.readable_clips += 1;
            r.partial_clips += usize::from(clip.partial);
            r.estimated_clocks += usize::from(clip.estimated);
            media.push((clip.offset.max(0.), clip.end().min(duration_s)));
        }
        // Union both tracks of all clips, including overlapping recordings.
        media.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut covered: f64 = 0.;
        for (start, end) in media {
            r.gap(Cause::NoVideo, covered, start);
            covered = covered.max(end);
        }
        r.gap(Cause::NoVideo, covered, duration_s);
        let mut previous = None;
        let mut stale: Option<Event> = None;
        for row in &m.samples {
            let time = row.time - m.first();
            if previous.is_none_or(|last| time - last > MAX_GAP_S) {
                r.gap(Cause::NoTelemetry, previous.unwrap_or(0.), time);
                r.events.extend(stale.take());
            }
            if let Some(age) = row.link_age_ms {
                r.age_samples += 1;
                r.peak_age_ms = Some(r.peak_age_ms.map_or(age, |max| max.max(age)));
            }
            if row.link_age_ms.is_some_and(|age| age > STALE_MS) {
                stale
                    .get_or_insert(Event {
                        kind: Cause::StaleTelemetry,
                        start_s: time,
                        end_s: time,
                    })
                    .end_s = time;
            } else {
                r.events.extend(stale.take());
            }
            previous = Some(time);
        }
        r.events.extend(stale);
        r.gap(Cause::NoTelemetry, previous.unwrap_or(0.), duration_s);
        r.events.sort_by(|a, b| {
            a.start_s
                .total_cmp(&b.start_s)
                .then_with(|| a.end_s.total_cmp(&b.end_s))
        });
        r
    }

    fn gap(&mut self, kind: Cause, start_s: f64, end_s: f64) {
        // Ignore numerical noise at matching millisecond clocks.
        if end_s - start_s >= 0.001 {
            self.events.push(Event {
                kind,
                start_s,
                end_s,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::Sample;

    #[test]
    fn intervals_do_not_conflate_missing_media_and_stale_samples() {
        let mut m = Mission::default();
        for (time, age) in [
            (0., Some(1000.)),
            (5., Some(1001.)),
            (6., Some(1700.)),
            (7., None),
            (15., Some(2000.)),
            (24., Some(1001.)),
        ] {
            m.samples.push(Sample {
                time: 100. + time,
                link_age_ms: age,
                ..Default::default()
            });
        }
        let r = Review::new(&m);
        assert_eq!((r.age_samples, r.peak_age_ms), (5, Some(2000.)));
        use Cause::*;
        assert_eq!(
            r.events
                .iter()
                .map(|e| (e.kind, e.start_s, e.end_s))
                .collect::<Vec<_>>(),
            [
                (NoVideo, 0., 24.),
                (StaleTelemetry, 5., 6.),
                (NoTelemetry, 7., 15.),
                (StaleTelemetry, 15., 15.),
                (NoTelemetry, 15., 24.),
                (StaleTelemetry, 24., 24.)
            ]
        );
        assert!(m.reading_at(r.events[2].inspect()).is_none());
        assert_eq!(r.events[1].inspect(), 5.);
        assert!(Review::new(&Mission::default()).events.is_empty());
    }
}
