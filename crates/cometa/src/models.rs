//! La consulta al publicador, la descarga, la verificación y las pruebas se
//! ejecutan fuera del render: la tienda solo lee su estado.
use crate::{
    app::CometaApp,
    i18n::t,
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::detect::{
    self,
    library::{self, Capacity, Installed, Weight},
    manifest::Availability,
    Catalog, DetectMode, Detector, Discovered, SafeDetector,
};
use cometa_core::{runtime::io, sync::RevisionBus, transfer::Transfer, video::RgbFrame};
use egui::{Color32, Rect, RichText, Ui, Vec2};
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

    fn show(&self, ui: &mut Ui) {
        use std::sync::atomic::Ordering::Relaxed;
        let done = self.progress.completed.load(Relaxed);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            ui.label(
                RichText::new(format!("{} · {}", t("Midiendo rendimiento…"), self.id)).color(TXT),
            );
            ui.add(
                egui::ProgressBar::new(done as f32 / TRIAL_SAMPLES as f32)
                    .desired_width(150.)
                    .text(format!("{done} / {TRIAL_SAMPLES}")),
            );
            if widgets::pill_button(
                ui,
                "Cancelar",
                Kind::Normal,
                !self.progress.cancelled.load(Relaxed),
            )
            .clicked()
            {
                self.cancel();
            }
        });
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
            open: crate::preview_panel("store"),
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

pub fn controls(app: &mut CometaApp, ui: &mut Ui) {
    let cat = app.library.catalog.clone();
    let rgb = cat.by_id(library::RGB);
    let ready = rgb.is_some_and(Discovered::is_available);
    let first = library::source(library::RGB).expect("RGB weight");
    let count = cat.models.iter().filter(|d| d.is_available()).count();
    let verified = cat
        .models
        .iter()
        .filter(|d| d.is_available() && d.spec.sha256.is_some())
        .count();
    let busy = app.library.job.is_some() || app.library.measuring.is_some();
    let enabled = !busy && (app.demo.is_some() || !app.update_blocked());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.label(
            RichText::new(t("Biblioteca ONNX"))
                .font(head(FONT_SUB))
                .color(TXT),
        );
        ui.label(
            RichText::new(crate::i18n::text(format!(
                "Instalados {count} · Verificados {verified}"
            )))
            .font(proportional(FONT_SMALL))
            .color(MUT),
        );
        if app.library.job.is_some() && app.library.pending.is_none() {
            ui.spinner();
            ui.label(t("Comprobando…"));
        }
    });
    if !cat.warning.is_empty() {
        ui.colored_label(AMB, crate::i18n::text(&cat.warning));
    }
    if let Some((w, true)) = app.library.pending {
        ui.label(crate::i18n::text(format!("Descargando {}", w.name)));
        crate::offline::progress(ui, &app.library.transfer.clone());
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H;
        let count = if ready { 3. } else { 4. };
        let w = (ui.available_width() - (count - 1.) * ui.spacing().item_spacing.x) / count;
        let size = Vec2::new(w, CONTROL_H);
        let name = rgb
            .filter(|d| d.is_available())
            .map_or("", |m| m.spec.display_name.as_str());
        if widgets::touch(
            ui,
            size,
            "Tienda de modelos",
            name,
            Kind::Ghost,
            FONT_SMALL,
            0.0,
            true,
        )
        .clicked()
        {
            app.library.browse_task(app.settings.detect_mode);
        }
        if !ready
            && widgets::touch(
                ui,
                size,
                "Descargar RGB",
                &format!("{} · {}", first.name, mb(first.bytes)),
                Kind::Primary,
                FONT_SMALL,
                0.0,
                enabled,
            )
            .clicked()
        {
            app.library.download(first, true);
        }
        if widgets::touch(
            ui,
            size,
            "Importar ONNX",
            "SHA-256",
            Kind::Normal,
            FONT_SMALL,
            0.0,
            enabled,
        )
        .clicked()
        {
            import_onnx(&mut app.library, None);
        }
        if widgets::touch(
            ui,
            size,
            "Verificar",
            "",
            Kind::Normal,
            FONT_SMALL,
            0.0,
            enabled,
        )
        .clicked()
        {
            app.library.verify();
        }
    });
    ui.label(
        RichText::new(t(if ready {
            "RGB para fauna, personas y vehículos. BAMBI es térmico."
        } else {
            "Cometa no incluye modelos: se descargan de su publicador al pulsar."
        }))
        .font(proportional(FONT_LABEL))
        .color(MUT),
    );
    if !enabled && !busy {
        ui.colored_label(AMB, t("Desconecta el dron antes de cambiar archivos."));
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

fn picture(ui: &Ui, lib: &mut Library, id: &str, bytes: &[u8]) -> egui::TextureHandle {
    lib.pictures
        .entry(id.into())
        .or_insert_with(|| {
            let rgb = image::load_from_memory(bytes)
                .expect("catalogue image")
                .into_rgb8();
            ui.ctx().load_texture(
                id,
                egui::ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], &rgb),
                egui::TextureOptions::LINEAR,
            )
        })
        .clone()
}

