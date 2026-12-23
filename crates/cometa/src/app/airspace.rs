//! Drone zones, other aircraft, weather and where the pilot is, for the maps
//! and their settings.
use super::*;
use crate::bridge::{slice, tone, Answer, Args, Zone, DONE};
use crate::i18n::{fill, text};
use crate::traffic;
use cometa_core::enaire::{Layer, DRONES_PAGE};
use cometa_core::traffic::{Band, ReceiverStatus};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[
        slice("airspace", 500, airspace),
        slice("traffic", 500, aircraft),
    ],
    command,
    #[cfg(test)]
    scenes,
};

/// Older than this, the zones are worth downloading again.
pub(crate) const ZONES_OLD_DAYS: i64 = 30;

fn zones(app: &CometaApp) -> Value {
    let enaire = &app.missions.map.enaire;
    let data = enaire.data.as_deref();
    let today = chrono::Utc::now().date_naive();
    let day = |stamp: &str| stamp.get(..10).map(str::to_owned).filter(|d| !d.is_empty());
    let age = data.and_then(|data| data.layer_age_days(today));
    json!({
        "loading": enaire.loading(),
        "updating": enaire.updating(),
        "error": (!enaire.error.is_empty()).then(|| text(&enaire.error)),
        "data": data.map(|data| json!({
            "updated": day(&data.updated),
            "downloaded": day(&data.downloaded),
            "days": age,
            "old": age.is_some_and(|days| days > ZONES_OLD_DAYS),
            "counts": Layer::ALL.map(|layer| data.count(layer)),
            "discarded": data.discarded,
        })),
        "overlay": enaire.overlay.as_ref().map(|name| format!("airspace/{name}")),
    })
}

fn pilot(app: &CometaApp) -> Value {
    let tracker = &app.tracker;
    let fix = tracker.pilot_fix();
    let status = tracker.pilot.status();
    json!({
        "fix": fix.map(|fix| text(fix.label())),
        "status": if status.is_empty() { text("Buscando") } else { text(status) },
        "searching": tracker.searching(),
        "port": app.settings.pilot_gnss_port,
        "windows": app.settings.pilot_windows_location,
        "ip": app.settings.pilot_ip_location,
        // Probing opens serial ports: never with something of the drone on them.
        "canSearch": !app.update_blocked(),
    })
}

fn weather(app: &CometaApp) -> Value {
    let demo = app.demo.is_some();
    let place = crate::minimap::app_location(app);
    let on = app.settings.weather_enabled && !demo;
    let missing = app.weather.data.is_none();
    json!({
        "demo": demo,
        "wind": crate::weather::wind(app),
        "loading": on && app.weather.loading,
        "error": app.weather.error.as_ref().filter(|_| on && missing).map(text),
        "place": place.as_ref().map(|place| text(&place.label)),
        "located": place.is_some(),
        "neo": crate::weather::neo_profile(app),
    })
}

/// What the receiver is doing, in words.
fn receiver(app: &CometaApp) -> (String, Tone) {
    let feed = &app.traffic;
    if app.demo.is_some() {
        return (text("Aviones simulados, sin red"), Tone::Info);
    }
    if !app.settings.traffic_enabled {
        return (text("Desactivado"), Tone::Quiet);
    }
    let (words, level) = match (feed.snapshot.status, feed.fault()) {
        (_, Some("key")) => ("Falta la clave de la nube", Tone::Warn),
        (ReceiverStatus::Rejected, Some("stale")) => {
            ("El receptor ha dejado de enviar", Tone::Warn)
        }
        (
            ReceiverStatus::Rejected,
            Some("connect" | "timeout" | "status" | "body" | "oversize"),
        ) => ("El receptor no responde", Tone::Warn),
        (ReceiverStatus::Rejected, _) => ("Esa dirección no se admite", Tone::Warn),
        (ReceiverStatus::Live, Some(_)) => ("El receptor no responde", Tone::Warn),
        (ReceiverStatus::Live, None) if crate::minimap::here(app).is_none() => (
            "Recibe aviones, pero no avisa: falta la posición del dron",
            Tone::Warn,
        ),
        (ReceiverStatus::Live, None) => {
            let count = feed.snapshot.contacts.len();
            return (fill("Recibiendo: ~ aviones", &[&count]), Tone::Info);
        }
        _ if app.settings.traffic_url.trim().is_empty() && !app.settings.traffic_cloud => (
            "Sin receptor: escribe su dirección o usa la nube",
            Tone::Quiet,
        ),
        _ if app.settings.traffic_url.trim().is_empty()
            && crate::minimap::app_location(app).is_none() =>
        {
            (
                "Falta una posición: elige cómo obtenerla arriba",
                Tone::Warn,
            )
        }
        _ => ("Esperando al receptor", Tone::Quiet),
    };
    (text(words), level)
}

