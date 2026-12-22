//! Write a local, opt-in extract. Never serialize a Mission or ReplaySample:
//! they carry paths, timestamps and positions even when not shown on screen.
use super::{
    review::{merged_samples, Review, STALE_MS},
    subtitles, Mission, Sample,
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
};

const SOURCE_CHANGED: &str = "Los datos del vuelo han cambiado. Vuelve a abrir la sesión.";
const FAILED: &str = "No se pudo guardar el informe";
const BAD_CLOCK: &str = "Los tiempos de la sesión son incompatibles. Revisa el archivo original.";
const TOO_LARGE: &str = "El informe supera el tamaño permitido.";
const CONFLICT: &str = "El archivo ya existe o ha cambiado. Elige otro nombre.";
const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;
// This is the first Unix date recognised by mission::display. Check elapsed
// times, not absolute timestamps: a short flight crossing that date is fine.
const FIRST_DATE_S: f64 = 946_684_800.;

pub(super) fn consistent_clock(m: &Mission) -> bool {
    let start = m.first();
    let mut previous = start;
    m.samples.iter().all(|s| {
        // A nonzero relative origin can conceal a jump to an early Unix date.
        // A continuous clock crossing the date boundary remains unambiguous.
        let switched = previous < FIRST_DATE_S
            && s.time >= FIRST_DATE_S
            && s.time - previous >= subtitles::MAX_DURATION_S;
        previous = s.time;
        !switched && (0.0..FIRST_DATE_S).contains(&(s.time - start))
    })
}

/// Only current measurements may be shared. Legacy recordings without an
/// age still have valid readings. A stale age itself is useful in subtitles.
pub(super) fn measurements(mut sample: Sample) -> [Option<f64>; 4] {
    sample.sanitize();
    let age = sample.link_age_ms;
    let current = age.is_none_or(|ms| ms <= STALE_MS);
    [
        sample.altitude.filter(|_| current),
        sample.speed.filter(|_| current),
        sample.battery.filter(|_| current),
        age,
    ]
    .map(|v| v.filter(|n| n.abs() < 100_000_000.))
}

// Bound the serialized output as it is produced, including the event list.
struct JsonBuffer {
    bytes: Vec<u8>,
    limit: usize,
}

impl std::io::Write for JsonBuffer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > self.limit - self.bytes.len() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize)]
struct Extract<'a> {
    format: &'static str,
    review: &'a Review,
    #[serde(skip_serializing_if = "Option::is_none")]
    readings: Option<Vec<Reading>>,
}

#[derive(Serialize)]
struct Reading {
    elapsed_s: f64,
    altitude_m: Option<f64>,
    speed_m_s: Option<f64>,
    battery_pct: Option<f64>,
}

fn json(m: &Mission, review: &Review, details: bool) -> Result<String, &'static str> {
    // Both the summary and the optional readings contain elapsed times.
    // A corrupt CSV or journal starting with zero followed by Unix seconds
    // would otherwise expose the original date even with readings disabled.
    if !consistent_clock(m) || !(0.0..FIRST_DATE_S).contains(&review.duration_s) {
        return Err(BAD_CLOCK);
    }
    // At most one actual reading per second. Never synthesize rows across gaps.
    let readings = if details {
        let mut rows = Vec::new();
        let mut next = 0.;
        for (elapsed_s, sample) in merged_samples(m) {
            if elapsed_s < next {
                continue;
            }
            let [altitude_m, speed_m_s, battery_pct, _] = measurements(sample);
            if altitude_m.is_none() && speed_m_s.is_none() && battery_pct.is_none() {
                continue;
            }
            if rows.len() >= 100_000 {
                return Err("La sesión es demasiado larga para exportar las lecturas.");
            }
            rows.push(Reading {
                elapsed_s,
                altitude_m,
                speed_m_s,
                battery_pct,
            });
            next = elapsed_s.floor() + 1.;
        }
        Some(rows)
    } else {
        None
    };
    let extract = Extract {
        format: "cometa.review.v1",
        review,
        readings,
    };
    bounded_json(&extract, MAX_JSON_BYTES)
}

