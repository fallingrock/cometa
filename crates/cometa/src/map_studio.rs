//! Estudio de Mapas a pantalla completa: visor 100 % viewport con mosaicos 4K/8K,
//! caché LRU GPU (≤ 256 MB / 8 hojas), relieve DEM local, comparador A/B de cortina,
//! planificador de misiones con perfil de elevación + subida MAVLink y análisis forestal.
mod plans;
use crate::app::{open_path, CometaApp};
use crate::atlas_ui::{map_preview, preview_limit};
use crate::i18n::t;
use crate::mission::Mission;
use crate::offline;
use crate::theme::*;
use crate::widgets::{self, Kind};
use cometa_core::atlas::vegetation::{self, GreenCover, VegetationMap};
use cometa_core::atlas::{
    self,
    cartography::{self, View},
    dem::{self, DemStore},
    mosaic::{self, MosaicPlan},
    packs::{Area, WORLD},
    Layer, Point, Sheet, SheetFormat,
};
use cometa_core::cred;
use cometa_core::mission_plan::{self, MissionPlan, TerrainProfile, Waypoint};
use cometa_core::transfer::Transfer;
use egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle,
    Ui, UiBuilder, Vec2,
};
use egui_plot::{Line, Plot, PlotPoints};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

const DOCK_W: f32 = 304.0;
const MAX_TEX_BYTES: usize = 256 * 1024 * 1024;
const MAX_TEX_SHEETS: usize = 8;

/// Modos del dock derecho del Estudio de Mapas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioMode {
    #[default]
    Explore,
    Download,
    Plan,
    Compare,
    Forest,
}

impl StudioMode {
    pub const ALL: [Self; 5] = [
        Self::Explore,
        Self::Download,
        Self::Plan,
        Self::Compare,
        Self::Forest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Explore => "Explorar",
            Self::Download => "Descargar",
            Self::Plan => "Planificar",
            Self::Compare => "Comparar",
            Self::Forest => "Bosque",
        }
    }
}

struct CachedTex {
    sheet: Sheet,
    tex: TextureHandle,
    bytes: usize,
}

type TextureJob = JoinHandle<Result<(Sheet, egui::ColorImage), String>>;

/// Divide the cache between the visible sheets, including the mip pyramid.
/// The downloaded sheet keeps its original resolution for export and analysis.
fn sheet_limit(max_side: u32, visible: usize) -> u32 {
    let count = visible.clamp(1, MAX_TEX_SHEETS);
    let pixels = MAX_TEX_BYTES / count * 3 / 16;
    max_side.min(pixels.isqrt() as u32).max(1)
}

/// LRU texture cache. Only one large decode may be pending. Evicting a key
/// drops its private result, so a deleted sheet can never reappear.
#[derive(Default)]
struct SheetTextureCache {
    entries: HashMap<String, CachedTex>,
    order: VecDeque<String>,
    total_bytes: usize,
    inflight: Option<(String, TextureJob)>,
    failed: HashSet<String>,
}

impl SheetTextureCache {
    fn poll(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        let Some((_, job)) = &self.inflight else {
            return Ok(false);
        };
        if !job.is_finished() {
            return Ok(false);
        }
        let (key, job) = self.inflight.take().unwrap();
        let Ok(Ok((sheet, image))) = job.join() else {
            // Do not decode a corrupt file every frame. Reopening the studio,
            // deleting the sheet or downloading again allows a fresh attempt.
            self.failed.insert(key);
            return Err(t("Error de mapa").to_owned());
        };
        let bytes = (image.pixels().len() * 16).div_ceil(3);
        let opts = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        let tex = ctx.load_texture("studio-sheet", image, opts);
        self.insert(key, CachedTex { sheet, tex, bytes });
        Ok(true)
    }

    fn insert(&mut self, key: String, item: CachedTex) {
        if let Some(prev) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.bytes);
            self.order.retain(|k| k != &key);
        }
        while (self.entries.len() >= MAX_TEX_SHEETS
            || self.total_bytes + item.bytes > MAX_TEX_BYTES)
            && !self.order.is_empty()
        {
            if let Some(old) = self.order.pop_front() {
                if let Some(removed) = self.entries.remove(&old) {
                    self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
                }
            }
        }
        self.total_bytes += item.bytes;
        self.order.push_back(key.clone());
        self.entries.insert(key, item);
    }

    fn request(&mut self, sheet: &Sheet, root: &Path, limit: u32) {
        let key = sheet.cache_key();
        if let Some(entry) = self.entries.get(&key) {
            if entry.tex.resolution()[0] == sheet.width.clamp(256, atlas::PX_8K).min(limit) as usize
            {
                self.touch(&key);
                return;
            }
        }
        if self.inflight.is_some() || self.failed.contains(&key) {
            return;
        }
        let sheet = sheet.clone();
        let dir = root.to_path_buf();
        let job = std::thread::spawn(move || {
            let rgb = sheet.cached(&dir)?;
            Ok((sheet, map_preview(rgb, limit)))
        });
        self.inflight = Some((key, job));
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            if let Some(k) = self.order.remove(pos) {
                self.order.push_back(k);
            }
        }
    }

    fn get(&self, key: &str) -> Option<&CachedTex> {
        self.entries.get(key)
    }

    fn evict(&mut self, key: &str) {
        if self.inflight.as_ref().is_some_and(|(k, _)| k == key) {
            self.inflight = None;
        }
        self.failed.remove(key);
        if let Some(prev) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.bytes);
            self.order.retain(|k| k != key);
        }
    }
}

/// Estilo visual activo del mapa (cambio directo en 1 clic, estilo Apple Maps).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BaseStyle {
    #[default]
    Vector,
    Satellite,
    Aerial,
    Topo,
}

impl BaseStyle {
    pub const ALL: [Self; 4] = [Self::Vector, Self::Satellite, Self::Aerial, Self::Topo];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vector => "Mapa",
            Self::Satellite => Layer::Satellite.label(),
            Self::Aerial => "Ortofoto",
            Self::Topo => "Topo",
        }
    }

    pub fn layer(self) -> Option<Layer> {
        match self {
            Self::Vector => None,
            Self::Satellite => Some(Layer::Satellite),
            Self::Aerial => Some(Layer::Aerial),
            Self::Topo => Some(Layer::Topo),
        }
    }
}

type MosaicJob = (Arc<Transfer>, JoinHandle<Result<usize, String>>);
type QuickSheetJob = (Arc<Transfer>, JoinHandle<Result<Sheet, String>>);
type DemJob = (Arc<Transfer>, JoinHandle<Result<PathBuf, String>>);
type ReliefJob = JoinHandle<(u64, View, Result<image::RgbaImage, String>)>;
type ProfileJob = JoinHandle<Result<TerrainProfile, String>>;
struct DemPack {
    path: PathBuf,
    label: String,
}
struct ForestPreview {
    sheet: Sheet,
    cover: GreenCover,
    png: PathBuf,
    image: egui::ColorImage,
}
type ForestJob = JoinHandle<Result<ForestPreview, String>>;

struct VegetationLayer {
    sheet: Sheet,
    cover: GreenCover,
    png: PathBuf,
    texture: TextureHandle,
}

/// Estado completo del Estudio de Mapas a pantalla completa.
pub struct MapStudio {
    pub open: bool,
    pub mode: StudioMode,
    pub base_style: BaseStyle,
    pub dock_open: bool,
    pub show_mosaic: bool,
    pub show_relief: bool,
    pub relief_opacity: f32,
    pub split_x: f32,
    pub compare_a: Option<String>,
    pub compare_b: Option<String>,
    /// Búsqueda rápida de ciudad/lugar dentro del estudio.
    pub city_query: String,
    /// Descarga rápida de 1 clic para la capa activa desde el propio mapa.
    quick_job: Option<QuickSheetJob>,
    /// Cursor en WGS84 [lat, lon] para la barra de estado inferior.
    cursor_wgs: Option<Point>,
    /// Plan de misión activo (compartido con el minimapa del HUD).
    pub active_plan: MissionPlan,
    pub saved_plans: Vec<MissionPlan>,
    pending_plan: Option<plans::Change>,
    focus_plan: bool,
    plan_page: usize,
    pub default_wp_alt: f64,
    pub grid_spacing_m: f64,
    pub grid_heading_deg: f64,
    pub clearance_margin_m: f64,
    pub profile: TerrainProfile,
    profile_job: Option<ProfileJob>,
    profile_dirty: bool,
    profile_home: Option<Point>,
    pub plan_add_on_click: bool,
    pub confirm_mavlink_upload: bool,
    pub upload_rx: Option<mpsc::Receiver<Result<usize, String>>>,
    /// Mosaico multi-hoja
    pub mosaic_cell_span: f64,
    pub mosaic_plan: Option<MosaicPlan>,
    mosaic_job: Option<MosaicJob>,
    /// DEM local
    pub dem_zoom: u8,
    dem_job: Option<DemJob>,
    dem_store: Option<DemStore>,
    dem_packs: Vec<DemPack>,
    dem_active_idx: usize,
    dem_generation: u64,
    relief_tex: Option<(View, TextureHandle)>,
    relief_job: Option<ReliefJob>,
    /// Análisis forestal 1-clic
    forest_job: Option<ForestJob>,
    forest_result: Option<VegetationLayer>,
    /// Caché GPU LRU de hojas
    tex_cache: SheetTextureCache,
    /// Notificaciones locales del estudio
    pub note: String,
    pub error: String,
    confirm_delete: Option<String>,
    pad_prev_buttons: u16,
}

impl Default for MapStudio {
    fn default() -> Self {
        let initial_mode = if crate::preview_panel("map-compare") {
            StudioMode::Compare
        } else if crate::preview_panel("map-plan") {
            StudioMode::Plan
        } else if crate::preview_panel("map-forest") {
            StudioMode::Forest
        } else {
            StudioMode::Explore
        };
        let open = crate::preview_panel("map-full")
            || crate::preview_panel("map-compare")
            || crate::preview_panel("map-plan")
            || crate::preview_panel("map-forest");
        let saved_plans = MissionPlan::load_all(&cred::flights_dir());
        let active_plan = saved_plans
            .last()
            .cloned()
            .unwrap_or_else(|| MissionPlan::new(t("Misión 1"), Vec::new(), 5.0, 40.0));
        let maps_dir = cred::config_dir().join("maps");
        let dem_packs = list_dem_packs(&maps_dir);
        let last_dem = std::fs::read_to_string(maps_dir.join("active-dem.txt")).ok();
        let dem_active_idx = dem_packs
            .iter()
            .position(|p| p.path.file_name().and_then(|n| n.to_str()) == last_dem.as_deref())
            .unwrap_or_default();
        let dem_store = dem_packs
            .get(dem_active_idx)
            .and_then(|p| DemStore::open(&p.path).ok());
        Self {
            open,
            mode: initial_mode,
            base_style: BaseStyle::Vector,
            dock_open: true,
            show_mosaic: true,
            show_relief: false,
            relief_opacity: 0.45,
            split_x: 0.5,
            compare_a: None,
            compare_b: None,
            city_query: String::new(),
            quick_job: None,
            cursor_wgs: None,
            active_plan,
            saved_plans,
            pending_plan: None,
            plan_page: 0,
            focus_plan: crate::preview_panel("map-plan"),
            default_wp_alt: 35.0,
            grid_spacing_m: 40.0,
            grid_heading_deg: 0.0,
            clearance_margin_m: 15.0,
            profile: TerrainProfile::default(),
            profile_job: None,
            profile_dirty: true,
            profile_home: None,
            plan_add_on_click: true,
            confirm_mavlink_upload: false,
            upload_rx: None,
            mosaic_cell_span: 1500.0,
            mosaic_plan: None,
            mosaic_job: None,
            dem_zoom: 11,
            dem_job: None,
            dem_store,
            dem_packs,
            dem_active_idx,
            dem_generation: 0,
            relief_tex: None,
            relief_job: None,
            forest_job: None,
            forest_result: None,
            tex_cache: SheetTextureCache::default(),
            note: String::new(),
            error: String::new(),
            confirm_delete: None,
            pad_prev_buttons: 0,
        }
    }
}

