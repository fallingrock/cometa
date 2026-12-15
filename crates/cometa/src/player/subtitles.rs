//! Export one MP4's telemetry, on that track's presentation clock.
use super::{review::STALE_MS, share, Mission, Sample};
use crate::i18n::t;
use cometa_core::mp4_reader::{indexed_video_pts_s, last_video_pts_s, probe_duration_s};
use std::fmt::Write;

const BAD_TRACK: &str = "No se puede leer esta grabación";
const CHANGED: &str = "El vídeo ha cambiado. Vuelve a abrir la sesión.";
const NO_DATA: &str = "Sin datos";
const TOO_LARGE: &str = "Los subtítulos superan el tamaño permitido.";
const MAX_BYTES: usize = 32 * 1024 * 1024;
// Same tolerance for subtracting Unix timestamps as the player and review.
const EPS_S: f64 = 0.000_001;
pub(super) const MAX_DURATION_S: f64 = 360_000.;

#[derive(Default)]
struct FrameTiming {
    missing_ms: Vec<u64>,
    last_ms: Option<u64>,
    verified_tail: bool,
}

pub(super) fn srt(m: &Mission, clip_index: usize, hud: bool) -> Result<String, &'static str> {
    let clip = m.videos.get(clip_index).ok_or(BAD_TRACK)?;
    // Playback may fall back to another track. An exported sidecar must not.
    let track = if hud { &clip.hud } else { &clip.clean }
        .as_ref()
        .ok_or(BAD_TRACK)?;
    if !track.is_current() {
        return Err(CHANGED);
    }
    let Some(duration) = probe_duration_s(&track.path) else {
        return Err(if track.is_current() {
            BAD_TRACK
        } else {
            CHANGED
        });
    };
    if !track.duration.is_finite() || (track.duration - duration).abs() > 0.001 {
        return Err(CHANGED);
    }
    // Standalone mission samples are just a copy of the frame rows. They
    // cannot supply independent measurements in a gap in those same rows.
    let mission = if m.standalone.is_some() || !share::consistent_clock(m) {
        &[][..]
    } else {
        &m.samples
    };
    // Both views share the JSONL but can end on different images. Use the
    // selected MP4 only. Never shorten an independent journal to its last PTS.
    let mut timing = FrameTiming::default();
    if !clip.frame_samples().is_empty() {
        timing.missing_ms = indexed_video_pts_s(&track.path)
            .into_iter()
            .filter(|&pts| clip.frame_data(pts).is_none())
            .map(|pts| (pts * 1000.).round() as u64)
            .collect();
        if let Some(last) = last_video_pts_s(&track.path) {
            timing.last_ms = Some((last * 1000.).round() as u64);
            timing.verified_tail = duration - last <= clip.tail_limit() + EPS_S;
        }
    }
    let output = render_track(
        clip.frame_samples(),
        mission,
        m.first() + clip.offset,
        duration,
        timing,
    );
    if !track.is_current() {
        return Err(CHANGED);
    }
    output
}

#[derive(Clone, Copy)]
struct Cue {
    at_s: f64,
    start: u64,
    end: u64,
    empty: bool,
    // Explicit allowlist. Neither GPS, headings, identifiers nor absolute
    // timestamps can reach the output string.
    values: [Option<f64>; 4],
}

fn clock(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

// Estimate the normal hold from a bounded prefix. Do not leave a 30 fps
// reading on screen for a full second when the next frame is missing.
fn cadence(rows: &[Sample]) -> u64 {
    let mut gaps: Vec<_> = rows
        .windows(2)
        .take(63)
        .map(|w| ((w[1].time - w[0].time) * 1000.).round() as u64)
        .filter(|ms| (1..=1000).contains(ms))
        .collect();
    gaps.sort_unstable();
    gaps.get(gaps.len() / 2).copied().unwrap_or(1000)
}

fn cues(rows: &[Sample], origin: f64, duration: u64) -> impl Iterator<Item = Cue> + '_ {
    let period = cadence(rows);
    let millis = move |s: &Sample| ((s.time - origin) * 1000.).round();
    let mut ticks = rows.chunk_by(move |a, b| millis(a) == millis(b)).peekable();
    std::iter::from_fn(move || loop {
        let tick = ticks.next()?;
        let at = millis(&tick[0]);
        if !(0.0..duration as f64).contains(&at) {
            continue;
        }
        // A CSV can contain several readings within one SRT millisecond.
        // Prefer the first observation on the millisecond boundary (the
        // recorder's PTS grid). Otherwise keep the last reading as before.
        let row = tick
            .iter()
            .find(|s| (s.time - origin - at / 1000.).abs() <= EPS_S)
            .unwrap_or(&tick[tick.len() - 1]);
        let at_s = row.time - origin;
        if at_s < -EPS_S {
            continue;
        }
        let start = at as u64;
        let hold = match ticks.peek().map(|next| millis(&next[0])) {
            Some(next) if next <= at || !next.is_finite() => continue,
            Some(next) if next - at <= (period + period / 2) as f64 => (next - at) as u64,
            _ => period,
        };
        let end = (start + hold.min(1000)).min(duration);
        // Keep even empty rows until the merge. An explicit empty frame
        // ends any prior caption and blocks an overlapping journal value.
        return Some(Cue {
            at_s,
            start,
            end,
            empty: *row
                == Sample {
                    time: row.time,
                    ..Default::default()
                },
            values: share::measurements(*row),
        });
    })
}

