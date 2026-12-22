//! Tráfico ADS-B **opt-in** (plan 1.6, fase 3). El motor de la foto no abre
//! sockets ni construye comandos. La única red es [`pull`]: timeout 1 s, tope
//! 2 MB, sin redirecciones y sin escribir la clave en la URL ni en el registro.
//!
//! Informativo: no es permiso de vuelo ni sustituye al piloto. Sin receptor la
//! respuesta es «ausente». Sin QNH la altura barométrica no se compara con AMSL;
//! sin ondulación del geoide la altura elipsoide no se compara con MSL. Si no
//! hay comparación, la marca es «?» y el aviso usa solo la distancia horizontal
//! («altura desconocida»), salvo que el blanco esté claramente muy por encima o
//! por debajo: más de 1.000 m fuera de la altura propia o, si no se conoce, por
//! encima de 5.500 m (se supone el suelo entre −500 y 4.500 m).
//!
//! El pitido es global (como mucho uno cada 15 s) y de rango inferior a «sin
//! enlace»: con el enlace perdido no suena. Tierra, MLAT y TIS-B se muestran
//! y tampoco suenan. La demo no tiene URL.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use serde_json::Value;

use crate::telemetry::haversine_m;

/// Pies internacionales → metros.
pub const FT_TO_M: f64 = 0.3048;
/// Nudos → m/s (factor pedido; no el 1852/3600 más largo).
pub const KT_TO_MS: f64 = 0.514444;
/// ft/min → m/s (`0.3048 / 60`).
pub const FPM_TO_MS: f64 = 0.00508;

/// Posición fresca: `seen_pos` ≤ 8 s.
pub const FRESH_S: f64 = 8.0;
/// Posición envejecida: `seen_pos` ≤ 20 s.
pub const AGED_S: f64 = 20.0;
/// Por encima de 60 s la posición no entra en la foto.
pub const DROP_S: f64 = 60.0;

/// Banda informativa.
pub const INFO_M: f64 = 15_000.0;
/// Atención por distancia horizontal.
pub const ATTENTION_ENTER_M: f64 = 1_500.0;
/// La atención no se suelta hasta pasar este radio (histéresis).
pub const ATTENTION_HOLD_M: f64 = 1_800.0;
/// Separación vertical de la banda de atención.
pub const ATTENTION_VERT_M: f64 = 300.0;
/// Cerca.
pub const NEAR_ENTER_M: f64 = 500.0;
/// Cerca no se suelta hasta pasar este radio (histéresis).
pub const NEAR_HOLD_M: f64 = 650.0;
/// Separación vertical de la banda cercana.
pub const NEAR_VERT_M: f64 = 120.0;
/// Aproximación que también abre la banda de atención.
pub const APPROACH_M: f64 = 800.0;
pub const APPROACH_WINDOW_S: f64 = 45.0;

/// Un pitido de tráfico como mucho cada 15 s, para todos los blancos.
pub const BEEP_GAP_S: f64 = 15.0;
/// Descarte por salto de posición (no por `gs`).
pub const MAX_SPEED_MPS: f64 = 2_000.0;

/// Periodo de consulta previsto para quien haga red más adelante.
pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Timeout previsto. Este módulo no espera ni conecta.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(1);
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_AIRCRAFT: usize = 2_000;
/// Este núcleo no sigue redirecciones.
pub const FOLLOWS_REDIRECTS: bool = false;

/// Host de nube permitido solo con opt-in. No hay clave en el binario.
pub const CLOUD_SUFFIX: &str = "adsb.lol";
pub const FORBIDDEN_SUFFIXES: [&str; 3] = ["opensky-network.org", "adsb.fi", "airplanes.live"];

const SECRET_QUERY: [&str; 12] = [
    "api_key",
    "apikey",
    "api-key",
    "x-api-key",
    "x_api_key",
    "access_token",
    "password",
    "secret",
    "token",
    "pass",
    "auth",
    "key",
];

/// Tope de la velocidad usada solo para estimar el cierre. No descarta blancos.
const CLOSURE_GS_CAP_MS: f64 = 400.0;
const QNH_MIN_HPA: f64 = 800.0;
const QNH_MAX_HPA: f64 = 1100.0;
const ISA_QNH_HPA: f64 = 1013.25;
const FT_PER_HPA: f64 = 27.0;
/// With no comparable height, a target this far above or below every height the
/// drone could have (QNH and geoid errors included) is not alerted.
const CLEAR_M: f64 = 1_000.0;
const GROUND_MIN_M: f64 = -500.0;
const GROUND_MAX_M: f64 = 4_500.0;
const GEOID_MARGIN_M: f64 = 120.0;

/// Rango del aviso. El tráfico queda siempre por debajo de la pérdida de enlace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertRank {
    Traffic = 1,
    LinkLost = 2,
}

impl AlertRank {
    pub fn code(self) -> &'static str {
        match self {
            Self::Traffic => "traffic",
            Self::LinkLost => "link_lost",
        }
    }

    pub fn below_link_loss(self) -> bool {
        self < Self::LinkLost
    }
}

/// Foto que pide quien llama. Apagado es el defecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    Off,
    Live,
    /// Cursor de reproducción: no pita y no mueve el seguimiento.
    Historical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Up,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverStatus {
    Off,
    Absent,
    Rejected,
    Live,
}

impl ReceiverStatus {
    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Absent => "absent",
            Self::Rejected => "rejected",
            Self::Live => "live",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixAge {
    Fresh,
    Aged,
    Old,
}

impl FixAge {
    pub fn code(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Aged => "aged",
            Self::Old => "old",
        }
    }

    fn from_seen_pos(seen_pos_s: f64) -> Option<Self> {
        if !seen_pos_s.is_finite() || !(0.0..=DROP_S).contains(&seen_pos_s) {
            return None;
        }
        if seen_pos_s <= FRESH_S {
            Some(Self::Fresh)
        } else if seen_pos_s <= AGED_S {
            Some(Self::Aged)
        } else {
            Some(Self::Old)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Info,
    Attention,
    Near,
}

impl Band {
    pub fn code(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Attention => "attention",
            Self::Near => "near",
        }
    }
}

/// Datum de la altura. `Unknown` no se compara con nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AltitudeDatum {
    Baro,
    Geom,
    Msl,
    Unknown,
}

