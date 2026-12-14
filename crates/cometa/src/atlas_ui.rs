//! Mission archive and manually downloaded, pan/zoomable WMS sheets.
use crate::offline::{self, Offline};
use crate::{
    app::{open_path, CometaApp},
    i18n::t,
    mission::{self, Mission},
    report,
    theme::*,
    widgets,
};
use cometa_core::atlas::{
    cartography::View,
    packs::{Area, WORLD},
};
use cometa_core::{
    atlas::{self, Layer, Point, Sheet, SheetFormat},
    cred,
    transfer::Transfer,
};
use egui::{Align2, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
    time::{SystemTime, UNIX_EPOCH},
};
type SheetJob = (
    u64,
    Arc<Transfer>,
    JoinHandle<Result<(Sheet, image::RgbImage), String>>,
);
type Thumb = Option<(PathBuf, egui::ColorImage)>;
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    History,
    Map,
    Charts,
}
#[derive(Default)]
pub struct Center {
    page: Page,
    pub refresh: bool,
    pub report: Option<PathBuf>,
    history: Vec<Mission>,
    chosen: Option<Mission>,
    loading: Option<JoinHandle<Vec<Mission>>>,
    selecting: Option<JoinHandle<(Mission, Vec<Thumb>)>>,
    photos: Vec<(PathBuf, TextureHandle)>,
    message: String,
    map: Map,
    following: bool,
    imported: Option<Mission>,
}
impl Center {
    pub fn new() -> Self {
        Self {
            refresh: true,
            page: if crate::preview_panel("map") || crate::preview_panel("wms") {
                Page::Map
            } else {
                Page::History
            },
            map: Map::new(),
            ..Default::default()
        }
    }
    pub fn select_csv(&mut self, path: &Path) {
        self.page = Page::Charts;
        self.refresh = true;
        if let Some(m) = Mission::csv(path) {
            self.imported = Some(m.clone());
            self.choose(m);
        }
    }
    fn choose(&mut self, mut m: Mission) {
        self.following = false;
        self.chosen = None;
        self.photos.clear();
        self.selecting = Some(std::thread::spawn(move || {
            m.attach(&cred::flights_dir());
            let thumbs = m
                .photos
                .iter()
                .take(24)
                .map(|p| {
                    let frame = crate::models::open_image(&p.path).ok()?;
                    let rgb = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb)?;
                    let thumb = image::DynamicImage::ImageRgb8(rgb)
                        .resize_to_fill(260, 146, image::imageops::FilterType::Triangle)
                        .into_rgb8();
                    Some((
                        p.path.clone(),
                        egui::ColorImage::from_rgb([260, 146], &thumb),
                    ))
                })
                .collect();
            (m, thumbs)
        }));
    }
    fn poll(&mut self, ui: &mut Ui) {
        if self.refresh && self.loading.is_none() {
            self.loading = Some(std::thread::spawn(
                || mission::history(&cred::flights_dir()),
            ));
            self.refresh = false;
        }
        if self.loading.as_ref().is_some_and(|j| j.is_finished()) {
            self.history = self.loading.take().unwrap().join().unwrap_or_default();
            if let Some(active) = &self.chosen {
                if let Some(latest) = self
                    .history
                    .iter()
                    .find(|m| m.id == active.id && m.last() != active.last())
                {
                    self.choose(latest.clone());
                }
            }
            if let Some(m) = self
                .imported
                .as_ref()
                .filter(|m| !self.history.iter().any(|e| m.id == e.id))
            {
                self.history.insert(0, m.clone());
            }
            if self.page != Page::Map
                && !self.following
                && self.chosen.is_none()
                && self.selecting.is_none()
            {
                if let Some(m) = self.history.first() {
                    self.choose(m.clone());
                }
            }
        }
        if self.selecting.as_ref().is_some_and(|j| j.is_finished()) {
            if let Ok((m, thumbs)) = self.selecting.take().unwrap().join() {
                self.map.fit(&m);
                self.photos = thumbs
                    .into_iter()
                    .flatten()
                    .map(|(path, img)| {
                        (
                            path,
                            ui.ctx().load_texture(
                                "mission-photo",
                                img,
                                egui::TextureOptions::LINEAR,
                            ),
                        )
                    })
                    .collect();
                self.chosen = Some(m);
            }
        }
    }
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) -> bool {
    let marks = crate::minimap::marks(app);
    let center = &mut app.missions;
    center.map.marks = marks;
    if let Some(page) = widgets::segmented_sized(
        ui,
        &[
            ("Historial".into(), Page::History),
            ("Mapa".into(), Page::Map),
            ("Gráficas".into(), Page::Charts),
        ],
        center.page,
        ((ui.available_width() - 20.) / 3.).min(170.),
        CONTROL_H_SM,
    ) {
        center.page = page;
    }
    if center.page == Page::Charts {
        return false;
    }
    center.poll(ui);
    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
    if center.page == Page::Map {
        let selected = if center.following {
            app.journal.live.as_ref()
        } else {
            center.chosen.as_ref()
        };
        center.map.show(ui, selected);
        return true;
    }
    let mut choice = None;
    if app.journal.live.is_none() {
        center.following = false;
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(live) = &app.journal.live {
            if ui
                .selectable_label(center.following, RichText::new(t("En directo")).color(GRN))
                .clicked()
            {
                center.following = true;
                center.map.fit(live);
            }
        }
        if center.loading.is_some() || center.selecting.is_some() {
            ui.spinner();
        }
        let label = center.chosen.as_ref().map_or_else(
            || t("Elegir misión").to_owned(),
            |m| format!("{}   ·   {}", mission::display(m.first()), m.source),
        );
        egui::ComboBox::from_id_salt("saved-missions")
            .width(275.)
            .selected_text(label)
            .show_ui(ui, |ui| {
                for m in &center.history {
                    let selected =
                        !center.following && center.chosen.as_ref().is_some_and(|c| c.id == m.id);
                    if ui
                        .selectable_label(
                            selected,
                            format!(
                                "{}     {}   /   {}",
                                mission::display(m.first()),
                                m.source,
                                m.duration()
                            ),
                        )
                        .clicked()
                    {
                        choice = Some(m.clone());
                    }
                }
            });
        if ui.button(t("Actualizar")).clicked() {
            center.refresh = true;
            if !center.following {
                choice = center.chosen.clone();
            }
        }
        if ui.button(t("Abrir CSV…")).clicked() {
            center.page = Page::Charts;
        }
        // The report folder is named after its mission: hide it for any other one.
        let report = center.report.as_ref().filter(|p| {
            center
                .chosen
                .as_ref()
                .is_none_or(|m| p.file_name() == Some(m.id.as_ref()))
        });
        if let Some(path) = report {
            if ui.button(t("Abrir informe")).clicked() {
                open_path(&path.join("report.pdf"));
            }
            if ui.button("GeoJSON").clicked() {
                open_path(path);
            }
        }
    });
    if center.page == Page::Charts {
        app.pick_replay();
        return true;
    }
    if let Some(m) = choice {
        center.choose(m);
    }
    let mut export = None;
    let selected = if center.following {
        app.journal.live.as_ref()
    } else {
        center.chosen.as_ref()
    };

    if let Some(m) = selected {
        let number =
            |n: Option<f64>, unit: &str| n.map_or("—".into(), |v| format!("{v:.1} {unit}"));
        let metrics = [
            ("Duración", m.duration()),
            ("Recorrido", number(m.distance(), "m")),
            ("Altura máxima", number(m.max_alt(), "m")),
            ("Batería mínima", number(m.min_battery(), "%")),
            ("Avistamientos", m.sightings().to_string()),
        ];
        egui::Frame::new()
            .fill(G3)
            .corner_radius(RADIUS)
            .inner_margin(14.)
            .show(ui, |ui| {
                let cols = if ui.available_width() > 660. { 5 } else { 3 };
                let w = (ui.available_width() - ui.spacing().item_spacing.x * (cols - 1) as f32)
                    / cols as f32;
                ui.horizontal_wrapped(|ui| {
                    for (idx, (key, value)) in metrics.iter().enumerate() {
                        ui.allocate_ui_with_layout(
                            Vec2::new(w, 48.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(w);
                                ui.spacing_mut().item_spacing.y = 4.;
                                ui.label(RichText::new(t(key)).font(medium(FONT_SMALL)).color(MUT));
                                ui.label(
                                    RichText::new(value)
                                        .font(mono_bold(18.))
                                        .color(if idx == 1 { GRN } else { TXT }),
                                );
                            },
                        );
                    }
                });
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Ver en el mapa")).clicked() {
                center.page = Page::Map;
                center.map.fit(m);
            }
            if ui
                .add_enabled(
                    !center.following,
                    egui::Button::new(t("Exportar PDF y GeoJSON")),
                )
                .clicked()
            {
                export = Some(m.clone());
            }
            for (i, path) in m.videos.iter().enumerate() {
                if ui.button(format!("MP4 · {:02}", i + 1)).clicked() {
                    open_path(path);
                }
            }
            if m.points().next().is_none() {
                ui.colored_label(AMB, t("Sin posición GPS"));
            }
        });
        center.map.poll(ui);
        if m.points().next().is_some() {
            center.map.draw(ui, Some(m), 200., false);
        }
        if !center.following {
            ui.horizontal_wrapped(|ui| {
                for (path, tex) in &center.photos {
                    if ui
                        .add(egui::Button::image(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(149., 84.))
                                .corner_radius(5.),
                        ))
                        .clicked()
                    {
                        open_path(path);
                    }
                }
            });
            if !m.photos.is_empty() {
                egui::CollapsingHeader::new(format!("{}  ·  {}", t("Fotografías"), m.photos.len()))
                    .show(ui, |ui| {
                        for f in &m.photos {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(mission::display(f.time)).clicked() {
                                    open_path(&f.path);
                                }
                                ui.label(&f.model);
                                if let Some([a, b]) = f.gps {
                                    if ui.button(format!("{a:.5}  {b:.5}")).clicked() {
                                        center.map.center = atlas::project([a, b]);
                                        center.map.frame_track = false;
                                        center.map.span = 480.;
                                        center.page = Page::Map;
                                    }
                                }
                            });
                        }
                    });
            }
        }
    } else if center.loading.is_none() && center.selecting.is_none() {
        widgets::section(ui, "Historial de misiones", |ui| {
            ui.label(t(
                "Abre un CSV o conecta una fuente de vídeo para registrar tu primera sesión.",
            ));
            if ui.button(t("Preparar mapas sin conexión")).clicked() {
                center.page = Page::Map;
            }
        });
    }
    if let Some(m) = export {
        app.journal.export(m);
    }
    if let Some(on) = widgets::switch(
        ui,
        "Registro local de misiones",
        "Guarda recorrido GPS, estadísticas e informes al cerrar cada sesión.",
        app.journal.enabled,
    ) {
        if let Err(e) = app.journal.set(on) {
            center.message = e.to_string();
        }
    }
    if !center.message.is_empty() {
        ui.colored_label(AMB, &center.message);
    }
    true
}

