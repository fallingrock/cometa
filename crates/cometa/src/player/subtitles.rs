//! Export one MP4's telemetry, on that track's presentation clock.
use super::{Mission, Sample};
use crate::i18n::t;
use cometa_core::mp4_reader::probe_duration_s;
use std::fmt::Write;

const BAD_TRACK: &str = "No se puede leer esta grabación";
const NO_DATA: &str = "Sin datos";
const TOO_LARGE: &str = "Los subtítulos superan el tamaño permitido.";
const MAX_BYTES: usize = 32 * 1024 * 1024;

pub(super) fn srt(m: &Mission, clip_index: usize, hud: bool) -> Result<String, &'static str> {
    let clip = m.videos.get(clip_index).ok_or(BAD_TRACK)?;
    // Playback may fall back to another track. An exported sidecar must not.
    let track = if hud { &clip.hud } else { &clip.clean }
        .as_ref()
        .ok_or(BAD_TRACK)?;
    let duration = probe_duration_s(&track.path).ok_or(BAD_TRACK)?;
    if !track.duration.is_finite() || (track.duration - duration).abs() > 0.001 {
        return Err(BAD_TRACK);
    }
    // Standalone mission samples are just a copy of the frame rows. They
    // cannot supply independent measurements in a gap in those same rows.
    let mission = if m.standalone.is_some() {
        &[][..]
    } else {
        &m.samples
    };
    render(
        clip.frame_samples(),
        mission,
        m.first() + clip.offset,
        duration,
    )
}

#[derive(Clone, Copy)]
struct Cue {
    start: u64,
    end: u64,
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
    rows.iter().enumerate().filter_map(move |(i, row)| {
        let at = millis(row);
        if !(0.0..duration as f64).contains(&at) {
            return None;
        }
        let start = at as u64;
        let hold = match rows.get(i + 1).map(millis) {
            Some(next) if next <= at || !next.is_finite() => return None,
            Some(next) if next - at <= (period + period / 2) as f64 => (next - at) as u64,
            _ => period,
        };
        let end = (start + hold.min(1000)).min(duration);
        let mut sample = *row;
        sample.sanitize();
        let values = [
            sample.altitude,
            sample.speed,
            sample.battery,
            sample.link_age_ms,
        ]
        .map(|v| v.filter(|n| n.abs() < 100_000_000.));
        values
            .iter()
            .any(Option::is_some)
            .then_some(Cue { start, end, values })
    })
}

fn render(
    frames: &[Sample],
    mission: &[Sample],
    origin: f64,
    duration: f64,
) -> Result<String, &'static str> {
    // Two-digit hours. Work is proportional to recorded samples, never to an
    // unchecked declared duration. Do not round the last cue past the MP4.
    if !origin.is_finite() || !(0.001..360_000.).contains(&duration) {
        return Err(BAD_TRACK);
    }
    let duration = (duration * 1000.).floor() as u64;
    let mut video = cues(frames, 0., duration).peekable();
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

    // Merge original measurements without interpolation. A frame wins on a
    // tie. A preceding CSV cue ends when a real frame becomes available.
    let mut current: Option<(Cue, bool)> = None;
    loop {
        let (cue, is_frame) = match (video.peek(), fallback.peek()) {
            (None, None) => break,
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
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::mp4::Writer;
    use std::fs;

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
    fn dense_rows_are_grouped_without_holding_fields_that_disappear() {
        let mut frames: Vec<_> = (0..900).map(|n| sample(n as f64 / 30., n as f64)).collect();
        let output = render(&frames, &[], 0., 30.).unwrap();
        assert_eq!(output.matches("-->").count(), 30);
        assert!(output.contains("00:00:29,000 --> 00:00:30,000"));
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
            assert!(output.contains("00:00:00,000 --> 00:00:01,000"));
            assert!(output.contains("72 %"));
            assert!(!output.contains("99.0 m") && !output.contains("80.0 m"));
        }
        assert!(clean.contains("42.0 m") && !hud.contains("42.0 m"));
        assert_eq!(srt(&m, 1, false), Err(BAD_TRACK));
        fs::remove_file(dir.join("hud.mp4")).unwrap();
        assert_eq!(srt(&m, 0, true), Err(BAD_TRACK));
        m.attach(tmp.path());
        assert_eq!(srt(&m, 0, true), Err(BAD_TRACK));
        assert_eq!(srt(&m, 0, false).unwrap(), clean);
    }
}
