//! Mission archive and manually downloaded, pan/zoomable WMS sheets.
use crate::offline::{self, Offline};
use crate::{
    app::{open_path, CometaApp},
    i18n::t,
    mission::{self, Mission},
    player::Review,
    report,
    theme::*,
    widgets::{self, Kind},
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
const MIN_SPAN: f64 = 40.;

type SheetJob = (
    String,
    Arc<Transfer>,
    JoinHandle<Result<(Sheet, egui::ColorImage), String>>,
);
type Selection = (Mission, Vec<Thumb>, Arc<Review>, Vec<PathBuf>);
enum SelectionFailure {
    Csv { path: PathBuf, stale: bool },
    StaleRecording(String),
}
type Thumb = Option<(PathBuf, egui::ColorImage)>;

/// A CSV identifies its readings by content. The directory determines which
/// recordings and photos can be attached when opening its History entry.
pub(crate) fn same_history_entry(a: &Mission, b: &Mission) -> bool {
    a.id == b.id
        && a.csv_path.as_deref().and_then(Path::parent)
            == b.csv_path.as_deref().and_then(Path::parent)
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Page {
    #[default]
    History,
    Map,
    Player,
    Charts,
}

/// A point on the selected recording. Never add it to the live drone marks,
/// which also drive navigation and flight planning.
#[derive(Clone, Copy)]
pub(crate) struct ReplayCursor {
    projected: Point,
    elapsed: f64,
}

impl ReplayCursor {
    fn center_button(self, ui: &mut Ui) -> bool {
        let label = format!("{} · {}", t("Centrar"), mission::dt_text_ms(self.elapsed));
        widgets::pill_button(ui, &label, Kind::Normal, true).clicked()
    }
    pub(crate) fn paint(self, painter: &egui::Painter, rect: Rect, center: Point, span: f64) {
        let scale = rect.width() as f64 / span.max(1.);
        let p = rect.center()
            + Vec2::new(
                ((self.projected[0] - center[0]) * scale) as f32,
                ((center[1] - self.projected[1]) * scale) as f32,
            );
        if !rect.contains(p) {
            return;
        }
        painter.circle_stroke(p, 9., Stroke::new(5., G0));
        painter.circle_stroke(p, 9., Stroke::new(2., ACCENT));
        let clock = painter.layout_no_wrap(mission::dt_text(self.elapsed), mono(FONT_LABEL), G0);
        let size = clock.size() + Vec2::new(12., 8.);
        if rect.width() < size.x + 8. || rect.height() < size.y * 2. + 36. {
            return;
        }
        // Keep clear of the map credit and coordinate strips at either edge.
        let x = (p.x - size.x / 2.).clamp(rect.left() + 4., rect.right() - size.x - 4.);
        let y = if p.y - size.y - 16. < rect.top() + 35. {
            p.y + 16.
        } else {
            p.y - size.y - 16.
        };
        let label = Rect::from_min_size(Pos2::new(x, y), size);
        painter.rect_filled(label.expand(1.), 5., G0);
        painter.rect_filled(label, 4., ACCENT);
        painter.galley(label.min + Vec2::new(6., 4.), clock, G0);
    }
}

#[derive(Default)]
pub struct Center {
    pub page: Page,
    pub refresh: bool,
    pub report: Option<PathBuf>,
    pub history: Vec<Arc<Mission>>,
    pub(crate) library_view: crate::missions_ui::LibraryView,
    pub chosen: Option<Arc<Mission>>,
    pub(crate) review: Option<Arc<Review>>,
    loading: Option<JoinHandle<Vec<Mission>>>,
    selecting: Option<JoinHandle<Result<Selection, SelectionFailure>>>,
    reloading: Option<(Arc<Mission>, f64)>,
    pub photos: Vec<(PathBuf, TextureHandle)>,
    pub message: String,
    pub map: Map,
    pub following: bool,
    imported: Vec<Arc<Mission>>,
    pub import_error: bool,
    pub stale_csv: bool,
    pub(crate) stale_recording: Option<String>,
    cleared: bool,
    pub selection: u64,
    pub cursor_s: f64,
    pub charts: crate::missions_ui::charts::Charts,
}
impl Center {
    pub fn new() -> Self {
        Self {
            refresh: true,
            page: if crate::preview_panel("map") || crate::preview_panel("wms") {
                Page::Map
            } else if crate::preview_panel("player") {
                Page::Player
            } else {
                Page::History
            },
            map: Map::new(),
            ..Default::default()
        }
    }
    pub fn is_loading(&self) -> bool {
        self.refresh || self.loading.is_some() || self.selecting.is_some()
    }

    fn recording(&self) -> Option<&Mission> {
        self.chosen
            .as_deref()
            .filter(|m| !self.following && !m.samples.is_empty())
    }

    /// A simulation can be running in the background while an unrelated
    /// flight is being reviewed. Never label the simulator origin as its home.
    pub(crate) fn hide_demo_marks(&self, demo: bool) -> bool {
        demo && !self.following && self.chosen.is_some()
    }

    pub(crate) fn replay_cursor(&self) -> Option<ReplayCursor> {
        let mut sample = self.recording()?.reading_at(self.cursor_s)?;
        sample.sanitize();
        Some(ReplayCursor {
            projected: atlas::project(sample.gps?),
            elapsed: self.cursor_s,
        })
    }

    pub(crate) fn center_replay_cursor(&mut self) -> bool {
        let Some(cursor) = self.replay_cursor() else {
            return false;
        };
        self.map.center_on(cursor);
        true
    }

    /// The map is read-only with respect to the review clock. Only offer
    /// centering when the selected instant has an actual location.
    pub(crate) fn center_button(&mut self, ui: &mut Ui) {
        let Some(cursor) = self.replay_cursor() else {
            return;
        };
        if cursor.center_button(ui) {
            self.center_replay_cursor();
        }
    }

    /// Reopen the studio over the layer and viewport selected in Missions.
    pub(crate) fn open_studio(&self, studio: &mut crate::map_studio::MapStudio) {
        use crate::map_studio::{BaseStyle, StudioMode};
        studio.base_style = match self.map.sheet.as_ref().map(|(s, _)| s.layer) {
            Some(Layer::Satellite) => BaseStyle::Satellite,
            Some(Layer::Aerial) => BaseStyle::Aerial,
            Some(Layer::Topo) => BaseStyle::Topo,
            None if self.map.bundled_aerial => BaseStyle::Aerial,
            _ => BaseStyle::Vector,
        };
        studio.show_mosaic = true;
        studio.open_with(StudioMode::Explore);
    }

    pub fn clear_selection(&mut self) {
        self.following = false;
        self.chosen = None;
        self.review = None;
        self.photos.clear();
        self.selecting = None;
        self.reloading = None;
        self.import_error = false;
        self.stale_csv = false;
        self.stale_recording = None;
        self.cleared = true;
        self.selection = self.selection.wrapping_add(1);
        self.cursor_s = 0.;
        self.charts = Default::default();
    }
    /// Manual refresh must reconsider media ownership even when journal
    /// timestamps have not changed. Automatic report completion only needs
    /// to refresh the list and keeps its newly published links.
    pub(crate) fn refresh_history(&mut self) {
        self.refresh = true;
        self.report = None;
        if self.following {
            return;
        }
        let previous = self
            .chosen
            .take()
            .map(|m| (m, self.cursor_s))
            .or_else(|| self.reloading.take());
        if let Some(previous) = previous {
            self.clear_selection();
            self.reloading = Some(previous);
        }
    }

    pub fn select_csv(&mut self, path: &Path) {
        self.page = Page::Charts;
        self.read_csv(path.to_owned(), None);
        if crate::preview_panel("samples") {
            self.charts.table = true;
            self.charts.reveal = true;
        }
    }
    pub fn choose(&mut self, m: Arc<Mission>) {
        if let Some(path) = &m.csv_path {
            // A history row identifies the imported contents, not whatever
            // happens to occupy its old path when the row is selected again.
            self.read_csv(path.clone(), Some(m.id.clone()));
        } else {
            self.select(move || Ok((Arc::unwrap_or_clone(m), Vec::new())));
        }
    }
    fn read_csv(&mut self, path: PathBuf, expected: Option<String>) {
        let previous = if expected.is_none() {
            self.history.clone()
        } else {
            Vec::new()
        };
        self.select(move || {
            let m = Mission::csv(&path)
                .filter(|m| expected.as_ref().is_none_or(|id| id == &m.id))
                .ok_or(SelectionFailure::Csv {
                    path,
                    stale: expected.is_some(),
                })?;
            // Only a new import can rediscover a moved file. Check matching
            // paths off the UI thread and keep inaccessible or live copies.
            let moved = previous
                .iter()
                .filter(|other| other.id == m.id && !same_history_entry(other, &m))
                .filter_map(|other| other.csv_path.as_ref())
                .filter(|old| matches!(old.try_exists(), Ok(false)))
                .cloned()
                .collect();
            Ok((m, moved))
        });
    }
    fn select(
        &mut self,
        read: impl FnOnce() -> Result<(Mission, Vec<PathBuf>), SelectionFailure> + Send + 'static,
    ) {
        self.clear_selection();
        self.selecting = Some(std::thread::spawn(move || {
            let (mut m, moved) = read()?;
            m.attach(&cred::flights_dir());
            if m.standalone.is_some() && m.videos.is_empty() {
                return Err(SelectionFailure::StaleRecording(m.id));
            }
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
            // Analyze the immutable snapshot once on this worker. A discarded
            // selection cannot publish its review to a different mission.
            let review = Arc::new(Review::new(&m));
            Ok((m, thumbs, review, moved))
        }));
    }
    pub(crate) fn poll_selection(&mut self, ctx: &egui::Context) {
        if self.selecting.is_some() {
            self.poll(ctx);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.map.preview_limit = preview_limit(ctx);
        if self.refresh && self.loading.is_none() {
            self.stale_recording = None;
            self.loading = Some(std::thread::spawn(
                || mission::history(&cred::flights_dir()),
            ));
            self.refresh = false;
        }
        if self.loading.as_ref().is_some_and(|j| j.is_finished()) {
            self.history = self
                .loading
                .take()
                .unwrap()
                .join()
                .unwrap_or_default()
                .into_iter()
                .map(Arc::new)
                .collect();
            // A scan started before the failed selection can still return
            // the obsolete row. Only a fresh scan may offer it again.
            if let Some(id) = &self.stale_recording {
                self.history.retain(|m| &m.id != id);
            }
            for entry in self.imported.iter().rev() {
                self.history
                    .retain(|other| !same_history_entry(other, entry));
                self.history.insert(0, entry.clone());
            }
            // A scan already in flight at the click may still return the old
            // catalogue. Wait for the requested scan. A newer selection or
            // transition to live has already cleared the reload request.
            if !self.refresh && self.selecting.is_none() {
                if let Some((old, cursor)) = self.reloading.take() {
                    if let Some(latest) = self.history.iter().find(|m| same_history_entry(m, &old))
                    {
                        // A replaced standalone must still pass the original
                        // stamp check before it can inherit a playback cursor.
                        self.choose(if old.standalone.is_some() {
                            old.clone()
                        } else {
                            latest.clone()
                        });
                        self.reloading = Some((old, cursor));
                    } else if old.csv_path.is_some() {
                        self.import_error = true;
                        self.stale_csv = true;
                    }
                }
            }
            if let Some(active) = &self.chosen {
                if let Some(latest) = self.history.iter().find(|m| {
                    same_history_entry(m, active)
                        && m.standalone.is_none()
                        && m.last() != active.last()
                }) {
                    self.choose(latest.clone());
                }
            }
            if self.page != Page::Map
                && !self.cleared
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
            let result = self.selecting.take().unwrap().join();
            let reloading = self.reloading.take();
            if let Ok(Ok((m, thumbs, review, moved))) = result {
                if let Some((old, cursor)) = reloading {
                    // A newly attached clip can precede the journal. Keep the
                    // same instant even when the playback origin moves.
                    self.cursor_s =
                        (cursor + (old.first() - m.first())).clamp(0., m.playback_duration());
                }
                let m = Arc::new(m);
                if let Some(path) = m.csv_path.as_ref() {
                    let same = |other: &Arc<Mission>| {
                        same_history_entry(other, &m)
                            || other.csv_path.as_ref().is_some_and(|p| {
                                p == path || (other.id == m.id && moved.contains(p))
                            })
                    };
                    self.imported.retain(|other| !same(other));
                    let external = path.parent() != Some(cred::flights_dir().as_path());
                    if external {
                        self.imported.insert(0, m.clone());
                    }
                    let mut listed = false;
                    self.history.retain_mut(|other| {
                        if other.csv_path.as_ref() == Some(path) && other.id == m.id {
                            if external {
                                *other = m.clone();
                            }
                            listed = true;
                            true
                        } else {
                            !same(other)
                        }
                    });
                    if !listed {
                        self.history.insert(0, m.clone());
                    }
                }
                self.cleared = false;
                self.map.fit(&m);
                self.photos = thumbs
                    .into_iter()
                    .flatten()
                    .map(|(path, img)| {
                        (
                            path,
                            ctx.load_texture("mission-photo", img, egui::TextureOptions::LINEAR),
                        )
                    })
                    .collect();
                self.chosen = Some(m);
                self.review = Some(review);
            } else if let Ok(Err(SelectionFailure::StaleRecording(id))) = result {
                self.history.retain(|m| m.id != id);
                self.stale_recording = Some(id);
            } else {
                self.import_error = true;
                if let Ok(Err(SelectionFailure::Csv { path, stale })) = result {
                    self.stale_csv = stale;
                    let keep = |m: &Arc<Mission>| m.csv_path.as_ref() != Some(&path);
                    self.imported.retain(keep);
                    self.history.retain(keep);
                }
            }
        }
        if self.is_loading() {
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
        }
    }
}

pub fn show(app: &mut CometaApp, ui: &mut Ui) -> bool {
    // Descargas/borrados de extractos en otras páginas refrescan el visor de
    // packs solo cuando la revisión de mapas avanza (sin re-escanear disco).
    let revisions = app.revisions.clone();
    let marks = crate::minimap::marks(app);
    let enaire_settings = app.settings.clone();
    let my_location = crate::minimap::app_location(app);
    let center = &mut app.missions;
    center.map.sync_enaire(&enaire_settings);
    center.map.my_location = my_location;
    center
        .map
        .offline
        .refresh_packs(&center.map.root, &revisions);
    center.poll(ui.ctx());
    center.map.marks = if center.hide_demo_marks(app.demo.is_some()) {
        Vec::new()
    } else {
        marks
    };
    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
    if center.stale_recording.is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                AMB,
                t("El vídeo cambió o ya no está disponible. Actualiza el historial."),
            );
            if center.page != Page::History
                && widgets::pill_button(ui, "Actualizar", Kind::Normal, true).clicked()
            {
                center.page = Page::History;
                center.refresh_history();
            }
        });
    }
    match center.page {
        Page::Charts => false,
        Page::Map => {
            let cursor = center.replay_cursor();
            let selected = if center.following {
                app.journal.live.as_ref()
            } else {
                center.chosen.as_deref()
            };
            let (revised, open_studio) = center.map.show(ui, selected, cursor);
            if revised {
                app.revisions.bump_maps();
                crate::minimap::revisions().bump_maps();
            }
            if open_studio {
                center.open_studio(&mut app.map_studio);
            }
            true
        }
        Page::Player => {
            crate::player::show(app, ui);
            true
        }
        Page::History => {
            crate::missions_ui::history(app, ui);
            true
        }
    }
}

