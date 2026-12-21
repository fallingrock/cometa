//! Driver CRSF (Crossfire) por puerto serie/USB de un módulo ELRS externo:
//! BETAFPV ELRS Micro TX 2,4 GHz, RadioMaster Ranger, BetaFPV Nano TX, etc.
//!
//! **Qué es y qué no es.** El módulo ELRS es un enlace de radio, no un dron:
//! Cometa habla con el módulo y el módulo con el receptor del cuadricóptero.
//! Por eso este driver no tiene vídeo ni RTH, y el "armar" es el canal AUX del
//! modelo, no un comando del FC. La telemetría llega **de vuelta** por ELRS
//! (actitud, batería, estadísticas de enlace) y es la que se pinta.
//!
//! **Seguridad.** Los sticks solo se envían si `dry == false`; con SEGURO activo
//! van a neutro salvo gas y ARM, ambos al mínimo. Si el módulo deja de responder
//! (o se desconecta el USB) se dejan de enviar tramas y ganan los failsafes del
//! FC y del módulo: aquí no se inventa un "aterrizaje" que el enlace no puede
//! ordenar.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serialport::SerialPortType;

use crate::crsf;
use crate::driver::{Capabilities, DriverSession, DroneDriver};
use crate::flight::apply_deadzone;
use crate::session::{LogSink, SessionConfig, Shared, Snapshot, Stage};

/// Intervalo de envío de canales. El módulo acepta hasta el ritmo del paquete
/// de radio (hasta 500 Hz); 100 Hz deja margen sin ahogar el puerto.
const SEND_INTERVAL_MS: u64 = 10;
/// Sin ninguna trama del módulo en este tiempo, el enlace se marca perdido.
const LINK_LOST: Duration = Duration::from_millis(500);
/// Sin tramas durante este tiempo se cierra la sesión (el módulo se apagó).
const LINK_GONE: Duration = Duration::from_secs(3);
/// Margen hasta la primera trama: abrir el puerto puede reiniciar el ESP32
/// del módulo (DTR/RTS) y, tras arrancar, aún tiene que fijar el baudio.
pub const FIRST_FRAME_GRACE: Duration = Duration::from_secs(10);

pub const WAITING_FOR_MODULE: &str = "CRSF: esperando tramas del módulo";
pub const NO_RESPONSE: &str = "El Micro TX no responde";
pub const INVALID_DATA: &str = "Hay datos, pero no se reconoce CRSF";
pub const LINK_INTERRUPTED: &str = "Enlace interrumpido. El módulo ya no responde";

fn timeout_reason(received: u64, was_linked: bool) -> &'static str {
    match (received, was_linked) {
        (_, true) => LINK_INTERRUPTED,
        (0, false) => NO_RESPONSE,
        _ => INVALID_DATA,
    }
}

/// Busca puertos que puedan ser un módulo ELRS por USB serie.
pub fn candidates() -> Vec<(String, String)> {
    let Ok(ports) = serialport::available_ports() else {
        return Vec::new();
    };
    ports
        .into_iter()
        .map(|p| {
            let label = match &p.port_type {
                SerialPortType::UsbPort(info) => {
                    let mut s = String::new();
                    if let Some(m) = &info.manufacturer {
                        s.push_str(m);
                    }
                    if let Some(prod) = &info.product {
                        if !s.is_empty() {
                            s.push(' ');
                        }
                        s.push_str(prod);
                    }
                    if s.is_empty() {
                        format!("USB {:04x}:{:04x}", info.vid, info.pid)
                    } else {
                        format!("{s} ({:04x}:{:04x})", info.vid, info.pid)
                    }
                }
                _ => "puerto serie".to_string(),
            };
            (p.port_name, label)
        })
        .collect()
}

/// Driver: fábrica de sesiones CRSF.
pub struct CrsfDriver {
    port: String,
    baud: u32,
    /// Canal AUX que hace de ARM en el modelo (1 = CH5, estilo Betaflight).
    arm_channel: u8,
}

impl CrsfDriver {
    pub fn new(port: impl Into<String>, baud: u32, arm_channel: u8) -> Self {
        Self {
            port: port.into(),
            baud: if baud == 0 { crsf::BAUD_DEFAULT } else { baud },
            // Índice de canal 0..15; CH5 = 4.
            arm_channel: arm_channel.clamp(5, 16) - 1,
        }
    }
}

impl DroneDriver for CrsfDriver {
    fn model(&self) -> &str {
        "elrs-crsf"
    }

    fn display_name(&self) -> &str {
        "ELRS / CRSF"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            telemetry: true,
            sticks: true,
            // "Armar" aquí es el AUX del modelo: el módulo no despega nada.
            commands: false,
            video_stream: false,
            rth: false,
            gimbal: false,
            recording: false,
            mission_upload: false,
        }
    }

    fn session(&self, cfg: SessionConfig) -> Box<dyn DriverSession> {
        Box::new(CrsfSession::new(
            self.port.clone(),
            self.baud,
            self.arm_channel as usize,
            cfg,
        ))
    }
}

pub struct CrsfSession {
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    port: String,
    baud: u32,
    arm_channel: usize,
    cfg: SessionConfig,
    handle: Option<std::thread::JoinHandle<()>>,
    tx_packets: Arc<AtomicU64>,
    rx_packets: Arc<AtomicU64>,
}

impl CrsfSession {
    fn new(port: String, baud: u32, arm_channel: usize, cfg: SessionConfig) -> Self {
        let controls = crate::drivers::neo::Controls {
            dry: true,
            base_gain: cfg.gain.clamp(0.1, 1.0),
            sport_mode: false,
            expo: cfg.settings.expo,
            deadzone: cfg.settings.deadzone,
            hover_throttle: cfg.settings.hover_throttle,
            invert: [
                cfg.settings.invert_throttle,
                cfg.settings.invert_yaw,
                cfg.settings.invert_pitch,
                cfg.settings.invert_roll,
            ],
            control_mode: cfg.settings.mode,
            batt_land_soc: cfg.settings.batt_land_soc,
            geofence_alt_m: cfg.settings.geofence_alt_m,
            geofence_dist_m: cfg.settings.geofence_dist_m,
            geofence_land: cfg.settings.geofence_land,
            gps_takeoff_min: cfg.settings.gps_takeoff_min,
            gps_stable_s: cfg.settings.gps_stable_s,
            allow_no_gps_flight: cfg.settings.allow_no_gps_flight,
            input_source: crate::settings::InputSource::Gamepad,
            ui_modal: false,
            weather_hold: false,
            pending: Vec::new(),
            csv_request: None,
            capture_request: None,
        };
        let mut snap = Snapshot {
            dry: true,
            gain: cfg.gain.clamp(0.1, 1.0),
            method: "crsf".into(),
            ..Default::default()
        };
        snap.status_text = "Desconectado".into();
        let shared = Arc::new(Shared {
            controls: Mutex::new(controls),
            snapshot: Mutex::new(snap),
            log: cfg.log.clone(),
            gamepad: cfg.gamepad.clone(),
            keyboard: Default::default(),
            // CRSF no transporta vídeo: worker nulo para conservar la forma.
            worker: Arc::new(crate::video::VideoWorker::new(
                |stats| -> Box<dyn crate::video::Decoder> {
                    Box::new(crate::video::NullDecoder { stats })
                },
                1,
            )),
            dpad: Mutex::new(VecDeque::new()),
            rf: Mutex::new(None),
            media: Mutex::new(crate::drivers::neo::MediaState::empty()),
        });
        Self {
            shared,
            stop: Arc::new(AtomicBool::new(false)),
            port,
            baud,
            arm_channel,
            cfg,
            handle: None,
            tx_packets: Arc::new(AtomicU64::new(0)),
            rx_packets: Arc::new(AtomicU64::new(0)),
        }
    }
}

/// CRSF is manual. A centred spring stick holds a throttle value, never a height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GasStatus {
    pub confirmed: bool,
    pub enabled: bool,
    pub ready: bool,
    pub percent: u8,
}

#[derive(Default)]
struct Pilot {
    slot: Option<Option<u8>>,
    level: f64,
    enabled: bool,
    ready: bool,
    enable_at: Option<Instant>,
    fc_ready: bool,
    last_tick: Option<Instant>,
}

