//! Offline terrain model: Mapzen Terrarium PNG tiles (z9..z12, hard cap 400)
//! packed into a local `<maps>/dem-<id>.pmtiles` archive. Pure logic here is
//! file-only; the single network function is isolated at the bottom.
use super::packs::Area;
use super::{cartography, Point};
use crate::transfer::Transfer;
use futures::StreamExt as _;
use pmtiles::{PmTilesReader, PmTilesWriter, TileCoord, TileType};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

pub const MIN_ZOOM: u8 = 9;
pub const MAX_ZOOM: u8 = 12;
/// Hard cap per download; bigger areas need a lower zoom or several packs.
pub const MAX_TILES: usize = 400;
pub const TILE_PX: u32 = 256;
/// Public Terrarium source (Mapzen terrain tiles on AWS).
pub const SOURCE: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium";
/// What its licence asks to show next to a drawing of these heights in Europe.
pub const CREDIT: &str = "Mapzen · EU-DEM, Copernicus · SRTM";
/// Terrarium stores orthometric height on the EGM96 geoid, not the WGS84 ellipsoid.
pub const VERTICAL_DATUM: &str = "EGM96";
/// Nominal ground spacing quoted for zoom 12 (about 19 m/px; wider toward the equator).
pub const Z12_NOMINAL_M_PER_PX: f64 = 19.0;
/// Vertical uncertainty shown with every Terrarium sample (SRTM-class).
pub const VERTICAL_UNCERTAINTY_M: f64 = 16.0;
/// LRU size of [`DemStore`]: enough for a whole view without thrashing.
const LRU_CAP: usize = 32;
const MAX_TILE_BYTES: usize = 2 * 1024 * 1024;
const INVALID_TILE: &str = "Tesela Terrarium no válida";
type Tile = (u8, u32, u32, Vec<u8>);

/// XYZ tile containing (lat, lon) at zoom z.
pub fn tile_of(lat: f64, lon: f64, z: u8) -> (u32, u32) {
    let n = (1u64 << z) as f64;
    let lat = lat.clamp(-85.05112878, 85.05112878);
    let x = (((lon + 180.0) / 360.0 * n).floor() as i64).clamp(0, n as i64 - 1);
    let lat_r = lat.to_radians();
    let y = ((1.0 - lat_r.tan().asinh() / std::f64::consts::PI) / 2.0 * n).floor() as i64;
    (x as u32, y.clamp(0, n as i64 - 1) as u32)
}

fn tile_frac(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lat = lat.clamp(-85.05112878, 85.05112878);
    let fx = (lon + 180.0) / 360.0 * n;
    let lat_r = lat.to_radians();
    let fy = (1.0 - lat_r.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    (fx, fy)
}

/// Lat/lon at pixel (px, py) of tile (z, x, y); (0, 0) is the NW corner and
/// py grows south. Returns (lat, lon).
pub fn pixel_latlon(z: u8, x: u32, y: u32, px: f64, py: f64) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lon = (x as f64 + px / TILE_PX as f64) / n * 360.0 - 180.0;
    let lat_r = std::f64::consts::PI * (1.0 - 2.0 * (y as f64 + py / TILE_PX as f64) / n);
    (lat_r.sinh().atan().to_degrees(), lon)
}

/// XYZ tiles covering `area` (Web Mercator metres), capped at [`MAX_TILES`].
pub fn area_tiles(area: Area, zoom: u8) -> Result<Vec<(u8, u32, u32)>, String> {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    // Grid quantization can turn inverted or zero-width bounds into a single tile.
    if !area.valid() {
        return Err("Área no válida".into());
    }
    let [x0, y0, x1, y1] = area.grid(zoom);
    let count = u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1);
    if count > MAX_TILES as u64 {
        return Err(too_many_tiles());
    }
    let mut tiles = Vec::with_capacity(count as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            tiles.push((zoom, x, y));
        }
    }
    Ok(tiles)
}

/// Shared by the preview and the downloader. Bound memory by the number of
/// unique tiles even for long routes with many overlapping sheets.
pub fn coverage_tiles(areas: &[Area], zoom: u8) -> Result<Vec<(u8, u32, u32)>, String> {
    let mut tiles = std::collections::BTreeSet::new();
    for &area in areas {
        tiles.extend(area_tiles(area, zoom)?);
        if tiles.len() > MAX_TILES {
            return Err(too_many_tiles());
        }
    }
    Ok(tiles.into_iter().collect())
}

fn too_many_tiles() -> String {
    format!("Zona demasiado grande: máx. {MAX_TILES} teselas. Usa un zoom menor.")
}

