//! Controller wizard: maps any pad or RC radio (EdgeTX/Radiomaster in joystick mode)
//! by asking the pilot to move each stick and press each control. The map is saved
//! per controller and the gamepad thread reads through it from then on.

use std::collections::HashMap;

use cometa_core::padmap::{Capture, PadMap};
use cometa_core::sticks::{
    XINPUT_A, XINPUT_B, XINPUT_BACK, XINPUT_LEFT_SHOULDER, XINPUT_RIGHT_SHOULDER, XINPUT_START,
    XINPUT_X, XINPUT_Y,
};
use egui::{Ui, Vec2};

use crate::app::CometaApp;
use crate::theme::*;
use crate::widgets::{self, Kind};

/// What the pilot is asked to do for lx, ly, rx, ry (the order PadMap keeps them).
const STICKS: [&str; 4] = [
    "Mueve el stick izquierdo a la DERECHA y mantenlo",
    "Mueve el stick izquierdo ARRIBA y mantenlo",
    "Mueve el stick derecho a la DERECHA y mantenlo",
    "Mueve el stick derecho ARRIBA y mantenlo",
];

/// The controls asked for after the sticks, and the XInput button each stands for.
const CONTROLS: [(u16, &str); 8] = [
    (XINPUT_Y, "DESPEGAR"),
    (XINPUT_B, "ATERRIZAR"),
    (XINPUT_BACK, "ATERRIZAR YA (mantener 1 s)"),
    (XINPUT_START, "MODO SPORT"),
    (XINPUT_A, "FOTO"),
    (XINPUT_X, "GRABAR VÍDEO"),
    (XINPUT_RIGHT_SHOULDER, "GIMBAL ARRIBA"),
    (XINPUT_LEFT_SHOULDER, "GIMBAL ABAJO"),
];

/// Calibration, the four sticks, the controls; then the summary.
const DONE: usize = 1 + STICKS.len() + CONTROLS.len();

pub struct Wizard {
    pub key: String,
    name: String,
    step: usize,
    cap: Capture,
    /// Where every input rests once calibrated: sticks are found by leaving it.
    rest: HashMap<u32, f64>,
    /// Inputs when the current control was asked for: a control is found by changing.
    base: HashMap<u32, f64>,
    map: PadMap,
}

enum Action {
    Next,
    Skip,
    Save,
    Restart,
    Cancel,
}

impl Wizard {
    pub fn new(key: String, name: String) -> Self {
        Self {
            map: PadMap {
                name: name.clone(),
                ..PadMap::default()
            },
            key,
            name,
            step: 0,
            cap: Capture::default(),
            rest: HashMap::new(),
            base: HashMap::new(),
        }
    }

    /// Inputs already assigned: never offered for another stick or control.
    fn taken(&self) -> Vec<u32> {
        self.map
            .sticks
            .iter()
            .flatten()
            .map(|a| a.code)
            .chain(self.map.buttons.iter().map(|(_, t)| t.code))
            .collect()
    }

    /// Takes the controller's raw inputs and moves on when the stick or control asked
    /// for shows up.
    fn feed(&mut self, raw: Vec<(u32, f64)>) {
        for (code, v) in raw {
            self.cap.feed(code, v);
        }
        let taken = self.taken();
        match self.step {
            s @ 1..=4 => {
                if let Some((code, up)) = self.cap.pushed(&self.rest, &taken) {
                    self.map.sticks[s - 1] = Some(self.cap.axis(code, &self.rest, up));
                    self.next();
                }
            }
            s if s > 4 && s < DONE => {
                if let Some(t) = self.cap.flipped(&self.base, &taken) {
                    self.map.buttons.push((CONTROLS[s - 5].0, t));
                    self.next();
                }
            }
            _ => {}
        }
    }

    fn next(&mut self) {
        if self.step == 0 {
            self.rest = self.cap.last();
        }
        self.step = (self.step + 1).min(DONE);
        self.base = self.cap.last();
    }

    /// Back to the start; what calibration saw of each input's travel stays.
    fn restart(self) -> Self {
        Self {
            cap: self.cap,
            ..Self::new(self.key, self.name)
        }
    }
}

