//! La E/S de instalación y la verificación manual se ejecutan fuera del render.
use crate::i18n::t;
use crate::{
    app::CometaApp,
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::detect::{self, library, Catalog, DetectMode, Detector, Discovered, SafeDetector};
use egui::{RichText, Ui, Vec2};
use std::sync::Arc;

type Job = std::thread::JoinHandle<Result<(Catalog, Option<String>), String>>;
struct Trial {
    measurement: library::Measurement,
    thumbnail: egui::ColorImage,
    original: Vec2,
}
type TrialJob = std::thread::JoinHandle<Result<Trial, String>>;
pub struct Library {
    pub catalog: Arc<Catalog>,
    job: Option<Job>,
    pub open: bool,
    pictures: std::collections::HashMap<String, egui::TextureHandle>,
    progress: Arc<std::sync::atomic::AtomicU64>,
    installing: Option<String>,
    measuring: Option<(String, TrialJob)>,
    results: std::collections::HashMap<String, Result<Trial, String>>,
    previews: std::collections::HashMap<String, egui::TextureHandle>,
    previous: Vec<String>,
}

impl Library {
    pub fn new() -> Self {
        Self {
            catalog: Arc::new(Catalog::load()),
            job: None,
            open: crate::preview_panel("store"),
            pictures: Default::default(),
            progress: Default::default(),
            installing: None,
            measuring: None,
            results: Default::default(),
            previews: Default::default(),
            previous: previous_versions(),
        }
    }

    fn start(&mut self, work: impl FnOnce() -> Result<Option<String>, String> + Send + 'static) {
        if self.job.is_none() {
            self.job = Some(std::thread::spawn(move || {
                let id = work()?;
                Ok((Catalog::load(), id))
            }));
        }
    }

    pub fn poll(&mut self) -> Option<Result<Option<String>, String>> {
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
        self.installing = None;
        let result = self
            .job
            .take()?
            .join()
            .unwrap_or_else(|_| Err("Error al verificar modelos".into()));
        Some(result.map(|(catalog, id)| {
            self.catalog = Arc::new(catalog);
            id
        }))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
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

pub fn engines(app: &CometaApp) -> Vec<Arc<dyn Detector>> {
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
        detect::manifest::Availability::Missing => "Sin instalar".into(),
        detect::manifest::Availability::Unsupported => "Sin motor en directo".into(),
        _ => "Integridad incorrecta".into(),
    }
}

pub fn controls(app: &mut CometaApp, ui: &mut Ui) {
    let cat = app.library.catalog.clone();
    let rgb = cat.by_id(library::RGB);
    let ready = rgb.is_some_and(Discovered::is_available);
    let count = cat.models.iter().filter(|d| d.is_available()).count();
    let verified = cat
        .models
        .iter()
        .filter(|d| d.is_available() && d.spec.sha256.is_some())
        .count();
    let busy = app.library.job.is_some();
    let enabled = !busy && (app.demo.is_some() || !app.update_blocked());
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(crate::i18n::t("Biblioteca ONNX"))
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
        if busy {
            ui.spinner();
            ui.label(crate::i18n::t("Comprobando…"));
        }
    });
    if !cat.warning.is_empty() {
        ui.colored_label(AMB, &cat.warning);
    }
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
        if widgets::touch(
            ui,
            Vec2::new(w, CONTROL_H),
            if ready {
                "YOLO26n instalado"
            } else {
                "Descargar RGB"
            },
            "YOLO26n · 5 MB",
            if ready { Kind::Ghost } else { Kind::Primary },
            FONT_SMALL,
            0.0,
            !ready && enabled,
        )
        .clicked()
        {
            app.library.start(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?
                    .block_on(library::download_rgb())
                    .map(Some)
            });
        }
        if widgets::touch(
            ui,
            Vec2::new(w, CONTROL_H),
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
                app.library.start(move || library::import(&path).map(Some));
            }
        }
        if widgets::touch(
            ui,
            Vec2::new(w, CONTROL_H),
            "Verificar",
            "",
            Kind::Normal,
            FONT_SMALL,
            0.0,
            enabled,
        )
        .clicked()
        {
            app.library.start(|| Ok(None));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(
            crate::i18n::t("YOLO26n · AGPL-3.0 · Hugging Face"),
            library::RGB_PAGE,
        );
        ui.label(
            RichText::new(crate::i18n::t(
                "RGB para fauna, personas y vehículos. BAMBI es térmico.",
            ))
            .font(proportional(FONT_LABEL))
            .color(MUT),
        );
    });
    if !enabled && !busy {
        ui.colored_label(
            AMB,
            crate::i18n::t("Desconecta el dron antes de cambiar archivos."),
        );
    }
}

fn previous_versions() -> Vec<String> {
    let dir = detect::manifest::models_dir();
    let files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.file_name().into_string().ok())
        .collect();
    detect::manifest::builtin_manifest()
        .models
        .into_iter()
        .filter(|s| {
            library::source(&s.id).is_some()
                && files.iter().any(|file| {
                    file != &s.file
                        && file
                            .strip_prefix(&format!("{}-", s.id))
                            .and_then(|v| v.strip_suffix(".onnx"))
                            .is_some_and(|v| {
                                v.len() == 9 && v.bytes().all(|c| c.is_ascii_hexdigit())
                            })
                })
        })
        .map(|s| s.id)
        .collect()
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

