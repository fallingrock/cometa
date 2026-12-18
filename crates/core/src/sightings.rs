//! Almacén de avistamientos en hilo aparte (port de `ally_neo/sightings.py`).
//!
//! Nunca bloquea la UI: `save` devuelve un id al instante, un hilo escribe PNG/miniatura/JSON
//! como un grupo con el JSON al final y publica el resultado en `results`. Cola acotada a 8.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::encounters::{Box, EncounterEvent, FrameMetadata};

const MAX_PENDING: usize = 8;
const MINI_SIZE: (u32, u32) = (176, 112);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sighting {
    pub id: u64,
    pub session: String,
    pub ts: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub height_m: Option<f64>,
    pub conf: f64,
    pub threshold: f64,
    pub source: String,
    /// Modelo FAUNA que produjo el avistamiento (encabezado "model=..." del JSON).
    #[serde(default)]
    pub model: String,
    #[serde(skip)]
    pub png: PathBuf,
    #[serde(skip)]
    pub mini: PathBuf,
    #[serde(skip)]
    pub json: PathBuf,
}

#[derive(Debug, Clone)]
pub struct SightingError {
    pub id: Option<u64>,
    pub message: String,
}

// Uno por avistamiento por un canal: el tamaño del enum no importa (en Windows
// `Sighting` supera el umbral de clippy por el tamaño de PathBuf).
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum SightingResult {
    Saved(Sighting),
    Error(SightingError),
}

/// Lat/lon saneados: finitos, dentro de rango y no (0, 0). 6 decimales.
pub fn clean_pos(pos: Option<(f64, f64)>) -> (Option<f64>, Option<f64>) {
    let Some((lat, lon)) = pos else {
        return (None, None);
    };
    if !lat.is_finite() || !lon.is_finite() {
        return (None, None);
    }
    if (lat.abs() < 1e-6 && lon.abs() < 1e-6) || lat.abs() > 90.0 || lon.abs() > 180.0 {
        return (None, None);
    }
    let round6 = |v: f64| (v * 1e6).round() / 1e6;
    (Some(round6(lat)), Some(round6(lon)))
}

#[derive(Debug)]
struct SaveJob {
    replace: bool,
    keep_labels: bool,
    sighting: Sighting,
    rgb: Arc<Vec<u8>>,
    w: u32,
    h: u32,
    boxes: Vec<Box>,
}

#[derive(Debug)]
enum Job {
    Save(std::boxed::Box<SaveJob>),
    Quit,
}

/// Sesión = carpeta `<root>/avistamientos/<AAAA-MM-DD_HHMMSS>/`; ids desde 001.
pub struct SightingStore {
    pub folder: PathBuf,
    session: String,
    jobs: mpsc::SyncSender<Job>,
    results_tx: mpsc::Sender<SightingResult>,
    pub results: Mutex<mpsc::Receiver<SightingResult>>,
    next_id: AtomicU64,
    closed: AtomicBool,
    /// Serialises enqueue against close so no Save lands behind Job::Quit.
    gate: Mutex<()>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl SightingStore {
    pub fn new(root: Option<&Path>, session: Option<String>) -> std::io::Result<Arc<Self>> {
        let session =
            session.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string());
        let base = root
            .map(Path::to_path_buf)
            .unwrap_or_else(crate::cred::user_dir);
        let folder = unique_folder(&base.join("avistamientos"), &session);
        std::fs::create_dir_all(&folder)?;
        let (jobs_tx, jobs_rx) = mpsc::sync_channel::<Job>(MAX_PENDING);
        let (results_tx, results_rx) = mpsc::channel::<SightingResult>();
        let results_tx2 = results_tx.clone();
        let known: Arc<Mutex<std::collections::HashMap<u64, Sighting>>> = Arc::default();
        let known2 = known.clone();
        let folder2 = folder.clone();
        let thread = std::thread::Builder::new()
            .name("cometa-sightings".into())
            .spawn(move || run_store(jobs_rx, results_tx, known2, folder2))?;
        Ok(Arc::new(Self {
            folder,
            session,
            jobs: jobs_tx,
            results_tx: results_tx2,
            results: Mutex::new(results_rx),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            gate: Mutex::new(()),
            thread: Mutex::new(Some(thread)),
        }))
    }