/// The wizard panel in the controller tab; it closes itself if the controller changes.
pub fn show(app: &mut CometaApp, ui: &mut Ui) {
    let Some(mut w) = app.pad_wizard.take() else {
        return;
    };
    let gamepad = app.controller.gamepad.clone();
    if !gamepad.pads().iter().any(|p| p.active && p.key == w.key) {
        gamepad.set_capture(false);
        app.toast(
            "Asistente cerrado: el mando cambió o se desconectó",
            Tone::Warn,
        );
        return;
    }
    gamepad.set_capture(true);
    w.feed(gamepad.drain_raw());
    let action = crate::menu::panel(ui, |ui| panel(&w, ui));
    match action {
        None => app.pad_wizard = Some(w),
        Some(Action::Next) | Some(Action::Skip) => {
            w.next();
            app.pad_wizard = Some(w);
        }
        Some(Action::Restart) => app.pad_wizard = Some(w.restart()),
        Some(Action::Cancel) => gamepad.set_capture(false),
        Some(Action::Save) => match gamepad.set_map(&w.key, Some(w.map.clone())) {
            Ok(()) => {
                gamepad.set_capture(false);
                app.toast(format!("Perfil «{}» guardado", w.name), Tone::Ok);
            }
            Err(e) => {
                app.toast(format!("No se pudo guardar el perfil: {e}"), Tone::Danger);
                app.pad_wizard = Some(w);
            }
        },
    }
}