pub fn gallery(app: &mut CometaApp, ui: &mut Ui) {
    crate::menu::heading(
        ui,
        "Ejemplos",
        "Imágenes de ejemplo. No son resultados de detección.",
    );
    // One card per distinct sample, even when multiple models share a photo.
    for row in [
        library::RGB,
        "forest-fire",
        "forest-crowns",
        "tree-photo",
        "bird-photo",
    ]
    .chunks(2)
    {
        ui.columns(2, |cols| {
            for (ui, &id) in cols.iter_mut().zip(row) {
                let (title, description, bytes) = examples(id);
                let image = picture(ui, &mut app.library, id, bytes);
                crate::menu::panel(ui, |ui| {
                    let width = ui.available_width();
                    let h = (width / image.aspect_ratio()).min(198.);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(width, h), egui::Sense::hover());
                    let thumb =
                        Rect::from_center_size(r.center(), Vec2::new(h * image.aspect_ratio(), h));
                    ui.painter_at(r).image(
                        image.id(),
                        thumb,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        TXT,
                    );
                    ui.label(RichText::new(t(title)).font(head(FONT_BAR)).color(TXT));
                    ui.label(
                        RichText::new(t(description))
                            .font(proportional(FONT_BODY))
                            .color(MUT),
                    );
                    if widgets::pill_button(
                        ui,
                        "Ver opciones",
                        Kind::Normal,
                        app.library.catalog.by_id(id).is_some(),
                    )
                    .clicked()
                    {
                        app.library.detail = Some(id.to_owned());
                        app.library.query.clear();
                        app.library.topic = None;
                        app.library.selection = Some(id.to_owned());
                        app.library.filter = StoreFilter::All;
                        app.library.open = true;
                        app.library.examples_open = false;
                    }
                });
            }
        });
    }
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

pub fn store(app: &mut CometaApp, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = SPACE_2;
    let lib = &mut app.library;
    if lib.capacity.is_none() && lib.sizing.is_none() {
        lib.sizing = Some(std::thread::spawn(Capacity::read));
    }
    if lib.sizing.is_some() || lib.measuring.is_some() || lib.job.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(150));
    }
    let cat = app.library.catalog.clone();
    let enabled = app.demo.is_some() || !app.update_blocked();
    let models = store_models(&cat);
    let total = models
        .iter()
        .map(|m| library::weights(&m.spec.id).count())
        .sum::<usize>();
    let busy = app.library.job.is_some() || app.library.measuring.is_some();

    let detail = app.library.detail.as_ref().and_then(|id| {
        models.iter().copied().find(|m| {
            &m.spec.id == id && detail_matches(m, app.library.filter, &app.library.installed)
        })
    });
    if let Some(job) = &app.library.measuring {
        job.show(ui);
    } else if app.library.reference.is_some() && !busy {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    t("Resultados"),
                    app.library.results.values().filter(|v| v.is_ok()).count()
                ))
                .color(MUT),
            );
            if widgets::pill_button(ui, "Limpiar", Kind::Ghost, true).clicked() {
                app.library.reference = None;
                app.library.results.clear();
                app.library.previews.clear();
            }
        });
    }
    // Keep cancellation visible when returning to the list or viewing a different model.
    if let Some((w, true)) = app.library.pending {
        if detail.is_none_or(|m| m.spec.id != w.id) {
            ui.label(crate::i18n::text(format!("Descargando {}", w.name)));
            crate::offline::progress(ui, &app.library.transfer);
        }
    } else if app.library.job.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(t("Comprobando…"));
        });
    }
    if !enabled {
        ui.colored_label(AMB, t("Desconecta el dron antes de cambiar archivos."));
    }
    if !cat.warning.is_empty() {
        ui.colored_label(AMB, crate::i18n::text(&cat.warning));
    }

    if let Some(model) = detail {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.label(
                RichText::new(t(&model.spec.display_name))
                    .font(head(FONT_KPI))
                    .color(TXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill_button(ui, "Volver a la tienda", Kind::Normal, true).clicked() {
                    app.library.detail = None;
                    app.library.removing = None;
                }
            });
        });
        if let Some(w) = library::source(&model.spec.id) {
            card(app, ui, w.id, model, enabled);
            let note = if matches!(w.id, "megadetector-mit" | "rfdetr-medium") {
                "Conversión ONNX de Cometa · Descarga desde GitHub con verificación SHA-256."
            } else {
                "Elige un peso. Al descargar, Cometa consulta al publicador y verifica el archivo con SHA-256."
            };
            ui.label(
                RichText::new(t(note))
                    .font(proportional(FONT_BODY))
                    .color(MUT),
            );
        } else {
            local_card(app, ui, model, enabled && !busy);
        }
        return;
    }
    app.library.detail = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        ui.label(
            RichText::new(t("Tienda de modelos"))
                .font(head(if ui.available_width() >= 850. {
                    28.
                } else {
                    24.
                }))
                .color(TXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::pill_button(ui, "Importar ONNX", Kind::Normal, enabled && !busy).clicked() {
                import_onnx(&mut app.library, None);
            }
            if widgets::pill_button(ui, "Verificar archivos", Kind::Ghost, enabled && !busy)
                .clicked()
            {
                app.library.verify();
            }
        });
    });
    let width = ui.available_width();
    let before = (app.library.topic, app.library.filter);
    let mut new_query = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = TOUCH_MIN;
        let search_w = (width * 0.26).clamp(165., 315.);
        let format_w = (width * 0.19).clamp(175., 230.);
        let item_w =
            ((width - search_w - format_w - 5. * ui.spacing().item_spacing.x - 4.) / 4.).max(95.);
        for (topic, label) in [
            (None, "Todos"),
            (Some(DetectMode::Fire), "Incendio"),
            (Some(DetectMode::Surveillance), "Fauna"),
            (Some(DetectMode::Census), "Bosque"),
        ] {
            let kind = if topic == app.library.topic {
                Kind::Selected
            } else {
                Kind::Ghost
            };
            if widgets::touch(
                ui,
                Vec2::new(item_w, TOUCH_MIN),
                label,
                "",
                kind,
                FONT_BODY,
                0.,
                true,
            )
            .clicked()
            {
                app.library.topic = topic;
            }
        }
        let filter_label = |f: StoreFilter| {
            if f == StoreFilter::All {
                t("Todos los formatos")
            } else {
                t(f.label())
            }
        };
        egui::ComboBox::from_id_salt("store_format")
            .selected_text(filter_label(app.library.filter))
            .width(format_w)
            .truncate()
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                for filter in StoreFilter::ALL {
                    ui.selectable_value(&mut app.library.filter, filter, filter_label(filter));
                }
            });
        let remaining = ui.available_size_before_wrap().x - 3.;
        let search_w = if remaining >= 144. {
            remaining
        } else {
            search_w
        };
        new_query = widgets::search_field(ui, &mut app.library.query, "Buscar modelo", search_w);
    });
    let reset = new_query || before != (app.library.topic, app.library.filter);
    if reset {
        app.library.removing = None;
    }
    let query = crate::menu::fold(app.library.query.trim());
    let visible = models
        .iter()
        .copied()
        .filter(|m| {
            app.library.filter.keeps(m, &app.library.installed)
                && app.library.topic.is_none_or(|task| in_topic(m, task))
                && model_matches(m, &query)
        })
        .collect::<Vec<_>>();
    if visible.is_empty() {
        ui.label(t(
            if query.is_empty() && app.library.filter == StoreFilter::Installed {
                "Todavía no hay modelos instalados."
            } else {
                "No hay modelos que coincidan."
            },
        ));
        if widgets::pill_button(ui, "Restablecer filtros", Kind::Primary, true).clicked() {
            app.library.filter = StoreFilter::All;
            app.library.topic = None;
            app.library.query.clear();
        }
        return;
    }
    let lib = &mut app.library;
    let selected = visible
        .iter()
        .copied()
        .find(|m| Some(&m.spec.id) == lib.selection.as_ref())
        .unwrap_or(visible[0]);
    if lib.selection.as_ref() != Some(&selected.spec.id) {
        lib.selection = Some(selected.spec.id.clone());
    }
    let h = (ui.clip_rect().height() - 144.).clamp(312., 590.);
    let page_size = (h / 73.).floor().max(4.);
    let row_h = ((h + SPACE_1) / page_size - SPACE_1).floor();
    let list = |ui: &mut Ui, lib: &mut Library| {
        let mut rows = egui::ScrollArea::vertical()
            .id_salt("catalogue_rows")
            .max_height(h)
            .auto_shrink([false, false]);
        if reset {
            rows = rows.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().scroll.floating = false;
        rows.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = SPACE_1;
            for model in &visible {
                ui.push_id(&model.spec.id, |ui| {
                    let current = lib.selection.as_ref() == Some(&model.spec.id);
                    let item = StoreItem::new(lib, model);
                    if item.row(ui, row_h, current).clicked() {
                        lib.selection = Some(model.spec.id.clone());
                        lib.removing = None;
                    }
                });
            }
        });
    };
    let preview = |ui: &mut Ui, lib: &mut Library| {
        let model = visible
            .iter()
            .copied()
            .find(|m| Some(&m.spec.id) == lib.selection.as_ref())
            .unwrap_or(selected);
        let item = StoreItem::new(lib, model);
        item.preview(ui, lib, model, h, enabled && !busy);
    };
    if width >= 670. {
        crate::studio::columns(ui, 0.51, |ui, left| {
            if left {
                list(ui, lib);
            } else {
                preview(ui, lib);
            }
        });
    } else {
        preview(ui, lib);
        list(ui, lib);
    }
    let bytes = app.library.installed.iter().map(|i| i.bytes).sum::<u64>();
    let mut summary = crate::i18n::text(format!(
        "{} modelos · {total} pesos descargables",
        models.len()
    ));
    if visible.len() < models.len() {
        summary = format!(
            "{} · {} / {}   ·   {summary}",
            t("Resultados"),
            visible.len(),
            models.len()
        );
    }
    if bytes > 0 {
        summary.push_str(&format!("   ·   {} {}", t("Instalados"), mb(bytes)));
    }
    ui.label(
        RichText::new(summary)
            .font(proportional(FONT_BODY))
            .color(MUT),
    );
}