impl Pilot {
    fn status(&self) -> GasStatus {
        GasStatus {
            confirmed: self.fc_ready,
            enabled: self.enabled,
            ready: self.ready && !self.enabled,
            percent: (self.level * 100.).round() as u8,
        }
    }

    fn lock_gas(&mut self) {
        self.enabled = false;
        self.ready = false;
        self.level = 0.;
        self.last_tick = None;
        self.enable_at = None;
    }

    fn tick(&mut self, now: Instant, gas: f64, deadzone: f64, centred: bool) -> f64 {
        // Never catch up after a stall. Full down bypasses the rate limiter
        // and latches minimum even after the stick springs back.
        if gas <= -0.95 || !gas.is_finite() {
            self.lock_gas();
            return -1.;
        }
        let dt = self.last_tick.replace(now).map_or(0., |prev| {
            now.saturating_duration_since(prev)
                .min(Duration::from_millis(SEND_INTERVAL_MS))
                .as_secs_f64()
        });
        self.ready = self.fc_ready && centred;
        if let Some(request) = self.enable_at.take() {
            if !self.enabled
                && self.ready
                && now.saturating_duration_since(request) <= Duration::from_millis(200)
            {
                self.enabled = true;
                // The button alone can never send thrust.
                return -1.;
            }
        }
        if self.enabled {
            let input = apply_deadzone(gas, deadzone.max(0.10));
            let rate = if input > 0. { 0.20 } else { 0.35 };
            self.level = (self.level + input * rate * dt).clamp(0., 1.);
        }
        2. * self.level - 1.
    }
}

/// A request can only unlock the current armed session, never arm a vehicle.
/// The engine checks mode, freshness, pad identity and neutral again at TX.
pub fn request_progressive_throttle(shared: &Shared) -> bool {
    {
        let s = crate::sync::lock(&shared.snapshot);
        if s.method != "crsf"
            || s.dry
            || s.stage != Stage::Live
            || !s.crsf_gas.ready
            || s.fc_armed() != Some(true)
        {
            return false;
        }
    }
    let mut c = crate::sync::lock(&shared.controls);
    if c.dry {
        return false;
    }
    c.pending
        .push(crate::drivers::neo::Action::CrsfEnableThrottle(
            Instant::now(),
        ));
    true
}

/// Canales CRSF (16 × 11 bits) a partir del mando y del estado de
/// control. Una sola implementación: antes estaba duplicada en la sesión y en
/// el lazo, y las dos podían divergir.
fn build_channels(
    shared: &Arc<Shared>,
    arm_channel: usize,
    land_hold: bool,
    confirmed: bool,
    pilot: &mut Pilot,
) -> [u16; 16] {
    let (dry, expo, deadzone, invert, control_mode, gain, sport) = {
        let c = crate::sync::lock(&shared.controls);
        (
            c.dry,
            c.expo,
            c.deadzone,
            c.invert,
            c.control_mode,
            c.base_gain,
            c.sport_mode,
        )
    };
    let mut ch = safe_channels(arm_channel);
    if dry {
        *pilot = Pilot::default();
        return ch;
    }
    // La muestra validada es la misma que se transmite. Nunca releer el mando
    // entre la comprobación de gas y el empaquetado.
    let pad = shared.gamepad.read_full();
    let Some(pad) = pad.filter(|p| match pilot.slot {
        None => confirmed && !land_hold && ready_to_arm(p, control_mode == 1, invert[0]),
        Some(slot) => p.slot == slot,
    }) else {
        *pilot = Pilot::default();
        crate::sync::lock(&shared.controls).dry = true;
        return ch;
    };
    pilot.slot = Some(pad.slot);
    if land_hold {
        pilot.lock_gas();
    }
    let centred = [pad.lx, pad.ly, pad.rx, pad.ry, pad.lt, pad.rt]
        .iter()
        .all(|v| v.abs() <= 0.10)
        && pad.buttons == 0;
    let gas = pilot.tick(
        Instant::now(),
        gas_stick(&pad, control_mode == 1, invert[0]),
        deadzone,
        centred,
    );
    ch[arm_channel] = crsf::axis_to_channel(1.0);
    if !pilot.enabled {
        return ch;
    }
    let g = if sport { 1.0 } else { gain };
    let shape = |v: f64| apply_expo(apply_deadzone(v, deadzone) * g, expo);
    // Modo e inversiones se aplican por función antes del empaquetado AETR.
    let pitch = if control_mode == 1 { pad.ly } else { pad.ry };
    let orient = |x: f64, i: usize| if invert[i] { -x } else { x };
    let axes = [
        orient(shape(pad.rx), 3),
        orient(shape(pitch), 2),
        gas,
        orient(shape(pad.lx), 1),
    ];
    for (i, a) in axes.iter().enumerate() {
        ch[i] = crsf::axis_to_channel(*a);
    }
    ch
}

/// Sticks al centro; gas y todos los AUX abajo (~988 µs): ARM fuera y, en el
/// Meteor75, AUX2 en ANGLE (900-1300) en vez de HORIZON y AUX3/AUX4 (tortuga,
/// pitido) apagados. Al armar solo sube el canal ARM.
fn safe_channels(arm_channel: usize) -> [u16; 16] {
    let mut ch = [crsf::axis_to_channel(-1.0); 16];
    for axis in [0, 1, 3] {
        ch[axis] = crsf::CH_CENTER;
    }
    debug_assert!(arm_channel >= 4, "el ARM nunca pisa un stick");
    ch
}

/// CRSF landing has no motor bit: it requires armed control, a live link,
/// gas at minimum and the remaining axes centred. No `motors_running` here.
pub fn land_ready(p: &crate::sticks::GamepadReading, mode_one: bool, inverted: bool) -> bool {
    ready_to_arm(p, mode_one, inverted)
}

fn ready_to_arm(p: &crate::sticks::GamepadReading, mode_one: bool, inverted: bool) -> bool {
    let pitch = if mode_one { p.ly } else { p.ry };
    gas_stick(p, mode_one, inverted) <= -0.95
        && [p.lx, p.rx, pitch, p.lt, p.rt]
            .into_iter()
            .all(|v| v.abs() <= 0.10)
        && p.buttons == 0
}

/// Exponencial suave, igual que aplica el driver del Neo al mando.
fn apply_expo(v: f64, expo: f64) -> f64 {
    let v = v.clamp(-1.0, 1.0);
    let e = expo.clamp(0.0, 1.0);
    v * (1.0 - e) + v * v * v * e
}

impl DriverSession for CrsfSession {
    fn snapshot(&self) -> Snapshot {
        crate::sync::lock(&self.shared.snapshot).clone()
    }

    fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }

    fn start(&mut self) {
        if self
            .handle
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
        {
            return;
        }
        self.stop.store(false, Ordering::SeqCst);
        let shared = self.shared.clone();
        let stop = self.stop.clone();
        let port_name = self.port.clone();
        let baud = self.baud;
        let arm_channel = self.arm_channel;
        let tx = self.tx_packets.clone();
        let rx = self.rx_packets.clone();
        let log = self.cfg.log.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-crsf".into())
            .spawn(move || run_engine(shared, stop, port_name, baud, arm_channel, tx, rx, log));
        match handle {
            Ok(h) => self.handle = Some(h),
            Err(e) => {
                self.cfg
                    .log
                    .error(&format!("[crsf] thread_start_failed err=\"{e}\""));
            }
        }
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let mut snap = crate::sync::lock(&self.shared.snapshot);
        if snap.stage != Stage::Error {
            snap.stage = Stage::Disconnected;
            snap.status_text = "Desconectado".into();
        }
    }

    fn is_running(&self) -> bool {
        self.handle
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }

    /// Despegar no es una acción de CRSF: el AUX de arm ya se envía con los
    /// sticks. Se devuelve false con el motivo visible en vez de fingir.
    fn request_takeoff(&self) -> bool {
        let why = "CRSF no tiene despegue automático";
        {
            let mut s = crate::sync::lock(&self.shared.snapshot);
            s.takeoff_refusal = why.into();
            s.status_text = why.into();
        }
        self.shared
            .log
            .warn("[crsf] takeoff_unsupported reason=no_auto_takeoff");
        false
    }

    // Únicamente una acción explícita de la interfaz puede solicitar el
    // cambio. El bucle serie vuelve a validar el enlace y el mando antes de TX.
    fn set_dry(&self, dry: bool) {
        crate::sync::lock(&self.shared.controls).dry = dry;
    }

    fn request_land(&self) {
        if !self.landing_allowed_now() {
            self.shared
                .log
                .warn("[crsf] land_blocked requires=armed+live+throttle_min+sticks_center");
            return;
        }
        crate::sync::lock(&self.shared.controls)
            .pending
            .push(crate::drivers::neo::Action::Land);
    }

    /// CRSF has no automatic landing: "land now" holds the throttle down too.
    fn request_force_land(&self) {
        self.request_land();
    }

    fn set_gain(&self, gain: f64) {
        crate::sync::lock(&self.shared.controls).base_gain = gain.clamp(0.1, 1.0);
    }

    /// Expo and dead zone apply at once. Stick mode and inversions
    /// only while control is off: switching them armed would swap throttle and
    /// pitch in flight. The app sends them again right before control is on.
    fn set_control_profile(
        &self,
        expo: f64,
        invert: [bool; 4],
        mode: u8,
        deadzone: f64,
        _hover: f64,
    ) {
        let mode = if mode == 1 { 1 } else { 2 };
        let deferred = {
            let mut c = crate::sync::lock(&self.shared.controls);
            c.expo = expo.clamp(0.0, 0.6);
            c.deadzone = deadzone.clamp(0.03, 0.25);
            if c.dry {
                c.invert = invert;
                c.control_mode = mode;
            }
            !c.dry && (c.invert != invert || c.control_mode != mode)
        };
        if deferred {
            self.shared
                .log
                .info("[crsf] stick_mode_deferred apply=control_reactivated");
        }
    }
}

impl CrsfSession {
    fn landing_allowed_now(&self) -> bool {
        let (dry, mode, invert) = {
            let c = crate::sync::lock(&self.shared.controls);
            (c.dry, c.control_mode, c.invert[0])
        };
        let stage = crate::sync::lock(&self.shared.snapshot).stage;
        let pad = self.shared.gamepad.read_full();
        !dry && stage == Stage::Live && pad.is_some_and(|p| land_ready(&p, mode == 1, invert))
    }

    /// Constructor para pruebas del protocolo: no abre ningún puerto; el lazo
    /// se ejecuta con `link_loop` sobre un transporte en memoria.
    pub fn for_test(cfg: SessionConfig) -> Self {
        Self::new(String::new(), crsf::BAUD_DEFAULT, 4, cfg)
    }
}

/// 10 ms slots: 50 stalled writes in a row is half a second without sending.
const MAX_WRITE_STALLS: u32 = 50;

/// Status hints when the receiver link is up but aircraft telemetry is not.
const TELEMETRY_SLOW: &str = "telemetría lenta: sube Telem Ratio del módulo a 1:4";
const TELEMETRY_NONE: &str =
    "sin telemetría del dron: Telem Ratio 1:4 en el módulo y feature TELEMETRY en Betaflight";

/// Shown when "Activar control" is refused, so SEGURO never comes back silently.
const ARM_REFUSED: &str =
    "No armado: gas abajo del todo, resto de sticks centrados, sin botones y con telemetría del dron";
/// Cometa sends ARM high but Betaflight's own flight-mode frame still says
/// disarmed. CRSF does not carry the arming-disabled reason itself.
const FC_NOT_ARMED: &str = "Betaflight no ha armado. Control desactivado.";
const FC_DISARMED: &str = "Betaflight ha desarmado. Control desactivado.";
/// Betaflight arms on the next RC frame; telemetry may take a few frames more.
const FC_ARM_GRACE: Duration = Duration::from_millis(1500);

// Flight-mode telemetry can arrive slower than link statistics.
// Count two distinct recent reports, even with a 1 Hz mode update.
const MODE_INTERVAL: Duration = Duration::from_millis(1500);

/// Bucle del engine: abre el puerto y mantiene canales y telemetría.
#[allow(clippy::too_many_arguments)]
fn run_engine(
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    port_name: String,
    baud: u32,
    arm_channel: usize,
    tx_packets: Arc<AtomicU64>,
    rx_packets: Arc<AtomicU64>,
    log: Arc<LogSink>,
) {
    // El puerto lo ha elegido el usuario en el selector, pero se resuelve otra vez:
    // si Windows ha renumerado y ese COM es ahora la controladora, no se abre.
    let mut port = match crate::ports::abrir(&port_name, baud, Duration::from_millis(1), true) {
        Ok(p) => {
            log.info(&format!(
                "[crsf] port_opened port=\"{port_name}\" baud={baud}"
            ));
            p
        }
        Err(e) => {
            log.error(&format!(
                "[crsf] port_open_failed port=\"{port_name}\" err=\"{e}\""
            ));
            let mut s = crate::sync::lock(&shared.snapshot);
            s.stage = Stage::Error;
            s.status_text = format!("{port_name} · {e}");
            s.error = s.status_text.clone();
            return;
        }
    };
    link_loop(
        &shared,
        &stop,
        &mut port,
        arm_channel,
        &tx_packets,
        &rx_packets,
        &log,
    );
}

/// Gas stick after stick mode and inversion: -1 = fully down.
fn gas_stick(p: &crate::sticks::GamepadReading, mode_one: bool, inverted: bool) -> f64 {
    let gas = if mode_one { p.ry } else { p.ly };
    if inverted {
        -gas
    } else {
        gas
    }
}

/// The same frame is observed many times by the TX loop. Count only
/// distinct, recent Betaflight reports. Silence is never a disarm signal.
#[derive(Default)]
struct ArmFeedback {
    since: Option<Instant>,
    armed: bool,
    disarmed_at: Option<Instant>,
}

impl ArmFeedback {
    fn observe(&mut self, telemetry: &TelemetryAge, now: Instant) -> Option<&'static str> {
        let since = self.since?;
        let (at, _) = telemetry.flight_mode.as_ref()?;
        if now.saturating_duration_since(*at) > MODE_INTERVAL || telemetry.failsafe(now) {
            self.disarmed_at = None;
            return None;
        }
        if telemetry.fc_armed(since)? {
            self.armed = true;
            self.disarmed_at = None;
            return None;
        }
        let first = *self.disarmed_at.get_or_insert(*at);
        if at.saturating_duration_since(first) > MODE_INTERVAL {
            self.disarmed_at = Some(*at);
            return None;
        }
        if at.saturating_duration_since(first) < Duration::from_millis(50) {
            return None;
        }
        if self.armed {
            Some(FC_DISARMED)
        } else if at.saturating_duration_since(since) >= FC_ARM_GRACE {
            Some(FC_NOT_ARMED)
        } else {
            None
        }
    }

    fn ready(&self, telemetry: &TelemetryAge, now: Instant) -> bool {
        self.armed
            && self.disarmed_at.is_none()
            && !telemetry.failsafe(now)
            && telemetry.flight_mode.as_ref().is_some_and(|(at, mode)| {
                now.saturating_duration_since(*at) <= LINK_LOST
                    && matches!(mode.as_str(), "STAB" | "ACRO" | "HOR" | "AIR")
            })
    }
}

