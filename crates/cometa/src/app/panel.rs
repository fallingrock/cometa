//! The web panel on the local network and the link with the cloud.
use super::*;
use crate::bridge::{slice, Answer, Args, Zone, DONE};
use crate::web_panel::ui::open_external;
use cometa_core::settings::WebPanelScope;
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("links", 500, links)],
    command,
    #[cfg(test)]
    scenes,
};

/// Ports under 1024 need permissions the app does not have.
const PORTS: std::ops::RangeInclusive<u16> = 1024..=65535;
/// A device seen this recently is taken to be connected.
const CONNECTED_S: u64 = 120;

fn panel(app: &CometaApp) -> Value {
    let settings = &app.settings;
    let on = settings.web_panel_enabled;
    let url = app.web_panel.display_url().filter(|_| on);
    let error = app.web_panel.last_error().filter(|_| on);
    let state = if !on {
        "off"
    } else if app.web_panel.starting() {
        "starting"
    } else if error.is_some() {
        "error"
    } else if url.is_some() {
        "active"
    } else {
        "starting"
    };
    let now = chrono::Utc::now().timestamp().max(0) as u64;
    let devices: Vec<Value> = app
        .web_panel
        .devices()
        .into_iter()
        .map(|d| {
            let age = now.saturating_sub(d.last_seen);
            json!({
                "id": d.id,
                "name": d.name,
                // Whole minutes: the list must not change every second.
                "minutes": age / 60,
                "connected": age < CONNECTED_S,
            })
        })
        .collect();
    json!({
        "on": on,
        "scope": settings.web_panel_scope.code(),
        "port": settings.web_panel_port,
        "state": state,
        "error": error.map(crate::i18n::text),
        "url": url,
        "devices": devices,
    })
}

fn cloud(app: &CometaApp) -> Value {
    let cloud = &app.cloud_panel;
    let settings = &app.settings;
    let account = cloud.account();
    let state = if cloud.login_active() {
        "waiting"
    } else if account.is_some() {
        "linked"
    } else {
        "unlinked"
    };
    let quota = cloud.quota();
    let status = cloud.status();
    json!({
        "on": settings.cloud_sync_enabled,
        "state": state,
        "codeReady": cloud.login_info().is_some(),
        "account": account.map(|a| if a.email.is_empty() { &a.name } else { &a.email }),
        "quota": (quota.limit > 0).then(|| json!({
            "used": quota.used,
            "total": quota.limit,
            "warn": quota.used as f64 >= quota.limit as f64 * 0.9,
        })),
        "syncing": cloud.sync_active(),
        "status": (!status.is_empty()).then(|| crate::i18n::text(status)),
        "error": cloud.error().map(crate::i18n::text),
        "syncedAgo": cloud.last_sync_age().map(|s| s / 60),
        "retryIn": cloud.retry_in().filter(|_| settings.cloud_auto_sync),
        "paused": cloud.paused(),
        "skipped": cloud.skipped(),
        "auto": settings.cloud_auto_sync,
        "videos": settings.cloud_include_videos,
        "photos": settings.cloud_include_photos,
        "sightings": settings.cloud_include_sightings,
        "live": settings.cloud_live,
    })
}

fn links(app: &mut CometaApp) -> Value {
    json!({ "panel": panel(app), "cloud": cloud(app) })
}

/// The pairing code and its QR: only on request, never part of a slice.
fn pairing(app: &CometaApp) -> Value {
    let (Some(code), Some(url)) = (app.web_panel.pairing_code(), app.web_panel.pairing_url())
    else {
        return Value::Null;
    };
    let Ok(qr) = qrcode::QrCode::with_error_correction_level(url.as_bytes(), qrcode::EcLevel::M)
    else {
        return Value::Null;
    };
    let size = qr.width();
    let path: String = qr
        .to_colors()
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == qrcode::Color::Dark)
        .map(|(i, _)| format!("M{} {}h1v1h-1z", i % size, i / size))
        .collect();
    json!({
        "code": format!("{} {}", &code[..3], &code[3..]),
        "size": size,
        "path": path,
    })
}

