//! Observations on the mission clock. Missing media is not proof of a link failure.
use super::{Mission, Sample};
use crate::mission::clock_sum;
use cometa_core::replay::MAX_GAP_S;
use serde::Serialize;
use std::collections::{BTreeSet, BinaryHeap};

// Same age boundary as the live link indicator. It describes sample age, not RTT.
pub(super) use cometa_core::replay::STALE_MS;
const MAX_EVENTS: usize = 10_000;
// Subtracting two Unix timestamps can lose a fraction of a microsecond.
const EPS: f64 = 0.000_001;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cause {
    NoVideo,
    NoTelemetry,
    StaleTelemetry,
    RecorderDrop,
}

impl Cause {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoVideo => "Sin vídeo en este intervalo",
            Self::NoTelemetry => "Intervalo sin telemetría",
            Self::StaleTelemetry => "Telemetría con más de 1 s de antigüedad",
            Self::RecorderDrop => "El grabador notificó fotogramas descartados",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Event {
    pub kind: Cause,
    pub start_s: f64,
    pub end_s: f64,
    #[serde(skip)]
    include_start: bool,
    #[serde(skip)]
    include_end: bool,
}

impl Event {
    pub fn active(self, time: f64) -> bool {
        (self.start_s < time || (self.include_start && self.start_s == time))
            && (time < self.end_s || (self.include_end && self.end_s == time))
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
pub(crate) struct Review {
    pub duration_s: f64,
    pub readable_clips: usize,
    pub unreadable_clips: usize,
    pub partial_clips: usize,
    pub estimated_clocks: usize,
    pub age_samples: usize,
    pub peak_age_ms: Option<f64>,
    pub dropped_pairs: Option<u64>,
    pub events_truncated: bool,
    pub(crate) events: Vec<Event>,
    #[serde(skip)]
    by_kind: [Vec<usize>; 4],
}

// A clip may temporarily cover another clip. Resolve ownership once per
// boundary, in the same order as Mission::clip_at, not once per frame.
struct Span {
    start: f64,
    end: f64,
    clip: usize,
}

#[derive(Clone, Copy)]
struct Reading<'a> {
    sample: &'a Sample,
    at: f64,
    through: f64,
    age: Option<f64>,
    present: bool,
    timing_only: bool,
    gap_before: bool,
}

impl<'a> Reading<'a> {
    fn new(row: &'a Sample, at: f64) -> Self {
        // The journal inserts all-empty rows to break a series. A zero value
        // or a legacy reading without link age is still a real observation.
        let present = row.link_age_ms.is_some()
            || row.battery.is_some()
            || row.batt_mv.is_some()
            || row.altitude.is_some()
            || row.speed.is_some()
            || row.gps.is_some()
            || row.sats.is_some()
            || row.yaw.is_some();
        Self {
            sample: row,
            at,
            through: at,
            age: row.link_age_ms,
            present,
            timing_only: false,
            gap_before: false,
        }
    }
}

fn readings(m: &Mission, spans: Vec<Span>) -> impl Iterator<Item = Reading<'_>> + '_ {
    let standalone = m.standalone.is_some() && !spans.is_empty();
    let breaks = m.frame_breaks();
    let duration = m.playback_duration();
    let mut frames = spans
        .into_iter()
        .flat_map(move |span| {
            let clip = &m.videos[span.clip];
            let rows = clip.frame_samples();
            let start = rows.partition_point(|s| clock_sum(clip.offset, s.time) < span.start);
            let end = rows.partition_point(|s| clock_sum(clip.offset, s.time) < span.end);
            let last = rows.last().map(|s| s.time);
            let tail = clip.tail_limit();
            rows[start..end].iter().enumerate().map(move |(i, row)| {
                let mut item = Reading::new(row, clock_sum(clip.offset, row.time));
                item.timing_only = !item.present && clip.recovered_without_snapshot(start + i);
                item.gap_before = breaks.get(start + i) == Some(&true);
                // A short final interval alone cannot prove that the last
                // measurement belongs to the last displayed image.
                if Some(row.time) == last
                    && span.end - item.at <= tail + EPS
                    && (span.end < duration - EPS || clip.verified_tail)
                {
                    item.through = span.end;
                }
                item
            })
        })
        .peekable();
    // Standalone samples are already a copy of the exact frame rows.
    let base = m.first();
    let rows = if standalone { &[][..] } else { &m.samples };
    let mut journal = rows
        .iter()
        .map(move |s| Reading::new(s, clock_sum(s.time, -base)))
        .peekable();
    std::iter::from_fn(move || match (frames.peek(), journal.peek()) {
        (Some(f), Some(j)) if (f.at - j.at).abs() <= EPS => {
            let mut row = frames.next()?;
            let other = journal.next()?;
            if !row.present {
                // Keep a simultaneous journal observation, including its
                // explicit empty markers, even on a recovered frame.
                row.sample = other.sample;
                row.timing_only = false;
            }
            row.present |= other.present;
            row.age = row.age.or(other.age);
            Some(row)
        }
        (Some(f), Some(j)) if j.at < f.at => journal.next(),
        (Some(_), _) => frames.next(),
        _ => journal.next(),
    })
}

/// Same relative clock, priority and empty markers as diagnostics. Exporters
/// must still allowlist fields, since Sample contains location data.
pub(super) fn merged_samples(m: &Mission) -> impl Iterator<Item = (f64, Sample)> + '_ {
    let spans = Review {
        duration_s: m.playback_duration(),
        ..Default::default()
    }
    .media(m);
    readings(m, spans).map(|row| {
        (
            row.at,
            Sample {
                time: row.at,
                link_age_ms: row.age,
                ..*row.sample
            },
        )
    })
}

impl Review {
    pub fn new(m: &Mission) -> Self {
        let duration_s = m.playback_duration();
        let mut r = Self {
            duration_s,
            ..Default::default()
        };
        let spans = r.media(m);
        // Only a gap bounded by two playable spans is a break in recording.
        // An absent camera, late start or early stop says nothing about a link.
        let gaps: Vec<_> = spans
            .windows(2)
            .filter_map(|pair| {
                let (start_s, end_s) = (pair[0].end, pair[1].start);
                (end_s - start_s >= 0.001 - EPS).then_some(Event {
                    kind: Cause::NoVideo,
                    start_s,
                    end_s,
                    include_start: true,
                    include_end: false,
                })
            })
            .take(MAX_EVENTS + 1)
            .collect();
        r.telemetry(readings(m, spans));
        r.events.extend(gaps);
        r.recorder(m);
        r.events.sort_by(|a, b| {
            a.start_s
                .total_cmp(&b.start_s)
                .then_with(|| a.end_s.total_cmp(&b.end_s))
        });
        r.events_truncated |= r.events.len() > MAX_EVENTS;
        r.events.truncate(MAX_EVENTS);
        for (index, event) in r.events.iter().enumerate() {
            r.by_kind[event.kind as usize].push(index);
        }
        r
    }