impl Drop for MapStudio {
    fn drop(&mut self) {
        if let Some((tx, _)) = self.quick_job.take() {
            tx.cancel();
        }
        if let Some((tx, _)) = self.mosaic_job.take() {
            tx.cancel();
        }
        if let Some((tx, _)) = self.dem_job.take() {
            tx.cancel();
        }
    }
}

impl MapStudio {
    pub fn open_with(&mut self, mode: StudioMode) {
        self.open = true;
        self.tex_cache.failed.clear();
        self.mode = mode;
        self.dock_open = true;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.tex_cache.failed.clear();
    }

    /// Elevación MSL en (lat, lon) si hay DEM local cargado (incluyendo 0 m MSL en costa).
    pub fn elevation_m(&mut self, lat: f64, lon: f64) -> Option<f64> {
        let store = self.dem_store.as_mut()?;
        store.sample_elevation(lat, lon).filter(|e| e.is_finite())
    }

    fn invalidate_profile(&mut self) {
        self.profile = TerrainProfile::default();
        self.profile_dirty = true;
        self.confirm_mavlink_upload = false;
    }

    // One profile in flight. Drop outdated results and coalesce edits while
    // the worker is reading tiles. The UI only reads the single cursor sample.
    fn poll_profile(&mut self, home: Option<Point>) {
        if self.profile_home != home {
            self.profile_home = home;
            self.invalidate_profile();
        }
        if self
            .profile_job
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            let result = self.profile_job.take().unwrap().join();
            if !self.profile_dirty {
                match result {
                    Ok(Ok(profile)) => self.profile = profile,
                    _ => self.error = "No se pudo calcular el perfil".into(),
                }
            }
        }
        if !self.profile_dirty || self.profile_job.is_some() {
            return;
        }
        self.profile_dirty = false;
        let (Some(store), Some(first)) = (&self.dem_store, self.active_plan.waypoints.first())
        else {
            return;
        };
        let path = store.path().to_owned();
        let origin = home.unwrap_or([first.lat, first.lon]);
        let plan = self.active_plan.clone();
        let margin = self.clearance_margin_m;
        match std::thread::Builder::new()
            .name("cometa-terrain".into())
            .spawn(move || {
                let mut store = DemStore::open(&path)?;
                Ok(plan.terrain_profile(&mut store, origin, margin))
            }) {
            Ok(j) => self.profile_job = Some(j),
            Err(_) => self.error = "No se pudo calcular el perfil".into(),
        }
    }

    fn select_dem(&mut self, index: usize) {
        let Some(pack) = self.dem_packs.get(index) else {
            return;
        };
        self.dem_active_idx = index;
        // A repaired package can replace the active file at the very same path.
        self.dem_generation = self.dem_generation.wrapping_add(1);
        self.relief_tex = None;
        self.dem_store = match DemStore::open(&pack.path) {
            Ok(store) => {
                if let (Some(dir), Some(name)) = (
                    pack.path.parent(),
                    pack.path.file_name().and_then(|n| n.to_str()),
                ) {
                    if let Err(e) = cred::atomic_write_text(&dir.join("active-dem.txt"), name) {
                        self.error = e.to_string();
                    }
                }
                Some(store)
            }
            Err(e) => {
                self.error = e;
                self.show_relief = false;
                None
            }
        };
        self.invalidate_profile();
    }
}

/// Dibuja el Estudio de Mapas ocupando todo el `rect` disponible (100 % viewport).
pub fn show(app: &mut CometaApp, ctx: &egui::Context, rect: Rect) {
    let revisions = app.revisions.clone();
    let marks = crate::minimap::marks(app);
    let selected_mission = if app.missions.following {
        app.journal.live.clone().map(Arc::new)
    } else {
        app.missions.chosen.clone()
    };
    let home_fix: Option<[f64; 2]> = app
        .snapshot
        .home
        .filter(|h| h.homepoint_set && (h.lat != 0.0 || h.lon != 0.0))
        .map(|h| [h.lat, h.lon]);

    app.missions
        .map
        .offline
        .refresh_packs(&app.missions.map.root, &revisions);

    // Poll de trabajos en segundo plano del estudio y de atlas_ui::Map.
    poll_studio(app, ctx, home_fix);

    let dock_visible = app.map_studio.dock_open && rect.width() >= 640.0;
    let dock_w = if dock_visible {
        DOCK_W.min((rect.width() * 0.42).max(260.0))
    } else {
        0.0
    };
    let canvas_rect = Rect::from_min_max(
        rect.min,
        Pos2::new((rect.max.x - dock_w).max(rect.min.x + 200.0), rect.max.y),
    );

    egui::Area::new(egui::Id::unique("cometa-map-studio"))
        .fixed_pos(rect.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());

            // 1. Lienzo interactivo 100 % viewport (lado izquierdo / completo).
            draw_canvas(app, ui, canvas_rect, selected_mission.as_deref(), &marks);

            // 2. Píldora flotante superior izquierda estilo Apple Maps (1 sola fila limpia).
            let top_max = Rect::from_min_size(
                Pos2::new(canvas_rect.min.x + SPACE_3, canvas_rect.min.y + SPACE_3),
                Vec2::new((canvas_rect.width() - SPACE_3 * 2.0).max(200.0), 88.0),
            );
            draw_top_bar(app, ui, top_max);

            // 2b. Pila vertical flotante estilo Apple Maps (abajo a la derecha del lienzo).
            draw_floating_controls(app, ui, canvas_rect, selected_mission.as_deref(), &marks);

            // 2c. Selector de estilo de mapa en 1 clic (Mapa | Regional | Ortofoto | Topo | Relieve)
            // + carga rápida contextual si no hay caché en la vista actual.
            draw_style_switcher(app, ui, canvas_rect);

            // 3. Barra de estado inferior izquierda (WGS84, MSL, escala, resolución).
            draw_status_strip(app, ui, canvas_rect);

            // 3b. Navegación con mando (Legion Go) y leyenda contextual en el estudio.
            if let Some(pad) = app.controller.gamepad.read_full() {
                let input =
                    crate::pad_nav::decode_studio_pad(&pad, app.map_studio.pad_prev_buttons);
                app.map_studio.pad_prev_buttons = pad.buttons;
                if input.close {
                    app.map_studio.open = false;
                }
                if input.toggle_dock {
                    app.map_studio.dock_open = !app.map_studio.dock_open;
                }
                if input.prev_mode {
                    app.map_studio.mode =
                        crate::pad_nav::cycle_studio_mode(app.map_studio.mode, -1);
                }
                if input.next_mode {
                    app.map_studio.mode = crate::pad_nav::cycle_studio_mode(app.map_studio.mode, 1);
                }
                if input.pan_x.abs() > 0.0 || input.pan_y.abs() > 0.0 {
                    let step = app.missions.map.span * 0.025;
                    app.missions.map.center[0] = (app.missions.map.center[0] + input.pan_x * step)
                        .clamp(-WORLD / 2.0, WORLD / 2.0);
                    app.missions.map.center[1] = (app.missions.map.center[1] + input.pan_y * step)
                        .clamp(-WORLD / 2.0, WORLD / 2.0);
                }
                if input.zoom_delta.abs() > 0.0 {
                    let factor = 1.0 - input.zoom_delta * 0.04;
                    app.missions.map.span = (app.missions.map.span * factor).clamp(60.0, WORLD);
                }
                crate::pad_nav::draw_legend(
                    ui,
                    canvas_rect,
                    &[
                        ("LB/RB", "Modo"),
                        ("L", "Mover"),
                        ("R", "Zoom"),
                        ("Y", "Panel"),
                        ("B", "Cerrar"),
                    ],
                );
            }

            // 4. Dock lateral derecho (340 px, ScrollArea único).
            if dock_visible {
                let dock_rect =
                    Rect::from_min_max(Pos2::new(canvas_rect.max.x, rect.min.y), rect.max);
                draw_dock(
                    app,
                    ui,
                    dock_rect,
                    canvas_rect,
                    selected_mission.as_deref(),
                    home_fix,
                );
            }
        });

    // Atajos propios del estudio: Esc cierra, F11 / Shift+M ya lo conmuta app.rs.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.map_studio.open = false;
    }
}