/// Require a complete PNG even if the decoder can read all scanlines before IEND.
fn tile_image(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    use image::{codecs::png::PngDecoder, ColorType, ImageDecoder};
    if bytes.len() > MAX_TILE_BYTES || !bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82") {
        return Err(INVALID_TILE.into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(TILE_PX);
    limits.max_image_height = Some(TILE_PX);
    limits.max_alloc = Some(8 * 1024 * 1024);
    let decoder =
        PngDecoder::with_limits(std::io::Cursor::new(bytes), limits).map_err(|_| INVALID_TILE)?;
    if decoder.dimensions() != (TILE_PX, TILE_PX)
        || !matches!(decoder.color_type(), ColorType::Rgb8 | ColorType::Rgba8)
    {
        return Err(INVALID_TILE.into());
    }
    let img = image::DynamicImage::from_decoder(decoder).map_err(|_| INVALID_TILE)?;
    if img
        .as_rgba8()
        .is_some_and(|rgba| rgba.pixels().all(|p| p[3] != 255))
    {
        return Err(INVALID_TILE.into());
    }
    Ok(img)
}

/// Terrarium RGB → metres. A masked pixel has no height, even at sea level.
pub fn terrarium_decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let img = tile_image(bytes)?;
    let channels = usize::from(img.color().channel_count());
    Ok(img
        .as_bytes()
        .chunks_exact(channels)
        .map(|p| {
            if channels == 3 || p[3] == 255 {
                p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0 - 32768.0
            } else {
                f32::NAN
            }
        })
        .collect())
}

/// A packed Terrarium archive with a 32-tile LRU of decoded grids.
pub struct DemStore {
    path: PathBuf,
    reader: PmTilesReader<std::fs::File>,
    /// Sampling zoom: the archive's highest one.
    zoom: u8,
    cache: HashMap<(u8, u32, u32), Vec<f32>>,
    order: VecDeque<(u8, u32, u32)>,
    missing: std::collections::HashSet<(u8, u32, u32)>,
}

impl DemStore {
    /// Opens a packed DEM; fails when the archive is not Terrarium PNG.
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = PmTilesReader::new_with_path(path).map_err(|e| e.to_string())?;
        let (tile_type, max_zoom) = {
            let h = reader.get_header();
            (h.tile_type, h.max_zoom)
        };
        if tile_type != TileType::Png || !(MIN_ZOOM..=MAX_ZOOM).contains(&max_zoom) {
            return Err("El paquete DEM no contiene teselas Terrarium PNG".into());
        }
        // A legacy archive can lack an encoding. Never reinterpret an explicit
        // alternative (e.g. Terrain-RGB) as a Terrarium grid.
        if reader.get_header().metadata_length() != 0 {
            let json = reader.get_metadata().map_err(|_| "Paquete DEM no válido")?;
            let meta: serde_json::Value =
                serde_json::from_str(&json).map_err(|_| "Paquete DEM no válido")?;
            if meta.get("encoding").is_some_and(|v| {
                !v.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("terrarium"))
            }) {
                return Err("Paquete DEM no válido".into());
            }
        }
        Ok(Self {
            path: path.to_path_buf(),
            reader,
            zoom: max_zoom,
            cache: HashMap::new(),
            order: VecDeque::new(),
            missing: Default::default(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Decoded tiles currently held by the LRU.
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }

    pub fn center(&self) -> Point {
        let h = self.reader.get_header();
        [h.center_latitude, h.center_longitude]
    }

    pub fn zoom(&self) -> u8 {
        self.zoom
    }

    /// What the archive says it covers.
    pub fn area(&self) -> Area {
        let h = self.reader.get_header();
        Area::gps(
            h.min_longitude,
            h.min_latitude,
            h.max_longitude,
            h.max_latitude,
        )
    }

    /// Ground spacing of the DEM grid, independent of the profile sampling step.
    pub fn resolution_m_per_px(&self, lat: f64) -> f64 {
        super::packs::WORLD * lat.to_radians().cos() / f64::from(TILE_PX << self.zoom)
    }

    fn tile_grid(&mut self, z: u8, x: u32, y: u32) -> Option<&Vec<f32>> {
        let key = (z, x, y);
        if let Some(pos) = self.order.iter().position(|&k| k == key) {
            self.order.remove(pos);
            self.order.push_front(key);
            return self.cache.get(&key);
        }
        let coord = TileCoord::new(z, x, y).ok()?;
        if self.missing.contains(&key) {
            return None;
        }
        let Some(grid) = self
            .reader
            .get_tile(coord)
            .ok()
            .flatten()
            .and_then(|bytes| terrarium_decode(&bytes).ok())
        else {
            // The archive is immutable. Avoid a disk read per pixel outside its extent.
            if self.missing.len() < 4096 {
                self.missing.insert(key);
            }
            return None;
        };
        while self.order.len() >= LRU_CAP {
            if let Some(old) = self.order.pop_back() {
                self.cache.remove(&old);
            }
        }
        self.cache.insert(key, grid);
        self.order.push_front(key);
        self.cache.get(&key)
    }

    /// Terrarium stores samples at pixel centres. The four neighbours are
    /// adjacent pixels on the *global* grid, even at a tile seam.
    pub fn sample_elevation(&mut self, lat: f64, lon: f64) -> Option<f64> {
        if !(-85.05112878..=85.05112878).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        let (fx, fy) = tile_frac(lat, lon, self.zoom);
        let side = TILE_PX as i64;
        let world = side << self.zoom;
        let axis = |tile: f64| {
            let px = tile * side as f64 - 0.5;
            // Do not require a missing neighbour for round-off at a pixel centre.
            let px = if (px - px.round()).abs() < 1e-8 {
                px.round()
            } else {
                px
            };
            (px.floor() as i64, px - px.floor())
        };
        let (x, ax) = axis(fx);
        let (y, ay) = axis(fy);
        let mut sample = |x: i64, y: i64| {
            let x = x.rem_euclid(world);
            let y = y.clamp(0, world - 1);
            let grid = self.tile_grid(self.zoom, (x / side) as u32, (y / side) as u32)?;
            let elevation = grid[((y % side) * side + x % side) as usize];
            elevation.is_finite().then_some(f64::from(elevation))
        };
        let mut row = |j| {
            let left = sample(x, j)?;
            Some(if ax == 0. {
                left
            } else {
                left + ax * (sample(x + 1, j)? - left)
            })
        };
        let top = row(y)?;
        Some(if ay == 0. {
            top
        } else {
            top + ay * (row(y + 1)? - top)
        })
    }

    /// One EGM96 sample for a zone check. A missing tile stays missing:
    /// callers must not invent a height or treat the gap as clearance.
    pub fn zone_ground(&mut self, lat: f64, lon: f64) -> ZoneGround {
        let metres_per_px = self.resolution_m_per_px(lat);
        let egm96_m = self.sample_elevation(lat, lon);
        ZoneGround {
            egm96_m,
            metres_per_px,
            uncertainty_m: VERTICAL_UNCERTAINTY_M,
            missing_tile: egm96_m.is_none(),
        }
    }

    /// Keep every vertex, including vertical legs. Use the same intermediate
    /// points for plotting and clearance, never exceeding the requested spacing.
    pub fn profile(&mut self, pts: &[Point], step_m: f64) -> Vec<ProfilePoint> {
        const MAX_SAMPLES: usize = 50_000;
        if pts.is_empty()
            || !step_m.is_finite()
            || step_m <= 0.0
            || pts
                .iter()
                .any(|[lat, lon]| !(-90.0..=90.0).contains(lat) || !(-180.0..=180.0).contains(lon))
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut dist = 0.;
        for (index, &end) in pts.iter().enumerate() {
            let start = pts[index.saturating_sub(1)];
            let len = super::distance(start, end);
            let count = ((len / step_m).ceil() as usize).max(1);
            if count > MAX_SAMPLES - out.len() {
                return Vec::new();
            }
            let dlon = (end[1] - start[1] + 180.).rem_euclid(360.) - 180.;
            for k in 1..=count {
                let fraction = k as f64 / count as f64;
                let [lat, lon] = if k == count {
                    end
                } else {
                    [
                        start[0] + (end[0] - start[0]) * fraction,
                        (start[1] + dlon * fraction + 180.).rem_euclid(360.) - 180.,
                    ]
                };
                out.push(ProfilePoint {
                    index,
                    fraction,
                    dist_m: dist + len * fraction,
                    lat,
                    lon,
                    ground_m: self.sample_elevation(lat, lon),
                });
            }
            dist += len;
        }
        out
    }
}

/// Terrain sample used to compare AGL with AMSL. Terrarium is EGM96.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneGround {
    pub egm96_m: Option<f64>,
    pub metres_per_px: f64,
    pub uncertainty_m: f64,
    pub missing_tile: bool,
}

