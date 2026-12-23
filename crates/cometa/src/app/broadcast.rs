//! Live streaming to a program on this computer.
use super::*;
use crate::bridge::{slice, Answer, Args, Zone, DONE};
use crate::stream::{Step, RATES, RECEIVER};
use cometa_core::emit::{Engine, Phase};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("stream", 200, stream)],
    command,
    #[cfg(test)]
    scenes,
};

/// Where the publisher is, in the few states the pilot can act on.
fn link(app: &CometaApp) -> Option<&'static str> {
    Some(match app.stream.emit_phase()? {
        Phase::Idle | Phase::Preparing => "connecting",
        Phase::Retrying | Phase::Cut => "retrying",
        // Without an encoder the core only rehearses: nothing reaches anyone.
        _ if app.stream.engine() == Some(Engine::Rehearsal) => "no_encoder",
        _ => "sending",
    })
}

fn stream(app: &mut CometaApp) -> Value {
    let stream = &app.stream;
    let step = stream.step();
    let (name, error) = match step {
        Step::Edit => ("edit", None),
        Step::Ready => ("ready", None),
        Step::Failed(why) => ("failed", Some(t(why))),
        Step::Live => ("live", None),
        Step::Interrupted => ("interrupted", None),
        Step::Confirm { .. } => ("confirm", None),
        Step::Finished => ("finished", None),
    };
    let metrics = stream.emit_metrics().map(|m| {
        let why = match m.drop_reason {
            "invalid_frame" => Some(t("la imagen no es válida")),
            "queue_full" => Some(t("este equipo o el programa que recibe van justos")),
            "queue_busy" => Some(t("este equipo está ocupado")),
            _ => None,
        };
        json!({
            "kbps": m.bitrate_bps / 1000,
            "fps": m.fps.round(),
            "retries": m.retries,
            "dropped": m.dropped,
            "invalid": m.dropped_invalid,
            "why": why,
        })
    });
    let demo = app.demo.is_some();
    json!({
        "step": name,
        "interrupted": stream.interrupted(),
        "rehearsal": demo,
        "error": error,
        "server": stream.server().unwrap_or(RECEIVER),
        "keySet": stream.has_key(),
        "overlay": stream.overlay,
        "size": stream.size,
        "rate": stream.rate,
        "rates": RATES,
        "elapsed": stream.elapsed().as_secs(),
        "cuts": stream.cuts(),
        "flying": app.maybe_flying(),
        "video": demo || app.video_live,
        "link": link(app),
        "metrics": metrics,
    })
}

fn choice(args: &Args, of: usize) -> Result<usize, String> {
    let to = args.num("to")?;
    (to >= 0.0 && to.fract() == 0.0 && (to as usize) < of)
        .then_some(to as usize)
        .ok_or("to".into())
}

fn command(app: &mut CometaApp, name: &str, args: &Args) -> Answer {
    let demo = app.demo.is_some();
    // Quality cannot change under a publisher that is already running.
    let idle = !app.stream.live() && !app.stream.interrupted();
    match name {
        "stream.overlay" => {
            let on = args.bool("on")?;
            if idle {
                app.stream.overlay = on;
            }
        }
        "stream.size" => {
            let size = choice(args, 3)?;
            if idle {
                app.stream.size = size;
            }
        }
        "stream.rate" => {
            let rate = choice(args, RATES.len())?;
            if idle {
                app.stream.rate = rate;
            }
        }
        "stream.review" => {
            let (server, key) = (args.str("server")?, args.str("key")?);
            app.stream.review(server, key, demo);
        }
        "stream.edit" => app.stream.edit(),
        "stream.start" => app.stream.begin(demo),
        "stream.cut" => app.stream.interrupt(Instant::now()),
        "stream.stop" => app.stream.ask_stop(),
        "stream.confirm" => app.stream.confirm(args.bool("end")?),
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    let at = |step| {
        let mut app = super::interaction::isolated_app();
        app.stream = crate::stream::Stream::at(step);
        app
    };
    // It takes the call and never answers: the link says the same for two seconds,
    // and this one is looked at first.
    let deaf = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("rtmp://{}/live", deaf.local_addr().unwrap());
    std::mem::forget(deaf);
    let mut publishing = at(Step::Ready);
    publishing.stream.review(&server, "testkey", false);
    publishing.stream.begin(false);
    vec![publishing, at(Step::Edit), at(Step::Failed("x"))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::interaction::demo_app;

    fn ask(app: &mut CometaApp, name: &str, args: Value) {
        assert!(command(app, name, &Args::of(args)).unwrap().is_some());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_commands_drive_the_local_rehearsal() {
        let (mut app, dir) = demo_app("broadcast");
        app.show_settings(menu::SettingsPage::Stream);
        let step = |app: &mut CometaApp| stream(app)["step"].as_str().unwrap().to_owned();
        ask(&mut app, "stream.start", json!({}));
        assert_eq!(step(&mut app), "edit", "nothing starts without a review");
        ask(&mut app, "stream.size", json!({"to": 1}));
        ask(
            &mut app,
            "stream.review",
            json!({"server": RECEIVER, "key": "typed-secret"}),
        );
        assert_eq!(step(&mut app), "ready");
        let seen = stream(&mut app);
        assert!(seen["keySet"] == true && !seen.to_string().contains("typed-secret"));
        ask(&mut app, "stream.start", json!({}));
        assert_eq!(step(&mut app), "live");
        assert!(
            app.stream.emit_phase().is_none(),
            "a rehearsal opens nothing"
        );
        assert!(!app.snapshot.recording);
        ask(&mut app, "stream.size", json!({"to": 2}));
        assert_eq!(app.stream.size, 1);
        ask(&mut app, "stream.cut", json!({}));
        assert_eq!(step(&mut app), "interrupted");
        ask(&mut app, "stream.start", json!({}));
        assert_eq!(step(&mut app), "live");
        ask(&mut app, "stream.confirm", json!({"end": true}));
        assert_eq!(step(&mut app), "live", "there is no question to answer yet");
        ask(&mut app, "stream.stop", json!({}));
        ask(&mut app, "stream.stop", json!({}));
        assert_eq!(step(&mut app), "confirm", "asking twice does not stop");
        ask(&mut app, "stream.confirm", json!({"end": false}));
        assert_eq!(step(&mut app), "live");
        ask(&mut app, "stream.stop", json!({}));
        ask(&mut app, "stream.confirm", json!({"end": true}));
        assert_eq!(step(&mut app), "finished");
        ask(&mut app, "stream.edit", json!({}));
        assert_eq!(step(&mut app), "edit");
        assert!(command(&mut app, "stream.rate", &Args::of(json!({"to": 9}))).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