impl AltitudeDatum {
    pub fn label(self) -> &'static str {
        match self {
            Self::Baro => "baro",
            Self::Geom => "geom",
            Self::Msl => "msl",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    Empty,
    Scheme,
    Credentials,
    Host,
    Port,
    Malformed,
    Forbidden,
    CloudDisabled,
    EmbeddedKey,
}

impl SourceError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Scheme => "scheme",
            Self::Credentials => "credentials",
            Self::Host => "host",
            Self::Port => "port",
            Self::Malformed => "malformed",
            Self::Forbidden => "forbidden",
            Self::CloudDisabled => "cloud_disabled",
            Self::EmbeddedKey => "embedded_key",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEndpoint {
    pub host: String,
    pub port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Local(LocalEndpoint),
    Cloud { host: String, port: Option<u16> },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    pub accepted: u64,
    pub invalid: u64,
    pub no_position: u64,
    pub stale: u64,
    pub jumps: u64,
    pub truncated: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Ownship {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: f64,
    pub datum: AltitudeDatum,
    pub speed_ms: Option<f64>,
    pub track_deg: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    pub picture: Picture,
    pub body: Option<&'a str>,
    pub now_s: f64,
    pub own: Ownship,
    pub qnh_hpa: Option<f64>,
    pub geoid_m: Option<f64>,
    pub link: LinkState,
}

#[derive(Debug, Clone)]
pub struct Contact {
    pub hex: String,
    pub flight: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub datum: AltitudeDatum,
    /// «?» cuando la altura no se puede comparar con la propia.
    pub datum_mark: &'static str,
    pub alt_m: Option<f64>,
    pub vertical_m: Option<f64>,
    pub on_ground: bool,
    pub mlat: bool,
    pub tisb: bool,
    pub gs_ms: Option<f64>,
    pub track_deg: Option<f64>,
    pub baro_rate_ms: Option<f64>,
    pub seen_s: Option<f64>,
    pub seen_pos_s: f64,
    pub age: FixAge,
    pub rssi: Option<f64>,
    pub kind: Option<String>,
    pub category: Option<String>,
    pub distance_m: Option<f64>,
    pub band: Option<Band>,
    pub audible: bool,
    pub fixes: u64,
    pub jumps: u64,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub status: ReceiverStatus,
    pub contacts: Vec<Contact>,
    pub beep: bool,
    pub historical: bool,
    pub demo: bool,
    pub rank: AlertRank,
    pub link_lost: bool,
    pub counters: Counters,
    pub feed_now_s: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
struct Track {
    lat: f64,
    lon: f64,
    pos_time_s: f64,
    fixes: u64,
    jumps: u64,
    band: Option<Band>,
}

#[derive(Debug, Clone)]
struct Raw {
    hex: String,
    tisb: bool,
    mlat: bool,
    on_ground: bool,
    flight: Option<String>,
    lat: f64,
    lon: f64,
    baro_m: Option<f64>,
    geom_m: Option<f64>,
    gs_ms: Option<f64>,
    track_deg: Option<f64>,
    baro_rate_ms: Option<f64>,
    seen_s: Option<f64>,
    seen_pos_s: f64,
    rssi: Option<f64>,
    kind: Option<String>,
    category: Option<String>,
}

enum Item {
    Invalid,
    NoPosition,
    Stale,
    Aircraft(Box<Raw>),
}

struct Parsed {
    feed_now_s: Option<f64>,
    items: Vec<Item>,
    truncated: u64,
}

enum FeedError {
    TooLarge,
    Json,
    Shape,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeightFrame {
    Pressure,
    Ellipsoid,
    Msl,
}

struct Reduced {
    frame: HeightFrame,
    alt_m: f64,
}

/// `true` si el estado HTTP es una redirección. No hay que seguirla.
pub fn response_redirected(status: u16) -> bool {
    (300..400).contains(&status)
}

pub fn feet_to_m(ft: f64) -> f64 {
    ft * FT_TO_M
}

pub fn knots_to_ms(kt: f64) -> f64 {
    kt * KT_TO_MS
}

pub fn fpm_to_ms(fpm: f64) -> f64 {
    fpm * FPM_TO_MS
}

/// La clave la aporta el piloto en memoria. No se guarda ni se escribe en la URL.
pub fn cloud_key_usable(key: &str) -> bool {
    let key = key.trim();
    !key.is_empty()
        && key.len() <= 128
        && key
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '"' && c != '\'')
}

/// Valida una fuente sin DNS y sin conectar.
/// Local: solo `http` a loopback o LAN, sin usuario ni clave en la query.
/// Nube: `adsb.lol` únicamente con opt-in, y nunca con la clave dentro de la URL.
pub fn validate_source(url: &str, cloud_opt_in: bool) -> Result<Source, SourceError> {
    match validate_inner(url, cloud_opt_in) {
        Ok(source) => Ok(source),
        Err(err) => {
            crate::logbuf::warn("traffic", &format!("source_rejected reason={}", err.code()));
            Err(err)
        }
    }
}

fn validate_inner(url: &str, cloud_opt_in: bool) -> Result<Source, SourceError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(SourceError::Empty);
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(SourceError::Malformed);
    }
    let lower = url.to_ascii_lowercase();
    if lower.contains("%40") || lower.contains("%00") {
        return Err(SourceError::Malformed);
    }
    if url.contains('@') {
        return Err(SourceError::Credentials);
    }
    let (scheme, rest) = url.split_once("://").ok_or(SourceError::Scheme)?;
    let https = if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        false
    } else {
        return Err(SourceError::Scheme);
    };
    let (authority, tail) = split_authority(rest)?;
    let (host, port) = split_host_port(authority)?;
    let host = normalize_host(&host);
    if host.is_empty() || host.len() > 253 || host.contains('%') {
        return Err(SourceError::Malformed);
    }
    if query_has_secret(tail) {
        return Err(SourceError::EmbeddedKey);
    }
    if is_forbidden(&host) {
        return Err(SourceError::Forbidden);
    }
    if host_matches(&host, CLOUD_SUFFIX) {
        if !cloud_opt_in {
            return Err(SourceError::CloudDisabled);
        }
        if !https {
            return Err(SourceError::Scheme);
        }
        if port.is_some_and(|p| p != 443) {
            return Err(SourceError::Port);
        }
        return Ok(Source::Cloud { host, port });
    }
    if https || !is_local_host(&host) {
        return Err(if https {
            SourceError::Scheme
        } else {
            SourceError::Host
        });
    }
    Ok(Source::Local(LocalEndpoint { host, port }))
}

fn split_authority(rest: &str) -> Result<(&str, &str), SourceError> {
    if rest.is_empty() {
        return Err(SourceError::Malformed);
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() {
        return Err(SourceError::Malformed);
    }
    Ok((authority, &rest[end..]))
}

fn split_host_port(authority: &str) -> Result<(String, Option<u16>), SourceError> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (addr, after) = rest.split_once(']').ok_or(SourceError::Malformed)?;
        if addr.is_empty() || addr.contains('%') {
            return Err(SourceError::Malformed);
        }
        return Ok((addr.to_string(), port_suffix(after)?));
    }
    if authority.contains(':') {
        let (host, port) = authority.rsplit_once(':').ok_or(SourceError::Malformed)?;
        if host.is_empty() || host.contains(':') {
            return Err(SourceError::Malformed);
        }
        return Ok((host.to_string(), Some(parse_port(port)?)));
    }
    Ok((authority.to_string(), None))
}

fn port_suffix(after: &str) -> Result<Option<u16>, SourceError> {
    if after.is_empty() {
        return Ok(None);
    }
    let rest = after.strip_prefix(':').ok_or(SourceError::Malformed)?;
    Ok(Some(parse_port(rest)?))
}

fn parse_port(text: &str) -> Result<u16, SourceError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(SourceError::Port);
    }
    let port: u16 = text.parse().map_err(|_| SourceError::Port)?;
    if port == 0 {
        return Err(SourceError::Port);
    }
    Ok(port)
}

fn normalize_host(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn is_forbidden(host: &str) -> bool {
    FORBIDDEN_SUFFIXES
        .iter()
        .any(|domain| host_matches(host, domain))
}

fn query_has_secret(tail: &str) -> bool {
    let Some((_, query)) = tail.split_once('?') else {
        return false;
    };
    let query = query.split('#').next().unwrap_or(query);
    query.split('&').any(|pair| {
        let name = pair.split_once('=').map(|(name, _)| name).unwrap_or(pair);
        SECRET_QUERY
            .iter()
            .any(|secret| name.eq_ignore_ascii_case(secret))
    })
}

fn is_local_host(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ipv4_local(ip),
        Ok(IpAddr::V6(ip)) => ipv6_local(ip),
        Err(_) => false,
    }
}

fn ipv4_local(ip: Ipv4Addr) -> bool {
    if ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() {
        return false;
    }
    let [a, b, _, _] = ip.octets();
    match a {
        10 | 127 => true,
        172 => (16..=31).contains(&b),
        192 => b == 168,
        _ => false,
    }
}

fn ipv6_local(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() {
        return false;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return ipv4_local(v4);
    }
    ip.is_loopback() || is_link_local(ip) || is_ula(ip)
}

fn is_link_local(ip: Ipv6Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 0xfe && second & 0xc0 == 0x80
}

fn is_ula(ip: Ipv6Addr) -> bool {
    ip.octets()[0] & 0xfe == 0xfc
}

fn own_position_ok(own: &Ownship) -> bool {
    own.lat.is_finite()
        && own.lon.is_finite()
        && (-90.0..=90.0).contains(&own.lat)
        && (-180.0..=180.0).contains(&own.lon)
}

fn north_east(speed: f64, track_deg: f64) -> (f64, f64) {
    let radians = track_deg.to_radians();
    (speed * radians.cos(), speed * radians.sin())
}

fn range_rate_ms(
    own: &Ownship,
    lat: f64,
    lon: f64,
    gs_ms: Option<f64>,
    track_deg: Option<f64>,
) -> Option<f64> {
    if haversine_m(own.lat, own.lon, lat, lon) < 1.0 {
        return None;
    }
    let ac_speed =
        gs_ms.filter(|speed| speed.is_finite() && (0.0..=CLOSURE_GS_CAP_MS).contains(speed))?;
    let ac_track = track_deg.filter(|track| track.is_finite())?;
    let own_speed = own.speed_ms.unwrap_or(0.0);
    if !own_speed.is_finite() || own_speed < 0.0 {
        return None;
    }
    let own_track = if own_speed < 0.5 {
        0.0
    } else {
        own.track_deg.filter(|track| track.is_finite())?
    };
    let (own_n, own_e) = north_east(own_speed, own_track);
    let (ac_n, ac_e) = north_east(ac_speed, ac_track);
    let bearing = crate::position::bearing([own.lat, own.lon], [lat, lon]);
    let (los_n, los_e) = north_east(1.0, bearing);
    Some((ac_n - own_n) * los_n + (ac_e - own_e) * los_e)
}

fn closing_fast(rate_ms: Option<f64>) -> bool {
    rate_ms.is_some_and(|rate| rate <= -(APPROACH_M / APPROACH_WINDOW_S))
}

fn qnh_ok(qnh_hpa: Option<f64>) -> Option<f64> {
    qnh_hpa.filter(|qnh| qnh.is_finite() && (QNH_MIN_HPA..=QNH_MAX_HPA).contains(qnh))
}

fn geoid_ok(geoid_m: Option<f64>) -> Option<f64> {
    geoid_m.filter(|geoid| geoid.is_finite() && (-200.0..=200.0).contains(geoid))
}

fn baro_to_amsl(baro_m: f64, qnh_hpa: f64) -> f64 {
    baro_m + (qnh_hpa - ISA_QNH_HPA) * FT_PER_HPA * FT_TO_M
}