impl ZoneGround {
    /// Looked for a tile and did not find one.
    pub fn missing(metres_per_px: f64) -> Self {
        Self {
            egm96_m: None,
            metres_per_px,
            uncertainty_m: VERTICAL_UNCERTAINTY_M,
            missing_tile: true,
        }
    }
}

/// First local Terrarium pack that covers `(lat, lon)`.
/// `Some(missing)` means a pack exists but this point has no tile.
/// `None` means this machine has no DEM pack to open.
pub fn cached_ground(maps_dir: &Path, lat: f64, lon: f64) -> Option<ZoneGround> {
    let entries = std::fs::read_dir(maps_dir).ok()?;
    let mut saw_pack = false;
    let mut metres = Z12_NOMINAL_M_PER_PX;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with("dem-") && name.ends_with(".pmtiles")) {
            continue;
        }
        let Ok(mut store) = DemStore::open(&entry.path()) else {
            continue;
        };
        saw_pack = true;
        metres = store.resolution_m_per_px(lat);
        let sample = store.zone_ground(lat, lon);
        if !sample.missing_tile {
            return Some(sample);
        }
    }
    saw_pack.then(|| ZoneGround::missing(metres))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilePoint {
    /// Destination waypoint and progress along the leg ending there.
    pub index: usize,
    pub fraction: f64,
    pub dist_m: f64,
    pub lat: f64,
    pub lon: f64,
    pub ground_m: Option<f64>,
}

