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
}

impl DemStore {
    /// Opens a packed DEM; fails when the archive is not Terrarium PNG.
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = PmTilesReader::new_with_path(path).map_err(|e| e.to_string())?;
        let (tile_type, max_zoom) = {
            let h = reader.get_header();
            (h.tile_type, h.max_zoom)
        };
        if tile_type != TileType::Png {
            return Err("El paquete DEM no contiene teselas Terrarium PNG".into());
        }
        Ok(Self {
            path: path.to_path_buf(),
            reader,
            zoom: max_zoom,
            cache: HashMap::new(),
            order: VecDeque::new(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Decoded tiles currently held by the LRU.
    pub fn cached_count(&self) -> usize {
        self.cache.len()
    }

    fn tile_grid(&mut self, z: u8, x: u32, y: u32) -> Option<&Vec<f32>> {
        let key = (z, x, y);
        if let Some(pos) = self.order.iter().position(|&k| k == key) {
            self.order.remove(pos);
            self.order.push_front(key);
            return self.cache.get(&key);
        }
        let coord = TileCoord::new(z, x, y).ok()?;
        let bytes = self.reader.get_tile(coord).ok()??;
        let grid = terrarium_decode(&bytes).ok()?;
        while self.order.len() >= LRU_CAP {
            if let Some(old) = self.order.pop_back() {
                self.cache.remove(&old);
            }
        }
        self.cache.insert(key, grid);
        self.order.push_front(key);
        self.cache.get(&key)
    }

    /// Bilinear elevation in metres at (lat, lon), returning `None` where no tile
    /// is packed so valid `0.0 m MSL` coastal elevations remain distinguishable.
    pub fn sample_elevation(&mut self, lat: f64, lon: f64) -> Option<f64> {
        let (fx, fy) = tile_frac(lat, lon, self.zoom);
        let (tx, ty) = (fx.floor() as i64, fy.floor() as i64);
        let (dx, dy) = (fx - tx as f64, fy - ty as f64);
        let n = (1i64 << self.zoom) - 1;
        let mut acc = 0.0f64;
        let mut wsum = 0.0f64;
        for ddy in [0u8, 1] {
            for ddx in [0u8, 1] {
                let x = (tx + ddx as i64).clamp(0, n) as u32;
                let y = (ty + ddy as i64).clamp(0, n) as u32;
                let wx = if ddx == 0 { 1.0 - dx } else { dx };
                let wy = if ddy == 0 { 1.0 - dy } else { dy };
                let w = wx * wy;
                if let Some(e) = self.sample_tile(self.zoom, x, y, dx, dy) {
                    acc += w * e;
                    wsum += w;
                }
            }
        }
        (wsum > 0.0).then_some(acc / wsum)
    }

    /// Bilinear elevation in metres at (lat, lon); `0.0` where no tile is packed.
    pub fn elevation_m(&mut self, lat: f64, lon: f64) -> f64 {
        self.sample_elevation(lat, lon).unwrap_or(0.0)
    }

    fn sample_tile(&mut self, z: u8, x: u32, y: u32, fx: f64, fy: f64) -> Option<f64> {
        let grid = self.tile_grid(z, x, y)?;
        let px = (fx * TILE_PX as f64).clamp(0.0, TILE_PX as f64 - 0.001);
        let py = (fy * TILE_PX as f64).clamp(0.0, TILE_PX as f64 - 0.001);
        let (x0, y0) = (px.floor() as usize, py.floor() as usize);
        let (x1, y1) = (
            (x0 + 1).min(TILE_PX as usize - 1),
            (y0 + 1).min(TILE_PX as usize - 1),
        );
        let (ax, ay) = (px - x0 as f64, py - y0 as f64);
        let side = TILE_PX as usize;
        let top = grid[y0 * side + x0] as f64
            + (grid[y0 * side + x1] as f64 - grid[y0 * side + x0] as f64) * ax;
        let bottom = grid[y1 * side + x0] as f64
            + (grid[y1 * side + x1] as f64 - grid[y1 * side + x0] as f64) * ax;
        Some(top + (bottom - top) * ay)
    }

    /// Elevation profile along a `[lat, lon]` route, one sample every
    /// `step_m` plus the exact endpoint.
    pub fn profile(&mut self, pts: &[Point], step_m: f64) -> Vec<ProfilePoint> {
        let mut out = Vec::new();
        if pts.len() < 2 || !step_m.is_finite() || step_m <= 0.0 {
            return out;
        }
        let segs: Vec<(&Point, &Point, f64)> = pts
            .windows(2)
            .map(|w| (&w[0], &w[1], super::distance(w[0], w[1])))
            .collect();
        let total: f64 = segs.iter().map(|s| s.2).sum();
        if total <= 0.0 {
            return out;
        }
        let step = step_m.max(1.0);
        let mut si = 0usize;
        let mut cum = 0.0f64;
        let mut s = 0.0f64;
        while s < total {
            while si + 1 < segs.len() && cum + segs[si].2 <= s {
                cum += segs[si].2;
                si += 1;
            }
            let (a, b, len) = segs[si];
            let t = ((s - cum) / len).clamp(0.0, 1.0);
            let lat = a[0] + (b[0] - a[0]) * t;
            let lon = a[1] + (b[1] - a[1]) * t;
            out.push(ProfilePoint {
                dist_m: s,
                lat,
                lon,
                ground_m: self.elevation_m(lat, lon),
            });
            s += step;
        }
        let last = pts[pts.len() - 1];
        out.push(ProfilePoint {
            dist_m: total,
            lat: last[0],
            lon: last[1],
            ground_m: self.elevation_m(last[0], last[1]),
        });
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilePoint {
    pub dist_m: f64,
    pub lat: f64,
    pub lon: f64,
    pub ground_m: f64,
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
            elev[y as usize * w as usize + x as usize] = store.elevation_m(lat, lon) as f32;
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
        // Centre of the left tile: bilinear blends 50/50 and 50/250 halves.
        let (lat_c, lon_c) = pixel_latlon(12, x, y, 128.0, 128.0);
        let e = store.elevation_m(lat_c, lon_c);
        assert!((e - 150.0).abs() < 0.5, "got {e}");
        // Deep inside the left tile the blend is dominated by 50 m:
        // weights 0.875/0.125 on (50, 250) normalised by the packed half.
        let (lat_l, lon_l) = pixel_latlon(12, x, y, 32.0, 128.0);
        let e_l = store.elevation_m(lat_l, lon_l);
        assert!((e_l - 75.0).abs() < 0.5, "got {e_l}");
        // Outside every packed tile: 0.0 fallback.
        assert_eq!(store.elevation_m(0.0, 100.0), 0.0);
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
            assert!(p.ground_m > 0.0, "profile point over missing data");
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
            row_store.elevation_m(lat_i, lon_i);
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
        let north = ramp_store.elevation_m(lat_n, lon_n);
        let south = ramp_store.elevation_m(lat_s, lon_s);
        assert!(south > north, "ramp must grow south");
        assert!((south - north - 64.0).abs() < 1.0, "n={north} s={south}");
        std::fs::remove_dir_all(&dir).ok();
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
            let e = store.elevation_m(41.38, 2.17);
            assert!(e.is_finite());
            println!("Barcelona elevation {e} m");
        });
        std::fs::remove_dir_all(&dir).ok();
    }
}
