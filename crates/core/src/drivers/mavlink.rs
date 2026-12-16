//! Telemetría MAVLink 2 y transferencia de misiones en tierra por UDP.
//! La primera baliza de autopiloto fija dirección, sistema y componente hasta
//! desconectar. Este aislamiento no autentica el equipo. La aplicación mantiene
//! SEGURO activo. El camino de mando se comprueba solo con pares sintéticos.

use crate::driver::{Capabilities, DriverSession, DroneDriver};
use crate::drivers::betaflight;
use crate::flight::{Battery, HomePoint, LinkState, Osd};
use crate::link_health::{LinkHealth, LinkQuality};
use crate::session::{Controls, LogSink, SessionConfig, Shared, Snapshot, Stage};
use crate::settings::InputSource;
use mavlink::dialects::ardupilotmega as apm;
use mavlink::{MavlinkReader, MavlinkVersion, Message};
use std::collections::VecDeque;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Periodo del lazo del engine (20 Hz: sticks y refresco de snapshot).
const ENGINE_TICK_MS: u64 = 50;
/// Sin telemetría en este umbral → enlace perdido (mismo espíritu que el Neo).
const LINK_LOST_TIMEOUT_S: f64 = 4.0;
/// Timeout al esperar COMMAND_ACK.
const COMMAND_ACK_TIMEOUT: Duration = Duration::from_secs(3);
/// Timeout total de subida de misión (MISSION_COUNT → MISSION_ACK).
const MISSION_UPLOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// System id del cockpit (GCS convencional: 255).
const GCS_SYSID: u8 = 255;
const GCS_COMPONENT: u8 = 190; // MAV_COMP_ID_MISSIONPLANNER
/// Escala del protocolo MANUAL_CONTROL.
const MC_AXIS_MAX: f64 = 1000.0;

/// Modo de vuelo ArduPilot (custom_mode con flag CUSTOM_MODE_ENABLED).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApmMode(pub u32);

impl ApmMode {
    const STABILIZE: u32 = 0;
    const ALTHOLD: u32 = 2;
    const GUIDED: u32 = 4;
    const LOITER: u32 = 5;
    const RTL: u32 = 6;
    const LAND: u32 = 9;
    const POSHOLD: u32 = 16;
    const GUIDED_NOGPS: u32 = 20;
    const AUTO_RTL: u32 = 27;

    /// Nombre en español para el chip de la UI (mismo espíritu que `mode_es`).
    pub fn label(self) -> &'static str {
        match self.0 {
            Self::STABILIZE => "ESTABILIZADO",
            Self::ALTHOLD => "FIJO EN ALT",
            Self::GUIDED | Self::GUIDED_NOGPS => "GUIADO",
            Self::LOITER => "LOITER",
            Self::RTL | Self::AUTO_RTL => "VOLVIENDO",
            Self::LAND => "ATERRIZANDO",
            Self::POSHOLD => "POS FIJO",
            _ => "OTRO",
        }
    }
}

/// Un enlace UDP puede agrupar varios vehículos a través de un router.
/// Fijar también el origen UDP impide que un datagrama ajeno cambie el
/// destino de las respuestas aunque use los mismos identificadores.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Peer {
    addr: SocketAddr,
    system: u8,
    component: u8,
}

impl Peer {
    fn from_frame(addr: SocketAddr, frame: &mavlink::MAVLinkMessageRaw) -> Option<Self> {
        let system = u8::try_from(frame.system_id()).ok()?;
        let component = frame.component_id();
        (system != 0 && system != GCS_SYSID && component != 0).then_some(Self {
            addr,
            system,
            component,
        })
    }
}

fn vehicle_heartbeat(hb: &apm::HEARTBEAT_DATA) -> bool {
    hb.mavtype != apm::MavType::MAV_TYPE_GCS
        && matches!(
            hb.autopilot,
            apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA
                | apm::MavAutopilot::MAV_AUTOPILOT_PX4
                | apm::MavAutopilot::MAV_AUTOPILOT_GENERIC
        )
}

/// Telemetría MAVLink acumulada, mapeada al Snapshot.
#[derive(Debug, Clone, Default)]
struct TeleState {
    peer: Option<Peer>,
    heartbeat: Option<Instant>,
    armed: bool,
    custom_mode: u32,
    system_status: u8,
    att: Option<(apm::ATTITUDE_DATA, Instant)>,
    pos: Option<(apm::GLOBAL_POSITION_INT_DATA, Instant)>,
    sys: Option<(apm::SYS_STATUS_DATA, Instant)>,
    gps: Option<(apm::GPS_RAW_INT_DATA, Instant)>,
    home: Option<(HomePoint, Instant)>,
    ack: Option<(apm::MavCmd, apm::MavResult, Instant)>,
    statustext: Option<(String, Instant)>,
}

impl TeleState {
    fn live(&self, now: Instant) -> bool {
        self.peer.is_some() && self.heartbeat.is_some_and(|at| Self::fresh(&at, now))
    }

    fn can_upload(&self, now: Instant) -> bool {
        self.live(now)
            && !self.armed
            && self.system_status == apm::MavState::MAV_STATE_STANDBY as u8
            && self.to_osd(now).is_some_and(|o| o.on_ground && !o.in_air)
    }

    fn fresh(at: &Instant, now: Instant) -> bool {
        now.duration_since(*at).as_secs_f64() <= LINK_LOST_TIMEOUT_S
    }

    /// `Osd` cometa-equivalente con lo fresco; None sin GLOBAL_POSITION_INT.
    fn to_osd(&self, now: Instant) -> Option<Osd> {
        let (pos, pos_at) = self.pos.as_ref()?;
        if !self.live(now) || !Self::fresh(pos_at, now) {
            return None;
        }
        let att = self
            .att
            .as_ref()
            .filter(|(_, a)| Self::fresh(a, now))
            .map(|(a, _)| a.clone())
            .unwrap_or(apm::ATTITUDE_DATA {
                time_boot_ms: 0,
                roll: 0.0,
                pitch: 0.0,
                yaw: 0.0,
                rollspeed: 0.0,
                pitchspeed: 0.0,
                yawspeed: 0.0,
            });
        let gps = self
            .gps
            .as_ref()
            .filter(|(_, a)| Self::fresh(a, now))
            .map(|(g, _)| g.clone());
        let height_rel_mm = pos.relative_alt; // mm sobre el home
        let airborne =
            self.system_status == apm::MavState::MAV_STATE_ACTIVE as u8 || height_rel_mm > 100;
        let sats = gps
            .as_ref()
            .map(|g| g.satellites_visible)
            .filter(|&n| n != u8::MAX)
            .unwrap_or(0);
        let rad2deg = 57.295_779_513_082_32_f64;
        Some(Osd {
            lat: pos.lat as f64 / 1e7,
            lon: pos.lon as f64 / 1e7,
            flyc_state: self.custom_mode.min(u8::MAX as u32) as u8,
            latest_cmd: 0,
            on_ground: !airborne && height_rel_mm.unsigned_abs() < 100,
            in_air: airborne,
            motor_on: self.armed,
            usonic_on: false,
            gohome_state: u8::from(matches!(ApmMode(self.custom_mode).label(), "VOLVIENDO")),
            mvo_used: false,
            batt_req_land: self
                .sys
                .as_ref()
                .filter(|(_, at)| Self::fresh(at, now))
                .map(|(s, _)| s.battery_remaining >= 0 && (s.battery_remaining as u8) < 15)
                .unwrap_or(false),
            gps_used: matches!(
                gps.as_ref().map(|g| g.fix_type),
                Some(apm::GpsFixType::GPS_FIX_TYPE_3D_FIX)
                    | Some(apm::GpsFixType::GPS_FIX_TYPE_DGPS)
                    | Some(apm::GpsFixType::GPS_FIX_TYPE_RTK_FLOAT)
                    | Some(apm::GpsFixType::GPS_FIX_TYPE_RTK_FIXED)
            ),
            gps_level: sats.min(15),
            start_fail_reason: 0,
            start_fail_happened: false,
            height_m: height_rel_mm as f64 / 1000.0,
            height_ref: crate::flight::AltitudeReference::RelativeHome,
            amsl_m: Some(pos.alt as f64 / 1000.0),
            vgx: pos.vx as f64 / 100.0,
            vgy: pos.vy as f64 / 100.0,
            // vgz NED (abajo positivo) igual que el Neo → vertical_speed_ms lo niega.
            vgz: pos.vz as f64 / 100.0,
            pitch: att.pitch as f64 * rad2deg,
            roll: att.roll as f64 * rad2deg,
            yaw: (att.yaw.rem_euclid(std::f32::consts::TAU)) as f64 * rad2deg,
            sats,
            ultrasonic_m: None,
            gohome_landing_reason: None,
            bat_alarm1_pct: None,
            bat_alarm2_pct: None,
        })
    }

    fn batt(&self, now: Instant) -> Option<Battery> {
        let (s, at) = self.sys.as_ref()?;
        if !self.live(now) || !Self::fresh(at, now) || !(0..=100).contains(&s.battery_remaining) {
            return None;
        }
        Some(Battery {
            voltage_mv: s.voltage_battery as u32,
            // MavLink: centi-amperios; Battery del Neo: miliamperios.
            current_ma: s.current_battery as i32 * 10,
            full_mah: 0,
            remain_mah: 0,
            temp_raw: 0,
            // SYS_STATUS no da celdas; celda a celda vendría de BATTERY_STATUS (v0.4).
            cells: 0,
            soc: s.battery_remaining.clamp(0, 100) as u8,
        })
    }