fn feed(app: &mut CometaApp) -> Value {
    let has_key = *app.traffic.key_there.get_or_insert_with(|| {
        traffic::read_key(&cometa_core::cred::config_dir().join(traffic::KEY_FILE)).is_some()
    });
    let (words, level) = receiver(app);
    json!({
        "demo": app.demo.is_some(),
        "status": {"text": words, "tone": tone(level)},
        "url": app.settings.traffic_url,
        "cloud": app.settings.traffic_cloud,
        // Only whether there is one: the key itself never leaves its file.
        "hasKey": has_key,
    })
}

fn airspace(app: &mut CometaApp) -> Value {
    let traffic = feed(app);
    let app = &*app;
    json!({
        "zones": zones(app),
        "pilot": pilot(app),
        "weather": weather(app),
        "traffic": traffic,
    })
}

/// Height of another aircraft against the drone, never guessed.
fn relative(contact: &cometa_core::traffic::Contact) -> String {
    match contact.vertical_m {
        _ if contact.on_ground => text("en tierra"),
        Some(m) if m.is_finite() => {
            let sign = if m < 0. { '−' } else { '+' };
            format!("{sign}{:.0} m", m.abs())
        }
        _ => text("altura desconocida"),
    }
}

/// The other aircraft on the map, or nothing when there is no current picture.
fn aircraft(app: &mut CometaApp) -> Value {
    let snapshot = &app.traffic.snapshot;
    let wanted = app.settings.traffic_enabled || app.demo.is_some();
    if !wanted || !traffic::overlay_visible(snapshot) {
        return Value::Null;
    }
    let seen: Vec<Value> = traffic::ranked(&snapshot.contacts)
        .into_iter()
        .filter(|c| c.lat.abs() <= 90. && c.lon.abs() <= 180.)
        .map(|c| {
            let name = c.flight.as_deref().filter(|name| !name.trim().is_empty());
            json!({
                "id": c.hex,
                "at": [c.lon, c.lat],
                "turn": c.track_deg,
                "name": name.unwrap_or(&c.hex),
                "height": relative(c),
                "distance": c.distance_m.map(crate::minimap::distance),
                "near": matches!(c.band, Some(Band::Near | Band::Attention)),
            })
        })
        .collect();
    json!({"seen": seen, "total": snapshot.contacts.len()})
}

fn command(app: &mut CometaApp, name: &str, args: &Args) -> Answer {
    match name {
        "airspace.update" => app.missions.map.enaire.start_update(),
        "airspace.site" => {
            open_url(DRONES_PAGE);
        }
        "pilot.set" => {
            let on = args.bool("on")?;
            match args.str("key")? {
                "windows" => app.edit_settings(|s| s.pilot_windows_location = on),
                "ip" => app.edit_settings(|s| s.pilot_ip_location = on),
                _ => return Err("key".into()),
            }
            app.tracker.restart(&app.settings);
        }
        "pilot.find" => {
            if app.update_blocked() {
                app.toast(
                    text("Desconecta el dron para buscar el receptor"),
                    Tone::Warn,
                );
            } else {
                let skip = vec![app.settings.betaflight_serial.clone()];
                app.tracker.find_receiver(skip);
            }
        }
        "pilot.auto" => {
            app.edit_settings(|s| s.pilot_gnss_port.clear());
            app.tracker.restart(&app.settings);
        }
        "traffic.url" => {
            let url = args.str("url")?.trim().to_owned();
            if url.len() > 512 || traffic::url_forbidden(&url) {
                return Ok(Some(json!({"refused": true})));
            }
            app.edit_settings(|s| s.traffic_url = url);
        }
        "traffic.cloud" => {
            let on = args.bool("on")?;
            app.edit_settings(|s| s.traffic_cloud = on);
        }
        "traffic.key" => {
            let key = args.str("key")?.trim();
            let path = cometa_core::cred::config_dir().join(traffic::KEY_FILE);
            let saved = if key.is_empty() {
                std::fs::remove_file(&path).or_else(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => Ok(()),
                    _ => Err(e),
                })
            } else if !cometa_core::traffic::cloud_key_usable(key) {
                return Ok(Some(json!({"refused": true})));
            } else {
                cometa_core::cred::atomic_write_text(&path, key)
            };
            app.traffic.key_there = None;
            if saved.is_err() {
                app.toast(text("No se pudo guardar la clave"), Tone::Danger);
            }
        }
        "weather.refresh" => app.weather.request_refresh(),
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    use cometa_core::enaire::Dataset;
    let quiet = super::interaction::isolated_app();
    let mut full = super::interaction::isolated_app();
    full.toggle_demo();
    crate::traffic::tick(&mut full);
    crate::weather::tick(&mut full);
    let mut data = Dataset::default();
    data.downloaded.push_str("2026-01-01T00:00:00Z");
    data.updated.push_str("2026-01-01");
    full.missions.map.enaire.data = Some(Arc::new(data));
    full.missions.map.enaire.overlay = Some("abc.json".into());
    full.missions.map.enaire.error = "No se pudieron descargar las zonas".into();
    vec![quiet, full]
}