fn poll_studio(app: &mut CometaApp, ctx: &egui::Context, home_fix: Option<[f64; 2]>) {
    let mut revised = false;
    if let Err(e) = app.map_studio.tex_cache.poll(ctx) {
        app.map_studio.error = e;
    }
    if let Some(result) = app.missions.map.poll_export(ctx) {
        match result {
            Ok(note) => {
                app.map_studio.note = note;
                app.map_studio.error.clear();
            }
            Err(e) => {
                app.map_studio.note.clear();
                app.map_studio.error = e;
            }
        }
    }

    if app
        .map_studio
        .quick_job
        .as_ref()
        .is_some_and(|(_, j)| j.is_finished())
    {
        if let Some((_, handle)) = app.map_studio.quick_job.take() {
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error cargando capa".into()))
            {
                Ok(sheet) => {
                    app.map_studio.error.clear();
                    app.map_studio.note =
                        format!("{} cargado y guardado sin conexión", t(sheet.layer.label()));
                    app.missions.map.reload_cache();
                    app.map_studio.tex_cache.evict(&sheet.cache_key());
                    revised = true;
                }
                Err(e) => {
                    app.map_studio.note.clear();
                    app.map_studio.error = e;
                }
            }
        }
    }

    if app
        .map_studio
        .mosaic_job
        .as_ref()
        .is_some_and(|(_, j)| j.is_finished())
    {
        if let Some((_, handle)) = app.map_studio.mosaic_job.take() {
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error descargando mosaico".into()))
            {
                Ok(count) => {
                    app.map_studio.error.clear();
                    app.map_studio.note = format!("Mosaico descargado: {count} hojas");
                    app.map_studio.tex_cache = SheetTextureCache::default();
                    app.missions.map.reload_cache();
                    revised = true;
                }
                Err(e) => {
                    app.map_studio.note.clear();
                    app.map_studio.error = e;
                }
            }
        }
    }

    if app
        .map_studio
        .dem_job
        .as_ref()
        .is_some_and(|(_, j)| j.is_finished())
    {
        if let Some((_, handle)) = app.map_studio.dem_job.take() {
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error descargando DEM".into()))
            {
                Ok(path) => {
                    app.map_studio.error.clear();
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("dem.pmtiles");
                    app.map_studio.note = format!("Relieve DEM guardado: {name}");
                    let maps_dir = app.missions.map.root.clone();
                    app.map_studio.dem_packs = list_dem_packs(&maps_dir);
                    if let Some(idx) = app
                        .map_studio
                        .dem_packs
                        .iter()
                        .position(|pack| pack.path == path)
                    {
                        app.map_studio.select_dem(idx);
                        app.map_studio.show_relief = app.map_studio.dem_store.is_some();
                    } else {
                        app.map_studio.error = "Paquete DEM no válido".into();
                    }
                    revised = true;
                }
                Err(e) => {
                    app.map_studio.note.clear();
                    app.map_studio.error = e;
                }
            }
        }
    }

    if app
        .map_studio
        .relief_job
        .as_ref()
        .is_some_and(JoinHandle::is_finished)
    {
        if let Some(handle) = app.map_studio.relief_job.take() {
            match handle.join() {
                Ok((generation, _, _)) if generation != app.map_studio.dem_generation => {}
                Ok((_, view, Ok(rgba))) => {
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let tex = ctx.load_texture(
                        "studio-dem-relief",
                        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                    app.map_studio.relief_tex = Some((view, tex));
                }
                _ => {
                    app.map_studio.error = "Paquete DEM no válido".into();
                    app.map_studio.show_relief = false;
                }
            }
        }
    }

    if app
        .map_studio
        .forest_job
        .as_ref()
        .is_some_and(JoinHandle::is_finished)
    {
        if let Some(handle) = app.map_studio.forest_job.take() {
            match handle
                .join()
                .unwrap_or_else(|_| Err("Error en análisis forestal".into()))
            {
                Ok(ForestPreview {
                    sheet,
                    cover,
                    png,
                    image,
                }) => {
                    let tex = ctx.load_texture("studio-exg", image, egui::TextureOptions::LINEAR);
                    app.map_studio.forest_result = Some(VegetationLayer {
                        sheet,
                        cover,
                        png,
                        texture: tex,
                    });
                    app.map_studio.error.clear();
                    app.map_studio.note.clear();
                }
                Err(e) => {
                    app.map_studio.note.clear();
                    app.map_studio.error = e;
                }
            }
        }
    }

    if let Some(rx) = &app.map_studio.upload_rx {
        if let Ok(res) = rx.try_recv() {
            app.map_studio.upload_rx = None;
            app.map_studio.confirm_mavlink_upload = false;
            match res {
                Ok(n) => {
                    app.map_studio.error.clear();
                    app.map_studio.note = format!("Misión subida al autopiloto: {n} waypoints");
                }
                Err(e) => {
                    app.map_studio.note.clear();
                    app.map_studio.error = e;
                }
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    app.map_studio.poll_profile(home_fix);
    if app.map_studio.profile_dirty
        || app.map_studio.profile_job.is_some()
        || app.map_studio.quick_job.is_some()
        || app.map_studio.mosaic_job.is_some()
        || app.map_studio.dem_job.is_some()
        || app.map_studio.relief_job.is_some()
        || app.map_studio.forest_job.is_some()
    {
        ctx.request_repaint_after(Duration::from_millis(80));
    }

    if revised {
        app.revisions.bump_maps();
        crate::minimap::revisions().bump_maps();
    }
}

fn draw_canvas(
    app: &mut CometaApp,
    ui: &mut Ui,
    rect: Rect,
    mission: Option<&Mission>,
    marks: &[(Point, String, Color32)],
) {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, G0);

    // Sincronizar span y centro con `app.missions.map`.
    let w = rect.width().max(1.0) as f64;
    let h = rect.height().max(1.0) as f64;
    if std::mem::take(&mut app.map_studio.focus_plan) {
        if let Some((center, span)) = plans::bounds(&app.map_studio.active_plan, w / h) {
            app.missions.map.center = center;
            app.missions.map.span = span;
            app.missions.map.frame_track = false;
            if app
                .missions
                .map
                .cached_sheets()
                .iter()
                .any(|sheet| sheet.layer == Layer::Aerial && sheet.inside(center))
            {
                app.map_studio.base_style = BaseStyle::Aerial;
            }
        }
    }
    let mut center = app.missions.map.center;
    let mut span = app.missions.map.span.clamp(60.0, WORLD);
    let m_per_px = span / w;

    // Interacción: pan con arrastre, zoom centrado en el cursor.
    let split_handle_x = rect.min.x + rect.width() * app.map_studio.split_x;
    let dragging_split = app.map_studio.mode == StudioMode::Compare
        && resp.dragged()
        && resp
            .interact_pointer_pos()
            .is_some_and(|p| (p.x - split_handle_x).abs() < 28.0);

    if dragging_split {
        if let Some(p) = resp.interact_pointer_pos() {
            app.map_studio.split_x = ((p.x - rect.min.x) / rect.width()).clamp(0.05, 0.95);
        }
    } else if resp.dragged() {
        let d = resp.drag_delta();
        center[0] = (center[0] - d.x as f64 * m_per_px).clamp(-WORLD / 2.0, WORLD / 2.0);
        center[1] = (center[1] + d.y as f64 * m_per_px).clamp(-WORLD / 2.0, WORLD / 2.0);
        app.missions.map.frame_track = false;
    }

    if resp.hovered() {
        let scroll = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = if scroll > 0.0 { 0.84 } else { 1.19 };
            if let Some(pos) = resp.hover_pos() {
                let before = screen_to_merc(pos, rect, center, span);
                span = (span * factor).clamp(60.0, WORLD);
                let after = screen_to_merc(pos, rect, center, span);
                center[0] += before[0] - after[0];
                center[1] += before[1] - after[1];
            } else {
                span = (span * factor).clamp(60.0, WORLD);
            }
            app.missions.map.frame_track = false;
        }
    }

    app.missions.map.center = center;
    app.missions.map.span = span;

    // Actualizar cursor WGS84 para la barra inferior.
    app.map_studio.cursor_wgs = resp.hover_pos().map(|pos| {
        let m = screen_to_merc(pos, rect, center, span);
        atlas::unproject(m)
    });

    // Clic en modo Planificar → añadir waypoint.
    if app.map_studio.mode == StudioMode::Plan
        && app.map_studio.pending_plan.is_none()
        && app.map_studio.plan_add_on_click
        && resp.clicked()
        && !dragging_split
    {
        if let Some(pos) = resp.interact_pointer_pos() {
            let m = screen_to_merc(pos, rect, center, span);
            let [lat, lon] = atlas::unproject(m);
            let alt_m = app.map_studio.default_wp_alt;
            if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
                app.map_studio.error = "Fuera de cobertura".into();
            } else if app.map_studio.active_plan.waypoints.len() < mission_plan::MAX_WAYPOINTS {
                app.map_studio.active_plan.waypoints.push(Waypoint {
                    lat,
                    lon,
                    alt_m,
                    hold_s: 0.0,
                    photo: false,
                });
                app.map_studio.invalidate_profile();
            } else {
                app.map_studio.error = "Se ha alcanzado el límite de puntos".into();
            }
        }
    }

    let area = Area::from_view(center, span, span * h / w);

    // 1. Capa base vectorial offline.
    let view = View {
        center,
        span,
        width: (rect.width() * ui.ctx().pixels_per_point())
            .round()
            .clamp(64.0, 4096.0) as u32,
        height: (rect.height() * ui.ctx().pixels_per_point())
            .round()
            .clamp(64.0, 2560.0) as u32,
    };
    let screen_fn = |pt: Point| merc_to_screen(pt, rect, center, span);
    app.missions
        .map
        .offline
        .paint(ui, rect, view, &screen_fn, true);

    // 2. Ortofotos cacheadas (modo normal mosaico vs modo Comparar A/B).
    let root = app.missions.map.root.clone();
    let all_sheets = app.missions.map.cached_sheets().to_vec();
    if app.map_studio.mode == StudioMode::Compare {
        paint_compare_sheets(
            &mut app.map_studio,
            &all_sheets,
            &root,
            &painter,
            rect,
            center,
            span,
        );
    } else if app.map_studio.show_mosaic {
        if let Some(active_layer) = app.map_studio.base_style.layer() {
            let mut visible: Vec<&Sheet> = mosaic::sheets_intersecting(&all_sheets, area)
                .into_iter()
                .filter(|s| s.layer == active_layer)
                .collect();
            // Más gruesa primero, más nítida encima.
            visible.sort_by(|a, b| b.resolution_m_per_px().total_cmp(&a.resolution_m_per_px()));
            let limit = sheet_limit(preview_limit(ui.ctx()), visible.len());
            for sheet in visible.iter().rev().take(MAX_TEX_SHEETS).rev() {
                app.map_studio.tex_cache.request(sheet, &root, limit);
                if let Some(entry) = app.map_studio.tex_cache.get(&sheet.cache_key()) {
                    paint_sheet(
                        &painter,
                        rect,
                        center,
                        span,
                        &entry.sheet,
                        &entry.tex,
                        Color32::WHITE,
                    );
                }
            }
        }
    }

    if app.map_studio.tex_cache.inflight.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }

    // 3. Relieve DEM hillshade opcional.
    if app.map_studio.show_relief {
        if let Some(dem_path) = app
            .map_studio
            .dem_store
            .as_ref()
            .map(|s| s.path().to_owned())
        {
            let need_render = app.map_studio.relief_tex.as_ref().is_none_or(|(v, _)| {
                (v.height as f64 / v.width as f64 - view.height as f64 / view.width as f64).abs()
                    > 0.01
                    || (v.span - view.span).abs() > view.span * 0.05
                    || (v.center[0] - view.center[0]).abs() > view.span * 0.1
                    || (v.center[1] - view.center[1]).abs() > view.span * 0.1
            });
            if need_render && app.map_studio.relief_job.is_none() {
                let ratio = (view.width as f64 / 1024.)
                    .max(view.height as f64 / 768.)
                    .max(1.);
                let rview = View {
                    width: (view.width as f64 / ratio).round().max(1.) as u32,
                    height: (view.height as f64 / ratio).round().max(1.) as u32,
                    ..view
                };
                let generation = app.map_studio.dem_generation;
                app.map_studio.relief_job = Some(std::thread::spawn(move || {
                    let res = DemStore::open(&dem_path)
                        .and_then(|mut s| dem::render_relief(&rview, &mut s));
                    (generation, rview, res)
                }));
            }
            if let Some((rv, tex)) = &app.map_studio.relief_tex {
                let half_w = rv.span / 2.0;
                let half_h = rv.span * (rv.height as f64 / rv.width.max(1) as f64) / 2.0;
                let p0 = merc_to_screen(
                    [rv.center[0] - half_w, rv.center[1] + half_h],
                    rect,
                    center,
                    span,
                );
                let p1 = merc_to_screen(
                    [rv.center[0] + half_w, rv.center[1] - half_h],
                    rect,
                    center,
                    span,
                );
                let tint = Color32::from_white_alpha((app.map_studio.relief_opacity * 255.0) as u8);
                painter.image(
                    tex.id(),
                    Rect::from_two_pos(p0, p1),
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    tint,
                );
            }
        }
    }

    // 4. Overlay forestal si hay análisis activo en modo Bosque.
    if app.map_studio.mode == StudioMode::Forest {
        if let Some(result) = &app.map_studio.forest_result {
            paint_sheet(
                &painter,
                rect,
                center,
                span,
                &result.sheet,
                &result.texture,
                Color32::WHITE,
            );
        }
    }

    // 5. Vista previa de rejilla de mosaico planificado (modo Descargar).
    if app.map_studio.mode == StudioMode::Download {
        if let Some(plan) = &app.map_studio.mosaic_plan {
            for s in &plan.sheets {
                let half = s.span / 2.0;
                let p0 =
                    merc_to_screen([s.center[0] - half, s.center[1] + half], rect, center, span);
                let p1 =
                    merc_to_screen([s.center[0] + half, s.center[1] - half], rect, center, span);
                painter.rect_stroke(
                    Rect::from_two_pos(p0, p1),
                    CornerRadius::ZERO,
                    Stroke::new(1.0, AMB),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    // 6. Trayectoria de la misión seleccionada.
    if let Some(m) = mission {
        for segment in m.segments() {
            let pts: Vec<_> = segment
                .into_iter()
                .map(|gps| merc_to_screen(atlas::project(gps), rect, center, span))
                .collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts, Stroke::new(2., GRN)));
            }
        }
    }

    // 7. Ruta del planificador de misiones (waypoints + avisos de despeje).
    if !app.map_studio.active_plan.waypoints.is_empty() {
        let wp_pts: Vec<Pos2> = app
            .map_studio
            .active_plan
            .waypoints
            .iter()
            .map(|wp| merc_to_screen(atlas::project([wp.lat, wp.lon]), rect, center, span))
            .collect();
        if wp_pts.len() >= 2 {
            painter.add(egui::Shape::line(wp_pts.clone(), Stroke::new(2.0, ACCENT)));
        }
        let warn_idx: HashSet<usize> = app
            .map_studio
            .profile
            .warnings
            .iter()
            .map(|w| w.index)
            .collect();
        for (i, p) in wp_pts.iter().enumerate() {
            if !rect.contains(*p) {
                continue;
            }
            let color = if warn_idx.contains(&i) { RED } else { ACCENT };
            painter.circle_filled(*p, 9.0, G0);
            painter.circle_stroke(*p, 9.0, Stroke::new(2.0, color));
            painter.text(
                *p,
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                mono(FONT_LABEL),
                color,
            );
        }
    }

    // 8. Marcadores en vivo (dron, piloto, despegue) con separación anti-solape.
    let mut placed_labels: Vec<Rect> = Vec::new();
    for (pt, label, color) in marks {
        let pos = merc_to_screen(atlas::project(*pt), rect, center, span);
        if rect.contains(pos) {
            painter.circle_filled(pos, 6.0, *color);
            painter.circle_stroke(pos, 6.0, Stroke::new(1.5, G0));
            let galley = painter.layout_no_wrap(label.clone(), head(FONT_SMALL), *color);
            let pad = Vec2::new(5.0, 2.0);
            let mut box_r = Rect::from_min_size(
                pos + Vec2::new(10.0, -galley.size().y * 0.5 - pad.y),
                galley.size() + pad * 2.0,
            );
            while placed_labels.iter().any(|b| b.intersects(box_r)) {
                box_r = box_r.translate(Vec2::new(0.0, -(galley.size().y + pad.y * 2.0 + 3.0)));
            }
            placed_labels.push(box_r);
            painter.rect_filled(box_r, CornerRadius::same(RADIUS_SM), HUD_PANEL);
            painter.galley(box_r.min + pad, galley, *color);
        }
    }
    if app.map_studio.mode == StudioMode::Explore {
        if let Some(cursor) = app.missions.replay_cursor() {
            cursor.paint(&painter, rect, center, span);
        }
    }
}

fn paint_compare_sheets(
    studio: &mut MapStudio,
    all_sheets: &[Sheet],
    root: &Path,
    painter: &egui::Painter,
    rect: Rect,
    center: Point,
    span: f64,
) {
    // Auto-selección inicial de 2 hojas si hay al menos 2 cacheadas.
    if studio.compare_a.is_none() && !all_sheets.is_empty() {
        studio.compare_a = Some(all_sheets[0].cache_key());
    }
    if studio.compare_b.is_none() && all_sheets.len() >= 2 {
        studio.compare_b = Some(all_sheets[1].cache_key());
    }
    let sheet_a = studio
        .compare_a
        .as_deref()
        .and_then(|k| all_sheets.iter().find(|s| s.cache_key() == k));
    let sheet_b = studio
        .compare_b
        .as_deref()
        .and_then(|k| all_sheets.iter().find(|s| s.cache_key() == k));

    let split_px = rect.min.x + rect.width() * studio.split_x;
    let left_clip = Rect::from_min_max(rect.min, Pos2::new(split_px, rect.max.y));
    let right_clip = Rect::from_min_max(Pos2::new(split_px, rect.min.y), rect.max);

    let limit = sheet_limit(preview_limit(painter.ctx()), 2);
    if let Some(sa) = sheet_a {
        studio.tex_cache.request(sa, root, limit);
        if let Some(entry) = studio.tex_cache.get(&sa.cache_key()) {
            let lp = painter.with_clip_rect(left_clip);
            paint_sheet(
                &lp,
                rect,
                center,
                span,
                &entry.sheet,
                &entry.tex,
                Color32::WHITE,
            );
        }
    }
    if let Some(sb) = sheet_b {
        studio.tex_cache.request(sb, root, limit);
        if let Some(entry) = studio.tex_cache.get(&sb.cache_key()) {
            let rp = painter.with_clip_rect(right_clip);
            paint_sheet(
                &rp,
                rect,
                center,
                span,
                &entry.sheet,
                &entry.tex,
                Color32::WHITE,
            );
        }
    }

    // Divisor vertical de cortina A/B + tirador central.
    painter.line_segment(
        [
            Pos2::new(split_px, rect.min.y),
            Pos2::new(split_px, rect.max.y),
        ],
        Stroke::new(2.0, ACCENT),
    );
    let handle_c = Pos2::new(split_px, rect.center().y);
    painter.circle_filled(handle_c, 16.0, HUD_PANEL);
    painter.circle_stroke(handle_c, 16.0, Stroke::new(1.5, ACCENT));
    painter.text(
        handle_c,
        Align2::CENTER_CENTER,
        "◀ ▶",
        mono(FONT_LABEL),
        HUD_TXT,
    );
}

fn paint_sheet(
    painter: &egui::Painter,
    rect: Rect,
    center: Point,
    span: f64,
    sheet: &Sheet,
    tex: &TextureHandle,
    tint: Color32,
) {
    let half = sheet.span / 2.0;
    let p0 = merc_to_screen(
        [sheet.center[0] - half, sheet.center[1] + half],
        rect,
        center,
        span,
    );
    let p1 = merc_to_screen(
        [sheet.center[0] + half, sheet.center[1] - half],
        rect,
        center,
        span,
    );
    painter.image(
        tex.id(),
        Rect::from_two_pos(p0, p1),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

fn draw_top_bar(app: &mut CometaApp, ui: &mut Ui, rect: Rect) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        egui::Frame::new()
            .fill(HUD_PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(RADIUS_PANEL))
            .inner_margin(egui::Margin::symmetric(SPACE_2 as i8, SPACE_1 as i8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    if widgets::toolbar_button(ui, "←", Kind::Ghost, true)
                        .on_hover_text(t("Cerrar Estudio de mapas (Esc)"))
                        .clicked()
                    {
                        app.map_studio.open = false;
                    }
                    for mode in StudioMode::ALL {
                        let kind = if app.map_studio.mode == mode {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        };
                        if widgets::pill_button(ui, mode.label(), kind, true).clicked() {
                            app.map_studio.mode = mode;
                            app.map_studio.dock_open = true;
                        }
                    }
                });
            });
    });
}

