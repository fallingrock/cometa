//! Proveedor de mando con gilrs (XInput en Windows, IOKit en macOS, evdev en Linux).
//!
//! Port de `ally_neo/sticks.py` (AllySticksWin) sobre gilrs 0.11:
//!   - Hilo propio que drena eventos y mantiene la última lectura normalizada.
//!     gilrs ya entrega +Y ARRIBA (IS_Y_AXIS_REVERSED compensa el backend) y los
//!     gatillos como ejes [-1,1] con -1 = reposo: aquí pasan a [0,1].
//!   - Botones mapeados a las máscaras XInput de sticks.rs para reutilizar toda la
//!     lógica de flancos del original (A/B/X/Y, LB/RB, Vista/Menú, L3/R3, D-pad).
//!   - slot = id de gilrs: otra ranura es otro mando → interbloqueo de neutral.
//!   - rumble con force feedback de gilrs (donde esté soportado) y patrones.
//!   - GAMEPAD_HOGS (Windows): Steam Input convierte el mando en ratón/teclado y el
//!     XInput que ve Cometa se queda a cero: detectar steam.exe y ofrecer cerrarlo.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, GamepadId, Gilrs, MappingSource};

use crate::padmap::{self, PadInfo, PadMap};
use crate::sticks::{
    GamepadProvider, GamepadReading, PadSample, XINPUT_A, XINPUT_B, XINPUT_BACK, XINPUT_DPAD_DOWN,
    XINPUT_DPAD_LEFT, XINPUT_DPAD_RIGHT, XINPUT_DPAD_UP, XINPUT_LEFT_SHOULDER, XINPUT_LEFT_THUMB,
    XINPUT_RIGHT_SHOULDER, XINPUT_RIGHT_THUMB, XINPUT_START, XINPUT_X, XINPUT_Y,
};

fn button_mask(b: Button) -> u16 {
    match b {
        Button::South => XINPUT_A,
        Button::East => XINPUT_B,
        Button::West => XINPUT_X,
        Button::North => XINPUT_Y,
        Button::LeftTrigger => XINPUT_LEFT_SHOULDER,
        Button::RightTrigger => XINPUT_RIGHT_SHOULDER,
        Button::Select => XINPUT_BACK,
        Button::Start => XINPUT_START,
        Button::LeftThumb => XINPUT_LEFT_THUMB,
        Button::RightThumb => XINPUT_RIGHT_THUMB,
        Button::DPadUp => XINPUT_DPAD_UP,
        Button::DPadDown => XINPUT_DPAD_DOWN,
        Button::DPadLeft => XINPUT_DPAD_LEFT,
        Button::DPadRight => XINPUT_DPAD_RIGHT,
        _ => 0, // Mode, C, Z, Unknown: sin equivalente XInput
    }
}

/// The native code of an input and its raw value in [-1, 1]: buttons -1 released,
/// 1 pressed. A custom map reads these, whatever layout gilrs gave the device.
fn raw_input(ev: &EventType) -> Option<(u32, f64)> {
    match *ev {
        EventType::ButtonPressed(_, c) => Some((c.into_u32(), 1.0)),
        EventType::ButtonReleased(_, c) => Some((c.into_u32(), -1.0)),
        EventType::ButtonChanged(_, v, c) => Some((c.into_u32(), f64::from(v) * 2.0 - 1.0)),
        EventType::AxisChanged(_, v, c) => Some((c.into_u32(), f64::from(v))),
        _ => None,
    }
}

#[derive(Default, Clone, Copy)]
struct PadState {
    lx: f64,
    ly: f64,
    rx: f64,
    ry: f64,
    lt: f64,
    rt: f64,
    buttons: u16,
    packet: u32,
}

impl PadState {
    fn reading(&self, id: GamepadId) -> GamepadReading {
        GamepadReading {
            lx: self.lx,
            ly: self.ly,
            rx: self.rx,
            ry: self.ry,
            lt: self.lt,
            rt: self.rt,
            buttons: self.buttons,
            packet: self.packet,
            slot: Some(usize::from(id) as u8),
        }
    }

    fn is_moving(&self) -> bool {
        self.lx
            .abs()
            .max(self.ly.abs())
            .max(self.rx.abs())
            .max(self.ry.abs())
            > 0.2
            || self.lt > 0.2
            || self.rt > 0.2
            || self.buttons != 0
    }