fn in_topic(model: &Discovered, task: DetectMode) -> bool {
    match model.spec.id.as_str() {
        "tree-photo" => task == DetectMode::Census,
        "bird-photo" => task == DetectMode::Surveillance,
        _ => matches_mode(model, task),
    }
}

// One action per selection. Never make a row tap start a download.
struct StoreItem {
    title: String,
    description: String,
    status: String,
    color: Color32,
    icon: &'static str,
    label: &'static str,
    direct: Option<Weight>,
    broken: Option<Weight>,
}

impl StoreItem {
    fn new(lib: &Library, model: &Discovered) -> Self {
        let spec = &model.spec;
        let id = spec.id.as_str();
        let source = library::source(id);
        let count = library::weights(id).count();
        let name = match id {
            library::RGB => "YOLO26",
            "bird-photo" => "ConvNeXt",
            "forest-smoke" => "YOLO26s · Wildfire",
            "forest-smoke-nano" => "YOLO11n · FireSmock",
            _ => t(&spec.display_name),
        };
        let desc = if source.is_some() {
            t(examples(id).0)
        } else {
            t("ONNX local")
        };
        let broken = lib
            .installed
            .iter()
            .find(|i| i.weight.id == id && failed(i))
            .map(|i| i.weight);
        let problem = broken.is_some() || invalid(&model.available);
        let ready = model.is_available();
        let direct = source.filter(|_| count == 1 && !ready && !problem);
        let outdated = ready && source.is_some_and(|w| w.update_available(spec));
        let state = if matches!(model.available, Availability::Unsupported)
            || lib
                .results
                .get(id)
                .is_some_and(|r| r.as_ref().is_err_and(|e| e.contains("incompatible")))
        {
            t("Modelo incompatible").to_owned()
        } else if outdated {
            t("Actualización disponible").to_owned()
        } else if problem {
            t("Integridad incorrecta").to_owned()
        } else if ready {
            t("Instalado").to_owned()
        } else if count > 1 {
            crate::i18n::text(format!("{count} pesos"))
        } else if let Some(w) = source {
            mb(w.bytes)
        } else {
            t("Sin instalar").to_owned()
        };
        let label = if problem && source.is_some() {
            "Reparar"
        } else if direct.is_some() {
            "Descargar"
        } else if ready {
            "Detalles"
        } else {
            "Ver opciones"
        };
        let color = if problem || outdated {
            AMB
        } else if ready {
            GRN
        } else {
            MUT
        };
        let icon = match id {
            "forest-crowns" | "tree-photo" => "forest",
            "forest-fire" | "forest-smoke" | "forest-smoke-nano" | "thermal-fire" => "alert",
            _ if source.is_none() => "layers",
            _ => "vision",
        };
        Self {
            title: name.into(),
            description: desc.into(),
            status: state,
            color,
            icon,
            label,
            direct,
            broken,
        }
    }

