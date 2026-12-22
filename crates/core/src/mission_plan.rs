//! Planes de misión: waypoints ordenados, rejilla de cobertura (boustrophedon),
//! intercambio GPX/KML y chequeo de despeje del terreno con el DEM local.
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// Tope de seguridad para rejillas patológicas (polígonos en espiral, etc.).
pub const MAX_WAYPOINTS: usize = 5_000;

/// Heights a plan may fly, over the take-off point. The editor, the import and
/// the upload, the last gate before the aircraft, all use these.
pub const ALT_RANGE_M: RangeInclusive<f64> = 5.0..=120.0;
/// How long it may wait at a point.
pub const HOLD_RANGE_S: RangeInclusive<f64> = 0.0..=600.0;

/// Largest GPX accepted: far above [`MAX_WAYPOINTS`] points written by Cometa.
pub const MAX_GPX_BYTES: usize = 4 * 1024 * 1024;

/// Un waypoint de misión. `alt_m` es la altura relativa al origen del plan,
/// `hold_s` el tiempo de hovered y `photo` si dispara al llegar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Waypoint {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: f64,
    pub hold_s: f64,
    pub photo: bool,
}

/// Misión completa: waypoints en orden de vuelo más los parámetros del plan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MissionPlan {
    pub id: String,
    pub name: String,
    /// Segundos unix de creación.
    pub created_at: i64,
    pub cruise_speed_ms: f64,
    /// Nobody flies it: it stays in the file so that Cometa 1.x can open the plan.
    pub rth_alt_m: f64,
    pub waypoints: Vec<Waypoint>,
}

/// Muestra de menor margen del tramo que termina en el punto indicado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearanceWarning {
    pub index: usize,
    pub lat: f64,
    pub lon: f64,
    /// Despeje estimado sobre el DEM (metros).
    pub clearance_m: f64,
    /// Margen mínimo pedido (metros).
    pub margin_m: f64,
}

/// A single calculation feeds the chart and warnings. Missing samples break
/// the terrain line and never imply a zero elevation or a checked clearance.
#[derive(Debug, Default)]
pub struct TerrainProfile {
    pub origin_m: Option<f64>,
    pub points: Vec<TerrainPoint>,
    pub warnings: Vec<ClearanceWarning>,
}

#[derive(Debug)]
pub struct TerrainPoint {
    pub dist_m: f64,
    pub ground_m: Option<f64>,
    pub planned_m: Option<f64>,
}

impl TerrainProfile {
    pub fn incomplete(&self) -> bool {
        self.points.is_empty()
            || self.origin_m.is_none()
            || self
                .points
                .iter()
                .any(|p| p.ground_m.is_none() || p.planned_m.is_none())
    }
}

impl MissionPlan {
    /// Crea un plan con id estable derivado de nombre, fecha y waypoints.
    pub fn new(name: &str, waypoints: Vec<Waypoint>, cruise_speed_ms: f64, rth_alt_m: f64) -> Self {
        let created_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut plan = Self {
            id: String::new(),
            name: name.to_string(),
            created_at,
            cruise_speed_ms,
            rth_alt_m,
            waypoints,
        };
        plan.id = Self::compute_id(&plan);
        plan
    }

    fn compute_id(plan: &MissionPlan) -> String {
        let payload = serde_json::to_vec(&serde_json::json!({
            "name": plan.name,
            "created_at": plan.created_at,
            "waypoints": plan.waypoints,
        }))
        .unwrap_or_default();
        crate::update::sha256_hex(&payload)[..12].to_string()
    }

