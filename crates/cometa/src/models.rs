//! The vision models: what there is, what is on this computer and the jobs that
//! change it. Looking up, downloading, checking and measuring run on their own
//! threads; the page only ever sees their state.
use crate::app::CometaApp;
use cometa_core::detect::{
    self,
    gpu::{self, Gpu},
    library::{self, Capacity, Installed, Weight},
    manifest::Availability,
    Catalog, DetectMode, Detector, Discovered, SafeDetector,
};
use cometa_core::{runtime::io, sync::lock, transfer::Transfer, video::RgbFrame};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::{collections::HashMap, thread::JoinHandle};

/// Model to select when a job ends, and the notice for the user.
pub type Done = (Option<String>, &'static str);
type Job = JoinHandle<Result<(Catalog, Vec<Installed>, Done), String>>;

/// Something seen in the picture of a trial: corners as parts of its size.
pub(crate) struct Found {
    pub(crate) area: [f64; 4],
    pub(crate) label: String,
    pub(crate) conf: f64,
}

pub(crate) struct Trial {
    pub(crate) video: bool,
    pub(crate) measurement: library::Measurement,
    /// The picture the boxes belong to, as JPEG.
    jpeg: Vec<u8>,
    pub(crate) boxes: Vec<Found>,
}

pub(crate) const TRIAL_SAMPLES: usize = 30;
const CANCELLED: &str = "Comprobación cancelada";

#[derive(Default)]
struct TrialProgress {
    completed: AtomicUsize,
    cancelled: AtomicBool,
}

impl TrialProgress {
    fn report(&self, completed: usize) -> Result<(), String> {
        if self.cancelled.load(Relaxed) {
            return Err("Cancelar".into());
        }
        self.completed.store(completed, Relaxed);
        Ok(())
    }
}

struct TrialJob {
    id: String,
    progress: Arc<TrialProgress>,
    handle: JoinHandle<Result<Trial, String>>,
}

/// How far the check of a family's files has got.
#[derive(Default)]
pub(crate) struct Check {
    pub(crate) read: AtomicU64,
    pub(crate) total: u64,
    cancelled: AtomicBool,
}

pub(crate) enum Kind {
    Download(Weight),
    Verify(String, Arc<Check>),
    Import,
    /// Changing which weight is active, or removing one.
    Files(Weight),
    /// The engine that uses the graphics card.
    Gpu,
}

pub struct Library {
    pub catalog: Arc<Catalog>,
    pub(crate) installed: Vec<Installed>,
    job: Option<(Kind, Job)>,
    pub(crate) transfer: Arc<Transfer>,
    measuring: Option<TrialJob>,
    pub(crate) results: HashMap<String, Result<Trial, String>>,
    /// Pictures of the trials, read by the server threads that lend them.
    pub(crate) pictures: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// Changes with every new result: it is part of the address of its picture.
    pub(crate) revision: u64,
    pub(crate) capacity: Option<Capacity>,
    sizing: Option<JoinHandle<Capacity>>,
    /// The page: its tab and the model of the open card.
    pub(crate) browsing: bool,
    pub(crate) shown: String,
    /// Whether vision can use the graphics card here. Tests answer for a Windows computer.
    pub(crate) gpu: fn() -> Option<Gpu>,
}

// Keep downloadable families first even with a custom manifest. Show
// local entries only when the file can be imported or actually runs here.
pub(crate) fn store_models(cat: &Catalog) -> Vec<&Discovered> {
    library::SOURCES
        .iter()
        .filter_map(|id| cat.by_id(id))
        .chain(cat.models.iter().filter(|m| {
            library::source(&m.spec.id).is_none()
                && (m.is_available()
                    || (m.available != detect::manifest::Availability::Unsupported
                        && library::can_import(&m.spec)))
        }))
        .collect()
}

/// File of an installed weight: equal before and after means nothing changed.
fn installed_file(w: Weight) -> Option<String> {
    library::inventory(&detect::manifest::models_dir())
        .into_iter()
        .find(|i| i.weight == w)
        .map(|i| i.file)
}

impl Library {
    pub fn new() -> Self {
        Self {
            catalog: Arc::new(Catalog::load()),
            installed: library::inventory(&detect::manifest::models_dir()),
            job: None,
            transfer: Default::default(),
            measuring: None,
            results: Default::default(),
            pictures: Default::default(),
            revision: 0,
            capacity: None,
            sizing: None,
            browsing: false,
            shown: library::RGB.into(),
            gpu: gpu::state,
        }
    }

    pub(crate) fn job(&self) -> Option<&Kind> {
        self.job.as_ref().map(|(kind, _)| kind)
    }

    /// Model being measured and samples done.
    pub(crate) fn measuring(&self) -> Option<(&str, usize)> {
        let job = self.measuring.as_ref()?;
        Some((&job.id, job.progress.completed.load(Relaxed)))
    }

    /// One thing at a time: files and measurements share the disk and the GPU.
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some() || self.measuring.is_some()
    }

    /// Opens the catalogue on one model.
    pub(crate) fn browse(&mut self, id: &str) {
        self.browsing = true;
        self.shown = id.into();
    }

    /// Asked once the page shows the advice, and again after installing.
    pub(crate) fn size_up(&mut self) {
        if self.capacity.is_none() && self.sizing.is_none() {
            self.sizing = Some(std::thread::spawn(Capacity::read));
        }
    }

    pub(crate) fn start(
        &mut self,
        kind: Kind,
        work: impl FnOnce() -> Result<Done, String> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let job = std::thread::spawn(move || {
            let done = work()?;
            let installed = library::inventory(&detect::manifest::models_dir());
            Ok((Catalog::load(), installed, done))
        });
        self.job = Some((kind, job));
    }

    /// Reads every byte of the files of one model and compares their hashes.
    pub(crate) fn verify(&mut self, id: &str) {
        if self.busy() {
            return;
        }
        let dir = detect::manifest::models_dir();
        let mine = self.installed.iter().filter(|i| i.weight.id == id);
        let mut total: u64 = mine.map(|i| i.bytes).sum();
        // A file from outside the store has no receipt: the catalogue reads it.
        if total == 0 {
            let path = self.catalog.by_id(id).map(|m| m.path.clone());
            total = path.and_then(|p| p.metadata().ok()).map_or(0, |m| m.len());
        }
        let check = Arc::new(Check {
            total,
            ..Default::default()
        });
        let (seen, family) = (check.clone(), id.to_owned());
        let job = std::thread::spawn(move || {
            let audited = library::audit_family(&dir, &family, &mut |n| {
                seen.read.fetch_add(n as u64, Relaxed);
                !seen.cancelled.load(Relaxed)
            });
            if seen.cancelled.load(Relaxed) {
                return Err(CANCELLED.into());
            }
            detect::manifest::forget_hashes(&dir);
            let catalog = Catalog::load();
            let mut installed = library::inventory(&dir);
            installed.retain(|i| i.weight.id != family);
            installed.extend(audited);
            let note = verification_note(&catalog, &installed, &family);
            Ok((catalog, installed, (None, note)))
        });
        self.job = Some((Kind::Verify(id.into(), check), job));
    }

    /// The two converted checkpoints are pinned. Other models follow the publisher.
    pub(crate) fn download(&mut self, w: Weight) {
        if self.busy() {
            return; // Keep Cancel wired to the transfer that is actually running.
        }
        let transfer = Arc::new(Transfer::default());
        self.transfer = transfer.clone();
        let repair = self.installed.iter().any(|i| i.weight == w && failed(i))
            || self
                .catalog
                .by_id(w.id)
                .is_some_and(|m| invalid(&m.available));
        self.start(Kind::Download(w), move || {
            let before = installed_file(w);
            io()?.block_on(library::download(w, &transfer))?;
            let note = match (before, installed_file(w)) {
                (_, Some(_)) if repair => "Modelo descargado y verificado",
                (Some(a), Some(b)) if a == b => "Ya tienes la última versión",
                (Some(_), _) => "Modelo actualizado a la última versión",
                _ => "Modelo descargado y verificado",
            };
            Ok((Some(w.id.to_owned()), note))
        });
    }

    /// The engine that uses the graphics card. It has to run the models in use before it stays.
    pub(crate) fn download_gpu(&mut self, in_use: Vec<String>) {
        if self.busy() || (self.gpu)() != Some(Gpu::Off) {
            return;
        }
        let transfer = Arc::new(Transfer::default());
        self.transfer = transfer.clone();
        self.start(Kind::Gpu, move || {
            io()?.block_on(gpu::download(&transfer, &in_use))?;
            Ok((None, "Tarjeta gráfica lista"))
        });
    }

    pub(crate) fn remove_gpu(&mut self) {
        if !self.busy() && (self.gpu)() == Some(Gpu::On) {
            gpu::remove();
        }
    }

    pub(crate) fn activate(&mut self, w: Weight) {
        self.start(Kind::Files(w), move || {
            library::activate(w).map(|()| (None, "Variante elegida"))
        });
    }

    pub(crate) fn remove(&mut self, w: Weight) {
        self.start(Kind::Files(w), move || {
            library::remove(w)?;
            Ok((None, "Modelo quitado"))
        });
    }

    pub(crate) fn import(&mut self, path: std::path::PathBuf, expected: Option<String>) {
        self.start(Kind::Import, move || {
            library::import_for(&path, expected.as_deref())
                .map(|id| (Some(id), "Modelo importado y verificado"))
        });
    }

    fn spawn_trial(
        &mut self,
        model: Discovered,
        video: bool,
        frame: impl FnOnce() -> Result<Arc<RgbFrame>, String> + Send + 'static,
    ) {
        if self.measuring.is_none() {
            let id = model.spec.id.clone();
            let progress = Arc::new(TrialProgress::default());
            let reporter = progress.clone();
            let handle = std::thread::spawn(move || {
                reporter.report(0)?;
                trial(&model, frame()?, video, &reporter)
            });
            self.measuring = Some(TrialJob {
                id,
                progress,
                handle,
            });
        }
    }

    /// Tries a model on a picture of the user, on its example or on the clip.
    pub(crate) fn measure(&mut self, id: &str, input: Input) {
        let Some(model) = self.catalog.by_id(id).filter(|m| m.is_available()) else {
            return;
        };
        if self.job.is_some() {
            return;
        }
        let model = model.clone();
        match input {
            Input::Photo(path) => {
                self.spawn_trial(model, false, move || Ok(Arc::new(open_image(&path)?)))
            }
            Input::Sample if model.spec.task == detect::Task::Detect && has_example(id) => self
                .spawn_trial(model, true, || {
                    benchmark_frame(&mut benchmark_clip()?, 13).map(Arc::new)
                }),
            Input::Sample if has_example(id) => {
                let bytes = example(id);
                self.spawn_trial(model, false, move || demo_frame(bytes));
            }
            Input::Sample => {}
        }
    }

    pub(crate) fn cancel(&mut self) {
        if let Some(job) = &self.measuring {
            job.progress.cancelled.store(true, Relaxed);
        }
        match self.job() {
            Some(Kind::Download(_) | Kind::Gpu) => self.transfer.cancel(),
            Some(Kind::Verify(_, check)) => check.cancelled.store(true, Relaxed),
            _ => {}
        }
    }

    fn forget(&mut self, id: &str) {
        self.results.remove(id);
        lock(&self.pictures).remove(id);
    }

    pub fn poll(&mut self) -> Option<Result<Done, String>> {
        if self.sizing.as_ref().is_some_and(|j| j.is_finished()) {
            self.capacity = self.sizing.take().and_then(|j| j.join().ok());
        }
        if self
            .measuring
            .as_ref()
            .is_some_and(|job| job.handle.is_finished())
        {
            let TrialJob {
                id,
                progress,
                handle: job,
            } = self.measuring.take()?;
            if progress.cancelled.load(Relaxed) {
                let _ = job.join();
                return None;
            }
            let mut result = job.join().unwrap_or_else(|_| Err("panic".into()));
            if let Ok(data) = &mut result {
                lock(&self.pictures).insert(id.clone(), std::mem::take(&mut data.jpeg));
                self.revision += 1;
            }
            self.results.insert(id, result);
        }
        if !self.job.as_ref()?.1.is_finished() {
            return None;
        }
        let (kind, job) = self.job.take()?;
        let result = job
            .join()
            .unwrap_or_else(|_| Err("No se pudieron comprobar los modelos".into()));
        Some(result.map(|(catalog, installed, done)| {
            self.catalog = Arc::new(catalog);
            self.installed = installed;
            // An import or a weight switch changes what this id runs: old trials go.
            if let Some(id) = &done.0 {
                self.forget(id);
            }
            // Installing changes the free memory the advice is based on.
            self.capacity = None;
            match kind {
                Kind::Download(w) | Kind::Files(w) => {
                    self.forget(w.id);
                    // A second download stays inactive until explicitly selected.
                    // Never show a benchmark for a different file on its card.
                    if self.installed.iter().any(|i| i.weight == w && i.active) && has_example(w.id)
                    {
                        if let Some(m) = self.catalog.by_id(w.id).filter(|m| m.is_available()) {
                            let bytes = example(w.id);
                            self.spawn_trial(m.clone(), false, move || demo_frame(bytes));
                        }
                    }
                }
                Kind::Verify(id, _) if done.1 == INTEGRITY_ERROR => self.forget(&id),
                _ => {}
            }
            done
        }))
    }
}