    fn apply(&mut self, ev: &EventType) {
        match *ev {
            EventType::ButtonPressed(b, _) => {
                self.buttons |= button_mask(b);
                self.set_trigger(b, 1.0);
            }
            EventType::ButtonReleased(b, _) => {
                self.buttons &= !button_mask(b);
                self.set_trigger(b, 0.0);
            }
            // Gatillos analógicos como botón: btn_value ya viene en [0,1].
            EventType::ButtonChanged(b, v, _) => self.set_trigger(b, f64::from(v)),
            EventType::AxisChanged(a, v, _) => self.set_axis(a, v),
            _ => return,
        }
        self.packet = self.packet.wrapping_add(1);
    }

    fn set_trigger(&mut self, b: Button, v: f64) {
        match b {
            Button::LeftTrigger2 => self.lt = v.clamp(0.0, 1.0),
            Button::RightTrigger2 => self.rt = v.clamp(0.0, 1.0),
            _ => {}
        }
    }

    fn set_axis(&mut self, axis: Axis, v: f32) {
        let v = v as f64;
        match axis {
            Axis::LeftStickX => self.lx = v.clamp(-1.0, 1.0),
            Axis::LeftStickY => self.ly = v.clamp(-1.0, 1.0),
            Axis::RightStickX => self.rx = v.clamp(-1.0, 1.0),
            Axis::RightStickY => self.ry = v.clamp(-1.0, 1.0),
            // Gatillos: gilrs los da en [-1,1] con -1 = reposo.
            Axis::LeftZ => self.lt = ((v + 1.0) / 2.0).clamp(0.0, 1.0),
            Axis::RightZ => self.rt = ((v + 1.0) / 2.0).clamp(0.0, 1.0),
            Axis::DPadX => {
                self.buttons &= !(XINPUT_DPAD_LEFT | XINPUT_DPAD_RIGHT);
                if v > 0.5 {
                    self.buttons |= XINPUT_DPAD_RIGHT;
                } else if v < -0.5 {
                    self.buttons |= XINPUT_DPAD_LEFT;
                }
            }
            Axis::DPadY => {
                self.buttons &= !(XINPUT_DPAD_UP | XINPUT_DPAD_DOWN);
                if v > 0.5 {
                    self.buttons |= XINPUT_DPAD_UP;
                } else if v < -0.5 {
                    self.buttons |= XINPUT_DPAD_DOWN;
                }
            }
            Axis::Unknown => {}
        }
    }
}

enum Cmd {
    Pulse { strength: f64, ms: u32 },
    Pattern(Vec<(f64, u32)>),
    Select(u8),
}

/// What the controller tab and its wizard share with the gamepad thread.
#[derive(Default)]
struct Shared {
    maps: HashMap<String, PadMap>,
    pads: Vec<PadInfo>,
    /// The wizard is open until then.
    capture_until: Option<Instant>,
    raw: VecDeque<(u32, f64)>,
}

/// Raw inputs kept for the wizard between two frames (a radio sends ~16 channels).
const RAW_QUEUE: usize = 4096;
/// The reader thread stamps every 5 ms pass. An older sample means it died or
/// hangs: its last sticks must not keep flying (same tolerance as ELRS link loss).
const STALE_AFTER: Duration = Duration::from_millis(500);

/// A sample is usable only while fresh and while gilrs' own thread is alive.
fn fresh<T>(stamp: Instant, reading: Option<T>, now: Instant) -> Option<T> {
    let dead = crate::logbuf::GAMEPAD_DEAD.load(Ordering::Relaxed);
    (!dead && now.saturating_duration_since(stamp) <= STALE_AFTER)
        .then_some(reading)
        .flatten()
}

pub struct GilrsSticks {
    latest: Arc<Mutex<Option<PadSample>>>,
    slots: Arc<Mutex<Vec<(u8, bool)>>>,
    shared: Arc<Mutex<Shared>>,
    cmd_tx: mpsc::Sender<Cmd>,
    stop: Arc<AtomicBool>,
}