/// Selector de estilo de mapa en 1 clic (Mapa | Regional | Ortofoto | Topo | Relieve),
/// estilo Apple Maps, situado abajo-centro del lienzo sin tapar el mapa.
/// Cuando el estilo elegido es regional/ortofoto/topo y no hay hoja cacheada en el
/// centro actual, muestra justo encima un botón de 1 clic para acercar o cargar 4K.
fn style_bar(canvas: Rect, needed: f32, height: f32) -> Rect {
    let right = canvas.right() - 78.;
    let left = canvas.left() + SPACE_3;
    let width = needed.min((right - left).max(0.));
    // Reserve room for the coordinate readout, including the optional MSL
    // value. On a handheld put the entire selector above that readout.
    let stacked = right - left < width + STATUS_WIDTH + SPACE_2;
    let min_x = if stacked {
        left
    } else {
        left + STATUS_WIDTH + SPACE_2
    };
    let y = canvas.bottom() - SPACE_3 - height - if stacked { STATUS_HEIGHT + SPACE_2 } else { 0. };
    Rect::from_min_size(
        egui::pos2((min_x + right - width) * 0.5, y),
        Vec2::new(width, height),
    )
}
const STATUS_WIDTH: f32 = 360.;
const STATUS_HEIGHT: f32 = 30.;

