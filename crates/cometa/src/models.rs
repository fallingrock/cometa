//! La E/S de instalación y la verificación manual se ejecutan fuera del render.
use crate::{
    app::CometaApp,
    theme::*,
    widgets::{self, Kind},
};
use cometa_core::detect::{self, library, Catalog, DetectMode, Detector, Discovered, SafeDetector};
use egui::{RichText, Ui, Vec2};
use std::sync::Arc;

type Job = std::thread::JoinHandle<Result<(Catalog, Option<String>), String>>;
pub struct Library {
    pub catalog: Arc<Catalog>,
    job: Option<Job>,
}

impl Library {
    pub fn new() -> Self {
        Self {
            catalog: Arc::new(Catalog::load()),
            job: None,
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
        if !self.job.as_ref()?.is_finished() {
            return None;
        }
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

pub fn supports(d: &Discovered, mode: DetectMode) -> bool {
    d.is_available() && d.spec.classes.iter().any(|name| mode.shows(name))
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