fn reduce(
    datum: AltitudeDatum,
    alt_m: f64,
    qnh_hpa: Option<f64>,
    geoid_m: Option<f64>,
) -> Option<Reduced> {
    if !alt_m.is_finite() {
        return None;
    }
    match datum {
        AltitudeDatum::Baro => {
            if let Some(qnh) = qnh_ok(qnh_hpa) {
                Some(Reduced {
                    frame: HeightFrame::Msl,
                    alt_m: baro_to_amsl(alt_m, qnh),
                })
            } else {
                Some(Reduced {
                    frame: HeightFrame::Pressure,
                    alt_m,
                })
            }
        }
        AltitudeDatum::Geom => {
            if let Some(geoid) = geoid_ok(geoid_m) {
                Some(Reduced {
                    frame: HeightFrame::Msl,
                    alt_m: alt_m - geoid,
                })
            } else {
                Some(Reduced {
                    frame: HeightFrame::Ellipsoid,
                    alt_m,
                })
            }
        }
        AltitudeDatum::Msl => Some(Reduced {
            frame: HeightFrame::Msl,
            alt_m,
        }),
        AltitudeDatum::Unknown => None,
    }
}

fn vertical_delta(
    datum: AltitudeDatum,
    alt_m: f64,
    own: &Ownship,
    qnh_hpa: Option<f64>,
    geoid_m: Option<f64>,
) -> Option<f64> {
    let own_h = reduce(own.datum, own.alt_m, qnh_hpa, geoid_m)?;
    let ac_h = reduce(datum, alt_m, qnh_hpa, geoid_m)?;
    (own_h.frame == ac_h.frame).then_some(ac_h.alt_m - own_h.alt_m)
}

fn best_height(
    raw: &Raw,
    own: &Ownship,
    qnh_hpa: Option<f64>,
    geoid_m: Option<f64>,
) -> Option<(AltitudeDatum, f64, f64)> {
    if raw.on_ground {
        return None;
    }
    for (datum, alt) in [
        (AltitudeDatum::Baro, raw.baro_m),
        (AltitudeDatum::Geom, raw.geom_m),
    ] {
        if let Some(alt_m) = alt {
            if let Some(delta) = vertical_delta(datum, alt_m, own, qnh_hpa, geoid_m) {
                return Some((datum, alt_m, delta));
            }
        }
    }
    None
}

fn source_datum(raw: &Raw) -> AltitudeDatum {
    if raw.baro_m.is_some() || raw.on_ground {
        AltitudeDatum::Baro
    } else if raw.geom_m.is_some() {
        AltitudeDatum::Geom
    } else {
        AltitudeDatum::Unknown
    }
}

/// Own height bounds above sea level. A small drone flies close to the ground,
/// so there is always a bound even when its height is not reported.
fn own_bounds_m(own: &Ownship) -> (f64, f64) {
    let alt = own.alt_m;
    match own.datum {
        AltitudeDatum::Msl | AltitudeDatum::Baro if alt.is_finite() => (alt, alt),
        AltitudeDatum::Geom if alt.is_finite() => (alt - GEOID_MARGIN_M, alt + GEOID_MARGIN_M),
        _ => (GROUND_MIN_M, GROUND_MAX_M),
    }
}

/// True when the target is surely far above or below the drone even though the
/// two heights cannot be compared exactly. Without a target height: false.
fn clearly_apart(raw: &Raw, own: &Ownship) -> bool {
    let Some(alt) = raw.baro_m.or(raw.geom_m) else {
        return false;
    };
    let (lo, hi) = own_bounds_m(own);
    alt - hi > CLEAR_M || lo - alt > CLEAR_M
}

/// `horizontal_only`: the height is unknown, so only the horizontal distance counts.
fn band_for(
    dist_m: f64,
    vertical_m: Option<f64>,
    horizontal_only: bool,
    closing: bool,
    prev: Option<Band>,
) -> Option<Band> {
    let near_v = horizontal_only || vertical_m.is_some_and(|delta| delta.abs() <= NEAR_VERT_M);
    let attention_v =
        horizontal_only || vertical_m.is_some_and(|delta| delta.abs() <= ATTENTION_VERT_M);
    let hold_near = prev == Some(Band::Near) && dist_m <= NEAR_HOLD_M && near_v;
    if (dist_m <= NEAR_ENTER_M && near_v) || hold_near {
        return Some(Band::Near);
    }
    let enter_attention = attention_v
        && (dist_m <= ATTENTION_ENTER_M || (closing && !horizontal_only && dist_m <= INFO_M));
    let hold_attention = matches!(prev, Some(Band::Attention | Band::Near))
        && dist_m <= ATTENTION_HOLD_M
        && attention_v;
    if enter_attention || hold_attention {
        return Some(Band::Attention);
    }
    (dist_m <= INFO_M).then_some(Band::Info)
}

fn jumped(prev: &Track, lat: f64, lon: f64, pos_time_s: f64) -> bool {
    let dt = pos_time_s - prev.pos_time_s;
    let dist = haversine_m(prev.lat, prev.lon, lat, lon);
    if dt <= 0.0 {
        return dist > 1.0;
    }
    dist / dt > MAX_SPEED_MPS
}

fn finite_num(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn capped_text(value: Option<&Value>, max_chars: usize) -> Option<String> {
    let text = value?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(max_chars).collect())
}

fn parse_alt_baro(value: Option<&Value>) -> (Option<f64>, bool) {
    match value {
        Some(Value::String(text)) if text.eq_ignore_ascii_case("ground") => (None, true),
        Some(Value::Number(number)) => (
            number.as_f64().filter(|ft| ft.is_finite()).map(feet_to_m),
            false,
        ),
        _ => (None, false),
    }
}

fn parse_hex(value: Option<&Value>) -> Option<(String, bool)> {
    let raw = value?.as_str()?.trim();
    let (tisb, hex) = match raw.strip_prefix('~') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some((hex.to_ascii_lowercase(), tisb))
    } else {
        None
    }
}

fn flag_from_array(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Bool(flag)) => *flag,
        _ => false,
    }
}

fn kind_has(kind: &Option<String>, needle: &str) -> bool {
    kind.as_ref()
        .is_some_and(|text| text.to_ascii_lowercase().contains(needle))
}

fn normalize_track(track: Option<f64>) -> Option<f64> {
    track
        .filter(|deg| deg.is_finite())
        .map(|deg| deg.rem_euclid(360.0))
}

fn parse_object(value: &Value) -> Parsed {
    let feed_now_s = value.get("now").and_then(unix_seconds);
    let list = value
        .get("aircraft")
        .and_then(Value::as_array)
        .or_else(|| value.get("ac").and_then(Value::as_array));
    match list {
        Some(list) => parsed_list(feed_now_s, list),
        None => Parsed {
            feed_now_s,
            items: Vec::new(),
            truncated: 0,
        },
    }
}

fn parsed_list(feed_now_s: Option<f64>, list: &[Value]) -> Parsed {
    let truncated = list.len().saturating_sub(MAX_AIRCRAFT) as u64;
    Parsed {
        feed_now_s,
        items: list.iter().take(MAX_AIRCRAFT).map(classify_value).collect(),
        truncated,
    }
}

fn unix_seconds(value: &Value) -> Option<f64> {
    let mut stamp = value.as_f64().filter(|n| n.is_finite() && *n >= 0.0)?;
    if stamp > 1.0e11 {
        stamp /= 1000.0;
    }
    Some(stamp)
}

fn classify_value(value: &Value) -> Item {
    let Some((hex, tilde)) = parse_hex(value.get("hex")) else {
        return Item::Invalid;
    };
    let Some((lat, lon)) = lat_lon(value) else {
        return if value.get("lat").is_none() || value.get("lon").is_none() {
            Item::NoPosition
        } else {
            Item::Invalid
        };
    };
    let Some(seen_pos_s) = finite_num(value.get("seen_pos")) else {
        return Item::Stale;
    };
    if FixAge::from_seen_pos(seen_pos_s).is_none() {
        return Item::Stale;
    }
    let (baro_m, on_ground) = parse_alt_baro(value.get("alt_baro"));
    let kind = capped_text(value.get("type"), 24);
    let tisb = tilde || kind_has(&kind, "tisb") || flag_from_array(value.get("tisb"));
    let mlat = kind_has(&kind, "mlat") || flag_from_array(value.get("mlat"));
    Item::Aircraft(Box::new(Raw {
        hex,
        tisb,
        mlat,
        on_ground,
        flight: capped_text(value.get("flight"), 8),
        lat,
        lon,
        baro_m,
        geom_m: finite_num(value.get("alt_geom")).map(feet_to_m),
        gs_ms: finite_num(value.get("gs"))
            .filter(|knots| *knots >= 0.0)
            .map(knots_to_ms),
        track_deg: normalize_track(finite_num(value.get("track"))),
        baro_rate_ms: finite_num(value.get("baro_rate")).map(fpm_to_ms),
        seen_s: finite_num(value.get("seen")).filter(|seen| *seen >= 0.0),
        seen_pos_s,
        rssi: finite_num(value.get("rssi")),
        kind,
        category: capped_text(value.get("category"), 8),
    }))
}

fn lat_lon(value: &Value) -> Option<(f64, f64)> {
    let lat = finite_num(value.get("lat"))?;
    let lon = finite_num(value.get("lon"))?;
    if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
        Some((lat, lon))
    } else {
        None
    }
}

