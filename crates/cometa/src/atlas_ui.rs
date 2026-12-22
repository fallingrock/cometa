//! Mission archive and manually downloaded, pan/zoomable WMS sheets.
use crate::missions_ui::{self, Card};
use crate::{
    mission::{self, Mission},
    player::Review,
};
use cometa_core::cred;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
};

/// What a selection brings from its thread.
struct Selection {
    mission: Mission,
    review: Arc<Review>,
    moved: Vec<PathBuf>,
    /// The folder of its report, when one is already there.
    report: Option<PathBuf>,
    detail: serde_json::Value,
}
enum SelectionFailure {
    Csv { path: PathBuf, stale: bool },
    StaleRecording(String),
}

/// A CSV identifies its readings by content. The directory determines which
/// recordings and photos can be attached when opening its History entry.
pub(crate) fn same_history_entry(a: &Mission, b: &Mission) -> bool {
    a.id == b.id
        && a.csv_path.as_deref().and_then(Path::parent)
            == b.csv_path.as_deref().and_then(Path::parent)
}

#[derive(Default)]
pub struct Center {
    pub refresh: bool,
    pub report: Option<PathBuf>,
    pub history: Vec<Arc<Mission>>,
    pub chosen: Option<Arc<Mission>>,
    pub(crate) review: Option<Arc<Review>>,
    loading: Option<JoinHandle<Vec<Mission>>>,
    selecting: Option<JoinHandle<Result<Selection, SelectionFailure>>>,
    /// Everything about the chosen flight, ready for the page.
    pub(crate) detail: Option<Arc<serde_json::Value>>,
    pub map: Map,
    imported: Vec<Arc<Mission>>,
    pub import_error: bool,
    pub stale_csv: bool,
    pub(crate) stale_recording: Option<String>,
    pub selection: u64,
    pub cursor_s: f64,
}
impl Center {
    pub fn new() -> Self {
        Self {
            refresh: true,
            map: Map::new(),
            ..Default::default()
        }
    }
    pub(crate) fn reading_history(&self) -> bool {
        self.refresh || self.loading.is_some()
    }
    pub fn is_loading(&self) -> bool {
        self.refresh || self.loading.is_some() || self.selecting.is_some()
    }

