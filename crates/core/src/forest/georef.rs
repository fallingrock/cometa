//! Georreferenciación mínima para ortofotos con world file (.pgw/.jgw/.tfw).
//! Port de `ally_neo/forest/georef.py`.

use std::path::{Path, PathBuf};

pub const WORLD_SUFFIXES: [&str; 4] = [".pgw", ".jgw", ".tfw", ".wld"];

/// Afín de un world file. Se asume WGS84 (EPSG:4326) en la salida.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldFile {
    pub pixel_size_x: f64,
    pub rot_x: f64,
    pub rot_y: f64,
    pub pixel_size_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
}

impl WorldFile {
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let values: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if values.len() < 6 {
            return Err(format!("World file incompleto: {}", path.display()));
        }
        let mut numbers = [0.0f64; 6];
        for (i, slot) in numbers.iter_mut().enumerate() {
            *slot = values[i]
                .parse::<f64>()
                .map_err(|_| format!("World file no numérico: {}", path.display()))?;
        }
        Ok(Self {
            pixel_size_x: numbers[0],
            rot_x: numbers[1],
            rot_y: numbers[2],
            pixel_size_y: numbers[3],
            origin_x: numbers[4],
            origin_y: numbers[5],
        })
    }

    /// Convierte píxel (col, fila) a (x, y) del world file (lon, lat).
    pub fn pixel_to_world(&self, col: f64, row: f64) -> (f64, f64) {
        // World file order: A, D, B, E, C, F → x = A·col + B·row + C,
        // y = D·col + E·row + F. The parser stores D in rot_x and B in rot_y.
        let x = self.origin_x + col * self.pixel_size_x + row * self.rot_y;
        let y = self.origin_y + col * self.rot_x + row * self.pixel_size_y;
        (x, y)
    }

    pub fn bbox_to_polygon(&self, xmin: f64, ymin: f64, xmax: f64, ymax: f64) -> Vec<[f64; 2]> {
        let corners = [
            (xmin, ymin),
            (xmax, ymin),
            (xmax, ymax),
            (xmin, ymax),
            (xmin, ymin),
        ];
        corners
            .iter()
            .map(|&(col, row)| {
                let (x, y) = self.pixel_to_world(col, row);
                [x, y]
            })
            .collect()
    }

    pub fn bbox_center(&self, xmin: f64, ymin: f64, xmax: f64, ymax: f64) -> (f64, f64) {
        self.pixel_to_world((xmin + xmax) / 2.0, (ymin + ymax) / 2.0)
    }

    /// Área aproximada en m²; suficiente para priorizar, no para catastro.
    pub fn bbox_area_m2(&self, xmin: f64, ymin: f64, xmax: f64, ymax: f64) -> f64 {
        let (lon0, lat0) = self.pixel_to_world(xmin, ymin);
        let (lon1, lat1) = self.pixel_to_world(xmax, ymax);
        let lat_c = ((lat0 + lat1) / 2.0).to_radians();
        let width_m = (lon1 - lon0).abs() * 111_320.0 * lat_c.cos();
        let height_m = (lat1 - lat0).abs() * 110_574.0;
        (width_m * height_m).abs()
    }
}

/// Busca el world file hermano de una imagen (misma raíz, sufijo conocido).
pub fn find_world_file(image_path: &Path) -> Option<PathBuf> {
    for suffix in WORLD_SUFFIXES {
        let candidate = image_path.with_extension(suffix.trim_start_matches('.'));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let parent = image_path.parent()?;
    let stem = image_path.file_stem()?.to_string_lossy();
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let path = entry.path();
        let Some(candidate_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !candidate_stem.eq_ignore_ascii_case(stem.as_ref()) {
            continue;
        }
        if let Some(ext) = path.extension() {
            let ext = format!(".{}", ext.to_string_lossy().to_lowercase());
            if WORLD_SUFFIXES.contains(&ext.as_str()) {
                return Some(path);
            }
        }
    }
    None
}

/// `true`/`false` si hay .prj; `None` si no se puede comprobar.
/// Un `.prj` proyectado (PROJCS/UTM) no es WGS84 aunque su WKT mencione WGS 84.
pub fn crs_is_wgs84(image_path: &Path) -> Option<bool> {
    let prj = image_path.with_extension("prj");
    if !prj.exists() {
        return None;
    }
    let text = std::fs::read_to_string(prj)
        .unwrap_or_default()
        .to_uppercase();
    let projected = text.contains("PROJCS") || text.contains("PROJCRS") || text.contains("UTM");
    Some(
        !projected && (text.contains("GEOGCS") || text.contains("WGS 84") || text.contains("4326")),
    )
}

/// Sistema de coordenadas de un world file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crs {
    /// Grados WGS84 (EPSG:4326).
    Wgs84,
    /// Metros Web Mercator (EPSG:3857).
    WebMercator,
}

