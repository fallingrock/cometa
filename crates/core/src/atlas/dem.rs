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
/// LRU size of [`DemStore`]: enough for a whole view without thrashing.
const LRU_CAP: usize = 32;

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
    let [x0, y0, x1, y1] = area.grid(zoom);
    if x1 < x0 || y1 < y0 {
        return Err("Área no válida".into());
    }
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

fn too_many_tiles() -> String {
    format!("Zona demasiado grande: máx. {MAX_TILES} teselas. Usa un zoom menor.")
}

/// Terrarium RGB → metres: `R*256 + G + B/256 - 32768` (resolution 1/256 m).
pub fn terrarium_decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    if img.dimensions() != (TILE_PX, TILE_PX) {
        return Err("Tesela Terrarium no válida".into());
    }
    let mut out = vec![0.0f32; (TILE_PX * TILE_PX) as usize];
    for (i, px) in img.as_chunks::<3>().0.iter().enumerate() {
        out[i] = px[0] as f32 * 256.0 + px[1] as f32 + px[2] as f32 / 256.0 - 32768.0;
    }
    Ok(out)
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
            Some(grid[((y % side) * side + x % side) as usize] as f64)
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
pub fn write_pack(path: &Path, tiles: &[(u8, u32, u32, Vec<u8>)]) -> Result<(), String> {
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
        let (lat_n, lon_w) = pixel_latlon(z, x, y, 0.0, 0.0);
        let (lat_s, lon_e) = pixel_latlon(z, x, y, TILE_PX as f64, TILE_PX as f64);
        min_lat = min_lat.min(lat_s);
        max_lat = max_lat.max(lat_n);
        min_lon = min_lon.min(lon_w);
        max_lon = max_lon.max(lon_e);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("part");
    let meta = serde_json::json!({"source": SOURCE, "encoding": "terrarium", "tiles": tiles.len()});
    let mut out = PmTilesWriter::new(TileType::Png)
        .bounds(min_lon, min_lat, max_lon, max_lat)
        .center((min_lon + max_lon) / 2.0, (min_lat + max_lat) / 2.0)
        .center_zoom((min_z + max_z) / 2)
        .min_zoom(min_z)
        .max_zoom(max_z)
        .metadata(meta.to_string())
        .create(std::fs::File::create(&tmp).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    for i in order {
        let (z, x, y, bytes) = &tiles[i];
        let coord = TileCoord::new(*z, *x, *y).map_err(|e| e.to_string())?;
        out.add_tile(coord, bytes).map_err(|e| e.to_string())?;
    }
    out.finalize().map_err(|e| e.to_string())?;
    crate::update::rename_retry(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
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
    let mut tiles = Vec::new();
    for area in areas {
        tiles.extend(area_tiles(*area, zoom)?);
    }
    tiles.sort();
    tiles.dedup();
    if tiles.len() > MAX_TILES {
        return Err(too_many_tiles());
    }
    let path = pack_path(maps_dir, &dem_id(areas, zoom));
    if DemStore::open(&path).is_ok() {
        return Ok(path);
    }
    transfer
        .total
        .store((tiles.len() * 200_000) as u64, Relaxed);
    let downloaded = download_tiles(&tiles, transfer).await?;
    write_pack(&path, &downloaded)?;
    Ok(path)
}

/// Downloads Terrarium PNG tiles from [`SOURCE`], concurrency 4, cancellable.
pub async fn download_tiles(
    tiles: &[(u8, u32, u32)],
    transfer: &Transfer,
) -> Result<Vec<(u8, u32, u32, Vec<u8>)>, String> {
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
                    .map_err(|e| e.without_url().to_string())?;
                let bytes = crate::transfer::limited(response, 2 * 1024 * 1024).await?;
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