    pub fn clear_selection(&mut self) {
        self.chosen = None;
        self.review = None;
        self.detail = None;
        self.report = None;
        self.selecting = None;
        self.import_error = false;
        self.stale_csv = false;
        self.stale_recording = None;
        self.selection = self.selection.wrapping_add(1);
        self.cursor_s = 0.;
    }
    pub fn select_csv(&mut self, path: &Path) {
        self.read_csv(path.to_owned(), None);
    }
    pub fn choose(&mut self, m: Arc<Mission>) {
        if let Some(path) = &m.csv_path {
            // A history row identifies the imported contents, not whatever
            // happens to occupy its old path when the row is selected again.
            self.read_csv(path.clone(), Some(m.id.clone()));
        } else {
            self.select(move || Ok((Arc::unwrap_or_clone(m), Vec::new())));
        }
    }
    fn read_csv(&mut self, path: PathBuf, expected: Option<String>) {
        let previous = if expected.is_none() {
            self.history.clone()
        } else {
            Vec::new()
        };
        self.select(move || {
            let m = Mission::csv(&path)
                .filter(|m| expected.as_ref().is_none_or(|id| id == &m.id))
                .ok_or(SelectionFailure::Csv {
                    path,
                    stale: expected.is_some(),
                })?;
            // Only a new import can rediscover a moved file. Check matching
            // paths off the UI thread and keep inaccessible or live copies.
            let moved = previous
                .iter()
                .filter(|other| other.id == m.id && !same_history_entry(other, &m))
                .filter_map(|other| other.csv_path.as_ref())
                .filter(|old| matches!(old.try_exists(), Ok(false)))
                .cloned()
                .collect();
            Ok((m, moved))
        });
    }
    fn select(
        &mut self,
        read: impl FnOnce() -> Result<(Mission, Vec<PathBuf>), SelectionFailure> + Send + 'static,
    ) {
        self.clear_selection();
        let lent = format!("flight/{}/", self.selection);
        self.selecting = Some(std::thread::spawn(move || {
            let (mut m, moved) = read()?;
            m.attach(&cred::flights_dir());
            if m.standalone.is_some() && m.videos.is_empty() {
                return Err(SelectionFailure::StaleRecording(m.id));
            }
            // Analyze the immutable snapshot once on this worker. A discarded
            // selection cannot publish its review to a different mission.
            let review = Arc::new(Review::new(&m));
            m.card = Some(Card::of(&m).into());
            let detail = missions_ui::detail(&m, &review, &lent);
            let reports = cred::flights_dir();
            let folder = reports.join("reports").join(crate::report::report_id(&m));
            let report = crate::report::ReportFile::Pdf
                .open_target(&reports, &folder)
                .filter(|pdf| pdf.is_file())
                .map(|_| folder);
            Ok(Selection {
                mission: m,
                review,
                moved,
                report,
                detail,
            })
        }));
    }
    pub(crate) fn poll_selection(&mut self, ctx: &egui::Context) {
        if self.selecting.is_some() {
            self.poll(ctx);
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        if self.refresh && self.loading.is_none() {
            self.stale_recording = None;
            self.loading = Some(std::thread::spawn(|| {
                let root = cred::flights_dir();
                let mut list = mission::history(&root);
                missions_ui::index(&root, &mut list);
                list
            }));
            self.refresh = false;
        }
        if self.loading.as_ref().is_some_and(|j| j.is_finished()) {
            self.history = self
                .loading
                .take()
                .unwrap()
                .join()
                .unwrap_or_default()
                .into_iter()
                .map(Arc::new)
                .collect();
            // A scan started before the failed selection can still return
            // the obsolete row. Only a fresh scan may offer it again.
            if let Some(id) = &self.stale_recording {
                self.history.retain(|m| &m.id != id);
            }
            for entry in self.imported.iter().rev() {
                self.history
                    .retain(|other| !same_history_entry(other, entry));
                self.history.insert(0, entry.clone());
            }
            if let Some(active) = &self.chosen {
                if let Some(latest) = self.history.iter().find(|m| {
                    same_history_entry(m, active)
                        && m.standalone.is_none()
                        && m.last() != active.last()
                }) {
                    self.choose(latest.clone());
                }
            }
        }
        if self.selecting.as_ref().is_some_and(|j| j.is_finished()) {
            let result = self.selecting.take().unwrap().join();
            if let Ok(Ok(Selection {
                mission: m,
                review,
                moved,
                report,
                detail,
            })) = result
            {
                let m = Arc::new(m);
                if let Some(path) = m.csv_path.as_ref() {
                    let same = |other: &Arc<Mission>| {
                        same_history_entry(other, &m)
                            || other.csv_path.as_ref().is_some_and(|p| {
                                p == path || (other.id == m.id && moved.contains(p))
                            })
                    };
                    self.imported.retain(|other| !same(other));
                    let external = path.parent() != Some(cred::flights_dir().as_path());
                    if external {
                        self.imported.insert(0, m.clone());
                    }
                    let mut listed = false;
                    self.history.retain_mut(|other| {
                        if other.csv_path.as_ref() == Some(path) && other.id == m.id {
                            if external {
                                *other = m.clone();
                            }
                            listed = true;
                            true
                        } else {
                            !same(other)
                        }
                    });
                    if !listed {
                        self.history.insert(0, m.clone());
                    }
                }
                self.report = report;
                self.detail = Some(Arc::new(detail));
                self.chosen = Some(m);
                self.review = Some(review);
            } else if let Ok(Err(SelectionFailure::StaleRecording(id))) = result {
                self.history.retain(|m| m.id != id);
                self.stale_recording = Some(id);
            } else {
                self.import_error = true;
                if let Ok(Err(SelectionFailure::Csv { path, stale })) = result {
                    self.stale_csv = stale;
                    let keep = |m: &Arc<Mission>| m.csv_path.as_ref() != Some(&path);
                    self.imported.retain(keep);
                    self.history.retain(keep);
                }
            }
        }
        if self.is_loading() {
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
        }
    }
}

/// The folder of the maps and the official zones the mission archive shares.
#[derive(Default)]
pub struct Map {
    pub root: PathBuf,
    pub enaire: crate::enaire::Enaire,
}
impl Map {
    fn new() -> Self {
        Self {
            root: cred::config_dir().join("maps"),
            enaire: crate::enaire::Enaire::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finish(c: &mut Center) {
        let ctx = egui::Context::default();
        let start = std::time::Instant::now();
        while c.is_loading() {
            assert!(start.elapsed().as_secs() < 5);
            c.poll(&ctx);
            std::thread::yield_now();
        }
    }

    #[test]
    fn selecting_replaced_recording_requires_fresh_history_without_a_csv_error() {
        use std::fs;

        crate::app::isolated_home();
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        let write = |utc: i64, altitude: i32| {
            let row = serde_json::json!({
                "pts_ms": 0, "received_unix_ms": utc, "altitude_m": altitude,
            });
            fs::write(folder.join("timeline.jsonl"), format!("{row}\n")).unwrap();
        };
        let listed = || Arc::new(mission::history(root.path()).pop().unwrap());
        write(1_791_794_520_000, 5);
        let old = listed();
        let mut center = Center {
            history: vec![
                old.clone(),
                Arc::new(Mission {
                    id: "flight-other".into(),
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };

        write(1_791_880_920_000, 77);
        center.choose(old.clone());
        finish(&mut center);
        assert_eq!(center.stale_recording.as_ref(), Some(&old.id));
        assert!(!center.import_error && !center.stale_csv);
        assert!(center.chosen.is_none() && center.review.is_none());
        assert_eq!(center.history.len(), 1);
        assert_eq!(center.history[0].id, "flight-other");

        // A late result from an earlier scan must not resurrect the row.
        center.loading = Some(std::thread::spawn(move || vec![Arc::unwrap_or_clone(old)]));
        finish(&mut center);
        assert!(center.history.is_empty());

        let fresh = listed();
        center.history.push(fresh.clone());
        center.choose(fresh);
        finish(&mut center);
        assert!(center.stale_recording.is_none());
        let m = center.chosen.as_ref().unwrap();
        assert_eq!(m.first(), 1_791_880_920.);
        assert_eq!(m.samples[0].altitude, Some(77.));
        assert!(center.review.is_some());
    }

    fn entry(center: &Center, m: &Mission) -> Arc<Mission> {
        let found = center.history.iter().find(|e| same_history_entry(e, m));
        found.cloned().unwrap_or_else(|| Arc::new(m.clone()))
    }
    /// What the page does: back to the list, which reads again, and into the flight.
    fn reopen(center: &mut Center) {
        let active = center.chosen.clone().unwrap();
        center.clear_selection();
        center.refresh = true;
        finish(center);
        center.choose(entry(center, &active));
        finish(center);
    }

    #[test]
    fn selecting_changed_or_removed_csv_requires_explicit_reimport() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mismo nombre.csv");
        let mut center = Center::default();
        std::fs::write(&path, "ts,alt_m\n1791794520,10\n").unwrap();
        center.select_csv(&path);
        finish(&mut center);
        let first = center.history[0].clone();
        center.clear_selection();

        // Same path, timestamps and byte length, different mission.
        std::fs::write(&path, "ts,alt_m\n1791794520,99\n").unwrap();
        center.choose(first.clone());
        finish(&mut center);
        assert!(center.stale_csv && center.chosen.is_none());
        assert!(center.review.is_none());
        assert!(center.history.is_empty() && center.imported.is_empty());

        center.select_csv(&path);
        finish(&mut center);
        let latest = center.chosen.as_ref().unwrap();
        assert!(!center.stale_csv && !center.import_error);
        assert_ne!(latest.id, first.id);
        assert_eq!(latest.samples[0].altitude, Some(99.));
        assert_eq!(center.history.len(), 1);
        std::fs::remove_file(&path).unwrap();
        center.choose(center.history[0].clone());
        finish(&mut center);
        assert!(center.stale_csv && center.chosen.is_none());
        assert!(center.imported.is_empty() && center.history.is_empty());
    }

    #[test]
    fn reopening_a_flight_rechecks_added_removed_and_ambiguous_media() {
        use std::fs;

        crate::app::isolated_home();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Sesión 演示");
        fs::create_dir(&root).unwrap();
        let csv = root.join("Vuelo ñ.csv");
        fs::write(&csv, "ts,alt_m\n1791794520,10\n1791794521,11\n").unwrap();
        let mut center = Center::default();
        center.select_csv(&csv);
        finish(&mut center);
        center.cursor_s = 0.75;
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 0);

        // The archive scan cannot discover new media beside an imported
        // CSV. The selection worker must re-read that folder separately.
        let folder = root.join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        fs::write(
            folder.join("timeline.jsonl"),
            r#"{"pts_ms":0,"received_unix_ms":1791794519500,"altitude_m":42}"#,
        )
        .unwrap();
        let photo = chrono::DateTime::from_timestamp_millis(1_791_794_520_500)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("foto-%Y%m%d-%H%M%S-%3f.png")
            .to_string();
        image::RgbImage::new(4, 4).save(root.join(photo)).unwrap();
        center.report = Some(tmp.path().join("old-report"));
        let revision = center.selection;
        reopen(&mut center);
        assert_ne!(center.selection, revision);
        assert!(center.report.is_none());
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.chosen.as_ref().unwrap().photos.len(), 1);
        assert_eq!(center.imported[0].videos.len(), 1);

        // Same end timestamp, but neither file can own the media uniquely.
        let overlap = root.join("Otro.CSV");
        fs::write(&overlap, "ts,alt_m\n1791794520,9\n1791794521,8\n").unwrap();
        // Also scan this directory as History, without changing the shared
        // profile. The ambiguous MP4 must stay accessible independently.
        let refresh_archive = |center: &mut Center| {
            let archive = root.clone();
            let active = center.chosen.take().unwrap();
            center.clear_selection();
            center.loading = Some(std::thread::spawn(move || mission::history(&archive)));
            finish(center);
            center.choose(entry(center, &active));
            finish(center);
        };
        refresh_archive(&mut center);
        assert!(center.chosen.as_ref().unwrap().photos.is_empty());
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 0);
        let active = center.chosen.as_ref().unwrap();
        assert!(active.videos.is_empty() && active.photos.is_empty());
        assert_eq!(center.history.len(), 3);
        assert_eq!(
            center
                .history
                .iter()
                .filter(|m| m.standalone.is_some())
                .count(),
            1
        );
        let listed = center
            .history
            .iter()
            .find(|m| same_history_entry(m, active))
            .unwrap();
        assert!(listed.videos.is_empty() && listed.photos.is_empty());
        assert_eq!(center.imported.len(), 1);
        assert!(center.imported[0].videos.is_empty());

        fs::remove_file(overlap).unwrap();
        refresh_archive(&mut center);
        assert_eq!(center.history.len(), 1);
        assert!(center.history[0].standalone.is_none());
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.chosen.as_ref().unwrap().photos.len(), 1);
        fs::remove_dir_all(folder).unwrap();
        reopen(&mut center);
        assert!(center.chosen.as_ref().unwrap().videos.is_empty());
        assert_eq!(center.chosen.as_ref().unwrap().photos.len(), 1);

        fs::remove_file(csv).unwrap();
        reopen(&mut center);
        assert!(center.stale_csv && center.imported.is_empty());
        assert!(center.chosen.is_none() && center.review.is_none() && center.detail.is_none());
    }

