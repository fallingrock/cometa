//! Read-only JSON projections of the local mission archive for the web panel.
//! No path from the request reaches the filesystem without an allowlist and a
//! canonical containment check under the configured flight folder.

use crate::mission::{self, Mission};
use crate::player::{Cause, Review};
use cometa_core::replay::ReplaySample;
use cometa_core::sightings::Sighting;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_SAMPLES: usize = 20_000;
const MAX_ROUTE_POINTS: usize = 4_000;

pub(crate) fn list(root: &Path) -> Arc<Vec<Mission>> {
    mission::history_readonly(root)
}

/// Every flight with its recordings and photos. Reads all of them.
pub(crate) fn attached(root: &Path) -> Vec<Mission> {
    let mut missions = list(root).to_vec();
    missions.iter_mut().for_each(|m| m.attach(root));
    missions
}

pub(crate) fn find(root: &Path, id: &str) -> Option<Mission> {
    if !safe_id(id) {
        return None;
    }
    list(root).iter().find(|m| m.id == id).cloned()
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

fn entry(root: &Path, path: &Path, kind: &str, name: &str) -> Option<Value> {
    let path = within(root, path)?;
    let meta = path.metadata().ok()?;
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
        if let Some(v) = entry(root, &json_path(m, root), "json", &format!("{}.json", m.id)) {
            out.push(v);
        }
    }
    if let Some(csv) = m.csv_path.as_deref() {
        if within(root, csv).is_some() {
            let name = csv
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("flight.csv");
            if let Some(v) = entry(root, csv, "csv", name) {
                out.push(v);
            }
        }
    }
    let (pdf, geo) = report_paths(m, root);
    if let Some(v) = entry(root, &pdf, "pdf", "report.pdf") {
        out.push(v);
    }
    if let Some(v) = entry(root, &geo, "geojson", "track.geojson") {
        out.push(v);
    }
    for (kind, label, track) in video_tracks(m, root) {
        if let Some(v) = entry(root, track, kind, label) {
            out.push(v);
        }
    }
    out
}