/// Lazo del enlace sobre cualquier transporte `Read + Write`. En producción es
/// el puerto serie; en las pruebas, un socketpair: así se ejercita el protocolo
/// entero sin hardware y sin depender de PTYs.
#[allow(clippy::too_many_arguments)]
pub fn link_loop<T: std::io::Read + std::io::Write>(
    shared: &Arc<Shared>,
    stop: &Arc<AtomicBool>,
    port: &mut T,
    arm_channel: usize,
    tx_packets: &Arc<AtomicU64>,
    rx_packets: &Arc<AtomicU64>,
    log: &Arc<LogSink>,
) {
    let t0 = Instant::now();
    let mut last_rx: Option<Instant> = None;
    let mut received = 0u64;
    let mut stats = None;
    let mut telemetry = TelemetryAge::default();
    let mut pilot = Pilot::default();
    let arm_channel = arm_channel.clamp(4, 15);
    crate::sync::lock(&shared.controls).dry = true;
    let mut parser = crsf::Parser::new();
    let mut land_hold = false;
    let mut feedback = ArmFeedback::default();
    let mut next_send = Instant::now();

    // Consecutive write stalls tolerated before the link counts as lost (~0.5 s).

    let mut write_stalls = 0u32;
    'session: while !stop.load(Ordering::SeqCst) {
        let now = Instant::now();

        // --- RX: tramas del módulo (telemetría de vuelta y estado de ELRS).
        let mut buf = [0u8; 256];
        // El ruido continuo tampoco debe impedir el cierre ni monopolizar TX.
        for _ in 0..8 {
            if stop.load(Ordering::Acquire) {
                break;
            }
            match port.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    received += n as u64;
                    for pkt in parser.push(&buf[..n]) {
                        // Un eco RC, ruido, CRC incorrecto o una trama corta no
                        // demuestran que se haya recibido telemetría.
                        if pkt.ftype == crsf::TYPE_LINK_STATS {
                            let Some(st) = crsf::decode_link_stats(&pkt.payload) else {
                                continue;
                            };
                            stats = Some((now, st));
                        } else if pkt.ftype == crsf::TYPE_FLIGHT_MODE {
                            // Betaflight's own arm state: ARM high alone proves nothing.
                            let Some(mode) = crsf::decode_flight_mode(&pkt.payload) else {
                                continue;
                            };
                            telemetry.flight_mode = Some((now, mode));
                        } else if ingest(shared, &pkt) {
                            telemetry.record(pkt.ftype, now);
                        } else {
                            // Las tramas propias del módulo prueban que el USB y
                            // el baudio funcionan, no que haya enlace con el dron.
                            if matches!(
                                pkt.ftype,
                                crsf::TYPE_DEVICE_INFO
                                    | crsf::TYPE_ELRS_STATUS
                                    | crsf::TYPE_RADIO_ID
                            ) {
                                telemetry.module = Some(now);
                            }
                            continue;
                        }
                        rx_packets.fetch_add(1, Ordering::Relaxed);
                        last_rx = Some(now);
                    }
                }
                // TimedOut es el caso normal del puerto serie (timeout de 1 ms);
                // WouldBlock el del transporte no bloqueante de las pruebas.
                Err(ref e)
                    if e.kind() == std::io::ErrorKind::TimedOut
                        || e.kind() == std::io::ErrorKind::WouldBlock =>
                {
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    log.warn(&format!("[crsf] port_read_failed kind={:?}", e.kind()));
                    let mut s = crate::sync::lock(&shared.snapshot);
                    s.stage = Stage::Error;
                    s.status_text = "CRSF · error de lectura USB".into();
                    s.error = s.status_text.clone();
                    break 'session;
                }
            }
        }

        // The read above can block until the port timeout: TX keeps its own clock.
        let now = Instant::now();
        let fresh_stats = stats
            .filter(|(t, _)| now.duration_since(*t) <= LINK_LOST)
            .map(|(_, st)| st);
        let confirmed = telemetry.confirmed(now, fresh_stats);

        // --- Comandos pendientes (aterrizar = gas abajo hasta tocar).
        // L/F exigen control armado, Stage::Live, gas mínimo y ejes centrados;
        // CRSF no tiene bit de motor y nunca consulta motors_running().
        let actions: Vec<crate::drivers::neo::Action> = {
            let mut c = crate::sync::lock(&shared.controls);
            std::mem::take(&mut c.pending)
        };
        let (dry, mode, invert) = {
            let c = crate::sync::lock(&shared.controls);
            (c.dry, c.control_mode, c.invert[0])
        };
        let live_stage = crate::sync::lock(&shared.snapshot).stage == Stage::Live;
        for a in actions {
            if let crate::drivers::neo::Action::CrsfEnableThrottle(at) = a {
                if !dry
                    && pilot.slot.is_some()
                    && !pilot.enabled
                    && pilot.ready
                    && live_stage
                    && confirmed
                {
                    pilot.enable_at = Some(at);
                }
                continue;
            }
            if matches!(
                a,
                crate::drivers::neo::Action::Land | crate::drivers::neo::Action::ForceLand
            ) {
                let pad = shared.gamepad.read_full();
                let allowed = !dry
                    && live_stage
                    && confirmed
                    && pad.is_some_and(|p| land_ready(&p, mode == 1, invert));
                if allowed {
                    land_hold = true;
                    log.info("[crsf] land_started throttle=min");
                } else {
                    log.warn("[crsf] land_ignored requires=armed+live+throttle_min+sticks_center");
                }
            }
        }
        // --- TX: canales a 100 Hz, sin deriva (se recupera si va más de un hueco tarde).
        if now >= next_send {
            next_send += Duration::from_millis(SEND_INTERVAL_MS);
            if next_send < now {
                next_send = now + Duration::from_millis(SEND_INTERVAL_MS);
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            let was_armed = pilot.slot.is_some();
            let previously_confirmed = feedback.armed;
            let refusal = feedback.observe(&telemetry, now);
            if let Some(reason) = refusal {
                // Drop AUX and gas in this very packet, before encoding.
                crate::sync::lock(&shared.controls).dry = true;
                crate::sync::lock(&shared.snapshot).takeoff_refusal = reason.into();
                log.warn("[crsf] fc_not_armed arm_low=true throttle=min");
            } else if feedback.armed && !previously_confirmed {
                if let Some((_, mode)) = &telemetry.flight_mode {
                    log.info(&format!("[crsf] fc_armed mode={mode}"));
                }
            }
            pilot.fc_ready = confirmed && live_stage && feedback.ready(&telemetry, now);
            let requested = !crate::sync::lock(&shared.controls).dry;
            let enabled_before = pilot.enabled;
            let ch = build_channels(shared, arm_channel, land_hold, confirmed, &mut pilot);
            if enabled_before != pilot.enabled {
                log.info(if pilot.enabled {
                    "[crsf] progressive_throttle enabled=true gas=min"
                } else {
                    "[crsf] progressive_throttle enabled=false gas=min"
                });
            }
            match (was_armed, pilot.slot.is_some()) {
                (false, true) => {
                    log.info("[crsf] armed aux=high gas=min");
                    crate::sync::lock(&shared.snapshot).takeoff_refusal.clear();
                    feedback = ArmFeedback {
                        since: Some(now),
                        ..Default::default()
                    };
                }
                (true, false) => {
                    log.warn(if refusal.is_some() {
                        "[crsf] disarmed reason=fc_disarmed"
                    } else if requested {
                        "[crsf] disarmed reason=pad_lost_or_changed"
                    } else {
                        "[crsf] disarmed reason=safe"
                    });
                }
                // Control requested but refused: build_channels turned dry back on.
                (false, false) if requested => {
                    let pad = shared.gamepad.read_full();
                    let reason = if !confirmed {
                        "no_telemetry"
                    } else if land_hold {
                        "land_hold"
                    } else if pad.is_none() {
                        "no_pad"
                    } else {
                        "sticks_not_ready"
                    };
                    log.warn(&format!("[crsf] arm_refused reason={reason}"));
                    crate::sync::lock(&shared.snapshot).takeoff_refusal = ARM_REFUSED.into();
                }
                _ => {}
            }
            land_hold = false;
            if pilot.slot.is_none() {
                feedback = ArmFeedback::default();
            }
            let payload = crsf::encode_channels(&ch);
            let frame = crsf::frame(crsf::TYPE_CHANNELS, &payload);
            let written = port.write_all(&frame);
            if written.is_ok() {
                write_stalls = 0;
                tx_packets.fetch_add(1, Ordering::Relaxed);
                let mut s = crate::sync::lock(&shared.snapshot);
                let a = &ch;
                s.last_sticks = [a[0], a[1], a[2], a[3]];
                s.dry = pilot.slot.is_none();
                s.crsf_gas = pilot.status();
            } else if written.as_ref().is_err_and(|e| {
                matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::Interrupted
                )
            }) && write_stalls < MAX_WRITE_STALLS
            {
                // A busy USB-UART can miss one 5 ms slot: skip it instead of disarming.
                write_stalls += 1;
            } else {
                let mut s = crate::sync::lock(&shared.snapshot);
                s.stage = Stage::Error;
                s.status_text = "CRSF · error de escritura".into();
                s.error = s.status_text.clone();
                break;
            }
            // Un módulo que no contesta no tiene por qué seguir recibiendo
            // órdenes: si está mudo se para el envío y manda su failsafe.
            let silent = last_rx
                .max(telemetry.module)
                .map(|t| now.duration_since(t) > LINK_GONE)
                .unwrap_or(t0.elapsed() > FIRST_FRAME_GRACE);
            if silent {
                stop.store(true, Ordering::SeqCst);
                let reason =
                    timeout_reason(received, last_rx.is_some() || telemetry.module.is_some());
                log.warn(&format!(
                    "[crsf] timeout elapsed_ms={} bytes_rx={received} module={} telemetry={} tx={}",
                    t0.elapsed().as_millis(),
                    telemetry.module.is_some(),
                    rx_packets.load(Ordering::Relaxed),
                    tx_packets.load(Ordering::Relaxed)
                ));
                let mut s = crate::sync::lock(&shared.snapshot);
                s.stage = Stage::Error;
                s.status_text = reason.into();
                s.error = s.status_text.clone();
            }
        }

        // --- Snapshot.
        publish_crsf(
            shared,
            tx_packets,
            rx_packets,
            now,
            t0,
            last_rx,
            (fresh_stats, &telemetry),
        );
        // Wake for the next send; the port read above already waits for RX.
        let wait = next_send.saturating_duration_since(Instant::now());
        std::thread::sleep(wait.min(Duration::from_millis(2)));
    }

    // Al salir: canales al centro y ARM abajo UNA vez, para no dejar el modelo
    // armado si se cierra la app. Si el puerto ya falló, se ignora.
    let safe = safe_channels(arm_channel);
    let _ = port.write_all(&crsf::frame(
        crsf::TYPE_CHANNELS,
        &crsf::encode_channels(&safe),
    ));
    let _ = port.flush();
    // This is the local state. A failed serial write cannot prove that the FC disarmed.
    {
        let mut controls = crate::sync::lock(&shared.controls);
        controls.dry = true;
        controls.pending.clear();
    }
    {
        let mut s = crate::sync::lock(&shared.snapshot);
        s.dry = true;
        s.land_ready = false;
        s.link_health = None;
        s.fc_mode = None;
        s.crsf_gas = GasStatus::default();
        if s.stage != Stage::Error {
            s.stage = Stage::Disconnected;
            s.status_text = "Desconectado".into();
        }
    }
    log.info("[crsf] engine_stopped neutral_requested=true");
}