fn command(app: &mut CometaApp, _ctx: &egui::Context, name: &str, args: &Args) -> Answer {
    match name {
        "links.panel" => {
            let on = args.bool("on")?;
            app.edit_settings(|s| s.web_panel_enabled = on);
            app.web_panel.sync(&app.settings);
        }
        "links.scope" => {
            let scope = match args.str("to")? {
                "local" => WebPanelScope::Local,
                "lan" => WebPanelScope::Lan,
                "tailscale" => WebPanelScope::Tailscale,
                _ => return Err("to".into()),
            };
            app.edit_settings(|s| s.web_panel_scope = scope);
            app.web_panel.sync(&app.settings);
        }
        "links.port" => {
            let port = args.num("port")?;
            if port.fract() != 0.0
                || port < f64::from(*PORTS.start())
                || port > f64::from(*PORTS.end())
            {
                return Ok(Some(json!({
                    "error": t("El puerto tiene que estar entre 1024 y 65535.")
                })));
            }
            app.edit_settings(|s| s.web_panel_port = port as u16);
            return Ok(Some(json!({ "error": null })));
        }
        "links.open" => {
            if let Some(url) = app.web_panel.display_url() {
                open_external(&url);
            }
        }
        "links.copy" => {
            if let Some(url) = app.web_panel.display_url() {
                if crate::clipboard::copy_text(&url) {
                    app.toast(t("Enlace copiado"), Tone::Ok);
                } else {
                    app.toast(t("No se pudo copiar el enlace"), Tone::Warn);
                }
            }
        }
        "links.pairing" => return Ok(Some(pairing(app))),
        "links.revoke" => app.web_panel.revoke(args.str("id")?),
        "cloud.on" => {
            let on = args.bool("on")?;
            app.edit_settings(|s| s.cloud_sync_enabled = on);
            if !on {
                app.cloud_panel.cancel_sync();
            }
            app.cloud_panel.resume();
        }
        "cloud.option" => {
            let on = args.bool("on")?;
            match args.str("key")? {
                "auto" => {
                    app.edit_settings(|s| s.cloud_auto_sync = on);
                    if on {
                        app.cloud_panel.resume();
                    }
                }
                "videos" => app.edit_settings(|s| s.cloud_include_videos = on),
                "photos" => app.edit_settings(|s| s.cloud_include_photos = on),
                "sightings" => app.edit_settings(|s| s.cloud_include_sightings = on),
                "live" => app.edit_settings(|s| s.cloud_live = on),
                _ => return Err("key".into()),
            }
        }
        "cloud.login" => {
            let base = app.settings.cloud_api_base.clone();
            app.cloud_panel.start_login(&base);
        }
        "cloud.cancel_login" => app.cloud_panel.cancel_login(),
        "cloud.code" => {
            return Ok(Some(app.cloud_panel.login_info().map_or(
                Value::Null,
                |start| json!({ "code": start.user_code, "url": start.verification_uri }),
            )))
        }
        "cloud.authorize" => {
            if let Some(start) = app.cloud_panel.login_info() {
                open_external(&start.verification_uri);
            }
        }
        "cloud.sync" => {
            let settings = app.settings.clone();
            app.cloud_panel.start_sync(&settings, false);
        }
        "cloud.cancel_sync" => app.cloud_panel.pause(),
        "cloud.open" => {
            if let Some(account) = app.cloud_panel.account() {
                open_external(&account.api_base);
            }
        }
        "cloud.unlink" => app.cloud_panel.unlink(),
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    let plain = super::interaction::isolated_app().0;
    let mut full = super::interaction::isolated_app().0;
    full.settings.web_panel_enabled = true;
    full.settings.web_panel_port = 0;
    full.web_panel.sync(&full.settings);
    full.web_panel.pretend_device("a", "Phone", 0);
    full.cloud_panel
        .pretend_linked(95 * 1024 * 1024, 100 * 1024 * 1024);
    let mut broken = super::interaction::isolated_app().0;
    broken.settings.web_panel_enabled = true;
    broken.settings.web_panel_port = 1;
    broken.web_panel.sync(&broken.settings);
    vec![plain, full, broken]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::demo_app;

    fn ask(app: &mut CometaApp, ctx: &egui::Context, name: &str, args: Value) -> Value {
        command(app, ctx, name, &Args::of(args))
            .unwrap()
            .unwrap_or_else(|| panic!("{name} is not of this zone"))
    }

    #[test]
    fn an_out_of_range_port_is_refused_instead_of_replaced() {
        let (mut app, ctx, dir) = demo_app("links-port");
        for port in [80, 70000] {
            let answer = ask(&mut app, &ctx, "links.port", json!({"port": port}));
            assert!(answer["error"].is_string());
            assert_eq!(app.settings.web_panel_port, 8090);
        }
        let answer = ask(&mut app, &ctx, "links.port", json!({"port": 9000}));
        assert!(answer["error"].is_null());
        assert_eq!(app.settings.web_panel_port, 9000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn codes_and_tokens_are_never_in_the_slice() {
        let (mut app, ctx, dir) = demo_app("links-secrets");
        app.settings.web_panel_port = 0;
        app.settings.web_panel_scope = WebPanelScope::Local;
        ask(&mut app, &ctx, "links.panel", json!({"on": true}));
        app.cloud_panel.pretend_linked(1, 2);
        let seen = links(&mut app).to_string();
        assert!(!seen.contains("secret-token"), "{seen}");
        assert!(!seen.contains("code\":"), "{seen}");
        // Only for this computer: there is nothing to pair.
        assert!(ask(&mut app, &ctx, "links.pairing", json!({})).is_null());
        assert_eq!(links(&mut app)["panel"]["state"], "active");
        ask(&mut app, &ctx, "links.panel", json!({"on": false}));
        assert_eq!(links(&mut app)["panel"]["state"], "off");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_live_card_needs_its_own_consent() {
        let (mut app, ctx, dir) = demo_app("links-live");
        app.cloud_panel.pretend_linked(1, 2);
        ask(&mut app, &ctx, "cloud.on", json!({"on": true}));
        assert!(!app.cloud_panel.live_due(&app.settings));
        ask(
            &mut app,
            &ctx,
            "cloud.option",
            json!({"key": "live", "on": true}),
        );
        assert!(app.cloud_panel.live_due(&app.settings));
        let _ = std::fs::remove_dir_all(dir);
    }
}