    fn link_age_s(&self, now: Instant) -> Option<f64> {
        self.heartbeat.map(|t| now.duration_since(t).as_secs_f64())
    }
}

/// Fábrica MAVLink UDP para `udpin:0.0.0.0:14550` o `udpout:127.0.0.1:14550`.
pub struct MavlinkDriver {
    endpoint: String,
}

impl MavlinkDriver {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }
}

impl Default for MavlinkDriver {
    fn default() -> Self {
        Self::new("udpin:127.0.0.1:14550")
    }
}

impl DroneDriver for MavlinkDriver {
    fn model(&self) -> &str {
        "mavlink-ardupilot"
    }

    fn display_name(&self) -> &str {
        "MAVLink (ArduPilot / PX4)"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            telemetry: true,
            sticks: true,
            commands: true,
            mission_upload: true,
            ..Capabilities::default()
        }
    }

    /// Handshake rápido a HEARTBEAT (≤2 s, sondeo no bloqueante): hay que ver un
    /// HEARTBEAT de autopiloto (ArduPilot/PX4/generic) que no sea un GCS hermano.
    /// Sin SITL/hardware → false: el driver se lista pero la UI bloquea el vuelo.
    fn fly(&self) -> bool {
        let Ok(mut wire) = Wire::open(&self.endpoint) else {
            return false;
        };
        let t0 = Instant::now();
        let mut tele = TeleState::default();
        while t0.elapsed() < Duration::from_secs(2) {
            if wire.receive(&mut tele, |_, _, _| {}).is_err() {
                return false;
            }
            if tele.live(Instant::now()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn session(&self, cfg: SessionConfig) -> Box<dyn DriverSession> {
        Box::new(MavlinkSession::new(self.endpoint.clone(), cfg))
    }
}

/// Cola de comandos compartida engine ↔ UI.
type PendingQueue = Arc<Mutex<VecDeque<(Instant, Command)>>>;

/// Acciones de vuelo que la MAVLink UI puede encolar en caliente.
#[derive(Debug)]
pub enum Command {
    Arm,
    Disarm,
    Land,
    UploadMission(Vec<crate::mission_plan::Waypoint>, Reply),
}

/// Sesión MAVLink: hilo propio con `Shared` (contrato idéntico al driver Neo).
pub struct MavlinkSession {
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    endpoint: String,
    pending: PendingQueue,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MavlinkSession {
    pub fn new(endpoint: String, cfg: SessionConfig) -> Self {
        let s = &cfg.settings;
        let controls = Controls {
            dry: cfg.dry,
            base_gain: cfg.gain.clamp(0.1, 1.0),
            sport_mode: false,
            expo: s.expo,
            deadzone: s.deadzone,
            invert: [
                s.invert_throttle,
                s.invert_yaw,
                s.invert_pitch,
                s.invert_roll,
            ],
            control_mode: if s.mode == 1 { 1 } else { 2 },
            batt_land_soc: s.batt_land_soc,
            geofence_alt_m: s.geofence_alt_m,
            geofence_dist_m: s.geofence_dist_m,
            geofence_land: s.geofence_land,
            gps_takeoff_min: s.gps_takeoff_min,
            gps_stable_s: s.gps_stable_s,
            allow_no_gps_flight: s.allow_no_gps_flight,
            input_source: s.input_source,
            ui_modal: false,
            pending: Vec::new(),
            csv_request: None,
            capture_request: None,
        };
        let mut snap = Snapshot {
            dry: cfg.dry,
            gain: cfg.gain.clamp(0.1, 1.0),
            method: "mavlink".into(),
            ..Default::default()
        };
        snap.status_text = "Desconectado".into();
        let shared = Arc::new(Shared {
            controls: Mutex::new(controls),
            snapshot: Mutex::new(snap),
            log: cfg.log.clone(),
            gamepad: cfg.gamepad.clone(),
            keyboard: Default::default(),
            // Sin vídeo MAVLink en v0.3 (SITL conmute RTSP aparte, v0.4):
            // worker nulo para conservar la forma de `Shared`.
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
            endpoint,
            pending: Arc::new(Mutex::new(VecDeque::new())),
            handle: None,
        }
    }

    /// Encola un comando para el engine (thread-safe, callable desde la UI).
    pub fn push(&self, cmd: Command) {
        if crate::sync::lock(&self.shared.snapshot).stage != Stage::Live {
            if let Command::UploadMission(_, reply) = cmd {
                let _ = reply.try_send(Err("Sin enlace MAVLink activo".into()));
            }
            return;
        }
        // Evitar que los waypoints terminen en el registro de diagnóstico.
        crate::sync::lock(&self.pending).push_back((Instant::now(), cmd));
    }

    /// Solicita armado normal, sujeto a las comprobaciones del autopiloto.
    fn arm_then(&self) -> bool {
        self.push(Command::Arm);
        true
    }
}

impl Drop for MavlinkSession {
    fn drop(&mut self) {
        if self.handle.is_some() {
            self.stop();
        }
    }
}

impl DriverSession for MavlinkSession {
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
        crate::sync::lock(&self.pending).clear();
        self.stop.store(false, Ordering::SeqCst);
        let dry = crate::sync::lock(&self.shared.controls).dry;
        {
            let mut snap = crate::sync::lock(&self.shared.snapshot);
            snap.dry = dry;
            snap.stage = Stage::Connecting;
            snap.status_text = "Esperando HEARTBEAT del vehículo…".into();
            snap.error.clear();
        }
        self.shared.log.info(&format!(
            "[mavlink] session_opened endpoint=\"{}\" dry={dry}",
            self.endpoint
        ));
        let shared = self.shared.clone();
        let stop = self.stop.clone();
        let endpoint = self.endpoint.clone();
        let pending = self.pending.clone();

        match std::thread::Builder::new()
            .name("cometa-mavlink".into())
            .spawn(move || run_engine(shared, stop, endpoint, pending))
        {
            Ok(handle) => self.handle = Some(handle),
            Err(e) => {
                eprintln!("[mavlink] no se pudo arrancar el hilo de MAVLink: {e}");
                let mut snap = crate::sync::lock(&self.shared.snapshot);
                snap.stage = Stage::Error;
                snap.status_text = format!("no se pudo arrancar el enlace MAVLink: {e}");
            }
        }
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        crate::sync::lock(&self.pending).clear();
        crate::sync::lock(&self.shared.controls).dry = true;
        let mut snap = crate::sync::lock(&self.shared.snapshot);
        snap.dry = true;
        snap.fc_ack = None;
        snap.osd_age_s = None;
        snap.link_age_s = None;
        snap.session_age_s = None;
        snap.link_health = None;
        snap.authority = None;
        snap.osd = None;
        snap.batt = None;
        snap.home = None;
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

    /// Despegue: encola ARM (el engine espera COMMAND_ACK y arma los sticks).
    /// Valida con los mismos gates de la UI del Neo (dry, telemetría, batería, GPS).
    fn request_takeoff(&self) -> bool {
        let snap = self.snapshot();
        let mut refusal = if snap.dry {
            Some("SEGURO activo: quítalo para despegar".to_string())
        } else if !snap.control_ready() {
            Some("Despegue bloqueado: sin telemetría MAVLink fresca".to_string())
        } else if let Some(b) = &snap.batt {
            let soc_limit = crate::sync::lock(&self.shared.controls).batt_land_soc;
            if b.soc <= soc_limit {
                Some(format!(
                    "Despegue bloqueado: batería insuficiente ({}% ≤ {}%)",
                    b.soc, soc_limit
                ))
            } else {
                None
            }
        } else {
            Some("Despegue bloqueado: batería desconocida".into())
        };
        if refusal.is_none() {
            let sats = snap.osd.as_ref().map(|osd| osd.sats);
            let min_sats = crate::sync::lock(&self.shared.controls).gps_takeoff_min;
            refusal = betaflight::gps_refusal(sats, min_sats);
        }
        if let Some(why) = refusal {
            let mut s = crate::sync::lock(&self.shared.snapshot);
            s.status_text = why.clone();
            s.takeoff_refusal = why;
            self.shared.log.warn("[flight] takeoff_blocked");
            return false;
        }
        crate::sync::lock(&self.shared.snapshot)
            .takeoff_refusal
            .clear();
        self.arm_then()
    }

    /// Aterrizaje: MAV_CMD_NAV_LAND (braza del modo actual al LAND de ArduPilot).
    /// Exige OSD positivo de motores o en aire; SEGURO no es un interruptor de
    /// descensos. En tierra no se encola nada.
    fn request_land(&self) {
        let snap = self.snapshot();
        let air = snap.osd.as_ref().is_some_and(|o| o.motors_running());
        if snap.stage != Stage::Live || !air {
            let why = "Aterrizaje bloqueado: el OSD no dice motores en marcha";
            let mut s = crate::sync::lock(&self.shared.snapshot);
            s.status_text = why.into();
            s.takeoff_refusal = why.into();
            self.shared
                .log
                .warn("[mavlink] land_blocked reason=no_motors_on_osd");
            return;
        }
        self.push(Command::Land);
    }

    /// Sube una misión de waypoints por protocolo MAVLink (`MISSION_COUNT` →
    /// `MISSION_REQUEST_INT` → `MISSION_ITEM_INT` → `MISSION_ACK`).
    /// Bloqueado si el vehículo está armado o en vuelo.
    fn upload_mission(
        &self,
        waypoints: &[crate::mission_plan::Waypoint],
    ) -> Result<std::sync::mpsc::Receiver<Result<usize, String>>, String> {
        validate_upload(waypoints)?;
        let snap = self.snapshot();
        if snap.stage != Stage::Live {
            return Err("Sin enlace MAVLink activo".into());
        }
        if !snap
            .osd
            .as_ref()
            .is_some_and(|o| o.on_ground && !o.motor_on && !o.in_air)
        {
            return Err(
                "Subida bloqueada en vuelo: aterriza y desarma el dron antes de subir la misión"
                    .into(),
            );
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.push(Command::UploadMission(waypoints.to_vec(), tx));
        Ok(rx)
    }
}

fn gcs_heartbeat() -> apm::MavMessage {
    apm::MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: apm::MavType::MAV_TYPE_GCS,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_INVALID,
        base_mode: apm::MavModeFlag::empty(),
        system_status: apm::MavState::MAV_STATE_ACTIVE,
        mavlink_version: 3,
    })
}

/// El conector udpin genérico responde al último datagrama recibido. Aquí se
/// delimita cada datagrama y send_to siempre utiliza el interlocutor fijado.
struct Wire {
    socket: UdpSocket,
    udpout: Option<SocketAddr>,
    last_probe: Option<Instant>,
    seq: u8,
    tx: u64,
    rx: u64,
}

impl Wire {
    fn open(endpoint: &str) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Se requiere udpin o udpout unicast",
            )
        };
        let (socket, udpout) = if let Some(addr) = endpoint.strip_prefix("udpin:") {
            (UdpSocket::bind(addr)?, None)
        } else if let Some(addr) = endpoint.strip_prefix("udpout:") {
            let addr = addr.to_socket_addrs()?.next().ok_or_else(invalid)?;
            let ip = addr.ip().to_canonical();
            if addr.port() == 0
                || ip.is_multicast()
                || ip.is_unspecified()
                || matches!(ip,std::net::IpAddr::V4(v4) if v4.is_broadcast())
            {
                return Err(invalid());
            }
            let socket = UdpSocket::bind(if addr.is_ipv4() {
                "0.0.0.0:0"
            } else {
                "[::]:0"
            })?;
            socket.connect(addr)?;
            (socket, Some(addr))
        } else {
            return Err(invalid());
        };
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            udpout,
            last_probe: None,
            seq: 0,
            tx: 0,
            rx: 0,
        })
    }

    fn send(&mut self, peer: Peer, msg: &apm::MavMessage) -> Result<(), String> {
        self.send_to(peer.addr, msg)
    }

    fn send_to(&mut self, addr: SocketAddr, msg: &apm::MavMessage) -> Result<(), String> {
        let header = mavlink::MavHeader {
            system_id: GCS_SYSID.into(),
            component_id: GCS_COMPONENT,
            sequence: self.seq,
        };
        let mut frame = Vec::with_capacity(280);
        mavlink::write_v2_msg(&mut frame, header, msg).map_err(|e| e.to_string())?;
        if self.udpout.is_some() {
            self.socket.send(&frame)
        } else {
            self.socket.send_to(&frame, addr)
        }
        .map_err(|e| e.to_string())?;
        self.seq = self.seq.wrapping_add(1);
        self.tx += 1;
        Ok(())
    }

    fn receive(
        &mut self,
        tele: &mut TeleState,
        mut on_message: impl FnMut(&mut Self, &mut TeleState, &apm::MavMessage),
    ) -> io::Result<()> {
        // El receptor udpout desconoce nuestro puerto efímero. Emitir solo
        // presencia GCS a 1 Hz hasta la primera baliza válida. La pérdida de
        // enlace conserva tele.peer y nunca vuelve a iniciar esta negociación.
        if let Some(addr) = self.udpout {
            if tele.peer.is_none()
                && self
                    .last_probe
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            {
                self.last_probe = Some(Instant::now());
                let _ = self.send_to(addr, &gcs_heartbeat());
            }
        }
        // Límite por ciclo para que una ráfaga no impida apagar el motor.
        let mut buf = [0u8; 65535];
        for _ in 0..128 {
            let (n, addr) = match self.socket.recv_from(&mut buf) {
                Ok(pair) => pair,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            };
            self.datagram(tele, addr, &buf[..n], Instant::now(), &mut on_message);
        }
        Ok(())
    }

    fn datagram(
        &mut self,
        tele: &mut TeleState,
        addr: SocketAddr,
        bytes: &[u8],
        now: Instant,
        mut on_message: impl FnMut(&mut Self, &mut TeleState, &apm::MavMessage),
    ) {
        if tele.peer.is_some_and(|p| p.addr != addr) {
            return;
        }
        let mut reader = MavlinkReader::new(bytes);
        while let Ok(raw) = reader.read_raw_message::<apm::MavMessage>(MavlinkVersion::V2) {
            let Some(peer) = Peer::from_frame(addr, &raw) else {
                continue;
            };
            if tele.peer.is_some_and(|p| p != peer) {
                continue;
            }
            let Ok(msg) =
                apm::MavMessage::parse(MavlinkVersion::V2, raw.message_id(), raw.payload())
            else {
                continue;
            };
            if !addressed_to_us(&msg, raw.payload()) {
                continue;
            }
            if let apm::MavMessage::HEARTBEAT(hb) = &msg {
                if !vehicle_heartbeat(hb) {
                    continue;
                }
                tele.peer = Some(peer);
            } else if !tele.live(now) {
                continue;
            }
            self.rx += 1;
            ingest(tele, &msg, now);
            on_message(self, tele, &msg);
        }
    }
}

