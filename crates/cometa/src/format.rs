//! Lógica pura de la interfaz (sin dibujar): estado del enlace, checklist, tamaño del
//! vídeo, ejes del teclado y vista de sticks. Portado de `display.py` y testeable.

use std::collections::HashSet;

use cometa_core::driver::Capabilities;
use cometa_core::flight::CH_CENTER;
use cometa_core::session::{Snapshot, Stage, StickSend, KEYBOARD_STALE};
use cometa_core::settings::{InputSource, Settings};
use cometa_core::sticks::GamepadReading;
use egui::Key;

use crate::i18n::{fill, t};
use crate::theme::Tone;

pub const LINK_STAGES: [Stage; 4] = [Stage::Connecting, Stage::Init, Stage::Engaging, Stage::Live];

pub const FLOW_STAGES: [&str; 11] = [
    "ble_scan",
    "ble_connect",
    "ble_pair",
    "ble_retry",
    "ble_button",
    "ble_approved",
    "ble_creds",
    "ble_done",
    "wifi",
    "connecting",
    "retry",
];

/// A measurement as the pilot's language writes it, or a dash without one.
pub(crate) fn quantity(v: Option<f64>, decimals: usize, unit: &str) -> String {
    let Some(v) = v.filter(|n| n.is_finite()) else {
        return "—".into();
    };
    let mut s = format!("{v:.decimals$}");
    if !matches!(crate::i18n::language_code(), "en" | "zh") {
        s = s.replace('.', ",");
    }
    format!("{s} {unit}")
}

pub fn in_link(stage: Stage) -> bool {
    LINK_STAGES.contains(&stage)
}

pub fn driver_badge(method: &str, simulated: bool) -> &'static str {
    if simulated {
        return "DEMO";
    }

    match method {
        "ble" | "wifi" | "udp" => "DJI NEO",
        "crsf" => "ELRS",
        "msp" => "BETAFLIGHT",
        "mavlink" => "MAVLINK",
        "" => "SIN DRON",
        _ => "ENLACE",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Ok,
    Info,
    Warn,
    Pending,
}

impl CheckState {
    pub fn color(self) -> egui::Color32 {
        use crate::theme::*;
        match self {
            CheckState::Ok => GRN,
            CheckState::Info => ACCENT,
            CheckState::Warn => AMB,
            CheckState::Pending => MUT,
        }
    }
}

/// (título, tono, texto) del estado del enlace, en lenguaje de piloto.
pub fn connection_summary(
    snap: Option<&Snapshot>,
    banner_stage: &str,
    banner_text: &str,
    video_live: bool,
    fps: f32,
) -> (String, Tone, String) {
    if banner_stage == "demo" {
        return (
            "DEMO · SIN DRON".into(),
            Tone::Info,
            "Sesión simulada, sin dron real".into(),
        );
    }
    if let Some(s) = snap {
        if s.stage == Stage::Error {
            let text = if s.error.is_empty() {
                s.status_text.clone()
            } else {
                s.error.clone()
            };
            return ("ERROR".into(), Tone::Danger, text);
        }
        // CRSF no usa Wi-Fi, ni negocia vídeo o autoridad de control.
        if s.method == "crsf" {
            return match s.stage {
                Stage::Live => ("ELRS · DATOS".into(), Tone::Ok, s.status_text.clone()),
                Stage::Disconnected => ("SIN ENLACE".into(), Tone::Quiet, s.status_text.clone()),
                _ => (
                    "ESPERANDO ELRS".into(),
                    Tone::Info,
                    if s.status_text.is_empty() {
                        "Esperando datos del módulo serie".into()
                    } else {
                        s.status_text.clone()
                    },
                ),
            };
        }
        if s.stage == Stage::Live {
            let age = s.link_age_s.unwrap_or(0.0);
            if age > 4.0 {
                return (
                    "ENLACE PERDIDO".into(),
                    Tone::Danger,
                    format!("Sin datos {age:.0} s · sticks a neutro"),
                );
            }
            if s.method == "mavlink" && !s.control_ready() {
                // MAVLink has no Wi-Fi pairing: it only waits for the vehicle's position.
                return (
                    "ESPERANDO VEHÍCULO".into(),
                    Tone::Info,
                    "Hay enlace MAVLink, pero aún no llega la posición del vehículo.".into(),
                );
            }
            if !s.control_ready() {
                return (
                    "DRON NO LISTO".into(),
                    Tone::Warn,
                    "Hay transporte, pero falta el enlace Wi-Fi del dron o datos. Reempareja si persiste."
                        .into(),
                );
            }
            if video_live {
                return (
                    "EN VIVO".into(),
                    Tone::Ok,
                    format!("Enlace {:.0} ms · vídeo {fps:.0} fps", age * 1000.0),
                );
            }
            return (
                "CONTROL LISTO".into(),
                Tone::Info,
                "Telemetría recibida; esperando vídeo".into(),
            );
        }
    }
    if let Some(s) = snap {
        if in_link(s.stage) {
            return ("CONECTANDO".into(), Tone::Info, s.status_text.clone());
        }
    }
    if banner_stage == "ble_button" {
        return (
            "PULSA EL BOTÓN DEL NEO".into(),
            Tone::Warn,
            "Mantenlo pulsado 2-3 s, hasta que parpadeen sus LED.\n\
             Cometa espera hasta 35 s y sigue sola en cuanto el dron lo confirme."
                .into(),
        );
    }
    if FLOW_STAGES.contains(&banner_stage) {
        return ("CONECTANDO".into(), Tone::Info, banner_text.to_string());
    }
    if banner_stage == "error" {
        return ("ERROR".into(), Tone::Danger, banner_text.to_string());
    }
    (
        "SIN ENLACE".into(),
        Tone::Quiet,
        "Elige el dron y pulsa CONECTAR".into(),
    )
}

/// Versión corta para el chip de la barra superior.
pub fn chip_summary(title: &str, snap: Option<&Snapshot>, banner_stage: &str, fps: f32) -> String {
    let age = snap.and_then(|s| s.link_age_s).unwrap_or(0.0);
    match title {
        "PULSA EL BOTÓN DEL NEO" => "PULSA EL BOTÓN".into(),
        "CONECTANDO" => {
            let stage = if FLOW_STAGES.contains(&banner_stage) {
                banner_stage
            } else {
                "connecting"
            };
            match stage {
                "ble_scan" => "Buscando por Bluetooth",
                "ble_connect" => "Conectando Bluetooth",
                "ble_pair" => "Emparejando",
                "ble_retry" => "Reintentando Bluetooth",
                "ble_button" => "En el Neo, ahora",
                "ble_approved" => "Emparejado",
                "ble_creds" => "Leyendo su Wi-Fi",
                "ble_done" => "Bluetooth listo",
                "wifi" => "Entrando en su Wi-Fi",
                "retry" => "Reintentando",
                _ => "Abriendo el enlace",
            }
            .to_string()
        }
        "DEMO · SIN DRON" => "Sesión simulada".into(),
        "ELRS · DATOS" => "Telemetría ELRS".into(),
        "ESPERANDO ELRS" => "Esperando ELRS".into(),
        "ERROR" => "Toca para ver el detalle".into(),
        "ENLACE PERDIDO" => format!("Sin datos hace {age:.0} s"),
        "DRON NO LISTO" => "Faltan enlace o datos".into(),
        "EN VIVO" => format!("{:.0} ms · {fps:.0} fps", age * 1000.0),
        "CONTROL LISTO" => "Esperando el vídeo".into(),
        "SIN ENLACE" => "Toca para conectar".into(),
        other => other.to_string(),
    }
}