/// What a model is tried on.
pub(crate) enum Input {
    Photo(std::path::PathBuf),
    /// The clip for detectors, the example picture for classifiers.
    Sample,
}

/// How a model fits a live view, from its own measurement.
pub(crate) fn profile(m: &library::Measurement) -> &'static str {
    if !m.predictions.is_empty() || m.p95_ms >= 500. {
        "photo"
    } else if m.p95_ms <= 1000. / 12. {
        "live"
    } else {
        "occasional"
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.cancel();
        if let Some(job) = self.measuring.take() {
            let _ = job.handle.join();
        }
    }
}

pub fn selected(app: &CometaApp) -> Vec<String> {
    let s = &app.settings;
    let cat = &app.library.catalog;
    let available = |id: &str| {
        cat.models
            .iter()
            .any(|m| m.spec.id == id && m.is_available())
    };
    let vision: Vec<String> = s
        .vision_models
        .iter()
        .filter(|id| available(id))
        .cloned()
        .collect();
    if !vision.is_empty() {
        return vision;
    }
    if !s.fauna_model_id.is_empty() && available(&s.fauna_model_id) {
        return vec![s.fauna_model_id.clone()];
    }
    let active = cat
        .models
        .iter()
        .find(|m| {
            (m.spec.file == s.fauna_model.file_name() || m.spec.id == s.fauna_model.catalog_id())
                && m.is_available()
        })
        .or_else(|| cat.default());
    active.map(|m| vec![m.spec.id.clone()]).unwrap_or_default()
}

