//! Multi-sheet mosaics: plan a bounded grid of atlas sheets over an area or a
//! flight corridor, fetch them with concurrency 2 and query the local cache.
use super::packs::Area;
use super::{Layer, Point, Sheet, SheetFormat};
use crate::transfer::Transfer;
use futures::StreamExt as _;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Corridors never plan more sheets than this (UI budget, not a technical cap).
pub const MAX_CORRIDOR_CELLS: usize = 36;
/// Area mosaics are bounded so a plan can never demand gigabytes at once.
pub const MAX_AREA_CELLS: usize = 256;
/// Rough bytes per pixel used only to estimate a plan before downloading.
const BYTES_PER_PX: (f64, f64) = (0.20, 0.80); // (JPEG, PNG)
/// Upper bound on the bbox cells a corridor search may walk before giving up.
const MAX_CORRIDOR_SEARCH: usize = 65_536;

/// A planned mosaic: the sheets to fetch plus what is already cached.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MosaicPlan {
    pub id: String,
    pub name: String,
    pub layer: Layer,
    pub width_px: u32,
    pub format: SheetFormat,
    pub cell_span_m: f64,
    pub sheets: Vec<Sheet>,
    pub cached_count: usize,
    pub est_bytes: u64,
}

impl MosaicPlan {
    fn new(
        name: String,
        layer: Layer,
        cell_span_m: f64,
        width_px: u32,
        format: SheetFormat,
        mut sheets: Vec<Sheet>,
        dir: &Path,
    ) -> Self {
        sheets.sort_by(|a, b| {
            a.center[0]
                .total_cmp(&b.center[0])
                .then_with(|| a.center[1].total_cmp(&b.center[1]))
        });
        let cached_count = sheets.iter().filter(|s| is_cached(s, dir)).count();
        let est_bytes = sheets.len() as f64
            * (width_px as f64).powi(2)
            * match format {
                SheetFormat::Jpeg => BYTES_PER_PX.0,
                SheetFormat::Png => BYTES_PER_PX.1,
            };
        let digest = sheets
            .iter()
            .map(|s| format!("{:.1},{:.1}", s.center[0], s.center[1]))
            .collect::<Vec<_>>()
            .join(";");
        let id = crate::update::sha256_hex(
            format!("{layer:?}|{cell_span_m}|{width_px}|{format:?}|{digest}").as_bytes(),
        );
        Self {
            id: id[..16].to_string(),
            name,
            layer,
            width_px,
            format,
            cell_span_m,
            sheets,
            cached_count,
            est_bytes: est_bytes as u64,
        }
    }
}

/// Cache probes only need the header, file size and end marker. Avoid a
/// full-size allocation and a sequential read for every sheet on every plan.
fn map_looks_complete(path: &Path, width: u32) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if !(5..=super::MAX).contains(&len) {
        return Ok(false);
    }
    let mut magic = [0; 3];
    file.read_exact(&mut magic)?;
    if magic == [0xff, 0xd8, 0xff] {
        let mut end = [0; 2];
        file.seek(SeekFrom::End(-2))?;
        file.read_exact(&mut end)?;
        return Ok(end == [0xff, 0xd9]);
    }
    if magic != *b"\x89PN" || len < 28 {
        return Ok(false);
    }
    let mut header = [0; 24];
    file.rewind()?;
    file.read_exact(&mut header)?;
    let mut end = [0; 8];
    file.seek(SeekFrom::End(-8))?;
    file.read_exact(&mut end)?;
    Ok(header.starts_with(b"\x89PNG\r\n\x1a\n")
        && header[16..20] == width.to_be_bytes()
        && header[20..24] == width.to_be_bytes()
        && end == *b"IEND\xaeB\x60\x82")
}

fn is_cached(sheet: &Sheet, dir: &Path) -> bool {
    let base = sheet.base(dir);
    let map = base.with_extension("map");
    let json = base.with_extension("json");
    if !map_looks_complete(&map, sheet.width).unwrap_or(false) {
        return false;
    }
    std::fs::read(&json)
        .ok()
        .and_then(|b| serde_json::from_slice::<Sheet>(&b).ok())
        .is_some_and(|s| {
            s.layer == sheet.layer
                && s.width == sheet.width
                && (s.center[0] - sheet.center[0]).abs() < 1e-6
                && (s.center[1] - sheet.center[1]).abs() < 1e-6
        })
}

fn validate(layer: Layer, cell_span_m: f64, width_px: u32) -> Result<(), String> {
    if !(layer.min_span()..=layer.max_span()).contains(&cell_span_m) {
        return Err("Hoja demasiado grande o pequeña".into());
    }
    if !super::valid_width(width_px) {
        return Err("Ancho de hoja no válido".into());
    }
    Ok(())
}

