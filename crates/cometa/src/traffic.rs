//! ADS-B opt-in para el mapa. Apagado no abre sockets. La demo tampoco.
//!
//! El núcleo decide cuándo pitar (uno cada 15 s como mucho, callado sin enlace)
//! y [`tick`] pide el aviso a `app.alerts`. Sin altura comparable el aviso va
//! por distancia horizontal y dice «altura desconocida».

use crate::app::CometaApp;
use crate::i18n::t;
use cometa_core::flight::AltitudeReference;
use cometa_core::traffic::{
    self, demo_snapshot, validate_source, AltitudeDatum, Band, Contact, Engine, LinkState, Ownship,
    Picture, PullError, ReceiverStatus, Snapshot, Source as FeedSource, SourceError, POLL_INTERVAL,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Símbolos dibujados como máximo. El contador sigue siendo el total.
pub const MAX_SYMBOLS: usize = 40;
/// Aviso fijo del mapa. No es una autorización.
pub const NOTICE: &str = "Informativo, no sustituye al piloto";
const KEY_FILE: &str = "traffic.key";
/// Without new data for this long, the aircraft on screen are no longer current.
const STALE_AFTER: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Idle,
    Absent,
    Rejected(&'static str),
    NoKey,
    Ready { url: String, cloud: bool },
}

/// Decide si hay red. `Idle` y `NoKey` no construyen una URL que se vaya a pedir.
pub fn plan(
    enabled: bool,
    demo: bool,
    url: &str,
    cloud: bool,
    own: Option<(f64, f64)>,
    key_ready: bool,
) -> Plan {
    if demo || !enabled {
        return Plan::Idle;
    }
    let url = url.trim();
    if !url.is_empty() {
        return match validate_source(url, cloud) {
            Ok(FeedSource::Local(_)) => Plan::Ready {
                url: url.to_string(),
                cloud: false,
            },
            Ok(FeedSource::Cloud { .. }) => {
                if key_ready {
                    Plan::Ready {
                        url: url.to_string(),
                        cloud: true,
                    }
                } else {
                    Plan::NoKey
                }
            }
            Err(err) => Plan::Rejected(err.code()),
        };
    }
    if !cloud {
        return Plan::Absent;
    }
    let Some((lat, lon)) = own.filter(|(lat, lon)| lat.is_finite() && lon.is_finite()) else {
        return Plan::Absent;
    };
    if !key_ready {
        return Plan::NoKey;
    }
    let built = format!("https://api.adsb.lol/v2/lat/{lat:.2}/{lon:.2}/25");
    match validate_source(&built, true) {
        Ok(FeedSource::Cloud { .. }) => Plan::Ready {
            url: built,
            cloud: true,
        },
        Ok(_) | Err(_) => Plan::Rejected(SourceError::Host.code()),
    }
}

pub fn arm_beep(beep: bool, blocked: bool, alert_sound: bool, volume: f32) -> bool {
    beep && !blocked && alert_sound && volume.is_finite() && volume > 0.01
}

pub fn overlay_visible(snapshot: &Snapshot) -> bool {
    !snapshot.historical
        && matches!(
            snapshot.status,
            ReceiverStatus::Live | ReceiverStatus::Rejected
        )
}

pub fn ranked(contacts: &[Contact]) -> Vec<&Contact> {
    let mut rows: Vec<&Contact> = contacts.iter().collect();
    rows.sort_by(|a, b| {
        distance_key(a)
            .total_cmp(&distance_key(b))
            .then(a.hex.cmp(&b.hex))
    });
    rows.truncate(MAX_SYMBOLS);
    rows
}

fn distance_key(contact: &Contact) -> f64 {
    contact
        .distance_m
        .filter(|d| d.is_finite())
        .unwrap_or(f64::MAX)
}

pub fn mark_kind(band: Option<Band>) -> &'static str {
    match band {
        Some(Band::Near) => "triangle",
        Some(Band::Attention) => "diamond",
        Some(Band::Info) | None => "circle",
    }
}