fn video_tracks<'a>(m: &'a Mission, root: &Path) -> Vec<(&'static str, &'static str, &'a Path)> {
    let mut out = Vec::new();
    for clip in &m.videos {
        if out.iter().any(|(k, _, _)| *k == "video-clean")
            && out.iter().any(|(k, _, _)| *k == "video-hud")
        {
            break;
        }
        if let Some(t) = &clip.clean {
            if !out.iter().any(|(k, _, _)| *k == "video-clean")
                && within(root, t.path.as_path()).is_some()
            {
                out.push(("video-clean", "clean.mp4", t.path.as_path()));
            }
        }
        if let Some(t) = &clip.hud {
            if !out.iter().any(|(k, _, _)| *k == "video-hud")
                && within(root, t.path.as_path()).is_some()
            {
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
            let stride = line.len().div_ceil(MAX_ROUTE_POINTS);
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
    attached_detail(&m, root, summary(&m, root))
}

/// The cloud exporter already attached media and generated the summary.
/// Reuse both instead of cloning tracks and scanning the folder a second time.
pub(super) fn attached_detail(m: &Mission, root: &Path, mut out: Value) -> Value {
    if let Some(obj) = out.as_object_mut() {
        obj.insert("samples_data".into(), json!(sample_points(m)));
        obj.insert("route".into(), json!(route(m)));
        obj.insert("incidents_data".into(), json!(incidents(m)));
        obj.insert(
            "videos".into(),
            json!(video_tracks(m, root)
                .into_iter()
                .map(|(kind, name, _)| json!({"kind": kind, "name": name}))
                .collect::<Vec<_>>()),
        );
        obj.insert("files_data".into(), json!(files(m, root)));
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

/// The recordings have to be attached already.
pub(crate) fn resolve_file(root: &Path, m: &Mission, kind: &str) -> Option<FileLink> {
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
            let tracks = video_tracks(m, root);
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

// ---------------------------------------------------------------------------
// Media catalog: photos, sighting trios and mission videos for the gallery.
// Read-only: every path is built from the folder layout and re-checked with a
// canonical containment test before serving bytes.
// ---------------------------------------------------------------------------

fn local_stamp(text: &str, fmt: &str) -> Option<f64> {
    let naive = chrono::NaiveDateTime::parse_from_str(text, fmt).ok()?;
    let millis = naive
        .and_local_timezone(chrono::Local)
        .earliest()
        .map(|d| d.timestamp_millis())
        // A local time inside a DST gap still gets a stable order key.
        .unwrap_or_else(|| naive.and_utc().timestamp_millis());
    Some(millis as f64 / 1000.)
}

fn mtime_s(path: &Path) -> Option<f64> {
    path.symlink_metadata()
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs_f64())
}

fn plain_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(items) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = items
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file() && !t.is_symlink()))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn plain_folders(dir: &Path) -> Vec<PathBuf> {
    let Ok(items) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = items
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn safe_session(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 80
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn digits_only(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit())
}

fn media_name_safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn small_file(path: &Path) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.is_symlink() || meta.len() > 4_000_000 {
        return None;
    }
    std::fs::read(path).ok()
}

/// Full gallery catalog: `{ items: [...], counts: {video, photo, sighting}, total }`.
/// Each item carries its linked mission when the journal already owns it.
pub(crate) fn media(root: &Path, missions: &[Mission]) -> Value {
    let mut photo_owner: HashMap<PathBuf, String> = HashMap::new();
    let mut sighting_owner: HashMap<PathBuf, String> = HashMap::new();
    let mut meta: HashMap<String, (String, String, f64, f64)> = HashMap::new();
    for m in missions {
        let title = m.title();
        let source = m.source.clone();
        let start = m.first();
        let duration = m.playback_duration();
        meta.insert(m.id.clone(), (title, source, start, duration));
        for p in &m.photos {
            if p.confidence.is_some() {
                sighting_owner.insert(p.path.clone(), m.id.clone());
            } else {
                photo_owner.insert(p.path.clone(), m.id.clone());
            }
        }
    }

    let mut items: Vec<Value> = Vec::new();
    let mut counts = [0usize; 3]; // video, photo, sighting

    for path in plain_entries(root) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stamp) = name
            .strip_prefix("foto-")
            .and_then(|n| n.strip_suffix(".png"))
        else {
            continue;
        };
        let Some(time) = local_stamp(stamp, "%Y%m%d-%H%M%S-%3f") else {
            continue;
        };
        let Some(meta_file) = path
            .symlink_metadata()
            .ok()
            .filter(|m| m.is_file() && !m.file_type().is_symlink())
        else {
            continue;
        };
        let (mission_id, mission, source) = match photo_owner.get(&path) {
            Some(id) => {
                let (title, source) = meta
                    .get(id)
                    .map(|(t, s, _, _)| (t.clone(), s.clone()))
                    .unwrap_or_default();
                (id.clone(), title, source)
            }
            None => (String::new(), String::new(), String::new()),
        };
        items.push(json!({
            "id": format!("photo:{name}"),
            "kind": "photo",
            "name": name,
            "time": round(time, 3),
            "size": meta_file.len(),
            "url": format!("/api/media/photo/{name}"),
            "thumb_url": format!("/api/media/photo/{name}"),
            "mission_id": mission_id,
            "mission": mission,
            "source": source,
        }));
        counts[1] += 1;
    }

    let avistamientos = root.join("avistamientos");
    let avistamientos_ok = within(root, &avistamientos).is_some()
        && std::fs::symlink_metadata(&avistamientos)
            .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    for folder in if avistamientos_ok {
        plain_folders(&avistamientos)
    } else {
        Vec::new()
    } {
        let Some(session) = folder.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !safe_session(session) {
            continue;
        }
        for path in plain_entries(&folder) {
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !digits_only(stem) {
                continue;
            }
            let Some(bytes) = small_file(&path) else {
                continue;
            };
            let Ok(event) = serde_json::from_slice::<Sighting>(&bytes) else {
                continue;
            };
            let png = folder.join(format!("{stem}.png"));
            let mini = folder.join(format!("{stem}-mini.png"));
            let Some(png_meta) = png
                .symlink_metadata()
                .ok()
                .filter(|m| m.is_file() && !m.file_type().is_symlink())
            else {
                continue;
            };
            let has_mini = mini
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink());
            let time = local_stamp(&event.ts, "%Y-%m-%d %H:%M:%S")
                .or_else(|| mtime_s(&path))
                .unwrap_or(0.);
            let (mission_id, mission, source) = match sighting_owner.get(&png) {
                Some(id) => (
                    id.clone(),
                    meta.get(id)
                        .map(|(t, _, _, _)| t.clone())
                        .unwrap_or_default(),
                    meta.get(id)
                        .map(|(_, s, _, _)| s.clone())
                        .unwrap_or_default(),
                ),
                None => (String::new(), String::new(), String::new()),
            };
            let (lat, lon) = cometa_core::sightings::clean_pos(event.lat.zip(event.lon));
            let full_url = format!("/api/media/sighting/{session}/{stem}");
            let thumb_url = if has_mini {
                format!("/api/media/sighting/{session}/{stem}/mini")
            } else {
                full_url.clone()
            };
            items.push(json!({
                "id": format!("sighting:{session}/{stem}"),
                "kind": "sighting",
                "name": stem,
                "session": session,
                "time": round(time, 3),
                "size": png_meta.len(),
                "url": full_url,
                "thumb_url": thumb_url,
                "has_mini": has_mini,
                "confidence": round(event.conf, 3),
                "threshold": round(event.threshold, 3),
                "model": event.model,
                "source": source,
                "origin": event.source,
                "lat": lat,
                "lon": lon,
                "height_m": event.height_m,
                "mission_id": mission_id,
                "mission": mission,
            }));
            counts[2] += 1;
        }
    }

    for m in missions {
        let tracks = video_tracks(m, root);
        if tracks.is_empty() {
            continue;
        }
        let (title, source, start, duration) = meta.get(&m.id).cloned().unwrap_or_else(|| {
            (
                m.title(),
                m.source.clone(),
                m.first(),
                m.playback_duration(),
            )
        });
        let mut variants: Vec<Value> = Vec::new();
        let mut total_size = 0u64;
        for (kind, name, path) in &tracks {
            let Some(contained) = within(root, path) else {
                continue;
            };
            let Some(file_meta) = contained.metadata().ok().filter(|v| v.is_file()) else {
                continue;
            };
            total_size += file_meta.len();
            variants.push(json!({
                "kind": kind,
                "name": name,
                "size": file_meta.len(),
                "url": format!("/api/file/{}/{}", m.id, kind),
            }));
        }
        if variants.is_empty() {
            continue;
        }
        let primary = variants
            .iter()
            .find(|v| v["kind"] == "video-clean")
            .or_else(|| variants.first())
            .and_then(|v| v["url"].as_str())
            .unwrap_or("");
        items.push(json!({
            "id": format!("video:{}", m.id),
            "kind": "video",
            "mission_id": m.id,
            "title": title,
            "name": format!("vuelo-{}.mp4", m.id),
            "time": round(start, 3),
            "duration_s": round(duration, 3),
            "size": total_size,
            "source": source,
            "url": primary,
            "partial": m.videos.iter().any(|c| c.partial),
            "variants": variants,
        }));
        counts[0] += 1;
    }

    items.sort_by(|a, b| {
        let ta = a["time"].as_f64().unwrap_or(0.);
        let tb = b["time"].as_f64().unwrap_or(0.);
        tb.total_cmp(&ta)
            .then_with(|| {
                a["kind"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["kind"].as_str().unwrap_or(""))
            })
            .then_with(|| {
                a["id"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["id"].as_str().unwrap_or(""))
            })
    });
    let total = items.len();
    json!({
        "items": items,
        "counts": {
            "video": counts[0],
            "photo": counts[1],
            "sighting": counts[2],
        },
        "total": total,
    })
}