fn panel(w: &Wizard, ui: &mut Ui) -> Option<Action> {
    let label = |ui: &mut Ui, text: &str, font: egui::FontId, color: egui::Color32| {
        ui.label(
            egui::RichText::new(crate::i18n::render(text))
                .font(font)
                .color(color),
        );
    };
    let button = |ui: &mut Ui, text: &str, kind: Kind, enabled: bool| {
        widgets::touch(
            ui,
            Vec2::new(150.0, CONTROL_H_LG),
            text,
            "",
            kind,
            12.0,
            0.0,
            enabled,
        )
        .clicked()
    };
    label(
        ui,
        &format!(
            "Asistente de mando · {} · paso {}/{}",
            w.name,
            w.step.min(DONE - 1) + 1,
            DONE
        ),
        head(FONT_BAR),
        TXT,
    );
    let completed = w.step.min(DONE) as f32 / DONE as f32;
    ui.add(
        egui::ProgressBar::new(completed)
            .fill(ICE)
            .desired_height(4.),
    );
    let mut action = None;
    match w.step {
        0 => {
            label(
                ui,
                "Mueve los dos sticks en círculo hasta los topes y suéltalos. \
                 Si el gas no tiene muelle, déjalo abajo. Luego pulsa SIGUIENTE.",
                proportional(FONT_BODY),
                TXT,
            );
            let seen = w.cap.sticks_seen();
            label(
                ui,
                &format!("Ejes detectados: {}/4", seen.min(4)),
                mono(FONT_LABEL),
                if seen >= 4 { GRN } else { AMB },
            );
            ui.add_space(space(1));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                if button(ui, "SIGUIENTE", Kind::Primary, seen >= 4) {
                    action = Some(Action::Next);
                }
                if button(ui, "CANCELAR", Kind::Ghost, true) {
                    action = Some(Action::Cancel);
                }
            });
        }
        s if s < DONE => {
            let ask = if s <= STICKS.len() {
                STICKS[s - 1].to_string()
            } else {
                format!(
                    "Pulsa el botón o mueve el interruptor para: {}",
                    crate::i18n::t(CONTROLS[s - 5].1)
                )
            };
            label(ui, &ask, proportional(FONT_TITLE), TXT);
            label(ui, "Esperando…", mono(FONT_LABEL), MUT);
            ui.add_space(space(1));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                // A drone needs the four sticks: only controls can be left out.
                if s > STICKS.len() && button(ui, "OMITIR", Kind::Normal, true) {
                    action = Some(Action::Skip);
                }
                if button(ui, "CANCELAR", Kind::Ghost, true) {
                    action = Some(Action::Cancel);
                }
            });
        }
        _ => {
            // Calibration saw every stick, so the map always reads here.
            let (sticks, buttons) = w.map.read(&w.cap.last()).unwrap_or_default();
            label(
                ui,
                &format!(
                    "Controles asignados: {}/{}",
                    w.map.buttons.len(),
                    CONTROLS.len()
                ),
                proportional(FONT_TITLE),
                TXT,
            );
            label(
                ui,
                &format!(
                    "{} x {:+.2} y {:+.2} · {} x {:+.2} y {:+.2}",
                    crate::i18n::t("IZQ."),
                    sticks[0],
                    sticks[1],
                    crate::i18n::t("DER."),
                    sticks[2],
                    sticks[3]
                ),
                mono(FONT_LABEL),
                TXT,
            );
            let held: Vec<&str> = CONTROLS
                .iter()
                .filter(|(mask, _)| buttons & mask != 0)
                .map(|(_, name)| *name)
                .collect();
            if held.is_empty() {
                label(
                    ui,
                    "Prueba los sticks y los controles antes de guardar.",
                    mono(FONT_LABEL),
                    MUT,
                );
            } else {
                label(ui, &held.join(" · "), mono(FONT_LABEL), ACCENT);
            }
            label(
                ui,
                "Con una radio, el gas sin muelle mantiene la altura a media carrera.",
                proportional(FONT_SMALL),
                MUT,
            );
            ui.add_space(space(1));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = TOUCH_MIN;
                if button(ui, "GUARDAR", Kind::Primary, true) {
                    action = Some(Action::Save);
                }
                if button(ui, "REPETIR", Kind::Normal, true) {
                    action = Some(Action::Restart);
                }
                if button(ui, "CANCELAR", Kind::Ghost, true) {
                    action = Some(Action::Cancel);
                }
            });
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sweep(w: &mut Wizard, code: u32, from: f64, to: f64) {
        let raw = (0..=10)
            .map(|i| (code, from + (to - from) * f64::from(i) / 10.0))
            .collect();
        w.feed(raw);
    }

    /// A radio: four stick axes (the throttle without a spring) and a switch.
    #[test]
    fn the_wizard_walks_a_radio_from_calibration_to_a_map() {
        let mut w = Wizard::new("1209:4f54:TX16S".into(), "TX16S".into());
        for code in [10, 12, 13] {
            sweep(&mut w, code, -1.0, 1.0);
            sweep(&mut w, code, 1.0, 0.0);
        }
        sweep(&mut w, 11, 1.0, -1.0);
        assert_eq!(w.step, 0, "calibration waits for SIGUIENTE");
        w.next();
        // The order a mode-2 radio is wired in is not the order asked for.
        sweep(&mut w, 13, 0.0, 1.0);
        sweep(&mut w, 13, 1.0, 0.0);
        sweep(&mut w, 11, -1.0, 1.0);
        sweep(&mut w, 10, 0.0, -1.0);
        sweep(&mut w, 10, -1.0, 0.0);
        sweep(&mut w, 12, 0.0, 1.0);
        sweep(&mut w, 12, 1.0, 0.0);
        assert_eq!(w.step, 5);
        let codes: Vec<u32> = w.map.sticks.iter().flatten().map(|a| a.code).collect();
        assert_eq!(codes, [13, 11, 10, 12]);
        assert!(w.map.sticks[2].unwrap().invert, "rx was pushed towards min");
        // Take off on a switch, skip the rest.
        w.feed(vec![(20, -1.0)]);
        assert_eq!(w.step, 5, "a switch that does not move is no answer");
        w.feed(vec![(20, 1.0)]);
        assert_eq!(w.step, 6);
        // Moving a stick is never taken for a control.
        sweep(&mut w, 12, 0.0, 1.0);
        assert_eq!(w.step, 6);
        while w.step < DONE {
            w.next();
        }
        assert_eq!(w.map.buttons.len(), 1);
        assert_eq!(w.map.buttons[0].0, XINPUT_Y);
        let (sticks, buttons) = w.map.read(&w.cap.last()).unwrap();
        assert_eq!(buttons, XINPUT_Y);
        assert!(sticks[3] > 0.99, "ry still held up: {sticks:?}");
        let w = w.restart();
        assert_eq!((w.step, w.map.buttons.len()), (0, 0));
        assert_eq!(w.cap.sticks_seen(), 4, "calibration is kept");
    }
}