/// OSD neutro para el primer paquete de telemetría CRSF.
fn neutral_osd() -> crate::flight::Osd {
    let mut o = crate::flight::decode_osd(&[0u8; 39]).unwrap_or_else(|| {
        // decode_osd con todo ceros es válido; el fallback es defensivo.
        unreachable!("decode_osd acepta 39 bytes")
    });
    o.motor_on = false;
    o
}

/// Aplica una trama recibida al snapshot.
fn ingest(shared: &Arc<Shared>, pkt: &crsf::Packet) -> bool {
    let mut s = crate::sync::lock(&shared.snapshot);
    match pkt.ftype {
        crsf::TYPE_ATTITUDE => {
            let Some((pitch, roll, yaw)) = crsf::decode_attitude(&pkt.payload) else {
                return false;
            };
            let osd = s.osd.get_or_insert_with(neutral_osd);
            osd.pitch = pitch;
            osd.roll = roll;
            osd.yaw = yaw;
        }
        crsf::TYPE_BATTERY => {
            let Some((v, _a, _mah, pct)) = crsf::decode_battery(&pkt.payload) else {
                return false;
            };
            s.batt = Some(crate::flight::Battery {
                voltage_mv: (v * 1000.0) as u32,
                current_ma: 0,
                full_mah: 0,
                remain_mah: 0,
                temp_raw: 0,
                cells: 0,
                soc: pct,
            });
        }
        crsf::TYPE_GPS => {
            let Some((lat, lon, sats, alt)) = crsf::decode_gps(&pkt.payload) else {
                return false;
            };
            let osd = s.osd.get_or_insert_with(neutral_osd);
            osd.lat = lat;
            osd.lon = lon;
            osd.sats = sats;
            osd.height_m = alt;
            osd.height_ref = crate::flight::AltitudeReference::Unknown;
            osd.amsl_m = None;
        }
        _ => return false,
    }
    true
}

/// Las estadísticas del módulo siguen llegando aunque deje de emitir el dron.
/// Cada sensor caduca por separado. GPS y batería suelen actualizarse más
/// despacio que la actitud, pero no amplían la ventana para activar control.
#[derive(Default)]
struct TelemetryAge {
    attitude: Option<Instant>,
    gps: Option<Instant>,
    battery: Option<Instant>,
    /// Última trama del propio módulo (0x29, 0x2E, 0x3A). Mantiene viva la
    /// sesión, nunca cuenta como telemetría del dron.
    module: Option<Instant>,
    /// Betaflight flight-mode text (0x21), e.g. "STAB" armed or "ACRO*" disarmed.
    flight_mode: Option<(Instant, String)>,
}

impl TelemetryAge {
    fn failsafe(&self, now: Instant) -> bool {
        self.flight_mode.as_ref().is_some_and(|(at, mode)| {
            now.duration_since(*at) <= LINK_GONE && mode.starts_with("!FS!")
        })
    }

    // Only gate new control requests. A missing downlink by itself must
    // never cut the pilot's existing uplink.
    fn confirmed(&self, now: Instant, fresh_stats: Option<crsf::LinkStats>) -> bool {
        self.recent(now) && fresh_stats.is_some_and(|s| s.uplink_lq > 0) && !self.failsafe(now)
    }

    fn record(&mut self, kind: u8, now: Instant) {
        match kind {
            crsf::TYPE_ATTITUDE => self.attitude = Some(now),
            crsf::TYPE_GPS => self.gps = Some(now),
            crsf::TYPE_BATTERY => self.battery = Some(now),
            _ => {}
        }
    }

    fn recent(&self, now: Instant) -> bool {
        self.last_aircraft()
            .is_some_and(|t| now.duration_since(t) <= LINK_LOST)
    }

    fn last_aircraft(&self) -> Option<Instant> {
        let mode = self.flight_mode.as_ref().map(|(t, _)| *t);
        [self.attitude, self.gps, self.battery, mode]
            .into_iter()
            .flatten()
            .max()
    }

    /// Betaflight 4.5 `crsfFrameFlightMode` appends '*' while NOT armed. Only a
    /// frame received after `since` (ARM raised) counts: an older "STAB" from
    /// before a quick SEGURO/re-arm must not read as armed.
    fn fc_armed(&self, since: Instant) -> Option<bool> {
        self.flight_mode
            .as_ref()
            .filter(|(t, _)| *t >= since)
            .map(|(_, m)| !m.ends_with('*'))
    }

    fn expire(&self, s: &mut Snapshot, now: Instant) {
        let age = |when: Option<Instant>| when.map(|t| now.duration_since(t));
        let attitude = age(self.attitude).filter(|dt| *dt <= LINK_LOST);
        let gps = age(self.gps).is_some_and(|dt| dt <= LINK_GONE);
        s.osd_age_s = attitude.map(|dt| dt.as_secs_f64());
        s.gps_age_s = age(self.gps).map(|dt| dt.as_secs_f64());
        s.battery_age_s = age(self.battery).map(|dt| dt.as_secs_f64());
        let mode = self
            .flight_mode
            .as_ref()
            .filter(|(t, _)| now.duration_since(*t) <= LINK_GONE)
            .map(|(_, m)| m.as_str());
        if s.fc_mode.as_deref() != mode {
            s.fc_mode = mode.map(str::to_owned);
        }
        if age(self.battery).is_none_or(|dt| dt > LINK_GONE) {
            s.batt = None;
        }
        if !gps && attitude.is_none() {
            s.osd = None;
        } else if let Some(osd) = &mut s.osd {
            if !gps {
                osd.lat = 0.0;
                osd.lon = 0.0;
                osd.height_m = 0.0;
                osd.height_ref = crate::flight::AltitudeReference::Unknown;
                osd.amsl_m = None;
                osd.sats = 0;
            }
            if attitude.is_none() {
                osd.pitch = 0.0;
                osd.roll = 0.0;
                osd.yaw = 0.0;
            }
        }
    }
}

