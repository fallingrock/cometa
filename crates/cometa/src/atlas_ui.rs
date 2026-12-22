//! Mission archive and manually downloaded, pan/zoomable WMS sheets.
use crate::{
    mission::{self, Mission},
    player::Review,
};
use cometa_core::{
    atlas::{self, Point},
    cred,
};
use egui::TextureHandle;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
};

type Selection = (Mission, Vec<Thumb>, Arc<Review>, Vec<PathBuf>);
enum SelectionFailure {
    Csv { path: PathBuf, stale: bool },
    StaleRecording(String),
}
type Thumb = Option<(PathBuf, egui::ColorImage)>;

/// A CSV identifies its readings by content. The directory determines which
/// recordings and photos can be attached when opening its History entry.
pub(crate) fn same_history_entry(a: &Mission, b: &Mission) -> bool {
    a.id == b.id
        && a.csv_path.as_deref().and_then(Path::parent)
            == b.csv_path.as_deref().and_then(Path::parent)
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Page {
    #[default]
    History,
    Map,
    Player,
    Charts,
}

/// A point on the selected recording. Never add it to the live drone marks,
/// which also drive navigation and flight planning.
#[derive(Clone, Copy)]
pub(crate) struct ReplayCursor {
    projected: Point,
    elapsed: f64,
}

#[derive(Default)]
pub struct Center {
    pub page: Page,
    pub refresh: bool,
    pub report: Option<PathBuf>,
    pub history: Vec<Arc<Mission>>,
    pub(crate) library_view: crate::missions_ui::LibraryView,
    pub chosen: Option<Arc<Mission>>,
    pub(crate) review: Option<Arc<Review>>,
    loading: Option<JoinHandle<Vec<Mission>>>,
    selecting: Option<JoinHandle<Result<Selection, SelectionFailure>>>,
    reloading: Option<(Arc<Mission>, f64)>,
    pub photos: Vec<(PathBuf, TextureHandle)>,
    pub message: String,
    pub map: Map,
    pub following: bool,
    imported: Vec<Arc<Mission>>,
    pub import_error: bool,
    pub stale_csv: bool,
    pub(crate) stale_recording: Option<String>,
    cleared: bool,
    pub selection: u64,
    pub cursor_s: f64,
    pub charts: crate::missions_ui::charts::Charts,
}
impl Center {
    pub fn new() -> Self {
        Self {
            refresh: true,
            map: Map::new(),
            ..Default::default()
        }
    }
    pub fn is_loading(&self) -> bool {
        self.refresh || self.loading.is_some() || self.selecting.is_some()
    }

    fn recording(&self) -> Option<&Mission> {
        self.chosen
            .as_deref()
            .filter(|m| !self.following && !m.samples.is_empty())
    }

    /// A simulation can be running in the background while an unrelated
    /// flight is being reviewed. Never label the simulator origin as its home.
    pub(crate) fn hide_demo_marks(&self, demo: bool) -> bool {
        demo && !self.following && self.chosen.is_some()
    }

    pub(crate) fn replay_cursor(&self) -> Option<ReplayCursor> {
        let mut sample = self.recording()?.reading_at(self.cursor_s)?;
        sample.sanitize();
        Some(ReplayCursor {
            projected: atlas::project(sample.gps?),
            elapsed: self.cursor_s,
        })
    }

    pub(crate) fn center_replay_cursor(&mut self) -> bool {
        let Some(cursor) = self.replay_cursor() else {
            return false;
        };
        self.map.center_on(cursor);
        true
    }

    pub fn clear_selection(&mut self) {
        self.following = false;
        self.chosen = None;
        self.review = None;
        self.photos.clear();
        self.selecting = None;
        self.reloading = None;
        self.import_error = false;
        self.stale_csv = false;
        self.stale_recording = None;
        self.cleared = true;
        self.selection = self.selection.wrapping_add(1);
        self.cursor_s = 0.;
        self.charts = Default::default();
    }
    /// Manual refresh must reconsider media ownership even when journal
    /// timestamps have not changed. Automatic report completion only needs
    /// to refresh the list and keeps its newly published links.
    pub(crate) fn refresh_history(&mut self) {
        self.refresh = true;
        self.report = None;
        if self.following {
            return;
        }
        let previous = self
            .chosen
            .take()
            .map(|m| (m, self.cursor_s))
            .or_else(|| self.reloading.take());
        if let Some(previous) = previous {
            self.clear_selection();
            self.reloading = Some(previous);
        }
    }

    pub fn select_csv(&mut self, path: &Path) {
        self.page = Page::Charts;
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
        self.selecting = Some(std::thread::spawn(move || {
            let (mut m, moved) = read()?;
            m.attach(&cred::flights_dir());
            if m.standalone.is_some() && m.videos.is_empty() {
                return Err(SelectionFailure::StaleRecording(m.id));
            }
            let thumbs = m
                .photos
                .iter()
                .take(24)
                .map(|p| {
                    let frame = crate::models::open_image(&p.path).ok()?;
                    let rgb = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb)?;
                    let thumb = image::DynamicImage::ImageRgb8(rgb)
                        .resize_to_fill(260, 146, image::imageops::FilterType::Triangle)
                        .into_rgb8();
                    Some((
                        p.path.clone(),
                        egui::ColorImage::from_rgb([260, 146], &thumb),
                    ))
                })
                .collect();
            // Analyze the immutable snapshot once on this worker. A discarded
            // selection cannot publish its review to a different mission.
            let review = Arc::new(Review::new(&m));
            Ok((m, thumbs, review, moved))
        }));
    }
    pub(crate) fn poll_selection(&mut self, ctx: &egui::Context) {
        if self.selecting.is_some() {
            self.poll(ctx);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if self.refresh && self.loading.is_none() {
            self.stale_recording = None;
            self.loading = Some(std::thread::spawn(
                || mission::history(&cred::flights_dir()),
            ));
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
            // A scan already in flight at the click may still return the old
            // catalogue. Wait for the requested scan. A newer selection or
            // transition to live has already cleared the reload request.
            if !self.refresh && self.selecting.is_none() {
                if let Some((old, cursor)) = self.reloading.take() {
                    if let Some(latest) = self.history.iter().find(|m| same_history_entry(m, &old))
                    {
                        // A replaced standalone must still pass the original
                        // stamp check before it can inherit a playback cursor.
                        self.choose(if old.standalone.is_some() {
                            old.clone()
                        } else {
                            latest.clone()
                        });
                        self.reloading = Some((old, cursor));
                    } else if old.csv_path.is_some() {
                        self.import_error = true;
                        self.stale_csv = true;
                    }
                }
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
            if self.page != Page::Map
                && !self.cleared
                && !self.following
                && self.chosen.is_none()
                && self.selecting.is_none()
            {
                if let Some(m) = self.history.first() {
                    self.choose(m.clone());
                }
            }
        }
        if self.selecting.as_ref().is_some_and(|j| j.is_finished()) {
            let result = self.selecting.take().unwrap().join();
            let reloading = self.reloading.take();
            if let Ok(Ok((m, thumbs, review, moved))) = result {
                if let Some((old, cursor)) = reloading {
                    // A newly attached clip can precede the journal. Keep the
                    // same instant even when the playback origin moves.
                    self.cursor_s =
                        (cursor + (old.first() - m.first())).clamp(0., m.playback_duration());
                }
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
                self.cleared = false;
                self.photos = thumbs
                    .into_iter()
                    .flatten()
                    .map(|(path, img)| {
                        (
                            path,
                            ctx.load_texture("mission-photo", img, egui::TextureOptions::LINEAR),
                        )
                    })
                    .collect();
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

/// Where the mission archive is looking, and the official zones it shares.
#[derive(Default)]
pub struct Map {
    pub center: Point,
    pub frame_track: bool,
    pub span: f64,
    pub root: PathBuf,
    pub enaire: crate::enaire::Enaire,
}
impl Map {
    fn center_on(&mut self, cursor: ReplayCursor) {
        self.frame_track = false;
        self.center = cursor.projected;
        self.span = self.span.clamp(60., 800.);
    }

    fn new() -> Self {
        Self {
            center: atlas::packs::Area::gps(-9.65, 35.6, 4.6, 44.1).center(),
            frame_track: false,
            span: 2_350_000.,
            root: cred::config_dir().join("maps"),
            enaire: crate::enaire::Enaire::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay_map() -> Center {
        let mut center = Center::default();
        let sample = |time, gps| cometa_core::replay::ReplaySample {
            time,
            gps,
            ..Default::default()
        };
        center.chosen = Some(Arc::new(Mission {
            samples: vec![
                sample(100., Some([10., 20.])),
                sample(102., Some([12., 22.])),
                sample(103., None),
                sample(104., Some([14., 24.])),
                sample(112., Some([15., 25.])),
            ],
            ..Default::default()
        }));
        center.cursor_s = 1.;
        center.map.span = 3_000.;
        center.map.frame_track = true;
        center
    }

    #[test]
    fn replay_cursor_shares_the_timeline_without_bridging_missing_gps_or_following_live() {
        let mut center = replay_map();
        let cursor = center.replay_cursor().unwrap();
        assert_eq!(cursor.elapsed, 1.);
        assert_eq!(cursor.projected, atlas::project([11., 21.]));
        assert!(center.center_replay_cursor());
        assert_eq!(center.map.center, cursor.projected);
        assert!(!center.map.frame_track);
        assert_eq!(center.map.span, 800.);
        for at in [-1., 2.5, 3., 3.5, 8., 13., f64::NAN] {
            center.cursor_s = at;
            assert!(center.replay_cursor().is_none());
            assert!(!center.center_replay_cursor());
            assert_eq!(center.map.center, cursor.projected);
        }
        center.cursor_s = 12.;
        assert_eq!(
            center.replay_cursor().unwrap().projected,
            atlas::project([15., 25.])
        );
        center.following = true;
        assert!(center.replay_cursor().is_none());
        assert!(!center.center_replay_cursor());
        center.clear_selection();
        assert!(center.replay_cursor().is_none());
    }

    #[test]
    fn replay_cursor_ignores_invalid_and_stale_fixes() {
        let mut center = replay_map();
        center.cursor_s = 0.;
        for (gps, sats, age) in [
            ([0., 0.], None, None),
            ([91., 5.], None, None),
            ([10., f64::NAN], None, None),
            ([10., 20.], Some(0), None),
            ([10., 20.], Some(8), Some(1_001.)),
            ([10., 20.], Some(8), Some(4_001.)),
        ] {
            let first = &mut Arc::make_mut(center.chosen.as_mut().unwrap()).samples[0];
            first.gps = Some(gps);
            first.sats = sats;
            first.link_age_ms = age;
            assert!(center.replay_cursor().is_none());
        }
    }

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
    fn manual_refresh_rechecks_added_removed_and_ambiguous_media_without_moving_the_cursor() {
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
        center.refresh_history();
        assert_ne!(center.selection, revision);
        assert!(center.chosen.is_none() && center.review.is_none() && center.report.is_none());
        finish(&mut center);
        assert_eq!(center.cursor_s, 1.25);
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.photos.len(), 1);
        assert_eq!(center.imported[0].videos.len(), 1);

        // Same end timestamp, but neither file can own the media uniquely.
        let overlap = root.join("Otro.CSV");
        fs::write(&overlap, "ts,alt_m\n1791794520,9\n1791794521,8\n").unwrap();
        // Also scan this directory as History, without changing the shared
        // profile. The ambiguous MP4 must stay accessible independently.
        let refresh_archive = |center: &mut Center| {
            let archive = root.clone();
            center.refresh_history();
            center.refresh = false;
            center.loading = Some(std::thread::spawn(move || mission::history(&archive)));
            finish(center);
        };
        refresh_archive(&mut center);
        assert_eq!(center.cursor_s, 0.75);
        assert!(center.photos.is_empty());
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
        assert_eq!(center.cursor_s, 1.25);
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.photos.len(), 1);
        fs::remove_dir_all(folder).unwrap();
        center.cursor_s = 0.1;
        center.refresh_history();
        finish(&mut center);
        assert_eq!(center.cursor_s, 0.);
        assert!(center.chosen.as_ref().unwrap().videos.is_empty());
        assert_eq!(center.photos.len(), 1);

        fs::remove_file(csv).unwrap();
        center.refresh_history();
        finish(&mut center);
        assert!(center.stale_csv && center.imported.is_empty());
        assert!(center.chosen.is_none() && center.review.is_none() && center.photos.is_empty());
    }

    #[test]
    fn manual_refresh_never_overrides_a_newer_selection_or_live_following() {
        crate::app::isolated_home();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("primero.csv");
        let next = dir.path().join("segundo.csv");
        std::fs::write(&first, "ts,alt_m\n0,1\n2,2").unwrap();
        std::fs::write(&next, "ts,alt_m\n0,88\n1,89").unwrap();
        let mut center = Center::default();
        center.select_csv(&first);
        finish(&mut center);
        center.cursor_s = 1.5;
        center.refresh_history();
        center.poll(&egui::Context::default());
        center.select_csv(&next);
        finish(&mut center);
        assert_eq!(
            center.chosen.as_ref().unwrap().csv_path.as_ref(),
            Some(&next)
        );
        assert_eq!(center.cursor_s, 0.);
        center.refresh_history();
        center.clear_selection();
        center.following = true;
        finish(&mut center);
        assert!(center.following && center.chosen.is_none());
        assert!(center.review.is_none() && center.reloading.is_none());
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