impl GilrsSticks {
    /// Arranca el hilo de eventos gilrs. Err si no hay subsistema de gamepad.
    pub fn new() -> Result<Self, String> {
        let latest = Arc::new(Mutex::new(None));
        let slots = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::new(Mutex::new(Shared {
            maps: padmap::load(&crate::cred::config_dir()),
            ..Shared::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let latest2 = latest.clone();
        let slots2 = slots.clone();
        let shared2 = shared.clone();
        let stop2 = stop.clone();
        std::thread::Builder::new()
            .name("cometa-gamepad".into())
            .spawn(move || {
                let mut gilrs = match Gilrs::new() {
                    Ok(g) => {
                        let _ = ready_tx.send(Ok(()));
                        g
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("gilrs: {e:?}")));
                        return;
                    }
                };
                run_event_loop(&mut gilrs, latest2, slots2, shared2, stop2, cmd_rx);
            })
            .map_err(|e| format!("hilo de mando: {e}"))?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                latest,
                slots,
                shared,
                cmd_tx,
                stop,
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("gilrs no arrancó en 5 s".into()),
        }
    }

    /// Otras ranuras conectadas distintas de la activa: (slot, en_movimiento).
    pub fn other_slots(&self) -> Vec<(u8, bool)> {
        crate::sync::lock(&self.slots).clone()
    }
}

impl Drop for GilrsSticks {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl GamepadProvider for GilrsSticks {
    fn read_full(&self) -> Option<GamepadReading> {
        self.read_sample().map(|s| s.reading)
    }

    fn read_sample(&self) -> Option<PadSample> {
        let sample = (*crate::sync::lock(&self.latest))?;
        fresh(sample.at, Some(sample), Instant::now())
    }

    fn rumble(&self, strength: f64, ms: u32) {
        let _ = self.cmd_tx.send(Cmd::Pulse { strength, ms });
    }

    fn rumble_pattern(&self, pattern: &[(f64, u32)]) {
        let _ = self.cmd_tx.send(Cmd::Pattern(pattern.to_vec()));
    }

    fn other_slots(&self) -> Vec<(u8, bool)> {
        crate::sync::lock(&self.slots).clone()
    }

    fn pads(&self) -> Vec<PadInfo> {
        crate::sync::lock(&self.shared).pads.clone()
    }

    fn select(&self, slot: u8) {
        let _ = self.cmd_tx.send(Cmd::Select(slot));
    }

    fn set_capture(&self, on: bool) {
        let mut s = crate::sync::lock(&self.shared);
        s.capture_until = on.then(|| Instant::now() + Duration::from_secs(1));
        if !on {
            s.raw.clear();
        }
    }

    fn drain_raw(&self) -> Vec<(u32, f64)> {
        crate::sync::lock(&self.shared).raw.drain(..).collect()
    }

    fn set_map(&self, key: &str, map: Option<PadMap>) -> Result<(), String> {
        padmap::store(&crate::cred::config_dir(), key, map.as_ref())?;
        let mut s = crate::sync::lock(&self.shared);
        match map {
            Some(m) => s.maps.insert(key.to_string(), m),
            None => s.maps.remove(key),
        };
        let custom = s.maps.contains_key(key);
        for p in s.pads.iter_mut().filter(|p| p.key == key) {
            p.custom = custom;
        }
        Ok(())
    }
}

fn pad_sample(
    physical: GamepadReading,
    raw: Option<&HashMap<u32, f64>>,
    map: Option<&PadMap>,
    capturing: bool,
    standard: bool,
) -> Option<PadSample> {
    let reading = active_reading(physical, raw, map, capturing)?;
    Some(PadSample {
        at: Instant::now(),
        cut_buttons: if standard && !capturing {
            physical.buttons
        } else {
            reading.buttons
        },
        reading,
    })
}

/// What the active controller reads: neutral while the wizard listens to it, its own
/// map if it has one (nothing while a stick without a spring has not moved yet), else
/// the layout gilrs knows.
fn active_reading(
    r: GamepadReading,
    raw: Option<&HashMap<u32, f64>>,
    map: Option<&PadMap>,
    capturing: bool,
) -> Option<GamepadReading> {
    let neutral = GamepadReading {
        lx: 0.0,
        ly: 0.0,
        rx: 0.0,
        ry: 0.0,
        lt: 0.0,
        rt: 0.0,
        buttons: 0,
        ..r
    };
    match map {
        _ if capturing => Some(neutral),
        Some(map) => {
            let ([lx, ly, rx, ry], buttons) = map.read(raw.unwrap_or(&HashMap::new()))?;
            Some(GamepadReading {
                lx,
                ly,
                rx,
                ry,
                buttons,
                ..neutral
            })
        }
        None => Some(r),
    }
}

/// Whether an input event changes what `refresh_slots` publishes: a new pad,
/// a new active pad, or an inactive pad starting or stopping moving.
fn slots_stale(is_new: bool, current_changed: bool, inactive: bool, moving_changed: bool) -> bool {
    is_new || current_changed || (inactive && moving_changed)
}

fn run_event_loop(
    gilrs: &mut Gilrs,
    latest: Arc<Mutex<Option<PadSample>>>,
    slots: Arc<Mutex<Vec<(u8, bool)>>>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    cmd_rx: mpsc::Receiver<Cmd>,
) {
    use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Envelope, Replay, Ticks};