/// Etapas del enlace: BLE → WI-FI → UDP → WLM → VÍDEO.
pub fn pipeline_states(
    snap: Option<&Snapshot>,
    banner_stage: &str,
    video_live: bool,
) -> [(&'static str, bool); 5] {
    let in_linkage = snap.map(|s| in_link(s.stage)).unwrap_or(false);
    let after_udp = snap
        .map(|s| matches!(s.stage, Stage::Init | Stage::Engaging | Stage::Live))
        .unwrap_or(false);
    let method = snap.map(|s| s.method.as_str()).unwrap_or("");
    let ble_ready = matches!(banner_stage, "ble_approved" | "ble_creds" | "ble_done")
        || (method == "ble" && in_linkage);
    let wifi = matches!(banner_stage, "wifi" | "connecting") || after_udp;
    let wlm = snap.map(|s| !s.serial_hex.is_empty()).unwrap_or(false);
    [
        ("BLE", ble_ready),
        ("WI-FI", wifi),
        ("UDP", after_udp),
        ("WLM", wlm),
        ("VÍDEO", video_live),
    ]
}

/// Antes del primer paso no hay índice anterior. Cuando todos han terminado,
/// no queda ningún paso activo. Wi-Fi y UDP pueden saltarse Bluetooth.
pub fn next_link_step(stages: &[(&str, bool)]) -> Option<usize> {
    let next = stages.iter().rposition(|(_, ok)| *ok).map_or(0, |i| i + 1);
    (next < stages.len()).then_some(next)
}

#[cfg(test)]
#[test]
fn link_progress_starts_empty_and_can_skip_bluetooth() {
    let mut stages = pipeline_states(None, "idle", false);
    assert_eq!(next_link_step(&stages), Some(0));
    stages[1].1 = true;
    assert_eq!(next_link_step(&stages), Some(2));
    stages[4].1 = true;
    assert_eq!(next_link_step(&stages), None);
}

/// Checklist de prevuelo en vivo (8 filas) con su estado.
pub fn checklist_items(snap: Option<&Snapshot>, banner_stage: &str) -> Vec<(String, CheckState)> {
    let states = pipeline_states(snap, banner_stage, false);
    let auth = snap.and_then(|s| s.authority);
    let video_ok = snap.map(|s| s.video_synced).unwrap_or(false);
    let out = vec![
        (
            "Enciende el Neo y espera el autochequeo".to_string(),
            CheckState::Info,
        ),
        (
            "Bluetooth autorizado".to_string(),
            if states[0].1 {
                CheckState::Ok
            } else {
                CheckState::Pending
            },
        ),
        (
            "Wi-Fi del dron unido".to_string(),
            if states[1].1 {
                CheckState::Ok
            } else {
                CheckState::Pending
            },
        ),
        (
            "Enlace de datos (UDP) abierto".to_string(),
            if states[2].1 {
                CheckState::Ok
            } else {
                CheckState::Pending
            },
        ),
        (
            "Telemetría recibida".to_string(),
            if states[3].1 {
                CheckState::Ok
            } else {
                CheckState::Pending
            },
        ),
        (
            "Control concedido".to_string(),
            match auth {
                Some(cometa_core::flight::LinkState::Granted) => CheckState::Ok,
                Some(cometa_core::flight::LinkState::Denied) => CheckState::Warn,
                None => CheckState::Pending,
            },
        ),
        (
            "Vídeo HEVC en vivo".to_string(),
            if video_ok {
                CheckState::Ok
            } else {
                CheckState::Pending
            },
        ),
    ];
    out
}

/// Guía de recuperación de arranque en frío (a los 6 s sin control).
pub fn cold_recovery_required(snap: Option<&Snapshot>) -> bool {
    let Some(s) = snap else { return false };
    // CRSF and MAVLink have no Wi-Fi or Bluetooth pairing to recover.
    !matches!(s.method.as_str(), "crsf" | "mavlink")
        && s.stage == Stage::Live
        && !s.control_ready()
        && !s.flew_this_session
        && s.session_age_s.unwrap_or(0.0) >= 6.0
}

pub fn cold_recovery_steps(no_ip: bool) -> Vec<(String, CheckState)> {
    if no_ip {
        // «No se obtuvo IP»: la Wi-Fi del dron no da dirección → receta SOLO UDP.
        return vec![
            (
                "1. El equipo ya está en la Wi-Fi del dron".to_string(),
                CheckState::Info,
            ),
            (
                "2. Pulsa SOLO UDP (no reintentes Bluetooth)".to_string(),
                CheckState::Warn,
            ),
            (
                "3. Si no hay IP 192.168.2.x: olvida la red del Neo y vuelve a unirte".to_string(),
                CheckState::Info,
            ),
            (
                "4. Apaga Wi-Fi y Bluetooth del móvil".to_string(),
                CheckState::Info,
            ),
            (
                "5. Si sigue sin IP, reinicia el Neo y espera 20 s".to_string(),
                CheckState::Info,
            ),
        ];
    }
    vec![
        (
            "1. Apaga Wi-Fi y Bluetooth del móvil".to_string(),
            CheckState::Info,
        ),
        (
            "2. Pulsa REINTENTAR BLUETOOTH".to_string(),
            CheckState::Warn,
        ),
        (
            "3. Mantén el botón del Neo 2-3 s si lo pide".to_string(),
            CheckState::Info,
        ),
        (
            "4. Si vuelve a fallar, reinicia el Neo y espera 20 s".to_string(),
            CheckState::Info,
        ),
    ]
}

/// The one thing the pilot has to know now. The texts are already translated.
#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    pub title: String,
    pub detail: String,
    /// `Info` is only a reminder: any other notice may take its place.
    pub tone: Tone,
    /// No news from the aircraft: its last known position helps.
    pub lost: bool,
}

impl Warning {
    fn new(tone: Tone, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            tone,
            lost: false,
        }
    }

    fn lost(self) -> Self {
        Self { lost: true, ..self }
    }
}

