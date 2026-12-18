//! Zonas geográficas de UAS de ENAIRE (AIP UAS, descargas oficiales).
//!
//! Los anillos originales se guardan aparte del simplificado de pintura.
//! La evaluación (`assess`) usa solo los originales, en enteros ×10⁷, y nunca
//! afirma que el cielo esté libre.

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io::Read, path::Path, sync::OnceLock, time::Duration};

pub const SOURCE_PAGE: &str = "https://aip.enaire.es/AIP/UAS-es.html";
pub const DRONES_PAGE: &str = "https://drones.enaire.es/";
const MAX_ZIP: u64 = 32 * 1024 * 1024;
/// `ZGUAS_Infra.json` pesa ~98 MB sin comprimir.
const MAX_JSON: usize = 140 * 1024 * 1024;
/// Tolerancia solo del anillo de pintura. No se aplica antes de evaluar.
const SIMPLIFY_DEG: f64 = 0.0001;
const FILE: &str = "zones.json";
/// 1e-7° ≈ 1.1 cm. Los cruces de segmento se resuelven en estos enteros.
const SCALE: f64 = 10_000_000.0;
/// Celda del índice: 0.25°.
const CELL: i64 = 2_500_000;
const MAX_CELL_SPAN: i32 = 48;
const FT_TO_M: f64 = 0.3048;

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

/// `https://aip.enaire.es` sin puerto, usuario ni otro host.
pub fn official_zip_url(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some("aip.enaire.es")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerticalDatum {
    #[serde(rename = "AGL")]
    Agl,
    #[serde(rename = "AMSL")]
    Amsl,
    #[serde(rename = "WGS84")]
    Wgs84,
    #[serde(other)]
    Other,
}

impl VerticalDatum {
    pub fn label(self) -> &'static str {
        match self {
            Self::Agl => "AGL",
            Self::Amsl => "AMSL",
            Self::Wgs84 => "WGS84",
            Self::Other => "?",
        }
    }
}

/// Referencia de la altura del aparato. No se compara con otro datum sin conversión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CraftDatum {
    /// Altura sobre el terreno, el despegue o el home. No es AMSL.
    Agl,
    Amsl,
    Wgs84,
    Unknown,
}

impl CraftDatum {
    fn log_token(self) -> &'static str {
        match self {
            Self::Agl => "agl",
            Self::Amsl => "amsl",
            Self::Wgs84 => "wgs84",
            Self::Unknown => "unknown",
        }
    }
}

pub fn craft_datum(reference: crate::flight::AltitudeReference) -> CraftDatum {
    use crate::flight::AltitudeReference::{
        Amsl, Ellipsoid, RelativeHome, RelativeTakeoff, Unknown,
    };
    match reference {
        RelativeTakeoff | RelativeHome => CraftDatum::Agl,
        Amsl => CraftDatum::Amsl,
        Ellipsoid => CraftDatum::Wgs84,
        Unknown => CraftDatum::Unknown,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleRole {
    Craft,
    Home,
    Rtl,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixSample {
    pub lat: f64,
    pub lon: f64,
    pub height_m: Option<f64>,
    pub datum: CraftDatum,
    pub role: SampleRole,
}

/// Anillo exterior y agujeros, sin simplificar. `[lon, lat]` en grados.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Polygon {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

/// Ventana diaria en minutos UTC. `days` vacío = cualquier día. `end` exclusivo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeWindow {
    pub days: Vec<u8>,
    pub start_min: u16,
    pub end_min: u16,
}

impl TimeWindow {
    fn covers(&self, now: DateTime<Utc>) -> bool {
        if self.start_min == self.end_min {
            return false;
        }
        let mins = (now.hour() * 60 + now.minute()) as u16;
        let after_midnight = self.start_min > self.end_min && mins < self.end_min;
        if !self.days.is_empty() {
            let day = now.weekday().num_days_from_monday() as u8;
            // A window that crosses midnight belongs to the previous day's start.
            let effective_day = if after_midnight { (day + 6) % 7 } else { day };
            if !self.days.contains(&effective_day) {
                return false;
            }
        }
        if self.start_min < self.end_min {
            mins >= self.start_min && mins < self.end_min
        } else {
            mins >= self.start_min || mins < self.end_min
        }
    }
}

/// Una zona publicada. `geometry` es la que se evalúa; `rings` solo se pinta.
pub struct Zone {
    pub id: String,
    pub name: String,
    pub layer: Layer,
    pub kind: ZoneKind,
    pub reason: String,
    pub lower: f64,
    pub lower_ref: VerticalDatum,
    /// `None` = techo ausente, ilimitado. Un 0 explícito sigue siendo 0.
    pub upper: Option<f64>,
    pub upper_ref: VerticalDatum,
    pub message: String,
    pub contact: String,
    pub limited: bool,
    pub schedule_unreadable: bool,
    pub windows: Vec<TimeWindow>,
    pub geometry: Vec<Polygon>,
    /// Anillos simplificados para el mapa. No entran en `assess`.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// [min_lon, min_lat, max_lon, max_lat] del anillo original.
    pub bbox: [f64; 4],
}

impl std::fmt::Debug for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zone")
            .field("id", &self.id)
            .field("layer", &self.layer)
            .field("kind", &self.kind)
            .field("lower", &self.lower)
            .field("upper", &self.upper)
            .field("polygons", &self.geometry.len())
            .field("paint_rings", &self.rings.len())
            .finish()
    }
}

impl Clone for Zone {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            layer: self.layer,
            kind: self.kind,
            reason: self.reason.clone(),
            lower: self.lower,
            lower_ref: self.lower_ref,
            upper: self.upper,
            upper_ref: self.upper_ref,
            message: self.message.clone(),
            contact: self.contact.clone(),
            limited: self.limited,
            schedule_unreadable: self.schedule_unreadable,
            windows: self.windows.clone(),
            geometry: self.geometry.clone(),
            rings: self.rings.clone(),
            bbox: self.bbox,
        }
    }
}

impl Serialize for Zone {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("Zone", 17)?;
        s.serialize_field("id", &self.id)?;
        s.serialize_field("name", &self.name)?;
        s.serialize_field("layer", &self.layer)?;
        s.serialize_field("kind", &self.kind)?;
        s.serialize_field("reason", &self.reason)?;
        s.serialize_field("lower", &self.lower)?;
        s.serialize_field("lower_ref", &self.lower_ref)?;
        s.serialize_field("upper", &self.upper)?;
        s.serialize_field("upper_ref", &self.upper_ref)?;
        s.serialize_field("message", &self.message)?;
        s.serialize_field("contact", &self.contact)?;
        s.serialize_field("limited", &self.limited)?;
        s.serialize_field("schedule_unreadable", &self.schedule_unreadable)?;
        s.serialize_field("windows", &self.windows)?;
        s.serialize_field("geometry", &self.geometry)?;
        s.serialize_field("rings", &self.rings)?;
        s.serialize_field("bbox", &self.bbox)?;
        s.end()
    }
}

impl<'de> Deserialize<'de> for Zone {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            id: String,
            #[serde(default)]
            name: String,
            layer: Layer,
            kind: ZoneKind,
            #[serde(default)]
            reason: String,
            #[serde(default)]
            lower: f64,
            #[serde(default)]
            lower_ref: Option<VerticalDatum>,
            #[serde(default)]
            upper: Option<f64>,
            #[serde(default)]
            upper_ref: Option<VerticalDatum>,
            #[serde(default)]
            message: String,
            #[serde(default)]
            contact: String,
            #[serde(default)]
            limited: bool,
            #[serde(default)]
            schedule_unreadable: bool,
            #[serde(default)]
            windows: Vec<TimeWindow>,
            #[serde(default)]
            geometry: Vec<Polygon>,
            #[serde(default)]
            rings: Vec<Vec<[f64; 2]>>,
            #[serde(default)]
            bbox: [f64; 4],
        }
        let raw = Raw::deserialize(deserializer)?;
        Ok(Zone {
            id: raw.id,
            name: raw.name,
            layer: raw.layer,
            kind: raw.kind,
            reason: raw.reason,
            lower: raw.lower,
            lower_ref: raw.lower_ref.unwrap_or(VerticalDatum::Other),
            upper: raw.upper,
            upper_ref: raw.upper_ref.unwrap_or(VerticalDatum::Other),
            message: raw.message,
            contact: raw.contact,
            limited: raw.limited,
            schedule_unreadable: raw.schedule_unreadable,
            windows: raw.windows,
            geometry: raw.geometry,
            rings: raw.rings,
            bbox: raw.bbox,
        })
    }
}

impl Zone {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let Some((x, y)) = q_pair(lon, lat) else {
            return false;
        };
        let [x0, y0, x1, y1] = self.bbox;
        if lon < x0 - 1e-7 || lon > x1 + 1e-7 || lat < y0 - 1e-7 || lat > y1 + 1e-7 {
            return false;
        }
        self.contains_q(x, y)
    }

    fn contains_q(&self, x: i64, y: i64) -> bool {
        self.geometry.iter().any(|poly| poly_contains(poly, x, y))
    }

    fn hits_segment(&self, a: [i64; 2], b: [i64; 2]) -> bool {
        self.geometry
            .iter()
            .any(|poly| poly_hits_segment(poly, a, b))
    }

    pub fn limits(&self) -> String {
        let upper = self
            .upper
            .map(fmt_metres)
            .unwrap_or_else(|| "∞".to_string());
        let reference = if self.upper.is_none() || self.upper_ref == VerticalDatum::Other {
            self.lower_ref
        } else {
            self.upper_ref
        };
        format!("{}–{upper} m {}", fmt_metres(self.lower), reference.label())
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

    fn active_at(&self, now: DateTime<Utc>) -> bool {
        if !self.limited || self.schedule_unreadable || self.windows.is_empty() {
            return true;
        }
        self.windows.iter().any(|w| w.covers(now))
    }

    fn full_column(&self) -> bool {
        self.upper.is_none() && self.lower <= 0.0 && self.lower_ref != VerticalDatum::Other
    }
}