/// Las extensiones v2 no se generan en este dialecto. Leerlas solo sobre la
/// carga ya validada por CRC. Los ceros finales pueden omitirse en MAVLink 2.
fn addressed_to_us(msg: &apm::MavMessage, payload: &[u8]) -> bool {
    let extra = |i| payload.get(i).copied().unwrap_or(0);
    let gcs = |system, component| system == GCS_SYSID && matches!(component, 0 | GCS_COMPONENT);
    #[allow(deprecated)]
    match msg {
        // COMMAND_ACK clásico (3 bytes) no declara destinatario.
        apm::MavMessage::COMMAND_ACK(_) => {
            matches!(extra(8), 0 | GCS_SYSID) && matches!(extra(9), 0 | GCS_COMPONENT)
        }
        // Aceptar únicamente MAV_MISSION_TYPE_MISSION (0).
        apm::MavMessage::MISSION_REQUEST_INT(r) => {
            gcs(r.target_system, r.target_component) && extra(4) == 0
        }
        apm::MavMessage::MISSION_REQUEST(r) => {
            gcs(r.target_system, r.target_component) && extra(4) == 0
        }
        apm::MavMessage::MISSION_ACK(a) => {
            gcs(a.target_system, a.target_component) && extra(3) == 0
        }
        _ => true,
    }
}

/// MANUAL_CONTROL usa avance, derecha, empuje no reversible y giro horario.
/// https://mavlink.io/en/services/manual_control.html
fn manual_control(
    peer: Peer,
    raw: [f64; 4],
    controls: &Controls,
) -> Option<apm::MANUAL_CONTROL_DATA> {
    if controls.dry
        || controls.ui_modal
        || !(0.0..1.0).contains(&controls.deadzone)
        || !raw.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let [roll, pitch, throttle, yaw] = crate::flight::pilot_axes(
        raw,
        controls.deadzone,
        controls.control_mode,
        controls.invert,
    );
    let axis = |v: f64| (v.clamp(-1.0, 1.0) * MC_AXIS_MAX).round() as i16;
    Some(apm::MANUAL_CONTROL_DATA {
        x: axis(pitch),
        y: axis(roll),
        z: axis((throttle + 1.0) * 0.5),
        r: axis(yaw),
        buttons: 0,
        target: peer.system,
    })
}

fn validate_upload(waypoints: &[crate::mission_plan::Waypoint]) -> Result<u16, String> {
    if waypoints.is_empty() {
        return Err("La misión no tiene waypoints".into());
    }
    if waypoints.len() > crate::mission_plan::MAX_WAYPOINTS {
        return Err("Demasiados waypoints para MAVLink".into());
    }
    if waypoints.iter().any(|wp| {
        !(-90.0..=90.0).contains(&wp.lat)
            || !(-180.0..=180.0).contains(&wp.lon)
            || !(wp.alt_m as f32).is_finite()
            || !(0.0..=f32::MAX as f64).contains(&wp.hold_s)
    }) {
        return Err("La misión contiene un waypoint no válido".into());
    }
    u16::try_from(waypoints.len()).map_err(|_| "Demasiados waypoints para MAVLink".into())
}

type Reply = std::sync::mpsc::SyncSender<Result<usize, String>>;

/// Solo una operación a la vez. Ni la espera de ACK ni la transferencia de
/// waypoints pueden retener el candado de la cola ni bloquear la telemetría.
enum Transaction {
    Command {
        peer: Peer,
        cmd: apm::MavCmd,
        deadline: Instant,
    },
    Upload {
        peer: Peer,
        waypoints: Vec<crate::mission_plan::Waypoint>,
        next: u16,
        reply: Reply,
        deadline: Instant,
    },
}