/// Central notice, by priority.
pub fn warning_message(snap: Option<&Snapshot>, batt_land_soc: u8) -> Option<Warning> {
    let s = snap?;
    let warn = |title: &str, detail: &str| Some(Warning::new(Tone::Warn, title, detail));
    if s.method == "crsf" && !s.dry && (s.stage != Stage::Live || s.link_health.is_none()) {
        let detail = t("El control sigue activo, pero no llega confirmación.");
        return Some(Warning::new(Tone::Danger, t("Sin telemetría del dron"), detail).lost());
    }
    let soc = s.batt.map(|b| b.soc).unwrap_or(100);
    let flying = s.osd.as_ref().map(|o| o.motors_running()).unwrap_or(false);
    let sats = s.osd.as_ref().map(|o| o.sats as i32);
    let age = s.link_age_s.unwrap_or(0.0);
    if s.stage == Stage::Live && age > 4.0 {
        let title = fill("Sin datos desde hace ~ s", &[&format!("{age:.0}")]);
        let detail = t("El dron aplicará su propia maniobra; no la podemos comprobar.");
        return Some(Warning::new(Tone::Danger, title, detail).lost());
    }
    if let Some(osd) = s.osd.as_ref().filter(|osd| osd.start_fail_reason != 0) {
        let why = crate::i18n::text(osd.start_fail_text());
        return Some(Warning::new(Tone::Danger, t("No puede despegar"), why));
    }
    if flying && s.descent_timeout_age_s.is_some_and(|age| age < 10.0) {
        return warn(
            t("Descenso sin terminar"),
            t("Los motores siguen en marcha: baja con el stick."),
        );
    }
    if s.landing_active {
        return warn(
            t("Aterrizando"),
            if s.awaiting_neutral {
                t("Centra los sticks un momento. Después, subir el gas cancela.")
            } else {
                t("Sube el gas para cancelar.")
            },
        );
    }
    let mode = s.osd.as_ref().map(|o| o.flyc_state_name());
    let asked = s.pilot_descent_age_s.is_some_and(|age| age < 5.0);
    if let Some(mode) = mode.filter(|_| !asked) {
        if ["AutoLanding", "AttiLanding", "FORCE_LANDING"].contains(&mode.as_str()) {
            let detail = fill("Modo ~", &[&mode]);
            return Some(Warning::new(
                Tone::Warn,
                t("El dron está aterrizando"),
                detail,
            ));
        }
        if mode == "GoHome" {
            return warn(t("El dron vuelve a casa"), "");
        }
    }
    if s.awaiting_neutral && !s.dry {
        if s.neutral_culprit.is_empty() {
            return warn(
                t("Centra los sticks y suelta los botones"),
                t("Un cuarto de segundo así activa los mandos."),
            );
        }
        return Some(Warning::new(
            Tone::Warn,
            sentence(&crate::i18n::text(&s.neutral_culprit)),
            t("Déjalo en neutro un momento para activar los mandos."),
        ));
    }
    if s.batt.is_some() && soc <= batt_land_soc.saturating_add(if flying { 15 } else { 5 }) {
        let urgent = soc <= batt_land_soc.saturating_add(5);
        return Some(Warning::new(
            if urgent { Tone::Danger } else { Tone::Warn },
            fill("Batería al ~ %", &[&soc]),
            match (flying, urgent) {
                (false, _) => t("Carga antes de volar."),
                (true, true) => t("Aterriza ya."),
                (true, false) => t("Ve pensando en volver."),
            },
        ));
    }
    if let Some(sats) = sats.filter(|&sats| flying && sats < 6) {
        return Some(Warning::new(
            Tone::Warn,
            fill("GPS débil: ~ satélites", &[&sats]),
            t("Sin posición fija, la vuelta a casa puede fallar."),
        ));
    }
    if s.stage == Stage::Live && s.video_recovering {
        return warn(
            t("Recuperando el vídeo"),
            t("Espera a tener una imagen estable."),
        );
    }
    if s.stage == Stage::Live && !s.dry && !s.pad_connected {
        if manual_keyboard(s) {
            let detail = t("WASD y flechas. L aterriza.");
            return Some(Warning::new(Tone::Info, t("Vuelas con el teclado"), detail));
        }
        return warn(t("Sin mando"), t("Conecta uno y compruébalo con F5."));
    }
    if s.dry && flying {
        return warn(
            t("Seguro activo con los motores en marcha"),
            t("Pulsa Aterrizar."),
        );
    }
    None
}

/// First letter in upper case, for a wording that starts a sentence here.
pub fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// Tamaño al que pedir el frame al decodificador: una sola pasada de escalado.
/// `None` = se queda al tamaño nativo.
pub fn video_target_size(w: u32, h: u32, cw: u32, ch: u32, fill: bool) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || cw == 0 || ch == 0 {
        return None;
    }
    let scale = if fill {
        (cw as f64 / w as f64).max(ch as f64 / h as f64)
    } else {
        (cw as f64 / w as f64).min(ch as f64 / h as f64)
    };
    // The page scales up on the graphics card. More pixels would only travel.
    let scale = scale.min(1.0);
    let tw = ((w as f64 * scale).round() as u32).max(1);
    let th = ((h as f64 * scale).round() as u32).max(1);
    if tw.abs_diff(w) <= 2 && th.abs_diff(h) <= 2 {
        return None;
    }
    Some((tw, th))
}

/// Ejes del teclado de respaldo [lx, ly, rx, ry, gimbal] (Modo 2).
pub fn keyboard_axes(keys: &HashSet<Key>) -> [f64; 5] {
    let on = |k: Key| keys.contains(&k);
    let lx = f64::from(on(Key::D)) - f64::from(on(Key::A));
    let ly = f64::from(on(Key::W)) - f64::from(on(Key::S));
    let rx = f64::from(on(Key::ArrowRight)) - f64::from(on(Key::ArrowLeft));
    let ry = f64::from(on(Key::ArrowUp)) - f64::from(on(Key::ArrowDown));
    let gimbal = f64::from(on(Key::E)) - f64::from(on(Key::Q));
    [lx, ly, rx, ry, gimbal]
}

/// The cockpit and full-screen visor must agree about the last local send.
/// A healthy video feed cannot make a rejected or expired sample fresh.
pub(crate) fn send_problem(s: &Snapshot) -> Option<&'static str> {
    let tx = s.control_tx?;
    match tx.last {
        StickSend::IoError => Some("Error de envío"),
        StickSend::WindowFull => Some("Cola de envío llena"),
        _ if !s.control_ready()
            || tx.sent_at.is_some_and(|at| at.elapsed() > KEYBOARD_STALE)
            || (tx.last == StickSend::Sent && tx.sent_at.is_none()) =>
        {
            Some("Control sin confirmar")
        }
        _ => None,
    }
}

/// Qué pinta el bloque MANDO: (lx, ly, rx, ry), (título, tono) y (detalle, tono).
pub fn sticks_view(
    snap: Option<&Snapshot>,
    pad: Option<&GamepadReading>,
    keys: [f64; 5],
    mute: bool,
) -> ([f64; 4], (String, Tone), (String, Tone)) {
    let keyboard_selected = snap.is_some_and(|s| s.input_source == InputSource::Keyboard);
    let phys = if keyboard_selected {
        [keys[0], keys[1], keys[2], keys[3]]
    } else {
        pad.map_or([0.0; 4], |p| [p.lx, p.ly, p.rx, p.ry])
    };
    if mute {
        return (
            phys,
            ("MANDO MUDO".into(), Tone::Warn),
            ("mira MENÚ → MANDO".into(), Tone::Warn),
        );
    }
    let head = if snap.is_some_and(manual_keyboard) || keyboard_selected && snap.is_some() {
        ("Teclado".to_string(), Tone::Info)
    } else if pad.is_some() {
        ("MANDO".to_string(), Tone::Quiet)
    } else {
        ("SIN MANDO".to_string(), Tone::Warn)
    };
    if let Some(s) = snap {
        if in_link(s.stage) {
            if s.dry {
                return (phys, head, ("no van al dron".into(), Tone::Info));
            }
            if s.awaiting_neutral {
                return (phys, head, ("centra los sticks".into(), Tone::Warn));
            }
            if let Some(problem) = send_problem(s) {
                return ([0.; 4], head, (problem.into(), Tone::Warn));
            }
            if s.control_tx.is_some_and(|tx| tx.last == StickSend::Idle) {
                return ([0.; 4], head, ("Sin envío".into(), Tone::Warn));
            }
            let [roll, pitch, throttle, yaw] = s.last_sticks;
            let sent = [yaw, throttle, roll, pitch].map(|v| (v as f64 - CH_CENTER as f64) / 660.0);
            return (sent, head, ("Envío local".into(), Tone::Quiet));
        }
    }
    (
        phys,
        head,
        if pad.is_some() {
            ("sticks del mando".into(), Tone::Quiet)
        } else {
            ("teclado".into(), Tone::Quiet)
        },
    )
}

