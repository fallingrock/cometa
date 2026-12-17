//! Read-only JSON projections of the local mission archive for the web panel.
//! No path from the request reaches the filesystem without an allowlist and a
//! canonical containment check under the configured flight folder.

use crate::mission::{self, Mission};
use crate::player::{Cause, Review};
use cometa_core::replay::ReplaySample;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const MAX_SAMPLES: usize = 20_000;
const MAX_ROUTE_POINTS: usize = 4_000;

pub(crate) fn list(root: &Path) -> Vec<Mission> {
    mission::history_readonly(root)
}

pub(crate) fn find(root: &Path, id: &str) -> Option<Mission> {
    if !safe_id(id) {
        return None;
    }
    list(root).into_iter().find(|m| m.id == id)
}

pub(crate) fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn round(v: f64, decimals: i32) -> f64 {
    let k = 10f64.powi(decimals);
    (v * k).round() / k
}

fn peak_age(samples: &[ReplaySample]) -> Option<(f64, f64)> {
    let origin = samples.first()?.time;
    let mut best: Option<(f64, f64)> = None;
    for s in samples {
        if s.stale() {
            continue;
        }
        if let Some(age) = s.link_age_ms.filter(|v| v.is_finite()) {
            if best.is_none_or(|(_, max)| age > max) {
                best = Some((s.time - origin, age));
            }
        }
    }
    best
}

fn cause_code(cause: Cause) -> &'static str {
    match cause {
        Cause::NoVideo => "no_video",
        Cause::NoTelemetry => "no_telemetry",
        Cause::StaleTelemetry => "stale_telemetry",
        Cause::RecorderDrop => "recorder_drop",
    }
}

fn report_paths(m: &Mission, root: &Path) -> (PathBuf, PathBuf) {
    let id = crate::report::report_id(m);
    let folder = root.join("reports").join(id);
    (folder.join("report.pdf"), folder.join("track.geojson"))
}

fn json_path(m: &Mission, root: &Path) -> PathBuf {
    root.join("missions").join(format!("{}.json", m.id))
}

fn entry(path: &Path, kind: &str, name: &str) -> Option<Value> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(json!({
        "kind": kind,
        "name": name,
        "size": meta.len(),
    }))
}

pub(crate) fn files(m: &Mission, root: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    if safe_id(&m.id) {
        if let Some(v) = entry(&json_path(m, root), "json", &format!("{}.json", m.id)) {
            out.push(v);
        }
    }
    if let Some(csv) = m.csv_path.as_deref() {
        let name = csv
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("flight.csv");
        if let Some(v) = entry(csv, "csv", name) {
            out.push(v);
        }
    }
    let (pdf, geo) = report_paths(m, root);
    if let Some(v) = entry(&pdf, "pdf", "report.pdf") {
        out.push(v);
    }
    if let Some(v) = entry(&geo, "geojson", "track.geojson") {
        out.push(v);
    }
    for (kind, label, track) in video_tracks(m) {
        if let Some(v) = entry(track, kind, label) {
            out.push(v);
        }
    }
    out
}

fn video_tracks(m: &Mission) -> Vec<(&'static str, &'static str, &Path)> {
    let mut out = Vec::new();
    for clip in &m.videos {
        if out.iter().any(|(k, _, _)| *k == "video-clean")
            && out.iter().any(|(k, _, _)| *k == "video-hud")
        {
            break;
        }
        if let Some(t) = &clip.clean {
            if !out.iter().any(|(k, _, _)| *k == "video-clean") {
                out.push(("video-clean", "clean.mp4", t.path.as_path()));
            }
        }
        if let Some(t) = &clip.hud {
            if !out.iter().any(|(k, _, _)| *k == "video-hud") {
                out.push(("video-hud", "hud.mp4", t.path.as_path()));
            }
        }
    }
    out
}

pub(crate) fn summary(m: &Mission, root: &Path) -> Value {
    let first = m.first();
    let review = Review::new(m);
    let (peak_t, peak_ms) =
        peak_age(&m.samples).map_or((None, None), |(t, ms)| (Some(t), Some(ms)));
    let distance = m.distance().unwrap_or(0.);
    json!({
        "id": m.id,
        "title": m.title(),
        "source": m.source,
        "date": mission::display(first),
        "start": first,
        "duration_s": m.playback_duration(),
        "duration": mission::dt_text(m.playback_duration()),
        "distance_m": distance,
        "max_alt_m": m.max_alt(),
        "max_speed_ms": m.max_speed(),
        "min_battery": m.min_battery(),
        "samples": m.samples.len(),
        "incidents": review.events().len(),
        "has_gps": m.samples.iter().any(|s| s.gps.is_some()),
        "peak_age_ms": peak_ms,
        "peak_age_s": peak_t,
        "files": files(m, root).len(),
    })
}