fn draw_style_switcher(app: &mut CometaApp, ui: &mut Ui, canvas_rect: Rect) {
    let pill_h = CONTROL_H_SM + SPACE_1 * 2.0 + 2.0;
    // Mide el ancho exacto de los 5 botones traducidos para que nunca parta en
    // dos filas ni se recorte en idiomas más largos (EN/DE/FR/RU).
    let painter = ui.painter_at(canvas_rect);
    let spacing = ui.spacing().item_spacing.x.max(SPACE_2);
    let labels = [
        BaseStyle::Vector.label(),
        BaseStyle::Satellite.label(),
        BaseStyle::Aerial.label(),
        BaseStyle::Topo.label(),
        "Relieve",
    ];
    let needed_w: f32 = labels
        .iter()
        .map(|lbl| {
            let tw = painter
                .layout_no_wrap(t(lbl).to_string(), medium(FONT_SMALL), HUD_TXT)
                .size()
                .x;
            tw + SPACE_3 * 2.0 + 8.0
        })
        .sum::<f32>()
        + spacing * (labels.len().saturating_sub(1) as f32)
        + SPACE_2 * 2.0
        + 12.0;
    let bar_rect = style_bar(canvas_rect, needed_w, pill_h);
    let bar_w = bar_rect.width();
    let y_bottom = bar_rect.top();

    // Píldora de acción rápida si el estilo elegido no está en caché en esta zona.
    if let Some(layer) = app.map_studio.base_style.layer() {
        let center = app.missions.map.center;
        let span = app.missions.map.span;
        let has_here = app
            .missions
            .map
            .cached_sheets()
            .iter()
            .any(|s| s.layer == layer && s.inside(center));
        if !has_here || app.map_studio.quick_job.is_some() {
            let prompt_w = bar_w.min(340.0);
            let prompt_rect = Rect::from_min_size(
                Pos2::new(
                    bar_rect.center().x - prompt_w * 0.5,
                    y_bottom - pill_h - SPACE_2,
                ),
                Vec2::new(prompt_w, pill_h),
            );
            ui.scope_builder(UiBuilder::new().max_rect(prompt_rect), |ui| {
                egui::Frame::new()
                    .fill(HUD_PANEL)
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(CornerRadius::same(RADIUS_PANEL))
                    .inner_margin(egui::Margin::symmetric(SPACE_2 as i8, SPACE_1 as i8))
                    .show(ui, |ui| {
                        if let Some((tx, _)) = &app.map_studio.quick_job {
                            let tx = tx.clone();
                            offline::progress(ui, &tx);
                        } else if span > layer.max_span() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                                ui.label(
                                    RichText::new(crate::i18n::text(format!(
                                        "Acerca para ver {}",
                                        t(layer.label())
                                    )))
                                    .font(proportional(FONT_SMALL))
                                    .color(HUD_TXT),
                                );
                                if widgets::pill_button(ui, "Acercar", Kind::Primary, true)
                                    .clicked()
                                {
                                    app.missions.map.span = layer.span();
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                                ui.label(
                                    RichText::new(crate::i18n::text(format!(
                                        "Sin {} aquí",
                                        t(layer.label())
                                    )))
                                    .font(proportional(FONT_SMALL))
                                    .color(HUD_MUT),
                                );
                                if widgets::pill_button(ui, "Cargar 4K", Kind::Primary, true)
                                    .clicked()
                                {
                                    let req_span = span.clamp(layer.min_span(), layer.max_span());
                                    let sheet = Sheet::from_center(
                                        layer,
                                        center,
                                        req_span,
                                        layer.default_px(),
                                        layer.default_format(),
                                    );
                                    let root = app.missions.map.root.clone();
                                    let tx = Arc::new(Transfer::default());
                                    let job_tx = tx.clone();
                                    let handle = std::thread::spawn(move || {
                                        let rt = cometa_core::runtime::io()?;
                                        rt.block_on(sheet.fetch_with(&root, Some(&job_tx)))?;
                                        Ok(sheet)
                                    });
                                    app.map_studio.quick_job = Some((tx, handle));
                                }
                            });
                        }
                    });
            });
        }
    }

    ui.scope_builder(UiBuilder::new().max_rect(bar_rect), |ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        egui::Frame::new()
            .fill(HUD_PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(RADIUS_PANEL))
            .inner_margin(egui::Margin::symmetric(SPACE_2 as i8, SPACE_1 as i8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                    for style in BaseStyle::ALL {
                        let kind = if app.map_studio.base_style == style {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        };
                        if widgets::pill_button(ui, style.label(), kind, true).clicked() {
                            app.map_studio.base_style = style;
                            if let Some(layer) = style.layer() {
                                app.missions.map.select_layer(layer);
                                app.map_studio.show_mosaic = true;
                            }
                        }
                    }
                    let relief_kind = if app.map_studio.show_relief {
                        Kind::Selected
                    } else {
                        Kind::Ghost
                    };
                    if widgets::pill_button(ui, "Relieve", relief_kind, true).clicked() {
                        if app.map_studio.dem_packs.is_empty() {
                            app.map_studio.mode = StudioMode::Download;
                            app.map_studio.dock_open = true;
                            app.map_studio.note =
                                "Descarga un paquete DEM de esta zona para activar el relieve."
                                    .into();
                        } else {
                            app.map_studio.show_relief = !app.map_studio.show_relief;
                        }
                    }
                });
            });
    });
}

/// Pila vertical flotante estilo Apple Maps en la esquina inferior derecha del lienzo.
fn draw_floating_controls(
    app: &mut CometaApp,
    ui: &mut Ui,
    canvas_rect: Rect,
    mission: Option<&Mission>,
    marks: &[(Point, String, Color32)],
) {
    let has_center =
        !marks.is_empty() || mission.is_some_and(|m| crate::report::bounds(m).is_some());
    let btn_count = if has_center { 4.0 } else { 3.0 };
    let stack_w = 58.0;
    let stack_h = btn_count * CONTROL_H_SM + (btn_count - 1.0) * SPACE_1 + SPACE_1 * 2.0 + 4.0;
    let stack_rect = Rect::from_min_size(
        Pos2::new(
            canvas_rect.max.x - stack_w - SPACE_3,
            canvas_rect.max.y - stack_h - SPACE_3,
        ),
        Vec2::new(stack_w, stack_h),
    );
    ui.scope_builder(UiBuilder::new().max_rect(stack_rect), |ui| {
        egui::Frame::new()
            .fill(HUD_PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(RADIUS_PANEL))
            .inner_margin(egui::Margin::same(SPACE_1 as i8))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_1;
                    if widgets::pill_button_sized(ui, "+", Kind::Ghost, CONTROL_H_SM, true)
                        .on_hover_text(t("Acercar"))
                        .clicked()
                    {
                        app.missions.map.span = (app.missions.map.span / 1.5).max(60.0);
                    }
                    if widgets::pill_button_sized(ui, "−", Kind::Ghost, CONTROL_H_SM, true)
                        .on_hover_text(t("Alejar"))
                        .clicked()
                    {
                        app.missions.map.span = (app.missions.map.span * 1.5).min(WORLD);
                    }
                    if !marks.is_empty()
                        && widgets::pill_button_sized(ui, "●", Kind::Ghost, CONTROL_H_SM, true)
                            .on_hover_text(t("Ir al dron"))
                            .clicked()
                    {
                        app.missions.map.center = atlas::project(marks[0].0);
                        app.missions.map.span = 800.0;
                    } else if let Some(m) = mission.filter(|m| crate::report::bounds(m).is_some()) {
                        if widgets::pill_button_sized(ui, "●", Kind::Ghost, CONTROL_H_SM, true)
                            .on_hover_text(t("Encuadrar ruta"))
                            .clicked()
                        {
                            app.missions.map.fit(m);
                        }
                    }
                    let panel_icon = if app.map_studio.dock_open {
                        "›"
                    } else {
                        "‹"
                    };
                    if widgets::pill_button_sized(ui, panel_icon, Kind::Ghost, CONTROL_H_SM, true)
                        .on_hover_text(t("Mostrar u ocultar panel"))
                        .clicked()
                    {
                        app.map_studio.dock_open = !app.map_studio.dock_open;
                    }
                });
            });
    });
}

fn draw_status_strip(app: &mut CometaApp, ui: &mut Ui, canvas_rect: Rect) {
    let coords_text = if let Some([lat, lon]) = app.map_studio.cursor_wgs {
        if let Some(msl) = app.map_studio.elevation_m(lat, lon) {
            format!("{lat:.5}, {lon:.5}  ·  {msl:.0} m MSL")
        } else {
            format!("{lat:.5}, {lon:.5}")
        }
    } else {
        let [lat, lon] = atlas::unproject(app.missions.map.center);
        format!("{lat:.5}, {lon:.5}")
    };

    let m_per_px = app.missions.map.span / canvas_rect.width().max(1.0) as f64;
    let bar_m = nice_scale_m(m_per_px * 80.0);
    let scale_label = if bar_m >= 1000.0 {
        format!("{:.1} km", bar_m / 1000.0)
    } else {
        format!("{bar_m:.0} m")
    };
    let text = format!("{coords_text}  ·  {scale_label}");
    let painter = ui.painter_at(canvas_rect);
    let max_w = STATUS_WIDTH.min((canvas_rect.width() - 88.).max(60.));
    let shown = elide(ui, &text, &mono(FONT_MONO_DATA), max_w - SPACE_3 * 2.);
    let galley = painter.layout_no_wrap(shown, mono(FONT_MONO_DATA), HUD_TXT);
    let strip_h = STATUS_HEIGHT;
    let strip_w = galley.size().x + SPACE_3 * 2.;
    let strip_rect = Rect::from_min_size(
        Pos2::new(
            canvas_rect.min.x + SPACE_3,
            canvas_rect.max.y - strip_h - SPACE_3,
        ),
        Vec2::new(strip_w, strip_h),
    );
    ui.interact(
        strip_rect,
        ui.scope_id().with("status-location"),
        Sense::click(),
    )
    .on_hover_text(text);
    painter.rect(
        strip_rect,
        CornerRadius::same(RADIUS),
        HUD_PANEL,
        Stroke::new(1.0, EDGE),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            strip_rect.min.x + SPACE_3,
            strip_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        HUD_TXT,
    );
}

fn draw_dock(
    app: &mut CometaApp,
    ui: &mut Ui,
    dock_rect: Rect,
    canvas_rect: Rect,
    mission: Option<&Mission>,
    home_fix: Option<[f64; 2]>,
) {
    let painter = ui.painter_at(dock_rect);
    painter.rect_filled(dock_rect, CornerRadius::ZERO, G1);
    painter.line_segment(
        [dock_rect.left_top(), dock_rect.left_bottom()],
        Stroke::new(1.0, G2),
    );

    ui.scope_builder(
        UiBuilder::new().max_rect(dock_rect.shrink2(Vec2::new(SPACE_3, SPACE_3))),
        |ui| {
            ScrollArea::vertical()
                .id_salt("map-studio-dock")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_2;
                    if app.missions.map.is_exporting() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t("Exportando…"));
                        });
                    }
                    if !app.map_studio.note.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::text(&app.map_studio.note))
                                .font(proportional(FONT_SMALL))
                                .color(GRN),
                        );
                    }
                    if !app.map_studio.error.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::text(&app.map_studio.error))
                                .font(proportional(FONT_SMALL))
                                .color(AMB),
                        );
                    }
                    match app.map_studio.mode {
                        StudioMode::Explore => dock_explore(app, ui),
                        StudioMode::Download => dock_download(app, ui, canvas_rect, mission),
                        StudioMode::Plan => dock_plan(app, ui, canvas_rect, home_fix),
                        StudioMode::Compare => dock_compare(app, ui),
                        StudioMode::Forest => dock_forest(app, ui),
                    }
                });
        },
    );
}

