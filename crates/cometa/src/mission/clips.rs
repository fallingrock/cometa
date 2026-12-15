//! Resolve Cometa's paired recordings from their local folders. Paths supplied
//! by a recording's metadata are never opened.
use super::{entries, local_time, Mission, Sample};
use cometa_core::mp4_reader::probe_duration_s;
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Deserialize)]
struct Row {
    pts_ms: i64,
    received_unix_ms: Option<i64>,
    journal_id: Option<String>,
    gps_lat_lon: Option<[f64; 2]>,
    battery: Option<f64>,
    heading_deg: Option<f64>,
    altitude_m: Option<f64>,
    speed_ms: Option<f64>,
    rx_age_s: Option<f64>,
    osd_age_s: Option<f64>,
    sats: Option<u8>,
    dropped_pairs: Option<u64>,
    recovered_without_snapshot: Option<bool>,
}
impl Row {
    fn sample(self) -> Sample {
        let mut s = Sample {
            time: self.pts_ms as f64 / 1000.,
            gps: self.gps_lat_lon,
            altitude: self.altitude_m,
            battery: self.battery,
            speed: self.speed_ms,
            link_age_ms: [self.rx_age_s, self.osd_age_s]
                .into_iter()
                .flatten()
                .filter(|v| *v >= 0.)
                .reduce(f64::max)
                .map(|age| age * 1000.),
            sats: self.sats,
            yaw: self.heading_deg,
            ..Default::default()
        };
        s.sanitize();
        s
    }
}