    fn row(&self, ui: &mut Ui, height: f32, selected: bool) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(
            Vec2::new((ui.available_width() - 10.).max(1.), height),
            egui::Sense::click(),
        );
        let hint = format!("{} · {} · {}", self.title, self.description, self.status);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &hint)
        });
        widgets::reveal_focus(&resp);
        let p = ui.painter_at(r);
        if selected || resp.hovered() || resp.has_focus() {
            let fill = if selected { ICE_BG } else { G3 };
            p.rect(
                r,
                RADIUS,
                fill,
                egui::Stroke::new(
                    if resp.has_focus() { 2. } else { 1. },
                    if resp.has_focus() {
                        TXT
                    } else if selected {
                        ICE_LINE
                    } else {
                        G2
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if selected {
                p.vline(
                    r.left() + 2.,
                    r.top() + 7. ..=r.bottom() - 7.,
                    egui::Stroke::new(3., ICE),
                );
            }
        } else {
            p.hline(r.x_range(), r.bottom() - 1., egui::Stroke::new(1., G2));
        }
        let with_icon = r.width() >= 360.;
        let x = r.left() + if with_icon { 54. } else { 12. };
        if with_icon {
            widgets::icon(
                &p,
                self.icon,
                r.left_center() + Vec2::new(28., 0.),
                22.,
                if selected { ICE } else { DIM },
            );
        }
        let width = (r.right() - x - 14.).max(1.);
        let status_font = mono(FONT_SUB);
        let value_w = p
            .layout_no_wrap(self.status.clone(), status_font.clone(), self.color)
            .size()
            .x;
        let separate = value_w < width * 0.36;
        let room = if separate {
            width - value_w - 14.
        } else {
            width
        };
        let font = head(if r.width() < 390. {
            FONT_BODY
        } else {
            FONT_BAR
        });
        p.text(
            egui::pos2(x, r.center().y - 11.),
            egui::Align2::LEFT_CENTER,
            elide(ui, &self.title, &font, room),
            font,
            TXT,
        );
        let line = if separate {
            &self.description
        } else {
            &self.status
        };
        p.text(
            egui::pos2(x, r.center().y + 11.),
            egui::Align2::LEFT_CENTER,
            elide(ui, line, &proportional(FONT_SUB), room),
            proportional(FONT_SUB),
            if separate { MUT } else { self.color },
        );
        if separate {
            p.text(
                r.right_center() - Vec2::new(14., 0.),
                egui::Align2::RIGHT_CENTER,
                &self.status,
                status_font,
                self.color,
            );
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
    }

    fn preview(
        &self,
        ui: &mut Ui,
        lib: &mut Library,
        model: &Discovered,
        height: f32,
        enabled: bool,
    ) {
        let id = model.spec.id.as_str();
        let (r, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let p = ui.painter_at(r);
        p.rect(
            r,
            RADIUS_PANEL,
            G1,
            egui::Stroke::new(1., G2),
            egui::StrokeKind::Inside,
        );
        let cover = Rect::from_min_size(r.min, Vec2::new(r.width(), height - 205.));
        let example = library::source(id)
            .filter(|_| has_example(id))
            .map(|_| examples(id));
        if let Some((_, _, bytes)) = example {
            let texture = picture(ui, lib, id, bytes);
            let image = texture.resolution_vec2();
            let scale = (cover.width() / image.x).max(cover.height() / image.y);
            let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), cover.size() / (image * scale));
            egui::Image::from_texture(&texture)
                .uv(uv)
                .corner_radius(RADIUS_PANEL)
                .paint_at(ui, cover);
            let caption = t("Imagen de ejemplo");
            let g = p.layout_no_wrap(caption.into(), medium(FONT_LABEL), HUD_TXT);
            let chip = Rect::from_min_size(
                cover.left_bottom() + Vec2::new(12., -38.),
                g.size() + Vec2::new(20., 12.),
            );
            p.rect_filled(chip, RADIUS, HUD_PANEL);
            p.galley(chip.min + Vec2::new(10., 6.), g, HUD_TXT);
        } else {
            p.rect_filled(cover, RADIUS_PANEL, CHROME);
            widgets::icon(&p, "layers", cover.center(), 40., DIM);
        }
        let info = r.shrink(18.);
        let x = info.left();
        let max = info.width();
        let y = cover.bottom() + 14.;
        let title = head(if r.width() >= 410. { FONT_KPI } else { FONT_H1 });
        p.text(
            egui::pos2(x, y),
            egui::Align2::LEFT_TOP,
            elide(ui, &self.title, &title, max),
            title,
            TXT,
        );
        let context = if id == "thermal-fire" || id == "yolo26m-bambi" {
            t("Cámara térmica")
        } else if example.is_none() {
            t("ONNX local")
        } else if model.spec.task == detect::Task::Classify {
            t("Foto")
        } else {
            "RGB"
        };
        let detail = format!("{} · {context}", self.description);
        p.text(
            egui::pos2(x, y + 36.),
            egui::Align2::LEFT_TOP,
            elide(ui, &detail, &proportional(FONT_TITLE), max),
            proportional(FONT_TITLE),
            MUT,
        );
        p.text(
            egui::pos2(x, y + 65.),
            egui::Align2::LEFT_TOP,
            elide(ui, &self.status, &mono_bold(FONT_BODY), max),
            mono_bold(FONT_BODY),
            self.color,
        );
        let action =
            Rect::from_min_size(info.left_bottom() - Vec2::new(0., 50.), Vec2::new(max, 50.));
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().id_salt(id).max_rect(action), |ui| {
                widgets::touch_icon(
                    ui,
                    action.size(),
                    Some(if self.direct.is_some() {
                        "down"
                    } else {
                        "layers"
                    }),
                    self.label,
                    "",
                    Kind::Primary,
                    FONT_TITLE,
                    0.,
                    enabled || self.direct.is_none(),
                )
                .clicked()
            })
            .inner;
        if clicked {
            lib.detail = Some(id.to_owned());
            lib.removing = None;
            if let Some(w) = self.broken {
                lib.chosen.insert(w.id, w);
            }
            if let Some(w) = self.direct.filter(|_| enabled) {
                lib.download(w, false);
            }
        }
    }
}

