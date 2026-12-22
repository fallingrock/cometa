//! A shared, gap-aware clock across Charts, its sample table, the player and map.
use crate::mission::{clock_sum, Mission};
use cometa_core::replay::{self, ReplaySample};

/// Show the nearest recorded row only within a continuous interval. A gap
/// in telemetry must not be labelled with a measurement from another time.
fn sample_row(m: &Mission, at: f64) -> Option<usize> {
    m.reading_at(at)?;
    let delta = |s: &ReplaySample| clock_sum(s.time, -m.first()) - at;
    let upper = m.samples.partition_point(|s| delta(s) < 0.);
    match (upper.checked_sub(1), m.samples.get(upper)) {
        (Some(i), Some(row)) if -delta(&m.samples[i]) < delta(row) => Some(i),
        (_, Some(_)) => Some(upper),
        (prev, None) => prev,
    }
}

fn travelled(m: &Mission) -> Vec<Option<f64>> {
    let mut total = 0.;
    let mut previous: Option<ReplaySample> = None;
    let breaks = m.frame_breaks();
    m.samples
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let current = row.for_review();
            let before = previous.replace(current);
            let point = current.gps?;
            if let Some(prev) = before.filter(|s| {
                current.time - s.time <= replay::MAX_GAP_S && breaks.get(i) != Some(&true)
            }) {
                if let Some(other) = prev.gps {
                    total += cometa_core::atlas::distance(other, point);
                }
            }
            Some(total)
        })
        .collect()
}

type Field = fn(&ReplaySample) -> Option<f64>;
const SERIES: [(&str, Field); 3] = [
    ("Altitud (m)", |s| s.altitude),
    ("Batería (%)", |s| s.battery),
    ("Antigüedad de telemetría (ms)", |s| s.link_age_ms),
];

#[derive(Default)]
pub struct Charts {
    key: Option<(String, usize, u64)>,
    series: [Series; 3],
    distance: Vec<Option<f64>>,
    terrain_column: bool,
    pub(crate) table: bool,
    pub(crate) reveal: bool,
    refocus: bool,
}
impl Charts {
    pub(crate) fn distance_at(&mut self, m: &Mission, revision: u64, at: f64) -> Option<f64> {
        self.update(m, revision);
        self.distance.get(sample_row(m, at)?).copied().flatten()
    }

    fn update(&mut self, m: &crate::mission::Mission, revision: u64) {
        let key = (m.id.clone(), m.samples.len(), revision);
        if self.key.as_ref() != Some(&key) {
            self.series = SERIES
                .map(|(_, field)| Series::new(&m.samples, m.first(), field, m.frame_breaks()));
            self.distance = travelled(m);
            self.terrain_column = m.samples.iter().all(|s| s.yaw.is_none())
                && m.points()
                    .next()
                    .and_then(crate::map_studio::bundled::elevation)
                    .is_some();
            self.key = Some(key);
        }
    }
}

// A base-10-only grid jumps straight from 10 to 100 and can leave
// a whole trace unlabelled in a short player. Use 1/2/5 steps, and
// favour whole minutes on the shared playback axis.
fn chart_ticks(base: f64, clock: bool) -> [f64; 3] {
    let minimum = (base * if clock { 4.5 } else { 1.15 }).max(0.001);
    let scale = 10_f64.powf(minimum.log10().floor());
    let step = (clock.then_some([
        1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 900., 1800., 3600.,
    ]))
    .filter(|_| minimum >= 1.)
    .and_then(|ticks| ticks.into_iter().find(|t| *t >= minimum))
    .unwrap_or_else(|| {
        [scale, 2. * scale, 5. * scale]
            .into_iter()
            .find(|t| *t >= minimum)
            .unwrap_or(10. * scale)
    });
    [step, 2. * step, 4. * step]
}