fn sample_points(m: &Mission) -> Vec<Value> {
    let origin = m.first();
    let mut out = Vec::new();
    for s in m.samples.iter().take(MAX_SAMPLES) {
        let s = s.for_review();
        let t = s.time - origin;
        if !t.is_finite() {
            continue;
        }
        let mut row = Map::new();
        row.insert("t".into(), json!(round(t, 3)));
        if let Some([lat, lon]) = s.gps {
            row.insert("lat".into(), json!(round(lat, 6)));
            row.insert("lon".into(), json!(round(lon, 6)));
        }
        if let Some(v) = s.altitude.filter(|v| v.is_finite()) {
            row.insert("alt".into(), json!(round(v, 2)));
        }
        if let Some(v) = s.battery.filter(|v| v.is_finite()) {
            row.insert("batt".into(), json!(round(v, 1)));
        }
        if let Some(v) = s.speed.filter(|v| v.is_finite()) {
            row.insert("speed".into(), json!(round(v, 2)));
        }
        if let Some(v) = s.link_age_ms.filter(|v| v.is_finite()) {
            row.insert("age".into(), json!(round(v, 1)));
        }
        out.push(Value::Object(row));
    }
    out
}

fn route(m: &Mission) -> Vec<Vec<[f64; 2]>> {
    let mut total = 0usize;
    let mut lines = Vec::new();
    for seg in m.segments() {
        if seg.is_empty() {
            continue;
        }
        total += seg.len();
        let mut line: Vec<[f64; 2]> = seg
            .into_iter()
            .map(|[lat, lon]| [round(lat, 6), round(lon, 6)])
            .collect();
        if line.len() > MAX_ROUTE_POINTS {
            let stride = (line.len() / MAX_ROUTE_POINTS).max(1);
            let last = *line.last().unwrap_or(&line[0]);
            line = line.into_iter().step_by(stride).collect();
            line.push(last);
        }
        lines.push(line);
    }
    let _ = total;
    lines
}

fn incidents(m: &Mission) -> Vec<Value> {
    Review::new(m)
        .events()
        .iter()
        .map(|e| {
            json!({
                "code": cause_code(e.kind),
                "label": e.kind.label(),
                "start_s": round(e.start_s, 3),
                "end_s": round(e.end_s, 3),
            })
        })
        .collect()
}

pub(crate) fn detail(mut m: Mission, root: &Path) -> Value {
    m.attach(root);
    let mut out = summary(&m, root);
    if let Some(obj) = out.as_object_mut() {
        obj.insert("samples_data".into(), json!(sample_points(&m)));
        obj.insert("route".into(), json!(route(&m)));
        obj.insert("incidents_data".into(), json!(incidents(&m)));
        obj.insert(
            "videos".into(),
            json!(video_tracks(&m)
                .into_iter()
                .map(|(kind, name, _)| json!({"kind": kind, "name": name}))
                .collect::<Vec<_>>()),
        );
        obj.insert("files_data".into(), json!(files(&m, root)));
    }
    out
}

pub(crate) struct FileLink {
    pub path: PathBuf,
    pub name: String,
    pub mime: &'static str,
    pub range: bool,
}

fn within(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let path = path.canonicalize().ok()?;
    path.starts_with(&root).then_some(path)
}

pub(crate) fn resolve_file(root: &Path, m: &mut Mission, kind: &str) -> Option<FileLink> {
    let (path, name, mime, range) = match kind {
        "json" => (
            json_path(m, root),
            format!("{}.json", m.id),
            "application/json; charset=utf-8",
            false,
        ),
        "csv" => (
            m.csv_path.clone()?,
            m.csv_path
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("flight.csv")
                .to_string(),
            "text/csv; charset=utf-8",
            false,
        ),
        "pdf" => (
            report_paths(m, root).0,
            "report.pdf".into(),
            "application/pdf",
            false,
        ),
        "geojson" => (
            report_paths(m, root).1,
            "track.geojson".into(),
            "application/geo+json; charset=utf-8",
            false,
        ),
        "video-clean" | "video-hud" => {
            m.attach(root);
            let tracks = video_tracks(m);
            let (_, label, path) = tracks.into_iter().find(|(k, _, _)| *k == kind)?;
            (path.to_path_buf(), label.to_string(), "video/mp4", true)
        }
        _ => return None,
    };
    let path = within(root, &path)?;
    let meta = path.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(FileLink {
        path,
        name,
        mime,
        range,
    })
}
