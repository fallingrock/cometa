//! Official UAS zones of ENAIRE: their cache, the picture of them for the
//! maps and what they say about where the flight is.
use crate::{app::CometaApp, i18n::t, theme::Tone};
use cometa_core::{
    atlas::dem,
    cred,
    enaire::{self, AssessQuery, CraftDatum, Dataset, FixSample, SampleRole, ZoneState},
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

type UpdateJob = JoinHandle<Result<Dataset, String>>;
/// Name of the picture and its bytes.
type Overlay = (String, Arc<[u8]>);

pub struct Enaire {
    root: PathBuf,
    pub data: Option<Arc<Dataset>>,
    loading: Option<JoinHandle<Option<Dataset>>>,
    updating: Option<UpdateJob>,
    pub error: String,
    /// The zones as the maps of the page draw them.
    pub overlay: Option<String>,
    building: Option<JoinHandle<Overlay>>,
    cabin_cache: Option<(Instant, ZoneState)>,
}

impl Default for Enaire {
    fn default() -> Self {
        Self::new()
    }
}

impl Enaire {
    pub fn new() -> Self {
        let root = cred::config_dir().join("enaire");
        let dir = root.clone();
        let loading = std::thread::Builder::new()
            .name("cometa-enaire-load".into())
            .spawn(move || enaire::load(&dir))
            .ok();
        Self {
            root,
            data: None,
            loading,
            updating: None,
            error: String::new(),
            overlay: None,
            building: None,
            cabin_cache: None,
        }
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn updating(&self) -> bool {
        self.updating.is_some()
    }

    fn replace(&mut self, data: Dataset) {
        let data = Arc::new(data);
        self.data = Some(data.clone());
        self.cabin_cache = None;
        self.building = std::thread::Builder::new()
            .name("cometa-enaire-paint".into())
            .spawn(move || picture(&data))
            .ok();
    }

    /// Takes in what its threads have finished. True when a new picture of the
    /// zones is ready to be lent.
    fn poll(&mut self) -> Option<Overlay> {
        if let Some(job) = self.loading.take_if(|job| job.is_finished()) {
            if let Ok(Some(data)) = job.join() {
                self.replace(data);
            }
        }
        if let Some(job) = self.updating.take_if(|job| job.is_finished()) {
            match job.join() {
                Ok(Ok(data)) => {
                    self.replace(data);
                    self.error.clear();
                }
                failed => {
                    let why = failed.map_or("panic".into(), |r| r.err().unwrap_or_default());
                    cometa_core::logbuf::warn("enaire", &format!("download_failed err=\"{why}\""));
                    self.error = "No se pudieron descargar las zonas".into();
                }
            }
        }
        let job = self.building.take_if(|job| job.is_finished())?;
        let made = job.join().ok()?;
        self.overlay = Some(made.0.clone());
        Some(made)
    }

    pub fn start_update(&mut self) {
        if self.updating.is_some() {
            return;
        }
        self.error.clear();
        let dir = self.root.clone();
        self.updating = std::thread::Builder::new()
            .name("cometa-enaire-update".into())
            .spawn(move || enaire::download(&dir))
            .ok();
    }
}

/// Every turn: what was read or downloaded reaches the app and the page.
pub fn tick(app: &mut CometaApp) {
    if let Some((name, bytes)) = app.missions.map.enaire.poll() {
        app.host.lend("airspace", move |asked, _| {
            (asked == name)
                .then(|| crate::bridge::Loan::Bytes("application/geo+json", bytes.to_vec().into()))
        });
    }
}

#[derive(serde::Serialize)]
struct Feature {
    #[serde(rename = "type")]
    kind: &'static str,
    properties: Value,
    geometry: Geometry,
}

#[derive(serde::Serialize)]
struct Geometry {
    #[serde(rename = "type")]
    kind: &'static str,
    coordinates: Vec<Vec<Vec<[f64; 2]>>>,
}

/// GeoJSON of every zone: `l` is its layer and `k` its kind, both by number.
fn picture(data: &Dataset) -> Overlay {
    let around = |ring: &[[f64; 2]]| -> Vec<[f64; 2]> {
        enaire::simplify_ring(ring, 0.0002)
            .into_iter()
            .map(|p| p.map(|v| (v * 1e5).round() / 1e5))
            .collect()
    };
    // Hay más de un millón de puntos: con `json!` cada uno sería un árbol de valores.
    let features: Vec<_> = data
        .zones
        .iter()
        .map(|zone| {
            let shapes = zone.geometry.iter().map(|shape| {
                let holes = shape.holes.iter().map(|hole| around(hole));
                std::iter::once(around(&shape.outer)).chain(holes).collect()
            });
            Feature {
                kind: "Feature",
                properties: json!({"l": zone.layer as u8, "k": zone.kind as u8}),
                geometry: Geometry {
                    kind: "MultiPolygon",
                    coordinates: shapes.collect(),
                },
            }
        })
        .collect();
    let mut body = br#"{"type":"FeatureCollection","features":"#.to_vec();
    serde_json::to_writer(&mut body, &features).unwrap_or_default();
    body.push(b'}');
    let mark = data.layer_fingerprint();
    let name = mark
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    (format!("{name}.json"), body.into())
}

pub(crate) fn status_tone(state: ZoneState) -> Tone {
    match state {
        ZoneState::Unchecked => Tone::Quiet,
        ZoneState::Review => Tone::Info,
        ZoneState::Published => Tone::Danger,
        ZoneState::Incomplete => Tone::Warn,
    }
}

fn drone_samples(app: &CometaApp) -> Vec<FixSample> {
    let mut out = Vec::new();
    if let Some([lat, lon]) = crate::record::fix(&app.snapshot)
        .or_else(|| app.demo.as_ref().and_then(|_| home_point(app)))
    {
        let (height_m, datum) = match app.snapshot.osd.as_ref() {
            Some(osd) if osd.amsl_m.is_some() => (osd.amsl_m, CraftDatum::Amsl),
            Some(osd) => (Some(osd.height_m), enaire::craft_datum(osd.height_ref)),
            None => (None, CraftDatum::Unknown),
        };
        out.push(FixSample {
            lat,
            lon,
            height_m,
            datum,
            role: SampleRole::Craft,
        });
    }
    if let Some([lat, lon]) = home_point(app) {
        let rtl = app.snapshot.home.is_some_and(|h| h.has_go_home);
        out.push(FixSample {
            lat,
            lon,
            height_m: None,
            datum: CraftDatum::Unknown,
            role: if rtl {
                SampleRole::Rtl
            } else {
                SampleRole::Home
            },
        });
    }
    out
}

fn assessed(data: &Dataset, samples: &[FixSample], maps: &std::path::Path) -> enaire::Assessment {
    let now = chrono::Utc::now();
    let ground =
        if let (true, Some(sample)) = (enaire::needs_terrain(data, samples), samples.first()) {
            Some(
                dem::cached_ground(maps, sample.lat, sample.lon)
                    .unwrap_or_else(|| dem::ZoneGround::missing(dem::Z12_NOMINAL_M_PER_PX)),
            )
        } else {
            None
        };
    enaire::assess(
        data,
        samples,
        AssessQuery {
            now,
            today: now.date_naive(),
            ground,
            from_ip: false,
        },
    )
}

pub(crate) fn state_label(state: ZoneState) -> &'static str {
    match state {
        ZoneState::Unchecked => t("Sin comprobar"),
        ZoneState::Review => t("Revisa la zona"),
        ZoneState::Published => t("Zona publicada"),
        ZoneState::Incomplete => t("Capa incompleta"),
    }
}

/// Misma puerta que el driver: sesión, desarmado, STANDBY y en tierra.
pub fn vehicle_upload_gate(app: &CometaApp) -> bool {
    use cometa_core::drivers::mavlink::{mission_upload_allowed, mission_upload_facts};
    use cometa_core::session::Stage;
    let snap = &app.snapshot;
    mission_upload_allowed(mission_upload_facts(
        app.controller.session.is_some() && snap.method == "mavlink" && snap.stage == Stage::Live,
        snap.osd.as_ref(),
    ))
}

/// Estado de la cabina. Sin polígonos, contactos ni coordenadas.
pub fn cabin_status(app: &mut CometaApp) -> ZoneState {
    if let Some((at, state)) = app.missions.map.enaire.cabin_cache {
        if at.elapsed() < Duration::from_secs(1) {
            return state;
        }
    }
    let previous = app.missions.map.enaire.cabin_cache.map(|(_, state)| state);
    let samples = drone_samples(app);
    let data = app.missions.map.enaire.data.clone();
    let state = match &data {
        Some(data) if !samples.is_empty() => {
            let maps = app.missions.map.root.clone();
            assessed(data, &samples, &maps).state
        }
        _ => ZoneState::Unchecked,
    };
    if previous != Some(state) {
        cometa_core::logbuf::info(
            "enaire",
            &format!("cabin_state state={}", state.log_token()),
        );
    }
    app.missions.map.enaire.cabin_cache = Some((Instant::now(), state));
    state
}

pub(crate) fn reason_label(reason: &str) -> &'static str {
    match reason {
        "AIR_TRAFFIC" => "Tránsito aéreo",
        "PRIVACY" => "Privacidad",
        "POPULATION" => "Núcleo de población",
        "SENSITIVE" => "Instalaciones sensibles",
        "OTHER" => "Otras razones",
        _ => "Zona UAS",
    }
}

