//! The page of the USB bench: what the flight controller says, its guided tests,
//! its recorded flights and its report. Cometa only reads. The dry run of the
//! pad for an ELRS radio lives here too: neither of them sends anything.
use super::*;
use crate::bridge::{act, slice, tone, Answer, Args, Zone, DONE};
use crate::i18n::{fill, text};
use cometa_core::bench::{
    self, blackbox::DownloadError, failsafe::FailsafeStep, firmware, proto, AxisStep,
    AxisStepOutcome, AxisTestPhase, BenchState, BlackboxState, Check, Estado, FirmwareCheckState,
    Phase, Reading, METEOR75_PRO,
};
use cometa_core::drivers::crsf::pilot_axes;
use cometa_core::sticks::{XINPUT_LEFT_SHOULDER, XINPUT_RIGHT_SHOULDER};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("bench", 60, bench), slice("sticks", 50, sticks)],
    command,
    #[cfg(all(test, debug_assertions))]
    scenes: tests::scenes,
    #[cfg(all(test, not(debug_assertions)))]
    scenes: Vec::new,
};

/// Keeps the guided checks going, whatever is on screen.
pub(super) fn tick(app: &mut CometaApp) {
    // Never next to a flight: the port and the pad belong to it.
    if (format::in_link(app.snapshot.stage) || app.demo.is_some()) && app.banco.active() {
        app.banco.disconnect();
        app.toast(
            text("Banco USB cerrado · Hay una sesión de vuelo"),
            Tone::Warn,
        );
    }
    if !app.banco.active() {
        app.banco.failsafe.reset();
        app.banco.board = None;
        app.banco.yaw0 = None;
        return;
    }
    let state = app.banco.state();
    let checked = app.banco.firmware.state();
    if state.reading.firmware_check != checked {
        app.banco.bench.set_firmware_check(checked);
    }
    let step = app.banco.failsafe.step;
    if state.phase == Phase::Live {
        // Another board on the same cable starts from nothing.
        if app.banco.board != state.reading.uid_hash {
            if app.banco.board.is_some() {
                app.banco.failsafe.reset();
                app.banco.yaw0 = None;
            }
            app.banco.board = state.reading.uid_hash.clone();
        }
        if app.banco.yaw0.is_none() {
            app.banco.yaw0 = state.reading.attitude.map(|a| a.yaw_deg);
        }
        app.banco.failsafe.observe(&state.reading);
        if let Some(at) = failsafe_index(app.banco.failsafe.step) {
            app.banco.failsafe_at = at;
        }
    } else if failsafe_index(step).is_some_and(|at| at < 4) {
        // An empty reading looks like a transmitter switched off: it must not pass.
        app.banco.failsafe.step = FailsafeStep::Failed;
        app.banco.failsafe.detail = "Se perdió la conexión con la placa: repite la prueba.".into();
    }
}

/// Which of the four steps of the failsafe check is going on; 4 once passed.
fn failsafe_index(step: FailsafeStep) -> Option<usize> {
    match step {
        FailsafeStep::CheckRcLink => Some(0),
        FailsafeStep::TurnOffTx => Some(1),
        FailsafeStep::ConfirmFailsafe => Some(2),
        FailsafeStep::TurnOnTx => Some(3),
        FailsafeStep::Passed => Some(4),
        FailsafeStep::Idle | FailsafeStep::Failed => None,
    }
}

fn step(label: &str, detail: impl Into<String>, state: &str) -> Value {
    json!({"label": label, "detail": detail.into(), "state": state})
}

fn state_tone(state: Estado) -> &'static str {
    tone(match state {
        Estado::Pass => Tone::Ok,
        Estado::Warn => Tone::Warn,
        Estado::Fail => Tone::Danger,
        Estado::Na => Tone::Quiet,
    })
}