#[derive(Default)]
struct Map {
    center: Point,
    frame_track: bool,
    span: f64,
    sheet: Option<(Sheet, TextureHandle)>,
    cache: Vec<Sheet>,
    layer: Layer,
    px: u32,
    format: SheetFormat,
    visible_zone: bool,
    wms_open: bool,
    load_gen: u64,
    loading: Option<SheetJob>,
    error: String,
    export_note: String,
    confirm_delete: Option<String>,
    location: Option<Point>,
    lat: String,
    lon: String,
    root: PathBuf,
    offline: Offline,
    frame_area: Option<Area>,
    /// Drone, pilot and take-off point (latitude, longitude).
    marks: Vec<(Point, String, egui::Color32)>,
}
impl Map {
    fn new() -> Self {
        let root = cred::config_dir().join("maps");
        let cache = atlas::list(&root);
        let layer = Layer::default();
        Self {
            cache,
            offline: Offline::new(&root),
            root,
            span: 2_350_000.,
            center: offline::spain().center(),
            frame_area: Some(offline::spain()),
            layer,
            px: layer.default_px(),
            format: layer.default_format(),
            ..Default::default()
        }
    }
    fn select_layer(&mut self, layer: Layer) {
        if self.layer != layer {
            self.layer = layer;
            self.px = layer.default_px();
            self.format = layer.default_format();
        }
    }
    fn go(&mut self, area: Area) {
        self.frame_track = false;
        self.sheet = None;
        self.location = None;
        self.center = area.center();
        self.frame_area = Some(area);
    }
    fn fit(&mut self, m: &Mission) {
        self.frame_area = None;
        self.frame_track = true;
        if let Some((lo, hi)) = report::bounds(m) {
            self.center = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
            self.location = None;
            if let Some(s) = self
                .cache
                .iter()
                .filter(|s| s.inside(lo) && s.inside(hi))
                .min_by(|a, b| a.resolution_m_per_px().total_cmp(&b.resolution_m_per_px()))
                .cloned()
            {
                self.load(s, false);
            }
        }
    }
    fn load(&mut self, sheet: Sheet, online: bool) {
        self.error.clear();
        self.export_note.clear();
        self.layer = sheet.layer;
        self.px = if sheet.width >= atlas::PX {
            sheet.width
        } else {
            sheet.layer.default_px()
        };
        self.format = sheet.effective_format();
        self.load_gen += 1;
        let gen = self.load_gen;
        if let Some((_, active_tx, _)) = self.loading.take() {
            active_tx.cancel();
        }
        let root = self.root.clone();
        let tx = Arc::new(Transfer::default());
        let job_tx = tx.clone();
        let handle = std::thread::spawn(move || {
            let rgb = if online {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?
                    .block_on(sheet.fetch_with(&root, Some(&job_tx)))?
            } else {
                sheet.cached(&root)?
            };
            Ok((sheet, rgb))
        });
        self.loading = Some((gen, tx, handle));
    }
    fn poll(&mut self, ui: &Ui) {
        if self
            .loading
            .as_ref()
            .is_some_and(|(_, _, t)| t.is_finished())
        {
            let (gen, _, handle) = self.loading.take().unwrap();
            if gen != self.load_gen {
                return;
            }
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error de mapa".into()))
            {
                Ok((s, img)) => {
                    let max_side = ui.ctx().input(|i| i.max_texture_side).max(1024) as u32;
                    let (w, h, raw) = fit_rgb_for_texture(img, max_side);
                    let options = egui::TextureOptions::LINEAR
                        .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                    self.sheet = Some((
                        s,
                        ui.ctx().load_texture(
                            "cached-map",
                            egui::ColorImage::from_rgb([w, h], &raw),
                            options,
                        ),
                    ));
                    self.cache = atlas::list(&self.root);
                }
                Err(e) => self.error = e,
            }
        }
        if self.loading.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }
    }
    fn show(&mut self, ui: &mut Ui, m: Option<&Mission>) {
        self.poll(ui);
        ui.horizontal_wrapped(|ui| {
            if let Some(area) = self.offline.toolbar(ui) {
                self.go(area);
            }
            for (name, factor) in [("−", 1.65), ("+", 1. / 1.65)] {
                if ui.button(name).clicked() {
                    self.frame_track = false;
                    self.frame_area = None;
                    self.span *= factor;
                }
            }
            if let Some(m) = m.filter(|m| report::bounds(m).is_some()) {
                if ui.button(t("Encuadrar ruta")).clicked() {
                    self.fit(m);
                }
            }
            if self.sheet.is_some() && ui.button(t("Mapa")).clicked() {
                self.sheet = None;
            }
            if !self.marks.is_empty() && ui.button(t("Ir al dron")).clicked() {
                let pts: Vec<Point> = self.marks.iter().map(|m| atlas::project(m.0)).collect();
                let lo = pts
                    .iter()
                    .fold([f64::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
                let hi = pts
                    .iter()
                    .fold([f64::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
                let side = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 1.6).max(800.);
                self.go(Area::from_view(
                    [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.],
                    side,
                    side,
                ));
            }
        });
        let height =
            responsive_map_height(ui.available_width(), ui.available_height(), self.wms_open);
        self.draw(ui, m, height, true);
        let area = Area::from_view(
            self.center,
            self.span,
            self.span * height as f64 / ui.available_width().max(1.) as f64,
        );
        if let Some(target) = self.offline.controls(ui, &self.root, area) {
            self.go(target);
        }
        if let Some([a, b]) = self.location {
            ui.label(RichText::new(format!("WGS84    {a:.7}    {b:.7}")).font(mono(FONT_CAPTION)));
        }
        let header = egui::CollapsingHeader::new(t("Ortofotos, capas y coordenadas"))
            .default_open(crate::preview_panel("wms"))
            .show(ui, |ui| {
                self.wms_section(ui);
            });
        self.wms_open = header.openness > 0.0;
        if !self.error.is_empty() {
            ui.colored_label(AMB, crate::i18n::text(&self.error));
        }
    }
    fn wms_section(&mut self, ui: &mut Ui) {
        if let Some((_, tx, _)) = &self.loading {
            let tx = tx.clone();
            offline::progress(ui, &tx);
        }
        egui::Frame::new()
            .fill(G3)
            .corner_radius(RADIUS)
            .inner_margin(12.)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t("Descargar zona")).font(head(FONT_SUB)));
                    for layer in Layer::ALL {
                        if ui
                            .selectable_label(self.layer == layer, t(layer.label()))
                            .clicked()
                        {
                            self.select_layer(layer);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t("Resolución")).color(MUT));
                    for &(px, label) in [
                        (atlas::PX, "1K (1280)"),
                        (atlas::PX_2K, "2K (2048)"),
                        (atlas::PX_4K, "4K (4096)"),
                        (atlas::PX_8K, "8K cosido (8192)"),
                    ]
                    .iter()
                    {
                        ui.selectable_value(&mut self.px, px, t(label));
                    }
                    ui.separator();
                    ui.label(RichText::new(t("Formato")).color(MUT));
                    for fmt in [SheetFormat::Jpeg, SheetFormat::Png] {
                        ui.selectable_value(&mut self.format, fmt, fmt.label());
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t("Cobertura")).color(MUT));
                    ui.selectable_value(&mut self.visible_zone, false, t("Área estándar"));
                    ui.selectable_value(&mut self.visible_zone, true, t("Zona visible"));
                });
                ui.horizontal_wrapped(|ui| self.download_controls(ui));
                ui.label(
                    RichText::new(self.layer.credit())
                        .font(medium(FONT_SMALL))
                        .color(TXT),
                );
                let note = t("Al descargar, el proveedor recibe el área centrada en el mapa. El resto funciona sin conexión.");
                ui.colored_label(MUT, note);
            });
        self.saved_sheets_ui(ui);
    }
    fn saved_sheets_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 22.0;
            ui.label(
                RichText::new(format!("{} · {}", t("Mapas guardados"), self.cache.len()))
                    .font(medium(FONT_CAPTION))
                    .color(if self.cache.is_empty() { MUT } else { TXT }),
            );
            if !self.export_note.is_empty() {
                ui.colored_label(HUD_MINT, crate::i18n::text(&self.export_note));
                if ui.button(t("Abrir carpeta")).clicked() {
                    open_path(&atlas::default_exports_dir(&self.root));
                }
            }
        });
        if self.cache.is_empty() {
            return;
        }
        let mut open_sheet = None;
        let mut export_req: Option<(Sheet, SheetFormat)> = None;
        let mut delete_req: Option<Sheet> = None;
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        egui::ScrollArea::vertical()
            .id_salt("saved-wms-list")
            .max_height(210.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                for sheet in &self.cache {
                    let key = sheet.cache_key();
                    let w = sheet.width.max(atlas::PX);
                    let meta = sheet_summary(sheet, now_s);
                    egui::Frame::new()
                        .fill(G2)
                        .corner_radius(RADIUS_SM)
                        .inner_margin(8.)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {}×{}",
                                        t(sheet.layer.label()),
                                        w,
                                        w
                                    ))
                                    .font(medium(FONT_CAPTION))
                                    .color(TXT),
                                );
                                ui.label(RichText::new(meta).font(mono(FONT_LABEL)).color(MUT));
                            });
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(t("Abrir")).clicked() {
                                    open_sheet = Some(sheet.clone());
                                }
                                if ui.button(t("Exportar PNG")).clicked() {
                                    export_req = Some((sheet.clone(), SheetFormat::Png));
                                }
                                if ui.button(t("Exportar JPEG")).clicked() {
                                    export_req = Some((sheet.clone(), SheetFormat::Jpeg));
                                }
                                if self.confirm_delete.as_deref() == Some(&key) {
                                    if ui
                                        .button(RichText::new(t("Confirmar")).color(AMB))
                                        .clicked()
                                    {
                                        delete_req = Some(sheet.clone());
                                        self.confirm_delete = None;
                                    }
                                    if ui.button(t("Cancelar")).clicked() {
                                        self.confirm_delete = None;
                                    }
                                } else if ui.button(t("Eliminar")).clicked() {
                                    self.confirm_delete = Some(key.clone());
                                }
                            });
                        });
                }
            });
        if let Some(sheet) = open_sheet {
            self.confirm_delete = None;
            self.frame_track = false;
            self.center = sheet.center;
            self.span = sheet.span;
            self.load(sheet, false);
        }
        if let Some((sheet, fmt)) = export_req {
            self.export_sheet_to_disk(&sheet, fmt);
        }
        if let Some(sheet) = delete_req {
            self.remove_saved_sheet(&sheet);
        }
    }
    fn export_sheet_to_disk(&mut self, sheet: &Sheet, fmt: SheetFormat) {
        let dir = atlas::default_exports_dir(&self.root);
        let path = export_output_path(&dir, sheet, fmt);
        match atlas::export_sheet(&self.root, sheet, &path, fmt) {
            Ok(bytes) => {
                self.error.clear();
                self.export_note = format!(
                    "{} ({})",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                    format_bytes(bytes)
                );
            }
            Err(e) => {
                self.export_note.clear();
                self.error = e;
            }
        }
    }
    fn remove_saved_sheet(&mut self, sheet: &Sheet) {
        match atlas::delete_sheet(&self.root, sheet) {
            Ok(()) => {
                if self
                    .sheet
                    .as_ref()
                    .is_some_and(|(active, _)| active.cache_key() == sheet.cache_key())
                {
                    self.sheet = None;
                }
                self.cache = atlas::list(&self.root);
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }
    fn planned_sheet(&self) -> Sheet {
        planned_sheet(
            self.layer,
            self.center,
            self.span,
            self.visible_zone,
            self.px,
            self.format,
        )
    }
    fn download_controls(&mut self, ui: &mut Ui) {
        for (title, v) in [("Latitud", &mut self.lat), ("Longitud", &mut self.lon)] {
            ui.add(
                egui::TextEdit::singleline(v)
                    .desired_width(96.)
                    .hint_text(t(title)),
            );
        }
        if ui.button(t("Centrar")).clicked() {
            let number = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
            let pair = number(&self.lat).zip(number(&self.lon));
            if let Some((a, b)) =
                pair.filter(|(a, b)| (-85.0..=85.0).contains(a) && (-180.0..=180.0).contains(b))
            {
                self.frame_track = false;
                self.center = atlas::project([a, b]);
                self.error.clear();
            } else {
                self.error = t("Coordenadas no válidas").into();
            }
        }
        let location = atlas::unproject(self.center);
        let sheet = self.planned_sheet();
        let available = sheet.layer.covers(location);
        let km = sheet.span * self.center_lat_cos() / 1000.;
        let m_per_px = sheet.resolution_m_per_px();
        let label = format!(
            "{} · {}×{} · {:.1} km · {:.2} m/px · {}",
            t("Descargar"),
            sheet.width,
            sheet.width,
            km,
            m_per_px,
            sheet.effective_format().label(),
        );
        let enabled = available && self.loading.is_none();
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            self.frame_track = false;
            self.span = sheet.span;
            self.load(sheet, true);
        }
        if !available {
            ui.colored_label(AMB, t("Fuera de cobertura"));
        }
    }

    fn center_lat_cos(&self) -> f64 {
        atlas::unproject(self.center)[0].to_radians().cos()
    }
    fn draw(&mut self, ui: &mut Ui, m: Option<&Mission>, height: f32, interactive: bool) {
        let (r, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            if interactive {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        if interactive {
            if let Some(area) = self.frame_area.take() {
                self.center = area.center();
                self.span = area.fit(r.aspect_ratio() as f64);
            }
        }
        if self.frame_track || !interactive {
            if let Some((lo, hi)) = m.and_then(report::bounds) {
                self.center = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
                self.span = track_span(lo, hi, r.size());
            }
        }
        self.span = self.span.clamp(40., WORLD);
        if interactive {
            let delta = response.drag_delta() * (self.span as f32 / r.width());
            if delta != Vec2::ZERO {
                self.frame_track = false;
            }
            self.center[0] -= delta.x as f64;
            self.center[1] += delta.y as f64;
            if response.hovered() {
                let zoom = ui.input(|s| s.zoom_delta());
                if zoom != 1. {
                    self.frame_track = false;
                }
                self.span = (self.span / zoom as f64).clamp(40., WORLD);
            }
            if let Some(p) = response
                .interact_pointer_pos()
                .filter(|_| response.clicked() || response.double_clicked())
            {
                let delta = (p - r.center()) * (self.span as f32 / r.width());
                let point = [
                    self.center[0] + delta.x as f64,
                    self.center[1] - delta.y as f64,
                ];
                self.location = Some(atlas::unproject(point));
                if response.double_clicked() {
                    self.frame_track = false;
                    self.center = point;
                    self.span *= 0.5;
                }
            }
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 5., G0);
        self.center[0] = self.center[0].clamp(-20_037_508.34, 20_037_508.34);
        self.center[1] = self.center[1].clamp(-20_037_508.34, 20_037_508.34);
        let scale = r.width() as f64 / self.span;
        let screen = |[x, y]: Point| {
            r.center()
                + Vec2::new(
                    ((x - self.center[0]) * scale) as f32,
                    ((self.center[1] - y) * scale) as f32,
                )
        };
        let view = View {
            center: self.center,
            span: self.span,
            width: r.width().round().clamp(1., 4096.) as u32,
            height: r.height().round().max(1.) as u32,
        };
        self.offline
            .paint(ui, r, view, &screen, self.sheet.is_none());
        if let Some((sheet, tex)) = &self.sheet {
            let area = Rect::from_center_size(
                screen(sheet.center),
                Vec2::splat((sheet.span * scale) as f32),
            );
            painter.image(
                tex.id(),
                area,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                egui::Color32::WHITE,
            );
        }
        if interactive {
            let visible = Area::from_view(
                self.center,
                self.span,
                self.span * r.height() as f64 / r.width().max(1.) as f64,
            );
            if let Some(area) = self.offline.preview_area(visible) {
                let rect = area_screen_rect(area, &screen);
                draw_dashed_rect(&painter, rect, Stroke::new(1.5, HUD_MINT), 8., 5.);
            }
            if self.wms_open {
                let planned = self.planned_sheet();
                let bbox = Area::from_view(planned.center, planned.span, planned.span);
                let rect = area_screen_rect(bbox, &screen);
                let (visible_rect, dash, gap) = if rect.width() < 28. || rect.height() < 28. {
                    (
                        Rect::from_center_size(screen(planned.center), Vec2::splat(28.)),
                        6.,
                        4.,
                    )
                } else {
                    (rect, 10., 6.)
                };
                draw_dashed_rect(&painter, visible_rect, Stroke::new(1.75, AMB), dash, gap);
            }
        }
        if let Some(m) = m {
            for segment in m.segments() {
                let pts: Vec<_> = segment
                    .into_iter()
                    .map(|p| screen(atlas::project(p)))
                    .collect();
                if let Some(start) = pts.first() {
                    painter.add(egui::Shape::line(pts.clone(), Stroke::new(5., G0)));
                    painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.5, HUD_MINT)));
                    painter.circle(*start, 4., TXT, Stroke::new(2., G0));
                    painter.circle(*pts.last().unwrap(), 5., HUD_MINT, Stroke::new(2., G0));
                }
            }
            for photo in &m.photos {
                if let Some(loc) = photo.gps {
                    let p = screen(atlas::project(loc));
                    painter.circle(p, 6., AMB, Stroke::new(2., G0));
                    if interactive
                        && r.contains(p)
                        && ui
                            .interact(
                                Rect::from_center_size(p, Vec2::splat(22.)),
                                ui.scope_id().with(&photo.path),
                                Sense::click(),
                            )
                            .on_hover_text(&photo.model)
                            .clicked()
                    {
                        open_path(&photo.path);
                    }
                }
            }
        }
        for (at, label, color) in &self.marks {
            let p = screen(atlas::project(*at));
            if !r.contains(p) {
                continue;
            }
            painter.circle(p, 6.5, *color, Stroke::new(2., G0));
            let galley = painter.layout_no_wrap(crate::i18n::text(label), medium(FONT_SMALL), TXT);
            let tag = Rect::from_min_size(p + Vec2::new(11., -galley.size().y / 2.), galley.size())
                .expand(3.);
            painter.rect_filled(tag, 3., egui::Color32::from_black_alpha(200));
            painter.galley(tag.min + Vec2::splat(3.), galley, TXT);
        }
        if interactive {
            let c = r.center();
            for color in [G0, TXT] {
                painter.circle_stroke(
                    c,
                    6.,
                    Stroke::new(if color == G0 { 4. } else { 1.5 }, color),
                );
            }
            if let Some(loc) = self.location {
                painter.circle(screen(atlas::project(loc)), 5., TXT, Stroke::new(2., G0));
            }
        }
        let [lat, lon] = atlas::unproject(self.center);
        let width = self.span * self.center_lat_cos();
        let scale = if width >= 10000. {
            format!("{:.0} km", width * 0.001)
        } else {
            format!("{width:.0} m")
        };
        let caption = format!("N ↑   {lat:.5}   {lon:.5}    /   {scale}");
        for (pt, align, text) in [
            (
                r.left_top() + Vec2::new(8., 8.),
                Align2::LEFT_TOP,
                caption.as_str(),
            ),
            (
                r.left_bottom() + Vec2::new(8., -8.),
                Align2::LEFT_BOTTOM,
                self.sheet
                    .as_ref()
                    .map(|(s, _)| s.layer.credit())
                    .unwrap_or_else(|| self.offline.credit()),
            ),
        ] {
            let galley = painter.layout_no_wrap(text.into(), mono(FONT_LABEL), TXT);
            let area = align.anchor_size(pt, galley.size() + Vec2::new(16., 10.));
            painter.rect_filled(area, 4., egui::Color32::from_black_alpha(205));
            painter.galley(area.min + Vec2::new(8., 5.), galley, TXT);
        }
    }
}