fn local_card(app: &mut CometaApp, ui: &mut Ui, model: &Discovered, enabled: bool) {
    let spec = &model.spec;
    ui.add_space(SPACE_2);
    crate::menu::panel(ui, |ui| {
        ui.label(
            RichText::new(t(&spec.display_name))
                .font(head(FONT_SUB))
                .color(TXT),
        );
        ui.label(
            RichText::new(format!("{}  ·  {}", t("ONNX local"), spec.file))
                .font(mono(FONT_LABEL))
                .color(MUT),
        );
        if spec.id == "yolo26m-bambi" {
            ui.colored_label(AMB, t("Solo para imágenes térmicas."));
        }
        if model.is_available() {
            ui.colored_label(GRN, t(&status(model)));
            if app
                .library
                .measuring
                .as_ref()
                .is_some_and(|job| job.id == spec.id)
            {
                ui.spinner();
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    run_actions(app, ui, model, None, enabled);
                });
            }
            result(ui, &mut app.library, model);
        } else {
            ui.label(t(
                "Importa el archivo ONNX correspondiente. Se comprobará su SHA-256.",
            ));
            if !matches!(model.available, detect::manifest::Availability::Missing) {
                ui.colored_label(AMB, t(&status(model)));
            }
            if widgets::pill_button(ui, "Importar ONNX", Kind::Normal, enabled).clicked() {
                import_onnx(&mut app.library, Some(&spec.id));
            }
        }
        if let Some(license) = &spec.license {
            ui.label(
                RichText::new(t(license))
                    .font(proportional(FONT_LABEL))
                    .color(MUT),
            );
        }
    });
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

fn weight_picker(
    ui: &mut Ui,
    options: &[Weight],
    installed: &[Installed],
    selected: Weight,
    enabled: bool,
) -> Weight {
    let mut picked = selected;
    if options.len() <= 1 {
        return picked;
    }
    let gap = SPACE_1;
    let cols = (((ui.available_width() + gap) / (72. + gap)).floor() as usize)
        .clamp(1, options.len().min(5));
    let width = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).min(142.);
    for group in options.chunk_by(|a, b| a.rgb_precision() == b.rgb_precision()) {
        for row in group.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &w in row {
                    let name = match w.rgb_precision() {
                        Some(precision) => {
                            let first = w
                                .key
                                .chars()
                                .next()
                                .map(|c| c.to_ascii_uppercase())
                                .unwrap_or('?');
                            format!("{first} {precision}")
                        }
                        None => w.key.to_ascii_uppercase(),
                    };
                    let have = installed.iter().find(|i| i.weight == w);
                    let size = mb(have.map_or(w.bytes, |i| i.bytes));
                    let kind = if selected == w {
                        Kind::Selected
                    } else {
                        Kind::Normal
                    };
                    let response = widgets::touch(
                        ui,
                        Vec2::new(width, CONTROL_H),
                        &name,
                        &size,
                        kind,
                        FONT_SMALL,
                        0.,
                        enabled,
                    );
                    if let Some(i) = have {
                        ui.painter().circle_filled(
                            response.rect.right_top() + Vec2::new(-6., 6.),
                            2.5,
                            if i.active { GRN } else { MUT },
                        );
                    }
                    if response.on_hover_text(w.name).clicked() {
                        picked = w;
                    }
                }
            });
        }
    }
    picked
}

