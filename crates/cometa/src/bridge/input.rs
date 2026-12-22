//! Keyboard and focus as the page reports them, turned into the input of one
//! turn of the app. The page says what is held; it never decides what it means.
//!
//! A page that stops talking holds nothing: the app keeps writing fresh axes
//! while it runs, so a frozen page would otherwise fly with its last key.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Same bound the flight thread uses for a keyboard that stops writing.
const SILENCE: Duration = cometa_core::session::KEYBOARD_STALE;
/// An idle page beats once a second.
const GONE: Duration = Duration::from_secs(3);

pub(super) struct Input {
    started: Instant,
    events: Vec<egui::Event>,
    down: BTreeSet<egui::Key>,
    modifiers: egui::Modifiers,
    focus: bool,
    /// Focus the app was last told about.
    told: bool,
    typing: bool,
    force: bool,
    close: bool,
    heard: Option<Instant>,
}

impl Input {
    pub(super) fn new() -> Self {
        Self {
            started: Instant::now(),
            events: Vec::new(),
            down: BTreeSet::new(),
            modifiers: egui::Modifiers::NONE,
            focus: false,
            told: true,
            typing: false,
            force: false,
            close: false,
            heard: None,
        }
    }

    /// The user is writing in a field of the page.
    pub(super) fn typing(&self) -> bool {
        self.typing
    }

    pub(super) fn close(&mut self) {
        self.close = true;
    }

    /// `true` when the app should react now instead of at its next turn.
    pub(super) fn key(&mut self, now: Instant, key: super::KeyPress) -> bool {
        self.heard = Some(now);
        self.typing = key.typing;
        self.set_modifiers(egui::Modifiers {
            alt: key.alt,
            ctrl: key.ctrl,
            shift: key.shift,
            mac_cmd: cfg!(target_os = "macos") && key.meta,
            command: if cfg!(target_os = "macos") {
                key.meta
            } else {
                key.ctrl
            },
        });
        let Some(name) = egui::Key::from_name(&key.k) else {
            return false;
        };
        if key.d {
            // Auto-repeat of a key this side already released (focus came back,
            // the page woke up): it takes a new press, not an old finger.
            if key.r && !self.down.contains(&name) {
                return false;
            }
            self.focus = true;
            self.press(name, true);
            self.down.insert(name);
        } else if self.down.remove(&name) {
            self.press(name, false);
        }
        !key.r
    }

    pub(super) fn beat(&mut self, now: Instant, beat: super::Beat) {
        self.heard = Some(now);
        self.typing = beat.typing;
        if !beat.focus {
            self.release();
            self.focus = false;
            return;
        }
        self.focus = true;
        // A key up that never arrived (macOS eats some next to ⌘). A key the
        // page holds and this side does not still needs a new press.
        let held: BTreeSet<_> = beat
            .down
            .iter()
            .filter_map(|k| egui::Key::from_name(k))
            .collect();
        for gone in self.down.difference(&held).copied().collect::<Vec<_>>() {
            self.down.remove(&gone);
            self.press(gone, false);
        }
        self.hold(beat.force);
    }

    /// The page closed, reloaded or was replaced.
    pub(super) fn lost(&mut self) {
        self.release();
        self.focus = false;
        self.typing = false;
    }