fn responsive_map_height(avail_width: f32, avail_height: f32, wms_open: bool) -> f32 {
    let max_h = if wms_open {
        (avail_height * 0.34).clamp(195., 420.)
    } else {
        (avail_height * 0.56).clamp(220., 680.)
    };
    (avail_width * 0.34).clamp(195., max_h)
}

fn planned_sheet(
    layer: Layer,
    center: Point,
    visible_span: f64,
    visible_zone: bool,
    px: u32,
    format: SheetFormat,
) -> Sheet {
    let span = if visible_zone {
        visible_span
    } else {
        layer.span()
    }
    .clamp(layer.min_span(), layer.max_span());
    Sheet::from_center(layer, center, span, px, format)
}

fn fit_rgb_for_texture(img: image::RgbImage, max_side: u32) -> (usize, usize, Vec<u8>) {
    let (w, h) = img.dimensions();
    let max_side = max_side.max(64);
    if w <= max_side && h <= max_side {
        return (w as usize, h as usize, img.into_raw());
    }
    let scale = (max_side as f64 / w.max(h) as f64).min(1.);
    let nw = ((w as f64 * scale).round() as u32).clamp(1, max_side);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, max_side);
    let resized = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    (nw as usize, nh as usize, resized.into_raw())
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else if bytes >= 1_000 {
        format!("{:.0} KB", bytes as f64 / 1e3)
    } else {
        format!("{bytes} B")
    }
}