    /// Encola un avistamiento: devuelve el id al instante. Los ficheros los escribe el hilo.
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &self,
        rgb: Vec<u8>,
        w: u32,
        h: u32,
        boxes: Vec<Box>,
        conf: f64,
        threshold: f64,
        pos: Option<(f64, f64)>,
        height_m: Option<f64>,
        source: &str,
    ) -> u64 {
        self.save_with_model(
            rgb, w, h, boxes, conf, threshold, pos, height_m, source, "YOLO",
        )
    }

    /// Igual que `save`, con el nombre completo del modelo para el JSON.
    #[allow(clippy::too_many_arguments)]
    pub fn save_with_model(
        &self,
        rgb: Vec<u8>,
        w: u32,
        h: u32,
        boxes: Vec<Box>,
        conf: f64,
        threshold: f64,
        pos: Option<(f64, f64)>,
        height_m: Option<f64>,
        source: &str,
        model: &str,
    ) -> u64 {
        let metadata = FrameMetadata {
            pos,
            height_m,
            captured_at: std::time::Instant::now(),
            received_at: std::time::SystemTime::now(),
        };
        self.enqueue(
            None,
            Arc::new(rgb),
            w,
            h,
            boxes,
            conf,
            metadata,
            Some((threshold, source, model)),
        )
    }

    /// A better photo replaces the original measurements together with the pixels.
    pub fn save_event(
        &self,
        previous: Option<u64>,
        event: &EncounterEvent,
        threshold: f64,
        model: &str,
    ) -> u64 {
        let metadata = FrameMetadata {
            pos: event.pos,
            height_m: event.height_m,
            captured_at: event.captured_at,
            received_at: event.received_at,
        };
        self.enqueue(
            previous,
            event.rgb.clone(),
            event.w,
            event.h,
            event.boxes.clone(),
            event.best_conf,
            metadata,
            Some((threshold, "auto", model)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue(
        &self,
        previous: Option<u64>,
        rgb: Arc<Vec<u8>>,
        w: u32,
        h: u32,
        boxes: Vec<Box>,
        conf: f64,
        metadata: FrameMetadata,
        labels: Option<(f64, &str, &str)>,
    ) -> u64 {
        let (threshold, source, model) = labels.unwrap_or_default();
        let sid = previous.unwrap_or_else(|| self.next_id.fetch_add(1, Ordering::Relaxed));
        let (lat, lon) = clean_pos(metadata.pos);
        let round4 = |v: f64| (v * 1e4).round() / 1e4;
        let sighting = Sighting {
            id: sid,
            session: self.session.clone(),
            ts: chrono::DateTime::<chrono::Local>::from(metadata.received_at)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            lat,
            lon,
            height_m: metadata.height_m.map(|v| (v * 100.0).round() / 100.0),
            conf: round4(conf),
            threshold: round4(threshold),
            source: source.into(),
            model: model.into(),
            png: self.folder.join(format!("{sid:03}.png")),
            mini: self.folder.join(format!("{sid:03}-mini.png")),
            json: self.folder.join(format!("{sid:03}.json")),
        };
        let job = SaveJob {
            replace: previous.is_some(),
            keep_labels: labels.is_none(),
            sighting,
            rgb,
            w,
            h,
            boxes,
        };
        let _gate = crate::sync::lock(&self.gate);
        if self.closed.load(Ordering::Acquire) {
            let _ = self.results_tx.send(SightingResult::Error(SightingError {
                id: Some(sid),
                message: "almacén de avistamientos cerrado".into(),
            }));
            return sid;
        }
        if let Err(error) = self.jobs.try_send(Job::Save(std::boxed::Box::new(job))) {
            let _ = self.results_tx.send(SightingResult::Error(SightingError {
                id: Some(sid),
                message: match error {
                    mpsc::TrySendError::Full(_) => "cola de guardado llena",
                    mpsc::TrySendError::Disconnected(_) => "almacén de avistamientos cerrado",
                }
                .into(),
            }));
        }
        sid
    }

    /// Mejor foto de un encuentro fusionado: solo si `conf` supera la guardada.
    pub fn update_best(&self, sid: u64, rgb: Vec<u8>, w: u32, h: u32, boxes: Vec<Box>, conf: f64) {
        // The legacy API supplies no position. A replacement must not inherit
        // the location of the previous image.
        let metadata = FrameMetadata {
            pos: None,
            height_m: None,
            captured_at: std::time::Instant::now(),
            received_at: std::time::SystemTime::now(),
        };
        self.enqueue(Some(sid), Arc::new(rgb), w, h, boxes, conf, metadata, None);
    }

    pub fn drain_results(&self) -> Vec<SightingResult> {
        let mut out = Vec::new();
        if let Ok(rx) = self.results.lock() {
            while let Ok(r) = rx.try_recv() {
                out.push(r);
            }
        }
        out
    }

    /// Avistamientos guardados en la sesión (lee los JSON de la carpeta).
    pub fn list(&self) -> Vec<Sighting> {
        let mut items = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return items;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            #[derive(Deserialize)]
            struct Disk {
                id: u64,
                session: String,
                ts: String,
                lat: Option<f64>,
                lon: Option<f64>,
                height_m: Option<f64>,
                conf: f64,
                threshold: f64,
                source: String,
                #[serde(default)]
                model: String,
            }
            let Ok(d) = serde_json::from_str::<Disk>(&text) else {
                continue;
            };
            let sid = d.id;
            items.push(Sighting {
                id: sid,
                session: d.session,
                ts: d.ts,
                lat: d.lat,
                lon: d.lon,
                height_m: d.height_m,
                conf: d.conf,
                threshold: d.threshold,
                source: d.source,
                model: d.model,
                png: self.folder.join(format!("{sid:03}.png")),
                mini: self.folder.join(format!("{sid:03}-mini.png")),
                json: path,
            });
        }
        items.sort_by_key(|s| s.id);
        items
    }

    pub fn close(&self) {
        {
            let _gate = crate::sync::lock(&self.gate);
            if self.closed.swap(true, Ordering::AcqRel) {
                return;
            }
            let _ = self.jobs.send(Job::Quit);
        }
        if let Some(t) = crate::sync::lock(&self.thread).take() {
            let _ = t.join();
        }
        // Sesión sin avistamientos: no dejar una carpeta vacía por arranque.
        let _ = std::fs::remove_dir(&self.folder);
    }
}

fn unique_folder(base: &Path, name: &str) -> PathBuf {
    let mut candidate = base.join(name);
    let mut suffix = 2;
    while candidate.exists() {
        candidate = base.join(format!("{name}-{suffix}"));
        suffix += 1;
    }
    candidate
}

fn run_store(
    jobs: mpsc::Receiver<Job>,
    results: mpsc::Sender<SightingResult>,
    known: Arc<Mutex<std::collections::HashMap<u64, Sighting>>>,
    _folder: PathBuf,
) {
    while let Ok(Job::Save(mut job)) = jobs.recv() {
        let sid = job.sighting.id;
        if job.replace {
            let Some(current) = crate::sync::lock(&known).get(&sid).cloned() else {
                let _ = results.send(SightingResult::Error(SightingError {
                    id: Some(sid),
                    message: "avistamiento desconocido".into(),
                }));
                continue;
            };
            if job.sighting.conf <= current.conf {
                let _ = results.send(SightingResult::Saved(current));
                continue;
            }
            if job.keep_labels {
                job.sighting.source = current.source;
                job.sighting.threshold = current.threshold;
                job.sighting.model = current.model;
            }
        }
        match write_sighting(&job.sighting, job.rgb, job.w, job.h, &job.boxes) {
            Ok(()) => {
                crate::sync::lock(&known).insert(sid, job.sighting.clone());
                let _ = results.send(SightingResult::Saved(job.sighting));
            }
            Err(e) => {
                let _ = results.send(SightingResult::Error(SightingError {
                    id: Some(sid),
                    message: e,
                }));
            }
        }
    }
}

fn write_sighting(
    sighting: &Sighting,
    rgb: Arc<Vec<u8>>,
    w: u32,
    h: u32,
    boxes: &[Box],
) -> Result<(), String> {
    if rgb.is_empty()
        || (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(3))
            != Some(rgb.len())
    {
        return Err("frame RGB inconsistente".into());
    }
    let mut img = image::RgbImage::from_raw(w, h, Arc::unwrap_or_clone(rgb))
        .ok_or_else(|| "frame RGB inconsistente".to_string())?;
    let color = if sighting.source == "auto" {
        image::Rgb([0xFF, 0xB2, 0x00]) // ámbar
    } else {
        image::Rgb([0xED, 0xED, 0xED]) // blanco
    };
    for b in boxes {
        draw_rect(&mut img, *b, color);
    }
    // Miniatura letterbox 176×112 sobre fondo oscuro.
    let thumb = image::imageops::resize(
        &img,
        MINI_SIZE.0,
        MINI_SIZE.1,
        image::imageops::FilterType::Triangle,
    );
    let (tw, th) = thumb.dimensions();
    let scale = (MINI_SIZE.0 as f64 / w as f64).min(MINI_SIZE.1 as f64 / h as f64);
    let (nw, nh) = ((w as f64 * scale) as u32, (h as f64 * scale) as u32);
    let thumb = if tw != nw || th != nh {
        image::imageops::resize(
            &img,
            nw.max(1),
            nh.max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        thumb
    };
    let mut mini = image::RgbImage::from_pixel(MINI_SIZE.0, MINI_SIZE.1, image::Rgb([10, 10, 10]));
    let (dx, dy) = (
        (MINI_SIZE.0 - thumb.width()) / 2,
        (MINI_SIZE.1 - thumb.height()) / 2,
    );
    image::imageops::overlay(&mut mini, &thumb, dx as i64, dy as i64);
    let payload = serde_json::json!({
        "id": sighting.id,
        "session": sighting.session,
        "ts": sighting.ts,
        "lat": sighting.lat,
        "lon": sighting.lon,
        "height_m": sighting.height_m,
        "conf": sighting.conf,
        "threshold": sighting.threshold,
        "source": sighting.source,
        "model": sighting.model,
        // Cajas en píxeles del frame original: sirven para reentrenar sin releer el PNG pintado.
        "frame": [w, h],
        "boxes": boxes.iter().map(|b| b.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>()).collect::<Vec<_>>(),
    });
    let mut json = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    json.push(b'\n');
    let png = encode_png(&img)?;
    drop(img);
    let mini = encode_png(&mini)?;
    // Tanto Misiones como list() descubren el conjunto por su JSON. Debe ser
    // el primero en retirarse y el último en publicarse al mejorar una foto.
    crate::file_set::publish([
        (&sighting.png, png.as_slice()),
        (&sighting.mini, mini.as_slice()),
        (&sighting.json, json.as_slice()),
    ])
    .map_err(|e| e.to_string())
}

fn draw_rect(img: &mut image::RgbImage, b: Box, color: image::Rgb<u8>) {
    let (w, h) = img.dimensions();
    let x1 = (b[0] as i64).clamp(0, w as i64 - 1) as u32;
    let x2 = (b[2] as i64).clamp(0, w as i64 - 1) as u32;
    let y1 = (b[1] as i64).clamp(0, h as i64 - 1) as u32;
    let y2 = (b[3] as i64).clamp(0, h as i64 - 1) as u32;
    for t in 0..3u32 {
        let yy1 = (y1 + t).min(h - 1);
        let yy2 = y2.saturating_sub(t);
        for x in x1..=x2 {
            img.put_pixel(x, yy1, color);
            img.put_pixel(x, yy2, color);
        }
        let xx1 = (x1 + t).min(w - 1);
        let xx2 = x2.saturating_sub(t);
        for y in y1..=y2 {
            img.put_pixel(xx1, y, color);
            img.put_pixel(xx2, y, color);
        }
    }
}

fn encode_png(img: &image::RgbImage) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buffer, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(buffer.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_pos_rules() {
        assert_eq!(clean_pos(Some((42., 0.))), (Some(42.), Some(0.)));
        assert_eq!(clean_pos(None), (None, None));
        assert_eq!(clean_pos(Some((0.0, 0.0))), (None, None));
        assert_eq!(clean_pos(Some((91.0, 0.5))), (None, None));
        assert_eq!(clean_pos(Some((f64::NAN, 1.0))), (None, None));
        assert_eq!(
            clean_pos(Some((40.123456789, -3.0))),
            (Some(40.123457), Some(-3.0))
        );
    }

    fn sample_event() -> EncounterEvent {
        EncounterEvent {
            kind: "new",
            encounter_id: 1,
            seq: 3,
            boxes: vec![],
            best_conf: 0.65,
            pos: Some((3., 4.)),
            height_m: Some(23.),
            captured_at: std::time::Instant::now(),
            received_at: std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
            ts: 0.,
            rgb: Arc::new(vec![10; 16 * 12 * 3]),
            w: 16,
            h: 12,
        }
    }

    fn next_result(store: &SightingStore) -> SightingResult {
        crate::sync::lock(&store.results)
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("respuesta del almacén")
    }

    #[test]
    fn better_event_replaces_pixels_and_measurements_together() {
        let root = tempfile::tempdir().unwrap();
        let store = SightingStore::new(Some(root.path()), Some("test".into())).unwrap();
        let mut event = sample_event();
        let sid = store.save_event(None, &event, 0.25, "first");
        event.kind = "merge";
        event.best_conf = 0.95;
        event.pos = Some((5., 6.));
        event.height_m = Some(27.);
        event.received_at += std::time::Duration::from_secs(20);
        let stamp = event.received_at;
        event.rgb = Arc::new(vec![90; 16 * 12 * 3]);
        assert_eq!(store.save_event(Some(sid), &event, 0.4, "best"), sid);
        event.best_conf = 0.7;
        event.pos = None;
        event.height_m = None;
        event.received_at += std::time::Duration::from_secs(20);
        event.rgb = Arc::new(vec![120; 16 * 12 * 3]);
        store.save_event(Some(sid), &event, 0.1, "last");
        store.close();

        let mut items = store.list();
        assert_eq!(items.len(), 1);
        let item = items.pop().unwrap();
        assert_eq!(
            (item.lat, item.lon, item.height_m),
            (Some(5.), Some(6.), Some(27.))
        );
        assert_eq!((item.conf, item.threshold), (0.95, 0.4));
        assert_eq!(item.model, "best");
        assert_eq!(
            item.ts,
            chrono::DateTime::<chrono::Local>::from(stamp)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        );
        assert_eq!(item.json, store.folder.join("001.json"));
        assert_eq!(item.png, item.json.with_extension("png"));
        assert_eq!(item.mini, store.folder.join("001-mini.png"));
        let pixels = image::open(item.png).unwrap().to_rgb8();
        assert_eq!(pixels.get_pixel(0, 0).0, [90; 3]);
        let mini = image::open(item.mini).unwrap().to_rgb8();
        assert_eq!(mini.get_pixel(88, 56).0, [90; 3]);
    }

    #[test]
    fn failed_replacement_preserves_other_files_and_allows_retry() {
        let root = tempfile::tempdir().unwrap();
        let store = SightingStore::new(Some(root.path()), Some("test".into())).unwrap();
        let mut event = sample_event();
        let sid = store.save_event(None, &event, 0.25, "first");
        let SightingResult::Saved(saved) = next_result(&store) else {
            panic!("falta el primer avistamiento");
        };
        let contents = || [&saved.png, &saved.mini, &saved.json].map(|p| std::fs::read(p).unwrap());
        let original = contents();
        event.kind = "merge";
        event.best_conf = 0.95;
        event.pos = None;
        event.height_m = None;
        event.rgb = Arc::new(vec![90; 16 * 12 * 3]);

        let mut malformed = event.clone();
        malformed.w = 0;
        store.save_event(Some(sid), &malformed, 0.4, "incomplete");
        assert!(matches!(next_result(&store), SightingResult::Error(e) if e.id == Some(sid)));
        assert_eq!(contents(), original);

        for blocked in [&saved.mini, &saved.json] {
            let backup = root.path().join("original");
            std::fs::rename(blocked, &backup).unwrap();
            std::fs::create_dir(blocked).unwrap();
            let other = blocked.join("other");
            std::fs::write(&other, b"keep").unwrap();
            store.save_event(Some(sid), &event, 0.4, "failed");
            assert!(matches!(next_result(&store), SightingResult::Error(e) if e.id == Some(sid)));
            assert_eq!(std::fs::read(&other).unwrap(), b"keep");
            std::fs::remove_file(other).unwrap();
            std::fs::remove_dir(blocked).unwrap();
            std::fs::rename(backup, blocked).unwrap();
            assert_eq!(contents(), original);
        }

        // La confianza de una sustitución fallida no debe impedir otra válida.
        event.best_conf = 0.8;
        store.save_event(Some(sid), &event, 0.4, "retry");
        store.close();
        assert!(matches!(next_result(&store), SightingResult::Saved(s) if s.id == sid));
        let items = store.list();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].model, "retry");
        assert_eq!(items[0].conf, 0.8);
        assert_eq!((items[0].lat, items[0].height_m), (None, None));
        assert!(contents().iter().zip(&original).all(|(a, b)| a != b));
    }

    #[test]
    fn save_writes_png_mini_and_json_and_list_reads_them_back() {
        let root = tempfile::tempdir().unwrap();
        let store = SightingStore::new(Some(root.path()), Some("test".into())).unwrap();
        let boxes = vec![[10.0, 10.0, 50.0, 40.0, 0.9, 0.0]];
        let sid = store.save(
            vec![128u8; 64 * 48 * 3],
            64,
            48,
            boxes.clone(),
            0.9,
            0.25,
            Some((40.0, -3.0)),
            Some(12.5),
            "auto",
        );
        assert_eq!(sid, 1);
        let SightingResult::Saved(saved) = next_result(&store) else {
            panic!("falta el avistamiento");
        };
        assert!(saved.png.exists());
        assert!(saved.mini.exists());
        assert!(saved.json.exists());
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 1);
        assert_eq!(list[0].lat, Some(40.0));
        assert_eq!(list[0].source, "auto");
        // El JSON lleva las cajas para reentrenar.
        let text = std::fs::read_to_string(&list[0].json).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["boxes"][0][4].as_f64().unwrap(), 0.9);
        assert_eq!(value["frame"], serde_json::json!([64, 48]));
        // Mejor confianza: reescribe; peor: no.
        store.update_best(1, vec![128u8; 64 * 48 * 3], 64, 48, boxes.clone(), 0.5);
        store.update_best(1, vec![128u8; 64 * 48 * 3], 64, 48, boxes, 0.95);
        store.close();
        let list = store.list();
        assert!((list[0].conf - 0.95).abs() < 1e-9, "conf={}", list[0].conf);
        assert_eq!(
            (list[0].lat, list[0].lon, list[0].height_m),
            (None, None, None)
        );
        assert_eq!(list[0].source, "auto");
    }
}