    pub(crate) fn events(&self) -> &[Event] {
        &self.events
    }

    #[cfg(test)]
    pub(super) fn has_video_gap(&self) -> bool {
        !self.by_kind[Cause::NoVideo as usize].is_empty()
    }

    // Intervals of one kind do not overlap. Search each series separately:
    // a short, expired warning must not hide a longer active interval.
    pub(crate) fn current_event(&self, time: f64) -> Option<&Event> {
        [
            Cause::RecorderDrop,
            Cause::StaleTelemetry,
            Cause::NoTelemetry,
            Cause::NoVideo,
        ]
        .into_iter()
        .find_map(|kind| {
            let indices = &self.by_kind[kind as usize];
            let n = indices.partition_point(|i| self.events[*i].start_s <= time);
            let e = &self.events[indices[n.checked_sub(1)?]];
            e.active(time).then_some(e)
        })
    }

    fn recorder(&mut self, m: &Mission) {
        // Clips may overlap. Keep the earliest notifications in a bounded
        // heap while still summing every clip's last known counter once.
        // Non-negative, finite timestamps sort in their unsigned bit order.
        let mut times = BinaryHeap::new();
        for clip in &m.videos {
            let Some(count) = clip.dropped_pairs else {
                continue;
            };
            self.dropped_pairs = Some(self.dropped_pairs.unwrap_or(0).saturating_add(count));
            for time in clip.recorder_drop_times() {
                if !(0.0..self.duration_s).contains(&time) {
                    continue;
                }
                let key = time.to_bits();
                if times.len() == MAX_EVENTS {
                    self.events_truncated = true;
                    if times.peek().is_some_and(|last| key >= *last) {
                        break;
                    }
                    times.pop();
                }
                times.push(key);
            }
        }
        self.events.extend(times.into_iter().map(|key| {
            let at = f64::from_bits(key);
            Event {
                kind: Cause::RecorderDrop,
                start_s: at,
                end_s: at,
                include_start: true,
                include_end: true,
            }
        }));
    }