/// Height text for a contact; the frames of both heights must be comparable.
fn height_label(contact: &Contact) -> String {
    match contact.alt_m {
        Some(m) if contact.datum_mark != "?" => format!("{m:.0} m · {}", contact.datum_mark),
        _ => t("altura desconocida").to_string(),
    }
}

/// «IBE1234, 2,3 km, 340 m»: who it is, how far and how high.
pub(crate) fn label(contact: &Contact) -> String {
    let name = contact.flight.as_deref().filter(|s| !s.is_empty());
    let mut parts = vec![name.unwrap_or(&contact.hex).to_owned()];
    parts.extend(contact.distance_m.map(crate::minimap::distance));
    parts.push(height_label(contact));
    parts.join(", ")
}

/// True when every aircraft behind the warning is there by horizontal distance only.
fn warns_without_height(snapshot: &Snapshot) -> bool {
    snapshot
        .contacts
        .iter()
        .filter(|c| c.audible)
        .all(|c| c.vertical_m.is_none())
}

pub fn read_key(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let key = text.lines().next()?.trim().to_string();
    traffic::cloud_key_usable(&key).then_some(key)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Demo,
    Absent,
    Rejected,
    NoKey,
    Live,
}

struct PollMsg {
    gen: u64,
    outcome: Result<String, PullError>,
}

pub struct Traffic {
    engine: Engine,
    pub snapshot: Snapshot,
    /// Un aviso de tráfico pendiente de reproducir en el próximo tick de audio.
    pub beep_ready: bool,
    fault: Option<&'static str>,
    mode: Mode,
    url_draft: Option<String>,
    url_rejected: bool,
    last_body: Option<String>,
    /// Arrival time of `last_body`.
    last_ok: Option<Instant>,
    finger: Option<Finger>,
    worker_url: Option<String>,
    gen: u64,
    cancel: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<PollMsg>>,
    _join: Option<JoinHandle<()>>,
    key_at: Option<Instant>,
    key_ready: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Finger {
    url: String,
    cloud: bool,
    key_ready: bool,
    pos: Option<(i32, i32)>,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            engine: Engine::new(),
            snapshot: blank(ReceiverStatus::Off),
            beep_ready: false,
            fault: None,
            mode: Mode::Off,
            url_draft: None,
            url_rejected: false,
            last_body: None,
            last_ok: None,
            finger: None,
            worker_url: None,
            gen: 0,
            cancel: None,
            rx: None,
            _join: None,
            key_at: None,
            key_ready: false,
        }
    }
}

impl Drop for Traffic {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Traffic {
    fn stop(&mut self) {
        let running = self.cancel.is_some();
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.rx = None;
        self._join = None;
        self.worker_url = None;
        if running {
            self.gen = self.gen.wrapping_add(1);
            cometa_core::logbuf::info("traffic", "poll_stopped");
        }
    }

    /// The last answer no longer belongs to the current source.
    fn drop_feed(&mut self) {
        self.last_body = None;
        self.last_ok = None;
    }