    let mut pads: HashMap<GamepadId, PadState> = HashMap::new();
    let mut raws: HashMap<GamepadId, HashMap<u32, f64>> = HashMap::new();
    let mut was_capturing = false;
    // Efectos activos con su fecha de parada, y pulsos pendientes de patrón.
    let mut active: Vec<(gilrs::ff::Effect, Instant)> = Vec::new();
    let mut pending: Vec<(Instant, f64, u32)> = Vec::new();

    let key_of = |gilrs: &Gilrs, id: GamepadId| {
        let gp = gilrs.gamepad(id);
        padmap::key(gp.vendor_id(), gp.product_id(), gp.os_name())
    };
    let refresh_slots =
        |gilrs: &Gilrs, pads: &HashMap<GamepadId, PadState>, current: Option<GamepadId>| {
            let mut s: Vec<(u8, bool)> = pads
                .iter()
                .filter(|&(&id, _)| Some(id) != current && gilrs.gamepad(id).is_connected())
                .map(|(&id, pad)| (usize::from(id) as u8, pad.is_moving()))
                .collect();
            s.sort_by_key(|&(slot, _)| slot);
            *crate::sync::lock(&slots) = s;
            let mut shared = crate::sync::lock(&shared);
            let mut list: Vec<PadInfo> = pads
                .keys()
                .filter(|&&id| gilrs.gamepad(id).is_connected())
                .map(|&id| {
                    let gp = gilrs.gamepad(id);
                    let key = key_of(gilrs, id);
                    PadInfo {
                        slot: usize::from(id) as u8,
                        name: gp.name().to_string(),
                        custom: shared.maps.contains_key(&key),
                        key,
                        // XInput pads (WGI's Gamepad class) carry a nil uuid.
                        known: gp.mapping_source() == MappingSource::SdlMappings
                            || gp.uuid() == [0; 16],
                        active: Some(id) == current,
                    }
                })
                .collect();
            list.sort_by_key(|p| p.slot);
            shared.pads = list;
        };

    // Sembrar mandos ya conectados al arrancar (p. ej. controles integrados de la Legion Go):
    // gilrs no garantiza emitir EventType::Connected para dispositivos previos a Gilrs::new().
    for (id, gp) in gilrs.gamepads() {
        if gp.is_connected() {
            pads.entry(id).or_default();
        }
    }
    // A controller set up with the wizard is the one the pilot means to fly with.
    let mut current: Option<GamepadId> = {
        let s = crate::sync::lock(&shared);
        pads.keys()
            .copied()
            .min_by_key(|&id| (!s.maps.contains_key(&key_of(gilrs, id)), usize::from(id)))
    };
    if !pads.is_empty() {
        refresh_slots(gilrs, &pads, current);
    }