fn bounded_json(extract: &Extract<'_>, limit: usize) -> Result<String, &'static str> {
    let mut out = JsonBuffer {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer_pretty(&mut out, extract).map_err(|e| {
        if e.is_io() {
            TOO_LARGE
        } else {
            FAILED
        }
    })?;
    String::from_utf8(out.bytes).map_err(|_| FAILED)
}

pub(crate) enum Export {
    /// The review of the flight as JSON, with or without its readings.
    Summary { details: bool },
    /// The subtitles of one view of one clip.
    Subtitles { index: usize, hud: bool },
}

impl Export {
    pub(crate) fn extension(&self) -> &'static str {
        match self {
            Self::Summary { .. } => "json",
            Self::Subtitles { .. } => "srt",
        }
    }

    /// The name the save dialog starts with: it says nothing about the flight.
    pub(crate) fn file_name(&self) -> String {
        match self {
            Self::Summary { .. } => "cometa-review.json".to_owned(),
            Self::Subtitles { index, hud } => format!(
                "cometa-{:02}-{}.srt",
                index + 1,
                if *hud { "hud" } else { "clean" }
            ),
        }
    }
}

type ResultText = Result<(), &'static str>;

// A journal and an extract both end in .json. The native overwrite prompt
// cannot tell the user that replacing a journal removes a flight from History.
fn journal_path(path: &Path) -> bool {
    fn journal_name(path: &Path) -> bool {
        path.file_stem().is_some_and(|s| {
            s.to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("flight-")
        }) && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    }

    // Check both the chosen path and its target. A directory named missions
    // may itself point to a differently named folder on a removable drive.
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let protected = [path, resolved.as_path()].into_iter().any(|candidate| {
        journal_name(candidate)
            && candidate.parent().is_some_and(|parent| {
                parent
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("missions"))
                    || parent.canonicalize().ok().is_some_and(|actual| {
                        cometa_core::cred::flights_dir()
                            .join("missions")
                            .canonicalize()
                            .ok()
                            == Some(actual)
                    })
            })
    });
    protected
}

#[derive(Default)]
pub(crate) struct Share {
    job: Option<JoinHandle<ResultText>>,
    /// Where the running job writes.
    target: PathBuf,
    discard_result: bool,
    result: Option<ResultText>,
}

impl Share {
    pub(crate) fn reset(&mut self) {
        // A confirmed write owns its snapshot and may finish on its own.
        self.discard_result = self.job.is_some();
        self.result = None;
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn complete_write(&mut self) -> Option<Result<PathBuf, &'static str>> {
        let job = self.job.take()?;
        let result = job.join().unwrap_or(Err(FAILED));
        let previous = std::mem::take(&mut self.discard_result);
        self.result = (!previous).then_some(result);
        match result {
            Err(_) if previous => Some(Err("Falló la exportación del vuelo anterior.")),
            Ok(()) if previous => None,
            _ => Some(result.map(|()| std::mem::take(&mut self.target))),
        }
    }

    pub(crate) fn finish(&mut self) {
        self.complete_write();
    }

