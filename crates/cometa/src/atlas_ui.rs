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
    atlas::{self, Layer, Point, Sheet},
    cred,
};
use egui::{Align2, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::{
    path::{Path, PathBuf},
    thread::JoinHandle,
};
type SheetJob = JoinHandle<Result<(Sheet, image::RgbImage), String>>;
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
            page: if crate::preview_panel("map") {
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
    loading: Option<SheetJob>,
    error: String,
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
        Self {
            cache,
            offline: Offline::new(&root),
            root,
            span: 2_350_000.,
            center: offline::spain().center(),
            frame_area: Some(offline::spain()),
            ..Default::default()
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
                .min_by(|a, b| a.span.total_cmp(&b.span))
                .cloned()
            {
                self.load(s, false);
            }
        }
    }
    fn load(&mut self, sheet: Sheet, online: bool) {
        self.error.clear();
        self.layer = sheet.layer;
        let root = self.root.clone();
        self.loading = Some(std::thread::spawn(move || {
            let rgb = if online {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?
                    .block_on(sheet.fetch(&root))?
            } else {
                sheet.cached(&root)?
            };
            Ok((sheet, rgb))
        }));
    }
    fn poll(&mut self, ui: &Ui) {
        if self.loading.as_ref().is_some_and(|t| t.is_finished()) {
            match self
                .loading
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Error de mapa".into()))
            {
                Ok((s, img)) => {
                    let n = atlas::PX as usize;
                    self.sheet = Some((
                        s,
                        ui.ctx().load_texture(
                            "cached-map",
                            egui::ColorImage::from_rgb([n, n], &img),
                            egui::TextureOptions::LINEAR,
                        ),
                    ));
                    self.cache = atlas::list(&self.root);
                }
                Err(e) => self.error = e,
            }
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
        let height = (ui.available_width() * 0.32).clamp(195., 365.);
        self.draw(ui, m, height, true);
        let area = Area::from_view(
            self.center,
            self.span,
            self.span * height as f64 / ui.available_width() as f64,
        );
        if let Some(target) = self.offline.controls(ui, &self.root, area) {
            self.go(target);
        }
        if let Some([a, b]) = self.location {
            ui.label(RichText::new(format!("WGS84    {a:.7}    {b:.7}")).font(mono(FONT_CAPTION)));
        }
        ui.collapsing(t("Ortofotos, capas y coordenadas"),|ui|{
        let mut selected=None;
        ui.horizontal_wrapped(|ui|{
            egui::ComboBox::from_id_salt("saved-maps")
                .width(239.)
                .selected_text(format!(
                    "{}   ·   {}",
                    t("Mapas guardados"),
                    self.cache.len()
                ))
                .show_ui(ui, |ui| {
                    for sheet in &self.cache {
                        if ui
                            .button(format!("{}  /  {}", t(sheet.layer.label()), sheet.name()))
                            .clicked()
                        {
                            selected = Some(sheet.clone());
                        }
                    }
                });
            if self.loading.is_some() {
                ui.spinner();
            }
        });
        if let Some(sheet) = selected {
            self.frame_track = false;
            self.center = sheet.center;
            self.span = sheet.span;
            self.load(sheet, false);
        }
        egui::Frame::new()
            .fill(G3)
            .corner_radius(RADIUS)
            .inner_margin(12.)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t("Descargar zona")).font(head(FONT_SUB)));
                    for layer in Layer::ALL {
                        ui.selectable_value(&mut self.layer, layer, t(layer.label()));
                    }
                });
                ui.horizontal_wrapped(|ui| self.download_controls(ui));
                ui.label(RichText::new(self.layer.credit()).font(medium(FONT_SMALL)).color(TXT));
                let note=t("Al descargar, el proveedor recibe el área centrada en el mapa. El resto funciona sin conexión.");
                ui.colored_label(MUT,note);
            });
        });
        if !self.error.is_empty() {
            ui.colored_label(AMB, crate::i18n::text(&self.error));
        }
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
        let sheet = Sheet::new(self.layer, location);
        let available = sheet.layer.covers(location);
        let width = sheet.span * self.center_lat_cos() / 1000.;
        let label = format!("{}  ·  {:.1} km", t("Descargar"), width);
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
            width: r.width().round().clamp(1., 2500.) as u32,
            height: r.height().round() as u32,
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
}