fn card(app: &mut CometaApp, ui: &mut Ui, id: &'static str, model: &Discovered, enabled: bool) {
    let (title, detail, bytes) = examples(id);
    let lib = &mut app.library;
    let active = lib
        .installed
        .iter()
        .find(|i| i.weight.id == id && i.active)
        .map(|i| i.weight);
    let options = visible_weights(id, lib.filter, &lib.installed);
    let Some(&first) = options.first() else {
        return;
    };
    let selected = lib
        .chosen
        .get(id)
        .copied()
        .filter(|w| options.contains(w))
        .or(active)
        .unwrap_or(first);
    let busy = lib.job.is_some() || lib.measuring.is_some();
    let texture = has_example(id).then(|| picture(ui, lib, id, bytes));
    ui.add_space(SPACE_2);
    crate::menu::panel(ui, |ui| {
        ui.spacing_mut().interact_size.y = 18.;
        // Cabecera compacta. El estado se muestra como texto incluso sin imagen.
        ui.horizontal_top(|ui| {
            if let Some(texture) = texture.filter(|_| ui.available_width() > 320.0) {
                let width = (ui.available_width() * 0.29).clamp(92.0, 124.0);
                let thumb_h = width * 9.0 / 16.0;
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(width + 6.0, thumb_h + 6.0),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(rect);
                painter.rect(
                    rect,
                    egui::CornerRadius::same(RADIUS),
                    G0,
                    egui::Stroke::new(1.0, EDGE),
                    egui::StrokeKind::Inside,
                );
                let img_rect =
                    Rect::from_min_size(rect.min + Vec2::splat(3.0), Vec2::new(width, thumb_h));
                let ratio = img_rect.aspect_ratio() / texture.aspect_ratio();
                let uv = Rect::from_center_size(
                    egui::Pos2::new(0.5, 0.5),
                    Vec2::new(ratio.min(1.0), (1.0 / ratio).min(1.0)),
                );
                painter.image(texture.id(), img_rect, uv, Color32::WHITE);
            }
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = SPACE_1;
                ui.add(
                    egui::Label::new(RichText::new(t(title)).font(head(FONT_TITLE)).color(TXT))
                        .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(t(detail))
                            .font(proportional(FONT_SMALL))
                            .color(MUT),
                    )
                    .wrap(),
                );
            });
        });
        let w = weight_picker(ui, &options, &app.library.installed, selected, !busy);
        if w != selected {
            app.library.removing = None;
            app.library.chosen.insert(id, w);
        }
        let installed = app.library.installed.iter().find(|i| i.weight == w);
        let revision = installed.and_then(|i| i.revision.clone());
        let size = mb(installed.map_or(w.bytes, |i| i.bytes));
        let have = installed.is_some();
        let problem = installed.is_some_and(failed);
        let current = have && !problem && active == Some(w) && model.is_available();
        let (badge, color) = if problem {
            ("Integridad incorrecta".to_owned(), AMB)
        } else if current {
            ("Peso activo".to_owned(), GRN)
        } else if active == Some(w) {
            (status(model), AMB)
        } else if have {
            ("Descargado".to_owned(), TXT)
        } else {
            ("Sin descargar".to_owned(), MUT)
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            ui.label(
                RichText::new(format!("{}  ·  {size}", w.name))
                    .font(medium(FONT_SMALL))
                    .color(TXT),
            );
            ui.label(
                RichText::new(t(&badge))
                    .font(medium(FONT_SMALL))
                    .color(color),
            );
            if let Some(cap) = app
                .library
                .capacity
                .filter(|_| !app.library.results.get(id).is_some_and(Result::is_ok))
            {
                let advice = cap.advice(w);
                let color = if advice.starts_with("Recomendado") {
                    GRN
                } else if advice.starts_with("Poca") {
                    AMB
                } else {
                    MUT
                };
                ui.label(
                    RichText::new(crate::i18n::text(format!("Este equipo · {advice}")))
                        .font(proportional(FONT_SMALL))
                        .color(color),
                );
            }
        });
        // ---- Progreso o acciones principales ----
        match app.library.pending.filter(|(p, _)| p.id == id) {
            Some((p, true)) => {
                ui.label(crate::i18n::text(format!("Descargando {}", p.name)));
                crate::offline::progress(ui, &app.library.transfer.clone());
            }
            Some((_, false)) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spinner();
                    ui.label(t("Comprobando…"));
                });
            }
            None if app
                .library
                .measuring
                .as_ref()
                .is_some_and(|job| job.id == id) => {}
            None => {
                ui.add_enabled_ui(enabled && !busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                        store_actions(app, ui, id, w, have, current, model, bytes);
                    });
                });
            }
        }
        // ---- Cajón Detalles ----
        if details_open(ui, id) {
            ui.add_space(SPACE_1);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 18.0;
                if ui.link(format!("{} · {}", w.publisher(), w.repo)).clicked() {
                    crate::app::open_url(&w.page());
                }
                let license = t(model.spec.license.as_deref().unwrap_or("—"));
                let mut info = license.to_owned();
                if let Some(rev) = revision.as_deref() {
                    let short = if rev.starts_with("models-") {
                        rev
                    } else {
                        rev.get(..9).unwrap_or(rev)
                    };
                    info.push_str(&format!("  ·  {short}"));
                }
                ui.label(RichText::new(info).font(mono(FONT_LABEL)).color(MUT));
            });
        }
        if current {
            result(ui, &mut app.library, model);
        }
    });
}

// The actions run in a nested UI, while the parent card reads the state.
// Keep the key stable across those scopes and across changes of column.
fn details_key(id: &str) -> egui::Id {
    egui::Id::unique(("store-drawer", id))
}

fn details_open(ui: &Ui, id: &str) -> bool {
    ui.data(|data| data.get_temp(details_key(id)).unwrap_or(false))
}

