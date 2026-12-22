//! Capa de zonas UAS de ENAIRE: estado, textura del mapa y página de Ajustes.
use crate::{app::CometaApp, i18n::t, theme::Tone};
use cometa_core::{
    atlas::{cartography::View, dem},
    cred,
    enaire::{self, AssessQuery, CraftDatum, Dataset, FixSample, SampleRole, ZoneState},
    Settings,
};
use egui::TextureHandle;
use std::{
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

type UpdateJob = JoinHandle<Result<Dataset, String>>;
type RenderJob = ((View, [bool; 3]), JoinHandle<Option<enaire::Rendered>>);

struct Frame {
    view: View,
    mask: [bool; 3],
    texture: TextureHandle,
}

pub struct Enaire {
    root: PathBuf,
    pub data: Option<Arc<Dataset>>,
    loading: Option<JoinHandle<Option<Dataset>>>,
    updating: Option<UpdateJob>,
    pub error: String,
    mask: [bool; 3],
    frame: Option<Frame>,
    rendering: Option<RenderJob>,
    cabin_cache: Option<(Instant, ZoneState, Option<i64>)>,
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
            mask: [true, true, true],
            frame: None,
            rendering: None,
            cabin_cache: None,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.loading.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Ok(data) = self.loading.take().unwrap().join() {
                self.data = data.map(Arc::new);
                self.frame = None;
            }
        }
        if self.updating.as_ref().is_some_and(JoinHandle::is_finished) {
            match self.updating.take().unwrap().join() {
                Ok(Ok(data)) => {
                    self.data = Some(Arc::new(data));
                    self.frame = None;
                    self.error.clear();
                }
                Ok(Err(e)) => self.error = e,
                Err(_) => self.error = t("No se pudieron descargar las zonas").into(),
            }
        }
        if self.loading.is_some()
            || self.updating.is_some()
            || self
                .rendering
                .as_ref()
                .is_some_and(|(_, j)| !j.is_finished())
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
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

    /// Copia la visibilidad desde Ajustes. Ocultar una capa invalida la textura.
    pub fn sync(&mut self, s: &Settings) {
        let show = s.enaire_show;
        let mask = [
            show && s.enaire_aero,
            show && s.enaire_urbano,
            show && s.enaire_infra,
        ];
        if mask != self.mask {
            self.mask = mask;
            self.frame = None;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn active_mask(&self) -> [bool; 3] {
        self.mask
    }
}

pub(crate) fn status_tone(state: ZoneState) -> Tone {
    match state {
        ZoneState::Unchecked => Tone::Quiet,
        ZoneState::Review => Tone::Info,
        ZoneState::Published => Tone::Danger,
        ZoneState::Incomplete => Tone::Warn,
    }
}

fn point_state(data: &Dataset, lat: f64, lon: f64) -> ZoneState {
    let now = chrono::Utc::now();
    let sample = [FixSample {
        lat,
        lon,
        height_m: None,
        datum: CraftDatum::Unknown,
        role: SampleRole::Craft,
    }];
    enaire::assess(
        data,
        &sample,
        AssessQuery {
            now,
            today: now.date_naive(),
            ground: None,
            from_ip: false,
        },
    )
    .state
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
        ZoneState::Review => t("Revisar"),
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

pub struct CabinStatus {
    pub state: ZoneState,
    pub age_days: Option<i64>,
}

/// Estado de la cabina. Sin polígonos, contactos ni coordenadas.
pub fn cabin_status(app: &mut CometaApp) -> CabinStatus {
    if let Some((at, state, age_days)) = app.missions.map.enaire.cabin_cache {
        if at.elapsed() < Duration::from_secs(1) {
            return CabinStatus { state, age_days };
        }
    }
    let previous = app
        .missions
        .map
        .enaire
        .cabin_cache
        .map(|(_, state, _)| state);
    let samples = drone_samples(app);
    let data = app.missions.map.enaire.data.clone();
    let age_days = data
        .as_ref()
        .and_then(|d| d.layer_age_days(chrono::Utc::now().date_naive()));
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
    app.missions.map.enaire.cabin_cache = Some((Instant::now(), state, age_days));
    CabinStatus { state, age_days }
}

fn reason_label(reason: &str) -> &'static str {
    match reason {
        "AIR_TRAFFIC" => "Tránsito aéreo",
        "PRIVACY" => "Privacidad",
        "POPULATION" => "Núcleo de población",
        "SENSITIVE" => "Instalaciones sensibles",
        "OTHER" => "Otras razones",
        _ => "Zona UAS",
    }
}

fn thousands(n: usize) -> String {
    let raw = n.to_string();
    let mut out = String::new();
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn date_only(stamp: &str) -> &str {
    stamp.get(..10).unwrap_or(stamp)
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

fn edit(app: &mut CometaApp, change: impl FnOnce(&mut Settings)) {
    app.edit_settings(change);
}

/// Rectángulo de indicaciones para las pruebas de la capa (sin red).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_follows_settings_and_invalidates_cache() {
        let mut e = Enaire::new();
        e.frame = None;
        let mut s = Settings::default();
        e.sync(&s);
        assert_eq!(e.active_mask(), [true, true, true]);
        s.enaire_show = false;
        e.sync(&s);
        assert_eq!(e.active_mask(), [false, false, false]);
        s.enaire_show = true;
        s.enaire_infra = false;
        e.sync(&s);
        assert_eq!(e.active_mask(), [true, true, false]);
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