    pub(crate) fn poll(&mut self, same_session: bool) -> Option<Result<PathBuf, &'static str>> {
        if !same_session {
            self.reset();
        }
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            return self.complete_write();
        }
        None
    }

    /// Writes on its own thread, never over anything. One at a time.
    pub(crate) fn write(
        &mut self,
        what: Export,
        m: Arc<Mission>,
        review: Arc<Review>,
        path: PathBuf,
    ) {
        if self.busy() {
            return;
        }
        let ext = what.extension();
        self.result = None;
        // A picker may append the extension before returning. A complete
        // filename does not prove which file (if any) the user saw.
        let path = match path.extension() {
            Some(s) if s.eq_ignore_ascii_case(ext) => path,
            None if path.file_stem().is_some() => path.with_extension(ext),
            _ => {
                self.result = Some(Err("La extensión del archivo no coincide."));
                return;
            }
        };
        self.target = path.clone();
        let job = std::thread::Builder::new()
            .name("cometa-review-export".into())
            .spawn(move || {
                if journal_path(&path) {
                    return Err("Elige otro archivo para conservar el vuelo original.");
                }
                // Fail early for occupied paths, including dangling links.
                // Exclusive publication below handles a later collision.
                match path.symlink_metadata() {
                    Ok(_) => return Err(CONFLICT),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(_) => return Err(FAILED),
                }
                let content = match what {
                    Export::Summary { details } => json(&m, &review, details)?,
                    Export::Subtitles { index, hud } => subtitles::srt(&m, index, hud)?,
                };
                // A copy can finish while the native picker is open. An
                // appended journal ID may disown an otherwise matching clip.
                // The summary draws on every clip, an SRT only on its own.
                let current = match what {
                    Export::Summary { .. } => m.videos.iter().all(|c| c.timeline_file.is_current()),
                    Export::Subtitles { index, .. } => m
                        .videos
                        .get(index)
                        .is_some_and(|c| c.timeline_file.is_current()),
                };
                if !current || m.telemetry_file.as_ref().is_some_and(|f| !f.is_current()) {
                    return Err(SOURCE_CHANGED);
                }
                cometa_core::cred::create_text_exclusive(&path, &content).map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists
                        || path.symlink_metadata().is_ok()
                    {
                        CONFLICT
                    } else {
                        FAILED
                    }
                })
            });
        match job {
            Ok(j) => self.job = Some(j),
            Err(_) => self.result = Some(Err(FAILED)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_reject_mixed_clocks_without_rejecting_short_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("input.csv");
        for (header, end) in [("ts", 1_791_794_520_u64), ("ts_ms", 1_791_794_520_000)] {
            std::fs::write(&csv, format!("{header},alt_m\n0,10\n{end},11\n")).unwrap();
            let m = Mission::csv(&csv).unwrap();
            let r = Review::new(&m);
            for details in [false, true] {
                assert_eq!(json(&m, &r, details), Err(BAD_CLOCK));
            }
        }
        let journal = Mission {
            samples: [120., FIRST_DATE_S + 1.]
                .map(|time| Sample {
                    time,
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        assert_eq!(
            json(&journal, &Review::new(&journal), false),
            Err(BAD_CLOCK)
        );
        for start in [0., 1_791_794_520., FIRST_DATE_S - 1.] {
            let m = Mission {
                samples: [start, start + 2.]
                    .map(|time| Sample {
                        time,
                        altitude: Some(23.),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            };
            let text = json(&m, &Review::new(&m), true).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["review"]["duration_s"], 2.);
            assert_eq!(value["readings"][1]["elapsed_s"], 2.);
        }
    }

    #[test]
    fn empty_or_stale_rows_do_not_consume_the_seconds_actual_reading() {
        let m = Mission {
            samples: vec![
                Sample::default(),
                Sample {
                    time: 0.25,
                    altitude: Some(77.),
                    link_age_ms: Some(1001.),
                    ..Default::default()
                },
                Sample {
                    time: 0.5,
                    battery: Some(0.),
                    link_age_ms: Some(1000.),
                    ..Default::default()
                },
                Sample {
                    time: 1.,
                    speed: Some(88.),
                    link_age_ms: Some(4001.),
                    ..Default::default()
                },
                Sample {
                    time: 2.,
                    link_age_ms: Some(11.),
                    ..Default::default()
                },
                Sample {
                    time: 3.,
                    altitude: Some(0.),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let text = json(&m, &Review::new(&m), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let rows = value["readings"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["elapsed_s"], 0.5);
        assert_eq!(rows[0]["battery_pct"], 0.);
        assert_eq!(rows[1]["elapsed_s"], 3.);
        assert_eq!(rows[1]["altitude_m"], 0.);
    }

    #[test]
    fn byte_budget_covers_the_whole_json_including_the_summary() {
        let review = Review::default();
        let data = Extract {
            format: "cometa.review.v1",
            review: &review,
            readings: None,
        };
        let len = serde_json::to_string_pretty(&data).unwrap().len();
        assert_eq!(bounded_json(&data, len).unwrap().len(), len);
        assert_eq!(bounded_json(&data, len - 1), Err(TOO_LARGE));
    }

    #[test]
    fn failures_are_reported_if_the_panel_is_closed_but_never_left_on_another_flight() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("not-a-directory");
        std::fs::write(&blocked, b"sentinel").unwrap();
        for (same, expected) in [
            (false, "Falló la exportación del vuelo anterior."),
            (true, FAILED),
        ] {
            let mut panel = Share::default();
            panel.write(
                Export::Summary { details: false },
                Arc::default(),
                Arc::default(),
                blocked.join("result.json"),
            );
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut alert = None;
            while panel.job.is_some() {
                assert!(std::time::Instant::now() < end);
                alert = panel.poll(same);
                std::thread::yield_now();
            }
            assert_eq!(alert, Some(Err(expected)));
            assert_eq!(panel.result, same.then_some(Err(FAILED)));
        }
        assert_eq!(std::fs::read(&blocked).unwrap(), b"sentinel");
    }

    #[cfg(unix)]
    #[test]
    fn linked_journal_directory_still_protects_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("archive");
        let missions = dir.path().join("missions");
        std::fs::create_dir(&archive).unwrap();
        std::os::unix::fs::symlink(&archive, &missions).unwrap();
        let path = missions.join("flight-original.json");
        std::fs::write(&path, "original").unwrap();
        let mut panel = Share::default();
        panel.write(
            Export::Summary { details: false },
            Arc::default(),
            Arc::default(),
            path.clone(),
        );
        panel.finish();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
        assert_eq!(
            panel.result,
            Some(Err("Elige otro archivo para conservar el vuelo original."))
        );
    }

    #[test]
    fn switching_sessions_during_export_and_cancelling_do_not_leave_a_success_label() {
        let dir = tempfile::tempdir().unwrap();
        let m = Arc::new(Mission::default());
        let r = Arc::new(Review::new(&m));
        let mut panel = Share::default();
        let summary = || Export::Summary { details: false };
        let dest = dir.path().join("review.JSON");
        panel.write(summary(), m.clone(), r.clone(), dest.clone());
        panel.reset();
        panel.finish();
        assert!(dest.exists() && panel.result.is_none());
        panel.write(
            summary(),
            m.clone(),
            r.clone(),
            dir.path().join("second.json"),
        );
        panel.finish();
        assert_eq!(panel.result, Some(Ok(())));
        let second = Export::Subtitles {
            index: 1,
            hud: true,
        };
        assert_eq!(
            (second.file_name().as_str(), second.extension()),
            ("cometa-02-hud.srt", "srt")
        );
        assert_eq!(summary().file_name(), "cometa-review.json");
    }

    #[test]
    fn export_cannot_overwrite_a_flight_journal() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("missions");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("flight-original.json");
        std::fs::write(&path, "original").unwrap();
        let mut panel = Share::default();
        panel.write(
            Export::Summary { details: false },
            Arc::default(),
            Arc::default(),
            path.clone(),
        );
        panel.finish();
        assert_eq!(
            panel.result,
            Some(Err("Elige otro archivo para conservar el vuelo original."))
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
        assert!(!journal_path(&folder.join("cometa-review.json")));
    }

    #[test]
    fn a_missing_export_folder_is_not_recreated_after_selection() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("unmounted");
        let mut panel = Share::default();
        panel.write(
            Export::Summary { details: false },
            Arc::default(),
            Arc::default(),
            folder.join("flight.json"),
        );
        panel.finish();
        assert_eq!(panel.result, Some(Err(FAILED)));
        assert!(!folder.exists());
    }

    #[test]
    fn occupied_subtitle_path_is_preserved_before_reading_any_track() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing.SRT");
        std::fs::write(&path, "previous subtitles").unwrap();
        let mut panel = Share::default();
        panel.write(
            Export::Subtitles {
                index: 0,
                hud: false,
            },
            Arc::default(),
            Arc::default(),
            path.clone(),
        );
        panel.finish();
        assert_eq!(panel.result, Some(Err(CONFLICT)));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "previous subtitles");
    }

    #[test]
    fn original_sighting_survives_explicit_json_choice() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("avistamientos").join("session");
        std::fs::create_dir_all(&folder).unwrap();
        let dest = folder.join("001.json");
        let original =
            br#"{"id":1,"model":"DeepForest","session":"session","ts":"2026-01-21 11:25:01"}"#;
        std::fs::write(&dest, original).unwrap();
        let mut panel = Share::default();
        panel.write(
            Export::Summary { details: false },
            Arc::default(),
            Arc::default(),
            dest.clone(),
        );
        panel.finish();
        assert_eq!(std::fs::read(dest).unwrap(), original);
        assert_eq!(panel.result, Some(Err(CONFLICT)));
    }

    #[test]
    fn a_new_file_between_confirmation_and_poll_survives() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("cometa-review.json");
        let mut panel = Share::default();
        // Another program creates the destination between the dialog and the write.
        std::fs::write(&dest, "other program").unwrap();
        panel.write(
            Export::Summary { details: false },
            Arc::default(),
            Arc::default(),
            dest.clone(),
        );
        panel.finish();
        assert_eq!(std::fs::read_to_string(dest).unwrap(), "other program");
        assert_eq!(panel.result, Some(Err(CONFLICT)));
    }

    #[test]
    fn implicit_and_explicit_extensions_never_allow_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("Resum de vol 演示");
        let mut panel = Share::default();
        let mut save = |path: PathBuf| {
            panel.write(
                Export::Summary { details: false },
                Arc::default(),
                Arc::default(),
                path,
            );
            panel.finish();
            panel.result.unwrap()
        };
        assert_eq!(save(stem.clone()), Ok(()));
        let file = stem.with_extension("json");
        assert!(!stem.exists());
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("cometa.review.v1"));
        std::fs::write(&file, b"keep").unwrap();
        assert_eq!(save(stem), Err(CONFLICT));
        assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        assert_eq!(save(file.clone()), Err(CONFLICT));
        assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    fn confirm_after_change(
        m: &Mission,
        what: Export,
        destination: &Path,
        change: impl FnOnce(),
    ) -> ResultText {
        let mut panel = Share::default();
        let m = Arc::new(m.clone());
        let review = Arc::new(Review::new(&m));
        // The files change while the save dialog is still open.
        change();
        panel.write(what, m, review, destination.to_owned());
        panel.finish();
        let result = panel.result.unwrap();
        assert_eq!(destination.exists(), result.is_ok());
        result
    }

    #[test]
    fn changing_telemetry_while_choosing_a_name_requires_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let csv = root.join("original.csv");
        let text = "\u{feff}ts,alt_m\n1791794520,10\n1791794522,12\n";
        std::fs::write(&csv, text).unwrap();
        let m = Mission::csv(&csv).unwrap();
        let output = root.join("result.json");
        let save = |m: &Mission, edit: &str| {
            confirm_after_change(m, Export::Summary { details: true }, &output, || {
                std::fs::write(&csv, edit).unwrap();
            })
        };
        assert_eq!(save(&m, &text.replace(",12", ",34")), Err(SOURCE_CHANGED));
        let m = Mission::csv(&csv).unwrap();
        assert_eq!(save(&m, &text.replace(",12", ",34")), Ok(()));
        assert!(std::fs::read_to_string(&output).unwrap().contains("34.0"));

        std::fs::remove_file(csv).unwrap();
        let folder = root.join("missions");
        std::fs::create_dir(&folder).unwrap();
        let journal = folder.join("flight-original.json");
        let mut recorded = m;
        recorded.id = "flight-original".into();
        std::fs::write(&journal, serde_json::to_vec(&recorded).unwrap()).unwrap();
        let flight = crate::mission::history(root).pop().unwrap();
        let path = root.join("summary.json");
        assert_eq!(
            confirm_after_change(&flight, Export::Summary { details: false }, &path, || {
                std::fs::remove_file(journal).unwrap();
            }),
            Err(SOURCE_CHANGED)
        );
    }

    #[test]
    fn new_missing_or_edited_frame_rows_invalidate_only_dependent_exports() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = root.join("video-20261012-090100-000");
        let b = root.join("video-20261012-090102-000");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&a.join("clean.mp4"), 96, 64).unwrap();
        for pts in [0, 1000, 1100] {
            writer.append(&[14; 96 * 64 * 3], pts).unwrap();
        }
        writer.finish().unwrap();
        let timeline = a.join("timeline.jsonl");
        let mut legacy = crate::mission::history(root).pop().unwrap();
        legacy.attach(root);
        assert!(legacy.videos[0].timeline_file.is_current());
        let row = |t| format!("{{\"pts_ms\":0,\"received_unix_ms\":{t},\"altitude_m\":12}}\n");
        let summary = || Export::Summary { details: false };
        let report = root.join("summary.json");
        assert_eq!(
            confirm_after_change(&legacy, summary(), &report, || {
                std::fs::write(&timeline, row(1791794520000_u64)).unwrap();
            }),
            Err(SOURCE_CHANGED)
        );
        std::fs::copy(a.join("clean.mp4"), b.join("clean.mp4")).unwrap();
        let other = b.join("timeline.jsonl");
        let original = row(1791794522000_u64);
        std::fs::write(&other, &original).unwrap();
        let csv = root.join("flight.csv");
        std::fs::write(
            &csv,
            "ts,alt_m\n1791794520,10\n1791794522,12\n1791794524,14\n",
        )
        .unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(m.videos.len(), 2);
        // Same length and modification time. A metadata-only check would pass.
        let modified = other.metadata().unwrap().modified().unwrap();
        assert_eq!(
            confirm_after_change(&m, summary(), &report, || {
                std::fs::write(&other, original.replace(":12}", ":99}")).unwrap();
                std::fs::File::options()
                    .write(true)
                    .open(&other)
                    .unwrap()
                    .set_modified(modified)
                    .unwrap();
            }),
            Err(SOURCE_CHANGED)
        );
        let srt = |index| Export::Subtitles { index, hud: false };
        assert_eq!(
            confirm_after_change(&m, srt(0), &root.join("first.srt"), || {}),
            Ok(())
        );
        assert_eq!(
            confirm_after_change(&m, srt(1), &root.join("second.srt"), || {}),
            Err(SOURCE_CHANGED)
        );
        std::fs::write(&other, original).unwrap();
        assert_eq!(
            confirm_after_change(&m, summary(), &report, || {
                std::fs::remove_file(&timeline).unwrap();
            }),
            Err(SOURCE_CHANGED)
        );
    }

    #[test]
    fn a_late_journal_claim_keeps_other_flights_out_of_json_and_subtitles() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("video-20261012-090100-000");
        std::fs::create_dir(&folder).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("hud.mp4"), 96, 64).unwrap();
        for pts in [0, 1000, 1100] {
            writer.append(&[14; 96 * 64 * 3], pts).unwrap();
        }
        writer.finish().unwrap();
        let csv = root.join("flight.csv");
        std::fs::write(&csv, "ts,alt_m\n1791794520,10\n1791794522,12\n").unwrap();
        let sidecar = folder.join("timeline.jsonl");
        let first = r#"{"pts_ms":0,"received_unix_ms":1791794520000}"#;
        let legacy = r#"{"pts_ms":1000,"altitude_m":777.7}"#;
        std::fs::write(&sidecar, format!("{first}\n{legacy}\n")).unwrap();
        let mut m = Mission::csv(&csv).unwrap();
        m.attach(root);
        assert_eq!(m.videos.len(), 1);
        assert!(json(&m, &Review::new(&m), true).unwrap().contains("777.7"));
        assert!(subtitles::srt(&m, 0, true).unwrap().contains("777.7"));
        let later = r#"{"pts_ms":1000,"journal_id":"flight-other","altitude_m":777.7}"#;
        let initial = std::fs::read(&sidecar).unwrap();
        for (export, name) in [
            (Export::Summary { details: false }, "summary.json"),
            (Export::Summary { details: true }, "detailed.json"),
            (
                Export::Subtitles {
                    index: 0,
                    hud: true,
                },
                "hud.srt",
            ),
        ] {
            std::fs::write(&sidecar, &initial).unwrap();
            assert_eq!(
                confirm_after_change(&m, export, &root.join(name), || {
                    std::fs::write(&sidecar, format!("{first}\n{later}\n")).unwrap();
                }),
                Err(SOURCE_CHANGED)
            );
        }
        m.attach(root);
        assert!(m.videos.is_empty());
        assert!(subtitles::srt(&m, 0, true).is_err());
        let report = json(&m, &Review::new(&m), true).unwrap();
        assert!(report.contains("12.0"));
        assert!(!report.contains("777.7") && !report.contains("flight-other"));
    }

    #[test]
    fn export_preserves_unrelated_files_and_finishes_before_exit() {
        let dir = tempfile::tempdir().unwrap();
        let m = Arc::new(Mission::default());
        let review = Arc::new(Review::new(&m));
        let mut panel = Share::default();
        let summary = || Export::Summary { details: false };
        let csv = dir.path().join("input.csv");
        std::fs::write(&csv, "original").unwrap();
        panel.write(summary(), m.clone(), review.clone(), csv.clone());
        assert!(panel.result.unwrap().is_err());
        assert_eq!(std::fs::read_to_string(csv).unwrap(), "original");
        let path = dir.path().join("review.json");
        panel.write(summary(), m, review, path.clone());
        panel.finish();
        assert_eq!(panel.result, Some(Ok(())));
        let result: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(result["format"], "cometa.review.v1");
    }

    #[test]
    #[ignore = "requires scripts/replay-fixture.py via COMETA_REPLAY"]
    fn export_fixture() {
        use crate::player::subtitle_track;

        let input = std::path::PathBuf::from(std::env::var_os("COMETA_REPLAY").unwrap());
        let mut m = Mission::csv(&input).unwrap();
        m.attach(input.parent().unwrap());
        // Synthetic identifying data, including a position during the video gap
        // where readings come from the CSV.
        m.source = "private-test-source".into();
        m.id = "private-test-id".into();
        m.samples[12].gps = Some([41.12345, 2.56789]);
        m.samples[12].sats = Some(9);
        assert_eq!(m.reading_at(12.).unwrap().gps, Some([41.12345, 2.56789]));
        let r = Arc::new(Review::new(&m));
        assert_eq!(r.events().len(), 1);
        assert_eq!(r.events()[0].inspect(), 12.5);
        // A conflicting CSV row must not replace the first frame of clip 2.
        let mut conflict = m.clone();
        conflict.samples[15].altitude = Some(998.);
        let detail = json(&conflict, &r, true).unwrap();
        let v: serde_json::Value = serde_json::from_str(&detail).unwrap();
        assert_eq!(v["readings"][15]["elapsed_s"], 15.);
        assert_eq!(v["readings"][15]["altitude_m"], 15.);
        assert_eq!(subtitle_track(&m, 3., false), Some((0, false)));
        assert_eq!(subtitle_track(&m, 12.5, true), None);
        assert_eq!(subtitle_track(&m, 18., true), Some((1, true)));
        let m = Arc::new(m);
        let dir = tempfile::tempdir().unwrap();
        let out = std::env::var_os("COMETA_REVIEW_OUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dir.path().join("review"));
        std::fs::create_dir(&out).unwrap();
        let mut panel = Share::default();
        let mut write = |what: Export, path: std::path::PathBuf| {
            panel.write(what, m.clone(), r.clone(), path);
            panel.finish();
            panel.result.unwrap()
        };
        let summary = |details| Export::Summary { details };
        let clean = || Export::Subtitles {
            index: 0,
            hud: false,
        };
        let hud = || Export::Subtitles {
            index: 1,
            hud: true,
        };
        // Keep the four canonical outputs for verify_flight_review.py.
        for (what, name) in [
            (summary(false), "review"),
            (summary(true), "readings"),
            (clean(), "clean-01"),
            (hud(), "hud-02"),
        ] {
            let path = out.join(name).with_extension(what.extension());
            assert_eq!(write(what, out.join(name)), Ok(()), "{name}");
            let s = std::fs::read_to_string(&path).unwrap();
            assert!(!s.contains("17917945") && !s.contains("test flight") && !s.contains("gps"));
            if path.extension().is_some_and(|e| e == "srt") {
                assert!(s.contains("00:00:00,000 -->"));
                assert!(s.contains(" --> 00:00:10,000"));
            } else {
                let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                assert_eq!(v["review"]["events"][0]["kind"], "no_video");
                assert_eq!(v.get("readings").is_some(), name == "readings");
            }
        }
        // A Unicode name without an extension that another writer has taken:
        // it is kept, and a free name gets the same subtitles.
        let stem = dir.path().join("Vídeo de prova 演示");
        let occupied = stem.with_extension("srt");
        std::fs::write(&occupied, b"keep").unwrap();
        assert_eq!(write(clean(), stem.clone()), Err(CONFLICT));
        assert!(!stem.exists());
        let retry = dir.path().join("Vídeo de prova 演示 2");
        assert_eq!(write(hud(), retry.clone()), Ok(()));
        assert_eq!(std::fs::read(&occupied).unwrap(), b"keep");
        assert_eq!(
            std::fs::read(retry.with_extension("srt")).unwrap(),
            std::fs::read(out.join("hud-02.srt")).unwrap()
        );
    }

    #[test]
    fn both_modes_omit_identity_absolute_times_locations_and_paths() {
        let mut m = Mission {
            id: "sensitive".into(),
            source: "sensitive".into(),
            csv_path: Some("sensitive.csv".into()),
            ..Default::default()
        };
        for time in [0., 0.4, 1., 19.] {
            m.samples.push(Sample {
                time: 1791794520. + time,
                gps: Some([41.12345, 2.56789]),
                altitude: Some(97.25),
                speed: Some(3.),
                battery: Some(99.),
                ..Default::default()
            });
        }
        let r = Review::new(&m);
        for details in [false, true] {
            let text = json(&m, &r, details).unwrap();
            for private in [
                "sensitive",
                "17917945",
                "41.12345",
                "2.56789",
                "gps",
                "csv",
                "path",
                "yaw",
                "sats",
            ] {
                assert!(!text.contains(private), "{private}");
            }
            assert_eq!(text.contains("97.25"), details);
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            if details {
                assert_eq!(v["readings"].as_array().unwrap().len(), 3);
                assert_eq!(v["readings"][2]["elapsed_s"], 19.);
            } else {
                assert!(v.get("readings").is_none());
            }
        }
    }

    #[test]
    fn volume_aliases_are_respected_and_a_retry_never_clobbers() {
        // APFS and NTFS volumes can differ in case and Unicode equivalence.
        // Ask this directory which names denote the existing file.
        for (picked, resolved) in [
            ("Café 演示", "Café 演示.json"),
            ("Cafe\u{301} 演示", "Cafe\u{301} 演示.json"),
            ("CAFÉ 演示.JSON", "CAFÉ 演示.JSON"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let original = dir.path().join("Café 演示.json");
            std::fs::write(&original, b"sentinel").unwrap();
            let before = original.metadata().unwrap();
            let destination = dir.path().join(resolved);
            let alias = destination.try_exists().unwrap();
            let mut panel = Share::default();
            let mut save = |name: &str| {
                panel.write(
                    Export::Summary { details: false },
                    Arc::default(),
                    Arc::default(),
                    dir.path().join(name),
                );
                panel.finish();
                panel.result.unwrap()
            };
            if !alias {
                assert_eq!(save(picked), Ok(()));
                let text = std::fs::read_to_string(&destination).unwrap();
                assert!(text.contains("cometa.review.v1"));
            }
            assert_eq!(save(picked), Err(CONFLICT));
            assert_eq!(save("Café 演示 2"), Ok(()));
            let retry = dir.path().join("Café 演示 2.json");
            assert!(std::fs::read_to_string(retry)
                .unwrap()
                .contains("cometa.review.v1"));
            assert_eq!(std::fs::read(&original).unwrap(), b"sentinel");
            let after = original.metadata().unwrap();
            assert_eq!(after.modified().unwrap(), before.modified().unwrap());
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                assert_eq!(after.ino(), before.ino());
            }
            assert_eq!(
                dir.path().read_dir().unwrap().count(),
                if alias { 2 } else { 3 }
            );
        }
    }
}