fn fmt_metres(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{:.1}", v)
    }
}

#[derive(Debug, Default)]
struct ZoneIndex {
    cells: HashMap<(i32, i32), Vec<usize>>,
    wide: Vec<usize>,
    count: usize,
}

impl ZoneIndex {
    fn candidates(&self, min_x: i64, min_y: i64, max_x: i64, max_y: i64) -> Vec<usize> {
        let (x0, x1) = cell_span(min_x, max_x);
        let (y0, y1) = cell_span(min_y, max_y);
        if x1.saturating_sub(x0) > MAX_CELL_SPAN || y1.saturating_sub(y0) > MAX_CELL_SPAN {
            return (0..self.count).collect();
        }
        let mut out = self.wide.clone();
        for x in x0..=x1 {
            for y in y0..=y1 {
                if let Some(bucket) = self.cells.get(&(x, y)) {
                    out.extend_from_slice(bucket);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn cell_span(min_q: i64, max_q: i64) -> (i32, i32) {
    (min_q.div_euclid(CELL) as i32, max_q.div_euclid(CELL) as i32)
}

fn build_index(zones: &[Zone]) -> ZoneIndex {
    let mut index = ZoneIndex {
        count: zones.len(),
        ..ZoneIndex::default()
    };
    for (i, zone) in zones.iter().enumerate() {
        if zone.geometry.is_empty() {
            continue;
        }
        let [x0, y0, x1, y1] = zone.bbox;
        let Some(min_x) = q_lon(x0) else { continue };
        let Some(min_y) = q_lat(y0) else { continue };
        let Some(max_x) = q_lon(x1) else { continue };
        let Some(max_y) = q_lat(y1) else { continue };
        let (cx0, cx1) = cell_span(min_x, max_x);
        let (cy0, cy1) = cell_span(min_y, max_y);
        if cx1.saturating_sub(cx0) > MAX_CELL_SPAN || cy1.saturating_sub(cy0) > MAX_CELL_SPAN {
            index.wide.push(i);
            continue;
        }
        for x in cx0..=cx1 {
            for y in cy0..=cy1 {
                index.cells.entry((x, y)).or_default().push(i);
            }
        }
    }
    index
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Dataset {
    pub zones: Vec<Zone>,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub downloaded: String,
    #[serde(default)]
    pub discarded: u64,
    #[serde(skip, default)]
    index: OnceLock<ZoneIndex>,
    /// Huella de la geometría evaluable. No incluye mensaje ni contacto.
    #[serde(skip, default)]
    fingerprint: OnceLock<[u8; 32]>,
}

impl Default for Dataset {
    fn default() -> Self {
        Self {
            zones: Vec::new(),
            updated: String::new(),
            downloaded: String::new(),
            discarded: 0,
            index: OnceLock::new(),
            fingerprint: OnceLock::new(),
        }
    }
}

impl Clone for Dataset {
    fn clone(&self) -> Self {
        Self {
            zones: self.zones.clone(),
            updated: self.updated.clone(),
            downloaded: self.downloaded.clone(),
            discarded: self.discarded,
            index: OnceLock::new(),
            fingerprint: OnceLock::new(),
        }
    }
}

impl Dataset {
    fn make(zones: Vec<Zone>, updated: String, downloaded: String, discarded: u64) -> Self {
        Self {
            zones,
            updated,
            downloaded,
            discarded,
            index: OnceLock::new(),
            fingerprint: OnceLock::new(),
        }
    }

    /// Identidad de la capa que entra en el sello. Sin textos de contacto.
    pub fn layer_fingerprint(&self) -> [u8; 32] {
        *self
            .fingerprint
            .get_or_init(|| fingerprint_zones(&self.zones))
    }

    fn grid(&self) -> &ZoneIndex {
        self.index.get_or_init(|| build_index(&self.zones))
    }

    pub fn has_layer(&self) -> bool {
        !self.downloaded.is_empty() || !self.zones.is_empty() || self.discarded > 0
    }

    pub fn geometry_incomplete(&self) -> bool {
        self.discarded > 0 || self.zones.iter().any(|z| z.geometry.is_empty())
    }

    pub fn zones_at(&self, lat: f64, lon: f64) -> Vec<&Zone> {
        let Some((x, y)) = q_pair(lon, lat) else {
            return Vec::new();
        };
        self.grid()
            .candidates(x, y, x, y)
            .into_iter()
            .filter(|&i| self.zones[i].contains_q(x, y))
            .map(|i| &self.zones[i])
            .collect()
    }

    pub fn count(&self, layer: Layer) -> usize {
        self.zones.iter().filter(|z| z.layer == layer).count()
    }

    pub fn show(&self, mask: [bool; 3]) -> impl Iterator<Item = &Zone> {
        self.zones.iter().filter(move |z| mask[z.layer as usize])
    }

    pub fn layer_age_days(&self, today: NaiveDate) -> Option<i64> {
        layer_age_days(&self.downloaded, today)
    }
}

pub fn layer_age_days(downloaded: &str, today: NaiveDate) -> Option<i64> {
    let day = NaiveDate::parse_from_str(downloaded.get(..10)?, "%Y-%m-%d").ok()?;
    Some((today - day).num_days().max(0))
}

pub fn cache_path(dir: &Path) -> std::path::PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> Option<Dataset> {
    let raw = std::fs::read(cache_path(dir)).ok()?;
    let parsed: Option<Dataset> = serde_json::from_slice(&raw).ok();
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
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() > 2 || !official_zip_url(attempt.url().as_str()) {
                    attempt.error("Redirección fuera de aip.enaire.es")
                } else {
                    attempt.follow()
                }
            }))
            .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("No se pudo preparar la descarga: {e}"))?;
        let mut zones = Vec::new();
        let mut updated = String::new();
        let mut discarded = 0u64;
        for layer in Layer::ALL {
            let url = layer.url();
            if !official_zip_url(url) {
                return Err("La descarga de ENAIRE solo admite https://aip.enaire.es".into());
            }
            let res = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("Sin conexión con ENAIRE: {e}"))?;
            if !official_zip_url(res.url().as_str()) {
                return Err("ENAIRE redirigió fuera de aip.enaire.es".into());
            }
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
            let (mut layer_zones, layer_updated, layer_discarded) = parse_geojson(&json, layer)?;
            crate::logbuf::info(
                "enaire",
                &format!(
                    "layer_parsed layer={layer:?} zones={} discarded={layer_discarded} updated={layer_updated}",
                    layer_zones.len()
                ),
            );
            if layer_zones.is_empty() {
                crate::logbuf::warn("enaire", &format!("layer_empty layer={layer:?}"));
                return Err(format!("ENAIRE no devolvió zonas en {}", layer.label()));
            }
            if layer_updated > updated {
                updated = layer_updated;
            }
            discarded += layer_discarded;
            zones.append(&mut layer_zones);
        }
        let data = Dataset::make(
            zones,
            updated,
            chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            discarded,
        );
        save(dir, &data)?;
        crate::logbuf::info(
            "enaire",
            &format!(
                "download_ok zones={} discarded={} updated={}",
                data.zones.len(),
                data.discarded,
                data.updated
            ),
        );
        Ok(data)
    })
}

fn parse_geojson(bytes: &[u8], layer: Layer) -> Result<(Vec<Zone>, String, u64), String> {
    let root: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("GeoJSON inválido: {e}"))?;
    let features = root["features"]
        .as_array()
        .ok_or("El GeoJSON no trae features")?;
    let mut zones = Vec::with_capacity(features.len());
    let mut updated = String::new();
    let mut discarded = 0u64;
    for feature in features {
        let Some(zone) = parse_feature(feature, layer) else {
            discarded += 1;
            continue;
        };
        if let Some(stamp) = feature["properties"]["dataSource"]["updateDateTime"].as_str() {
            if stamp > updated.as_str() {
                updated = stamp.to_string();
            }
        }
        zones.push(zone);
    }
    Ok((zones, updated, discarded))
}

fn parse_feature(feature: &serde_json::Value, layer: Layer) -> Option<Zone> {
    let props = feature.get("properties")?;
    let uas = props.get("UASZone").unwrap_or(props);
    let geometry = read_polygons(feature.get("geometry")?)?;
    if geometry.is_empty() {
        return None;
    }
    let mut rings = Vec::new();
    for poly in &geometry {
        rings.push(simplify_ring(&poly.outer, SIMPLIFY_DEG));
        for hole in &poly.holes {
            rings.push(simplify_ring(hole, SIMPLIFY_DEG));
        }
    }
    let bbox = bbox_of(&geometry);
    let vertical = props
        .get("verticalLayer")
        .or_else(|| uas.get("verticalLayer"))
        .unwrap_or(&serde_json::Value::Null);
    let text = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let lower = match read_height(vertical, "lower", "lowerUnit") {
        Ok(Some(v)) => v,
        Ok(None) => 0.0,
        Err(()) => return None,
    };
    let upper = match read_height(vertical, "upper", "upperUnit") {
        Ok(v) => v,
        Err(()) => return None,
    };
    let (limited, schedule_unreadable, windows) = read_limited(props, uas);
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
        lower,
        lower_ref: datum_of(&text(vertical, "lowerReference")),
        upper,
        upper_ref: datum_of(&text(vertical, "upperReference")),
        message: message.chars().take(700).collect(),
        contact: contact.chars().take(300).collect(),
        limited,
        schedule_unreadable,
        windows,
        geometry,
        rings,
        bbox,
    })
}