pub fn matches_mode(d: &Discovered, mode: DetectMode) -> bool {
    d.spec.task == detect::Task::Detect && d.spec.classes.iter().any(|name| mode.shows(name))
}
pub fn supports(d: &Discovered, mode: DetectMode) -> bool {
    d.is_available() && matches_mode(d, mode)
}

pub fn active(app: &CometaApp) -> Vec<String> {
    let ids = selected(app);
    app.library
        .catalog
        .models
        .iter()
        .filter(|m| ids.contains(&m.spec.id) && supports(m, app.settings.detect_mode))
        .map(|m| m.spec.id.clone())
        .collect()
}

pub fn engines(app: &mut CometaApp) -> Vec<Arc<dyn Detector>> {
    let ids = selected(app);
    let mut classes = Vec::new();
    let mut engines = Vec::new();
    for d in &app.library.catalog.models {
        if ids.contains(&d.spec.id) && supports(d, app.settings.detect_mode) {
            engines.push(Arc::new(SafeDetector::configured(
                &d.spec,
                d.path.clone(),
                app.settings.detect_mode,
                &mut classes,
            )) as Arc<dyn Detector>);
        }
    }
    detect::DetectorClasses::set(classes);
    engines
}

pub const INTEGRITY_ERROR: &str = "Hay archivos dañados. Descárgalos de nuevo.";