    fn media(&mut self, m: &Mission) -> Vec<Span> {
        let mut boundaries = Vec::new();
        for (index, clip) in m.videos.iter().enumerate() {
            if clip.primary().is_none() {
                self.unreadable_clips += 1;
                continue;
            }
            self.readable_clips += 1;
            self.partial_clips += usize::from(clip.partial);
            self.estimated_clocks += usize::from(clip.estimated);
            let (start, end) = (clip.offset.max(0.), clip.end().min(self.duration_s));
            if end > start {
                boundaries.push((start, index, true));
                boundaries.push((end, index, false));
            }
        }
        boundaries.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut spans = Vec::new();
        let mut active = BTreeSet::new();
        let mut start = 0.;
        for (end, index, entering) in boundaries {
            if let Some(&clip) = active.last().filter(|_| end > start) {
                spans.push(Span { start, end, clip });
            }
            if entering {
                active.insert(index);
            } else {
                active.remove(&index);
            }
            start = end;
        }
        spans
    }

    fn telemetry<'a>(&mut self, rows: impl Iterator<Item = Reading<'a>>) {
        let mut covered: Option<f64> = None;
        let mut stale: Option<Event> = None;
        let mut blank = false;
        let mut recovered_start = false;
        let mut recovered_end = false;
        for row in rows {
            blank |= row.gap_before;
            if row.timing_only {
                // The recorder saw this image but the UI never sampled it.
                // Never advance coverage or consume a real journal cut.
                recovered_start |= row.at <= EPS;
                recovered_end |= row.through >= self.duration_s - EPS;
                continue;
            }
            if !row.present {
                blank = true;
                continue;
            }
            let gap = blank || covered.is_none_or(|last| row.at - last > MAX_GAP_S + EPS);
            let is_stale = row.age.is_some_and(|age| age > STALE_MS);
            if gap || !is_stale {
                if let Some(event) = stale.take() {
                    self.push(event);
                }
            }
            // Only forgive a short recovered edge beside an actual reading.
            // A session of entirely unsampled frames still has no telemetry.
            let short_lead =
                recovered_start && !blank && covered.is_none() && row.at <= MAX_GAP_S + EPS;
            if gap && !short_lead {
                self.missing(covered, Some(row.at));
            }
            if let Some(age) = row.age {
                self.age_samples += 1;
                self.peak_age_ms = Some(self.peak_age_ms.map_or(age, |max| max.max(age)));
            }
            if is_stale {
                stale
                    .get_or_insert(Event {
                        kind: Cause::StaleTelemetry,
                        start_s: row.at,
                        end_s: row.at,
                        include_start: true,
                        include_end: true,
                    })
                    .end_s = row.at;
            }
            blank = false;
            covered = Some(row.through.max(covered.unwrap_or(0.)));
        }
        if let Some(event) = stale {
            self.push(event);
        }
        let short_tail = recovered_end
            && !blank
            && covered.is_some_and(|last| self.duration_s - last <= MAX_GAP_S + EPS);
        if !short_tail {
            self.missing(covered, None);
        }
    }

    fn missing(&mut self, previous: Option<f64>, next: Option<f64>) {
        let start_s = previous.unwrap_or(0.);
        let end_s = next.unwrap_or(self.duration_s);
        if end_s - start_s >= 0.001 - EPS {
            self.push(Event {
                kind: Cause::NoTelemetry,
                start_s,
                end_s,
                include_start: previous.is_none(),
                include_end: next.is_none(),
            });
        }
    }