/// Grid of square cells covering `area` (Web Mercator metres), west/south edge
/// aligned. Cells the layer does not cover are skipped.
pub fn plan_area(
    area: Area,
    layer: Layer,
    cell_span_m: f64,
    width_px: u32,
    fmt: SheetFormat,
    dir: &Path,
) -> Result<MosaicPlan, String> {
    validate(layer, cell_span_m, width_px)?;
    let [w, s, e, n] = area.0;
    let limit = super::packs::WORLD / 2.;
    if !(w < e
        && s < n
        && w.abs() <= limit
        && e.abs() <= limit
        && s.abs() <= limit
        && n.abs() <= limit)
    {
        return Err("Área no válida".into());
    }
    let cols = ((e - w) / cell_span_m).ceil() as usize;
    let rows = ((n - s) / cell_span_m).ceil() as usize;
    if cols.saturating_mul(rows) > MAX_AREA_CELLS {
        return Err(format!(
            "Zona demasiado grande: máx. {MAX_AREA_CELLS} hojas. Aumenta el tamaño de hoja."
        ));
    }
    let mut sheets = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let center = [
                w + (col as f64 + 0.5) * cell_span_m,
                s + (row as f64 + 0.5) * cell_span_m,
            ];
            if !layer.covers(super::unproject(center)) {
                continue;
            }
            sheets.push(Sheet::from_center(
                layer,
                center,
                cell_span_m,
                width_px,
                fmt,
            ));
        }
    }
    if sheets.is_empty() {
        return Err("Sin cartografía en esta zona".into());
    }
    Ok(MosaicPlan::new(
        format!("Mosaico {} · {:.0} m/hoja", layer.label(), cell_span_m),
        layer,
        cell_span_m,
        width_px,
        fmt,
        sheets,
        dir,
    ))
}

/// Distance from a point to a segment, both in the Web Mercator plane.
fn dist_point_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

/// Corridor mosaic: only cells whose centre lies within `half_width_m` of the
/// route (ground metres, latitude-corrected), hard-capped at
/// [`MAX_CORRIDOR_CELLS`]. Cells outside the layer coverage are skipped.
/// `points` are `[lat, lon]` waypoints in flight order.
pub fn plan_corridor(
    points: &[Point],
    half_width_m: f64,
    layer: Layer,
    cell_span_m: f64,
    width_px: u32,
    fmt: SheetFormat,
    dir: &Path,
) -> Result<MosaicPlan, String> {
    validate(layer, cell_span_m, width_px)?;
    if points.len() < 2 {
        return Err("El recorrido necesita al menos dos puntos".into());
    }
    if points.iter().any(|p| {
        !p[0].is_finite()
            || !p[1].is_finite()
            || !(-90.0..=90.0).contains(&p[0])
            || !(-180.0..=180.0).contains(&p[1])
    }) {
        return Err("Recorrido no válido".into());
    }
    if !(1.0..=50_000.0).contains(&half_width_m) {
        return Err("Anchura de corredor no válida".into());
    }
    let route: Vec<[f64; 2]> = points.iter().map(|p| super::project(*p)).collect();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for [x, y] in &route {
        min_x = min_x.min(*x);
        min_y = min_y.min(*y);
        max_x = max_x.max(*x);
        max_y = max_y.max(*y);
    }
    // A cell centre within half_width of the route lies in the bbox expanded
    // by half_width, converted from ground metres to Web Mercator metres at
    // the route's highest latitude (the smallest cos(lat) is conservative).
    let lat_max = points.iter().map(|p| p[0].abs()).fold(0.0_f64, f64::max);
    let cos_min = lat_max.to_radians().cos().max(0.01);
    let reach = (half_width_m / cos_min).max(cell_span_m) + cell_span_m;
    let w = min_x - reach;
    let s = min_y - reach;
    let e = max_x + reach;
    let n = max_y + reach;
    let cols = ((e - w) / cell_span_m).ceil() as usize;
    let rows = ((n - s) / cell_span_m).ceil() as usize;
    // A corridor outside the layer coverage would walk the whole bbox before
    // giving up; cap the bbox search far above any valid diagonal corridor.
    if cols.saturating_mul(rows) > MAX_CORRIDOR_SEARCH {
        return Err("Recorrido demasiado largo para el corredor".into());
    }
    let mut cells = Vec::new();
    'outer: for row in 0..rows {
        for col in 0..cols {
            let center = [
                w + (col as f64 + 0.5) * cell_span_m,
                s + (row as f64 + 0.5) * cell_span_m,
            ];
            let [lat, lon] = super::unproject(center);
            let cos_lat = lat.to_radians().cos().abs().max(0.01);
            let near = route
                .windows(2)
                .any(|seg| dist_point_segment(center, seg[0], seg[1]) * cos_lat <= half_width_m);
            if near && layer.covers([lat, lon]) {
                cells.push(Sheet::from_center(
                    layer,
                    center,
                    cell_span_m,
                    width_px,
                    fmt,
                ));
                if cells.len() > MAX_CORRIDOR_CELLS {
                    break 'outer;
                }
            }
        }
    }
    if cells.is_empty() {
        return Err("El corredor no tiene cartografía disponible".into());
    }
    if cells.len() > MAX_CORRIDOR_CELLS {
        return Err(format!(
            "Recorrido demasiado largo: máx. {MAX_CORRIDOR_CELLS} hojas. Reduce la anchura o divide el vuelo."
        ));
    }
    Ok(MosaicPlan::new(
        format!("Corredor {} · {:.0} m/hoja", layer.label(), cell_span_m),
        layer,
        cell_span_m,
        width_px,
        fmt,
        cells,
        dir,
    ))
}