fn render_track(
    frames: &[Sample],
    mission: &[Sample],
    origin: f64,
    duration: f64,
    timing: FrameTiming,
) -> Result<String, &'static str> {
    // Two-digit hours. Work is proportional to recorded samples, never to an
    // unchecked declared duration. Do not round the last cue past the MP4.
    if !origin.is_finite() || !(0.001..MAX_DURATION_S).contains(&duration) {
        return Err(BAD_TRACK);
    }
    let duration = (duration * 1000.).floor() as u64;
    let mut missing = timing.missing_ms.into_iter().peekable();
    let mut video = cues(frames, 0., duration)
        .take_while(|cue| timing.last_ms.is_none_or(|last| cue.start <= last))
        .map(|mut cue| {
            while missing.peek().is_some_and(|&pts| pts <= cue.start) {
                missing.next();
            }
            if let Some(last) = timing.last_ms {
                if cue.start == last && timing.verified_tail {
                    cue.end = duration;
                } else if cue.start < last {
                    cue.end = cue.end.min(last);
                }
            }
            if let Some(&next) = missing.peek() {
                cue.end = cue.end.min(next);
            }
            cue
        })
        .peekable();
    let mut fallback = cues(mission, origin, duration).peekable();
    let fields = [
        (t("Altitud"), 1, "m"),
        (t("Velocidad"), 1, "m/s"),
        (t("Batería"), 0, "%"),
        (t("Edad telemetría"), 0, "ms"),
    ];
    let mut output = String::new();
    let mut count = 0;
    let mut emit = |cue: Cue| {
        if cue.values.iter().all(Option::is_none) {
            return Ok(());
        }
        count += 1;
        write!(
            output,
            "{count}\r\n{} --> {}\r\n",
            clock(cue.start),
            clock(cue.end)
        )
        .unwrap();
        let mut shown = 0;
        for (value, (label, decimals, unit)) in cue.values.into_iter().zip(fields) {
            let Some(number) = value else { continue };
            output.push_str(match shown {
                0 => "",
                2 => "\r\n",
                _ => " · ",
            });
            write!(output, "{label} {number:.decimals$} {unit}").unwrap();
            shown += 1;
        }
        output.push_str("\r\n\r\n");
        if output.len() > MAX_BYTES {
            Err(TOO_LARGE)
        } else {
            Ok(())
        }
    };

    // Merge original measurements without interpolation. A real frame wins
    // on a tie. Only a reading at exactly that instant can supply the age
    // or stand in for a timestamp-only row, as in the review timeline.
    let mut current: Option<(Cue, bool)> = None;
    loop {
        let (cue, is_frame) = match (video.peek(), fallback.peek()) {
            (None, None) => break,
            (Some(f), Some(s)) if s.start == f.start => {
                let mut frame = video.next().unwrap();
                let row = fallback.next().unwrap();
                if (frame.at_s - row.at_s).abs() > EPS_S {
                    // They round to the same SRT tick, but this journal
                    // sample belongs to a different instant.
                    (frame, true)
                } else if frame.empty {
                    (
                        Cue {
                            end: frame.end.min(row.end),
                            ..row
                        },
                        false,
                    )
                } else {
                    if frame.values[3].is_none() {
                        frame.values[3] = row.values[3];
                        if frame.values[3].is_some_and(|ms| ms > STALE_MS) {
                            frame.values[..3].fill(None);
                        }
                    }
                    (frame, true)
                }
            }
            (Some(f), Some(s)) if s.start < f.start => (
                Cue {
                    end: s.end.min(f.start),
                    ..fallback.next().unwrap()
                },
                false,
            ),
            (Some(_), _) => (video.next().unwrap(), true),
            (None, Some(_)) => (fallback.next().unwrap(), false),
        };
        if let Some((previous, from_frame)) = &mut current {
            if cue.start < previous.end {
                continue;
            }
            // Readable updates at roughly 1 Hz, split immediately at a
            // dropout, source switch, or change in available measurements.
            if cue.start == previous.end
                && is_frame == *from_frame
                && cue.end - previous.start <= 1000
                // Keep complete one-second groups stable. In a short final
                // group, don't let an earlier value mask the final change.
                && !(is_frame && timing.last_ms == Some(cue.start)
                    && cue.end - previous.start < 1000 && previous.values != cue.values)
                && previous.values[3].is_some_and(|age| age > STALE_MS)
                    == cue.values[3].is_some_and(|age| age > STALE_MS)
                && previous.values.map(|v| v.is_some()) == cue.values.map(|v| v.is_some())
            {
                previous.end = cue.end;
                continue;
            }
            emit(*previous)?;
        }
        current = Some((cue, is_frame));
    }
    emit(current.ok_or(NO_DATA)?.0)?;
    if output.is_empty() {
        Err(NO_DATA)
    } else {
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::mp4::Writer;
    use std::fs;

    fn render(
        frames: &[Sample],
        mission: &[Sample],
        origin: f64,
        duration: f64,
    ) -> Result<String, &'static str> {
        render_track(frames, mission, origin, duration, FrameTiming::default())
    }

    fn sample(time: f64, altitude: f64) -> Sample {
        Sample {
            time,
            altitude: Some(altitude),
            gps: Some([40.623126, -3.640979]),
            yaw: Some(357.),
            ..Default::default()
        }
    }

    #[test]
    fn merge_uses_real_timestamps_skips_gaps_and_keeps_coordinates_private() {
        let clock_start = 1_791_794_535.25;
        let frames = [
            sample(0.2, 20.),
            sample(0.3, 21.),
            sample(1.3, 22.),
            sample(1.4, 23.),
        ];
        let mission = [
            sample(clock_start - 0.1, 999.),
            sample(clock_start, 10.),
            sample(clock_start + 0.2, 998.),
            sample(clock_start + 2.3, 11.),
        ];
        let output = render(&frames, &mission, clock_start, 2.4).unwrap();
        let intervals: Vec<_> = output.lines().filter(|l| l.contains("-->")).collect();
        assert_eq!(
            intervals,
            [
                "00:00:00,000 --> 00:00:00,200",
                "00:00:00,200 --> 00:00:00,400",
                "00:00:01,300 --> 00:00:01,500",
                "00:00:02,300 --> 00:00:02,400",
            ]
        );
        assert!(output.starts_with("1\r\n") && output.ends_with("\r\n\r\n"));
        for value in ["10.0 m", "20.0 m", "22.0 m", "11.0 m"] {
            assert!(output.contains(value));
        }
        for excluded in [
            "999.0", "998.0", "40.623", "-3.64", "357", "179179", "%", "m/s", "ms",
        ] {
            assert!(!output.contains(excluded));
        }
    }

    #[test]
    fn stale_or_empty_frames_end_captions_and_cannot_be_filled_from_a_journal() {
        let frames = [
            sample(0., 10.),
            Sample {
                time: 0.1,
                ..Default::default()
            },
            Sample {
                link_age_ms: Some(1700.),
                battery: Some(82.),
                speed: Some(19.),
                ..sample(0.2, 28.)
            },
            Sample {
                link_age_ms: Some(1000.),
                ..sample(0.3, 11.)
            },
        ];
        let journal = [sample(0.12, 62.), sample(0.2, 61.)];
        let text = render(&frames, &journal, 0., 0.4).unwrap();
        assert_eq!(text.matches("-->").count(), 3);
        assert!(text.contains("00:00:00,000 --> 00:00:00,100"));
        assert!(text.contains("00:00:00,200 --> 00:00:00,300"));
        assert!(text.contains("1700 ms") && text.contains("11.0 m"));
        for absent in ["62.0 m", "61.0 m", "28.0 m", "82 %", "19.0 m/s"] {
            assert!(!text.contains(absent));
        }
        assert_eq!(render(&[Sample::default()], &[], 0., 1.), Err(NO_DATA));
    }

    #[test]
    fn submillisecond_csv_rows_do_not_supply_false_frame_values_or_warnings() {
        use crate::player::{MissionPlayer, Review};
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("video-20261012-090115-000");
        fs::create_dir(&dir).unwrap();
        let mut writer = Writer::new(&dir.join("clean.mp4"), 96, 64).unwrap();
        let pixels = vec![14; 96 * 64 * 3];
        for pts in [0, 100, 200, 300] {
            writer.append(&pixels, pts).unwrap();
        }
        writer.finish().unwrap();
        fs::write(
            dir.join("timeline.jsonl"),
            r#"{"received_unix_ms":1791794535000,"pts_ms":0,"recovered_without_snapshot":true}
{"pts_ms":100,"altitude_m":33}
{"pts_ms":200,"recovered_without_snapshot":true}
{"pts_ms":300,"altitude_m":12}"#,
        )
        .unwrap();
        let csv = tmp.path().join("fractional.csv");
        // Only the 45 m observation coincides with a frame. Its later
        // neighbour must not win merely because it rounds to the same ms.
        for data in [
            "ts,alt_m,link_age_ms\n1791794535.0004,80,10\n1791794535.0996,90,1300\n1791794535.2,45,20\n1791794535.2004,99,40",
            "ts_ms,alt_m,link_age_ms\n1791794535000.4,80,10\n1791794535099.6,90,1300\n1791794535200,45,20\n1791794535200.4,99,40",
        ] {
            fs::write(&csv, data).unwrap();
            let mut m = Mission::csv(&csv).unwrap();
            assert_eq!(m.samples.len(), 4);
            m.attach(tmp.path());
            let mut p = MissionPlayer {
                shown_pts: Some(0.),
                ..Default::default()
            };
            assert_eq!(p.reading(&m, 0.), (None, false));
            p.shown_pts = Some(0.1);
            assert_eq!(p.reading(&m, 0.1).0.unwrap().altitude, Some(33.));
            assert!(Review::new(&m).current_event(0.1).is_none());
            p.shown_pts = Some(0.2);
            assert_eq!(p.reading(&m, 0.2).0.unwrap().altitude, Some(45.));
            let output = srt(&m, 0, false).unwrap();
            assert!(output.starts_with("1\r\n00:00:00,100 --> 00:00:00,200"));
            assert!(!output.contains("80.0 m"));
            assert!(!output.contains("1300 ms") && output.contains("33.0 m"));
            assert!(!output.contains("99.0 m") && output.contains("45.0 m"));
        }
        // Rounding a negative offset to -0 ms cannot bring a pre-clip
        // measurement into a video that has no frame metadata.
        assert_eq!(render(&[], &[sample(0.9996, 8.)], 1., 0.1), Err(NO_DATA));
    }

    #[test]
    fn simultaneous_measurements_use_the_same_priority_and_age_as_review() {
        let frames = [Sample::default(), sample(0.1, 33.)];
        let journal = [
            sample(0., 45.),
            Sample {
                link_age_ms: Some(1300.),
                ..sample(0.1, 99.)
            },
        ];
        let text = render(&frames, &journal, 0., 0.2).unwrap();
        assert!(text.contains("45.0 m") && text.contains("1300 ms"));
        assert!(!text.contains("33.0 m") && !text.contains("99.0 m"));
    }

    #[test]
    fn dense_rows_are_grouped_without_holding_fields_that_disappear() {
        let mut frames: Vec<_> = (0..900).map(|n| sample(n as f64 / 30., n as f64)).collect();
        let output = render(&frames, &[], 0., 30.).unwrap();
        assert_eq!(output.matches("-->").count(), 30);
        assert!(output.contains("00:00:29,000 --> 00:00:30,000"));
        let timing = FrameTiming {
            last_ms: Some(29_967),
            verified_tail: true,
            ..Default::default()
        };
        assert_eq!(render_track(&frames, &[], 0., 30., timing).unwrap(), output);
        frames[15].battery = Some(88.);
        let changed = render(&frames, &[], 0., 1.).unwrap();
        assert!(changed.contains("00:00:00,500 --> 00:00:00,533"));
        assert_eq!(changed.matches("88 %").count(), 1);
        assert_eq!(changed.matches("-->").count(), 3);
    }

    #[test]
    fn absent_fields_and_bad_clocks_do_not_produce_subtitles() {
        assert_eq!(clock(3_723_004), "01:02:03,004");
        for duration in [0., -1., 0.0001, f64::NAN, f64::INFINITY, f64::MAX] {
            assert_eq!(render(&[], &[], 0., duration), Err(BAD_TRACK));
        }
        assert_eq!(render(&[], &[], f64::NAN, 1.), Err(BAD_TRACK));
        let broken = [
            sample(f64::NAN, 1.),
            sample(0., f64::INFINITY),
            sample(0.5, 1e200),
            sample(1., 8.),
        ];
        assert_eq!(render(&broken, &[], 0., 1.), Err(NO_DATA));
        let valid = Sample {
            speed: Some(4.5),
            battery: Some(0.),
            link_age_ms: Some(32.),
            ..Default::default()
        };
        let output = render(&[valid], &[], 0., 0.125).unwrap();
        assert!(output.contains("00:00:00,000 --> 00:00:00,125"));
        for value in ["4.5 m/s", "0 %", "32 ms"] {
            assert!(output.contains(value));
        }
        assert_eq!(
            render(&[], &[sample(1., 4.)], 0., 3600.)
                .unwrap()
                .lines()
                .nth(1),
            Some("00:00:01,000 --> 00:00:02,000")
        );
    }

    #[test]
    fn paired_tracks_stop_at_their_own_final_image_even_with_overlapping_tails() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("video-20261012-090115-000");
        fs::create_dir(&dir).unwrap();
        // The HUD has another image inside the clean view's final 33 ms.
        // Duration alone would let that HUD-only reading onto the clean SRT.
        for (name, ticks) in [
            ("clean.mp4", &[0, 100, 200][..]),
            ("hud.mp4", &[0, 100, 200, 217][..]),
        ] {
            let mut writer = Writer::new(&dir.join(name), 96, 64).unwrap();
            for &pts in ticks {
                writer.append(&[14; 96 * 64 * 3], pts).unwrap();
            }
            writer.finish().unwrap();
        }
        fs::write(
            dir.join("timeline.jsonl"),
            r#"{"pts_ms":0,"altitude_m":15}
{"pts_ms":100,"altitude_m":15}
{"pts_ms":200,"altitude_m":22}
{"pts_ms":217,"altitude_m":37}"#,
        )
        .unwrap();
        let mut m = crate::mission::history(tmp.path()).pop().unwrap();
        m.attach(tmp.path());
        let clean = srt(&m, 0, false).unwrap();
        let hud = srt(&m, 0, true).unwrap();
        assert!(clean.contains("00:00:00,200 --> 00:00:00,233"), "{clean}");
        assert!(clean.contains("22.0 m") && !clean.contains("37.0 m"));
        assert!(hud.contains("00:00:00,217 --> 00:00:00,250"), "{hud}");
        assert!(hud.contains("37.0 m"));
    }

    #[test]
    fn selected_mp4_has_its_own_clock_duration_and_required_track() {
        let tmp = tempfile::tempdir().unwrap();
        let csv = tmp.path().join("private.csv");
        fs::write(
            &csv,
            "ts,alt_m\n1791794520,99\n1791794535,80\n1791794537,42\n",
        )
        .unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        let dir = tmp.path().join("video-20261012-090115-000");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("timeline.jsonl"),
            "{\"received_unix_ms\":1791794535000,\"pts_ms\":0,\"battery\":72}\n",
        )
        .unwrap();
        for (name, count) in [("clean.mp4", 90), ("hud.mp4", 30)] {
            let mut writer = Writer::new(&dir.join(name), 96, 64).unwrap();
            let pixels = vec![14; 96 * 64 * 3];
            for frame in 0..count {
                writer.append(&pixels, (frame * 1000 + 15) / 30).unwrap();
            }
            writer.finish().unwrap();
        }
        m.attach(tmp.path());
        assert_eq!(m.videos[0].offset, 15.);
        let clean = srt(&m, 0, false).unwrap();
        let hud = srt(&m, 0, true).unwrap();
        for output in [&clean, &hud] {
            // Only the first frame has metadata. No battery value may be
            // held across the next 29 frames, even on the shorter view.
            assert!(output.contains("00:00:00,000 --> 00:00:00,033"));
            assert!(output.contains("72 %"));
            assert!(!output.contains("99.0 m") && !output.contains("80.0 m"));
        }
        assert!(clean.contains("42.0 m") && !hud.contains("42.0 m"));
        assert_eq!(srt(&m, 1, false), Err(BAD_TRACK));
        // A different recording can have the same duration as the original.
        let path = dir.join("hud.mp4");
        let original_duration = probe_duration_s(&path).unwrap();
        let mut replacement = Writer::new(&path, 96, 64).unwrap();
        let pixels = vec![200; 96 * 64 * 3];
        for frame in 0..30 {
            replacement
                .append(&pixels, (frame * 1000 + 15) / 30)
                .unwrap();
        }
        replacement.finish().unwrap();
        assert_eq!(probe_duration_s(&path), Some(original_duration));
        assert_eq!(srt(&m, 0, true), Err(CHANGED));
        fs::remove_file(dir.join("hud.mp4")).unwrap();
        assert_eq!(srt(&m, 0, true), Err(CHANGED));
        m.attach(tmp.path());
        assert_eq!(srt(&m, 0, true), Err(BAD_TRACK));
        assert_eq!(srt(&m, 0, false).unwrap(), clean);
    }
}
