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
    Catalog, DetectMode, Detector, Discovered, SafeDetector,
};
use cometa_core::{runtime::io, sync::RevisionBus, transfer::Transfer, video::RgbFrame};
use egui::{Color32, Rect, RichText, Ui, Vec2};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread::JoinHandle,
};

/// Model to select when a job ends, and the notice for the user.
pub type Done = (Option<String>, &'static str);
type Job = JoinHandle<Result<(Catalog, Vec<Installed>, Done), String>>;
struct Trial {
    measurement: library::Measurement,
    thumbnail: egui::ColorImage,
    original: Vec2,
}
type TrialJob = JoinHandle<Result<Trial, String>>;
pub struct Library {
    pub catalog: Arc<Catalog>,
    installed: Vec<Installed>,
    job: Option<Job>,
    pub open: bool,
    pictures: HashMap<String, egui::TextureHandle>,
    transfer: Arc<Transfer>,
    /// Card waiting for the job, and whether it downloads or only verifies.
    pending: Option<(Weight, bool)>,
    measuring: Option<(String, TrialJob)>,
    results: HashMap<String, Result<Trial, String>>,
    previews: HashMap<String, egui::TextureHandle>,
    chosen: HashMap<&'static str, Weight>,
    capacity: Option<Capacity>,
    sizing: Option<JoinHandle<Capacity>>,
    /// Weight asked for removal (two-click confirmation on its card).
    removing: HashSet<&'static str>,
    /// Filter chips of the store grid (Todos / En directo / Foto / Instalados).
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
    Installed,
}

impl StoreFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Live, Self::Photo, Self::Installed];
    fn label(self) -> &'static str {
        match self {
            Self::All => "Todos",
            Self::Live => "En directo",
            Self::Photo => "Foto",
            Self::Installed => "Instalados",
        }
    }
    fn keeps(self, id: &'static str, have: bool) -> bool {
        match self {
            Self::All => true,
            Self::Live => id != "tree-photo" && id != "leaf-photo",
            Self::Photo => id == "tree-photo" || id == "leaf-photo",
            Self::Installed => have,
        }
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / 1e6)
}