/// The figure behind a check, without the codes that mean nothing to the pilot.
fn value(check: &Check, r: &Reading) -> String {
    match check.id {
        "B08" | "B09" | "B14" => String::new(),
        "B12" => r.attitude.map_or_else(String::new, |a| {
            fill(
                "alabeo ~° · cabeceo ~°",
                &[
                    &format!("{:.1}", a.roll_deg),
                    &format!("{:.1}", a.pitch_deg),
                ],
            )
        }),
        "B13" => check.valor.split(" · ").next().unwrap_or_default().into(),
        _ if check.valor == "—" => String::new(),
        _ => text(&check.valor),
    }
}

fn check(found: &Check, r: &Reading) -> Value {
    // Every arming flag says what it means: the check alone only counts them.
    let flags = if found.id == "B08" { r.flags() } else { vec![] };
    let flags = flags.iter().map(|name| {
        let (state, why) = bench::checks::flag_verdict(name, r);
        json!({"name": name, "why": text(why), "tone": state_tone(state)})
    });
    json!({
        "id": found.id,
        "title": text(found.titulo),
        "value": value(found, r),
        "why": text(found.explicacion),
        "action": text(found.accion),
        "tone": state_tone(found.estado),
        "flags": flags.collect::<Vec<_>>(),
    })
}

fn checks(state: &BenchState, wanted: fn(Estado) -> bool) -> Vec<Value> {
    let mut found: Vec<_> = state.checks.iter().filter(|c| wanted(c.estado)).collect();
    found.sort_by_key(|c| std::cmp::Reverse(c.estado));
    found.iter().map(|c| check(c, &state.reading)).collect()
}

fn verdict(state: &BenchState) -> (String, &'static str) {
    if state.checks.is_empty() {
        return (crate::i18n::t("Leyendo la placa").into(), "idle");
    }
    let worst = state_tone(bench::checks::overall(&state.checks));
    let count = state
        .checks
        .iter()
        .filter(|c| matches!(c.estado, Estado::Warn | Estado::Fail))
        .count();
    let words = match count {
        0 => crate::i18n::t("Todo en orden").into(),
        1 => crate::i18n::t("1 cosa por revisar").into(),
        n => fill("~ cosas por revisar", &[&n]),
    };
    (words, worst)
}

fn axis_label(axis: AxisStep) -> &'static str {
    crate::i18n::t(match axis {
        AxisStep::RollRight => "Inclinar a la derecha",
        AxisStep::RollLeft => "Inclinar a la izquierda",
        AxisStep::PitchUp => "Subir el morro",
        AxisStep::PitchDown => "Bajar el morro",
        AxisStep::YawRight => "Girar a la derecha",
        AxisStep::YawLeft => "Girar a la izquierda",
    })
}

const AXES: [&str; 6] = [
    "rollRight",
    "rollLeft",
    "pitchUp",
    "pitchDown",
    "yawRight",
    "yawLeft",
];

fn axes(state: &BenchState) -> Value {
    let test = &state.reading.axis_test;
    let now = match test.phase {
        AxisTestPhase::Running(axis) => Some(axis),
        _ => None,
    };
    let done = test.phase == AxisTestPhase::Finished;
    let steps = AxisStep::ALL.map(|axis| {
        let (found, mark) = match test.outcomes[axis.index()] {
            AxisStepOutcome::Pending => ("", "todo"),
            AxisStepOutcome::Pass => ("Responde bien", "done"),
            AxisStepOutcome::Inverted => ("Responde al revés", "failed"),
            AxisStepOutcome::Crossed => ("Se mueve otro eje", "failed"),
            AxisStepOutcome::NoResponse => ("Sin respuesta", "failed"),
        };
        let mark = if now == Some(axis) { "now" } else { mark };
        step(axis_label(axis), crate::i18n::t(found), mark)
    });
    let ready =
        state.phase == Phase::Live && state.reading.attitude.is_some() && !downloading(state);
    let start = if done {
        "Repetir la prueba"
    } else {
        "Empezar la prueba"
    };
    json!({
        "state": match test.phase {
            AxisTestPhase::Idle => "idle",
            AxisTestPhase::Running(_) => "running",
            AxisTestPhase::Finished => "done",
        },
        "move": now.map(|axis| AXES[axis.index()]),
        "prompt": now.map(|axis| text(axis.prompt())),
        "progress": now.map(|_| (test.step_progress * 20.).round() / 20.),
        "passed": test.passed_count(),
        "steps": steps,
        "start": act(crate::i18n::t(start), ready, None),
    })
}

