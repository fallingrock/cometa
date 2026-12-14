//! Planes de misión: waypoints ordenados, rejilla de cobertura (boustrophedon),
//! intercambio GPX/KML y chequeo de despeje del terreno con el DEM local.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Tope de seguridad para rejillas patológicas (polígonos en espiral, etc.).
pub const MAX_WAYPOINTS: usize = 5_000;

/// Un waypoint de misión. `alt_m` es la altura relativa al despegue (AGL),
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
    pub rth_alt_m: f64,
    pub waypoints: Vec<Waypoint>,
}

/// Un waypoint vuela con menos despeje que el margen exigido.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearanceWarning {
    pub index: usize,
    pub lat: f64,
    pub lon: f64,
    /// Despeje real del terreno en ese punto (metros).
    pub clearance_m: f64,
    /// Margen mínimo pedido (metros).
    pub margin_m: f64,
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
        let path = plans_dir(flights_dir).join(format!("{}.json", self.id));
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::cred::atomic_write_text(&path, &text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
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

    /// Despeje sobre el terreno para cada waypoint. El modelo asume altura
    /// relativa al despegue: el dron vuela a `terreno(home) + alt_m` MSL, así
    /// que una ladera que sube bajo la ruta reduce el despeje aunque la altitud
    /// configurada no cambie.
    pub fn terrain_clearance(
        &self,
        store: &mut crate::atlas::dem::DemStore,
        home: [f64; 2],
        min_margin_m: f64,
    ) -> Vec<ClearanceWarning> {
        let home_ground = store.elevation_m(home[0], home[1]);
        let mut out = Vec::new();
        for (index, wp) in self.waypoints.iter().enumerate() {
            let ground = store.elevation_m(wp.lat, wp.lon);
            let clearance = home_ground + wp.alt_m - ground;
            if clearance < min_margin_m {
                out.push(ClearanceWarning {
                    index,
                    lat: wp.lat,
                    lon: wp.lon,
                    clearance_m: clearance,
                    margin_m: min_margin_m,
                });
            }
        }
        out
    }

    /// GPX 1.1 con un `<rte>` de `<rtept>`; `ele` lleva la altitud relativa
    /// (los consumidores que la asuman MSL la verán desplazada, está documentado).
    pub fn export_gpx(&self, path: &Path) -> Result<PathBuf, String> {
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <gpx version=\"1.1\" creator=\"Cometa\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
        );
        out.push_str(&format!(
            "  <metadata><name>{}</name></metadata>\n  <rte><name>{}</name>\n",
            xml_escape(&self.name),
            xml_escape(&self.name)
        ));
        for (i, wp) in self.waypoints.iter().enumerate() {
            out.push_str(&format!(
                "    <rtept lat=\"{:.7}\" lon=\"{:.7}\"><ele>{:.1}</ele><name>WP{}</name></rtept>\n",
                wp.lat,
                wp.lon,
                wp.alt_m,
                i + 1
            ));
        }
        out.push_str("  </rte>\n</gpx>\n");
        crate::cred::atomic_write_text(path, &out).map_err(|e| e.to_string())?;
        Ok(path.to_path_buf())
    }

    /// KML 2.2 con la ruta como `<LineString>` (coordenadas lon,lat,alt).
    pub fn export_kml(&self, path: &Path) -> Result<PathBuf, String> {
        let coords: Vec<String> = self
            .waypoints
            .iter()
            .map(|wp| format!("{:.7},{:.7},{:.1}", wp.lon, wp.lat, wp.alt_m))
            .collect();
        let out = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <kml xmlns=\"http://www.opengis.net/kml/2.2\">\n  \
             <Document>\n    <name>{}</name>\n    <Placemark>\n      \
             <name>{}</name>\n      <LineString>\n        <tessellate>1</tessellate>\n        \
             <coordinates>{}</coordinates>\n      </LineString>\n    </Placemark>\n  \
             </Document>\n</kml>\n",
            xml_escape(&self.name),
            xml_escape(&self.name),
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

/// Lee los puntos `<wpt>` y `<rtept>` de un GPX 1.1 sin dependencia de XML:
/// altura del `<ele>` si existe. Los waypoints importados vuelan sin foto ni hover.
pub fn import_gpx(text: &str) -> Result<Vec<Waypoint>, String> {
    let mut out = Vec::new();
    for tag in ["wpt", "rtept"] {
        let mut rest = text;
        while let Some(pos) = rest.find(&format!("<{tag}")) {
            let head_start = pos + 1 + tag.len();
            let Some(head_end) = rest[head_start..].find('>') else {
                break;
            };
            let head = &rest[head_start..head_start + head_end];
            let body = &rest[head_start + head_end + 1..];
            let close = format!("</{tag}>");
            let Some(close_pos) = body.find(&close) else {
                break;
            };
            let element = &body[..close_pos];
            if let (Some(Ok(lat)), Some(Ok(lon))) = (attr(head, "lat"), attr(head, "lon")) {
                let ele = element.find("<ele>").and_then(|p| {
                    let s = &element[p + 5..];
                    let e = s.find('<')?;
                    s[..e].trim().parse::<f64>().ok()
                });
                out.push(Waypoint {
                    lat,
                    lon,
                    alt_m: ele.unwrap_or(0.0),
                    hold_s: 0.0,
                    photo: false,
                });
            }
            rest = &body[close_pos + close.len()..];
        }
    }
    if out.is_empty() {
        return Err("El GPX no contiene puntos".into());
    }
    Ok(out)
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
    if !(1.0..=50_000.0).contains(&spacing_m) || !alt_m.is_finite() || alt_m < 0.0 {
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
            return Err(format!(
                "Rejilla demasiado grande: máx. {MAX_WAYPOINTS} waypoints. Aumenta la separación."
            ));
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
        let same = MissionPlan::new("Cobertura & test", wps.clone(), 8.0, 40.0);
        assert_eq!(same.created_at, plan.created_at);
        assert_eq!(same.id, plan.id);

        let path = plan.save(&dir).unwrap();
        assert_eq!(path, plans_dir(&dir).join(format!("{}.json", plan.id)));
        let loaded = MissionPlan::load(&path).unwrap();
        assert_eq!(loaded, plan);
        assert_eq!(MissionPlan::load_all(&dir), vec![plan.clone()]);

        // GPX export → import: mismas coordenadas (7 decimales) y altitud.
        let gpx = plan.export_gpx(&dir.join("route.gpx")).unwrap();
        let text = std::fs::read_to_string(&gpx).unwrap();
        assert!(text.contains("<gpx version=\"1.1\""));
        assert!(text.contains("<rtept"));
        assert!(text.contains("Cobertura &amp; test"), "escapado XML");
        let imported = import_gpx(&text).unwrap();
        assert_eq!(imported.len(), 2);
        assert!((imported[0].lat - wps[0].lat).abs() < 1e-7);
        assert!((imported[0].lon - wps[0].lon).abs() < 1e-7);
        assert!((imported[0].alt_m - 60.).abs() < 0.05);
        assert!(!imported[0].photo);

        // KML 2.2: coordenadas lon,lat,alt.
        let kml = plan.export_kml(&dir.join("route.kml")).unwrap();
        let kml_text = std::fs::read_to_string(&kml).unwrap();
        assert!(kml_text.contains("kml/2.2"));
        assert!(kml_text.contains(&format!("{:.7},{:.7}", wps[1].lon, wps[1].lat)));

        // GPX corrupto: error claro.
        assert!(import_gpx("<gpx></gpx>").is_err());
        std::fs::remove_dir_all(&dir).ok();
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
        let warnings = plan.terrain_clearance(&mut store, [41.38, 2.17], 30.0);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].index, 0);
        assert!((warnings[0].clearance_m - 20.).abs() < 0.5);
        assert_eq!(warnings[0].margin_m, 30.0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