fn dock_explore(app: &mut CometaApp, ui: &mut Ui) {
    app.missions.replay_controls(ui);
    ui.label(
        RichText::new(t("Buscar lugar"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    widgets::text_field(
        ui,
        &mut app.map_studio.city_query,
        "Buscar ciudad o zona…",
        f32::INFINITY,
    );
    if !app.map_studio.city_query.trim().is_empty() {
        let matches = cartography::search(&app.map_studio.city_query);
        for (name, xy, place_span) in matches.into_iter().take(6) {
            if widgets::selectable_row(ui, &name, false, false, true).clicked() {
                app.missions.map.center = xy;
                app.missions.map.span = place_span.max(6_000.0);
                app.map_studio.city_query.clear();
            }
        }
    }
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new(t("Capas y ortofotos locales"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    if let Some(on) = widgets::switch(
        ui,
        "Mosaico ortofoto",
        "Compone automáticamente las hojas descargadas visibles.",
        app.map_studio.show_mosaic,
    ) {
        app.map_studio.show_mosaic = on;
    }
    if let Some(on) = widgets::switch(
        ui,
        "Relieve DEM",
        "Sombreado topográfico desde los paquetes de elevación locales.",
        app.map_studio.show_relief,
    ) {
        app.map_studio.show_relief = on;
    }
    if app.map_studio.show_relief {
        dem_picker(&mut app.map_studio, ui);
        ui.add(
            egui::Slider::new(&mut app.map_studio.relief_opacity, 0.1..=0.9)
                .text(t("Opacidad relieve")),
        );
    }

    let sheets = app.missions.map.cached_sheets().to_vec();
    ui.add_space(SPACE_2);
    ui.label(
        RichText::new(format!("{} ({})", t("Hojas guardadas"), sheets.len()))
            .font(head(FONT_SMALL))
            .color(MUT),
    );
    if sheets.is_empty() {
        ui.label(
            RichText::new(t("Aún no hay hojas descargadas. Usa la pestaña Descargar."))
                .font(proportional(FONT_SMALL))
                .color(DIM),
        );
        return;
    }

    for s in sheets {
        let key = s.cache_key();
        let res = s.resolution_m_per_px();
        let res_txt = if res < 1.0 {
            format!("{:.0} cm/px", res * 100.0)
        } else {
            format!("{res:.1} m/px")
        };
        widgets::card(ui, G3, G2, |ui| {
            ui.label(
                RichText::new(format!(
                    "{} · {} px · {res_txt}",
                    t(s.layer.label()),
                    s.width
                ))
                .font(head(FONT_SMALL))
                .color(TXT),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(ui, "Centrar", Kind::Normal, true).clicked() {
                    app.missions.map.center = s.center;
                    app.missions.map.span = s.span * 1.15;
                }
                if widgets::pill_button(
                    ui,
                    "Exportar",
                    Kind::Ghost,
                    !app.missions.map.is_exporting(),
                )
                .clicked()
                {
                    app.missions
                        .map
                        .export_sheet_to_disk(&s, s.effective_format());
                    app.map_studio.error.clear();
                    app.map_studio.note.clear();
                }
                if app.map_studio.confirm_delete.as_deref() == Some(&key) {
                    if widgets::pill_button(ui, "Confirmar borrado", Kind::Danger, true).clicked() {
                        if let Err(e) = app.missions.map.remove_saved_sheet(&s) {
                            app.map_studio.error = e;
                        } else {
                            app.map_studio.tex_cache.evict(&key);
                            app.revisions.bump_maps();
                            app.map_studio.note = "Hoja eliminada".into();
                        }
                        app.map_studio.confirm_delete = None;
                    }
                } else if widgets::pill_button(ui, "Borrar", Kind::Ghost, true).clicked() {
                    app.map_studio.confirm_delete = Some(key.clone());
                }
            });
        });
    }
}

fn dock_download(app: &mut CometaApp, ui: &mut Ui, canvas_rect: Rect, mission: Option<&Mission>) {
    ui.label(
        RichText::new(t("Descargador 4K / 8K y Mosaicos"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    let cur_layer = app.missions.map.selected_layer();
    egui::ComboBox::from_id_salt("studio-dl-layer")
        .selected_text(RichText::new(t(cur_layer.label())).font(medium(FONT_SMALL)))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for layer in Layer::ALL {
                if ui
                    .selectable_label(cur_layer == layer, t(layer.label()))
                    .clicked()
                {
                    app.missions.map.set_layer_choice(layer);
                }
            }
        });
    let cur_px = app.missions.map.selected_px();
    let cur_fmt = app.missions.map.selected_format();
    let px_label = |px: u32| match px {
        atlas::PX => "Estándar · 1K (1280 px)",
        atlas::PX_2K => "Alta · 2K (2048 px)",
        atlas::PX_4K => "Ultra · 4K (4096 px)",
        _ => "Mosaico · 8K cosido (8192 px)",
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        egui::ComboBox::from_id_salt("studio-dl-res")
            .selected_text(RichText::new(t(px_label(cur_px))).font(mono(FONT_SMALL)))
            .width((ui.available_width() - 96.0).max(140.0))
            .show_ui(ui, |ui| {
                for px in [atlas::PX, atlas::PX_2K, atlas::PX_4K, atlas::PX_8K] {
                    if ui.selectable_label(cur_px == px, t(px_label(px))).clicked() {
                        app.missions.map.set_px_choice(px);
                    }
                }
            });
        egui::ComboBox::from_id_salt("studio-dl-fmt")
            .selected_text(RichText::new(cur_fmt.label()).font(mono(FONT_SMALL)))
            .width(84.0)
            .show_ui(ui, |ui| {
                for fmt in [SheetFormat::Jpeg, SheetFormat::Png] {
                    if ui.selectable_label(cur_fmt == fmt, fmt.label()).clicked() {
                        app.missions.map.set_format_choice(fmt);
                    }
                }
            });
    });

    let w = canvas_rect.width().max(1.0) as f64;
    let h = canvas_rect.height().max(1.0) as f64;
    let area = Area::from_view(
        app.missions.map.center,
        app.missions.map.span,
        app.missions.map.span * h / w,
    );

    if let Some((tx, _)) = &app.map_studio.mosaic_job {
        let tx = tx.clone();
        offline::progress(ui, &tx);
    }

    widgets::card(ui, G3, G2, |ui| {
        ui.label(
            RichText::new(t("Plan de mosaico multi-hoja"))
                .font(head(FONT_SMALL))
                .color(TXT),
        );
        ui.add(
            egui::Slider::new(&mut app.map_studio.mosaic_cell_span, 250.0..=10_000.0)
                .logarithmic(true)
                .text(t("Celda (m)")),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "Planificar área visible", Kind::Normal, true).clicked() {
                let res = mosaic::plan_area(
                    area,
                    app.missions.map.selected_layer(),
                    app.map_studio.mosaic_cell_span,
                    app.missions.map.selected_px(),
                    app.missions.map.selected_format(),
                    &app.missions.map.root,
                );
                match res {
                    Ok(plan) => {
                        app.map_studio.error.clear();
                        app.map_studio.mosaic_plan = Some(plan);
                    }
                    Err(e) => app.map_studio.error = e,
                }
            }
            let route_pts: Vec<Point> = if !app.map_studio.active_plan.waypoints.is_empty() {
                app.map_studio
                    .active_plan
                    .waypoints
                    .iter()
                    .map(|w| [w.lat, w.lon])
                    .collect()
            } else if let Some(m) = mission {
                m.samples.iter().filter_map(|p| p.gps).collect()
            } else {
                Vec::new()
            };
            if route_pts.len() >= 2
                && widgets::pill_button(ui, "Corredor de ruta", Kind::Normal, true).clicked()
            {
                let res = mosaic::plan_corridor(
                    &route_pts,
                    300.0,
                    app.missions.map.selected_layer(),
                    app.map_studio.mosaic_cell_span,
                    app.missions.map.selected_px(),
                    app.missions.map.selected_format(),
                    &app.missions.map.root,
                );
                match res {
                    Ok(plan) => {
                        app.map_studio.error.clear();
                        app.map_studio.mosaic_plan = Some(plan);
                    }
                    Err(e) => app.map_studio.error = e,
                }
            }
        });

        if let Some(plan) = app.map_studio.mosaic_plan.clone() {
            let est_mb = plan.est_bytes as f64 / (1024.0 * 1024.0);
            ui.label(
                RichText::new(format!(
                    "{} hojas ({} en caché) · ~{est_mb:.1} MB",
                    plan.sheets.len(),
                    plan.cached_count
                ))
                .font(mono(FONT_MONO_DATA))
                .color(MUT),
            );
            let busy = app.map_studio.mosaic_job.is_some();
            if widgets::pill_button(ui, "Descargar mosaico", Kind::Primary, !busy).clicked() {
                let tx = Arc::new(Transfer::default());
                let job_tx = tx.clone();
                let root = app.missions.map.root.clone();
                let handle = std::thread::spawn(move || {
                    let rt = cometa_core::runtime::io()?;
                    rt.block_on(mosaic::fetch_mosaic(&plan, &root, &job_tx))
                });
                app.map_studio.mosaic_job = Some((tx, handle));
            }
        }
    });

    // Descargador de relieve DEM Terrarium local.
    widgets::card(ui, G3, G2, |ui| {
        ui.label(
            RichText::new(t("Relieve y elevaciones (DEM sin conexión)"))
                .font(head(FONT_SMALL))
                .color(TXT),
        );
        if let Some((tx, _)) = &app.map_studio.dem_job {
            let tx = tx.clone();
            offline::progress(ui, &tx);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            for z in dem::MIN_ZOOM..=dem::MAX_ZOOM {
                let kind = if app.map_studio.dem_zoom == z {
                    Kind::Selected
                } else {
                    Kind::Normal
                };
                if widgets::pill_button(ui, &format!("z{z}"), kind, true).clicked() {
                    app.map_studio.dem_zoom = z;
                }
            }
        });
        let tile_est = dem::area_tiles(area, app.map_studio.dem_zoom);
        match &tile_est {
            Ok(tiles) => {
                ui.label(
                    RichText::new(crate::i18n::text(format!(
                        "{} teselas Terrarium",
                        tiles.len()
                    )))
                    .font(mono(FONT_MONO_DATA))
                    .color(MUT),
                );
            }
            Err(e) => {
                ui.label(
                    RichText::new(crate::i18n::text(e))
                        .font(proportional(FONT_SMALL))
                        .color(AMB),
                );
            }
        }
        let can_dem = tile_est.is_ok() && app.map_studio.dem_job.is_none();
        if widgets::pill_button(ui, "Descargar DEM zona visible", Kind::Normal, can_dem).clicked() {
            let tx = Arc::new(Transfer::default());
            let job_tx = tx.clone();
            let root = app.missions.map.root.clone();
            let zoom = app.map_studio.dem_zoom;
            let handle = std::thread::spawn(move || {
                let rt = cometa_core::runtime::io()?;
                rt.block_on(dem::fetch_dem(&[area], zoom, &root, &job_tx))
            });
            app.map_studio.dem_job = Some((tx, handle));
        }
    });
}

fn dem_picker(studio: &mut MapStudio, ui: &mut Ui) {
    if let Some(active) = studio.dem_packs.get(studio.dem_active_idx) {
        let mut selected = studio.dem_active_idx;
        egui::ComboBox::from_id_salt("studio-dem")
            .width(ui.available_width())
            .selected_text(format!("DEM · {}", active.label))
            .show_ui(ui, |ui| {
                for (idx, pack) in studio.dem_packs.iter().enumerate() {
                    ui.selectable_value(&mut selected, idx, &pack.label);
                }
            });
        if selected != studio.dem_active_idx {
            studio.select_dem(selected);
        }
    }
}

fn draw_profile(ui: &mut Ui, studio: &MapStudio, has_home: bool) {
    let profile = &studio.profile;
    let message = if studio.dem_store.is_none() {
        Some("Descarga el relieve de la zona")
    } else if studio.profile_job.is_some() || studio.profile_dirty {
        Some("Calculando perfil…")
    } else if profile.points.is_empty() {
        Some("Perfil no disponible para esta ruta")
    } else {
        None
    };
    if let Some(message) = message {
        ui.label(
            RichText::new(t(message))
                .font(proportional(FONT_SMALL))
                .color(AMB),
        );
        return;
    }
    let origin = if has_home {
        "Origen del plan"
    } else {
        "Referencia provisional · primer punto"
    };
    ui.label(
        RichText::new(t(origin))
            .font(head(FONT_SMALL))
            .color(if has_home { TXT } else { AMB }),
    );
    if profile.incomplete() {
        ui.label(
            RichText::new(t("Relieve incompleto · margen sin verificar"))
                .font(head(FONT_SMALL))
                .color(AMB),
        );
    }
    if profile.points.len() >= 2 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            for (name, color) in [("Terreno MSL", AMB), ("Plan MSL", ACCENT)] {
                ui.label(RichText::new(t(name)).font(mono(FONT_LABEL)).color(color));
            }
        });
        Plot::new("studio-elev-profile")
            .height(130.0)
            .show_axes(true)
            .allow_drag(false)
            .allow_zoom(false)
            .show(ui, |plot_ui| {
                for (i, run) in profile.points.split(|p| p.ground_m.is_none()).enumerate() {
                    if run.len() < 2 {
                        continue;
                    }
                    let pts: PlotPoints<'_> = run
                        .iter()
                        .filter_map(|p| Some([p.dist_m, p.ground_m?]))
                        .collect();
                    plot_ui.line(Line::new(format!("{} {i}", t("Terreno MSL")), pts).color(AMB));
                }
                let planned: Vec<_> = profile
                    .points
                    .iter()
                    .filter_map(|p| Some([p.dist_m, p.planned_m?]))
                    .collect();
                if planned.len() > 1 {
                    plot_ui.line(Line::new(t("Plan MSL"), planned).color(ACCENT));
                }
            });
    }
    if let Some(worst) = profile
        .warnings
        .iter()
        .min_by(|a, b| a.clearance_m.total_cmp(&b.clearance_m))
    {
        ui.label(
            RichText::new(crate::i18n::text(format!(
                "Margen bajo hacia WP{} · {:.1} m",
                worst.index + 1,
                worst.clearance_m
            )))
            .font(head(FONT_SMALL))
            .color(RED),
        );
    }
    if let (Some(store), Some(first)) = (&studio.dem_store, studio.active_plan.waypoints.first()) {
        let resolution = store.resolution_m_per_px(first.lat);
        ui.label(
            RichText::new(format!("DEM · WP1 · ≈ {resolution:.1} m/px"))
                .font(mono(FONT_LABEL))
                .color(MUT),
        );
    }
    ui.label(
        RichText::new(t(
            "Terrarium · muestras cada 25 m o menos. El perfil es orientativo.",
        ))
        .font(proportional(FONT_SMALL))
        .color(MUT),
    );
}