pub fn store(app: &mut CometaApp, ui: &mut Ui) {
    let cat = app.library.catalog.clone();
    let enabled = app.demo.is_some() || !app.update_blocked();
    let installed = cat
        .models
        .iter()
        .filter(|m| m.is_available() && library::source(&m.spec.id).is_some())
        .count();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "{installed} / {}   {}",
                library::SOURCES.len(),
                t("Instalados")
            ))
            .font(head(FONT_TITLE))
            .color(TXT),
        );
        ui.colored_label(
            MUT,
            t("Descargas verificadas · Las pruebas se ejecutan en este equipo."),
        );
        if ui
            .add_enabled(
                enabled && app.library.job.is_none(),
                egui::Button::new(t("Verificar archivos")),
            )
            .clicked()
        {
            app.library.start(|| Ok(None));
        }
    });
    if !enabled {
        ui.colored_label(AMB, t("Desconecta el dron antes de cambiar archivos."));
    }
    for &(id, url) in library::SOURCES {
        let Some(model) = cat.by_id(id) else { continue };
        let spec = &model.spec;
        let (title, detail, bytes) = examples(id);

        let size = spec.size_bytes.unwrap_or(1);
        let busy = app.library.job.is_some() || app.library.measuring.is_some();
        let texture = app
            .library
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
        ui.add_space(SPACE_2);
        egui::Frame::new()
            .fill(G3)
            .corner_radius(RADIUS)
            .inner_margin(12.)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    if ui.available_width() > 460. {
                        let width = if id == "leaf-photo" { 100. } else { 170. };
                        let photo = egui::Image::new(&texture)
                            .fit_to_exact_size(Vec2::new(width, 96.))
                            .corner_radius(5.);
                        ui.add(photo);
                        ui.add_space(SPACE_2);
                    }
                    ui.vertical(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 5.;
                        ui.spacing_mut().interact_size.y = 20.;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t(title)).font(head(FONT_TITLE)).color(TXT));
                            ui.colored_label(
                                if model.is_available() { GRN } else { MUT },
                                t(&status(model)),
                            );
                        });
                        ui.label(
                            RichText::new(t(detail))
                                .font(proportional(FONT_BODY))
                                .color(MUT),
                        );
                        let rev = url.split("/resolve/").nth(1).unwrap_or_default();
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to(&spec.display_name, library::page(id).unwrap_or(url));
                            let license = t(spec.license.as_deref().unwrap_or("—"));
                            let info = format!(
                                "{:.1} MB  ·  {}  ·  {}",
                                size as f64 / 1e6,
                                license,
                                &rev[..9]
                            );
                            ui.label(RichText::new(info).font(mono(FONT_LABEL)).color(MUT));
                        });
                        ui.add_space(3.);
                        if app.library.installing.as_deref() == Some(id) {
                            let n = app
                                .library
                                .progress
                                .load(std::sync::atomic::Ordering::Relaxed);
                            ui.add(
                                egui::ProgressBar::new(n as f32 / size as f32).show_percentage(),
                            );
                        } else if app.library.measuring.as_ref().is_some_and(|v| v.0 == id) {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(t("Midiendo rendimiento…"));
                            });
                        } else {
                            ui.add_enabled_ui(enabled && !busy, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    store_actions(app, ui, id, model, bytes)
                                });
                            });
                        }
                        result(ui, &mut app.library, model);
                    });
                });
            });
    }
}

fn store_actions(
    app: &mut CometaApp,
    ui: &mut Ui,
    id: &'static str,
    model: &Discovered,
    bytes: &'static [u8],
) {
    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
    if !model.is_available() {
        let label = if app.library.previous.iter().any(|old| old == id) {
            "Actualizar modelo"
        } else {
            "Descargar"
        };
        if ui.button(t(label)).clicked() {
            let progress = Arc::new(std::sync::atomic::AtomicU64::default());
            app.library.progress = progress.clone();
            app.library.installing = Some(id.into());
            app.library.start(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                runtime
                    .block_on(library::download(id, &progress))
                    .map(|_| None)
            });
        }
        return;
    }
    if model.spec.task == detect::Task::Detect && ui.button(t("Usar en directo")).clicked() {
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
    let still = ui.button(t("Analizar foto")).clicked();
    let current = ui
        .add_enabled(app.video_live, egui::Button::new(t("Fotograma")))
        .clicked();
    let test = ui.button(t("Probar")).clicked();
    if !(still || current || test) {
        return;
    }
    let file = if still {
        rfd::FileDialog::new()
            .add_filter("JPG / PNG", &["png", "jpg", "jpeg"])
            .pick_file()
    } else {
        None
    };
    if still && file.is_none() {
        return;
    }
    let m = model.clone();
    let frame = app.last_rgb.clone();
    let job = std::thread::spawn(move || {
        let frame = if let Some(path) = file {
            Arc::new(open_image(&path)?)
        } else if current {
            frame.ok_or("Sin señal")?
        } else {
            let img = image::load_from_memory(bytes)
                .map_err(|e| e.to_string())?
                .into_rgb8();
            Arc::new(cometa_core::video::RgbFrame {
                width: img.width(),
                height: img.height(),
                rgb: img.into_raw(),
            })
        };
        trial(&m, &frame)
    });
    app.library.measuring = Some((id.into(), job));
}

fn trial(model: &Discovered, frame: &cometa_core::video::RgbFrame) -> Result<Trial, String> {
    let mut measurement = library::measure(model, frame)?;
    // COCO contains 80 labels. Use the same filter as the live view.
    if model.spec.output_format == "yolo-coco80" {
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
                .corner_radius(4.),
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
        ui.label(format!("{}  {}", m.boxes.len(), t("detecciones")));
        if let Some(min) = m.greenness.iter().flatten().min_by(|a, b| a.total_cmp(b)) {
            let note = t("El verdor varía con la luz y la especie.");
            ui.colored_label(MUT, format!("ExG min {min:.1}   ·   {note}"));
        }
    }
}