    #[test]
    fn identical_csv_in_another_folder_does_not_hide_or_borrow_the_archived_video() {
        use std::fs;

        crate::app::isolated_home();
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("archive");
        let external = tmp.path().join("tarjeta");
        let folder = archive.join("video-20261012-090100-000");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(&external).unwrap();
        let csv = archive.join("vuelo.csv");
        fs::write(&csv, "ts,alt_m\n1791794520,10\n1791794521,11\n").unwrap();
        let copy = external.join("vuelo.csv");
        fs::copy(&csv, &copy).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        fs::write(
            folder.join("timeline.jsonl"),
            r#"{"pts_ms":0,"received_unix_ms":1791794520000,"altitude_m":42}"#,
        )
        .unwrap();
        let local = Arc::new(mission::history(&archive).pop().unwrap());
        let mut center = Center {
            history: vec![local.clone()],
            ..Default::default()
        };
        center.select_csv(&copy);
        finish(&mut center);
        let selected = center.chosen.as_ref().unwrap();
        assert_eq!(selected.id, local.id);
        assert!(!same_history_entry(selected, &local));
        assert!(selected.videos.is_empty());
        assert_eq!(center.history.len(), 2);

        // A refresh merges the archive with explicit imports. A second name
        // for the same CSV inside one directory still represents one entry.
        center.loading = Some(std::thread::spawn(move || mission::history(&archive)));
        finish(&mut center);
        assert_eq!(center.history.len(), 2);
        let alias = external.join("second.CSV");
        fs::copy(&copy, &alias).unwrap();
        center.select_csv(&alias);
        finish(&mut center);
        assert_eq!((center.history.len(), center.imported.len()), (2, 1));
        assert_eq!(center.imported[0].csv_path.as_ref(), Some(&alias));
        let retained = center
            .history
            .iter()
            .find(|row| same_history_entry(row, &local))
            .unwrap()
            .clone();
        center.choose(retained);
        finish(&mut center);
        let original = center.chosen.as_ref().unwrap();
        assert_eq!(original.csv_path.as_ref(), Some(&csv));
        let (clip, track) = original.clip_at(0., false).unwrap();
        assert_eq!(track.path, folder.join("clean.mp4"));
        assert_eq!(clip.frame_data(0.).unwrap().altitude, Some(42.));
        assert_eq!(center.history.len(), 2);
    }