/// Hillshade RGBA of a map view: light from the NW at 45° altitude.
/// shortcut: grayscale hillshade only, no adaptive contours — contours need
/// isoline extraction, add when Map Studio asks for them.
pub fn render_relief(
    view: &cartography::View,
    store: &mut DemStore,
) -> Result<image::RgbaImage, String> {
    let (w, h) = (view.width, view.height);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 16_777_216 {
        return Err("Vista demasiado grande para el relieve".into());
    }
    let scale = view.span / w as f64; // Web Mercator metres per pixel
    let mut elev = vec![0.0f32; (w as usize) * (h as usize)];
    for y in 0..h {
        for x in 0..w {
            let mx = view.center[0] + (x as f64 + 0.5 - w as f64 / 2.0) * scale;
            let my = view.center[1] - (y as f64 + 0.5 - h as f64 / 2.0) * scale;
            let [lat, lon] = super::unproject([mx, my]);
            elev[y as usize * w as usize + x as usize] =
                store.sample_elevation(lat, lon).unwrap_or(f64::NAN) as f32;
        }
    }
    // Ground metres per pixel: Mercator shrinks by cos(lat).
    let [clat, _] = super::unproject(view.center);
    let px_ground = scale * clat.to_radians().cos().max(0.01);
    let mut img = image::RgbaImage::new(w, h);
    let idx = |elev: &[f32], xx: u32, yy: u32| elev[yy as usize * w as usize + xx as usize];
    for y in 0..h {
        for x in 0..w {
            let (xm, xp) = (x.saturating_sub(1).min(w - 1), (x + 1).min(w - 1));
            let (ym, yp) = (y.saturating_sub(1).min(h - 1), (y + 1).min(h - 1));
            let dzdx = (idx(&elev, xp, y) - idx(&elev, xm, y)) as f64 / (2.0 * px_ground);
            // Image y grows south; north is -y.
            let dzdy = (idx(&elev, x, ym) - idx(&elev, x, yp)) as f64 / (2.0 * px_ground);
            if !idx(&elev, x, y).is_finite() || !dzdx.is_finite() || !dzdy.is_finite() {
                continue; // Transparent, including stencils that cross a gap.
            }
            // NW light (azimuth 315°) at 45°: N·L with N = (-dzdx, -dzdy, 1).
            let norm = (dzdx * dzdx + dzdy * dzdy + 1.0).sqrt();
            let shade = (0.5 * dzdx - 0.5 * dzdy + std::f64::consts::FRAC_1_SQRT_2) / norm;
            let v = (shade.clamp(0.0, 1.0) * 255.0) as u8;
            img.put_pixel(x, y, image::Rgba([v, v, v, 255]));
        }
    }
    Ok(img)
}

/// Local archive path: `<maps>/dem-<id>.pmtiles`.
pub fn pack_path(maps_dir: &Path, id: &str) -> PathBuf {
    maps_dir.join(format!("dem-{id}.pmtiles"))
}

/// Stable id for a selection: hash of the areas and the zoom.
pub fn dem_id(areas: &[Area], zoom: u8) -> String {
    let payload = serde_json::to_vec(&(areas, zoom)).unwrap_or_default();
    crate::update::sha256_hex(&payload)[..16].to_string()
}

/// Packs downloaded Terrarium PNG tiles into a local PMTiles archive (atomic).
pub fn write_pack(path: &Path, tiles: &[Tile]) -> Result<(), String> {
    write_pack_checked(path, tiles, &Transfer::default())
}

