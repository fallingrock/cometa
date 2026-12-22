//! Sistema forestal: de una ortofoto a un registro por árbol.
//! Port de `ally_neo/forest/` (analysis + crowns). DeepForest no se porta (dependencia
//! Python): la entrada son las predicciones en JSON, igual que `--detector predicciones`.

pub mod georef;
pub mod health;
pub mod report;

use std::path::{Path, PathBuf};

use georef::{find_world_file, Georef, WorldFile};
use health::{crop_stats, excess_green, ndvi_proxy, percentile_rank, vigor_label};
use serde::{Deserialize, Serialize};

/// Una copa detectada, con su salud y su geometría geográfica opcional.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Crown {
    pub id: u64,
    pub bbox_px: (f64, f64, f64, f64),
    pub score: f64,
    pub ndvi_mean: Option<f64>,
    pub ndvi_p25: Option<f64>,
    pub exg_mean: Option<f64>,
    pub health_score: Option<f64>,
    pub vigor: Option<String>,
    pub polygon: Option<Vec<[f64; 2]>>,
    pub center_lon: Option<f64>,
    pub center_lat: Option<f64>,
    pub area_m2: Option<f64>,
}

impl Crown {
    fn new(id: u64, bbox_px: (f64, f64, f64, f64), score: f64) -> Self {
        Self {
            id,
            bbox_px,
            score,
            ndvi_mean: None,
            ndvi_p25: None,
            exg_mean: None,
            health_score: None,
            vigor: None,
            polygon: None,
            center_lon: None,
            center_lat: None,
            area_m2: None,
        }
    }
}

/// Optional claims from an imported file. They are never inferred from
/// the filename, nor treated as validation of the model or the tree count.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PredictionSource {
    pub method: Option<String>,
    pub model: Option<String>,
    pub revision: Option<String>,
    pub sha256: Option<String>,
}
impl PredictionSource {
    fn from_json(data: &serde_json::Value) -> Self {
        let field = |key: &str| {
            data.get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
                .map(String::from)
        };
        Self {
            method: field("method"),
            model: field("model"),
            revision: field("revision"),
            sha256: field("sha256")
                .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
        }
    }
}

/// Lee un JSON de detecciones (DeepForest o formato propio).
pub fn load_predictions(path: &Path, min_score: f64) -> Result<Vec<Crown>, String> {
    read_candidates(path, min_score).map(|(items, _)| items)
}

fn read_candidates(path: &Path, min_score: f64) -> Result<(Vec<Crown>, PredictionSource), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let data: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let detections = match &data {
        serde_json::Value::Object(map) => map
            .get("detections")
            .or_else(|| map.get("predictions"))
            .or_else(|| map.get("boxes"))
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
        serde_json::Value::Array(items) => serde_json::Value::Array(items.clone()),
        _ => {
            return Err(format!(
                "Formato de predicciones no reconocido: {}",
                path.display()
            ))
        }
    };
    let serde_json::Value::Array(items) = detections else {
        return Err(format!(
            "El campo de detecciones no es una lista: {}",
            path.display()
        ));
    };
    let mut crowns = Vec::new();
    for item in items {
        let Some(map) = item.as_object() else {
            continue;
        };
        let score = map
            .get("score")
            .or_else(|| map.get("confidence"))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0);
        if score < min_score {
            continue;
        }
        let Some((xmin, ymin, xmax, ymax)) = (|| {
            Some((
                map.get("xmin")?.as_f64()?,
                map.get("ymin")?.as_f64()?,
                map.get("xmax")?.as_f64()?,
                map.get("ymax")?.as_f64()?,
            ))
        })() else {
            continue;
        };
        if xmax <= xmin || ymax <= ymin {
            continue;
        }
        crowns.push(Crown::new(
            (crowns.len() + 1) as u64,
            (xmin, ymin, xmax, ymax),
            score,
        ));
    }
    Ok((crowns, PredictionSource::from_json(&data)))
}