impl Transaction {
    fn begin(
        cmd: Command,
        wire: &mut Wire,
        tele: &mut TeleState,
        dry: bool,
        log: &LogSink,
    ) -> Option<Self> {
        let now = Instant::now();
        let peer = tele.peer.filter(|_| tele.live(now))?;
        let (command, param1, param4) = match cmd {
            Command::UploadMission(waypoints, reply) => {
                let count = match validate_upload(&waypoints) {
                    Ok(n) => n,
                    Err(error) => {
                        let _ = reply.try_send(Err(error));
                        return None;
                    }
                };
                if !tele.can_upload(now) {
                    let _ = reply.try_send(Err("Subida bloqueada. Revisa la misión y confirma el vehículo desarmado en tierra.".into()));
                    return None;
                }
                let msg = apm::MavMessage::MISSION_COUNT(apm::MISSION_COUNT_DATA {
                    count,
                    target_system: peer.system,
                    target_component: peer.component,
                });
                if let Err(e) = wire.send(peer, &msg) {
                    let _ = reply.try_send(Err(format!("Error enviando MISSION_COUNT: {e}")));
                    return None;
                }
                return Some(Self::Upload {
                    peer,
                    waypoints,
                    next: 0,
                    reply,
                    deadline: now + MISSION_UPLOAD_TIMEOUT,
                });
            }
            Command::Land if tele.to_osd(now).is_some_and(|o| o.motors_running()) => {
                (apm::MavCmd::MAV_CMD_NAV_LAND, 0.0, f32::NAN)
            }
            Command::Land => return None,
            _ if dry => return None,
            Command::Arm => (apm::MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, 1.0, 0.0),
            Command::Disarm => (apm::MavCmd::MAV_CMD_COMPONENT_ARM_DISARM, 0.0, 0.0),
        };
        tele.ack = None;
        let msg = apm::MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
            param1,
            param2: 0.0,
            param3: 0.0,
            param4,
            param5: 0.0,
            param6: 0.0,
            param7: 0.0,
            command,
            target_system: peer.system,
            target_component: peer.component,
            confirmation: 0,
        });
        if let Err(e) = wire.send(peer, &msg) {
            log.error(&format!(
                "[mavlink] send_failed cmd={command:?} err=\"{e}\""
            ));
            return None;
        }
        Some(Self::Command {
            peer,
            cmd: command,
            deadline: now + COMMAND_ACK_TIMEOUT,
        })
    }

    /// Retorna true al consumir, agotar o cancelar la transacción.
    fn poll(
        &mut self,
        wire: &mut Wire,
        tele: &mut TeleState,
        msg: Option<&apm::MavMessage>,
        log: &LogSink,
    ) -> bool {
        let now = Instant::now();
        match self {
            Self::Command {
                peer,
                cmd,
                deadline,
            } => {
                if now >= *deadline || tele.peer != Some(*peer) || !tele.live(now) {
                    log.warn(&format!("[mavlink] ack_timeout cmd={cmd:?}"));
                    return true;
                }
                if let Some(apm::MavMessage::COMMAND_ACK(ack)) = msg {
                    if ack.command == *cmd && ack.result != apm::MavResult::MAV_RESULT_IN_PROGRESS {
                        tele.ack = Some((*cmd, ack.result, now));
                        return true;
                    }
                }
                false
            }
            Self::Upload {
                peer,
                waypoints,
                next,
                reply,
                deadline,
            } => {
                let result = if now >= *deadline {
                    Err("Tiempo agotado subiendo la misión (10 s)".into())
                } else if tele.peer != Some(*peer) || !tele.can_upload(now) {
                    Err("Subida interrumpida. Comprueba el enlace y el estado en tierra.".into())
                } else if let Some(apm::MavMessage::MISSION_ACK(ack)) = msg {
                    if ack.mavtype != apm::MavMissionResult::MAV_MISSION_ACCEPTED {
                        Err(format!(
                            "Misión rechazada por el autopiloto: {:?}",
                            ack.mavtype
                        ))
                    } else if usize::from(*next) != waypoints.len() {
                        // Un ACK de una operación anterior no completa la actual.
                        return false;
                    } else {
                        Ok(waypoints.len())
                    }
                } else {
                    #[allow(deprecated)]
                    let seq = match msg {
                        Some(apm::MavMessage::MISSION_REQUEST_INT(req)) => req.seq,
                        Some(apm::MavMessage::MISSION_REQUEST(req)) => req.seq,
                        _ => return false,
                    };
                    // Permitir la retransmisión del último elemento, sin saltos.
                    if seq > *next || next.saturating_sub(seq) > 1 {
                        return false;
                    }
                    match send_mission_item(wire, *peer, seq, waypoints) {
                        Ok(()) => {
                            if seq == *next {
                                *next += 1;
                            }
                            return false;
                        }
                        Err(e) => Err(e),
                    }
                };
                let _ = reply.try_send(result);
                true
            }
        }
    }
}

fn run_engine(shared: Arc<Shared>, stop: Arc<AtomicBool>, endpoint: String, pending: PendingQueue) {
    let log: &LogSink = &shared.log;
    let mut wire = match Wire::open(&endpoint) {
        Ok(c) => c,
        Err(e) => {
            let mut s = crate::sync::lock(&shared.snapshot);
            s.stage = Stage::Error;
            s.error = format!("mavlink connect: {e}");
            s.status_text = format!("Error MAVLink: {e}");
            log.error(&format!(
                "[mavlink] connect_failed endpoint=\"{endpoint}\" err=\"{e}\""
            ));
            return;
        }
    };
    let mut tele = TeleState::default();
    let session_t0 = Instant::now();
    let mut last_gcs_hb = session_t0;
    let mut last_mc = session_t0;
    let mut active: Option<Transaction> = None;
    while !stop.load(Ordering::SeqCst) {
        let now = Instant::now();
        if tele.heartbeat.is_some() && !tele.live(now) {
            // Al perder la baliza se conserva la identidad, pero se revoca el
            // control y se eliminan muestras y solicitudes de la sesión anterior.
            crate::sync::lock(&shared.controls).dry = true;
            crate::sync::lock(&pending).clear();
            tele = TeleState {
                peer: tele.peer,
                ..Default::default()
            };
        }
        if active
            .as_mut()
            .is_some_and(|op| op.poll(&mut wire, &mut tele, None, log))
        {
            active = None;
        }
        let rx = wire.receive(&mut tele, |wire, tele, msg| {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            if active
                .as_mut()
                .is_some_and(|op| op.poll(wire, tele, Some(msg), log))
            {
                active = None;
            }
        });
        if let Err(e) = rx {
            log.warn(&format!("[mavlink] rx_error err=\"{e}\""));
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let now = Instant::now();
        if let Some(peer) = tele.peer.filter(|_| tele.live(now)) {
            // Continuar la cadencia del sondeo sin duplicar la primera baliza.
            if let Some(probe) = wire.last_probe.take() {
                last_gcs_hb = probe;
            }
            if now.duration_since(last_gcs_hb) >= Duration::from_secs(1) {
                last_gcs_hb = now;
                let _ = wire.send(peer, &gcs_heartbeat());
            }
            if now.duration_since(last_mc) >= Duration::from_millis(ENGINE_TICK_MS)
                && tele.to_osd(now).is_some()
            {
                last_mc = now;
                let controls = crate::sync::lock(&shared.controls);
                if !controls.dry {
                    let raw = match controls.input_source {
                        InputSource::Gamepad => shared
                            .gamepad
                            .read_full()
                            .map(|p| [p.lx, p.ly, p.rx, p.ry])
                            .unwrap_or([0.0; 4]),
                        InputSource::Keyboard => {
                            let [lx, ly, rx, ry, _] = shared.keyboard.read();
                            [lx, ly, rx, ry]
                        }
                    };
                    if let Some(mc) = manual_control(peer, raw, &controls) {
                        let _ = wire.send(peer, &apm::MavMessage::MANUAL_CONTROL(mc));
                    }
                }
            }
        }

        let requests = std::mem::take(&mut *crate::sync::lock(&pending));
        for (enqueued, cmd) in requests {
            if active.is_some() || !tele.live(now) || enqueued.elapsed() >= COMMAND_ACK_TIMEOUT {
                if let Command::UploadMission(_, reply) = cmd {
                    let _ = reply.try_send(Err(
                        "Subida cancelada. Revisa la conexión y las operaciones pendientes.".into(),
                    ));
                }
                continue;
            }
            let dry = crate::sync::lock(&shared.controls).dry;
            active = Transaction::begin(cmd, &mut wire, &mut tele, dry, log);
        }
        publish(&shared, &tele, &wire, now, session_t0);
        std::thread::sleep(Duration::from_millis(ENGINE_TICK_MS));
    }
    shared.log.info("[mavlink] engine_stopped");
}

/// Solo mensajes de la dirección, sistema y componente de la baliza inicial.
fn ingest(tele: &mut TeleState, msg: &apm::MavMessage, now: Instant) {
    match msg {
        apm::MavMessage::HEARTBEAT(hb) => {
            tele.heartbeat = Some(now);
            tele.custom_mode = hb.custom_mode;
            tele.system_status = hb.system_status as u8;
            tele.armed = hb
                .base_mode
                .contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED);
        }
        apm::MavMessage::ATTITUDE(a) => tele.att = Some((a.clone(), now)),
        apm::MavMessage::GLOBAL_POSITION_INT(p) => tele.pos = Some((p.clone(), now)),
        apm::MavMessage::SYS_STATUS(s) => tele.sys = Some((s.clone(), now)),
        apm::MavMessage::GPS_RAW_INT(g) => tele.gps = Some((g.clone(), now)),
        apm::MavMessage::HOME_POSITION(h) => {
            tele.home = Some((
                HomePoint {
                    lat: h.latitude as f64 / 1e7,
                    lon: h.longitude as f64 / 1e7,
                    alt: h.altitude as f32 / 1000.0,
                    homepoint_set: true,
                    has_go_home: true,
                    go_home_height: 0,
                },
                now,
            ));
        }
        apm::MavMessage::STATUSTEXT(st) => {
            if let Ok(text) = st.text.to_str() {
                tele.statustext = Some((text.to_string(), now));
            }
        }
        _ => {}
    }
}