fn invalid(a: &Availability) -> bool {
    matches!(
        a,
        Availability::BadHash { .. } | Availability::BadSize { .. }
    )
}

fn failed(i: &Installed) -> bool {
    i.availability.as_ref().is_some_and(|a| !a.is_available())
}

/// What a check of one family found.
fn verification_note(catalog: &Catalog, installed: &[Installed], id: &str) -> &'static str {
    let mine = installed.iter().filter(|i| i.weight.id == id);
    let model = catalog.by_id(id);
    if mine.clone().any(failed) || model.is_some_and(|m| invalid(&m.available)) {
        INTEGRITY_ERROR
    } else if model.is_some_and(|m| m.is_available() && m.spec.sha256.is_none()) {
        "Hay archivos sin verificar."
    } else {
        "Archivos comprobados"
    }
}

pub fn status(d: &Discovered) -> String {
    match &d.available {
        detect::manifest::Availability::Available if d.spec.sha256.is_some() => {
            "Verificado · SHA-256".into()
        }
        detect::manifest::Availability::Available => "Local · sin hash".into(),
        detect::manifest::Availability::Missing if library::source(&d.spec.id).is_some() => {
            "Sin descargar".into()
        }
        detect::manifest::Availability::Missing => "Sin instalar".into(),
        detect::manifest::Availability::Unsupported => "Formato sin soporte en directo".into(),
        _ => "Integridad incorrecta".into(),
    }
}

