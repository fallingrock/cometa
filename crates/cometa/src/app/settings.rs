//! The settings: each one with its limits, its value and its effect.
use super::*;
use crate::bridge::{slice, Answer, Args, Zone, DONE};
use cometa_core::settings::LIMITS;
use serde_json::{json, Map, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("settings", 250, settings)],
    command,
    #[cfg(test)]
    scenes: || vec![super::interaction::isolated_app().0],
};

/// What any page may change by its key. The rest have rules of their own, or do
/// more than change a value, and go through their own commands.
const PLAIN: [&str; 35] = [
    "gain",
    "expo",
    "deadzone",
    "hover_throttle",
    "mode",
    "invert_throttle",
    "invert_yaw",
    "invert_pitch",
    "invert_roll",
    "batt_land_soc",
    "geofence_alt_m",
    "geofence_dist_m",
    "geofence_land",
    "gps_takeoff_min",
    "gps_stable_s",
    "alert_sound",
    "sound_volume",
    "hud",
    "video_fill",
    "fast_render",
    "capture_link",
    "reduced_motion",
    "ui_zoom",
    "check_updates",
    "detect_conf",
    "detect_mode",
    "detect_sound",
    "detect_vibration",
    "enaire_show",
    "enaire_aero",
    "enaire_urbano",
    "enaire_infra",
    "weather_enabled",
    "weather_block_takeoff",
    "traffic_enabled",
];

fn settings(app: &mut CometaApp) -> Value {
    let all = serde_json::to_value(&app.settings).unwrap_or_default();
    let values: Map<_, _> = PLAIN
        .iter()
        .map(|key| ((*key).to_owned(), all[key].clone()))
        .collect();
    let limits: Map<_, _> = LIMITS
        .iter()
        .map(|(key, limits)| ((*key).to_owned(), json!(limits)))
        .collect();
    json!({"values": values, "limits": limits})
}

fn command(app: &mut CometaApp, _ctx: &egui::Context, name: &str, args: &Args) -> Answer {
    match name {
        "settings.set" => {
            let key = args.str("key")?;
            let plain = PLAIN.contains(&key);
            let next = app.settings.with(key, args.get("value")?);
            let next = next.filter(|_| plain).ok_or(key)?;
            app.edit_settings(|settings| *settings = next);
        }
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
mod tests {
    use super::super::interaction::isolated_app;
    use super::*;

    #[test]
    fn a_page_changes_plain_settings_and_nothing_else() {
        let (mut app, ctx) = isolated_app();
        let mut set = |key: &str, value: Value| {
            let args = Args::of(json!({"key": key, "value": value}));
            let answer = command(&mut app, &ctx, "settings.set", &args);
            (answer.is_ok(), app.settings.clone())
        };
        let (ok, now) = set("geofence_alt_m", json!(500));
        assert!(ok && now.geofence_alt_m == 120., "inside its limits");
        assert!(set("detect_mode", json!("Census")).0);
        // Each of these has its own rules: consent, ground, or a connection.
        for (key, value) in [
            ("allow_no_gps_flight", json!(true)),
            ("input_source", json!("keyboard")),
            ("detect", json!(true)),
            ("cloud_api_base", json!("https://example.org")),
            ("gain", json!("fast")),
        ] {
            let before = app.settings.clone();
            let args = Args::of(json!({"key": key, "value": value}));
            assert!(command(&mut app, &ctx, "settings.set", &args).is_err());
            let same = serde_json::to_value(&app.settings).unwrap()
                == serde_json::to_value(&before).unwrap();
            assert!(same, "{key}");
        }
        let shown = settings(&mut app);
        for key in PLAIN {
            assert!(!shown["values"][key].is_null(), "{key}");
        }
    }
}
