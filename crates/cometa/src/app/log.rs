//! The session log and what happened to control and alerts.
use super::*;
use crate::bridge::{slice, Answer, Args, Zone, DONE};
use crate::i18n::text;
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("log", 250, log)],
    command,
    #[cfg(test)]
    scenes: || vec![super::interaction::isolated_app().0],
};

/// The counters; the lines travel only when asked for, and only the new ones.
fn log(app: &mut CometaApp) -> Value {
    json!({
        "last": app.log_seq,
        "cleared": app.panel.cleared,
        "warnings": app.log_counts.0,
        "errors": app.log_counts.1,
        "sending": app.send_diag.is_some(),
    })
}

fn level(level: Level) -> &'static str {
    match level {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error | Level::Crit => "error",
    }
}

fn lines(app: &CometaApp, after: u64) -> Value {
    let lines: Vec<_> = app
        .log_lines
        .iter()
        .filter(|line| line.seq > after)
        .map(|line| {
            json!({
                "seq": line.seq,
                "level": level(line.level),
                "stamp": line.stamp,
                "text": cometa_core::logbuf::redact(&redact_home(&line.text)),
            })
        })
        .collect();
    json!({ "lines": lines })
}

fn history(app: &CometaApp) -> Value {
    let mut events: Vec<(Instant, String, String)> = app.controls.events().collect();
    events.extend(app.alerts.history().map(|(at, label, result, demo)| {
        let kind = text(if demo { "Simulación local" } else { "Sonido" });
        (at, format!("{kind} · {}", text(label)), text(result))
    }));
    events.sort_by_key(|event| event.0);
    let events: Vec<_> = events
        .into_iter()
        .map(|(at, title, detail)| {
            let since = at.saturating_duration_since(app.started).as_secs_f64();
            json!({"at": (since * 10.).round() / 10., "title": title, "detail": detail})
        })
        .collect();
    json!({ "events": events })
}

fn command(app: &mut CometaApp, ctx: &egui::Context, name: &str, args: &Args) -> Answer {
    match name {
        "log.lines" => return Ok(Some(lines(app, args.num("after")? as u64))),
        "log.history" => return Ok(Some(history(app))),
        "log.copy" => app.copy_log(ctx),
        "log.save" => app.save_diagnostics(),
        "log.clear" => {
            app.clear_log();
            app.panel.cleared += 1;
        }
        "log.send" => app.open_send_diagnostics(),
        // Exactly what the issue would carry, to be read before opening it.
        "log.preview" => {
            return Ok(Some(match &app.send_diag {
                Some(dialog) => json!({
                    "text": dialog.preview,
                    "file": dialog.saved_file.as_deref().map(redact_home),
                }),
                None => Value::Null,
            }))
        }
        "log.send.confirm" => app.confirm_send_diagnostics(),
        "log.send.cancel" => app.send_diag = None,
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
mod tests {
    use super::super::interaction::isolated_app;
    use super::*;

    #[test]
    fn the_page_reads_only_new_lines_redacted_and_is_told_when_they_are_cleared() {
        let (mut app, ctx) = isolated_app();
        let ask = |app: &mut CometaApp, name: &str, args: Value| {
            command(app, &ctx, name, &Args::of(args)).unwrap()
        };
        app.controller.log.info("first");
        app.drain_log();
        let after = log(&mut app)["last"].as_u64().unwrap();
        app.controller.log.warn("psk=hunter2hunter2 second");
        app.drain_log();
        let got = ask(&mut app, "log.lines", json!({"after": after})).unwrap();
        let got = got["lines"].as_array().unwrap();
        assert!(got.iter().all(|l| l["seq"].as_u64().unwrap() > after));
        let all = serde_json::to_string(got).unwrap();
        assert!(all.contains("second") && !all.contains("hunter2"), "{all}");
        assert!(log(&mut app)["warnings"].as_u64().unwrap() > 0);
        ask(&mut app, "log.clear", json!({}));
        let now = log(&mut app);
        assert_eq!(
            (now["cleared"].as_u64(), now["warnings"].as_u64()),
            (Some(1), Some(0))
        );
    }

    #[test]
    fn a_diagnostic_is_shown_before_it_goes_and_leaving_the_page_drops_it() {
        let (mut app, ctx) = isolated_app();
        app.menu_open = true;
        app.menu_tab = Tab::Log;
        command(&mut app, &ctx, "log.send", &Args::of(json!({}))).unwrap();
        let shown = command(&mut app, &ctx, "log.preview", &Args::of(json!({})))
            .unwrap()
            .unwrap();
        assert!(shown["text"].as_str().unwrap().contains("logs:"));
        app.menu_open = false;
        app.drain_log();
        assert_eq!(log(&mut app)["sending"], false);
    }
}