/// Detecciones de un recorte de una hoja grande: desplazamiento del recorte
/// en píxeles de la hoja y cajas en píxeles del recorte
/// (xmin, ymin, xmax, ymax, score).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TileBoxes {
    pub x0: u32,
    pub y0: u32,
    pub boxes: Vec<(f64, f64, f64, f64, f64)>,
}

/// Intersección sobre unión de dos cajas (xmin, ymin, xmax, ymax).
fn iou(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let ix = a.2.min(b.2) - a.0.max(b.0);
    let iy = a.3.min(b.3) - a.1.max(b.1);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    let inter = ix * iy;
    let area = (a.2 - a.0) * (a.3 - a.1) + (b.2 - b.0) * (b.3 - b.1) - inter;
    if area <= 0.0 {
        return 0.0;
    }
    inter / area
}

/// Fusiona las detecciones por recorte de un solapado de teselas sobre una
/// hoja: cada caja se desplaza a píxeles de la hoja y un NMS entre teselas
/// descarta duplicados (la misma copa detectada en dos teselas conserva la
/// de mayor score). Puro: no toca imágenes, sólo las cajas de cada tesela.
pub fn analyze_sheet_tiled(tiles: &[TileBoxes], min_score: f64, iou_threshold: f64) -> Vec<Crown> {
    let mut candidates: Vec<Crown> = Vec::new();
    for tile in tiles {
        for &(xmin, ymin, xmax, ymax, score) in &tile.boxes {
            if score < min_score || xmax <= xmin || ymax <= ymin {
                continue;
            }
            let dx = tile.x0 as f64;
            let dy = tile.y0 as f64;
            candidates.push(Crown::new(
                0,
                (xmin + dx, ymin + dy, xmax + dx, ymax + dy),
                score,
            ));
        }
    }
    // NMS voraz: de mayor a menor score; cada caja suprimida no se reexaminal.
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| candidates[b].score.total_cmp(&candidates[a].score));
    let mut kept: Vec<Crown> = Vec::new();
    let mut suppressed = vec![false; candidates.len()];
    for &idx in &order {
        if suppressed[idx] {
            continue;
        }
        for &other in &order {
            if other != idx
                && !suppressed[other]
                && iou(candidates[idx].bbox_px, candidates[other].bbox_px) > iou_threshold
            {
                suppressed[other] = true;
            }
        }
        kept.push(candidates[idx].clone());
    }
    for (i, crown) in kept.iter_mut().enumerate() {
        crown.id = (i + 1) as u64;
    }
    kept
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    pub min: Option<f64>,
    pub median: Option<f64>,
    pub max: Option<f64>,
}

fn nan_stats(values: &[Option<f64>]) -> IndexStats {
    let mut clean: Vec<f64> = values
        .iter()
        .flatten()
        .copied()
        .filter(|v| !v.is_nan())
        .collect();
    if clean.is_empty() {
        return IndexStats {
            min: None,
            median: None,
            max: None,
        };
    }
    clean.sort_by(|a, b| a.total_cmp(b));
    let n = clean.len();
    let median = if n % 2 == 1 {
        clean[n / 2]
    } else {
        (clean[n / 2 - 1] + clean[n / 2]) / 2.0
    };
    IndexStats {
        min: Some(clean[0]),
        median: Some(median),
        max: Some(clean[n - 1]),
    }
}

/// Resultado completo de un vuelo/ortofoto analizado.
#[derive(Debug, Clone)]
pub struct FlightAnalysis {
    pub name: String,
    pub rgb_path: PathBuf,
    pub ir_path: Option<PathBuf>,
    pub world_path: Option<PathBuf>,
    pub predictions_path: Option<PathBuf>,
    pub prediction_source: PredictionSource,
    pub crowns: Vec<Crown>,
    pub crowns_count: usize,
    pub min_score: f64,
    pub with_ir: bool,
    pub with_geo: bool,
    /// "ndvi" | "exg".
    pub health_index: String,
    pub index_stats: IndexStats,
    /// (bajo, medio, alto).
    pub vigor_counts: (usize, usize, usize),
    pub area_m2_total: Option<f64>,
    pub mean_detection_score: f64,
    pub warnings: Vec<String>,
    pub world: Option<WorldFile>,
}