#[derive(Default)]
struct Series {
    runs: Vec<Vec<[f64; 2]>>,
    range: Option<(f64, f64)>,
}
impl Series {
    fn new(samples: &[ReplaySample], origin: f64, field: Field, breaks: &[bool]) -> Self {
        let mut series = Self::default();
        let Some(first) = samples.first() else {
            return series;
        };
        let mut run = Vec::new();
        let mut prev = first.time;
        for (i, s) in samples.iter().enumerate() {
            let value = field(&s.for_review()).filter(|v| v.is_finite());
            if (value.is_none()
                || breaks.get(i) == Some(&true)
                || s.time - prev > replay::MAX_GAP_S)
                && !run.is_empty()
            {
                series.runs.push(std::mem::take(&mut run));
            }
            if let Some(y) = value {
                let (lo, hi) = series.range.unwrap_or((y, y));
                series.range = Some((lo.min(y), hi.max(y)));
                run.push([s.time - origin, y]);
            }
            prev = s.time;
        }
        if !run.is_empty() {
            series.runs.push(run);
        }
        series
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_view_uses_session_clock_and_never_joins_gps_across_missing_rows() {
        let session = Mission {
            samples: [0., 1., 2., 9., 10.]
                .into_iter()
                .map(|time| ReplaySample {
                    time: time + 10.,
                    gps: Some([40. + time * 0.001, -3.]),
                    link_age_ms: (time == 1.).then_some(1500.),
                    ..Default::default()
                })
                .collect(),
            playback_origin: Some(8.),
            ..Default::default()
        };
        assert_eq!(sample_row(&session, 0.), None);
        assert_eq!(sample_row(&session, 4.), Some(2));
        assert_eq!(sample_row(&session, 8.), None);
        let dist = travelled(&session);
        assert_eq!(&dist[..4], &[Some(0.), None, Some(0.), Some(0.)]);
        assert_eq!(dist[4], session.distance());
    }

    #[test]
    fn trace_grid_has_labels_at_small_heights_and_whole_minute_intervals() {
        assert_eq!(chart_ticks(12., false)[0], 20.);
        assert_eq!(chart_ticks(6., false)[0], 10.);
        assert_eq!(chart_ticks(4.5, true)[0], 30.);
        assert_eq!(chart_ticks(8., true)[0], 60.);
        for base in [0., 0.0001, 0.1, 1., 3., 90., 10_000.] {
            for axis in [false, true] {
                let [a, b, c] = chart_ticks(base, axis);
                assert!(a > base && b > a && c > b);
            }
        }
    }

    #[test]
    fn chart_displays_stale_age_but_breaks_the_measurement_line() {
        let rows = [1000., 1001., 20.]
            .into_iter()
            .enumerate()
            .map(|(i, age)| ReplaySample {
                time: i as f64,
                altitude: Some(if i == 1 { 999. } else { 5. }),
                link_age_ms: Some(age),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let alt = Series::new(&rows, 0., |s| s.altitude, &[]);
        assert_eq!(alt.range, Some((5., 5.)));
        assert_eq!(alt.runs.len(), 2);
        let ages = Series::new(&rows, 0., |s| s.link_age_ms, &[]);
        assert_eq!(ages.range, Some((20., 1001.)));
        assert_eq!(ages.runs.len(), 1);
    }

    #[test]
    fn chart_range_ignores_missing_samples_and_preserves_a_flat_series() {
        let series = |values: &[f64]| {
            Series::new(
                &values
                    .iter()
                    .enumerate()
                    .map(|(i, &y)| ReplaySample {
                        time: 1791794520. + i as f64,
                        battery: Some(y),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
                1791794520.,
                |s| s.battery,
                &[],
            )
        };
        assert_eq!(series(&[f64::NAN, f64::INFINITY]).range, None);
        assert_eq!(series(&[62., 62.]).range, Some((62., 62.)));
        let split = series(&[2., f64::NAN, -1., 4.]);
        assert_eq!(split.range, Some((-1., 4.)));
        assert_eq!(split.runs.len(), 2);
        assert_eq!(split.runs[1][0][0], 2.);
        let gap = [0., 1., 7.].map(|time| ReplaySample {
            time,
            altitude: Some(0.),
            ..Default::default()
        });
        assert_eq!(Series::new(&gap, 0., |s| s.altitude, &[]).runs.len(), 2);
        let split = Series::new(&gap, 0., |s| s.altitude, &[false, true, false]);
        assert_eq!(split.runs.len(), 3);
        assert_eq!(split.runs[1][0][0], 1.);
        let late = Series::new(&gap[1..], 0., |s| s.altitude, &[]);
        assert_eq!(late.runs[0][0][0], 1.);
        assert!(Series::new(&gap, 0., |s| s.link_age_ms, &[])
            .runs
            .is_empty());
    }
}
