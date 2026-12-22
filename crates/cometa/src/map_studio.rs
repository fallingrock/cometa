//! Estudio de Mapas a pantalla completa: visor 100 % viewport con mosaicos 4K/8K,
//! caché LRU GPU (≤ 256 MB / 8 hojas), relieve DEM local, comparador A/B de cortina,
//! planificador de misiones con perfil de elevación + subida MAVLink y análisis forestal.
pub(crate) mod bundled;
pub(crate) mod controls;
mod plans;
use crate::app::CometaApp;
use crate::atlas_ui::map_preview;
use crate::i18n::t;
use cometa_core::atlas::vegetation::GreenCover;
use cometa_core::atlas::{
    self,
    cartography::View,
    dem::{self, DemStore},
    mosaic::{self, MosaicPlan},
    packs::{Area, WORLD},
    Layer, Point, Sheet,
};
use cometa_core::cred;
use cometa_core::enaire::{self, UploadSeal};
use cometa_core::mission_plan::{self, MissionPlan, TerrainProfile, Waypoint};
use cometa_core::transfer::Transfer;
use egui::TextureHandle;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

const MIN_SPAN: f64 = 60.;
const DOCK_W: f32 = 352.0;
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

type TerrainPlan = (Vec<Area>, usize, u64);
struct DownloadEstimate {
    zoom: u8,
    terrain: Result<TerrainPlan, String>,
    space: Option<u64>,
    checked: std::time::Instant,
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
    show_inventory: bool,
    trees_in_view: usize,
    selected_point: Option<usize>,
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
    focus_example: bool,
    reveal_point: bool,
    example_profile: Vec<[f64; 2]>,
    point_distances: Vec<f64>,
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
    upload_seal: Option<UploadSeal>,
    seal_cache: Option<(u64, UploadSeal)>,
    /// Mosaico multi-hoja
    pub mosaic_cell_span: f64,
    planning: Option<JoinHandle<Result<MosaicPlan, String>>>,
    mosaic_plan: Option<Arc<MosaicPlan>>,
    estimate: Option<DownloadEstimate>,
    mosaic_result: Option<Result<usize, String>>,
    dem_result: Option<Result<String, String>>,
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
    // Only keep edges for the same, already centered controller.
    pad_previous: Option<(Option<u8>, u16)>,
}

impl Default for MapStudio {
    fn default() -> Self {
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
            open: false,
            mode: StudioMode::Explore,
            base_style: BaseStyle::Vector,
            dock_open: false,
            show_mosaic: true,
            show_relief: false,
            relief_opacity: 0.45,
            split_x: 0.5,
            compare_a: None,
            compare_b: None,
            show_inventory: true,
            trees_in_view: 0,
            selected_point: None,
            city_query: String::new(),
            quick_job: None,
            cursor_wgs: None,
            active_plan,
            saved_plans,
            pending_plan: None,
            focus_example: false,
            reveal_point: false,
            example_profile: Vec::new(),
            point_distances: Vec::new(),
            focus_plan: false,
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
            upload_seal: None,
            seal_cache: None,
            mosaic_cell_span: 1500.0,
            planning: None,
            mosaic_plan: None,
            estimate: None,
            mosaic_result: None,
            dem_result: None,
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
            pad_previous: None,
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
        self.pad_previous = None;
        self.tex_cache.failed.clear();
        self.mode = mode;
        self.dock_open = !matches!(mode, StudioMode::Explore | StudioMode::Compare);
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.pad_previous = None;
        self.tex_cache.failed.clear();
    }

    /// Elevación MSL en (lat, lon) si hay DEM local cargado (incluyendo 0 m MSL en costa).
    pub fn elevation_m(&mut self, lat: f64, lon: f64) -> Option<f64> {
        let store = self.dem_store.as_mut()?;
        store.sample_elevation(lat, lon).filter(|e| e.is_finite())
    }