#[derive(Default)]
pub struct Map {
    pub center: Point,
    pub frame_track: bool,
    pub span: f64,
    pub(crate) ortho: crate::map_studio::bundled::Ortho,
    bundled_aerial: bool,
    sheet: Option<(Sheet, TextureHandle)>,
    cache: Vec<Sheet>,
    layer: Layer,
    px: u32,
    format: SheetFormat,
    visible_zone: bool,
    wms_open: bool,
    preview_limit: u32,
    loading: Option<SheetJob>,
    error: String,
    export_note: String,
    /// Export running off the UI thread (8K PNG must never freeze the frame).
    exporting: Option<JoinHandle<Result<(String, u64), String>>>,
    confirm_delete: Option<String>,
    location: Option<Point>,
    lat: String,
    lon: String,
    pub root: PathBuf,
    pub offline: Offline,
    frame_area: Option<Area>,
    /// Drone, pilot and take-off point (latitude, longitude).
    marks: Vec<(Point, String, egui::Color32)>,
    pub enaire: crate::enaire::Enaire,
    pub my_location: Option<crate::minimap::AppLocation>,
}
impl Map {
    fn center_on(&mut self, cursor: ReplayCursor) {
        self.frame_area = None;
        self.frame_track = false;
        self.location = None;
        self.center = cursor.projected;
        self.span = self.span.clamp(60., 800.);
    }