/// Fetch every sheet of the plan not yet cached, two downloads at a time,
/// cancellable through `transfer`. Persists the plan manifest to
/// `<dir>/mosaics/<id>.json` and returns how many sheets were fetched.
pub async fn fetch_mosaic(
    plan: &MosaicPlan,
    dir: &Path,
    transfer: &Transfer,
) -> Result<usize, String> {
    let mut fetched = 0usize;
    let mut stream = futures::stream::iter(plan.sheets.iter().filter(|s| !is_cached(s, dir)))
        .map(|sheet| async move { sheet.fetch_with(dir, Some(transfer)).await.map(|_| ()) })
        .buffer_unordered(2);
    while let Some(result) = stream.next().await {
        result?;
        fetched += 1;
        transfer.check()?;
    }
    transfer.check()?;
    let manifest_dir = dir.join("mosaics");
    std::fs::create_dir_all(&manifest_dir).map_err(|e| e.to_string())?;
    let mut persisted = plan.clone();
    persisted.cached_count = plan.sheets.iter().filter(|s| is_cached(s, dir)).count();
    transfer.check()?;
    if persisted.cached_count != plan.sheets.len() {
        return Err("Error descargando mosaico".into());
    }
    crate::cred::atomic_write_text(
        &manifest_dir.join(format!("{}.json", plan.id)),
        &serde_json::to_string(&persisted).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(fetched)
}

/// Cached sheets overlapping `view`, coarse (largest m/px) first so the UI can
/// paint low-detail sheets before sharp ones.
pub fn sheets_intersecting(cache: &[Sheet], view: Area) -> Vec<&Sheet> {
    let [vw, vs, ve, vn] = view.0;
    let mut out: Vec<&Sheet> = cache
        .iter()
        .filter(|sheet| {
            let [cx, cy] = sheet.center;
            let h = sheet.span / 2.;
            cx - h < ve && vw < cx + h && cy - h < vn && vs < cy + h
        })
        .collect();
    out.sort_by(|a, b| b.resolution_m_per_px().total_cmp(&a.resolution_m_per_px()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gps_area(lat: f64, lon: f64, half_m: f64) -> Area {
        let [x, y] = super::super::project([lat, lon]);
        Area([x - half_m, y - half_m, x + half_m, y + half_m])
    }

    #[test]
    fn plan_area_tiles_the_region_and_counts_cache() {
        let dir = std::env::temp_dir().join(format!("cometa-mosaic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let area = gps_area(41.5, 2.1, 2_400.);
        let plan = plan_area(
            area,
            Layer::Aerial,
            2_400.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert_eq!(plan.sheets.len(), 4); // 4800 m / 2400 m = 2x2
        assert_eq!(plan.cached_count, 0);
        assert!(plan.est_bytes > 0);
        assert_eq!(plan.id.len(), 16);
        // Same plan twice: stable id; one sheet cached afterwards is counted.
        let again = plan_area(
            area,
            Layer::Aerial,
            2_400.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert_eq!(again.id, plan.id);
        let sheet = &plan.sheets[0];
        let base = sheet.base(&dir);
        std::fs::write(
            base.with_extension("json"),
            serde_json::to_vec(sheet).unwrap(),
        )
        .unwrap();
        let img = image::RgbImage::from_pixel(sheet.width, sheet.width, image::Rgb([1, 2, 3]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        std::fs::write(base.with_extension("map"), buf.into_inner()).unwrap();
        let cached = plan_area(
            area,
            Layer::Aerial,
            2_400.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert_eq!(cached.cached_count, 1);
        // A truncated map file is not a cache hit.
        std::fs::write(base.with_extension("map"), b"x").unwrap();
        let broken = plan_area(
            area,
            Layer::Aerial,
            2_400.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert_eq!(broken.cached_count, 0);
        // Uncovered layer: Forest does not cover Madrid.
        assert!(plan_area(
            gps_area(40.42, -3.70, 2_400.),
            Layer::Forest,
            2_400.,
            super::super::PX,
            SheetFormat::Png,
            &dir
        )
        .is_err());
        // Absurdly small cells are refused before any sheet is built.
        assert!(plan_area(area, Layer::Aerial, 10., 1280, SheetFormat::Jpeg, &dir).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn plan_corridor_keeps_only_cells_near_the_route() {
        let dir = std::env::temp_dir().join(format!("cometa-corridor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 5 km route east-west around lat 41.5, 600 m wide corridor, 1 km cells.
        let a = super::super::project([41.5, 2.1]);
        let b = super::super::project([41.5, 2.16]);
        let points = [[41.5, 2.1], [41.5, 2.16]];
        let plan = plan_corridor(
            &points,
            600.,
            Layer::Aerial,
            1_000.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert!(!plan.sheets.is_empty() && plan.sheets.len() <= MAX_CORRIDOR_CELLS);
        // Every planned cell centre must be within half_width of the route.
        for sheet in &plan.sheets {
            let [lat, _] = super::super::unproject(sheet.center);
            let cos = lat.to_radians().cos();
            let ground_m = dist_point_segment(sheet.center, a, b) * cos;
            assert!(
                ground_m <= 600. + 1e-6,
                "cell {:?} too far: {ground_m}",
                sheet.center
            );
        }
        // A tight corridor over a short route: cells only hug the route.
        let tight_points = [[41.5, 2.1], [41.5, 2.1134]]; // ~1 km east-west
        let tight = plan_corridor(
            &tight_points,
            150.,
            Layer::Aerial,
            200.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert!(!tight.sheets.is_empty() && tight.sheets.len() <= MAX_CORRIDOR_CELLS);
        let [ta, tb] = [
            super::super::project(tight_points[0]),
            super::super::project(tight_points[1]),
        ];
        for sheet in &tight.sheets {
            let [lat, _] = super::super::unproject(sheet.center);
            let ground_m = dist_point_segment(sheet.center, ta, tb) * lat.to_radians().cos();
            assert!(ground_m <= 150. + 1e-6, "tight cell too far: {ground_m}");
        }
        // A diagonal corridor is valid even when its bbox has many cells.
        let diagonal = [[41.5, 2.1], [41.58, 2.18]];
        let plan = plan_corridor(
            &diagonal,
            250.,
            Layer::Aerial,
            500.,
            super::super::PX,
            SheetFormat::Jpeg,
            &dir,
        )
        .unwrap();
        assert!(!plan.sheets.is_empty() && plan.sheets.len() <= MAX_CORRIDOR_CELLS);
        // One point is not a route; a huge half_width hits the hard cap.
        assert!(plan_corridor(
            &[[41.5, 2.1]],
            600.,
            Layer::Aerial,
            1_000.,
            1280,
            SheetFormat::Jpeg,
            &dir
        )
        .is_err());
        let long_route: Vec<Point> = (0..40).map(|i| [41.5, 2.1 + i as f64 * 0.02]).collect();
        assert!(plan_corridor(
            &long_route,
            2_000.,
            Layer::Aerial,
            500.,
            1280,
            SheetFormat::Jpeg,
            &dir
        )
        .is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sheets_intersecting_sorts_coarse_to_sharp() {
        let gps = [41.5, 2.1];
        let coarse = Sheet::new(Layer::Satellite, gps); // 64 km span
        let sharp = Sheet::with_spec(
            Layer::Aerial,
            gps,
            2_400.,
            super::super::PX_4K,
            SheetFormat::Jpeg,
        );
        let far = Sheet::with_spec(Layer::Topo, [43.9, 2.1], 12_000., 1280, SheetFormat::Jpeg);
        let cache = [coarse.clone(), sharp.clone(), far.clone()];
        let view = gps_area(41.5, 2.1, 3_000.);
        let hits = sheets_intersecting(&cache, view);
        assert_eq!(hits.len(), 2); // far sheet does not overlap the view
        assert_eq!(hits[0].layer, Layer::Satellite); // 50 m/px before 0.44 m/px
        assert!(hits[0].resolution_m_per_px() > hits[1].resolution_m_per_px());
        // A view outside every sheet returns nothing.
        assert!(sheets_intersecting(&cache, gps_area(0., 0., 1_000.)).is_empty());
    }
}