fn sheet_summary(sheet: &Sheet, now_s: i64) -> String {
    let [lat, lon] = atlas::unproject(sheet.center);
    let res = sheet.resolution_m_per_px();
    let mut parts = vec![
        format!("{lat:.3}, {lon:.3}"),
        sheet.effective_format().label().to_string(),
        format!("{res:.2} m/px"),
    ];
    if let Some(bytes) = sheet.bytes {
        parts.push(format_bytes(bytes));
    }
    if let Some(ts) = sheet.downloaded_at.filter(|ts| *ts > 0 && now_s >= *ts) {
        let mins = (now_s - ts) / 60;
        let age = if mins < 60 {
            format!("{} min", mins.max(1))
        } else if mins < 60 * 24 {
            format!("{} h", mins / 60)
        } else {
            format!("{} d", mins / (60 * 24))
        };
        parts.push(age);
    }
    parts.join(" · ")
}

fn export_output_path(dir: &Path, sheet: &Sheet, fmt: SheetFormat) -> PathBuf {
    let w = sheet.width.max(atlas::PX);
    dir.join(format!("{}_{w}px.{}", sheet.cache_key(), fmt.ext()))
}

fn area_screen_rect(area: Area, screen: &dyn Fn(Point) -> Pos2) -> Rect {
    let [w, s, e, n] = area.0;
    Rect::from_two_pos(screen([w, n]), screen([e, s]))
}

