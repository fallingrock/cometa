//! Zonas geográficas de UAS de ENAIRE (AIP UAS, descargas oficiales).
//!
//! Datos públicos de `aip.enaire.es`: tres ZIP con un GeoJSON cada uno
//! (aeronáuticas, entorno urbano e infraestructuras). Se guardan ya
//! simplificados en `enaire/zones.json` para pintarlas sin red.
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path, time::Duration};

pub const SOURCE_PAGE: &str = "https://aip.enaire.es/AIP/UAS-es.html";
const MAX_ZIP: u64 = 32 * 1024 * 1024;
/// `ZGUAS_Infra.json` pesa ~98 MB sin comprimir.
const MAX_JSON: usize = 140 * 1024 * 1024;
/// ~11 m: por debajo de un píxel en la vista de España y suficiente para el mapa.
const SIMPLIFY_DEG: f64 = 0.0001;
const FILE: &str = "zones.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    Aero,
    Urbano,
    Infra,
}

impl Layer {
    pub const ALL: [Self; 3] = [Self::Aero, Self::Urbano, Self::Infra];
    pub fn url(self) -> &'static str {
        match self {
            Self::Aero => "https://aip.enaire.es/recursos/descargas/ZGUAS/ZGUAS_Aero.zip",
            Self::Urbano => "https://aip.enaire.es/recursos/descargas/ZGUAS/ZGUAS_Urbano.zip",
            Self::Infra => "https://aip.enaire.es/recursos/descargas/ZGUAS/ZGUAS_Infra.zip",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Aero => "Aeronáuticas",
            Self::Urbano => "Entorno urbano",
            Self::Infra => "Infraestructuras",
        }
    }
    /// RGB de la categoría en el mapa.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Aero => [222, 74, 74],
            Self::Urbano => [230, 150, 40],
            Self::Infra => [92, 142, 232],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneKind {
    Authorization,
    Conditional,
    Prohibited,
    Other,
}