fn failsafe(app: &CometaApp, state: &BenchState) -> Value {
    let wizard = &app.banco.failsafe;
    let at = app.banco.failsafe_at;
    let names = [
        ("Comprobar el enlace", "Con la emisora encendida"),
        ("Apagar la emisora", "La placa tiene que notar que no está"),
        ("El gas baja solo", "Lo que haría en vuelo"),
        ("Encender la emisora", "El enlace tiene que volver"),
    ];
    let failed = wizard.step == FailsafeStep::Failed;
    let steps = names.iter().enumerate().map(|(i, (label, detail))| {
        let mark = match wizard.step {
            FailsafeStep::Idle => "todo",
            FailsafeStep::Passed => "done",
            _ if i < at => "done",
            _ if i > at => "todo",
            FailsafeStep::Failed => "failed",
            _ => "now",
        };
        step(crate::i18n::t(label), crate::i18n::t(detail), mark)
    });
    let (title, words, level) = match wizard.step {
        FailsafeStep::Idle => (
            "Qué hace si pierde la emisora",
            crate::i18n::t(
                "Quita las hélices. Apagarás y encenderás la emisora mientras Cometa mira.",
            )
            .to_string(),
            "idle",
        ),
        FailsafeStep::Passed => ("El failsafe funciona", text(&wizard.detail), "ok"),
        FailsafeStep::Failed => ("El failsafe ha fallado", text(&wizard.detail), "danger"),
        FailsafeStep::CheckRcLink => ("Enciende la emisora", text(&wizard.detail), "info"),
        FailsafeStep::TurnOffTx => ("Apaga la emisora", text(&wizard.detail), "warn"),
        FailsafeStep::ConfirmFailsafe => ("Comprobando el gas", text(&wizard.detail), "warn"),
        FailsafeStep::TurnOnTx => ("Vuelve a encenderla", text(&wizard.detail), "info"),
    };
    let running = failsafe_index(wizard.step).is_some_and(|i| i < 4);
    let start = if failed || wizard.step == FailsafeStep::Passed {
        "Repetir la prueba"
    } else {
        "Empezar la prueba"
    };
    json!({
        "title": crate::i18n::t(title),
        "detail": words,
        "tone": level,
        "running": running,
        "passed": wizard.step == FailsafeStep::Passed,
        "failed": failed,
        "steps": steps.collect::<Vec<_>>(),
        "start": act(crate::i18n::t(start), state.phase == Phase::Live && !downloading(state), None),
    })
}

fn downloading(state: &BenchState) -> bool {
    matches!(state.blackbox, BlackboxState::Downloading { .. })
}

/// Why the recorded flights cannot be read now, if they cannot.
fn blackbox_block(state: &BenchState) -> Option<DownloadError> {
    let r = &state.reading;
    let flash = r.flash.filter(|f| f.supported);
    if r.v2 != Some(true) {
        Some(DownloadError::V1Fallback)
    } else if r.status.is_none() {
        Some(DownloadError::UnknownArmState)
    } else if r.status.as_ref().is_some_and(|s| s.armed()) {
        Some(DownloadError::Armed)
    } else if !flash.is_some_and(|f| f.ready) {
        Some(DownloadError::NotReady)
    } else if flash.is_some_and(|f| f.used_bytes == 0) {
        Some(DownloadError::Empty)
    } else {
        None
    }
}