// Don't measure a thermal detector against an RGB still.
pub(crate) fn has_example(id: &str) -> bool {
    id != "thermal-fire"
}

pub(crate) fn example(id: &str) -> &'static [u8] {
    match id {
        "thermal-fire" => &[],
        "forest-smoke" | "forest-smoke-nano" | "forest-fire" => {
            include_bytes!("../assets/demo/frame-27.jpg")
        }
        "bird-photo" => include_bytes!("../assets/demo/great-tit.jpg"),
        "forest-crowns" => include_bytes!("../assets/demo/frame-2.jpg"),
        "tree-photo" => include_bytes!("../assets/demo/frame-6.jpg"),
        _ => include_bytes!("../assets/demo/frame-13.jpg"),
    }
}

pub fn open_image(path: &std::path::Path) -> Result<cometa_core::video::RgbFrame, String> {
    let mut reader = image::ImageReader::open(path).map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(10000);
    limits.max_image_height = Some(10000);
    limits.max_alloc = Some(160_000_000);
    reader.limits(limits);
    let mut img = reader.decode().map_err(|e| e.to_string())?;
    if img.width().max(img.height()) > 2400 {
        img = img.thumbnail(2400, 2400);
    }
    Ok(cometa_core::video::RgbFrame {
        width: img.width(),
        height: img.height(),
        rgb: img.into_rgb8().into_raw().into(),
    })
}

fn demo_frame(bytes: &'static [u8]) -> Result<Arc<RgbFrame>, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .into_rgb8();
    Ok(Arc::new(RgbFrame {
        width: img.width(),
        height: img.height(),
        rgb: img.into_raw().into(),
    }))
}