#[cfg(test)]
mod tests {
    use super::super::interaction::isolated_app;
    use super::*;

    fn run(app: &mut CometaApp, name: &str, args: Value) -> Value {
        command(app, name, &Args::of(args))
            .expect(name)
            .expect(name)
    }

    #[test]
    fn a_forbidden_receiver_or_key_is_refused_and_never_stored() {
        let mut app = isolated_app();
        for url in [
            "https://opensky-network.org/api/states/all",
            "http://user:secret@192.168.1.4/data.json",
        ] {
            let answer = run(&mut app, "traffic.url", json!({"url": url}));
            assert_eq!(answer["refused"], true, "{url}");
            assert!(app.settings.traffic_url.is_empty());
        }
        run(
            &mut app,
            "traffic.url",
            json!({"url": "http://127.0.0.1:8080/a.json"}),
        );
        assert_eq!(app.settings.traffic_url, "http://127.0.0.1:8080/a.json");

        let secret = "k".repeat(32);
        run(&mut app, "traffic.key", json!({"key": secret}));
        let slices = airspace(&mut app).to_string();
        assert!(!slices.contains(&secret));
        assert!(airspace(&mut app)["traffic"]["hasKey"].as_bool().unwrap());
        assert!(!serde_json::to_string(&app.settings)
            .unwrap()
            .contains(&secret));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = cometa_core::cred::config_dir().join(traffic::KEY_FILE);
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        run(&mut app, "traffic.key", json!({"key": ""}));
        assert!(!airspace(&mut app)["traffic"]["hasKey"].as_bool().unwrap());
    }

    #[test]
    fn the_cloud_says_that_it_needs_a_position() {
        let mut app = isolated_app();
        app.settings.traffic_enabled = true;
        app.settings.traffic_cloud = true;
        assert_eq!(receiver(&app).1, Tone::Warn);
        app.settings.traffic_url = "http://127.0.0.1:8080/a.json".into();
        assert_eq!(receiver(&app).1, Tone::Quiet, "a receiver needs none");
    }

    #[test]
    fn aircraft_with_nowhere_to_measure_from_give_no_warning_and_it_is_said() {
        let mut app = isolated_app();
        app.settings.traffic_enabled = true;
        app.settings.traffic_url = "http://127.0.0.1:8080/a.json".into();
        app.traffic.snapshot.status = ReceiverStatus::Live;
        let (said, tone) = receiver(&app);
        assert!(said.starts_with("Recibe aviones, pero no avisa"), "{said}");
        assert_eq!(tone, Tone::Warn);
        app.snapshot = cometa_core::demo::demo_snapshot();
        assert!(receiver(&app).0.starts_with("Recibiendo"));
    }

    // What the old map overlay test guarded: the words about each aircraft.
    #[test]
    fn traffic_shows_only_when_asked_for_and_never_makes_up_a_height() {
        let mut app = isolated_app();
        assert_eq!(aircraft(&mut app), Value::Null);
        app.toggle_demo();
        crate::traffic::tick(&mut app);
        let shown = aircraft(&mut app);
        let seen = shown["seen"].as_array().unwrap();
        assert!(!seen.is_empty() && seen.len() <= crate::traffic::MAX_SYMBOLS);
        let mut contact = app.traffic.snapshot.contacts[0].clone();
        contact.on_ground = false;
        contact.vertical_m = None;
        assert_eq!(relative(&contact), text("altura desconocida"));
        contact.vertical_m = Some(-80.4);
        assert_eq!(relative(&contact), "−80 m");
    }

    #[test]
    fn zones_without_data_say_so_and_old_data_is_said_to_be_old() {
        let mut app = isolated_app();
        app.missions.map.enaire.data = None;
        assert_eq!(zones(&app)["data"], Value::Null);
        assert_eq!(zones(&app)["overlay"], Value::Null);
        let mut data = cometa_core::enaire::Dataset::default();
        data.downloaded.push_str("2020-01-01");
        app.missions.map.enaire.data = Some(Arc::new(data));
        assert_eq!(zones(&app)["data"]["old"], true);
        assert_eq!(zones(&app)["data"]["downloaded"], "2020-01-01");
    }
}