    fn new() -> Self {
        let root = cred::config_dir().join("maps");
        let cache = atlas::list(&root);
        let layer = Layer::default();
        // Sin `..Default::default()`: con Drop implementado el compilador no
        // permite mover fuera de los campos.
        Self {
            center: offline::spain().center(),
            frame_track: false,
            span: 2_350_000.,
            ortho: Default::default(),
            bundled_aerial: false,
            sheet: None,
            cache,
            layer,
            px: layer.default_px(),
            format: layer.default_format(),
            visible_zone: false,
            wms_open: false,
            preview_limit: atlas::PX_2K,
            loading: None,
            error: String::new(),
            export_note: String::new(),
            exporting: None,
            confirm_delete: None,
            location: None,
            lat: String::new(),
            lon: String::new(),
            root: root.clone(),
            offline: Offline::new(&root),
            frame_area: Some(offline::spain()),
            marks: Vec::new(),
            enaire: crate::enaire::Enaire::new(),
            my_location: None,
        }
    }
    pub fn sync_enaire(&mut self, settings: &cometa_core::Settings) {
        self.enaire.sync(settings);
    }
    pub fn cached_sheets(&self) -> &[Sheet] {
        &self.cache
    }
    pub fn reload_cache(&mut self) {
        self.cache = atlas::list(&self.root);
    }
    pub fn selected_layer(&self) -> Layer {
        self.layer
    }
    pub fn selected_px(&self) -> u32 {
        self.px
    }
    pub fn selected_format(&self) -> SheetFormat {
        self.format
    }
    pub fn set_layer_choice(&mut self, layer: Layer) {
        self.select_layer(layer);
    }
    pub fn set_px_choice(&mut self, px: u32) {
        self.px = px;
    }
    pub fn set_format_choice(&mut self, fmt: SheetFormat) {
        self.format = fmt;
    }
    pub fn select_layer(&mut self, layer: Layer) {
        if self.layer != layer {
            self.layer = layer;
            self.px = layer.default_px();
            self.format = layer.default_format();
        }
    }
    fn go(&mut self, area: Area) {
        self.frame_track = false;
        self.clear_sheet();
        self.location = None;
        self.center = area.center();
        self.frame_area = Some(area);
    }
    fn clear_sheet(&mut self) {
        if let Some((_, tx, _)) = self.loading.take() {
            tx.cancel();
        }
        self.sheet = None;
        self.bundled_aerial = false;
        self.error.clear();
    }
    pub fn fit(&mut self, m: &Mission) {
        self.clear_sheet();
        self.frame_area = None;
        self.frame_track = true;
        if let Some((lo, hi)) = report::bounds(m) {
            self.center = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
            self.span = track_span(lo, hi, Vec2::new(960., 600.));
            self.bundled_aerial = crate::map_studio::bundled::covers(self.center);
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
        self.clear_sheet();
        self.export_note.clear();
        self.layer = sheet.layer;
        self.px = if sheet.width >= atlas::PX {
            sheet.width
        } else {
            sheet.layer.default_px()
        };
        self.format = sheet.effective_format();
        let key = sheet.cache_key();
        let limit = self.preview_limit;
        let root = self.root.clone();
        let tx = Arc::new(Transfer::default());
        let job_tx = tx.clone();
        let handle = std::thread::spawn(move || {
            let rgb = if online {
                let rt = cometa_core::runtime::io()?;
                rt.block_on(sheet.fetch_with(&root, Some(&job_tx)))?
            } else {
                sheet.cached(&root)?
            };
            job_tx.check()?;
            Ok((sheet, map_preview(rgb, limit)))
        });
        self.loading = Some((key, tx, handle));
    }
    pub(crate) fn is_exporting(&self) -> bool {
        self.exporting.is_some()
    }
    /// Both map views share a single export. A switch of view must not launch
    /// a second encoder writing to the same image and sidecars.
    pub(crate) fn poll_export(&mut self, ctx: &egui::Context) -> Option<Result<String, String>> {
        if !self.exporting.as_ref()?.is_finished() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return None;
        }
        let result = self
            .exporting
            .take()?
            .join()
            .unwrap_or_else(|_| Err(t("Error de exportación").into()))
            .map(|(name, _)| format!("{} · {name}", t("Mapa exportado")));
        match &result {
            Ok(note) => {
                self.error.clear();
                self.export_note.clone_from(note);
            }
            Err(e) => {
                self.export_note.clear();
                self.error.clone_from(e);
            }
        }
        Some(result)
    }
    fn poll(&mut self, ui: &Ui) -> bool {
        self.preview_limit = preview_limit(ui.ctx());
        let mut revised = matches!(self.poll_export(ui.ctx()), Some(Ok(_)));
        if self
            .loading
            .as_ref()
            .is_some_and(|(_, _, t)| t.is_finished())
        {
            let (_, tx, handle) = self.loading.take().unwrap();
            if tx.check().is_err() {
                return revised;
            }
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error de mapa".into()))
            {
                Ok((s, img)) => {
                    let options = egui::TextureOptions::LINEAR
                        .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                    self.sheet = Some((s, ui.ctx().load_texture("cached-map", img, options)));
                    self.cache = atlas::list(&self.root);
                    revised = true;
                }
                Err(e) => self.error = e,
            }
        }
        if self.loading.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }
        revised
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        m: Option<&Mission>,
        cursor: Option<ReplayCursor>,
    ) -> (bool, bool) {
        let revised = self.poll(ui);
        let open_studio = self.toolbar(ui, m, cursor);
        let height = responsive_map_height(
            ui.available_width(),
            ui.clip_rect().bottom() - ui.next_widget_position().y,
            self.wms_open,
        );
        let map = self.draw(ui, m, height, true);
        if let Some(cursor) = cursor {
            cursor.paint(&ui.painter_at(map.rect), map.rect, self.center, self.span);
        }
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
        (revised, open_studio)
    }
    /// Zoom, encuadre y acciones rápidas sobre el mapa activo.
    fn toolbar(&mut self, ui: &mut Ui, m: Option<&Mission>, cursor: Option<ReplayCursor>) -> bool {
        let mut open_studio = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if let Some(area) = self.offline.toolbar(ui) {
                self.go(area);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::toolbar_button(ui, "Pantalla completa", Kind::Primary, true).clicked() {
                    open_studio = true;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = TOUCH_MIN;
            ui.spacing_mut().item_spacing.x = SPACE_1;
            // Selector directo de vista sin salir del mapa (Cartografía / Regional / Ortofoto / Topo).
            let vector_active = self.sheet.is_none() && !self.bundled_aerial;
            if widgets::pill_button(
                ui,
                "Mapa",
                if vector_active {
                    Kind::Selected
                } else {
                    Kind::Ghost
                },
                true,
            )
            .clicked()
            {
                self.clear_sheet();
            }
            for (lbl, layer) in [
                (Layer::Satellite.label(), Layer::Satellite),
                ("Ortofoto", Layer::Aerial),
                ("Topo", Layer::Topo),
            ] {
                let active = self.sheet.as_ref().is_some_and(|(s, _)| s.layer == layer)
                    || (self.bundled_aerial && layer == Layer::Aerial);
                if widgets::pill_button(
                    ui,
                    lbl,
                    if active { Kind::Selected } else { Kind::Ghost },
                    true,
                )
                .clicked()
                {
                    self.select_layer(layer);
                    if let Some(hit) = self
                        .cache
                        .iter()
                        .filter(|s| s.layer == layer && s.inside(self.center))
                        .min_by(|a, b| a.resolution_m_per_px().total_cmp(&b.resolution_m_per_px()))
                        .cloned()
                    {
                        self.load(hit, false);
                    } else if layer == Layer::Aerial
                        && crate::map_studio::bundled::covers(self.center)
                    {
                        self.clear_sheet();
                        self.bundled_aerial = true;
                        self.frame_area = None;
                        self.span = self.span.min(980.);
                    } else {
                        if self.span > layer.max_span() {
                            self.span = layer.span();
                        }
                        let s = Sheet::from_center(
                            layer,
                            self.center,
                            self.span.clamp(layer.min_span(), layer.max_span()),
                            layer.default_px(),
                            layer.default_format(),
                        );
                        self.load(s, true);
                    }
                }
            }
            ui.separator();
            for (name, factor) in [("−", 1.65), ("+", 1. / 1.65)] {
                if widgets::toolbar_button(ui, name, Kind::Ghost, true).clicked() {
                    self.frame_track = false;
                    self.frame_area = None;
                    self.span *= factor;
                }
            }
            if let Some(m) = m.filter(|m| report::bounds(m).is_some()) {
                if widgets::toolbar_button(ui, "Encuadrar ruta", Kind::Ghost, true).clicked() {
                    self.fit(m);
                }
            }
            if let Some(loc) = self.my_location.clone() {
                if widgets::toolbar_button(ui, "Mi ubicación", Kind::Normal, true)
                    .on_hover_text(loc.label)
                    .clicked()
                {
                    self.frame_track = false;
                    self.frame_area = None;
                    self.location = None;
                    self.center = atlas::project([loc.lat, loc.lon]);
                    self.span = (loc.accuracy_m * 4.).clamp(400., 40_000.);
                }
            }
            if let Some(cursor) = cursor {
                if cursor.center_button(ui) {
                    self.center_on(cursor);
                }
            }
            if !self.marks.is_empty()
                && widgets::toolbar_button(ui, "Ir al dron", Kind::Normal, true).clicked()
            {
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
        open_studio
    }

    fn wms_section(&mut self, ui: &mut Ui) {
        if let Some((_, tx, _)) = &self.loading {
            let tx = tx.clone();
            offline::progress(ui, &tx);
        }
        widgets::card(ui, G3, G2, |ui| {
            ui.spacing_mut().item_spacing.y = SPACE_2;
            ui.label(RichText::new(t("Descargar zona")).font(head(FONT_SUB)));
            let px_label = |px: u32| match px {
                atlas::PX => "Estándar · 1K (1280 px)",
                atlas::PX_2K => "Alta · 2K (2048 px)",
                atlas::PX_4K => "Ultra · 4K (4096 px)",
                _ => "Mosaico · 8K cosido (8192 px)",
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                egui::ComboBox::from_id_salt("atlas-layer")
                    .selected_text(RichText::new(t(self.layer.label())).font(medium(FONT_SMALL)))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for layer in Layer::ALL {
                            if ui
                                .selectable_label(self.layer == layer, t(layer.label()))
                                .clicked()
                            {
                                self.select_layer(layer);
                            }
                        }
                    });
                egui::ComboBox::from_id_salt("atlas-res")
                    .selected_text(RichText::new(t(px_label(self.px))).font(mono(FONT_SMALL)))
                    .width(205.0)
                    .show_ui(ui, |ui| {
                        for px in [atlas::PX, atlas::PX_2K, atlas::PX_4K, atlas::PX_8K] {
                            if ui
                                .selectable_label(self.px == px, t(px_label(px)))
                                .clicked()
                            {
                                self.px = px;
                            }
                        }
                    });
                egui::ComboBox::from_id_salt("atlas-fmt")
                    .selected_text(RichText::new(self.format.label()).font(mono(FONT_SMALL)))
                    .width(84.0)
                    .show_ui(ui, |ui| {
                        for fmt in [SheetFormat::Jpeg, SheetFormat::Png] {
                            if ui
                                .selectable_label(self.format == fmt, fmt.label())
                                .clicked()
                            {
                                self.format = fmt;
                            }
                        }
                    });
                ui.selectable_value(&mut self.visible_zone, false, t("Área estándar"));
                ui.selectable_value(&mut self.visible_zone, true, t("Zona visible"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                self.download_controls(ui)
            });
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
            ui.spacing_mut().interact_size.y = 18.0;
            ui.label(
                RichText::new(format!("{} · {}", t("Mapas guardados"), self.cache.len()))
                    .font(medium(FONT_CAPTION))
                    .color(if self.cache.is_empty() { MUT } else { TXT }),
            );
            if !self.export_note.is_empty() {
                ui.colored_label(HUD_MINT, crate::i18n::text(&self.export_note));
                if widgets::pill_button(ui, "Abrir carpeta", Kind::Ghost, true).clicked() {
                    open_path(&atlas::default_exports_dir(&self.root));
                }
            }
        });
        if self.cache.is_empty() {
            return;
        }
        let can_export = !self.is_exporting();
        let mut open_sheet = None;
        let mut export_req: Option<(Sheet, SheetFormat)> = None;
        let mut delete_req: Option<Sheet> = None;
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        // Lista acotada a su contenido dentro del scroll exterior (CLIP-5): sin
        // ScrollArea propia que atrape el dedo; las hojas caben y el hueco sobra.
        ui.spacing_mut().item_spacing.y = SPACE_2;
        for sheet in &self.cache {
            let key = sheet.cache_key();
            let w = sheet.width.max(atlas::PX);
            let meta = sheet_summary(sheet, now_s);
            widgets::card(ui, G2, G2, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.label(
                        RichText::new(format!("{} · {}×{}", t(sheet.layer.label()), w, w))
                            .font(medium(FONT_CAPTION))
                            .color(TXT),
                    );
                    ui.label(RichText::new(meta).font(mono(FONT_LABEL)).color(MUT));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    if widgets::toolbar_button(ui, "Abrir", Kind::Normal, true).clicked() {
                        open_sheet = Some(sheet.clone());
                    }
                    if widgets::toolbar_button(ui, "Exportar PNG", Kind::Normal, can_export)
                        .clicked()
                    {
                        export_req = Some((sheet.clone(), SheetFormat::Png));
                    }
                    if widgets::toolbar_button(ui, "Exportar JPEG", Kind::Normal, can_export)
                        .clicked()
                    {
                        export_req = Some((sheet.clone(), SheetFormat::Jpeg));
                    }
                    if self.confirm_delete.as_deref() == Some(&key) {
                        if widgets::pill_button(ui, "Confirmar", Kind::Warn, true).clicked() {
                            delete_req = Some(sheet.clone());
                            self.confirm_delete = None;
                        }
                        if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
                            self.confirm_delete = None;
                        }
                    } else if widgets::toolbar_button(ui, "Eliminar", Kind::Danger, true).clicked()
                    {
                        self.confirm_delete = Some(key.clone());
                    }
                });
            });
        }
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
            if let Err(e) = self.remove_saved_sheet(&sheet) {
                self.error = e;
            }
        }
    }
    pub(crate) fn export_sheet_to_disk(&mut self, sheet: &Sheet, fmt: SheetFormat) {
        // 8K PNG en hilo de fondo: la UI no se congela (antes, bloqueo de frames).
        if self.exporting.is_some() {
            self.export_note = t("Exportación en curso…").into();
            return;
        }
        let dir = atlas::default_exports_dir(&self.root);
        let path = export_output_path(&dir, sheet, fmt);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        self.export_note = t("Exportando…").into();
        let owned = sheet.clone();
        let root = self.root.clone();
        self.exporting = Some(std::thread::spawn(move || {
            atlas::export_sheet(&root, &owned, &path, fmt).map(|bytes| (name, bytes))
        }));
    }
    pub(crate) fn remove_saved_sheet(&mut self, sheet: &Sheet) -> Result<(), String> {
        let key = sheet.cache_key();
        if self
            .loading
            .as_ref()
            .is_some_and(|(active, _, _)| *active == key)
        {
            self.clear_sheet();
        }
        atlas::delete_sheet(&self.root, sheet)?;
        if self
            .sheet
            .as_ref()
            .is_some_and(|(active, _)| active.cache_key() == key)
        {
            self.sheet = None;
        }
        self.reload_cache();
        self.error.clear();
        Ok(())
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
        if widgets::pill_button(ui, "Centrar", Kind::Normal, true).clicked() {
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
        if widgets::pill_button(ui, &label, Kind::Primary, ui.is_enabled() && enabled).clicked() {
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
    /// Fitting a thumbnail must not change the pan/zoom the user left in Map.
    pub(crate) fn thumbnail(
        &mut self,
        ui: &mut Ui,
        m: &Mission,
        height: f32,
        at: Option<f64>,
    ) -> egui::Response {
        let before = (self.center, self.span);
        let response = self.draw(ui, Some(m), height, false);
        if let Some(elapsed) = at {
            let mut reading = m.reading_at(elapsed).unwrap_or_default();
            reading.sanitize();
            if let Some(point) = reading.gps {
                ReplayCursor {
                    projected: atlas::project(point),
                    elapsed,
                }
                .paint(
                    &ui.painter_at(response.rect),
                    response.rect,
                    self.center,
                    self.span,
                );
            }
        }
        (self.center, self.span) = before;
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, t("Abrir en Mapa"))
        });
        response
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        m: Option<&Mission>,
        height: f32,
        interactive: bool,
    ) -> egui::Response {
        let (r, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            if interactive {
                Sense::click_and_drag()
            } else {
                Sense::click()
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
        self.span = self.span.clamp(MIN_SPAN, WORLD);
        let mut suppress_click = false;
        if interactive {
            let navigation = crate::map_studio::gestures::navigate(
                ui,
                &response,
                &mut self.center,
                &mut self.span,
                MIN_SPAN,
            );
            suppress_click = navigation.suppress_click;
            if navigation.changed {
                self.frame_track = false;
                self.frame_area = None;
            }
            if let Some(p) = response
                .interact_pointer_pos()
                .filter(|_| !suppress_click && (response.clicked() || response.double_clicked()))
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
                    self.span = (self.span * 0.5).max(MIN_SPAN);
                }
            }
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 5., G0);
        self.center[0] = self.center[0].clamp(-WORLD / 2., WORLD / 2.);
        self.center[1] = self.center[1].clamp(-WORLD / 2., WORLD / 2.);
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
        let bundled = self.sheet.is_none()
            && (!interactive || self.bundled_aerial)
            && crate::map_studio::bundled::covers(self.center);
        self.offline
            .paint(ui, r, view, &screen, self.sheet.is_none() && !bundled);
        let ortho = bundled && self.ortho.paint(&painter, r, self.center, self.span);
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
        self.enaire.paint(ui, &painter, r, self.center, self.span);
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
                                Rect::from_center_size(p, Vec2::splat(TOUCH_MIN)),
                                ui.scope_id().with(&photo.path),
                                Sense::click(),
                            )
                            .on_hover_text(&photo.model)
                            .clicked()
                        && !suppress_click
                    {
                        open_path(&photo.path);
                    }
                }
            }
        }
        if interactive {
            paint_marks(ui, &painter, r, &self.marks, screen);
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
            if response.hovered() && !response.dragged() {
                if let Some(pos) = response.hover_pos().filter(|p| r.contains(*p)) {
                    let delta = pos - r.center();
                    let world = [
                        self.center[0] + delta.x as f64 * self.span / r.width().max(1.) as f64,
                        self.center[1] - delta.y as f64 * self.span / r.width().max(1.) as f64,
                    ];
                    let [lat, lon] = atlas::unproject(world);
                    self.enaire.paint_info(&painter, r, lat, lon);
                }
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
                if ortho {
                    Layer::Aerial.credit()
                } else {
                    self.sheet
                        .as_ref()
                        .map(|(s, _)| s.layer.credit())
                        .unwrap_or_else(|| self.offline.credit())
                },
            ),
        ] {
            if !interactive && align == Align2::LEFT_TOP {
                continue;
            }
            let galley = painter.layout_no_wrap(text.into(), mono(FONT_LABEL), TXT);
            let area = align.anchor_size(pt, galley.size() + Vec2::new(16., 10.));
            painter.rect_filled(area, 4., egui::Color32::from_black_alpha(205));
            painter.galley(area.min + Vec2::new(8., 5.), galley, TXT);
        }
        if interactive {
            if response.has_focus() {
                crate::map_studio::controls::focus(&painter, r);
            }
            response
        } else {
            if response.has_focus() {
                painter.rect_stroke(r, 0., Stroke::new(2., ICE), egui::StrokeKind::Inside);
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        }
    }
}