/// Analiza una ortofoto y devuelve copas con salud y georreferenciación.
pub fn analyze_flight(
    rgb_path: &Path,
    ir_path: Option<&Path>,
    world_path: Option<&Path>,
    predictions_path: &Path,
    min_score: f64,
    name: Option<&str>,
) -> Result<FlightAnalysis, String> {
    let mut warnings: Vec<String> = Vec::new();
    let rgb = image::open(rgb_path).map_err(|e| e.to_string())?.to_rgb8();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let ir = match ir_path {
        Some(p) => {
            let img = image::open(p).map_err(|e| e.to_string())?.to_rgb8();
            if img.dimensions() != rgb.dimensions() {
                return Err(format!(
                    "RGB e IR deben tener el mismo tamaño: {}x{} vs {}x{}",
                    rgb.width(),
                    rgb.height(),
                    img.width(),
                    img.height()
                ));
            }
            Some(img)
        }
        None => None,
    };

    let (mut crowns, prediction_source) = read_candidates(predictions_path, min_score)?;
    if crowns.is_empty() {
        return Err(format!(
            "No hay copas por encima de {min_score}: {}",
            rgb_path.display()
        ));
    }

    let world_file = world_path
        .map(Path::to_path_buf)
        .or_else(|| find_world_file(rgb_path));
    let world = match &world_file {
        Some(p) => Some(WorldFile::from_path(p)?),
        None => None,
    };
    let geo = world.and_then(|world| Georef::new(rgb_path, world));
    if let Some(geo) = &geo {
        for crown in crowns.iter_mut() {
            crown.polygon = Some(geo.polygon(crown.bbox_px));
            let (lon, lat) = geo.center(crown.bbox_px);
            crown.center_lon = Some(lon);
            crown.center_lat = Some(lat);
            crown.area_m2 = Some(geo.area_m2(crown.bbox_px));
        }
    } else if world.is_some() {
        warnings.push(
            "Sistema de coordenadas no reconocido (UTM, o metros sin .prj): no se genera \
             georreferenciación. Reproyecta la ortofoto a WGS84 (EPSG:4326) o a EPSG:3857 \
             con su .prj."
                .into(),
        );
    } else {
        warnings.push("Sin world file: no se genera georreferenciación.".into());
    }
    let world = geo.map(|geo| *geo.world());

    if let Some(ir) = &ir {
        let ndvi = ndvi_proxy(ir.as_raw(), w, h);
        for crown in crowns.iter_mut() {
            let stats = crop_stats(&ndvi, w, h, crown.bbox_px);
            crown.ndvi_mean = stats.mean;
            crown.ndvi_p25 = stats.p25;
        }
    } else {
        warnings.push("Sin infrarrojo: no se calcula NDVI; se usa ExG relativo.".into());
    }

    let exg = excess_green(rgb.as_raw(), w, h);
    for crown in crowns.iter_mut() {
        crown.exg_mean = crop_stats(&exg, w, h, crown.bbox_px).mean;
    }

    let index_values: Vec<Option<f64>> = crowns
        .iter()
        .map(|c| {
            if ir.is_some() {
                c.ndvi_mean
            } else {
                c.exg_mean
            }
        })
        .collect();
    let scored: Vec<f64> = index_values.iter().flatten().copied().collect();
    if !scored.is_empty() {
        let ranks = percentile_rank(&scored);
        let mut k = 0;
        for (crown, value) in crowns.iter_mut().zip(index_values.iter()) {
            if value.is_none() {
                continue;
            }
            let rank = ranks[k];
            k += 1;
            crown.health_score = Some(rank);
            crown.vigor = Some(vigor_label(rank, 25.0, 75.0).into());
        }
    }

    let mut vigor_counts = (0usize, 0usize, 0usize);
    for crown in &crowns {
        match crown.vigor.as_deref() {
            Some("bajo") => vigor_counts.0 += 1,
            Some("medio") => vigor_counts.1 += 1,
            Some("alto") => vigor_counts.2 += 1,
            _ => {}
        }
    }
    let areas: Vec<f64> = crowns.iter().filter_map(|c| c.area_m2).collect();
    let area_m2_total = (!areas.is_empty()).then(|| areas.iter().sum());
    let mean_detection_score = crowns.iter().map(|c| c.score).sum::<f64>() / crowns.len() as f64;

    Ok(FlightAnalysis {
        name: name.map(str::to_string).unwrap_or_else(|| {
            rgb_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        }),
        rgb_path: rgb_path.to_path_buf(),
        ir_path: ir_path.map(Path::to_path_buf),
        world_path: world_file,
        predictions_path: Some(predictions_path.to_path_buf()),
        prediction_source,
        crowns_count: crowns.len(),
        min_score,
        with_ir: ir.is_some(),
        with_geo: world.is_some(),
        health_index: if ir.is_some() { "ndvi" } else { "exg" }.into(),
        index_stats: nan_stats(&index_values),
        vigor_counts,
        area_m2_total,
        mean_detection_score,
        warnings,
        world,
        crowns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_predictions_filters_and_skips_bad_rows() {
        let dir = std::env::temp_dir().join(format!("cometa-pred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pred.json");
        std::fs::write(
            &path,
            r#"{"detections":[
                {"xmin":0,"ymin":0,"xmax":10,"ymax":10,"score":0.9},
                {"xmin":0,"ymin":0,"xmax":10,"ymax":10,"score":0.1},
                {"xmin":10,"ymin":10,"xmax":10,"ymax":20,"score":0.9},
                {"xmin":"mal","ymin":0,"xmax":10,"ymax":10,"score":0.9},
                {"xmin":20,"ymin":20,"xmax":30,"ymax":30}
            ]}"#,
        )
        .unwrap();
        let crowns = load_predictions(&path, 0.30).unwrap();
        assert_eq!(crowns.len(), 2);
        assert_eq!(crowns[0].id, 1);
        assert_eq!(crowns[0].score, 0.9);
        assert_eq!(crowns[1].score, 1.0); // sin score: 1.0
        assert_eq!(crowns[1].bbox_px, (20.0, 20.0, 30.0, 30.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn analyze_sheet_tiled_merges_cross_tile_duplicates() {
        // Tile 2 repite la copa de tile 1 (misma caja en píxeles de hoja) y
        // añade una distinta; el NMS debe dejar 3, no 4.
        let tiles = vec![
            TileBoxes {
                x0: 0,
                y0: 0,
                boxes: vec![
                    (10.0, 10.0, 50.0, 50.0, 0.9),
                    (200.0, 200.0, 240.0, 240.0, 0.8),
                ],
            },
            TileBoxes {
                x0: 10,
                y0: 10,
                boxes: vec![
                    (0.0, 0.0, 40.0, 40.0, 0.7),
                    (100.0, 100.0, 140.0, 140.0, 0.6),
                ],
            },
        ];
        let crowns = analyze_sheet_tiled(&tiles, 0.3, 0.5);
        assert_eq!(crowns.len(), 3);
        assert_eq!(crowns[0].id, 1);
        assert_eq!(crowns[0].score, 0.9); // gana la detección mejor puntuada
        assert_eq!(crowns[0].bbox_px, (10.0, 10.0, 50.0, 50.0));
        assert_eq!(crowns[1].bbox_px, (200.0, 200.0, 240.0, 240.0));
        assert_eq!(crowns[2].bbox_px, (110.0, 110.0, 150.0, 150.0)); // desplazada
        assert_eq!(crowns[2].score, 0.6);
        // Con min_score 0.65 cae la caja de 0.6; la copia de 0.7 la suprime
        // el NMS (IoU > 0.5 con la de 0.9). Quedan 2.
        assert_eq!(analyze_sheet_tiled(&tiles, 0.65, 0.5).len(), 2);
        // Sin solapamiento posible: todas las cajas sobreviven.
        let apart = vec![TileBoxes {
            x0: 0,
            y0: 0,
            boxes: vec![(0.0, 0.0, 10.0, 10.0, 0.9), (50.0, 50.0, 60.0, 60.0, 0.8)],
        }];
        assert_eq!(analyze_sheet_tiled(&apart, 0.3, 0.5).len(), 2);
    }

    #[test]
    fn analyze_flight_reprojects_3857_world_files() {
        let dir = std::env::temp_dir().join(format!("cometa-flight3857-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rgb = dir.join("ortho.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([10, 20, 30]))
            .save(&rgb)
            .unwrap();
        // World file EPSG:3857 centrado en Barcelona: el centro de la caja
        // 20×20 px debe caer exactamente en (41.38, 2.17).
        let gps = [41.38, 2.17];
        let [cx, cy] = crate::atlas::project(gps);
        let px_m = 0.5;
        std::fs::write(
            dir.join("ortho.pgw"),
            format!(
                "{px_m}\n0.0\n0.0\n-{px_m}\n{:.6}\n{:.6}\n",
                cx - 5.0,
                cy + 5.0
            ),
        )
        .unwrap();
        std::fs::write(dir.join("ortho.prj"), crate::atlas::PRJ_3857).unwrap();
        let pred = dir.join("pred.json");
        std::fs::write(
            &pred,
            r#"{"detections":[{"xmin":0,"ymin":0,"xmax":20,"ymax":20,"score":0.9}]}"#,
        )
        .unwrap();
        let analysis = analyze_flight(&rgb, None, None, &pred, 0.3, Some("t")).unwrap();
        assert!(analysis.with_geo);
        // Sin world file o .prj sospechoso no puede aparecer ningún aviso.
        assert!(
            !analysis
                .warnings
                .iter()
                .any(|w| w.contains("world file") || w.contains(".prj")),
            "{:?}",
            analysis.warnings
        );
        let crown = &analysis.crowns[0];
        let (lon, lat) = (crown.center_lon.unwrap(), crown.center_lat.unwrap());
        assert!(
            (lat - gps[0]).abs() < 0.001 && (lon - gps[1]).abs() < 0.001,
            "got {lat}, {lon}"
        );
        let polygon = crown.polygon.clone().unwrap();
        assert_eq!(polygon.len(), 5);
        assert_eq!(polygon[0], polygon[4]);
        assert!(polygon
            .iter()
            .all(|[lo, la]| (-180.0..=180.0).contains(lo) && (-90.0..=90.0).contains(la)));
        // 10×10 m proyectados corregidos por cos(lat)².
        let cos2 = gps[0].to_radians().cos().powi(2);
        assert!((crown.area_m2.unwrap() - 100.0 * cos2).abs() < 0.5);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn analyze_flight_does_not_georeference_an_unknown_crs() {
        let dir = tempfile::tempdir().unwrap();
        let rgb = dir.path().join("ortho.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([10, 20, 30]))
            .save(&rgb)
            .unwrap();
        // Barcelona in UTM 31N: 0.5 m per pixel.
        std::fs::write(
            dir.path().join("ortho.tfw"),
            "0.5\n0\n0\n-0.5\n430000\n4581000\n",
        )
        .unwrap();
        let pred = dir.path().join("pred.json");
        std::fs::write(
            &pred,
            r#"{"detections":[{"xmin":0,"ymin":0,"xmax":20,"ymax":20,"score":0.9}]}"#,
        )
        .unwrap();
        let utm = r#"PROJCS["ETRS89 / UTM zone 31N",GEOGCS["ETRS89"],PROJECTION["Transverse_Mercator"],AUTHORITY["EPSG","25831"]]"#;
        for prj in [None, Some(utm), Some("LOCAL_CS[\"site\"]")] {
            if let Some(prj) = prj {
                std::fs::write(dir.path().join("ortho.prj"), prj).unwrap();
            }
            let analysis = analyze_flight(&rgb, None, None, &pred, 0.3, None).unwrap();
            assert!(!analysis.with_geo, "{prj:?}");
            assert!(analysis.world.is_none());
            assert!(analysis.area_m2_total.is_none());
            let crown = &analysis.crowns[0];
            assert!(crown.center_lat.is_none() && crown.polygon.is_none());
            assert!(
                analysis
                    .warnings
                    .iter()
                    .any(|w| w.contains("no se genera georreferenciación")),
                "{:?}",
                analysis.warnings
            );
        }
    }
}