    /// Guarda el plan de forma atómica en `<flights>/plans/<id>.json`.
    pub fn save(&self, flights_dir: &Path) -> Result<PathBuf, String> {
        self.validate()?;
        let path = plans_dir(flights_dir).join(format!("{}.json", self.id));
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::cred::atomic_write_text(&path, &text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let plan: Self = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        plan.validate()?;
        Ok(plan)
    }

    fn validate(&self) -> Result<(), String> {
        let params_ok = self.cruise_speed_ms.is_finite()
            && self.cruise_speed_ms > 0.0
            && self.rth_alt_m.is_finite()
            && self.rth_alt_m >= 0.0;
        if !params_ok
            || self.id.is_empty()
            || self.id.len() > 128
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || self.waypoints.len() > MAX_WAYPOINTS
            || self.waypoints.iter().any(|p| {
                !(-90.0..=90.0).contains(&p.lat)
                    || !(-180.0..=180.0).contains(&p.lon)
                    || !p.alt_m.is_finite()
                    || !p.hold_s.is_finite()
                    || p.hold_s < 0.0
            })
        {
            return Err("Plan no válido".into());
        }
        Ok(())
    }

    /// Todos los planes guardados en `<flights>/plans/*.json`, más antiguos
    /// primero; los ficheros ilegibles se omiten (la lista nunca falla).
    pub fn load_all(flights_dir: &Path) -> Vec<MissionPlan> {
        let mut out: Vec<MissionPlan> = std::fs::read_dir(plans_dir(flights_dir))
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| {
                        let path = entry.path();
                        if path.extension().is_some_and(|e| e == "json") {
                            MissionPlan::load(&path).ok()
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by_key(|plan| plan.created_at);
        out
    }

    /// Heights in the stored plan are relative to the origin. Both curves
    /// and the minimum per leg use the same positions and the same reference.
    pub fn terrain_profile(
        &self,
        store: &mut crate::atlas::dem::DemStore,
        origin: [f64; 2],
        min_margin_m: f64,
    ) -> TerrainProfile {
        let origin_m = store.sample_elevation(origin[0], origin[1]);
        let coords: Vec<_> = self.waypoints.iter().map(|w| [w.lat, w.lon]).collect();
        let mut profile = TerrainProfile {
            origin_m,
            ..Default::default()
        };
        for p in store.profile(&coords, 25.) {
            let from = self.waypoints[p.index.saturating_sub(1)].alt_m;
            let to = self.waypoints[p.index].alt_m;
            let planned_m = origin_m
                .map(|origin| origin + from + (to - from) * p.fraction)
                .filter(|m| m.is_finite());
            profile.points.push(TerrainPoint {
                dist_m: p.dist_m,
                ground_m: p.ground_m,
                planned_m,
            });
            let Some((alt, ground)) = planned_m.zip(p.ground_m) else {
                continue;
            };
            let clearance_m = alt - ground;
            if clearance_m < min_margin_m {
                let warning = ClearanceWarning {
                    index: p.index,
                    lat: p.lat,
                    lon: p.lon,
                    clearance_m,
                    margin_m: min_margin_m,
                };
                if let Some(prev) = profile.warnings.last_mut().filter(|w| w.index == p.index) {
                    if clearance_m < prev.clearance_m {
                        *prev = warning;
                    }
                } else {
                    profile.warnings.push(warning);
                }
            }
        }
        profile
    }

    // Export can run before saving a plan. Check the same geographic bounds
    // and reject invalid XML or numeric data before replacing an older export.
    fn export_origin(&self, origin_m: Option<f64>) -> Result<Option<f64>, String> {
        self.validate()?;
        let origin = origin_m.filter(|h| h.is_finite());
        if self.waypoints.is_empty()
            || self
                .waypoints
                .iter()
                .any(|wp| !(origin.unwrap_or(0.) + wp.alt_m).is_finite())
            || self.name.chars().any(|c| {
                (c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
                    || matches!(c, '\u{fffe}' | '\u{ffff}')
            })
        {
            return Err("Plan no válido".into());
        }
        Ok(origin)
    }

    /// The GPX elevation field is optional. Always preserve the original
    /// relative height in a namespaced extension, including on 2D export.
    pub fn export_gpx(&self, path: &Path, origin_m: Option<f64>) -> Result<PathBuf, String> {
        let origin_m = self.export_origin(origin_m)?;
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <gpx version=\"1.1\" creator=\"Cometa\" xmlns=\"http://www.topografix.com/GPX/1/1\" xmlns:cometa=\"https://josete734.github.io/cometa/gpx/1\">\n",
        );
        let name = xml_escape(&self.name);
        out.push_str(&format!(
            "  <metadata><name>{name}</name></metadata>\n  <rte><name>{name}</name>\n"
        ));
        for (i, wp) in self.waypoints.iter().enumerate() {
            let ele = origin_m
                .map(|h| format!("<ele>{:.2}</ele>", h + wp.alt_m))
                .unwrap_or_default();
            // GPX 1.1 uses [-180, 180). Canonicalise *after* rounding.
            let mut lon = format!("{:.7}", wp.lon);
            if lon == "180.0000000" {
                lon.insert(0, '-');
            }
            out.push_str(&format!(
                "    <rtept lat=\"{:.7}\" lon=\"{lon}\">{ele}<name>WP{}</name><extensions><cometa:relativeHeightM>{}</cometa:relativeHeightM><cometa:holdS>{}</cometa:holdS><cometa:photo>{}</cometa:photo></extensions></rtept>\n",
                wp.lat,i+1,wp.alt_m,wp.hold_s,wp.photo
            ));
        }
        out.push_str("  </rte>\n</gpx>\n");
        crate::cred::atomic_write_text(path, &out).map_err(|e| e.to_string())?;
        Ok(path.to_path_buf())
    }

    /// Export a ground track when the elevation at the origin is unknown.
    pub fn export_kml(&self, path: &Path, origin_m: Option<f64>) -> Result<PathBuf, String> {
        let origin_m = self.export_origin(origin_m)?;
        let mode = if origin_m.is_some() {
            "absolute"
        } else {
            "clampToGround"
        };
        let coords: Vec<String> = self
            .waypoints
            .iter()
            .map(|wp| {
                let xy = format!("{:.7},{:.7}", wp.lon, wp.lat);
                match origin_m {
                    Some(h) => format!("{xy},{:.2}", h + wp.alt_m),
                    None => xy,
                }
            })
            .collect();
        let geometry = if coords.len() == 1 {
            "Point"
        } else {
            "LineString"
        };
        let name = xml_escape(&self.name);
        let out = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <kml xmlns=\"http://www.opengis.net/kml/2.2\">\n  \
             <Document>\n    <name>{name}</name>\n    <Placemark>\n      \
             <name>{name}</name>\n      <{geometry}>\n        <altitudeMode>{mode}</altitudeMode>\n        \
             <coordinates>{}</coordinates>\n      </{geometry}>\n    </Placemark>\n  \
             </Document>\n</kml>\n",
            coords.join(" ")
        );
        crate::cred::atomic_write_text(path, &out).map_err(|e| e.to_string())?;
        Ok(path.to_path_buf())
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Carpeta de planes de misión dentro de la carpeta de vuelo.
pub fn plans_dir(flights_dir: &Path) -> PathBuf {
    flights_dir.join("plans")
}

/// Why a GPX was not imported: a Spanish sentence with `~` where each figure
/// goes, so the interface can translate it.
#[derive(Debug, PartialEq)]
pub struct GpxError {
    pub why: &'static str,
    pub figures: Vec<f64>,
}

impl From<&'static str> for GpxError {
    fn from(why: &'static str) -> Self {
        Self {
            why,
            figures: Vec::new(),
        }
    }
}

/// Lee los puntos `<wpt>` y `<rtept>` de un GPX 1.1 sin dependencia de XML:
/// lee las extensiones `cometa:` de altura relativa (obligatoria), espera y foto
/// (opcionales: sin ellas, 0 s y sin foto). Una elevación absoluta requiere
/// conversión previa. Los errores van en español, listos para mostrar.
pub fn import_gpx(text: &str) -> Result<Vec<Waypoint>, GpxError> {
    if text.len() > MAX_GPX_BYTES {
        return Err("El GPX es demasiado grande (máximo 4 MB)".into());
    }
    let mut out = Vec::new();
    for tag in ["wpt", "rtept"] {
        let mut rest = text;
        while let Some(pos) = rest.find(&format!("<{tag}")) {
            let head_start = pos + 1 + tag.len();
            let head_end = rest[head_start..]
                .find('>')
                .ok_or("Puntos GPX no válidos")?;
            let head = &rest[head_start..head_start + head_end];
            // An empty point cannot borrow the relative height of its successor.
            if head.trim_end().ends_with('/') {
                return Err("Falta la altura relativa al origen".into());
            }
            let body = &rest[head_start + head_end + 1..];
            let close = format!("</{tag}>");
            let close_pos = body.find(&close).ok_or("Puntos GPX no válidos")?;
            let element = &body[..close_pos];
            if element.contains(&format!("<{tag}")) {
                return Err("Puntos GPX no válidos".into());
            }
            if let (Some(Ok(lat)), Some(Ok(lon))) = (attr(head, "lat"), attr(head, "lon")) {
                let relative = extension(element, "relativeHeightM")?
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or("Falta la altura relativa al origen")?;
                let hold_s = match extension(element, "holdS")? {
                    Some(v) => v
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= 0.0)
                        .ok_or("Tiempo de espera GPX no válido")?,
                    None => 0.0,
                };
                let photo = match extension(element, "photo")? {
                    Some(v) => v.parse().map_err(|_| "Marca de foto GPX no válida")?,
                    None => false,
                };
                if !(-90.0..=90.0).contains(&lat)
                    || !(-180.0..=180.0).contains(&lon)
                    || out.len() >= MAX_WAYPOINTS
                {
                    return Err("Puntos GPX no válidos".into());
                }
                for (value, range, why) in [
                    (
                        relative,
                        ALT_RANGE_M,
                        "El punto ~ del GPX está a ~ m de altura: Cometa vuela entre ~ y ~ m",
                    ),
                    (
                        hold_s,
                        HOLD_RANGE_S,
                        "El punto ~ del GPX espera ~ s: Cometa admite de ~ a ~ s",
                    ),
                ] {
                    if !range.contains(&value) {
                        return Err(GpxError {
                            why,
                            figures: vec![
                                (out.len() + 1) as f64,
                                value,
                                *range.start(),
                                *range.end(),
                            ],
                        });
                    }
                }
                out.push(Waypoint {
                    lat,
                    lon,
                    alt_m: relative,
                    hold_s,
                    photo,
                });
            } else {
                return Err("Puntos GPX no válidos".into());
            }
            rest = &body[close_pos + close.len()..];
        }
    }
    if out.is_empty() {
        return Err("El GPX no contiene puntos".into());
    }
    Ok(out)
}

/// Text of a `<cometa:name>` extension inside one point, if present.
fn extension<'a>(element: &'a str, name: &str) -> Result<Option<&'a str>, &'static str> {
    let Some((_, value)) = element.split_once(&format!("<cometa:{name}>")) else {
        return Ok(None);
    };
    let (value, _) = value
        .split_once(&format!("</cometa:{name}>"))
        .ok_or("Puntos GPX no válidos")?;
    Ok(Some(value.trim()))
}

/// Valor de un atributo XML en la cabecera de una etiqueta. El nombre debe
/// ir precedido de espacio o del inicio (nada de `xlat=` por `lat=`).
fn attr(head: &str, name: &str) -> Option<Result<f64, ()>> {
    let pat = format!("{name}=\"");
    let mut from = 0usize;
    loop {
        let pos = head[from..].find(&pat)? + from;
        if pos == 0 || head[..pos].ends_with(char::is_whitespace) {
            let start = pos + pat.len();
            let end = head[start..].find('"')? + start;
            return Some(head[start..end].parse::<f64>().map_err(|_| ()));
        }
        from = pos + 1;
    }
}

/// Rejilla de cobertura boustrophedon sobre `polygon` (anillo `[lat, lon]`).
///
/// Las líneas de vuelo corren en la dirección `angle_deg` (0° = este-oeste),
/// separadas `spacing_m` de terreno y subdivididas cada `spacing_m` para
/// disparar foto. El cálculo se hace en el plano Mercator (conformidad: los
/// ángulos se conservan) escalando el separador por cos(lat) del centro.
pub fn generate_survey_grid(
    polygon: &[[f64; 2]],
    spacing_m: f64,
    angle_deg: f64,
    alt_m: f64,
) -> Result<Vec<Waypoint>, String> {
    if !(1.0..=50_000.0).contains(&spacing_m)
        || !alt_m.is_finite()
        || alt_m < 0.0
        || !angle_deg.is_finite()
        || polygon
            .iter()
            .any(|[lat, lon]| !(-90.0..=90.0).contains(lat) || !(-180.0..=180.0).contains(lon))
    {
        return Err("Separación o altitud no válidas".into());
    }
    let mut ring: Vec<[f64; 2]> = polygon.to_vec();
    if ring.len() > 1
        && (ring[0][0] - ring.last().unwrap()[0]).abs() < 1e-9
        && (ring[0][1] - ring.last().unwrap()[1]).abs() < 1e-9
    {
        ring.pop(); // anillo cerrado: el último punto repite el primero
    }
    if ring.len() < 3 {
        return Err("El polígono necesita al menos tres vértices".into());
    }
    let mut pts: Vec<[f64; 2]> = ring.iter().map(|p| crate::atlas::project(*p)).collect();
    let centroid = [
        pts.iter().map(|p| p[0]).sum::<f64>() / pts.len() as f64,
        pts.iter().map(|p| p[1]).sum::<f64>() / pts.len() as f64,
    ];
    let [clat, _] = crate::atlas::unproject(centroid);
    let cos_lat = clat.to_radians().cos().abs().max(0.01);
    let spacing = spacing_m / cos_lat; // separador en metros proyectados
    let rad = -angle_deg.to_radians();
    rotate(&mut pts, centroid, rad);
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in &pts {
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let mut out: Vec<Waypoint> = Vec::new();
    let mut line = 0usize;
    let mut y = min_y + spacing * 0.5;
    let limit = || "Rejilla demasiado grande. Acerca el mapa o aumenta la separación.".to_string();
    // Bound the work before sampling. The world view may span millions of
    // positions in a single row, even when there are only four corners.
    if ((max_y - y) / spacing).ceil() > MAX_WAYPOINTS as f64 {
        return Err(limit());
    }
    while y < max_y {
        // Intersecciones de la horizontal con las aristas del polígono.
        let mut xs: Vec<f64> = Vec::new();
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            if (a[1] <= y && y < b[1]) || (b[1] <= y && y < a[1]) {
                let t = (y - a[1]) / (b[1] - a[1]);
                xs.push(a[0] + (b[0] - a[0]) * t);
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        // Emparejamiento par-impar; un tramo suelto sin par se descarta.
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let (x_from, x_to) = if line.is_multiple_of(2) {
                (pair[0], pair[1])
            } else {
                (pair[1], pair[0]) // boustrophedon: líneas alternas en sentido contrario
            };
            let len = (x_to - x_from).abs();
            let steps = ((len / spacing).ceil() as usize).max(1);
            if steps > MAX_WAYPOINTS.saturating_sub(out.len()) {
                return Err(limit());
            }
            for step in 0..=steps {
                let x = x_from + (x_to - x_from) * step as f64 / steps as f64;
                let mut local = [x, y];
                rotate(std::slice::from_mut(&mut local), centroid, -rad);
                let [lat, lon] = crate::atlas::unproject(local);
                let wp = Waypoint {
                    lat,
                    lon,
                    alt_m,
                    hold_s: 0.0,
                    photo: true,
                };
                let skip = out.last().is_some_and(|last| {
                    (last.lat - lat).abs() < 1e-9 && (last.lon - lon).abs() < 1e-9
                });
                if !skip {
                    out.push(wp);
                }
            }
        }
        if out.len() > MAX_WAYPOINTS {
            return Err(limit());
        }
        y += spacing;
        line += 1;
    }
    if out.is_empty() {
        return Err("El polígono no contiene líneas de vuelo".into());
    }
    Ok(out)
}

/// Rota puntos alrededor de `center` por `rad` (radián, positivo antihorario).
fn rotate(points: &mut [[f64; 2]], center: [f64; 2], rad: f64) {
    let (sin, cos) = rad.sin_cos();
    for [x, y] in points.iter_mut() {
        let (dx, dy) = (*x - center[0], *y - center[1]);
        *x = center[0] + dx * cos - dy * sin;
        *y = center[1] + dx * sin + dy * cos;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::dem::{tile_of, write_pack, DemStore};
    use std::path::PathBuf;

    /// Codifica una tesela Terrarium plana (la prueba vive fuera de dem.rs a
    /// propósito: no ensancha su API pública por conveniencia de tests).
    fn flat_tile_png(elev_m: f64) -> Vec<u8> {
        let n = ((elev_m + 32768.0) * 256.0)
            .round()
            .clamp(0.0, 16_777_215.0) as u64;
        let rgb = image::Rgb([(n >> 16) as u8, ((n >> 8) & 255) as u8, (n & 255) as u8]);
        let img = image::RgbImage::from_pixel(256, 256, rgb);
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cometa-plan-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_oversized_grids_and_invalid_plan_paths_before_writing() {
        let wide = [[40., -110.], [40., 110.], [40.001, 110.], [40.001, -110.]];
        for angle in [0., 90.] {
            assert!(generate_survey_grid(&wide, 1., angle, 25.)
                .unwrap_err()
                .contains("Rejilla"));
        }
        let root = tempfile::tempdir().unwrap();
        let mut plan = MissionPlan::new("one", vec![], 5.0, 40.0);
        plan.id = "../bad".into();
        assert!(plan.save(root.path()).is_err());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }

    /// Cuadrado de 300×300 m proyectados centrado en Barcelona.
    fn square_300() -> Vec<[f64; 2]> {
        let c = crate::atlas::project([41.5, 2.1]);
        [
            [c[0] - 150., c[1] - 150.],
            [c[0] + 150., c[1] - 150.],
            [c[0] + 150., c[1] + 150.],
            [c[0] - 150., c[1] + 150.],
        ]
        .iter()
        .map(|[x, y]| crate::atlas::unproject([*x, *y]))
        .collect()
    }

    #[test]
    fn rejects_non_finite_waypoint_and_speed_values() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = MissionPlan::new(
            "nan",
            vec![Waypoint {
                lat: 41.5,
                lon: 2.1,
                alt_m: 30.,
                hold_s: 0.,
                photo: false,
            }],
            5.0,
            40.0,
        );
        assert!(plan.save(dir.path()).is_ok());
        plan.waypoints[0].alt_m = f64::NAN;
        assert!(plan.save(dir.path()).is_err());
        plan.waypoints[0].alt_m = 30.;
        plan.waypoints[0].hold_s = f64::INFINITY;
        assert!(plan.save(dir.path()).is_err());
        plan.waypoints[0].hold_s = 0.;
        plan.cruise_speed_ms = f64::NAN;
        assert!(plan.save(dir.path()).is_err());
    }

    #[test]
    fn survey_grid_is_boustrophedon_and_inside_the_polygon() {
        // 300 m / (50 m / cos lat) ≈ 4.49 → 4 líneas de 5 tramos (6 puntos).
        let wps = generate_survey_grid(&square_300(), 50., 0., 60.).unwrap();
        assert_eq!(wps.len(), 24);
        assert!(wps.iter().all(|w| w.photo && w.alt_m == 60.));
        // Dentro del bbox del polígono (margen de una esquina de tile).
        let [clat, clon] = [41.5, 2.1];
        for w in &wps {
            let dx = (w.lon - clon).abs() * 111_320. * clat.to_radians().cos();
            let dy = (w.lat - clat).abs() * 110_574.;
            assert!(dx < 250. && dy < 250., "waypoint outside: {:?}", w);
        }
        // Línea 0 de oeste a este, línea 1 de este a oeste (boustrophedon).
        let first_line = &wps[..6];
        let second_line = &wps[6..12];
        assert!(
            first_line[0].lon < first_line[3].lon,
            "line 0 must run west→east"
        );
        assert!(
            second_line[0].lon > second_line[3].lon,
            "line 1 must run east→west"
        );
        // Pasos consecutivos dentro de línea: ≤ spacing de terreno (la
        // subdivisión reparte la línea en tramos iguales que no la exceden).
        let step = crate::atlas::distance(
            [first_line[0].lat, first_line[0].lon],
            [first_line[1].lat, first_line[1].lon],
        );
        assert!(step > 0. && step <= 50. * 1.05, "step {step}");
        // Rotar 90° reorienta las líneas pero sigue cubriendo el polígono.
        let rotated = generate_survey_grid(&square_300(), 50., 90., 60.).unwrap();
        assert!(!rotated.is_empty() && rotated.len() <= MAX_WAYPOINTS);
        // Errores: polígono degenerado y separación imposible.
        assert!(generate_survey_grid(&[[41.5, 2.1], [41.501, 2.1]], 50., 0., 60.).is_err());
        assert!(generate_survey_grid(&square_300(), 0., 0., 60.).is_err());
    }

    #[test]
    fn exports_validate_unsaved_plans_and_canonicalise_gpx_at_the_dateline() {
        let dir = tempfile::tempdir().unwrap();
        let gpx = dir.path().join("route.gpx");
        let kml = dir.path().join("route.kml");
        let waypoints = [180., 179.99999999, -180., 179.9999999]
            .into_iter()
            .map(|lon| Waypoint {
                lat: 1.,
                lon,
                alt_m: 25.,
                hold_s: 0.,
                photo: false,
            })
            .collect();
        let mut plan = MissionPlan::new("Dateline", waypoints, 5., 40.);
        plan.export_gpx(&gpx, None).unwrap();
        plan.export_kml(&kml, None).unwrap();
        let original = std::fs::read_to_string(&gpx).unwrap();
        let original_kml = std::fs::read_to_string(&kml).unwrap();
        let parsed = import_gpx(&original).unwrap();
        assert_eq!(
            parsed.iter().map(|p| p.lon).collect::<Vec<_>>(),
            [-180., -180., -180., 179.9999999]
        );
        assert_eq!(plan.waypoints[0].lon, 180.);
        for (lat, lon, alt) in [(0., 180.1, 25.), (-91., 10., 25.), (0., 0., f64::NAN)] {
            plan.waypoints[0].lat = lat;
            plan.waypoints[0].lon = lon;
            plan.waypoints[0].alt_m = alt;
            assert!(plan.export_gpx(&gpx, None).is_err());
            assert!(plan.export_kml(&kml, None).is_err());
        }
        plan.waypoints[0].alt_m = 25.;
        plan.name.push('\0');
        assert!(plan.export_gpx(&gpx, None).is_err());
        assert!(plan.export_kml(&kml, None).is_err());
        assert_eq!(std::fs::read_to_string(gpx).unwrap(), original);
        assert_eq!(std::fs::read_to_string(kml).unwrap(), original_kml);
    }

    #[test]
    fn gpx_never_pairs_a_missing_height_with_the_next_point() {
        let second = r#"<rtept lat="3" lon="4"><extensions><cometa:relativeHeightM>35</cometa:relativeHeightM></extensions></rtept>"#;
        assert_eq!(import_gpx(second).unwrap()[0].alt_m, 35.);
        for first in [r#"<rtept lat="1" lon="2"/>"#, r#"<rtept lat="1" lon="2">"#] {
            assert!(import_gpx(&format!("{first}{second}")).is_err());
        }
    }

    #[test]
    fn gpx_import_rejects_bad_hold_photo_and_oversized_files() {
        let point = |extra: &str| {
            format!(
                r#"<rtept lat="1" lon="2"><extensions><cometa:relativeHeightM>30</cometa:relativeHeightM>{extra}</extensions></rtept>"#
            )
        };
        let plain = import_gpx(&point("")).unwrap();
        assert_eq!((plain[0].hold_s, plain[0].photo), (0., false));
        for bad in [
            "<cometa:holdS>-1</cometa:holdS>",
            "<cometa:holdS>NaN</cometa:holdS>",
            "<cometa:holdS>1",
            "<cometa:photo>quizá</cometa:photo>",
        ] {
            assert!(import_gpx(&point(bad)).is_err(), "{bad}");
        }
        let huge = point("") + &" ".repeat(MAX_GPX_BYTES);
        assert!(import_gpx(&huge)
            .unwrap_err()
            .why
            .contains("demasiado grande"));
    }

    #[test]
    fn gpx_import_keeps_heights_and_waits_inside_what_the_editor_allows() {
        let point = |alt: f64, hold: f64| {
            format!(
                r#"<rtept lat="1" lon="2"><extensions><cometa:relativeHeightM>{alt}</cometa:relativeHeightM><cometa:holdS>{hold}</cometa:holdS></extensions></rtept>"#
            )
        };
        assert!(import_gpx(&(point(5., 0.) + &point(120., 600.))).is_ok());
        for (alt, hold, value) in [(4.9, 0., 4.9), (121., 0., 121.), (30., 601., 601.)] {
            let error = import_gpx(&(point(30., 0.) + &point(alt, hold))).unwrap_err();
            assert_eq!(error.figures[..2], [2., value]);
        }
    }

    #[test]
    fn plan_save_load_and_gpx_kml_roundtrip() {
        let dir = temp("roundtrip");
        let wps = vec![
            Waypoint {
                lat: 41.5,
                lon: 2.1,
                alt_m: 60.,
                hold_s: 0.,
                photo: true,
            },
            Waypoint {
                lat: 41.501,
                lon: 2.101,
                alt_m: 55.,
                hold_s: 2.5,
                photo: false,
            },
        ];
        let plan = MissionPlan::new("Cobertura & test", wps.clone(), 8.0, 40.0);
        assert_eq!(plan.id.len(), 12);
        // Id estable para el mismo contenido; distinto con otros waypoints.
        let mut same = MissionPlan::new("Cobertura & test", wps.clone(), 8.0, 40.0);
        same.created_at = plan.created_at;
        same.id = MissionPlan::compute_id(&same);
        assert_eq!(same.id, plan.id);

        let path = plan.save(&dir).unwrap();
        assert_eq!(path, plans_dir(&dir).join(format!("{}.json", plan.id)));
        let loaded = MissionPlan::load(&path).unwrap();
        assert_eq!(loaded, plan);
        assert_eq!(MissionPlan::load_all(&dir), vec![plan.clone()]);

        // GPX export → import: mismas coordenadas (7 decimales) y altitud.
        let gpx = plan.export_gpx(&dir.join("route.gpx"), Some(120.)).unwrap();
        let text = std::fs::read_to_string(&gpx).unwrap();
        assert!(text.contains("<gpx version=\"1.1\""));
        assert!(text.contains("<rtept"));
        assert!(text.contains("Cobertura &amp; test"), "escapado XML");
        let imported = import_gpx(&text).unwrap();
        assert_eq!(imported.len(), 2);
        assert!((imported[0].lat - wps[0].lat).abs() < 1e-7);
        assert!((imported[0].lon - wps[0].lon).abs() < 1e-7);
        assert!((imported[0].alt_m - 60.).abs() < 0.05);
        assert!(imported[0].photo && !imported[1].photo);
        assert_eq!(imported[1].hold_s, 2.5);

        // KML 2.2: coordenadas lon,lat,alt.
        let kml = plan.export_kml(&dir.join("route.kml"), Some(120.)).unwrap();
        let kml_text = std::fs::read_to_string(&kml).unwrap();
        assert!(kml_text.contains("kml/2.2"));
        assert!(kml_text.contains(&format!("{:.7},{:.7}", wps[1].lon, wps[1].lat)));

        assert!(text.contains("<ele>180.00</ele>"));
        assert!(kml_text.contains("<altitudeMode>absolute</altitudeMode>"));
        assert!(kml_text.contains("2.1010000,41.5010000,175.00"));
        let gpx_flat =
            std::fs::read_to_string(plan.export_gpx(&dir.join("flat.gpx"), None).unwrap()).unwrap();
        assert!(!gpx_flat.contains("<ele>"));
        assert_eq!(import_gpx(&gpx_flat).unwrap()[1].alt_m, 55.);
        assert!(import_gpx("<wpt lat=\"1\" lon=\"2\"><ele>1200</ele></wpt>").is_err());
        let kml_flat =
            std::fs::read_to_string(plan.export_kml(&dir.join("flat.kml"), None).unwrap()).unwrap();
        assert!(kml_flat.contains("<altitudeMode>clampToGround</altitudeMode>"));
        assert!(kml_flat.contains("2.1010000,41.5010000</coordinates>"));
        // GPX corrupto: error claro.
        assert!(import_gpx("<gpx></gpx>").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn intermediate_ridge_uses_one_origin_and_interpolated_route_altitude() {
        let dir = temp("ridge");
        let p = dir.join("ridge.pmtiles");
        let (x, y) = tile_of(41.38, 2.17, 12);
        // Flat ends at 100 m, an intermediate ridge at 210 m and a separate origin at 120 m.
        write_pack(
            &p,
            &[
                (12, x, y, flat_tile_png(100.)),
                (12, x + 1, y, flat_tile_png(210.)),
                (12, x + 2, y, flat_tile_png(100.)),
                (12, x, y + 1, flat_tile_png(120.)),
            ],
        )
        .unwrap();
        let mut store = DemStore::open(&p).unwrap();
        let wp = |i, h| {
            let (lat, lon) = crate::atlas::dem::pixel_latlon(12, x + i, y, 128., 128.);
            Waypoint {
                lat,
                lon,
                alt_m: h,
                hold_s: 0.,
                photo: false,
            }
        };
        let plan = MissionPlan::new("Ridge", vec![wp(0, 20.), wp(2, 60.)], 5., 40.);
        let (a, b) = crate::atlas::dem::pixel_latlon(12, x, y + 1, 128., 128.);
        let t = plan.terrain_profile(&mut store, [a, b], 15.);
        assert!(!t.incomplete());
        assert_eq!(t.points[0].planned_m, Some(140.));
        assert_eq!(t.points.last().unwrap().planned_m, Some(180.));
        assert!((t.points[t.points.len() / 2].planned_m.unwrap() - 160.).abs() < 0.1);
        assert_eq!(t.warnings.len(), 1);
        assert_eq!(t.warnings[0].index, 1);
        assert!(t.warnings[0].clearance_m < 0.);
        let missing = plan.terrain_profile(&mut store, [0., 0.], 15.);
        assert!(missing.incomplete() && missing.origin_m.is_none());
        assert!(missing.points.iter().all(|p| p.planned_m.is_none()));
        drop(store);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn terrain_clearance_flags_thin_margins() {
        let dir = temp("clearance");
        let (x, y) = tile_of(41.38, 2.17, 12);
        let path = dir.join("dem.pmtiles");
        write_pack(&path, &[(12, x, y, flat_tile_png(100.0))]).unwrap();
        let mut store = DemStore::open(&path).unwrap();
        // Terreno plano a 100 m: el despeje es la altitud relativa.
        let plan = MissionPlan::new(
            "clearance",
            vec![
                Waypoint {
                    lat: 41.38,
                    lon: 2.17,
                    alt_m: 20.,
                    hold_s: 0.,
                    photo: false,
                },
                Waypoint {
                    lat: 41.38,
                    lon: 2.17,
                    alt_m: 40.,
                    hold_s: 0.,
                    photo: false,
                },
            ],
            8.0,
            40.0,
        );
        let warnings = plan
            .terrain_profile(&mut store, [41.38, 2.17], 30.0)
            .warnings;
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].index, 0);
        assert!((warnings[0].clearance_m - 20.).abs() < 0.5);
        assert_eq!(warnings[0].margin_m, 30.0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