/// Every weight of a family, smallest first within each precision.
pub(crate) fn weights_of(id: &str) -> Vec<Weight> {
    let mut options = library::weights(id).collect::<Vec<_>>();
    // All five sizes in each precision, independent of receipt order.
    if id == library::RGB {
        options.sort_by_key(|w| {
            (
                w.rgb_precision(),
                ["n", "s", "m", "l", "x"]
                    .iter()
                    .position(|k| w.key.starts_with(*k)),
            )
        });
    }
    options
}

#[test]
fn fresh_store_shows_all_supported_imports_and_only_real_downloads() {
    let mut cat = Catalog {
        models: detect::manifest::builtin_manifest()
            .models
            .into_iter()
            .map(|spec| Discovered {
                spec,
                path: Default::default(),
                available: Availability::Missing,
            })
            .collect(),
        warning: String::new(),
    };
    let ids = |cat: &Catalog| {
        store_models(cat)
            .iter()
            .map(|d| d.spec.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&cat).len(), 12);
    assert_eq!(
        ids(&cat)
            .iter()
            .map(|id| library::weights(id).count())
            .sum::<usize>(),
        21
    );
    assert_eq!(ids(&cat).last().unwrap(), "yolo26m-bambi");

    // Unknown files cannot be imported through a stock card. A supported
    // custom ONNX already on disk remains usable in the store.
    let local = cat
        .models
        .iter_mut()
        .find(|m| m.spec.id == "yolo26m-bambi")
        .unwrap();
    local.spec.file = "different.onnx".into();
    assert!(!library::can_import(&local.spec));
    assert_eq!(ids(&cat).len(), 11);
}

#[test]
fn both_rows_of_rgb_weights_are_offered_in_order() {
    let keys = weights_of(library::RGB)
        .iter()
        .map(|w| w.key)
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        ["n", "s-fp16", "m-fp16", "l-fp16", "x-fp16", "n-fp32", "s", "m", "l", "x"]
    );
    assert_eq!(weights_of("bird-photo").len(), 2);
}

#[test]
fn cancelled_trial_keeps_the_last_completed_sample() {
    use std::sync::atomic::Ordering::Relaxed;
    let progress = TrialProgress::default();
    progress.report(4).unwrap();
    progress.cancelled.store(true, Relaxed);
    assert!(progress.report(5).is_err());
    assert_eq!(progress.completed.load(Relaxed), 4);
}

#[cfg(test)]
pub(crate) fn verify_video_trial(model: &Discovered) {
    let frame = benchmark_frame(&mut benchmark_clip().unwrap(), 13).unwrap();
    let data = trial(model, Arc::new(frame), true, &TrialProgress::default())
        .unwrap()
        .measurement;
    assert_eq!(data.samples, 30);
    assert!(data.p95_ms >= data.ms && data.ms > 0.);
    assert!(!data.boxes.is_empty());
    println!(
        "video trial: {} samples={} p50={:.1} p95={:.1} missed={}",
        data.provider, data.samples, data.ms, data.p95_ms, data.over_deadline
    );
}

fn benchmark_clip() -> Result<cometa_core::mp4_reader::VideoReader, String> {
    let path = crate::field::file().map_err(|e| e.to_string())?;
    cometa_core::mp4_reader::VideoReader::open(std::path::Path::new(&path))
}

fn benchmark_frame(
    reader: &mut cometa_core::mp4_reader::VideoReader,
    second: usize,
) -> Result<RgbFrame, String> {
    Ok(reader.frame_at(second as f64 + 0.5)?.into())
}