/// Detecta el CRS del world file: primero el .prj hermano (3857/Pseudo-Mercator
/// antes que WGS84, porque el WKT de 3857 también menciona WGS 84/4326), y si
/// no hay .prj reconocible, la magnitud de las coordenadas (>180 ⇒ metros).
pub fn detect_crs(image_path: &Path, world: &WorldFile) -> Crs {
    if let Ok(text) = std::fs::read_to_string(image_path.with_extension("prj")) {
        let upper = text.to_uppercase();
        if upper.contains("3857")
            || upper.contains("PSEUDO-MERCATOR")
            || upper.contains("PSEUDO_MERCATOR")
        {
            return Crs::WebMercator;
        }
        if upper.contains("WGS 84") || upper.contains("4326") {
            return Crs::Wgs84;
        }
        // .prj desconocido (p. ej. UTM): se asume WGS84 y analyze_flight avisa.
        return Crs::Wgs84;
    }
    if world.origin_x.abs() > 180.0 || world.origin_y.abs() > 180.0 {
        Crs::WebMercator
    } else {
        Crs::Wgs84
    }
}

/// World file + CRS detectado, con la geometría siempre salida en WGS84.
#[derive(Debug, Clone)]
pub struct Georef {
    world: WorldFile,
    crs: Crs,
}

impl Georef {
    pub fn new(image_path: &Path, world: WorldFile) -> Self {
        let crs = detect_crs(image_path, &world);
        Self { world, crs }
    }

    pub fn crs(&self) -> Crs {
        self.crs
    }

    pub fn world(&self) -> &WorldFile {
        &self.world
    }

    /// Reproyecta un punto del world file a WGS84; en 3857 usa
    /// `crate::atlas::unproject`, que devuelve [lat, lon], y sale [lon, lat].
    fn to_wgs84(&self, x: f64, y: f64) -> (f64, f64) {
        match self.crs {
            Crs::Wgs84 => (x, y),
            Crs::WebMercator => {
                let [lat, lon] = crate::atlas::unproject([x, y]);
                (lon, lat)
            }
        }
    }

    /// Esquina de la caja como polígono cerrado en WGS84 (lon, lat).
    pub fn polygon(&self, bbox: (f64, f64, f64, f64)) -> Vec<[f64; 2]> {
        self.world
            .bbox_to_polygon(bbox.0, bbox.1, bbox.2, bbox.3)
            .iter()
            .map(|[x, y]| {
                let (lon, lat) = self.to_wgs84(*x, *y);
                [lon, lat]
            })
            .collect()
    }

    /// Centro de la caja en WGS84 (lon, lat).
    pub fn center(&self, bbox: (f64, f64, f64, f64)) -> (f64, f64) {
        let (x, y) = self.world.bbox_center(bbox.0, bbox.1, bbox.2, bbox.3);
        self.to_wgs84(x, y)
    }