fn publish_crsf(
    shared: &Arc<Shared>,
    tx: &AtomicU64,
    rx: &AtomicU64,
    now: Instant,
    t0: Instant,
    last_rx: Option<Instant>,
    (stats, telemetry): (Option<crsf::LinkStats>, &TelemetryAge),
) {
    let input_source = crate::sync::lock(&shared.controls).input_source;
    let mut s = crate::sync::lock(&shared.snapshot);
    s.input_source = input_source;
    telemetry.expire(&mut s, now);
    s.link_health = None;
    s.land_ready = false;
    if s.stage == Stage::Error {
        return;
    }
    s.tx_packets = tx.load(Ordering::Relaxed);
    s.rx_packets = rx.load(Ordering::Relaxed);
    s.link_age_s = last_rx.map(|t| now.duration_since(t).as_secs_f64());
    s.session_age_s = Some(now.duration_since(t0).as_secs_f64());
    let live = s
        .link_age_s
        .map(|a| a <= LINK_LOST.as_secs_f64())
        .unwrap_or(false);
    if live {
        s.stage = Stage::Connecting;
        if telemetry.failsafe(now) {
            s.status_text = "Betaflight en FAILSAFE".into();
            return;
        }
        if !telemetry.recent(now) {
            // Aircraft frames that still arrive, only more than 0.5 s apart,
            // mean the module's Telem Ratio is too low (1:64 did exactly this).
            let slow = telemetry
                .last_aircraft()
                .is_some_and(|t| now.duration_since(t) <= LINK_GONE);
            s.status_text = match stats {
                Some(st) if st.uplink_lq > 0 => format!(
                    "ELRS {:.0} % · {}",
                    st.uplink_lq,
                    if slow { TELEMETRY_SLOW } else { TELEMETRY_NONE }
                ),
                _ => "ELRS · sin enlace con el receptor (¿encendido y enlazado?)".into(),
            };
            return;
        }
        let Some(stats) = stats else {
            s.status_text = "CRSF · sin estadísticas recientes de radio".into();
            return;
        };
        if !telemetry.confirmed(now, Some(stats)) {
            s.status_text = "CRSF · sin enlace de radio".into();
            return;
        }
        s.stage = Stage::Live;
        s.status_text = format!("ELRS {:.0} % · {} dBm", stats.uplink_lq, stats.rssi_dbm());
        if let Some(mode) = s.fc_mode.as_deref() {
            s.status_text = format!("{} · {}", s.status_text, fc_mode_text(mode));
        }
        // Salud del enlace con los datos que este transporte sí tiene: edad de
        // la última trama y calidad del módulo (LQ) como si fuera la cadencia.
        // Sin vídeo: los campos de vídeo/cola van a 0 a propósito.
        s.link_health = Some(crate::link_health::LinkHealth::evaluate(
            s.link_age_s,
            Some(stats.uplink_lq as f32),
            None,
            1, // hay enlace: no es «vídeo a cero»
            0,
            0,
            0,
            0,
            None,
            None,
        ));
    } else if telemetry.module.is_some() {
        // ELRS 3.x solo manda estadísticas (0x14) con el receptor enlazado.
        s.stage = Stage::Connecting;
        s.status_text = "ELRS · módulo conectado, sin enlace con el receptor".into();
    } else {
        s.stage = Stage::Connecting;
        s.status_text = WAITING_FOR_MODULE.into();
    }
    let (dry, mode, invert) = {
        let c = crate::sync::lock(&shared.controls);
        (c.dry, c.control_mode, c.invert[0])
    };
    let pad = shared.gamepad.read_full();
    s.land_ready = !dry
        && s.stage == Stage::Live
        && s.fc_armed() != Some(false)
        && pad.is_some_and(|p| land_ready(&p, mode == 1, invert));
}