fn file(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

fn rows(folder: &Path) -> Option<impl Iterator<Item = Option<Row>>> {
    let path = folder.join("timeline.jsonl");
    if !file(&path) {
        return None;
    }
    let mut reader = BufReader::new(std::fs::File::open(path).ok()?);
    let mut line = Vec::new();
    let mut stopped = false;
    Some(std::iter::from_fn(move || {
        if stopped {
            return None;
        }
        line.clear();
        // One frame can include detections. Cap a damaged row before allocating
        // the rest of the file into a single buffer.
        let n = reader
            .by_ref()
            .take(1_048_576)
            .read_until(b'\n', &mut line)
            .ok()?;
        if n == 0 {
            return None;
        }
        stopped = n == 1_048_576 && line.last() != Some(&b'\n');
        Some(
            serde_json::from_slice::<Row>(&line)
                .ok()
                .filter(|r| r.pts_ms >= 0),
        )
    }))
}

#[derive(Clone, Default, PartialEq)]
enum Owner {
    #[default]
    Unknown,
    Journal {
        id: String,
        first_ms: i64,
    },
    Mixed,
}

impl Owner {
    fn observe(&mut self, row: &Row) {
        let Some(id) = row.journal_id.as_deref() else {
            return;
        };
        match self {
            Self::Unknown => {
                *self = Self::Journal {
                    id: id.into(),
                    first_ms: row.pts_ms,
                }
            }
            Self::Journal { id: first, .. } if first != id => *self = Self::Mixed,
            _ => {}
        }
    }

    fn scan(folder: &Path) -> Self {
        let mut owner = Self::Unknown;
        if let Some(lines) = rows(folder) {
            for row in lines.flatten() {
                owner.observe(&row);
                if owner == Self::Mixed {
                    break;
                }
            }
        }
        owner
    }
}

#[derive(Clone)]
pub struct Recording {
    folder: PathBuf,
    pub start: f64,
    first_owner: Option<String>,
    owner: OnceLock<Owner>,
    estimated: bool,
    partial: bool,
}
impl Recording {
    fn find(folder: PathBuf) -> Option<Self> {
        let name = folder.file_name()?.to_str()?.strip_prefix("video-")?;
        let partial = name.ends_with(".partial");
        let timestamp = name.strip_suffix(".partial").unwrap_or(name);
        if !folder.is_dir() || (!file(&folder.join("clean.mp4")) && !file(&folder.join("hud.mp4")))
        {
            return None;
        }
        // The first complete record may follow a torn line. Keep discovery
        // bounded, even for an archive full of malformed metadata files.
        let first = rows(&folder).and_then(|lines| lines.take(8).flatten().next());
        let anchor = first
            .as_ref()
            .and_then(|r| r.received_unix_ms?.checked_sub(r.pts_ms))
            .filter(|t| (946_684_800_000..253_402_300_800_000).contains(t))
            .map(|ms| ms as f64 / 1000.);
        let start = anchor.or_else(|| local_time(timestamp, "%Y%m%d-%H%M%S-%3f"))?;
        Some(Self {
            start,
            first_owner: first.and_then(|r| r.journal_id),
            owner: OnceLock::new(),
            estimated: anchor.is_none(),
            partial,
            folder,
        })
    }
    pub fn all(root: &Path) -> impl Iterator<Item = Self> {
        entries(root).filter_map(Self::find)
    }
    // REC may start before the journal or span a journal restart. Missing
    // IDs are neutral, but two distinct IDs rule out any automatic pairing.
    // Scan only plausible candidates, once per recording, without opening MP4s.
    fn owner(&self) -> &Owner {
        self.owner.get_or_init(|| Owner::scan(&self.folder))
    }
    pub fn belongs(&self, m: &Mission) -> bool {
        if m.standalone.is_some() || m.first() < 946_684_800. || self.start >= m.last() + 1. {
            return false;
        }
        let early = self.start < m.first() - 1.;
        if self.first_owner.as_ref().is_some_and(|id| id != &m.id)
            || (early && (self.first_owner.is_some() || m.csv_path.is_some()))
        {
            return false;
        }
        match self.owner() {
            Owner::Mixed => return false,
            Owner::Journal { id, first_ms } => {
                let first_claim = self.start + *first_ms as f64 / 1000.;
                return m.csv_path.is_none()
                    && id == &m.id
                    && (!early || (m.first() - 1. ..m.last() + 1.).contains(&first_claim));
            }
            Owner::Unknown if early => return false,
            Owner::Unknown => {}
        }
        // Keep an ownerless clip in History when its timestamp is deep
        // inside a telemetry gap. Preserve one journal tick at the edges.
        let i = m.samples.partition_point(|s| s.time < self.start);
        if let (Some(prev), Some(next)) = (m.samples[..i].last(), m.samples.get(i)) {
            return next.time - prev.time <= cometa_core::replay::MAX_GAP_S
                || self.start - prev.time < 1.
                || next.time - self.start <= 1.;
        }
        true
    }
    pub fn needs_time_match(&self) -> bool {
        *self.owner() == Owner::Unknown
    }
    pub fn standalone(self) -> Mission {
        let hash = cometa_core::update::sha256_hex(
            self.folder
                .file_name()
                .unwrap_or_default()
                .as_encoded_bytes(),
        );
        Mission {
            id: format!("video-{}", &hash[..24]),
            source: "MP4".into(),
            standalone: Some(self),
            ..Default::default()
        }
    }
    pub(super) fn open_for(&self, mission: &Mission) -> Option<Clip> {
        if !self.belongs(mission) {
            return None;
        }
        let expected = self.owner();
        let (clip, owner) = self.open(mission.first());
        // A writer may have appended a different owner since discovery.
        (owner != Owner::Mixed && &owner == expected).then_some(clip)
    }
    fn open(&self, origin: f64) -> (Clip, Owner) {
        let track = |name| {
            let path = self.folder.join(name);
            if !file(&path) {
                return None;
            }
            Some(Track {
                stamp: TrackStamp::read(&path).ok(),
                duration: probe_duration_s(&path).unwrap_or_default(),
                path,
            })
        };
        let clean = track("clean.mp4");
        let hud = track("hud.mp4");
        let mut partial = self.partial
            || clean.as_ref().is_none_or(|t| t.duration <= 0.)
            || hud.as_ref().is_none_or(|t| t.duration <= 0.);
        if let (Some(a), Some(b)) = (&clean, &hud) {
            partial |= (a.duration - b.duration).abs() > 0.05;
        }
        let duration = clean
            .iter()
            .chain(&hud)
            .map(|t| t.duration)
            .fold(0., f64::max);
        let mut samples: Vec<Sample> = vec![];
        let mut dropped_pairs = None;
        let mut drop_rows = Vec::new();
        let mut recovered_rows = Vec::new();
        let mut owner = Owner::Unknown;
        if let Some(lines) = rows(&self.folder) {
            for row in lines {
                if samples.len() >= 500_000 {
                    partial = true;
                    break;
                }
                let Some(row) = row else {
                    partial = true;
                    continue;
                };
                owner.observe(&row);
                let count = row.dropped_pairs;
                let recovered = row.recovered_without_snapshot == Some(true);
                let s = row.sample();
                if samples.last().is_some_and(|last| last.time >= s.time) {
                    partial = true;
                    continue;
                }
                // Keep the frame itself as a barrier to interpolation. The
                // diagnostic can distinguish it from an explicit telemetry cut.
                if recovered && s.time < duration {
                    recovered_rows.push(samples.len() as u32);
                }
                // Both tracks share one cumulative counter. Each increase
                // becomes visible on the next successfully recorded pair.
                // Ignore invalid PTS, trimmed rows and counter regressions.
                if let Some(count) = count.filter(|_| s.time < duration) {
                    let previous = dropped_pairs.unwrap_or(0);
                    if count > previous {
                        drop_rows.push(samples.len() as u32);
                    }
                    partial |= count < previous;
                    dropped_pairs = Some(previous.max(count));
                }
                samples.push(s);
            }
        }
        partial |= samples.first().is_some_and(|s| s.time > 0.001);
        if let Some(last) = samples.last() {
            partial |= (last.time - duration).abs() > 0.5;
        }
        if duration > 0. {
            samples.retain(|row| row.time < duration);
        }
        let clip = Clip {
            offset: self.start - origin,
            estimated: self.estimated,
            partial,
            clean,
            hud,
            dropped_pairs,
            drop_rows: drop_rows.into(),
            recovered_rows: recovered_rows.into(),
            timeline: samples.into(),
            verified_tail: false,
        };
        (clip, owner)
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub duration: f64,
    stamp: Option<TrackStamp>,
}

/// Detect a replaced recording before opening a decoder or writing a subtitle.
/// A bounded sample avoids hashing gigabytes when a session is selected. This
/// is a freshness check, not an authenticity guarantee.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrackStamp {
    length: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
    sample: String,
}

impl TrackStamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        let mut f = std::fs::File::open(path)?;
        let metadata = f.metadata()?;
        let length = metadata.len();
        const BLOCK: u64 = 4096;
        let mut bytes = vec![0; length.min(3 * BLOCK) as usize];
        if length <= BLOCK * 3 {
            f.read_exact(&mut bytes)?;
        } else {
            let last = length - BLOCK;
            for (chunk, at) in bytes.chunks_mut(BLOCK as usize).zip([0, last / 2, last]) {
                f.seek(SeekFrom::Start(at))?;
                f.read_exact(chunk)?;
            }
        }
        Ok(Self {
            length,
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
            sample: cometa_core::update::sha256_hex(&bytes),
        })
    }
}