    fn push(&mut self, event: Event) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(event);
        } else {
            self.events_truncated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::history;
    use cometa_core::mp4::Writer;
    use std::{fs, path::Path};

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
                // A legacy reading without link age is still a measurement.
                battery: Some(0.),
                ..Default::default()
            });
        }
        let r = Review::new(&m);
        assert_eq!((r.age_samples, r.peak_age_ms), (5, Some(2000.)));
        assert!(!r.has_video_gap());
        use Cause::*;
        assert_eq!(
            r.events
                .iter()
                .map(|e| (e.kind, e.start_s, e.end_s))
                .collect::<Vec<_>>(),
            [
                (StaleTelemetry, 5., 6.),
                (NoTelemetry, 7., 15.),
                (StaleTelemetry, 15., 15.),
                (NoTelemetry, 15., 24.),
                (StaleTelemetry, 24., 24.)
            ]
        );
        assert!(m.reading_at(r.events[1].inspect()).is_none());
        assert_eq!(r.events[0].inspect(), 5.);
        assert!(r.current_event(7.).is_none());
        assert_eq!(r.current_event(15.).unwrap().kind, StaleTelemetry);
        assert_eq!(r.current_event(15.001).unwrap().kind, NoTelemetry);
        assert!(Review::new(&Mission::default()).events.is_empty());
    }

    #[test]
    fn blank_rows_mark_cuts_and_zeros_count_as_measurements() {
        let m = Mission {
            samples: [
                (0., None),
                (1., Some(0)),
                (2., None),
                (4., Some(4)),
                (5., None),
            ]
            .into_iter()
            .map(|(time, sats)| Sample {
                time,
                sats,
                ..Default::default()
            })
            .collect(),
            ..Default::default()
        };
        let r = Review::new(&m);
        assert_eq!(r.age_samples, 0);
        assert_eq!(r.events.len(), 3);
        for t in [0., 0.99, 2., 3., 4.5, 5.] {
            assert_eq!(r.current_event(t).unwrap().kind, Cause::NoTelemetry);
        }
        for t in [1., 4., -1., 5.01, f64::NAN] {
            assert!(r.current_event(t).is_none());
        }
    }

    const BASE: i64 = 1_791_794_520;

    fn record(root: &Path, offset: i64, rows: i64, peak: f64) {
        let dir = root.join(format!("video-20261012-0901{offset:02}-000"));
        fs::create_dir(&dir).unwrap();
        let mut writer = Writer::new(&dir.join("clean.mp4"), 96, 64).unwrap();
        let pixels = vec![40; 96 * 64 * 3];
        let mut meta = String::new();
        for n in 0..30 {
            let pts = (n * 1000 + 15) / 30;
            writer.append(&pixels, pts).unwrap();
            if n < rows {
                let row = serde_json::json!({
                    "pts_ms": pts,
                    "received_unix_ms": (BASE + offset) * 1000 + pts,
                    "rx_age_s": if n == 15 { peak } else { 0.02 }
                });
                meta.push_str(&format!("{row}\n"));
            }
        }
        writer.finish().unwrap();
        fs::write(dir.join("timeline.jsonl"), meta).unwrap();
    }

    #[test]
    fn recovered_images_keep_their_time_but_never_invent_an_observation_or_cut() {
        use crate::player::{subtitles, MissionPlayer};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        record(root, 0, 0, 0.);
        let mut meta = String::new();
        for n in 0..30 {
            let pts = (n * 1000 + 15) / 30;
            let mut row = serde_json::json!({
                "pts_ms": pts, "received_unix_ms": BASE * 1000 + pts
            });
            if matches!(n, 0 | 15 | 29) {
                row["recovered_without_snapshot"] = true.into();
            } else {
                row["rx_age_s"] = 0.02.into();
                row["altitude_m"] = 10.into();
                row["gps_lat_lon"] = serde_json::json!([42., 1.]);
            }
            meta.push_str(&format!("{row}\n"));
        }
        fs::write(root.join("video-20261012-090100-000/timeline.jsonl"), meta).unwrap();
        let mut solo = history(root).pop().unwrap();
        solo.attach(root);
        let p = MissionPlayer {
            shown_pts: Some(0.5),
            ..Default::default()
        };
        assert_eq!(solo.videos[0].frame_samples().len(), 30);
        assert_eq!(p.reading(&solo, 0.5), (None, false));
        assert!(solo.reading_at(0.5).unwrap().gps.is_none());
        let review = Review::new(&solo);
        assert_eq!(review.age_samples, 27);
        assert!(review.events.is_empty());
        let srt = subtitles::srt(&solo, 0, false).unwrap();
        assert!(srt.contains("--> 00:00:00,500"));
        assert!(srt.contains("00:00:00,533 -->"));

        let csv = root.join("independent.csv");
        fs::write(&csv, format!("ts,alt_m\n{BASE},5\n{},7\n", BASE + 1)).unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(p.reading(&m, 0.5), (None, false));
        assert!(Review::new(&m).events.is_empty());

        fs::remove_file(csv).unwrap();
        let simultaneous = Sample {
            time: BASE as f64 + 0.5,
            altitude: Some(41.),
            link_age_ms: Some(70.),
            ..Default::default()
        };
        let mut m = Mission {
            id: "flight-synthetic".into(),
            samples: m.samples,
            ..Default::default()
        };
        m.samples.insert(1, simultaneous);
        m.attach(root);
        assert_eq!(p.reading(&m, 0.5), (Some(simultaneous), false));
        let review = Review::new(&m);
        assert_eq!(review.age_samples, 28);
        assert_eq!(review.peak_age_ms, Some(70.));
        assert!(review.events.is_empty());
        assert!(subtitles::srt(&m, 0, false).unwrap().contains("41.0 m"));

        // A coincident journal marker is a real break, even on this frame.
        m.samples[1] = Sample {
            time: simultaneous.time,
            ..Default::default()
        };
        assert_eq!(
            Review::new(&m).current_event(0.5).unwrap().kind,
            Cause::NoTelemetry
        );
    }

    #[test]
    fn recovered_images_never_hide_long_gaps_or_sessions_without_any_readings() {
        let real = Sample {
            battery: Some(50.),
            ..Default::default()
        };
        let empty = Sample::default();
        for (end, first, last) in [
            (8, true, true),
            (8, false, true),
            (8, true, false),
            (1, false, false),
        ] {
            let mut r = Review {
                duration_s: f64::from(end),
                ..Default::default()
            };
            r.telemetry((0..=end).map(|i| {
                let observed = (first && i == 0) || (last && i == end);
                let mut row = Reading::new(if observed { &real } else { &empty }, f64::from(i));
                row.timing_only = !observed;
                row
            }));
            assert_eq!(r.events.len(), 1);
            let gap = r.events[0];
            assert_eq!(gap.kind, Cause::NoTelemetry);
            assert_eq!((gap.start_s, gap.end_s), (0., r.duration_s));
            assert_eq!(gap.active(0.), !first);
            assert_eq!(gap.active(r.duration_s), !last);
        }
    }

    #[test]
    fn recovery_flag_never_hides_readings_drops_or_legacy_empty_frames() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        record(root, 0, 0, 0.);
        let rows = [
            serde_json::json!({"pts_ms":0,"received_unix_ms":BASE*1000,"rx_age_s":0.02}),
            serde_json::json!({"pts_ms":33,"recovered_without_snapshot":true,"dropped_pairs":1}),
            serde_json::json!({"pts_ms":67,"recovered_without_snapshot":true,"rx_age_s":1.8}),
            serde_json::json!({"pts_ms":100,"recovered_without_snapshot":true,"battery":0}),
            serde_json::json!({"pts_ms":500}),
            serde_json::json!({"pts_ms":967,"rx_age_s":0.02}),
        ];
        fs::write(
            root.join("video-20261012-090100-000/timeline.jsonl"),
            rows.map(|row| row.to_string()).join("\n"),
        )
        .unwrap();
        let mut m = history(root).pop().unwrap();
        m.attach(root);
        let r = Review::new(&m);
        assert_eq!(r.age_samples, 3);
        assert_eq!(r.peak_age_ms, Some(1800.));
        assert_eq!(r.dropped_pairs, Some(1));
        assert_eq!(r.events.len(), 3);
        assert_eq!(r.current_event(0.033).unwrap().kind, Cause::RecorderDrop);
        assert_eq!(r.current_event(0.067).unwrap().kind, Cause::StaleTelemetry);
        let gap = r.current_event(0.5).unwrap();
        assert_eq!(gap.kind, Cause::NoTelemetry);
        assert_eq!(gap.start_s, 0.1);
        assert_eq!(merged_samples(&m).nth(3).unwrap().1.battery, Some(0.));
    }

    #[test]
    fn recorder_counts_pairs_once_and_ignores_invalid_rows_and_regressions() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Mission {
            samples: (0..=8)
                .map(|s| Sample {
                    time: (BASE + s) as f64,
                    battery: Some(84.),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let folder = |s| dir.path().join(format!("video-20261012-0901{s:02}-000"));
        let counters = |s: i64, data: &[(i64, u64)]| {
            let mut rows = String::new();
            for &(pts, count) in data {
                let row = serde_json::json!({
                    "pts_ms": pts, "received_unix_ms": (BASE + s) * 1000 + pts,
                    "battery": 84, "dropped_pairs": count
                });
                rows.push_str(&format!("{row}\n"));
            }
            fs::write(folder(s).join("timeline.jsonl"), rows).unwrap();
        };
        for s in [2, 6] {
            record(dir.path(), s, 30, 0.02);
            fs::copy(folder(s).join("clean.mp4"), folder(s).join("hud.mp4")).unwrap();
        }
        m.attach(dir.path());
        assert_eq!(Review::new(&m).dropped_pairs, None);
        counters(2, &[(0, 0), (967, 0)]);
        m.attach(dir.path());
        let zero = Review::new(&m);
        assert_eq!(zero.dropped_pairs, Some(0));
        assert!(zero.events.iter().all(|e| e.kind != Cause::RecorderDrop));

        counters(
            2,
            &[
                (0, 0),
                (100, 2),
                (100, 999),
                (50, 998),
                (200, 2),
                (300, 1),
                (400, 4),
                (967, 4),
                (5000, 997),
            ],
        );
        counters(6, &[(0, 5), (967, 5)]);
        m.attach(dir.path());
        assert!(m.videos[0].partial);
        let r = Review::new(&m);
        assert_eq!(r.dropped_pairs, Some(9));
        let times: Vec<_> = r
            .events
            .iter()
            .filter(|e| e.kind == Cause::RecorderDrop)
            .map(|e| e.inspect())
            .collect();
        assert_eq!(times, [2.1, 2.4, 6.]);
        assert_eq!(r.current_event(2.1).unwrap().kind, Cause::RecorderDrop);
        assert!(r.current_event(2.101).is_none());
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["dropped_pairs"], 9);
        assert_eq!(json["events"][0]["kind"], "recorder_drop");

        counters(6, &[(0, u64::MAX)]);
        m.attach(dir.path());
        assert_eq!(Review::new(&m).dropped_pairs, Some(u64::MAX));
    }

    #[test]
    fn truncated_recorder_detail_retains_the_final_counter() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("video-20261012-090102-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        let pixels = vec![40; 96 * 64 * 3];
        writer.append(&pixels, 0).unwrap();
        writer.append(&pixels, MAX_EVENTS as i64 + 2).unwrap();
        writer.finish().unwrap();
        let mut rows = String::new();
        for i in 0..=MAX_EVENTS {
            rows.push_str(&format!(
                "{{\"pts_ms\":{i},\"battery\":80,\"dropped_pairs\":{}}}\n",
                i + 1
            ));
        }
        fs::write(folder.join("timeline.jsonl"), rows).unwrap();
        let mut m = history(dir.path()).pop().unwrap();
        m.attach(dir.path());
        let review = Review::new(&m);
        assert!(review.events_truncated);
        assert_eq!(review.dropped_pairs, Some(MAX_EVENTS as u64 + 1));
        assert_eq!(review.events.len(), MAX_EVENTS);
        assert_eq!(review.events[0].start_s, 0.);
        assert_eq!(
            review.events.last().unwrap().start_s,
            (MAX_EVENTS - 1) as f64 / 1000.
        );
    }

    #[test]
    fn review_uses_visible_frames_and_only_interior_media_gaps() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2, 30, 2.4);
        record(dir.path(), 6, 30, 1.6);
        let mut m = Mission {
            samples: (0..=8)
                .map(|s| Sample {
                    time: (BASE + s) as f64,
                    link_age_ms: Some(if s == 4 { 1100. } else { 16. }),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        m.attach(dir.path());
        let r = Review::new(&m);
        assert_eq!(r.age_samples, 60 + 9 - 2);
        let merged: Vec<_> = merged_samples(&m).collect();
        assert_eq!(merged.len(), r.age_samples);
        assert!(merged.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(merged.iter().all(|(at, row)| *at == row.time));
        assert_eq!(
            merged.iter().find(|p| p.0 == 6.5).unwrap().1.link_age_ms,
            Some(1600.)
        );
        assert_eq!(r.peak_age_ms, Some(2400.));
        assert!(r.has_video_gap());
        assert_eq!(r.events.len(), 4);
        for t in [2.5, 4., 6.5] {
            assert_eq!(r.current_event(t).unwrap().kind, Cause::StaleTelemetry);
        }
        for t in [3., 4.5, 5.999] {
            assert_eq!(r.current_event(t).unwrap().kind, Cause::NoVideo);
        }
        for t in [0., 1., 6., 7.5, 8.] {
            assert!(r.current_event(t).is_none());
        }

        // As in the player, the later clip wins over a hidden recording.
        m.videos[1].offset = 2.;
        let r = Review::new(&m);
        assert_eq!(r.age_samples, 30 + 9 - 1);
        assert_eq!(r.peak_age_ms, Some(1600.));
    }

    #[test]
    fn fractional_journal_origin_keeps_gap_edges_and_export_on_the_same_clock() {
        let m = Mission {
            samples: [123, 923, 6323, 7723]
                .map(|ms| Sample {
                    time: (BASE * 1000 + ms) as f64 / 1000.,
                    altitude: Some(12.),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        let r = Review::new(&m);
        assert_eq!(r.duration_s, 7.6);
        assert_eq!(
            merged_samples(&m).map(|(at, _)| at).collect::<Vec<_>>(),
            [0., 0.8, 6.2, 7.6]
        );
        for at in [0.8, 6.2, 7.6] {
            assert!(r.current_event(at).is_none());
            assert!(m.reading_at(at).is_some());
        }
        for at in [0.8_f64.next_up(), 6.2_f64.next_down()] {
            assert_eq!(r.current_event(at).unwrap().kind, Cause::NoTelemetry);
            assert!(m.reading_at(at).is_none());
        }
    }

    #[test]
    fn fractional_clip_start_preserves_exact_drop_stale_and_whole_second_ticks() {
        use crate::player::{subtitles, MissionPlayer};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        let mut meta = String::new();
        for pts in [0, 33, 200, 400, 700, 900] {
            writer.append(&[80; 96 * 64 * 3], pts).unwrap();
            let mut row = serde_json::json!({
                "pts_ms": pts, "received_unix_ms": BASE * 1000 + 100 + pts,
                "dropped_pairs": u64::from(pts >= 200)
            });
            if pts != 33 && pts != 900 {
                row["rx_age_s"] = if pts == 700 { 1.7 } else { 0.1 }.into();
            }
            meta.push_str(&format!("{row}\n"));
        }
        writer.finish().unwrap();
        fs::write(folder.join("timeline.jsonl"), meta).unwrap();
        let csv = root.join("ticks.csv");
        fs::write(
            &csv,
            format!(
                "ts_ms,alt_m\n{},10\n{},12\n{},30\n",
                BASE * 1000,
                BASE * 1000 + 133,
                BASE * 1000 + 1000
            ),
        )
        .unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(m.videos[0].offset, 0.1);
        let r = Review::new(&m);
        for (tick, kind) in [(0.3_f64, Cause::RecorderDrop), (0.8, Cause::StaleTelemetry)] {
            assert_eq!(r.events.iter().filter(|e| e.kind == kind).count(), 1);
            assert_eq!(r.current_event(tick).unwrap().kind, kind);
            assert!(r.current_event(tick.next_down()).is_none());
            assert!(r.current_event(tick.next_up()).is_none());
        }
        let captions = subtitles::srt(&m, 0, false).unwrap();
        for (pts, tick, altitude) in [(1. / 30., 0.133, 12.), (0.9, 1., 30.)] {
            let p = MissionPlayer {
                shown_pts: Some(pts),
                ..Default::default()
            };
            let reading = p.reading(&m, tick).0.unwrap();
            assert_eq!(reading.altitude, Some(altitude));
            assert_eq!(m.reading_at(tick), Some(reading));
            assert!(captions.contains(&format!("{altitude:.1} m")), "{captions}");
        }
        assert!(merged_samples(&m).any(|(t, row)| t == 1. && row.altitude == Some(30.)));
    }

    #[test]
    fn a_final_frame_can_cover_the_end_without_extending_the_linked_journal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        record(root, 0, 30, 0.02);
        let csv = root.join("short.csv");
        fs::write(&csv, format!("ts,alt_m\n{BASE},5\n{BASE}.100,6\n")).unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(m.videos.len(), 1);
        assert!(Review::new(&m).current_event(0.99).is_none());
        assert!(m.reading_at(0.99).is_none(), "journal ended at 0.100");

        // A sparse last pair suggests a long hold. The MP4 contains another
        // image at 967 ms, so the 933 ms row cannot cover the end.
        let path = root.join("video-20261012-090100-000/timeline.jsonl");
        let rows = fs::read_to_string(&path).unwrap();
        let keep = rows.lines().take(23).chain(rows.lines().nth(28));
        fs::write(path, keep.collect::<Vec<_>>().join("\n")).unwrap();
        m.attach(root);
        assert_eq!(m.videos.len(), 1);
        let review = Review::new(&m);
        assert_eq!(review.current_event(0.99).unwrap().kind, Cause::NoTelemetry);

        // A genuine journal sample at the end can still provide coverage.
        fs::write(&csv, format!("ts,alt_m\n{BASE},5\n{},6\n", BASE + 1)).unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(m.videos.len(), 1);
        assert!(Review::new(&m).current_event(0.99).is_none());
        assert_eq!(m.reading_at(1.).unwrap().altitude, Some(6.));
    }

    #[test]
    fn standalone_does_not_duplicate_rows_or_invent_a_gap_on_the_last_frame() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2, 30, 0.03);
        record(dir.path(), 6, 15, 0.03);
        let mut both = history(dir.path());
        assert_eq!(both.len(), 2);
        for m in &mut both {
            m.attach(dir.path());
            let review = Review::new(m);
            assert_eq!(review.age_samples, m.samples.len());
            if m.first() == (BASE + 2) as f64 {
                assert_eq!(review.age_samples, 30);
                assert!(review.events.is_empty());
            } else {
                assert_eq!(review.age_samples, 15);
                assert_eq!(review.current_event(0.95).unwrap().kind, Cause::NoTelemetry);
            }
        }
    }

    #[test]
    fn detail_is_bounded_but_the_peak_covers_the_entire_session() {
        let m = Mission {
            samples: (0..=MAX_EVENTS)
                .map(|i| Sample {
                    time: 6. * i as f64,
                    link_age_ms: Some(if i == MAX_EVENTS { 3000. } else { 1001. }),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let r = Review::new(&m);
        assert_eq!(r.events.len(), MAX_EVENTS);
        assert!(r.events_truncated);
        assert_eq!(r.age_samples, MAX_EVENTS + 1);
        assert_eq!(r.peak_age_ms, Some(3000.));
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["events_truncated"], true);
        assert!(json.get("by_kind").is_none());
    }
}