/// Resolve a `/api/media/<kind>/<rest>` request to a contained image file.
/// Named patterns only: photos `foto-*.png` in the root and sighting images
/// `NNN.png` / `NNN-mini.png` inside `avistamientos/<session>/`.
pub(crate) fn resolve_media(root: &Path, kind: &str, rest: &str) -> Option<FileLink> {
    let (path, name, json) = match kind {
        "photo" => {
            if rest.contains('/')
                || !rest.starts_with("foto-")
                || !rest.ends_with(".png")
                || !media_name_safe(rest)
            {
                return None;
            }
            let stamp = rest
                .strip_prefix("foto-")
                .and_then(|n| n.strip_suffix(".png"))?;
            local_stamp(stamp, "%Y%m%d-%H%M%S-%3f")?;
            (root.join(rest), rest.to_string(), None)
        }
        "sighting" => {
            let mut parts = rest.splitn(3, '/');
            let session = parts.next()?;
            let id = parts.next()?;
            let variant = parts.next();
            if !safe_session(session) || !digits_only(id) {
                return None;
            }
            let file = match variant {
                None => format!("{id}.png"),
                Some("mini") => format!("{id}-mini.png"),
                _ => return None,
            };
            let folder = root.join("avistamientos").join(session);
            (
                folder.join(&file),
                file,
                Some(folder.join(format!("{id}.json"))),
            )
        }
        _ => return None,
    };
    // Refuse direct symlinks before resolving the canonical path.
    let raw = std::fs::symlink_metadata(&path).ok()?;
    if raw.file_type().is_symlink() {
        return None;
    }
    let path = within(root, &path)?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    if let Some(json) = json {
        within(root, &json)?;
        let json_meta = std::fs::symlink_metadata(&json).ok()?;
        if !json_meta.is_file() || json_meta.file_type().is_symlink() {
            return None;
        }
    }
    Some(FileLink {
        path,
        name,
        mime: "image/png",
        range: false,
    })
}