/// Etiqueta corta del chip de peso: «N · 5M», «S · 38M».
fn weight_dropdown_label(w: Weight) -> String {
    let m = w.bytes as f64 / 1e6;
    let size = if m >= 100.0 {
        format!("{m:.0} MB")
    } else {
        format!("{m:.1} MB")
    };
    let tier = match w.key {
        "n" => "Rápido",
        "s" => "Equilibrado",
        "m" => "Preciso",
        "l" => "Alto detalle",
        "x" => "Máximo",
        _ => "",
    };
    if tier.is_empty() {
        format!("{} · {size}", w.key.to_uppercase())
    } else {
        format!("{} · {size} · {}", w.key.to_uppercase(), t(tier))
    }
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
            open: crate::preview_panel("store"),
            pictures: Default::default(),
            transfer: Default::default(),
            pending: None,
            measuring: None,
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

    /// Asks the publisher for its latest revision on every click.
    fn download(&mut self, w: Weight, select: bool) {
        if self.job.is_some() {
            return; // Keep Cancel wired to the transfer that is actually running.
        }
        let transfer = Arc::new(Transfer::default());
        self.transfer = transfer.clone();
        self.start(Some((w, true)), move || {
            let before = installed_file(w);
            io()?.block_on(library::download(w, &transfer))?;
            let note = match (before, installed_file(w)) {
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
        self.removing.insert(w.id);
        self.start(Some((w, false)), move || {
            cometa_core::detect::library::remove(w)?;
            Ok((None, "Peso eliminado"))
        });
    }

    fn spawn_trial(
        &mut self,
        model: Discovered,
        frame: impl FnOnce() -> Result<Arc<RgbFrame>, String> + Send + 'static,
    ) {
        if self.measuring.is_none() {
            let id = model.spec.id.clone();
            let job = std::thread::spawn(move || trial(&model, frame()?.as_ref()));
            self.measuring = Some((id, job));
        }
    }

    pub fn poll(&mut self, revisions: &RevisionBus) -> Option<Result<Done, String>> {
        if self.sizing.as_ref().is_some_and(|j| j.is_finished()) {
            self.capacity = self.sizing.take().and_then(|j| j.join().ok());
        }
        if self
            .measuring
            .as_ref()
            .is_some_and(|(_, j)| j.is_finished())
        {
            let (id, job) = self.measuring.take()?;
            self.previews.remove(&id);
            self.results
                .insert(id, job.join().unwrap_or_else(|_| Err("Error ONNX".into())));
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
            if let Some((w, _)) = pending {
                self.removing.remove(w.id);
            }
            // Download, import, activation or removal all change the library.
            revisions.bump_models();
            // An import or a weight switch changes what this id runs: old trials go.
            if let Some(id) = &done.0 {
                self.results.remove(id);
                self.previews.remove(id);
            }
            // Installing changes the free memory the advice is based on.
            self.capacity = None;
            if let Some((w, _)) = pending {
                self.results.remove(w.id);
                self.previews.remove(w.id);
                // Measure the new weight on this device straight away.
                if let Some(m) = self.catalog.by_id(w.id).filter(|m| m.is_available()) {
                    let bytes = examples(w.id).2;
                    self.spawn_trial(m.clone(), move || demo_frame(bytes));
                }
            }
            done
        }))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.transfer.cancel();
        if let Some((_, job)) = self.measuring.take() {
            let _ = job.join();
        }
    }
}

pub fn selected(app: &CometaApp) -> Vec<String> {
    let s = &app.settings;
    if !s.vision_models.is_empty() {
        return s.vision_models.clone();
    }
    if !s.fauna_model_id.is_empty() {
        return vec![s.fauna_model_id.clone()];
    }
    let cat = &app.library.catalog;
    let active = cat
        .models
        .iter()
        .find(|m| m.spec.file == s.fauna_model.file_name() && m.is_available())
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
    let busy = app.library.job.is_some();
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
        if busy && app.library.pending.is_none() {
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
        let w = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
        let size = Vec2::new(w, CONTROL_H);
        if ready {
            let name = rgb.map_or("", |m| m.spec.display_name.as_str());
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
                app.library.open = true;
            }
        } else if widgets::touch(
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
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("ONNX", &["onnx"])
                .pick_file()
            {
                app.library.start(None, move || {
                    library::import(&path).map(|id| (Some(id), "Modelo importado y verificado"))
                });
            }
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
            app.library
                .start(None, || Ok((None, "Biblioteca verificada")));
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

fn examples(id: &str) -> (&'static str, &'static str, &'static [u8]) {
    match id {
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
        "leaf-photo" => (
            "Daños en hojas",
            "Foto cercana de cultivos · 38 clases",
            include_bytes!("../assets/demo/plantvillage-apple.jpg"),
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

pub fn store(app: &mut CometaApp, ui: &mut Ui) {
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
    let ready = library::SOURCES
        .iter()
        .filter(|id| cat.by_id(id).is_some_and(Discovered::is_available))
        .count();
    // ---- Barra superior: recuento, resumen de hardware, filtros, verificar ----
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.label(
            RichText::new(crate::i18n::text(format!(
                "{ready} / {} instalados",
                library::SOURCES.len()
            )))
            .font(head(FONT_TITLE))
            .color(TXT),
        );
        // El chip de RAM solo avisa si de verdad va justo: «CPU 11 · libre 0.0 GB»
        // no le decía nada útil al piloto y ocupaba sitio en todas las pantallas.
        if let Some(cap) = app.library.capacity {
            let free_gb = cap.free as f64 / 1e9;
            if cap.free > 0 && free_gb < 1.0 {
                widgets::chip(
                    ui,
                    &crate::i18n::text(format!("Poca RAM libre: {:.1} GB", free_gb)),
                    Tone::Warn,
                    24.0,
                    mono(FONT_LABEL),
                );
            }
        }
        if app.library.job.is_some() && app.library.pending.is_none() {
            ui.spinner();
            ui.label(t("Comprobando…"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        for f in StoreFilter::ALL {
            let kind = if app.library.filter == f {
                Kind::Selected
            } else {
                Kind::Normal
            };
            if widgets::pill_button(ui, f.label(), kind, true).clicked() {
                app.library.filter = f;
            }
        }
        if widgets::pill_button(
            ui,
            "Verificar archivos",
            Kind::Ghost,
            enabled && app.library.job.is_none(),
        )
        .clicked()
        {
            app.library
                .start(None, || Ok((None, "Biblioteca verificada")));
        }
    });
    ui.label(
        RichText::new(t(
            "Cometa no incluye modelos. Al descargar se consulta la última versión publicada y se comprueba su SHA-256; si Cometa no la conoce, se prueba antes en este equipo.",
        ))
        .font(proportional(FONT_SMALL))
        .color(MUT),
    );
    if !enabled {
        ui.colored_label(AMB, t("Desconecta el dron antes de cambiar archivos."));
    }
    // ---- Rejilla: tarjetas iguales en 2 columnas si el ancho da, 1 si no ----
    let visible: Vec<&'static str> = library::SOURCES
        .iter()
        .copied()
        .filter(|id| {
            let id = *id;
            let have = app.library.installed.iter().any(|i| i.weight.id == id);
            app.library.filter.keeps(id, have)
        })
        .collect();
    ui.add_space(SPACE_1);
    if ui.available_width() >= 980.0 {
        // Dos columnas con layout vertical (top_down) propio en cada columna:
        // nunca `scope_builder` dentro de `horizontal`, que hereda `left_to_right`.
        for pair in visible.chunks(2) {
            ui.columns(2, |cols| {
                if let Some(model) = pair.first().and_then(|id| cat.by_id(id)) {
                    card(app, &mut cols[0], pair[0], model, enabled);
                }
                if let (Some(second), Some(model)) =
                    (pair.get(1), pair.get(1).and_then(|id| cat.by_id(id)))
                {
                    card(app, &mut cols[1], second, model, enabled);
                }
            });
        }
    } else {
        for id in visible {
            if let Some(model) = cat.by_id(id) {
                card(app, ui, id, model, enabled);
            }
        }
    }
}

fn card(app: &mut CometaApp, ui: &mut Ui, id: &'static str, model: &Discovered, enabled: bool) {
    let (title, detail, bytes) = examples(id);
    let lib = &mut app.library;
    let active = lib
        .installed
        .iter()
        .find(|i| i.weight.id == id && i.active)
        .map(|i| i.weight);
    let w = *lib.chosen.entry(id).or_insert_with(|| {
        active
            .or_else(|| library::source(id))
            .expect("listed source")
    });
    let have = lib.installed.iter().find(|i| i.weight == w);
    let revision = have.and_then(|i| i.revision.clone());
    let have = have.is_some();
    let current = have && active == Some(w) && model.is_available();
    let busy = lib.job.is_some() || lib.measuring.is_some();
    let advice = lib.capacity.map(|c| c.advice(w));
    let texture = lib
        .pictures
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
        .clone();
    let badge = if current {
        "Activo".to_string()
    } else if have && active == Some(w) {
        // The selected file no longer verifies (e.g. «Integridad incorrecta»).
        status(model)
    } else if have {
        "Descargado".into()
    } else {
        "Sin descargar".into()
    };
    ui.add_space(SPACE_2);
    widgets::card(ui, G3, G2, |ui| {
        // ---- Cabecera: miniatura 16:9 con distintivo + título + subtítulo ----
        ui.horizontal_top(|ui| {
            if ui.available_width() > 320.0 {
                let width = (ui.available_width() * 0.34).clamp(92.0, 168.0);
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
                // Distintivo de estado en la esquina superior izquierda.
                let (_bg, line, fg) = if current {
                    (GRN_BG, GRN_LINE, GRN)
                } else if have {
                    (G1, G2, TXT)
                } else {
                    (G0, G2, MUT)
                };
                let badge_rect = Rect::from_min_size(
                    rect.min + Vec2::new(5.0, 5.0),
                    Vec2::new(
                        painter
                            .layout_no_wrap(badge.clone(), medium(FONT_LABEL), TXT)
                            .size()
                            .x
                            + 14.0,
                        19.0,
                    ),
                );
                painter.rect_filled(
                    badge_rect,
                    egui::CornerRadius::same(RADIUS),
                    Color32::from_black_alpha(190),
                );
                painter.rect_stroke(
                    badge_rect,
                    egui::CornerRadius::same(RADIUS),
                    egui::Stroke::new(1.0, line),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &badge,
                    medium(FONT_LABEL),
                    fg,
                );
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
        // ---- Selector de tamaño (dropdown elegante) + chip de compatibilidad ----
        let options: Vec<Weight> = library::weights(id).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if options.len() > 1 {
                egui::ComboBox::from_id_salt(("store-weight", id))
                    .selected_text(RichText::new(weight_dropdown_label(w)).font(mono(FONT_SMALL)))
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        for pick in options {
                            let label = weight_dropdown_label(pick);
                            if ui
                                .selectable_label(
                                    pick == w,
                                    RichText::new(label).font(mono(FONT_SMALL)),
                                )
                                .clicked()
                            {
                                app.library.chosen.insert(id, pick);
                            }
                        }
                    });
            }
            if let Some(a) = advice.filter(|a| !a.starts_with("Sin estimación")) {
                let chip_tone = if a.starts_with("Recomendado") {
                    Tone::Ok
                } else if a.starts_with("Poca") {
                    Tone::Warn
                } else {
                    Tone::Quiet
                };
                widgets::chip(
                    ui,
                    &crate::i18n::text(format!("Este equipo · {a}")),
                    chip_tone,
                    22.0,
                    medium(FONT_LABEL),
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
            None if app.library.measuring.as_ref().is_some_and(|v| v.0 == id) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spinner();
                    ui.label(t("Midiendo rendimiento…"));
                });
            }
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
                ui.hyperlink_to(format!("Hugging Face · {}", w.repo), w.page());
                let license = t(model.spec.license.as_deref().unwrap_or("—"));
                let mut info = format!("{}  ·  {}  ·  {}", w.name, mb(w.bytes), license);
                if let Some(rev) = revision.as_deref() {
                    info.push_str(&format!("  ·  {}", &rev[..rev.len().min(9)]));
                }
                ui.label(RichText::new(info).font(mono(FONT_LABEL)).color(MUT));
            });
        }
    });
    // Un benchmark pertenece al peso en uso, no al chip en pantalla: fuera del
    // card para poder devolver `app` entre cada uso.
    if current {
        result(ui, &mut app.library, model);
    }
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
    if !current {
        if widgets::pill_button(ui, "Usar este peso", Kind::Primary, enabled).clicked() {
            app.library.start(Some((w, false)), move || {
                library::activate(w).map(|()| (None, "Peso activado"))
            });
        }
        if widgets::pill_button(ui, "Buscar actualización", Kind::Normal, enabled).clicked() {
            app.library.download(w, false);
        }
        details_button(ui, id);
        return;
    }
    if model.spec.task == detect::Task::Detect
        && widgets::pill_button(ui, "Usar en directo", Kind::Primary, enabled).clicked()
    {
        let mode = match id {
            "forest-fire" => DetectMode::Fire,
            "forest-crowns" => DetectMode::Census,
            _ => DetectMode::Surveillance,
        };
        app.edit_settings(|s| s.detect_mode = mode);
        app.set_vision_models(&[id.into()]);
        app.request_vision(true);
        app.library.open = false;
        return;
    }
    let still = widgets::pill_button(ui, "Analizar foto", Kind::Normal, enabled).clicked();
    let live =
        widgets::pill_button(ui, "Fotograma", Kind::Normal, enabled && app.video_live).clicked();
    let test = widgets::pill_button(ui, "Probar", Kind::Normal, enabled).clicked();
    if widgets::pill_button(ui, "Buscar actualización", Kind::Normal, enabled).clicked() {
        app.library.download(w, false);
        return;
    }
    if details_button(ui, id).clicked() {
        return;
    }
    if app.library.removing.contains(id) {
        ui.label(RichText::new(t("¿Eliminar este peso?")).color(AMB));
        if widgets::pill_button(ui, "Sí, eliminar", Kind::Danger, enabled).clicked() {
            app.library.remove(w);
        }
        if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
            app.library.removing.remove(id);
        }
    } else if widgets::pill_button(ui, "Eliminar peso", Kind::Danger, enabled).clicked() {
        // Confirmación a dos clics, justo en la tarjeta.
        app.library.removing.insert(id);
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
    app.library.spawn_trial(model.clone(), move || match file {
        Some(path) => Ok(Arc::new(open_image(&path)?)),
        None if live => last.ok_or_else(|| "Sin señal".to_owned()),
        None => demo_frame(bytes),
    });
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

fn trial(model: &Discovered, frame: &cometa_core::video::RgbFrame) -> Result<Trial, String> {
    let mut measurement = library::measure(model, frame)?;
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
        measurement,
        thumbnail,
        original: Vec2::new(frame.width as f32, frame.height as f32),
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
    let m = &trial.measurement;
    let timing = format!(
        "{}  ·  {:.1} ms  ·  {}",
        m.provider,
        m.ms,
        t("mediana de 3 pruebas")
    );
    ui.label(RichText::new(timing).font(mono(FONT_CAPTION)).color(GRN));
    let tex = store.previews.entry(id.clone()).or_insert_with(|| {
        ui.ctx().load_texture(
            "model-result",
            trial.thumbnail.clone(),
            egui::TextureOptions::LINEAR,
        )
    });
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
    if model.spec.task == detect::Task::Classify {
        for (label, score) in &m.predictions {
            ui.label(format!("{:.1}%   {label}", score * 100.));
        }
        ui.colored_label(
            AMB,
            t("Clasificación orientativa del centro de la foto. Requiere revisión."),
        );
    } else {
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
