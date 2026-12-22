//! The gamepad: its sticks, its curve and the assistant that learns its buttons.
use super::*;
use crate::bridge::{act, slice, Answer, Args, Zone, DONE};
use crate::i18n::text;
use crate::pad_wizard::Wizard;
use cometa_core::sticks::{XINPUT_LEFT_THUMB, XINPUT_RIGHT_THUMB};
use serde_json::{json, Value};

pub(crate) const ZONE: Zone = Zone {
    open: |_| {},
    slices: &[slice("pad_live", 0, live), slice("pad", 200, pad)],
    command,
    #[cfg(test)]
    scenes,
};

/// The names the page draws the controls by.
const BUTTONS: [(u16, &str); 14] = [
    (XINPUT_A, "a"),
    (XINPUT_B, "b"),
    (XINPUT_X, "x"),
    (XINPUT_Y, "y"),
    (XINPUT_BACK, "back"),
    (XINPUT_START, "start"),
    (cometa_core::sticks::XINPUT_LEFT_SHOULDER, "lb"),
    (cometa_core::sticks::XINPUT_RIGHT_SHOULDER, "rb"),
    (XINPUT_LEFT_THUMB, "ls"),
    (XINPUT_RIGHT_THUMB, "rs"),
    (XINPUT_DPAD_UP, "up"),
    (XINPUT_DPAD_DOWN, "down"),
    (XINPUT_DPAD_LEFT, "left"),
    (XINPUT_DPAD_RIGHT, "right"),
];

/// What the check asks to see besides the buttons, in the order of `PadCheck::axes`.
const MOVES: [&str; 10] = [
    "lx-", "lx+", "ly-", "ly+", "rx-", "rx+", "ry-", "ry+", "lt", "rt",
];

pub(crate) fn held(mask: u16) -> Vec<&'static str> {
    BUTTONS
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// What each stick does: left up/down, left sideways, right up/down, right sideways.
pub(crate) fn stick_axes(app: &CometaApp) -> [&'static str; 4] {
    match (app.settings.mode, app.is_elrs()) {
        (1, true) => ["pitch", "yaw", "throttle", "roll"],
        (1, false) => ["pitch", "roll", "throttle", "yaw"],
        _ => ["throttle", "yaw", "pitch", "roll"],
    }
}

fn live(app: &mut CometaApp) -> Value {
    let pad = app.pad_reading.map(|p| {
        let round = |v: f64| (v * 100.).round() / 100.;
        let sticks = [p.lx, p.ly, p.rx, p.ry].map(round);
        let triggers = [p.lt, p.rt].map(round);
        json!({
            "sticks": sticks,
            "triggers": triggers,
            "held": held(p.buttons),
        })
    });
    json!({ "pad": pad })
}

/// A drone on the link keeps the controller it is flying with.
fn linked(app: &CometaApp) -> bool {
    app.demo.is_none() && (format::in_link(app.snapshot.stage) || app.maybe_flying())
}

fn pad(app: &mut CometaApp) -> Value {
    let pads = app.controller.gamepad.pads();
    let active = pads.iter().find(|p| p.active);
    let linked = linked(app);
    let why_linked = linked.then(|| text("Desconecta el dron para cambiarlo"));
    let profile = active.map(|p| match (p.custom, p.known) {
        (true, _) => "custom",
        (false, true) => "standard",
        _ => "unknown",
    });
    let check = app.pad_check.as_ref().map(|c| {
        let moves = MOVES
            .iter()
            .enumerate()
            .filter(|(i, _)| c.axes & (1 << i) != 0)
            .map(|(_, name)| *name);
        let seen: Vec<_> = held(c.buttons).into_iter().chain(moves).collect();
        json!({
            "seen": seen,
            "total": BUTTONS.len() + MOVES.len(),
            "neutral": c.neutral,
            "complete": c.complete(),
        })
    });
    json!({
        "source": match app.settings.input_source {
            InputSource::Gamepad => "pad",
            InputSource::Keyboard => "keyboard",
        },
        "switch": app.input_switch_block().map(text),
        "elrs": app.is_elrs(),
        "axes": stick_axes(app),
        "pads": pads.iter().map(|p| json!({
            "slot": p.slot,
            "name": p.name,
            "active": p.active,
        })).collect::<Vec<_>>(),
        "profile": profile,
        "linked": why_linked,
        "steam": (!app.pad_hogs.is_empty()).then(|| app.pad_hogs.join(", ")),
        "mute": app.pad_mute,
        "can_wizard": act(&text("Enseñarle mi mando"), active.is_some() && !linked, why_linked_or(linked, active.is_some())),
        "check": check,
        "can_check": act(&text("Comprobar"),
            active.is_some() && app.at_start(),
            (!app.at_start()).then(|| text("Sal del simulador o desconecta el dron para comprobarlo")),
        ),
        "wizard": app.pad_wizard.as_ref().map(Wizard::view),
    })
}

