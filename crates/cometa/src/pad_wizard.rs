//! Controller wizard: maps any pad or RC radio (EdgeTX/Radiomaster in joystick mode)
//! by asking the pilot to move each stick and press each control. The map is saved
//! per controller and the gamepad thread reads through it from then on.

use std::collections::HashMap;

use crate::i18n::text;
use cometa_core::padmap::{Capture, PadMap};
use cometa_core::sticks::{
    XINPUT_A, XINPUT_B, XINPUT_BACK, XINPUT_LEFT_SHOULDER, XINPUT_RIGHT_SHOULDER, XINPUT_START,
    XINPUT_X, XINPUT_Y,
};
use serde_json::{json, Value};

/// What the pilot is asked to do for lx, ly, rx, ry (the order PadMap keeps them).
const STICKS: [&str; 4] = [
    "Mueve la palanca izquierda a la derecha y mantenla",
    "Mueve la palanca izquierda hacia arriba y mantenla",
    "Mueve la palanca derecha a la derecha y mantenla",
    "Mueve la palanca derecha hacia arriba y mantenla",
];

/// The controls asked for after the sticks, and the XInput button each stands for.
const CONTROLS: [(u16, &str); 8] = [
    (XINPUT_Y, "Despegar"),
    (XINPUT_B, "Aterrizar"),
    (XINPUT_BACK, "Aterrizar ya (mantener 1 s)"),
    (XINPUT_START, "Modo sport"),
    (XINPUT_A, "Foto"),
    (XINPUT_X, "Grabar vídeo"),
    (XINPUT_RIGHT_SHOULDER, "Subir la cámara"),
    (XINPUT_LEFT_SHOULDER, "Bajar la cámara"),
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
    pub(crate) fn feed(&mut self, raw: Vec<(u32, f64)>) {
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

    /// The button of the page: past the calibration once every axis has moved,
    /// and past a control the pilot's radio does not have.
    pub(crate) fn advance(&mut self) {
        if self.can_advance() {
            self.next();
        }
    }

    fn can_advance(&self) -> bool {
        match self.step {
            0 => self.cap.sticks_seen() >= STICKS.len(),
            s => s > STICKS.len() && s < DONE,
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
    pub(crate) fn restart(&mut self) {
        let fresh = Self::new(self.key.clone(), self.name.clone());
        let cap = std::mem::take(&mut self.cap);
        *self = Self { cap, ..fresh };
    }

    /// The map to save, only from the summary.
    pub(crate) fn finished(&self) -> Option<&PadMap> {
        (self.step == DONE).then_some(&self.map)
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn view(&self) -> Value {
        let id = |mask: u16| button_name(mask);
        let control = (self.step > STICKS.len() && self.step < DONE)
            .then(|| CONTROLS[self.step - 1 - STICKS.len()]);
        let prompt = match self.step {
            0 => text("Mueve las dos palancas en círculo hasta los topes y suéltalas. Si el gas no tiene muelle, déjalo abajo."),
            s if s <= STICKS.len() => text(STICKS[s - 1]),
            DONE => text("Prueba las palancas y los controles antes de guardar"),
            _ => text(control.map_or("", |c| c.1)),
        };
        // What the map being made already reads, for trying it before saving.
        let live = (self.step == DONE)
            .then(|| self.map.read(&self.cap.last()))
            .flatten();
        json!({
            "step": self.step,
            "total": DONE + 1,
            "name": self.name,
            "prompt": prompt,
            "stick": (1..=STICKS.len()).contains(&self.step).then(|| self.step - 1),
            "control": control.map(|c| id(c.0)),
            "seen": self.cap.sticks_seen().min(STICKS.len()),
            "advance": self.can_advance(),
            "assigned": self.map.buttons.iter().map(|(mask, _)| id(*mask)).collect::<Vec<_>>(),
            "sticks": live.map(|(sticks, _)| sticks.map(|v| (v * 100.).round() / 100.)),
            "held": live.map(|(_, buttons)| crate::app::pad::held(buttons)),
        })
    }
}

fn button_name(mask: u16) -> &'static str {
    crate::app::pad::held(mask).first().copied().unwrap_or("")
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
        assert_eq!(w.step, 0, "calibration waits for the button");
        w.advance();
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
            w.advance();
        }
        assert_eq!(w.map.buttons.len(), 1);
        assert_eq!(w.map.buttons[0].0, XINPUT_Y);
        let (sticks, buttons) = w.map.read(&w.cap.last()).unwrap();
        assert_eq!(buttons, XINPUT_Y);
        assert!(sticks[3] > 0.99, "ry still held up: {sticks:?}");
        w.restart();
        assert_eq!((w.step, w.map.buttons.len()), (0, 0));
        assert_eq!(w.cap.sticks_seen(), 4, "calibration is kept");
    }
}