impl Track {
    pub(crate) fn is_current(&self) -> bool {
        file(&self.path)
            && self
                .stamp
                .as_ref()
                .is_some_and(|s| TrackStamp::read(&self.path).is_ok_and(|now| *s == now))
    }
}

#[derive(Clone)]
pub struct Clip {
    pub offset: f64,
    pub estimated: bool,
    pub partial: bool,
    pub clean: Option<Track>,
    pub hud: Option<Track>,
    pub dropped_pairs: Option<u64>,
    // Sparse indices into the bounded timeline, shared across clip clones.
    drop_rows: Arc<[u32]>,
    recovered_rows: Arc<[u32]>,
    timeline: Arc<[Sample]>,
    verified_tail: bool,
}
impl Clip {
    pub fn end(&self) -> f64 {
        self.offset
            + self
                .clean
                .iter()
                .chain(&self.hud)
                .map(|t| t.duration)
                .fold(0., f64::max)
    }
    pub fn primary(&self) -> Option<&Track> {
        self.clean.iter().chain(&self.hud).find(|t| t.duration > 0.)
    }
    pub fn at(&self, time: f64, hud: bool) -> Option<&Track> {
        let (preferred, fallback) = if hud {
            (&self.hud, &self.clean)
        } else {
            (&self.clean, &self.hud)
        };
        preferred
            .iter()
            .chain(fallback)
            // Compare in mission time. Subtraction can turn a clip's exact
            // right boundary into an instant just inside it (18.95 - 15).
            .find(|t| (self.offset..self.offset + t.duration).contains(&time))
    }
    /// Match the decoded frame, never the requested slider position. A missing
    /// metadata line is not a reason to use the previous frame's readings.
    pub fn frame_data(&self, pts: f64) -> Option<Sample> {
        let index = self.timeline.partition_point(|s| s.time < pts);
        self.timeline
            .get(index.saturating_sub(1)..)?
            .iter()
            .take(2)
            .min_by(|a, b| (a.time - pts).abs().total_cmp(&(b.time - pts).abs()))
            .copied()
            .filter(|r| (r.time - pts).abs() <= 0.001)
    }
    /// Validated, ordered PTS rows. This slice is bounded when the clip opens.
    pub fn frame_samples(&self) -> &[Sample] {
        &self.timeline
    }