/// Al soltar el mapa se cancela la descarga activa; la exportación en curso
/// termina sola (es disco local) y su hilo muere con el resultado ya escrito.
impl Drop for Map {
    fn drop(&mut self) {
        if let Some((_, tx, _)) = self.loading.take() {
            tx.cancel();
        }
    }
}

fn responsive_map_height(avail_width: f32, avail_height: f32, wms_open: bool) -> f32 {
    let max_h = if wms_open {
        (avail_height * 0.34).clamp(195., 420.)
    } else {
        (avail_height - if avail_width < 800. { 128. } else { 112. }).clamp(195., 1080.)
    };
    (avail_width * 0.65).clamp(195., max_h)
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

pub(crate) fn preview_limit(ctx: &egui::Context) -> u32 {
    ctx.input(|i| i.max_texture_side)
        .clamp(1, atlas::PX_4K as usize) as u32
}

/// CPU work belongs on the loading thread. This limits only the preview.
/// Exports and analyses always read the full, unmodified sheet.
pub(crate) fn map_preview(img: image::RgbImage, max_side: u32) -> egui::ColorImage {
    let (w, h, raw) = fit_rgb_for_texture(img, max_side);
    egui::ColorImage::from_rgb([w, h], &raw)
}

fn fit_rgb_for_texture(img: image::RgbImage, max_side: u32) -> (usize, usize, Vec<u8>) {
    let (w, h) = img.dimensions();
    let max_side = max_side.max(1);
    if w <= max_side && h <= max_side {
        return (w as usize, h as usize, img.into_raw());
    }
    let scale = (max_side as f64 / w.max(h) as f64).min(1.);
    let nw = ((w as f64 * scale).round() as u32).clamp(1, max_side);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, max_side);
    let resized = image::imageops::thumbnail(&img, nw, nh);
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
    dir.join(format!("{}.{}", sheet.export_stem(), fmt.ext()))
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

/// Keep the same translated position labels in the inline and full-screen
/// maps. A pilot and take-off point can be only a few pixels apart.
pub(crate) fn paint_marks(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    marks: &[(Point, String, egui::Color32)],
    screen: impl Fn(Point) -> Pos2,
) {
    let visible: Vec<_> = marks
        .iter()
        .filter_map(|(point, label, color)| {
            let p = screen(atlas::project(*point));
            rect.contains(p).then_some((p, label, *color))
        })
        .collect();
    let mut occupied = Vec::with_capacity(2 * visible.len());
    for (p, _, color) in &visible {
        occupied.push(Rect::from_center_size(*p, Vec2::splat(16.)));
        painter.circle(*p, 6., *color, Stroke::new(1.5, G0));
    }
    for (p, label, color) in visible {
        let font = head(FONT_SMALL);
        let text = elide(
            ui,
            &crate::i18n::text(label),
            &font,
            (rect.width() * 0.5 - 24.).max(20.),
        );
        let galley = painter.layout_no_wrap(text, font, color);
        let pad = Vec2::new(5., 2.);
        let Some(tag) = mark_label(rect.shrink(2.), p, galley.size() + pad * 2., &occupied) else {
            continue;
        };
        painter.rect_filled(tag, egui::CornerRadius::same(RADIUS_SM), HUD_PANEL);
        painter.galley(tag.min + pad, galley, color);
        occupied.push(tag.expand(2.));
    }
}

fn mark_label(bounds: Rect, p: Pos2, size: Vec2, occupied: &[Rect]) -> Option<Rect> {
    for row in [0., -1., 1., -2., 2., -3., 3.] {
        let y = p.y - size.y * 0.5 + row * (size.y + 4.);
        for x in [p.x + 11., p.x - 11. - size.x] {
            let tag = Rect::from_min_size(Pos2::new(x, y), size);
            if bounds.contains_rect(tag) && !occupied.iter().any(|r| r.intersects(tag)) {
                return Some(tag);
            }
        }
    }
    None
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

    fn replay_map() -> Center {
        let mut center = Center::default();
        let sample = |time, gps| cometa_core::replay::ReplaySample {
            time,
            gps,
            ..Default::default()
        };
        center.chosen = Some(Arc::new(Mission {
            samples: vec![
                sample(100., Some([10., 20.])),
                sample(102., Some([12., 22.])),
                sample(103., None),
                sample(104., Some([14., 24.])),
                sample(112., Some([15., 25.])),
            ],
            ..Default::default()
        }));
        center.cursor_s = 1.;
        center.map.span = 3_000.;
        center.map.frame_track = true;
        center
    }

    #[test]
    fn replay_cursor_shares_the_timeline_without_bridging_missing_gps_or_following_live() {
        let mut center = replay_map();
        let cursor = center.replay_cursor().unwrap();
        assert_eq!(cursor.elapsed, 1.);
        assert_eq!(cursor.projected, atlas::project([11., 21.]));
        assert!(center.center_replay_cursor());
        assert_eq!(center.map.center, cursor.projected);
        assert!(!center.map.frame_track);
        assert_eq!(center.map.span, 800.);
        for at in [-1., 2.5, 3., 3.5, 8., 13., f64::NAN] {
            center.cursor_s = at;
            assert!(center.replay_cursor().is_none());
            assert!(!center.center_replay_cursor());
            assert_eq!(center.map.center, cursor.projected);
        }
        center.cursor_s = 12.;
        assert_eq!(
            center.replay_cursor().unwrap().projected,
            atlas::project([15., 25.])
        );
        center.following = true;
        assert!(center.replay_cursor().is_none());
        assert!(!center.center_replay_cursor());
        center.clear_selection();
        assert!(center.replay_cursor().is_none());
    }

    #[test]
    fn replay_cursor_ignores_invalid_and_stale_fixes() {
        let mut center = replay_map();
        center.cursor_s = 0.;
        for (gps, sats, age) in [
            ([0., 0.], None, None),
            ([91., 5.], None, None),
            ([10., f64::NAN], None, None),
            ([10., 20.], Some(0), None),
            ([10., 20.], Some(8), Some(1_001.)),
            ([10., 20.], Some(8), Some(4_001.)),
        ] {
            let first = &mut Arc::make_mut(center.chosen.as_mut().unwrap()).samples[0];
            first.gps = Some(gps);
            first.sats = sats;
            first.link_age_ms = age;
            assert!(center.replay_cursor().is_none());
        }
    }

    #[test]
    fn map_can_center_without_a_second_player_or_changing_the_clock() {
        for width in [310., 900.] {
            let mut center = replay_map();
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let frame = |center: &mut Center, events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 420.))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    center.center_button(ui);
                    let map = Rect::from_min_size(Pos2::new(0., 180.), Vec2::new(width, 200.));
                    if let Some(cursor) = center.replay_cursor() {
                        cursor.paint(&ui.painter_at(map), map, center.map.center, center.map.span);
                    }
                });
                out.textures_delta.clear();
                out.shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(txt) => {
                            Some((txt.galley.text().to_owned(), txt.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let click = |center: &mut Center, pos| {
                let press = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(center, vec![egui::Event::PointerMoved(pos), press(true)]);
                frame(center, vec![press(false)])
            };
            let labels = frame(&mut center, vec![]);
            let button = labels
                .iter()
                .find(|(text, _)| text.starts_with(t("Centrar")))
                .unwrap()
                .1;
            let labels = click(&mut center, button.center());
            assert_eq!(center.map.center, atlas::project([11., 21.]));
            assert!(labels
                .iter()
                .any(|(s, rect)| s == "00:01" && rect.top() > 180.));
            assert_eq!(center.cursor_s, 1.);
            assert!(labels.iter().all(|(s, _)| s != t("Reproductor")));
            center.cursor_s = 8.;
            assert!(frame(&mut center, vec![]).is_empty());
        }
    }

    fn finish(c: &mut Center) {
        let ctx = egui::Context::default();
        let start = std::time::Instant::now();
        while c.is_loading() {
            assert!(start.elapsed().as_secs() < 5);
            c.poll(&ctx);
            std::thread::yield_now();
        }
    }

    #[test]
    fn selecting_replaced_recording_requires_fresh_history_without_a_csv_error() {
        use std::fs;

        crate::app::isolated_home();
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        let write = |utc: i64, altitude: i32| {
            let row = serde_json::json!({
                "pts_ms": 0, "received_unix_ms": utc, "altitude_m": altitude,
            });
            fs::write(folder.join("timeline.jsonl"), format!("{row}\n")).unwrap();
        };
        let listed = || Arc::new(mission::history(root.path()).pop().unwrap());
        write(1_791_794_520_000, 5);
        let old = listed();
        let mut center = Center {
            history: vec![
                old.clone(),
                Arc::new(Mission {
                    id: "flight-other".into(),
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };

        write(1_791_880_920_000, 77);
        center.choose(old.clone());
        finish(&mut center);
        assert_eq!(center.stale_recording.as_ref(), Some(&old.id));
        assert!(!center.import_error && !center.stale_csv);
        assert!(center.chosen.is_none() && center.review.is_none());
        assert_eq!(center.history.len(), 1);
        assert_eq!(center.history[0].id, "flight-other");

        // A late result from an earlier scan must not resurrect the row.
        center.loading = Some(std::thread::spawn(move || vec![Arc::unwrap_or_clone(old)]));
        finish(&mut center);
        assert!(center.history.is_empty());

        let fresh = listed();
        center.history.push(fresh.clone());
        center.choose(fresh);
        finish(&mut center);
        assert!(center.stale_recording.is_none());
        let m = center.chosen.as_ref().unwrap();
        assert_eq!(m.first(), 1_791_880_920.);
        assert_eq!(m.samples[0].altitude, Some(77.));
        assert!(center.review.is_some());
    }

    #[test]
    fn selecting_changed_or_removed_csv_requires_explicit_reimport() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mismo nombre.csv");
        let mut center = Center::default();
        std::fs::write(&path, "ts,alt_m\n1791794520,10\n").unwrap();
        center.select_csv(&path);
        finish(&mut center);
        let first = center.history[0].clone();
        center.clear_selection();

        // Same path, timestamps and byte length, different mission.
        std::fs::write(&path, "ts,alt_m\n1791794520,99\n").unwrap();
        center.choose(first.clone());
        finish(&mut center);
        assert!(center.stale_csv && center.chosen.is_none());
        assert!(center.review.is_none());
        assert!(center.history.is_empty() && center.imported.is_empty());

        center.select_csv(&path);
        finish(&mut center);
        let latest = center.chosen.as_ref().unwrap();
        assert!(!center.stale_csv && !center.import_error);
        assert_ne!(latest.id, first.id);
        assert_eq!(latest.samples[0].altitude, Some(99.));
        assert_eq!(center.history.len(), 1);
        std::fs::remove_file(&path).unwrap();
        center.choose(center.history[0].clone());
        finish(&mut center);
        assert!(center.stale_csv && center.chosen.is_none());
        assert!(center.imported.is_empty() && center.history.is_empty());
    }

    #[test]
    fn manual_refresh_rechecks_added_removed_and_ambiguous_media_without_moving_the_cursor() {
        use std::fs;

        crate::app::isolated_home();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Sesión 演示");
        fs::create_dir(&root).unwrap();
        let csv = root.join("Vuelo ñ.csv");
        fs::write(&csv, "ts,alt_m\n1791794520,10\n1791794521,11\n").unwrap();
        let mut center = Center::default();
        center.select_csv(&csv);
        finish(&mut center);
        center.cursor_s = 0.75;
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 0);

        // The archive scan cannot discover new media beside an imported
        // CSV. The selection worker must re-read that folder separately.
        let folder = root.join("video-20261012-090100-000");
        fs::create_dir(&folder).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        fs::write(
            folder.join("timeline.jsonl"),
            r#"{"pts_ms":0,"received_unix_ms":1791794519500,"altitude_m":42}"#,
        )
        .unwrap();
        let photo = chrono::DateTime::from_timestamp_millis(1_791_794_520_500)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("foto-%Y%m%d-%H%M%S-%3f.png")
            .to_string();
        image::RgbImage::new(4, 4).save(root.join(photo)).unwrap();
        center.report = Some(tmp.path().join("old-report"));
        let revision = center.selection;
        center.refresh_history();
        assert_ne!(center.selection, revision);
        assert!(center.chosen.is_none() && center.review.is_none() && center.report.is_none());
        finish(&mut center);
        assert_eq!(center.cursor_s, 1.25);
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.photos.len(), 1);
        assert_eq!(center.imported[0].videos.len(), 1);

        // Same end timestamp, but neither file can own the media uniquely.
        let overlap = root.join("Otro.CSV");
        fs::write(&overlap, "ts,alt_m\n1791794520,9\n1791794521,8\n").unwrap();
        // Also scan this directory as History, without changing the shared
        // profile. The ambiguous MP4 must stay accessible independently.
        let refresh_archive = |center: &mut Center| {
            let archive = root.clone();
            center.refresh_history();
            center.refresh = false;
            center.loading = Some(std::thread::spawn(move || mission::history(&archive)));
            finish(center);
        };
        refresh_archive(&mut center);
        assert_eq!(center.cursor_s, 0.75);
        assert!(center.photos.is_empty());
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 0);
        let active = center.chosen.as_ref().unwrap();
        assert!(active.videos.is_empty() && active.photos.is_empty());
        assert_eq!(center.history.len(), 3);
        assert_eq!(
            center
                .history
                .iter()
                .filter(|m| m.standalone.is_some())
                .count(),
            1
        );
        let listed = center
            .history
            .iter()
            .find(|m| same_history_entry(m, active))
            .unwrap();
        assert!(listed.videos.is_empty() && listed.photos.is_empty());
        assert_eq!(center.imported.len(), 1);
        assert!(center.imported[0].videos.is_empty());

        fs::remove_file(overlap).unwrap();
        refresh_archive(&mut center);
        assert_eq!(center.history.len(), 1);
        assert!(center.history[0].standalone.is_none());
        assert_eq!(center.cursor_s, 1.25);
        assert_eq!(center.review.as_ref().unwrap().readable_clips, 1);
        assert_eq!(center.photos.len(), 1);
        fs::remove_dir_all(folder).unwrap();
        center.cursor_s = 0.1;
        center.refresh_history();
        finish(&mut center);
        assert_eq!(center.cursor_s, 0.);
        assert!(center.chosen.as_ref().unwrap().videos.is_empty());
        assert_eq!(center.photos.len(), 1);

        fs::remove_file(csv).unwrap();
        center.refresh_history();
        finish(&mut center);
        assert!(center.stale_csv && center.imported.is_empty());
        assert!(center.chosen.is_none() && center.review.is_none() && center.photos.is_empty());
    }

    #[test]
    fn manual_refresh_never_overrides_a_newer_selection_or_live_following() {
        crate::app::isolated_home();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("primero.csv");
        let next = dir.path().join("segundo.csv");
        std::fs::write(&first, "ts,alt_m\n0,1\n2,2").unwrap();
        std::fs::write(&next, "ts,alt_m\n0,88\n1,89").unwrap();
        let mut center = Center::default();
        center.select_csv(&first);
        finish(&mut center);
        center.cursor_s = 1.5;
        center.refresh_history();
        center.poll(&egui::Context::default());
        center.select_csv(&next);
        finish(&mut center);
        assert_eq!(
            center.chosen.as_ref().unwrap().csv_path.as_ref(),
            Some(&next)
        );
        assert_eq!(center.cursor_s, 0.);
        center.refresh_history();
        center.clear_selection();
        center.following = true;
        finish(&mut center);
        assert!(center.following && center.chosen.is_none());
        assert!(center.review.is_none() && center.reloading.is_none());
    }

    #[test]
    fn identical_csv_in_another_folder_does_not_hide_or_borrow_the_archived_video() {
        use std::fs;

        crate::app::isolated_home();
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("archive");
        let external = tmp.path().join("tarjeta");
        let folder = archive.join("video-20261012-090100-000");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir(&external).unwrap();
        let csv = archive.join("vuelo.csv");
        fs::write(&csv, "ts,alt_m\n1791794520,10\n1791794521,11\n").unwrap();
        let copy = external.join("vuelo.csv");
        fs::copy(&csv, &copy).unwrap();
        let mut writer = cometa_core::mp4::Writer::new(&folder.join("clean.mp4"), 96, 64).unwrap();
        writer.append(&[80; 96 * 64 * 3], 0).unwrap();
        writer.append(&[81; 96 * 64 * 3], 33).unwrap();
        writer.finish().unwrap();
        fs::write(
            folder.join("timeline.jsonl"),
            r#"{"pts_ms":0,"received_unix_ms":1791794520000,"altitude_m":42}"#,
        )
        .unwrap();
        let local = Arc::new(mission::history(&archive).pop().unwrap());
        let mut center = Center {
            history: vec![local.clone()],
            ..Default::default()
        };
        center.select_csv(&copy);
        finish(&mut center);
        let selected = center.chosen.as_ref().unwrap();
        assert_eq!(selected.id, local.id);
        assert!(!same_history_entry(selected, &local));
        assert!(selected.videos.is_empty());
        assert_eq!(center.history.len(), 2);

        // A refresh merges the archive with explicit imports. A second name
        // for the same CSV inside one directory still represents one entry.
        center.loading = Some(std::thread::spawn(move || mission::history(&archive)));
        finish(&mut center);
        assert_eq!(center.history.len(), 2);
        let alias = external.join("second.CSV");
        fs::copy(&copy, &alias).unwrap();
        center.select_csv(&alias);
        finish(&mut center);
        assert_eq!((center.history.len(), center.imported.len()), (2, 1));
        assert_eq!(center.imported[0].csv_path.as_ref(), Some(&alias));
        let retained = center
            .history
            .iter()
            .find(|row| same_history_entry(row, &local))
            .unwrap()
            .clone();
        center.choose(retained);
        finish(&mut center);
        let original = center.chosen.as_ref().unwrap();
        assert_eq!(original.csv_path.as_ref(), Some(&csv));
        let (clip, track) = original.clip_at(0., false).unwrap();
        assert_eq!(track.path, folder.join("clean.mp4"));
        assert_eq!(clip.frame_data(0.).unwrap().altitude, Some(42.));
        assert_eq!(center.history.len(), 2);
    }

    #[test]
    fn chart_history_imports_share_one_session_and_do_not_leak_a_previous_selection() {
        let mut center = Center::default();
        let root = std::env::temp_dir().join(format!("cometa-arch-{}", std::process::id()));
        let relative = Path::new("análisis").join("sesión 01.csv");
        let p = root.join(&relative);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let original = include_bytes!("../../../docs/examples/oaks.csv");
        std::fs::write(&p, original).unwrap();
        center.select_csv(&p);
        finish(&mut center);
        let id = center.chosen.as_ref().unwrap().id.clone();
        let review = center.review.as_ref().unwrap();
        assert_eq!(
            review.duration_s,
            center.chosen.as_ref().unwrap().playback_duration()
        );
        let check = |m: &Mission| {
            assert_eq!(m.id, id);
            assert_eq!(m.duration(), "04:32");
            assert_eq!(m.title(), "sesión 01.csv");
            let s = cometa_core::replay::sample_at(&m.samples, 194.).unwrap();
            assert_eq!(
                (s.altitude, s.battery, s.link_age_ms),
                (Some(26.8), Some(74.), Some(74.))
            );
        };
        check(center.chosen.as_ref().unwrap());
        let next = root.join("movida");
        std::fs::rename(p.parent().unwrap(), &next).unwrap();
        let moved = next.join("sesión 01.csv");
        center.select_csv(&moved);
        finish(&mut center);
        assert_eq!(center.history.len(), 1);
        assert_eq!(center.history[0].csv_path.as_deref(), Some(moved.as_path()));
        center.choose(center.history[0].clone());
        finish(&mut center);
        check(center.chosen.as_ref().unwrap());
        let other = root.join("sesión 01.csv");
        std::fs::write(&other, "ts,alt_m\n0,1\n1,2").unwrap();
        center.select_csv(&other);
        assert!(center.chosen.is_none());
        finish(&mut center);
        assert_eq!(center.history.len(), 2);
        assert_ne!(center.chosen.as_ref().unwrap().id, id);
        center.select_csv(&p);
        finish(&mut center);
        assert!(center.import_error && center.chosen.is_none());
        assert_eq!(std::fs::read(moved).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn archived_flight_never_acquires_demo_markers() {
        let mut center = replay_map();
        assert!(center.hide_demo_marks(true));
        assert!(!center.hide_demo_marks(false));
        center.following = true;
        assert!(!center.hide_demo_marks(true));
        center.clear_selection();
        assert!(!center.hide_demo_marks(true));
    }

    #[test]
    fn overlapping_markers_keep_distinct_labels_at_map_edges() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(320., 175.));
        for p in [rect.center(), rect.left_top(), rect.right_bottom()] {
            let mut used = vec![Rect::from_center_size(p, Vec2::splat(16.))];
            for w in [110., 35., 70.] {
                let tag = mark_label(rect, p, Vec2::new(w, 18.), &used).unwrap();
                assert!(rect.contains_rect(tag));
                assert!(used.iter().all(|other| !other.intersects(tag)));
                used.push(tag.expand(2.));
            }
        }
    }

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
    fn changing_areas_discards_a_late_sheet_even_when_it_is_already_decoded() {
        let dir = tempfile::tempdir().unwrap();
        let mut map = Map::default();
        map.root = dir.path().to_path_buf();
        map.preview_limit = 128;
        let sheet = Sheet::from_center(Layer::Aerial, [0., 0.], 500., 256, SheetFormat::Png);
        image::RgbImage::new(256, 256)
            .save_with_format(
                sheet.base(&map.root).with_extension("map"),
                image::ImageFormat::Png,
            )
            .unwrap();
        map.load(sheet, false);
        let (_, tx, handle) = map.loading.as_ref().unwrap();
        let tx = tx.clone();
        let start = std::time::Instant::now();
        while !handle.is_finished() {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        map.go(offline::spain());
        assert!(tx.check().is_err());
        assert!(map.loading.is_none() && map.sheet.is_none());
    }

    #[test]
    fn saved_sheet_exports_from_the_cache_to_a_separate_directory() {
        let dir = tempfile::tempdir().unwrap();
        let mut map = Map::default();
        map.root = dir.path().join("mapas sin conexión");
        std::fs::create_dir_all(&map.root).unwrap();
        let sheet = Sheet::from_center(
            Layer::Aerial,
            atlas::project([40.4168, -3.7038]),
            4000.,
            256,
            SheetFormat::Png,
        );
        let source = sheet.base(&map.root).with_extension("map");
        let original = image::RgbImage::from_pixel(256, 256, image::Rgb([37, 89, 11]));
        original
            .save_with_format(&source, image::ImageFormat::Png)
            .unwrap();
        let before = std::fs::read(&source).unwrap();
        for fmt in [SheetFormat::Png, SheetFormat::Jpeg] {
            map.export_sheet_to_disk(&sheet, fmt);
            let (_, bytes) = map.exporting.take().unwrap().join().unwrap().unwrap();
            let out = export_output_path(&map.root.join("exports"), &sheet, fmt);
            assert_eq!(std::fs::metadata(&out).unwrap().len(), bytes);
            let img = image::open(&out).unwrap().to_rgb8();
            assert_eq!(img.dimensions(), original.dimensions());
            if fmt == SheetFormat::Png {
                assert_eq!(img, original);
            }
            assert!(out.with_extension("prj").is_file());
            let ext = if fmt == SheetFormat::Png {
                "pgw"
            } else {
                "jgw"
            };
            let world = std::fs::read_to_string(out.with_extension(ext)).unwrap();
            assert_eq!(world.lines().count(), 6);
            assert_eq!(std::fs::read(&source).unwrap(), before);
        }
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
        assert_eq!(p.parent(), Some(dir));
        let name = p.file_name().unwrap().to_str().unwrap();
        assert!(name.ends_with("_4096px.png"));
        assert!(name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')));
    }
    #[test]
    fn responsive_map_height_adapts_768p_and_4k() {
        let low = responsive_map_height(980., 540., false);
        assert_eq!(low, 428.);
        let wms_1080 = responsive_map_height(1550., 960., true);
        assert!((wms_1080 - 326.4).abs() < 0.5);
        let uhd = responsive_map_height(3400., 1600., false);
        assert_eq!(uhd, 1080.);
    }
}