    #[test]
    fn chart_history_imports_share_one_session_and_do_not_leak_a_previous_selection() {
        let mut center = Center::default();
        let root = std::env::temp_dir().join(format!("cometa-arch-{}", std::process::id()));
        let relative = Path::new("análisis").join("sesión 01.csv");
        let p = root.join(&relative);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let original = include_bytes!("../../../docs/examples/oaks.csv");
        std::fs::write(&p, original).unwrap();
        center.select_csv(&p);
        finish(&mut center);
        let id = center.chosen.as_ref().unwrap().id.clone();
        let review = center.review.as_ref().unwrap();
        assert_eq!(
            review.duration_s,
            center.chosen.as_ref().unwrap().playback_duration()
        );
        let check = |m: &Mission| {
            assert_eq!(m.id, id);
            assert_eq!(m.duration(), "04:32");
            assert_eq!(m.title(), "sesión 01.csv");
            let s = cometa_core::replay::sample_at(&m.samples, 194.).unwrap();
            assert_eq!(
                (s.altitude, s.battery, s.link_age_ms),
                (Some(26.8), Some(74.), Some(74.))
            );
        };
        check(center.chosen.as_ref().unwrap());
        let next = root.join("movida");
        std::fs::rename(p.parent().unwrap(), &next).unwrap();
        let moved = next.join("sesión 01.csv");
        center.select_csv(&moved);
        finish(&mut center);
        assert_eq!(center.history.len(), 1);
        assert_eq!(center.history[0].csv_path.as_deref(), Some(moved.as_path()));
        center.choose(center.history[0].clone());
        finish(&mut center);
        check(center.chosen.as_ref().unwrap());
        let other = root.join("sesión 01.csv");
        std::fs::write(&other, "ts,alt_m\n0,1\n1,2").unwrap();
        center.select_csv(&other);
        assert!(center.chosen.is_none());
        finish(&mut center);
        assert_eq!(center.history.len(), 2);
        assert_ne!(center.chosen.as_ref().unwrap().id, id);
        center.select_csv(&p);
        finish(&mut center);
        assert!(center.import_error && center.chosen.is_none());
        assert_eq!(std::fs::read(moved).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }
}