    fn press(&mut self, key: egui::Key, pressed: bool) {
        self.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: self.modifiers,
        });
    }

    /// The «land now» button works like a held pointer button for the app.
    fn hold(&mut self, held: bool) {
        if std::mem::replace(&mut self.force, held) != held {
            let pos = egui::Pos2::ZERO;
            self.events.push(egui::Event::PointerMoved(pos));
            self.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: held,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }

    fn release(&mut self) {
        for key in std::mem::take(&mut self.down) {
            self.press(key, false);
        }
        self.hold(false);
        self.set_modifiers(egui::Modifiers::NONE);
    }

    fn set_modifiers(&mut self, modifiers: egui::Modifiers) {
        if self.modifiers != modifiers {
            self.modifiers = modifiers;
            self.events.push(egui::Event::ModifiersChanged(modifiers));
        }
    }

    pub(super) fn holding(&self) -> bool {
        self.force
    }

    /// Input for the next turn.
    pub(super) fn turn(&mut self, now: Instant) -> egui::RawInput {
        let silent = self
            .heard
            .is_none_or(|at| now.saturating_duration_since(at) > SILENCE);
        if silent && (self.force || !self.down.is_empty()) {
            self.release();
            self.focus = false;
        }
        if self
            .heard
            .is_none_or(|at| now.saturating_duration_since(at) > GONE)
        {
            self.focus = false;
        }
        if self.told != self.focus {
            self.told = self.focus;
            self.events.push(egui::Event::WindowFocused(self.focus));
        }
        let mut raw = egui::RawInput {
            time: Some(now.saturating_duration_since(self.started).as_secs_f64()),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 800.),
            )),
            events: std::mem::take(&mut self.events),
            focused: self.focus,
            ..Default::default()
        };
        let window = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        window.focused = Some(self.focus);
        if std::mem::take(&mut self.close) {
            window.events.push(egui::ViewportEvent::Close);
        }
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Beat, KeyPress};
    use super::*;

    fn press(k: &str, d: bool, r: bool) -> KeyPress {
        KeyPress {
            k: k.into(),
            d,
            r,
            ..Default::default()
        }
    }
    fn beat(down: &[&str], focus: bool) -> Beat {
        Beat {
            down: down.iter().map(|k| k.to_string()).collect(),
            focus,
            ..Default::default()
        }
    }
    /// The keys the app sees held after a turn.
    fn held(ctx: &egui::Context, input: &mut Input, now: Instant) -> Vec<egui::Key> {
        ctx.begin_pass(input.turn(now));
        let mut keys: Vec<_> = ctx.input(|i| i.keys_down.iter().copied().collect());
        let focused = ctx.input(|i| i.focused);
        ctx.end_pass().drop_without_applying_deltas();
        keys.sort();
        assert!(focused || keys.is_empty(), "keys held without focus");
        keys
    }

    #[test]
    fn a_page_that_stops_talking_lets_go_of_every_key() {
        let ctx = egui::Context::default();
        let mut input = Input::new();
        let t0 = Instant::now();
        input.beat(t0, beat(&[], true));
        input.key(t0, press("W", true, false));
        assert_eq!(held(&ctx, &mut input, t0), [egui::Key::W]);
        // Heartbeats keep it: the key is really held.
        let alive = t0 + SILENCE;
        input.beat(alive, beat(&["W"], true));
        assert_eq!(held(&ctx, &mut input, alive), [egui::Key::W]);
        let frozen = alive + SILENCE + Duration::from_millis(1);
        assert!(held(&ctx, &mut input, frozen).is_empty());
        // The page wakes up with the finger still on the key: neutral until a new press.
        input.beat(frozen, beat(&["W"], true));
        assert!(!input.key(frozen, press("W", true, true)));
        assert!(held(&ctx, &mut input, frozen).is_empty());
        input.key(frozen, press("W", false, false));
        input.key(frozen, press("W", true, false));
        assert_eq!(held(&ctx, &mut input, frozen), [egui::Key::W]);
    }

    #[test]
    fn losing_the_window_or_a_key_up_releases_what_was_held() {
        let ctx = egui::Context::default();
        let mut input = Input::new();
        let now = Instant::now();
        input.beat(now, beat(&[], true));
        input.key(now, press("ArrowUp", true, false));
        input.key(now, press("D", true, false));
        // ⌘ swallowed the key up of D.
        input.beat(now, beat(&["ArrowUp"], true));
        assert_eq!(held(&ctx, &mut input, now), [egui::Key::ArrowUp]);
        input.beat(now, beat(&["ArrowUp"], false));
        assert!(held(&ctx, &mut input, now).is_empty());
        input.beat(now, beat(&[], true));
        input.key(now, press("S", true, false));
        input.lost();
        assert!(held(&ctx, &mut input, now).is_empty());
        // Nothing heard at all: there is no focus to fly with.
        let mut fresh = Input::new();
        assert!(!fresh.turn(now).focused);
    }

    #[test]
    fn repeats_do_not_ask_for_an_extra_turn_and_the_held_button_expires_too() {
        let ctx = egui::Context::default();
        let mut input = Input::new();
        let now = Instant::now();
        assert!(input.key(now, press("L", true, false)));
        assert!(!input.key(now, press("L", true, true)));
        assert!(!input.key(now, press("Unidentified", true, false)));
        let mut hold = beat(&["L"], true);
        hold.force = true;
        input.beat(now, hold);
        ctx.begin_pass(input.turn(now));
        assert!(ctx.input(|i| i.pointer.primary_down()));
        ctx.end_pass().drop_without_applying_deltas();
        ctx.begin_pass(input.turn(now + SILENCE + Duration::from_millis(1)));
        assert!(!ctx.input(|i| i.pointer.any_down()));
        assert!(!input.holding());
        ctx.end_pass().drop_without_applying_deltas();
    }
}