fn parse_feed(body: &str) -> Result<Parsed, FeedError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(FeedError::TooLarge);
    }
    let value: Value = serde_json::from_str(body).map_err(|_| FeedError::Json)?;
    if let Some(list) = value.as_array() {
        return Ok(parsed_list(None, list));
    }
    if value.as_object().is_some() && (value.get("aircraft").is_some() || value.get("ac").is_some())
    {
        return Ok(parse_object(&value));
    }
    Err(FeedError::Shape)
}

fn blank_snapshot(status: ReceiverStatus, input: &Input<'_>, counters: Counters) -> Snapshot {
    Snapshot {
        status,
        contacts: Vec::new(),
        beep: false,
        historical: input.picture == Picture::Historical,
        demo: false,
        rank: AlertRank::Traffic,
        link_lost: input.link == LinkState::Lost,
        counters,
        feed_now_s: None,
    }
}

#[derive(Debug, Default)]
pub struct Engine {
    tracks: HashMap<String, Track>,
    counters: Counters,
    last_beep_s: Option<f64>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    pub fn ingest(&mut self, input: &Input<'_>) -> Snapshot {
        if input.picture == Picture::Historical {
            let mut snap = Engine::new().commit(input);
            snap.beep = false;
            snap.historical = true;
            return snap;
        }
        self.commit(input)
    }

    fn commit(&mut self, input: &Input<'_>) -> Snapshot {
        if input.picture == Picture::Off {
            return blank_snapshot(ReceiverStatus::Off, input, self.counters);
        }
        let body = match input.body {
            Some(body) => body,
            None => {
                crate::logbuf::info("traffic", "receiver_absent");
                return blank_snapshot(ReceiverStatus::Absent, input, self.counters);
            }
        };
        let parsed = match parse_feed(body) {
            Ok(parsed) => parsed,
            Err(_) => {
                crate::logbuf::warn("traffic", "feed_rejected");
                return blank_snapshot(ReceiverStatus::Rejected, input, self.counters);
            }
        };
        let feed_now_s = parsed.feed_now_s;
        self.counters.truncated += parsed.truncated;
        self.tracks
            .retain(|_, track| input.now_s - track.pos_time_s <= DROP_S);
        let jumps_before = self.counters.jumps;
        let mut contacts = Vec::new();
        for item in parsed.items {
            match item {
                Item::Invalid => self.counters.invalid += 1,
                Item::NoPosition => self.counters.no_position += 1,
                Item::Stale => self.counters.stale += 1,
                Item::Aircraft(raw) => contacts.push(self.integrate(input, *raw)),
            }
        }
        contacts.sort_by(|a, b| a.hex.cmp(&b.hex));
        let discarded = self.counters.jumps - jumps_before;
        let beep = self.take_beep(input, contacts.iter().any(|contact| contact.audible));
        if discarded > 0 {
            crate::logbuf::info("traffic", &format!("position_jump discarded={discarded}"));
        }
        Snapshot {
            status: ReceiverStatus::Live,
            contacts,
            beep,
            historical: false,
            demo: false,
            rank: AlertRank::Traffic,
            link_lost: input.link == LinkState::Lost,
            counters: self.counters,
            feed_now_s,
        }
    }

    fn integrate(&mut self, input: &Input<'_>, raw: Raw) -> Contact {
        let pos_time_s = input.now_s - raw.seen_pos_s;
        let prev = self.tracks.get(&raw.hex).copied();
        let reject = prev.is_some_and(|track| jumped(&track, raw.lat, raw.lon, pos_time_s));
        let mut track = prev.unwrap_or(Track {
            lat: raw.lat,
            lon: raw.lon,
            pos_time_s,
            fixes: 0,
            jumps: 0,
            band: None,
        });
        let (lat, lon, seen_pos_s) = if reject {
            track.jumps += 1;
            self.counters.jumps += 1;
            (
                track.lat,
                track.lon,
                (input.now_s - track.pos_time_s).max(0.0),
            )
        } else {
            track.lat = raw.lat;
            track.lon = raw.lon;
            track.pos_time_s = pos_time_s;
            track.fixes += 1;
            self.counters.accepted += 1;
            (raw.lat, raw.lon, raw.seen_pos_s)
        };
        let compared = best_height(&raw, &input.own, input.qnh_hpa, input.geoid_m);
        let vertical_m = compared.map(|(_, _, delta)| delta);
        let band_vertical = if raw.on_ground { None } else { vertical_m };
        let distance_m = own_position_ok(&input.own)
            .then(|| haversine_m(input.own.lat, input.own.lon, lat, lon));
        let closing = distance_m.is_some_and(|_| {
            closing_fast(range_rate_ms(
                &input.own,
                lat,
                lon,
                raw.gs_ms,
                raw.track_deg,
            ))
        });
        let horizontal_only =
            !raw.on_ground && compared.is_none() && !clearly_apart(&raw, &input.own);
        let band = distance_m
            .and_then(|dist| band_for(dist, band_vertical, horizontal_only, closing, track.band));
        track.band = band;
        let age = FixAge::from_seen_pos(seen_pos_s).unwrap_or(FixAge::Old);
        let datum = compared
            .map(|(datum, _, _)| datum)
            .unwrap_or_else(|| source_datum(&raw));
        let datum_mark = if compared.is_some() {
            datum.label()
        } else {
            "?"
        };
        let audible = matches!(band, Some(Band::Attention | Band::Near))
            && !raw.on_ground
            && !raw.mlat
            && !raw.tisb;
        let contact = Contact {
            hex: raw.hex.clone(),
            flight: raw.flight,
            lat,
            lon,
            datum,
            datum_mark,
            alt_m: compared.map(|(_, alt, _)| alt),
            vertical_m,
            on_ground: raw.on_ground,
            mlat: raw.mlat,
            tisb: raw.tisb,
            gs_ms: raw.gs_ms,
            track_deg: raw.track_deg,
            baro_rate_ms: raw.baro_rate_ms,
            seen_s: raw.seen_s,
            seen_pos_s,
            age,
            rssi: raw.rssi,
            kind: raw.kind,
            category: raw.category,
            distance_m,
            band,
            audible,
            fixes: track.fixes,
            jumps: track.jumps,
        };
        self.tracks.insert(raw.hex, track);
        contact
    }

    fn take_beep(&mut self, input: &Input<'_>, want: bool) -> bool {
        let due = input.now_s.is_finite()
            && match self.last_beep_s {
                None => true,
                Some(prev) => input.now_s - prev >= BEEP_GAP_S,
            };
        let beep = want && input.link == LinkState::Up && due;
        if beep {
            self.last_beep_s = Some(input.now_s);
        }
        beep
    }
}

/// Fallo de una consulta. El código no incluye URL, clave ni cuerpo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullError {
    Redirect,
    Timeout,
    Connect,
    Status(u16),
    Oversize,
    Body,
    Client,
    Key,
}

impl PullError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Redirect => "redirect",
            Self::Timeout => "timeout",
            Self::Connect => "connect",
            Self::Status(_) => "status",
            Self::Oversize => "oversize",
            Self::Body => "body",
            Self::Client => "client",
            Self::Key => "key",
        }
    }
}

fn classify_pull(err: reqwest::Error) -> PullError {
    if err.is_redirect() {
        PullError::Redirect
    } else if err.is_timeout() {
        PullError::Timeout
    } else if err.is_connect() {
        PullError::Connect
    } else if err.is_builder() {
        PullError::Client
    } else {
        PullError::Connect
    }
}

fn log_pull_error(err: PullError) {
    let line = match err {
        PullError::Status(code) => format!("fetch_failed reason=status code={code}"),
        other => format!("fetch_failed reason={}", other.code()),
    };
    crate::logbuf::warn("traffic", &line);
}

/// Una consulta GET. No sigue redirecciones. La clave, si existe, va solo en
/// `x-api-key` y solo hacia `adsb.lol`. El registro no lleva URL ni clave.
pub fn pull(url: &str, key: Option<&str>) -> Result<String, PullError> {
    let source = validate_source(url, true).map_err(|_| PullError::Client)?;
    let cloud = matches!(source, Source::Cloud { .. });
    let key = if cloud {
        match key.filter(|key| cloud_key_usable(key)) {
            Some(key) => Some(key),
            None => {
                log_pull_error(PullError::Key);
                return Err(PullError::Key);
            }
        }
    } else {
        None
    };
    let runtime = crate::runtime::io().map_err(|_| {
        log_pull_error(PullError::Client);
        PullError::Client
    })?;
    let owned = url.to_string();
    let owned_key = key.map(str::to_string);
    match runtime.block_on(pull_async(owned, owned_key)) {
        Ok(body) => Ok(body),
        Err(err) => {
            log_pull_error(err);
            Err(err)
        }
    }
}