#[cfg(test)]
mod media_tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn media_catalog_lists_photos_and_sightings_and_keeps_the_door_closed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join("foto-20261012-104200-123.png"), b"png");
        write(&root.join("secreto.png"), b"nope");
        let session = root.join("avistamientos/2026-10-12_104200");
        write(&session.join("001.png"), b"big");
        write(&session.join("001-mini.png"), b"mini");
        write(
            &session.join("001.json"),
            br#"{"id":1,"session":"2026-10-12_104200","ts":"2026-10-12 10:42:00","lat":40.1,"lon":-3.7,"height_m":10.0,"conf":0.91,"threshold":0.5,"source":"HDMI","model":"bisonte"}"#,
        );
        // JSON without its PNG must not appear in the catalog.
        write(
            &session.join("002.json"),
            br#"{"id":2,"session":"2026-10-12_104200","ts":"2026-10-12 10:43:00","conf":0.5,"threshold":0.5,"source":"HDMI"}"#,
        );
        // Legacy sighting without `model` stays readable thanks to serde default.
        write(&session.join("003.png"), b"legacy");
        write(
            &session.join("003.json"),
            br#"{"id":3,"session":"2026-10-12_104200","ts":"2026-10-12 10:41:00","conf":0.6,"threshold":0.5,"source":"auto"}"#,
        );

        let catalog = media(root, &attached(root));
        let items = catalog["items"].as_array().unwrap();
        assert_eq!(items.len(), 3, "{catalog}");
        assert_eq!(catalog["counts"]["photo"], 1);
        assert_eq!(catalog["counts"]["sighting"], 2);
        assert_eq!(catalog["counts"]["video"], 0);
        assert_eq!(catalog["total"], 3);
        let legacy = items
            .iter()
            .find(|i| i["kind"] == "sighting" && i["name"] == "003")
            .expect("legacy sighting without model");
        assert_eq!(legacy["model"], "");
        assert_eq!(
            legacy["thumb_url"], legacy["url"],
            "sin miniatura se sirve la imagen completa"
        );
        let photo = items.iter().find(|i| i["kind"] == "photo").unwrap();
        assert_eq!(photo["name"], "foto-20261012-104200-123.png");
        assert!(photo["time"].as_f64().unwrap() > 1_700_000_000.0);
        let sighting = items.iter().find(|i| i["kind"] == "sighting").unwrap();
        assert_eq!(sighting["name"], "001");
        assert_eq!(sighting["model"], "bisonte");
        assert!(sighting["thumb_url"]
            .as_str()
            .unwrap()
            .ends_with("/001/mini"));

        let link = resolve_media(root, "photo", "foto-20261012-104200-123.png").unwrap();
        assert_eq!(link.mime, "image/png");
        assert!(resolve_media(root, "sighting", "2026-10-12_104200/001").is_some());
        assert!(resolve_media(root, "sighting", "2026-10-12_104200/001/mini").is_some());
        #[cfg(unix)]
        {
            // A symlinked photo is refused even when its target stays inside root.
            let link = root.join("foto-20261012-104201-000.png");
            std::os::unix::fs::symlink(root.join("foto-20261012-104200-123.png"), &link).unwrap();
            assert!(resolve_media(root, "photo", "foto-20261012-104201-000.png").is_none());
        }

        for bad in [
            ("photo", "secreto.png"),
            ("photo", "foto-../secreto.png"),
            ("photo", "foto-20261012-104200-123.png/../x"),
            ("photo", "foto-no-es-fecha.png"),
            ("sighting", "../x/001"),
            ("sighting", "2026-10-12_104200/002"),
            ("sighting", "2026-10-12_104200/001/other"),
            ("sighting", "2026-10-12_104200/0%2f01"),
            ("video", "x"),
        ] {
            assert!(
                resolve_media(root, bad.0, bad.1).is_none(),
                "aceptó {bad:?}"
            );
        }
    }
}