    pub(crate) fn recovered_without_snapshot(&self, index: usize) -> bool {
        self.recovered_rows.binary_search(&(index as u32)).is_ok()
    }

    /// One local frame at most, including the writer's 33 ms default.
    pub(crate) fn tail_limit(&self) -> f64 {
        match self.frame_samples() {
            [.., a, b] => ((b.time - a.time) * 1.25).clamp(0.034, 0.250),
            _ => 0.034,
        }
    }

    fn check_tail(&self) -> bool {
        let Some(row) = self.timeline.last() else {
            return false;
        };
        let duration = self.end() - self.offset;
        if duration - row.time > self.tail_limit() + 1e-6 {
            return false;
        }
        // Both views must agree if both extend to this same end time.
        self.clean
            .iter()
            .chain(&self.hud)
            .filter(|t| t.duration == duration)
            .all(|t| {
                cometa_core::mp4_reader::last_video_pts_s(&t.path)
                    .is_some_and(|pts| (pts - row.time).abs() <= 0.000_501)
            })
    }

    pub fn recorder_drop_times(&self) -> impl Iterator<Item = f64> + '_ {
        self.drop_rows
            .iter()
            .map(|&i| self.offset + self.timeline[i as usize].time)
    }
}

impl Mission {
    /// A video-only timeline can start before its first surviving row.
    /// Keep that gap on the clock used by both the charts and the player.
    pub fn reading_at(&self, elapsed: f64) -> Option<Sample> {
        let delay = self.samples.first()?.time - self.first();
        cometa_core::replay::sample_at(&self.samples, elapsed - delay).or_else(|| {
            // A standalone row is the start of its frame. Do not extend
            // journals or a truncated timeline to fill a recording gap.
            let clip = self.videos.first()?;
            if !clip.verified_tail || !(clip.timeline.last()?.time..=clip.end()).contains(&elapsed)
            {
                return None;
            }
            Some(self.samples.last()?.for_review())
        })
    }