fn dock_plan(app: &mut CometaApp, ui: &mut Ui, canvas_rect: Rect, home_fix: Option<[f64; 2]>) {
    ui.label(
        RichText::new(t("Planificador de misiones"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    if !plans::controls(&mut app.map_studio, ui) {
        return;
    }
    widgets::text_field(
        ui,
        &mut app.map_studio.active_plan.name,
        "Nombre del plan",
        f32::INFINITY,
    );
    if let Some(on) = widgets::switch(
        ui,
        "Clic en mapa añade waypoint",
        "Toca cualquier punto del lienzo para añadir un waypoint.",
        app.map_studio.plan_add_on_click,
    ) {
        app.map_studio.plan_add_on_click = on;
    }
    for (value, range, label) in [
        (
            &mut app.map_studio.default_wp_alt,
            5.0..=120.0,
            t("Altura de nuevos puntos (m)"),
        ),
        (
            &mut app.map_studio.active_plan.cruise_speed_ms,
            1.0..=15.0,
            t("Velocidad (m/s)"),
        ),
        (
            &mut app.map_studio.grid_spacing_m,
            15.0..=200.0,
            t("Separación rejilla (m)"),
        ),
    ] {
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() * 0.32).clamp(72., 100.);
            ui.add(egui::Slider::new(value, range)).on_hover_text(label);
            ui.add(egui::Label::new(label).wrap());
        });
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        if widgets::pill_button(ui, "Generar rejilla", Kind::Normal, true).clicked() {
            let half_w = app.missions.map.span * 0.25;
            let half_h =
                half_w * (canvas_rect.height().max(1.0) / canvas_rect.width().max(1.0)) as f64;
            let c = app.missions.map.center;
            let poly = [
                atlas::unproject([c[0] - half_w, c[1] - half_h]),
                atlas::unproject([c[0] + half_w, c[1] - half_h]),
                atlas::unproject([c[0] + half_w, c[1] + half_h]),
                atlas::unproject([c[0] - half_w, c[1] + half_h]),
            ];
            match mission_plan::generate_survey_grid(
                &poly,
                app.map_studio.grid_spacing_m,
                app.map_studio.grid_heading_deg,
                app.map_studio.default_wp_alt,
            ) {
                Ok(wps) => {
                    app.map_studio.error.clear();
                    app.map_studio.request_plan(plans::Change::Replace(wps));
                }
                Err(e) => app.map_studio.error = e,
            }
        }
        if widgets::pill_button(
            ui,
            "Limpiar",
            Kind::Ghost,
            !app.map_studio.active_plan.waypoints.is_empty(),
        )
        .clicked()
        {
            app.map_studio
                .request_plan(plans::Change::Replace(Vec::new()));
        }
    });

    dem_picker(&mut app.map_studio, ui);
    if !app.map_studio.active_plan.waypoints.is_empty() {
        draw_profile(ui, &app.map_studio, home_fix.is_some());
    }
    // A provisional reference at the first waypoint is only a preview.
    let export_origin = home_fix.and(app.map_studio.profile.origin_m);
    if export_origin.is_none() && !app.map_studio.active_plan.waypoints.is_empty() {
        ui.label(
            RichText::new(t("GPX y KML en 2D · sin cota de origen"))
                .font(proportional(FONT_SMALL))
                .color(AMB),
        );
    }

    // Guardar, exportar GPX/KML y subir a MAVLink (doble confirmación en tierra).
    let has_wps = !app.map_studio.active_plan.waypoints.is_empty();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        if widgets::pill_button(ui, "Guardar", Kind::Normal, has_wps).clicked() {
            if let Err(e) = app.map_studio.save_plan(&cred::flights_dir()) {
                app.map_studio.error = e;
            }
        }
        if widgets::pill_button(ui, "Guardar copia", Kind::Ghost, has_wps).clicked() {
            if let Err(e) = app.map_studio.save_copy(&cred::flights_dir()) {
                app.map_studio.error = e;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        if widgets::pill_button(ui, "GPX", Kind::Ghost, has_wps).clicked() {
            let out = atlas::default_exports_dir(&app.missions.map.root)
                .join(format!("plan-{}.gpx", app.map_studio.active_plan.id));
            match app.map_studio.active_plan.export_gpx(&out, export_origin) {
                Ok(p) => app.map_studio.note = format!("GPX: {}", p.display()),
                Err(e) => app.map_studio.error = e,
            }
        }
        if widgets::pill_button(ui, "KML", Kind::Ghost, has_wps).clicked() {
            let out = atlas::default_exports_dir(&app.missions.map.root)
                .join(format!("plan-{}.kml", app.map_studio.active_plan.id));
            match app.map_studio.active_plan.export_kml(&out, export_origin) {
                Ok(p) => app.map_studio.note = format!("KML: {}", p.display()),
                Err(e) => app.map_studio.error = e,
            }
        }
    });

    // Subida MAVLink (solo cuando hay sesión MAVLink en tierra y desarmada).
    let can_mavlink = has_wps
        && app.controller.session.is_some()
        && app.snapshot.method == "mavlink"
        && !app.maybe_flying()
        && app.map_studio.upload_rx.is_none();
    if app.map_studio.confirm_mavlink_upload {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::pill_button(ui, "Confirmar subida MAVLink", Kind::Primary, can_mavlink)
                .clicked()
            {
                if let Some(sess) = &app.controller.session {
                    match sess.upload_mission(&app.map_studio.active_plan.waypoints) {
                        Ok(rx) => {
                            app.map_studio.upload_rx = Some(rx);
                            app.map_studio.note = "Subiendo misión al autopiloto…".into();
                        }
                        Err(e) => app.map_studio.error = e,
                    }
                }
                app.map_studio.confirm_mavlink_upload = false;
            }
            if widgets::pill_button(ui, "Cancelar", Kind::Ghost, true).clicked() {
                app.map_studio.confirm_mavlink_upload = false;
            }
        });
    } else if widgets::pill_button(ui, "Subir a MAVLink", Kind::Normal, can_mavlink).clicked() {
        app.map_studio.confirm_mavlink_upload = true;
    }

    // Lista resumida de waypoints.
    ui.label(
        RichText::new(format!(
            "{} ({})",
            t("Waypoints"),
            app.map_studio.active_plan.waypoints.len()
        ))
        .font(head(FONT_SMALL))
        .color(MUT),
    );
    const PER_PAGE: usize = 40;
    let pages = app
        .map_studio
        .active_plan
        .waypoints
        .len()
        .div_ceil(PER_PAGE);
    let page = &mut app.map_studio.plan_page;
    *page = (*page).min(pages.saturating_sub(1));
    if pages > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = CONTROL_H_SM;
            if widgets::toolbar_button(ui, "‹", Kind::Ghost, *page > 0).clicked() {
                *page = page.saturating_sub(1);
            }
            ui.label(format!("{} / {}", *page + 1, pages));
            if widgets::toolbar_button(ui, "›", Kind::Ghost, *page + 1 < pages).clicked() {
                *page += 1;
            }
        });
    }
    let mut remove_idx = None;
    for (i, wp) in app
        .map_studio
        .active_plan
        .waypoints
        .iter()
        .enumerate()
        .skip(*page * PER_PAGE)
        .take(PER_PAGE)
    {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 26.0;
            ui.label(
                RichText::new(format!(
                    "#{}  {:.5}, {:.5} · {:.0} m",
                    i + 1,
                    wp.lat,
                    wp.lon,
                    wp.alt_m
                ))
                .font(mono(FONT_LABEL))
                .color(TXT),
            );
            if widgets::toolbar_button(ui, "×", Kind::Ghost, true).clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        app.map_studio.active_plan.waypoints.remove(i);
        app.map_studio.invalidate_profile();
    }
}