fn datum_of(raw: &str) -> VerticalDatum {
    match raw.trim().to_ascii_uppercase().as_str() {
        "AGL" => VerticalDatum::Agl,
        "AMSL" | "MSL" => VerticalDatum::Amsl,
        "WGS84" | "ELLIPSOID" | "HAE" => VerticalDatum::Wgs84,
        _ => VerticalDatum::Other,
    }
}

fn unit_scale(raw: &str) -> Option<f64> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "" | "M" | "METRE" | "METRES" | "METER" | "METERS" => Some(1.0),
        "FT" | "FEET" | "FOOT" => Some(FT_TO_M),
        _ => None,
    }
}

fn read_height(vertical: &serde_json::Value, key: &str, unit_key: &str) -> Result<Option<f64>, ()> {
    let Some(raw) = vertical.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(n) = raw.as_f64().filter(|n| n.is_finite()) else {
        return Err(());
    };
    let unit = vertical
        .get(unit_key)
        .and_then(|v| v.as_str())
        .or_else(|| vertical.get("uom").and_then(|v| v.as_str()))
        .or_else(|| vertical.get("unit").and_then(|v| v.as_str()))
        .unwrap_or("M");
    let Some(scale) = unit_scale(unit) else {
        return Err(());
    };
    Ok(Some(n * scale))
}

fn read_limited(
    props: &serde_json::Value,
    uas: &serde_json::Value,
) -> (bool, bool, Vec<TimeWindow>) {
    let raw = props
        .get("limitedApplicability")
        .or_else(|| uas.get("limitedApplicability"));
    let limited = match raw {
        Some(v) if v.as_bool() == Some(false) || v.is_null() => false,
        Some(v) if v.as_bool() == Some(true) || v.is_object() || v.is_string() => true,
        _ => false,
    };
    if !limited {
        return (false, false, Vec::new());
    }
    match windows_from(props, uas) {
        Some(windows) if !windows.is_empty() => (true, false, windows),
        _ => (true, true, Vec::new()),
    }
}

fn windows_from(props: &serde_json::Value, uas: &serde_json::Value) -> Option<Vec<TimeWindow>> {
    for node in [props, uas] {
        let Some(apps) = node.get("applicability").and_then(|v| v.as_array()) else {
            continue;
        };
        if apps.iter().any(permanent_yes) {
            return Some(vec![TimeWindow {
                days: Vec::new(),
                start_min: 0,
                end_min: 1440,
            }]);
        }
        let mut out = Vec::new();
        let mut saw = false;
        for app in apps {
            let Some(sched) = app.get("schedule").and_then(|v| v.as_array()) else {
                continue;
            };
            saw = true;
            for item in sched {
                out.push(parse_window(item)?);
            }
        }
        if saw {
            return Some(out);
        }
    }
    None
}

fn permanent_yes(v: &serde_json::Value) -> bool {
    v.get("permanent")
        .and_then(|p| p.as_str())
        .is_some_and(|s| matches!(s.to_ascii_uppercase().as_str(), "YES" | "TRUE" | "Y"))
        || v.get("permanent").and_then(|p| p.as_bool()) == Some(true)
}

fn parse_window(item: &serde_json::Value) -> Option<TimeWindow> {
    let start = parse_clock(
        item.get("startTime")
            .or_else(|| item.get("start"))?
            .as_str()?,
    )?;
    let end = parse_clock(item.get("endTime").or_else(|| item.get("end"))?.as_str()?)?;
    if start == end {
        return None;
    }
    let days = match item.get("day") {
        None => Vec::new(),
        Some(v) => parse_days(v)?,
    };
    Some(TimeWindow {
        days,
        start_min: start,
        end_min: end,
    })
}

fn parse_days(v: &serde_json::Value) -> Option<Vec<u8>> {
    let mut days = Vec::new();
    let mut push = |token: &str| -> Option<()> {
        match parse_day(token)? {
            Some(day) => days.push(day),
            None => days.clear(),
        }
        Some(())
    };
    if let Some(list) = v.as_array() {
        for item in list {
            push(item.as_str()?)?;
        }
    } else {
        push(v.as_str()?)?;
    }
    days.sort_unstable();
    days.dedup();
    Some(days)
}

fn parse_day(s: &str) -> Option<Option<u8>> {
    match s.trim().to_ascii_uppercase().as_str() {
        "ANY" | "ALL" | "EVERY" | "" => Some(None),
        "MON" | "MONDAY" => Some(Some(0)),
        "TUE" | "TUESDAY" => Some(Some(1)),
        "WED" | "WEDNESDAY" => Some(Some(2)),
        "THU" | "THURSDAY" => Some(Some(3)),
        "FRI" | "FRIDAY" => Some(Some(4)),
        "SAT" | "SATURDAY" => Some(Some(5)),
        "SUN" | "SUNDAY" => Some(Some(6)),
        _ => None,
    }
}