impl ZoneKind {
    fn parse(s: &str) -> Self {
        match s {
            "REQ_AUTHORIZATION" => Self::Authorization,
            "CONDITIONAL" => Self::Conditional,
            "PROHIBITED" => Self::Prohibited,
            _ => Self::Other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Authorization => "Requiere autorización",
            Self::Conditional => "Condicional",
            Self::Prohibited => "Prohibida",
            Self::Other => "Zona UAS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub layer: Layer,
    pub kind: ZoneKind,
    pub reason: String,
    pub lower: f64,
    pub lower_ref: String,
    pub upper: f64,
    pub upper_ref: String,
    pub message: String,
    pub contact: String,
    pub rings: Vec<Vec<[f64; 2]>>,
    /// [min_lon, min_lat, max_lon, max_lat]
    pub bbox: [f64; 4],
}

impl Zone {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let [x0, y0, x1, y1] = self.bbox;
        if lon < x0 || lon > x1 || lat < y0 || lat > y1 {
            return false;
        }
        let Some(outer) = self.rings.first() else {
            return false;
        };
        ring_contains(outer, lon, lat)
            && !self.rings[1..]
                .iter()
                .any(|hole| ring_contains(hole, lon, lat))
    }
    pub fn limits(&self) -> String {
        let upper = if self.upper == 0. {
            "0".to_string()
        } else {
            format!("{:.0}", self.upper)
        };
        format!(
            "{:.0}–{} m {}",
            self.lower,
            upper,
            self.upper_ref.to_uppercase()
        )
    }
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else if !self.id.trim().is_empty() {
            self.id.trim().to_string()
        } else {
            self.kind.label().to_string()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Dataset {
    pub zones: Vec<Zone>,
    /// Última fecha de actualización de los datos de origen.
    pub updated: String,
    /// Fecha local de la descarga, ISO 8601.
    pub downloaded: String,
}

impl Dataset {
    pub fn zones_at(&self, lat: f64, lon: f64) -> Vec<&Zone> {
        self.zones.iter().filter(|z| z.contains(lat, lon)).collect()
    }
    pub fn count(&self, layer: Layer) -> usize {
        self.zones.iter().filter(|z| z.layer == layer).count()
    }
    pub fn show(&self, mask: [bool; 3]) -> impl Iterator<Item = &Zone> {
        self.zones.iter().filter(move |z| mask[z.layer as usize])
    }
}

pub fn cache_path(dir: &Path) -> std::path::PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Option<Dataset> {
    let raw = std::fs::read(cache_path(dir)).ok()?;
    let parsed = serde_json::from_slice(&raw).ok();
    crate::logbuf::info(
        "enaire",
        &format!("cache_load ok={} bytes={}", parsed.is_some(), raw.len()),
    );
    parsed
}

pub fn save(dir: &Path, data: &Dataset) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(data).map_err(|e| e.to_string())?;
    crate::cred::atomic_write_text(&cache_path(dir), &text).map_err(|e| e.to_string())?;
    Ok(())
}

/// Descarga las tres capas oficiales, las convierte y sustituye la caché solo
/// cuando las tres han llegado y parecen válidas.
pub fn download(dir: &Path) -> Result<Dataset, String> {
    crate::logbuf::info("enaire", "download_start layers=3");
    let rt = crate::runtime::io()?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("No se pudo preparar la descarga: {e}"))?;
        let mut zones = Vec::new();
        let mut updated = String::new();
        for layer in Layer::ALL {
            let res = client
                .get(layer.url())
                .send()
                .await
                .map_err(|e| format!("Sin conexión con ENAIRE: {e}"))?;
            if !res.status().is_success() {
                return Err(format!("ENAIRE respondió {}", res.status()));
            }
            if res.content_length().is_some_and(|n| n > MAX_ZIP) {
                return Err("El archivo de ENAIRE es demasiado grande".into());
            }
            let bytes = res
                .bytes()
                .await
                .map_err(|e| format!("Descarga interrumpida: {e}"))?;
            if bytes.len() as u64 > MAX_ZIP {
                return Err("El archivo de ENAIRE es demasiado grande".into());
            }
            let json = unzip_single(&bytes)?;
            let (mut layer_zones, layer_updated) = parse_geojson(&json, layer)?;
            crate::logbuf::info(
                "enaire",
                &format!(
                    "layer_parsed layer={:?} zones={} updated={}",
                    layer,
                    layer_zones.len(),
                    layer_updated
                ),
            );
            if layer_zones.is_empty() {
                crate::logbuf::warn("enaire", &format!("layer_empty layer={:?}", layer));
                return Err(format!("ENAIRE no devolvió zonas en {}", layer.label()));
            }
            if layer_updated > updated {
                updated = layer_updated;
            }
            zones.append(&mut layer_zones);
        }
        let data = Dataset {
            zones,
            updated,
            downloaded: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        };
        save(dir, &data)?;
        crate::logbuf::info(
            "enaire",
            &format!(
                "download_ok zones={} updated={}",
                data.zones.len(),
                data.updated
            ),
        );
        Ok(data)
    })
}

fn parse_geojson(bytes: &[u8], layer: Layer) -> Result<(Vec<Zone>, String), String> {
    let root: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("GeoJSON inválido: {e}"))?;
    let features = root["features"]
        .as_array()
        .ok_or("El GeoJSON no trae features")?;
    let mut zones = Vec::with_capacity(features.len());
    let mut updated = String::new();
    for feature in features {
        let Some(zone) = parse_feature(feature, layer) else {
            continue;
        };
        if let Some(stamp) = feature["properties"]["dataSource"]["updateDateTime"].as_str() {
            if stamp > updated.as_str() {
                updated = stamp.to_string();
            }
        }
        zones.push(zone);
    }
    Ok((zones, updated))
}