/// Texto de una celda de telemetría: sin dato es «—», nunca un cero inventado.
pub fn format_cell(value: Option<&str>) -> String {
    match value {
        None => "—".into(),
        Some(v) => v.to_string(),
    }
}

/// Línea de diagnóstico del mando (ranura, otras ranuras, quién lo retiene).
pub fn pad_diagnostics(slot: Option<u8>, others: &[u8], hogs: &[String]) -> String {
    let mut parts = vec![match slot {
        Some(s) => format!("conectado (ranura XInput {s})"),
        None => "no detectado".into(),
    }];
    if !others.is_empty() {
        parts.push(format!(
            "otras ranuras: {}",
            others
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !hogs.is_empty() {
        parts.push(format!("lo retiene: {}", hogs.join(", ")));
    }
    parts.join(" · ")
}

/// Modo de vuelo acortado para el chip de la barra.
pub fn mode_chip(snap: Option<&Snapshot>) -> String {
    let Some(s) = snap else {
        return "NORMAL · 60%".into();
    };
    let gain = (s.gain * 100.0).round() as i64;
    format!(
        "{} · {gain}%",
        if s.sport_mode { "SPORT" } else { "NORMAL" }
    )
}

// ---------------------------------------------------------------------------
// Tanda A: salud del enlace y prevuelo bloqueante
// ---------------------------------------------------------------------------

/// Motivo por el que NO se debe despegar (None = prevuelo OK).
/// Solo información disponible: si falta un dato, no se inventa un OK.
/// Prevuelo con los ajustes por defecto (tests y llamantes sin Settings).
#[cfg_attr(not(test), allow(dead_code))]
pub fn preflight_block(snap: &Snapshot) -> Option<String> {
    preflight_block_with_options(snap, false, &Settings::default())
}

/// Solo el Neo consume los ejes del teclado en este flujo de despegue.
/// Sin mando, siempre se exige una pulsación de T y confirmación aparte.
pub fn neo_keyboard(snap: &Snapshot) -> bool {
    snap.input_source == cometa_core::settings::InputSource::Keyboard
        && matches!(snap.method.as_str(), "ble" | "wifi" | "udp")
}

/// Explicit keyboard source also drives MAVLink manual control (no Neo T
/// confirmation path there, so the gate only requires the selected source).
pub fn manual_keyboard(snap: &Snapshot) -> bool {
    snap.input_source == cometa_core::settings::InputSource::Keyboard
        && matches!(snap.method.as_str(), "ble" | "wifi" | "udp" | "mavlink")
}

/// Variante con el modo explícito VUELO SIN GPS. Solo se saltan los requisitos
/// de posición: batería, enlace, neutral, SEGURO y fuente de control siguen bloqueando.
/// Los umbrales salen de Settings, igual que en el driver (no constantes locales).
pub fn preflight_block_with_options(
    snap: &Snapshot,
    allow_no_gps: bool,
    settings: &Settings,
) -> Option<String> {
    use cometa_core::session::PreflightHold;
    if let Some(hold) = snap.preflight_hold(settings.batt_land_soc) {
        return Some(match hold {
            PreflightHold::Neutral => "Centra sticks y suelta botones (0,25 s de neutro)".into(),
            PreflightHold::Link => "Falta enlace Wi-Fi del dron o telemetría reciente".into(),
            PreflightHold::LowBattery(level, _) => {
                format!("Batería {level}% demasiado baja para despegar")
            }
            _ => hold.message(),
        });
    }
    let osd = snap.osd.as_ref()?;
    let need = settings.gps_takeoff_min;
    let stable_s = settings.gps_stable_s.ceil() as u32;
    if !snap.pad_connected && !manual_keyboard(snap) {
        return Some("Sin mando · Conecta un mando y compruébalo en F5".into());
    }
    // Home point y GPS son requisitos del Neo (RTH por GPS). Un FC MSP/MAVLink
    // vuela en acro/angle sin GPS: exigírselos dejaba DESPEGAR bloqueado para
    // siempre.
    let gps_dron = !allow_no_gps && !matches!(snap.method.as_str(), "msp" | "mavlink");
    if gps_dron && !snap.home.as_ref().is_some_and(|home| home.homepoint_set) {
        return Some("Sin punto de retorno · RTH no disponible".into());
    }
    // Los gates de GPS solo aplican a un dron que depende de GPS para volver.
    if gps_dron && osd.sats < 6 {
        return Some(format!(
            "GPS débil ({} satélites): el RTH puede fallar",
            osd.sats
        ));
    }
    if gps_dron && osd.sats < need {
        return Some(format!(
            "GPS débil · {} de {need} satélites · {stable_s} s de estabilidad",
            osd.sats
        ));
    }
    if gps_dron && snap.gps_streak_s < stable_s {
        return Some(format!(
            "GPS inestable · {} de {stable_s} s",
            snap.gps_streak_s
        ));
    }
    None
}

/// El permiso se limita al método de control y al estado de posición mostrados.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeoffConsent {
    pub keyboard: bool,
    pub no_gps: bool,
}

#[derive(Debug, PartialEq)]
pub enum TakeoffGate {
    Go,
    Confirm(TakeoffConsent),
    Blocked(String),
}

pub fn takeoff_gate(snap: &Snapshot, settings: &Settings) -> TakeoffGate {
    let no_gps = match preflight_block_with_options(snap, false, settings) {
        None => false,
        Some(_) if preflight_block_with_options(snap, true, settings).is_none() => true,
        Some(why) => return TakeoffGate::Blocked(why),
    };
    let keyboard = neo_keyboard(snap);
    if keyboard || no_gps {
        TakeoffGate::Confirm(TakeoffConsent { keyboard, no_gps })
    } else {
        TakeoffGate::Go
    }
}

pub fn needs_no_gps_mode(snap: &Snapshot, settings: &Settings) -> bool {
    preflight_block_with_options(snap, false, settings).is_some()
        && preflight_block_with_options(snap, true, settings).is_none()
}

/// Perfil de enlace MAVLink elegido por el endpoint. `serial:` no es un perfil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MavlinkProfile {
    /// Endpoint vacío, serie, o un UDP que no es el preset ni SITL.
    Unvalidated,
    /// `udpout:<ip>:14550`. El GCS transmite primero. El componente 68 no es el vehículo.
    DroneBridge,
    /// `udpin:<host>:<puerto>` para SITL y uso avanzado.
    Sitl,
}

/// Motivo por el que el piloto no sale de SEGURO o no puede mandar despegue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MavlinkHold {
    UnvalidatedProfile,
    NoVehicle,
    NoStickCapability,
    NoCommandCapability,
}