fn parse_clock(s: &str) -> Option<u16> {
    let mut parts = s.trim().split(':');
    let hour: u16 = parts.next()?.parse().ok()?;
    let minute: u16 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if hour == 24 && minute == 0 {
        return Some(1440);
    }
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn read_polygons(geom: &serde_json::Value) -> Option<Vec<Polygon>> {
    let polys = collect_polygons(geom, 0)?;
    (!polys.is_empty()).then_some(polys)
}

fn collect_polygons(geom: &serde_json::Value, depth: u8) -> Option<Vec<Polygon>> {
    if depth > 6 {
        return None;
    }
    let kind = geom.get("type").and_then(|v| v.as_str())?;
    match kind {
        "Polygon" => geom
            .get("coordinates")
            .and_then(polygon_of)
            .map(|p| vec![p]),
        "MultiPolygon" => {
            let parts = geom.get("coordinates")?.as_array()?;
            if parts.is_empty() {
                return None;
            }
            let mut out = Vec::with_capacity(parts.len());
            for part in parts {
                out.push(polygon_of(part)?);
            }
            Some(out)
        }
        "GeometryCollection" => {
            let parts = geom.get("geometries")?.as_array()?;
            let mut out = Vec::new();
            for part in parts {
                let child = part.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if matches!(
                    child,
                    "Point" | "MultiPoint" | "LineString" | "MultiLineString"
                ) {
                    continue;
                }
                out.extend(collect_polygons(part, depth + 1)?);
            }
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

fn polygon_of(value: &serde_json::Value) -> Option<Polygon> {
    let rings = value.as_array()?;
    let mut iter = rings.iter();
    let outer = ring_of(iter.next()?)?;
    let mut holes = Vec::new();
    for hole in iter {
        holes.push(ring_of(hole)?);
    }
    Some(Polygon { outer, holes })
}

fn ring_of(value: &serde_json::Value) -> Option<Vec<[f64; 2]>> {
    let pts = value.as_array()?;
    let mut coords = Vec::with_capacity(pts.len());
    for p in pts {
        let lon = p.get(0)?.as_f64()?;
        let lat = p.get(1)?.as_f64()?;
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return None;
        }
        coords.push([lon, lat]);
    }
    close_ring(coords)
}

fn close_ring(mut coords: Vec<[f64; 2]>) -> Option<Vec<[f64; 2]>> {
    if coords.len() < 3 {
        return None;
    }
    let first = coords[0];
    let last = *coords.last()?;
    if (first[0] - last[0]).abs() > 1e-12 || (first[1] - last[1]).abs() > 1e-12 {
        coords.push(first);
    }
    (coords.len() >= 4).then_some(coords)
}

fn bbox_of(polys: &[Polygon]) -> [f64; 4] {
    let mut bbox = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for poly in polys {
        accumulate_bbox(&mut bbox, &poly.outer);
        for hole in &poly.holes {
            accumulate_bbox(&mut bbox, hole);
        }
    }
    bbox
}

fn accumulate_bbox(bbox: &mut [f64; 4], ring: &[[f64; 2]]) {
    for &[lon, lat] in ring {
        bbox[0] = bbox[0].min(lon);
        bbox[1] = bbox[1].min(lat);
        bbox[2] = bbox[2].max(lon);
        bbox[3] = bbox[3].max(lat);
    }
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

fn q_lon(v: f64) -> Option<i64> {
    (-180.0..=180.0)
        .contains(&v)
        .then(|| (v * SCALE).round() as i64)
}

fn q_lat(v: f64) -> Option<i64> {
    (-90.0..=90.0)
        .contains(&v)
        .then(|| (v * SCALE).round() as i64)
}

fn q_pair(lon: f64, lat: f64) -> Option<(i64, i64)> {
    Some((q_lon(lon)?, q_lat(lat)?))
}

fn quantize_ring(ring: &[[f64; 2]]) -> Option<Vec<[i64; 2]>> {
    let mut out = Vec::with_capacity(ring.len());
    for p in ring {
        out.push([q_lon(p[0])?, q_lat(p[1])?]);
    }
    Some(out)
}

fn cross(ax: i64, ay: i64, bx: i64, by: i64, cx: i64, cy: i64) -> i128 {
    (bx as i128 - ax as i128) * (cy as i128 - ay as i128)
        - (by as i128 - ay as i128) * (cx as i128 - ax as i128)
}

fn on_seg(px: i64, py: i64, ax: i64, ay: i64, bx: i64, by: i64) -> bool {
    if cross(ax, ay, bx, by, px, py) != 0 {
        return false;
    }
    (ax.min(bx)..=ax.max(bx)).contains(&px) && (ay.min(by)..=ay.max(by)).contains(&py)
}

fn segs_hit(a: [i64; 2], b: [i64; 2], c: [i64; 2], d: [i64; 2]) -> bool {
    let o1 = cross(a[0], a[1], b[0], b[1], c[0], c[1]);
    let o2 = cross(a[0], a[1], b[0], b[1], d[0], d[1]);
    let o3 = cross(c[0], c[1], d[0], d[1], a[0], a[1]);
    let o4 = cross(c[0], c[1], d[0], d[1], b[0], b[1]);
    if o1 == 0 && on_seg(c[0], c[1], a[0], a[1], b[0], b[1]) {
        return true;
    }
    if o2 == 0 && on_seg(d[0], d[1], a[0], a[1], b[0], b[1]) {
        return true;
    }
    if o3 == 0 && on_seg(a[0], a[1], c[0], c[1], d[0], d[1]) {
        return true;
    }
    if o4 == 0 && on_seg(b[0], b[1], c[0], c[1], d[0], d[1]) {
        return true;
    }
    (o1 > 0) != (o2 > 0) && (o3 > 0) != (o4 > 0)
}

fn on_boundary(ring: &[[i64; 2]], x: i64, y: i64) -> bool {
    if ring.len() < 2 {
        return false;
    }
    let mut prev = ring.len() - 1;
    for i in 0..ring.len() {
        if on_seg(x, y, ring[prev][0], ring[prev][1], ring[i][0], ring[i][1]) {
            return true;
        }
        prev = i;
    }
    false
}

/// Borde incluido. El interior de un agujero queda fuera; su borde cuenta como dentro.
fn ring_contains_q(ring: &[[i64; 2]], x: i64, y: i64) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    if on_boundary(ring, x, y) {
        return true;
    }
    let mut inside = false;
    let mut prev = n - 1;
    for i in 0..n {
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[prev][0], ring[prev][1]);
        if (yi > y) != (yj > y) {
            let dy = yj as i128 - yi as i128;
            let left = (x as i128 - xi as i128) * dy;
            let right = (y as i128 - yi as i128) * (xj as i128 - xi as i128);
            let hit = if dy > 0 { left < right } else { left > right };
            if hit {
                inside = !inside;
            }
        }
        prev = i;
    }
    inside
}

fn poly_contains(poly: &Polygon, x: i64, y: i64) -> bool {
    let Some(outer) = quantize_ring(&poly.outer) else {
        return false;
    };
    if !ring_contains_q(&outer, x, y) {
        return false;
    }
    if on_boundary(&outer, x, y) {
        return true;
    }
    for hole in &poly.holes {
        let Some(ring) = quantize_ring(hole) else {
            return true;
        };
        if on_boundary(&ring, x, y) {
            return true;
        }
        if ring_contains_q(&ring, x, y) {
            return false;
        }
    }
    true
}

fn poly_hits_segment(poly: &Polygon, a: [i64; 2], b: [i64; 2]) -> bool {
    if poly_contains(poly, a[0], a[1]) || poly_contains(poly, b[0], b[1]) {
        return true;
    }
    let mut rings = Vec::new();
    if let Some(outer) = quantize_ring(&poly.outer) {
        rings.push(outer);
    }
    for hole in &poly.holes {
        if let Some(ring) = quantize_ring(hole) {
            rings.push(ring);
        }
    }
    for ring in &rings {
        if ring.len() < 2 {
            continue;
        }
        let mut prev = ring.len() - 1;
        for i in 0..ring.len() {
            if segs_hit(a, b, ring[prev], ring[i]) {
                return true;
            }
            prev = i;
        }
    }
    false
}

/// Douglas-Peucker sobre un anillo cerrado; conserva el original si quedaría degenerado.
/// Solo para pintar. `assess` no llama aquí.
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

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Extrae el único JSON de un ZIP de ENAIRE (métodos 0 y 8, sin cifrar).
/// Comprueba tamaño descomprimido y CRC-32 ISO-HDLC del directorio central.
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
        let flags = le16(bytes, at + 8).ok_or_else(bad)?;
        if flags & 1 != 0 {
            return Err("ZIP de ENAIRE cifrado".into());
        }
        let method = le16(bytes, at + 10).ok_or_else(bad)?;
        let crc = le32(bytes, at + 16).ok_or_else(bad)?;
        let packed = le32(bytes, at + 20).ok_or_else(bad)? as usize;
        let unpacked = le32(bytes, at + 24).ok_or_else(bad)? as usize;
        let name_len = le16(bytes, at + 28).ok_or_else(bad)? as usize;
        let extra_len = le16(bytes, at + 30).ok_or_else(bad)? as usize;
        let comment_len = le16(bytes, at + 32).ok_or_else(bad)? as usize;
        let local = le32(bytes, at + 42).ok_or_else(bad)? as usize;
        let name = bytes.get(at + 46..at + 46 + name_len).unwrap_or_default();
        let is_json = name.ends_with(b".json") || name.ends_with(b".geojson");
        if is_json {
            if packed > MAX_JSON || unpacked > MAX_JSON || unpacked == 0 {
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
                0 => {
                    if packed != unpacked {
                        return Err(bad());
                    }
                    packed_bytes.to_vec()
                }
                8 => {
                    let mut out = Vec::with_capacity(unpacked.min(8 * 1024 * 1024));
                    flate2::read::DeflateDecoder::new(packed_bytes)
                        .take(MAX_JSON as u64 + 1)
                        .read_to_end(&mut out)
                        .map_err(|_| bad())?;
                    out
                }
                _ => return Err("Compresión ZIP no soportada".into()),
            };
            if out.len() != unpacked || out.len() > MAX_JSON {
                return Err("El GeoJSON de ENAIRE es demasiado grande".into());
            }
            if crc32(&out) != crc {
                return Err("CRC-32 del ZIP de ENAIRE no coincide".into());
            }
            return Ok(out);
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    Err("El ZIP de ENAIRE no contiene GeoJSON".into())
}

/// Los cuatro estados de la evaluación. Ninguno significa cielo libre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneState {
    Unchecked,
    Review,
    Published,
    Incomplete,
}

impl ZoneState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unchecked => "Sin comprobar",
            Self::Review => "Revisar",
            Self::Published => "Zona publicada",
            Self::Incomplete => "Capa incompleta",
        }
    }

    /// Token de log, en inglés. No es una etiqueta de la cabina.
    pub fn log_token(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Review => "review",
            Self::Published => "published",
            Self::Incomplete => "incomplete",
        }
    }
}

/// Los cuatro estados exigen confirmación antes de subir. Ninguno la salta.
pub fn upload_needs_explicit_confirm(state: ZoneState) -> bool {
    matches!(
        state,
        ZoneState::Unchecked | ZoneState::Review | ZoneState::Published | ZoneState::Incomplete
    )
}

/// Extremo de un tramo, ya cuantizado al hashear. `alt_m` es la altura del plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SealPoint {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: f64,
    pub hold_s: f64,
    pub photo: bool,
}

/// DEM y datum de un tramo. El datum de la altura planificada no es el del terreno.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegDem {
    pub craft: CraftDatum,
    /// Nombre del datum del terreno. Vacío si no hay paquete abierto.
    pub dem_datum: &'static str,
    /// Metros por píxel ×100. Cero si no hay muestra.
    pub metres_per_px_q: u32,
    pub missing: bool,
}

/// Capa que entra en el sello. La huella no lleva mensaje ni contacto.
#[derive(Debug, Clone, Copy)]
pub struct LayerSeal<'a> {
    pub downloaded: &'a str,
    pub fingerprint: &'a [u8],
    pub discarded: u64,
}

/// Sello de subida. Un waypoint distinto, la capa, el DEM o el datum rompen el tramo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadSeal {
    pub state: ZoneState,
    pub legs: Vec<[u8; 32]>,
    pub home: [u8; 32],
}

/// Número de tramos: un punto suelto es un tramo; dos o más puntos forman segmentos.
pub fn leg_count(points: usize) -> usize {
    match points {
        0 => 0,
        1 => 1,
        n => n - 1,
    }
}

/// Hash por tramo. No registra coordenadas en ningún log: el resultado es el digest.
pub fn mission_seal(
    points: &[SealPoint],
    layer: LayerSeal<'_>,
    legs: &[LegDem],
    state: ZoneState,
    home: Option<[f64; 2]>,
) -> UploadSeal {
    let n = leg_count(points.len());
    if n == 0 || legs.len() != n {
        return UploadSeal {
            state,
            legs: Vec::new(),
            home: home_digest(home),
        };
    }
    let mut out = Vec::with_capacity(n);
    for index in 0..n {
        let (a, b, kind) = if points.len() == 1 {
            (points[0], points[0], 0u8)
        } else {
            (points[index], points[index + 1], 1u8)
        };
        out.push(leg_digest(index as u16, kind, &a, &b, layer, &legs[index]));
    }
    UploadSeal {
        state,
        legs: out,
        home: home_digest(home),
    }
}