fn draw_dashed_rect(painter: &egui::Painter, rect: Rect, stroke: Stroke, dash: f32, gap: f32) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for edge in 0..4 {
        let a = corners[edge];
        let b = corners[(edge + 1) % 4];
        let vec = b - a;
        let len = vec.length();
        if len < 1. {
            continue;
        }
        let dir = vec / len;
        let mut pos = 0.;
        while pos < len {
            let end = (pos + dash).min(len);
            painter.line_segment([a + dir * pos, a + dir * end], stroke);
            pos += dash + gap;
        }
    }
}

fn track_span(lo: Point, hi: Point, viewport: Vec2) -> f64 {
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let usable_height = (viewport.y - 64.).max(40.) as f64;
    (dx * 1.25)
        .max(dy * viewport.x as f64 / usable_height)
        .max(170.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_and_full_map_leave_room_for_labels() {
        for size in [
            Vec2::new(1010., 200.),
            Vec2::new(715., 240.),
            Vec2::new(980., 400.),
        ] {
            let span = track_span([0., 0.], [810., 475.], size);
            let scale = size.x as f64 / span;
            assert!(475. * scale <= size.y as f64 - 63.);
            assert!(810. * scale <= size.x as f64 - 40.);
        }
    }
    #[test]
    fn planned_sheet_clamps_visible_zone_and_preserves_resolution() {
        let madrid = atlas::project([40.4168, -3.7038]);
        let s = planned_sheet(
            Layer::Satellite,
            madrid,
            500_000.,
            false,
            atlas::PX_8K,
            SheetFormat::Png,
        );
        assert_eq!(s.width, 8192);
        assert_eq!(s.effective_format(), SheetFormat::Png);
        assert_eq!(s.span, Layer::Satellite.span());

        let tiny = planned_sheet(
            Layer::Aerial,
            madrid,
            10.,
            true,
            atlas::PX_4K,
            SheetFormat::Jpeg,
        );
        assert_eq!(tiny.span, Layer::Aerial.min_span());
        let huge = planned_sheet(
            Layer::Aerial,
            madrid,
            900_000.,
            true,
            atlas::PX_4K,
            SheetFormat::Jpeg,
        );
        assert_eq!(huge.span, Layer::Aerial.max_span());
    }
    #[test]
    fn fit_rgb_for_texture_downscales_8k_above_gpu_limit() {
        let big = image::RgbImage::new(8192, 8192);
        let (w, h, raw) = fit_rgb_for_texture(big, 4096);
        assert_eq!((w, h), (4096, 4096));
        assert_eq!(raw.len(), 4096 * 4096 * 3);

        let exact = image::RgbImage::new(4096, 4096);
        let (w2, h2, raw2) = fit_rgb_for_texture(exact, 4096);
        assert_eq!((w2, h2), (4096, 4096));
        assert_eq!(raw2.len(), 4096 * 4096 * 3);
    }
    #[test]
    fn export_path_uses_width_and_format_extension() {
        let madrid = atlas::project([40.4168, -3.7038]);
        let s = Sheet::from_center(
            Layer::Aerial,
            madrid,
            4000.,
            atlas::PX_4K,
            SheetFormat::Jpeg,
        );
        let dir = Path::new("/tmp/exports");
        let p = export_output_path(dir, &s, SheetFormat::Png);
        assert!(p.ends_with(format!("{}_4096px.png", s.cache_key())));
    }
    #[test]
    fn responsive_map_height_adapts_768p_and_4k() {
        let low = responsive_map_height(980., 540., false);
        assert!((195.0..=303.0).contains(&low));
        let wms_1080 = responsive_map_height(1550., 960., true);
        assert!((wms_1080 - 326.4).abs() < 0.5);
        let uhd = responsive_map_height(3400., 1600., false);
        assert!((uhd - 680.).abs() < 0.01);
    }
}