/// Status piece for Betaflight's flight-mode text (pieces join with " · ").
fn fc_mode_text(mode: &str) -> &'static str {
    match mode.strip_suffix('*') {
        _ if mode.starts_with("!FS!") => "Betaflight en FAILSAFE",
        Some("WAIT") => "Betaflight desarmado · esperando GPS",
        Some(_) => "Betaflight desarmado",
        None => match mode {
            "STAB" => "Betaflight ARMADO · Angle",
            "HOR" => "Betaflight ARMADO · Horizon",
            "RTH" => "Betaflight ARMADO · GPS Rescue",
            "ACRO" | "AIR" => "Betaflight ARMADO · Acro",
            _ => "Betaflight ARMADO",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sticks::NullSticks;

    fn session() -> CrsfSession {
        let log = Arc::new(LogSink::new(&std::env::temp_dir()));
        let mut cfg = SessionConfig::new(log, Arc::new(NullSticks));
        cfg.method = "crsf".into();
        CrsfSession::new("COM_TEST".into(), crsf::BAUD_DEFAULT, 4, cfg)
    }

    #[test]
    fn module_frames_never_refresh_the_aircraft_sensors() {
        let sess = session();
        let shared = &sess.shared;
        let mut ages = TelemetryAge::default();
        let t = Instant::now();
        for (kind, payload) in [
            (crsf::TYPE_ATTITUDE, vec![1; 6]),
            (crsf::TYPE_GPS, vec![2; 15]),
            (crsf::TYPE_BATTERY, vec![1; 8]),
        ] {
            assert!(ingest(
                shared,
                &crsf::Packet {
                    ftype: kind,
                    payload
                }
            ));
            ages.record(kind, t);
        }
        let count = AtomicU64::new(1);
        let publish = |now, ages: &TelemetryAge| {
            let stats = crsf::LinkStats {
                uplink_lq: 95,
                ..Default::default()
            };
            publish_crsf(
                shared,
                &count,
                &count,
                now,
                t,
                Some(now),
                (Some(stats), ages),
            );
            shared.snapshot.lock().unwrap().clone()
        };
        let live = publish(t, &ages);
        assert!(live.link_health.is_some() && live.osd_age_s.is_some());
        let lost = publish(t + Duration::from_secs(1), &ages);
        assert_eq!(lost.stage, Stage::Connecting);
        assert!(lost.link_health.is_none() && lost.osd_age_s.is_none());
        assert_eq!(lost.osd.unwrap().sats, 2);
        let later = t + Duration::from_secs(4);
        let expired = publish(later, &ages);
        assert!(expired.osd.is_none() && expired.batt.is_none());
        ages.record(crsf::TYPE_ATTITUDE, later);
        assert!(ingest(
            shared,
            &crsf::Packet {
                ftype: crsf::TYPE_ATTITUDE,
                payload: vec![1; 6]
            }
        ));
        let back = publish(later, &ages);
        assert!(back.osd_age_s.is_some() && back.batt.is_none());
        assert_eq!(back.osd.unwrap().sats, 0);
    }

    #[test]
    fn capabilities_are_honest_about_what_crsf_cannot_do() {
        let d = CrsfDriver::new("COM1", 0, 5);
        let c = d.capabilities();
        assert!(c.telemetry && c.sticks);
        assert!(!c.video_stream, "CRSF no lleva vídeo");
        assert!(!c.rth, "el enlace no puede volver a casa");
        assert!(!c.gimbal);
        assert!(!c.commands);
    }

    #[test]
    fn seguro_centers_sticks_and_drops_the_arm_channel() {
        let s = session();
        s.shared.controls.lock().unwrap().dry = true;
        let ch = build_channels(&s.shared, s.arm_channel, false, true, &mut Pilot::default());
        assert_eq!(ch[2], crsf::axis_to_channel(-1.0));
        for v in [&ch[0], &ch[1], &ch[3]] {
            assert_eq!(*v, crsf::CH_CENTER, "con SEGURO los ejes van al centro");
        }
        assert_eq!(
            ch[4],
            crsf::axis_to_channel(-1.0),
            "ARM debe quedar abajo con SEGURO"
        );
        // AUX2 a 1500 µs sería HORIZON en el Meteor75; abajo es ANGLE.
        assert!(ch[5..].iter().all(|&c| c == crsf::axis_to_channel(-1.0)));
    }

    #[test]
    fn stick_mode_waits_for_control_off_and_land_now_holds_throttle() {
        let s = session();
        let mode = |s: &CrsfSession| s.shared.controls.lock().unwrap().control_mode;
        let other = if mode(&s) == 1 { 2 } else { 1 };
        s.shared.controls.lock().unwrap().dry = false;
        s.set_control_profile(0.2, [false; 4], other, 0.1, 0.35);
        assert_ne!(mode(&s), other, "armado no se intercambian gas y cabeceo");
        assert_eq!(s.shared.controls.lock().unwrap().expo, 0.2);
        s.shared.controls.lock().unwrap().dry = true;
        s.set_control_profile(0.2, [false; 4], other, 0.1, 0.35);
        assert_eq!(mode(&s), other);
        // SEGURO/desarmado y sin mando listo: L/F no encolan nada.
        s.request_force_land();
        assert!(s.shared.controls.lock().unwrap().pending.is_empty());
    }

    #[test]
    fn missing_gamepad_blocks_arm() {
        let s = session();
        s.shared.controls.lock().unwrap().dry = false;
        let ch = build_channels(&s.shared, s.arm_channel, false, true, &mut Pilot::default());
        assert_eq!(ch[4], crsf::axis_to_channel(-1.0));
    }

    struct SimPad(std::sync::Mutex<crate::sticks::GamepadReading>);
    impl crate::sticks::GamepadProvider for SimPad {
        fn read_full(&self) -> Option<crate::sticks::GamepadReading> {
            Some(*self.0.lock().unwrap())
        }
        fn rumble(&self, _: f64, _: u32) {}
    }
    #[test]
    fn control_requires_fresh_data_same_pad_and_low_throttle_in_each_mode() {
        for mode in [1, 2] {
            for inverted in [false, true] {
                let pad = Arc::new(SimPad(std::sync::Mutex::new(
                    crate::sticks::GamepadReading {
                        lx: 0.0,
                        ly: 0.0,
                        rx: 0.0,
                        ry: 0.0,
                        lt: 0.0,
                        rt: 0.0,
                        buttons: 0,
                        packet: 1,
                        slot: Some(0),
                    },
                )));
                let mut cfg =
                    SessionConfig::new(Arc::new(LogSink::new(&std::env::temp_dir())), pad.clone());
                cfg.dry = false;
                cfg.settings.mode = mode;
                cfg.settings.invert_throttle = inverted;
                let s = CrsfSession::for_test(cfg);
                let mut slot = Pilot::default();
                let low = crsf::axis_to_channel(-1.0);
                assert!(s.snapshot().dry);
                s.set_dry(false);
                assert_eq!(build_channels(&s.shared, 4, false, true, &mut slot)[4], low);
                {
                    let mut p = pad.0.lock().unwrap();
                    let gas = if inverted { 1.0 } else { -1.0 };
                    if mode == 1 {
                        p.ry = gas;
                    } else {
                        p.ly = gas;
                    }
                }
                s.set_dry(false);
                assert_eq!(
                    build_channels(&s.shared, 4, false, false, &mut slot)[4],
                    low
                );
                assert_eq!(build_channels(&s.shared, 4, false, true, &mut slot)[4], low);
                s.set_dry(false);
                let channels = build_channels(&s.shared, 4, false, true, &mut slot);
                assert_eq!(channels[2], low);
                assert!(channels[4] > crsf::CH_CENTER);
                assert!(
                    channels[5..].iter().all(|&c| c == low),
                    "armado sigue en ANGLE"
                );
                {
                    let mut p = pad.0.lock().unwrap();
                    p.ly = 1.0;
                    p.ry = 1.0;
                }
                assert_eq!(build_channels(&s.shared, 4, true, true, &mut slot)[2], low);
                pad.0.lock().unwrap().slot = Some(1);
                assert_eq!(build_channels(&s.shared, 4, false, true, &mut slot)[4], low);
                assert!(s.shared.controls.lock().unwrap().dry);
            }
        }
    }

    #[test]
    fn timeout_does_not_infer_a_usb_disconnect() {
        assert_eq!(timeout_reason(0, false), NO_RESPONSE);
        assert_eq!(timeout_reason(12, false), INVALID_DATA);
        assert_eq!(timeout_reason(64, true), LINK_INTERRUPTED);
    }

    #[test]
    fn takeoff_refusal_is_explained_not_silent() {
        let s = session();
        assert!(!s.request_takeoff());
        assert!(s.snapshot().takeoff_refusal.contains("CRSF"));
    }

    #[test]
    fn exocytosis_is_monotonic_and_bounded() {
        for e in [0.0, 0.3, 1.0] {
            assert!((apply_expo(1.0, e) - 1.0).abs() < 1e-9);
            assert!((apply_expo(-1.0, e) + 1.0).abs() < 1e-9);
            let mid = apply_expo(0.5, e);
            assert!(mid > 0.0 && mid < 1.0, "expo {e} → {mid}");
        }
    }

    fn session_with_pad(pad: Arc<SimPad>) -> CrsfSession {
        let log = Arc::new(LogSink::new(&std::env::temp_dir()));
        let mut cfg = SessionConfig::new(log, pad);
        cfg.method = "crsf".into();
        CrsfSession::new("COM_TEST".into(), crsf::BAUD_DEFAULT, 4, cfg)
    }

    fn centered_pad() -> crate::sticks::GamepadReading {
        crate::sticks::GamepadReading {
            lx: 0.0,
            ly: -1.0,
            rx: 0.0,
            ry: 0.0,
            lt: 0.0,
            rt: 0.0,
            buttons: 0,
            packet: 1,
            slot: Some(0),
        }
    }

    #[test]
    fn crsf_landing_requires_armed_live_ready_pad_and_never_motors_running() {
        let pad = Arc::new(SimPad(std::sync::Mutex::new(centered_pad())));
        let s = session_with_pad(pad.clone());
        // Connecting with control armed: L/F must not queue or transmit.
        s.set_dry(false);
        s.request_land();
        s.request_force_land();
        assert!(s.shared.controls.lock().unwrap().pending.is_empty());

        // Live + armed + gas min + centered, without any OSD motor bit: allowed.
        s.shared.snapshot.lock().unwrap().stage = Stage::Live;
        assert!(s.shared.snapshot.lock().unwrap().osd.is_none());
        s.request_land();
        assert!(matches!(
            s.shared.controls.lock().unwrap().pending[..],
            [crate::drivers::neo::Action::Land]
        ));
        s.shared.controls.lock().unwrap().pending.clear();

        // Gas fuera de mínimo o ejes descentrados: blocked.
        pad.0.lock().unwrap().ly = 0.0;
        s.request_land();
        assert!(s.shared.controls.lock().unwrap().pending.is_empty());
        pad.0.lock().unwrap().ly = -1.0;
        pad.0.lock().unwrap().rx = 0.3;
        s.request_force_land();
        assert!(s.shared.controls.lock().unwrap().pending.is_empty());
        pad.0.lock().unwrap().rx = 0.0;

        // SEGURO (desarmado): blocked.
        s.set_dry(true);
        s.request_land();
        assert!(s.shared.controls.lock().unwrap().pending.is_empty());
    }

    #[test]
    fn crsf_gps_altitude_is_never_assumed_to_be_amsl_or_relative() {
        let s = session();
        assert!(ingest(
            &s.shared,
            &crsf::Packet {
                ftype: crsf::TYPE_GPS,
                payload: vec![2; 15],
            }
        ));
        let snap = s.shared.snapshot.lock().unwrap().clone();
        assert_eq!(
            snap.osd.unwrap().height_ref,
            crate::flight::AltitudeReference::Unknown
        );
    }

    #[test]
    fn fc_arm_feedback_rejects_replayed_stale_and_transient_disarm() {
        let start = Instant::now();
        let mut feedback = ArmFeedback {
            since: Some(start),
            ..Default::default()
        };
        let update = |feedback: &mut ArmFeedback, ms, seen, mode: &str| {
            let telemetry = TelemetryAge {
                flight_mode: Some((start + Duration::from_millis(seen), mode.to_owned())),
                ..Default::default()
            };
            feedback.observe(&telemetry, start + Duration::from_millis(ms))
        };
        assert_eq!(update(&mut feedback, 10, 10, "STAB"), None);
        assert!(feedback.armed);
        assert_eq!(update(&mut feedback, 40, 40, "STAB*"), None);
        assert_eq!(update(&mut feedback, 100, 40, "STAB*"), None);
        assert_eq!(update(&mut feedback, 200, 200, "STAB"), None);
        assert_eq!(update(&mut feedback, 300, 300, "STAB*"), None);
        assert_eq!(update(&mut feedback, 1920, 300, "STAB*"), None);
        assert_eq!(update(&mut feedback, 1930, 1930, "STAB*"), None);
        assert_eq!(
            update(&mut feedback, 2930, 2930, "STAB*"),
            Some(FC_DISARMED)
        );
    }

    #[test]
    fn transmitted_gas_is_locked_until_a_separate_input_and_resets_on_pad_loss() {
        let pad = Arc::new(SimPad(std::sync::Mutex::new(centered_pad())));
        let s = session_with_pad(pad.clone());
        let mut pilot = Pilot::default();
        let low = crsf::axis_to_channel(-1.);
        s.set_dry(false);
        let channels = |p: &mut Pilot| build_channels(&s.shared, 4, false, true, p);
        assert!(channels(&mut pilot)[4] > crsf::CH_CENTER);
        for stick in [0., 1., 0.] {
            pad.0.lock().unwrap().ly = stick;
            assert_eq!(channels(&mut pilot)[2], low);
        }
        pilot.fc_ready = true;
        pilot.enable_at = Some(Instant::now());
        assert_eq!(channels(&mut pilot)[2], low);
        assert!(pilot.enabled);
        pad.0.lock().unwrap().ly = 1.;
        for _ in 0..15 {
            pilot.last_tick = Some(Instant::now() - Duration::from_millis(10));
            channels(&mut pilot);
        }
        pad.0.lock().unwrap().ly = 0.;
        let held = channels(&mut pilot)[2];
        assert!(held > low && held < crsf::axis_to_channel(-0.9));
        assert_eq!(channels(&mut pilot)[2], held);
        pad.0.lock().unwrap().slot = Some(2);
        assert_eq!(channels(&mut pilot), safe_channels(4));
        assert_eq!(pilot.status(), GasStatus::default());
        assert!(s.shared.controls.lock().unwrap().dry);
    }

    #[test]
    fn gas_latch_requires_deliberate_recent_request_and_neutral() {
        let t = Instant::now();
        let mut p = Pilot::default();
        for (fresh, centred, ms) in [(false, true, 0), (true, false, 1), (true, true, 210)] {
            p.fc_ready = fresh;
            p.enable_at = Some(t);
            assert_eq!(
                p.tick(t + Duration::from_millis(ms), 0., 0.05, centred),
                -1.
            );
            assert!(!p.enabled);
        }
        assert_eq!(p.tick(t + Duration::from_millis(220), 0., 0.05, true), -1.);
        assert!(!p.enabled);
    }

    #[test]
    fn gas_stick_follows_stick_mode_and_inversion() {
        let p = crate::sticks::GamepadReading {
            ly: 0.6,
            ry: -0.6,
            ..centered_pad()
        };
        assert_eq!(gas_stick(&p, false, false), 0.6);
        assert_eq!(gas_stick(&p, true, false), -0.6);
        assert_eq!(gas_stick(&p, false, true), -0.6);
    }

    #[test]
    fn spring_return_is_zero_before_unlock_and_preserves_manual_throttle_afterwards() {
        let t = Instant::now();
        let mut p = Pilot {
            fc_ready: true,
            ..Default::default()
        };
        let step = |p: &mut Pilot, ms, stick: f64| {
            p.tick(
                t + Duration::from_millis(ms),
                stick,
                0.06,
                stick.abs() < 0.1,
            )
        };
        assert_eq!(step(&mut p, 0, -1.), -1.);
        assert_eq!(step(&mut p, 1, 0.), -1.);
        assert_eq!(step(&mut p, 2, 1.), -1.);
        p.enable_at = Some(t);
        assert_eq!(step(&mut p, 3, 0.), -1.);
        assert!(p.enabled);
        for i in 1..=100 {
            step(&mut p, 3 + i * 10, 1.);
        }
        assert_eq!(p.status().percent, 20);
        let held = p.level;
        step(&mut p, 2000, 0.08);
        assert_eq!(p.level, held);
        step(&mut p, 5000, 1.);
        assert!((p.level - held) < 0.00201);
        step(&mut p, 5010, -0.8);
        assert!(p.level < held);
        assert_eq!(step(&mut p, 5020, -1.), -1.);
        assert_eq!(step(&mut p, 5030, 1.), -1.);
        assert!(!p.enabled);
    }

    #[test]
    fn slow_aircraft_telemetry_points_at_the_telem_ratio() {
        let sess = session();
        let t = Instant::now();
        let count = AtomicU64::new(1);
        let status = |ages: &TelemetryAge, now: Instant| {
            let stats = crsf::LinkStats {
                uplink_lq: 100,
                ..Default::default()
            };
            publish_crsf(
                &sess.shared,
                &count,
                &count,
                now,
                t,
                Some(now),
                (Some(stats), ages),
            );
            sess.shared.snapshot.lock().unwrap().status_text.clone()
        };
        let mut ages = TelemetryAge::default();
        assert!(status(&ages, t).ends_with(TELEMETRY_NONE));
        ages.record(crsf::TYPE_BATTERY, t);
        assert!(status(&ages, t).starts_with("ELRS 100 % · "));
        // 1 s sin tramas del dron con el receptor enlazado: ratio demasiado bajo.
        let slow = status(&ages, t + Duration::from_secs(1));
        assert!(slow.ends_with(TELEMETRY_SLOW), "{slow}");
        let gone = status(&ages, t + Duration::from_secs(5));
        assert!(gone.ends_with(TELEMETRY_NONE), "{gone}");
    }

    #[test]
    fn betaflight_flight_mode_text_follows_its_disarmed_star() {
        for (mode, text) in [
            ("ACRO*", "Betaflight desarmado"),
            ("STAB*", "Betaflight desarmado"),
            ("WAIT*", "Betaflight desarmado · esperando GPS"),
            ("!FS!", "Betaflight en FAILSAFE"),
            ("!FS!*", "Betaflight en FAILSAFE"),
            ("STAB", "Betaflight ARMADO · Angle"),
            ("HOR", "Betaflight ARMADO · Horizon"),
            ("AIR", "Betaflight ARMADO · Acro"),
            ("RTH", "Betaflight ARMADO · GPS Rescue"),
            ("MANU", "Betaflight ARMADO"),
        ] {
            assert_eq!(fc_mode_text(mode), text, "{mode}");
        }
        // The mode expires with the rest of the aircraft telemetry.
        let sess = session();
        let t = Instant::now();
        let count = AtomicU64::new(1);
        let ages = TelemetryAge {
            flight_mode: Some((t, "STAB".into())),
            ..Default::default()
        };
        let stats = crsf::LinkStats {
            uplink_lq: 100,
            ..Default::default()
        };
        for (dt, armed) in [(0, Some(true)), (5, None)] {
            let now = t + Duration::from_secs(dt);
            publish_crsf(
                &sess.shared,
                &count,
                &count,
                now,
                t,
                Some(now),
                (Some(stats), &ages),
            );
            assert_eq!(
                sess.shared.snapshot.lock().unwrap().fc_armed(),
                armed,
                "{dt} s"
            );
        }
    }
}