fn why_linked_or(linked: bool, pad: bool) -> Option<String> {
    if !pad {
        Some(text("Conecta un mando"))
    } else {
        linked.then(|| text("Desconecta el dron para configurar el mando"))
    }
}

impl CometaApp {
    /// The wizard listens to the controller only while its page is up, never with
    /// a drone on the link, and only to the controller it started with.
    pub(super) fn tick_pad_wizard(&mut self) {
        let Some(wizard) = &self.pad_wizard else {
            return;
        };
        let on_page = self.menu_open && self.menu_tab == Tab::Pad && !linked(self);
        let pads = self.controller.gamepad.pads();
        let same = pads.iter().any(|p| p.active && p.key == wizard.key);
        if !on_page || !same {
            self.close_pad_wizard();
            if on_page {
                self.toast(
                    "Asistente cerrado: el mando cambió o se desconectó",
                    Tone::Warn,
                );
            }
            return;
        }
        self.controller.gamepad.set_capture(true);
        let raw = self.controller.gamepad.drain_raw();
        if let Some(wizard) = &mut self.pad_wizard {
            wizard.feed(raw);
        }
    }

    fn close_pad_wizard(&mut self) {
        self.pad_wizard = None;
        self.controller.gamepad.set_capture(false);
    }
}

fn wizard(app: &mut CometaApp, step: &str) -> Result<(), String> {
    if step == "start" {
        let pads = app.controller.gamepad.pads();
        let active = pads.into_iter().find(|p| p.active);
        if let Some(p) = active.filter(|_| !linked(app)) {
            app.pad_check = None;
            app.pad_wizard = Some(Wizard::new(p.key, p.name));
        }
        return Ok(());
    }
    let Some(wizard) = &mut app.pad_wizard else {
        return Ok(());
    };
    match step {
        "next" => wizard.advance(),
        "restart" => wizard.restart(),
        "cancel" => app.close_pad_wizard(),
        "save" => {
            let Some(map) = wizard.finished().cloned() else {
                return Ok(());
            };
            let (key, name) = (wizard.key.clone(), wizard.name().to_owned());
            match app.controller.gamepad.set_map(&key, Some(map)) {
                Ok(()) => {
                    app.close_pad_wizard();
                    app.toast(fill("Perfil «~» guardado", &[&name]), Tone::Ok);
                }
                Err(e) => app.toast(fill("No se pudo guardar el perfil: ~", &[&e]), Tone::Danger),
            }
        }
        other => return Err(other.into()),
    }
    Ok(())
}

fn command(app: &mut CometaApp, _ctx: &egui::Context, name: &str, args: &Args) -> Answer {
    match name {
        "pad.source" => {
            let source = match args.str("to")? {
                "pad" => InputSource::Gamepad,
                "keyboard" => InputSource::Keyboard,
                other => return Err(other.into()),
            };
            app.set_input_source(source);
        }
        "pad.check" => {
            app.pad_check = args.bool("on")?.then(Default::default);
        }
        "pad.select" => {
            let slot = args.num("slot")? as u8;
            if !linked(app) && app.pad_wizard.is_none() {
                app.controller.gamepad.select(slot);
            }
        }
        "pad.forget" => {
            let pads = app.controller.gamepad.pads();
            let Some(p) = pads.into_iter().find(|p| p.active && p.custom) else {
                return DONE;
            };
            if linked(app) {
                return DONE;
            }
            match app.controller.gamepad.set_map(&p.key, None) {
                Ok(()) => app.toast("Perfil borrado: vuelve la asignación estándar", Tone::Info),
                Err(e) => app.toast(fill("No se pudo borrar el perfil: ~", &[&e]), Tone::Danger),
            }
        }
        "pad.steam" => app.confirm_steam(),
        "pad.rumble" => app.controller.gamepad.rumble_pattern(&[(0.8, 300)]),
        "pad.wizard" => wizard(app, args.str("do")?)?,
        _ => return Ok(None),
    }
    DONE
}

#[cfg(test)]
fn scenes() -> Vec<CometaApp> {
    let mut checking = super::interaction::isolated_app().0;
    checking.pad_check = Some(Default::default());
    vec![checking]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_axes_follow_the_mode_and_the_link() {
        let mut app = crate::app::interaction::isolated_app().0;
        assert_eq!(stick_axes(&app), ["throttle", "yaw", "pitch", "roll"]);
        app.settings.mode = 1;
        // Mode 1 swaps both sticks over Wi-Fi and only the vertical ones over ELRS.
        assert_eq!(stick_axes(&app), ["pitch", "roll", "throttle", "yaw"]);
    }

    #[test]
    fn leaving_the_page_ends_the_assistant_and_frees_the_controller() {
        let mut app = crate::app::interaction::isolated_app().0;
        app.pad_wizard = Some(Wizard::new("pad".into(), "Pad".into()));
        app.menu_open = false;
        app.tick_pad_wizard();
        assert!(app.pad_wizard.is_none());
    }
}