impl MavlinkHold {
    /// Clave de `ui.tsv`. La UI la traduce; el registro usa `log_reason`.
    pub fn message(self) -> &'static str {
        match self {
            Self::UnvalidatedProfile => "Perfil sin validar: SEGURO y sin control.",
            Self::NoVehicle => "Sin vehículo: el puente no abre el mando.",
            Self::NoStickCapability => "El driver no declara control de sticks.",
            Self::NoCommandCapability => "El driver no declara despegue.",
        }
    }

    /// Subtítulo corto del raíl.
    pub fn short(self) -> &'static str {
        match self {
            Self::UnvalidatedProfile => "sin validar",
            Self::NoVehicle => "sin vehículo",
            Self::NoStickCapability => "sin sticks",
            Self::NoCommandCapability => "sin despegue",
        }
    }

    pub fn log_reason(self) -> &'static str {
        match self {
            Self::UnvalidatedProfile => "unvalidated_profile",
            Self::NoVehicle => "no_vehicle",
            Self::NoStickCapability => "no_stick_capability",
            Self::NoCommandCapability => "no_command_capability",
        }
    }
}

/// Host del preset DroneBridge: unicast, sin puerto y sin `0.0.0.0`.
pub fn bridge_host_ok(host: &str) -> bool {
    let host = host.trim();
    host_token(host) && host != "0.0.0.0" && host != "255.255.255.255" && host != "::"
}

/// `udpout:<host>:14550` usando el puerto que publica el driver.
pub fn dronebridge_endpoint(host: &str) -> Option<String> {
    let host = host.trim();
    bridge_host_ok(host).then(|| cometa_core::drivers::mavlink::dronebridge_preset(host))
}

pub fn mavlink_profile(endpoint: &str) -> MavlinkProfile {
    let endpoint = endpoint.trim();
    if let Some(rest) = endpoint.strip_prefix("udpout:") {
        if let Some((host, port)) = split_host_port(rest) {
            if port == cometa_core::drivers::mavlink::DRONEBRIDGE_UDP_PORT && bridge_host_ok(host) {
                return MavlinkProfile::DroneBridge;
            }
        }
        return MavlinkProfile::Unvalidated;
    }
    if let Some(rest) = endpoint.strip_prefix("udpin:") {
        if split_host_port(rest).is_some_and(|(host, _)| host_token(host)) {
            return MavlinkProfile::Sitl;
        }
    }
    MavlinkProfile::Unvalidated
}