fn details_button(ui: &mut Ui, id: &str) -> egui::Response {
    let response = widgets::pill_button(ui, "Detalles", Kind::Ghost, true);
    if response.clicked() {
        let open = details_open(ui, id);
        ui.data_mut(|data| data.insert_temp(details_key(id), !open));
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn store_actions(
    app: &mut CometaApp,
    ui: &mut Ui,
    id: &'static str,
    w: Weight,
    have: bool,
    current: bool,
    model: &Discovered,
    bytes: &'static [u8],
) {
    let enabled = ui.is_enabled() && app.library.job.is_none();
    if !have {
        let label = crate::i18n::text(format!("Descargar · {}", mb(w.bytes)));
        if widgets::pill_button(ui, &label, Kind::Primary, enabled).clicked() {
            app.library.download(w, false);
        }
        details_button(ui, id);
        return;
    }
    let repair = app
        .library
        .installed
        .iter()
        .any(|i| i.weight == w && (failed(i) || (i.active && !model.is_available())));
    if current {
        run_actions(app, ui, model, has_example(id).then_some(bytes), enabled);
    } else if repair {
        if widgets::pill_button(ui, "Volver a descargar", Kind::Primary, enabled).clicked() {
            app.library.download(w, false);
        }
    } else if widgets::pill_button(ui, "Usar este peso", Kind::Primary, enabled).clicked() {
        app.library.start(Some((w, false)), move || {
            library::activate(w).map(|()| (None, "Peso activado"))
        });
    }
    let update = if current && w.update_available(&model.spec) {
        "Actualizar"
    } else {
        "Buscar actualización"
    };
    if !repair && widgets::pill_button(ui, update, Kind::Normal, enabled).clicked() {
        app.library.download(w, false);
        return;
    }
    if details_button(ui, id).clicked() {
        return;
    }
    if app.library.removing == Some(w) {
        ui.label(RichText::new(t("¿Eliminar este peso?")).color(AMB));
        if widgets::pill_button(ui, "Sí, eliminar", Kind::Danger, enabled).clicked() {
            app.library.remove(w);
        }
        if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
            app.library.removing = None;
        }
    } else if widgets::pill_button(ui, "Eliminar peso", Kind::Danger, enabled).clicked() {
        app.library.removing = Some(w);
    }
}

fn run_actions(
    app: &mut CometaApp,
    ui: &mut Ui,
    model: &Discovered,
    example: Option<&'static [u8]>,
    enabled: bool,
) {
    if let Some(mode) = DetectMode::ALL
        .into_iter()
        .find(|mode| supports(model, *mode))
    {
        if widgets::pill_button(ui, "Usar en directo", Kind::Primary, enabled).clicked() {
            app.edit_settings(|s| s.detect_mode = mode);
            app.set_vision_models(std::slice::from_ref(&model.spec.id));
            app.request_vision(true);
            app.library.open = false;
            return;
        }
    }
    let still = widgets::pill_button(ui, "Analizar foto", Kind::Normal, enabled).clicked();
    let live =
        widgets::pill_button(ui, "Fotograma", Kind::Normal, enabled && app.video_live).clicked();
    let test =
        example.is_some() && widgets::pill_button(ui, "Probar", Kind::Normal, enabled).clicked();
    let video = model.spec.task == detect::Task::Detect
        && widgets::pill_button(ui, "Probar vídeo", Kind::Normal, enabled).clicked();
    if video {
        let reference = app.library.reference.clone().filter(|(_, movie)| *movie);
        app.library.spawn_trial(model.clone(), true, move || {
            if let Some((frame, _)) = reference {
                return Ok(frame);
            }
            let mut reader = benchmark_clip()?;
            benchmark_frame(&mut reader, 13).map(Arc::new)
        });
        return;
    }
    if let Some((frame, false)) = &app.library.reference {
        if widgets::pill_button(ui, "Misma imagen", Kind::Normal, enabled).clicked() {
            let frame = frame.clone();
            app.library
                .spawn_trial(model.clone(), false, move || Ok(frame));
            return;
        }
    }
    if !(still || live || test) {
        return;
    }
    let file = if still {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JPG / PNG", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        Some(path)
    } else {
        None
    };
    let last = app.last_rgb.clone();
    app.library
        .spawn_trial(model.clone(), false, move || match file {
            Some(path) => Ok(Arc::new(open_image(&path)?)),
            None if live => last.ok_or_else(|| "Sin señal".to_owned()),
            None => demo_frame(example.expect("test button has a sample")),
        });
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
fn both_rows_of_rgb_weights_are_directly_selectable_in_a_narrow_card() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let options = visible_weights(library::RGB, StoreFilter::All, &[]);
    let mut selected = options[0];
    let mut frame = |events| {
        let mut bounds = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                ui.set_width(410.);
                ui.spacing_mut().item_spacing.y = SPACE_2;
                bounds = ui
                    .scope(|ui| {
                        selected = weight_picker(ui, &options, &[], selected, true);
                    })
                    .response
                    .rect;
            },
        );
        output.textures_delta.clear();
        (selected, bounds)
    };
    let (_, bounds) = frame(vec![]);
    for (index, expected) in options.iter().enumerate().rev() {
        let pos = bounds.left_top()
            + Vec2::new(
                bounds.width() * ((index % 5) as f32 + 0.5) / 5.,
                bounds.height() * if index < 5 { 0.25 } else { 0.75 },
            );
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        assert_eq!(frame(vec![click(false)]).0, *expected);
    }
}

#[test]
fn nested_details_button_toggles_only_its_own_model_card() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let frame = |events| {
        let mut button = Rect::NOTHING;
        let mut open = false;
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.add_enabled_ui(true, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    button = details_button(ui, "forest-crowns").rect;
                });
            });
            open = details_open(ui, "forest-crowns");
            assert!(!details_open(ui, "forest-fire"));
        });
        output.textures_delta.clear();
        (button.center(), open)
    };
    let (pos, initial) = frame(vec![]);
    assert!(!initial);
    let click = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for expected in [true, false] {
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        assert_eq!(frame(vec![click(false)]).1, expected);
        assert_eq!(frame(vec![]).1, expected);
    }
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

