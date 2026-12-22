//! Manual input arbitration and a bounded, redacted trace. Never store key
//! identities, text, axis values, device IDs, addresses or locations.
use super::*;
use crate::i18n::text;
use cometa_core::session::{ControlTx, Shared, StickSend, KEYBOARD_STALE};
use cometa_core::settings::InputSource;
use egui::Key;
use std::sync::Weak;

const CAPACITY: usize = 128;
const DIRECTIONS: [Key; 10] = [
    Key::A,
    Key::D,
    Key::W,
    Key::S,
    Key::Q,
    Key::E,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
];

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
enum Gate {
    #[default]
    Open,
    Window,
    Dialog,
    Menu,
    Map,
    Text,
    Modifier,
    Release,
    Controller,
    NoGamepad,
    Safe,
    NotReady,
    Offline,
}

impl Gate {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Teclado",
            Self::Window => "Ventana sin foco",
            Self::Dialog => "Diálogo abierto",
            Self::Menu => "Menú abierto",
            Self::Map => "Mapa abierto",
            Self::Text => "Escribiendo",
            Self::Modifier => "Atajo de teclado",
            Self::Release => "Suelta las teclas de vuelo",
            Self::Controller => "Mando",
            Self::NoGamepad => "Sin mando",
            Self::Safe => "SEGURO",
            Self::NotReady => "Control sin confirmar",
            Self::Offline => "Sin conexión",
        }
    }
}

#[derive(Default)]
pub(super) struct ManualControl {
    session: Weak<Shared>,
    release: bool,
    pub(super) held: bool,
    last_poll: Option<Instant>,
    gate: Gate,
    history: VecDeque<Entry>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Change {
    gate: Gate,
    pad: bool,
    input_source: InputSource,
    focused: bool,
    held: bool,
    axes: bool,
    authority: Option<cometa_core::flight::LinkState>,
    ready: bool,
    dry: bool,
    neutral: bool,
    sample_active: bool,
    sample_stale: bool,
    unlatch: bool,
    last: StickSend,
    overdue: bool,
}

struct Entry {
    at: Instant,
    change: Change,
    tx: ControlTx,
    osd: Option<f64>,
    frame: Option<Instant>,
}

fn ms(now: Instant, at: Option<Instant>) -> String {
    at.map_or_else(
        || "-".into(),
        |a| now.saturating_duration_since(a).as_millis().to_string(),
    )
}

impl Change {
    fn status(self) -> &'static str {
        match self.last {
            StickSend::IoError => "Error de envío",
            StickSend::WindowFull => "Cola de envío llena",
            _ if self.overdue || !self.ready => "Control sin confirmar",
            _ if self.dry => "SEGURO",
            _ if self.neutral => "centra los sticks",
            _ if !self.pad && self.sample_stale => "Entrada caducada",
            _ if !self.pad && self.unlatch => "Suelta las teclas de vuelo",
            StickSend::Idle => "Sin envío",
            StickSend::Sent => "Envío local",
        }
    }
}

impl ManualControl {
    pub(super) fn clear_history(&mut self) {
        self.history.clear();
    }

    pub(super) fn diagnostics(&self, since: Instant) -> Vec<String> {
        self.history.iter().map(|e| e.diagnostic(since)).collect()
    }

    /// Each change of who is flying and what happened to the sticks: when, what, counts.
    pub(super) fn events(&self) -> impl Iterator<Item = (Instant, String, String)> + '_ {
        self.history.iter().map(|e| {
            let c = e.change;
            let state = if c.gate == Gate::Offline {
                text(c.gate.label())
            } else {
                let source = match c.input_source {
                    InputSource::Gamepad => "Mando",
                    InputSource::Keyboard => "Teclado",
                };
                let active = if c.sample_active {
                    "Entrada activa"
                } else {
                    "Entrada neutra"
                };
                let mut state = vec![text(source), text(active), text(c.status())];
                if !matches!(c.gate, Gate::Open | Gate::Controller) && c.gate.label() != c.status()
                {
                    state.push(text(c.gate.label()));
                }
                state.join(" · ")
            };
            let counts = format!(
                "{} {} · {} {} · {} {} · {} {}",
                text("Intentos"),
                e.tx.attempts,
                text("Envíos"),
                e.tx.sent,
                text("Descartados"),
                e.tx.dropped,
                text("Errores"),
                e.tx.errors
            );
            (e.at, state, counts)
        })
    }
}