    while !stop.load(Ordering::SeqCst) {
        let capturing = {
            let mut s = crate::sync::lock(&shared);
            let on = s.capture_until.is_some_and(|t| t > Instant::now());
            if on && !was_capturing {
                // The wizard starts from where every input seen so far stands.
                s.raw.clear();
                if let Some(raw) = current.and_then(|id| raws.get(&id)) {
                    s.raw.extend(raw.iter().map(|(&c, &v)| (c, v)));
                }
            }
            on
        };
        was_capturing = capturing;

        while let Some(ev) = gilrs.next_event() {
            let id = ev.id;
            match ev.event {
                EventType::Disconnected => {
                    pads.remove(&id);
                    raws.remove(&id);
                    if current == Some(id) {
                        current = pads.keys().copied().min_by_key(|id| usize::from(*id));
                    }
                    refresh_slots(gilrs, &pads, current);
                }
                EventType::Connected => {
                    pads.entry(id).or_default();
                    // F1.6: no robar slot en vuelo. Solo se toma el mando si no hay
                    // ninguno activo; si una ranura fantasma reconecta, no cambia el
                    // activo (la sesión ya interbloquea neutral al cambiar slot).
                    if current.is_none() {
                        current = Some(id);
                    }
                    refresh_slots(gilrs, &pads, current);
                }
                ref input => {
                    // WGI reports removal from another thread: a late event must
                    // not bring a removed pad back as the active one.
                    if !gilrs.gamepad(id).is_connected() {
                        continue;
                    }
                    let Some((code, v)) = raw_input(input) else {
                        continue;
                    };
                    let is_new = !pads.contains_key(&id);
                    let pad = pads.entry(id).or_default();
                    let was_moving = pad.is_moving();
                    pad.apply(input);
                    let now_moving = pad.is_moving();
                    raws.entry(id).or_default().insert(code, v);
                    let before = current;
                    if current.is_none() {
                        current = Some(id);
                    }
                    if capturing && Some(id) == current {
                        let mut s = crate::sync::lock(&shared);
                        if s.raw.len() >= RAW_QUEUE {
                            s.raw.pop_front();
                        }
                        s.raw.push_back((code, v));
                    }
                    if slots_stale(
                        is_new,
                        current != before,
                        Some(id) != current,
                        was_moving != now_moving,
                    ) {
                        refresh_slots(gilrs, &pads, current);
                    }
                }
            }
        }

        // Rumble: pulsos pedidos y patrones diferidos; y el mando elegido en la pestaña.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                Cmd::Pulse { strength, ms } => pending.push((Instant::now(), strength, ms)),
                Cmd::Pattern(steps) => {
                    let mut t = Instant::now();
                    for (strength, ms) in steps {
                        if strength > 0.0 {
                            pending.push((t, strength, ms));
                        }
                        t += Duration::from_millis(ms as u64);
                    }
                }
                Cmd::Select(slot) => {
                    if let Some(&id) = pads.keys().find(|&&id| usize::from(id) as u8 == slot) {
                        current = Some(id);
                        refresh_slots(gilrs, &pads, current);
                    }
                }
            }
        }

        let reading = current.and_then(|id| {
            let s = crate::sync::lock(&shared);
            let slot = usize::from(id) as u8;
            let map = s
                .pads
                .iter()
                .find(|p| p.slot == slot)
                .and_then(|p| s.maps.get(&p.key));
            // gilrs' WGI backend identifies standard Gamepads by their nil UUID.
            // Raw controllers still need the wizard to identify their buttons.
            let standard = cfg!(windows) && gilrs.gamepad(id).uuid() == [0; 16];
            pad_sample(
                pads.get(&id)?.reading(id),
                raws.get(&id),
                map,
                capturing,
                standard,
            )
        });
        *crate::sync::lock(&latest) = reading;

        let now = Instant::now();
        pending.retain(|&(t, strength, ms)| {
            if t > now {
                return true;
            }
            if strength <= 0.0 {
                return false;
            }
            if let Some(id) = current {
                if gilrs.gamepad(id).is_ff_supported() {
                    let base = BaseEffect {
                        kind: BaseEffectType::Strong {
                            magnitude: (strength.clamp(0.0, 1.0) * 65535.0) as u16,
                        },
                        scheduling: Replay {
                            after: Ticks::from_ms(0),
                            play_for: Ticks::from_ms(ms.max(1)),
                            with_delay: Ticks::from_ms(0),
                        },
                        envelope: Envelope::default(),
                    };
                    if let Ok(effect) = EffectBuilder::new()
                        .add_effect(base)
                        .gamepads(&[id])
                        .finish(gilrs)
                    {
                        if effect.play().is_ok() {
                            active.push((effect, now + Duration::from_millis(ms as u64 + 20)));
                        }
                    }
                }
            }
            false
        });
        active.retain(|(effect, until)| {
            if now >= *until {
                let _ = effect.stop();
                false
            } else {
                true
            }
        });

        std::thread::sleep(Duration::from_millis(5));
    }
    for (effect, _) in active {
        let _ = effect.stop();
    }
}