fn blackbox(state: &BenchState) -> Value {
    let flash = state.reading.flash.filter(|f| f.supported);
    let why = blackbox_block(state).map(|e| text(e.message()));
    let can = why.is_none() && state.phase == Phase::Live && !downloading(state);
    let (phase, done, total, message) = match &state.blackbox {
        BlackboxState::Idle => ("idle", 0, 0, String::new()),
        BlackboxState::Downloading { done, total } => ("downloading", *done, *total, String::new()),
        BlackboxState::Done(_) => ("done", 0, 0, String::new()),
        BlackboxState::Cancelled => ("cancelled", 0, 0, String::new()),
        BlackboxState::Failed(why) => ("failed", 0, 0, text(why)),
    };
    let saved = match &state.blackbox {
        BlackboxState::Done(saved) => Some(saved),
        _ => None,
    };
    let logs = saved.iter().flat_map(|s| &s.logs).map(|log| {
        json!({
            "index": log.index,
            "bytes": log.size_bytes,
            "date": log.log_start_datetime,
            "volts": log.vbatref_cv.map(|cv| f32::from(cv) / 100.),
        })
    });
    json!({
        // The chip is there or not; before the first answer nobody knows.
        "supported": state.reading.flash.map(|f| f.supported),
        "used": flash.map(|f| f.used_bytes),
        "total": flash.map(|f| f.total_bytes),
        "state": phase,
        "done": done,
        "size": total,
        "message": message,
        "file": saved.and_then(|s| s.path.file_name()).map(|n| n.to_string_lossy()),
        "sha": saved.map(|s| s.sha256.get(..16).unwrap_or(&s.sha256).to_string()),
        "logs": logs.collect::<Vec<_>>(),
        "start": act(crate::i18n::t("Descargar la caja negra"), can, why),
    })
}

fn update(app: &CometaApp, state: &BenchState) -> Value {
    let checked = app.banco.firmware.state();
    let installed = state.reading.version;
    let version = |v: Option<(u8, u8, u8)>| v.map(proto::version_text);
    let (note, level) = match &checked {
        FirmwareCheckState::NotChecked => (
            crate::i18n::t(
                "Sin comprobar en internet: se compara con las versiones que trae Cometa.",
            )
            .into(),
            "idle",
        ),
        FirmwareCheckState::Checking => (crate::i18n::t("Preguntando en GitHub").into(), "info"),
        FirmwareCheckState::Offline => (
            crate::i18n::t("Sin conexión: no se ha podido comprobar.").into(),
            "warn",
        ),
        FirmwareCheckState::Error(why) => (text(why), "warn"),
        FirmwareCheckState::Checked {
            catalog,
            from_cache,
        } => {
            let latest =
                installed.map(|v| firmware::compare_firmware(v, state.reading.api, catalog));
            let dash = || "—".to_string();
            let mut words = fill(
                "Publicadas: ~ en la rama 4.5 y ~ la última",
                &[
                    &version(catalog.latest_45).unwrap_or_else(dash),
                    &version(catalog.latest_general).unwrap_or_else(dash),
                ],
            );
            if *from_cache {
                words = format!("{words} · {}", crate::i18n::t("dato guardado de hoy"));
            }
            let newer = latest.is_some_and(|c| c.same_branch_update.is_some());
            (words, if newer { "warn" } else { "ok" })
        }
    };
    json!({
        "note": note,
        "tone": level,
        "busy": checked == FirmwareCheckState::Checking,
    })
}