fn write_pack_checked(path: &Path, tiles: &[Tile], transfer: &Transfer) -> Result<(), String> {
    transfer.check()?;
    if tiles.is_empty() {
        return Err("Sin teselas DEM".into());
    }
    let mut order: Vec<usize> = (0..tiles.len()).collect();
    order.sort_by_key(|&i| (tiles[i].0, tiles[i].1, tiles[i].2));
    let mut min_lon = f64::MAX;
    let mut min_lat = f64::MAX;
    let mut max_lon = f64::NEG_INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut min_z = u8::MAX;
    let mut max_z = 0u8;
    for &(z, x, y, _) in tiles {
        if !(MIN_ZOOM..=MAX_ZOOM).contains(&z) {
            return Err(INVALID_TILE.into());
        }
        let (lat_n, lon_w) = pixel_latlon(z, x, y, 0.0, 0.0);
        let (lat_s, lon_e) = pixel_latlon(z, x, y, TILE_PX as f64, TILE_PX as f64);
        min_lat = min_lat.min(lat_s);
        max_lat = max_lat.max(lat_n);
        min_lon = min_lon.min(lon_w);
        max_lon = max_lon.max(lon_e);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({"source": SOURCE, "encoding": "terrarium", "tiles": tiles.len()});
    let mut out = PmTilesWriter::new(TileType::Png)
        .bounds(min_lon, min_lat, max_lon, max_lat)
        .center((min_lon + max_lon) / 2.0, (min_lat + max_lat) / 2.0)
        .center_zoom((min_z + max_z) / 2)
        .min_zoom(min_z)
        .max_zoom(max_z)
        .metadata(meta.to_string())
        .create(tmp.as_file_mut())
        .map_err(|e| e.to_string())?;
    for i in order {
        transfer.check()?;
        let (z, x, y, bytes) = &tiles[i];
        let coord = TileCoord::new(*z, *x, *y).map_err(|e| e.to_string())?;
        tile_image(bytes)?;
        out.add_tile(coord, bytes).map_err(|e| e.to_string())?;
    }
    out.finalize().map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    transfer.check()?;
    // Close the writer first. On Windows tempfile's persist uses MoveFileEx,
    // which fails if the map still has the old archive open for reading.
    // keep() clears the temporary attribute before the same-directory rename.
    let staging = tmp.into_temp_path().keep().map_err(|e| e.to_string())?;
    std::fs::rename(&staging, path).map_err(|e| {
        let _ = std::fs::remove_file(staging);
        e.to_string()
    })
}

/// Plans, downloads and packs the DEM for `areas` at `zoom` (capped at
/// [`MAX_TILES`]). An existing valid archive is reused. This is the only place
/// where the network and the pure logic meet.
pub async fn fetch_dem(
    areas: &[Area],
    zoom: u8,
    maps_dir: &Path,
    transfer: &Transfer,
) -> Result<PathBuf, String> {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let tiles = coverage_tiles(areas, zoom)?;
    let path = pack_path(maps_dir, &dem_id(areas, zoom));
    ensure_pack(&path, &tiles, transfer, download_tiles(&tiles, transfer)).await?;
    Ok(path)
}

/// Only an explicit download checks all requested coordinates. The map opens
/// archives lazily. A broken or incomplete cache stays in place until the
/// entire replacement has been validated and written.
async fn ensure_pack(
    path: &Path,
    tiles: &[(u8, u32, u32)],
    transfer: &Transfer,
    download: impl std::future::Future<Output = Result<Vec<Tile>, String>>,
) -> Result<(), String> {
    transfer.check()?;
    if let Ok(store) = DemStore::open(path) {
        let mut complete = true;
        for &(z, x, y) in tiles {
            transfer.check()?;
            let coord = TileCoord::new(z, x, y).map_err(|e| e.to_string())?;
            if !matches!(store.reader.get_tile(coord), Ok(Some(bytes)) if tile_image(&bytes).is_ok())
            {
                complete = false;
                break;
            }
        }
        if complete {
            return transfer.check();
        }
    }
    transfer
        .total
        .store((tiles.len() * 200_000) as u64, Relaxed);
    let downloaded = transfer.run(download).await?;
    write_pack_checked(path, &downloaded, transfer)
}

/// Downloads Terrarium PNG tiles from [`SOURCE`], concurrency 4, cancellable.
pub async fn download_tiles(
    tiles: &[(u8, u32, u32)],
    transfer: &Transfer,
) -> Result<Vec<Tile>, String> {
    let client = crate::transfer::client()?;
    let mut out = Vec::with_capacity(tiles.len());
    let mut stream = futures::stream::iter(tiles.iter().copied())
        .map(|(z, x, y)| {
            let client = client.clone();
            async move {
                transfer.check()?;
                let url = format!("{SOURCE}/{z}/{x}/{y}.png");
                let response = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| e.without_url().to_string())?
                    .error_for_status()
                    .map_err(|e| e.without_url().to_string())?;
                let bytes = crate::transfer::limited(response, MAX_TILE_BYTES).await?;
                transfer.check()?;
                transfer.received.fetch_add(bytes.len() as u64, Relaxed);
                Ok::<_, String>((z, x, y, bytes))
            }
        })
        .buffer_unordered(4);
    while let Some(result) = stream.next().await {
        out.push(result?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Terrarium encoder, the inverse of [`terrarium_decode`].
    fn terrarium_encode(elev_m: f64) -> [u8; 3] {
        let n = ((elev_m + 32768.0) * 256.0)
            .round()
            .clamp(0.0, 16_777_215.0) as u64;
        [(n >> 16) as u8, ((n >> 8) & 255) as u8, (n & 255) as u8]
    }

    fn tile_png(pixel: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut img = image::RgbImage::new(TILE_PX, TILE_PX);
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                img.put_pixel(x, y, image::Rgb(pixel(x, y)));
            }
        }
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    fn flat_tile(elev_m: f64) -> Vec<u8> {
        tile_png(|_, _| terrarium_encode(elev_m))
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cometa-dem-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn terrarium_roundtrip() {
        for elev in [-400.0, 0.0, 123.45, 2894.0] {
            let rgb = terrarium_encode(elev);
            let decoded = rgb[0] as f64 * 256.0 + rgb[1] as f64 + rgb[2] as f64 / 256.0 - 32768.0;
            assert!((decoded - elev).abs() < 0.01, "elev={elev} got={decoded}");
        }
        // The full decoder rejects anything that is not a 256×256 Terrarium.
        assert!(terrarium_decode(b"<html>").is_err());
        assert!(terrarium_decode(&flat_tile(10.0)).is_ok());
    }

    #[test]
    fn transparent_pixels_break_interpolation_but_keep_the_adjacent_coast() {
        let mut img = image::RgbaImage::from_pixel(256, 256, image::Rgba([128, 0, 0, 255]));
        img.put_pixel(128, 128, image::Rgba([0, 0, 0, 0]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = pack_path(dir.path(), "mask");
        write_pack(&path, &[(12, 2048, 2048, png.into_inner())]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        for (x, expected) in [(127.5, Some(0.0)), (128.0, None), (128.5, None)] {
            let (lat, lon) = pixel_latlon(12, 2048, 2048, x, 128.5);
            assert_eq!(store.sample_elevation(lat, lon), expected);
        }
        assert!((store.resolution_m_per_px(40.) - 29.278).abs() < 0.01);
    }

    #[test]
    fn zone_ground_is_egm96_and_a_missing_tile_stays_missing() {
        let dir = temp("zone-ground");
        let path = pack_path(&dir, "one");
        write_pack(&path, &[(12, 2048, 2048, flat_tile(50.))]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        let (lat, lon) = pixel_latlon(12, 2048, 2048, 128.0, 128.0);
        let hit = store.zone_ground(lat, lon);
        assert!(!hit.missing_tile, "la tesela empaquetada debe muestrearse");
        assert!((hit.egm96_m.unwrap() - 50.).abs() < 0.05);
        assert!((hit.uncertainty_m - VERTICAL_UNCERTAINTY_M).abs() < f64::EPSILON);
        assert!(hit.metres_per_px > 1.);
        let miss = store.zone_ground(0.0, 0.0);
        assert!(miss.missing_tile);
        assert!(miss.egm96_m.is_none());
        assert_eq!(VERTICAL_DATUM, "EGM96");
        assert!((Z12_NOMINAL_M_PER_PX - 19.0).abs() < f64::EPSILON);
        assert!(SOURCE.contains("amazonaws.com"));
        let cached = cached_ground(&dir, lat, lon).unwrap();
        assert!(!cached.missing_tile);
        let absent = cached_ground(&dir, 0.0, 0.0).unwrap();
        assert!(absent.missing_tile);
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn invalid_downloads_never_replace_a_working_pack_or_leave_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = pack_path(dir.path(), "keep");
        write_pack(&path, &[(12, 2048, 2048, flat_tile(123.))]).unwrap();
        let original = std::fs::read(&path).unwrap();
        let mut truncated = flat_tile(44.);
        truncated.truncate(truncated.len() - 12);
        let mut corrupt = flat_tile(44.);
        let last_crc_byte = corrupt.len() - 13;
        corrupt[last_crc_byte] ^= 1;
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(256, 256)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let mut small = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(32, 32)
            .write_to(&mut small, image::ImageFormat::Png)
            .unwrap();
        let mut blank = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(256, 256)
            .write_to(&mut blank, image::ImageFormat::Png)
            .unwrap();
        for bad in [
            b"<html>".to_vec(),
            truncated,
            corrupt,
            jpeg.into_inner(),
            small.into_inner(),
            blank.into_inner(),
        ] {
            let tiles = [(12, 2048, 2048, flat_tile(44.)), (12, 2049, 2048, bad)];
            assert_eq!(write_pack(&path, &tiles).unwrap_err(), INVALID_TILE);
            assert_eq!(std::fs::read(&path).unwrap(), original);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn archive_declaring_another_elevation_encoding_is_not_a_terrarium_pack() {
        let dir = tempfile::tempdir().unwrap();
        let path = pack_path(dir.path(), "other");
        let mut writer = PmTilesWriter::new(TileType::Png)
            .min_zoom(12)
            .max_zoom(12)
            .metadata(r#"{"encoding":"terrain-rgb"}"#)
            .create(std::fs::File::create(&path).unwrap())
            .unwrap();
        writer
            .add_tile(TileCoord::new(12, 2048, 2048).unwrap(), &flat_tile(42.))
            .unwrap();
        writer.finalize().unwrap();
        assert!(DemStore::open(&path).is_err());
    }

    #[test]
    fn explicit_download_repairs_broken_tiles_then_reuses_the_pack_offline() {
        let dir = tempfile::tempdir().unwrap();
        let path = pack_path(dir.path(), "repair");
        let mut writer = PmTilesWriter::new(TileType::Png)
            .min_zoom(12)
            .max_zoom(12)
            .metadata("{}")
            .create(std::fs::File::create(&path).unwrap())
            .unwrap();
        writer
            .add_tile(TileCoord::new(12, 2048, 2048).unwrap(), b"broken")
            .unwrap();
        writer.finalize().unwrap();
        let mut stale = DemStore::open(&path).unwrap();
        assert_eq!(stale.sample_elevation(-0.01, 0.01), None);
        let tx = Transfer::default();
        let requested = [(12, 2048, 2048)];
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                ensure_pack(&path, &requested, &tx, async {
                    Ok(vec![(12, 2048, 2048, flat_tile(23.))])
                })
                .await
                .unwrap();
                ensure_pack(&path, &requested, &tx, async {
                    panic!("a healthy cache must not open the network")
                })
                .await
                .unwrap();
            });
        let mut repaired = DemStore::open(&path).unwrap();
        assert_eq!(repaired.sample_elevation(-0.01, 0.01), Some(23.));
    }

    #[test]
    fn cancelling_the_last_request_keeps_the_old_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = pack_path(dir.path(), "cancel");
        write_pack(&path, &[(12, 2048, 2048, flat_tile(25.))]).unwrap();
        let original = std::fs::read(&path).unwrap();
        let requested = [(12, 2048, 2048), (12, 2049, 2048)];
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                for pending in [true, false] {
                    let tx = Transfer::default();
                    let work = ensure_pack(&path, &requested, &tx, async {
                        tx.cancel();
                        if pending {
                            std::future::pending::<()>().await;
                        }
                        Ok(vec![
                            (12, 2048, 2048, flat_tile(42.)),
                            (12, 2049, 2048, flat_tile(42.)),
                        ])
                    });
                    let result = tokio::time::timeout(std::time::Duration::from_secs(2), work)
                        .await
                        .unwrap();
                    assert_eq!(result.unwrap_err(), crate::transfer::CANCELLED);
                    assert_eq!(std::fs::read(&path).unwrap(), original);
                }
            });
    }

    #[test]
    fn tile_math_roundtrip_and_bounds() {
        assert_eq!(tile_of(0.0, 0.0, 1), (1, 1));
        let (x, y) = tile_of(41.38, 2.17, 12);
        let (lat, lon) = pixel_latlon(12, x, y, 128.0, 128.0);
        assert!((lat - 41.38).abs() < 0.05 && (lon - 2.17).abs() < 0.05);
        // Higher zoom refines the same point (z12 tiles live inside a z9 tile).
        let (x9, y9) = tile_of(41.38, 2.17, 9);
        let (x12, y12) = tile_of(41.38, 2.17, 12);
        assert!(x12 >= x9 * 8 && x12 < x9 * 8 + 8);
        assert!(y12 >= y9 * 8 && y12 < y9 * 8 + 8);
        // Area cap: the whole world at z12 is far beyond 400 tiles.
        let world = Area([-20_037_508.0, -20_037_508.0, 20_037_508.0, 20_037_508.0]);
        assert!(area_tiles(world, 12).is_err());
        // Degenerate areas (inverted bounds) are refused, not silently empty.
        assert!(area_tiles(Area([0.0, 1_000.0, 100.0, 0.0]), 12).is_err());
        let [sx, sy] = super::super::project([41.38, 2.16]);
        let small = Area([sx, sy, sx + 1_000., sy + 1_000.]);
        let tiles = area_tiles(small, 12).unwrap();
        assert!((1..=4).contains(&tiles.len()));
        assert!(tiles
            .iter()
            .all(|&(z, _, _)| (MIN_ZOOM..=MAX_ZOOM).contains(&z)));
    }

    #[test]
    fn overlapping_dem_regions_share_one_ordered_download_list() {
        let [x, y] = super::super::project([41.38, 2.16]);
        let a = Area([x, y, x + 12_000., y + 12_000.]);
        let b = Area([x + 1_000., y, x + 20_000., y + 12_000.]);
        let mut expected = area_tiles(a, 12).unwrap();
        expected.extend(area_tiles(b, 12).unwrap());
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(coverage_tiles(&[b, a, b], 12).unwrap(), expected);
        for invalid in [
            Area([x, y, x - 1., y + 1.]),
            Area([x, y, x + 1., y]),
            Area([x, y, f64::NAN, y + 1.]),
        ] {
            assert!(coverage_tiles(&[a, invalid], 12).is_err());
        }
    }

    #[test]
    fn regression_interior_is_independent_of_neighbouring_tiles() {
        let dir = temp("interior");
        let tiles = [
            (9, 10, 30, flat_tile(100.)),
            (9, 11, 30, flat_tile(200.)),
            (9, 10, 31, flat_tile(300.)),
            (9, 11, 31, flat_tile(400.)),
        ];
        let (lat, lon) = pixel_latlon(9, 10, 30, 128., 128.);
        for count in [1, 4] {
            let path = pack_path(&dir, &count.to_string());
            write_pack(&path, &tiles[..count]).unwrap();
            let mut store = DemStore::open(&path).unwrap();
            assert_eq!(store.sample_elevation(lat, lon), Some(100.0));
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn regression_missing_terrain_never_borrows_a_neighbour() {
        let dir = temp("coast");
        let path = pack_path(&dir, "coast");
        write_pack(&path, &[(9, 11, 30, flat_tile(0.))]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        let (lat, lon) = pixel_latlon(9, 11, 30, 128., 128.);
        assert_eq!(store.sample_elevation(lat, lon), Some(0.));
        let (lat, lon) = pixel_latlon(9, 10, 30, 128., 128.);
        assert_eq!(store.sample_elevation(lat, lon), None);
        let view = cartography::View {
            center: super::super::project([lat, lon]),
            span: 200.,
            width: 8,
            height: 8,
        };
        assert!(render_relief(&view, &mut store)
            .unwrap()
            .pixels()
            .all(|p| p[3] == 0));
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn regression_bilinear_pixel_centres_cross_actual_seams() {
        let dir = temp("seams");
        let path = pack_path(&dir, "plane");
        let plane = |x: f64, y: f64| 100. + x * 0.5 + y * 0.25;
        let mut tiles = Vec::new();
        for dy in 0..2 {
            for dx in 0..2 {
                let png = tile_png(|x, y| {
                    terrarium_encode(plane(
                        (dx * 256 + x) as f64 + 0.5,
                        (dy * 256 + y) as f64 + 0.5,
                    ))
                });
                tiles.push((12, 2034 + dx, 1666 + dy, png));
            }
        }
        write_pack(&path, &tiles).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        for (x, y) in [
            (0.5, 0.5),
            (72.3, 103.1),
            (255.75, 97.),
            (128., 256.),
            (256., 256.),
            (256.25, 256.3),
            (511.5, 511.5),
        ] {
            let (lat, lon) = pixel_latlon(12, 2034, 1666, x, y);
            let got = store.sample_elevation(lat, lon).unwrap();
            assert!(
                (got - plane(x, y)).abs() < 1e-5,
                "{x},{y}: {got} vs {}",
                plane(x, y)
            );
        }
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn pack_store_elevation_and_profile() {
        let dir = temp("store");
        // Two adjacent tiles at z12 near Barcelona: 50 m left, 250 m right.
        let (x, y) = tile_of(41.38, 2.17, 12);
        let left = (12, x, y, flat_tile(50.0));
        let right = (12, x + 1, y, flat_tile(250.0));
        let path = pack_path(&dir, "test");
        write_pack(&path, &[left, right]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        assert_eq!(store.path(), path);
        // Away from the seam, only the underlying tile contributes.
        for px in [32., 128.] {
            let (lat, lon) = pixel_latlon(12, x, y, px, 128.);
            assert_eq!(store.sample_elevation(lat, lon), Some(50.));
        }
        let (lat, lon) = pixel_latlon(12, x, y, 256., 128.);
        assert!((store.sample_elevation(lat, lon).unwrap() - 150.).abs() < 1e-5);
        assert_eq!(store.sample_elevation(0.0, 100.0), None);
        // Profile over a flat route fully inside the packed tiles (pixel
        // coords, so no sample can leave the packed row).
        let (lat_a, lon_a) = pixel_latlon(12, x, y, 32.0, 128.0);
        let (lat_b, lon_b) = pixel_latlon(12, x, y, 224.0, 128.0);
        let profile = store.profile(&[[lat_a, lon_a], [lat_b, lon_b]], 100.0);
        assert!(profile.len() >= 5);
        assert!(
            (profile.last().unwrap().dist_m
                - super::super::distance([lat_a, lon_a], [lat_b, lon_b]))
            .abs()
                < 1.0
        );
        for p in &profile {
            assert_eq!(p.ground_m, Some(50.));
        }
        // LRU evicts: a 40-tile row swept end to end fills the cache exactly.
        let row: Vec<(u8, u32, u32, Vec<u8>)> = (0..40)
            .map(|i| (12, x + i as u32, y, flat_tile(50.0)))
            .collect();
        let path_row = pack_path(&dir, "row");
        write_pack(&path_row, &row).unwrap();
        let mut row_store = DemStore::open(&path_row).unwrap();
        for i in 0..40 {
            let (lat_i, lon_i) = pixel_latlon(12, x + i as u32, y, 128.0, 128.0);
            assert!(row_store.sample_elevation(lat_i, lon_i).is_some());
        }
        assert_eq!(row_store.cached_count(), LRU_CAP);
        // A ramp tile samples linearly and north-up.
        let ramp = (
            12,
            x + 2,
            y,
            tile_png(|_, py| terrarium_encode(100.0 + py as f64 * 0.5)),
        );
        let path2 = pack_path(&dir, "ramp");
        write_pack(&path2, &[ramp]).unwrap();
        let mut ramp_store = DemStore::open(&path2).unwrap();
        let (lat_n, lon_n) = pixel_latlon(12, x + 2, y, 128.0, 64.0);
        let (lat_s, lon_s) = pixel_latlon(12, x + 2, y, 128.0, 192.0);
        let north = ramp_store.sample_elevation(lat_n, lon_n).unwrap();
        let south = ramp_store.sample_elevation(lat_s, lon_s).unwrap();
        assert!(south > north, "ramp must grow south");
        assert!((south - north - 64.0).abs() < 1.0, "n={north} s={south}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn profile_carries_gaps_and_bounds_work_on_long_routes() {
        let dir = temp("profile-gaps");
        let p = pack_path(&dir, "profile");
        write_pack(&p, &[(12, 2048, 2048, flat_tile(0.))]).unwrap();
        let mut store = DemStore::open(&p).unwrap();
        let points = [[-0.01, 0.01], [-0.01, 0.01], [-0.01, 0.15]];
        let profile = store.profile(&points, 25.);
        assert_eq!(profile[0].ground_m, Some(0.));
        assert_eq!(profile[1].dist_m, 0.);
        assert_eq!(profile.last().unwrap().ground_m, None);
        assert!(profile
            .windows(2)
            .all(|p| p[1].dist_m - p[0].dist_m <= 25.00001));
        assert!(store.profile(&[[0., 0.], [0., 160.]], 1.).is_empty());
        assert_eq!(store.sample_elevation(f64::NAN, 0.), None);
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn pack_rejects_foreign_files_and_relief_is_deterministic() {
        let dir = temp("reject");
        let junk = dir.join("junk.pmtiles");
        std::fs::write(&junk, b"not a pmtiles").unwrap();
        assert!(DemStore::open(&junk).is_err());
        // Flat tile renders a uniform 45° NW-lit shade; a ramp varies.
        let (x, y) = tile_of(41.38, 2.17, 12);
        let path = pack_path(&dir, "flat");
        write_pack(&path, &[(12, x, y, flat_tile(100.0))]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        // View anchored at the tile centre so every sample stays packed.
        let (clat, clon) = pixel_latlon(12, x, y, 128.0, 128.0);
        let center = super::super::project([clat, clon]);
        let view = cartography::View {
            center,
            span: 1_000.,
            width: 32,
            height: 32,
        };
        let img = render_relief(&view, &mut store).unwrap();
        assert_eq!(img.dimensions(), (32, 32));
        let flat_px = img.get_pixel(0, 0).0[0];
        assert!(img.pixels().all(|p| p.0[0] == flat_px));
        assert!((flat_px as i32 - 180).abs() <= 1, "flat shade {flat_px}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[ignore = "explicit network download of Terrarium tiles"]
    fn real_download_and_pack() {
        let dir = temp("real");
        let area = Area::gps(2.15, 41.37, 2.19, 41.40);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let transfer = Transfer::default();
            let path = fetch_dem(&[area], 12, &dir, &transfer).await.unwrap();
            assert!(path.exists());
            let mut store = DemStore::open(&path).unwrap();
            let e = store.sample_elevation(41.38, 2.17).unwrap();
            assert!(e.is_finite());
            println!("Barcelona elevation {e} m");
        });
        std::fs::remove_dir_all(&dir).ok();
    }
}