fn home_point(app: &CometaApp) -> Option<[f64; 2]> {
    app.snapshot
        .home
        .filter(|h| {
            h.homepoint_set
                && h.lat.abs() <= 90.
                && h.lon.abs() <= 180.
                && (h.lat != 0. || h.lon != 0.)
        })
        .map(|h| [h.lat, h.lon])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_state_of_a_zone_promises_a_clear_sky() {
        for state in [
            ZoneState::Unchecked,
            ZoneState::Review,
            ZoneState::Published,
            ZoneState::Incomplete,
        ] {
            let label = state_label(state).to_lowercase();
            for promise in ["fuera", "libre", "seguro", "vigente"] {
                assert!(!label.contains(promise), "{label}");
            }
        }
    }

    #[test]
    fn every_zone_is_drawn_with_its_holes_and_under_a_name_of_its_content() {
        let zone = cometa_core::enaire::Zone {
            id: "Z".into(),
            name: "Zona".into(),
            layer: enaire::Layer::Infra,
            kind: enaire::ZoneKind::Prohibited,
            reason: String::new(),
            lower: 0.,
            lower_ref: enaire::VerticalDatum::Agl,
            upper: None,
            upper_ref: enaire::VerticalDatum::Agl,
            message: String::new(),
            contact: String::new(),
            limited: false,
            schedule_unreadable: false,
            windows: Vec::new(),
            geometry: vec![enaire::Polygon {
                outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]],
                holes: vec![vec![[0.2, 0.2], [0.4, 0.2], [0.4, 0.4], [0.2, 0.2]]],
            }],
            bbox: [0., 0., 1., 1.],
        };
        let mut data = Dataset::default();
        data.zones.push(zone);
        let (name, body) = picture(&data);
        let shown: Value = serde_json::from_slice(&body).unwrap();
        let feature = &shown["features"][0];
        assert_eq!(feature["properties"], json!({"l": 2, "k": 2}));
        assert_eq!(
            feature["geometry"]["coordinates"][0]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(name, picture(&data).0);
        assert_ne!(name, picture(&Dataset::default()).0);
    }

    #[test]
    fn status_ui_never_paints_a_clearance() {
        let src = include_str!("enaire.rs");
        let prod = src.split("mod tests").next().unwrap();
        for needle in [
            "Tone::Ok",
            "GRN",
            "Fuera de las zonas",
            "ConfirmAction",
            "MISSION_START",
            "upload_mission",
            "vigente",
            "servais",
            "seguro",
            "libre",
        ] {
            assert!(
                !prod
                    .to_ascii_lowercase()
                    .contains(&needle.to_ascii_lowercase()),
                "{needle}"
            );
        }
        for state in [
            ZoneState::Unchecked,
            ZoneState::Review,
            ZoneState::Published,
            ZoneState::Incomplete,
        ] {
            assert_ne!(status_tone(state), Tone::Ok);
        }
    }
}