    fn invalidate_profile(&mut self) {
        self.profile = TerrainProfile::default();
        self.example_profile.clear();
        self.point_distances.clear();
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
        self.point_distances = plans::distances(&self.active_plan.waypoints);
        if self.dem_store.is_none() {
            self.example_profile = plans::example_profile(&self.active_plan.waypoints);
            return;
        }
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

    fn seal_cache_key(&self, data: Option<&enaire::Dataset>, home: Option<[f64; 2]>) -> u64 {
        let mut key = self
            .dem_generation
            .wrapping_add((self.dem_active_idx as u64).wrapping_mul(0x9E37_79B9));
        key ^= (chrono::Utc::now().timestamp() / 60) as u64;
        if let Some([lat, lon]) = home {
            key ^= lat.to_bits().wrapping_mul(31) ^ lon.to_bits();
        }
        for wp in &self.active_plan.waypoints {
            key = key
                .wrapping_mul(0x100_0000_01B3)
                .wrapping_add(wp.lat.to_bits())
                .wrapping_mul(0x100_0000_01B3)
                .wrapping_add(wp.lon.to_bits())
                .wrapping_mul(0x100_0000_01B3)
                .wrapping_add(wp.alt_m.to_bits())
                .wrapping_mul(0x100_0000_01B3)
                .wrapping_add(wp.hold_s.to_bits())
                ^ u64::from(wp.photo);
        }
        if let Some(data) = data {
            key ^= data.discarded.wrapping_mul(0x9E37);
            key ^= data.zones.len() as u64;
            for (i, byte) in data.downloaded.bytes().take(24).enumerate() {
                key ^= u64::from(byte) << ((i % 8) * 8);
            }
        }
        key
    }

    fn ensure_upload_seal(
        &mut self,
        data: Option<&enaire::Dataset>,
        home: Option<[f64; 2]>,
    ) -> UploadSeal {
        let key = self.seal_cache_key(data, home);
        if let Some((cached, seal)) = &self.seal_cache {
            if *cached == key {
                return seal.clone();
            }
        }
        let points: Vec<enaire::SealPoint> = self
            .active_plan
            .waypoints
            .iter()
            .map(|wp| enaire::SealPoint {
                lat: wp.lat,
                lon: wp.lon,
                alt_m: wp.alt_m,
                hold_s: wp.hold_s,
                photo: wp.photo,
            })
            .collect();
        let n = enaire::leg_count(points.len());
        let mids = seal_midpoints(&points);
        let mut grounds = Vec::with_capacity(n);
        if let Some(store) = self.dem_store.as_mut() {
            for [lat, lon] in &mids {
                if lat.is_finite() && lon.is_finite() {
                    grounds.push(store.zone_ground(*lat, *lon));
                }
            }
        }
        let legs: Vec<enaire::LegDem> = (0..n)
            .map(|i| match grounds.get(i) {
                Some(ground) => enaire::LegDem {
                    craft: enaire::CraftDatum::Agl,
                    dem_datum: cometa_core::atlas::dem::VERTICAL_DATUM,
                    metres_per_px_q: quantize_px(ground.metres_per_px),
                    missing: ground.missing_tile,
                },
                None => enaire::LegDem {
                    craft: enaire::CraftDatum::Agl,
                    dem_datum: "",
                    metres_per_px_q: 0,
                    missing: true,
                },
            })
            .collect();
        let now = chrono::Utc::now();
        let mut samples: Vec<enaire::FixSample> = points
            .iter()
            .map(|point| enaire::FixSample {
                lat: point.lat,
                lon: point.lon,
                height_m: Some(point.alt_m),
                datum: enaire::CraftDatum::Agl,
                role: enaire::SampleRole::Craft,
            })
            .collect();
        if let Some([lat, lon]) = home {
            samples.push(enaire::FixSample {
                lat,
                lon,
                height_m: None,
                datum: enaire::CraftDatum::Unknown,
                role: enaire::SampleRole::Home,
            });
        }
        let state = match data {
            Some(data) if !points.is_empty() => {
                enaire::assess(
                    data,
                    &samples,
                    enaire::AssessQuery {
                        now,
                        today: now.date_naive(),
                        ground: grounds.first().copied(),
                        from_ip: false,
                    },
                )
                .state
            }
            _ => enaire::ZoneState::Unchecked,
        };
        let fingerprint = data
            .map(enaire::Dataset::layer_fingerprint)
            .unwrap_or([0; 32]);
        let seal = enaire::mission_seal(
            &points,
            enaire::LayerSeal {
                downloaded: data.map(|item| item.downloaded.as_str()).unwrap_or(""),
                fingerprint: &fingerprint,
                discarded: data.map(|item| item.discarded).unwrap_or(0),
            },
            &legs,
            state,
            home,
        );
        self.seal_cache = Some((key, seal.clone()));
        seal
    }
}

fn quantize_px(metres: f64) -> u32 {
    if !metres.is_finite() || metres <= 0.0 {
        return 0;
    }
    (metres * 100.0).round().min(u32::MAX as f64) as u32
}

fn seal_midpoints(points: &[enaire::SealPoint]) -> Vec<[f64; 2]> {
    match points.len() {
        0 => Vec::new(),
        1 => vec![[points[0].lat, points[0].lon]],
        _ => points
            .windows(2)
            .map(|pair| {
                [
                    (pair[0].lat + pair[1].lat) * 0.5,
                    (pair[0].lon + pair[1].lon) * 0.5,
                ]
            })
            .collect(),
    }
}

enum StudioPad {
    Idle,
    ReservedForFlight,
    Navigate(crate::pad_nav::StudioPadInput),
}

fn studio_pad(app: &mut CometaApp, ctx: &egui::Context) -> StudioPad {
    // A physical session reads the axes even with the menu open. Never offer
    // pan/zoom on those same sticks, including during connection and retry.
    let previous = app.map_studio.pad_previous.take();
    let Some(pad) = app.pad_reading else {
        return StudioPad::Idle;
    };
    if !app.controller.idle_for_demo()
        || (app.demo.is_none() && crate::format::in_link(app.snapshot.stage))
    {
        return StudioPad::ReservedForFlight;
    }
    if app.confirm.is_some()
        || !ctx.input(|i| i.focused && i.viewport().focused.unwrap_or(true))
        || app.typing(ctx)
    {
        return StudioPad::Idle;
    }
    let previous = previous.filter(|(slot, _)| *slot == pad.slot);
    let input = crate::pad_nav::decode_studio_pad(&pad, previous.map_or(0, |(_, b)| b));
    // Opening the map, reconnecting or returning from flight must not reuse
    // a held command. Wait for neutral before accepting a new gesture.
    if previous.is_none()
        && (pad.buttons != 0 || input.pan_x != 0. || input.pan_y != 0. || input.zoom_delta != 0.)
    {
        return StudioPad::Idle;
    }
    app.map_studio.pad_previous = Some((pad.slot, pad.buttons));
    StudioPad::Navigate(input)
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
        .planning
        .as_ref()
        .is_some_and(JoinHandle::is_finished)
    {
        if let Some(job) = app.map_studio.planning.take() {
            match job.join().unwrap_or_else(|_| Err("Error de mapa".into())) {
                Ok(plan) => app.map_studio.mosaic_plan = Some(Arc::new(plan)),
                Err(error) => app.map_studio.mosaic_result = Some(Err(error)),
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
                    app.map_studio.mosaic_result = Some(Ok(count));
                    app.map_studio.mosaic_plan = None;
                    app.map_studio.estimate = None;
                    app.map_studio.tex_cache = SheetTextureCache::default();
                    app.missions.map.reload_cache();
                    revised = true;
                }
                Err(e) => {
                    app.map_studio.mosaic_result = Some(Err(e));
                    app.map_studio.estimate = None;
                    app.missions.map.reload_cache();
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
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("dem.pmtiles");
                    app.map_studio.dem_result = Some(Ok(name.to_owned()));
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
                        if !app.map_studio.show_relief {
                            app.map_studio.dem_result = Some(Err("Paquete DEM no válido".into()));
                        }
                    } else {
                        app.map_studio.dem_result = Some(Err("Paquete DEM no válido".into()));
                    }
                    revised = true;
                }
                Err(e) => {
                    app.map_studio.dem_result = Some(Err(e));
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
        || app.map_studio.planning.is_some()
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

const LOCAL_AERIAL: &str = "@pnoa";
const LOCAL_TERRAIN: &str = "@mdt05";
const VECTOR: &str = "@vector";

const STATUS_WIDTH: f32 = 360.;
const STATUS_HEIGHT: f32 = 52.;

// Cover exactly the planned sheets, including strips along a route. The
// viewport may already have moved by the time the pilot starts downloading.
fn terrain_plan(plan: &MosaicPlan, zoom: u8) -> Result<TerrainPlan, String> {
    let areas: Vec<_> = plan
        .sheets
        .iter()
        .map(|s| Area::from_view(s.center, s.span, s.span))
        .collect();
    let tiles = dem::coverage_tiles(&areas, zoom)?;
    let missing = plan.sheets.len().saturating_sub(plan.cached_count);
    let bytes = plan.est_bytes * missing as u64 / plan.sheets.len().max(1) as u64
        + tiles.len() as u64 * 256 * 1024;
    Ok((areas, tiles.len(), bytes))
}

fn plan_download(app: &mut CometaApp, area: Area, route: Option<Vec<Point>>) {
    let map = &app.missions.map;
    let (layer, px, format) = (
        map.selected_layer(),
        map.selected_px(),
        map.selected_format(),
    );
    let root = map.root.clone();
    let studio = &mut app.map_studio;
    let span = studio.mosaic_cell_span;
    studio.estimate = None;
    studio.mosaic_plan = None;
    studio.mosaic_result = None;
    // Validating cached 8K sheets can touch many files. Never do this in a paint callback.
    studio.planning = Some(std::thread::spawn(move || match route {
        Some(points) => mosaic::plan_corridor(&points, 300., layer, span, px, format, &root),
        None => mosaic::plan_area(area, layer, span, px, format, &root),
    }));
}

fn start_dem(app: &mut CometaApp, areas: Vec<Area>, zoom: u8) {
    let tx = Arc::new(Transfer::default());
    let job_tx = tx.clone();
    let root = app.missions.map.root.clone();
    let handle = std::thread::spawn(move || {
        let rt = cometa_core::runtime::io()?;
        rt.block_on(dem::fetch_dem(&areas, zoom, &root, &job_tx))
    });
    app.map_studio.dem_result = None;
    app.map_studio.dem_job = Some((tx, handle));
}

fn start_mosaic(app: &mut CometaApp, plan: Arc<MosaicPlan>) {
    app.map_studio.mosaic_result = None;
    let tx = Arc::new(Transfer::default());
    let job_tx = tx.clone();
    let root = app.missions.map.root.clone();
    let handle = std::thread::spawn(move || {
        let rt = cometa_core::runtime::io()?;
        rt.block_on(mosaic::fetch_mosaic(&plan, &root, &job_tx))
    });
    app.map_studio.mosaic_job = Some((tx, handle));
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
    use cometa_core::atlas::SheetFormat;
    use cometa_core::sticks::{GamepadReading, XINPUT_B, XINPUT_RIGHT_SHOULDER, XINPUT_Y};

    #[test]
    fn combined_download_counts_overlapping_terrain_once_and_only_missing_sheets() {
        let sheet = Sheet::from_center(Layer::Aerial, [0., 0.], 500., atlas::PX, SheetFormat::Png);
        let plan = MosaicPlan {
            id: "test".into(),
            name: "test".into(),
            layer: Layer::Aerial,
            width_px: atlas::PX,
            format: SheetFormat::Png,
            cell_span_m: 500.,
            sheets: vec![sheet.clone(), sheet],
            cached_count: 1,
            est_bytes: 2000,
        };
        let (areas, tiles, bytes) = terrain_plan(&plan, dem::MIN_ZOOM).unwrap();
        assert_eq!(areas.len(), 2);
        assert_eq!(
            tiles,
            dem::area_tiles(areas[0], dem::MIN_ZOOM).unwrap().len()
        );
        assert_eq!(bytes, 1000 + tiles as u64 * 256 * 1024);
    }

    fn studio_reading(active: bool) -> GamepadReading {
        GamepadReading {
            lx: if active { 0.6 } else { 0. },
            ly: if active { -0.5 } else { 0. },
            rx: 0.,
            ry: if active { 0.8 } else { 0. },
            lt: 0.,
            rt: 0.,
            buttons: if active {
                XINPUT_B | XINPUT_Y | XINPUT_RIGHT_SHOULDER
            } else {
                0
            },
            packet: 1,
            slot: Some(0),
        }
    }

    #[test]
    fn studio_pad_waits_for_neutral_on_reopen_and_controller_change() {
        let (mut app, ctx) = crate::app::interaction::isolated_app();
        ctx.input_mut(|i| i.focused = true);
        for transition in 0..4 {
            app.map_studio.open_with(StudioMode::Explore);
            app.pad_reading = Some(studio_reading(false));
            assert!(matches!(studio_pad(&mut app, &ctx), StudioPad::Navigate(_)));
            let mut held = studio_reading(true);
            held.buttons = 0;
            match transition {
                0 => app.map_studio.open_with(StudioMode::Plan),
                1 => held.slot = Some(1),
                2 => {
                    ctx.input_mut(|i| i.focused = false);
                    assert!(matches!(studio_pad(&mut app, &ctx), StudioPad::Idle));
                    ctx.input_mut(|i| i.focused = true);
                }
                _ => {
                    app.pad_reading = None;
                    assert!(matches!(studio_pad(&mut app, &ctx), StudioPad::Idle));
                }
            }
            app.pad_reading = Some(held);
            assert!(matches!(studio_pad(&mut app, &ctx), StudioPad::Idle));
            assert!(matches!(studio_pad(&mut app, &ctx), StudioPad::Idle));
        }
    }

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