fn trial(
    model: &Discovered,
    frame: Arc<RgbFrame>,
    video: bool,
    progress: &TrialProgress,
) -> Result<Trial, String> {
    let mut reader = video.then(benchmark_clip).transpose()?;
    let measurement = library::measure_with_progress(
        model,
        &frame,
        TRIAL_SAMPLES,
        |i| {
            let Some(reader) = reader.as_mut() else {
                return Ok(None);
            };
            benchmark_frame(reader, if i < 13 { i } else { i + 1 }).map(Some)
        },
        |done| progress.report(done),
    )?;
    // Classes as the live view names them. COCO has 80 labels and only some show.
    let mode = DetectMode::ALL
        .into_iter()
        .find(|mode| matches_mode(model, *mode))
        .unwrap_or_default();
    let mut names = Vec::new();
    let map = library::class_map(&model.spec, mode, &mut names);
    let coco = model.spec.output_format.ends_with("coco80");
    let (w, h) = (f64::from(frame.width), f64::from(frame.height));
    let part = |v: f64, whole: f64| (v / whole).clamp(0., 1.);
    let boxes = measurement
        .boxes
        .iter()
        .filter_map(|b| {
            let class = b[5].max(0.) as usize;
            let name = map.get(class).copied().flatten().and_then(|i| names.get(i));
            if coco && name.is_none() {
                return None;
            }
            Some(Found {
                area: [part(b[0], w), part(b[1], h), part(b[2], w), part(b[3], h)],
                label: name
                    .or_else(|| model.spec.classes.get(class))
                    .cloned()
                    .unwrap_or_default(),
                conf: b[4],
            })
        })
        .collect();
    let mut image = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb.to_vec())
        .ok_or("Imagen no válida")?;
    // Show the square that was actually classified.
    if model.spec.task == detect::Task::Classify {
        let side = frame.width.min(frame.height);
        image = image::imageops::crop_imm(
            &image,
            (frame.width - side) / 2,
            (frame.height - side) / 2,
            side,
            side,
        )
        .to_image();
    }
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .thumbnail(1280, 720)
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(Trial {
        video,
        measurement,
        boxes,
        jpeg: jpeg.into_inner(),
    })
}

#[test]
fn a_damaged_file_of_a_family_is_reported_by_its_check() {
    let source = library::source("bird-photo").unwrap();
    let mut cat = Catalog {
        models: detect::manifest::builtin_manifest()
            .models
            .into_iter()
            .filter(|s| s.id == source.id)
            .map(|spec| Discovered {
                spec,
                path: Default::default(),
                available: Availability::Missing,
            })
            .collect(),
        warning: String::new(),
    };
    let mut receipt = Installed {
        weight: source,
        active: false,
        bytes: source.bytes,
        file: "unavailable.onnx".into(),
        revision: None,
        availability: Some(Availability::BadHash {
            expected: "a".repeat(64),
            actual: "b".repeat(64),
        }),
    };
    let note = |cat: &Catalog, found: &[Installed]| verification_note(cat, found, source.id);
    assert_eq!(note(&cat, std::slice::from_ref(&receipt)), INTEGRITY_ERROR);
    receipt.availability = Some(Availability::Available);
    assert_eq!(note(&cat, &[receipt]), "Archivos comprobados");
    cat.models[0].available = Availability::BadSize {
        expected: 92,
        actual: 10,
    };
    assert_eq!(note(&cat, &[]), INTEGRITY_ERROR);
}

#[test]
fn every_video_model_has_a_live_mode_and_samples_are_suitable() {
    for spec in detect::manifest::builtin_manifest().models {
        if library::source(&spec.id).is_none() {
            continue;
        }
        let m = Discovered {
            spec,
            path: Default::default(),
            available: Availability::Available,
        };
        let id = &m.spec.id;
        assert_eq!(
            DetectMode::ALL.into_iter().any(|mode| supports(&m, mode)),
            m.spec.task == detect::Task::Detect,
            "{id}"
        );
        let bytes = example(id);
        if has_example(id) {
            assert!(demo_frame(bytes).is_ok(), "{id}");
        } else {
            assert_eq!(id, "thermal-fire");
            assert!(bytes.is_empty());
        }
    }
}