    /// Área de la caja en m² corregida por el CRS: en Web Mercator los metros
    /// proyectados se multiplican por cos(lat) para pasar a metros de terreno.
    pub fn area_m2(&self, bbox: (f64, f64, f64, f64)) -> f64 {
        let (xmin, ymin, xmax, ymax) = bbox;
        match self.crs {
            Crs::Wgs84 => self.world.bbox_area_m2(xmin, ymin, xmax, ymax),
            Crs::WebMercator => {
                let (x0, y0) = self.world.pixel_to_world(xmin, ymin);
                let (x1, y1) = self.world.pixel_to_world(xmax, ymax);
                let [lat_c, _] = crate::atlas::unproject([(x0 + x1) / 2., (y0 + y1) / 2.]);
                let cos = lat_c.to_radians().cos().abs().max(0.01);
                ((x1 - x0).abs() * cos * (y1 - y0).abs() * cos).abs()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_file_affine_and_area() {
        let dir = std::env::temp_dir().join(format!("cometa-geo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pgw = dir.join("zona-a-color.pgw");
        std::fs::write(
            &pgw,
            "0.00001\n0.0\n0.0\n-0.00001\n1.08752785353543\n41.20453403225538\n",
        )
        .unwrap();
        let world = WorldFile::from_path(&pgw).unwrap();
        let (lon, lat) = world.pixel_to_world(0.0, 0.0);
        assert!((lon - 1.08752785353543).abs() < 1e-12);
        assert!((lat - 41.20453403225538).abs() < 1e-12);
        let polygon = world.bbox_to_polygon(0.0, 0.0, 10.0, 10.0);
        assert_eq!(polygon.len(), 5);
        assert_eq!(polygon[0], polygon[4]);
        assert!(world.bbox_area_m2(0.0, 0.0, 10.0, 10.0) > 0.0);

        let image = dir.join("zona-a-color.png");
        std::fs::write(&image, b"png").unwrap();
        assert_eq!(find_world_file(&image), Some(pgw.clone()));
        // A sibling with only a shared prefix must not be used as world file.
        let only_prefixed = dir.join("zona-a-color2.png");
        std::fs::write(&only_prefixed, b"png").unwrap();
        assert_eq!(find_world_file(&only_prefixed), None);
        std::fs::write(dir.join("zona-a-color.prj"), b"GEOGCS[\"WGS 84\"]").unwrap();
        assert_eq!(crs_is_wgs84(&image), Some(true));
        // A projected UTM WKT mentions WGS 84 but is not geographic degrees.
        std::fs::write(
            dir.join("zona-a-color.prj"),
            b"PROJCS[\"WGS 84 / UTM zone 30N\",GEOGCS[\"WGS 84\"]]",
        )
        .unwrap();
        assert_eq!(crs_is_wgs84(&image), Some(false));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn web_mercator_worldfile_reprojects_to_wgs84() {
        let dir = std::env::temp_dir().join(format!("cometa-geo3857-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Ortofoto EPSG:3857 sobre Barcelona: 0.5 m/px proyectados.
        let gps = [41.38, 2.17];
        let [cx, cy] = crate::atlas::project(gps);
        let px_m = 0.5;
        let pgw = dir.join("ortho-3857.pgw");
        std::fs::write(
            &pgw,
            format!(
                "{px_m}\n0.0\n0.0\n-{px_m}\n{:.6}\n{:.6}\n",
                cx + px_m / 2.,
                cy + px_m / 2.
            ),
        )
        .unwrap();
        let world = WorldFile::from_path(&pgw).unwrap();
        // Sin .prj: la magnitud (>180 m) delata Web Mercator.
        assert_eq!(
            detect_crs(&dir.join("ortho-3857.png"), &world),
            Crs::WebMercator
        );
        // El WKT oficial de 3857 también se detecta (aunque mencione WGS 84).
        std::fs::write(dir.join("ortho-3857.prj"), crate::atlas::PRJ_3857).unwrap();
        let geo = Georef::new(&dir.join("ortho-3857.png"), world);
        assert_eq!(geo.crs(), Crs::WebMercator);
        // Centro de una caja de 100×100 px ≈ el origen del world file.
        let (lon, lat) = geo.center((0.0, 0.0, 100.0, 100.0));
        assert!(
            (lat - gps[0]).abs() < 0.01 && (lon - gps[1]).abs() < 0.01,
            "got {lat}, {lon}"
        );
        // Polígono cerrado en WGS84 (lon, lat).
        let polygon = geo.polygon((0.0, 0.0, 100.0, 100.0));
        assert_eq!(polygon.len(), 5);
        assert_eq!(polygon[0], polygon[4]);
        assert!(polygon
            .iter()
            .all(|[lon, lat]| (-180.0..=180.0).contains(lon) && (-90.0..=90.0).contains(lat)));
        // Área corregida: 50×50 m proyectados → (50·cos lat)² de terreno.
        let area = geo.area_m2((0.0, 0.0, 100.0, 100.0));
        let cos2 = gps[0].to_radians().cos().powi(2);
        assert!((area - 2_500.0 * cos2).abs() < 1.0, "got {area}");
        // WGS84 se comporta como antes: identidad + área original.
        let wgs = dir.join("wgs.pgw");
        std::fs::write(&wgs, "0.00001\n0.0\n0.0\n-0.00001\n2.17\n41.38\n").unwrap();
        let wgs_world = WorldFile::from_path(&wgs).unwrap();
        let geo_wgs = Georef::new(&dir.join("no-prj.png"), wgs_world);
        assert_eq!(geo_wgs.crs(), Crs::Wgs84);
        assert_eq!(
            geo_wgs.polygon((0.0, 0.0, 10.0, 10.0)),
            wgs_world.bbox_to_polygon(0.0, 0.0, 10.0, 10.0)
        );
        assert!(
            (geo_wgs.area_m2((0.0, 0.0, 10.0, 10.0))
                - wgs_world.bbox_area_m2(0.0, 0.0, 10.0, 10.0))
            .abs()
                < 1e-9
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
