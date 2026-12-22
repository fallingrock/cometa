//! La consulta al publicador, la descarga, la verificación y las pruebas se
//! ejecutan fuera del render: la tienda solo lee su estado.
use crate::{app::CometaApp, i18n::t};
use cometa_core::detect::{
    self,
    library::{self, Capacity, Installed, Weight},
    manifest::Availability,
    Catalog, DetectMode, Detector, Discovered, SafeDetector,
};
use cometa_core::{runtime::io, sync::RevisionBus, transfer::Transfer, video::RgbFrame};
use egui::Vec2;
use std::{collections::HashMap, sync::Arc, thread::JoinHandle};

/// Model to select when a job ends, and the notice for the user.
pub type Done = (Option<String>, &'static str);
type Job = JoinHandle<Result<(Catalog, Vec<Installed>, Done), String>>;
struct Trial {
    video: bool,
    frame: Arc<RgbFrame>,
    measurement: library::Measurement,
    thumbnail: egui::ColorImage,
    original: Vec2,
}
const TRIAL_SAMPLES: usize = 30;

#[derive(Default)]
struct TrialProgress {
    completed: std::sync::atomic::AtomicUsize,
    cancelled: std::sync::atomic::AtomicBool,
}

impl TrialProgress {
    fn report(&self, completed: usize) -> Result<(), String> {
        use std::sync::atomic::Ordering::Relaxed;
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

impl TrialJob {
    fn cancel(&self) {
        self.progress
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub struct Library {
    pub catalog: Arc<Catalog>,
    installed: Vec<Installed>,
    job: Option<Job>,
    pub open: bool,
    pub examples_open: bool,
    pub detail: Option<String>,
    query: String,
    topic: Option<DetectMode>,
    selection: Option<String>,
    pictures: HashMap<String, egui::TextureHandle>,
    transfer: Arc<Transfer>,
    /// Card waiting for the job, and whether it downloads or only verifies.
    pending: Option<(Weight, bool)>,
    reference: Option<(Arc<RgbFrame>, bool)>,
    measuring: Option<TrialJob>,
    results: HashMap<String, Result<Trial, String>>,
    previews: HashMap<String, egui::TextureHandle>,
    chosen: HashMap<&'static str, Weight>,
    capacity: Option<Capacity>,
    sizing: Option<JoinHandle<Capacity>>,
    /// Weight asked for removal (two-click confirmation on its card).
    removing: Option<Weight>,
    /// Filters apply to both downloadable and local ONNX entries.
    pub filter: StoreFilter,
}

/// Chips de filtro de la tienda. `Live` son detección sobre vídeo y `Photo`
/// los clasificadores que solo corren sobre una imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StoreFilter {
    #[default]
    All,
    Live,
    Photo,
    Local,
    Installed,
}

impl StoreFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Live,
        Self::Photo,
        Self::Local,
        Self::Installed,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::All => "Todos",
            Self::Live => "En directo",
            Self::Photo => "Foto",
            Self::Local => "ONNX local",
            Self::Installed => "Instalados",
        }
    }
    fn keeps(self, model: &Discovered, installed: &[Installed]) -> bool {
        match self {
            Self::All => true,
            Self::Live => model.spec.task == detect::Task::Detect,
            Self::Photo => model.spec.task == detect::Task::Classify,
            Self::Local => library::source(&model.spec.id).is_none(),
            Self::Installed => {
                model.is_available() || installed.iter().any(|i| i.weight.id == model.spec.id)
            }
        }
    }
}

fn mb(bytes: u64) -> String {
    let size = bytes as f64 / 1e6;
    if size < 10. {
        format!("{size:.1} MB")
    } else {
        format!("{size:.0} MB")
    }
}

// Keep downloadable families first even with a custom manifest. Show
// local entries only when the file can be imported or actually runs here.
fn store_models(cat: &Catalog) -> Vec<&Discovered> {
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
    #[cfg(test)]
    pub(crate) fn use_empty_store(&mut self) {
        // Layout tests must not depend on the weights supplied to the vision suite.
        let dir = crate::app::isolated_home().join("empty-store");
        self.catalog = Arc::new(Catalog {
            models: detect::manifest::discover(&detect::manifest::builtin_manifest(), &dir),
            warning: String::new(),
        });
        self.installed.clear();
    }

    pub(crate) fn browse_task(&mut self, mode: DetectMode) {
        self.open_live_store();
        self.filter = StoreFilter::All;
        self.topic = Some(mode);
    }

    pub(crate) fn open_live_store(&mut self) {
        self.topic = None;
        self.selection = None;
        self.open = true;
        self.examples_open = false;
        self.detail = None;
        self.query.clear();
        self.filter = StoreFilter::Live;
        self.removing = None;
    }

    pub fn new() -> Self {
        Self {
            catalog: Arc::new(Catalog::load()),
            installed: library::inventory(&detect::manifest::models_dir()),
            job: None,
            open: false,
            examples_open: false,
            detail: None,
            query: String::new(),
            topic: None,
            selection: None,
            pictures: Default::default(),
            transfer: Default::default(),
            pending: None,
            measuring: None,
            reference: None,
            results: Default::default(),
            previews: Default::default(),
            chosen: Default::default(),
            capacity: None,
            sizing: None,
            removing: Default::default(),
            filter: StoreFilter::default(),
        }
    }

    fn start(
        &mut self,
        pending: Option<(Weight, bool)>,
        work: impl FnOnce() -> Result<Done, String> + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        self.pending = pending;
        self.job = Some(std::thread::spawn(move || {
            let done = work()?;
            let installed = library::inventory(&detect::manifest::models_dir());
            Ok((Catalog::load(), installed, done))
        }));
    }

    fn verify(&mut self) {
        if self.job.is_some() {
            return;
        }
        self.pending = None;
        self.job = Some(std::thread::spawn(|| {
            detect::manifest::forget_hashes(&detect::manifest::models_dir());
            let catalog = Catalog::load();
            let installed = library::audit(&detect::manifest::models_dir());
            let note = verification_note(&catalog, &installed);
            Ok((catalog, installed, (None, note)))
        }));
    }

    /// The two converted checkpoints are pinned. Other models follow the publisher.
    fn download(&mut self, w: Weight, select: bool) {
        if self.job.is_some() {
            return; // Keep Cancel wired to the transfer that is actually running.
        }
        let transfer = Arc::new(Transfer::default());
        self.transfer = transfer.clone();
        let repair = self.installed.iter().any(|i| i.weight == w && failed(i))
            || self
                .catalog
                .by_id(w.id)
                .is_some_and(|m| invalid(&m.available));
        self.start(Some((w, true)), move || {
            let before = installed_file(w);
            io()?.block_on(library::download(w, &transfer))?;
            let note = match (before, installed_file(w)) {
                (_, Some(_)) if repair => "Modelo descargado y verificado",
                (Some(a), Some(b)) if a == b => "Ya tienes la última versión",
                (Some(_), _) => "Modelo actualizado a la última versión",
                _ => "Modelo descargado y verificado",
            };
            Ok((select.then(|| w.id.to_owned()), note))
        });
    }

    /// Removes a weight once its card confirms it with a second click.
    fn remove(&mut self, w: Weight) {
        if self.job.is_some() {
            return;
        }
        self.removing = None;
        self.start(Some((w, false)), move || {
            cometa_core::detect::library::remove(w)?;
            Ok((None, "Peso eliminado"))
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

    pub fn poll(&mut self, revisions: &RevisionBus) -> Option<Result<Done, String>> {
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
            if progress
                .cancelled
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                let _ = job.join();
                return None;
            }
            self.previews.remove(&id);
            let result = job.join().unwrap_or_else(|_| Err("Error ONNX".into()));
            if let Ok(data) = &result {
                if self
                    .reference
                    .as_ref()
                    .is_none_or(|(f, video)| *video != data.video || !Arc::ptr_eq(f, &data.frame))
                {
                    self.results.clear();
                    self.previews.clear();
                    self.reference = Some((data.frame.clone(), data.video));
                }
            }
            self.results.insert(id, result);
        }
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
        let pending = self.pending.take();
        let result = self
            .job
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Error al verificar modelos".into()));
        Some(result.map(|(catalog, installed, done)| {
            self.catalog = Arc::new(catalog);
            self.installed = installed;
            if done.1 == INTEGRITY_ERROR {
                self.reference = None;
                self.results.clear();
                self.previews.clear();
            }
            self.removing = None;
            // Download, import, activation or removal all change the library.
            revisions.bump_models();
            // An import or a weight switch changes what this id runs: old trials go.
            if let Some(id) = &done.0 {
                self.results.remove(id);
                self.previews.remove(id);
                self.chosen.remove(id.as_str());
            }
            // Installing changes the free memory the advice is based on.
            self.capacity = None;
            if let Some((w, _)) = pending {
                self.results.remove(w.id);
                self.previews.remove(w.id);
                // A second download stays inactive until explicitly selected.
                // Never show a benchmark for a different file on its card.
                if self.installed.iter().any(|i| i.weight == w && i.active) {
                    if let Some(m) = self
                        .catalog
                        .by_id(w.id)
                        .filter(|m| m.is_available() && has_example(w.id))
                    {
                        let bytes = examples(w.id).2;
                        self.spawn_trial(m.clone(), false, move || demo_frame(bytes));
                    }
                }
                if !self.installed.iter().any(|i| i.weight == w) {
                    self.chosen.remove(w.id);
                }
            }
            done
        }))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.transfer.cancel();
        if let Some(job) = self.measuring.take() {
            job.cancel();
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

pub const INTEGRITY_ERROR: &str = "Revisa los archivos marcados en la tienda.";

fn invalid(a: &Availability) -> bool {
    matches!(
        a,
        Availability::BadHash { .. } | Availability::BadSize { .. }
    )
}

fn failed(i: &Installed) -> bool {
    i.availability.as_ref().is_some_and(|a| !a.is_available())
}

fn verification_note(catalog: &Catalog, installed: &[Installed]) -> &'static str {
    if installed.iter().any(failed) || catalog.models.iter().any(|m| invalid(&m.available)) {
        INTEGRITY_ERROR
    } else if !catalog.warning.is_empty()
        || catalog
            .models
            .iter()
            .any(|m| m.is_available() && m.spec.sha256.is_none())
    {
        "Hay archivos sin verificar."
    } else if installed.is_empty() && !catalog.models.iter().any(Discovered::is_available) {
        "Todavía no hay modelos instalados."
    } else {
        "Biblioteca verificada"
    }
}

pub fn status(d: &Discovered) -> String {
    match &d.available {
        detect::manifest::Availability::Available if d.spec.sha256.is_some() => {
            "Verificado · SHA-256".into()
        }
        detect::manifest::Availability::Available => "Local · sin hash".into(),
        detect::manifest::Availability::Missing if library::source(&d.spec.id).is_some() => {
            "En la Tienda de modelos".into()
        }
        detect::manifest::Availability::Missing => "Sin instalar".into(),
        detect::manifest::Availability::Unsupported => "Sin motor en directo".into(),
        _ => "Integridad incorrecta".into(),
    }
}

fn import_onnx(lib: &mut Library, expected: Option<&str>) {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("ONNX", &["onnx"])
        .pick_file()
    {
        let expected = expected.map(str::to_owned);
        lib.start(None, move || {
            library::import_for(&path, expected.as_deref())
                .map(|id| (Some(id), "Modelo importado y verificado"))
        });
    }
}

// Don't measure a thermal detector against an RGB still.
fn has_example(id: &str) -> bool {
    id != "thermal-fire"
}

fn examples(id: &str) -> (&'static str, &'static str, &'static [u8]) {
    match id {
        "thermal-fire" => (
            "Fuego térmico",
            "Solo termografía. Prueba con una imagen de tu cámara térmica.",
            &[],
        ),
        "forest-smoke" | "forest-smoke-nano" => (
            "Humo forestal",
            "Vídeo RGB · Revisar cada alerta",
            include_bytes!("../assets/demo/frame-27.jpg"),
        ),
        "wildlife-na" => (
            "Fauna norteamericana",
            "Vídeo RGB · 26 clases de fauna norteamericana",
            include_bytes!("../assets/demo/frame-13.jpg"),
        ),
        "bird-photo" => (
            "Aves europeas",
            "Foto cercana · 50 especies europeas",
            include_bytes!("../assets/demo/great-tit.jpg"),
        ),
        "forest-fire" => (
            "Fuego y humo",
            "Vídeo RGB · Revisar cada alerta",
            include_bytes!("../assets/demo/frame-27.jpg"),
        ),
        "forest-crowns" => (
            "Copas y verdor",
            "Vista aérea · ExG relativo por copa",
            include_bytes!("../assets/demo/frame-2.jpg"),
        ),
        "tree-photo" => (
            "Especies de árboles",
            "Foto cercana · 71 especies y otros",
            include_bytes!("../assets/demo/frame-6.jpg"),
        ),
        _ => (
            "Fauna y entorno",
            "Vídeo RGB · Animales, vehículos y personas",
            include_bytes!("../assets/demo/frame-13.jpg"),
        ),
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
        rgb: img.into_rgb8().into_raw(),
    })
}

fn demo_frame(bytes: &'static [u8]) -> Result<Arc<RgbFrame>, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .into_rgb8();
    Ok(Arc::new(RgbFrame {
        width: img.width(),
        height: img.height(),
        rgb: img.into_raw(),
    }))
}

fn model_matches(model: &Discovered, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let spec = &model.spec;
    let mut keys = format!("{} {}", spec.id, t(&spec.display_name));
    if library::source(&spec.id).is_some() {
        let (title, desc, _) = examples(&spec.id);
        keys.push_str(&format!(" {title} {} {}", t(title), t(desc)));
        for w in library::weights(&spec.id) {
            keys.push_str(&format!(
                " {} {} {} {}",
                w.repo,
                w.name,
                w.key,
                w.rgb_precision().unwrap_or_default()
            ));
        }
    }
    for class in &spec.classes {
        keys.push(' ');
        keys.push_str(t(class));
    }
    let folded = crate::menu::fold(&keys);
    query.split_whitespace().all(|word| folded.contains(word))
}

fn detail_matches(model: &Discovered, filter: StoreFilter, installed: &[Installed]) -> bool {
    filter.keeps(model, installed)
        && (filter != StoreFilter::Installed
            || library::source(&model.spec.id).is_none()
            || installed.iter().any(|i| i.weight.id == model.spec.id))
}

fn in_topic(model: &Discovered, task: DetectMode) -> bool {
    match model.spec.id.as_str() {
        "tree-photo" => task == DetectMode::Census,
        "bird-photo" => task == DetectMode::Surveillance,
        _ => matches_mode(model, task),
    }
}

fn visible_weights(id: &str, filter: StoreFilter, installed: &[Installed]) -> Vec<Weight> {
    let mut options = library::weights(id)
        .filter(|w| filter != StoreFilter::Installed || installed.iter().any(|i| i.weight == *w))
        .collect::<Vec<_>>();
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

// The actions run in a nested UI, while the parent card reads the state.
// Keep the key stable across those scopes and across changes of column.
fn details_key(id: &str) -> egui::Id {
    egui::Id::unique(("store-drawer", id))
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
    let models = store_models(&cat);
    let ids = |filter: StoreFilter| {
        models
            .iter()
            .filter(|d| filter.keeps(d, &[]))
            .map(|d| d.spec.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(StoreFilter::Photo), ["tree-photo", "bird-photo"]);
    assert_eq!(ids(StoreFilter::Local), ["yolo26m-bambi"]);
    let yolo = models
        .iter()
        .find(|m| m.spec.id == "yolo26m-bambi")
        .unwrap();
    assert!(model_matches(yolo, ""));
    assert!(model_matches(yolo, &crate::menu::fold("Bambi YOLO26")));
    assert!(!model_matches(yolo, "yolo26 nosuchclass"));
    assert_eq!(ids(StoreFilter::Live).len(), 10);
    assert_eq!(ids(StoreFilter::All).len(), 12);
    assert!(ids(StoreFilter::Installed).is_empty());
    assert_eq!(
        models
            .iter()
            .map(|m| library::weights(&m.spec.id).count())
            .sum::<usize>(),
        21
    );

    // Unknown files cannot be imported through a stock card. A supported
    // custom ONNX already on disk remains usable in the store.
    let local = cat
        .models
        .iter_mut()
        .find(|m| m.spec.id == "yolo26m-bambi")
        .unwrap();
    local.spec.file = "different.onnx".into();
    assert!(!library::can_import(&local.spec));
    assert_eq!(store_models(&cat).len(), 11);
    cat.models
        .iter_mut()
        .find(|m| m.spec.id == "tree-photo")
        .unwrap()
        .available = Availability::Available;
    assert!(store_models(&cat)
        .iter()
        .any(|m| m.spec.id == "tree-photo" && StoreFilter::Installed.keeps(m, &[])));
}

#[test]
fn all_weights_are_visible_and_installed_filter_includes_inactive_sizes() {
    let options = visible_weights(library::RGB, StoreFilter::All, &[]);
    let keys = options.iter().map(|w| w.key).collect::<Vec<_>>();
    assert_eq!(
        keys,
        ["n", "s-fp16", "m-fp16", "l-fp16", "x-fp16", "n-fp32", "s", "m", "l", "x"]
    );
    let installed = [0, 7].map(|i| Installed {
        weight: options[i],
        active: i == 0,
        bytes: options[i].bytes,
        file: "test.onnx".into(),
        availability: None,
        revision: None,
    });
    assert_eq!(
        visible_weights(library::RGB, StoreFilter::Installed, &installed),
        [options[0], options[7]]
    );
    assert!(visible_weights("tree-photo", StoreFilter::Installed, &installed).is_empty());
    assert_eq!(
        visible_weights("bird-photo", StoreFilter::All, &installed).len(),
        2
    );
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
    let f = reader.frame_at(second as f64 + 0.5)?;
    Ok(RgbFrame {
        rgb: f.rgb,
        width: f.width,
        height: f.height,
    })
}

fn trial(
    model: &Discovered,
    frame: Arc<RgbFrame>,
    video: bool,
    progress: &TrialProgress,
) -> Result<Trial, String> {
    let mut reader = video.then(benchmark_clip).transpose()?;
    let mut measurement = library::measure_with_progress(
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
    // COCO contains 80 labels. Use the same filter as the live view.
    if model.spec.output_format.ends_with("coco80") {
        let map = library::class_map(&model.spec, DetectMode::Surveillance, &mut Vec::new());
        measurement
            .boxes
            .retain(|b| map.get(b[5] as usize).is_some_and(Option::is_some));
    }
    let mut image = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb.clone())
        .ok_or("Imagen no válida")?;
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
    let small = image::DynamicImage::ImageRgb8(image)
        .thumbnail(560, 300)
        .into_rgb8();
    let size = [small.width() as usize, small.height() as usize];
    let thumbnail = egui::ColorImage::from_rgb(size, &small);
    Ok(Trial {
        video,
        measurement,
        thumbnail,
        original: Vec2::new(frame.width as f32, frame.height as f32),
        frame,
    })
}

#[test]
fn damaged_inactive_weights_are_actionable_and_empty_details_close() {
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
    let model = &cat.models[0];
    assert!(model_matches(model, "convnext int8"));
    assert!(model_matches(model, "great tit fp32"));
    assert!(!detail_matches(model, StoreFilter::Installed, &[]));
    assert!(detail_matches(
        model,
        StoreFilter::Installed,
        std::slice::from_ref(&receipt)
    ));
    assert_eq!(
        verification_note(&cat, &[]),
        "Todavía no hay modelos instalados."
    );
    assert_eq!(
        verification_note(&cat, std::slice::from_ref(&receipt)),
        INTEGRITY_ERROR
    );
    receipt.availability = Some(Availability::Available);
    assert_eq!(verification_note(&cat, &[receipt]), "Biblioteca verificada");
    cat.models[0].available = Availability::BadSize {
        expected: 92,
        actual: 10,
    };
    assert_eq!(verification_note(&cat, &[]), INTEGRITY_ERROR);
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
        let bytes = examples(id).2;
        if has_example(id) {
            assert!(demo_frame(bytes).is_ok(), "{id}");
        } else {
            assert_eq!(id, "thermal-fire");
            assert!(bytes.is_empty());
        }
    }
}