fn fingerprint_zones(zones: &[Zone]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((zones.len() as u64).to_le_bytes());
    for zone in zones {
        hasher.update(zone.id.as_bytes());
        hasher.update([0]);
        hasher.update([zone.layer as u8, zone.kind as u8]);
        hasher.update(zone.reason.as_bytes());
        hasher.update([0]);
        push_f64(&mut hasher, zone.lower);
        hasher.update([zone.lower_ref as u8]);
        match zone.upper {
            Some(upper) => {
                hasher.update([1]);
                push_f64(&mut hasher, upper);
            }
            None => hasher.update([0]),
        }
        hasher.update([
            zone.upper_ref as u8,
            u8::from(zone.limited),
            u8::from(zone.schedule_unreadable),
        ]);
        hasher.update((zone.windows.len() as u32).to_le_bytes());
        for window in &zone.windows {
            hasher.update((window.days.len() as u16).to_le_bytes());
            hasher.update(window.days.as_slice());
            hasher.update(window.start_min.to_le_bytes());
            hasher.update(window.end_min.to_le_bytes());
        }
        hasher.update((zone.geometry.len() as u32).to_le_bytes());
        for polygon in &zone.geometry {
            push_ring(&mut hasher, &polygon.outer);
            hasher.update((polygon.holes.len() as u32).to_le_bytes());
            for hole in &polygon.holes {
                push_ring(&mut hasher, hole);
            }
        }
    }
    hasher.finalize().into()
}

fn push_ring(hasher: &mut Sha256, ring: &[[f64; 2]]) {
    hasher.update((ring.len() as u32).to_le_bytes());
    for [lon, lat] in ring {
        push_i32(hasher, q_deg(*lon));
        push_i32(hasher, q_deg(*lat));
    }
}

fn push_f64(hasher: &mut Sha256, value: f64) {
    hasher.update(value.to_bits().to_le_bytes());
}

fn push_i32(hasher: &mut Sha256, value: i32) {
    hasher.update(value.to_le_bytes());
}

fn q_deg(value: f64) -> i32 {
    if !value.is_finite() {
        return i32::MIN;
    }
    (value * SCALE)
        .round()
        .clamp(i32::MIN as f64 + 1.0, i32::MAX as f64) as i32
}

fn q_mm(value: f64) -> i32 {
    if !value.is_finite() {
        return i32::MIN;
    }
    (value * 1000.0)
        .round()
        .clamp(i32::MIN as f64 + 1.0, i32::MAX as f64) as i32
}

fn q_ms(value: f64) -> u32 {
    if !value.is_finite() || value < 0.0 {
        return u32::MAX;
    }
    (value * 1000.0).round().min(u32::MAX as f64 - 1.0) as u32
}

fn home_digest(home: Option<[f64; 2]>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    match home {
        Some([lat, lon]) => {
            hasher.update([1]);
            push_i32(&mut hasher, q_deg(lat));
            push_i32(&mut hasher, q_deg(lon));
        }
        None => hasher.update([0]),
    }
    hasher.finalize().into()
}

fn leg_digest(
    index: u16,
    kind: u8,
    a: &SealPoint,
    b: &SealPoint,
    layer: LayerSeal<'_>,
    dem: &LegDem,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(index.to_le_bytes());
    hasher.update([kind]);
    push_point(&mut hasher, a);
    push_point(&mut hasher, b);
    hasher.update(layer.downloaded.as_bytes());
    hasher.update([0]);
    hasher.update(layer.fingerprint);
    hasher.update(layer.discarded.to_le_bytes());
    hasher.update(dem.craft.log_token().as_bytes());
    hasher.update([0]);
    hasher.update(dem.dem_datum.as_bytes());
    hasher.update([0]);
    hasher.update(dem.metres_per_px_q.to_le_bytes());
    hasher.update([u8::from(dem.missing)]);
    hasher.finalize().into()
}

fn push_point(hasher: &mut Sha256, point: &SealPoint) {
    push_i32(hasher, q_deg(point.lat));
    push_i32(hasher, q_deg(point.lon));
    push_i32(hasher, q_mm(point.alt_m));
    hasher.update(q_ms(point.hold_s).to_le_bytes());
    hasher.update([u8::from(point.photo)]);
}