    fn spawn(&mut self, url: String, cloud: bool) {
        self.stop();
        let gen = self.gen;
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let cancel_thread = cancel.clone();
        let key_path = cloud.then(|| cometa_core::cred::config_dir().join(KEY_FILE));
        let thread_url = url.clone();
        let spawned = std::thread::Builder::new()
            .name("cometa-traffic".into())
            .spawn(move || {
                while !cancel_thread.load(Ordering::Relaxed) {
                    let started = Instant::now();
                    let outcome = if let Some(path) = &key_path {
                        match read_key(path) {
                            Some(key) => traffic::pull(&thread_url, Some(&key)),
                            None => Err(PullError::Key),
                        }
                    } else {
                        traffic::pull(&thread_url, None)
                    };
                    if tx.send(PollMsg { gen, outcome }).is_err()
                        || cancel_thread.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    while started.elapsed() < POLL_INTERVAL {
                        if cancel_thread.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            });
        match spawned {
            Ok(handle) => {
                self.cancel = Some(cancel);
                self.rx = Some(rx);
                self._join = Some(handle);
                self.worker_url = Some(url);
                cometa_core::logbuf::info("traffic", "poll_started");
            }
            Err(_) => cometa_core::logbuf::warn("traffic", "poll_spawn_failed"),
        }
    }

    fn apply_plan(&mut self, decided: Plan) {
        match decided {
            Plan::Idle => self.stop(),
            Plan::Absent => {
                self.stop();
                self.drop_feed();
                if self.mode != Mode::Absent {
                    cometa_core::logbuf::info("traffic", "receiver_absent");
                    self.snapshot = blank(ReceiverStatus::Absent);
                    self.mode = Mode::Absent;
                    self.fault = None;
                }
            }
            Plan::Rejected(code) => {
                self.stop();
                self.drop_feed();
                self.fault = Some(code);
                self.snapshot = blank(ReceiverStatus::Rejected);
                self.mode = Mode::Rejected;
            }
            Plan::NoKey => {
                self.stop();
                self.drop_feed();
                if self.mode != Mode::NoKey {
                    cometa_core::logbuf::info("traffic", "cloud_key_absent");
                    self.mode = Mode::NoKey;
                }
                self.fault = Some("key");
                self.snapshot = blank(ReceiverStatus::Absent);
            }
            Plan::Ready { url, cloud } => {
                self.fault = None;
                if self.worker_url.as_deref() != Some(url.as_str()) {
                    self.spawn(url, cloud);
                }
                // Coming from the demo or a fault: nothing on screen is from this source.
                if self.mode != Mode::Live {
                    self.snapshot = blank(ReceiverStatus::Absent);
                    self.mode = Mode::Live;
                }
            }
        }
    }

    fn cloud_key_ready(&mut self) -> bool {
        let due = self
            .key_at
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
        if due {
            let path = cometa_core::cred::config_dir().join(KEY_FILE);
            self.key_ready = read_key(&path).is_some();
            self.key_at = Some(Instant::now());
        }
        self.key_ready
    }

    fn tick_inner(&mut self, app: &CometaApp) {
        let demo = app.demo.is_some();
        if demo {
            self.stop();
            self.drop_feed();
            self.finger = None;
            self.mode = Mode::Demo;
            self.fault = None;
            self.snapshot = demo_snapshot(now_s());
            self.beep_ready = false;
            return;
        }
        if !app.settings.traffic_enabled {
            self.stop();
            self.drop_feed();
            self.finger = None;
            if self.mode != Mode::Off {
                self.snapshot = blank(ReceiverStatus::Off);
                self.mode = Mode::Off;
                self.fault = None;
            }
            self.beep_ready = false;
            return;
        }
        let own = own_position(app);
        let key_ready = if app.settings.traffic_cloud {
            self.cloud_key_ready()
        } else {
            false
        };
        let pos = if app.settings.traffic_url.trim().is_empty() && app.settings.traffic_cloud {
            own.map(|(lat, lon)| (e2(lat), e2(lon)))
        } else {
            None
        };
        let finger = Finger {
            url: app.settings.traffic_url.clone(),
            cloud: app.settings.traffic_cloud,
            key_ready,
            pos,
        };
        if self.finger.as_ref() != Some(&finger) {
            self.finger = Some(finger);
            self.apply_plan(plan(
                true,
                false,
                &app.settings.traffic_url,
                app.settings.traffic_cloud,
                own,
                key_ready,
            ));
        }
        let historical = app.missions.replay_cursor().is_some();
        self.expire(Instant::now());
        self.drain(app, historical);
    }

    fn drain(&mut self, app: &CometaApp, historical: bool) {
        let rx = self.rx.take();
        let latest = rx.as_ref().and_then(|rx| {
            let mut latest = None;
            while let Ok(msg) = rx.try_recv() {
                if msg.gen == self.gen {
                    latest = Some(msg.outcome);
                }
            }
            latest
        });
        self.rx = rx;
        if let Some(outcome) = latest {
            match outcome {
                Ok(body) => {
                    self.fault = None;
                    self.last_body = Some(body);
                    self.last_ok = Some(Instant::now());
                    self.ingest_latest(app, historical);
                }
                Err(err) => {
                    self.fault = Some(err.code());
                    self.snapshot.beep = false;
                    self.beep_ready = false;
                    if self.snapshot.contacts.is_empty() {
                        self.snapshot.status = ReceiverStatus::Rejected;
                    }
                }
            }
            return;
        }
        self.hold_picture(app, historical);
    }

    /// Empties the picture when the receiver has been silent for [`STALE_AFTER`].
    /// The failure stays in the status.
    fn expire(&mut self, now: Instant) {
        if self
            .last_ok
            .is_none_or(|at| now.saturating_duration_since(at) <= STALE_AFTER)
        {
            return;
        }
        self.drop_feed();
        self.snapshot = blank(ReceiverStatus::Rejected);
        self.fault.get_or_insert("stale");
        self.beep_ready = false;
    }

    fn hold_picture(&mut self, app: &CometaApp, historical: bool) {
        if historical {
            self.snapshot.historical = true;
            self.snapshot.beep = false;
            self.beep_ready = false;
            return;
        }
        if self.snapshot.historical {
            if self.last_body.is_some() {
                self.ingest_latest(app, false);
            } else {
                self.snapshot.historical = false;
                self.beep_ready = false;
            }
        }
    }

    fn ingest_latest(&mut self, app: &CometaApp, historical: bool) {
        let Some(body) = self.last_body.clone() else {
            return;
        };
        let picture = if historical {
            Picture::Historical
        } else {
            Picture::Live
        };
        let link = link_state(app);
        self.snapshot = self.engine.ingest(&traffic::Input {
            picture,
            body: Some(&body),
            now_s: now_s(),
            own: ownship(app),
            qnh_hpa: None,
            geoid_m: None,
            link,
        });
        self.beep_ready = arm_beep(
            self.snapshot.beep,
            self.snapshot.link_lost || historical || self.snapshot.demo,
            app.settings.alert_sound,
            app.settings.sound_volume,
        );
    }
}

/// Avanza el tráfico sin dejar dos préstamos mutables de `CometaApp`.
pub fn tick(app: &mut CometaApp) {
    let mut traffic = std::mem::take(&mut app.traffic);
    traffic.tick_inner(app);
    if traffic.beep_ready {
        traffic.beep_ready = false;
        let no_height = warns_without_height(&traffic.snapshot);
        let now = Instant::now();
        app.alerts.traffic(now, &app.settings, no_height);
    }
    app.traffic = traffic;
}

fn now_s() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn e2(value: f64) -> i32 {
    if !value.is_finite() {
        return i32::MIN;
    }
    (value * 100.0).round() as i32
}

fn blank(status: ReceiverStatus) -> Snapshot {
    Snapshot {
        status,
        contacts: Vec::new(),
        beep: false,
        historical: false,
        demo: false,
        rank: traffic::AlertRank::Traffic,
        link_lost: false,
        counters: traffic::Counters::default(),
        feed_now_s: None,
    }
}

fn own_position(app: &CometaApp) -> Option<(f64, f64)> {
    crate::minimap::app_location(app).map(|loc| (loc.lat, loc.lon))
}

fn ownship(app: &CometaApp) -> Ownship {
    let (lat, lon) = own_position(app).unwrap_or((f64::NAN, f64::NAN));
    let (alt_m, datum) = match app.snapshot.osd.as_ref() {
        Some(osd) if osd.height_ref == AltitudeReference::Amsl => match osd.amsl_m {
            Some(amsl) => (amsl, AltitudeDatum::Msl),
            None => (osd.height_m, AltitudeDatum::Unknown),
        },
        Some(osd) if osd.height_ref == AltitudeReference::Ellipsoid => {
            (osd.height_m, AltitudeDatum::Geom)
        }
        Some(osd) => (osd.height_m, AltitudeDatum::Unknown),
        None => (0.0, AltitudeDatum::Unknown),
    };
    Ownship {
        lat,
        lon,
        alt_m,
        datum,
        speed_ms: app.snapshot.speed_ms,
        track_deg: app.snapshot.heading_deg,
    }
}

fn link_state(app: &CometaApp) -> LinkState {
    let lost = app
        .snapshot
        .link_age_s
        .is_some_and(|age| age > cometa_core::session::LINK_LOST_TIMEOUT_S)
        || matches!(
            app.snapshot.stage,
            cometa_core::session::Stage::Error | cometa_core::session::Stage::Disconnected
        );
    if lost {
        LinkState::Lost
    } else {
        LinkState::Up
    }
}

fn url_forbidden(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    matches!(
        validate_source(url, true),
        Err(SourceError::EmbeddedKey) | Err(SourceError::Credentials) | Err(SourceError::Forbidden)
    )
}

fn status_text(
    demo: bool,
    enabled: bool,
    status: ReceiverStatus,
    fault: Option<&str>,
) -> &'static str {
    if demo {
        return "Demo · sin red";
    }
    if !enabled || status == ReceiverStatus::Off {
        return "Desactivado";
    }
    if fault == Some("key") {
        return "Sin clave de nube";
    }
    match status {
        ReceiverStatus::Absent | ReceiverStatus::Off => "Receptor ausente",
        ReceiverStatus::Rejected => "Receptor rechazado",
        ReceiverStatus::Live => "Consultando receptor…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::traffic::FixAge;
    use cometa_core::traffic::SourceError;

    fn contact(hex: &str, index: f64, band: Option<Band>) -> Contact {
        Contact {
            hex: hex.into(),
            flight: Some(format!("T{hex}")),
            lat: index * 0.01,
            lon: index * 0.01,
            datum: AltitudeDatum::Unknown,
            datum_mark: "?",
            alt_m: None,
            vertical_m: None,
            on_ground: false,
            mlat: false,
            tisb: false,
            gs_ms: None,
            track_deg: None,
            baro_rate_ms: None,
            seen_s: Some(1.0),
            seen_pos_s: 1.0,
            age: FixAge::Fresh,
            rssi: None,
            kind: None,
            category: None,
            distance_m: Some(index * 100.0),
            band,
            audible: false,
            fixes: 1,
            jumps: 0,
        }
    }

    #[test]
    fn off_demo_and_forbidden_urls_do_not_plan_a_fetch() {
        assert_eq!(
            plan(
                false,
                false,
                "http://127.0.0.1/data/aircraft.json",
                false,
                None,
                false
            ),
            Plan::Idle
        );
        assert_eq!(
            plan(
                true,
                true,
                "http://127.0.0.1/data/aircraft.json",
                true,
                None,
                true
            ),
            Plan::Idle
        );
        assert_eq!(plan(true, false, "", false, None, false), Plan::Absent);
        assert!(matches!(
            plan(
                true,
                false,
                "http://127.0.0.1:8080/data/aircraft.json",
                false,
                None,
                false
            ),
            Plan::Ready { cloud: false, .. }
        ));
        assert_eq!(
            plan(
                true,
                false,
                "https://api.adsb.lol/v2/lat/40.42/-3.70/25",
                false,
                None,
                true
            ),
            Plan::Rejected(SourceError::CloudDisabled.code())
        );
        assert_eq!(
            plan(
                true,
                false,
                "https://api.adsb.lol/v2/lat/40.42/-3.70/25",
                true,
                None,
                false
            ),
            Plan::NoKey
        );
        assert!(matches!(
            plan(
                true,
                false,
                "https://api.adsb.lol/v2/lat/40.42/-3.70/25",
                true,
                Some((40.4, -3.7)),
                true
            ),
            Plan::Ready { cloud: true, .. }
        ));
        assert!(matches!(
            plan(true, false, "", true, Some((40.4168, -3.7038)), true),
            Plan::Ready { cloud: true, .. }
        ));
        assert_eq!(
            plan(
                true,
                false,
                "https://opensky-network.org/api",
                true,
                None,
                true
            ),
            Plan::Rejected(SourceError::Forbidden.code())
        );
        assert_eq!(
            plan(
                true,
                false,
                "http://127.0.0.1/?token=secret",
                true,
                None,
                true
            ),
            Plan::Rejected(SourceError::EmbeddedKey.code())
        );
        assert_eq!(
            plan(true, false, "https://api.adsb.fi/v2", true, None, true),
            Plan::Rejected(SourceError::Forbidden.code())
        );
    }

    #[test]
    fn beep_stays_below_link_loss_and_is_not_wired_to_another_cue() {
        assert!(arm_beep(true, false, true, 0.7));
        assert!(!arm_beep(true, true, true, 0.7));
        assert!(!arm_beep(false, false, true, 0.7));
        assert!(!arm_beep(true, false, false, 0.7));
        assert!(!arm_beep(true, false, true, 0.0));
        let prod = include_str!("traffic.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        assert!(prod.contains("alerts.traffic"));
        assert!(!prod.contains("audio::play"));
        assert!(!prod.contains("audio::dispatch"));
        assert!(!prod.contains("ConfirmAction"));
        assert!(!prod.contains("MANUAL_CONTROL"));
        assert!(!prod.contains("GRN"));
        for banned in ["seguro", "libre", "Fuera", "verde"] {
            assert!(!prod.contains(banned), "{banned}");
        }
    }

    #[test]
    fn symbols_stop_at_forty_and_the_counter_keeps_the_total() {
        let rows: Vec<Contact> = (0..50)
            .map(|i| contact(&format!("aa{i:04x}"), i as f64, Some(Band::Info)))
            .collect();
        let shown = ranked(&rows);
        assert_eq!(rows.len(), 50);
        assert_eq!(shown.len(), MAX_SYMBOLS);
        assert_eq!(shown[0].distance_m, Some(0.0));
        assert_eq!(mark_kind(Some(Band::Info)), "circle");
        assert_eq!(mark_kind(Some(Band::Attention)), "diamond");
        assert_eq!(mark_kind(Some(Band::Near)), "triangle");
        let mut historical = blank(ReceiverStatus::Live);
        historical.historical = true;
        historical.contacts = rows.clone();
        assert!(!overlay_visible(&historical));
        assert!(!overlay_visible(&blank(ReceiverStatus::Off)));
        assert!(!overlay_visible(&blank(ReceiverStatus::Absent)));
        assert!(overlay_visible(&blank(ReceiverStatus::Live)) || rows.is_empty());
    }

    #[test]
    fn key_file_roundtrip_never_enters_settings_or_diagnostics() {
        let dir = std::env::temp_dir().join(format!("cometa-traffic-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(KEY_FILE);
        assert!(read_key(&path).is_none());
        std::fs::write(&path, "pilot-key-1\n").unwrap();
        assert_eq!(read_key(&path).as_deref(), Some("pilot-key-1"));
        std::fs::write(&path, "bad key").unwrap();
        assert!(read_key(&path).is_none());
        let (mut app, _) = crate::app::interaction::isolated_app();
        app.settings.traffic_url = "http://127.0.0.1:9/secret-path".into();
        app.traffic.snapshot = blank(ReceiverStatus::Live);
        app.traffic.snapshot.contacts = vec![contact("abc123", 1.0, Some(Band::Near))];
        let package = app.diagnostic_package();
        assert!(!package.contains("abc123"));
        assert!(!package.contains("secret-path"));
        assert!(!package.contains("pilot-key"));
        assert!(!package.contains("traffic.key"));
        assert!(!package.contains("x-api-key"));
        let report =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/report.rs")).unwrap();
        assert!(!report.contains("adsb"));
        assert!(!report.to_ascii_lowercase().contains("traffic"));
        let csv = cometa_core::telemetry::CSV_HEADER;
        assert!(!csv.to_ascii_lowercase().contains("adsb"));
        assert!(!csv.contains("hex"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn turning_the_layer_off_and_on_asks_again() {
        let (mut app, _) = crate::app::interaction::isolated_app();
        app.settings.traffic_enabled = true;
        tick(&mut app);
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Absent);
        app.settings.traffic_enabled = false;
        tick(&mut app);
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Off);
        app.settings.traffic_enabled = true;
        tick(&mut app);
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Absent);
    }

    #[test]
    fn a_height_that_cannot_be_compared_is_said_in_words() {
        let mut unknown = contact("abc123", 1.0, Some(Band::Near));
        unknown.audible = true;
        assert_eq!(height_label(&unknown), t("altura desconocida"));
        let mut snapshot = demo_snapshot(0.0);
        snapshot.contacts = vec![unknown.clone()];
        assert!(warns_without_height(&snapshot));
        let mut known = unknown;
        known.datum_mark = "msl";
        known.alt_m = Some(700.0);
        known.vertical_m = Some(50.0);
        assert_eq!(height_label(&known), "700 m · msl");
        snapshot.contacts.push(known);
        assert!(!warns_without_height(&snapshot));
    }

    #[test]
    fn contacts_expire_after_twenty_seconds_without_data() {
        let mut traffic = Traffic::default();
        let received = Instant::now();
        traffic.snapshot = demo_snapshot(now_s());
        traffic.last_body = Some("{}".into());
        traffic.last_ok = Some(received);
        traffic.expire(received + Duration::from_secs(19));
        assert!(!traffic.snapshot.contacts.is_empty());
        traffic.expire(received + Duration::from_secs(21));
        assert!(traffic.snapshot.contacts.is_empty());
        assert_eq!(traffic.snapshot.status, ReceiverStatus::Rejected);
        assert_eq!(traffic.fault, Some("stale"));
        assert!(traffic.last_body.is_none());
    }

    #[test]
    fn default_tick_does_not_connect_and_a_local_feed_updates_a_contact() {
        use std::io::{Read, Write};
        use std::sync::atomic::AtomicUsize;
        // Loading and verifying installed models can outlast the mock server.
        let (mut app, _) = crate::app::interaction::isolated_app();
        let hits = Arc::new(AtomicUsize::new(0));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits_thread = hits.clone();
        let body = r#"{"aircraft":[{"hex":"abc123","flight":"IBE1","lat":40.42,"lon":-3.70,"alt_baro":1000,"gs":10,"track":90,"seen_pos":1,"type":"adsb_icao"}]}"#.to_string();
        let server = std::thread::spawn(move || {
            let _ = listener.set_nonblocking(true);
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut sock, _)) => {
                        hits_thread.fetch_add(1, Ordering::Relaxed);
                        let mut buf = [0u8; 2048];
                        let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
                        let _ = sock.read(&mut buf);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = sock.write_all(response.as_bytes());
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        });
        tick(&mut app);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(hits.load(Ordering::Relaxed), 0);
        assert!(app.traffic.cancel.is_none());
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Off);
        app.settings.traffic_enabled = true;
        app.settings.traffic_url = format!("http://127.0.0.1:{}/data/aircraft.json", addr.port());
        let started = Instant::now();
        while app.traffic.snapshot.contacts.is_empty() && started.elapsed() < Duration::from_secs(3)
        {
            tick(&mut app);
            std::thread::sleep(Duration::from_millis(40));
        }
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Live);
        assert_eq!(app.traffic.snapshot.contacts[0].hex, "abc123");
        assert!(hits.load(Ordering::Relaxed) >= 1);
        app.settings.traffic_url.clear();
        app.traffic.finger = None;
        tick(&mut app);
        assert_eq!(app.traffic.snapshot.status, ReceiverStatus::Absent);
        assert!(app.traffic.snapshot.contacts.is_empty());
        assert!(app.traffic.cancel.is_none());
        drop(app);
        let _ = server.join();
    }
}