impl Entry {
    fn diagnostic(&self, since: Instant) -> String {
        let tx = self.tx;
        let c = self.change;
        let age = |at| ms(self.at, at);
        let osd = self
            .osd
            .filter(|s| s.is_finite() && *s >= 0.)
            .map_or_else(|| "-".into(), |s| format!("{:.0}", s * 1000.));
        let source = if c.gate == Gate::Offline {
            "none"
        } else {
            c.input_source.code()
        };
        format!(
            concat!(
                "control +{}ms source={} input={} focus={} held={} axes={} keyboard_gate={:?} ",
                "mode={:?} ready={} safe={} centering={} engine_active={} stale={} ",
                "wait_release={} key_ms={} local={:?} overdue={} attempts={} sent={} ",
                "dropped={} errors={} neutral_retries={} attempt_ms={} sent_ms={} ",
                "transport_progress_ms={} osd_ms={} frame_ms={} execution=unknown"
            ),
            age(Some(since)),
            source,
            c.input_source.code(),
            c.focused,
            c.held,
            c.axes,
            c.gate,
            c.authority,
            c.ready,
            c.dry,
            c.neutral,
            c.sample_active,
            c.sample_stale,
            c.unlatch,
            age(tx.keyboard_at),
            c.last,
            c.overdue,
            tx.attempts,
            tx.sent,
            tx.dropped,
            tx.errors,
            tx.neutral_retries,
            age(tx.attempted_at),
            age(tx.sent_at),
            age(tx.progress_at),
            osd,
            age(self.frame),
        )
    }
}

impl CometaApp {
    fn input_gate(&self, ctx: &egui::Context) -> Gate {
        if !self.window_focused || ctx.input(|i| !i.focused) {
            Gate::Window
        } else if self.confirm.is_some() || self.send_diag.is_some() || self.demo_paused {
            Gate::Dialog
        } else if self.typing(ctx) {
            Gate::Text
        } else if self.map_studio.open {
            Gate::Map
        } else if self.menu_open {
            Gate::Menu
        } else if ctx.input(|i| !i.modifiers.is_none()) {
            Gate::Modifier
        } else {
            Gate::Open
        }
    }

    /// The user is writing in a field: no key means a flight order.
    pub(crate) fn typing(&self, ctx: &egui::Context) -> bool {
        self.page.typing || ctx.text_edit_focused()
    }

    pub(super) fn sync_modal(&self, ctx: &egui::Context) {
        let gate = self.input_gate(ctx);
        self.controller.set_ui_modal(
            matches!(
                gate,
                Gate::Menu | Gate::Dialog | Gate::Map | Gate::Text | Gate::Window
            ) || (gate == Gate::Modifier && !self.snapshot.pad_connected),
        );
    }

    // Sample before processing shortcuts as well as when committing the result.
    // Escape and pointer events must not revive a key held across a modal.
    pub(super) fn sample_keys(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let held = ctx.input(|i| DIRECTIONS.iter().any(|k| i.key_down(*k)));
        let mut gate = self.input_gate(ctx);
        let shared = self.controller.shared();
        let session = shared.as_ref().map(Arc::downgrade).unwrap_or_default();
        let switched = !session.ptr_eq(&self.controls.session);
        let stalled = self
            .controls
            .last_poll
            .is_some_and(|at| now.saturating_duration_since(at) > KEYBOARD_STALE);
        if switched
            || stalled
            || !self.can_land()
            || !matches!(gate, Gate::Open | Gate::Menu | Gate::Map)
        {
            self.f_hold = None;
            self.force_btn_hold = None;
        }
        if switched {
            if let Some(old) = self.controls.session.upgrade() {
                old.keyboard.set([0.; 5]);
            }
            self.controls.session = session;
        }
        if shared.is_some()
            && gate == Gate::Open
            && matches!(self.snapshot.method.as_str(), "ble" | "wifi" | "udp")
        {
            gate = match self.settings.input_source {
                cometa_core::settings::InputSource::Gamepad if self.snapshot.pad_connected => {
                    Gate::Controller
                }
                cometa_core::settings::InputSource::Gamepad => Gate::NoGamepad,
                _ if self.snapshot.dry => Gate::Safe,
                _ if !self.snapshot.control_ready() => Gate::NotReady,
                _ => Gate::Open,
            };
        }
        let c = &mut self.controls;
        c.last_poll = Some(now);
        c.held = held;
        c.release = held && (c.release || switched || stalled || gate != Gate::Open);
        c.gate = if gate == Gate::Open && c.release {
            Gate::Release
        } else {
            gate
        };
    }