/// Zona citada por la evaluación. Sin anillos ni coordenadas.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZoneHit {
    pub id: String,
    pub title: String,
    pub layer: Layer,
    pub kind: ZoneKind,
    pub limits: String,
    pub reason: String,
    pub message: String,
    pub contact: String,
    pub active: bool,
    pub schedule_unreadable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemNote {
    pub datum: &'static str,
    pub nominal_m_per_px: f64,
    pub metres_per_px: f64,
    pub uncertainty_m: f64,
    pub missing_tile: bool,
    pub leaves_to_aws: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Assessment {
    pub state: ZoneState,
    pub hits: Vec<ZoneHit>,
    pub discarded: u64,
    pub layer_age_days: Option<i64>,
    pub dem: Option<DemNote>,
    pub schedule_unreadable: bool,
    pub from_ip: bool,
    pub saw_home: bool,
    pub saw_rtl: bool,
}

impl Assessment {
    pub fn advisory(&self) -> &'static str {
        "Aviso orientativo. No es el visor oficial de ENAIRE."
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AssessQuery {
    pub now: DateTime<Utc>,
    pub today: NaiveDate,
    pub ground: Option<crate::atlas::dem::ZoneGround>,
    pub from_ip: bool,
}

/// Hay alguna zona AGL frente a una altura AMSL, o al revés.
/// El DEM Terrarium (EGM96) puede unir esos dos datums. WGS84 no.
pub fn needs_terrain(data: &Dataset, samples: &[FixSample]) -> bool {
    let agl = samples.iter().any(|s| s.datum == CraftDatum::Agl);
    let amsl = samples.iter().any(|s| s.datum == CraftDatum::Amsl);
    if !agl && !amsl {
        return false;
    }
    data.zones.iter().any(|z| {
        let refs = [z.lower_ref, z.upper_ref];
        (agl && refs.contains(&VerticalDatum::Amsl)) || (amsl && refs.contains(&VerticalDatum::Agl))
    })
}

/// Evaluación pura. No pinta, no descarga y no manda nada al aparato.
pub fn assess(data: &Dataset, samples: &[FixSample], query: AssessQuery) -> Assessment {
    let dem = query.ground.map(|g| DemNote {
        datum: crate::atlas::dem::VERTICAL_DATUM,
        nominal_m_per_px: crate::atlas::dem::Z12_NOMINAL_M_PER_PX,
        metres_per_px: g.metres_per_px,
        uncertainty_m: g.uncertainty_m,
        missing_tile: g.missing_tile,
        leaves_to_aws: true,
    });
    let base = Assessment {
        state: ZoneState::Unchecked,
        hits: Vec::new(),
        discarded: data.discarded,
        layer_age_days: data.layer_age_days(query.today),
        dem,
        schedule_unreadable: false,
        from_ip: query.from_ip,
        saw_home: false,
        saw_rtl: false,
    };
    if query.from_ip || samples.is_empty() || !data.has_layer() {
        return base;
    }
    let mut out = base;
    out.saw_home = samples.iter().any(|s| s.role == SampleRole::Home);
    out.saw_rtl = samples.iter().any(|s| s.role == SampleRole::Rtl);
    let mut overlap = false;
    let mut needs_tile = false;
    let mut unknown = false;
    let mut separated = false;
    let mut inactive = false;
    for index in horizontal_hits(data, samples) {
        let zone = &data.zones[index];
        let hit = zone_hit(zone, zone.active_at(query.now));
        if hit.schedule_unreadable {
            out.schedule_unreadable = true;
        }
        if !hit.active {
            inactive = true;
            out.hits.push(hit);
            continue;
        }
        match vertical(zone, samples, query.ground) {
            Vert::Overlap => {
                overlap = true;
                out.hits.push(hit);
            }
            Vert::NeedsTile => {
                needs_tile = true;
                out.hits.push(hit);
            }
            Vert::Unknown => {
                unknown = true;
                out.hits.push(hit);
            }
            Vert::Clear => {
                separated = true;
                out.hits.push(hit);
            }
        }
    }
    out.state = if overlap {
        ZoneState::Published
    } else if needs_tile {
        ZoneState::Unchecked
    } else if data.geometry_incomplete() {
        ZoneState::Incomplete
    } else {
        // Fuera del volumen, horario en pausa o datum no comparable: se revisa.
        // No hay un quinto estado de cielo despejado.
        let _ = (unknown, separated, inactive);
        ZoneState::Review
    };
    out
}

fn zone_hit(zone: &Zone, active: bool) -> ZoneHit {
    ZoneHit {
        id: zone.id.clone(),
        title: zone.title(),
        layer: zone.layer,
        kind: zone.kind,
        limits: zone.limits(),
        reason: zone.reason.clone(),
        message: zone.message.clone(),
        contact: zone.contact.clone(),
        active,
        schedule_unreadable: zone.schedule_unreadable,
    }
}

fn horizontal_hits(data: &Dataset, samples: &[FixSample]) -> Vec<usize> {
    let grid = data.grid();
    let mut ids = Vec::new();
    for sample in samples {
        let Some((x, y)) = q_pair(sample.lon, sample.lat) else {
            continue;
        };
        ids.extend(grid.candidates(x, y, x, y));
    }
    for pair in samples.windows(2) {
        let Some(a) = q_pair(pair[0].lon, pair[0].lat) else {
            continue;
        };
        let Some(b) = q_pair(pair[1].lon, pair[1].lat) else {
            continue;
        };
        let min_x = a.0.min(b.0);
        let min_y = a.1.min(b.1);
        let max_x = a.0.max(b.0);
        let max_y = a.1.max(b.1);
        ids.extend(grid.candidates(min_x, min_y, max_x, max_y));
    }
    ids.sort_unstable();
    ids.dedup();
    ids.retain(|&i| {
        let zone = &data.zones[i];
        samples
            .iter()
            .any(|s| q_pair(s.lon, s.lat).is_some_and(|(x, y)| zone.contains_q(x, y)))
            || samples.windows(2).any(|pair| {
                let Some(a) = q_pair(pair[0].lon, pair[0].lat) else {
                    return false;
                };
                let Some(b) = q_pair(pair[1].lon, pair[1].lat) else {
                    return false;
                };
                zone.hits_segment([a.0, a.1], [b.0, b.1])
            })
    });
    ids
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vert {
    Overlap,
    Clear,
    Unknown,
    NeedsTile,
}

fn vertical(
    zone: &Zone,
    samples: &[FixSample],
    ground: Option<crate::atlas::dem::ZoneGround>,
) -> Vert {
    if zone.full_column() {
        return Vert::Overlap;
    }
    let mut acc = Vert::Clear;
    let mut saw = false;
    for sample in samples {
        if q_pair(sample.lon, sample.lat).is_some_and(|(x, y)| zone.contains_q(x, y)) {
            acc = worse(acc, sample_vert(zone, sample, ground));
            saw = true;
        }
    }
    for pair in samples.windows(2) {
        let Some(a) = q_pair(pair[0].lon, pair[0].lat) else {
            continue;
        };
        let Some(b) = q_pair(pair[1].lon, pair[1].lat) else {
            continue;
        };
        if zone.hits_segment([a.0, a.1], [b.0, b.1]) {
            acc = worse(acc, segment_vert(zone, &pair[0], &pair[1], ground));
            saw = true;
        }
    }
    if saw {
        acc
    } else {
        Vert::Clear
    }
}

fn worse(a: Vert, b: Vert) -> Vert {
    match (a, b) {
        (Vert::Overlap, _) | (_, Vert::Overlap) => Vert::Overlap,
        (Vert::NeedsTile, _) | (_, Vert::NeedsTile) => Vert::NeedsTile,
        (Vert::Unknown, _) | (_, Vert::Unknown) => Vert::Unknown,
        _ => Vert::Clear,
    }
}

fn sample_vert(
    zone: &Zone,
    sample: &FixSample,
    ground: Option<crate::atlas::dem::ZoneGround>,
) -> Vert {
    if zone.full_column() {
        return Vert::Overlap;
    }
    let Some(height) = sample.height_m.filter(|h| h.is_finite()) else {
        return Vert::Unknown;
    };
    match convert(zone, sample.datum, height, ground) {
        Conv::Height(h, u) => {
            if intervals_overlap(h, h, u, zone.lower, zone.upper) {
                Vert::Overlap
            } else {
                Vert::Clear
            }
        }
        Conv::NeedsTile => Vert::NeedsTile,
        Conv::Unknown => Vert::Unknown,
    }
}

fn segment_vert(
    zone: &Zone,
    a: &FixSample,
    b: &FixSample,
    ground: Option<crate::atlas::dem::ZoneGround>,
) -> Vert {
    if zone.full_column() {
        return Vert::Overlap;
    }
    let (Some(ha), Some(hb)) = (
        a.height_m.filter(|h| h.is_finite()),
        b.height_m.filter(|h| h.is_finite()),
    ) else {
        return Vert::Unknown;
    };
    match (
        convert(zone, a.datum, ha, ground),
        convert(zone, b.datum, hb, ground),
    ) {
        (Conv::Height(h0, u0), Conv::Height(h1, u1)) => {
            if intervals_overlap(h0, h1, u0.max(u1), zone.lower, zone.upper) {
                Vert::Overlap
            } else {
                Vert::Clear
            }
        }
        (Conv::NeedsTile, _) | (_, Conv::NeedsTile) => Vert::NeedsTile,
        _ => Vert::Unknown,
    }
}

enum Conv {
    Height(f64, f64),
    NeedsTile,
    Unknown,
}

fn band_datum(zone: &Zone) -> Option<VerticalDatum> {
    if zone.upper.is_some() && zone.upper_ref != zone.lower_ref {
        return None;
    }
    (zone.lower_ref != VerticalDatum::Other).then_some(zone.lower_ref)
}

fn convert(
    zone: &Zone,
    craft: CraftDatum,
    height: f64,
    ground: Option<crate::atlas::dem::ZoneGround>,
) -> Conv {
    let Some(datum) = band_datum(zone) else {
        return Conv::Unknown;
    };
    match (datum, craft) {
        (VerticalDatum::Agl, CraftDatum::Agl)
        | (VerticalDatum::Amsl, CraftDatum::Amsl)
        | (VerticalDatum::Wgs84, CraftDatum::Wgs84) => Conv::Height(height, 0.0),
        (VerticalDatum::Agl, CraftDatum::Amsl) | (VerticalDatum::Amsl, CraftDatum::Agl) => {
            match ground {
                Some(g) if !g.missing_tile && g.egm96_m.is_some() => {
                    let ground_m = g.egm96_m.unwrap_or(0.0);
                    let h = if datum == VerticalDatum::Agl {
                        height - ground_m
                    } else {
                        height + ground_m
                    };
                    Conv::Height(h, g.uncertainty_m)
                }
                _ => Conv::NeedsTile,
            }
        }
        _ => Conv::Unknown,
    }
}

fn intervals_overlap(h0: f64, h1: f64, uncertainty: f64, lower: f64, upper: Option<f64>) -> bool {
    let lo = h0.min(h1) - uncertainty;
    let hi = h0.max(h1) + uncertainty;
    let top = upper.unwrap_or(f64::INFINITY);
    lo <= top && hi >= lower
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
    fn overnight_window_uses_previous_day_after_midnight() {
        let w = TimeWindow {
            days: vec![4],
            start_min: 22 * 60,
            end_min: 6 * 60,
        };
        let sat = DateTime::parse_from_rfc3339("2026-12-19T02:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(w.covers(sat));
        let sat_noon = DateTime::parse_from_rfc3339("2026-12-19T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(!w.covers(sat_noon));
        let fri_night = DateTime::parse_from_rfc3339("2026-12-18T23:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(w.covers(fri_night));
        assert_eq!(parse_clock("22:00"), Some(1320));
        assert_eq!(parse_clock("22:00:00"), None);
    }

    fn noon() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-14T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()
    }

    fn query_at(now: DateTime<Utc>, ground: Option<crate::atlas::dem::ZoneGround>) -> AssessQuery {
        AssessQuery {
            now,
            today: today(),
            ground,
            from_ip: false,
        }
    }

    fn craft(lat: f64, lon: f64, height: f64, datum: CraftDatum) -> FixSample {
        FixSample {
            lat,
            lon,
            height_m: Some(height),
            datum,
            role: SampleRole::Craft,
        }
    }

    fn loaded(zones: Vec<Zone>, discarded: u64) -> Dataset {
        Dataset::make(
            zones,
            "2026-06-08T10:30:46".into(),
            "2026-12-01T00:00:00Z".into(),
            discarded,
        )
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
        assert_eq!(z.upper, Some(900.));
        assert!(z.contains(40.1, -2.8), "exterior sin agujero");
        assert!(!z.contains(40.3, -2.5), "dentro del agujero");
        assert!(
            z.contains(40.5, -3.0),
            "el borde exterior cuenta como dentro"
        );
        assert!(
            z.contains(40.3, -2.6),
            "el borde del agujero cuenta como dentro"
        );
        assert!(!z.contains(42.0, -2.5), "fuera de la caja");
        assert_eq!(z.limits(), "45–900 m AGL");
        let shown = format!("{z:?}");
        assert!(!shown.contains("-2.8"), "{shown}");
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
    fn evaluation_keeps_a_bump_that_paint_simplification_drops() {
        let json = r#"{
          "type": "Feature",
          "properties": {
            "identifier": "BUMP", "type": "PROHIBITED",
            "verticalLayer": {"lower": 0, "lowerReference": "AGL"}
          },
          "geometry": {"type": "Polygon", "coordinates": [[
            [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.5, 1.00005], [0.0, 1.0], [0.0, 0.0]
          ]]}
        }"#;
        let feature: serde_json::Value = serde_json::from_str(json).unwrap();
        let z = parse_feature(&feature, Layer::Aero).unwrap();
        assert!(z.upper.is_none(), "sin upper el techo es ilimitado");
        assert!(z.contains(1.00002, 0.5), "el original contiene el pico");
        let paint = quantize_ring(&z.rings[0]).unwrap();
        let (x, y) = q_pair(0.5, 1.00002).unwrap();
        assert!(
            !ring_contains_q(&paint, x, y),
            "el anillo de pintura ya no contiene el pico"
        );
    }

    #[test]
    fn multipolygon_collection_segment_and_integer_border() {
        let json = r#"{
          "type": "FeatureCollection",
          "features": [
            {"type":"Feature","properties":{"identifier":"MP","type":"PROHIBITED",
              "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":120,"upperReference":"AGL"}},
             "geometry":{"type":"MultiPolygon","coordinates":[
               [[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0],[0.0,0.0]]],
               [[[10.0,10.0],[11.0,10.0],[11.0,11.0],[10.0,11.0],[10.0,10.0]]]
             ]}},
            {"type":"Feature","properties":{"identifier":"GC","type":"CONDITIONAL",
              "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":50,"upperReference":"AGL"}},
             "geometry":{"type":"GeometryCollection","geometries":[
               {"type":"LineString","coordinates":[[0,0],[1,1]]},
               {"type":"Polygon","coordinates":[[[-3.0,40.0],[-2.0,40.0],[-2.0,41.0],[-3.0,41.0],[-3.0,40.0]]]}
             ]}},
            {"type":"Feature","properties":{"identifier":"PT"},"geometry":{"type":"Point","coordinates":[0,0]}}
          ]
        }"#;
        let (zones, _, discarded) = parse_geojson(json.as_bytes(), Layer::Aero).unwrap();
        assert_eq!(discarded, 1, "el Point se cuenta como descarte");
        assert!(zones.iter().any(|z| z.id == "MP" && z.contains(10.5, 10.5)));
        assert!(zones.iter().any(|z| z.id == "MP" && !z.contains(0.5, 10.5)));
        let data = loaded(zones, discarded);
        let crossing = [
            craft(40.5, -3.5, 30.0, CraftDatum::Agl),
            FixSample {
                lat: 40.5,
                lon: -1.5,
                height_m: Some(30.0),
                datum: CraftDatum::Agl,
                role: SampleRole::Rtl,
            },
        ];
        let hit = assess(&data, &crossing, query_at(noon(), None));
        assert_eq!(hit.state, ZoneState::Published);
        assert!(hit.saw_rtl);
        assert!(hit.hits.iter().any(|h| h.id == "GC"));
        let miss = [
            craft(40.5, -5.0, 30.0, CraftDatum::Agl),
            craft(40.5, -4.0, 30.0, CraftDatum::Agl),
        ];
        let miss = assess(&data, &miss, query_at(noon(), None));
        assert_ne!(miss.state, ZoneState::Published);
        let edge = [craft(40.5, -3.0, 30.0, CraftDatum::Agl)];
        assert_eq!(
            assess(&data, &edge, query_at(noon(), None)).state,
            ZoneState::Published
        );
    }

    #[test]
    fn upper_absent_uom_datum_schedule_and_four_states() {
        let unlimited = r#"{
          "type":"Feature","properties":{"identifier":"OPEN","type":"PROHIBITED",
            "limitedApplicability": true,
            "applicability":[{"schedule":[{"day":["MON"],"startTime":"08:00","endTime":"18:00"}]}],
            "verticalLayer":{"lower":0,"lowerReference":"AGL","uom":"M"}},
          "geometry":{"type":"Polygon","coordinates":[[[-1,0],[1,0],[1,1],[-1,1],[-1,0]]]}
        }"#;
        let z = parse_feature(&serde_json::from_str(unlimited).unwrap(), Layer::Aero).unwrap();
        assert!(z.upper.is_none());
        assert_eq!(z.limits(), "0–∞ m AGL");
        let inside = [craft(0.5, 0.0, 5_000.0, CraftDatum::Agl)];
        let monday = assess(&loaded(vec![z.clone()], 0), &inside, query_at(noon(), None));
        assert_eq!(monday.state, ZoneState::Published);
        let night = DateTime::parse_from_rfc3339("2026-12-14T20:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            assess(&loaded(vec![z], 0), &inside, query_at(night, None)).state,
            ZoneState::Review
        );

        let feet = r#"{
          "type":"Feature","properties":{"identifier":"FT","type":"PROHIBITED",
            "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":100,"upperReference":"AGL","uom":"FT"}},
          "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}
        }"#;
        let z = parse_feature(&serde_json::from_str(feet).unwrap(), Layer::Infra).unwrap();
        assert!((z.upper.unwrap() - 30.48).abs() < 1e-9);
        let low = assess(
            &loaded(vec![z.clone()], 0),
            &[craft(0.5, 0.5, 20.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(low.state, ZoneState::Published);
        let high = assess(
            &loaded(vec![z], 0),
            &[craft(0.5, 0.5, 40.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(high.state, ZoneState::Review);

        let amsl = r#"{
          "type":"Feature","properties":{"identifier":"SEA","type":"PROHIBITED",
            "verticalLayer":{"lower":0,"lowerReference":"AMSL","upper":500,"upperReference":"AMSL"}},
          "geometry":{"type":"Polygon","coordinates":[[[2,2],[3,2],[3,3],[2,3],[2,2]]]}
        }"#;
        let z = parse_feature(&serde_json::from_str(amsl).unwrap(), Layer::Aero).unwrap();
        let wgs = assess(
            &loaded(vec![z.clone()], 0),
            &[craft(2.5, 2.5, 100.0, CraftDatum::Wgs84)],
            query_at(noon(), None),
        );
        assert_eq!(wgs.state, ZoneState::Review, "WGS84 no se compara con AMSL");
        let missing = crate::atlas::dem::ZoneGround::missing(19.0);
        let agl_craft = assess(
            &loaded(vec![z.clone()], 0),
            &[craft(2.5, 2.5, 100.0, CraftDatum::Agl)],
            query_at(noon(), Some(missing)),
        );
        assert_eq!(agl_craft.state, ZoneState::Unchecked);
        assert!(agl_craft.dem.unwrap().missing_tile);
        assert!(agl_craft.dem.unwrap().leaves_to_aws);
        assert_eq!(agl_craft.dem.unwrap().datum, "EGM96");
        let ground = crate::atlas::dem::ZoneGround {
            egm96_m: Some(100.0),
            metres_per_px: 19.0,
            uncertainty_m: 16.0,
            missing_tile: false,
        };
        let converted = assess(
            &loaded(vec![z], 0),
            &[craft(2.5, 2.5, 50.0, CraftDatum::Agl)],
            query_at(noon(), Some(ground)),
        );
        assert_eq!(
            converted.state,
            ZoneState::Published,
            "50 m AGL + suelo 100 = 150 AMSL"
        );

        let garbage = r#"{
          "type":"Feature","properties":{"identifier":"BADTIME","type":"PROHIBITED",
            "limitedApplicability": true, "applicability":[{"schedule":[{"startTime":"mañana"}]}],
            "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":100,"upperReference":"AGL"}},
          "geometry":{"type":"Polygon","coordinates":[[[4,4],[5,4],[5,5],[4,5],[4,4]]]}
        }"#;
        let z = parse_feature(&serde_json::from_str(garbage).unwrap(), Layer::Urbano).unwrap();
        assert!(z.schedule_unreadable);
        let active = assess(
            &loaded(vec![z], 0),
            &[craft(4.5, 4.5, 10.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(active.state, ZoneState::Published);
        assert!(active.schedule_unreadable);

        let none = assess(
            &Dataset::default(),
            &[craft(0.0, 0.0, 1.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(none.state, ZoneState::Unchecked);
        let outside = assess(
            &loaded(Vec::new(), 0),
            &[craft(0.0, 0.0, 1.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(outside.state, ZoneState::Review);
        let partial = loaded(Vec::new(), 3);
        assert_eq!(
            assess(
                &partial,
                &[craft(0.0, 0.0, 1.0, CraftDatum::Agl)],
                query_at(noon(), None)
            )
            .state,
            ZoneState::Incomplete
        );
        let ip = AssessQuery {
            from_ip: true,
            ..query_at(noon(), None)
        };
        let hidden = assess(
            &loaded(vec![square_zone()], 0),
            &[craft(0.5, 0.5, 10.0, CraftDatum::Agl)],
            ip,
        );
        assert_eq!(hidden.state, ZoneState::Unchecked);
        assert!(hidden.hits.is_empty());
        assert!(hidden.from_ip);
        let age = loaded(vec![square_zone()], 0).layer_age_days(today());
        assert_eq!(age, Some(15));
        for state in [
            ZoneState::Unchecked,
            ZoneState::Review,
            ZoneState::Published,
            ZoneState::Incomplete,
        ] {
            let label = state.label().to_ascii_lowercase();
            assert!(!label.contains("fuera"));
            assert!(!label.contains("libre"));
            assert!(!label.contains("seguro"));
            assert!(!label.contains("vigente"));
        }
    }

    fn square_zone() -> Zone {
        parse_feature(
            &serde_json::from_str(
                r#"{
                  "type":"Feature","properties":{"identifier":"SQ","type":"PROHIBITED",
                    "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":120,"upperReference":"AGL"}},
                  "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}
                }"#,
            )
            .unwrap(),
            Layer::Aero,
        )
        .unwrap()
    }

    #[test]
    fn zero_upper_is_not_unlimited_and_home_segment_counts() {
        let json = r#"{
          "type":"Feature","properties":{"identifier":"ZERO","type":"PROHIBITED",
            "verticalLayer":{"lower":0,"lowerReference":"AGL","upper":0,"upperReference":"AGL"}},
          "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}
        }"#;
        let z = parse_feature(&serde_json::from_str(json).unwrap(), Layer::Aero).unwrap();
        assert_eq!(z.upper, Some(0.0));
        let above = assess(
            &loaded(vec![z], 0),
            &[craft(0.5, 0.5, 10.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        assert_eq!(above.state, ZoneState::Review);
        let home = [
            craft(50.0, 10.0, 20.0, CraftDatum::Agl),
            FixSample {
                lat: 0.5,
                lon: 0.5,
                height_m: Some(20.0),
                datum: CraftDatum::Agl,
                role: SampleRole::Home,
            },
        ];
        let hit = assess(
            &loaded(vec![square_zone()], 0),
            &home,
            query_at(noon(), None),
        );
        assert_eq!(hit.state, ZoneState::Published);
        assert!(hit.saw_home);
    }

    #[test]
    fn hit_json_has_no_rings() {
        let hit = assess(
            &loaded(vec![square_zone()], 0),
            &[craft(0.5, 0.5, 10.0, CraftDatum::Agl)],
            query_at(noon(), None),
        );
        let json = serde_json::to_string(&hit.hits).unwrap();
        assert!(!json.contains("rings"));
        assert!(!json.contains("coordinates"));
        assert!(!json.contains("geometry"));
        assert_eq!(
            hit.advisory(),
            "Aviso orientativo. No es el visor oficial de ENAIRE."
        );
    }

    #[test]
    fn unzip_reads_stored_and_deflated_single_entry() {
        fn build(name: &str, data: &[u8], deflate: bool, crc_ok: bool, size_ok: bool) -> Vec<u8> {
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
            let mut crc = crc32(data);
            if !crc_ok {
                crc = crc.wrapping_add(1);
            }
            let unpacked = if size_ok {
                data.len() as u32
            } else {
                data.len() as u32 + 1
            };
            let mut zip = Vec::new();
            zip.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            zip.extend_from_slice(&[20, 0, 0, 0, method as u8, (method >> 8) as u8]);
            zip.extend_from_slice(&[0; 4]);
            zip.extend_from_slice(&crc.to_le_bytes());
            zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            zip.extend_from_slice(&unpacked.to_le_bytes());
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
            zip.extend_from_slice(&unpacked.to_le_bytes());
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
            let zip = build("data/ZGUAS.json", body, deflate, true, true);
            assert_eq!(unzip_single(&zip).unwrap(), body);
            assert!(unzip_single(&build("data/ZGUAS.json", body, deflate, false, true)).is_err());
            assert!(unzip_single(&build("data/ZGUAS.json", body, deflate, true, false)).is_err());
        }
        assert!(unzip_single(b"not a zip").is_err());
    }

    #[test]
    fn official_hosts_reject_other_names() {
        for layer in Layer::ALL {
            assert!(official_zip_url(layer.url()), "{}", layer.url());
            assert!(!layer.url().to_ascii_lowercase().contains("servais"));
        }
        assert!(official_zip_url(SOURCE_PAGE));
        assert!(DRONES_PAGE.starts_with("https://drones.enaire.es"));
        assert!(!DRONES_PAGE.to_ascii_lowercase().contains("servais"));
        assert!(!official_zip_url(
            "http://aip.enaire.es/recursos/descargas/ZGUAS/ZGUAS_Aero.zip"
        ));
        assert!(!official_zip_url(
            "https://aip.enaire.es:8443/ZGUAS_Aero.zip"
        ));
        assert!(!official_zip_url(
            "https://user:pw@aip.enaire.es/ZGUAS_Aero.zip"
        ));
        assert!(!official_zip_url(
            "https://aip.enaire.es.evil.test/ZGUAS_Aero.zip"
        ));
        assert!(!official_zip_url(
            "https://servais.enaire.es/ZGUAS_Aero.zip"
        ));
        assert!(crate::atlas::dem::SOURCE.contains("amazonaws.com"));
    }

    #[test]
    fn module_does_not_issue_flight_commands_or_clearance_words() {
        let src = include_str!("enaire.rs");
        let prod = src.split("mod tests").next().unwrap();
        for needle in [
            "ConfirmAction",
            "MISSION_START",
            "DO_SET_MODE",
            "Fuera de las zonas",
            "vigente",
            "servais",
        ] {
            assert!(
                !prod
                    .to_ascii_lowercase()
                    .contains(&needle.to_ascii_lowercase()),
                "{needle}"
            );
        }
    }

    fn point(lat: f64, lon: f64, alt_m: f64) -> SealPoint {
        SealPoint {
            lat,
            lon,
            alt_m,
            hold_s: 0.0,
            photo: false,
        }
    }

    fn dem_ok() -> LegDem {
        LegDem {
            craft: CraftDatum::Agl,
            dem_datum: "EGM96",
            metres_per_px_q: 1900,
            missing: false,
        }
    }

    fn layer_of<'a>(data: &'a Dataset, fingerprint: &'a [u8]) -> LayerSeal<'a> {
        LayerSeal {
            downloaded: &data.downloaded,
            fingerprint,
            discarded: data.discarded,
        }
    }

    #[test]
    fn every_zone_state_asks_for_an_explicit_upload_confirm() {
        for state in [
            ZoneState::Unchecked,
            ZoneState::Review,
            ZoneState::Published,
            ZoneState::Incomplete,
        ] {
            assert!(upload_needs_explicit_confirm(state));
            assert!(!state.log_token().is_empty());
        }
    }

    #[test]
    fn seal_breaks_when_a_waypoint_layer_dem_or_datum_changes() {
        let data = loaded(
            vec![zone_box(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], Layer::Aero)],
            0,
        );
        let points = [
            point(40.0, -3.0, 30.0),
            point(40.01, -3.0, 35.0),
            point(40.02, -3.01, 40.0),
        ];
        let legs = [dem_ok(), dem_ok()];
        let fp = data.layer_fingerprint();
        let layer = layer_of(&data, &fp);
        let seal = mission_seal(&points, layer, &legs, ZoneState::Review, None);
        assert_eq!(seal.legs.len(), 2);
        assert_ne!(seal.legs[0], seal.legs[1]);

        let mut moved = points;
        moved[1].lat += 0.001;
        let next = mission_seal(&moved, layer, &legs, ZoneState::Review, None);
        assert_ne!(seal, next);
        assert_ne!(seal.legs[0], next.legs[0]);
        assert_ne!(seal.legs[1], next.legs[1]);

        let mut tail = points;
        tail[2].alt_m += 5.0;
        let tail_seal = mission_seal(&tail, layer, &legs, ZoneState::Review, None);
        assert_eq!(seal.legs[0], tail_seal.legs[0]);
        assert_ne!(seal.legs[1], tail_seal.legs[1]);

        let mut other = data.clone();
        other.downloaded = "2026-12-02T00:00:00Z".into();
        let fp_b = other.layer_fingerprint();
        let layer_b = layer_of(&other, &fp_b);
        assert_ne!(
            mission_seal(&points, layer_b, &legs, ZoneState::Review, None),
            seal
        );

        let mut dem = legs;
        dem[0].missing = true;
        assert_ne!(
            mission_seal(&points, layer, &dem, ZoneState::Review, None).legs[0],
            seal.legs[0]
        );
        assert_eq!(
            mission_seal(&points, layer, &dem, ZoneState::Review, None).legs[1],
            seal.legs[1]
        );

        let mut datum = legs;
        datum[1].craft = CraftDatum::Amsl;
        assert_eq!(
            mission_seal(&points, layer, &datum, ZoneState::Review, None).legs[0],
            seal.legs[0]
        );
        assert_ne!(
            mission_seal(&points, layer, &datum, ZoneState::Review, None).legs[1],
            seal.legs[1]
        );

        assert_ne!(
            mission_seal(&points, layer, &legs, ZoneState::Published, None),
            seal
        );
        assert_ne!(
            mission_seal(&points, layer, &legs, ZoneState::Review, Some([40.0, -3.0])),
            seal
        );
        assert_eq!(
            mission_seal(&points, layer, &legs, ZoneState::Review, None),
            seal
        );
    }

    #[test]
    fn layer_fingerprint_ignores_contact_and_changes_with_geometry() {
        let mut zone = zone_box(&[(0.0, 0.0), (0.1, 0.0), (0.1, 0.1)], Layer::Urbano);
        zone.contact = "secret@example.test".into();
        zone.message = "llamar al 600000000".into();
        let a = loaded(vec![zone.clone()], 0).layer_fingerprint();
        zone.contact = "otro".into();
        zone.message = "distinto".into();
        let b = loaded(vec![zone.clone()], 0).layer_fingerprint();
        assert_eq!(a, b);
        zone.geometry[0].outer[1][0] += 0.01;
        let c = loaded(vec![zone], 0).layer_fingerprint();
        assert_ne!(a, c);
    }

    fn zone_box(points: &[(f64, f64)], layer: Layer) -> Zone {
        let outer = ring(points);
        let geometry = vec![Polygon {
            outer: outer.clone(),
            holes: Vec::new(),
        }];
        let bbox = bbox_of(&geometry);
        Zone {
            id: "Z".into(),
            name: "Zona".into(),
            layer,
            kind: ZoneKind::Authorization,
            reason: "AIR_TRAFFIC".into(),
            lower: 0.,
            lower_ref: VerticalDatum::Agl,
            upper: Some(120.),
            upper_ref: VerticalDatum::Agl,
            message: String::new(),
            contact: String::new(),
            limited: false,
            schedule_unreadable: false,
            windows: Vec::new(),
            geometry,
            rings: vec![outer],
            bbox,
        }
    }

    #[test]
    fn overlay_paints_visible_zones_and_respects_layer_filter() {
        let zone = zone_box(
            &[(-4., 40.), (-2., 40.), (-2., 42.), (-4., 42.), (-4., 40.)],
            Layer::Aero,
        );
        let data = Dataset::make(vec![zone], String::new(), String::new(), 0);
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
        let zone = zone_box(
            &[(0., 0.), (1., 0.), (1., 1.), (0., 1.), (0., 0.)],
            Layer::Urbano,
        );
        let data = Dataset::make(
            vec![zone],
            "2026-01-01".into(),
            "2026-12-15T00:00:00Z".into(),
            0,
        );
        save(dir.path(), &data).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.zones.len(), 1);
        assert_eq!(loaded.count(Layer::Urbano), 1);
        assert_eq!(loaded.show([true, false, false]).count(), 0);
        assert_eq!(loaded.show([true, true, false]).count(), 1);
        assert_eq!(loaded.zones_at(0.5, 0.5).len(), 1);
        assert!(loaded.zones_at(2., 2.).is_empty());
        assert!(!loaded.geometry_incomplete());
    }
}