fn send_mission_item(
    wire: &mut Wire,
    peer: Peer,
    seq: u16,
    waypoints: &[crate::mission_plan::Waypoint],
) -> Result<(), String> {
    let wp = waypoints
        .get(seq as usize)
        .ok_or_else(|| format!("El autopiloto pidió el waypoint fuera de rango #{seq}"))?;
    let item = apm::MavMessage::MISSION_ITEM_INT(apm::MISSION_ITEM_INT_DATA {
        param1: wp.hold_s.max(0.0) as f32,
        param2: 0.0,
        param3: 0.0,
        param4: f32::NAN,
        x: (wp.lat * 1e7).round() as i32,
        y: (wp.lon * 1e7).round() as i32,
        z: wp.alt_m as f32,
        seq,
        command: apm::MavCmd::MAV_CMD_NAV_WAYPOINT,
        target_system: peer.system,
        target_component: peer.component,
        frame: apm::MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
        current: u8::from(seq == 0),
        autocontinue: 1,
    });
    wire.send(peer, &item)
        .map_err(|e| format!("Error enviando MISSION_ITEM_INT #{seq}: {e}"))?;
    Ok(())
}

/// Construye el Snapshot desde TeleState (publicación en el Shared, sin locks vivos).
fn publish(shared: &Arc<Shared>, tele: &TeleState, wire: &Wire, now: Instant, session_t0: Instant) {
    let live = tele.live(now);
    let osd = tele.to_osd(now);
    let batt = tele.batt(now);
    let link_age = tele.link_age_s(now);
    let link_health = LinkHealth {
        quality: match link_age {
            None => LinkQuality::Unknown,
            Some(age) if age > 4.0 => LinkQuality::Poor,
            Some(age) if age > 1.0 => LinkQuality::Fair,
            Some(_) => LinkQuality::Good,
        },
        age_s: link_age,
        stat_hz: None, // sin vídeo ni STAT MAVLink: N/A en v0.3
        stat_gap_ms: None,
        video_packets: 0,
        video_dropped: 0,
        queue_drops: 0,
        retransmits: 0,
        dropped_tx: 0,
        video_stall_s: None,
        keyframe_age_s: None,
    };
    let mode = ApmMode(tele.custom_mode);
    let status = if let Some(peer) = tele.peer.filter(|_| live) {
        format!(
            "MAVLink sysid {} · modo {} · {}",
            peer.system,
            mode.label(),
            if tele.armed { "ARMADO" } else { "desarmado" }
        )
    } else if tele.peer.is_some() {
        "ENLACE PERDIDO: HEARTBEAT no llega".to_string()
    } else {
        "Esperando HEARTBEAT del vehículo…".into()
    };
    let (dry, input_source) = {
        let c = crate::sync::lock(&shared.controls);
        (c.dry, c.input_source)
    };
    let land_ready = live && osd.as_ref().is_some_and(|o| o.motors_running());
    let mut s = crate::sync::lock(&shared.snapshot);
    s.dry = dry;
    s.input_source = input_source;
    s.land_ready = land_ready;
    s.stage = if live { Stage::Live } else { Stage::Connecting };
    s.status_text = status;
    // Autoridad de control: el gate del HUD (control_ready) exige Granted.
    s.authority = if live && !dry && osd.is_some() {
        Some(LinkState::Granted)
    } else {
        None
    };
    s.osd = osd;
    s.osd_age_s = tele
        .pos
        .as_ref()
        .map(|(_, at)| now.duration_since(*at).as_secs_f64());
    s.gps_age_s = tele
        .gps
        .as_ref()
        .map(|(_, at)| now.duration_since(*at).as_secs_f64());
    s.battery_age_s = tele
        .sys
        .as_ref()
        .map(|(_, at)| now.duration_since(*at).as_secs_f64());
    s.batt = batt;
    s.home = tele
        .home
        .filter(|(_, at)| live && now.duration_since(*at).as_secs_f64() < 60.0)
        .map(|(h, _)| h);
    s.tx_packets = wire.tx;
    s.rx_packets = wire.rx;
    s.link_age_s = link_age;
    s.session_age_s = Some(now.duration_since(session_t0).as_secs_f64());
    s.link_health = Some(link_health);
    s.fc_ack = tele
        .ack
        .filter(|(_, _, at)| live && now.duration_since(*at).as_secs_f64() < 5.0)
        .map(|(_, res, at)| (res as u8, at));
}