    pub(super) fn write_keyboard(&mut self, ctx: &egui::Context) {
        self.sample_keys(ctx);
        let gate = self.controls.gate;
        self.sync_modal(ctx);
        let axes = if gate == Gate::Open {
            ctx.input(|i| format::keyboard_axes(&i.keys_down))
        } else {
            [0.; 5]
        };
        if let Some(shared) = self.controller.shared() {
            shared.keyboard.set_input(axes, self.controls.held);
        }
        if self.demo.is_some() || self.snapshot.control_tx.is_none() {
            if let Some(last) = self.controls.history.back() {
                if last.change.gate != Gate::Offline {
                    let change = Change {
                        gate: Gate::Offline,
                        ready: false,
                        held: false,
                        axes: false,
                        sample_active: false,
                        last: StickSend::Idle,
                        ..last.change
                    };
                    self.record_control(change, last.tx);
                }
            }
            return;
        }
        let s = &self.snapshot;
        let tx = s.control_tx.unwrap_or_default();
        let pad = s.pad_connected;
        let source = if s.input_source == self.settings.input_source {
            s.input_source
        } else {
            self.settings.input_source
        };
        let change = Change {
            gate,
            pad,
            input_source: source,
            focused: self.window_focused && gate != Gate::Window,
            held: self.controls.held
                && !matches!(gate, Gate::Menu | Gate::Text | Gate::Dialog | Gate::Map),
            axes: axes != [0.; 5],
            authority: s.authority,
            ready: s.control_ready(),
            dry: s.dry,
            neutral: s.awaiting_neutral,
            sample_active: if source == InputSource::Gamepad {
                tx.pad_active
            } else {
                tx.keyboard_active
            },
            sample_stale: tx.keyboard_stale,
            unlatch: tx.await_release,
            last: tx.last,
            overdue: tx.sent_at.is_some_and(|a| a.elapsed() > KEYBOARD_STALE),
        };
        if !self.controls.history.back().is_some_and(|e| {
            e.change == change
                && e.tx.neutral_retries == tx.neutral_retries
                && e.tx.attempts <= tx.attempts
        }) {
            self.record_control(change, tx);
        }
    }

    fn record_control(&mut self, change: Change, tx: ControlTx) {
        let history = &mut self.controls.history;
        if history.len() == CAPACITY {
            history.pop_front();
        }
        history.push_back(Entry {
            at: Instant::now(),
            change,
            tx,
            osd: self.snapshot.osd_age_s,
            frame: self.last_frame_at,
        });
    }
}

impl CometaApp {
    // Flight data and keyboard events are independent of decoder health.
    // "Sent" only means the local socket accepted a datagram.
    pub(super) fn control_warning(&self) -> Option<(&'static str, Tone)> {
        if self.demo.is_some() || self.snapshot.dry || self.snapshot.stage != Stage::Live {
            return None;
        }
        let tx = self.snapshot.control_tx?;
        let problem = if let Some(reason) = format::send_problem(&self.snapshot) {
            reason
        } else if self.settings.input_source == cometa_core::settings::InputSource::Gamepad
            && self.snapshot.pad_connected
        {
            return None;
        } else if self.controls.gate == Gate::Window {
            "Ventana sin foco"
        } else if self.controls.gate == Gate::Release || tx.await_release {
            "Suelta las teclas de vuelo"
        } else if tx.keyboard_stale {
            "Entrada caducada"
        } else if self.controls.held && self.controls.gate == Gate::Modifier {
            Gate::Modifier.label()
        } else if tx.sent_at.is_none() && self.controls.held {
            "Control sin confirmar"
        } else {
            return None;
        };
        Some((problem, Tone::Warn))
    }
}