fn host_token(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn split_host_port(rest: &str) -> Option<(&str, u16)> {
    let (host, port) = rest.rsplit_once(':')?;
    let port = port.parse().ok()?;
    (port != 0).then_some((host, port))
}

/// Hay un vehículo, no solo el heartbeat del puente. Exige telemetría fresca.
pub fn mavlink_vehicle_live(snap: &Snapshot) -> bool {
    snap.stage == Stage::Live
        && snap.link_health.is_some()
        && snap.control_ready()
        && snap.osd.is_some()
}

/// El neutro de 0,25 s se ve cuando el piloto ya salió de SEGURO y el driver aún no abre sticks.
pub fn neutral_hold_visible(snap: &Snapshot) -> bool {
    snap.awaiting_neutral && !snap.dry
}

/// Salir de SEGURO: perfil DroneBridge o SITL, telemetría de vehículo y `Capabilities.sticks`.
/// No arma ni despega. Sin perfil o sin vehículo, se queda en SEGURO.
pub fn mavlink_leave_safe(
    endpoint: &str,
    caps: Capabilities,
    snap: &Snapshot,
) -> Result<(), MavlinkHold> {
    if !matches!(
        mavlink_profile(endpoint),
        MavlinkProfile::DroneBridge | MavlinkProfile::Sitl
    ) {
        return Err(MavlinkHold::UnvalidatedProfile);
    }
    if !caps.telemetry || !mavlink_vehicle_live(snap) {
        return Err(MavlinkHold::NoVehicle);
    }
    if !caps.sticks {
        return Err(MavlinkHold::NoStickCapability);
    }
    Ok(())
}

/// Despegue explícito. Las capabilities mandan: sin `commands` no hay orden.
pub fn mavlink_commands(
    endpoint: &str,
    caps: Capabilities,
    snap: &Snapshot,
) -> Result<(), MavlinkHold> {
    mavlink_leave_safe(endpoint, caps, snap)?;
    if !caps.commands {
        return Err(MavlinkHold::NoCommandCapability);
    }
    Ok(())
}

/// Salud del enlace en lenguaje de piloto, para chip/panel.
pub fn link_health_line(
    health: Option<&cometa_core::link_health::LinkHealth>,
    fps: f32,
) -> (String, Tone) {
    use cometa_core::link_health::LinkQuality;
    let Some(h) = health else {
        return ("—".into(), Tone::Quiet);
    };
    let tone = match h.quality {
        LinkQuality::Good => Tone::Ok,
        LinkQuality::Fair => Tone::Warn,
        LinkQuality::Poor => Tone::Danger,
        LinkQuality::Unknown => Tone::Quiet,
    };
    let mut text = h.chip_es(fps);
    if let Some(stall) = h.video_stall_s {
        if stall > 1.0 {
            text.push_str(&format!(" · sin frames {stall:.1} s"));
        }
    }
    if h.queue_drops > 0 {
        text.push_str(&format!(" · {} bloques descartados", h.queue_drops));
    }
    (text, tone)
}

/// ¿El vídeo muestra signos de degradación (para un aviso ámbar preventivo)?
pub fn video_unstable(health: Option<&cometa_core::link_health::LinkHealth>) -> bool {
    let Some(h) = health else { return false };
    h.queue_drops > 0
        || h.video_stall_s.map(|s| s > 1.0).unwrap_or(false)
        || h.keyframe_age_s.map(|s| s < 2.0).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cometa_core::demo::demo_snapshot;
    use cometa_core::flight::decode_osd;

    #[test]
    fn driver_badge_describes_active_session() {
        assert_eq!(driver_badge("ble", true), "DEMO");
        assert_eq!(driver_badge("crsf", false), "ELRS");
        assert_eq!(driver_badge("unknown", false), "ENLACE");
        assert_eq!(driver_badge("", false), "SIN DRON");
        assert_eq!(driver_badge("ble", false), "DJI NEO");
        assert_eq!(driver_badge("msp", false), "BETAFLIGHT");
        assert_eq!(driver_badge("mavlink", false), "MAVLINK");
    }
    fn keys(list: &[Key]) -> HashSet<Key> {
        list.iter().copied().collect()
    }

    #[test]
    fn keyboard_axes_wasd_arrows_qe() {
        assert_eq!(keyboard_axes(&keys(&[])), [0.0; 5]);
        assert_eq!(
            keyboard_axes(&keys(&[Key::W, Key::D, Key::ArrowUp, Key::E])),
            [1.0, 1.0, 0.0, 1.0, 1.0]
        );
        assert_eq!(
            keyboard_axes(&keys(&[
                Key::S,
                Key::A,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::Q
            ])),
            [-1.0, -1.0, -1.0, -1.0, -1.0]
        );
    }

    #[test]
    fn video_target_fits_and_never_enlarges() {
        // Ampliar es cosa de la página.
        assert_eq!(video_target_size(640, 360, 2000, 1000, false), None);
        // Frame grande a ventana pequeña: reduce manteniendo aspecto.
        assert_eq!(
            video_target_size(1920, 1080, 960, 540, false),
            Some((960, 540))
        );
        // Fill recorta: usa el mayor factor.
        assert_eq!(
            video_target_size(1920, 1080, 960, 720, true),
            Some((1280, 720))
        );
        // Mismo tamaño (±2): no se pide escalado.
        assert_eq!(video_target_size(1920, 1080, 1920, 1080, false), None);
        assert_eq!(video_target_size(0, 1080, 960, 540, false), None);
    }

    #[test]
    fn pipeline_and_checklist_with_demo() {
        let snap = demo_snapshot();
        let states = pipeline_states(Some(&snap), "demo", true);
        assert!(states.iter().all(|(_, ok)| *ok), "{states:?}");
        let items = checklist_items(Some(&snap), "demo");
        assert_eq!(items.len(), 7, "la fila de DJI Fly salió del checklist");
        assert_eq!(items[6].1, CheckState::Ok); // vídeo sincronizado
        assert!(!cold_recovery_required(Some(&snap)));
    }

    #[test]
    fn cold_recovery_needs_six_seconds_without_control() {
        let mut snap = demo_snapshot();
        snap.session_age_s = Some(6.5);
        snap.authority = Some(cometa_core::flight::LinkState::Denied);
        assert!(cold_recovery_required(Some(&snap)));
        snap.flew_this_session = true;
        assert!(!cold_recovery_required(Some(&snap)));
        assert_eq!(cold_recovery_steps(false).len(), 4);
        assert!(cold_recovery_steps(true)[1].0.contains("SOLO UDP"));
    }

    #[test]
    fn connection_summary_states() {
        assert_eq!(
            connection_summary(None, "idle", "", false, 0.0).0,
            "SIN ENLACE"
        );
        assert_eq!(
            connection_summary(Some(&demo_snapshot()), "demo", "", true, 30.0).0,
            "DEMO · SIN DRON"
        );
        let mut snap = demo_snapshot();
        snap.link_age_s = Some(5.2);
        let (title, tone, text) = connection_summary(Some(&snap), "", "", false, 0.0);
        assert_eq!(title, "ENLACE PERDIDO");
        assert_eq!(tone, Tone::Danger);
        assert!(text.contains("5 s"));
        snap.link_age_s = Some(0.01);
        snap.authority = None;
        assert_eq!(
            connection_summary(Some(&snap), "", "", false, 0.0).0,
            "DRON NO LISTO"
        );
        snap.authority = Some(cometa_core::flight::LinkState::Granted);
        assert_eq!(
            connection_summary(Some(&snap), "", "", false, 0.0).0,
            "CONTROL LISTO"
        );
        assert_eq!(
            connection_summary(Some(&snap), "", "", true, 29.0).0,
            "EN VIVO"
        );
    }

    /// El paso «pulsa el botón» es el que ve quien empareja: su título y su
    /// explicación deben ser frases de `ui.tsv`, o en inglés se quedan en español.
    #[test]
    fn button_prompt_is_translatable() {
        let (title, tone, text) = connection_summary(None, "ble_button", "", false, 0.0);
        assert_eq!(title, "PULSA EL BOTÓN DEL NEO");
        assert_eq!(tone, Tone::Warn);
        // La guardia i18n_coverage ya exige fila en ui.tsv para cada t("...") literal;
        // aquí solo se fija que el paso usa el título traducido y su explicación.
        assert!(text.starts_with("Mantenlo pulsado 2-3 s"));
        assert!(text.contains("35 s"));
    }

    #[test]
    fn warning_priority_takeoff_first() {
        let mut snap = demo_snapshot();
        let mut payload = [0u8; 39];
        payload[38] = 0x2D; // GPS desconectado
        snap.osd = decode_osd(&payload);
        let warning = warning_message(Some(&snap), 12).unwrap();
        assert_eq!(warning.title, "No puede despegar");
        assert!(
            warning.detail.starts_with("GPS desconectado"),
            "{warning:?}"
        );
        assert_eq!((warning.tone, warning.lost), (Tone::Danger, false));
        // Sin enlace manda el aviso de enlace perdido.
        let mut lost_snap = snap;
        lost_snap.link_age_s = Some(9.0);
        let warning = warning_message(Some(&lost_snap), 12).unwrap();
        assert_eq!(warning.title, "Sin datos desde hace 9 s");
        assert!(warning.lost);
        // Interbloqueo de neutral nombra lo que hay que soltar.
        let mut neutral = demo_snapshot();
        neutral.awaiting_neutral = true;
        neutral.neutral_culprit = "suelta B".into();
        let warning = warning_message(Some(&neutral), 12).unwrap();
        assert_eq!(warning.title, "Suelta B");
    }

    #[test]
    fn warning_battery_and_gps() {
        let mut snap = demo_snapshot();
        snap.batt.as_mut().unwrap().soc = 20;
        snap.osd.as_mut().unwrap().sats = 3;
        let warning = |snap: &Snapshot| {
            let found = warning_message(Some(snap), 12).unwrap();
            (found.title, found.detail, found.tone)
        };
        let expected = |title: &str, detail: &str, tone| (title.into(), detail.into(), tone);
        assert_eq!(
            warning(&snap),
            expected("Batería al 20 %", "Ve pensando en volver.", Tone::Warn)
        );
        snap.batt.as_mut().unwrap().soc = 16;
        assert_eq!(
            warning(&snap),
            expected("Batería al 16 %", "Aterriza ya.", Tone::Danger)
        );
        // On the ground the same battery only matters once it is nearly empty.
        let osd = snap.osd.as_mut().unwrap();
        (osd.motor_on, osd.in_air) = (false, false);
        assert_eq!(
            warning(&snap),
            expected("Batería al 16 %", "Carga antes de volar.", Tone::Danger)
        );
        snap.batt.as_mut().unwrap().soc = 20;
        assert!(warning_message(Some(&snap), 12).is_none_or(|w| !w.title.contains("Batería")));
        snap.osd.as_mut().unwrap().motor_on = true;
        snap.batt.as_mut().unwrap().soc = 80;
        assert_eq!(warning(&snap).0, "GPS débil: 3 satélites");
    }

    #[test]
    fn sticks_view_sent_channels_when_linked() {
        let snap = demo_snapshot();
        let (vals, (_head, _), (detail, _)) = sticks_view(Some(&snap), None, [0.0; 5], false);
        // El visor no puede acreditar ejecución por parte del dron.
        assert_eq!(snap.last_sticks, cometa_core::flight::NEUTRAL_STICKS);
        assert!(vals.iter().all(|v| v.abs() < 1e-9), "{vals:?}");
        assert_eq!(detail, "Envío local");
    }

    #[test]
    fn chip_and_mode_texts() {
        assert_eq!(
            chip_summary("EN VIVO", Some(&demo_snapshot()), "", 29.0),
            "12 ms · 29 fps"
        );
        assert_eq!(
            chip_summary("CONECTANDO", None, "wifi", 0.0),
            "Entrando en su Wi-Fi"
        );
        assert_eq!(mode_chip(Some(&demo_snapshot())), "NORMAL · 60%");
        assert_eq!(format_cell(None), "—");
        assert_eq!(format_cell(Some("12.4")), "12.4");
        assert_eq!(
            pad_diagnostics(Some(0), &[1], &["steam.exe".into()]),
            "conectado (ranura XInput 0) · otras ranuras: 1 · lo retiene: steam.exe"
        );
    }

    #[test]
    fn elrs_status_never_advertises_wifi_recovery() {
        let mut s = Snapshot {
            method: "crsf".into(),
            stage: Stage::Connecting,
            session_age_s: Some(12.0),
            ..Default::default()
        };
        let status = |s: &Snapshot| connection_summary(Some(s), "connecting", "", false, 0.0);
        assert_eq!(status(&s).0, "ESPERANDO ELRS");
        s.dry = false;
        assert!(warning_message(Some(&s), 20).unwrap().lost);
        s.dry = true;
        assert!(warning_message(Some(&s), 20).is_none_or(|w| !w.lost));
        s.stage = Stage::Live;
        s.status_text = "ELRS 85 %".into();
        assert_eq!(status(&s).2, s.status_text);
        assert!(!cold_recovery_required(Some(&s)));
        s.stage = Stage::Error;
        s.error = "Sin datos".into();
        assert_eq!(status(&s).2, "Sin datos");
    }

    #[test]
    fn gps_message_uses_the_configured_window() {
        let mut s = demo_snapshot();
        s.osd.as_mut().unwrap().sats = 8;
        let settings = Settings {
            gps_stable_s: 27.0,
            ..Default::default()
        };
        assert!(preflight_block_with_options(&s, false, &settings)
            .unwrap()
            .contains("27 s"));
    }

    #[test]
    fn preflight_blocks_without_essentials() {
        let mut s = demo_snapshot();
        assert_eq!(preflight_block(&s), None);
        s.landing_active = true;
        assert!(
            matches!(takeoff_gate(&s,&Settings::default()), TakeoffGate::Blocked(why) if why.contains("aterrizaje"))
        );
        s.landing_active = false;
        s.dry = true;
        assert!(preflight_block(&s).unwrap().contains("SEGURO"));
        s.dry = false;
        s.awaiting_neutral = true;
        assert!(preflight_block(&s).unwrap().contains("neutro"));
        s.awaiting_neutral = false;
        s.home = None;
        assert!(preflight_block(&s).unwrap().contains("punto de retorno"));
        s.home = demo_snapshot().home;
        s.osd.as_mut().unwrap().sats = 3;
        assert!(preflight_block(&s).unwrap().contains("GPS"));
        s.osd.as_mut().unwrap().sats = 8;
        assert!(
            preflight_block(&s)
                .unwrap()
                .contains("8 de 12 satélites · 10 s de estabilidad"),
            "el mensaje de prevuelo debe reflejar los requisitos configurados"
        );
        s.osd.as_mut().unwrap().sats = 14;
        s.gps_streak_s = 4;
        assert!(
            preflight_block(&s)
                .unwrap()
                .contains("GPS inestable · 4 de 10 s"),
            "F1.9: 14 sats con racha corta también avisan en el prevuelo"
        );
        s.gps_streak_s = 12;
        s.batt.as_mut().unwrap().soc = 11; // por debajo del batt_land_soc por defecto (12)
        assert!(preflight_block(&s).unwrap().contains("Batería"));
        s.batt.as_mut().unwrap().soc = 62;
        s.pad_connected = false;
        s.input_source = InputSource::Keyboard;
        for method in ["ble", "wifi", "udp"] {
            s.method = method.into();
            assert_eq!(
                takeoff_gate(&s, &Settings::default()),
                TakeoffGate::Confirm(TakeoffConsent {
                    keyboard: true,
                    no_gps: false
                })
            );
        }
        // MAVLink comparte el teclado explícito sin confirmación T de Neo.
        s.method = "mavlink".into();
        assert_eq!(takeoff_gate(&s, &Settings::default()), TakeoffGate::Go);
        s.input_source = InputSource::Gamepad;
        for method in ["msp", "mavlink", "crsf", ""] {
            s.method = method.into();
            assert!(preflight_block(&s).unwrap().contains("mando"));
        }
    }

    #[test]
    fn damaged_video_takes_priority_over_keyboard_and_missing_home() {
        let mut s = demo_snapshot();
        s.home = None;
        s.pad_connected = false;
        s.input_source = InputSource::Keyboard;
        s.video_recovering = true;
        let st = Settings::default();
        assert!(
            matches!(takeoff_gate(&s, &st), TakeoffGate::Blocked(why) if why.contains("vídeo"))
        );
        s.video_recovering = false;
        assert_eq!(
            takeoff_gate(&s, &st),
            TakeoffGate::Confirm(TakeoffConsent {
                keyboard: true,
                no_gps: true
            })
        );
    }

    #[test]
    fn poor_link_is_not_hidden_by_missing_home_or_controller() {
        let mut s = demo_snapshot();
        s.home = None;
        s.pad_connected = false;
        s.link_health = Some(cometa_core::link_health::LinkHealth::evaluate(
            Some(5.0),
            None,
            None,
            0,
            0,
            0,
            0,
            0,
            None,
            None,
        ));
        assert!(matches!(
            takeoff_gate(&s, &Settings::default()),
            TakeoffGate::Blocked(why) if why.contains("Enlace degradado")
        ));
    }

    #[test]
    fn no_gps_mode_skips_only_position_gates() {
        let mut s = demo_snapshot();
        s.home = None;
        s.osd.as_mut().unwrap().sats = 0;
        s.gps_streak_s = 0;
        assert!(
            preflight_block(&s).is_some(),
            "sin GPS debe bloquear por defecto"
        );
        assert_eq!(
            preflight_block_with_options(&s, true, &Settings::default()),
            None,
            "el modo explícito sí permite despegar"
        );
        assert!(needs_no_gps_mode(&s, &Settings::default()));
        s.batt.as_mut().unwrap().soc = 12;
        assert!(
            preflight_block_with_options(&s, true, &Settings::default())
                .unwrap()
                .contains("Batería"),
            "la batería NO se puede saltar"
        );
        assert!(
            !needs_no_gps_mode(&s, &Settings::default()),
            "no es solo GPS: no ofrecer el bypass"
        );
    }

    #[test]
    fn takeoff_without_gps_always_asks_even_with_the_mode_on() {
        let mut s = demo_snapshot();
        s.home = None;
        s.osd.as_mut().unwrap().sats = 0;
        s.gps_streak_s = 0;
        let mut st = Settings::default();
        assert_eq!(
            takeoff_gate(&s, &st),
            TakeoffGate::Confirm(TakeoffConsent {
                keyboard: false,
                no_gps: true
            })
        );
        st.allow_no_gps_flight = true;
        assert_eq!(
            takeoff_gate(&s, &st),
            TakeoffGate::Confirm(TakeoffConsent {
                keyboard: false,
                no_gps: true
            }),
            "con el modo activo también se confirma"
        );
        s.batt.as_mut().unwrap().soc = 12;
        assert!(matches!(takeoff_gate(&s, &st), TakeoffGate::Blocked(w) if w.contains("Batería")));
        assert_eq!(takeoff_gate(&demo_snapshot(), &st), TakeoffGate::Go);
    }

    #[test]
    fn link_health_and_unstable_video() {
        use cometa_core::link_health::{LinkHealth, LinkQuality};
        let good = LinkHealth::evaluate(
            Some(0.02),
            Some(50.0),
            Some(20.0),
            100,
            0,
            0,
            0,
            0,
            Some(0.02),
            Some(5.0),
        );
        assert_eq!(good.quality, LinkQuality::Good);
        let (text, tone) = link_health_line(Some(&good), 30.0);
        assert_eq!(text, "20 ms · 50 Hz · 30 fps");
        assert_eq!(tone, Tone::Ok);
        assert!(!video_unstable(Some(&good)));
        let bad = LinkHealth::evaluate(
            Some(0.02),
            Some(50.0),
            Some(20.0),
            100,
            2,
            2,
            0,
            0,
            Some(1.5),
            Some(0.5),
        );
        assert!(video_unstable(Some(&bad)));
        assert_eq!(link_health_line(Some(&bad), 30.0).1, Tone::Danger);
        assert_eq!(link_health_line(None, 0.0), ("—".into(), Tone::Quiet));
    }

    fn live_mavlink() -> Snapshot {
        use cometa_core::link_health::LinkHealth;
        let mut s = demo_snapshot();
        s.method = "mavlink".into();
        s.dry = true;
        s.serial_hex = "sys1".into();
        // What the driver publishes in SEGURO: the vehicle link grants the authority.
        s.authority = cometa_core::drivers::mavlink::vehicle_authority(true, true);
        s.link_health = Some(LinkHealth::evaluate(
            Some(0.1),
            None,
            None,
            0,
            0,
            0,
            0,
            0,
            None,
            None,
        ));
        if let Some(osd) = s.osd.as_mut() {
            osd.motor_on = false;
            osd.in_air = false;
            osd.on_ground = true;
        }
        s
    }

    fn stick_caps(commands: bool) -> cometa_core::driver::Capabilities {
        cometa_core::driver::Capabilities {
            telemetry: true,
            sticks: true,
            commands,
            ..cometa_core::driver::Capabilities::default()
        }
    }

    #[test]
    fn dronebridge_preset_is_udpout_14550_and_udpin_stays_sitl() {
        assert_eq!(
            dronebridge_endpoint("10.0.0.8").as_deref(),
            Some("udpout:10.0.0.8:14550")
        );
        assert_eq!(
            dronebridge_endpoint("  10.0.0.8  ").as_deref(),
            Some("udpout:10.0.0.8:14550")
        );
        assert_eq!(
            mavlink_profile("udpout:10.0.0.8:14550"),
            MavlinkProfile::DroneBridge
        );
        assert_eq!(mavlink_profile("udpin:0.0.0.0:14550"), MavlinkProfile::Sitl);
        assert_eq!(
            mavlink_profile("udpin:127.0.0.1:14550"),
            MavlinkProfile::Sitl
        );
        assert_eq!(
            mavlink_profile("serial:COM4:57600"),
            MavlinkProfile::Unvalidated
        );
        assert_eq!(
            mavlink_profile("udpout:10.0.0.8:14551"),
            MavlinkProfile::Unvalidated
        );
        assert_eq!(
            mavlink_profile("udpout:0.0.0.0:14550"),
            MavlinkProfile::Unvalidated
        );
        assert_eq!(
            mavlink_profile("udpout::14550"),
            MavlinkProfile::Unvalidated
        );
        assert_eq!(mavlink_profile(""), MavlinkProfile::Unvalidated);
        assert!(dronebridge_endpoint("0.0.0.0").is_none());
        assert!(dronebridge_endpoint("").is_none());
        assert!(dronebridge_endpoint("10.0.0.8:14550").is_none());
    }

    #[test]
    fn a_live_mavlink_vehicle_can_leave_safe_and_never_asks_for_wifi_recovery() {
        let mut snap = live_mavlink();
        assert!(snap.dry && snap.control_ready());
        assert_eq!(
            mavlink_leave_safe("udpout:10.0.0.8:14550", stick_caps(true), &snap),
            Ok(())
        );
        assert_eq!(
            connection_summary(Some(&snap), "", "", false, 0.0).0,
            "CONTROL LISTO"
        );
        // Linked but without a position yet: wait for the vehicle, never re-pair.
        snap.osd = None;
        snap.authority = None;
        snap.session_age_s = Some(30.0);
        assert!(!cold_recovery_required(Some(&snap)));
        let (title, tone, _) = connection_summary(Some(&snap), "", "", false, 0.0);
        assert_eq!((title.as_str(), tone), ("ESPERANDO VEHÍCULO", Tone::Info));
    }

    #[test]
    fn safe_stays_on_without_a_validated_profile_or_vehicle() {
        let snap = live_mavlink();
        let caps = stick_caps(true);
        assert_eq!(
            mavlink_leave_safe("serial:/dev/ttyUSB0:57600", caps, &snap),
            Err(MavlinkHold::UnvalidatedProfile)
        );
        assert_eq!(
            mavlink_leave_safe("udpout:10.0.0.8:14540", caps, &snap),
            Err(MavlinkHold::UnvalidatedProfile)
        );
        let mut blind = snap.clone();
        blind.osd = None;
        blind.link_health = None;
        blind.stage = Stage::Connecting;
        assert_eq!(
            mavlink_leave_safe("udpout:10.0.0.8:14550", caps, &blind),
            Err(MavlinkHold::NoVehicle)
        );
        assert!(!neutral_hold_visible(&snap));
    }

    #[test]
    fn capabilities_gate_sticks_and_takeoff_and_neutral_is_visible() {
        let endpoint = "udpout:10.0.0.8:14550";
        let mut snap = live_mavlink();
        let mut caps = stick_caps(true);
        caps.sticks = false;
        assert_eq!(
            mavlink_leave_safe(endpoint, caps, &snap),
            Err(MavlinkHold::NoStickCapability)
        );
        caps.sticks = true;
        caps.commands = false;
        assert_eq!(mavlink_leave_safe(endpoint, caps, &snap), Ok(()));
        assert_eq!(
            mavlink_commands(endpoint, caps, &snap),
            Err(MavlinkHold::NoCommandCapability)
        );
        caps.commands = true;
        assert_eq!(mavlink_commands(endpoint, caps, &snap), Ok(()));
        snap.dry = false;
        snap.awaiting_neutral = true;
        assert!(neutral_hold_visible(&snap));
    }
}