async fn pull_async(url: String, key: Option<String>) -> Result<String, PullError> {
    let client = reqwest::Client::builder()
        .connect_timeout(FETCH_TIMEOUT)
        .timeout(FETCH_TIMEOUT)
        .read_timeout(FETCH_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent(concat!("Cometa/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| PullError::Client)?;
    let mut request = client.get(&url);
    if let Some(key) = key.as_deref() {
        request = request.header("x-api-key", key);
    }
    let mut response = request.send().await.map_err(classify_pull)?;
    let status = response.status().as_u16();
    if response_redirected(status) {
        return Err(PullError::Redirect);
    }
    if !(200..300).contains(&status) {
        return Err(PullError::Status(status));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BODY_BYTES as u64)
    {
        return Err(PullError::Oversize);
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| PullError::Body)? {
        if buf.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
            return Err(PullError::Oversize);
        }
        buf.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(buf).map_err(|_| PullError::Body)?;
    crate::logbuf::info("traffic", &format!("fetch_ok bytes={}", text.len()));
    Ok(text)
}

/// Foto sintética. No contiene una URL y no pita.
pub fn demo_snapshot(now_s: f64) -> Snapshot {
    let (lat, lon) = shift(40.4168, -3.7038, 200.0, 0.0);
    let body = format!(
        r#"{{"aircraft":[{{"hex":"de0001","flight":"DEMO","lat":{lat:.6},"lon":{lon:.6},"alt_baro":0,"gs":0,"track":0,"seen_pos":1,"type":"adsb_icao","mlat":[]}}]}}"#
    );
    let mut snap = Engine::new().ingest(&Input {
        picture: Picture::Live,
        body: Some(&body),
        now_s,
        own: Ownship {
            lat: 40.4168,
            lon: -3.7038,
            alt_m: 0.0,
            datum: AltitudeDatum::Baro,
            speed_ms: Some(0.0),
            track_deg: Some(0.0),
        },
        qnh_hpa: None,
        geoid_m: None,
        link: LinkState::Up,
    });
    snap.demo = true;
    snap.beep = false;
    snap
}

fn shift(lat: f64, lon: f64, north_m: f64, east_m: f64) -> (f64, f64) {
    let lat2 = lat + north_m / 111_320.0;
    let lon2 = lon + east_m / (111_320.0 * lat.to_radians().cos());
    (lat2, lon2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MADRID: (f64, f64) = (40.4168, -3.7038);
    const SORIA: (f64, f64) = (41.7636, -2.4649);

    fn approx(left: f64, right: f64) {
        assert!((left - right).abs() < 1e-6, "{left} != {right}");
    }

    fn own_at(lat: f64, lon: f64, datum: AltitudeDatum, alt_m: f64) -> Ownship {
        Ownship {
            lat,
            lon,
            alt_m,
            datum,
            speed_ms: Some(0.0),
            track_deg: Some(0.0),
        }
    }

    fn live<'a>(
        body: Option<&'a str>,
        now_s: f64,
        own: Ownship,
        picture: Picture,
        link: LinkState,
    ) -> Input<'a> {
        Input {
            picture,
            body,
            now_s,
            own,
            qnh_hpa: None,
            geoid_m: None,
            link,
        }
    }

    fn feed(aircraft: &str) -> String {
        format!(r#"{{"now":1700000000.5,"messages":1,"aircraft":[{aircraft}]}}"#)
    }

    fn ac(hex: &str, lat: f64, lon: f64, extra: &str) -> String {
        format!(r#"{{"hex":"{hex}","lat":{lat:.6},"lon":{lon:.6},{extra}}}"#)
    }

    fn dist(own: &Ownship, lat: f64, lon: f64) -> f64 {
        haversine_m(own.lat, own.lon, lat, lon)
    }

    #[test]
    fn feet_knots_and_fpm_use_the_stated_factors() {
        approx(feet_to_m(1000.0), 304.8);
        approx(knots_to_ms(100.0), 51.4444);
        approx(fpm_to_ms(-100.0), -0.508);
        assert!((FT_TO_M - 0.3048).abs() < f64::EPSILON);
        assert!((KT_TO_MS - 0.514444).abs() < f64::EPSILON);
        assert!((FPM_TO_MS - 0.00508).abs() < f64::EPSILON);
    }

    #[test]
    fn plan_limits_reject_redirects_and_do_not_embed_a_key() {
        assert_eq!(POLL_INTERVAL, Duration::from_secs(1));
        assert_eq!(FETCH_TIMEOUT, Duration::from_secs(1));
        assert_eq!(MAX_BODY_BYTES, 2 * 1024 * 1024);
        assert_eq!(MAX_AIRCRAFT, 2_000);
        assert!(response_redirected(301) && response_redirected(302));
        assert!(response_redirected(307) && response_redirected(308));
        assert!(!response_redirected(200) && !response_redirected(404));
        assert!(!cloud_key_usable(""));
        assert!(cloud_key_usable("pilot-supplied"));
        assert!(AlertRank::Traffic.below_link_loss());
        assert!(AlertRank::Traffic < AlertRank::LinkLost);
    }

    #[test]
    fn aircraft_json_parses_units_and_drops_invalid_targets() {
        let body = feed(&format!(
            "{},{},{}",
            ac(
                "ABC123",
                40.42,
                -3.70,
                r#""flight":"IBE100  ","alt_baro":1000,"alt_geom":1100,"gs":120,"track":270,"baro_rate":-64,"seen":0.4,"seen_pos":2,"rssi":-19.5,"type":"adsb_icao","category":"A3","mlat":[],"tisb":[]"#
            ),
            ac("zzzzzz", 40.0, -3.0, r#""seen_pos":1"#),
            r#"{"hex":"00aa01","seen_pos":1}"#
        ));
        let own = own_at(40.42, -3.70, AltitudeDatum::Baro, feet_to_m(1000.0));
        let snap =
            Engine::new().ingest(&live(Some(&body), 10.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.status, ReceiverStatus::Live);
        assert!((snap.feed_now_s.unwrap() - 1_700_000_000.5).abs() < 1e-6);
        assert_eq!(snap.contacts.len(), 1);
        assert_eq!(snap.counters.invalid, 1);
        assert_eq!(snap.counters.no_position, 1);
        let contact = &snap.contacts[0];
        assert_eq!(contact.hex, "abc123");
        assert_eq!(contact.flight.as_deref(), Some("IBE100"));
        approx(contact.alt_m.unwrap(), 304.8);
        approx(contact.gs_ms.unwrap(), 61.73328);
        approx(contact.baro_rate_ms.unwrap(), -0.32512);
        assert!((contact.track_deg.unwrap() - 270.0).abs() < 1e-9);
        assert!((contact.rssi.unwrap() + 19.5).abs() < 1e-9);
        assert_eq!(contact.kind.as_deref(), Some("adsb_icao"));
        assert_eq!(contact.category.as_deref(), Some("A3"));
        assert_eq!(contact.age, FixAge::Fresh);
        assert!((contact.seen_s.unwrap() - 0.4).abs() < 1e-9);
        assert!(!contact.mlat && !contact.tisb && !contact.on_ground);
        assert_eq!(contact.datum_mark, "baro");
    }

    #[test]
    fn readsb_v2_ac_envelope_marks_tisb_and_milliseconds() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 200.0, 0.0);
        let body = format!(
            r#"{{"now":1700000000500,"ac":[{}]}}"#,
            ac(
                "~4CA123",
                lat,
                lon,
                r#""flight":"TISB1","alt_baro":0,"gs":10,"track":180,"seen":1,"seen_pos":1,"type":"tisb_icao","category":"A1","mlat":[]"#
            )
        );
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let snap = Engine::new().ingest(&live(Some(&body), 5.0, own, Picture::Live, LinkState::Up));
        assert!((snap.feed_now_s.unwrap() - 1_700_000_000.5).abs() < 1e-3);
        assert_eq!(snap.contacts.len(), 1);
        let contact = &snap.contacts[0];
        assert_eq!(contact.hex, "4ca123");
        assert!(contact.tisb);
        assert!(!contact.audible);
        assert!(!snap.beep);
        assert_eq!(contact.band, Some(Band::Near));
    }

    #[test]
    fn madrid_heading_cross_is_attention_and_parallel_stays_info() {
        let own = Ownship {
            speed_ms: Some(15.0),
            track_deg: Some(90.0),
            ..own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0)
        };
        let (lat, lon) = shift(MADRID.0, MADRID.1, 3_000.0, 0.0);
        let gap = dist(&own, lat, lon);
        assert!(gap > ATTENTION_ENTER_M && gap < INFO_M, "{gap}");
        let crossing = feed(&ac(
            "aa0001",
            lat,
            lon,
            r#""alt_baro":0,"gs":80,"track":180,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let snap = Engine::new().ingest(&live(
            Some(&crossing),
            0.0,
            own,
            Picture::Live,
            LinkState::Up,
        ));
        assert_eq!(snap.contacts[0].band, Some(Band::Attention));
        assert!(snap.contacts[0].audible && snap.beep);

        let parallel = feed(&ac(
            "aa0001",
            lat,
            lon,
            r#""alt_baro":0,"gs":80,"track":90,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let snap = Engine::new().ingest(&live(
            Some(&parallel),
            0.0,
            own,
            Picture::Live,
            LinkState::Up,
        ));
        assert_eq!(snap.contacts[0].band, Some(Band::Info));
        assert!(!snap.contacts[0].audible && !snap.beep);
    }

    #[test]
    fn soria_ground_target_is_shown_without_a_beep() {
        let own = own_at(SORIA.0, SORIA.1, AltitudeDatum::Baro, 0.0);
        let (near_lat, near_lon) = shift(SORIA.0, SORIA.1, 0.0, 200.0);
        let (info_lat, info_lon) = shift(SORIA.0, SORIA.1, 8_000.0, 0.0);
        let (far_lat, far_lon) = shift(SORIA.0, SORIA.1, 20_000.0, 0.0);
        let body = feed(&format!(
            "{},{},{}",
            ac(
                "bb0001",
                near_lat,
                near_lon,
                r#""alt_baro":"ground","seen_pos":1,"type":"adsb_icao","mlat":[]"#
            ),
            ac(
                "bb0002",
                info_lat,
                info_lon,
                r#""alt_baro":0,"gs":0,"track":0,"seen_pos":2,"type":"adsb_icao","mlat":[]"#
            ),
            ac(
                "bb0003",
                far_lat,
                far_lon,
                r#""alt_baro":0,"gs":0,"track":0,"seen_pos":3,"type":"adsb_icao","mlat":[]"#
            )
        ));
        let snap = Engine::new().ingest(&live(Some(&body), 4.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts.len(), 3);
        let ground = snap.contacts.iter().find(|c| c.hex == "bb0001").unwrap();
        assert!(ground.on_ground);
        assert_eq!(ground.datum_mark, "?");
        assert_eq!(ground.band, Some(Band::Info));
        assert!(!ground.audible);
        let info = snap.contacts.iter().find(|c| c.hex == "bb0002").unwrap();
        assert_eq!(info.band, Some(Band::Info));
        assert_eq!(info.age, FixAge::Fresh);
        let far = snap.contacts.iter().find(|c| c.hex == "bb0003").unwrap();
        assert_eq!(far.band, None);
        assert!(!snap.beep);
    }

    #[test]
    fn incomparable_heights_alert_by_horizontal_distance_only() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        // 2133 ft = 650 m: the same height as the drone, but the frames differ.
        let body = feed(&ac(
            "cc0001",
            lat,
            lon,
            r#""alt_baro":2133,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Msl, 650.0);
        let snap = Engine::new().ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Up));
        let contact = &snap.contacts[0];
        assert_eq!(contact.datum, AltitudeDatum::Baro);
        assert_eq!(contact.datum_mark, "?");
        assert_eq!(contact.vertical_m, None);
        assert_eq!(contact.band, Some(Band::Near));
        assert!(contact.audible && snap.beep);
    }

    #[test]
    fn unknown_height_far_above_or_below_stays_silent() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let jet = feed(&ac(
            "cc0010",
            lat,
            lon,
            r#""alt_baro":32808,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let msl = own_at(MADRID.0, MADRID.1, AltitudeDatum::Msl, 650.0);
        let snap = Engine::new().ingest(&live(Some(&jet), 0.0, msl, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].band, Some(Band::Info));
        assert!(!snap.beep);
        // The drone height is not reported (CRSF, Neo): the ground still bounds it.
        let blind = own_at(MADRID.0, MADRID.1, AltitudeDatum::Unknown, 80.0);
        let snap =
            Engine::new().ingest(&live(Some(&jet), 0.0, blind, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].band, Some(Band::Info));
        assert!(!snap.beep);
        // A low aircraft near that drone warns.
        let low = feed(&ac(
            "cc0011",
            lat,
            lon,
            r#""alt_baro":3000,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let snap =
            Engine::new().ingest(&live(Some(&low), 0.0, blind, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].band, Some(Band::Near));
        assert!(snap.beep);
        // No altitude from the aircraft at all: warn.
        let none = feed(&ac(
            "cc0012",
            lat,
            lon,
            r#""seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let snap = Engine::new().ingest(&live(Some(&none), 0.0, msl, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].band, Some(Band::Near));
    }

    #[test]
    fn qnh_makes_baro_comparable_with_msl() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let body = feed(&ac(
            "cc0002",
            lat,
            lon,
            r#""alt_baro":2133,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let mut input = live(
            Some(&body),
            0.0,
            own_at(MADRID.0, MADRID.1, AltitudeDatum::Msl, 650.0),
            Picture::Live,
            LinkState::Up,
        );
        input.qnh_hpa = Some(1013.25);
        let snap = Engine::new().ingest(&input);
        let contact = &snap.contacts[0];
        assert_eq!(contact.datum_mark, "baro");
        assert!(
            contact.vertical_m.unwrap().abs() < 1.0,
            "{:?}",
            contact.vertical_m
        );
        assert_eq!(contact.band, Some(Band::Near));
        assert!(snap.beep);
    }

    #[test]
    fn geoid_makes_ellipsoid_comparable_with_msl() {
        let feet = 700.0 / FT_TO_M;
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let body = feed(&ac(
            "cc0003",
            lat,
            lon,
            &format!(r#""alt_geom":{feet},"seen_pos":1,"type":"adsb_icao","mlat":[]"#),
        ));
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Msl, 650.0);
        let hidden =
            Engine::new().ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(hidden.contacts[0].datum_mark, "?");
        assert_eq!(hidden.contacts[0].band, Some(Band::Near));
        assert!(hidden.beep);
        let mut input = live(Some(&body), 0.0, own, Picture::Live, LinkState::Up);
        input.geoid_m = Some(50.0);
        let shown = Engine::new().ingest(&input);
        assert_eq!(shown.contacts[0].datum_mark, "geom");
        assert!(shown.contacts[0].vertical_m.unwrap().abs() < 1e-6);
        assert_eq!(shown.contacts[0].band, Some(Band::Near));
    }

    #[test]
    fn same_datum_compares_without_qnh_or_geoid() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let baro = feed(&ac(
            "cc0004",
            lat,
            lon,
            r#""alt_baro":0,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
        ));
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let snap = Engine::new().ingest(&live(Some(&baro), 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].datum_mark, "baro");
        assert_eq!(snap.contacts[0].band, Some(Band::Near));

        let feet = 700.0 / FT_TO_M;
        let geom = feed(&ac(
            "cc0005",
            lat,
            lon,
            &format!(r#""alt_geom":{feet},"seen_pos":1,"type":"adsb_icao","mlat":[]"#),
        ));
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Geom, 700.0);
        let snap = Engine::new().ingest(&live(Some(&geom), 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts[0].datum_mark, "geom");
        assert!(snap.contacts[0].vertical_m.unwrap().abs() < 1e-6);
        assert_eq!(snap.contacts[0].band, Some(Band::Near));
    }

    #[test]
    fn seen_pos_9s_is_aged_and_21s_is_old() {
        let (lat, lon) = shift(MADRID.0, MADRID.1, 1_000.0, 0.0);
        let body = feed(&format!(
            "{},{},{}",
            ac(
                "dd0001",
                lat,
                lon,
                r#""alt_baro":0,"seen":1,"seen_pos":9,"type":"adsb_icao""#
            ),
            ac(
                "dd0002",
                lat,
                lon,
                r#""alt_baro":0,"seen":1,"seen_pos":21,"type":"adsb_icao""#
            ),
            ac(
                "dd0003",
                lat,
                lon,
                r#""alt_baro":0,"seen":1,"seen_pos":61,"type":"adsb_icao""#
            )
        ));
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let snap =
            Engine::new().ingest(&live(Some(&body), 30.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.contacts.len(), 2);
        assert_eq!(snap.counters.stale, 1);
        let aged = snap.contacts.iter().find(|c| c.hex == "dd0001").unwrap();
        let old = snap.contacts.iter().find(|c| c.hex == "dd0002").unwrap();
        assert_eq!(aged.age, FixAge::Aged);
        assert_eq!(old.age, FixAge::Old);
        assert!((aged.seen_s.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn seen_pos_boundaries_are_closed_at_8_20_and_60() {
        let samples = [
            (8.0, Some(FixAge::Fresh)),
            (20.0, Some(FixAge::Aged)),
            (60.0, Some(FixAge::Old)),
            (60.1, None),
        ];
        let (lat, lon) = shift(MADRID.0, MADRID.1, 1_000.0, 0.0);
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        for (index, (seen_pos, expect)) in samples.iter().enumerate() {
            let body = feed(&ac(
                &format!("ee{index:04x}"),
                lat,
                lon,
                &format!(r#""alt_baro":0,"seen_pos":{seen_pos},"type":"adsb_icao""#),
            ));
            let snap =
                Engine::new().ingest(&live(Some(&body), 70.0, own, Picture::Live, LinkState::Up));
            match expect {
                Some(age) => assert_eq!(snap.contacts[0].age, *age),
                None => {
                    assert!(snap.contacts.is_empty());
                    assert_eq!(snap.counters.stale, 1);
                }
            }
        }
    }

    #[test]
    fn position_jump_above_2km_s_is_dropped_and_counters_stay() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (start_lat, start_lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let (jump_lat, jump_lon) = shift(start_lat, start_lon, 2_500.0, 0.0);
        assert!(
            dist(
                &own_at(start_lat, start_lon, AltitudeDatum::Baro, 0.0),
                jump_lat,
                jump_lon
            ) > MAX_SPEED_MPS
        );
        let mut engine = Engine::new();
        let first = feed(&ac(
            "ff0001",
            start_lat,
            start_lon,
            r#""alt_baro":0,"gs":4000,"seen_pos":0,"type":"adsb_icao""#,
        ));
        let snap = engine.ingest(&live(Some(&first), 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.counters.accepted, 1);
        assert_eq!(snap.contacts[0].fixes, 1);
        let second = feed(&ac(
            "ff0001",
            jump_lat,
            jump_lon,
            r#""alt_baro":0,"gs":4000,"seen_pos":0,"type":"adsb_icao""#,
        ));
        let snap = engine.ingest(&live(Some(&second), 1.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.counters.accepted, 1);
        assert_eq!(snap.counters.jumps, 1);
        assert_eq!(snap.contacts[0].fixes, 1);
        assert_eq!(snap.contacts[0].jumps, 1);
        assert!((snap.contacts[0].lat - start_lat).abs() < 1e-5);
        assert!((snap.contacts[0].lon - start_lon).abs() < 1e-5);
        assert_eq!(engine.counters(), snap.counters);
    }

    #[test]
    fn high_ground_speed_alone_does_not_drop_a_target() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 1_000.0, 0.0);
        let (next_lat, next_lon) = shift(lat, lon, 100.0, 0.0);
        assert!(
            dist(
                &own_at(lat, lon, AltitudeDatum::Baro, 0.0),
                next_lat,
                next_lon
            ) < MAX_SPEED_MPS
        );
        let mut engine = Engine::new();
        let first = feed(&ac(
            "ff0002",
            lat,
            lon,
            r#""alt_baro":0,"gs":3000,"track":0,"seen_pos":0,"type":"adsb_icao""#,
        ));
        engine.ingest(&live(Some(&first), 0.0, own, Picture::Live, LinkState::Up));
        let second = feed(&ac(
            "ff0002",
            next_lat,
            next_lon,
            r#""alt_baro":0,"gs":3000,"track":0,"seen_pos":0,"type":"adsb_icao""#,
        ));
        let snap = engine.ingest(&live(Some(&second), 1.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.counters.jumps, 0);
        assert_eq!(snap.contacts[0].fixes, 2);
        assert!(snap.contacts[0].gs_ms.unwrap() > CLOSURE_GS_CAP_MS);
        assert!((snap.contacts[0].lat - next_lat).abs() < 1e-5);
    }

    #[test]
    fn fifty_targets_share_one_beep_per_15s() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let mut list = Vec::new();
        for index in 0..50 {
            let angle = index as f64 * 7.2_f64.to_radians();
            let (lat, lon) = shift(MADRID.0, MADRID.1, 150.0 * angle.cos(), 150.0 * angle.sin());
            list.push(ac(
                &format!("{index:06x}"),
                lat,
                lon,
                r#""alt_baro":0,"gs":0,"track":0,"seen_pos":1,"type":"adsb_icao","mlat":[]"#,
            ));
        }
        let body = feed(&list.join(","));
        let mut engine = Engine::new();
        let first = engine.ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(first.contacts.len(), 50);
        assert!(first.contacts.iter().all(|c| c.audible));
        assert!(first.beep);
        assert_eq!(first.counters.accepted, 50);
        let later = engine.ingest(&live(Some(&body), 10.0, own, Picture::Live, LinkState::Up));
        assert!(!later.beep);
        assert_eq!(later.counters.accepted, 100);
        let historical = engine.ingest(&live(
            Some(&body),
            14.0,
            own,
            Picture::Historical,
            LinkState::Up,
        ));
        assert!(!historical.beep && historical.historical);
        assert_eq!(engine.counters().accepted, 100);
        let again = engine.ingest(&live(Some(&body), 15.0, own, Picture::Live, LinkState::Up));
        assert!(again.beep);
        assert_eq!(again.contacts.len(), 50);
        assert_eq!(engine.counters().accepted, 150);
    }

    #[test]
    fn historical_cursor_does_not_beep_or_move_counters() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let (far_lat, far_lon) = shift(lat, lon, 10_000.0, 0.0);
        let live_body = feed(&ac(
            "ab0010",
            lat,
            lon,
            r#""alt_baro":0,"seen_pos":0,"type":"adsb_icao""#,
        ));
        let past_body = feed(&ac(
            "ab0010",
            far_lat,
            far_lon,
            r#""alt_baro":0,"seen_pos":0,"type":"adsb_icao""#,
        ));
        let mut engine = Engine::new();
        engine.ingest(&live(
            Some(&live_body),
            0.0,
            own,
            Picture::Live,
            LinkState::Up,
        ));
        let before = engine.counters();
        let past = engine.ingest(&live(
            Some(&past_body),
            1.0,
            own,
            Picture::Historical,
            LinkState::Up,
        ));
        assert!(!past.beep);
        assert!(past.historical);
        assert_eq!(past.contacts.len(), 1);
        assert_eq!(engine.counters(), before);
        let again = engine.ingest(&live(
            Some(&live_body),
            2.0,
            own,
            Picture::Live,
            LinkState::Up,
        ));
        assert_eq!(again.counters.jumps, 0);
        assert_eq!(again.counters.accepted, 2);
        assert!((again.contacts[0].lat - lat).abs() < 1e-5);
    }

    #[test]
    fn link_loss_outranks_traffic_and_suppresses_the_beep() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let body = feed(&ac(
            "ab0011",
            lat,
            lon,
            r#""alt_baro":0,"seen_pos":1,"type":"adsb_icao""#,
        ));
        let mut engine = Engine::new();
        let lost = engine.ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Lost));
        assert!(lost.link_lost);
        assert!(lost.contacts[0].audible);
        assert!(!lost.beep);
        assert!(lost.rank.below_link_loss());
        let back = engine.ingest(&live(Some(&body), 1.0, own, Picture::Live, LinkState::Up));
        assert!(back.beep);
    }

    #[test]
    fn hysteresis_holds_near_to_650_and_attention_to_1800() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let steps = [
            (0.0, 400.0, Band::Near, true),
            (1.0, 600.0, Band::Near, false),
            (2.0, 800.0, Band::Attention, false),
            (3.0, 1_700.0, Band::Attention, false),
            (4.0, 2_000.0, Band::Info, false),
        ];
        let mut engine = Engine::new();
        for (now, north, band, beep) in steps {
            let (lat, lon) = shift(MADRID.0, MADRID.1, north, 0.0);
            let gap = dist(&own, lat, lon);
            assert!((gap - north).abs() < 5.0, "{gap} vs {north}");
            let body = feed(&ac(
                "ab0012",
                lat,
                lon,
                r#""alt_baro":0,"gs":0,"track":0,"seen_pos":0,"type":"adsb_icao""#,
            ));
            let snap = engine.ingest(&live(Some(&body), now, own, Picture::Live, LinkState::Up));
            assert_eq!(snap.contacts[0].band, Some(band), "{north}");
            assert_eq!(snap.beep, beep, "{north}");
        }
    }

    #[test]
    fn vertical_separation_outside_the_band_stays_info() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 400.0, 0.0);
        let cases = [(656.0, Band::Attention), (1312.0, Band::Info)];
        for (feet, band) in cases {
            let body = feed(&ac(
                "ab0013",
                lat,
                lon,
                &format!(r#""alt_baro":{feet},"seen_pos":1,"type":"adsb_icao""#),
            ));
            let snap =
                Engine::new().ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Up));
            assert_eq!(snap.contacts[0].band, Some(band), "{feet}");
            assert_ne!(band, Band::Near);
        }
    }

    #[test]
    fn mlat_is_shown_without_a_beep() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let body = feed(&ac(
            "ab0014",
            lat,
            lon,
            r#""alt_baro":0,"seen_pos":1,"type":"adsb_icao","mlat":["lat","lon"]"#,
        ));
        let snap = Engine::new().ingest(&live(Some(&body), 0.0, own, Picture::Live, LinkState::Up));
        assert!(snap.contacts[0].mlat);
        assert_eq!(snap.contacts[0].band, Some(Band::Near));
        assert!(!snap.contacts[0].audible && !snap.beep);
    }

    #[test]
    fn local_url_accepts_loopback_and_lan_only() {
        let ok = [
            "http://127.0.0.1/data/aircraft.json",
            "http://127.0.0.1:8080/data/aircraft.json",
            "HTTP://localhost:8080/",
            "http://10.1.2.3/aircraft.json",
            "http://172.16.0.1/",
            "http://172.31.255.255:80/data/aircraft.json",
            "http://192.168.1.20:8080/data/aircraft.json",
            "http://[::1]/data/aircraft.json",
            "http://[::1]:8080/data/aircraft.json",
            "http://[fd00::10]/",
            "http://[fe80::1]/data/aircraft.json",
            "http://[::ffff:192.168.0.8]/data/aircraft.json",
        ];
        for url in ok {
            assert!(validate_source(url, false).is_ok(), "{url}");
        }
    }

    #[test]
    fn local_url_rejects_credentials_public_hosts_and_odd_schemes() {
        let rejected = [
            ("", SourceError::Empty),
            ("ftp://127.0.0.1/aircraft.json", SourceError::Scheme),
            ("https://127.0.0.1/data/aircraft.json", SourceError::Scheme),
            ("file:///tmp/aircraft.json", SourceError::Scheme),
            (
                "http://user:pass@10.0.0.1/data/aircraft.json",
                SourceError::Credentials,
            ),
            ("http://8.8.8.8/data/aircraft.json", SourceError::Host),
            ("http://example.com/aircraft.json", SourceError::Host),
            ("http://readsb.local/aircraft.json", SourceError::Host),
            ("http://172.15.0.1/", SourceError::Host),
            ("http://172.32.0.1/", SourceError::Host),
            ("http://0.0.0.0/", SourceError::Host),
            ("http://[::ffff:8.8.8.8]/", SourceError::Host),
            ("http://127.0.0.1:0/", SourceError::Port),
            ("http://127.0.0.1:99999/", SourceError::Port),
            ("http://127.0.0.1/?token=abc", SourceError::EmbeddedKey),
            (
                "http://10.0.0.5/data/aircraft.json?api_key=secret",
                SourceError::EmbeddedKey,
            ),
            ("http://127.0.0.1/%40user", SourceError::Malformed),
        ];
        for (url, err) in rejected {
            assert_eq!(validate_source(url, true), Err(err), "{url}");
        }
    }

    #[test]
    fn cloud_is_opt_in_without_an_embedded_key() {
        let url = "https://api.adsb.lol/v2/lat/40.42/-3.70/25";
        assert_eq!(validate_source(url, false), Err(SourceError::CloudDisabled));
        assert!(matches!(
            validate_source(url, true),
            Ok(Source::Cloud { .. })
        ));
        assert_eq!(
            validate_source("https://api.adsb.lol/v2?api_key=abc", true),
            Err(SourceError::EmbeddedKey)
        );
        assert_eq!(
            validate_source("https://user:secret@api.adsb.lol/v2", true),
            Err(SourceError::Credentials)
        );
        assert_eq!(
            validate_source("http://api.adsb.lol/v2/lat/40.42/-3.70/25", true),
            Err(SourceError::Scheme)
        );
        assert_eq!(
            validate_source("https://api.adsb.lol:8443/v2", true),
            Err(SourceError::Port)
        );
        assert_eq!(
            validate_source("http://169.254.169.254/latest/meta-data", false),
            Err(SourceError::Host)
        );
        for url in [
            "https://opensky-network.org/api/states/all",
            "https://api.adsb.fi/v2",
            "https://api.airplanes.live/v2",
        ] {
            assert_eq!(
                validate_source(url, true),
                Err(SourceError::Forbidden),
                "{url}"
            );
        }
    }

    #[test]
    fn oversized_feed_and_aircraft_cap() {
        let mut engine = Engine::new();
        let huge = "x".repeat(MAX_BODY_BYTES + 1);
        let rejected = engine.ingest(&live(
            Some(&huge),
            0.0,
            own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0),
            Picture::Live,
            LinkState::Up,
        ));
        assert_eq!(rejected.status, ReceiverStatus::Rejected);
        assert!(!rejected.beep);
        let mut list = Vec::with_capacity(MAX_AIRCRAFT + 1);
        for index in 0..=MAX_AIRCRAFT {
            let (lat, lon) = shift(MADRID.0, MADRID.1, 2_000.0, index as f64);
            list.push(ac(
                &format!("{index:06x}"),
                lat,
                lon,
                r#""alt_baro":0,"seen_pos":1,"type":"adsb_icao""#,
            ));
        }
        let body = feed(&list.join(","));
        assert!(body.len() < MAX_BODY_BYTES);
        let snap = engine.ingest(&live(
            Some(&body),
            1.0,
            own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0),
            Picture::Live,
            LinkState::Up,
        ));
        assert_eq!(snap.contacts.len(), MAX_AIRCRAFT);
        assert_eq!(snap.counters.truncated, 1);
    }

    #[test]
    fn missing_body_means_receiver_absent_and_off_ignores_it() {
        let own = own_at(MADRID.0, MADRID.1, AltitudeDatum::Baro, 0.0);
        let (lat, lon) = shift(MADRID.0, MADRID.1, 100.0, 0.0);
        let body = feed(&ac(
            "ab0015",
            lat,
            lon,
            r#""alt_baro":0,"seen_pos":1,"type":"adsb_icao""#,
        ));
        let mut engine = Engine::new();
        let absent = engine.ingest(&live(None, 0.0, own, Picture::Live, LinkState::Up));
        assert_eq!(absent.status, ReceiverStatus::Absent);
        assert!(absent.contacts.is_empty() && !absent.beep);
        let off = engine.ingest(&live(Some(&body), 1.0, own, Picture::Off, LinkState::Up));
        assert_eq!(off.status, ReceiverStatus::Off);
        assert!(off.contacts.is_empty() && !off.beep);
        assert_eq!(engine.counters().accepted, 0);
    }

    #[test]
    fn demo_snapshot_has_no_beep() {
        let snap = demo_snapshot(12.0);
        assert!(snap.demo);
        assert!(!snap.beep);
        assert_eq!(snap.status, ReceiverStatus::Live);
        assert!(snap.contacts.iter().any(|contact| contact.audible));
        assert_eq!(snap.contacts[0].flight.as_deref(), Some("DEMO"));
    }

    #[test]
    fn bare_array_and_ground_string_are_accepted() {
        let (lat, lon) = shift(SORIA.0, SORIA.1, 4_000.0, 0.0);
        let body = format!(
            "[{}]",
            ac(
                "0abcde",
                lat,
                lon,
                r#""alt_baro":"GROUND","seen_pos":4,"type":"adsb_icao""#
            )
        );
        let snap = Engine::new().ingest(&live(
            Some(&body),
            8.0,
            own_at(SORIA.0, SORIA.1, AltitudeDatum::Baro, 0.0),
            Picture::Live,
            LinkState::Up,
        ));
        assert!(snap.contacts[0].on_ground);
        assert_eq!(snap.contacts[0].age, FixAge::Fresh);
        assert_eq!(snap.feed_now_s, None);
    }

    fn serve(
        status: &str,
        extra_headers: &str,
        body: &str,
    ) -> (
        std::net::SocketAddr,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let response = format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}",
            body.len()
        );
        let handle = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = sock.write_all(response.as_bytes());
            }
        });
        (addr, rx, handle)
    }

    #[test]
    fn pull_reads_a_local_feed_and_does_not_follow_redirects() {
        let body = feed(&ac(
            "abc123",
            40.42,
            -3.70,
            r#""alt_baro":1000,"gs":0,"track":0,"seen_pos":1,"type":"adsb_icao""#,
        ));
        let (addr, request, handle) = serve("200 OK", "", &body);
        let url = format!("http://127.0.0.1:{}/data/aircraft.json", addr.port());
        let text = pull(&url, Some("should-not-be-sent")).expect("local feed");
        let seen = request.recv().unwrap();
        assert!(!seen.to_ascii_lowercase().contains("x-api-key"));
        assert!(!seen.contains("should-not-be-sent"));
        let own = own_at(40.42, -3.70, AltitudeDatum::Baro, feet_to_m(1000.0));
        let snap = Engine::new().ingest(&live(Some(&text), 3.0, own, Picture::Live, LinkState::Up));
        assert_eq!(snap.status, ReceiverStatus::Live);
        assert_eq!(snap.contacts.len(), 1);
        assert_eq!(snap.contacts[0].hex, "abc123");
        handle.join().unwrap();

        let trap = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        trap.set_nonblocking(true).unwrap();
        let trap_addr = trap.local_addr().unwrap();
        let location = format!("Location: http://127.0.0.1:{}/gone\r\n", trap_addr.port());
        let (redir, _, redir_thread) = serve("302 Found", &location, "");
        let redir_url = format!("http://127.0.0.1:{}/data/aircraft.json", redir.port());
        assert_eq!(pull(&redir_url, None), Err(PullError::Redirect));
        assert!(trap.accept().is_err(), "redirect target was contacted");
        redir_thread.join().unwrap();
    }

    #[test]
    fn pull_rejects_oversize_timeouts_and_cloud_without_a_key() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf);
                let _ = sock.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 3000000\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let url = format!("http://127.0.0.1:{}/data/aircraft.json", addr.port());
        assert_eq!(pull(&url, None), Err(PullError::Oversize));
        handle.join().unwrap();

        let hang = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let hang_addr = hang.local_addr().unwrap();
        let hang_thread = std::thread::spawn(move || {
            use std::io::Read;
            if let Ok((mut sock, _)) = hang.accept() {
                let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf);
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        let hang_url = format!("http://127.0.0.1:{}/data/aircraft.json", hang_addr.port());
        let started = std::time::Instant::now();
        assert_eq!(pull(&hang_url, None), Err(PullError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(3));
        let _ = hang_thread.join();

        let cloud = "https://api.adsb.lol/v2/lat/40.42/-3.70/25";
        assert_eq!(pull(cloud, None), Err(PullError::Key));
        assert_eq!(pull(cloud, Some("")), Err(PullError::Key));
    }
}