fn bench(app: &mut CometaApp) -> Value {
    let state = app.banco.state();
    let r = &state.reading;
    let board = r.board.as_ref().map(|b| b.board_name.clone());
    let product = state.port.as_ref().and_then(|p| p.product.clone());
    let (summary, level) = verdict(&state);
    let yaw0 = app.banco.yaw0.unwrap_or_default();
    let round = |v: f32| (v * 10.).round() / 10.;
    let rxlost = r.has_flag("RXLOSS");
    let modes = r.modes.as_deref().unwrap_or_default();
    let channels = r.rc.iter().flatten().take(12).enumerate().map(|(i, &us)| {
        let name = match i {
            0 => crate::i18n::t("Alabeo").to_string(),
            1 => crate::i18n::t("Cabeceo").to_string(),
            2 => crate::i18n::t("Guiñada").to_string(),
            3 => crate::i18n::t("Gas").to_string(),
            _ => format!("AUX{}", i - 3),
        };
        // What the switch does, by the names of the Configurator.
        let does: Vec<_> = modes
            .iter()
            .filter(|m| i >= 4 && usize::from(m.aux) == i - 4)
            .map(|m| proto::box_name(m.permanent_id))
            .collect();
        json!({"name": name, "does": does.join(", "), "us": us})
    });
    let battery = r.battery;
    json!({
        "board": board.filter(|n| !n.is_empty()).or(product),
        "firmware": r.version.map(|v| {
            let variant = match r.variant.as_deref() {
                Some("BTFL") | None => "Betaflight",
                Some(other) => other,
            };
            format!("{variant} {}", proto::version_text(v))
        }),
        "waiting": (state.phase == Phase::Waiting).then(|| crate::banco::phase_text(&state).0),
        "attitude": r.attitude.map(|a| json!({
            "roll": round(a.roll_deg),
            "pitch": round(a.pitch_deg),
            "yaw": a.yaw_deg.round(),
            "turn": round(bench::axes::wrap_deg(a.yaw_deg - yaw0)),
        })),
        "verdict": summary,
        "tone": level,
        "review": checks(&state, |e| matches!(e, Estado::Warn | Estado::Fail)),
        "good": checks(&state, |e| e == Estado::Pass),
        "skipped": checks(&state, |e| e == Estado::Na),
        "power": {
            "cells": battery.map(|b| b.cells),
            "volts": battery.map(|b| b.vbat_v),
            "amps": battery.map(|b| b.amps),
            // Only worth saying once the figure is old.
            "age": (r.power_age_s > 2.).then(|| r.power_age_s.floor()),
            "load": r.status.as_ref().map(|s| s.load_pct),
            "celsius": r.status.as_ref().and_then(|s| s.cpu_temp_c).filter(|&c| c > 0),
        },
        "axes": axes(&state),
        "rc": {
            "channels": channels.collect::<Vec<_>>(),
            "lost": rxlost,
            "mode": app.settings.mode,
        },
        "failsafe": failsafe(app, &state),
        "blackbox": blackbox(&state),
        "update": update(app, &state),
        "report": act(crate::i18n::t("Guardar el informe"), !state.checks.is_empty(), None),
        "reads": fill("~ lecturas pedidas, ~ rechazadas", &[&state.sent, &state.refused]),
    })
}

/// The pad as an ELRS radio would send it, without sending it. Nothing while
/// the sticks are really going out.
fn sticks(app: &mut CometaApp) -> Value {
    let flying = app.is_elrs() && format::in_link(app.snapshot.stage) && !app.snapshot.dry;
    if flying {
        return Value::Null;
    }
    let Some(pad) = app.pad_reading else {
        return json!({ "pad": Value::Null });
    };
    let cfg = &app.settings;
    let invert = [
        cfg.invert_throttle,
        cfg.invert_yaw,
        cfg.invert_pitch,
        cfg.invert_roll,
    ];
    let [plain, angle] = [false, true].map(|curve| {
        let raw = [pad.lx, pad.ly, pad.rx, pad.ry];
        pilot_axes(
            raw,
            cfg.mode,
            invert,
            cfg.deadzone,
            cfg.gain,
            cfg.expo,
            curve,
        )
    });
    let percent = |v: f64| (v * 100.).round();
    let axis = |name: &str, i: usize| json!({"name": crate::i18n::t(name), "plain": percent(plain[i]), "angle": percent(angle[i])});
    let buttons = app
        .controller
        .gamepad
        .read_sample()
        .map_or(pad.buttons, |s| s.cut_buttons);
    let round = |v: f64| (v * 100.).round() / 100.;
    json!({
        "pad": {
            "left": [round(pad.lx), round(pad.ly)],
            "right": [round(pad.rx), round(pad.ry)],
            "axes": [axis("Alabeo", 0), axis("Cabeceo", 1), axis("Guiñada", 3)],
            "lb": buttons & XINPUT_LEFT_SHOULDER != 0,
            "rb": buttons & XINPUT_RIGHT_SHOULDER != 0,
        }
    })
}