fn dock_compare(app: &mut CometaApp, ui: &mut Ui) {
    ui.label(
        RichText::new(t("Comparador A / B con cortina"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    ui.add(egui::Slider::new(&mut app.map_studio.split_x, 0.05..=0.95).text(t("Cortina")));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H_SM;
        for (lbl, val) in [("A", 0.95), ("50/50", 0.5), ("B", 0.05)] {
            if widgets::pill_button(ui, lbl, Kind::Normal, true).clicked() {
                app.map_studio.split_x = val;
            }
        }
    });

    let sheets = app.missions.map.cached_sheets().to_vec();
    if sheets.is_empty() {
        ui.label(
            RichText::new(t("Descarga al menos dos hojas para compararlas."))
                .font(proportional(FONT_SMALL))
                .color(DIM),
        );
        return;
    }
    ui.label(
        RichText::new(t("Izquierda (A)"))
            .font(head(FONT_SMALL))
            .color(MUT),
    );
    for s in &sheets {
        let key = s.cache_key();
        let selected = app.map_studio.compare_a.as_deref() == Some(&key);
        let lbl = format!("{} · {} px", t(s.layer.label()), s.width);
        if widgets::selectable_row(ui, &lbl, false, selected, true).clicked() {
            app.map_studio.compare_a = Some(key);
        }
    }
    ui.label(
        RichText::new(t("Derecha (B)"))
            .font(head(FONT_SMALL))
            .color(MUT),
    );
    for s in &sheets {
        let key = s.cache_key();
        let selected = app.map_studio.compare_b.as_deref() == Some(&key);
        let lbl = format!("{} · {} px", t(s.layer.label()), s.width);
        if widgets::selectable_row(ui, &lbl, false, selected, true).clicked() {
            app.map_studio.compare_b = Some(key);
        }
    }
}

fn dock_forest(app: &mut CometaApp, ui: &mut Ui) {
    ui.label(
        RichText::new(t("Cobertura verde · ExG"))
            .font(head(FONT_SUB))
            .color(TXT),
    );
    ui.label(RichText::new(t("Mide el color de la ortofoto en celdas de 64 × 64 px. La luz y las sombras afectan al resultado.")).font(proportional(FONT_SMALL)).color(MUT));
    let map = &mut app.missions.map;
    let selected = vegetation::source(map.cached_sheets(), map.center).cloned();
    let busy = app.map_studio.forest_job.is_some();
    if let Some(sheet) = selected {
        ui.label(
            RichText::new(format!(
                "PNOA · {} · {:.2} m/px",
                sheet.name(),
                sheet.resolution_m_per_px()
            ))
            .font(mono(FONT_LABEL))
            .color(MUT),
        );
        if widgets::pill_button(
            ui,
            if busy {
                "Analizando…"
            } else {
                "Analizar ortofoto"
            },
            Kind::Primary,
            !busy,
        )
        .clicked()
        {
            let root = map.root.clone();
            app.map_studio.note.clear();
            app.map_studio.error.clear();
            app.map_studio.forest_result = None;
            let limit = preview_limit(ui.ctx());
            match std::thread::Builder::new()
                .name("cometa-exg".into())
                .spawn(move || {
                    let VegetationMap {
                        sheet,
                        cover,
                        png,
                        rgb,
                    } = vegetation::analyze(sheet, &root)?;
                    Ok(ForestPreview {
                        sheet,
                        cover,
                        png,
                        image: map_preview(rgb, limit),
                    })
                }) {
                Ok(job) => app.map_studio.forest_job = Some(job),
                Err(_) => app.map_studio.error = "Error en análisis forestal".into(),
            }
        }
    } else {
        ui.colored_label(AMB, t("Centra el mapa en una ortofoto descargada."));
        if widgets::pill_button(ui, "Descargar ortofoto", Kind::Normal, !busy).clicked() {
            app.map_studio.base_style = BaseStyle::Aerial;
            app.map_studio.mode = StudioMode::Download;
        }
    }
    let mut remove = false;
    if let Some(result) = &app.map_studio.forest_result {
        let c = &result.cover;
        widgets::card(ui, G3, G2, |ui| {
            ui.label(
                RichText::new(format!(
                    "{:.1} %  ·  ≈ {:.2} ha",
                    100. * c.fraction,
                    c.approximate_area_m2 / 10000.
                ))
                .font(head(FONT_TITLE))
                .color(GRN),
            );
            ui.label(
                RichText::new(crate::i18n::text(format!(
                    "{} de {} celdas verdes",
                    c.green_cells, c.total_cells
                )))
                .font(head(FONT_SMALL))
                .color(TXT),
            );
            ui.label(
                RichText::new(format!("{} · ≈ {:.1} m", t("Lado de celda"), c.cell_side_m))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
            );
            ui.label(
                RichText::new(format!("PNOA · {}", result.sheet.name()))
                    .font(mono(FONT_LABEL))
                    .color(MUT),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = CONTROL_H_SM;
                if widgets::pill_button(ui, "Centrar", Kind::Normal, true).clicked() {
                    map.center = result.sheet.center;
                    map.span = result.sheet.span * 1.15;
                    map.frame_track = false;
                }
                if widgets::pill_button(ui, "Abrir mapa PNG", Kind::Normal, true).clicked() {
                    open_path(&result.png);
                }
                if widgets::pill_button(ui, "JSON", Kind::Normal, true).clicked() {
                    open_path(&result.png.with_extension("json"));
                }
                remove = widgets::pill_button(ui, "Ocultar capa", Kind::Ghost, true).clicked();
            });
        });
    }
    if remove {
        app.map_studio.forest_result = None;
    }
    ui.label(
        RichText::new(t(
            "Árboles sin evaluar. Para buscar copas, prueba DeepForest con una foto en F2.",
        ))
        .font(proportional(FONT_SMALL))
        .color(MUT),
    );
}

fn list_dem_packs(maps_dir: &Path) -> Vec<DemPack> {
    let Ok(rd) = std::fs::read_dir(maps_dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with("dem-") && n.ends_with(".pmtiles"))
        })
        .collect();
    out.sort();
    out.into_iter()
        .filter_map(|path| {
            let store = DemStore::open(&path).ok()?;
            let [lat, lon] = store.center();
            Some(DemPack {
                path,
                label: format!("z{} · {lat:.3}, {lon:.3}", store.zoom()),
            })
        })
        .collect()
}

fn screen_to_merc(pos: Pos2, rect: Rect, center: Point, span: f64) -> Point {
    let m_per_px = span / rect.width().max(1.0) as f64;
    let dx = (pos.x - rect.center().x) as f64 * m_per_px;
    let dy = (rect.center().y - pos.y) as f64 * m_per_px;
    [center[0] + dx, center[1] + dy]
}

fn merc_to_screen(pt: Point, rect: Rect, center: Point, span: f64) -> Pos2 {
    let px_per_m = rect.width().max(1.0) as f64 / span.max(1.0);
    let x = rect.center().x + ((pt[0] - center[0]) * px_per_m) as f32;
    let y = rect.center().y - ((pt[1] - center[1]) * px_per_m) as f32;
    Pos2::new(x, y)
}

fn nice_scale_m(raw: f64) -> f64 {
    let steps = [
        10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 25_000.0,
        50_000.0, 100_000.0, 250_000.0,
    ];
    steps
        .iter()
        .copied()
        .find(|&s| s >= raw)
        .unwrap_or(500_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_eight_full_size_previews_fit_the_cache_including_mipmaps() {
        for count in 1..=MAX_TEX_SHEETS {
            let edge = sheet_limit(4096, count) as usize;
            assert!(edge >= 2048);
            assert!((edge * edge * 16).div_ceil(3) * count <= MAX_TEX_BYTES);
        }
        assert_eq!(sheet_limit(4096, 2), 4096);
        assert_eq!(sheet_limit(1024, 8), 1024);
    }

    #[test]
    fn a_bad_or_removed_map_is_not_reloaded_every_frame_or_restored_by_a_late_job() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let sheet = Sheet::from_center(Layer::Aerial, [0., 0.], 500., 256, SheetFormat::Png);
        let key = sheet.cache_key();
        let mut cache = SheetTextureCache::default();
        let ctx = egui::Context::default();
        let finish = |cache: &mut SheetTextureCache| {
            let start = std::time::Instant::now();
            while !cache.inflight.as_ref().unwrap().1.is_finished() {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        cache.request(&sheet, root, 128);
        finish(&mut cache);
        assert!(cache.poll(&ctx).is_err());
        cache.request(&sheet, root, 128);
        assert!(cache.inflight.is_none());
        cache.evict(&key);
        image::RgbImage::new(256, 256)
            .save_with_format(
                sheet.base(root).with_extension("map"),
                image::ImageFormat::Png,
            )
            .unwrap();
        cache.request(&sheet, root, 128);
        finish(&mut cache);
        cache.evict(&key);
        assert!(!cache.poll(&ctx).unwrap());
        assert!(cache.get(&key).is_none());
        cache.request(&sheet, root, 128);
        finish(&mut cache);
        assert!(cache.poll(&ctx).unwrap());
        assert_eq!(cache.get(&key).unwrap().tex.resolution(), [128, 128]);
        cache.request(&sheet, root, 128);
        assert!(cache.inflight.is_none());
        cache.evict(&key);
        assert_eq!(cache.total_bytes, 0);
    }
    fn terrain_file(dir: &Path, id: &str, elevation: u8) -> PathBuf {
        let img = image::RgbImage::from_pixel(256, 256, image::Rgb([128, elevation, 0]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let path = dem::pack_path(dir, id);
        dem::write_pack(&path, &[(12, 2048, 2048, buf.into_inner())]).unwrap();
        path
    }

    #[test]
    fn map_controls_leave_space_for_location_and_zoom_at_every_size() {
        for width in [580., 656., 708., 930., 1320., 1800.] {
            let canvas = Rect::from_min_size(egui::pos2(12., 8.), Vec2::new(width, 600.));
            let readout = Rect::from_min_size(
                egui::pos2(
                    canvas.left() + SPACE_3,
                    canvas.bottom() - SPACE_3 - STATUS_HEIGHT,
                ),
                Vec2::new(STATUS_WIDTH, STATUS_HEIGHT),
            );
            for needed in [335., 420., 495., 550.] {
                let bar = style_bar(canvas, needed, 44.);
                assert!(!bar.intersects(readout));
                assert!(bar.right() <= canvas.right() - 77.);
                assert!(canvas.contains_rect(bar));
            }
        }
    }

    #[test]
    fn switching_terrain_never_uses_the_previous_profile() {
        let dir = std::env::temp_dir().join(format!("cometa-dem-switch-{}", std::process::id()));
        terrain_file(&dir, "first", 100);
        let last = terrain_file(&dir, "second", 200);
        let mut studio = MapStudio::default();
        studio.active_plan.waypoints = vec![Waypoint {
            lat: -0.01,
            lon: 0.01,
            alt_m: 30.,
            hold_s: 0.,
            photo: false,
        }];
        studio.dem_packs = list_dem_packs(&dir);
        studio.select_dem(0);
        studio.poll_profile(None);
        assert!(studio.profile_job.is_some());
        studio.select_dem(1);
        assert!(studio.profile.points.is_empty());
        let start = std::time::Instant::now();
        loop {
            studio.poll_profile(None);
            if studio.profile_job.is_none() {
                break;
            }
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(studio.profile.origin_m, Some(200.));
        assert_eq!(studio.profile.points[0].planned_m, Some(230.));
        assert_eq!(
            std::fs::read_to_string(dir.join("active-dem.txt")).unwrap(),
            last.file_name().unwrap().to_str().unwrap()
        );
        drop(studio);
        std::fs::remove_dir_all(dir).ok();
    }
}