fn parse_feature(feature: &serde_json::Value, layer: Layer) -> Option<Zone> {
    let props = feature.get("properties")?;
    let uas = props.get("UASZone").unwrap_or(props);
    let geom = feature.get("geometry")?;
    if geom["type"].as_str()? != "Polygon" {
        return None;
    }
    let mut rings = Vec::new();
    for ring in geom["coordinates"].as_array()? {
        let Some(points) = ring.as_array() else {
            continue;
        };
        let mut coords = Vec::with_capacity(points.len());
        for p in points {
            let (Some(lon), Some(lat)) = (
                p.get(0).and_then(|v| v.as_f64()),
                p.get(1).and_then(|v| v.as_f64()),
            ) else {
                continue;
            };
            if lon.is_finite() && lat.is_finite() {
                coords.push([(lon * 1e6).round() / 1e6, (lat * 1e6).round() / 1e6]);
            }
        }
        let coords = simplify_ring(&coords, SIMPLIFY_DEG);
        if coords.len() >= 4 {
            rings.push(coords);
        }
    }
    if rings.is_empty() {
        return None;
    }
    let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for ring in &rings {
        for &[lon, lat] in ring {
            bbox[0] = bbox[0].min(lon);
            bbox[1] = bbox[1].min(lat);
            bbox[2] = bbox[2].max(lon);
            bbox[3] = bbox[3].max(lat);
        }
    }
    let vertical = props
        .get("verticalLayer")
        .unwrap_or(&serde_json::Value::Null);
    let num = |v: &serde_json::Value, key: &str, default: f64| {
        v.get(key)
            .and_then(|x| x.as_f64())
            .filter(|x| x.is_finite())
            .unwrap_or(default)
    };
    let text = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let mut contact = String::new();
    if let Some(authorities) = props.get("zoneAuthority").and_then(|v| v.as_array()) {
        for a in authorities {
            for key in ["email", "phone", "siteURL"] {
                let value = a
                    .get(key)
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim();
                if !value.is_empty() && !contact.contains(value) {
                    if !contact.is_empty() {
                        contact.push_str(" · ");
                    }
                    contact.push_str(value);
                }
            }
            if !contact.is_empty() {
                break;
            }
        }
    }
    let message = clean_text(&text(uas, "message"));
    Some(Zone {
        id: text(uas, "identifier"),
        name: clean_text(&text(uas, "name")),
        layer,
        kind: ZoneKind::parse(&text(uas, "type")),
        reason: text(uas, "reasons"),
        lower: num(vertical, "lower", 0.),
        lower_ref: text(vertical, "lowerReference"),
        upper: num(vertical, "upper", 0.),
        upper_ref: text(vertical, "upperReference"),
        message: message.chars().take(700).collect(),
        contact: contact.chars().take(300).collect(),
        rings,
        bbox,
    })
}