/// Programas que se quedan el mando de la Legion (Windows): Steam Input lo convierte
/// en ratón y teclado. Vacío fuera de Windows o si falla.
pub fn running_gamepad_hogs() -> Vec<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(o) if o.status.success() => {
                let text = String::from_utf8_lossy(&o.stdout).to_lowercase();
                if text.contains("\"steam.exe\"") {
                    vec!["Steam".to_string()]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Pide a Steam que se cierre (`steam.exe -shutdown`, ruta del registro). False si no se pudo.
pub fn shutdown_steam() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ,
        };
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        fn wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }
        unsafe {
            let mut hkey = std::ptr::null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide("Software\\Valve\\Steam").as_ptr(),
                0,
                KEY_READ,
                &mut hkey,
            ) != 0
            {
                return false;
            }
            let mut buf = [0u16; 512];
            let mut len = (buf.len() * 2) as u32;
            let rc = RegQueryValueExW(
                hkey,
                wide("SteamExe").as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut u8,
                &mut len,
            );
            RegCloseKey(hkey);
            if rc != 0 {
                return false;
            }
            let n = (len as usize / 2).min(buf.len());
            let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
            let exe = String::from_utf16_lossy(&buf[..end]);
            if exe.is_empty() {
                return false;
            }
            std::process::Command::new(exe)
                .arg("-shutdown")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .is_ok()
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_refresh_only_when_the_published_list_can_change() {
        // Steady stick noise from an inactive pad: nothing to publish.
        assert!(!slots_stale(false, false, true, false));
        // The active pad's own events never refresh.
        assert!(!slots_stale(false, false, false, true));
        // New pad, new active pad, or an inactive pad starting to move do.
        assert!(slots_stale(true, false, true, false));
        assert!(slots_stale(false, true, false, false));
        assert!(slots_stale(false, false, true, true));
    }

    #[test]
    fn a_frozen_sample_stops_counting_as_a_pad() {
        let t = Instant::now();
        let held = Some(GamepadReading {
            lx: 0.0,
            ly: 0.6,
            rx: 0.3,
            ry: 0.0,
            lt: 0.0,
            rt: 0.0,
            buttons: 0,
            packet: 7,
            slot: Some(0),
        });
        assert_eq!(fresh(t, held, t + Duration::from_millis(100)), held);
        assert_eq!(fresh(t, held, t + STALE_AFTER), held);
        assert_eq!(
            fresh(t, held, t + STALE_AFTER + Duration::from_millis(1)),
            None
        );
    }

    #[test]
    fn button_masks_match_xinput() {
        assert_eq!(button_mask(Button::South), XINPUT_A);
        assert_eq!(button_mask(Button::East), XINPUT_B);
        assert_eq!(button_mask(Button::West), XINPUT_X);
        assert_eq!(button_mask(Button::North), XINPUT_Y);
        assert_eq!(button_mask(Button::Select), XINPUT_BACK);
        assert_eq!(button_mask(Button::Start), XINPUT_START);
        assert_eq!(button_mask(Button::Mode), 0);
    }

    #[test]
    fn axis_normalization_and_triggers() {
        let mut p = PadState::default();
        assert!(!p.is_moving());
        p.set_axis(Axis::LeftStickY, 0.15);
        assert!(!p.is_moving()); // ruido por debajo de 0.2 no cuenta como movimiento fantasma
        p.set_axis(Axis::LeftStickY, 1.0);
        assert!(p.is_moving());
        assert_eq!(p.ly, 1.0); // +Y arriba, sin invertir
        p.set_axis(Axis::LeftStickY, 0.0);
        p.set_axis(Axis::LeftZ, -1.0);
        assert_eq!(p.lt, 0.0); // gatillo en reposo
        assert!(!p.is_moving());
        p.set_axis(Axis::RightZ, 1.0);
        assert_eq!(p.rt, 1.0);
        assert!(p.is_moving());
        p.set_axis(Axis::RightZ, -1.0);
        p.set_axis(Axis::DPadX, 1.0);
        assert_eq!(p.buttons & XINPUT_DPAD_RIGHT, XINPUT_DPAD_RIGHT);
        assert!(p.is_moving());
        p.set_axis(Axis::DPadX, 0.0);
        assert_eq!(p.buttons & XINPUT_DPAD_RIGHT, 0);
        assert!(!p.is_moving());
    }

    #[test]
    fn the_wizard_and_a_custom_map_replace_the_known_layout() {
        let r = GamepadReading {
            lx: 0.0,
            ly: 1.0,
            rx: 0.0,
            ry: 0.0,
            lt: 0.5,
            rt: 0.0,
            buttons: XINPUT_A,
            packet: 7,
            slot: Some(2),
        };
        assert_eq!(active_reading(r, None, None, false), Some(r));
        let n = active_reading(r, None, None, true).unwrap();
        assert_eq!(
            (n.ly, n.lt, n.buttons, n.packet, n.slot),
            (0.0, 0.0, 0, 7, Some(2))
        );
        let map = PadMap {
            name: "Radio".into(),
            sticks: [
                None,
                Some(padmap::Axis {
                    code: 5,
                    min: -1.0,
                    center: 0.0,
                    max: 1.0,
                    invert: true,
                    stays: true,
                }),
                None,
                None,
            ],
            buttons: vec![(
                XINPUT_Y,
                padmap::Trigger {
                    code: 9,
                    threshold: 0.0,
                    above: true,
                },
            )],
        };
        // A throttle that stays where it is left: no reading until it reports.
        assert_eq!(active_reading(r, None, Some(&map), false), None);
        let raw = HashMap::from([(5, -1.0), (9, 1.0)]);
        let m = active_reading(r, Some(&raw), Some(&map), false).unwrap();
        assert_eq!(
            (m.lx, m.ly, m.lt, m.buttons, m.slot),
            (0.0, 1.0, 0.0, XINPUT_Y, Some(2))
        );
        // While the wizard listens, even a mapped controller reads neutral.
        let quiet = active_reading(r, Some(&raw), Some(&map), true).unwrap();
        assert_eq!(quiet.buttons, 0);
    }

    #[test]
    fn windows_shoulders_survive_the_legion_gimbal_remap() {
        let both = XINPUT_LEFT_SHOULDER | XINPUT_RIGHT_SHOULDER;
        let trigger = |code| padmap::Trigger {
            code,
            threshold: 0.0,
            above: true,
        };
        let map = PadMap {
            name: "Xbox".into(),
            sticks: [None, None, None, None],
            buttons: vec![
                (XINPUT_BACK, trigger(4)),
                (XINPUT_START, trigger(5)),
                (XINPUT_LEFT_SHOULDER, trigger(u32::MAX - 1)),
                (XINPUT_RIGHT_SHOULDER, trigger(u32::MAX - 3)),
            ],
        };
        let physical = GamepadReading {
            lx: 0.,
            ly: 0.,
            rx: 0.,
            ry: 0.,
            lt: 0.,
            rt: 0.,
            buttons: button_mask(Button::LeftTrigger) | button_mask(Button::RightTrigger),
            packet: 9,
            slot: Some(1),
        };
        let raw = HashMap::from([(4, 1.), (5, 1.)]);
        let s = pad_sample(physical, Some(&raw), Some(&map), false, true).unwrap();
        assert_eq!(s.reading.buttons, XINPUT_BACK | XINPUT_START);
        assert_eq!(s.cut_buttons, both);
        assert_eq!(
            pad_sample(physical, Some(&raw), Some(&map), true, true)
                .unwrap()
                .cut_buttons,
            0
        );
        // Even a conflicting d-pad report must never satisfy the physical chord.
        let raw = HashMap::from([(u32::MAX - 1, 1.), (u32::MAX - 3, 1.)]);
        let pad = GamepadReading {
            buttons: XINPUT_DPAD_UP,
            ..physical
        };
        let s = pad_sample(pad, Some(&raw), Some(&map), false, true).unwrap();
        assert_eq!(s.reading.buttons, both);
        assert_eq!(s.cut_buttons & both, 0);
        assert_eq!(
            pad_sample(pad, Some(&raw), Some(&map), false, false)
                .unwrap()
                .cut_buttons,
            both
        );
    }

    #[test]
    fn provider_starts_or_reports_error_without_panicking() {
        // Sin mando físico: read_full None y slots vacíos; con mando, lectura válida.
        match GilrsSticks::new() {
            Ok(pad) => {
                let r = pad.read_full();
                if let Some(r) = r {
                    assert!(r.lx.abs() <= 1.0 && r.ly.abs() <= 1.0);
                    assert!((0.0..=1.0).contains(&r.lt));
                }
                pad.rumble(0.5, 50);
                pad.rumble_pattern(&[(0.6, 60), (0.0, 40), (0.6, 60)]);
                let _ = pad.other_slots();
            }
            Err(e) => eprintln!("gilrs no disponible en este entorno: {e}"),
        }
        assert!(running_gamepad_hogs().is_empty() || cfg!(windows));
    }
}