// ---------------------------------------------------------------------------
// Tests (mock vehicle por UDP, sin hardware — corre en CI)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::LogSink;
    use crate::sticks::NullSticks;
    use std::sync::atomic::AtomicU64;

    /// MAVLink usa el mismo gate (y el mismo texto) que el FC MSP.
    #[test]
    fn takeoff_gps_message_matches_the_applied_threshold() {
        let why = betaflight::gps_refusal(Some(5), 12).unwrap();
        assert_eq!(why, "GPS débil: 5 sats (necesarios 6)");
    }

    fn test_log(tag: &str) -> Arc<LogSink> {
        let dir = std::env::temp_dir().join(format!(
            "cometa-mavlink-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Arc::new(LogSink::new(&dir))
    }

    fn test_cfg(tag: &str) -> SessionConfig {
        let mut cfg = SessionConfig::new(test_log(tag), Arc::new(NullSticks));
        cfg.dry = false;
        cfg
    }

    fn socket() -> UdpSocket {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        sock
    }

    fn header(system_id: u32, component_id: u8) -> mavlink::MavHeader {
        mavlink::MavHeader {
            system_id,
            component_id,
            sequence: 3,
        }
    }

    fn heartbeat() -> apm::MavMessage {
        apm::MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: 2,
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: apm::MavModeFlag::empty(),
            system_status: apm::MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
        })
    }

    fn read_message(socket: &UdpSocket) -> apm::MavMessage {
        let mut buf = [0; 512];
        let count = socket.recv(&mut buf).unwrap();
        MavlinkReader::new(&buf[..count])
            .read_message(MavlinkVersion::V2)
            .unwrap()
            .1
    }

    #[test]
    fn udpout_discovers_the_ephemeral_port_with_presence_only() {
        let remote = socket();
        remote
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let endpoint = format!("udpout:{}", remote.local_addr().unwrap());
        let mut cfg = test_cfg("udpout-probe");
        cfg.dry = true;
        let mut session = MavlinkSession::new(endpoint, cfg);
        session.start();

        // Simular un receptor que pierde el primer anuncio y solo entonces
        // conoce el puerto al que contestar.
        let mut buf = [0; 512];
        let mut first = None;
        for _ in 0..2 {
            let (n, src) = remote.recv_from(&mut buf).unwrap();
            assert_eq!(src, *first.get_or_insert(src));
            let (h, msg) = MavlinkReader::new(&buf[..n])
                .read_message::<apm::MavMessage>(MavlinkVersion::V2)
                .unwrap();
            assert_eq!(
                (h.system_id, h.component_id),
                (u32::from(GCS_SYSID), GCS_COMPONENT)
            );
            assert_eq!(msg, gcs_heartbeat());
            assert_ne!(session.snapshot().stage, Stage::Live);
        }
        let dst = first.unwrap();
        send_raw(&remote, dst, &header(24, 1), &heartbeat());
        send_raw(
            &remote,
            dst,
            &header(24, 1),
            &apm::MavMessage::GLOBAL_POSITION_INT(Default::default()),
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.snapshot().osd.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let snap = session.snapshot();
        assert_eq!(snap.stage, Stage::Live);
        assert!(snap.dry && snap.authority.is_none() && snap.osd.is_some());
        assert_eq!(read_message(&remote), gcs_heartbeat());
        session.stop();
    }

    #[test]
    fn udpout_never_probes_after_loss_or_to_a_broadcast_destination() {
        for addr in [
            "udpout:0.0.0.0:14550",
            "udpout:255.255.255.255:14550",
            "udpout:224.0.0.1:14550",
            "udpout:[ff02::1]:14550",
            "udpout:127.0.0.1:0",
        ] {
            assert!(Wire::open(addr).is_err());
        }
        let remote = socket();
        let addr = remote.local_addr().unwrap();
        let mut wire = Wire::open(&format!("udpout:{addr}")).unwrap();
        let mut lost = TeleState {
            peer: Some(Peer {
                addr,
                system: 42,
                component: 1,
            }),
            ..Default::default()
        };
        wire.receive(&mut lost, |_, _, _| {}).unwrap();
        assert_eq!(wire.tx, 0);
        let mut listener = Wire::open("udpin:127.0.0.1:0").unwrap();
        listener
            .receive(&mut TeleState::default(), |_, _, _| {})
            .unwrap();
        assert_eq!(listener.tx, 0);
    }

    #[test]
    fn only_a_valid_heartbeat_pins_the_socket_vehicle_and_component() {
        let mut wire = Wire::open("udpin:127.0.0.1:0").unwrap();
        let vehicle = socket();
        let other = socket();
        let mut tele = TeleState::default();
        let hb = heartbeat();
        let apm::MavMessage::HEARTBEAT(mut gcs) = hb.clone() else {
            unreachable!()
        };
        gcs.mavtype = apm::MavType::MAV_TYPE_GCS;
        let gcs = apm::MavMessage::HEARTBEAT(gcs);
        let pos = apm::MavMessage::GLOBAL_POSITION_INT(Default::default());
        let h = header(42, 17);
        let t0 = Instant::now();
        let packet = |wire: &mut Wire,
                      tele: &mut TeleState,
                      src: &UdpSocket,
                      h: mavlink::MavHeader,
                      msg: &apm::MavMessage,
                      at: Instant| {
            let mut frame = Vec::new();
            mavlink::write_v2_msg(&mut frame, h, msg).unwrap();
            wire.datagram(tele, src.local_addr().unwrap(), &frame, at, |_, _, _| {});
        };
        for bad in [header(0, 1), header(255, 1), header(42, 0)] {
            packet(&mut wire, &mut tele, &vehicle, bad, &hb, t0);
        }
        packet(&mut wire, &mut tele, &vehicle, h, &gcs, t0);
        packet(&mut wire, &mut tele, &vehicle, h, &pos, t0);
        packet(&mut wire, &mut tele, &vehicle, h, &hb, t0);
        assert_eq!(wire.rx, 1);
        assert!(tele.live(t0) && tele.pos.is_none());
        let peer = tele.peer.unwrap();
        assert_eq!(
            peer,
            Peer {
                addr: vehicle.local_addr().unwrap(),
                system: 42,
                component: 17
            }
        );

        // Other vehicle or component through the router, another socket with
        // identical IDs, and a GCS heartbeat cannot refresh or reroute the link.
        for (src, h) in [
            (&vehicle, header(43, 17)),
            (&vehicle, header(42, 18)),
            (&other, h),
        ] {
            packet(&mut wire, &mut tele, src, h, &hb, t0);
            packet(&mut wire, &mut tele, src, h, &pos, t0);
        }
        let t1 = t0 + Duration::from_secs(5);
        packet(&mut wire, &mut tele, &vehicle, h, &gcs, t1);
        assert_eq!(wire.rx, 1);
        assert_eq!(tele.peer, Some(peer));
        assert!(tele.pos.is_none() && !tele.live(t1));
        wire.send(peer, &gcs).unwrap();
        assert!(matches!(
            read_message(&vehicle),
            apm::MavMessage::HEARTBEAT(_)
        ));

        // Even fresh position from this vehicle cannot replace its heartbeat.
        packet(&mut wire, &mut tele, &vehicle, h, &pos, t1);
        assert!(tele.pos.is_none() && !tele.live(t1));
        assert!(tele.to_osd(t1).is_none());
        assert!(!tele.can_upload(t1));
    }

    #[test]
    fn mapped_axes_and_commands_address_the_selected_vehicle() {
        let log = test_log("targets");
        let sock = socket();
        let mut wire = Wire::open("udpin:127.0.0.1:0").unwrap();
        let peer = Peer {
            addr: sock.local_addr().unwrap(),
            system: 42,
            component: 17,
        };
        let session = MavlinkSession::new(String::new(), test_cfg("axes"));
        let mut controls = crate::sync::lock(&session.shared.controls);
        controls.control_mode = 2;
        controls.deadzone = 0.0;
        controls.invert = [false; 4];
        let raw = [0.3, -0.5, -0.8, 0.4];
        let data = manual_control(peer, raw, &controls).unwrap();
        wire.send(peer, &apm::MavMessage::MANUAL_CONTROL(data))
            .unwrap();
        let apm::MavMessage::MANUAL_CONTROL(data) = read_message(&sock) else {
            panic!("expected axes")
        };
        assert_eq!(
            (data.x, data.y, data.z, data.r, data.target),
            (400, -800, 250, 300, 42)
        );
        assert!(manual_control(peer, [f64::NAN; 4], &controls).is_none());
        controls.dry = true;
        assert!(manual_control(peer, raw, &controls).is_none());
        drop(controls);

        let mut tele = TeleState {
            peer: Some(peer),
            heartbeat: Some(Instant::now()),
            ..Default::default()
        };
        let mut op = Transaction::begin(Command::Arm, &mut wire, &mut tele, false, &log).unwrap();
        let apm::MavMessage::COMMAND_LONG(c) = read_message(&sock) else {
            panic!("expected command")
        };
        assert_eq!((c.target_system, c.target_component), (42, 17));
        let ack = |command, result| {
            apm::MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA { command, result })
        };
        let accepted = apm::MavResult::MAV_RESULT_ACCEPTED;
        let right = ack(c.command, accepted);
        let wrong = ack(apm::MavCmd::MAV_CMD_NAV_LAND, accepted);
        let progress = ack(c.command, apm::MavResult::MAV_RESULT_IN_PROGRESS);
        for (h, m) in [
            (header(41, 17), &right),
            (header(42, 16), &right),
            (header(42, 17), &wrong),
            (header(42, 17), &progress),
        ] {
            let mut frame = Vec::new();
            mavlink::write_v2_msg(&mut frame, h, m).unwrap();
            wire.datagram(&mut tele, peer.addr, &frame, Instant::now(), |w, t, m| {
                assert!(!op.poll(w, t, Some(m), &log))
            });
        }
        assert_eq!(wire.rx, 2);
        assert!(tele.ack.is_none());
        let mut extension = [0; 10];
        extension[8] = 21;
        assert!(!addressed_to_us(&right, &extension));
        extension[8] = GCS_SYSID;
        extension[9] = 42;
        assert!(!addressed_to_us(&right, &extension));
        extension[9] = GCS_COMPONENT;
        assert!(addressed_to_us(&right, &extension));
        assert!(op.poll(&mut wire, &mut tele, Some(&right), &log));
        assert_eq!(tele.ack.unwrap().0, c.command);
        tele.ack = None;
        ingest(&mut tele, &right, Instant::now());
        assert!(tele.ack.is_none(), "Unsolicited ack must be ignored");
        let mut stale = Transaction::Command {
            peer,
            cmd: c.command,
            deadline: Instant::now(),
        };
        assert!(stale.poll(&mut wire, &mut tele, Some(&right), &log));
        assert!(
            tele.ack.is_none(),
            "Expired operation must stay unconfirmed"
        );
        let mut changed = Transaction::Command {
            peer,
            cmd: c.command,
            deadline: Instant::now() + Duration::from_secs(2),
        };
        tele.peer = Some(Peer { system: 7, ..peer });
        assert!(changed.poll(&mut wire, &mut tele, Some(&right), &log));
        assert!(
            tele.ack.is_none(),
            "Changed vehicle must invalidate previous operation"
        );
    }

    fn waypoint() -> crate::mission_plan::Waypoint {
        crate::mission_plan::Waypoint {
            lat: 40.41,
            lon: -3.70,
            alt_m: 30.,
            hold_s: 0.,
            photo: false,
        }
    }

    #[test]
    fn upload_requires_an_ordered_exchange_and_stays_on_the_ground() {
        let sock = socket();
        let mut wire = Wire::open("udpin:127.0.0.1:0").unwrap();
        let peer = Peer {
            addr: sock.local_addr().unwrap(),
            system: 23,
            component: 1,
        };
        let mut tele = TeleState {
            peer: Some(peer),
            ..Default::default()
        };
        let log = test_log("upload-sequence");
        let now = Instant::now();
        ingest(&mut tele, &heartbeat(), now);
        assert!(!tele.can_upload(now));
        ingest(
            &mut tele,
            &apm::MavMessage::GLOBAL_POSITION_INT(Default::default()),
            now,
        );
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut op = Transaction::begin(
            Command::UploadMission(vec![waypoint(); 2], tx),
            &mut wire,
            &mut tele,
            true,
            &log,
        )
        .unwrap();
        let apm::MavMessage::MISSION_COUNT(count) = read_message(&sock) else {
            panic!("mission count")
        };
        assert_eq!(
            (count.target_system, count.target_component, count.count),
            (23, 1, 2)
        );
        let req = |seq, target_system, target_component| {
            apm::MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                seq,
                target_system,
                target_component,
            })
        };
        let ack = apm::MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
            target_system: GCS_SYSID,
            target_component: 0,
            mavtype: apm::MavMissionResult::MAV_MISSION_ACCEPTED,
        });
        assert!(!addressed_to_us(&req(0, 21, 0), &[]));
        assert!(!addressed_to_us(&req(0, GCS_SYSID, 12), &[]));
        assert!(!addressed_to_us(
            &req(0, GCS_SYSID, 0),
            &[0, 0, GCS_SYSID, 0, 1]
        ));
        assert!(!addressed_to_us(&ack, &[GCS_SYSID, 0, 0, 2]));
        assert!(!op.poll(&mut wire, &mut tele, Some(&ack), &log));
        assert!(!op.poll(&mut wire, &mut tele, Some(&req(1, GCS_SYSID, 0)), &log));
        assert_eq!(wire.tx, 1);
        for seq in [0, 0, 1] {
            assert!(!op.poll(&mut wire, &mut tele, Some(&req(seq, GCS_SYSID, 0)), &log));
            let apm::MavMessage::MISSION_ITEM_INT(item) = read_message(&sock) else {
                panic!("requested item")
            };
            assert_eq!(
                (item.target_system, item.target_component, item.seq),
                (23, 1, seq)
            );
            if seq == 0 {
                assert!(!op.poll(&mut wire, &mut tele, Some(&ack), &log));
            }
        }
        assert!(rx.try_recv().is_err());
        tele.armed = true;
        assert!(op.poll(&mut wire, &mut tele, Some(&ack), &log));
        assert!(rx.try_recv().unwrap().is_err());
    }

    #[test]
    fn upload_rejects_non_finite_or_invalid_coordinates_before_transmission() {
        for wp in [
            crate::mission_plan::Waypoint {
                lat: f64::NAN,
                ..waypoint()
            },
            crate::mission_plan::Waypoint {
                lon: 190.,
                ..waypoint()
            },
            crate::mission_plan::Waypoint {
                alt_m: f64::MAX,
                ..waypoint()
            },
            crate::mission_plan::Waypoint {
                hold_s: -1.,
                ..waypoint()
            },
        ] {
            assert!(validate_upload(&[wp]).is_err());
        }
    }

    #[test]
    fn stop_interrupts_an_unanswered_upload() {
        let vehicle = MockVehicle::spawn_with(false, false);
        let mut cfg = test_cfg("cancel-upload");
        cfg.dry = true;
        let mut s = MavlinkSession::new(vehicle.endpoint(), cfg);
        s.start();
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.snapshot().osd.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let rx = s.upload_mission(&[waypoint()]).unwrap();
        while s.snapshot().tx_packets == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(s.snapshot().tx_packets > 0);
        let start = Instant::now();
        s.stop();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(rx.try_recv().is_err());
        assert!(s.snapshot().osd.is_none());
        assert!(s.snapshot().dry);
    }

    #[derive(Default)]
    struct Observed {
        heartbeats: AtomicU64,
        manual: AtomicU64,
        commands: AtomicU64,
        forced: AtomicBool,
    }

    /// Vehículo mock: escucha en un puerto efímero, manda HEARTBEAT+telemetría,
    /// responde COMMAND_ACK a todo COMMAND_LONG. Devuelve el endpoint udpin del driver.
    struct MockVehicle {
        observed: Arc<Observed>,
        shutdown: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
        /// Puerto libre elegido por el SO (el driver hace udpin ahí).
        port: u16,
    }

    impl MockVehicle {
        fn spawn(reply_ack: bool) -> Self {
            Self::spawn_with(reply_ack, true)
        }

        fn spawn_with(reply_ack: bool, armed: bool) -> Self {
            // Puerto LIBRE elegido y soltado: el driver hace udpin ahí. El mock
            // envía desde un socket propio efímero hacia ese puerto.
            let port = {
                let s = UdpSocket::bind("127.0.0.1:0").unwrap();
                s.local_addr().unwrap().port()
            };
            let shutdown = Arc::new(AtomicBool::new(false));
            let shutdown2 = shutdown.clone();
            let observed = Arc::new(Observed::default());
            let received = observed.clone();
            let handle = std::thread::Builder::new()
                .name("mock-vehicle".into())
                .spawn(move || {
                    // sock: efímero, envía al puerto del driver y ESCUCHA respuestas
                    // (el crate udpin responde al peer que el primer datagrama
                    // descubrió: este socket).
                    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
                    sock.set_nonblocking(true).unwrap();
                    let dst: std::net::SocketAddr = format!("127.0.0.1:{}", port).parse().unwrap();
                    let mut seq: u8 = 0;
                    let mut mission_expected: u16 = 0;
                    let mut mission_received: u16 = 0;
                    let t0 = Instant::now();
                    while !shutdown2.load(Ordering::SeqCst) {
                        // HEARTBEAT + telemetría a ~20 Hz al puerto del driver.
                        let base_mode = if armed {
                            apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                                | apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED
                        } else {
                            apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED
                        };
                        let hb = apm::MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                            custom_mode: 2, // ALT_HOLD
                            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                            base_mode,
                            system_status: if armed {
                                apm::MavState::MAV_STATE_ACTIVE
                            } else {
                                apm::MavState::MAV_STATE_STANDBY
                            },
                            mavlink_version: 3,
                        });
                        let header = mavlink::MavHeader {
                            system_id: 1,
                            component_id: 1,
                            sequence: seq,
                        };
                        seq = seq.wrapping_add(1);
                        send_raw(&sock, dst, &header, &hb);
                        let att = apm::MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
                            time_boot_ms: t0.elapsed().as_millis() as u32,
                            roll: 0.05,
                            pitch: -0.1,
                            yaw: 1.2,
                            rollspeed: 0.0,
                            pitchspeed: 0.0,
                            yawspeed: 0.0,
                        });
                        send_raw(&sock, dst, &header, &att);
                        let pos =
                            apm::MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                                time_boot_ms: t0.elapsed().as_millis() as u32,
                                lat: 404_167_750, // 40.416775 * 1e7
                                lon: -37_037_920, // -3.703792 * 1e7
                                alt: 65_000,      // 65 m MSL
                                relative_alt: if armed { 12_345 } else { 0 },
                                vx: 150,     // 1.5 m/s este
                                vy: -50,     // -0.5 m/s norte
                                vz: -100,    // -1.0 m/s (NED: subiendo)
                                hdg: 12_000, // 120.00 deg
                            });
                        send_raw(&sock, dst, &header, &pos);
                        let sys = apm::MavMessage::SYS_STATUS(apm::SYS_STATUS_DATA {
                            onboard_control_sensors_present:
                                apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS,
                            onboard_control_sensors_enabled:
                                apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS,
                            onboard_control_sensors_health:
                                apm::MavSysStatusSensor::MAV_SYS_STATUS_SENSOR_MOTOR_OUTPUTS,
                            load: 500,
                            voltage_battery: 11_800,
                            current_battery: 1_200,
                            battery_remaining: 78,
                            drop_rate_comm: 0,
                            errors_comm: 0,
                            errors_count1: 0,
                            errors_count2: 0,
                            errors_count3: 0,
                            errors_count4: 0,
                        });
                        send_raw(&sock, dst, &header, &sys);
                        let gps = apm::MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
                            time_usec: t0.elapsed().as_micros() as u64,
                            fix_type: apm::GpsFixType::GPS_FIX_TYPE_3D_FIX,
                            lat: 404_167_750,
                            lon: -37_037_920,
                            alt: 65_000,
                            eph: 120,
                            epv: 200,
                            vel: 160,
                            cog: 12_000,
                            satellites_visible: 14,
                        });
                        send_raw(&sock, dst, &header, &gps);
                        // Drain no bloqueante: COMMAND_LONG y protocolo de misión.
                        let mut dgram = [0u8; 512];
                        while let Ok((n, _src)) = sock.recv_from(&mut dgram) {
                            parse_and_ack(
                                &dgram[..n],
                                &sock,
                                dst,
                                &received,
                                reply_ack,
                                &mut mission_expected,
                                &mut mission_received,
                            );
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                })
                .unwrap();
            Self {
                shutdown,
                observed,
                handle: Some(handle),
                port,
            }
        }

        fn endpoint(&self) -> String {
            format!("udpin:127.0.0.1:{}", self.port)
        }
    }

    /// Serializa un mensaje MAVLink v2 a bytes y lo manda por el socket al driver.
    fn send_raw(
        socket: &UdpSocket,
        dst: std::net::SocketAddr,
        header: &mavlink::MavHeader,
        msg: &apm::MavMessage,
    ) {
        let mut buf = Vec::with_capacity(280);
        if mavlink::write_v2_msg(&mut buf, *header, msg).is_ok() {
            let _ = socket.send_to(&buf, dst);
        }
    }

    /// Parsea COMMAND_LONG / MISSION_COUNT / MISSION_ITEM_INT de un datagrama v2.
    fn parse_and_ack(
        frame: &[u8],
        socket: &UdpSocket,
        dst: std::net::SocketAddr,
        observed: &Observed,
        reply_ack: bool,
        mission_expected: &mut u16,
        mission_received: &mut u16,
    ) {
        if !reply_ack || frame.len() < 12 || frame[0] != 0xFD {
            return;
        }
        let header = mavlink::MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let msgid = u32::from_le_bytes([frame[7], frame[8], frame[9], 0]);
        let p = &frame[10..];
        match msgid {
            0 => {
                observed.heartbeats.fetch_add(1, Ordering::SeqCst);
            }
            69 => {
                observed.manual.fetch_add(1, Ordering::SeqCst);
            }
            76 if frame.len() >= 43 => {
                observed.commands.fetch_add(1, Ordering::SeqCst);
                let cmd_raw = u16::from_le_bytes([p[28], p[29]]);
                if cmd_raw == 400 && p[4..8] != [0; 4] {
                    observed.forced.store(true, Ordering::SeqCst);
                }
                let cmd = if cmd_raw == 400 {
                    apm::MavCmd::MAV_CMD_COMPONENT_ARM_DISARM
                } else {
                    apm::MavCmd::MAV_CMD_NAV_LAND
                };
                let ack = apm::MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                    command: cmd,
                    result: apm::MavResult::MAV_RESULT_ACCEPTED,
                });
                send_raw(socket, dst, &header, &ack);
            }
            44 if p.len() >= 2 => {
                // MISSION_COUNT: count (u16 LE)
                *mission_expected = u16::from_le_bytes([p[0], p[1]]);
                *mission_received = 0;
                if *mission_expected > 0 {
                    let req = apm::MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                        seq: 0,
                        target_system: GCS_SYSID,
                        target_component: 0,
                    });
                    send_raw(socket, dst, &header, &req);
                }
            }
            73 => {
                // MISSION_ITEM_INT recibido → pedir siguiente o enviar MISSION_ACK.
                *mission_received += 1;
                if *mission_received < *mission_expected {
                    let req = apm::MavMessage::MISSION_REQUEST_INT(apm::MISSION_REQUEST_INT_DATA {
                        seq: *mission_received,
                        target_system: GCS_SYSID,
                        target_component: 0,
                    });
                    send_raw(socket, dst, &header, &req);
                } else if *mission_expected > 0 {
                    let ack = apm::MavMessage::MISSION_ACK(apm::MISSION_ACK_DATA {
                        target_system: GCS_SYSID,
                        target_component: 0,
                        mavtype: apm::MavMissionResult::MAV_MISSION_ACCEPTED,
                    });
                    send_raw(socket, dst, &header, &ack);
                }
            }
            _ => {}
        }
    }

    impl Drop for MockVehicle {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::SeqCst);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    /// El driver ve el HEARTBEAT del mock: telemetría mapeada a Snapshot y link vivo.
    #[test]
    fn mavlink_driver_receives_mock_telemetry() {
        let vehicle = MockVehicle::spawn(true);
        let cfg = test_cfg("telemetry");
        let mut session = MavlinkSession::new(vehicle.endpoint(), cfg);
        session.start();
        // Espera del handshake + primeros frames (benigno en CI lento).
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut live_snapshot = None;
        while Instant::now() < deadline {
            let snap = session.snapshot();
            if snap.stage == Stage::Live && snap.osd.is_some() {
                live_snapshot = Some(snap);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let snap = live_snapshot.expect("la sesión debe llegar a LIVE con el mock");
        // Telemetría mapeada con unidades correctas.
        let osd = snap.osd.unwrap();
        assert!((osd.lat - 40.416775).abs() < 1e-4, "lat {}", osd.lat);
        assert!((osd.lon - (-3.703792)).abs() < 1e-4, "lon {}", osd.lon);
        assert!(
            (osd.height_m - 12.345).abs() < 0.01,
            "height {}",
            osd.height_m
        );
        assert_eq!(
            osd.height_ref,
            crate::flight::AltitudeReference::RelativeHome
        );
        assert!(
            osd.amsl_m.is_some(),
            "conservar AMSL de GLOBAL_POSITION_INT"
        );
        assert!(osd.motor_on, "armed del HEARTBEAT → motor_on");
        assert_eq!(osd.sats, 14);
        assert!(
            (osd.vgz - (-1.0)).abs() < 0.01,
            "vgz NED→cometa {}",
            osd.vgz
        );
        // Batería: 11.8 V, 78 %.
        let batt = snap.batt.expect("batería");
        assert_eq!(batt.voltage_mv, 11_800);
        assert_eq!(batt.soc, 78);
        assert_eq!(batt.current_ma, 12_000);
        // Enlace sano, autoridad de control concedida.
        assert_eq!(snap.authority, Some(LinkState::Granted));
        assert!(snap.rx_packets > 0);
        assert!(snap
            .link_health
            .as_ref()
            .map(|h| h.quality == LinkQuality::Good)
            .unwrap_or(false));
        session.stop();
        // stop marca desconectado y el engine debe haber terminado limpio.
        assert!(!session.is_running());
    }

    #[test]
    fn safe_session_receives_telemetry_without_sending_sticks_or_arming() {
        let vehicle = MockVehicle::spawn_with(true, false);
        let mut cfg = test_cfg("safe");
        cfg.dry = true;
        let mut session = MavlinkSession::new(vehicle.endpoint(), cfg);
        session.start();
        let seen = &vehicle.observed;
        let deadline = Instant::now() + Duration::from_secs(8);
        while seen.heartbeats.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let snap = session.snapshot();
        assert!(snap.dry && snap.stage == Stage::Live && snap.osd.is_some());
        assert!(!session.request_takeoff());
        // Incluso si se saltara la UI, el transmisor debe rechazar la orden.
        session.push(Command::Arm);
        session.push(Command::Disarm);
        session.push(Command::Land);
        assert!(snap.authority.is_none());
        let before = seen.heartbeats.load(Ordering::SeqCst);
        while seen.heartbeats.load(Ordering::SeqCst) == before && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        session.stop();
        assert!(before > 0 && seen.heartbeats.load(Ordering::SeqCst) > before);
        assert_eq!(seen.manual.load(Ordering::SeqCst), 0);
        assert_eq!(seen.commands.load(Ordering::SeqCst), 0);
    }

    /// La cola de comandos llega al engine: el mock responde COMMAND_ACK y el
    /// snapshot lo refleja en fc_ack. (regresión del flujo ARM del driver)
    #[test]
    fn mavlink_driver_command_ack_roundtrip() {
        let vehicle = MockVehicle::spawn(true);
        let cfg = test_cfg("cmd");
        let mut session = MavlinkSession::new(vehicle.endpoint(), cfg);
        session.start();
        // Espera de LIVE para poder encolar.
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if session.snapshot().stage == Stage::Live {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // Enqueue ARM; el engine lo envía, el mock contesta ACCEPTED.
        session.push(Command::Arm);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got = None;
        while Instant::now() < deadline {
            let snap = session.snapshot();
            if let Some((res, _)) = snap.fc_ack {
                got = Some(res);
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        // MAV_RESULT_ACCEPTED = 0
        assert_eq!(got, Some(0), "ACK del mock debe ser ACCEPTED");
        assert!(!vehicle.observed.forced.load(Ordering::SeqCst));
        assert!(vehicle.observed.manual.load(Ordering::SeqCst) > 0);
        session.stop();
    }

    /// `fly()` sin vehículo detrás del endpoint: false (sondeo falla limpio).
    #[test]
    fn mavlink_driver_fly_is_false_without_vehicle() {
        let driver = MavlinkDriver::new("udpin:127.0.0.1:53999"); // nadie escucha
        assert!(!driver.fly());
        // Capabilities del plan §4.
        let cap = driver.capabilities();
        assert!(cap.telemetry && cap.sticks && cap.commands);
        assert!(!cap.video_stream && !cap.rth && !cap.recording);
    }

    /// Apagado limpio mientras el vehículo sigue mandando mensajes (sin colgar).
    #[test]
    fn mavlink_driver_stop_while_streaming() {
        let vehicle = MockVehicle::spawn(true);
        let cfg = test_cfg("stop");
        let mut session = MavlinkSession::new(vehicle.endpoint(), cfg);
        session.start();
        std::thread::sleep(Duration::from_millis(400));
        let t0 = Instant::now();
        session.stop();
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "stop debe ser rápido: {:?}",
            t0.elapsed()
        );
        assert!(!session.is_running());
    }

    /// Modos ArduPilot → etiquetas españolas (VFR HUD chip del HUD).
    #[test]
    fn apm_mode_labels() {
        assert_eq!(ApmMode(0).label(), "ESTABILIZADO");
        assert_eq!(ApmMode(2).label(), "FIJO EN ALT");
        assert_eq!(ApmMode(4).label(), "GUIADO");
        assert_eq!(ApmMode(9).label(), "ATERRIZANDO");
        assert_eq!(ApmMode(6).label(), "VOLVIENDO");
        assert_eq!(ApmMode(16).label(), "POS FIJO");
        assert_eq!(ApmMode(99).label(), "OTRO");
    }

    /// Subida de misión MAVLink bloqueada en vuelo (armado) y aceptada en tierra.
    #[test]
    fn mavlink_mission_upload_ground_only_and_roundtrip() {
        use crate::mission_plan::Waypoint;
        let wps = vec![
            Waypoint {
                lat: 40.4167,
                lon: -3.7037,
                alt_m: 35.0,
                hold_s: 2.0,
                photo: true,
            },
            Waypoint {
                lat: 40.4172,
                lon: -3.7031,
                alt_m: 40.0,
                hold_s: 0.0,
                photo: false,
            },
        ];

        // 1. Vehículo armado en vuelo → bloqueado inmediatamente.
        let armed = MockVehicle::spawn_with(true, true);
        let mut s_armed = MavlinkSession::new(armed.endpoint(), test_cfg("mission-armed"));
        s_armed.start();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if s_armed.snapshot().stage == Stage::Live && s_armed.snapshot().osd.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(s_armed.upload_mission(&wps).is_err());
        s_armed.stop();

        // 2. Vehículo en tierra y desarmado → handshake completo hasta MISSION_ACK.
        let ground = MockVehicle::spawn_with(true, false);
        let mut s_ground = MavlinkSession::new(ground.endpoint(), test_cfg("mission-ground"));
        s_ground.start();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if s_ground.snapshot().stage == Stage::Live && s_ground.snapshot().osd.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let rx = s_ground
            .upload_mission(&wps)
            .expect("en tierra debe encolar subida");
        let res = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("debe llegar respuesta de subida");
        assert_eq!(res, Ok(2));
        s_ground.stop();
    }

    #[test]
    fn mavlink_land_blocked_on_ground_and_queued_only_with_motors_in_air() {
        let s = MavlinkSession::new(String::new(), test_cfg("land"));
        let mut ground = crate::flight::decode_osd(&[0u8; 39]).unwrap();
        ground.motor_on = false;
        ground.in_air = false;
        ground.on_ground = true;
        {
            let mut snap = s.shared.snapshot.lock().unwrap();
            snap.stage = Stage::Live;
            snap.osd = Some(ground.clone());
            snap.dry = false;
        }
        s.request_land();
        assert!(s.pending.lock().unwrap().is_empty());
        assert!(s.snapshot().takeoff_refusal.contains("OSD"));

        let mut air = ground;
        air.motor_on = true;
        air.in_air = true;
        s.shared.snapshot.lock().unwrap().osd = Some(air);
        s.request_land();
        assert!(matches!(
            s.pending.lock().unwrap().front(),
            Some((_, Command::Land))
        ));
    }
}