fn clean_text(raw: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn ring_contains(ring: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut j = ring.len().saturating_sub(1);
    for i in 0..ring.len() {
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[j][0], ring[j][1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Douglas-Peucker sobre un anillo cerrado; conserva el original si quedaría degenerado.
pub fn simplify_ring(points: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if points.len() <= 4 {
        return points.to_vec();
    }
    let (mut keep, n) = (vec![false; points.len()], points.len());
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p0, p1) = (points[a], points[b]);
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len2 = dx * dx + dy * dy;
        let mut far = (0., None);
        for (k, p) in points.iter().enumerate().take(b).skip(a + 1) {
            let t = if len2 > 0. {
                (((p[0] - p0[0]) * dx + (p[1] - p0[1]) * dy) / len2).clamp(0., 1.)
            } else {
                0.
            };
            let d = ((p[0] - (p0[0] + t * dx)).powi(2) + (p[1] - (p0[1] + t * dy)).powi(2)).sqrt();
            if d > far.0 {
                far = (d, Some(k));
            }
        }
        if far.0 > tol {
            if let Some(k) = far.1 {
                keep[k] = true;
                stack.push((a, k));
                stack.push((k, b));
            }
        }
    }
    let out: Vec<_> = points
        .iter()
        .zip(&keep)
        .filter_map(|(p, &k)| k.then_some(*p))
        .collect();
    if out.len() >= 4 {
        out
    } else {
        points.to_vec()
    }
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Extrae el único JSON de un ZIP de ENAIRE (métodos 0 y 8, sin cifrar).
pub fn unzip_single(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "ZIP de ENAIRE inválido".to_string();
    let start = bytes
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(bad)?;
    let count = le16(bytes, start + 10).ok_or_else(bad)? as usize;
    let mut at = le32(bytes, start + 16).ok_or_else(bad)? as usize;
    for _ in 0..count {
        if le32(bytes, at) != Some(0x0201_4b50) {
            return Err(bad());
        }
        let method = le16(bytes, at + 10).ok_or_else(bad)?;
        let packed = le32(bytes, at + 20).ok_or_else(bad)? as usize;
        let unpacked = le32(bytes, at + 24).ok_or_else(bad)? as usize;
        let name_len = le16(bytes, at + 28).ok_or_else(bad)? as usize;
        let extra_len = le16(bytes, at + 30).ok_or_else(bad)? as usize;
        let comment_len = le16(bytes, at + 32).ok_or_else(bad)? as usize;
        let local = le32(bytes, at + 42).ok_or_else(bad)? as usize;
        let name = bytes.get(at + 46..at + 46 + name_len).unwrap_or_default();
        let is_json = name.ends_with(b".json") || name.ends_with(b".geojson");
        if is_json {
            if packed > MAX_JSON || unpacked > MAX_JSON {
                return Err("El GeoJSON de ENAIRE es demasiado grande".into());
            }
            if le32(bytes, local) != Some(0x0403_4b50) {
                return Err(bad());
            }
            let l_name = le16(bytes, local + 26).ok_or_else(bad)? as usize;
            let l_extra = le16(bytes, local + 28).ok_or_else(bad)? as usize;
            let data_at = local + 30 + l_name + l_extra;
            let packed_bytes = bytes.get(data_at..data_at + packed).ok_or_else(bad)?;
            let out = match method {
                0 => packed_bytes.to_vec(),
                8 => {
                    let mut out = Vec::with_capacity(unpacked.min(8 * 1024 * 1024));
                    flate2::read::DeflateDecoder::new(packed_bytes)
                        .take(MAX_JSON as u64 + 1)
                        .read_to_end(&mut out)
                        .map_err(|_| bad())?;
                    if out.len() > MAX_JSON {
                        return Err("El GeoJSON de ENAIRE es demasiado grande".into());
                    }
                    out
                }
                _ => return Err("Compresión ZIP no soportada".into()),
            };
            return Ok(out);
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    Err("El ZIP de ENAIRE no contiene GeoJSON".into())
}

#[derive(Debug, Clone)]
pub struct Rendered {
    pub view: crate::atlas::cartography::View,
    pub rgba: Vec<u8>,
}

/// Rasteriza las zonas visibles con tiny-skia para una vista de mapa.
/// Devuelve la vista realmente pintada (puede reducirse si supera 4096×2560).
pub fn render_overlay(
    data: &Dataset,
    show: [bool; 3],
    view: crate::atlas::cartography::View,
    dpi_scale: f32,
) -> Option<Rendered> {
    use crate::atlas;
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
    if !(1.0..=crate::atlas::packs::WORLD + 1.).contains(&view.span)
        || view.width == 0
        || view.height == 0
    {
        return None;
    }
    let fit = (4096. / view.width as f64)
        .min(2560. / view.height as f64)
        .min(1.);
    let width = (view.width as f64 * fit).round().max(1.) as u32;
    let height = (view.height as f64 * fit).round().max(1.) as u32;
    let view = crate::atlas::cartography::View {
        center: view.center,
        span: view.span,
        width,
        height,
    };
    let mut canvas = Pixmap::new(width, height)?;
    let scale = width as f64 / view.span;
    let to_px = |[x, y]: [f64; 2]| {
        [
            (width as f64 * 0.5 + (x - view.center[0]) * scale) as f32,
            (height as f64 * 0.5 + (view.center[1] - y) * scale) as f32,
        ]
    };
    let stroke = Stroke {
        width: (1.5 * dpi_scale.clamp(1.0, 3.0) * fit as f32).max(1.0),
        ..Default::default()
    };
    for zone in data.show(show) {
        let [x0, y0, x1, y1] = zone.bbox;
        let a = to_px(atlas::project([y1, x0]));
        let b = to_px(atlas::project([y0, x1]));
        if b[0] < 0. || b[1] < 0. || a[0] > width as f32 || a[1] > height as f32 {
            continue;
        }
        let mut path = PathBuilder::new();
        let mut any = false;
        for ring in &zone.rings {
            for (i, &[lon, lat]) in ring.iter().enumerate() {
                let [px, py] = to_px(atlas::project([lat, lon]));
                if i == 0 {
                    path.move_to(px, py);
                } else {
                    path.line_to(px, py);
                }
                any = true;
            }
            path.close();
        }
        if !any {
            continue;
        }
        let Some(path) = path.finish() else {
            continue;
        };
        let [r, g, b] = zone.layer.rgb();
        let mut fill = Paint::default();
        fill.set_color(Color::from_rgba8(r, g, b, 32));
        canvas.fill_path(&path, &fill, FillRule::EvenOdd, Transform::identity(), None);
        let mut edge = Paint::default();
        edge.set_color(Color::from_rgba8(r, g, b, 190));
        canvas.stroke_path(&path, &edge, &stroke, Transform::identity(), None);
    }
    let mut rgba = canvas.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            px[0] = (px[0] as u16 * 255 / a as u16).min(255) as u8;
            px[1] = (px[1] as u16 * 255 / a as u16).min(255) as u8;
            px[2] = (px[2] as u16 * 255 / a as u16).min(255) as u8;
        }
    }
    Some(Rendered { view, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[(f64, f64)]) -> Vec<[f64; 2]> {
        points.iter().map(|&(x, y)| [x, y]).collect()
    }

    #[test]
    fn parse_feature_reads_zone_and_holes() {
        let json = r#"{
          "type": "Feature",
          "properties": {
            "UASZone": {
              "identifier": "TEST1", "name": "Aeródromo <b>Sur</b>",
              "type": "REQ_AUTHORIZATION", "reasons": "AIR_TRAFFIC",
              "message": "<p>No volar &amp; coordinar<br>arriba</p>"
            },
            "verticalLayer": {"lower": 45, "lowerReference": "AGL", "upper": 900, "upperReference": "AGL"},
            "zoneAuthority": [{"email": "a@example.es", "siteURL": "https://example.es"}],
            "dataSource": {"updateDateTime": "2026-06-08T10:30:46"}
          },
          "geometry": {"type": "Polygon", "coordinates": [
            [[-3.0, 40.0], [-2.0, 40.0], [-2.0, 41.0], [-3.0, 41.0], [-3.0, 40.0]],
            [[-2.6, 40.2], [-2.4, 40.2], [-2.4, 40.4], [-2.6, 40.4], [-2.6, 40.2]]
          ]}
        }"#;
        let feature: serde_json::Value = serde_json::from_str(json).unwrap();
        let z = parse_feature(&feature, Layer::Aero).unwrap();
        assert_eq!(z.id, "TEST1");
        assert_eq!(z.name, "Aeródromo Sur");
        assert_eq!(z.message, "No volar & coordinar arriba");
        assert_eq!(z.contact, "a@example.es · https://example.es");
        assert_eq!(z.kind, ZoneKind::Authorization);
        assert_eq!(z.upper, 900.);
        assert!(z.contains(40.1, -2.8), "exterior sin agujero");
        assert!(!z.contains(40.3, -2.5), "dentro del agujero");
        assert!(!z.contains(42.0, -2.5), "fuera de la caja");
        assert_eq!(z.limits(), "45–900 m AGL");
    }

    #[test]
    fn simplify_ring_keeps_corners_and_order() {
        let mut pts = Vec::new();
        for i in 0..=100 {
            pts.push([i as f64 * 0.00001, 0.]);
        }
        for i in 1..=100 {
            pts.push([0.001, i as f64 * 0.00001]);
        }
        pts.push([0., 0.]);
        let out = simplify_ring(&pts, 0.0001);
        assert!(out.len() <= 5, "quedan {}", out.len());
        assert_eq!(out[0], [0., 0.]);
        assert_eq!(*out.last().unwrap(), [0., 0.]);
        assert!(out.contains(&[0.001, 0.]));
    }

    #[test]
    fn unzip_reads_stored_and_deflated_single_entry() {
        fn build(name: &str, data: &[u8], deflate: bool) -> Vec<u8> {
            use std::io::Write;
            let payload = if deflate {
                let mut enc =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            } else {
                data.to_vec()
            };
            let method: u16 = if deflate { 8 } else { 0 };
            let crc = 0u32;
            let mut zip = Vec::new();
            zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            zip.extend_from_slice(&[20, 0, 0, 0, method as u8, (method >> 8) as u8]);
            zip.extend_from_slice(&[0; 4]);
            zip.extend_from_slice(&crc.to_le_bytes());
            zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(name.as_bytes());
            zip.extend_from_slice(&payload);
            let central = zip.len();
            zip.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            zip.extend_from_slice(&[20, 0, 20, 0, 0, 0, method as u8, (method >> 8) as u8]);
            zip.extend_from_slice(&[0; 4]);
            zip.extend_from_slice(&crc.to_le_bytes());
            zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
            zip.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
            zip.extend_from_slice(&0u32.to_le_bytes());
            zip.extend_from_slice(&0u32.to_le_bytes());
            zip.extend_from_slice(name.as_bytes());
            let size = zip.len() - central;
            zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            zip.extend_from_slice(&[0, 0, 0, 0]);
            zip.extend_from_slice(&1u16.to_le_bytes());
            zip.extend_from_slice(&1u16.to_le_bytes());
            zip.extend_from_slice(&(size as u32).to_le_bytes());
            zip.extend_from_slice(&(central as u32).to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip
        }
        let body = br#"{"type":"FeatureCollection","features":[]}"#;
        for deflate in [false, true] {
            let zip = build("data/ZGUAS.json", body, deflate);
            assert_eq!(unzip_single(&zip).unwrap(), body);
        }
        assert!(unzip_single(b"not a zip").is_err());
    }

    #[test]
    fn overlay_paints_visible_zones_and_respects_layer_filter() {
        let zone = Zone {
            id: "Z".into(),
            name: "Zona".into(),
            layer: Layer::Aero,
            kind: ZoneKind::Authorization,
            reason: "AIR_TRAFFIC".into(),
            lower: 0.,
            lower_ref: "AGL".into(),
            upper: 120.,
            upper_ref: "AGL".into(),
            message: String::new(),
            contact: String::new(),
            rings: vec![ring(&[
                (-4., 40.),
                (-2., 40.),
                (-2., 42.),
                (-4., 42.),
                (-4., 40.),
            ])],
            bbox: [-4., 40., -2., 42.],
        };
        let data = Dataset {
            zones: vec![zone],
            updated: String::new(),
            downloaded: String::new(),
        };
        let view = crate::atlas::cartography::View {
            center: crate::atlas::project([41., -3.]),
            span: 400_000.,
            width: 400,
            height: 400,
        };
        let shown = render_overlay(&data, [true, true, true], view, 1.).unwrap();
        assert!(shown.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let hidden = render_overlay(&data, [false, true, true], view, 1.).unwrap();
        assert!(hidden.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    }

    #[test]
    #[ignore = "descarga real de ENAIRE"]
    fn download_real_enaire() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::env::var_os("COMETA_TEST_ENAIRE_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| tmp.path().to_path_buf());
        let data = download(&root).unwrap();
        assert!(
            data.count(Layer::Aero) > 1500,
            "aero {}",
            data.count(Layer::Aero)
        );
        assert!(data.count(Layer::Urbano) >= 1);
        assert!(
            data.count(Layer::Infra) > 10_000,
            "infra {}",
            data.count(Layer::Infra)
        );
        assert!(!data.updated.is_empty());
        let loaded = load(&root).unwrap();
        assert_eq!(loaded.zones.len(), data.zones.len());
        let bytes = std::fs::metadata(cache_path(&root)).unwrap().len();
        println!(
            "zones={} aero={} urbano={} infra={} cache={} KB updated={}",
            data.zones.len(),
            data.count(Layer::Aero),
            data.count(Layer::Urbano),
            data.count(Layer::Infra),
            bytes / 1024,
            data.updated
        );
    }

    #[test]
    fn dataset_cache_roundtrip_and_layer_filter() {
        let dir = tempfile::tempdir().unwrap();
        let zone = Zone {
            id: "Z".into(),
            name: "Zona".into(),
            layer: Layer::Urbano,
            kind: ZoneKind::Authorization,
            reason: "POPULATION".into(),
            lower: 0.,
            lower_ref: "AGL".into(),
            upper: 120.,
            upper_ref: "AGL".into(),
            message: String::new(),
            contact: String::new(),
            rings: vec![ring(&[(0., 0.), (1., 0.), (1., 1.), (0., 1.), (0., 0.)])],
            bbox: [0., 0., 1., 1.],
        };
        let data = Dataset {
            zones: vec![zone],
            updated: "2026-01-01".into(),
            downloaded: "2026-12-15T00:00:00Z".into(),
        };
        save(dir.path(), &data).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.zones.len(), 1);
        assert_eq!(loaded.count(Layer::Urbano), 1);
        assert_eq!(loaded.show([true, false, false]).count(), 0);
        assert_eq!(loaded.show([true, true, false]).count(), 1);
        assert_eq!(loaded.zones_at(0.5, 0.5).len(), 1);
        assert!(loaded.zones_at(2., 2.).is_empty());
    }
}
