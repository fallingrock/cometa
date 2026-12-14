//! Local mission journal. Flight and media writes never wait on the UI.
use crate::{app::CometaApp, record};
use chrono::{DateTime, Local, NaiveDateTime};
use cometa_core::{
    atlas::{self, Point},
    cred,
    session::Stage,
    sightings::{clean_pos, Sighting},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Instant,
};

use cometa_core::replay;
mod clips;
pub(crate) use clips::Track;
use clips::{Clip, Recording};
pub use cometa_core::replay::ReplaySample as Sample;

#[derive(Clone)]
pub struct Photo {
    pub path: PathBuf,
    pub gps: Option<Point>,
    pub model: String,
    pub confidence: Option<f64>,
    pub time: f64,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Mission {
    pub id: String,
    pub source: String,
    pub samples: Vec<Sample>,
    #[serde(skip)]
    pub photos: Vec<Photo>,
    #[serde(skip)]
    pub videos: Vec<Clip>,
    #[serde(skip)]
    pub standalone: Option<Recording>,
    #[serde(skip)]
    pub csv_path: Option<PathBuf>,
    #[serde(skip)]
    pub skipped: usize,
}

fn timestamp() -> f64 {
    Local::now().timestamp_millis() as f64 / 1000.
}
fn pos(a: Option<f64>, b: Option<f64>) -> Option<Point> {
    let (a, b) = clean_pos(a.zip(b));
    Some([a?, b?])
}
fn local_time(s: &str, fmt: &str) -> Option<f64> {
    Some(
        NaiveDateTime::parse_from_str(s, fmt)
            .ok()?
            .and_local_timezone(Local)
            .earliest()?
            .timestamp_millis() as f64
            / 1000.,
    )
}
pub fn display(time: f64) -> String {
    if time < 946_684_800. {
        return cometa_core::telemetry::fmt_clock(Some(time));
    }
    DateTime::from_timestamp_millis((time * 1000.) as i64)
        .map(|d| {
            d.with_timezone(&Local)
                .format("%d.%m.%Y  %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}
/// Round once so a timestamp such as 1.001 cannot be shown as 1.000, and a
/// carried fraction updates the seconds, minutes and hours together.
pub(crate) fn dt_text_ms(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0. {
        return "—".into();
    }
    let ms = (seconds * 1000.).round() as u64;
    let clock = cometa_core::telemetry::fmt_clock(Some((ms / 1000) as f64));
    format!("{clock}.{:03}", ms % 1000)
}

/// Compact labels for history, chart ticks and map pins.
pub fn dt_text(seconds: f64) -> String {
    let mut text = dt_text_ms(seconds);
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    text
}

impl Mission {
    pub fn title(&self) -> String {
        self.csv_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| display(self.first()))
    }
    pub fn first(&self) -> f64 {
        self.standalone
            .as_ref()
            .map_or_else(|| self.samples.first().map_or(0., |s| s.time), |r| r.start)
    }
    pub fn last(&self) -> f64 {
        self.samples.last().map_or_else(|| self.first(), |s| s.time)
    }
    pub fn sightings(&self) -> usize {
        self.photos
            .iter()
            .filter(|f| f.confidence.is_some())
            .count()
    }
    pub fn max_alt(&self) -> Option<f64> {
        self.samples
            .iter()
            .filter_map(|s| s.altitude)
            .reduce(f64::max)
    }
    pub fn min_battery(&self) -> Option<f64> {
        self.samples
            .iter()
            .filter_map(|s| s.battery)
            .reduce(f64::min)
    }
    pub fn max_speed(&self) -> Option<f64> {
        self.samples.iter().filter_map(|s| s.speed).reduce(f64::max)
    }
    pub fn duration(&self) -> String {
        if self.standalone.is_some() && self.videos.is_empty() {
            return "—".into();
        }
        dt_text(self.playback_duration())
    }
    pub fn segments(&self) -> Vec<Vec<Point>> {
        let mut lines = Vec::new();
        let mut line = Vec::new();
        let mut last = None;
        for s in &self.samples {
            if (s.gps.is_none() || last.is_some_and(|t| s.time - t > replay::MAX_GAP_S))
                && !line.is_empty()
            {
                lines.push(std::mem::take(&mut line));
            }
            if let Some(p) = s.gps {
                line.push(p)
            }
            last = Some(s.time);
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
    pub fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.samples
            .iter()
            .filter_map(|s| s.gps)
            .chain(self.photos.iter().filter_map(|p| p.gps))
    }
    pub fn distance(&self) -> Option<f64> {
        self.segments()
            .iter()
            .flat_map(|line| line.windows(2))
            .map(|pair| atlas::distance(pair[0], pair[1]))
            .reduce(|a, b| a + b)
    }
    pub fn geojson(&self) -> serde_json::Value {
        let mut features = vec![];
        for line in self.segments() {
            let coords: Vec<_> = line.iter().map(|&[a, b]| [b, a]).collect();
            let geom = if coords.len() > 1 {
                json!({"type":"LineString","coordinates":coords})
            } else {
                json!({"type":"Point","coordinates":coords[0]})
            };
            features.push(json!({"type":"Feature","geometry":geom,"properties":{"type":"track","source":self.source}}));
        }
        for f in &self.photos {
            if let Some([lat, lon]) = f.gps {
                features.push(json!({"type":"Feature","geometry":{"type":"Point","coordinates":[lon,lat]},
                    "properties":{"type":"observation","model":f.model,"time":f.time,"confidence":f.confidence}}));
            }
        }
        json!({"type":"FeatureCollection","features":features})
    }
    pub fn csv(path: &Path) -> Option<Self> {
        let data = replay::load_csv(path);
        if data.is_empty() {
            return None;
        }
        Some(Self {
            id: format!("csv-{}", &data.digest[..32]),
            source: "CSV".into(),
            csv_path: Some(path.to_owned()),
            samples: data.samples,
            skipped: data.skipped,
            ..Default::default()
        })
    }
    fn save(&self, root: &Path) -> Result<(), String> {
        let path = root.join("missions").join(format!("{}.json", self.id));
        cred::atomic_write_text(
            &path,
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }
    pub fn attach(&mut self, root: &Path) {
        // Never pair an external CSV with unrelated files from the user's archive.
        let root = self
            .csv_path
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(root);
        self.photos.clear();
        self.videos.clear();
        if let Some(recording) = self.standalone.clone() {
            self.open_standalone(&recording);
            return;
        }
        // The journal samples at 1 Hz. Include photos taken after the last
        // sampled second, even when their timestamp crosses a second boundary.
        let between = |v: f64| v >= self.first().floor() && v < self.last() + 1.;
        let mut photos = vec![];
        let mut recordings: Vec<_> = Recording::all(root).filter(|v| v.belongs(self)).collect();
        // An older clip has no owner. Only use its clock if exactly one
        // distinct session fits. Check siblings once, before probing any MP4.
        // A normal recording with a journal ID needs no extra archive scan.
        if recordings.iter().any(Recording::needs_time_match) {
            for other in telemetry(root, self.csv_path.as_deref()) {
                if other.id != self.id {
                    recordings.retain(|v| !v.belongs(&other));
                    if !recordings.iter().any(Recording::needs_time_match) {
                        break;
                    }
                }
            }
        }
        let mut videos: Vec<_> = recordings
            .into_iter()
            .map(|r| r.open(self.first()))
            .collect();
        for entry in entries(root) {
            let Some(file) = entry.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(ts) = file
                .strip_prefix("foto-")
                .and_then(|n| n.strip_suffix(".png"))
                .and_then(|v| local_time(v, "%Y%m%d-%H%M%S-%3f"))
                .filter(|v| between(*v))
            {
                let gps = self
                    .samples
                    .iter()
                    .min_by(|a, b| (a.time - ts).abs().total_cmp(&(b.time - ts).abs()))
                    .filter(|s| (s.time - ts).abs() < 1.5)
                    .and_then(|s| s.gps);
                photos.push(Photo {
                    time: ts,
                    gps,
                    path: entry.clone(),
                    model: String::new(),
                    confidence: None,
                });
            }
        }
        for folder in entries(&root.join("avistamientos")) {
            for path in entries(&folder) {
                if path.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                let Some(event) = read_json::<Sighting>(&path) else {
                    continue;
                };
                let Some(ts) = local_time(&event.ts, "%Y-%m-%d %H:%M:%S").filter(|v| between(*v))
                else {
                    continue;
                };
                photos.push(Photo {
                    time: ts,
                    gps: pos(event.lat, event.lon),
                    path: path.with_extension("png"),
                    confidence: Some(event.conf),
                    model: event.model,
                });
            }
        }
        photos.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.photos = photos;
        videos.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        self.videos = videos;
    }
}

fn entries(root: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| e.path())
}
fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    if p.metadata().ok()?.len() > 32_000_000 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

// Stream sibling data during attachment so checking a folder does not
// duplicate the full in-memory journal. Content-identical CSVs share an ID.
fn telemetry(root: &Path, skip_csv: Option<&Path>) -> impl Iterator<Item = Mission> {
    let journals = entries(&root.join("missions")).filter_map(|p| {
        if p.extension().is_none_or(|ext| ext != "json") || !p.is_file() {
            return None;
        }
        let mut mission = read_json::<Mission>(&p).filter(|m| {
            !m.samples.is_empty()
                && m.id.starts_with("flight-")
                && p.file_stem().and_then(|s| s.to_str()) == Some(&m.id)
        })?;
        mission.skipped = replay::validate(&mut mission.samples);
        (!mission.samples.is_empty()).then_some(mission)
    });
    let mut files: Vec<_> = entries(root)
        .filter(|p| Some(p.as_path()) != skip_csv)
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) && p.is_file())
        .collect();
    files.sort();
    journals.chain(files.into_iter().filter_map(|p| Mission::csv(&p)))
}

pub fn history(root: &Path) -> Vec<Mission> {
    let mut seen = std::collections::HashSet::new();
    let mut list: Vec<_> = telemetry(root, None)
        .filter(|m| seen.insert(m.id.clone()))
        .collect();
    let sessions = list.len();
    for recording in Recording::all(root) {
        // Keep ambiguous and orphaned recordings accessible independently.
        let mut matches = list[..sessions].iter().filter(|m| recording.belongs(m));
        if matches.next().is_none() || (recording.needs_time_match() && matches.next().is_some()) {
            list.push(recording.standalone());
        }
    }
    list.sort_by(|a, b| {
        b.first()
            .total_cmp(&a.first())
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

enum Action {
    Save(Mission, bool),
    Export(Mission),
}
type ResultPath = Result<Option<PathBuf>, String>;
#[derive(Default)]
pub struct Journal {
    pub live: Option<Mission>,
    pub enabled: bool,
    last: Option<Instant>,
    queue: Option<mpsc::Sender<Action>>,
    worker: Option<thread::JoinHandle<()>>,
    results: Option<mpsc::Receiver<ResultPath>>,
}
impl Journal {
    pub fn new() -> Self {
        Self {
            enabled: !cred::config_dir().join("missions-off").exists(),
            live: None,
            last: None,
            queue: None,
            worker: None,
            results: None,
        }
    }
    pub fn set(&mut self, enable: bool) -> std::io::Result<()> {
        let path = cred::config_dir().join("missions-off");
        if enable {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        } else {
            std::fs::write(path, "off")?;
        }
        if !enable {
            self.finish();
        }
        self.enabled = enable;
        Ok(())
    }
    pub fn poll(&self) -> Option<ResultPath> {
        self.results.as_ref()?.try_recv().ok()
    }
    fn send(&mut self, action: Action) {
        let queue = self.queue.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let (done, results) = mpsc::channel();
            self.results = Some(results);
            self.worker = Some(thread::spawn(move || {
                for action in rx {
                    let root = cred::flights_dir();
                    let result = (|| -> ResultPath {
                        let mission = match action {
                            Action::Save(mut m, finish) => {
                                m.save(&root)?;
                                if !finish {
                                    return Ok(None);
                                }
                                m.attach(&root);
                                m
                            }
                            Action::Export(m) => m,
                        };
                        crate::report::export(&mission, &root).map(Some)
                    })();
                    if !matches!(result, Ok(None)) {
                        let _ = done.send(result);
                    }
                }
            }));
            tx
        });
        let _ = queue.send(action);
    }
    pub fn export(&mut self, m: Mission) {
        self.send(Action::Export(m));
    }
    fn finish(&mut self) {
        if let Some(m) = self.live.take() {
            self.send(Action::Save(m, true));
        }
        self.last = None;
    }
    pub fn close(&mut self) {
        self.finish();
        self.queue = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        self.close();
    }
}
pub fn tick(app: &mut CometaApp) {
    let s = &app.snapshot;
    let active = app.journal.enabled
        && app.demo.is_none()
        && (s.stage == Stage::Live || (app.capture.is_some() && app.video_live));
    let now = Instant::now();
    if !active {
        if app.demo.is_some() || app.journal.last.is_some_and(|t| t.elapsed().as_secs() >= 4) {
            app.journal.finish();
        }
        return;
    }
    if app
        .journal
        .last
        .is_some_and(|t| t.elapsed().as_millis() < 1000)
    {
        return;
    }
    app.journal.last = Some(now);
    let source = if app.is_elrs() {
        "ELRS"
    } else if app.capture.is_some() {
        "HDMI"
    } else {
        "Wi-Fi"
    };
    let fresh = s.stage == Stage::Live
        && (app.capture.is_none() || s.method == "crsf")
        && !s.link_age_s.is_some_and(|age| age > 4.);
    let osd = s.osd.as_ref().filter(|_| {
        fresh
            && (s.method != "crsf" || s.osd_age_s.is_some())
            && !s.osd_age_s.is_some_and(|age| age > 4.)
    });
    let mut sample = Sample {
        time: timestamp(),
        gps: record::fix(s).filter(|_| fresh),
        altitude: osd.filter(|_| !app.is_elrs()).map(|o| o.height_m),
        battery: s.batt.filter(|_| fresh).map(|v| v.soc as f64),
        batt_mv: s.batt.filter(|_| fresh).map(|v| v.voltage_mv as f64),
        speed: s.speed_ms.filter(|_| fresh),
        sats: osd.map(|o| o.sats),
        yaw: s.heading_deg.filter(|_| fresh),
        link_age_ms: s
            .link_age_s
            .filter(|_| s.stage == Stage::Live)
            .map(|v| v * 1000.),
    };
    sample.sanitize();
    let journal = &mut app.journal;
    if let Some(m) = journal.live.as_mut() {
        if source == "ELRS" && m.source == "HDMI" {
            m.source = source.into();
        }
        if let Some(prev) = m.samples.last() {
            if sample.time <= prev.time {
                // A backwards wall-clock adjustment must not break binary search.
                journal.finish();
            } else if sample.time - prev.time > 1.8 {
                m.samples.push(Sample {
                    time: prev.time + 1.,
                    ..Default::default()
                });
            }
        }
    }
    let m = journal.live.get_or_insert_with(|| Mission {
        id: Local::now().format("flight-%Y%m%d-%H%M%S-%3f").to_string(),
        source: source.into(),
        ..Default::default()
    });
    m.samples.push(sample);
    if m.samples.len() % 15 == 1 {
        let copy = m.clone();
        journal.send(Action::Save(copy, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_journal_skips_bad_rows_and_keeps_unrecorded_fields_missing() {
        let root = std::env::temp_dir().join(format!("cometa-legacy-{}", std::process::id()));
        std::fs::create_dir_all(root.join("missions")).unwrap();
        let data = br#"{"id":"flight-old","source":"Wi-Fi","samples":[{"time":2,"altitude":0},{"time":1},{"time":2},{"time":3,"battery":78}]}"#;
        let path = root.join("missions/flight-old.json");
        std::fs::write(&path, data).unwrap();
        for file in ["1.csv", "2.CSV"] {
            std::fs::write(root.join(file), "ts,alt_m\n1,10").unwrap();
        }
        let list = history(&root);
        assert_eq!(list.len(), 2);
        let m = &list[0];
        assert_eq!(m.id, "flight-old");
        assert_eq!(m.skipped, 2);
        assert_eq!(m.samples.len(), 2);
        assert_eq!(m.samples[0].altitude, Some(0.));
        assert!(m
            .samples
            .iter()
            .all(|s| s.link_age_ms.is_none() && s.sats.is_none()));
        assert_eq!(std::fs::read(path).unwrap(), data);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn no_fabricated_line_across_missing_fixes() {
        let path = std::env::temp_dir().join(format!("cometa-gps-{}.csv", std::process::id()));
        std::fs::write(&path,"ts,lat,lon,sats,link_age_ms\n1,41,0,9,13\n2,41.1,0,6,40\n3,41,0,0,20\n4,42,1,7,10\n5,41,0,9,7000\n").unwrap();
        let m = Mission::csv(&path).unwrap();
        let geo = m.geojson();
        assert_eq!(
            geo["features"][0]["geometry"]["coordinates"][0],
            json!([0., 41.])
        );
        assert_eq!(geo["features"][1]["geometry"]["type"], "Point");
        assert_eq!(m.segments().len(), 2);
        assert!(m.distance().unwrap() < 12000.);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn mission_report_roundtrip() {
        let output = std::env::var_os("COMETA_REPORT_TEST").map(PathBuf::from);
        let dir = output.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("cometa-report-{}", std::process::id()))
        });
        let start = local_time("2026-01-21 11:24:16", "%Y-%m-%d %H:%M:%S").unwrap();
        let mut m = Mission {
            id: "flight-20260121-112416-000".into(),
            source: "TEST".into(),
            ..Default::default()
        };
        for i in 0..247 {
            let v = i as f64 / 246.;
            m.samples.push(Sample {
                time: start + i as f64,
                gps: Some([
                    41.470 + (v * std::f64::consts::TAU).sin() * 0.0016,
                    2.041 + v * 0.008,
                ]),
                speed: Some(v * 5.),
                altitude: Some(10. + v * 15.),
                battery: Some(92. - (v * 43.).round()),
                ..Default::default()
            });
        }
        m.save(&dir).unwrap();
        let sightings = dir.join("avistamientos/test");
        std::fs::create_dir_all(&sightings).unwrap();
        for (i, picture) in ["2", "13", "27"].iter().enumerate() {
            let image = image::open(format!(
                "{}/assets/demo/frame-{picture}.jpg",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let point = &m.samples[45 + 75 * i];
            let ts = DateTime::from_timestamp(point.time as i64, 0)
                .unwrap()
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string();
            let [lat, lon] = point.gps.unwrap();
            let data = json!({"id":i+1,"session":"test","ts":ts,"lat":lat,"lon":lon,"height_m":14.0,"conf":0.84,"threshold":0.3,"source":"test","model":(["DeepForest","YOLO26n","Fire & Smoke"][i])});
            std::fs::write(sightings.join(format!("{i:03}.json")), data.to_string()).unwrap();
            image.save(sightings.join(format!("{i:03}.png"))).unwrap();
        }
        let mut m = history(&dir).into_iter().find(|f| f.id == m.id).unwrap();
        m.attach(&dir);
        assert_eq!(m.sightings(), 3);
        let path = crate::report::export(&m, &dir).unwrap();
        assert_eq!(m.geojson()["features"].as_array().unwrap().len(), 4);
        let data = std::fs::read(path.join("report.pdf")).unwrap();
        assert!(data.starts_with(b"%PDF-1.4") && data.ends_with(b"%%EOF\n"));
        if output.is_none() {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