    fn video_end(&self) -> f64 {
        self.videos.iter().map(Clip::end).fold(0., f64::max)
    }
    pub fn playback_duration(&self) -> f64 {
        self.video_end().max(self.last() - self.first())
    }
    pub fn clip_at(&self, time: f64, hud: bool) -> Option<(&Clip, &Track)> {
        self.videos
            .iter()
            .rev()
            .find_map(|clip| Some((clip, clip.at(time, hud)?)))
    }
    /// Only the final stop of the transport holds the last image. Keep the
    /// cursor at the real end for replay, charts and map. A Unix subtraction
    /// can leave a fraction of a microsecond between the two end times.
    pub fn playback_clip_at(&self, time: f64, hud: bool) -> Option<(&Clip, &Track)> {
        self.clip_at(time, hud).or_else(|| {
            let end = self.video_end();
            if end <= 0. || time != end.max(self.last() - self.first()) || time - end > 0.000_001 {
                return None;
            }
            self.clip_at(end.next_down(), hud)
        })
    }
    pub(super) fn open_standalone(&mut self, recording: &Recording) {
        let (mut clip, _) = recording.open(recording.start);
        clip.verified_tail = clip.check_tail();
        self.samples = clip
            .timeline
            .iter()
            .map(|s| Sample {
                time: recording.start + s.time,
                ..*s
            })
            .collect();
        self.videos = vec![clip];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::history;
    use cometa_core::mp4::Writer;
    use std::fs;

    const BASE: i64 = 1_791_794_520;

    fn fixture(root: &Path) -> PathBuf {
        let folder = root.join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        let pixels = vec![45; 96 * 64 * 3];
        for n in 0..=90 {
            writer.append(&pixels, (n * 1000 + 15) / 30).unwrap();
        }
        writer.finish().unwrap();
        fs::write(
            root.join("unrelated.csv"),
            format!("ts,alt_m\n{BASE},1\n{},2\n", BASE + 3),
        )
        .unwrap();
        folder
    }

    fn journal(root: &Path, id: &str, delay: i64) -> Mission {
        let m = Mission {
            id: id.into(),
            samples: (delay..=3)
                .map(|t| Sample {
                    time: (BASE + t) as f64,
                    altitude: Some(5.),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        m.save(root).unwrap();
        m
    }

    fn write_rows(folder: &Path, id: impl Fn(i64) -> Option<&'static str>) {
        let mut rows = String::new();
        for n in 0..=90 {
            let pts = (n * 1000 + 15) / 30;
            let mut row = serde_json::json!({"pts_ms":pts,"received_unix_ms":BASE*1000+pts});
            if let Some(owner) = id(n) {
                row["journal_id"] = owner.into();
                row["altitude_m"] = 777.7.into();
            } else {
                row["recovered_without_snapshot"] = true.into();
            }
            rows.push_str(&format!("{row}\n"));
        }
        fs::write(folder.join("timeline.jsonl"), rows).unwrap();
    }

    #[test]
    fn late_owner_keeps_the_video_even_when_recovery_frames_lack_a_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let folder = fixture(root);
        write_rows(&folder, |i| (i >= 60 && i % 2 == 0).then_some("flight-A"));
        let mut csv = Mission::csv(&root.join("unrelated.csv")).unwrap();
        csv.attach(root);
        assert!(csv.videos.is_empty());
        let mut orphan = history(root)
            .into_iter()
            .find(|m| m.standalone.is_some())
            .unwrap();
        orphan.attach(root);
        assert!(orphan.clip_at(2., false).is_some());

        let mut m = journal(root, "flight-A", 2);
        let mut other = journal(root, "flight-B", 0);
        other.attach(root);
        assert!(other.videos.is_empty());
        m.attach(root);
        assert_eq!(m.first(), BASE as f64);
        assert!(m.clip_at(0., false).is_some());
        assert_eq!(m.videos[0].frame_data(2.).unwrap().altitude, Some(777.7));
        assert!(history(root).iter().all(|m| m.standalone.is_none()));
    }

    #[test]
    fn a_second_owner_mid_recording_keeps_the_clip_standalone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let folder = fixture(root);
        let mut a = journal(root, "flight-A", 0);
        let mut b = journal(root, "flight-B", 0);
        write_rows(&folder, |_| Some("flight-A"));
        let previous = Recording::find(folder.clone()).unwrap();
        assert!(previous.open_for(&b).is_none());
        assert!(previous.owner.get().is_none());
        assert!(previous.belongs(&a));
        write_rows(&folder, |i| {
            Some(if i == 30 { "flight-B" } else { "flight-A" })
        });
        assert!(previous.open_for(&a).is_none());
        a.attach(root);
        b.attach(root);
        assert!(a.videos.is_empty() && b.videos.is_empty());
        let mut list = history(root);
        assert_eq!(list.len(), 4);
        let solo = list.iter_mut().find(|m| m.standalone.is_some()).unwrap();
        solo.attach(root);
        assert!(solo.clip_at(1., false).is_some());
        assert_eq!(solo.samples.len(), 91);
    }
}