fn result(ui: &mut Ui, store: &mut Library, model: &Discovered) {
    let id = &model.spec.id;
    let Some(value) = store.results.get(id) else {
        return;
    };
    let trial = match value {
        Ok(trial) => trial,
        Err(e) => {
            ui.colored_label(AMB, t(e));
            return;
        }
    };
    if trial.video {
        ui.label(t("Vídeo de ejemplo · 30 fotogramas"));
    }
    let mut rows: Vec<_> = store
        .results
        .iter()
        .filter_map(|(name, data)| Some((name, &data.as_ref().ok()?.measurement)))
        .collect();
    rows.sort_by(|a, b| a.1.p95_ms.total_cmp(&b.1.p95_ms).then_with(|| a.0.cmp(b.0)));
    let slowest = rows.last().map_or(1., |(_, row)| row.p95_ms.max(1.));
    for (name, data) in rows {
        let profile = if !data.predictions.is_empty() || data.p95_ms >= 500. {
            "Foto"
        } else if data.p95_ms <= 1000. / 12. {
            "En directo"
        } else {
            "Ocasional"
        };
        let fps = 1000. / data.ms.max(0.001);
        let missed = data.over_deadline;
        let provider = if cfg!(windows) && data.provider == "CPU" {
            "DirectML → CPU"
        } else {
            &data.provider
        };
        let title = store
            .catalog
            .by_id(name)
            .map_or(name.as_str(), |m| t(&m.spec.display_name));
        let ink = if name == id { ICE } else { MUT };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = SPACE_1;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 22.;
                ui.label(RichText::new(title).font(head(FONT_BODY)).color(TXT))
                    .on_hover_text(name);
                ui.label(RichText::new(provider).font(medium(FONT_SMALL)).color(MUT));
                ui.label(
                    RichText::new(t(profile))
                        .font(medium(FONT_SMALL))
                        .color(ink),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 20.;
                ui.label(
                    RichText::new(format!("p95 {:.1} ms", data.p95_ms))
                        .font(mono_bold(FONT_SMALL))
                        .color(TXT),
                );
                for metric in [format!("p50 {:.1} ms", data.ms), format!("≈ {fps:.1} fps")] {
                    ui.label(RichText::new(metric).font(mono(FONT_SMALL)).color(MUT));
                }
                ui.label(
                    RichText::new(format!(">500 ms  {missed}/{}", data.samples))
                        .font(mono(FONT_SMALL))
                        .color(if missed > 0 { AMB } else { MUT }),
                );
            });
            let (rail, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), SPACE_1),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(rail, RADIUS_SM, G4);
            let fraction = (data.p95_ms / slowest).clamp(0., 1.) as f32;
            ui.painter().rect_filled(
                rail.with_max_x(rail.left() + fraction * rail.width()),
                RADIUS_SM,
                ink,
            );
        });
    }
    let m = &trial.measurement;
    let tex = store.previews.entry(id.clone()).or_insert_with(|| {
        ui.ctx().load_texture(
            "model-result",
            trial.thumbnail.clone(),
            egui::TextureOptions::LINEAR,
        )
    });
    if model.spec.task == detect::Task::Classify {
        // Keep the crop that was actually classified next to the three scores.
        ui.horizontal_top(|ui| {
            let side = (ui.available_width() * 0.26).clamp(88., 136.);
            ui.add(
                egui::Image::new(&*tex)
                    .fit_to_exact_size(Vec2::splat(side))
                    .corner_radius(RADIUS_SM as f32),
            );
            ui.add_space(SPACE_2);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = SPACE_2;
                let width = ui.available_width().min(560.);
                for (i, (name, value)) in m.predictions.iter().enumerate() {
                    let (r, resp) =
                        ui.allocate_exact_size(Vec2::new(width, 36.), egui::Sense::hover());
                    let p = ui.painter_at(r);
                    let ink = if i == 0 { TXT } else { MUT };
                    let font = if i == 0 {
                        head(FONT_BAR)
                    } else {
                        proportional(FONT_BODY)
                    };
                    let label = t(name).replace("___", " · ").replace('_', " ");
                    p.text(
                        r.left_top(),
                        egui::Align2::LEFT_TOP,
                        elide(ui, &label, &font, (width - 72.).max(1.)),
                        font,
                        ink,
                    );
                    p.text(
                        r.right_top(),
                        egui::Align2::RIGHT_TOP,
                        format!("{:.1}%", value * 100.),
                        mono(FONT_BODY),
                        ink,
                    );
                    let mut bar = Rect::from_min_max(
                        r.left_bottom() - Vec2::new(0., SPACE_1),
                        r.right_bottom(),
                    );
                    p.rect_filled(bar, RADIUS_SM, G3);
                    bar.set_width(width * value.clamp(0., 1.) as f32);
                    p.rect_filled(bar, RADIUS_SM, if i == 0 { ICE } else { MUT });
                    resp.on_hover_text(label);
                }
            });
        });
        ui.colored_label(
            AMB,
            t("Clasificación orientativa del centro de la foto. Requiere revisión."),
        );
    } else {
        let r = ui
            .add(
                egui::Image::new(&*tex)
                    .max_size(Vec2::new(ui.available_width(), 156.))
                    .corner_radius(RADIUS_SM as f32),
            )
            .rect;
        let scale = r.size() / trial.original;
        let painter = ui.painter_at(r);
        for b in &m.boxes {
            let v = |x: f64, y: f64| r.min + Vec2::new(x as f32, y as f32) * scale;
            let area = egui::Rect::from_two_pos(v(b[0], b[1]), v(b[2], b[3]));
            painter.rect_stroke(
                area,
                1.,
                egui::Stroke::new(1.6, HUD_MINT),
                egui::StrokeKind::Inside,
            );
        }
        let label = if model.spec.output_format == "deepforest" {
            "copas candidatas · sin revisar"
        } else {
            "detecciones"
        };
        ui.label(format!("{}  {}", m.boxes.len(), t(label)));
        if let Some(min) = m.greenness.iter().flatten().min_by(|a, b| a.total_cmp(b)) {
            let note = t("El verdor varía con la luz y la especie.");
            ui.colored_label(MUT, format!("ExG min {min:.1}   ·   {note}"));
        }
    }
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