/// Saves the report, Markdown and JSON side by side, where the pilot says.
fn save_report(app: &mut CometaApp) {
    let state = app.banco.state();
    if state.checks.is_empty() {
        app.toast(
            text("Conecta la placa antes de guardar el informe"),
            Tone::Warn,
        );
        return;
    }
    let now = chrono::Local::now();
    let when = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let mut md = bench::report_markdown(&state, &METEOR75_PRO, &when, &|x| text(x));
    md.push_str(&format!(
        "\n## {}\n\n{}\n",
        crate::i18n::t("Failsafe"),
        text(app.banco.failsafe.report_line())
    ));
    let json = bench::report_json(&state, &METEOR75_PRO, &when);
    let name = format!("banco-{}.md", now.format("%Y%m%d-%H%M%S"));
    let host = app.host.clone();
    app.host.dialog(
        move |d| {
            d.add_filter("Markdown", &["md"])
                .set_file_name(name)
                .save_file()
        },
        move |_, path| {
            std::thread::spawn(move || {
                let json = serde_json::to_string_pretty(&json).unwrap_or_default();
                let written = std::fs::write(&path, md)
                    .and_then(|()| std::fs::write(path.with_extension("json"), json));
                host.on_app(move |app| match written {
                    Ok(()) => app.toast(text("Informe guardado"), Tone::Ok),
                    Err(e) => {
                        app.toast(fill("No se pudo guardar el informe: ~", &[&e]), Tone::Warn)
                    }
                });
            });
        },
    );
}

fn download(app: &mut CometaApp) {
    let state = app.banco.state();
    if let Some(why) = blackbox_block(&state) {
        app.toast(text(why.message()), Tone::Warn);
        return;
    }
    let name = format!(
        "blackbox-{}.bbl",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    app.host.dialog(
        move |d| {
            d.add_filter("Blackbox", &["bbl"])
                .set_file_name(name)
                .save_file()
        },
        // The board is asked again before reading: it may have been armed since.
        |app, path| app.banco.bench.start_blackbox_download(path),
    );
}

fn command(app: &mut CometaApp, name: &str, args: &Args) -> Answer {
    let live = || app.banco.state().phase == Phase::Live;
    match name {
        "bench.axes" => match args.str("do")? {
            "start" if live() => app.banco.bench.start_axis_test(),
            "skip" => app.banco.bench.skip_axis_step(),
            "reset" => app.banco.bench.reset_axis_test(),
            "start" => {}
            other => return Err(other.into()),
        },
        "bench.failsafe" => match args.str("do")? {
            "start" if live() => {
                app.banco.failsafe.start();
                app.banco.failsafe_at = 0;
            }
            "reset" => app.banco.failsafe.reset(),
            "start" => {}
            other => return Err(other.into()),
        },
        "bench.blackbox" => match args.str("do")? {
            "download" if live() => download(app),
            "cancel" => app.banco.bench.cancel_blackbox_download(),
            "download" => {}
            other => return Err(other.into()),
        },
        // The only thing here that goes to the network, and only when pressed.
        "bench.update" => {
            let again = matches!(
                app.banco.firmware.state(),
                FirmwareCheckState::Checked { .. }
            );
            app.banco.firmware.check(again);
        }
        "bench.report" => save_report(app),
        _ => return Ok(None),
    }
    DONE
}

#[cfg(all(test, debug_assertions))]
mod tests;
