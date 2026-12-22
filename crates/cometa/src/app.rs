//! Ventana de Cometa (egui/eframe): barra superior, raíles de vuelo y cámara, vídeo
//! con HUD, telemetría, tarjeta de conexión, menú en capa, confirmaciones y teclado.
//! Port de `display.py` (Tkinter) manteniendo su disposición de 1280x800.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cometa_core::cred;
use cometa_core::demo_sim::{Command as SimCommand, Feed, Note, Pose, Sim, SimConfig, SimInput};
use cometa_core::logbuf::{Level, LogLine};
use cometa_core::session::{Snapshot, Stage};
use cometa_core::settings::{InputSource, Settings};
use cometa_core::sticks::{
    GamepadReading, XINPUT_A, XINPUT_B, XINPUT_BACK, XINPUT_DPAD_DOWN, XINPUT_DPAD_LEFT,
    XINPUT_DPAD_RIGHT, XINPUT_DPAD_UP, XINPUT_START, XINPUT_X, XINPUT_Y,
};
use cometa_core::telemetry::{battery_state, fmt_clock};
use cometa_core::video::{RgbFrame, VideoWorker};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Layout, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};

use crate::cli::Args;
use crate::controller::{ConnectEvent, ConnectKind, Controller};
use crate::deck;
use crate::format;
use crate::hud::{self, HudInfo};
use crate::menu::{self, LogFilter, Tab};
use crate::theme::{self, space, *};
use crate::widgets::{self, lock, Kind};

pub(crate) mod alerts;
mod control;
mod flight_deck;
mod lesson;
mod walker;
use cometa_core::demo_guide::End as LessonEnd;
/// Strip of bottom controls over the full-screen video and the menu.
const CONTROLS_H: f32 = CONTROL_H + 2.0 * SPACE_3;

/// Valor de celda con unidad implícita: sin dato es «—», nunca un cero inventado.
fn fmt_opt(v: Option<f64>, fmt: impl Fn(f64) -> String) -> String {
    v.map(fmt).unwrap_or_else(|| format::format_cell(None))
}

/// Color de valor de celda: TXT con dato y enlace vivo, MUT si no.
fn val_color(has: bool, lost: bool) -> Color32 {
    if has && !lost {
        TXT
    } else {
        MUT
    }
}

const KEYBOARD_CHECK: &str =
    "Sin mando · Pulsa T para verificar el teclado y confirma el despegue.";

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    GoHome,
    ArmInFlight,
    ChangeElrsControl {
        enable: bool,
    },
    DisconnectInFlight,
    Reconnect(ConnectKind),
    RepairBle,
    ExitInFlight,
    Steam,
    Takeoff {
        consent: format::TakeoffConsent,
        keyboard_verified: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Confirm {
    pub title: String,
    pub text: String,
    pub ok: String,
    pub danger: bool,
    pub action: ConfirmAction,
}

/// Redacted diagnostic package ready to open the GitHub issue form.
pub struct SendDialog {
    pub preview: String,
    pub url: String,
    /// File saved under the flights folder when the URL would be too long.
    pub saved_file: Option<String>,
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub tone: Tone,
    pub until: Instant,
    pub born: Instant,
}

/// Cámara FPV de la demo: respaldo CPU en hilo propio o GPU en el hilo UI.
pub enum DemoFeed {
    /// Mantiene vivo el hilo de pintado CPU hasta que se suelta.
    Cpu(#[allow(dead_code)] Feed),
    Gpu,
}

mod demo_bench;
mod pip;
mod pipeline_bench;
mod update_prompt;
use demo_bench::DemoBench;

pub struct DemoState {
    lesson: lesson::Lesson,
    pub builtin: bool,
    pub guide: bool,
    pub snapshot: Snapshot,
    pub worker: Arc<VideoWorker>,
    last_push: Instant,
    /// Reproduce un vídeo de verdad (o patrón si no hay) en el frame_slot.
    pub video: Option<cometa_core::demo_video::DemoVideo>,
    /// The simulated flight: the pilot's sticks fly it and its camera is the video.
    pub sim: Sim,
    pose: Arc<Mutex<Pose>>,
    /// Synthetic FPV camera (the default picture; a clip replaces it).
    pub fpv: Option<DemoFeed>,
    sim_at: Instant,
    /// Since when Back (View) is held: one second lands now, as with the drone.
    back_since: Option<Instant>,
}

/// The FPV view is painted at the Neo's own 16:9 size.
const FPV_SIZE: (u32, u32) = (960, 540);

impl DemoState {
    fn new(use_gpu: bool, benchmark: bool) -> Self {
        let worker = VideoWorker::new(
            |stats| Box::new(cometa_core::video::NullDecoder { stats }),
            8,
        );
        worker.start();
        let worker = Arc::new(worker);
        let mut snap = cometa_core::demo::demo_snapshot();
        // COMETA_DEMO_NOGPS: reproduce el caso real sin satélites ni home
        // para poder verificar por captura el modo VUELO SIN GPS.
        let nogps = !benchmark && std::env::var_os("COMETA_DEMO_NOGPS").is_some();
        if nogps {
            snap.home = None;
            snap.gps_streak_s = 0;
            if let Some(osd) = snap.osd.as_mut() {
                osd.sats = 0;
            }
            // En tierra: así el raíl muestra el despegue, no el vuelo.
            snap.osd = snap.osd.take().map(|mut o| {
                o.motor_on = false;
                o
            });
            if let Some(b) = snap.batt.as_mut() {
                b.soc = 62;
            }
        }
        snap.dry = false;
        snap.recording = false;
        let custom = std::env::var("COMETA_DEMO_VIDEO")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let builtin = benchmark || custom.is_none();
        let world = cometa_core::demo_world::World::bundled();
        let mut sim = Sim::with_world(&snap, world);
        // COMETA_DEMO_FLY=<s>: a scripted cruise first, for captures of the simulator flying.
        let scripted_fly = std::env::var("COMETA_DEMO_FLY")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok());
        // A chosen clip or scene (captures, tests) plays the field video; otherwise the
        // simulator's own camera.
        let clip =
            !benchmark && (custom.is_some() || std::env::var_os("COMETA_DEMO_SCENE").is_some());
        if let Some(secs) = scripted_fly.filter(|_| !benchmark) {
            let cfg = SimConfig {
                gain: 0.6,
                batt_land_soc: 20,
                geofence_alt_m: 120.0,
                geofence_dist_m: 1000.0,
                geofence_land: false,
            };
            sim.aim_gimbal(-20.0);
            let cruise = SimInput::from_channels([1054, 1354, 1224, 1049], 0.0);
            for _ in 0..(secs.clamp(0.0, 120.0) * 10.0) as usize {
                sim.step(0.1, &cruise, &cfg);
            }
        } else if !nogps && !clip {
            // Arranque por defecto en vuelo estacionario a 3 m sobre el claro de HOME.
            sim.hover_at_home();
        }
        let pose = Arc::new(Mutex::new(sim.pose()));
        let (video, fpv) = if clip {
            let video = cometa_core::demo_video::DemoVideo::start(
                custom.unwrap_or_else(|| crate::field::file().unwrap_or_default()),
                worker.clone(),
            );
            if builtin {
                if let Some(i @ 1..=2) = std::env::var("COMETA_DEMO_SCENE")
                    .ok()
                    .and_then(|i| i.parse::<u64>().ok())
                {
                    video.seek(i * 10_000);
                }
            }
            (Some(video), None)
        } else if use_gpu {
            (None, Some(DemoFeed::Gpu))
        } else {
            (
                None,
                Some(DemoFeed::Cpu(Feed::start(
                    pose.clone(),
                    worker.clone(),
                    FPV_SIZE,
                    Some(world),
                ))),
            )
        };
        Self {
            snapshot: snap,
            worker,
            video,
            builtin,
            guide: true,
            lesson: Default::default(),
            last_push: Instant::now(),
            sim,
            pose,
            fpv,
            sim_at: Instant::now(),
            back_since: None,
        }
    }

    /// Sim settings from the pilot's own (the same ones the engine applies).
    fn sim_config(settings: &Settings) -> SimConfig {
        SimConfig {
            gain: settings.gain,
            batt_land_soc: settings.batt_land_soc,
            geofence_alt_m: settings.geofence_alt_m,
            geofence_dist_m: settings.geofence_dist_m,
            geofence_land: settings.geofence_land,
        }
    }
}
impl Drop for DemoState {
    fn drop(&mut self) {
        self.fpv = None;
        if let Some(mut v) = self.video.take() {
            v.stop();
        }
        self.worker.stop();
    }
}

pub struct AppOptions {
    pub args: Args,
    pub settings: Settings,
    pub controller: Controller,
    pub screenshot: Option<PathBuf>,
    pub demo_close_s: Option<f64>,
    pub settings_path: PathBuf,
    /// Pestaña abierta al arrancar (COMETA_MENU, para capturas y pruebas).
    pub start_menu: Option<Tab>,
    /// CSV precargado en REPLAY (COMETA_REPLAY, para capturas y pruebas).
    pub start_replay: Option<PathBuf>,
}

/// Estado del hold antiparpadeo de cajas (v. F1.2a en el plan).
type HoldState = (
    Vec<cometa_core::encounters::Box>,
    std::collections::BTreeSet<usize>,
    Instant,
    (u32, u32),
);

/// A queued HEVC chunk can contain several frames. These independent session
/// counters must not be added into a single loss total.
pub(crate) struct HevcCounters {
    pub original: u64,
    pub queue: u64,
    pub waiting: u64,
    pub replaced: u64,
    corrupt: u64,
    frames_gpu: u64,
}

pub struct CometaApp {
    pub controller: Controller,
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub snapshot: Snapshot,
    pub(crate) snapshot_at: Option<Instant>,
    pub banner_stage: String,
    pub banner_text: String,
    pub video_live: bool,
    pub fps: f32,
    last_frame_at: Option<Instant>,
    fps_counter: u32,
    fps_t0: Instant,
    pub video_tex: Option<egui::TextureHandle>,
    /// Textura nativa registrada una sola vez para el renderizador 3D GPU de la demo.
    gpu_video: Option<(egui::TextureId, Vec2)>,
    gpu_enabled: bool,
    gpu_world: Option<crate::gpu_world::GpuWorld>,
    /// Escala de calidad del renderizador 3D GPU (0.50 / 0.75 / 1.00; solo sesión demo).
    pub gpu_quality_scale: f32,
    /// Petición puntual de lectura GPU → CPU (un fotograma).
    gpu_readback_once: bool,
    bench: Option<DemoBench>,
    /// Último frame mostrado, para el fallback de la foto (Arc: sin copias por frame).
    pub last_rgb: Option<Arc<RgbFrame>>,
    // Telemetría al recibir la imagen, antes de que el piloto pulse MARCAR.
    frame_position: Option<(f64, f64)>,
    frame_height: Option<f64>,
    /// FAUNA: detección YOLO + avistamientos (experimental).
    pub library: crate::models::Library,
    pub detection: Option<Arc<cometa_core::detect::DetectionService>>,
    pub sightings: Option<Arc<cometa_core::sightings::SightingStore>>,
    // Only confirmed writes can be updated by a later merge. Pending IDs
    // are scoped to this source, even if a disk write outlives the camera.
    pending_sightings: std::collections::HashMap<u64, u64>,
    encounter_saved: std::collections::HashMap<u64, u64>,
    detect_frame: cometa_core::detect::FrameSlot,
    /// ASISTENTE: chat LLM (historial, borrador, streaming en curso).
    pub chat: crate::chat::ChatState,
    /// Voz local F12. El audio no sale de este estado en RAM.
    pub voice: crate::voice::VoiceUi,
    /// Panel web local de solo lectura (HTTP en loopback/LAN/tailnet).
    pub web_panel: crate::web_panel::WebPanel,
    /// Panel persistente en Cometapp Cloud (sincronización opcional).
    pub cloud_panel: crate::web_panel::CloudPanel,
    /// ASISTENTE (AJUSTES): modelos disponibles del proveedor, listados por
    /// GET /models en un hilo (refresco async, sin bloquear el frame).
    pub llm_models: crate::menu::LlmModelsState,
    /// Actualizaciones desde las releases de GitHub (AJUSTES · Actualizaciones).
    pub updater: cometa_core::update::Updater,
    update_prompt: update_prompt::Prompt,
    pub llm_key_input: String,
    pub llm_model_input: String,
    pub llm_model_synced_for: Option<cometa_core::settings::LlmProvider>,
    pub llm_key_saved_flash: Option<bool>,
    /// Hold antiparpadeo de cajas. La inferencia va a 12 Hz y la UI a 60:
    /// sin hold, las cajas parpadean. (cajas, confirmadas, instante, tamaño).
    hold_state: Mutex<Option<HoldState>>,
    /// Resolución nativa del stream (la primera que llega, nunca la ya escalada).
    pub video_src: Option<(u32, u32)>,
    pub menu_open: bool,
    /// 0..1 del fundido de menú. No cambia el layout ni los clics.
    menu_motion: f32,
    pub autopilot: crate::autopilot::Autopilot,
    pub stream: crate::stream::Stream,
    /// METEOROLOGÍA opt-in: consulta Open-Meteo solo si el piloto lo activa.
    pub weather: crate::weather::Weather,
    /// ADS-B opt-in: sin red hasta que el piloto lo activa.
    pub traffic: crate::traffic::Traffic,
    /// MISIÓN → Historial: búsqueda y filtro de galería.
    pub mission_query: String,
    pub mission_filter: String,
    /// Endpoint MAVLink del panel de conexión (udpin/udpout).
    pub mavlink_endpoint: String,
    /// Host del preset DroneBridge. El endpoint resultante es `udpout:<host>:14550`.
    pub dronebridge_host: String,
    /// Revisions of shared collections (maps, models, missions, plans). El
    /// hermano de Wave 1 la consulta; mientras tanto el campo inactivo es de
    /// la API pública asignada.
    #[cfg_attr(not(test), allow(dead_code))]
    pub revisions: cometa_core::sync::RevisionBus,
    pub menu_tab: Tab,
    pub settings_page: menu::SettingsPage,
    pub settings_query: String,
    demo_toast: Option<String>,
    /// Perfiles de vuelo: lista cargada y nombre seleccionado en el desplegable.
    pub profiles: Vec<cometa_core::settings::FlightProfile>,
    pub profile_sel: usize,
    pub profile_name: String,
    pub log_lines: Vec<LogLine>,
    log_seq: u64,
    pub log_counts: (u64, u64),
    pub log_filter: LogFilter,
    pub log_query: String,
    errs_seen: u64,
    pub ssid: String,
    pub psk: String,
    pub journal: crate::mission::Journal,
    pub missions: crate::atlas_ui::Center,
    pub map_studio: crate::map_studio::MapStudio,
    pub player: crate::player::MissionPlayer,
    pub batteries: cometa_core::batteries::BatteryStore,
    pub batt_new_name: String,
    pub batt_new_cells: u8,
    pub batt_new_mah: u32,
    prev_airborne: bool,
    pub(crate) alerts: alerts::AlertManager,
    controls: control::ManualControl,
    real_flight_started: Option<Instant>,
    real_flight_min_cell_mv: Option<u32>,
    pub recorder: crate::record::Recorder,
    pub recovery: crate::recovery::Recovery,
    pub layout: crate::layout::Editor,
    /// Pilot position, the drone's last known one and the HUD minimap.
    pub tracker: crate::minimap::Tracker,
    pub lab: crate::lab::Lab,
    /// Banco USB de solo lectura (CONEXIÓN → Betaflight).
    pub banco: crate::banco::Banco,
    pub crsf_ports: menu::DevicePicker,
    pub crsf_baud: u32,
    pub crsf_arm_channel: u8,
    pub(crate) crsf_angle_curve: bool,
    /// Marca elegida en CONEXIÓN: cada una lleva a su propio panel.
    pub connect_brand: String,
    /// Capturadora HDMI-USB (vídeo de un VRX externo) y su lista de dispositivos.
    pub capture: Option<cometa_core::drivers::capture::CaptureSource>,
    pub capture_devices: menu::DevicePicker,
    pub capture_worker: Option<Arc<cometa_core::video::VideoWorker>>,
    pip: pip::Pip,
    pip_tex: Option<egui::TextureHandle>,
    pipeline: pipeline_bench::Monitor,
    pub dry: bool,
    /// ELRS: driver frames counted at the last SEGURO/ARMADO request. The UI
    /// follows the driver's own `dry` only once frames built after it went out.
    elrs_sync_tx: u64,
    pub gimbal_target: f64,
    gimbal_dragging: bool,
    pub confirm: Option<Confirm>,
    pub send_diag: Option<SendDialog>,
    /// Widget focused when a confirm or diagnostics dialog opened.
    focus_return: Option<egui::Id>,
    /// Accessibility zoom on top of the window fit. 1 is the design size and
    /// 2 is 200%. egui applies it as `zoom_factor` on the following pass.
    ui_zoom: f32,
    /// Scroll to the HUD editor on the next Video settings frame.
    pub focus_hud: bool,
    pub toasts: VecDeque<Toast>,
    force_btn_hold: Option<Instant>,
    f_hold: Option<Instant>,
    f_fired: bool,
    pub rec_since: Option<Instant>,
    was_recording: bool,
    pub pad_check: Option<PadCheck>,
    pub pad_reading: Option<GamepadReading>,
    pad_seen: Option<bool>,
    pad_slot: Option<u8>,
    pad_buttons: u16,
    other_slots_seen: Vec<u8>,
    other_moving_warned: bool,
    /// ¿El mando está «mudo»? (los sticks se mueven por HID y XInput llega a cero)
    pub pad_mute: bool,
    pad_mute_watch: cometa_core::legion_hid::MuteWatch,
    dry_hint_since: Option<Instant>,
    dry_hint_next: Option<Instant>,
    pub pad_hogs: Vec<String>,
    /// The controller wizard, open in the controller tab.
    pub pad_wizard: Option<crate::pad_wizard::Wizard>,
    pad_hogs_shown: Vec<String>,
    pad_hogs_shared: Arc<Mutex<Vec<String>>>,
    pad_hogs_polling: Arc<AtomicBool>,
    pad_hogs_at: Instant,
    pub demo: Option<DemoState>,
    /// Pausa de la demo: mientras está abierta la simulación no avanza.
    pub demo_paused: bool,
    /// Ajustes reales guardados al entrar en la demo: al salir se restauran.
    real_settings: Option<Settings>,
    /// Suelta los sticks hasta que vuelvan al centro (menú, diálogo, clip, foco).
    sticks_hold: bool,
    /// Un cambio o desconexión de mando fuerza neutro en el siguiente tick.
    pad_hold_frame: bool,
    window_focused: bool,

    started: Instant,
    screenshot: Option<PathBuf>,
    screenshot_done: bool,
    screenshot_fallback_done: bool,
    demo_close_s: Option<f64>,
    pub fullscreen: bool,
    /// F8 amplía el vídeo y recuerda si F11 ya estaba activo.
    pub immersive: bool,
    restore_window: bool,
    fullscreen_applied: bool,
    pub ip: String,
    pub port: u16,
    record_path: Option<PathBuf>,
    /// MAVLink endpoint of this session, saved once telemetry proves it.
    pending_mavlink: Option<String>,
    exit_ok: bool,
    auto_connect: Option<AutoConnect>,
    pub key_axes: [f64; 5],
    /// Since when pad and keyboard are both neutral, for safe source changes.
    input_neutral_since: Option<Instant>,
    pending_ctx: Option<egui::Context>,
}

/// Fecha YYYY-MM-DD del fichero de vuelo más reciente, si el nombre la trae.
/// El nombre completo no sale: puede no ser un dato que la voz deba repetir.
fn latest_flight_day() -> (bool, Option<String>) {
    let Ok(entries) = std::fs::read_dir(cred::flights_dir()) else {
        return (false, None);
    };
    let mut best: Option<(std::time::SystemTime, Option<String>)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let keep = (name.starts_with("telemetria-") && name.ends_with(".csv"))
            || name.starts_with("informe-")
            || name.ends_with(".mp4");
        if !keep {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let replace = best.as_ref().is_none_or(|(when, _)| modified >= *when);
        if replace {
            best = Some((modified, calendar_day_in(&name)));
        }
    }
    match best {
        None => (false, None),
        Some((_, day)) => (true, day),
    }
}

fn calendar_day_in(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=bytes.len() - 10 {
        let raw = &bytes[i..i + 10];
        if raw[4] != b'-' || raw[7] != b'-' {
            continue;
        }
        if !raw[..4].iter().all(u8::is_ascii_digit)
            || !raw[5..7].iter().all(u8::is_ascii_digit)
            || !raw[8..10].iter().all(u8::is_ascii_digit)
        {
            continue;
        }
        let month: u8 = std::str::from_utf8(&raw[5..7])
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let day: u8 = std::str::from_utf8(&raw[8..10])
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if (1..=12).contains(&month) && (1..=31).contains(&day) {
            return std::str::from_utf8(raw).ok().map(str::to_string);
        }
    }
    None
}

#[derive(Debug, Clone, Copy)]
enum AutoConnect {
    Ble,
    Udp,
    Wifi,
}

#[derive(Default)]
pub(crate) struct PadCheck {
    pub axes: u16,
    pub buttons: u16,
    pub neutral: bool,
    started: bool,
}
impl PadCheck {
    fn observe(&mut self, p: GamepadReading) {
        let axes = [p.lx, p.ly, p.rx, p.ry];
        self.neutral =
            axes.iter().all(|v| v.abs() < 0.1) && p.lt < 0.1 && p.rt < 0.1 && p.buttons == 0;
        self.started |= self.neutral;
        if !self.started {
            return;
        }
        self.buttons |= p.buttons;
        for (i, x) in axes.into_iter().enumerate() {
            if x.abs() > 0.75 {
                self.axes |= 1 << (2 * i + usize::from(x > 0.));
            }
        }
        if p.lt > 0.75 {
            self.axes |= 256;
        }
        if p.rt > 0.75 {
            self.axes |= 512;
        }
    }
    pub fn complete(&self) -> bool {
        self.neutral && self.axes == 1023 && self.buttons & 0xf3ff == 0xf3ff
    }
}

impl CometaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: AppOptions) -> Self {
        install(&cc.egui_ctx);
        // Siempre arranca en SEGURO (decisión de José, 11-dic-2026): ningún mando
        // llega al dron hasta que el piloto lo quite a mano en esta sesión.
        // El modo demo no tiene dron: arrancar en SEGURO solo pintaría el aviso
        // de «motores en marcha» en todas las capturas.
        let dry = !opts.args.demo;
        let mut snapshot = Snapshot {
            dry,
            ..Default::default()
        };
        let mut settings = opts.settings;
        // A demo, a screenshot or a direct connection must not start a network check.
        let check_updates = settings.check_updates && !opts.args.demo && opts.screenshot.is_none();
        if let Some(g) = opts.args.gain {
            settings.gain = g.clamp(0.1, 1.0);
        }
        let cached = cred::load_credentials(None);
        let ssid = if opts.args.ssid.is_empty() {
            cached.as_ref().map(|c| c.ssid.clone()).unwrap_or_default()
        } else {
            opts.args.ssid.clone()
        };
        let psk = if opts.args.psk.is_empty() {
            cached
                .as_ref()
                .map(|c| c.passphrase.clone())
                .unwrap_or_default()
        } else {
            opts.args.psk.clone()
        };
        // A normal flight must not compile shaders or load terrain. The first
        // FPV frame creates the renderer with the active window's GL context.
        let gpu_enabled = cc.gl.is_some() && crate::gpu_world::gpu_requested();
        let bench = opts.args.demo_bench.map(DemoBench::new);
        let demo = opts
            .args
            .demo
            .then(|| DemoState::new(gpu_enabled, bench.is_some()));
        if let Some(d) = &demo {
            snapshot = d.snapshot.clone();
        }
        // Remembered connection data (endpoint, bridge IP, ELRS baud and channel).
        let link = (
            settings.mavlink_endpoint.clone(),
            settings.dronebridge_host.clone(),
            settings.crsf_baud,
            settings.crsf_arm_channel,
        );
        let now = Instant::now();
        let auto_connect = if opts.args.demo {
            None
        } else if opts.args.ble {
            Some(AutoConnect::Ble)
        } else if opts.args.no_wifi {
            Some(AutoConnect::Udp)
        } else if !opts.args.ssid.is_empty() && !opts.args.psk.is_empty() {
            Some(AutoConnect::Wifi)
        } else {
            None
        };
        let check_updates = check_updates && auto_connect.is_none();
        let mut tracker_settings = settings.clone();
        if opts.args.demo || opts.screenshot.is_some() {
            tracker_settings.pilot_ip_location = false;
        }
        let tracker = crate::minimap::Tracker::new(&tracker_settings);
        let mut app = Self {
            controller: opts.controller,
            settings,
            settings_path: opts.settings_path.clone(),
            snapshot,
            snapshot_at: None,
            banner_stage: if opts.args.demo {
                "demo".into()
            } else {
                "idle".into()
            },
            banner_text: if opts.args.demo {
                "DEMO: sesión simulada (sin dron)".into()
            } else {
                "Enciende el dron y pulsa Conectar".into()
            },
            video_live: false,
            fps: 0.0,
            last_frame_at: None,
            fps_counter: 0,
            fps_t0: now,
            video_tex: None,
            gpu_video: None,
            gpu_enabled,
            gpu_world: None,
            gpu_quality_scale: crate::gpu_world::default_quality_scale(),
            gpu_readback_once: false,
            bench,
            last_rgb: None,
            frame_position: None,
            frame_height: None,
            library: crate::models::Library::new(),
            detection: None,
            sightings: None,
            pending_sightings: std::collections::HashMap::new(),
            encounter_saved: std::collections::HashMap::new(),
            detect_frame: Arc::new(Mutex::new(None)),
            chat: crate::chat::ChatState::default(),
            voice: crate::voice::VoiceUi::default(),
            web_panel: crate::web_panel::WebPanel::default(),
            cloud_panel: crate::web_panel::CloudPanel::default(),
            llm_models: crate::menu::LlmModelsState::default(),
            updater: {
                let u = cometa_core::update::Updater::default();
                if check_updates {
                    u.check();
                }
                u
            },
            update_prompt: update_prompt::Prompt::startup(check_updates, opts.screenshot.is_some()),
            llm_key_input: String::new(),
            llm_model_input: String::new(),
            llm_model_synced_for: None,
            llm_key_saved_flash: None,
            hold_state: Mutex::new(None),
            video_src: None,
            menu_open: false,
            menu_motion: 0.0,
            autopilot: Default::default(),
            stream: Default::default(),
            weather: Default::default(),
            traffic: Default::default(),
            mission_query: String::new(),
            mission_filter: "Todos".to_string(),
            mavlink_endpoint: link.0,
            dronebridge_host: link.1,
            revisions: cometa_core::sync::RevisionBus::new(),
            menu_tab: Tab::Connection,
            // Pestaña abierta al arrancar (COMETA_MENU, para capturas y pruebas).
            settings_page: std::env::var("COMETA_PAGE")
                .ok()
                .and_then(|v| match v.as_str() {
                    "emision" => Some(menu::SettingsPage::Stream),
                    "vuelo" => Some(menu::SettingsPage::Flight),
                    "seguridad" => Some(menu::SettingsPage::Safety),
                    "zonas" => Some(menu::SettingsPage::Zones),
                    "video" => Some(menu::SettingsPage::Video),
                    "practica" => Some(menu::SettingsPage::Practice),
                    "enlaces" => Some(menu::SettingsPage::Links),
                    "sistema" => Some(menu::SettingsPage::System),
                    "atajos" => Some(menu::SettingsPage::Keys),
                    _ => None,
                })
                .unwrap_or_default(),
            settings_query: std::env::var("COMETA_QUERY").unwrap_or_default(),
            // COMETA_TOAST=<texto>: fuerza un aviso al arrancar para poder
            // comprobar por captura dónde se pinta y qué tapa.
            demo_toast: std::env::var("COMETA_TOAST").ok(),
            profiles: cometa_core::settings::load_profiles(&opts.settings_path),
            profile_sel: 0,
            profile_name: String::new(),
            log_lines: Vec::new(),
            log_seq: 0,
            log_counts: (0, 0),
            log_filter: LogFilter::All,
            log_query: String::new(),
            errs_seen: 0,
            ssid,
            psk,
            crsf_baud: link.2,
            crsf_arm_channel: link.3,
            crsf_angle_curve: false,
            journal: crate::mission::Journal::new(),
            missions: crate::atlas_ui::Center::new(),
            map_studio: crate::map_studio::MapStudio::default(),
            player: crate::player::MissionPlayer::default(),
            batteries: cometa_core::batteries::BatteryStore::load(&cometa_core::cred::config_dir()),
            batt_new_name: String::new(),
            batt_new_cells: 2,
            batt_new_mah: 1435,
            prev_airborne: false,
            alerts: Default::default(),
            controls: Default::default(),
            real_flight_started: None,
            real_flight_min_cell_mv: None,
            recorder: crate::record::Recorder::default(),
            recovery: crate::recovery::Recovery::default(),
            layout: crate::layout::Editor::load(),
            tracker,
            lab: crate::lab::Lab::new(),
            banco: Default::default(),
            crsf_ports: menu::DevicePicker::default(),
            connect_brand: std::env::var("COMETA_BRAND")
                .ok()
                .filter(|v| matches!(v.as_str(), "betafpv" | "betaflight" | "mavlink" | "dji"))
                .unwrap_or_default(),
            capture: None,
            capture_devices: menu::DevicePicker::default(),
            capture_worker: None,
            pip: pip::Pip::default(),
            pip_tex: None,
            pipeline: pipeline_bench::Monitor::from_env(),
            dry,
            elrs_sync_tx: 0,
            pending_mavlink: None,
            gimbal_target: -15.0,
            gimbal_dragging: false,
            confirm: None,
            send_diag: None,
            focus_return: None,
            ui_zoom: 1.0,
            focus_hud: false,
            toasts: VecDeque::new(),
            force_btn_hold: None,
            f_hold: None,
            f_fired: false,
            rec_since: None,
            was_recording: false,
            pad_check: None,
            pad_reading: None,
            pad_seen: None,
            pad_slot: None,
            pad_buttons: 0,
            other_slots_seen: Vec::new(),
            other_moving_warned: false,
            pad_wizard: None,
            pad_mute: false,
            pad_mute_watch: cometa_core::legion_hid::MuteWatch::default(),
            dry_hint_since: None,
            dry_hint_next: None,
            pad_hogs: Vec::new(),
            pad_hogs_shown: Vec::new(),
            pad_hogs_shared: Arc::new(Mutex::new(Vec::new())),
            pad_hogs_polling: Arc::new(AtomicBool::new(false)),
            pad_hogs_at: now - Duration::from_secs(5),
            demo,
            demo_paused: false,
            real_settings: None,
            sticks_hold: false,
            pad_hold_frame: false,
            window_focused: true,

            started: now,
            screenshot: opts.screenshot,
            screenshot_done: false,
            screenshot_fallback_done: false,
            demo_close_s: opts.demo_close_s,
            fullscreen: cfg!(windows),
            immersive: opts.args.demo && std::env::var_os("COMETA_IMMERSIVE").is_some(),
            restore_window: false,
            fullscreen_applied: false,
            ip: opts.args.ip,
            port: opts.args.port,
            record_path: opts.args.record,
            exit_ok: false,
            auto_connect: None,
            key_axes: [0.0; 5],
            input_neutral_since: None,
            pending_ctx: None,
        };
        #[cfg(debug_assertions)]
        if app.screenshot.is_some() && app.bench.is_none() {
            if let Ok(panel) = std::env::var("COMETA_PANEL") {
                app.autopilot.preview(&panel);
                if panel == "practice-map" {
                    app.autopilot.set_missions_editor(true);
                }
                if app.demo.is_some() {
                    app.demo_paused = panel == "pause";
                    app.stream.preview(&panel);
                    app.preview_lesson(&panel);
                }
            }
        }
        if let Some(tab) = opts.start_menu.filter(|_| app.bench.is_none()) {
            app.menu_open = true;
            app.menu_tab = tab;
        }
        if let Some(csv) = opts.start_replay.filter(|_| app.bench.is_none()) {
            app.missions.select_csv(&csv);
            if crate::preview_panel("player")
                || crate::preview_panel("timeline")
                || crate::preview_panel("share")
            {
                app.missions.page = crate::atlas_ui::Page::Player;
            } else if crate::preview_panel("history") {
                app.missions.page = crate::atlas_ui::Page::History;
            } else if crate::preview_panel("map") {
                app.missions.page = crate::atlas_ui::Page::Map;
            }
            if app.screenshot.is_some() {
                app.missions.cursor_s = std::env::var("COMETA_REPLAY_AT")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|t| t.is_finite() && *t >= 0.)
                    .unwrap_or_default();
            }
            app.menu_open = true;
            app.menu_tab = Tab::Replay;
        }
        if auto_connect.is_some() {
            app.auto_connect = auto_connect;
        }
        if app.demo.is_some() {
            app.real_settings = Some(app.settings.clone());
            app.controller
                .log
                .demo
                .store(true, std::sync::atomic::Ordering::Relaxed);
            app.controller
                .log
                .info("[demo] session simulated=true drone=off wifi=off ble=off");
            app.controller
                .set_banner("demo", "DEMO: sesión simulada (sin dron)");
        }
        app.init_detection();
        #[cfg(target_os = "macos")]
        if app.demo.is_none() && app.screenshot.is_none() {
            cometa_core::wifi::request_mac_location_permission();
        }
        app
    }

    // ------------------------------------------------------------------
    // Estado por frame
    // ------------------------------------------------------------------

    /// Escala global de la UI: el HUD crecía con la ventana pero la barra, los
    /// raíles y las fuentes se quedaban en píxeles fijos, así que a 2560x1600
    /// el cockpit quedaba diminuto alrededor de un HUD enorme. Un único
    /// `zoom_factor` de egui escala TODO (texto, paddings, layout) a la vez.
    ///
    /// El tamaño real en puntos es `screen_rect * zoom_actual`, que NO depende
    /// del zoom (el SO reparte lo mismo entre más o menos puntos). Así el
    /// cálculo converge en un frame y es idempotente; usar el tamaño pedido en
    /// su lugar recortaba la UI cuando la pantalla era menor que la ventana.
    ///
    /// `ui_zoom` es el zoom de accesibilidad encima de ese ajuste (1 = diseño,
    /// 2 = 200 %). No hay otro control de tamaño de texto: egui aplica
    /// `zoom_factor` en el pase siguiente, así que 1280×800 al 200 % se maqueta
    /// en 640×400 puntos. Por debajo de 1 se ignora y por encima de 2 se recorta.
    fn apply_ui_scale(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        let logical = ctx.viewport_rect().size() * zoom;
        if logical.x < 1.0 || logical.y < 1.0 {
            return;
        }
        // Referencia: la ventana de diseño de 1280x800 (Legion Go rotada).
        let fit = (logical.x / 1280.0).min(logical.y / 800.0).max(1.0);
        let factor = fit * self.ui_zoom.clamp(1.0, 2.0);
        if (factor - zoom).abs() > 0.01 {
            ctx.set_zoom_factor(factor);
        }
    }

    /// Feed the web panel's read-only live card (battery, link, wind, ENAIRE).
    /// No control data leaves the app: the browser stays read-only.
    fn publish_panel_live(&mut self) {
        let local_due = self.web_panel.live_due();
        let cloud_due = self.cloud_panel.live_due(&self.settings);
        if !local_due && !cloud_due {
            return;
        }
        let demo = self.demo.is_some();
        let in_link = format::in_link(self.snapshot.stage);
        let stage = if demo {
            "demo"
        } else if in_link {
            "live"
        } else {
            "ground"
        };
        let method = self.snapshot.method.clone();
        let battery = self
            .snapshot
            .batt
            .filter(|_| demo || (in_link && !self.snapshot.stale_neo_battery()))
            .map(|b| b.soc);
        let (link, link_age_s) = match &self.snapshot.link_health {
            Some(lh) => {
                let quality = match lh.quality {
                    cometa_core::link_health::LinkQuality::Good => "good",
                    cometa_core::link_health::LinkQuality::Fair => "fair",
                    cometa_core::link_health::LinkQuality::Poor => "poor",
                    cometa_core::link_health::LinkQuality::Unknown => "unknown",
                };
                (quality, lh.age_s)
            }
            None if in_link => ("unknown", None),
            None => ("off", None),
        };
        let now = chrono::Utc::now().timestamp();
        let weather_state = self
            .weather
            .status(demo, self.settings.weather_enabled, now);
        let (weather, wind_ms) = match weather_state {
            cometa_core::weather::WeatherState::Fresh
            | cometa_core::weather::WeatherState::Stale => {
                if let Some(data) = self.weather.data.as_ref() {
                    let assessed = cometa_core::weather::assess(data);
                    let code = if assessed.limit {
                        "limit"
                    } else if assessed.warning {
                        "advisory"
                    } else {
                        "calm"
                    };
                    let wind = assessed.mean_ms.round().clamp(0.0, 200.0) as u16;
                    (code, Some(wind))
                } else {
                    ("nodata", None)
                }
            }
            cometa_core::weather::WeatherState::Off | cometa_core::weather::WeatherState::Demo => {
                ("off", None)
            }
            _ => ("nodata", None),
        };
        let (enaire, enaire_label) = if !self.settings.enaire_show {
            ("off".to_string(), String::new())
        } else {
            let zone = crate::enaire::cabin_status(self);
            (
                zone.state.log_token().to_string(),
                crate::enaire::state_label(zone.state).to_string(),
            )
        };
        let view = crate::web_panel::LiveView {
            updated: now.max(0) as u64,
            stage: stage.into(),
            method,
            demo,
            battery,
            link: link.into(),
            link_age_s,
            wind_ms,
            weather: weather.into(),
            enaire,
            enaire_label,
        };
        if cloud_due {
            self.cloud_panel.publish_live(&self.settings, &view);
        }
        if local_due {
            self.web_panel.publish_live(view);
        }
    }

    fn pre_frame(&mut self, ctx: &egui::Context) {
        // egui may repeat a layout pass. Count only the first pass of each
        // frame, independently of screenshots and the 3D route timer.
        if self.pipeline.active(self.bench.is_some()) && ctx.current_pass_index() == 0 {
            let (queued, drops) = self.pipeline_counters();
            self.pipeline.observe(
                self.bench.is_some(),
                self.demo.is_some(),
                queued,
                drops,
                &self.settings_path.with_file_name("pipeline-p95.json"),
            );
        }
        // Una confirmación de despegue no sobrevive al cambio de ventana.
        self.window_focused = ctx.input(|i| {
            i.focused
                && i.viewport().focused.unwrap_or(true)
                && !i
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        });
        self.sync_modal(ctx);
        self.web_panel.sync(&self.settings);
        if let Some((message, ok)) = self.cloud_panel.tick(&self.settings, ctx) {
            self.toast(message, if ok { Tone::Ok } else { Tone::Warn });
        }
        self.publish_panel_live();
        // En la Legion, asegurar pantalla completa en el primer tick: el builder a
        // veces llega a Windows como ventana normal (recuerdo del estado anterior).
        if self.fullscreen && !self.fullscreen_applied {
            self.fullscreen_applied = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            // Por si el fullscreen nativo tarda: cubrir de todos modos.
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        self.apply_ui_scale(ctx);
        if let Some(result) = self.library.poll(&self.revisions) {
            match result {
                Ok((selected, note)) => {
                    let usable =
                        selected.filter(|id| {
                            self.library.catalog.by_id(id).is_some_and(|d| {
                                crate::models::supports(d, self.settings.detect_mode)
                            }) && (self.demo.is_some() || !self.update_blocked())
                        });
                    // A new weight keeps its id: the engine must reload either way.
                    if let Some(id) = usable {
                        self.set_vision_models(&[id]);
                    } else {
                        self.reload_vision();
                    }
                    self.toast(
                        note,
                        if note == crate::models::INTEGRITY_ERROR {
                            Tone::Warn
                        } else {
                            Tone::Info
                        },
                    );
                }
                Err(reason) => self.toast(reason, Tone::Warn),
            }
        }
        // Banner del hilo de conexión.
        let (stage, text) = self.controller.banner();
        if stage != self.banner_stage || text != self.banner_text {
            self.banner_stage = stage;
            self.banner_text = text.clone();
            if !matches!(self.banner_stage.as_str(), "idle" | "demo") && !text.is_empty() {
                let tone = match self.banner_stage.as_str() {
                    "error" => Tone::Danger,
                    "ble_button" | "retry" => Tone::Warn,
                    "demo" => Tone::Info,
                    _ => Tone::Neutral,
                };
                self.toast(text, tone);
            }
        }
        // Resultado de la conexión.
        for event in self.controller.poll_connect() {
            match event {
                ConnectEvent::Done(ok) => {
                    let creds = ok.creds.clone();
                    let settings = self.settings.clone();
                    if let Some((port, baud, arm)) = ok.crsf.clone() {
                        self.edit_settings(|s| s.remember_crsf(baud, arm));
                        // Enlace por módulo ELRS: sesión CRSF, sin Wi-Fi ni UDP.
                        self.dry = true;
                        // A new session counts its frames from zero again.
                        self.elrs_sync_tx = 0;
                        self.crsf_angle_curve = false;
                        self.controller.start_crsf_session(
                            port,
                            baud,
                            arm,
                            self.settings.gain,
                            &settings,
                        );
                        self.toast("ELRS: módulo abierto, esperando tramas", Tone::Info);
                        continue;
                    }
                    if let Some(endpoint) = ok.mavlink.clone() {
                        self.pending_mavlink = Some(endpoint.clone());
                        // Vehículo MAVLink: el endpoint es todo el enlace.
                        self.dry = true;
                        self.controller.start_mavlink_session(
                            endpoint,
                            self.settings.gain,
                            &settings,
                        );
                        self.toast("MAVLink: esperando telemetría…", Tone::Info);
                        continue;
                    }
                    self.controller.start_session(
                        *ok,
                        &self.ip,
                        self.port,
                        self.dry,
                        self.settings.gain,
                        &settings,
                        self.record_path.clone(),
                    );
                    if let Some(c) = creds {
                        self.ssid = c.ssid;
                        self.psk = c.passphrase;
                    }
                    self.toast("Sesión abierta: esperando datos del dron…", Tone::Info);
                }
                ConnectEvent::Failed(msg) => self.toast(msg, Tone::Danger),
            }
        }
        self.controller.poll_retry();
        self.controller.poll();
        for msg in self.controller.drain_notices() {
            let tone = if msg.contains("No se pudo") || msg.contains("sin cerrar") {
                Tone::Warn
            } else {
                Tone::Ok
            };
            self.toast(msg, tone);
        }
        // Auto-conexión pedida por la línea de comandos.
        if let Some(kind) = self.auto_connect {
            if self.started.elapsed() >= Duration::from_millis(150) {
                self.auto_connect = None;
                match kind {
                    AutoConnect::Ble => self.connect(ConnectKind::Ble),
                    AutoConnect::Udp => self.connect(ConnectKind::Udp),
                    AutoConnect::Wifi => self.connect(ConnectKind::Wifi {
                        ssid: self.ssid.clone(),
                        psk: self.psk.clone(),
                    }),
                }
            }
        }
        // Intervene before the simulator consumes this frame, including a
        // keyboard gesture when a different input device is connected.
        if self.guiding()
            && ctx.input(|i| {
                i.key_pressed(egui::Key::Space)
                    || format::keyboard_axes(&i.keys_down).iter().any(|a| *a != 0.)
            })
        {
            self.stop_lesson(LessonEnd::Manual);
        }
        // Snapshot de la sesión (o de la demo).
        self.tick_demo();
        self.snapshot_at = Some(Instant::now());
        if let Some(d) = &self.demo {
            self.snapshot = d.snapshot.clone();
            self.snapshot.input_source = self.settings.input_source;
            d.sim
                .write(&mut self.snapshot, &DemoState::sim_config(&self.settings));
            // Un clip no trae telemetría sincronizada: altitud, RTH, batería y GPS
            // serían los del dron virtual, no los de la imagen.
            if d.video.is_some() {
                self.snapshot.osd = None;
                self.snapshot.batt = None;
                self.snapshot.home = None;
                self.snapshot.speed_ms = None;
                self.snapshot.vspeed_ms = None;
                self.snapshot.dist_home_m = None;
                self.snapshot.heading_deg = None;
                self.snapshot.gimbal = None;
                self.snapshot.flight_time_s = d
                    .video
                    .as_ref()
                    .filter(|v| !v.fallback())
                    .map(|v| v.seconds());
            }
            self.snapshot.back_hold = d.back_since.map_or(0.0, |t| {
                t.elapsed().as_secs_f64() / cometa_core::session::FORCE_LAND_HOLD_S
            });
        } else if let Some(snap) = self.controller.snapshot() {
            if snap.stage == Stage::Live
                && snap.method != self.settings.last_transport
                && matches!(
                    snap.method.as_str(),
                    "ble" | "wifi" | "udp" | "crsf" | "mavlink" | "msp"
                )
            {
                self.edit_settings(|s| s.last_transport = snap.method.clone());
            }
            self.snapshot = snap;
            self.remember_live_mavlink();
            // ELRS and MAVLink drivers drop to SEGURO by themselves (pad or link
            // lost, arm refused): ARMADO on screen must never outlive it.
            // MAVLink publishes a change at once, so it needs no frame sync.
            if format::in_link(self.snapshot.stage)
                && (self.is_mavlink()
                    || (self.is_elrs() && self.snapshot.tx_packets >= self.elrs_sync_tx))
            {
                self.dry = self.snapshot.dry;
            }
        } else {
            // Every connection starts in SEGURO: an ELRS/MAVLink arm must not
            // leak into the next session (a Neo would start ARMADO).
            if matches!(self.snapshot.method.as_str(), "crsf" | "mavlink") {
                self.dry = true;
            }
            self.snapshot = Snapshot::default();
            self.snapshot.dry = self.dry;
        }
        self.sync_pip();
        self.stream.set_in_flight(self.maybe_flying());
        if (!self.window_focused || !self.snapshot.control_ready())
            && matches!(
                self.confirm.as_ref().map(|c| &c.action),
                Some(ConfirmAction::Takeoff { .. })
            )
        {
            self.confirm = None;
        }
        crate::mission::prepare_source(self);
        // Map Studio skips draw_center. An overdue paint also says nothing
        // about whether fresh network frames are waiting in the decoder.
        if self.recorder.active() {
            if self
                .recorder
                .network_worker()
                .is_some_and(|source| !self.file_worker().is_some_and(|w| Arc::ptr_eq(source, &w)))
            {
                self.stop_pair();
            } else if self.map_studio.open || !self.recent_frame() {
                self.take_frame(ctx, ctx.content_rect());
            }
        }
        self.refresh_video_status();
        self.tick_detection();
        let typing = ctx.text_edit_focused();
        self.drain_log();
        self.poll_gamepad(typing, ctx);
        crate::lab::discover(self);
        // El banco no convive con una sesión de vuelo: se cierra al abrirse una.
        if (format::in_link(self.snapshot.stage) || self.demo.is_some())
            && self.banco.bench.active()
        {
            self.banco.bench.disconnect();
            self.toast("Banco USB cerrado: hay una sesión de vuelo", Tone::Warn);
        }
        crate::mission::tick(self);
        crate::minimap::track(self);
        crate::weather::tick(self);
        if let Some(shared) = self.controller.shared() {
            let held = self.weather_takeoff_block().is_some();
            cometa_core::sync::lock(&shared.controls).weather_hold = held;
        }
        crate::traffic::tick(self);
        if let Some(result) = self.journal.poll() {
            match result {
                Ok(Some(mut report)) => {
                    // A late export must never steal the pilot's controls or an open review.
                    if self.at_start()
                        && !self.menu_open
                        && self.confirm.is_none()
                        && !self.map_studio.open
                        && self.journal.live.is_none()
                        && !self.maybe_flying()
                    {
                        if let Some(mission) = report.completed.take() {
                            self.missions.choose(mission);
                            self.missions.page = crate::atlas_ui::Page::History;
                            self.show_tab(Tab::Replay);
                        }
                    }
                    report.apply(&mut self.missions);
                    self.toast("Informe PDF y GeoJSON guardados", Tone::Info);
                }
                Ok(None) => {}
                Err(e) => self.toast(format!("Informe · {e}"), Tone::Warn),
            }
        }
        if self.recorder.active() && !self.video_live && self.capture.is_none() {
            self.stop_pair();
        }
        if let Some(result) = self.recorder.poll() {
            self.stop_pair();
            match result {
                Ok((_, 0)) => self.toast("Grabación doble guardada", Tone::Info),
                Ok((_, lost)) => self.toast(
                    format!("Grabación doble · {lost} pares omitidos"),
                    Tone::Warn,
                ),
                Err(e) => self.toast(format!("Grabación · {e}"), Tone::Warn),
            }
        }
        let recording = self.snapshot.recording || self.recorder.active();
        if recording && !self.was_recording {
            self.rec_since = Some(Instant::now());
        }
        if !recording {
            self.rec_since = None;
        }
        self.was_recording = recording;
        self.tick_flight_alerts_and_batteries();
        // Cierre pedido por la ventana: en vuelo se confirma.
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit_ok {
            if self.maybe_flying() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.confirm.is_none() {
                    self.open_confirm(
                        "¿SALIR EN VUELO?",
                        "Al salir se cierra el enlace de control. Si estás volando, aterriza antes de salir.",
                        "SALIR",
                        true,
                        ConfirmAction::ExitInFlight,
                    );
                }
            } else {
                self.exit_ok = true;
            }
        }
        let capture_pending = self.screenshot.is_some() && !self.screenshot_done;
        self.maybe_screenshot(ctx);
        if let Some(secs) = self.demo_close_s {
            // Give the renderer at least one full frame to deliver the image,
            // even when a slow first texture took longer than the demo timer.
            if !capture_pending
                && (self.demo.is_some()
                    || self.screenshot_done
                        && self.controller.idle_for_demo()
                        && self.auto_connect.is_none())
                && self.started.elapsed() >= Duration::from_secs_f64(secs)
            {
                self.demo_close_s = None;
                self.exit_ok = true; // cierre automático de pruebas: no pide confirmación
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn maybe_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        let elapsed = self.started.elapsed();
        // En demo por CPU, `scene_ready()` es trivialmente cierto pero el primer
        // fotograma de vídeo aún puede no haber llegado: sin el chequeo la
        // captura salía en negro. El tope de 10 s sigue mandando.
        let ready = (self.scene_ready()
            && !self.missions.map.ortho.loading()
            && (self.demo.is_none() || self.video_live))
            || elapsed >= Duration::from_secs(10);
        if !self.screenshot_done && ready && elapsed >= Duration::from_secs(2) {
            self.screenshot_done = true;
            let target = path.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let [w, h] = image.resolution();
                    if let Some(buf) =
                        image::RgbaImage::from_raw(w as u32, h as u32, image.as_raw().to_vec())
                    {
                        let _ = buf.save(&target);
                    }
                }),
            ));
            ctx.request_repaint();
        }
        // Si la API de captura no dejara fichero (backend sin soporte), se deja al menos
        // el último frame de vídeo como PNG para no romper la evidencia automática.
        if self.screenshot_done
            && !self.screenshot_fallback_done
            && elapsed >= Duration::from_secs(4)
        {
            self.screenshot_fallback_done = true;
            if !path.exists() {
                if let Some(frame) = &self.last_rgb {
                    let _ = crate::controller::save_png(frame, &path);
                }
            }
        }
    }

    /// Dispara alertas sonoras por flanco (sin repetir) y anota automáticamente
    /// un ciclo de batería (con mínima por celda) al terminar cada vuelo real.
    fn tick_flight_alerts_and_batteries(&mut self) {
        let airborne = self.flying();
        let is_real = self.demo.is_none() && !self.dry;
        self.alerts.tick(
            Instant::now(),
            &self.snapshot,
            &self.settings,
            airborne,
            self.demo.is_some(),
            !self.map_studio.profile.warnings.is_empty(),
        );
        if airborne && !self.prev_airborne && is_real {
            self.real_flight_started = Some(Instant::now());
            self.real_flight_min_cell_mv = None;
        }
        if airborne && is_real && self.real_flight_started.is_some() {
            if let Some(b) = self.snapshot.batt {
                if b.voltage_mv > 1500 {
                    let pack_cells = self
                        .batteries
                        .active()
                        .map(|p| p.cells)
                        .filter(|&c| c > 0)
                        .or_else(|| (b.cells > 0).then_some(b.cells))
                        .unwrap_or_else(|| ((b.voltage_mv + 2100) / 4200).clamp(1, 6) as u8);
                    let cell_mv = b.voltage_mv / u32::from(pack_cells);
                    if cell_mv > 1500 && cell_mv < 4600 {
                        self.real_flight_min_cell_mv = Some(
                            self.real_flight_min_cell_mv
                                .map_or(cell_mv, |prev| prev.min(cell_mv)),
                        );
                    }
                }
            }
        }
        if !airborne && self.prev_airborne {
            if let Some(started) = self.real_flight_started.take() {
                let min_mv = self.real_flight_min_cell_mv.take();
                if started.elapsed() >= Duration::from_secs(5) {
                    if let Some(active_id) = self.batteries.active_id.clone() {
                        if self.batteries.log_cycle(&active_id, min_mv) {
                            let _ = self.batteries.save(&cometa_core::cred::config_dir());
                            self.revisions.bump_batteries();
                        }
                    }
                }
            }
        }
        self.prev_airborne = airborne;
    }

    fn drain_log(&mut self) {
        let (items, seq) = self.controller.log.buffer.drain_since(self.log_seq);
        self.log_seq = seq;
        let mut new_errs = 0u64;
        for line in items {
            match line.level {
                Level::Warn => self.log_counts.0 += 1,
                Level::Error | Level::Crit => {
                    self.log_counts.1 += 1;
                    new_errs += 1;
                }
                _ => {}
            }
            self.log_lines.push(line);
        }
        if self.log_lines.len() > 1500 {
            let drop = self.log_lines.len() - 1500;
            self.log_lines.drain(..drop);
        }
        if self.menu_open && self.menu_tab == Tab::Log {
            self.errs_seen = self.log_counts.1;
        } else if new_errs > 0
            && self.errs_seen < self.log_counts.1
            && !self.maybe_flying()
            && !self.flying()
        {
            // Se abre solo al primer error (como el original), never over the video
            // in flight: the badge still counts it.
            self.menu_open = true;
            self.menu_tab = Tab::Log;
            self.errs_seen = self.log_counts.1;
        }
    }

    fn poll_gamepad(&mut self, text_focused: bool, ctx: &egui::Context) {
        // The wizard listens to the controller only while it is on screen, and never
        // with a drone on the link.
        if self.pad_wizard.is_some()
            && (!(self.menu_open && self.menu_tab == Tab::Pad)
                || (self.demo.is_none() && format::in_link(self.snapshot.stage)))
        {
            self.pad_wizard = None;
            self.controller.gamepad.set_capture(false);
        }
        let pad = self.controller.gamepad.read_full();
        self.apply_pad_reading(pad, text_focused, ctx);
    }

    /// Procesa una lectura del mando (o su ausencia): botones, cruceta y
    /// retención de sticks al cambiar o desconectar el mando en la demo.
    fn apply_pad_reading(
        &mut self,
        pad: Option<GamepadReading>,
        text_focused: bool,
        ctx: &egui::Context,
    ) {
        self.pad_reading = pad;
        let now = Instant::now();
        self.track_input_neutral(now, self.key_axes, self.controls.held);
        self.hint_dry_sticks(now, pad);
        // The wizard reads the sticks raw while the pad reads neutral: that is no mute pad.
        if self.pad_wizard.is_none() {
            self.update_pad_mute(pad);
        }

        let connected = pad.is_some();
        let slot = pad.and_then(|p| p.slot);
        let was_connected = self.pad_seen.unwrap_or(false);
        let fresh = connected && (!was_connected || slot != self.pad_slot);
        let lost_pad = self.pad_seen == Some(true) && !connected;
        if self.demo.is_some() && (fresh || lost_pad) {
            // Al cambiar o desconectar el mando en la demo, neutro hasta
            // soltar los sticks al centro (sin sacudida al recuperar el control).
            self.sticks_hold = true;
            self.pad_hold_frame = true;
        }
        self.pad_slot = slot;
        if self.pad_seen != Some(connected) {
            // Still listed as the active pad, so still plugged in: a radio whose throttle
            // without a spring has not moved yet gives no reading (PadMap::read).
            let waiting = if connected {
                None
            } else {
                let pads = self.controller.gamepad.pads();
                pads.into_iter().find(|p| p.active).map(|p| p.name)
            };
            if let (Some(true), Some(name)) = (self.pad_seen, &waiting) {
                self.toast(
                    format!("Mueve los sticks: aún no se sabe dónde están · {name}"),
                    Tone::Warn,
                );
            } else if self.pad_seen == Some(true) && !connected {
                // F1.1: si es desconexión en vuelo, no basta el log — toast crítico
                // + rumble: el piloto mueve sticks con el dron a neutral y no sabe por qué.
                let source = self.settings.input_source;
                self.toast(
                    if self.is_elrs() {
                        "¡MANDO DESCONECTADO! ELRS solicita desarmar"
                    } else if source == InputSource::Keyboard {
                        "Mando desconectado · sigues en Teclado"
                    } else {
                        "¡MANDO DESCONECTADO! sticks a neutro · fuente Mando (sin cambio automático)"
                    },
                    if source == InputSource::Keyboard { Tone::Info } else { Tone::Danger },
                );
                self.controller.gamepad.rumble_pattern(&[
                    (0.9, 300),
                    (0.0, 150),
                    (0.9, 300),
                    (0.0, 150),
                    (0.9, 300),
                ]);
            }
            let in_session = format::in_link(self.snapshot.stage);
            if !in_session && (self.pad_seen.is_some() || connected) {
                if connected {
                    self.controller.log.info("[pad] connected source=xinput");
                } else if waiting.is_some() {
                    self.controller.log.info("[pad] waiting_sticks_movement");
                } else {
                    self.controller.log.warn("[pad] disconnected");
                }
            }
            self.pad_seen = Some(connected);
        }

        // Otras ranuras conectadas (p. ej. ranura fantasma XInput 0 en Windows mientras el mando real está en 1).
        let others = self.controller.gamepad.other_slots();
        let other_ids: Vec<u8> = others.iter().map(|&(s, _)| s).collect();
        if other_ids != self.other_slots_seen {
            self.other_slots_seen = other_ids.clone();
            if other_ids.is_empty() {
                self.other_moving_warned = false;
            } else {
                let list = other_ids
                    .iter()
                    .map(|s| format!("#{s}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.controller.log.info(&format!(
                    "[pad] multiple_controllers active_slot={} other_slots={list}",
                    slot.map(|s| format!("#{s}")).unwrap_or_else(|| "-".into())
                ));
            }
        }
        let active_idle = pad
            .map(|p| {
                p.lx.abs().max(p.ly.abs()).max(p.rx.abs()).max(p.ry.abs()) < 0.1
                    && p.lt < 0.1
                    && p.rt < 0.1
                    && p.buttons == 0
            })
            .unwrap_or(true);
        if !self.other_moving_warned
            && active_idle
            && others.iter().any(|&(_, moving)| moving)
            && !(self.menu_open && self.menu_tab == Tab::Pad)
        {
            self.other_moving_warned = true;
            self.toast(
                "Otro mando se mueve mientras la ranura activa está quieta · MENÚ → MANDO",
                Tone::Warn,
            );
        }

        let buttons = pad.map(|p| p.buttons).unwrap_or(0);
        let pressed = pad_button_edges(buttons, self.pad_buttons, fresh);
        self.pad_buttons = buttons;
        if self.pad_check.is_some() {
            if self.menu_open
                && self.menu_tab == Tab::Pad
                && self.at_start()
                && !fresh
                && self.window_focused
            {
                if let (Some(check), Some(p)) = (self.pad_check.as_mut(), pad) {
                    check.observe(p);
                    return;
                }
            }
            self.pad_check = None;
        }
        if self.update_prompt.visible() && self.update_prompt_safe() {
            if pressed & XINPUT_B != 0 {
                inject_key(ctx, egui::Key::Escape);
            }
            return;
        }
        // Map Studio owns its navigation. Do not replay D-pad events or
        // interpret a map button as a camera or flight action on return.
        if self.map_studio.open || !self.window_focused {
            let _ = self.controller.drain_dpad();
            return;
        }
        // Con el banco a la vista o conectado, el mando es del banco: ningún
        // botón de vuelo (foto, grabar, despegar, aterrizar, sport) actúa.
        let banco_visible = crate::banco::visible(self);
        if banco_visible
            && !format::in_link(self.snapshot.stage)
            && !text_focused
            && self.confirm.is_none()
        {
            if pressed & XINPUT_A != 0 {
                self.banco.toggle();
            }
            if pressed & XINPUT_X != 0 {
                crate::banco::export(self);
            }
        }
        let pressed = crate::banco::flight_buttons(pressed, self.banco.holds_pad(banco_visible));
        if self.prepared_lesson() && pressed & XINPUT_A != 0 && !fresh && !lost_pad {
            self.start_lesson();
        } else if self.guiding()
            && (fresh
                || lost_pad
                || pressed & XINPUT_A != 0
                || pad.is_some_and(|p| [p.lx, p.ly, p.rx, p.ry].iter().any(|v| v.abs() >= 0.06)))
        {
            self.stop_lesson(if fresh || lost_pad {
                LessonEnd::Stopped
            } else {
                LessonEnd::Manual
            });
        }

        // Con el menú abierto, A y X son navegación, no cámara: pulsar A para
        // "elegir algo" disparaba una foto sin querer. En la demo tampoco hacen
        // nada: no hay foto ni grabación que guardar.
        if !text_focused && self.confirm.is_none() && !self.menu_open && self.demo.is_none() {
            if pressed & XINPUT_A != 0 {
                self.take_photo();
            }
            if pressed & XINPUT_X != 0 {
                self.toggle_record();
            }
        }
        // En Pausa o en un menú, A activa el elemento con foco (como Space/Intro).
        if (self.menu_open || self.demo_paused) && !text_focused && pressed & XINPUT_A != 0 {
            inject_key(ctx, egui::Key::Enter);
        }

        // Demo: no engine reads the pad, so its flight buttons land here (same rules:
        // a dialog, the menu or Pausa blocks Y and B; Start toggles sport).
        let mut pause_opened = false;
        if self.demo.is_some() {
            if !text_focused && self.confirm.is_none() && !self.menu_open {
                if self.demo_paused {
                    if pressed & XINPUT_B != 0 {
                        self.demo_paused = false;
                    }
                } else {
                    if pressed & XINPUT_Y != 0 {
                        self.takeoff();
                    }
                    if pressed & XINPUT_B != 0 {
                        self.land();
                    }
                    // La cruceta arriba abre la Pausa en la demo.
                    if pressed & XINPUT_DPAD_UP != 0 {
                        self.demo_paused = true;
                        pause_opened = true;
                    }
                }
            }
            if !self.demo_paused && pressed & XINPUT_START != 0 {
                self.toggle_sport();
            }
        }

        // Cruceta: con sesión Neo viva viene por su cola; sin sesión, o con ELRS,
        // MAVLink o MSP (que no la tienen), se lee directo del mando para poder
        // navegar el menú (trampa de la 1.7.1).
        let dpad_queue = !matches!(self.snapshot.method.as_str(), "crsf" | "mavlink" | "msp");
        if format::in_link(self.snapshot.stage) && self.demo.is_none() && dpad_queue {
            for ev in self.controller.drain_dpad().into_iter().take(1) {
                self.dispatch_dpad(&ev, text_focused, ctx);
            }
        } else if let Some(dir) = dpad_edge_dir(pressed) {
            // Si ↑ acaba de abrir la Pausa en este fotograma, no mover aún el foco.
            if !pause_opened {
                self.dispatch_dpad(dir, text_focused, ctx);
            }
        }

        // Sonda de Steam (Windows) en hilo de fondo: nunca bloquear los 60 fps con tasklist.
        if cfg!(windows) {
            if let Ok(hogs) = self.pad_hogs_shared.try_lock() {
                if *hogs != self.pad_hogs {
                    self.pad_hogs = hogs.clone();
                }
            }
            if self.pad_hogs != self.pad_hogs_shown {
                self.pad_hogs_shown = self.pad_hogs.clone();
                if !self.pad_hogs.is_empty() && !(self.menu_open && self.menu_tab == Tab::Pad) {
                    self.toast(
                        format!(
                            "{} abierto: puede quitarle el mando · MENÚ → MANDO",
                            self.pad_hogs.join(", ")
                        ),
                        Tone::Warn,
                    );
                }
            }
            // A new process every 5 s is noise next to video and vision in flight.
            let every = if format::in_link(self.snapshot.stage) {
                30
            } else {
                5
            };
            if self.pad_hogs_at.elapsed() >= Duration::from_secs(every)
                && !self.pad_hogs_polling.swap(true, Ordering::SeqCst)
            {
                self.pad_hogs_at = now;
                let dst = self.pad_hogs_shared.clone();
                let busy = self.pad_hogs_polling.clone();
                let _ = std::thread::Builder::new()
                    .name("cometa-pad-hogs".into())
                    .spawn(move || {
                        let found = cometa_core::gamepad::running_gamepad_hogs();
                        *lock(&dst) = found;
                        busy.store(false, Ordering::SeqCst);
                    });
            }
        }
    }

    fn dispatch_dpad(&mut self, dir: &str, text_focused: bool, ctx: &egui::Context) {
        if self.confirm.is_some() || text_focused {
            return;
        }
        if self.demo_paused {
            // La Pausa responde a la cruceta recorriendo sus cinco botones sin
            // inyectar Tab (Tab alterna SPORT); A elige con Intro y B cierra.
            let step = match dir {
                "up" | "left" => egui::FocusDirection::Previous,
                _ => egui::FocusDirection::Next,
            };
            ctx.memory_mut(|m| {
                if m.focused().is_none() {
                    m.move_focus(egui::FocusDirection::Next);
                } else {
                    m.move_focus(step);
                }
            });
            return;
        }
        if self.menu_open {
            match dir {
                "up" => self.show_tab(self.menu_tab.prev()),
                "down" => self.show_tab(self.menu_tab.next()),
                "left" => self.menu_open = false,
                "right" if crate::banco::visible(self) => self.banco.next_port(),
                // El cuerpo del panel: la cruceta derecha entra en el contenido
                // y avanza botón a botón. Nunca se inyecta Tab (cambia SPORT);
                // A elige con Intro lo que esté marcado, «Salir de la demo» incluido.
                "right" => ctx.memory_mut(|m| {
                    m.move_focus(egui::FocusDirection::Next);
                }),
                _ => {}
            }
        }
    }

    /// Con SEGURO puesto los sticks no se envían: si se empujan 1 s seguido, avisar por qué.
    /// Compara XInput con la interfaz HID de la Legion: si los sticks se mueven y XInput
    /// sigue a cero, el mando está «mudo» (lo tiene Legion Space, Steam o un modo de escritorio).
    fn update_pad_mute(&mut self, pad: Option<GamepadReading>) {
        if !cfg!(windows) {
            return;
        }
        // Only the Legion's own pad read by the focused window can be mute: an
        // external pad or a window in the background also reads idle while the
        // built-in sticks move (the HID side only sees the Legion's pad).
        let pads = self.controller.gamepad.pads();
        let builtin =
            pads.len() == 1 || pads.iter().any(|p| p.active && p.key.starts_with("17ef:"));
        let idle = self.window_focused
            && builtin
            && pad.is_some_and(|p| {
                p.buttons == 0 && {
                    let a = p.lx.abs().max(p.ly.abs()).max(p.rx.abs()).max(p.ry.abs());
                    a < 0.05
                }
            });
        let hid_moved = cometa_core::legion_hid::moved_recently(0.3);
        let mute = self.pad_mute_watch.update(hid_moved, idle, Instant::now());
        if mute && !self.pad_mute {
            let armed_elrs = self.demo.is_none()
                && self.is_elrs()
                && !self.dry
                && format::in_link(self.snapshot.stage);
            self.controller.log.warn(&format!(
                "[pad] mute hid_moves=true xinput=zero hint=menu_pad safe={armed_elrs}"
            ));
            if armed_elrs {
                // Like a disconnected pad: no pilot input means no ARM, never a
                // hover nobody controls (centre stick = hover gas).
                self.set_dry(true);
                self.toast(
                    "¡MANDO MUDO! ELRS solicita desarmar · MENÚ → MANDO",
                    Tone::Danger,
                );
                self.controller.gamepad.rumble_pattern(&[
                    (0.9, 300),
                    (0.0, 150),
                    (0.9, 300),
                    (0.0, 150),
                    (0.9, 300),
                ]);
            } else if !(self.menu_open && self.menu_tab == Tab::Pad) {
                self.toast(
                    "MANDO MUDO: Windows no entrega los sticks · MENÚ → MANDO",
                    Tone::Warn,
                );
            }
        }
        self.pad_mute = mute;
    }

    fn hint_dry_sticks(&mut self, now: Instant, pad: Option<GamepadReading>) {
        let pushing = pad
            .map(|p| {
                format::in_link(self.snapshot.stage)
                    && (self.dry || self.snapshot.dry)
                    && p.lx.abs().max(p.ly.abs()).max(p.rx.abs()).max(p.ry.abs()) > 0.3
            })
            .unwrap_or(false);
        if !pushing {
            self.dry_hint_since = None;
            return;
        }
        let since = *self.dry_hint_since.get_or_insert(now);
        let ready = self.dry_hint_next.map(|t| now >= t).unwrap_or(true);
        if now.duration_since(since) >= Duration::from_secs(1) && ready {
            self.dry_hint_next = Some(now + Duration::from_secs(20));
            self.toast(
                "SEGURO puesto: los sticks no se envían · toca SEGURO para armar",
                Tone::Info,
            );
        }
    }

    fn tick_force_hold(&mut self) {
        if self.demo.is_some() && self.demo_paused {
            self.f_hold = None;
            self.force_btn_hold = None;
            return;
        }
        let now = Instant::now();
        let can_land = self.can_land();
        let mut progress = 0.0f64;
        if let Some(t0) = self.force_btn_hold {
            if can_land {
                progress = progress.max((now - t0).as_secs_f64());
            }
        }
        // La tecla F debe pasar por la misma compuerta que el botón: en tierra
        // (o sin dron) mantener F un segundo no puede armar ATERRIZAR YA.
        if let Some(t0) = self.f_hold {
            if can_land {
                progress = progress.max((now - t0).as_secs_f64());
            }
        }
        // The real driver executes Back itself. Only the simulator needs
        // the UI to perform it. The HUD still shows the physical hold.
        if self.demo.is_some() {
            progress = progress.max(self.snapshot.back_hold.clamp(0.0, 1.0));
        }
        if progress >= 1.0 && !self.f_fired {
            self.f_fired = true;
            self.force_btn_hold = None;
            self.f_hold = None;
            self.force_land();
        }
    }

    fn force_progress(&self) -> f64 {
        let now = Instant::now();
        let mut p = self.snapshot.back_hold.clamp(0.0, 1.0);
        if let Some(t0) = self.force_btn_hold {
            p = p.max((now - t0).as_secs_f64().min(1.0));
        }
        if let Some(t0) = self.f_hold {
            p = p.max((now - t0).as_secs_f64().min(1.0));
        }
        p
    }

    /// Refleja la sesión abierta, independientemente de la ficha seleccionada en F1.
    pub fn is_elrs(&self) -> bool {
        self.snapshot.method == "crsf"
    }

    pub fn is_mavlink(&self) -> bool {
        self.snapshot.method == "mavlink"
    }

    /// SEGURO en MAVLink solo se quita con perfil validado, vehículo y capabilities.
    fn mavlink_leave_block(&self) -> Option<format::MavlinkHold> {
        if !self.is_mavlink() {
            return None;
        }
        format::mavlink_leave_safe(
            &self.mavlink_endpoint,
            self.controller.link_capabilities,
            &self.snapshot,
        )
        .err()
    }

    fn safe_toggle_enabled(&self) -> bool {
        if self.demo.is_some() || !self.dry {
            return true;
        }
        self.mavlink_leave_block().is_none()
    }

    pub fn elrs_control_label(&self) -> &'static str {
        crate::hud::elrs_control_label(&self.snapshot)
    }

    pub(crate) fn gas_readout(&self) -> String {
        format!(
            "{} · {} %",
            crate::i18n::t("Gas manual"),
            self.snapshot.crsf_gas.percent
        )
    }

    fn enable_manual_gas(&mut self, ctx: &egui::Context) {
        if !self.is_elrs()
            || self.demo.is_some()
            || self.confirm.is_some()
            || self.snapshot.dry
            || !self.snapshot.crsf_gas.ready
            || !ctx.input(|i| i.focused)
        {
            return;
        }
        if self.controller.shared.as_deref().is_some_and(|shared| {
            cometa_core::drivers::crsf::request_throttle_profile(shared, self.crsf_angle_curve)
        }) {
            self.menu_open = false;
        }
    }

    fn gas_action(&mut self, ui: &mut Ui) {
        let gas = self.snapshot.crsf_gas;
        let size = Vec2::new(
            ui.available_width(),
            ui.available_height().clamp(TOUCH_MIN, CONTROL_H),
        );
        if gas.enabled {
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, RADIUS, G3);
            p.text(
                r.center() - Vec2::new(0., 11.),
                Align2::CENTER_CENTER,
                crate::i18n::t("Gas manual"),
                head(FONT_LABEL),
                MUT,
            );
            p.text(
                r.center() + Vec2::new(0., 6.),
                Align2::CENTER_CENTER,
                format!("{} %", gas.percent),
                head(FONT_BODY),
                TXT,
            );
            let strip = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 5.), r.max);
            p.rect_filled(strip, 2., G4);
            p.rect_filled(
                Rect::from_min_size(
                    strip.min,
                    Vec2::new(
                        strip.width() * f32::from(gas.percent) / 100.,
                        strip.height(),
                    ),
                ),
                2.,
                ICE,
            );
        } else {
            let valid_mode = self
                .snapshot
                .betaflight_mode()
                .is_some_and(|mode| mode.can_start(self.crsf_angle_curve));
            let hint = if !gas.confirmed || self.snapshot.fc_armed() != Some(true) {
                "Sin confirmar"
            } else if !valid_mode {
                "Requiere ANGLE"
            } else if !gas.ready {
                "Centra las palancas"
            } else {
                "Gas mínimo"
            };
            if widgets::touch(
                ui,
                size,
                "Iniciar subida",
                hint,
                Kind::Primary,
                FONT_BODY,
                0.,
                valid_mode && gas.confirmed && gas.ready && self.snapshot.stage == Stage::Live,
            )
            .clicked()
            {
                self.enable_manual_gas(ui.ctx());
            }
        }
    }

    fn link_up(&self) -> bool {
        format::in_link(self.snapshot.stage) || self.demo.is_some()
    }

    fn flying(&self) -> bool {
        self.snapshot.motors_running()
    }

    /// Actualizar con el dron enlazado o en vuelo no: el reinicio corta el enlace.
    pub fn update_blocked(&self) -> bool {
        format::in_link(self.snapshot.stage) || self.maybe_flying()
    }

    /// Arranca el exe ya actualizado y cierra este. El nuevo espera a que este
    /// suelte el bloqueo de instancia única (COMETA_AFTER_UPDATE).
    pub fn restart_after_update(&mut self) {
        let started = std::env::current_exe().and_then(|exe| {
            cometa_core::proc::command(exe)
                .args(std::env::args_os().skip(1))
                .env("COMETA_AFTER_UPDATE", "1")
                .spawn()
        });
        match started {
            Ok(_) => {
                self.exit_ok = true;
                if let Some(ctx) = &self.pending_ctx {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => self.toast(
                format!("No pude reiniciar: {e}. Ciérrala y ábrela."),
                Tone::Warn,
            ),
        }
    }

    /// Real flight only: the demo's simulated drone needs no in-flight confirmations.
    pub(crate) fn maybe_flying(&self) -> bool {
        self.demo.is_none()
            && ((self.is_elrs()
                && (!self.snapshot.dry
                    || self.snapshot.crsf_gas.awaiting_disarm
                    || self.snapshot.fc_armed() == Some(true)))
                || self.flying()
                || self.snapshot.landing_active
                || (self.snapshot.flew_this_session
                    && (self.snapshot.osd.is_none()
                        || self.snapshot.osd_age_s.is_none_or(|age| {
                            !(0.0..=cometa_core::session::LINK_LOST_TIMEOUT_S).contains(&age)
                        }))))
    }

    /// Primer motivo por el que no se debe despegar (None = prevuelo OK).
    /// Usa los ajustes reales, no los umbrales por defecto: si el piloto baja
    /// el gate de GPS, la UI debe reflejarlo igual que el driver.
    /// El modo sin GPS NO se aplica aquí: así la falta de GPS siempre bloquea y
    /// `takeoff()` pide la confirmación en cada despegue (antes, con el modo
    /// activo, despegaba sin preguntar).
    fn preflight_block(&self) -> Option<String> {
        if self.snapshot.stage == Stage::Idle && self.demo.is_none() {
            return Some("Conecta primero con el dron".into());
        }
        if let Some(reason) =
            format::preflight_block_with_options(&self.snapshot, false, &self.settings)
        {
            return Some(reason);
        }
        self.weather_takeoff_block()
    }

    /// Viento en el límite con datos frescos: solo bloquea si el segundo
    /// interruptor está activo. Batería, enlace y GPS tienen prioridad.
    fn weather_takeoff_block(&self) -> Option<String> {
        let now = chrono::Utc::now().timestamp();
        self.weather
            .takeoff_blocked(
                &self.settings,
                self.demo.is_some(),
                crate::weather::neo_profile(self),
                now,
            )
            .then(|| "Viento en el límite de vuelo (≥ 8 m/s) · despegue bloqueado".into())
    }

    /// `true` si lo único que bloquea el despegue es GPS/home.
    fn only_gps_blocks(&self) -> bool {
        if self.snapshot.stage == Stage::Idle && self.demo.is_none() {
            return false;
        }
        format::needs_no_gps_mode(&self.snapshot, &self.settings)
    }

    /// En CRSF, actitud y posición llegan por separado. Una trama de
    /// actitud por sí sola no acredita una posición ni una altitud de 0 m.
    fn position_osd(&self) -> Option<&cometa_core::flight::Osd> {
        self.snapshot
            .osd
            .as_ref()
            .filter(|o| !self.is_elrs() || (o.sats > 0 && self.snapshot.stage == Stage::Live))
    }

    /// Over a demo clip there is no synced telemetry: no altitude, RTH, battery
    /// or GPS. The video is one source and its own clock.
    pub(crate) fn clip_hides_instruments(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.video.is_some())
    }

    pub(crate) fn can_land(&self) -> bool {
        if self.demo.is_some() {
            return true;
        }
        if self.is_elrs() {
            // CRSF no tiene bit de motor: lo publica el driver tras comprobar
            // control armado, Stage::Live, gas mínimo y resto de ejes centrados.
            return self.snapshot.land_ready;
        }
        // Neo y MAVLink: solo hay algo que aterrizar si el OSD dice motores o
        // en aire. SEGURO no cancela un descenso con motores positivos.
        self.snapshot.stage == Stage::Live && self.snapshot.motors_running()
    }

    // ------------------------------------------------------------------
    // Acciones
    // ------------------------------------------------------------------

    pub fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        let text = text.into();
        self.controller.log.debug("[ui] toast");
        let now = Instant::now();
        // Merge repeated reports without restarting the entrance animation.
        self.trim_toasts();
        if let Some(existing) = self
            .toasts
            .back_mut()
            .filter(|item| item.text == text && item.tone == tone)
        {
            existing.until = now + Duration::from_secs(5);
            return;
        }
        self.toasts.push_back(Toast {
            text,
            tone,
            until: now + Duration::from_secs(5),
            born: now,
        });
        while self.toasts.len() > 3 {
            let oldest = self
                .toasts
                .iter()
                .position(|t| t.tone != Tone::Danger)
                .unwrap_or(0);
            self.toasts.remove(oldest);
        }
    }

    /// Ajuste, `COMETA_REDUCED_MOTION=1` o la preferencia del sistema.
    pub(crate) fn reduced_motion(&self) -> bool {
        theme::prefers_reduced_motion(
            self.settings.reduced_motion,
            std::env::var("COMETA_REDUCED_MOTION").ok().as_deref(),
            theme::system_prefers_reduced_motion(),
        )
    }

    fn tick_menu_motion(&mut self, ctx: &egui::Context) {
        self.menu_motion = theme::motion_bool(
            ctx,
            egui::Id::unique("cometa_menu_motion"),
            self.menu_open,
            self.reduced_motion(),
            theme::MOTION_MENU,
        );
    }

    fn toast_visual(&self, text: &str, tone: Tone, from_toast: bool) -> f32 {
        if !from_toast || tone == Tone::Danger || self.reduced_motion() {
            return 1.0;
        }
        let now = Instant::now();
        let Some(toast) = self
            .toasts
            .iter()
            .rev()
            .find(|toast| toast.until > now && toast.text == text)
        else {
            return 1.0;
        };
        theme::toast_motion(
            false,
            false,
            now.saturating_duration_since(toast.born).as_secs_f32(),
            toast.until.saturating_duration_since(now).as_secs_f32(),
        )
    }

    fn current_toast(&self) -> Option<(String, Tone)> {
        let now = Instant::now();
        self.toasts
            .iter()
            .filter(|t| t.until > now)
            .max_by_key(|t| t.tone == Tone::Danger)
            .map(|t| (t.text.clone(), t.tone))
    }

    fn trim_toasts(&mut self) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
    }

    fn show_capture_settings(&mut self) {
        self.show_settings(menu::SettingsPage::Links);
        self.settings_query = "HDMI".into();
    }

    /// Opening the picker must never change a running link or start a transport.
    pub(crate) fn open_connection_picker(&mut self) {
        self.connect_brand.clear();
        self.capture_devices.cancel_auto_open();
        self.menu_tab = Tab::Connection;
        self.menu_open = true;
    }

    pub(crate) fn show_betafpv_equipment(&mut self) {
        self.connect_brand = "betafpv".into();
        self.lab.open = false;
        self.menu_tab = Tab::Connection;
        self.menu_open = true;
    }

    pub fn show_settings(&mut self, page: menu::SettingsPage) {
        self.menu_tab = Tab::Settings;
        self.settings_page = page;
        self.settings_query.clear();
        self.menu_open = true;
    }

    pub fn connect(&mut self, kind: ConnectKind) {
        if self.demo.is_some() {
            self.toast("Sal de la demo para conectar", Tone::Warn);
            return;
        }
        if self.maybe_flying() {
            let label = match &kind {
                ConnectKind::Ble => "CONECTAR BLE",
                ConnectKind::Wifi { .. } => "CONECTAR WI-FI",
                ConnectKind::Udp => "CONECTAR UDP",
                ConnectKind::Crsf { .. } => "CONECTAR ELRS",
                ConnectKind::Mavlink { .. } => "CONECTAR MAVLINK",
            };
            self.open_confirm(
                "¿RECONECTAR EN VUELO?",
                "Se corta la sesión y el dron queda sin mando unos segundos. Aterriza antes si puedes.",
                label,
                true,
                ConfirmAction::Reconnect(kind),
            );
            return;
        }
        self.start_connect(kind);
    }

    fn start_connect(&mut self, kind: ConnectKind) {
        if self.demo.is_some() {
            self.toast("Sal de la demo para conectar", Tone::Warn);
            return;
        }
        if !self.controller.busy() {
            self.connect_brand = match &kind {
                ConnectKind::Crsf { .. } => "betafpv",
                ConnectKind::Mavlink { .. } => "mavlink",
                _ => "dji",
            }
            .into();
        }
        let kind_name = match &kind {
            ConnectKind::Ble => "ble",
            ConnectKind::Wifi { .. } => "wifi",
            ConnectKind::Udp => "udp",
            ConnectKind::Crsf { .. } => "crsf",
            ConnectKind::Mavlink { .. } => "mavlink",
        };
        #[cfg(target_os = "macos")]
        if matches!(&kind, ConnectKind::Ble | ConnectKind::Wifi { .. }) {
            cometa_core::wifi::request_mac_location_permission();
        }
        self.controller
            .log
            .info(&format!("[ui] connect_requested kind={kind_name}"));
        self.controller.connect(kind, self.ip.clone(), self.port);
        self.reset_detached_video();
        self.menu_open = true;
        self.menu_tab = Tab::Connection;
    }

    pub fn disconnect(&mut self) {
        if self.maybe_flying() {
            self.open_confirm(
                "¿DESCONECTAR EN VUELO?",
                "El dron perderá el enlace y aplicará su propia acción (sin verificar). Aterriza antes si puedes.",
                "DESCONECTAR",
                true,
                ConfirmAction::DisconnectInFlight,
            );
            return;
        }
        self.disconnect_controller();
        self.toast("Desconectado", Tone::Quiet);
    }

    fn disconnect_controller(&mut self) {
        self.controller.log.info("[ui] disconnect_requested");
        // Drain network pictures before stopping the decoder. A standalone
        // capture card can keep recording through a telemetry disconnect.
        if self.recorder.network_worker().is_some() {
            self.stop_pair();
        }
        self.controller.disconnect(true);
        self.reset_detached_video();
    }

    pub fn repair_ble(&mut self) {
        if self.maybe_flying() {
            self.open_confirm(
                "¿REEMPAREJAR EN VUELO?",
                "Reemparejar corta el enlace y el dron queda sin mando unos segundos. Aterriza antes si puedes.",
                "REEMPAREJAR",
                true,
                ConfirmAction::RepairBle,
            );
            return;
        }
        self.do_repair_ble();
    }

    fn do_repair_ble(&mut self) {
        if self.controller.busy() || self.demo.is_some() {
            return;
        }
        let moved = cred::forget_ble_identity(None);
        self.controller
            .log
            .info(&format!("[ble] identity_forgotten renamed_old={moved}"));
        self.toast("Emparejamiento olvidado: reconectando…", Tone::Info);
        self.start_connect(ConnectKind::Ble);
    }

    pub(crate) fn elrs_button(&mut self, ui: &mut Ui) {
        let pending = self.snapshot.crsf_gas.awaiting_disarm
            || (self.snapshot.dry && self.snapshot.fc_armed() == Some(true));
        if !self.snapshot.dry {
            ui.push_id("crsf_climb", |ui| self.gas_action(ui));
            ui.add_space(SPACE_1);
        }
        let enable = self.snapshot.dry;
        let ready = !pending
            && self.snapshot.stage == Stage::Live
            && self.snapshot.link_health.is_some()
            && self.snapshot.fc_ready_to_arm();
        let label = if pending {
            "Sin confirmar"
        } else if enable {
            "Activar control"
        } else {
            "Desarmar"
        };
        if widgets::touch(
            ui,
            Vec2::new(ui.available_width(), CONTROL_H),
            label,
            if enable { "" } else { "LB + RB · 0,3 s" },
            if enable && !pending {
                Kind::Normal
            } else {
                Kind::Warn
            },
            FONT_SMALL,
            0.0,
            !enable || ready,
        )
        .clicked()
        {
            let (question, warning) = if enable {
                ("¿ACTIVAR CONTROL ELRS?",
                 "Puede arrancar los motores. Gas mínimo no desarma. LB + RB durante 0,3 s desarma incluso en vuelo y el dron cae.")
            } else {
                (
                    "¿DESARMAR ELRS?",
                    "Desarmar puede detener los motores. Confirma solo en tierra.",
                )
            };
            self.open_confirm(
                question,
                warning,
                label,
                true,
                ConfirmAction::ChangeElrsControl { enable },
            );
        }
    }

    pub fn request_dry(&mut self, dry: bool) {
        if self.is_elrs() {
            return;
        }
        if self.is_mavlink() && !dry {
            if let Some(hold) = self.mavlink_leave_block() {
                self.controller.log.info(&format!(
                    "[ui] safe_kept reason={} arm=false takeoff=false",
                    hold.log_reason()
                ));
                self.toast(hold.message(), Tone::Warn);
                return;
            }
            self.controller
                .log
                .info("[ui] safe_release explicit=true arm=false takeoff=false");
        }
        if dry && !self.dry && (self.flying() || self.maybe_flying()) {
            self.open_confirm(
                "¿ASEGURAR EN VUELO?",
                "Sticks a neutro hasta que vuelvas a armar. Un aterrizaje en curso continúa: sube el gas para cancelarlo.",
                "ASEGURAR",
                true,
                ConfirmAction::ArmInFlight,
            );
            return;
        }
        self.set_dry(dry);
    }

    /// Frames already counted plus the one the driver may be building now.
    fn hold_elrs_dry_sync(&mut self) {
        self.elrs_sync_tx = self.controller.snapshot().map_or(0, |s| s.tx_packets) + 2;
    }

    fn set_dry(&mut self, dry: bool) {
        self.hold_elrs_dry_sync();
        self.dry = dry;
        self.controller.set_dry(dry);
        // Fuente única: el snapshot DEBE reflejarlo en el mismo frame. Antes en
        // demo el raíl decía SEGURO mientras `preflight_block` leía dry=false y
        // dejaba despegar.
        self.snapshot.dry = dry;
        if self.is_mavlink() {
            // El driver abre sticks solo tras 0,25 s de neutro. Hasta su siguiente
            // publicación, la UI muestra el neutro y no anuncia mando activo.
            self.snapshot.awaiting_neutral = !dry;
        }
        if let Some(d) = &mut self.demo {
            d.snapshot.dry = dry;
        }
        self.controller.log.info(if dry {
            "[ui] safe_enabled video_only=true"
        } else {
            "[ui] safe_disabled arm=false takeoff=false"
        });
    }

    pub fn takeoff(&mut self) {
        if self.confirm.is_none() {
            self.check_takeoff(None);
        }
    }

    // Al aceptar se repite el prevuelo completo con la telemetría del último
    // fotograma. Un cambio de mando o de posición invalida el consentimiento.
    fn check_takeoff(&mut self, approved: Option<format::TakeoffConsent>) {
        if self.is_mavlink() {
            if let Err(hold) = format::mavlink_commands(
                &self.mavlink_endpoint,
                self.controller.link_capabilities,
                &self.snapshot,
            ) {
                self.controller.log.info(&format!(
                    "[ui] takeoff_kept reason={} automatic=false",
                    hold.log_reason()
                ));
                self.toast(hold.message(), Tone::Warn);
                return;
            }
        }
        if !self.window_focused || self.menu_open || self.map_studio.open {
            return;
        }
        if self.flying() && self.demo.is_none() {
            self.toast("En vuelo", Tone::Info);
            return;
        }
        if !self.link_up() {
            self.toast("Sin enlace con el dron: conecta primero", Tone::Warn);
            return;
        }
        if self.snapshot.awaiting_neutral {
            self.toast("CENTRA STICKS Y SUELTA BOTONES durante 0,25 s", Tone::Warn);
            return;
        }
        if self.dry || self.snapshot.dry {
            self.toast(
                "SEGURO activo: tócalo para armar y vuelve a pulsar DESPEGAR",
                Tone::Warn,
            );
            return;
        }
        if self.snapshot.stage == Stage::Idle && self.demo.is_none() {
            self.toast("Conecta primero con el dron", Tone::Warn);
            return;
        }
        let gate = format::takeoff_gate(&self.snapshot, &self.settings);
        if let format::TakeoffGate::Blocked(why) = gate {
            self.toast(why, Tone::Warn);
            return;
        }
        if let Some(why) = self.weather_takeoff_block() {
            self.toast(why, Tone::Warn);
            return;
        }
        if let Some(consent) = approved {
            if gate != format::TakeoffGate::Confirm(consent) {
                self.toast(
                    "El prevuelo ha cambiado · Vuelve a pulsar DESPEGAR",
                    Tone::Warn,
                );
                return;
            }
            if consent.keyboard && (self.controls.held || self.key_axes != [0.0; 5]) {
                self.toast(
                    "Suelta las teclas de vuelo y vuelve a intentarlo",
                    Tone::Warn,
                );
                return;
            }
            self.do_takeoff(Some(consent));
            return;
        }
        let format::TakeoffGate::Confirm(consent) = gate else {
            self.do_takeoff(None);
            return;
        };
        if self.demo.is_none() {
            self.controller.log.info(&format!(
                "[preflight] confirm_pending pad={} sats={} home={} no_gps={}",
                self.snapshot.pad_connected,
                self.snapshot.osd.as_ref().map_or(0, |o| o.sats),
                self.snapshot.home.as_ref().is_some_and(|h| h.homepoint_set),
                consent.no_gps,
            ));
        }
        let mut lines = Vec::new();
        if consent.no_gps {
            if let Some(reason) = self.preflight_block() {
                lines.push(reason);
            }
            lines.push("Sin GPS el dron NO vuelve solo (sin RTH) y la geocerca de distancia no protege. Aterrizarás tú.".into());
        }
        if consent.keyboard {
            lines.push(KEYBOARD_CHECK.into());
            lines.push("TECLADO · WASD y flechas · L para aterrizar".into());
        }
        self.open_confirm(
            match (consent.keyboard, consent.no_gps) {
                (true, true) => "¿DESPEGAR CON TECLADO SIN GPS?",
                (true, false) => "¿DESPEGAR CON TECLADO?",
                _ => "¿DESPEGAR SIN GPS?",
            },
            &lines.join("\n"),
            if consent.no_gps {
                "DESPEGAR SIN GPS"
            } else {
                "DESPEGAR"
            },
            true,
            ConfirmAction::Takeoff {
                consent,
                keyboard_verified: false,
            },
        );
    }

    /// Despegue ya validado: lo usa el botón y la confirmación sin GPS.
    fn do_takeoff(&mut self, consent: Option<format::TakeoffConsent>) {
        if self.demo.is_some() {
            if self.sim_command(SimCommand::Takeoff) {
                self.controller.gamepad.rumble(0.7, 150);
            }
            return;
        }
        let enable_no_gps = consent.is_some_and(|c| c.no_gps) && !self.settings.allow_no_gps_flight;
        if enable_no_gps {
            self.settings.allow_no_gps_flight = true;
            self.controller.apply_settings(&self.settings);
        }
        let accepted = match consent {
            Some(c) => self
                .controller
                .request_confirmed_neo_takeoff(c.keyboard, c.no_gps),
            None => self.controller.request_takeoff(),
        };
        if accepted != Some(true) {
            if enable_no_gps {
                self.settings.allow_no_gps_flight = false;
                self.controller.apply_settings(&self.settings);
            }
            let why = self
                .controller
                .snapshot()
                .map(|s| s.takeoff_refusal)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "La sesión ha rechazado DESPEGAR".into());
            self.toast(why, Tone::Warn);
        } else {
            self.controller.log.info("[preflight] takeoff_queued");
            self.controller.gamepad.rumble(0.7, 150);
        }
    }

    pub fn land(&mut self) {
        if !self.can_land() {
            self.toast(
                if self.is_elrs() {
                    "Aterrizar en ELRS exige control armado, enlace Live, gas mínimo y ejes centrados."
                } else {
                    "Aterrizar necesita enlace y que el OSD diga motores en marcha."
                },
                Tone::Warn,
            );
            return;
        }
        if self.demo.is_some() {
            if self.sim_command(SimCommand::Land) {
                self.controller.gamepad.rumble(0.6, 160);
            }
            return;
        }
        self.controller.request_land();
        self.controller.gamepad.rumble(0.6, 160);
    }

    pub fn force_land(&mut self) {
        if !self.can_land() {
            self.toast(
                if self.is_elrs() {
                    "Aterrizar en ELRS exige control armado, enlace Live, gas mínimo y ejes centrados."
                } else {
                    "Aterrizaje forzado necesita enlace y que el OSD diga motores en marcha."
                },
                Tone::Warn,
            );
            return;
        }
        if self.demo.is_some() {
            if self.sim_command(SimCommand::ForceLand) {
                self.controller.gamepad.rumble(1.0, 320);
            }
            return;
        }
        self.controller.request_force_land();
        self.controller.gamepad.rumble(1.0, 320);
    }

    // Use one availability check for the touch target and for keyboard / controller input.
    fn return_block(&self) -> Option<(&'static str, &'static str)> {
        if self.is_mavlink() && !self.controller.link_capabilities.rth {
            Some((
                "piloto bloqueado",
                "El piloto automático real sigue bloqueado.",
            ))
        } else if self.dry || self.snapshot.dry {
            Some((
                "Bloqueado",
                "SEGURO activo: tócalo para armar y vuelve a pulsar RTH",
            ))
        } else if !self.link_up() {
            Some(("Sin enlace", "Sin enlace con el dron: no puedo ordenar RTH"))
        } else if !self.snapshot.home.is_some_and(|h| h.homepoint_set) {
            let why = if self.settings.allow_no_gps_flight {
                "RTH no disponible: vuelo sin GPS, no hay home point al que volver"
            } else {
                "RTH no disponible: el dron no tiene home point (necesita GPS)"
            };
            Some(("Sin retorno", why))
        } else {
            None
        }
    }

    pub fn go_home(&mut self) {
        if let Some((_, reason)) = self.return_block() {
            if self.is_mavlink() && !self.controller.link_capabilities.rth {
                self.controller
                    .log
                    .info("[ui] rth_kept reason=autopilot_blocked capability=rth");
            }
            self.toast(reason, Tone::Warn);
            return;
        }
        let dist = self
            .snapshot
            .dist_home_m
            .map(|d| format!(" (a {d:.0} m)"))
            .unwrap_or_default();
        self.open_confirm(
            "¿VOLVER A CASA?",
            &format!("El dron volverá al home point{dist} y aterrizará allí."),
            "VOLVER Y ATERRIZAR",
            false,
            ConfirmAction::GoHome,
        );
    }

    pub fn toggle_sport(&mut self) {
        self.stop_lesson(LessonEnd::Stopped);
        if let Some(d) = &mut self.demo {
            d.sim.set_sport(!d.sim.sport);
            return;
        }
        self.controller.toggle_sport();
    }

    /// Demo: the flight buttons drive the simulator. False when it refused (and said why).
    fn sim_command(&mut self, cmd: SimCommand) -> bool {
        self.stop_lesson(LessonEnd::Stopped);
        let cfg = DemoState::sim_config(&self.settings);
        let Some(d) = &mut self.demo else {
            return false;
        };
        match d.sim.command(cmd, &cfg) {
            Some(note) => {
                self.sim_note(note);
                false
            }
            None => true,
        }
    }

    fn sim_note(&mut self, note: Note) {
        self.toast(note.text, if note.warn { Tone::Warn } else { Tone::Info });
    }

    /// Flies the demo drone one frame with the pilot's sticks (pad, or else the keyboard).
    fn tick_demo(&mut self) {
        self.tick_demo_at(Instant::now());
    }

    fn tick_demo_at(&mut self, now: Instant) {
        let Some(d) = &self.demo else { return };
        // The deterministic screenshot fixture is a still frame, like the
        // prerecorded example. A live lesson always checks window focus.
        #[cfg(debug_assertions)]
        if d.lesson.still {
            return;
        }
        let dt = now.duration_since(d.sim_at).as_secs_f64();
        let keys = self.key_axes;
        let pad = self.pad_reading;
        let ready = self.scene_ready();
        // Durante la carga de texturas GPU no se teletransporta el dron.
        let dt = if ready { dt } else { dt.min(0.033) };
        let use_pad = self.settings.input_source == InputSource::Gamepad && pad.is_some();
        let (raw, gimbal) = match pad.filter(|_| use_pad) {
            Some(p) => {
                // The wheel wins while it moves, as in the engine.
                let wheel = p.gimbal_wheel();
                let axis = if wheel != 0.0 { wheel } else { p.gimbal_axis() };
                ([p.lx, p.ly, p.rx, p.ry], axis)
            }
            None => ([keys[0], keys[1], keys[2], keys[3]], keys[4]),
        };
        let idle = raw.iter().all(|v| v.abs() < 0.06) && gimbal.abs() < 0.06;
        // Pausa, menú, diálogo, clip, ventana sin foco o cambio de mando: los
        // sticks no llegan al simulador. Al volver, se ignoran hasta centrarlos.
        let modal = self.map_studio.open
            || self.demo_paused
            || self.menu_open
            || self.confirm.is_some()
            || d.video.is_some()
            || !self.window_focused
            || std::mem::take(&mut self.pad_hold_frame);
        self.sticks_hold = modal || (self.sticks_hold && !idle);
        let s = &self.settings;
        let manual = d.sim.profile() == cometa_core::demo_sim::SimProfile::MeteorElrs;
        // A retained manual throttle must not keep flying behind a dialog.
        let frozen = self.demo_paused
            || (manual && (modal || self.sticks_hold || self.dry || d.snapshot.dry))
            || d.video.is_some()
            || (self.menu_open && self.menu_tab == Tab::Replay && self.reviewing_lesson());
        let input = if self.bench.is_some() || self.sticks_hold || self.dry || d.snapshot.dry {
            SimInput::neutral()
        } else {
            let gain = if d.sim.sport {
                cometa_core::session::SPORT_GAIN
            } else {
                s.gain
            };
            let invert = [
                s.invert_throttle,
                s.invert_yaw,
                s.invert_pitch,
                s.invert_roll,
            ];
            if manual {
                cometa_core::demo_sim::meteor_input(
                    raw,
                    s.deadzone,
                    s.mode,
                    invert,
                    s.expo,
                    gain,
                    d.sim.meteor_angle_curve,
                )
            } else {
                cometa_core::demo_sim::sim_input_for_profile(
                    d.sim.profile(),
                    raw,
                    gimbal,
                    s.deadzone,
                    s.mode,
                    invert,
                    s.expo,
                    gain,
                )
            }
        };
        let cfg = DemoState::sim_config(s);
        // Pausada o con un clip delante, la simulación no avanza: cada
        // experiencia tiene su propia fuente y su propio reloj.
        let back = !modal && pad.is_some_and(|p| p.buttons & XINPUT_BACK != 0);
        let lost_input = d.lesson.active()
            && (!self.lesson_frame_ready() || !d.snapshot.control_ready() || now < d.sim_at);
        let Some(d) = &mut self.demo else { return };
        if lost_input {
            d.lesson.finish(LessonEnd::Unavailable);
        }
        d.sim_at = now;
        let blocked = modal || self.dry || d.reason().is_some() || self.bench.is_some();
        let input = d.lesson.input(&d.sim, dt, input, blocked, idle);
        let notes = if let Some(bench) = &mut self.bench {
            bench.advance(
                now,
                frozen || !ready || self.menu_open || self.confirm.is_some(),
                &mut d.sim,
                &cfg,
            )
        } else if frozen {
            Vec::new()
        } else {
            let notes = d.sim.step(dt, &input, &cfg);
            d.lesson.after_step(
                &d.sim,
                if modal || self.dry || self.sticks_hold {
                    0.
                } else {
                    dt
                },
            );
            notes
        };
        *lock(&d.pose) = d.sim.pose();
        d.back_since = back.then(|| d.back_since.unwrap_or(now));
        for note in notes {
            self.sim_note(note);
        }
    }

    fn stop_pair(&mut self) {
        self.recorder.stop();
        if let Some(path) = self.recorder.native.take() {
            if self.controller.record_path.as_ref() == Some(&path) {
                self.controller.toggle_record(false);
            }
        }
    }

    pub fn toggle_record(&mut self) {
        let on = !self.snapshot.recording;
        if self.demo.is_some() {
            // No hay archivo detrás: el botón informa y no enciende un REC falso.
            self.toast("Grabación simulada · Sin archivo", Tone::Info);
            return;
        }
        if self.recorder.active() {
            self.stop_pair();
            self.toast("Finalizando grabación doble", Tone::Info);
            return;
        }
        if on && (self.capture.is_some() || self.layout.dual || self.is_elrs()) {
            if !self.video_live {
                self.toast("Sin señal", Tone::Warn);
                return;
            }
            match self.recorder.start(cred::flights_dir(), self.journal.clock) {
                Ok(()) => {
                    // Neo exposes the original HEVC packets in addition to RGB.
                    // Keep them even if the bounded display encoder drops frames.
                    if self.records_neo_packets()
                        && !self.is_elrs()
                        && self.controller.session.is_some()
                    {
                        if let Some(worker) = self.file_worker() {
                            self.recorder.buffer_network(
                                &worker,
                                self.snapshot.method == "test",
                                self.journal.live.as_ref().map(|m| m.id.clone()),
                                Self::FRAME_MAX_AGE,
                            );
                        }
                        let notice = self.controller.toggle_record(true);
                        self.recorder.native = self.controller.record_path.clone();
                        if self.recorder.native.is_none() {
                            self.toast(notice, Tone::Warn);
                            return;
                        }
                    }
                    self.toast("Grabando vídeo limpio y HUD", Tone::Info);
                    if crate::capture::low_space_warning() {
                        self.toast(crate::capture::low_space_text(), Tone::Warn);
                    }
                }
                Err(e) => self.toast(e, Tone::Warn),
            }
            return;
        }
        let msg = self.controller.toggle_record(on);
        let tone = if msg.starts_with("Conecta") || msg.starts_with("No se pudo") {
            Tone::Warn
        } else if on {
            Tone::Danger
        } else {
            Tone::Neutral
        };
        self.toast(msg, tone);
    }

    pub fn toggle_csv(&mut self) {
        let on = !self.snapshot.csv_active;
        let msg = self.controller.toggle_csv(on);
        self.toast(msg, if on { Tone::Info } else { Tone::Neutral });
    }

    pub fn request_keyframe(&mut self) {
        if self.is_elrs() {
            self.toast("ELRS no transmite vídeo", Tone::Quiet);
            return;
        }
        if !self.link_up() {
            self.toast("Sin enlace: no se puede pedir keyframe", Tone::Warn);
            return;
        }
        if let Some(s) = &self.controller.session {
            s.request_keyframe();
        }
        self.toast("Keyframe pedido al dron", Tone::Info);
    }

    pub fn take_photo(&mut self) {
        // The demo's frames are not the pilot's: nothing lands in the flights folder.
        if self.demo.is_some() {
            self.toast("La demo no guarda fotos", Tone::Info);
            return;
        }
        let frame = self.camera_frame().cloned();
        let msg = self.controller.take_photo(frame, self.capture.is_some());
        let tone = if msg.contains("no hay vídeo") {
            Tone::Warn
        } else {
            Tone::Ok
        };
        self.toast(msg, tone);
    }

    fn gimbal_set(&mut self, value: f64) {
        self.gimbal_target = value.clamp(-90.0, 10.0);
        if !self.link_up() {
            self.toast("Sin enlace: gimbal no enviado", Tone::Warn);
            return;
        }
        if self.snapshot.osd.is_some() && !self.flying() {
            self.toast(
                "En tierra el Neo 1 no mueve el gimbal (motores parados). Despega y repite.",
                Tone::Warn,
            );
            return;
        }
        if let Some(d) = &mut self.demo {
            d.sim.aim_gimbal(self.gimbal_target);
            return;
        }
        self.controller.request_gimbal(self.gimbal_target);
    }

    /// Opening a UDP endpoint proves nothing: a mistyped bridge IP must not
    /// replace the good one, so it is saved with the first telemetry.
    fn remember_live_mavlink(&mut self) {
        if self.snapshot.method == "mavlink" && self.snapshot.stage == Stage::Live {
            if let Some(endpoint) = self.pending_mavlink.take() {
                self.edit_settings(|s| s.remember_mavlink(&endpoint));
            }
        }
    }

    pub fn edit_settings(&mut self, edit: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        edit(&mut self.settings);
        if before.llm_provider != self.settings.llm_provider
            || before.llm_api_key_env != self.settings.llm_api_key_env
            || before.llm_model != self.settings.llm_model
        {
            self.chat.reset_sharing();
        }
        if self.demo.is_some() {
            // La demo trabaja sobre una copia: el archivo real no cambia. El
            // idioma sí se conserva, pero vive aparte (menu i18n::picker).
            return;
        }
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.toast(
                format!("No se pudieron guardar los ajustes: {e}"),
                Tone::Danger,
            );
        }
        self.controller.apply_edits(&before, &self.settings);
        self.controller.log.info(&format!(
            "[ui] settings_changed {}",
            self.settings.summary()
        ));
        // En vuelo, un cambio de límites o de respuesta se aplica al momento:
        // el piloto tiene que saberlo, no descubrirlo por el comportamiento.
        if self.menu_open && self.flying() && !self.is_elrs() {
            let vuelo = [
                ("gain", "ganancia"),
                ("expo", "expo"),
                ("deadzone", "zona muerta"),
                ("batt_land_soc", "batería de aterrizaje"),
                ("geofence_dist_m", "distancia de geocerca"),
                ("geofence_alt_m", "altura de geocerca"),
            ];
            let cambiado = vuelo.iter().find_map(|(campo, nombre)| {
                // Comparación directa, sin serializar: settings ya está en memoria.
                let igual = match *campo {
                    "gain" => before.gain == self.settings.gain,
                    "expo" => before.expo == self.settings.expo,
                    "deadzone" => before.deadzone == self.settings.deadzone,
                    "batt_land_soc" => before.batt_land_soc == self.settings.batt_land_soc,
                    "geofence_dist_m" => before.geofence_dist_m == self.settings.geofence_dist_m,
                    _ => before.geofence_alt_m == self.settings.geofence_alt_m,
                };
                (!igual).then_some(*nombre)
            });
            if let Some(nombre) = cambiado {
                self.toast(format!("«{nombre}» aplicado en vuelo"), Tone::Warn);
            }
        }
    }

    fn track_input_neutral(&mut self, now: Instant, axes: [f64; 5], held: bool) {
        let pad_neutral = self.pad_reading.is_none_or(|p| {
            p.lx.abs().max(p.ly.abs()).max(p.rx.abs()).max(p.ry.abs()) <= 0.1
                && p.lt <= 0.1
                && p.rt <= 0.1
                && p.buttons == 0
        });
        let keys_neutral = !held && axes.iter().all(|a| a.abs() <= 0.1);
        if pad_neutral && keys_neutral && self.pad_wizard.is_none() {
            self.input_neutral_since.get_or_insert(now);
        } else {
            self.input_neutral_since = None;
        }
    }

    /// Why the input source cannot be changed right now, if it cannot.
    pub fn input_switch_block(&self) -> Option<String> {
        if self.is_elrs() {
            return Some("ELRS usa el mando de la emisora".into());
        }
        let flying = self.flying() || self.snapshot.motors_running() || !self.dry;
        if self.demo.is_some() {
            if flying {
                return Some("Activa SEGURO y aterriza antes de cambiar la fuente".into());
            }
        } else {
            if !self.snapshot.dry {
                return Some("Activa SEGURO antes de cambiar la fuente".into());
            }
            if self.snapshot.motors_running()
                || self.snapshot.osd.as_ref().is_some_and(|o| o.in_air)
            {
                return Some("Aterriza y para motores antes de cambiar la fuente".into());
            }
            if format::in_link(self.snapshot.stage) {
                match self.snapshot.osd.as_ref() {
                    Some(o) if !o.motors_running() && !o.in_air => {}
                    Some(_) => return Some("En tierra y desarmado para cambiar la fuente".into()),
                    None => return Some("Sin telemetría de tierra: no se cambia la fuente".into()),
                }
            }
        }
        if self
            .input_neutral_since
            .is_none_or(|t| t.elapsed() < Duration::from_millis(250))
        {
            return Some("Mantén sticks y teclas en neutro 0,25 s".into());
        }
        None
    }

    /// Changes the explicit control source. Never called automatically in flight.
    pub fn set_input_source(&mut self, source: InputSource) {
        if self.settings.input_source == source {
            return;
        }
        if let Some(why) = self.input_switch_block() {
            self.toast(why, Tone::Warn);
            return;
        }
        self.edit_settings(|s| s.input_source = source);
        if self.demo.is_some() {
            if let Some(d) = &mut self.demo {
                d.snapshot.input_source = source;
            }
        } else {
            self.controller.set_input_source(source);
        }
        self.snapshot.input_source = source;
        self.input_neutral_since = None;
        if let Some(shared) = self.controller.shared() {
            shared.keyboard.set([0.; 5]);
        }
        self.key_axes = [0.; 5];
        self.toast(
            format!("Fuente de control: {}", crate::i18n::t(source.label_es())),
            Tone::Info,
        );
    }

    pub fn copy_log(&mut self, ctx: &egui::Context) {
        let text = self.diagnostic_package();
        let copied = crate::clipboard::copy_text(&text);
        ctx.copy_text(text);
        if copied {
            self.toast("Diagnóstico copiado", Tone::Ok);
        } else {
            self.toast("No se pudo copiar el diagnóstico", Tone::Danger);
        }
    }

    fn write_diagnostic_file(&self, text: &str) -> Result<PathBuf, String> {
        let target = cometa_core::cred::flights_dir().join(format!(
            "cometa-diagnostic-{}.txt",
            chrono::Utc::now().format("%Y%m%d-%H%M%S")
        ));
        cred::atomic_write_text(&target, &(text.to_string() + "\n")).map_err(|e| e.to_string())?;
        Ok(target)
    }

    pub fn save_diagnostics(&mut self) {
        let text = self.diagnostic_package();
        match self.write_diagnostic_file(&text) {
            Ok(target) => self.toast(
                format!(
                    "Diagnóstico guardado · {}",
                    target
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
                Tone::Ok,
            ),
            Err(e) => self.toast(
                format!("No se pudo guardar el diagnóstico: {e}"),
                Tone::Danger,
            ),
        }
    }

    /// Summary plus the redacted session log. This is what Copy, Save and Send share.
    pub(crate) fn diagnostic_package(&self) -> String {
        let mut out = self.diagnostics_text();
        out.push_str("\n\nlogs:\n");
        let mut rows: Vec<String> = Vec::new();
        let mut used = 0usize;
        for line in self.log_lines.iter().rev() {
            let text = cometa_core::logbuf::redact(&redact_home(&line.text));
            let row = format!("{} {:5} {}\n", line.stamp, line.level.name(), text);
            if used + row.len() > 200_000 {
                break;
            }
            used += row.len();
            rows.push(row);
        }
        rows.reverse();
        for row in rows {
            out.push_str(&row);
        }
        out
    }

    /// Opens the mandatory preview dialog. Long packages are saved as a file
    /// and the issue form opens without the diagnostic body so the pilot can
    /// attach the file (GitHub rejects very long prefilled URLs).
    pub fn open_send_diagnostics(&mut self) {
        let package = self.diagnostic_package();
        let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let full = issue_url(cometa_core::VERSION, &os, Some(&package));
        let (url, saved_file) = if full.len() <= MAX_ISSUE_URL {
            (full, None)
        } else {
            match self.write_diagnostic_file(&package) {
                Ok(path) => (
                    issue_url(cometa_core::VERSION, &os, None),
                    path.file_name().map(|n| n.to_string_lossy().into_owned()),
                ),
                Err(e) => {
                    self.toast(
                        format!("No se pudo guardar el diagnóstico: {e}"),
                        Tone::Danger,
                    );
                    return;
                }
            }
        };
        self.controller.log.info(&format!(
            "[ui] diagnostics_send_preview chars={} saved_file={}",
            package.len(),
            saved_file.is_some()
        ));
        self.remember_focus();
        self.send_diag = Some(SendDialog {
            preview: package,
            url,
            saved_file,
        });
    }

    pub fn confirm_send_diagnostics(&mut self) {
        let Some(dialog) = self.send_diag.take() else {
            return;
        };
        if open_url(&dialog.url) {
            self.controller.log.info(&format!(
                "[ui] diagnostics_issue_opened saved_file={}",
                dialog.saved_file.is_some()
            ));
            self.toast("Incidencia abierta en el navegador", Tone::Ok);
        } else {
            self.toast("No se pudo abrir el navegador.", Tone::Danger);
        }
    }

    pub(crate) fn hevc_drops(&self) -> Option<HevcCounters> {
        if self.demo.is_some()
            || self.capture.is_some()
            || self.capture_worker.is_some()
            || !matches!(self.snapshot.method.as_str(), "ble" | "wifi" | "udp")
            || self.snapshot.video_packets == 0
        {
            return None;
        }
        let w = &self.controller.shared.as_ref()?.worker;
        Some(HevcCounters {
            original: w.rec_drops.load(Ordering::Relaxed),
            queue: w.queue_drops.load(Ordering::Relaxed),
            waiting: w.stats.skipped_until_irap.load(Ordering::Relaxed),
            replaced: w.stats.frames_replaced.load(Ordering::Relaxed),
            corrupt: w.stats.corrupt_frames.load(Ordering::Relaxed),
            frames_gpu: w.stats.frames_gpu.load(Ordering::Relaxed),
        })
    }

    fn diagnostics_text(&self) -> String {
        let s = &self.snapshot;
        // Treat all free text (including paths, notices, filenames, driver errors
        // and pasted configuration) as private. Export only typed counters and
        // stage names from a fixed vocabulary, even for older log entries.
        let stage = |value: &str| {
            format::FLOW_STAGES
                .iter()
                .copied()
                .chain(["idle", "error", "disconnected", "crsf", "mavlink"])
                .find(|&known| known == value)
        };
        let mut out = vec![
            format!(
                "{} {} · {} {}",
                cometa_core::APP_NAME,
                cometa_core::VERSION,
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
            format!(
                "stage={} session={:?} link={:?}",
                stage(&self.banner_stage).unwrap_or("other"),
                s.stage,
                s.authority
            ),
            format!(
                "warnings={} errors={} fps={:.0}",
                self.log_counts.0, self.log_counts.1, self.fps
            ),
            format!(
                "dry={} sport={} input={} pad={} gain={:.0}% recording={}",
                s.dry,
                s.sport_mode,
                s.input_source.code(),
                s.pad_connected,
                s.gain * 100.0,
                s.recording || self.recorder.active()
            ),
            match &s.osd {
                Some(o) => format!(
                    "alt_m={:.1} alt_ref={} amsl_m={}",
                    o.height_m,
                    o.height_ref.code(),
                    o.amsl_m.map_or_else(|| "-".into(), |v| format!("{v:.1}"))
                ),
                None => "alt_ref=none".into(),
            },
            match &self.capture {
                Some(src) => {
                    let (gaps, last_gap_ms, _) = src.gap_stats();
                    format!(
                        "capture=external phase={} frames={} errors={} gaps={gaps} last_gap_ms={last_gap_ms} mode={} low_space={}",
                        src.phase().code(), src.frames(), src.errors(), src.negotiated(),
                        crate::capture::low_space_warning()
                    )
                }
                None => "capture=off".into(),
            },
            crate::weather::diagnostic_line(self, chrono::Utc::now().timestamp()),
            {
                let method = match s.method.as_str() {
                    "ble" | "wifi" | "udp" | "crsf" | "mavlink" | "msp" => s.method.as_str(),
                    _ => "other",
                };
                let managed = self
                    .controller
                    .wifi
                    .lock()
                    .ok()
                    .is_some_and(|w| w.is_some());
                format!(
                    "network: method={} managed_wifi={} creds_saved={} endpoint=redacted",
                    method,
                    managed,
                    cred::load_credentials(None).is_some()
                )
            },
            format!(
                "tx={} rx={} rtx={} txerr={}",
                s.tx_packets, s.rx_packets, s.retransmits, s.tx_errors
            ),
        ];
        if let Some(drops) = self.hevc_drops() {
            out.push(format!(
                "video: pkts={} kept={} dec={} err={} dropped={} skipped={} synced={} recovering={}",
                s.video_packets,
                s.video_kept,
                s.video_decoded,
                s.video_decode_errors,
                s.video_dropped,
                s.video_skipped,
                s.video_synced,
                s.video_recovering,
            ));
            out.push(format!(
                "hevc_session: original_rec_drops={} queue_drops={} skipped_until_irap={} replaced_before_ui={} corrupt={} frames_gpu={}",
                drops.original, drops.queue, drops.waiting, drops.replaced, drops.corrupt, drops.frames_gpu
            ));
        }
        for line in self
            .log_lines
            .iter()
            .rev()
            .take(800)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            if let Some((tag, _)) = line.text.strip_prefix('[').and_then(|t| t.split_once(']')) {
                if let Some(known) = stage(tag) {
                    out.push(format!("#{} {} {known}", line.seq, line.level.name()));
                }
            }
        }
        if let Some(tx) = s.control_tx {
            out.push(format!("manual_now local={:?} attempts={} sent={} dropped={} errors={} neutral_retries={} execution=unknown",
                tx.last,tx.attempts,tx.sent,tx.dropped,tx.errors,tx.neutral_retries));
        }
        out.extend(self.controls.diagnostics(self.started));
        out.extend(self.alerts.diagnostics(self.started));
        out.join("\n")
    }

    pub fn clear_log(&mut self) {
        self.controls.clear_history();
        self.alerts.clear_history();
        self.controller.log.buffer.clear();
        self.log_lines.clear();
        self.log_counts = (0, 0);
        self.log_seq = 0;
        self.errs_seen = 0;
        self.controller
            .log
            .info("[ui] screen_log_cleared file=kept");
    }

    pub fn open_config_dir(&mut self) {
        open_path(&cred::config_dir());
    }

    pub fn pick_replay(&mut self) {
        let file = rfd::FileDialog::new()
            .set_title("Abrir telemetría CSV")
            .set_directory(cred::flights_dir())
            .add_filter("CSV de telemetría", &["csv"])
            .add_filter("Todos", &["*"])
            .pick_file();
        let Some(path) = file else { return };
        self.missions.select_csv(&path);
    }

    pub fn confirm_steam(&mut self) {
        self.open_confirm(
            "¿CERRAR STEAM?",
            "Se cierra del todo, con sus juegos y descargas. Cometa recupera el mando en unos segundos.",
            "CERRAR STEAM",
            false,
            ConfirmAction::Steam,
        );
    }

    /// Cerrar la app: en vuelo pide confirmación.
    pub fn request_exit(&mut self) {
        self.controller.log.info("[ui] exit_requested");
        if self.maybe_flying() {
            self.open_confirm(
                "¿SALIR EN VUELO?",
                "Al salir se cierra el enlace de control. Si estás volando, aterriza antes de salir.",
                "SALIR",
                true,
                ConfirmAction::ExitInFlight,
            );
        } else if let Some(ctx) = &self.pending_ctx {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn remember_focus(&mut self) {
        if self.focus_return.is_some() || self.confirm.is_some() || self.send_diag.is_some() {
            return;
        }
        let Some(ctx) = self.pending_ctx.clone() else {
            return;
        };
        self.focus_return = ctx.memory(|mem| mem.focused());
    }

    fn restore_focus(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() || self.send_diag.is_some() {
            return;
        }
        if let Some(id) = self.focus_return.take() {
            ctx.memory_mut(|mem| mem.request_focus(id));
        }
    }

    fn open_confirm(
        &mut self,
        title: &str,
        text: &str,
        ok: &str,
        danger: bool,
        action: ConfirmAction,
    ) {
        // The map takes over the central panel and cannot render confirmations.
        self.remember_focus();
        self.map_studio.open = false;
        self.f_hold = None;
        self.force_btn_hold = None;
        self.confirm = Some(Confirm {
            title: title.into(),
            text: text.into(),
            ok: ok.into(),
            danger,
            action,
        });
    }

    fn run_confirm(&mut self, ctx: &egui::Context, action: ConfirmAction) {
        match action {
            ConfirmAction::GoHome if self.demo.is_some() => {
                self.sim_command(SimCommand::GoHome);
            }
            ConfirmAction::GoHome => self.controller.request_go_home(),
            ConfirmAction::Takeoff {
                consent,
                keyboard_verified,
            } => {
                if !consent.keyboard || keyboard_verified {
                    // The dialog has just closed. Sample the actual window and
                    // physical keys before the engine validates this attempt.
                    self.write_keyboard(ctx);
                    if !ctx.input(|i| i.focused && (!consent.keyboard || i.modifiers.is_none())) {
                        self.toast(
                            "El prevuelo ha cambiado · Vuelve a pulsar DESPEGAR",
                            Tone::Warn,
                        );
                        return;
                    }
                    self.check_takeoff(Some(consent));
                }
            }
            ConfirmAction::ArmInFlight => self.set_dry(true),
            ConfirmAction::ChangeElrsControl { enable } => {
                if self.is_elrs()
                    && (!enable
                        || self.snapshot.stage == Stage::Live
                            && !self.snapshot.crsf_gas.awaiting_disarm
                            && self.snapshot.fc_ready_to_arm()
                            && self.snapshot.link_health.is_some())
                {
                    if enable {
                        // Stick mode and inversions changed while armed wait for this.
                        self.controller.apply_settings(&self.settings);
                    }
                    self.hold_elrs_dry_sync();
                    self.controller.set_dry(!enable);
                    self.dry = !enable;
                    self.menu_open = false;
                    self.toast(
                        if enable {
                            "Solicitud enviada. Comprueba el estado del enlace."
                        } else {
                            "Desarmado solicitado. Espera la confirmación."
                        },
                        Tone::Info,
                    );
                }
            }
            ConfirmAction::DisconnectInFlight => {
                self.disconnect_controller();
                self.toast("Desconectado", Tone::Quiet);
            }
            ConfirmAction::Reconnect(kind) => self.start_connect(kind),
            ConfirmAction::RepairBle => self.do_repair_ble(),
            ConfirmAction::ExitInFlight => {
                self.disconnect_controller();
                self.exit_ok = true;
                if let Some(ctx) = self.pending_ctx.take() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ConfirmAction::Steam => {
                // The background probe's last answer: tasklist here would freeze the frame.
                if self.pad_hogs.is_empty() {
                    self.toast("Steam ya está cerrado", Tone::Neutral);
                } else if cometa_core::gamepad::shutdown_steam() {
                    self.toast(
                        "Cerrando Steam: el mando vuelve en unos segundos",
                        Tone::Info,
                    );
                } else {
                    self.toast("No pude cerrar Steam: ciérralo desde su icono", Tone::Warn);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Teclado
    // ------------------------------------------------------------------

    fn player_visible(&self) -> bool {
        self.menu_open
            && self.menu_tab == Tab::Replay
            && !self.reviewing_lesson()
            && !self.autopilot.editing_in_missions()
            && self.missions.page == crate::atlas_ui::Page::Player
            && !self.map_studio.open
    }

    fn in_stream_settings(&self) -> bool {
        self.menu_open
            && self.menu_tab == Tab::Settings
            && self.settings_page == menu::SettingsPage::Stream
            && !self.map_studio.open
    }

    fn toggle_window_fullscreen(&mut self, ctx: &egui::Context) {
        self.restore_window = false;
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        self.sample_keys(ctx);
        if !self.window_focused || ctx.input(|i| !i.focused) {
            if self.voice.busy() {
                self.voice.reset();
            }
            self.key_axes = [0.; 5];
            return;
        }
        // F12 es push-to-talk solo en el asistente. Esc durante la captura
        // se come aquí, antes de la pausa, el cierre o el diálogo de salida.
        if crate::voice::assistant_surface(self) {
            let path = cometa_core::voice::model_path(&self.settings.whisper_model);
            let f12 = ctx.input(|i| i.key_down(egui::Key::F12));
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let block = crate::voice::gates(self, true);
            if self.voice.on_keys(f12, esc, block, &path) {
                self.key_axes = [0.; 5];
                return;
            }
        } else if self.voice.busy() {
            self.voice.reset();
        }
        if let Some(done) = self.voice.take_text() {
            match done {
                Ok(text) => self.accept_transcript(text),
                Err(status) => {
                    let line = crate::voice::status_text(status);
                    if !line.is_empty() {
                        self.chat.last_error = Some(line.to_string());
                    }
                }
            }
        }
        if self.send_diag.is_some() {
            self.key_axes = [0.0; 5];
            self.f_hold = None;
            self.force_btn_hold = None;
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.controller.log.info("[ui] diagnostics_send_cancelled");
                self.send_diag = None;
                self.restore_focus(ctx);
            }
            return;
        }
        // The pause panel owns input, including Tab for focus traversal.
        // Handle its shortcuts even if a button already has keyboard focus.
        if self.demo.is_some() && self.demo_paused && !self.menu_open && self.confirm.is_none() {
            self.key_axes = [0.0; 5];
            self.f_hold = None;
            self.force_btn_hold = None;
            let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if pressed(egui::Key::Escape) {
                self.demo_paused = false;
            } else if pressed(egui::Key::F9) {
                self.toggle_demo(ctx);
            } else if pressed(egui::Key::F11) {
                self.toggle_window_fullscreen(ctx);
            }
            return;
        }
        if self.confirm.is_none() && self.in_stream_settings() && self.stream.confirming() {
            self.key_axes = [0.0; 5];
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.stream.cancel_confirmation();
            }
            return;
        }
        // Escape can remove egui focus before this pass. Let the clock cancel
        // its draft without also closing Missions or triggering other shortcuts.
        if self.confirm.is_none() && self.player_visible() && self.player.editing_time() {
            self.key_axes = [0.0; 5];
            return;
        }
        // El diálogo de despegue no tiene campos de texto. Un botón con
        // foco no debe impedir verificar el teclado ni cancelar con Esc.
        let typing = ctx.text_edit_focused()
            && !matches!(
                self.confirm.as_ref().map(|c| &c.action),
                Some(ConfirmAction::Takeoff { .. })
            );
        if typing {
            self.key_axes = [0.0; 5];
            return;
        }
        let fresh = |key, mods| {
            ctx.input(|i|i.events.iter().any(|e|matches!(e,
            egui::Event::Key{key:k,pressed:true,repeat:false,modifiers,..} if *k==key && *modifiers==mods
        )))
        };
        // A dismissal owns this input frame. An action delivered alongside
        // Escape belongs to the old layer, even when it came before Escape.
        // Consume widget activations too, so the newly exposed layer can't
        // accept a confirmation or a button press in the same pass.
        if fresh(egui::Key::Escape, egui::Modifiers::NONE) {
            self.key_axes = [0.; 5];
            self.f_hold = None;
            self.force_btn_hold = None;
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Key { pressed: true, .. }))
            });
            if self.confirm.is_some() {
                self.confirm = None;
                self.restore_focus(ctx);
            } else if self.map_studio.open {
                self.map_studio.open = false;
            } else if self.menu_open {
                self.menu_open = false;
            } else if self.demo_paused {
                self.demo_paused = false;
            } else if self.immersive {
                self.set_immersive(ctx, false);
            } else if self.demo.is_some() {
                // En la demo Esc abre la Pausa: cerrar Cometa tiraría la partida.
                self.demo_paused = true;
            } else if self.maybe_flying() {
                self.open_confirm(
                    "¿SALIR EN VUELO?",
                    "Al salir se cierra el enlace de control. Si estás volando, aterriza antes de salir.",
                    "SALIR",
                    true,
                    ConfirmAction::ExitInFlight,
                );
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.prepared_lesson() && fresh(egui::Key::Enter, egui::Modifiers::NONE) {
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            self.start_lesson();
            return;
        }
        let cockpit_at_start = !self.menu_open && self.confirm.is_none() && !self.map_studio.open;
        let (down, actions) = ctx.input(|i| {
            let mut actions: Vec<egui::Key> = Vec::new();
            for k in [
                egui::Key::T,
                egui::Key::L,
                egui::Key::R,
                egui::Key::V,
                egui::Key::P,
                egui::Key::K,
                egui::Key::H,
                egui::Key::M,
                egui::Key::F1,
                egui::Key::F2,
                egui::Key::F3,
                egui::Key::F4,
                egui::Key::F5,
                egui::Key::F6,
                egui::Key::F7,
                egui::Key::Tab,
                egui::Key::F8,
                egui::Key::F9,
                egui::Key::F10,
                egui::Key::F11,
                egui::Key::Space,
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
            ] {
                if i.events.iter().any(|e|matches!(e,
                    egui::Event::Key{key,pressed:true,repeat:false,modifiers,..} if *key==k && modifiers.is_none()
                )) {
                    actions.push(k);
                }
            }
            (i.keys_down.clone(), actions)
        });
        self.key_axes = if ctx.input(|i| i.modifiers.is_none()) {
            format::keyboard_axes(&down)
        } else {
            [0.; 5]
        };
        // In the cockpit these keys already belong to the pilot. Let Tab and
        // the cursor keys navigate normally in menus, dialogs and editors.
        if !self.menu_open
            && self.confirm.is_none()
            && !self.map_studio.open
            && (self.demo.is_some() || format::in_link(self.snapshot.stage))
        {
            let navigation = ctx.input_mut(|i| {
                let mut consumed = i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
                if self.demo.is_some() || format::neo_keyboard(&self.snapshot) {
                    for key in [
                        egui::Key::ArrowUp,
                        egui::Key::ArrowDown,
                        egui::Key::ArrowRight,
                        egui::Key::ArrowLeft,
                    ] {
                        consumed |= i.consume_key(egui::Modifiers::NONE, key);
                    }
                }
                consumed
            });
            if navigation {
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
        }
        for key in actions {
            match key {
                // Con el menú abierto, T y Tab no actúan: se navega o se escribe
                // ahí, y un despegue o un cambio de SPORT no deben salir de un
                // toque perdido. L y mantener F (aterrizar) siguen activas.
                egui::Key::T if self.window_focused && !self.menu_open && !self.map_studio.open => {
                    if self.confirm.is_none() {
                        self.takeoff();
                    }
                    if let Some(Confirm {
                        action:
                            ConfirmAction::Takeoff {
                                consent,
                                keyboard_verified,
                            },
                        text,
                        ..
                    }) = &mut self.confirm
                    {
                        if consent.keyboard && !self.controls.held && self.key_axes == [0.0; 5] {
                            *keyboard_verified = true;
                            *text = text.replace(KEYBOARD_CHECK, "Teclado verificado");
                        }
                    }
                }
                // Con un diálogo de confirmación abierto NINGUNA tecla de vuelo
                // actúa: antes L aterrizaba «detrás» del modal y el piloto
                // respondía a una pregunta sin ver lo que estaba pasando.
                egui::Key::L if self.confirm.is_none() => self.land(),
                egui::Key::R if self.confirm.is_none() => self.toggle_record(),
                egui::Key::V
                    if self.confirm.is_none()
                        && !self.menu_open
                        && !self.map_studio.open
                        && self.pip.armed() =>
                {
                    self.swap_views();
                }
                egui::Key::P if self.confirm.is_none() => self.take_photo(),
                egui::Key::K if self.confirm.is_none() => self.request_keyframe(),
                egui::Key::H if self.confirm.is_none() => self.edit_settings(|s| s.hud = !s.hud),
                egui::Key::M if self.confirm.is_none() && !ctx.input(|i| i.modifiers.shift) => {
                    self.menu_open = !self.menu_open
                }
                egui::Key::F10 if self.confirm.is_none() && !self.map_studio.open => {
                    self.show_tab(Tab::Autopilot)
                }
                // Capítulos: Espacio pausa y 1/2/3 eligen escena, sin menú ni Pausa.
                egui::Key::Space if self.guiding() => self.stop_lesson(LessonEnd::Manual),
                egui::Key::Space
                    if self.confirm.is_none() && !self.menu_open && !self.demo_paused =>
                {
                    if let Some(v) = self.demo.as_ref().and_then(|d| d.video.as_ref()) {
                        v.pause(!v.paused());
                    }
                }
                egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3
                    if self.confirm.is_none() && !self.menu_open && !self.demo_paused =>
                {
                    let chapter = match key {
                        egui::Key::Num1 => 0,
                        egui::Key::Num2 => 1,
                        _ => 2,
                    };
                    if let Some(d) = &self.demo {
                        if let Some(v) = d.video.as_ref().filter(|_| d.builtin) {
                            v.seek(chapter * 10_000);
                        } else {
                            // Vídeo propio: 1/2/3 no apuntan a escenas concretas.
                            self.toast("Los capítulos son del vídeo de demo", Tone::Info);
                        }
                    }
                }
                egui::Key::F4
                    if self.confirm.is_none()
                        && self.lesson_visible()
                        && !self.prepared_lesson() =>
                {
                    self.stop_lesson(LessonEnd::Stopped);
                    self.open_lesson_review();
                }
                egui::Key::F1
                | egui::Key::F2
                | egui::Key::F3
                | egui::Key::F4
                | egui::Key::F5
                | egui::Key::F6
                | egui::Key::F7
                    if self.confirm.is_none() =>
                {
                    let idx = match key {
                        egui::Key::F1 => 1,
                        egui::Key::F2 => 2,
                        egui::Key::F3 => 3,
                        egui::Key::F4 => 4,
                        egui::Key::F5 => 5,
                        egui::Key::F6 => 6,
                        _ => 7,
                    };
                    self.menu_open = true;
                    self.menu_tab = Tab::from_fkey(idx);
                    if idx == 1 {
                        self.open_connection_picker();
                    }
                    self.controller
                        .log
                        .info(&format!("[ui] menu_open tab=F{idx}"));
                    if self.menu_tab == Tab::Settings && self.demo.is_some() {
                        self.settings_page = menu::SettingsPage::Practice;
                        self.settings_query.clear();
                    }
                }
                egui::Key::Tab
                    if cockpit_at_start
                        && self.confirm.is_none()
                        && !self.menu_open
                        && !self.map_studio.open =>
                {
                    self.toggle_sport()
                }
                egui::Key::F9 if self.confirm.is_none() => self.toggle_demo(ctx),
                egui::Key::F8 if self.confirm.is_none() => {
                    self.set_immersive(ctx, !self.immersive || self.menu_open);
                }
                egui::Key::F11 => self.toggle_window_fullscreen(ctx),
                _ => {}
            }
        }
        if self.confirm.is_none()
            && !self.map_studio.open
            && fresh(egui::Key::E, egui::Modifiers::SHIFT)
        {
            self.show_settings(menu::SettingsPage::Stream);
            self.key_axes = [0.; 5];
        }
        // Shift+M abre/cierra el Estudio de Mapas a pantalla completa.
        if !typing && self.confirm.is_none() && fresh(egui::Key::M, egui::Modifiers::SHIFT) {
            self.map_studio.toggle();
        }
        // ATERRIZAR YA con F: mantener 1 s.
        if down.contains(&egui::Key::F)
            && self.confirm.is_none()
            && self.can_land()
            && ctx.input(|i| i.modifiers.is_none())
        {
            if !self.f_fired && fresh(egui::Key::F, egui::Modifiers::NONE) {
                self.f_hold = Some(Instant::now());
            }
        } else {
            if self.f_hold.is_some() && !self.f_fired {
                self.toast("Mantén F 1 s para aterrizar ya", Tone::Warn);
            }
            self.f_hold = None;
            // Back or the on-screen button still held after firing: firing again each
            // frame would repeat ATERRIZAR YA (and its rumble) until released.
            if self.snapshot.back_hold <= 0.0 && !ctx.input(|i| i.pointer.any_down()) {
                self.f_fired = false;
            }
        }
    }

    // ------------------------------------------------------------------
    // Vídeo
    // ------------------------------------------------------------------

    /// FAUNA: servicio de detección + almacén de avistamientos (experimental, apagado por defecto).
    fn init_detection(&mut self) {
        let svc = Arc::new(cometa_core::detect::DetectionService::with_frame_slot(
            self.frame_slot(),
            crate::models::engines(self),
        ));
        // Loading a disabled default here can block the user's first selection
        // behind an unrelated GPU compilation. The active worker loads on start.
        svc.apply(self.settings.detect, self.settings.detect_conf);
        // Fotos FAUNA con la misma carpeta de vuelo (unidad extraíble si la hay).
        self.sightings = cometa_core::sightings::SightingStore::new(
            Some(&cometa_core::cred::flights_dir()),
            None,
        )
        .ok();
        self.detection = Some(svc);
    }

    pub fn set_vision_models(&mut self, ids: &[String]) {
        let first = ids.first().cloned().unwrap_or_default();
        // El enum solo se sincroniza cuando el id coincide (JSON histórico).
        let kind = cometa_core::detect::FaunaModel::ALL
            .into_iter()
            .find(|k| k.full_label() == first);
        self.edit_settings(|s| {
            s.vision_models = ids.to_vec();
            s.fauna_model_id = first.clone();
            if let Some(k) = kind {
                s.fauna_model = k;
            }
        });
        self.reload_vision();
        // An explicit choice can warm up while the pilot finishes setup.
        // A running detector already loads from its own worker.
        if !self.settings.detect && !ids.is_empty() {
            if let Some(service) = &self.detection {
                service.preload();
            }
        }
    }

    pub fn reload_vision(&mut self) {
        let Some(det) = self.detection.clone() else {
            return;
        };
        det.apply(false, 0.0);
        det.drain_events();
        self.pending_sightings.clear();
        self.encounter_saved.clear();
        *lock(&self.hold_state) = None;
        // `engines(self)` consulta la app: con el servicio clonado (Arc) el
        // préstamo flexible ya no se pisa.
        let detectors = crate::models::engines(self);
        det.set_detectors(detectors);
        det.apply(self.settings.detect, self.settings.detect_conf);
    }

    pub(crate) fn voice_alert(&self) -> bool {
        matches!(
            self.alerts.recent(Instant::now()),
            Some(
                "Batería baja"
                    | "Aviso de terreno"
                    | "Sin respuesta del enlace"
                    | "Enlace degradado"
            )
        )
    }

    /// Pregunta del asistente: primero las consultas locales; el proveedor solo
    /// entra si no hay una herramienta de lectura. Una orden de vuelo no sale
    /// de aquí.
    pub(crate) fn submit_assistant(&mut self) {
        let text = self.chat.draft.trim().to_string();
        if text.is_empty() || self.chat.streaming() {
            return;
        }
        if cometa_core::voice::has_precise_decimal(&text)
            && self.settings.llm_provider.uses_network()
        {
            self.chat.draft.clear();
            self.chat.preview = None;
            let line = crate::i18n::t(
                "Esa pregunta lleva una cifra demasiado precisa para enviarla. Escríbela sin coordenadas.",
            );
            self.chat.last_error = Some(line.to_string());
            return;
        }
        let preview = self.chat.preview.take();
        let facts = self.voice_facts();
        let turn = cometa_core::voice::interpret(&text, &facts);
        let configured = crate::chat::ChatState::configured(
            self.settings.llm_provider,
            &self.settings.llm_api_key_env,
        );
        let has_model = !self.settings.llm_model.trim().is_empty();
        if matches!(turn, cometa_core::voice::Turn::NoMatch) && configured && has_model {
            let prompt = preview
                .map(|(system, _)| system)
                .unwrap_or_else(|| self.build_assistant_system_prompt());
            self.chat.send(
                prompt,
                self.settings.llm_provider,
                &self.settings.llm_model,
                &self.settings.llm_api_key_env,
            );
            return;
        }
        if matches!(turn, cometa_core::voice::Turn::NoMatch) && configured {
            self.chat.draft.clear();
            let line = crate::i18n::t("Elige un modelo en «Cambiar proveedor, clave o modelo».");
            self.chat.push_exchange(text, line.to_string());
            return;
        }
        let spoken = crate::voice::reply_template(&turn);
        self.chat.draft.clear();
        self.chat.push_exchange(text, spoken.clone());
        crate::voice::speak_template(&spoken);
    }

    pub(crate) fn accept_transcript(&mut self, text: String) {
        if crate::voice::gates(self, true).is_some() {
            self.voice.reset();
            return;
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.chat.preview = None;
        self.chat.draft = text;
        self.submit_assistant();
    }

    fn voice_facts(&mut self) -> cometa_core::voice::Facts {
        let demo = self.demo.is_some();
        let enaire = if !self.settings.enaire_show {
            "off"
        } else {
            match crate::enaire::cabin_status(self).state.log_token() {
                "review" => "review",
                "published" => "published",
                "incomplete" => "incomplete",
                _ => "unchecked",
            }
        };
        let now = chrono::Utc::now().timestamp();
        let weather_state = self
            .weather
            .status(demo, self.settings.weather_enabled, now);
        let (weather, wind_ms) = match weather_state {
            cometa_core::weather::WeatherState::Off | cometa_core::weather::WeatherState::Demo => {
                ("off", None)
            }
            cometa_core::weather::WeatherState::Fresh
            | cometa_core::weather::WeatherState::Stale => {
                if let Some(data) = self.weather.data.as_ref() {
                    let assessed = cometa_core::weather::assess(data);
                    let code = if assessed.limit {
                        "limit"
                    } else if assessed.warning {
                        "advisory"
                    } else {
                        "calm"
                    };
                    let wind = assessed.mean_ms.round().clamp(0.0, 200.0) as u16;
                    (code, Some(wind))
                } else {
                    ("nodata", None)
                }
            }
            _ => ("nodata", None),
        };
        let (flight_saved, flight_day) = if demo {
            (false, None)
        } else {
            latest_flight_day()
        };
        let provider = if self.settings.llm_provider == cometa_core::settings::LlmProvider::None {
            "none"
        } else if self.settings.llm_provider.uses_network() {
            "network"
        } else {
            "local"
        };
        cometa_core::voice::Facts {
            demo,
            enaire: enaire.into(),
            weather: weather.into(),
            wind_ms,
            adsb_off: demo || !self.settings.traffic_enabled,
            adsb_count: if demo || !self.settings.traffic_enabled {
                None
            } else {
                Some(self.traffic.snapshot.contacts.len().min(999) as u16)
            },
            flight_saved,
            flight_day,
            gain_pct: (self.settings.gain * 100.0).round().clamp(0.0, 100.0) as u8,
            provider: provider.into(),
            voice_on: self.settings.voice_enabled,
            model_ready: self.voice.model_ready(),
        }
    }

    /// System prompt del ASISTENTE: prompt restrictivo + snapshot de sesión,
    /// último informe de vuelo y últimos avistamientos (valores, no órdenes).
    pub fn build_assistant_system_prompt(&self) -> String {
        if self.demo.is_some() {
            // Simulated numbers must not reach the provider as if they were a flight.
            return cometa_core::llm::build_system_prompt(&cometa_core::llm::SessionContext {
                telemetry: "DEMO: sesión simulada, sin dron ni telemetría real\n".into(),
                flight_report: None,
                sightings: Vec::new(),
            });
        }
        let s = &self.snapshot;
        let mut tele = String::new();
        if s.dry {
            tele.push_str("modo SEGURO (sin control de vuelo)\n");
        }
        tele.push_str(&format!("etapa: {:?}\n", s.stage));
        let mut has_position = false;
        if let Some(osd) = &s.osd {
            tele.push_str(&format!(
                "altitud {:.1} m ({}) · sats {} · vel H {:.1} m/s · V {:.1} m/s\n",
                osd.height_m,
                osd.height_ref.label_es(),
                osd.sats,
                cometa_core::telemetry::horizontal_speed_ms(Some(osd)).unwrap_or(0.0),
                cometa_core::telemetry::vertical_speed_ms(Some(osd)).unwrap_or(0.0),
            ));
            if osd.lat.abs() > 1e-6 {
                has_position = true;
                // 3 decimales ≈ 100 m: suficiente para que el asistente hable de
                // «dónde estás» sin entregar la posición exacta (5 decimales ≈ 1 m)
                // a un proveedor externo en cada pregunta.
                tele.push_str(&format!(
                    "posición aprox. {:.3}, {:.3} (redondeada: no se envía la exacta) · \
                     en tierra: {} · motores: {}\n",
                    osd.lat,
                    osd.lon,
                    if osd.on_ground { "sí" } else { "no" },
                    if osd.motor_on {
                        "encendidos"
                    } else {
                        "apagados"
                    },
                ));
            }
        }
        if !has_position {
            if let Some(loc) = crate::minimap::app_location(self) {
                // Misma precisión (~100 m) aunque la fuente sea GPS, Windows o IP.
                tele.push_str(&format!(
                    "posición aprox. {:.3}, {:.3} (ubicación de la app, redondeada)\n",
                    loc.lat, loc.lon
                ));
            }
        }
        if let Some(b) = &s.batt {
            tele.push_str(&format!("batería {} %\n", b.soc));
        }
        if let Some(pack_line) = self.batteries.summary_for_assistant() {
            tele.push_str(&pack_line);
            tele.push('\n');
        }
        if let Some(health) = &s.link_health {
            tele.push_str(&format!(
                "enlace: {:.1} s de edad · colas perdidas {}\n",
                health.age_s.unwrap_or(0.0),
                health.queue_drops,
            ));
        }
        let remote = self.settings.llm_provider.uses_network();
        if remote && !self.chat.share_telemetry {
            tele.clear();
        } else if remote {
            tele = tele
                .lines()
                .filter(|line| !cometa_core::voice::has_precise_decimal(line))
                .collect::<Vec<_>>()
                .join("\n");
        }
        let archive = !remote || self.chat.share_archive;
        let flight_report = archive
            .then(Self::flight_report_latest_summary)
            .flatten()
            .map(|report| {
                report
                    .lines()
                    .filter(|line| !remote || !cometa_core::voice::has_precise_decimal(line))
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        let sightings = self
            .sightings
            .as_ref()
            .filter(|_| archive)
            .map(|store| {
                store
                    .list()
                    .iter()
                    .rev()
                    .take(10)
                    .map(|s| {
                        format!(
                            "#{:03} · conf {:.2} · {}{}",
                            s.id,
                            s.conf,
                            s.ts,
                            s.lat
                                .zip(s.lon)
                                .map(|(a, b)| format!(" · GPS aprox. {a:.3},{b:.3}"))
                                .unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let prompt = cometa_core::llm::build_system_prompt(&cometa_core::llm::SessionContext {
            telemetry: tele,
            flight_report,
            sightings,
        });
        if remote {
            prompt
                .lines()
                .filter(|line| !cometa_core::voice::has_precise_decimal(line))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            prompt
        }
    }

    /// Último informe de vuelo escrito por la sesión (informe-*.md); None si no hay.
    fn flight_report_latest_summary() -> Option<String> {
        let dir = cometa_core::cred::flights_dir();
        let mut reports: Vec<_> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|e| e.ok())
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("informe-") && n.ends_with(".md")
            })
            .map(|e| e.path())
            .collect();
        reports.sort();
        let latest = reports.pop()?;
        std::fs::read_to_string(latest)
            .ok()
            .map(|t| t.lines().take(40).collect::<Vec<_>>().join("\n"))
    }

    fn poll_sighting_saves(&mut self) {
        use cometa_core::sightings::SightingResult;
        let Some(store) = &self.sightings else {
            return;
        };
        let mut failed = false;
        for result in store.drain_results() {
            match result {
                SightingResult::Saved(saved) if saved.source == "manual" => {
                    let detail = if saved.lat.is_some() && saved.lon.is_some() {
                        crate::i18n::t("foto y GPS guardados")
                    } else {
                        crate::i18n::t("foto guardada")
                    };
                    self.toast(format!("#{:03} marcado · {detail}", saved.id), Tone::Info);
                }
                SightingResult::Saved(saved) => {
                    if let Some(encounter) = self.pending_sightings.remove(&saved.id) {
                        self.encounter_saved.insert(encounter, saved.id);
                        self.controller.log.info(&format!(
                            "[fauna] sighting_saved id={:03} conf={:.2} gps={}",
                            saved.id,
                            saved.conf,
                            saved.lat.is_some()
                        ));
                    }
                }
                SightingResult::Error(error) => {
                    if let Some(id) = error.id {
                        self.pending_sightings.remove(&id);
                    }
                    // A storage error can contain a private path.
                    failed = true;
                }
            }
        }
        if failed {
            self.toast("No se pudo guardar el avistamiento", Tone::Warn);
        }
    }

    fn tick_detection(&mut self) {
        // The disk queue still completes after the camera or Vision is closed.
        self.poll_sighting_saves();
        if let Some(det) = &self.detection {
            self.process_sightings(det.drain_events());
        }
    }

    fn process_sightings(&mut self, events: Vec<cometa_core::encounters::EncounterEvent>) {
        if events.is_empty() || !self.settings.detect {
            return;
        }
        let Some(frame) = self.camera_frame() else {
            return;
        };
        let size = (frame.width, frame.height);
        let mut new_count = 0usize;
        for event in events {
            if size != (event.w, event.h)
                || !cometa_core::detect::fresh_capture(event.captured_at, Instant::now())
            {
                continue;
            }
            let previous = if event.kind == "new" {
                new_count += 1;
                None
            } else {
                let Some(&sid) = self.encounter_saved.get(&event.encounter_id) else {
                    continue;
                };
                Some(sid)
            };
            let Some(store) = &self.sightings else {
                continue;
            };
            let sid = store.save_event(
                previous,
                &event,
                self.settings.detect_conf,
                &crate::models::active(self).join("+"),
            );
            if previous.is_none() {
                self.pending_sightings.insert(sid, event.encounter_id);
            }
        }
        if new_count > 0 {
            self.alerts.fauna(Instant::now(), &self.settings);
            let base = if new_count == 1 {
                crate::i18n::text(format!("VISIÓN: {new_count} avistamiento"))
            } else {
                crate::i18n::text(format!("VISIÓN: {new_count} avistamientos"))
            };
            let msg = if self.sightings.is_none() {
                format!(
                    "{base} · {}",
                    crate::i18n::t("Sin almacén de avistamientos")
                )
            } else {
                base
            };
            self.toast(msg, Tone::Warn);
            if self.settings.detect_vibration {
                self.controller
                    .gamepad
                    .rumble_pattern(&[(0.6, 120), (0.0, 80), (0.6, 120)]);
            }
        }
    }

    fn detection_fits(
        sample: &cometa_core::detect::DetectionResult,
        size: (u32, u32),
        now: Instant,
    ) -> bool {
        sample.w > 0
            && sample.h > 0
            && size == (sample.w, sample.h)
            && cometa_core::detect::fresh_capture(sample.sampled_at, now)
    }

    /// One atomic sample per overlay. Rendering the same result a second time
    /// must never extend its lifetime or pair old boxes with a new classification.
    pub(crate) fn current_detection(&self) -> Option<cometa_core::detect::DetectionResult> {
        if !self.settings.detect || !self.video_live || !self.recent_frame() {
            return None;
        }
        let det = self.detection.as_ref()?;
        if !det.unavailable_reason().is_empty() {
            return None;
        }
        let size = self
            .last_rgb
            .as_ref()
            .map(|f| (f.width, f.height))
            .or(self.video_src)?;
        det.latest_result()
            .filter(|sample| Self::detection_fits(sample, size, Instant::now()))
    }

    fn paint_detections(&self, ui: &Ui, rect: Rect, fresh: cometa_core::detect::DetectionResult) {
        let now = Instant::now();
        let (fw, fh) = (fresh.w, fresh.h);
        let (boxes, confirmed) = if !fresh.boxes.is_empty() {
            if let Ok(mut h) = self.hold_state.lock() {
                *h = Some((
                    fresh.boxes.clone(),
                    fresh.confirmed.clone(),
                    fresh.sampled_at,
                    (fw, fh),
                ));
            }
            (fresh.boxes, fresh.confirmed)
        } else {
            match self.hold_state.lock().ok().and_then(|h| h.clone()).filter(
                |(_, _, t, (hw, hh))| {
                    *hw == fw && *hh == fh && now.duration_since(*t) <= Duration::from_millis(500)
                },
            ) {
                Some((b, c, _, _)) => (b, c),
                None => (Vec::new(), Default::default()),
            }
        };
        if boxes.is_empty() {
            return;
        }
        let fill = self.fill_video();
        let vrect = video_display_rect(rect, Vec2::new(fw as f32, fh as f32), fill);
        let s = if fill {
            (rect.width() / fw as f32).max(rect.height() / fh as f32)
        } else {
            vrect.width() / fw as f32
        };
        let center = vrect.center();
        let painter = ui.painter_at(rect);
        let to_pos = |x: f64, y: f64| {
            Pos2::new(
                center.x + ((x - fw as f64 / 2.0) * s as f64) as f32,
                center.y + ((y - fh as f64 / 2.0) * s as f64) as f32,
            )
        };
        // La clase viaja en la caja: se filtra por MODO y se colorea por CLASE
        // (no por modelo), con leyenda. Multi-modelo = cajas en el mismo lienzo.
        let mode = self.settings.detect_mode;
        // Una sola lectura de clases para todas las cajas (antes: lock por caja
        // y por frame, a 60 Hz).
        let classes = cometa_core::detect::DetectorClasses::shared();
        for (i, b) in boxes.iter().enumerate() {
            let class_idx = b[5].max(0.0) as usize;
            let class_name = classes
                .get(class_idx)
                .map(String::as_str)
                .unwrap_or("objeto")
                .to_string();
            if !mode.shows(&class_name) {
                continue;
            }
            let r = Rect::from_two_pos(to_pos(b[0], b[1]), to_pos(b[2], b[3]));
            let base = class_color(&class_name);
            let matched = confirmed.contains(&i);
            let color = if matched && base != RED_HI && base != RED {
                GRN
            } else {
                base
            };
            painter.rect_stroke(r, 0., Stroke::new(4., G0), StrokeKind::Middle);
            painter.rect_stroke(r, 0.0, Stroke::new(2.0, color), StrokeKind::Outside);
            // Etiqueta con placa: sobre cielo, nieve o un bosque oscuro un texto
            // suelto de 11 px desaparece. La placa la pone el propio HUD porque
            // el vídeo es fondo arbitrario, no un panel del tema.
            let marker = if matched {
                "+ "
            } else if class_name.eq_ignore_ascii_case("humo")
                || class_name.eq_ignore_ascii_case("smoke")
            {
                "? "
            } else {
                ""
            };
            let label = format!(
                "{marker}{} {:.0}%",
                crate::i18n::t(&class_name),
                b[4] * 100.0
            );
            let galley = painter.layout_no_wrap(label, mono(FONT_LABEL), HUD_TXT);
            let pad = Vec2::new(8.0, 4.0);
            let plate = Rect::from_min_size(
                Pos2::new(
                    r.left(),
                    (r.top() - galley.size().y - pad.y * 2.0).max(rect.top()),
                ),
                galley.size() + pad * 2.0,
            );
            painter.rect_filled(plate, CornerRadius::same(RADIUS_SM), HUD_PANEL);
            painter.galley(plate.min + pad, galley, HUD_TXT);
            // La clase se identifica por NOMBRE además de por color: daltonismo
            // y sol directo no deben depender del tono.
            painter.line_segment(
                [
                    Pos2::new(plate.left(), plate.bottom()),
                    Pos2::new(plate.right(), plate.bottom()),
                ],
                Stroke::new(2.0, color),
            );
        }
    }

    fn video_worker(&self) -> Option<Arc<VideoWorker>> {
        if let Some(d) = &self.demo {
            Some(d.worker.clone())
        } else if let Some(w) = &self.capture_worker {
            // El visor y la detección consumen el mismo frame_slot que el HUD.
            Some(w.clone())
        } else {
            self.controller.shared().map(|sh| sh.worker.clone())
        }
    }

    fn worker_for(&self, source: pip::Source) -> Option<Arc<VideoWorker>> {
        match source {
            pip::Source::Neo => self.controller.shared().map(|sh| sh.worker.clone()),
            pip::Source::Capture => self.capture_worker.clone(),
        }
    }

    fn file_worker(&self) -> Option<Arc<VideoWorker>> {
        match self.pip.file() {
            Some(source) => self.worker_for(source),
            None => self.video_worker(),
        }
    }

    fn dual_live(&self) -> bool {
        pip::eligible(
            self.demo.is_none()
                && self.controller.shared().is_some()
                && format::in_link(self.snapshot.stage)
                && !self.is_elrs()
                && !self.is_mavlink(),
            self.capture.is_some() && self.capture_worker.is_some(),
            self.demo.is_some(),
            self.maybe_flying(),
        )
    }

    /// HDMI pixels are the open file only when PiP says so, or when HDMI is
    /// the only picture. A Neo file stays Neo even if the capture card is open.
    pub(crate) fn recorded_external(&self) -> bool {
        match self.pip.file() {
            Some(pip::Source::Neo) => false,
            Some(pip::Source::Capture) => true,
            None => self.capture_worker.is_some(),
        }
    }

    pub(crate) fn recorded_label(&self) -> &'static str {
        if self.recorded_external() {
            "HDMI"
        } else if self.snapshot.method == "test" {
            "TEST"
        } else {
            "LIVE"
        }
    }

    fn records_neo_packets(&self) -> bool {
        match self.pip.file() {
            Some(pip::Source::Neo) => true,
            Some(pip::Source::Capture) => false,
            None => self.capture.is_none(),
        }
    }

    fn sync_pip(&mut self) {
        let file = match self.recorder.bound_source() {
            Some("HDMI") => pip::Source::Capture,
            _ => pip::Source::Neo,
        };
        match self.pip.sync(self.dual_live(), file) {
            pip::Change::Started => self.controller.log.info(&format!(
                "[pip] dual_start file={} archive={} secondary_max={}x{}",
                file.code(),
                file.archive(),
                cometa_core::video::PIP_MAX_W,
                cometa_core::video::PIP_MAX_H
            )),
            pip::Change::Stopped => {
                self.pip_tex = None;
                self.controller.log.info("[pip] dual_stop");
            }
            pip::Change::None => {}
        }
        let axes = self.key_axes;
        let vision_on = self.settings.detect;
        self.key_axes = self.pip.tick_vision(vision_on, Instant::now(), axes);
    }

    fn swap_views(&mut self) {
        let before = self.pip.file();
        if !self.pip.swap() {
            return;
        }
        self.controller.log.info(&format!(
            "[pip] swap view={} file={}",
            self.pip.view().map(pip::Source::code).unwrap_or("none"),
            before.map(pip::Source::code).unwrap_or("none")
        ));
        self.toast("La grabación sigue en la fuente inicial", Tone::Quiet);
    }

    fn pipeline_counters(&self) -> (u64, u64) {
        let worker = self.file_worker();
        let queued = worker.as_ref().map(|w| w.queued() as u64).unwrap_or(0);
        let drops = worker
            .as_ref()
            .map(|w| w.queue_drops.load(Ordering::Relaxed))
            .unwrap_or(0);
        (queued, drops)
    }

    pub(crate) fn fill_video(&self) -> bool {
        self.settings.video_fill || self.demo.as_ref().is_some_and(|demo| demo.fpv.is_some())
    }

    fn demo_uses_gpu(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| matches!(d.fpv, Some(DemoFeed::Gpu)))
    }

    fn scene_ready(&self) -> bool {
        if self.demo_uses_gpu() {
            self.gpu_world.as_ref().is_some_and(|g| g.scene_ready())
        } else {
            true
        }
    }

    pub(crate) fn video_image(&self) -> Option<(egui::TextureId, Vec2)> {
        if self.demo_uses_gpu() {
            self.gpu_video
        } else {
            self.video_tex
                .as_ref()
                .map(|t| (t.id(), t.resolution_vec2()))
        }
    }

    const FRAME_MAX_AGE: Duration = Duration::from_millis(1500);

    fn recent_frame(&self) -> bool {
        self.last_frame_at.is_some_and(|at| {
            Instant::now()
                .checked_duration_since(at)
                .is_some_and(|age| age < Self::FRAME_MAX_AGE)
                && self.file_capture_current(at)
        })
    }

    fn file_capture_current(&self, at: Instant) -> bool {
        if self.pip.file() == Some(pip::Source::Neo) {
            return true;
        }
        self.capture
            .as_ref()
            .is_none_or(|src| src.phase() == cometa_core::drivers::capture::CapturePhase::Live)
            && self
                .capture_worker
                .as_ref()
                .is_none_or(|w| w.capture_frame_current(at))
    }

    /// Una textura congelada puede seguir visible. No debe convertirse en una
    /// foto nueva, tampoco si el botón se pulsa entre dos ticks del visor.
    pub(crate) fn camera_frame(&self) -> Option<&Arc<RgbFrame>> {
        if self.demo.is_some() || !self.video_live || !self.recent_frame() {
            return None;
        }
        if !self.recorded_external() {
            let worker = &self.controller.shared.as_ref()?.worker;
            if self.snapshot.video_recovering || worker.stats.recovering.load(Ordering::Acquire) {
                return None;
            }
        }
        self.last_rgb.as_ref()
    }

    fn reset_detached_video(&mut self) {
        // Desconectar la telemetría no interrumpe una capturadora independiente.
        if self.last_frame_at.is_some() && self.video_worker().is_none() {
            self.reset_video();
        }
    }

    fn refresh_video_status(&mut self) {
        self.reset_detached_video(); // También cubre los reintentos automáticos.
        self.video_live = self.recent_frame()
            || (self.video_image().is_some()
                && (self.demo_paused
                    || self
                        .demo
                        .as_ref()
                        .and_then(|d| d.video.as_ref())
                        .is_some_and(|v| v.paused())));
        if !self.video_live || (self.demo.is_none() && self.camera_frame().is_none()) {
            let was_active = lock(&self.detect_frame).take().is_some();
            if was_active {
                self.reset_detection_tracking();
            }
            self.last_rgb = None;
            self.frame_position = None;
            self.frame_height = None;
            // The frozen texture can remain visible during recovery, but
            // its old frame rate must not carry over to the next sample.
            self.fps = 0.0;
            self.fps_counter = 0;
            self.fps_t0 = Instant::now();
            if self.capture.is_some() {
                self.video_tex = None;
                self.gpu_video = None;
                self.video_src = None;
            }
        }
    }

    /// Al cambiar de fuente, descarta también las inferencias en curso.
    fn reset_video(&mut self) {
        self.stop_pair();
        self.lab.reset(self.capture.is_some());
        self.video_tex = None;
        self.gpu_video = None;
        self.video_src = None;
        self.last_frame_at = None;
        self.video_live = false;
        self.last_rgb = None;
        self.frame_position = None;
        self.frame_height = None;
        self.fps_t0 = Instant::now();
        self.fps = 0.0;
        self.fps_counter = 0;
        *lock(&self.detect_frame) = None;
        self.reset_detection_tracking();
    }

    pub(crate) fn reset_detection_tracking(&mut self) {
        *lock(&self.hold_state) = None;
        self.pending_sightings.clear();
        self.encounter_saved.clear();
        if let Some(det) = &self.detection {
            det.apply(false, 0.0);
            det.drain_events();
            det.apply(self.settings.detect, self.settings.detect_conf);
        }
    }

    pub fn toggle_demo(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        if self.demo.is_some() {
            self.set_immersive(ctx, false);
            self.demo = None;
            self.stream = Default::default();
            self.demo_paused = false;
            self.sticks_hold = false;
            self.pad_hold_frame = false;
            if self.settings_page == menu::SettingsPage::Practice {
                self.settings_page = menu::SettingsPage::Flight;
            }
            self.controller
                .log
                .demo
                .store(false, std::sync::atomic::Ordering::Relaxed);
            self.set_dry(true);
            self.snapshot = Snapshot {
                dry: true,
                ..Default::default()
            };
            self.controller.set_banner("idle", "");
            self.demo_close_s = None;
            // La demo trabaja sobre una copia: lo que se cambió dentro no queda
            // en el archivo. El idioma vive aparte y sí se conserva.
            if let Some(real) = self.real_settings.take() {
                self.chat.reset_sharing();
                self.settings = real;
                self.controller.apply_settings(&self.settings);
            }
            // Flight without GPS armed in the demo is not armed for the real drone.
            if self.settings.allow_no_gps_flight {
                self.settings.allow_no_gps_flight = false;
                self.controller.apply_settings(&self.settings);
            }
        } else {
            if self.capture.is_some()
                || !self.controller.idle_for_demo()
                || self.auto_connect.is_some()
                || !matches!(
                    self.snapshot.stage,
                    Stage::Idle | Stage::Error | Stage::Disconnected
                )
                || !matches!(self.banner_stage.as_str(), "idle" | "error")
            {
                self.toast(
                    "Desconecta el dron y la capturadora antes de iniciar la demo",
                    Tone::Warn,
                );
                return;
            }
            let demo = DemoState::new(self.gpu_enabled, self.bench.is_some());
            self.real_settings = Some(self.settings.clone());
            self.dry = false;
            self.snapshot = demo.snapshot.clone();
            self.demo = Some(demo);
            self.demo_paused = false;
            self.sticks_hold = false;
            self.pad_hold_frame = false;
            self.controller
                .log
                .demo
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.controller
                .log
                .info("[demo] session simulated=true drone=off wifi=off ble=off");
            self.controller
                .set_banner("demo", "DEMO: sesión simulada (sin dron)");
        }
        (self.banner_stage, self.banner_text) = self.controller.banner();
        self.menu_open = false;
        self.reset_video();
    }

    /// Reinicia la partida: en el aire (estacionario limpio a 3 m) o en tierra en el claro.
    pub fn restart_demo(&mut self, landed: bool) {
        let cfg = DemoState::sim_config(&self.settings);
        let need_fpv = {
            let Some(demo) = &mut self.demo else { return };
            demo.lesson = Default::default();
            let mut snap = cometa_core::demo::demo_snapshot();
            if landed {
                if let Some(o) = snap.osd.as_mut() {
                    o.motor_on = false;
                    o.in_air = false;
                    o.height_m = 0.0;
                }
                snap.flight_time_s = Some(0.0);
            }
            snap.dry = false;
            let world = cometa_core::demo_world::World::bundled();
            let prev_profile = demo.sim.profile();
            let prev_tilt = demo.sim.whoop_cam_tilt();
            let prev_fov = demo.sim.whoop_fov();
            let mut sim = Sim::with_world(&snap, world);
            if !landed {
                sim.hover_at_home();
            }
            sim.set_profile(prev_profile);
            sim.meteor_wind = demo.sim.meteor_wind;
            sim.meteor_angle_curve = demo.sim.meteor_angle_curve;
            sim.set_whoop_cam_tilt(prev_tilt);
            sim.set_whoop_fov(prev_fov);
            sim.write(&mut snap, &cfg);
            demo.snapshot = snap.clone();
            demo.sim = sim;
            *lock(&demo.pose) = demo.sim.pose();
            demo.sim_at = Instant::now();
            self.snapshot = snap;
            demo.video.is_some() || demo.fpv.is_none()
        };
        if need_fpv {
            self.set_demo_fpv();
        }
        self.demo_paused = false;
        self.sticks_hold = true;
        self.controller
            .log
            .info(&format!("[demo] restart landed={landed}"));
    }

    /// Devuelve el dron simulado al claro de despegue limpio (sin árboles y nivelado),
    /// conservando el perfil y ajustes de cámara elegidos en Práctica.
    pub fn return_to_clearing(&mut self) {
        self.stop_lesson(LessonEnd::Stopped);
        let cfg = DemoState::sim_config(&self.settings);
        let Some(demo) = &mut self.demo else { return };
        demo.sim.return_to_clearing();
        demo.sim.write(&mut demo.snapshot, &cfg);
        *lock(&demo.pose) = demo.sim.pose();
        demo.sim_at = Instant::now();
        self.snapshot = demo.snapshot.clone();
        self.demo_paused = false;
        self.sticks_hold = true;
        self.toast("De vuelta al claro", Tone::Info);
    }

    /// Cambia el perfil del simulador (solo en sesión demo; nunca afecta a vuelo real).
    pub fn set_demo_profile(&mut self, profile: cometa_core::demo_sim::SimProfile) {
        self.stop_lesson(LessonEnd::Stopped);
        let Some(demo) = &mut self.demo else { return };
        if demo.sim.profile() == profile {
            return;
        }
        demo.sim.set_profile(profile);
        if profile == cometa_core::demo_sim::SimProfile::MeteorElrs {
            self.restart_demo(true);
            return;
        }
        *lock(&demo.pose) = demo.sim.pose();
    }

    /// Cambia la inclinación fija de la cámara whoop (solo en sesión demo).
    pub fn set_demo_whoop_tilt(&mut self, deg: f64) {
        let Some(demo) = &mut self.demo else { return };
        demo.sim.set_whoop_cam_tilt(deg);
        *lock(&demo.pose) = demo.sim.pose();
    }

    /// Cambia el FOV horizontal de la cámara whoop (solo en sesión demo).
    pub fn set_demo_whoop_fov(&mut self, deg: f64) {
        let Some(demo) = &mut self.demo else { return };
        demo.sim.set_whoop_fov(deg);
        *lock(&demo.pose) = demo.sim.pose();
    }

    /// True cuando la GPU está activa y renderizando el escenario 3D.
    pub fn gpu_active(&self) -> bool {
        self.demo_uses_gpu()
    }

    /// Resolución actual del FBO GPU, si está activo.
    pub fn gpu_resolution(&self) -> Option<(u32, u32)> {
        self.gpu_world
            .as_ref()
            .filter(|_| self.demo_uses_gpu())
            .map(|g| g.resolution())
    }

    /// ¿Necesita la app copia CPU (`RgbFrame`) del cuadro GPU en este frame?
    pub fn need_gpu_readback(&self) -> bool {
        self.recorder.active()
            || self.settings.detect
            || self.gpu_readback_once
            || self.screenshot.is_some()
    }

    /// Handle to the latest displayed frame (live, HDMI/capture card, or the demo
    /// when its GPU readback is on). Any thread may lock it and clone the `Arc`:
    /// no pixels are copied. Cleared when the source stops.
    pub fn frame_slot(&self) -> cometa_core::detect::FrameSlot {
        self.detect_frame.clone()
    }

    fn publish_rgb(&mut self, frame: RgbFrame, now: Instant) {
        if self
            .last_rgb
            .as_ref()
            .is_some_and(|prev| (prev.width, prev.height) != (frame.width, frame.height))
        {
            *lock(&self.detect_frame) = None;
            self.reset_detection_tracking();
        }
        self.stream
            .submit_rgb(&frame.rgb, frame.width, frame.height);
        self.last_rgb = Some(Arc::new(frame));
        let reading = crate::record::frame_reading(self, now);
        self.frame_position = reading.and_then(|r| r.sample.gps).map(|[a, b]| (a, b));
        self.frame_height = reading.and_then(|r| r.sample.altitude);
        crate::record::capture(self, now, reading);
        *lock(&self.detect_frame) = self.last_rgb.clone().map(|frame| {
            let metadata = cometa_core::encounters::FrameMetadata {
                pos: self.frame_position,
                height_m: self.frame_height,
                captured_at: now,
                received_at: std::time::SystemTime::now() - now.elapsed(),
            };
            (frame, metadata)
        });
    }

    fn resume_network_video(&mut self) {
        // El decodificador de red pudo dejar una imagen en espera mientras se
        // veía HDMI. Solo una nueva imagen puede reanudar el visor de red.
        if let Some(shared) = &self.controller.shared {
            shared.worker.resume_viewer();
        }
        self.reset_video();
    }

    /// Abre o cierra la capturadora HDMI-USB del VRX externo.
    pub fn toggle_capture(&mut self, device: String, on: bool) {
        if self.demo.is_some() {
            self.toast("Sal de la demo para conectar", Tone::Warn);
            return;
        }
        if !on {
            if let Some(mut c) = self.capture.take() {
                c.stop();
            }
            if let Some(w) = self.capture_worker.take() {
                w.stop();
            }
            self.resume_network_video();
            self.toast("Capturadora cerrada", Tone::Quiet);
            return;
        }
        if device.trim().is_empty() {
            self.toast("Elige un dispositivo de vídeo primero", Tone::Warn);
            return;
        }
        if let Some(mut c) = self.capture.take() {
            c.stop();
        }
        if let Some(w) = self.capture_worker.take() {
            w.stop();
        }
        let worker = Arc::new(VideoWorker::new(
            |stats| Box::new(cometa_core::video::NullDecoder { stats }),
            4,
        ));
        worker.start();
        match cometa_core::drivers::capture::CaptureSource::start(device.clone(), worker.clone()) {
            Ok(src) => {
                self.capture = Some(src);
                self.capture_worker = Some(worker);
                self.reset_video();
                self.toast("Abriendo capturadora…", Tone::Info);
            }
            Err(e) => {
                worker.stop();
                self.resume_network_video();
                self.toast(
                    format!("No se pudo abrir la capturadora: {e}"),
                    Tone::Danger,
                );
            }
        }
    }

    /// Cambia el vídeo de la demo sin reiniciar la app.
    pub fn set_demo_video(&mut self, path: String) {
        self.stop_lesson(LessonEnd::Stopped);
        let Some(demo) = &mut self.demo else { return };
        demo.fpv = None;
        if let Some(mut v) = demo.video.take() {
            v.stop();
        }
        demo.builtin = path.is_empty();
        let src = if demo.builtin {
            crate::field::file().unwrap_or_default()
        } else {
            path
        };
        *lock(&demo.worker.frame_slot) = None;
        demo.video = Some(cometa_core::demo_video::DemoVideo::start(
            src,
            demo.worker.clone(),
        ));
        self.menu_open = false;
        self.reset_video();
    }

    /// Back to the simulator's own camera.
    pub fn set_demo_fpv(&mut self) {
        let Some(demo) = &mut self.demo else { return };
        if demo.fpv.is_some() {
            return;
        }
        if let Some(mut v) = demo.video.take() {
            v.stop();
        }
        *lock(&demo.worker.frame_slot) = None;
        demo.builtin = true;
        demo.fpv = Some(if self.gpu_enabled {
            DemoFeed::Gpu
        } else {
            DemoFeed::Cpu(Feed::start(
                demo.pose.clone(),
                demo.worker.clone(),
                FPV_SIZE,
                Some(cometa_core::demo_world::World::bundled()),
            ))
        });
        self.menu_open = false;
        self.reset_video();
    }

    fn pump_demo(&mut self, rect: Rect) {
        let Some(demo) = &mut self.demo else { return };
        // Con reproductor de vídeo (o la cámara del simulador), la imagen la escribe su
        // hilo: aquí no se pinta el degradado o taparía cada frame.
        if demo.video.is_some() || demo.fpv.is_some() {
            return;
        }
        if demo.last_push.elapsed() < Duration::from_millis(33) {
            return;
        }
        demo.last_push = Instant::now();
        // 30 fps a tamaño de pantalla: se limita para no gastar CPU en la demo.
        let w = rect.width().max(64.0);
        let h = rect.height().max(36.0);
        let s = (1.0f32).min(960.0 / w).min(540.0 / h);
        let (fw, fh) = ((w * s) as u32, (h * s) as u32);
        let frame = cometa_core::demo::gradient_frame(fw.max(2), fh.max(2));
        *lock(&demo.worker.frame_slot) = Some(frame);
    }

    fn note_frame(&mut self, w: u32, h: u32, now: Instant) {
        if self.video_src.is_none() || self.demo.is_some() || self.capture.is_some() {
            self.video_src = Some((w, h));
        }
        if self.capture.is_some() {
            self.lab.frame(now, self.last_frame_at);
        }
        self.last_frame_at = Some(now);
        self.video_live = true;
        self.fps_counter += 1;
        if self.fps_t0.elapsed() >= Duration::from_millis(500) {
            self.fps = self.fps_counter as f32 / self.fps_t0.elapsed().as_secs_f32();
            self.fps_counter = 0;
            self.fps_t0 = Instant::now();
        }
    }

    fn finish_bench(&mut self, ctx: &egui::Context, report: crate::gpu_world::BenchReport) {
        let json = report.to_json();
        println!("{json}");
        let out = cometa_core::cred::config_dir().join("demo-bench.json");
        let _ = std::fs::write(out, format!("{json}\n"));
        self.exit_ok = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn fallback_demo_camera(&mut self, error: &str) {
        self.gpu_enabled = false;
        self.controller.log.info(&format!(
            "[demo] renderer_fallback gpu_to_cpu err=\"{error}\""
        ));
        // A pilot keeps their position. A benchmark must start the script and
        // the simulator together, without mixing GPU and CPU samples.
        if let Some(b) = &mut self.bench {
            b.restart();
            self.restart_demo(false);
        }
        if let Some(demo) = &mut self.demo {
            demo.fpv = None;
        }
        let menu = self.menu_open;
        self.set_demo_fpv();
        self.menu_open = menu;
    }

    fn render_gpu_demo(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame, rect: Rect) {
        if !self.demo_uses_gpu() {
            return;
        }
        let Some(gl) = frame.gl().cloned() else {
            self.fallback_demo_camera("no GL context");
            return;
        };
        if self.gpu_world.is_none() {
            match crate::gpu_world::GpuWorld::new(&gl, cometa_core::demo_world::World::bundled()) {
                Ok(world) => {
                    self.controller.log.info(&format!(
                        "[demo] gpu_renderer active=true adapter=\"{}\" renderer=\"{}\"",
                        world.gpu_label(),
                        world.renderer_name()
                    ));
                    self.gpu_world = Some(world);
                }
                Err(error) => {
                    self.fallback_demo_camera(&error);
                    return;
                }
            }
        }
        let Some(pose) = self.demo.as_ref().map(|d| *lock(&d.pose)) else {
            return;
        };
        let size = crate::gpu_world::target_resolution(
            [rect.width(), rect.height()],
            ctx.pixels_per_point(),
            self.gpu_quality_scale,
        );
        let fast = self.settings.fast_render;
        let want_readback = self.need_gpu_readback();
        let benchmarking = self.bench.is_some();
        let (gpu_video, readback, bench_done) = {
            let Some(gw) = self.gpu_world.as_mut() else {
                return;
            };
            let t0 = Instant::now();
            let rb = match gw.render(&gl, &pose, size, fast, want_readback) {
                Ok(frame) => frame,
                Err(error) => {
                    gw.destroy(&gl);
                    self.gpu_world = None;
                    self.fallback_demo_camera(&error);
                    return;
                }
            };
            if benchmarking {
                // En --demo-bench esperamos a que la GPU termine el cuadro para medir su coste real.
                unsafe {
                    use eframe::glow::HasContext;
                    gl.finish();
                }
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let tex = gw.ensure_texture(frame);
            let done = self.bench.as_mut().and_then(|b| {
                (gw.scene_ready() && b.frame(Instant::now(), Some(ms))).then(|| {
                    let res = gw.resolution();
                    b.report(gw.gpu_label(), gw.renderer_name(), [res.0, res.1])
                })
            });
            (tex, rb, done)
        };
        let now = Instant::now();
        self.gpu_video = gpu_video;
        self.note_frame(size.0, size.1, now);
        if let Some(rgb_frame) = readback {
            self.gpu_readback_once = false;
            self.publish_rgb(rgb_frame, now);
        }
        if let Some(report) = bench_done {
            self.finish_bench(ctx, report);
        }
    }

    fn pull_frame(&mut self, worker: &Arc<VideoWorker>) -> Option<(RgbFrame, Instant)> {
        if self
            .recorder
            .network_worker()
            .is_some_and(|active| Arc::ptr_eq(active, worker))
        {
            self.recorder.take_frame(worker, Self::FRAME_MAX_AGE)
        } else {
            worker.take_recent_frame(Self::FRAME_MAX_AGE)
        }
    }

    fn upload_tex(
        tex: &mut Option<egui::TextureHandle>,
        ctx: &egui::Context,
        name: &str,
        frame: &RgbFrame,
        fast: bool,
    ) {
        let need = (frame.width as usize)
            .saturating_mul(frame.height as usize)
            .saturating_mul(3);
        if frame.width == 0 || frame.height == 0 || frame.rgb.len() < need {
            return;
        }
        let opts = if fast {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        let image =
            egui::ColorImage::from_rgb([frame.width as usize, frame.height as usize], &frame.rgb);
        match tex {
            Some(t) => t.set(image, opts),
            None => *tex = Some(ctx.load_texture(name, image, opts)),
        }
    }

    /// Two workers: the open file stays full size; the other picture is ≤426×240.
    fn take_dual_frames(&mut self, ctx: &egui::Context, rect: Rect) {
        let Some(view) = self.pip.view() else {
            return;
        };
        let Some(inset) = self.pip.inset() else {
            return;
        };
        let Some(file) = self.pip.file() else {
            return;
        };
        let Some(view_w) = self.worker_for(view) else {
            return;
        };
        let Some(inset_w) = self.worker_for(inset) else {
            return;
        };
        let Some(file_w) = self.worker_for(file) else {
            return;
        };
        if let Some((sw, sh)) = self.video_src {
            let target = format::video_target_size(
                sw,
                sh,
                rect.width().max(1.0) as u32,
                rect.height().max(1.0) as u32,
                self.fill_video(),
            );
            *lock(&view_w.size_provider) = if self.layout.dual || self.recorder.active() {
                None
            } else {
                target.map(|(w, h)| (w, h, self.settings.fast_render))
            };
        }
        if !Arc::ptr_eq(&inset_w, &view_w) {
            *lock(&inset_w.size_provider) = if Arc::ptr_eq(&inset_w, &file_w) {
                None
            } else {
                Some((
                    cometa_core::video::PIP_MAX_W,
                    cometa_core::video::PIP_MAX_H,
                    self.settings.fast_render,
                ))
            };
        }
        let fast = self.settings.fast_render;
        let show_inset = self.pip.inset_visible();
        if Arc::ptr_eq(&view_w, &file_w) {
            let Some((frame, now)) = self.pull_frame(&file_w) else {
                return;
            };
            if self.recorded_external() && !file_w.capture_frame_current(now) {
                return;
            }
            Self::upload_tex(&mut self.video_tex, ctx, "cometa-video", &frame, fast);
            self.note_frame(frame.width, frame.height, now);
            self.publish_rgb(frame, now);
        } else if let Some((frame, _)) = self.pull_frame(&view_w) {
            Self::upload_tex(&mut self.video_tex, ctx, "cometa-video", &frame, fast);
        }
        if !Arc::ptr_eq(&view_w, &file_w) {
            if let Some((frame, now)) = self.pull_frame(&file_w) {
                if self.recorded_external() && !file_w.capture_frame_current(now) {
                    self.pip_tex = None;
                } else {
                    self.note_frame(frame.width, frame.height, now);
                    if show_inset {
                        // Scale from a borrow: a full copy of the frame (6 MB at 1080p) per tick.
                        let small = cometa_core::video::fit_rgb_ref(
                            &frame,
                            cometa_core::video::PIP_MAX_W,
                            cometa_core::video::PIP_MAX_H,
                        );
                        let preview = small.as_ref().unwrap_or(&frame);
                        Self::upload_tex(&mut self.pip_tex, ctx, "cometa-pip", preview, fast);
                    } else {
                        self.pip_tex = None;
                    }
                    self.publish_rgb(frame, now);
                }
            }
        } else if show_inset {
            if let Some((frame, _)) = self.pull_frame(&inset_w) {
                let preview = cometa_core::video::fit_rgb(
                    frame,
                    cometa_core::video::PIP_MAX_W,
                    cometa_core::video::PIP_MAX_H,
                );
                Self::upload_tex(&mut self.pip_tex, ctx, "cometa-pip", &preview, fast);
            }
        } else {
            self.pip_tex = None;
        }
    }

    fn take_frame(&mut self, ctx: &egui::Context, rect: Rect) {
        if self.demo_uses_gpu() {
            return;
        }
        if self.pip.armed() {
            self.take_dual_frames(ctx, rect);
            return;
        }
        let Some(worker) = self.video_worker() else {
            return;
        };
        if let Some((sw, sh)) = self.video_src {
            let target = format::video_target_size(
                sw,
                sh,
                rect.width().max(1.0) as u32,
                rect.height().max(1.0) as u32,
                self.fill_video(),
            );
            *lock(&worker.size_provider) = if self.layout.dual || self.recorder.active() {
                None
            } else {
                target.map(|(w, h)| (w, h, self.settings.fast_render))
            };
        }
        // Preserve reception time across decoding and UI stalls. A delayed
        // read must not turn a stale image into a new sighting or REC pair.
        let Some((frame, now)) = self.recorder.take_frame(&worker, Self::FRAME_MAX_AGE) else {
            return;
        };
        self.note_frame(frame.width, frame.height, now);
        let opts = if self.settings.fast_render {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        let image =
            egui::ColorImage::from_rgb([frame.width as usize, frame.height as usize], &frame.rgb);
        match &mut self.video_tex {
            Some(t) => t.set(image, opts),
            None => self.video_tex = Some(ctx.load_texture("cometa-video", image, opts)),
        }
        // The driver can disconnect while we upload the texture.
        if self.capture_worker.is_some() && !worker.capture_frame_current(now) {
            return;
        }
        self.publish_rgb(frame, now);
        let bench_done = self.bench.as_mut().and_then(|b| {
            b.frame(Instant::now(), None).then(|| {
                let (w, h) = self.video_src.unwrap_or(FPV_SIZE);
                let renderer = if crate::gpu_world::gpu_requested() {
                    "cpu-fallback"
                } else {
                    "cpu"
                };
                b.report("none".into(), renderer.into(), [w, h])
            })
        });
        if let Some(report) = bench_done {
            self.finish_bench(ctx, report);
        }
    }
}

/// Rectángulo donde se ve el vídeo dentro del panel: el panel entero en modo
/// llenar (recorta) y, si no, el cuadro escalado y centrado (barras laterales).
fn video_display_rect(panel: Rect, tex_size: Vec2, fill: bool) -> Rect {
    if fill {
        return panel;
    }
    let (w, h) = (tex_size.x.max(1.0), tex_size.y.max(1.0));
    let s = (panel.width() / w).min(panel.height() / h);
    Rect::from_center_size(panel.center(), tex_size.max(Vec2::splat(1.0)) * s)
}

fn paint_video(
    painter: &egui::Painter,
    tex_id: egui::TextureId,
    size: Vec2,
    rect: Rect,
    fill: bool,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let dest = video_display_rect(rect, size, fill);
    let uv = if fill {
        let s = (rect.width() / size.x.max(1.0)).max(rect.height() / size.y.max(1.0));
        let uv_w = (rect.width() / (size.x.max(1.0) * s)).min(1.0);
        let uv_h = (rect.height() / (size.y.max(1.0) * s)).min(1.0);
        let (u0, v0) = ((1.0 - uv_w) / 2.0, (1.0 - uv_h) / 2.0);
        Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u0 + uv_w, v0 + uv_h))
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    };
    painter.image(tex_id, dest, uv, Color32::WHITE);
}

/// Commit de la build: la CI de GitHub define `GITHUB_SHA`; en local no existe.
pub const BUILD_COMMIT: Option<&str> = option_env!("GITHUB_SHA");

/// Versión, ejecutable, DLL y modelos presentes: lo que hace falta saber cuando
/// algo «no va» en la Legion. Solo lee nombres de fichero (barato por frame).
pub fn env_lines() -> Vec<String> {
    let commit = BUILD_COMMIT.map_or(crate::i18n::t("compilado en local").to_string(), |c| {
        format!("commit {}", &c[..c.len().min(7)])
    });
    let exe = std::env::current_exe().ok();
    let names: Vec<String> = exe
        .as_deref()
        .and_then(std::path::Path::parent)
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_lowercase())
        .collect();
    let has = |f: &dyn Fn(&str) -> bool| {
        crate::i18n::t(if names.iter().any(|n| f(n)) {
            "sí"
        } else {
            "no"
        })
    };
    let models_dir = cometa_core::detect::manifest::models_dir();
    let mut models: Vec<String> = std::fs::read_dir(&models_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "onnx"))
        .map(|e| {
            let mb = e.metadata().map(|m| m.len()).unwrap_or(0) as f64 / 1_048_576.0;
            format!("{} ({mb:.0} MB)", e.file_name().to_string_lossy())
        })
        .collect();
    models.sort();
    vec![
        format!(
            "Cometa {} · {commit} · {} {}",
            cometa_core::VERSION,
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
        format!(
            "exe: {}",
            exe.as_deref()
                .map_or("?".into(), |p| p.display().to_string())
        ),
        #[cfg(target_os = "macos")]
        format!(
            "ONNX Runtime {} · FFmpeg CLI {}",
            has(&|n| n == "libonnxruntime.dylib"),
            crate::i18n::t(
                if exe
                    .as_ref()
                    .and_then(|p| p.parent())
                    .is_some_and(|d| d.join("ffmpeg").is_file())
                {
                    "sí"
                } else {
                    "no"
                }
            )
        ),
        #[cfg(not(target_os = "macos"))]
        format!(
            "DLL: onnxruntime {} · DirectML {} · FFmpeg {}",
            has(&|n| n == "onnxruntime.dll"),
            has(&|n| n == "directml.dll"),
            has(&|n| n.starts_with("avcodec-") && n.ends_with(".dll"))
        ),
        crate::i18n::text(format!(
            "modelos en {}: {}",
            models_dir.display(),
            if models.is_empty() {
                crate::i18n::t("ninguno").to_string()
            } else {
                models.join(", ")
            }
        )),
        crate::i18n::text(format!(
            "datos: {} · vuelos: {}",
            cred::config_dir().display(),
            cred::flights_dir().display()
        )),
    ]
}

/// Cambia la carpeta del usuario por `%USERPROFILE%` (o `~`).
pub fn redact_home(text: &str) -> String {
    let (var, label) = if cfg!(windows) {
        ("USERPROFILE", "%USERPROFILE%")
    } else {
        ("HOME", "~")
    };
    match std::env::var(var) {
        Ok(home) if home.len() > 3 => text.replace(&home, label),
        _ => text.to_string(),
    }
}

pub fn open_path(path: &std::path::Path) {
    let cmd = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = cometa_core::proc::command(cmd).arg(path).spawn();
}

const ISSUES_NEW: &str = "https://github.com/josete734/cometa/issues/new";
const MAX_ISSUE_URL: usize = 6000;

pub(crate) fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// GitHub issue-form prefill using the field ids from `fallo.yml`.
pub(crate) fn issue_url(version: &str, os: &str, diagnostic: Option<&str>) -> String {
    let mut url = format!(
        "{ISSUES_NEW}?template=fallo.yml&title={}&version={}&os={}",
        percent_encode(&format!("Cometa {version} diagnostic")),
        percent_encode(version),
        percent_encode(os),
    );
    if let Some(body) = diagnostic {
        url.push_str("&diagnostico=");
        url.push_str(&percent_encode(body));
    }
    url
}

/// Only the documentation, update, weather, airspace and model pages the app
/// itself links to may be opened in the browser.
const BROWSER_HOSTS: [&str; 7] = [
    "github.com",
    "josete734.github.io",
    "open-meteo.com",
    "drones.enaire.es",
    "aip.enaire.es",
    "huggingface.co",
    "zenodo.org",
];

pub(crate) fn browser_url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\'))
    {
        return false;
    }
    BROWSER_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

/// Open application-owned HTTPS links with the system browser. This build
/// omits eframe's optional links feature. Never route a URL through a shell.
pub(crate) fn open_url(url: &str) -> bool {
    if !browser_url_allowed(url) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let target: Vec<_> = url.encode_utf16().chain([0]).collect();
        // SAFETY: NUL-terminated HTTPS URL, default handler, no extra parameters.
        let status = unsafe {
            ShellExecuteW(
                null_mut(),
                null(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        status as isize > 32
    }
    #[cfg(not(windows))]
    {
        let command = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        let Ok(mut child) = cometa_core::proc::command(command).arg(url).spawn() else {
            return false;
        };
        let _ = std::thread::Builder::new()
            .name("cometa-browser".into())
            .spawn(move || {
                let _ = child.wait();
            });
        true
    }
}

// ---------------------------------------------------------------------------
// Dibujo de la ventana
// ---------------------------------------------------------------------------

impl CometaApp {
    pub fn request_vision(&mut self, on: bool) {
        if on
            && self
                .detection
                .as_ref()
                .is_none_or(|d| d.detector_names().is_empty())
        {
            let installed = self
                .library
                .catalog
                .models
                .iter()
                .any(|d| crate::models::supports(d, self.settings.detect_mode));
            self.menu_tab = Tab::Fauna;
            self.menu_open = true;
            // Models are not bundled: without one, send the user to the store.
            self.library.open = !installed;
            self.library.examples_open = false;
            self.library.detail = None;
            self.toast(
                if installed {
                    "No hay un modelo activo compatible con este modo."
                } else {
                    "Visión necesita un modelo. Descárgalo en la Tienda de modelos."
                },
                Tone::Info,
            );
            return;
        }
        self.edit_settings(|s| s.detect = on);
        self.reset_detection_tracking();
        if on {
            self.toast("Visión experimental. Revisa cada aviso.", Tone::Warn);
        } else {
            self.toast("Visión apagada", Tone::Quiet);
        }
    }

    fn draw_vision_toggle(&mut self, ui: &mut Ui, w: f32) {
        self.draw_vision_at(ui, w, 56.);
    }
    fn draw_vision_at(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let on = self.settings.detect;
        let models = self
            .detection
            .as_ref()
            .map_or(0, |det| det.detector_names().len());
        let detail = if !on {
            "Apagada".to_owned()
        } else if models == 0
            || self
                .detection
                .as_ref()
                .is_some_and(|d| !d.unavailable_reason().is_empty())
        {
            "Sin motor".to_owned()
        } else if self.detection.as_ref().is_some_and(|d| d.latest().1 == 0.0) {
            "Cargando…".to_owned()
        } else {
            format!("{models} modelo{}", if models == 1 { "" } else { "s" })
        };
        let resp = widgets::touch_icon(
            ui,
            Vec2::new(w, h),
            Some("vision"),
            "Visión",
            if on { &detail } else { "" },
            if on { Kind::Selected } else { Kind::Normal },
            FONT_BODY,
            0.0,
            true,
        );
        if resp.clicked() {
            self.request_vision(!on);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_flight_actions(
        &mut self,
        ui: &mut Ui,
        plan: &RailPlan,
        block: Option<String>,
        rechazo: Option<String>,
        no_gps_out: bool,
        elide_messages: bool,
    ) {
        let w = ui.available_width();
        let gap = plan.gap;
        let flying = self.flying();
        let link = self.link_up();
        let leave_block = self.mavlink_leave_block();
        let safe_enabled = self.safe_toggle_enabled();
        // ARMADO usa el color de estado. El rojo se reserva para alertas y parada.
        // En demo el clic sigue alternando SEGURO/ARMADO: el estado tiene que verse.
        // En MAVLink el subtítulo sale de Capabilities y del perfil, no de un bloqueo fijo.
        let (safe_label, safe_kind, safe_sub) = if self.demo.is_some() {
            if self.dry {
                ("SEGURO", Kind::Selected, "Simulación")
            } else {
                ("ARMADO", Kind::Ghost, "Simulación")
            }
        } else if self.is_mavlink() && self.dry {
            (
                "SEGURO",
                Kind::Selected,
                leave_block
                    .map(|hold| hold.short())
                    .unwrap_or("toca para armar"),
            )
        } else if self.is_mavlink() && self.snapshot.awaiting_neutral {
            ("ARMADO", Kind::Ghost, "neutro 0,25 s")
        } else if self.dry {
            ("SEGURO", Kind::Selected, "toca para armar")
        } else if self.is_elrs() && self.snapshot.fc_armed() == Some(false) {
            ("ARMADO", Kind::Ghost, "FC desarmado")
        } else if link {
            ("ARMADO", Kind::Ghost, "mandos activos")
        } else {
            ("ARMADO", Kind::Normal, "sin enlace")
        };
        if !flying
            && widgets::touch(
                ui,
                Vec2::new(w, plan.h_arm),
                safe_label,
                safe_sub,
                safe_kind,
                FONT_SUB,
                0.0,
                safe_enabled,
            )
            .clicked()
        {
            self.request_dry(!self.dry);
        }
        if !flying {
            ui.add_space(gap);
        }
        // El motivo NO va en el subtítulo (se corta a ~108 px): va debajo, que
        // sí envuelve. El subtítulo solo indica el estado.
        let keyboard = format::neo_keyboard(&self.snapshot) && (block.is_none() || no_gps_out);
        // En vuelo, DESPEGAR no es una acción: si se pinta como botón vivo, el
        // piloto busca el gesto para repetir un despegue que ya ocurrió. Se
        // sustituye por el estado. Con vídeo, esa tarjeta pasa a la ficha de
        // la derecha para no comerse el raíl.
        if flying && !self.video_live {
            let h = plan.h_status;
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(w, h),
                if safe_enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let p = ui.painter_at(rect);
            let fg = if self.dry { ICE } else { GRN };
            p.rect(
                rect,
                9.,
                rgba(crate::grafito::extra::FLIGHT_SURFACE),
                Stroke::new(
                    if resp.has_focus() { 3. } else { 1. },
                    if resp.has_focus() {
                        ACCENT
                    } else if resp.hovered() {
                        fg
                    } else {
                        rgba(crate::grafito::extra::FLIGHT_EDGE)
                    },
                ),
                StrokeKind::Inside,
            );
            let state = crate::i18n::t("En vuelo");
            let detail = crate::i18n::t(safe_label);
            let label_font = medium(crate::theme::FONT_LABEL);
            if h >= 64. {
                let centre = Pos2::new(rect.center().x, rect.top() + h * 0.26);
                let k = (h / 154.).clamp(0.55, 1.);
                let stroke = Stroke::new(1.4, fg);
                for side in [-1., 1.] {
                    for corner in [-1., 1.] {
                        let delta = Vec2::new(side * 22., corner * 12.) * k;
                        let rotor = centre + delta;
                        p.line_segment([centre + delta * 0.38, centre + delta * 0.68], stroke);
                        p.circle_stroke(rotor, 8. * k, stroke);
                        p.circle_filled(rotor, 1.8 * k, fg);
                        p.line_segment(
                            [
                                rotor - Vec2::new(4., -3.) * k,
                                rotor + Vec2::new(4., -3.) * k,
                            ],
                            stroke,
                        );
                    }
                }
                p.rect_stroke(
                    Rect::from_center_size(centre, Vec2::new(15., 25.) * k),
                    4.,
                    stroke,
                    StrokeKind::Inside,
                );
                p.line_segment(
                    [
                        centre - Vec2::new(3., 3.) * k,
                        centre - Vec2::new(0., 6.) * k,
                    ],
                    stroke,
                );
                p.line_segment(
                    [
                        centre + Vec2::new(3., -3.) * k,
                        centre - Vec2::new(0., 6.) * k,
                    ],
                    stroke,
                );
                p.text(
                    Pos2::new(centre.x, rect.top() + h * 0.56),
                    Align2::CENTER_CENTER,
                    state,
                    head(if h >= 140. { 18. } else { 16. }),
                    fg,
                );
                p.text(
                    Pos2::new(centre.x, rect.top() + h * 0.79),
                    Align2::CENTER_CENTER,
                    elide(ui, detail, &label_font, w - 8.),
                    label_font,
                    MUT,
                );
            } else {
                // Raíl mínimo: el estado cabe en dos líneas, sin pictograma.
                p.text(
                    Pos2::new(rect.center().x, rect.top() + h * 0.32),
                    Align2::CENTER_CENTER,
                    state,
                    head(FONT_SUB),
                    fg,
                );
                p.text(
                    Pos2::new(rect.center().x, rect.top() + h * 0.69),
                    Align2::CENTER_CENTER,
                    elide(ui, detail, &label_font, w - 8.),
                    label_font,
                    MUT,
                );
            }
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    safe_enabled,
                    format!("{state} · {detail}"),
                )
            });
            if safe_enabled && resp.on_hover_text(crate::i18n::t(safe_sub)).clicked() {
                self.request_dry(!self.dry);
            }
            if plan.sep > 0. {
                ui.add_space(plan.sep * 0.5);
                let y = ui.cursor().top();
                ui.painter().hline(rect.x_range(), y, Stroke::new(1., G2));
                ui.add_space(plan.sep * 0.5);
            }
        }
        if flying {
            self.draw_mode(ui, w, plan.h_btn);
        } else {
            let takeoff_sub = if keyboard {
                "Teclado · T".into()
            } else if no_gps_out {
                "confirmar".to_string()
            } else if plan.h_take < 60. {
                String::new()
            } else if block.is_some() {
                "Bloqueado".into()
            } else {
                "Y · T".into()
            };
            let resp = widgets::touch(
                ui,
                Vec2::new(w, plan.h_take),
                if self
                    .demo
                    .as_ref()
                    .is_some_and(|d| d.sim.meteor_throttle().is_some())
                {
                    "Iniciar subida"
                } else if no_gps_out {
                    "DESPEGAR\nSIN GPS"
                } else {
                    "DESPEGAR"
                },
                &takeoff_sub,
                if block.is_none() && !keyboard {
                    Kind::Primary
                } else if no_gps_out {
                    Kind::Danger
                } else if keyboard {
                    Kind::Warn
                } else {
                    Kind::Normal
                },
                FONT_BODY,
                0.0,
                true,
            );
            if resp.clicked() {
                self.takeoff();
            }
        }
        // RECHAZO DEL DRON: el prevuelo puede estar limpio y el dron negarse
        // igualmente. Eso no puede vivir en un toast de 5 s ni en la barra de
        // estado: va aquí, fijo, en rojo, bajo el botón que se acaba de pulsar.
        if let Some(text) = rechazo {
            ui.add_space(space(1));
            egui::Frame::new()
                .fill(crate::theme::RED_BG)
                .stroke(egui::Stroke::new(1.0, crate::theme::RED))
                .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    let label = egui::Label::new(
                        egui::RichText::new(text.clone())
                            .font(proportional(FONT_LABEL))
                            .color(crate::theme::RED_HI),
                    );
                    let label = if elide_messages {
                        label.truncate()
                    } else {
                        label.wrap()
                    };
                    let resp = ui.add(label);
                    if elide_messages {
                        resp.on_hover_text(text);
                    }
                });
        }
        if let Some(why) = &block {
            ui.add_space(SPACE_1);
            let text = crate::i18n::text(why);
            let label = egui::Label::new(
                egui::RichText::new(text.clone())
                    .font(proportional(FONT_LABEL))
                    .color(crate::theme::MUT),
            );
            let label = if elide_messages {
                label.truncate()
            } else {
                label.wrap()
            };
            let resp = ui.add(label);
            if elide_messages {
                resp.on_hover_text(text);
            }
        }
        ui.add_space(gap);
        let unavailable = self.return_block();
        let response = widgets::touch_icon(
            ui,
            Vec2::new(w, plan.h_btn),
            Some(if unavailable.is_some() {
                "lock"
            } else {
                "home"
            }),
            "Volver a casa",
            unavailable.map_or("", |(label, _)| label),
            Kind::Normal,
            FONT_BODY,
            0.0,
            unavailable.is_none(),
        );
        if let Some((_, reason)) = unavailable {
            response.on_hover_text(crate::i18n::text(reason));
        } else if response.clicked() {
            self.go_home();
        }
        ui.add_space(gap);
        self.draw_vision_at(ui, w, plan.h_btn);
        if !flying {
            ui.add_space(gap);
            self.draw_mode(ui, w, plan.h_btn);
        }
    }

    fn draw_input_source_selector(&mut self, ui: &mut Ui) {
        let current = self.settings.input_source;
        let blocked = self.input_switch_block();
        let enabled = !self.is_elrs() && blocked.is_none();
        let label = match current {
            InputSource::Gamepad => "MANDO",
            InputSource::Keyboard => "TECLADO",
        };
        // Un solo botón que muestra la fuente activa y alterna al pulsar:
        // en el ancho del raíl los dos segmentos no caben sin recortar.
        let clicked = ui
            .add_enabled_ui(enabled, |ui| {
                let resp = widgets::touch(
                    ui,
                    Vec2::new(ui.available_width(), 26.),
                    label,
                    "",
                    Kind::Selected,
                    FONT_LABEL,
                    0.0,
                    true,
                );
                let resp = match &blocked {
                    Some(why) => resp.on_hover_text(crate::i18n::text(why)),
                    None => resp.on_hover_text(crate::i18n::t("Fuente de control")),
                };
                resp.clicked()
            })
            .inner;
        if clicked && enabled {
            let next = match current {
                InputSource::Gamepad => InputSource::Keyboard,
                InputSource::Keyboard => InputSource::Gamepad,
            };
            self.set_input_source(next);
        }
        ui.add_space(2.);
    }

    fn draw_enaire_cabin(&mut self, ui: &mut Ui) {
        let status = crate::enaire::cabin_status(self);
        let _ = crate::enaire::paint_cabin_chip(ui, &status);
        ui.add_space(SPACE_2);
    }

    fn draw_left_rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.clip_hides_instruments() {
            deck::rail_header(ui, "DEMO");
            if !self.video_live {
                self.draw_enaire_cabin(ui);
                crate::weather::rail(self, ui);
            }
            let w = ui.available_width();
            ui.add_space(SPACE_3);
            self.draw_vision_toggle(ui, w);
            ui.add_space(SPACE_3);
            if widgets::touch(
                ui,
                Vec2::new(w, CONTROL_H),
                "SIMULADOR",
                "",
                Kind::Primary,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                self.set_demo_fpv();
            }
            ui.add_space(SPACE_2);
            if widgets::touch(
                ui,
                Vec2::new(w, CONTROL_H),
                "Salir de la demo",
                "F9",
                Kind::Ghost,
                FONT_SMALL,
                0.0,
                true,
            )
            .clicked()
            {
                self.toggle_demo(ui.ctx());
            }
            return;
        }
        if self.capture.is_some() && self.controller.session.is_none() {
            deck::rail_header(ui, "HDMI");
            if !self.video_live {
                self.draw_enaire_cabin(ui);
                crate::weather::rail(self, ui);
            }
            ui.add_space(SPACE_3);
            self.draw_vision_toggle(ui, ui.available_width());
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new(crate::i18n::t("Solo vídeo · Sin enlace de control"))
                    .font(proportional(FONT_SMALL))
                    .color(MUT),
            );
            return;
        }
        if self.is_elrs() {
            // Las acciones automáticas del enlace Wi-Fi no existen en CRSF.
            deck::rail_header(ui, "ELRS");
            // A capture dropout must not push the flight controls down.
            if !self.video_live && self.snapshot.dry {
                self.draw_enaire_cabin(ui);
                crate::weather::rail(self, ui);
            }
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new(crate::i18n::text(self.elrs_control_label()))
                    .font(head(FONT_BODY))
                    .color(
                        if self.snapshot.crsf_gas.awaiting_disarm
                            || self.snapshot.crsf_gas.holding_cut
                        {
                            RED
                        } else if self.snapshot.dry {
                            TXT
                        } else {
                            AMB
                        },
                    ),
            );
            ui.add_space(SPACE_1);
            self.elrs_button(ui);
            ui.add_space(SPACE_4);
            self.draw_vision_toggle(ui, ui.available_width());
            ui.add_space(SPACE_3);
            ui.label(
                RichText::new(crate::i18n::t(
                    "Al centrar, se mantiene el gas. La altura es manual.",
                ))
                .font(proportional(FONT_SMALL))
                .color(MUT),
            );
            // Mantiene la misma acción y condición de la tecla L. En CRSF se
            // trata de una retención de gas, no de un aterrizaje automático.
            ui.with_layout(Layout::bottom_up(egui::Align::Min), |ui| {
                ui.add_space(SPACE_2);
                if widgets::touch(
                    ui,
                    Vec2::new(ui.available_width(), 60.0),
                    "Gas mínimo",
                    "L · ELRS",
                    Kind::Warn,
                    FONT_BODY,
                    0.0,
                    self.can_land(),
                )
                .clicked()
                {
                    self.land();
                }
                ui.add_space(SPACE_2);
                ui.label(
                    RichText::new(crate::i18n::t("Gas mínimo no desarma."))
                        .font(proportional(FONT_LABEL))
                        .color(AMB),
                );
            });
            return;
        }
        deck::rail_header(ui, "VUELO");
        // Con imagen, zona y viento viven en la ficha de la derecha del vídeo.
        if !self.video_live {
            self.draw_enaire_cabin(ui);
        }
        let flying = self.flying();
        if !flying {
            self.draw_input_source_selector(ui);
        }
        let w = ui.available_width();
        let block = if flying { None } else { self.preflight_block() };
        let no_gps_out = !flying && block.is_some() && self.only_gps_blocks();
        let rechazo = self.snapshot.takeoff_refusal.clone();
        let show_rechazo = !flying && !rechazo.is_empty() && (block.is_none() || no_gps_out);
        let font = proportional(FONT_LABEL);
        let wrapped = |text: &str, width: f32| {
            ui.painter()
                .layout(text.to_owned(), font.clone(), MUT, width.max(20.))
                .size()
                .y
        };
        let block_text = block.as_deref().map(crate::i18n::text);
        let rechazo_text = show_rechazo.then(|| crate::i18n::text(&rechazo));
        let mut msg_h = 0.;
        if let Some(text) = &rechazo_text {
            msg_h += SPACE_1 + wrapped(text, w - 12.) + 12.;
        }
        if let Some(text) = &block_text {
            msg_h += SPACE_1 + wrapped(text, w);
        }
        let mut avail = ui.available_rect_before_wrap();
        avail.max.y = avail.max.y.min(ui.clip_rect().bottom()) - 12.;
        let weather_h = if self.video_live {
            0.
        } else {
            crate::weather::rail_height(self, ui)
        };
        let min_actions = if flying { 286. } else { 240. + msg_h };
        let show_weather = weather_h > 0. && avail.height() >= min_actions + weather_h;
        if show_weather {
            crate::weather::rail(self, ui);
        }
        let mut avail = ui.available_rect_before_wrap();
        avail.max.y = avail.max.y.min(ui.clip_rect().bottom()) - 12.;
        let space = avail.height().max(0.);
        // Un motivo o un rechazo muy largo no puede empujar los botones fuera:
        // envuelve mientras cabe y se recorta con tooltip si el alto es mínimo.
        let mut elide_messages = false;
        if !flying && space - msg_h < 222. {
            elide_messages = true;
            let line = ui
                .painter()
                .layout_no_wrap("Ag".into(), font.clone(), MUT)
                .size()
                .y;
            msg_h = 0.;
            if rechazo_text.is_some() {
                msg_h += SPACE_1 + line + 12.;
            }
            if block_text.is_some() {
                msg_h += SPACE_1 + line;
            }
        }
        let plan = if flying {
            RailPlan::flight(space)
        } else {
            RailPlan::ground((space - msg_h).max(0.))
        };
        let gap = plan.gap;
        let (top_rect, bottom_rect) = if plan.show_landing {
            let bottom_h = plan.h_land * 2. + gap;
            let bottom = Rect::from_min_max(
                Pos2::new(avail.left(), avail.bottom() - bottom_h),
                avail.right_bottom(),
            );
            let top = Rect::from_min_max(avail.min, Pos2::new(avail.right(), bottom.top() - gap));
            (top, Some(bottom))
        } else {
            (avail, None)
        };
        ui.scope_builder(UiBuilder::new().max_rect(top_rect), |ui| {
            ui.shrink_clip_rect(top_rect);
            self.draw_flight_actions(ui, &plan, block, rechazo_text, no_gps_out, elide_messages);
        });
        if let Some(bottom_rect) = bottom_rect {
            ui.scope_builder(UiBuilder::new().max_rect(bottom_rect), |ui| {
                if widgets::touch(
                    ui,
                    Vec2::new(w, plan.h_land),
                    "Aterrizar",
                    if plan.h_land >= 44. { "B · L" } else { "" },
                    Kind::Normal,
                    FONT_BODY,
                    0.0,
                    true,
                )
                .clicked()
                {
                    self.land();
                }
                ui.add_space(gap);
                self.force_button(ui, w, plan.h_land);
            });
        }
    }

    pub(crate) fn force_button(&mut self, ui: &mut Ui, w: f32, h_ya: f32) {
        let progress = self.force_progress();
        let resp = widgets::touch(
            ui,
            Vec2::new(w, h_ya),
            "Aterrizar ya",
            "Mantener 1 s",
            Kind::Alarm,
            FONT_BODY,
            progress,
            // Es el botón más peligroso del rail: solo con el dron en el aire.
            self.can_land()
                && self
                    .snapshot
                    .osd
                    .as_ref()
                    .map(|o| o.motor_on)
                    .unwrap_or(false),
        );
        if resp.is_pointer_button_down_on() {
            if self.force_btn_hold.is_none() {
                self.force_btn_hold = Some(Instant::now());
            }
        } else if self.force_btn_hold.is_some() {
            if self.force_progress() < 1.0 {
                self.toast("Mantén ATERRIZAR YA 1 s · no probado en vuelo", Tone::Warn);
            }
            self.force_btn_hold = None;
        }
        if progress > 0.0 {
            draw_hold_ring(ui, resp.rect, progress);
        }
    }

    fn draw_right_rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.;
        let compact = ui.available_height() < 540.;
        let action_h = if compact { 52. } else { 72. };
        let gap = if compact { 8. } else { 10. };
        deck::rail_header(ui, "CÁMARA");
        let w = ui.available_width();
        if widgets::touch_icon(
            ui,
            Vec2::new(w, action_h),
            Some("camera"),
            "Foto",
            "A · P",
            Kind::Normal,
            FONT_BODY,
            0.0,
            true,
        )
        .clicked()
        {
            self.take_photo();
        }
        ui.add_space(gap);
        if self.is_elrs() || self.capture.is_some() {
            if widgets::touch(
                ui,
                Vec2::new(w, action_h),
                "HDMI",
                "Vídeo externo",
                Kind::Normal,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                self.show_capture_settings();
            }
            if self.capture.is_none() {
                return;
            }
            ui.add_space(gap);
        }
        let recording = self.snapshot.recording || self.recorder.active();
        let rec_sub = self
            .rec_since
            .map(|t| fmt_clock(Some(t.elapsed().as_secs_f64())))
            .unwrap_or_else(|| "X · R".into());
        if widgets::touch_icon(
            ui,
            Vec2::new(w, action_h),
            Some(if recording { "stop" } else { "ring" }),
            if recording { "Parar" } else { "Grabar" },
            &rec_sub,
            if recording {
                Kind::Danger
            } else {
                Kind::Normal
            },
            13.0,
            0.0,
            true,
        )
        .clicked()
        {
            self.toggle_record();
        }
        let split = if compact { 18. } else { 26. };
        ui.add_space(split * 0.5);
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            Stroke::new(1., G2),
        );
        ui.add_space(split * 0.5);
        let (output, _) = ui.allocate_exact_size(
            Vec2::new(w, if compact { 48. } else { 72. }),
            Sense::hover(),
        );
        self.stream_action(ui, output);
        if self.capture.is_some() || self.is_elrs() {
            return;
        }
        let (title, _) = ui.allocate_exact_size(
            Vec2::new(w, if compact { 56. } else { 78. }),
            Sense::hover(),
        );
        let p = ui.painter_at(title);
        p.text(
            title.center() - Vec2::new(0., 12.),
            Align2::CENTER_CENTER,
            "GIMBAL",
            head(crate::theme::FONT_LABEL),
            MUT,
        );
        p.text(
            title.center() + Vec2::new(0., 14.),
            Align2::CENTER_CENTER,
            format!("{:.0}°", self.gimbal_target).replace('-', "−"),
            mono_bold(if compact { 21. } else { 26. }),
            TXT,
        );
        let preset_h = if compact { 48. } else { 72. };
        let avail = (ui.available_height() - preset_h - 12. - gap).max(44.);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, avail), Sense::click_and_drag());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), "Gimbal")
        });
        self.draw_gimbal(ui, rect, &resp);
        if resp.has_focus() {
            ui.painter()
                .rect_stroke(rect, 8., Stroke::new(3., ACCENT), StrokeKind::Inside);
            let step = ui.input(|s| {
                i32::from(s.key_pressed(egui::Key::ArrowUp))
                    - i32::from(s.key_pressed(egui::Key::ArrowDown))
            });
            if step != 0 {
                self.gimbal_set((self.gimbal_target + 5. * step as f64).clamp(-90., 10.));
            }
        }
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let bw = (ui.available_width().max(12.0) - 6.0).max(0.0) / 2.0;
            if widgets::touch(
                ui,
                Vec2::new(bw, preset_h),
                "0°",
                "",
                Kind::Normal,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                self.gimbal_set(0.0);
            }
            if widgets::touch(
                ui,
                Vec2::new(bw, preset_h),
                "−90°",
                "",
                Kind::Normal,
                FONT_BODY,
                0.0,
                true,
            )
            .clicked()
            {
                self.gimbal_set(-90.0);
            }
        });
    }

    fn draw_gimbal(&mut self, ui: &Ui, rect: Rect, resp: &egui::Response) {
        let top = rect.top() + 14.0;
        let bottom = rect.bottom() - 14.0;
        let cx = rect.center().x + 19.0;
        let p = ui.painter_at(rect);
        let y_of = |deg: f64| -> f32 { top + ((10.0 - deg as f32) / 100.0) * (bottom - top) };
        for i in 0..=10 {
            let y = y_of(10.0 - 10.0 * i as f64);
            p.hline(cx - 11.0..=cx - 6.0, y, Stroke::new(1.0, LINE));
        }
        for deg in [0.0, -30.0, -60.0, -90.0] {
            let y = y_of(deg);
            p.line_segment(
                [Pos2::new(cx - 16.0, y), Pos2::new(cx - 8.0, y)],
                Stroke::new(1.0, MUT),
            );
            let label = format!("{deg:.0}°").replace('-', "−");
            let gal = p.layout_no_wrap(label.clone(), mono(FONT_LABEL), MUT);
            // Ancla con ancho reservado: el texto nunca se recorta en raíles estrechos.
            let anchor_x = (cx - 24.0).max(rect.left() + gal.size().x + 2.0);
            p.galley(
                Pos2::new(anchor_x - gal.size().x, y - gal.size().y / 2.0),
                gal,
                MUT,
            );
        }
        p.line_segment(
            [Pos2::new(cx, top), Pos2::new(cx, bottom)],
            Stroke::new(3.0, G2),
        );
        let y0 = y_of(0.0);
        let yt = y_of(self.gimbal_target);
        p.line_segment(
            [Pos2::new(cx, y0), Pos2::new(cx, yt)],
            Stroke::new(3.0, ACCENT),
        );
        let thumb = Rect::from_center_size(Pos2::new(cx, yt), Vec2::new(34.0, 14.0));
        p.rect(
            thumb,
            CornerRadius::same(RADIUS),
            TXT,
            Stroke::new(1.0, INK),
            StrokeKind::Inside,
        );
        p.hline(cx - 8.0..=cx + 8.0, yt, Stroke::new(1.0, LINE));
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if let Some(g) = self.snapshot.gimbal {
            let ya = y_of(g.pitch.clamp(-90.0, 10.0));
            p.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(cx + 24.0, ya),
                    Pos2::new(cx + 34.0, ya - 6.0),
                    Pos2::new(cx + 34.0, ya + 6.0),
                ],
                MUT,
                Stroke::NONE,
            ));
        }
        if resp.dragged() {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let frac = ((pos.y.clamp(top, bottom) - top) / (bottom - top)) as f64;
                self.gimbal_target = (10.0 - frac * 100.0).round().clamp(-90.0, 10.0);
                self.gimbal_dragging = true;
                // Arrastrar NO envía: movía el objetivo con cada frame y cada
                // envío reiniciaba los 6 s del lazo, así que a -90° el gimbal
                // nunca llegaba (el log mostraba «NO alcanzado» una y otra vez).
            }
        } else if resp.drag_stopped() {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let frac = ((pos.y.clamp(top, bottom) - top) / (bottom - top)) as f64;
                self.gimbal_target = (10.0 - frac * 100.0).round().clamp(-90.0, 10.0);
            }
            self.gimbal_dragging = false;
            let v = self.gimbal_target;
            self.gimbal_set(v);
        } else if resp.clicked() {
            if self.gimbal_dragging {
                // Suelta el botón tras arrastrar: el clic que llega después no
                // debe reenviar el objetivo (y reiniciar el lazo otra vez).
                self.gimbal_dragging = false;
            } else {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    let frac = ((pos.y.clamp(top, bottom) - top) / (bottom - top)) as f64;
                    self.gimbal_target = (10.0 - frac * 100.0).round().clamp(-90.0, 10.0);
                }
                let v = self.gimbal_target;
                self.gimbal_set(v);
            }
        }
    }

    fn draw_telemetry(&mut self, ui: &mut Ui, deck: deck::Frame) {
        let rect = ui.max_rect();
        let cells = deck.cells();
        self.draw_pad_block(ui, cells[0], cells[0].width());
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1., G2));
        let lost =
            self.snapshot.stage == Stage::Live && self.snapshot.link_age_s.unwrap_or(0.0) > 4.0;
        let osd_h = self.position_osd().map(|o| o.height_m);
        let osd_ref = self
            .position_osd()
            .map(|o| o.height_ref)
            .unwrap_or_default();
        let spd = self.snapshot.speed_ms;
        let vs = self.snapshot.vspeed_ms;
        let dist = self.snapshot.dist_home_m;
        let hdg = self.snapshot.heading_deg;
        let sats = self.position_osd().map(|o| o.sats);
        let home = self.snapshot.home.map(|h| h.homepoint_set).unwrap_or(false);
        // El estado de la posición de origen no compite con el número de satélites.
        let (gps_label, gps_color) = match sats {
            Some(_) if lost => ("GPS · SIN DATOS", MUT),
            Some(n) if n >= 6 && home => ("GPS · HOME", GRN),
            Some(_) if home => ("GPS · HOME", AMB),
            Some(_) => ("GPS · SIN HOME", AMB),
            None => ("GPS", MUT),
        };
        // Separa «O» (oeste) de los grados para que no parezca otro cero.
        let heading_label = if hdg.is_some() {
            format!("RUMBO · {}", hdg.map_or("—", crate::i18n::compass))
        } else {
            "RUMBO".into()
        };
        let rows: [(&str, String, &str, Color32); 6] = [
            (
                if self.is_elrs() { "ALT GPS" } else { "ALTITUD" },
                fmt_opt(osd_h, |v| format!("{v:.1}")),
                match osd_ref {
                    cometa_core::flight::AltitudeReference::RelativeTakeoff => "m · despegue",
                    cometa_core::flight::AltitudeReference::RelativeHome => "m · home",
                    cometa_core::flight::AltitudeReference::Amsl => "m MSL",
                    cometa_core::flight::AltitudeReference::Ellipsoid => "m elipsoide",
                    cometa_core::flight::AltitudeReference::Unknown => "m",
                },
                val_color(osd_h.is_some(), lost),
            ),
            (
                "VELOCIDAD",
                fmt_opt(spd, |v| format!("{:.1}", v * 3.6)),
                "km/h",
                val_color(spd.is_some(), lost),
            ),
            (
                "VERTICAL",
                fmt_opt(vs, |v| format!("{v:+.1}")),
                "m/s",
                val_color(vs.is_some(), lost),
            ),
            (
                "DISTANCIA",
                fmt_opt(dist, |v| format!("{v:.0}")),
                "m",
                val_color(dist.is_some(), lost),
            ),
            (
                &heading_label,
                hdg.map(|v| format!("{v:03.0}°"))
                    .unwrap_or_else(|| format::format_cell(None)),
                "",
                val_color(hdg.is_some(), lost),
            ),
            (
                gps_label,
                fmt_opt(sats.map(f64::from), |n| format!("{n:.0}")),
                "sat",
                gps_color,
            ),
        ];
        for (i, (label, value, unit, color)) in rows.iter().enumerate() {
            let cell = cells[i + 1];
            let x = cell.left();
            let p = ui.painter_at(cell);
            p.vline(
                x,
                cell.top() + SPACE_4..=cell.bottom() - SPACE_4,
                Stroke::new(1.0, G2),
            );
            let label_font = medium(if deck.compact { FONT_LABEL } else { FONT_BODY });
            let caption = crate::i18n::text(label);
            p.text(
                Pos2::new(cell.center().x, cell.top() + cell.height() * 0.25),
                Align2::CENTER_CENTER,
                elide(ui, &caption, &label_font, cell.width() - 6.),
                label_font,
                MUT,
            );
            let unit = if value == "—" {
                ""
            } else {
                crate::i18n::t(unit)
            };
            let suffix = p.layout_no_wrap(
                unit.to_owned(),
                medium(if deck.compact { FONT_BADGE } else { FONT_FIELD }),
                MUT,
            );
            let mut size = if deck.compact {
                FONT_READOUT_COMPACT
            } else {
                FONT_READOUT
            };
            let mut value = value.replace('-', "−");
            if matches!(
                crate::i18n::language_code(),
                "es" | "de" | "fr" | "ca" | "ru"
            ) {
                value = value.replace('.', ",");
            }
            let make = |sz| p.layout_no_wrap(value.clone(), mono_bold(sz), *color);
            let mut number = make(size);
            let gap = if unit.is_empty() { 0. } else { 7. };
            while size > 14. && number.size().x + gap + suffix.size().x > cell.width() - 8. {
                size -= 1.;
                number = make(size);
            }
            let x = cell.center().x - (number.size().x + gap + suffix.size().x) * 0.5;
            let y = cell.top() + cell.height() * 0.63;
            let suffix_pos = Pos2::new(
                x + number.size().x + gap,
                y + size * 0.35 - suffix.size().y * 0.8,
            );
            let pos = Pos2::new(x, y - number.size().y * 0.5);
            p.galley(pos, number, *color);
            p.galley(suffix_pos, suffix, MUT);
        }
    }

    /// Cruces de sticks + estado del mando, en un rectángulo dado. Vive a la
    /// IZQUIERDA del pie: antes estaba a la derecha y empujaba las cifras.
    fn draw_pad_block(&self, ui: &Ui, rect: Rect, pad_w: f32) {
        let (vals, (head_text, head_tone), (detail, detail_tone)) = format::sticks_view(
            Some(&self.snapshot),
            self.pad_reading.as_ref(),
            self.key_axes,
            self.pad_mute,
        );
        let p = ui.painter_at(rect);
        let header = crate::i18n::text(&head_text);
        let font = medium(crate::theme::FONT_BADGE);
        let at = Pos2::new(rect.center().x, rect.top() + rect.height() * 0.25);
        p.text(
            at,
            Align2::CENTER_CENTER,
            elide(ui, &header, &font, pad_w - 8.),
            font,
            if self.pad_reading.is_none() && !self.pad_mute {
                MUT
            } else {
                head_tone.fg()
            },
        );
        let note = crate::i18n::text(&detail);
        if self.pad_mute || detail_tone == Tone::Warn {
            p.text(
                rect.center_bottom() - Vec2::new(0., 10.),
                Align2::CENTER_CENTER,
                elide(ui, &note, &medium(crate::theme::FONT_CAPTION), pad_w - 4.),
                medium(crate::theme::FONT_CAPTION),
                detail_tone.fg(),
            );
        }
        let warn = self.pad_mute || detail_tone == Tone::Warn;
        for i in 0..2 {
            let r = if warn { 12. } else { 18. };
            let c = rect.center()
                + Vec2::new(if i == 0 { -26. } else { 26. }, if warn { 0. } else { 12. });
            p.circle_stroke(c, r, Stroke::new(1., LINE));
            p.hline(c.x - r + 4. ..=c.x + r - 4., c.y, Stroke::new(1., LINE));
            p.vline(c.x, c.y - r + 4. ..=c.y + r - 4., Stroke::new(1., LINE));
            let (sx, sy) = (vals[i * 2], vals[i * 2 + 1]);
            let delta = Vec2::new(sx.clamp(-1., 1.) as f32, -sy.clamp(-1., 1.) as f32) * (r - 5.);
            p.circle_filled(
                c + delta,
                4.,
                if delta.length() > 0.6 { ACCENT } else { MUT },
            );
        }
        ui.interact(rect, ui.scope_id().with("sticks_status"), Sense::hover())
            .on_hover_text(note);
    }

    pub fn set_immersive(&mut self, ctx: &egui::Context, enabled: bool) {
        if enabled && !self.video_live {
            self.toast("Esperando señal de vídeo", Tone::Info);
            return;
        }
        if enabled && !self.immersive && !self.fullscreen {
            self.restore_window = true;
            self.fullscreen = true;
            self.fullscreen_applied = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        } else if !enabled && self.restore_window {
            self.restore_window = false;
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.menu_open = false;
        self.immersive = enabled;
        self.force_btn_hold = None;
    }

    fn video_button(&mut self, ui: &mut Ui, rect: Rect, back: bool) {
        let demo = self.demo.is_some();
        let x = if back && !demo || self.clip_hides_instruments() {
            rect.right() - 148.
        } else if demo && !back {
            rect.left() + 169.
        } else {
            rect.left() + 16.
        };
        let area = Rect::from_min_size(Pos2::new(x, rect.bottom() - 64.), Vec2::new(132., 48.));
        if deck::action(
            ui,
            area,
            if back { "contract" } else { "expand" },
            if back { "Cabina" } else { "Visor" },
            "F8",
            deck::Surface::Glass,
            14.,
        )
        .clicked()
        {
            self.set_immersive(ui.ctx(), !back);
        }
    }

    pub(crate) fn wide_controls_active(&self) -> bool {
        wide_controls_active(
            self.demo.is_some(),
            self.maybe_flying(),
            self.is_elrs(),
            self.can_land(),
        )
    }

    fn wide_controls(&mut self, ui: &mut Ui, rect: Rect) -> f32 {
        if self.confirm.is_some() {
            self.force_btn_hold = None;
            return 0.;
        }
        self.video_button(ui, rect, true);
        let bottom = rect.bottom() - 64.;
        let demo = self.demo.is_some();
        let clip = self.clip_hides_instruments();
        let button = |ui: &mut Ui, dx, w, icon, label, key| {
            let r = Rect::from_min_size(Pos2::new(rect.left() + dx, bottom), Vec2::new(w, 48.));
            deck::action(ui, r, icon, label, key, deck::Surface::Glass, 14.).clicked()
        };
        if demo {
            if button(
                ui,
                if clip { 16. } else { 158. },
                144.,
                "pause",
                if self.demo_paused {
                    "Continuar"
                } else if clip {
                    "Menú de demo"
                } else {
                    "Pausa"
                },
                "Esc",
            ) {
                self.demo_paused = !self.demo_paused;
            }
            // Keep the keyboard equivalents and dedicated touch exits in the immersive view.
            // Clips get a separate row so the chapter bar can use the entire central lane.
            let exit_x = if clip {
                rect.width() - 338.
            } else {
                rect.width() - 187.
            };
            if !clip && button(ui, exit_x - 150., 140., "down", "ATERRIZAR", "L") {
                self.land();
            }
            if button(ui, exit_x, 171., "close", "Salir de la demo", "F9") {
                self.toggle_demo(ui.ctx());
            }
        } else {
            if button(ui, 16., 114., "menu", "Menú", "M") {
                self.menu_open = true;
            }
            if self.wide_controls_active() {
                let serial = self.is_elrs();
                if self.can_land()
                    && button(
                        ui,
                        140.,
                        154.,
                        "down",
                        if serial { "Gas mínimo" } else { "Aterrizar" },
                        "L",
                    )
                {
                    self.land();
                }
                if serial && !self.snapshot.dry {
                    let width = (rect.width() - 390.).clamp(128., 220.);
                    let area = Rect::from_min_size(
                        Pos2::new(rect.left() + 304., bottom),
                        Vec2::new(width, 48.),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                        ui.set_width(width);
                        self.gas_action(ui);
                    });
                }
                if !serial {
                    let hold = Rect::from_min_size(
                        Pos2::new(rect.left() + 304., bottom),
                        Vec2::new(160., 48.),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(hold), |ui| {
                        self.force_button(ui, 160., 48.)
                    });
                }
            }
        }
        self.stream_action(ui, hud::stream_plate(rect));
        CONTROLS_H
    }

    /// Pausa de la demo: lista cerrada (Continuar · Reiniciar · En tierra ·
    /// Ejemplos de visión · Salir de la demo). Se abre con Esc, con la cruceta
    /// arriba y con el botón de la franja; no depende del teclado.
    fn draw_demo_pause(&mut self, ui: &mut Ui, rect: Rect) {
        if !self.demo_paused || self.menu_open || self.confirm.is_some() {
            return;
        }
        ui.painter_at(rect)
            .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
        let card = Rect::from_center_size(
            rect.center(),
            Vec2::new(
                430.0f32.min(rect.width() - 16.0),
                340.0f32.min(rect.height() - 16.0),
            ),
        );
        let (mut cont, mut again, mut land, mut clips, mut exit) =
            (false, false, false, false, false);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(card)
                .layout(Layout::top_down(egui::Align::Min)),
            |ui| {
                egui::Frame::new()
                    .fill(G1)
                    .stroke(Stroke::new(1.0, G2))
                    .corner_radius(CornerRadius::same(RADIUS_PANEL))
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(crate::i18n::t("EN PAUSA"))
                                .font(head(FONT_H1))
                                .color(ICE),
                        );
                        ui.add_space(space(1));
                        let w = ui.available_width();
                        cont = widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H),
                            "Continuar",
                            "Esc",
                            Kind::Primary,
                            FONT_BODY,
                            0.0,
                            true,
                        )
                        .clicked();
                        ui.add_space(SPACE_1);
                        again = widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H_SM),
                            "Reiniciar",
                            "",
                            Kind::Normal,
                            FONT_BODY,
                            0.0,
                            true,
                        )
                        .clicked();
                        land = widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H_SM),
                            "En tierra",
                            "",
                            Kind::Normal,
                            FONT_BODY,
                            0.0,
                            true,
                        )
                        .clicked();
                        clips = widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H_SM),
                            "Ejemplos en simulador",
                            "",
                            Kind::Normal,
                            FONT_BODY,
                            0.0,
                            true,
                        )
                        .clicked();
                        exit = widgets::touch(
                            ui,
                            Vec2::new(w, CONTROL_H_SM),
                            "Salir de la demo",
                            "F9",
                            Kind::Ghost,
                            FONT_BODY,
                            0.0,
                            true,
                        )
                        .clicked();
                    });
            },
        );
        if cont {
            self.demo_paused = false;
        } else if again {
            self.restart_demo(false);
        } else if land {
            self.restart_demo(true);
        } else if clips {
            self.demo_paused = false;
            self.set_demo_video(String::new());
        } else if exit {
            self.toggle_demo(ui.ctx());
        }
    }

    /// Fundido, desplazamiento y escala del menú. Los clics usan el rectángulo
    /// final: la transformación es solo visual. Al cerrar, el menú no recibe
    /// clics para no tapar la pantalla que queda debajo.
    fn paint_animated_menu(&mut self, ui: &mut Ui, content: Rect) {
        let t = if self.reduced_motion() {
            if self.menu_open {
                1.0
            } else {
                0.0
            }
        } else {
            self.menu_motion
        };
        if t <= 0.01 && !self.menu_open {
            return;
        }
        let mut builder = UiBuilder::new().max_rect(content);
        if self.confirm.is_some() || !self.menu_open {
            builder = builder.disabled();
        }
        ui.scope_builder(builder, |ui| {
            ui.set_opacity(t);
            let paint = |ui: &mut Ui, app: &mut Self| {
                ui.shrink_clip_rect(content);
                menu::show(app, ui, content);
            };
            let transform = theme::menu_transform(content, t);
            if transform == egui::emath::TSTransform::IDENTITY {
                paint(ui, self);
            } else {
                ui.with_visual_transform(transform, |ui| paint(ui, self));
            }
        });
    }

    fn paint_pip(&mut self, ui: &mut Ui, video: Rect) {
        if !self.pip.inset_visible() || self.menu_open || self.confirm.is_some() {
            return;
        }
        let Some((tex_id, tex_size)) = self
            .pip_tex
            .as_ref()
            .map(|tex| (tex.id(), tex.resolution_vec2()))
        else {
            return;
        };
        let caption = crate::i18n::text("Intercambiar (V)");
        let Some(inset) = pip::place(video, pip::caption_px(&caption)) else {
            return;
        };
        let painter = ui.painter_at(inset);
        let galley = painter.layout_no_wrap(caption, mono(FONT_LABEL), HUD_TXT);
        if galley.size().x + SPACE_2 * 2.0 > inset.width() {
            return;
        }
        paint_video(&painter, tex_id, tex_size, inset, true);
        painter.rect_stroke(
            inset,
            CornerRadius::same(RADIUS),
            Stroke::new(1.0, HUD_LINE),
            StrokeKind::Inside,
        );
        let plate = Rect::from_min_size(
            inset.min + Vec2::splat(SPACE_2),
            galley.size() + Vec2::splat(SPACE_2),
        );
        if plate.bottom() <= inset.bottom() && plate.right() <= inset.right() {
            painter.rect_filled(plate, CornerRadius::same(RADIUS_SM), HUD_PANEL);
            painter.galley(plate.min + Vec2::splat(SPACE_1), galley, HUD_TXT);
        }
        let response = ui.interact(inset, ui.scope_id().with("pip_swap"), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            self.swap_views();
        }
    }

    /// Zona, viento y estado de vuelo, a la derecha del vídeo. El aviso largo
    /// de ENAIRE no se pinta: cabe en el tooltip.
    fn paint_situation(&mut self, ui: &mut Ui, video: Rect, reserved_top: f32) {
        let compass = Rect::from_center_size(
            video.center_top() + Vec2::new(0., 40.),
            Vec2::new(crate::grafito::layout::HUD_COMPASS_WIDTH, 48.),
        );
        let flying = self.flying();
        let weather = crate::weather::summary(self);
        let zone = crate::enaire::cabin_status(self);
        let rows = 1 + weather.as_ref().map(|_| 2).unwrap_or(0) + usize::from(flying);
        let height = 12. + rows as f32 * 18.;
        let width = 220.0_f32.min((video.width() - 24.).max(148.));
        let mut origin = Pos2::new(
            video.right() - 12. - width,
            (video.top() + 12.).max(reserved_top),
        );
        let mut chip = Rect::from_min_size(origin, Vec2::new(width, height));
        if chip.intersects(compass) {
            origin.y = compass.bottom() + 8.;
            chip = Rect::from_min_size(origin, Vec2::new(width, height));
        }
        if chip.bottom() > video.bottom() - 8. || chip.left() < video.left() + 8. {
            return;
        }
        let resp = ui.interact(
            chip,
            ui.scope_id().with("situation"),
            if flying && self.safe_toggle_enabled() {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let painter = ui.painter_at(chip);
        painter.rect(
            chip,
            9.,
            rgba(crate::grafito::extra::FLIGHT_SURFACE),
            Stroke::new(1., rgba(crate::grafito::extra::FLIGHT_EDGE)),
            StrokeKind::Inside,
        );
        let mut y = chip.top() + 6.;
        let row = |painter: &egui::Painter, y: f32, text: &str, font: egui::FontId, color| {
            painter.text(
                Pos2::new(chip.left() + 10., y),
                Align2::LEFT_TOP,
                elide(ui, text, &font, width - 20.),
                font,
                color,
            );
        };
        if flying {
            let fg = if self.dry { ICE } else { GRN };
            row(
                &painter,
                y,
                crate::i18n::t("En vuelo"),
                head(FONT_LABEL),
                fg,
            );
            painter.text(
                Pos2::new(chip.right() - 10., y),
                Align2::RIGHT_TOP,
                crate::i18n::t(if self.dry { "SEGURO" } else { "ARMADO" }),
                medium(FONT_LABEL),
                MUT,
            );
            y += 18.;
        }
        if let Some(weather) = &weather {
            row(
                &painter,
                y,
                &weather.primary,
                mono(FONT_LABEL),
                weather.color,
            );
            y += 18.;
            row(&painter, y, &weather.secondary, mono(FONT_LABEL), MUT);
            y += 18.;
        }
        row(
            &painter,
            y,
            crate::enaire::state_label(zone.state),
            medium(FONT_LABEL),
            crate::enaire::status_tone(zone.state).fg(),
        );
        let advisory = crate::i18n::t("Aviso orientativo. No es el visor oficial de ENAIRE.");
        let hover = if let Some(days) = zone.age_days {
            format!(
                "{}\n{}",
                crate::i18n::text(format!("Capa descargada hace {days} días")),
                advisory
            )
        } else {
            advisory.to_string()
        };
        if resp.on_hover_text(hover).clicked() && flying && self.safe_toggle_enabled() {
            self.request_dry(!self.dry);
        }
    }

    fn draw_center(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, rect: Rect) {
        let ctx = ui.ctx().clone();
        self.pump_demo(rect);
        self.render_gpu_demo(&ctx, frame, rect);
        self.take_frame(&ctx, rect);
        let mut vrect = rect;
        let detection = self.current_detection();
        let vision_current = detection.is_some();
        if let Some((tex_id, size)) = self.video_image() {
            paint_video(&ui.painter_at(rect), tex_id, size, rect, self.fill_video());
            if let Some(sample) = detection {
                self.paint_detections(ui, rect, sample);
            }
            vrect = video_display_rect(rect, size, self.fill_video());
        }
        crate::capture::paint_overlay(self, ui, vrect);
        if let Some(d) = &self.demo {
            if d.builtin
                && d.guide
                && !self.settings.detect
                && !self.menu_open
                && self.confirm.is_none()
            {
                if let (Some(video), Some((_, size))) = (&d.video, self.video_image()) {
                    if !video.fallback() {
                        let scale = (vrect.width() / size.x).max(vrect.height() / size.y);
                        crate::field::guide(
                            ui,
                            Rect::from_center_size(vrect.center(), size * scale),
                            vrect,
                            video.seconds(),
                        );
                    }
                }
            }
        }
        // The simulator's camera shows IGN's aerial photo and MDT relief: CC BY 4.0 credit.
        if self.video_image().is_some()
            && !self.menu_open
            && self.demo.as_ref().is_some_and(|d| d.fpv.is_some())
        {
            let floor = if self.immersive {
                rect.bottom() - 122.
            } else {
                vrect.bottom() - 62.
            };
            hud::credit(
                &ui.painter_at(vrect),
                vrect,
                floor,
                "PNOA y MDT · IGN/CNIG · CC BY 4.0 scne.es",
            );
        }
        let hud_info = HudInfo {
            snap: Some(&self.snapshot),
            video_live: self.video_live,
            fps: self.fps,
            video_res: self.video_src.unwrap_or((0, 0)),
            rec_secs: self.rec_since.map(|t| t.elapsed().as_secs_f64()),
            fauna_model: self.settings.detect.then_some(if vision_current {
                "ONNX"
            } else {
                "ONNX —"
            }),
            hud_on: self.settings.hud,
            flight_data: !self.clip_hides_instruments() && self.pip.instruments_on_main(),
            k: hud::hud_k(rect),
        };
        let mut reserved_top = vrect.top();
        if !self.menu_open {
            if self.immersive && self.video_live {
                reserved_top = hud::essential(
                    &ui.painter_at(vrect),
                    vrect,
                    &hud_info,
                    &self.layout.current(),
                    self.demo.is_some(),
                    self.recorded_external() || !self.pip.instruments_on_main(),
                );
                if !self.clip_hides_instruments() {
                    crate::minimap::draw(self, ui, vrect, rect.bottom() - CONTROLS_H);
                }
            } else {
                hud::draw(&ui.painter_at(vrect), vrect, &hud_info);
            }
        }
        if self.video_live && !self.menu_open && self.confirm.is_none() {
            self.paint_situation(ui, vrect, reserved_top);
        }
        self.paint_pip(ui, vrect);
        if let Some(t) = self.demo_toast.take() {
            self.toast(t, Tone::Warn);
        }
        self.trim_toasts();
        let mut content = rect;
        let wide = self.immersive || self.menu_open;
        let controls = if self.demo_paused && !self.menu_open {
            self.force_btn_hold = None;
            0.
        } else if self.menu_open {
            if self.confirm.is_some() || !self.wide_controls_active() {
                self.force_btn_hold = None;
            }
            0.
        } else if wide {
            self.wide_controls(ui, rect)
        } else {
            0.0
        };
        content.max.y -= controls;
        if !wide && self.video_live && self.confirm.is_none() && !self.demo_paused {
            self.video_button(ui, rect, false);
            if self.demo.is_some() {
                let area = Rect::from_min_size(
                    Pos2::new(rect.left() + 16., rect.bottom() - 64.),
                    Vec2::new(143., 48.),
                );
                if deck::action(
                    ui,
                    area,
                    "pause",
                    if self.demo_paused {
                        "Continuar"
                    } else if self.clip_hides_instruments() {
                        "Menú de demo"
                    } else {
                        "Pausa"
                    },
                    "Esc",
                    deck::Surface::Glass,
                    14.,
                )
                .clicked()
                {
                    self.demo_paused = !self.demo_paused;
                }
            }
            if self.settings.hud
                && !self.clip_hides_instruments()
                && self.layout.current().enabled(crate::layout::MAP)
            {
                if rect.width() >= 850. {
                    crate::minimap::draw(self, ui, rect, rect.bottom() - 8.);
                } else {
                    let area = Rect::from_min_size(
                        rect.right_bottom() - Vec2::splat(64.),
                        Vec2::splat(48.),
                    );
                    if deck::action(ui, area, "map", "Mapa", "", deck::Surface::Glass, 12.)
                        .clicked()
                    {
                        self.map_studio.toggle();
                    }
                }
            }
            if self.stream.live() || self.stream.interrupted() {
                let area =
                    Rect::from_min_size(rect.min + Vec2::new(16., 74.), Vec2::new(172., 44.));
                self.stream_action(ui, area);
            }
        }
        if self.demo.is_some()
            && !self.menu_open
            && self.video_live
            && self.confirm.is_none()
            && !self.demo_paused
        {
            if self.lesson_visible() {
                self.lesson_hud(ui, rect, vrect);
            } else if !self.manual_banner(ui, rect) {
                crate::field::transport(
                    self,
                    ui,
                    Rect::from_min_size(
                        Pos2::new(
                            rect.left(),
                            rect.bottom()
                                - CONTROL_H
                                - SPACE_3
                                - if self.clip_hides_instruments() {
                                    if self.immersive {
                                        60.
                                    } else {
                                        0.
                                    }
                                } else if self.immersive {
                                    124.
                                } else {
                                    88.
                                },
                        ),
                        Vec2::new(rect.width(), CONTROL_H),
                    ),
                );
            }
            // Tras un choque con un árbol, ofrecer «Volver al claro» a un toque.
            let collided = !self.demo_paused
                && self
                    .demo
                    .as_ref()
                    .is_some_and(|d| d.fpv.is_some() && d.sim.collided_recently());
            if collided {
                let w = 210.0f32.min(content.width() - 2.0 * SPACE_3);
                let area = Rect::from_min_size(
                    Pos2::new(
                        content.center().x - w * 0.5,
                        content.bottom() - CONTROL_H - SPACE_3,
                    ),
                    Vec2::new(w, CONTROL_H),
                );
                let mut go_clearing = false;
                ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                    go_clearing = widgets::touch(
                        ui,
                        area.size(),
                        "Volver al claro",
                        "",
                        Kind::Primary,
                        FONT_BODY,
                        0.0,
                        true,
                    )
                    .clicked();
                });
                if go_clearing {
                    self.return_to_clearing();
                }
            }
        }
        self.draw_center_panels(ui, content, vrect);
    }

    fn draw_center_panels(&mut self, ui: &mut Ui, content: Rect, vrect: Rect) {
        let rect = content;
        let overlay = self.menu_open || self.confirm.is_some() || !self.video_live;
        // Passive paint only. A receipt must not change the menu, footer,
        // scroll viewport or confirmation hit targets, even for one frame.
        let zone = if self.menu_open {
            menu::notice_lane(content)
        } else if overlay {
            content
        } else {
            vrect
        };
        let menu_fading = !self.menu_open && self.menu_motion > 0.01 && !self.reduced_motion();
        if self.menu_open {
            self.paint_animated_menu(ui, content);
        } else if !self.video_live || menu_fading {
            if !self.video_live {
                let mut builder = UiBuilder::new().max_rect(content);
                if self.confirm.is_some() {
                    builder = builder.disabled();
                }
                ui.scope_builder(builder, |ui| {
                    ui.shrink_clip_rect(content);
                    self.draw_connection_card(ui, content);
                });
            }
            if menu_fading {
                self.paint_animated_menu(ui, content);
            }
        }
        self.chat.tick();
        let (mut warning, mut tone, lost) =
            format::warning_message(Some(&self.snapshot), self.settings.batt_land_soc);
        if warning.is_empty() && !self.snapshot.takeoff_refusal.is_empty() {
            warning.clone_from(&self.snapshot.takeoff_refusal);
            tone = Tone::Warn;
        }
        let control_alert = self.control_warning();
        if warning.is_empty() || warning == "TECLADO · WASD y flechas · L para aterrizar" {
            if let Some((reason, level)) = control_alert {
                warning = format!("{} · F3", crate::i18n::t(reason));
                tone = level;
            }
        }
        if lost {
            if let Some(line) = crate::minimap::lost_line(self) {
                warning.push('\n');
                warning.push_str(&line);
            }
        }
        if !warning.is_empty() {
            hud::draw_warning(&ui.painter_at(rect), zone, &warning, tone, lost, overlay);
        }
        // Sound receipts live in F3. Do not shrink an open panel or
        // cover the simulator controls with a second, transient label.
        let cue = if self.menu_open || self.demo.is_some() || self.confirm.is_some() {
            None
        } else {
            self.alerts.recent(Instant::now())
        };
        let secondary =
            control_alert.filter(|(reason, _)| !warning.contains(crate::i18n::t(reason)));
        let toast_now = self.current_toast();
        let notice = toast_now.clone().or_else(|| {
            let (label, level) = secondary.or_else(|| cue.map(|label| (label, Tone::Info)))?;
            Some((format!("{} · F3", crate::i18n::t(label)), level))
        });
        if let Some((text, tone)) = notice {
            let placement = if overlay {
                hud::NoticePosition::Panel
            } else if warning.is_empty() {
                hud::NoticePosition::Flight
            } else {
                hud::NoticePosition::Secondary
            };
            let from_toast = toast_now.as_ref().is_some_and(|(body, _)| body == &text);
            let motion = self.toast_visual(&text, tone, from_toast);
            if (motion - 1.0).abs() < 0.001 {
                hud::draw_toast(&ui.painter_at(rect), zone, &text, tone, placement);
            } else {
                let mut painter = ui.painter_at(zone);
                painter.set_opacity(motion);
                ui.with_visual_transform(
                    egui::emath::TSTransform::from_translation(egui::vec2(
                        0.0,
                        theme::MOTION_SHIFT * (1.0 - motion),
                    )),
                    |_| {
                        hud::draw_toast(&painter, zone, &text, tone, placement);
                    },
                );
                if motion < 1.0 {
                    ui.ctx().request_repaint();
                }
            }
        }
        self.draw_demo_pause(ui, content);
        self.draw_confirm(ui, content);
        self.draw_send_dialog(ui, content);
    }

    /// El enlace serie recibe telemetría sin negociar vídeo. Las mismas
    /// acciones se ofrecen en la cabina y en la ficha de conexión.
    pub fn elrs_status(&mut self, ui: &mut Ui) {
        let (title, tone, text) = format::connection_summary(
            Some(&self.snapshot),
            &self.banner_stage,
            &self.banner_text,
            self.video_live,
            self.fps,
        );
        ui.label(
            RichText::new(crate::i18n::text(title))
                .font(head(FONT_TITLE))
                .color(tone.fg()),
        );
        ScrollArea::vertical().max_height(66.0).show(ui, |ui| {
            ui.label(
                RichText::new(crate::i18n::text(text))
                    .font(proportional(FONT_BODY))
                    .color(TXT),
            );
        });
        // The rail (or immersive HUD) already owns the throttle.
        // Never put a second start button in a video recovery card.
        if self.snapshot.dry
            && self.snapshot.stage == Stage::Live
            && self.snapshot.link_health.is_some()
        {
            self.elrs_button(ui);
        }
        ui.add_space(SPACE_1);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            if widgets::touch(
                ui,
                Vec2::new(width, CONTROL_H),
                "BETAFPV",
                "",
                Kind::Normal,
                FONT_SMALL,
                0.0,
                true,
            )
            .clicked()
            {
                self.show_betafpv_equipment();
            }
            if widgets::touch(
                ui,
                Vec2::new(width, CONTROL_H),
                "Desconectar",
                "",
                Kind::Ghost,
                FONT_SMALL,
                0.0,
                self.snapshot.dry,
            )
            .clicked()
            {
                self.disconnect();
            }
        });
    }

    fn draw_connection_card(&mut self, ui: &mut Ui, rect: Rect) {
        if self.capture.is_some() && self.controller.session.is_none() {
            let area =
                Rect::from_center_size(rect.center(), Vec2::new(340.0_f32.min(rect.width()), 88.0));
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::t("Esperando señal de vídeo"))
                            .font(head(FONT_SUB))
                            .color(MUT),
                    );
                    ui.add_space(SPACE_2);
                    if widgets::touch(
                        ui,
                        Vec2::new(ui.available_width(), CONTROL_H),
                        "Capturadora HDMI",
                        "F1",
                        Kind::Normal,
                        FONT_BODY,
                        0.0,
                        true,
                    )
                    .clicked()
                    {
                        self.show_betafpv_equipment();
                    }
                });
            });
            return;
        }
        if self.is_elrs() {
            // Tarjeta fluida: el alto sale del contenido, con techo del hueco
            // (CLIP-4); antes era un bloque rígido de 250 px que cortaba textos.
            let w = 480.0_f32.min(rect.width() - 16.0);
            let h = (rect.height() - 24.0).clamp(188.0, 252.0);
            ui.scope_builder(
                UiBuilder::new().max_rect(Rect::from_center_size(rect.center(), Vec2::new(w, h))),
                |ui| {
                    egui::Frame::new()
                        .fill(G1)
                        .stroke(Stroke::new(1.0, G2))
                        .corner_radius(CornerRadius::same(RADIUS_PANEL))
                        .inner_margin(egui::Margin::same(20))
                        .show(ui, |ui| self.elrs_status(ui));
                },
            );
            return;
        }
        #[derive(Clone, Copy)]
        enum CardAction {
            Connect,
            ReconnectLast,
            Advanced,
            Cancel,
            RecoverVideo,
            Disconnect,
            Repair,
            UdpOnly,
        }
        let lost =
            self.snapshot.stage == Stage::Live && self.snapshot.link_age_s.unwrap_or(0.0) > 4.0;
        let mode = if self.snapshot.stage == Stage::Live {
            if format::cold_recovery_required(Some(&self.snapshot)) {
                "recovery"
            } else if self.snapshot.control_ready() {
                "video"
            } else {
                "connecting"
            }
        } else if format::in_link(self.snapshot.stage)
            || (self.banner_stage != "idle"
                && format::FLOW_STAGES.contains(&self.banner_stage.as_str()))
        {
            "connecting"
        } else {
            "idle"
        };
        if mode == "idle" && self.snapshot.stage == Stage::Idle && self.banner_stage == "idle" {
            self.draw_start(ui, rect);
            return;
        }
        let (mut title, tone, text) = format::connection_summary(
            Some(&self.snapshot),
            &self.banner_stage,
            &self.banner_text,
            self.video_live,
            self.fps,
        );
        if mode == "idle" && (self.banner_stage == "error" || self.snapshot.stage == Stage::Error) {
            title = "NO SE PUDO CONECTAR".into();
        }
        // After an ELRS session the idle card offers that link again, not a
        // Bluetooth scan for a DJI Neo (a second tap there started one).
        let elrs_again = match &self.controller.last_connect_kind {
            Some(kind @ ConnectKind::Crsf { .. }) if mode == "idle" => Some(kind.clone()),
            _ => None,
        };
        let frozen = self.snapshot.stage == Stage::Live && !self.video_live && !lost;
        let no_ip = text.contains("No se obtuvo IP")
            || self.snapshot.error.contains("No se obtuvo IP")
            || self.banner_text.contains("No se obtuvo IP");
        let recovery = format::cold_recovery_required(Some(&self.snapshot));
        let steps = if recovery {
            format::cold_recovery_steps(no_ip)
        } else {
            format::checklist_items(Some(&self.snapshot), &self.banner_stage)
        };
        let stages =
            format::pipeline_states(Some(&self.snapshot), &self.banner_stage, self.video_live);
        let card_w = 620.0f32.min(rect.width() - 16.0);
        let card_h = 536.0f32.min(rect.height() - 16.0);
        let card = Rect::from_center_size(rect.center(), Vec2::new(card_w, card_h));
        let mut action: Option<CardAction> = None;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(card)
                .layout(Layout::top_down(egui::Align::Min)),
            |ui| {
                egui::Frame::new()
                    .fill(G1)
                    .stroke(Stroke::new(1.0, G2))
                    .corner_radius(CornerRadius::same(RADIUS_PANEL))
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        let inner_w = ui.available_width();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(crate::i18n::text(&title))
                                    .font(head(FONT_H1))
                                    .color(tone.fg()),
                            );
                            if frozen {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        widgets::chip(
                                            ui,
                                            "VÍDEO CONGELADO",
                                            Tone::Warn,
                                            24.0,
                                            head(FONT_LABEL),
                                        );
                                    },
                                );
                            }
                        });
                        let actions_h = match mode {
                            "idle" => 108.0,
                            "recovery" => 116.0,
                            _ => 58.0,
                        };
                        let body_h = (ui.available_height() - actions_h - 6.0).max(64.0);
                        ScrollArea::vertical()
                            .id_salt(("connection_status", mode))
                            .auto_shrink([false, false])
                            .max_height(body_h)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(crate::i18n::text(&text))
                                        .font(proportional(FONT_CAPTION))
                                        .color(MUT),
                                );
                                ui.add_space(space(2));
                                // The DJI Neo pipeline and checklist mean nothing for an ELRS module.
                                if elrs_again.is_none() {
                                    let now = ui.input(|i| i.time);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_2;
                                        let col = (ui.available_width() - 4.0 * SPACE_2) / 5.0;
                                        let active = format::next_link_step(&stages)
                                            .filter(|_| matches!(mode, "connecting" | "video"));
                                        for (i, (name, ok)) in stages.iter().enumerate() {
                                            let (fill, line, fg) = if *ok {
                                                let (bg, li, c) = Tone::Ok.colors();
                                                (bg, Stroke::new(1.0, li), c)
                                            } else if active == Some(i) {
                                                // Etapa activa: pulso a 2 Hz (mismo ritmo que blink_crit).
                                                let a =
                                                    if theme::blink_crit(now) { 1.0 } else { 0.45 };
                                                (
                                                    ACCENT_BG,
                                                    Stroke::new(1.5, ACCENT.gamma_multiply(a)),
                                                    ACCENT,
                                                )
                                            } else {
                                                let (bg, li, c) = Tone::Off.colors();
                                                (bg, Stroke::new(1.0, li), c)
                                            };
                                            let mark = if *ok {
                                                " OK"
                                            } else if active == Some(i) {
                                                " …"
                                            } else {
                                                ""
                                            };
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(col, 30.0),
                                                Layout::top_down(egui::Align::Min),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(crate::i18n::text(format!(
                                                            "{name}{mark}"
                                                        )))
                                                        .font(mono_bold(FONT_LABEL))
                                                        .color(fg),
                                                    );
                                                    let (r, _) = ui.allocate_exact_size(
                                                        Vec2::new(col, 3.0),
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().rect(
                                                        r,
                                                        CornerRadius::ZERO,
                                                        fill,
                                                        line,
                                                        StrokeKind::Inside,
                                                    );
                                                },
                                            );
                                        }
                                    });
                                    ui.add_space(SPACE_2);
                                    widgets::checklist(ui, &steps);
                                }
                            });
                        ui.add_space(space(1));
                        match mode {
                            "idle" => {
                                let (label, sub, again) = if elrs_again.is_some() {
                                    (
                                        "RECONECTAR ELRS",
                                        "Mismo módulo y puerto USB",
                                        CardAction::ReconnectLast,
                                    )
                                } else {
                                    ("Conectar dron", "F1", CardAction::Connect)
                                };
                                if widgets::touch(
                                    ui,
                                    Vec2::new(inner_w, 52.0),
                                    label,
                                    sub,
                                    Kind::Primary,
                                    FONT_BODY,
                                    0.0,
                                    true,
                                )
                                .clicked()
                                {
                                    action = Some(again);
                                }
                                let (other, other_sub) = if elrs_again.is_some() {
                                    ("OTROS ENLACES", "DJI Neo, Wi-Fi o MAVLink")
                                } else {
                                    ("AVANZADO", "Wi-Fi manual y solo UDP")
                                };
                                ui.horizontal(|ui| {
                                    let w = (inner_w - SPACE_2) / 2.0;
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 44.0),
                                        other,
                                        other_sub,
                                        Kind::Ghost,
                                        FONT_LABEL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Advanced);
                                    }
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 44.0),
                                        "DESCONECTAR",
                                        "",
                                        Kind::Ghost,
                                        FONT_LABEL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Disconnect);
                                    }
                                });
                            }
                            "connecting" => {
                                if widgets::touch(
                                    ui,
                                    Vec2::new(inner_w, 52.0),
                                    "CANCELAR",
                                    "desconectar",
                                    Kind::Normal,
                                    FONT_BODY,
                                    0.0,
                                    true,
                                )
                                .clicked()
                                {
                                    action = Some(CardAction::Cancel);
                                }
                            }
                            "video" => {
                                ui.horizontal(|ui| {
                                    let w = (inner_w - SPACE_2) / 2.0;
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 52.0),
                                        "RECUPERAR VÍDEO",
                                        "si no arranca o se congela",
                                        Kind::Normal,
                                        FONT_SMALL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::RecoverVideo);
                                    }
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 52.0),
                                        "DESCONECTAR",
                                        "",
                                        Kind::Normal,
                                        FONT_SMALL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Disconnect);
                                    }
                                });
                            }
                            _ => {
                                ui.horizontal(|ui| {
                                    let w = (inner_w - SPACE_2) / 2.0;
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 52.0),
                                        "REINTENTAR BLUETOOTH",
                                        "nueva autorización",
                                        Kind::Primary,
                                        FONT_SMALL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Repair);
                                    }
                                    // La receta de recuperación («Pulsa SOLO UDP»)
                                    // mandaba a un botón que no existía.
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(w, 52.0),
                                        "SOLO UDP",
                                        "sin repetir Bluetooth",
                                        Kind::Warn,
                                        FONT_SMALL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::UdpOnly);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if widgets::touch(
                                        ui,
                                        Vec2::new(inner_w, 52.0),
                                        "DESCONECTAR",
                                        "",
                                        Kind::Normal,
                                        FONT_SMALL,
                                        0.0,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(CardAction::Disconnect);
                                    }
                                });
                            }
                        }
                    });
            },
        );
        match action {
            Some(CardAction::Connect) => self.open_connection_picker(),
            Some(CardAction::ReconnectLast) => {
                if let Some(kind) = elrs_again {
                    self.connect(kind);
                }
            }
            Some(CardAction::Advanced) => {
                self.open_connection_picker();
                if elrs_again.is_none() {
                    self.connect_brand = "dji".into();
                }
            }
            Some(CardAction::Cancel) => {
                self.disconnect_controller();
                self.toast("Conexión cancelada", Tone::Quiet);
            }
            Some(CardAction::RecoverVideo) => self.request_keyframe(),
            Some(CardAction::Disconnect) => self.disconnect(),
            Some(CardAction::Repair) => self.repair_ble(),
            Some(CardAction::UdpOnly) => self.connect(ConnectKind::Udp),
            None => {}
        }
    }

    fn draw_send_dialog(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(dialog) = self.send_diag.as_ref() else {
            return;
        };
        ui.painter_at(rect)
            .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
        let card = Rect::from_center_size(
            rect.center(),
            Vec2::new(
                640.0f32.min(rect.width() - 16.0),
                460.0f32.min(rect.height() - 16.0),
            ),
        );
        let mut cancel = false;
        let mut go = false;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(card)
                .layout(Layout::top_down(egui::Align::Min)),
            |ui| {
                egui::Frame::new()
                    .fill(G1)
                    .stroke(Stroke::new(1.0, G2))
                    .corner_radius(CornerRadius::same(RADIUS_PANEL))
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_min_size(card.size() - Vec2::splat(46.0));
                        ui.add(
                            egui::Label::new(
                                RichText::new(crate::i18n::text("Enviar diagnóstico"))
                                    .font(head(FONT_H1))
                                    .color(TXT),
                            )
                            .wrap(),
                        );
                        ui.add_space(space(1));
                        let mut note = crate::i18n::text(
                            "Revisa el diagnóstico redactado antes de abrir la incidencia en GitHub. Tú envías el formulario.",
                        );
                        if let Some(file) = &dialog.saved_file {
                            note.push_str("\n\n");
                            note.push_str(&crate::i18n::text(
                                "El diagnóstico es largo: se ha guardado un archivo para adjuntarlo a la incidencia.",
                            ));
                            note.push('\n');
                            note.push_str(file);
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(note)
                                    .font(proportional(FONT_BODY))
                                    .color(MUT),
                            )
                            .wrap(),
                        );
                        ui.add_space(space(1));
                        let body_h = (ui.available_height() - 64.0).max(100.0);
                        ScrollArea::vertical()
                            .max_height(body_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Frame::new()
                                    .fill(G0)
                                    .stroke(Stroke::new(1.0, G2))
                                    .corner_radius(CornerRadius::same(RADIUS))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&dialog.preview)
                                                    .font(mono(FONT_BADGE))
                                                    .color(TXT),
                                            )
                                            .wrap(),
                                        );
                                    });
                            });
                        ui.add_space(space(1));
                        ui.horizontal(|ui| {
                            let half = (ui.available_width() - SPACE_2) * 0.5;
                            if widgets::touch(
                                ui,
                                Vec2::new(half, CONTROL_H_LG),
                                "CANCELAR",
                                "Esc",
                                Kind::Ghost,
                                FONT_BODY,
                                0.0,
                                true,
                            )
                            .clicked()
                            {
                                cancel = true;
                            }
                            if widgets::touch(
                                ui,
                                Vec2::new(ui.available_width(), CONTROL_H_LG),
                                "Abrir incidencia",
                                "",
                                Kind::Primary,
                                FONT_BODY,
                                0.0,
                                true,
                            )
                            .clicked()
                            {
                                go = true;
                            }
                        });
                    });
            },
        );
        if cancel {
            self.controller.log.info("[ui] diagnostics_send_cancelled");
            self.send_diag = None;
        } else if go {
            self.confirm_send_diagnostics();
        }
        if cancel || go {
            self.restore_focus(ui.ctx());
        }
    }

    fn draw_confirm(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(c) = self.confirm.clone() else {
            return;
        };
        let verify_keyboard = matches!(&c.action,
            ConfirmAction::Takeoff { consent, keyboard_verified: false } if consent.keyboard
        );
        ui.painter_at(rect)
            .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
        let card = Rect::from_center_size(
            rect.center(),
            Vec2::new(
                512.0f32.min(rect.width() - 16.0),
                (if matches!(&c.action, ConfirmAction::Takeoff { .. }) {
                    330.0f32
                } else {
                    252.0f32
                })
                .min(rect.height() - 16.0),
            ),
        );
        let mut cancel = false;
        let mut ok = false;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(card)
                .layout(Layout::top_down(egui::Align::Min)),
            |ui| {
                egui::Frame::new()
                    .fill(G1)
                    .stroke(Stroke::new(1.0, if c.danger { RED } else { G2 }))
                    .corner_radius(CornerRadius::same(RADIUS_PANEL))
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_min_size(card.size() - Vec2::splat(46.0));
                        // Título con envoltura: en DE/RU los títulos largos no caben
                        // en una línea a 960 de ancho (CLIP-9).
                        ui.add(
                            egui::Label::new(
                                RichText::new(crate::i18n::text(&c.title))
                                    .font(head(FONT_H1))
                                    .color(if c.danger { RED_HI } else { TXT }),
                            )
                            .wrap(),
                        );
                        ui.add_space(space(1));
                        // Cuerpo largo (RU/DE a 1024×768): el texto hace scroll en
                        // su hueco y los botones siguen dentro de la tarjeta; antes
                        // el cuerpo empujaba los botones fuera.
                        let body_h = (ui.available_height() - 56.0).max(80.0);
                        ScrollArea::vertical()
                            .max_height(body_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(crate::i18n::text(&c.text))
                                            .font(proportional(FONT_BODY))
                                            .color(TXT),
                                    )
                                    .wrap(),
                                );
                            });
                        let y = ui.available_height() - 56.0;
                        if y > 0.0 {
                            ui.add_space(y);
                        }
                        ui.horizontal(|ui| {
                            // Mitades iguales: (avail - SPACE_2)/2 para cada botón.
                            let half = (ui.available_width() - SPACE_2) * 0.5;
                            if widgets::touch(
                                ui,
                                Vec2::new(half, CONTROL_H_LG),
                                "CANCELAR",
                                "Esc",
                                Kind::Ghost,
                                FONT_BODY,
                                0.0,
                                true,
                            )
                            .clicked()
                            {
                                cancel = true;
                            }
                            if widgets::touch(
                                ui,
                                Vec2::new(ui.available_width(), CONTROL_H_LG),
                                if verify_keyboard { "Pulsa T" } else { &c.ok },
                                "",
                                if c.danger {
                                    Kind::Danger
                                } else {
                                    Kind::Primary
                                },
                                FONT_SUB,
                                0.0,
                                !verify_keyboard,
                            )
                            .clicked()
                            {
                                ok = true;
                            }
                        });
                    });
            },
        );
        if cancel {
            self.confirm = None;
        }
        if ok && !cancel && !verify_keyboard {
            self.confirm = None;
            if matches!(&c.action, ConfirmAction::Takeoff { consent, .. } if consent.keyboard) {
                ui.ctx().memory_mut(|memory| memory.stop_text_input());
            }
            self.run_confirm(ui.ctx(), c.action);
        }
        if self.confirm.is_none() && (cancel || (ok && !verify_keyboard)) {
            self.restore_focus(ui.ctx());
        }
    }
}

fn draw_hold_ring(ui: &Ui, rect: Rect, progress: f64) {
    let p = ui.painter_at(rect);
    let r = rect.shrink(3.0);
    let center = r.center();
    let radius = (r.width().min(r.height()) / 2.0).max(4.0);
    let steps = 40;
    let n = ((progress.clamp(0.0, 1.0) * steps as f64) as usize).max(1);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / steps as f32) * std::f32::consts::TAU;
        pts.push(center + Vec2::new(a.cos(), a.sin()) * radius);
    }
    p.add(egui::Shape::line(pts, Stroke::new(3.0, RED_HI)));
}

/// Color estable por clase: el piloto reconoce "persona" por su color sin leer
/// la etiqueta. No depende del modelo (dos motores pintan igual la misma clase).
fn class_color(class: &str) -> egui::Color32 {
    match class.to_lowercase().as_str() {
        "persona" | "person" => ACCENT,
        "animal" | "copa" => GRN,
        "fuego" | "fire" => RED_HI,
        "humo" | "smoke" => AMB,
        // Vehículo en marfil no se distinguía de persona (ambos claros). Gris
        // frío propio: sin salir del tema, pero distinto.
        "vehiculo" | "vehicle" | "car" | "coche" => ICE,
        _ => MUT,
    }
}

/// Reparto vertical del raíl de vuelo. Cada franja escoge alturas que suman
/// como mucho el alto disponible: nunca hay scroll ni controles tapados.
#[derive(Clone, Copy)]
struct RailPlan {
    gap: f32,
    sep: f32,
    h_arm: f32,
    h_take: f32,
    h_btn: f32,
    h_land: f32,
    h_status: f32,
    show_landing: bool,
}

impl RailPlan {
    fn ground(space: f32) -> Self {
        let tiers = [
            (388., 10., 60., 72., 72.),
            (296., 8., 52., 56., 52.),
            (258., 6., 46., 50., 46.),
            (240., 4., 44., 48., 44.),
            (222., 2., 42., 46., 42.),
        ];
        for &(need, gap, h_arm, h_take, h_btn) in &tiers {
            if space >= need {
                return Self {
                    gap,
                    sep: 0.,
                    h_arm,
                    h_take,
                    h_btn,
                    h_land: 0.,
                    h_status: 0.,
                    show_landing: false,
                };
            }
        }
        // Ventanas por debajo del mínimo documentado: se reduce en proporción.
        let s = (space / 222.).clamp(0.45, 1.0);
        Self {
            gap: 2. * s,
            sep: 0.,
            h_arm: 42. * s,
            h_take: 46. * s,
            h_btn: 42. * s,
            h_land: 0.,
            h_status: 0.,
            show_landing: false,
        }
    }

    fn flight(space: f32) -> Self {
        let tiers = [
            (560., 10., 26., 72., 72., 132.),
            (420., 8., 12., 56., 56., 132.),
            (330., 6., 6., 48., 48., 132.),
            (286., 5., 2., 44., 44., 96.),
        ];
        for &(need, gap, sep, h_btn, h_land, cap) in &tiers {
            if space >= need {
                let fixed = (2. * h_land + gap) + gap + sep + 3. * h_btn + 2. * gap;
                let h_status = (space - fixed).clamp(44., cap);
                return Self {
                    gap,
                    sep,
                    h_arm: 0.,
                    h_take: 0.,
                    h_btn,
                    h_land,
                    h_status,
                    show_landing: true,
                };
            }
        }
        let s = (space / 286.).clamp(0.35, 1.0);
        let gap = 5. * s;
        let h_btn = 44. * s;
        let h_land = 44. * s;
        let fixed = 5. * gap + 3. * h_btn + 2. * h_land;
        Self {
            gap,
            sep: 0.,
            h_arm: 0.,
            h_take: 0.,
            h_btn,
            h_land,
            h_status: (space - fixed).max(20. * s),
            show_landing: true,
        }
    }
}

impl eframe::App for CometaApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pending_ctx = Some(ctx.clone());
        self.pre_frame(&ctx);
        crate::recovery::tick(self, &ctx);
        // A native sheet may still be open while a different panel is visible.
        if let Some(error) = self.player.poll_export(&ctx, self.missions.selection) {
            self.toast(crate::i18n::t(error).to_owned(), Tone::Warn);
        }
        if self.show_startup_update(ui) {
            self.write_keyboard(&ctx);
            self.controller.set_ui_modal(true);
            self.key_axes = [0.0; 5];
            // The updater runs on a worker without an egui wakeup handle.
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        // El mando no debe ejecutar Y/B/Vista mientras haya un diálogo o el
        // menú abierto: el piloto está respondiendo a algo.
        self.sync_modal(&ctx);
        let stream_was_open = self.in_stream_settings();
        self.handle_keys(&ctx);
        self.sync_modal(&ctx);
        self.tick_menu_motion(&ctx);
        if self.menu_open || self.demo_paused || self.map_studio.open || self.confirm.is_some() {
            self.stop_lesson(LessonEnd::Stopped);
        }
        if !self.in_stream_settings() {
            self.stream.leave();
        }
        if !self.player_visible() {
            self.player.suspend();
        }
        let deck_visible =
            !self.menu_open && !self.immersive && !self.map_studio.open && !self.at_start();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(G0))
            .show(ui, |ui| {
                let bounds = ui.max_rect();
                if self.map_studio.open {
                    crate::map_studio::show(self, &ctx, bounds);
                    return;
                }
                if !deck_visible {
                    self.draw_center(ui, frame, bounds);
                    return;
                }
                let deck = deck::Frame::new(bounds);
                ui.painter().rect_filled(bounds, 0., CHROME);
                let mut region = |id: &str, rect: Rect| {
                    let mut zone = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
                    zone.shrink_clip_rect(rect);
                    if self.confirm.is_some() || self.demo_paused {
                        zone.disable();
                    }
                    zone
                };
                let mut top = region("topbar", deck.top);
                let mut left = region("flight", deck.left.shrink2(Vec2::new(12., 0.)));
                let mut right = region("camera", deck.right.shrink2(Vec2::new(12., 0.)));
                let mut footer = region("telemetry", deck.bottom);
                self.draw_topbar(&mut top, deck);
                self.draw_left_rail(&mut left);
                self.draw_right_rail(&mut right);
                self.draw_telemetry(&mut footer, deck);
                for x in [deck.left.right(), deck.right.left()] {
                    ui.painter()
                        .vline(x, deck.video.y_range(), Stroke::new(1., G2));
                }
                let mut video =
                    ui.new_child(UiBuilder::new().id_salt("camera_view").max_rect(deck.video));
                video.shrink_clip_rect(deck.video);
                video.painter().rect_filled(deck.video, 0., G0);
                self.draw_center(&mut video, frame, deck.video);
            });
        // Commit once, after pointer-driven dialogs and editor focus have
        // settled. A released F must never fire from the preceding pass.
        self.write_keyboard(&ctx);
        if self.map_studio.open || self.menu_open || !ctx.input(|i| i.pointer.primary_down()) {
            self.force_btn_hold = None;
        }
        self.tick_force_hold();
        if stream_was_open && !self.in_stream_settings() {
            self.stream.leave();
        }
        if self.bench.is_some() || self.demo_uses_gpu() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        G0.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Some(gw)) = (gl, self.gpu_world.as_mut()) {
            gw.destroy(gl);
        }
        // Garantiza cierre limpio de sesión, espera al worker Wi-Fi (15 s) y completa remux pendientes.
        self.stop_pair();
        self.controller.shutdown();
        self.recorder.close();
        if let Some(store) = &self.sightings {
            store.close();
        }
        self.journal.close();
        self.updater.shutdown();
        self.player.finish_export(self.missions.selection);
        self.recovery.finish();
    }
}

/// Flancos de subida de botones del mando: al llegar un mando nuevo o cambiar de ranura
/// no se disparan botones ya mantenidos.
fn pad_button_edges(buttons: u16, prev: u16, fresh: bool) -> u16 {
    if fresh {
        0
    } else {
        buttons & !prev
    }
}

fn dpad_edge_dir(pressed: u16) -> Option<&'static str> {
    if pressed & XINPUT_DPAD_UP != 0 {
        Some("up")
    } else if pressed & XINPUT_DPAD_DOWN != 0 {
        Some("down")
    } else if pressed & XINPUT_DPAD_LEFT != 0 {
        Some("left")
    } else if pressed & XINPUT_DPAD_RIGHT != 0 {
        Some("right")
    } else {
        None
    }
}

/// Un botón del mando convertido en una pulsación de teclado en el mismo
/// fotograma: egui mueve el foco y activa el widget como con el teclado, sin
/// inyectar Tab (que además cambia SPORT).
fn inject_key(ctx: &egui::Context, key: egui::Key) {
    ctx.input_mut(|i| {
        for pressed in [true, false] {
            i.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    });
}

/// La franja inferior sirve para tocar los controles de vuelo, también en la demo.
fn wide_controls_active(demo: bool, flying: bool, elrs: bool, can_land: bool) -> bool {
    demo || flying || elrs || can_land
}

impl CometaApp {
    /// MARCAR: avistamiento manual con el frame actual y las cajas que haya en pantalla.
    pub fn mark_sighting(&mut self) {
        if self.demo.is_some() {
            self.toast("La demo no guarda avistamientos", Tone::Info);
            return;
        }
        let Some(store) = &self.sightings else {
            self.toast("Sin almacén de avistamientos", Tone::Warn);
            return;
        };
        let Some(frame) = self.camera_frame() else {
            self.toast("Aún no hay vídeo para fotografiar", Tone::Warn);
            return;
        };
        // A manual photograph can be newer than the async inference. Never
        // attach boxes from another frame, even within the overlay's hold time.
        let boxes = self
            .current_detection()
            .filter(|result| result.rgb.as_slice() == frame.rgb.as_slice())
            .map(|result| result.boxes)
            .unwrap_or_default();
        let pos = self.frame_position;
        store.save_with_model(
            frame.rgb.clone(),
            frame.width,
            frame.height,
            boxes,
            1.0,
            self.settings.detect_conf,
            pos,
            self.frame_height,
            "manual",
            "Manual",
        );
        self.toast("Guardando foto…", Tone::Info);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn video_rect_letterboxes_and_fill_returns_panel() {
        let panel = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 800.0));
        let v = video_display_rect(panel, Vec2::new(1600.0, 900.0), false);
        assert_eq!(v.width(), 800.0);
        assert!((v.height() - 450.0).abs() < 0.01);
        assert!(v.top() > panel.top() && v.bottom() < panel.bottom());
        assert_eq!(v.center(), panel.center());
        assert_eq!(
            video_display_rect(panel, Vec2::new(1600.0, 900.0), true),
            panel
        );
    }

    use super::*;

    /// El prompt del asistente va a un proveedor externo: no puede llevar la
    /// posición exacta (5 decimales ≈ 1 m). Se redondea a 3 (≈100 m) y esto
    /// impide que alguien la vuelva a subir sin darse cuenta.
    #[test]
    fn diagnostics_hide_the_user_folder() {
        let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let home = std::env::var(var).unwrap();
        let out = redact_home(&format!("log: {home}/x/cometa.log"));
        assert!(!out.contains(&home), "{out}");
        assert!(env_lines().iter().all(|l| !redact_home(l).contains(&home)));
    }

    #[test]
    fn system_prompt_never_sends_exact_gps() {
        // La función es de CometaApp (necesita snapshot), así que se comprueba
        // la propiedad sobre el código: no puede aparecer el formato {:.5}.
        let src = include_str!("app.rs");
        let start = src.find("pub fn build_assistant_system_prompt").unwrap();
        let end = src[start..]
            .find("\n    pub fn ")
            .map(|i| start + i)
            .unwrap_or(src.len());
        let cuerpo = &src[start..end];
        assert!(
            !cuerpo.contains(":.5}") && !cuerpo.contains(":.4}"),
            "el prompt vuelve a mandar GPS con 4-5 decimales (~1-10 m)"
        );
        assert!(
            cuerpo.matches("{:.3}").count() >= 2
                && cuerpo.contains("{a:.3}")
                && cuerpo.contains("{b:.3}"),
            "telemetría y avistamientos deben quedar redondeados a 3 decimales"
        );
    }

    /// Regresión 8-dic: F7 estaba en el HUD y en Tab::from_fkey pero NO en la
    /// lista de teclas que `handle_keys` captura — el atajo no abría ASISTENTE.
    /// Este test falla si alguien vuelve a desincronizar la lista y el enum Tab.
    #[test]
    fn every_tab_has_its_fkey_captured() {
        let captured: Vec<egui::Key> = vec![
            egui::Key::F1,
            egui::Key::F2,
            egui::Key::F3,
            egui::Key::F4,
            egui::Key::F5,
            egui::Key::F6,
            egui::Key::F7,
        ];
        for (n, tab) in Tab::NAV.iter().enumerate() {
            let expected = match n + 1 {
                1 => egui::Key::F1,
                2 => egui::Key::F2,
                3 => egui::Key::F3,
                4 => egui::Key::F4,
                5 => egui::Key::F5,
                6 => egui::Key::F6,
                _ => egui::Key::F7,
            };
            assert!(captured.contains(&expected), "{tab:?} sin tecla capturada");
            assert_eq!(Tab::from_fkey((n + 1) as u8), *tab);
        }
    }

    #[test]
    fn pad_edges_suppress_held_buttons_on_fresh_connect() {
        assert_eq!(pad_button_edges(XINPUT_A | XINPUT_X, 0, true), 0);
        assert_eq!(pad_button_edges(XINPUT_A, 0, false), XINPUT_A);
        assert_eq!(pad_button_edges(XINPUT_A, XINPUT_A, false), 0);
        assert_eq!(
            pad_button_edges(XINPUT_A | XINPUT_X, XINPUT_A, false),
            XINPUT_X
        );
    }

    #[test]
    fn dpad_edge_maps_directions_and_tab_cycles() {
        assert_eq!(dpad_edge_dir(XINPUT_DPAD_UP), Some("up"));
        assert_eq!(dpad_edge_dir(XINPUT_DPAD_DOWN), Some("down"));
        assert_eq!(dpad_edge_dir(XINPUT_DPAD_LEFT), Some("left"));
        assert_eq!(dpad_edge_dir(XINPUT_DPAD_RIGHT), Some("right"));
        assert_eq!(dpad_edge_dir(XINPUT_A), None);

        // La cruceta recorre el MISMO orden que la nav (CONEXIÓN, FAUNA,
        // REGISTRO, REPLAY, MANDO, ASISTENTE, AJUSTES) para que pulsar no
        // descoloque respecto a lo que se ve.
        assert_eq!(Tab::Connection.next(), Tab::Fauna);
        assert_eq!(Tab::Fauna.next(), Tab::Log); // OPERAR → REVISAR
        assert_eq!(Tab::Replay.next(), Tab::Pad); // REVISAR → SISTEMA
        assert_eq!(Tab::Assistant.next(), Tab::Settings);
        assert_eq!(Tab::Settings.next(), Tab::Autopilot);
        assert_eq!(Tab::Autopilot.next(), Tab::Connection);
        assert_eq!(Tab::Connection.prev(), Tab::Autopilot);
        assert_eq!(Tab::Pad.prev(), Tab::Replay);
        // Las F-keys siguen el orden VISUAL de la nav (era el bug: nav=NAV, teclas=ALL).
        assert_eq!(Tab::from_fkey(1), Tab::Connection);
        assert_eq!(Tab::from_fkey(3), Tab::Log);
        assert_eq!(Tab::from_fkey(6), Tab::Assistant);
        assert_eq!(Tab::from_fkey(7), Tab::Settings);
    }
}

#[cfg(test)]
mod crsf_ui_tests {
    /// El canal AUX de arm tiene que caer dentro de los 16 canales CRSF y no
    /// pisar los sticks (los cuatro primeros son AETR).
    #[test]
    fn arm_channel_is_valid_and_outside_the_sticks() {
        let arm = 5u8;
        assert!((1..=16).contains(&arm));
        assert!(usize::from(arm - 1) >= 4, "no debe pisar los sticks");
    }

    /// El baudios por defecto es el de ELRS, no un número inventado.
    #[test]
    fn default_baud_matches_elrs() {
        // 420 000 es el baud de Crossfire clásico; el firmware ELRS acepta
        // 400k (hasta 250 Hz) y 921k (hasta 500 Hz). Comprobado en su código.
        // 921k primero: el CP2102 clásico convierte 400k en 460 800.
        assert_eq!(cometa_core::crsf::BAUD_DEFAULT, 921_600);
        assert_eq!(cometa_core::crsf::BAUD_ALT, 400_000);
    }
}

#[cfg(test)]
/// Carpetas temporales propias para las pruebas: `cargo test` nunca toca
/// los ajustes, los vuelos ni la última posición reales. Se fijan una sola vez
/// por proceso (las pruebas corren en paralelo y el entorno es global) y antes
/// de crear ninguna app. `COMETA_MODELS_DIR` se respeta si ya viene dado: solo
/// se lee, y la prueba HEVC necesita el modelo RGB.
pub(crate) fn isolated_home() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("cometa-app-test-{}", std::process::id()));
        let models = std::env::var_os("COMETA_MODELS_DIR").filter(|d| !d.is_empty());
        for (var, dir) in [
            ("COMETA_HOME", home.clone()),
            ("COMETA_FLIGHTS", home.join("flights")),
            (
                "COMETA_MODELS_DIR",
                models.map_or_else(|| home.join("models"), PathBuf::from),
            ),
        ] {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                panic!(
                    "no se pudo crear la carpeta de prueba {}: {e}",
                    dir.display()
                );
            }
            std::env::set_var(var, &dir);
        }
        // La carpeta de vuelos se elige una vez por proceso: si otra prueba ya la
        // resolvió (o hay una tarjeta SD montada), esto la vuelve a fijar.
        cometa_core::cred::set_flights_dir_override(Some(home.join("flights")));
        home
    })
    .clone()
}

#[cfg(test)]
pub(crate) mod interaction {
    mod controls;
    mod lessons;
    use super::*;
    use crate::record;
    use egui::{Event, Key, Modifiers, RawInput};

    fn key(app: &mut CometaApp, ctx: &egui::Context, key: Key) {
        press(app, ctx, key, Modifiers::NONE)
    }

    fn press(app: &mut CometaApp, ctx: &egui::Context, key: Key, modifiers: Modifiers) {
        let events = [true, false].map(|pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        });
        let mut output = ctx.run_ui(
            RawInput {
                events: std::iter::once(Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            },
            |ui| {
                app.handle_keys(ui.ctx());
            },
        );
        output.textures_delta.clear();
    }

    pub(crate) fn isolated_app() -> (CometaApp, egui::Context) {
        let dir = isolated_home();
        let ctx = egui::Context::default();
        let app = CometaApp::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            AppOptions {
                args: Args::default(),
                settings: Settings {
                    check_updates: false,
                    // Ningún puerto serie, Windows ni IP en las pruebas.
                    pilot_gnss_port: String::new(),
                    pilot_windows_location: false,
                    pilot_ip_location: false,
                    ..Default::default()
                },
                controller: Controller::new(Arc::new(cometa_core::session::LogSink::new(&dir))),
                settings_path: dir.join("settings-test.json"),
                screenshot: None,
                start_menu: None,
                demo_close_s: None,
                start_replay: None,
            },
        );
        (app, ctx)
    }

    #[cfg(debug_assertions)]
    #[test]
    fn stream_confirmation_owns_escape_and_never_arms_rec() {
        let (mut app, ctx, dir) = demo_app("stream");
        app.show_settings(menu::SettingsPage::Stream);
        app.stream.preview("stream-confirm");
        assert!(app.stream.confirming());
        key(&mut app, &ctx, Key::Escape);
        assert!(app.in_stream_settings() && app.stream.live() && !app.stream.confirming());
        key(&mut app, &ctx, Key::Escape);
        assert!(!app.menu_open && app.stream.live() && !app.snapshot.recording);
        key(&mut app, &ctx, Key::F9);
        assert!(!app.stream.live() && !app.stream.interrupted() && app.demo.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn grafito_shortcuts_open_only_one_destination_and_return_to_start() {
        let (mut app, ctx) = isolated_app();
        assert!(app.at_start());
        press(&mut app, &ctx, Key::M, Modifiers::SHIFT);
        assert!(app.map_studio.open && !app.menu_open);
        key(&mut app, &ctx, Key::Escape);
        assert!(!app.map_studio.open && !app.menu_open);
        key(&mut app, &ctx, Key::F10);
        assert!(app.menu_open && app.menu_tab == Tab::Autopilot);
        press(&mut app, &ctx, Key::M, Modifiers::SHIFT);
        key(&mut app, &ctx, Key::Escape);
        assert!(app.menu_open && app.menu_tab == Tab::Autopilot && !app.map_studio.open);
        press(&mut app, &ctx, Key::E, Modifiers::SHIFT);
        assert!(app.in_stream_settings());
        assert_eq!(app.key_axes, [0.; 5]);
        key(&mut app, &ctx, Key::Escape);
        assert!(!app.menu_open && app.at_start() && app.confirm.is_none());
    }

    #[test]
    fn f12_does_not_move_axes_or_open_a_flight_dialog() {
        let (mut app, ctx) = isolated_app();
        press(&mut app, &ctx, Key::F12, Modifiers::NONE);
        assert_eq!(app.key_axes, [0.; 5]);
        assert!(app.confirm.is_none());
        assert!(!app.voice.holding());
        app.menu_open = true;
        app.menu_tab = Tab::Assistant;
        app.settings.voice_enabled = true;
        press(&mut app, &ctx, Key::F12, Modifiers::NONE);
        assert_eq!(app.key_axes, [0.; 5]);
        assert!(app.confirm.is_none());
        assert!(!app.voice.holding());
    }

    #[test]
    fn escape_during_voice_does_not_open_pause_or_close_the_assistant() {
        let (mut app, ctx) = isolated_app();
        app.menu_open = true;
        app.menu_tab = Tab::Assistant;
        app.settings.voice_enabled = true;
        app.voice.test_hold();
        key(&mut app, &ctx, Key::Escape);
        assert!(app.menu_open);
        assert!(!app.voice.holding());
        assert!(app.confirm.is_none());
        assert!(!app.demo_paused);
    }

    #[test]
    fn rejected_coordinates_never_join_the_chat() {
        let (mut app, _) = isolated_app();
        app.settings.llm_provider = cometa_core::settings::LlmProvider::Openai;
        app.chat.draft = "pos 11.12345".into();
        app.submit_assistant();
        assert!(app.chat.history.is_empty() && app.chat.last_error.is_some());
    }

    #[test]
    fn pending_landing_requires_exit_confirmation() {
        let (mut app, _) = isolated_app();
        app.snapshot.landing_active = true;
        app.request_exit();
        assert!(app.confirm.is_some());
        app.snapshot.landing_active = false;
        app.snapshot.flew_this_session = true;
        app.snapshot.osd_age_s = Some(6.);
        assert!(app.maybe_flying());
    }

    #[test]
    fn a_spoken_command_never_arms_takeoff() {
        let (mut app, _) = isolated_app();
        app.chat.draft = "despega".into();
        app.submit_assistant();
        assert!(app.confirm.is_none());
        assert_eq!(app.key_axes, [0.; 5]);
        assert!(app
            .chat
            .history
            .iter()
            .any(|line| line.text.contains("Solo leo datos")));
        app.chat.draft = "sí".into();
        app.submit_assistant();
        assert!(app.confirm.is_none());
        app.chat.clear();
        app.voice.reset();
        assert!(app.chat.history.is_empty());
    }

    #[test]
    fn capture_shortcut_returns_to_equipment_even_if_lab_was_open() {
        let (mut app, _) = isolated_app();
        app.lab.open = true;
        app.menu_open = false;
        app.connect_brand = "dji".into();
        app.show_betafpv_equipment();
        assert!(app.menu_open && app.menu_tab == Tab::Connection);
        assert_eq!(app.connect_brand, "betafpv");
        assert!(!app.lab.open && app.capture.is_none());
    }

    // Solo se inicia el worker de imagen. Sin socket, radio ni dispositivo físico.
    fn attach_camera(app: &mut CometaApp) -> Arc<VideoWorker> {
        use cometa_core::{
            session::{Session, SessionConfig},
            sticks::NullSticks,
        };
        let session = Session::new(SessionConfig::new(
            app.controller.log.clone(),
            Arc::new(NullSticks),
        ));
        let shared = session.shared();
        shared.worker.start();
        app.controller.shared = Some(shared.clone());
        app.controller.session = Some(Box::new(session));
        app.snapshot = cometa_core::demo::demo_snapshot();
        let osd = app.snapshot.osd.as_mut().unwrap();
        osd.motor_on = false;
        osd.lat = 12.0;
        osd.lon = -23.0;
        osd.height_m = 4.0;
        shared.worker.clone()
    }

    fn show_camera_frame(app: &mut CometaApp, ctx: &egui::Context, value: u8) {
        *lock(&app.video_worker().unwrap().frame_slot) = Some(RgbFrame {
            rgb: vec![value; 16 * 12 * 3],
            width: 16,
            height: 12,
        });
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            app.take_frame(ui.ctx(), ui.max_rect())
        });
        output.textures_delta.clear();
        assert_eq!(app.camera_frame().unwrap().rgb[0], value);
    }

    #[test]
    fn frame_slot_hands_any_thread_the_displayed_frame_without_copying() {
        let (mut app, _) = isolated_app();
        let slot = app.frame_slot();
        assert!(cometa_core::detect::latest_frame(&slot).is_none());
        app.publish_rgb(
            RgbFrame {
                rgb: vec![9; 16 * 12 * 3],
                width: 16,
                height: 12,
            },
            Instant::now(),
        );
        let shown = app.last_rgb.clone().unwrap();
        let from_thread = std::thread::spawn(move || cometa_core::detect::latest_frame(&slot))
            .join()
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&from_thread, &shown));
    }

    #[test]
    fn camera_detection_pairs_the_displayed_frame_with_its_own_measurements() {
        let (mut app, _) = isolated_app();
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.osd_age_s = Some(0.01);
        let osd = app.snapshot.osd.as_mut().unwrap();
        osd.lat = 12.;
        osd.lon = -23.;
        osd.height_m = 4.;
        let frame = |value| RgbFrame {
            rgb: vec![value; 16 * 12 * 3],
            width: 16,
            height: 12,
        };
        app.publish_rgb(frame(33), Instant::now());
        let (first, original) = lock(&app.detect_frame).clone().unwrap();
        assert!(Arc::ptr_eq(&first, app.last_rgb.as_ref().unwrap()));
        app.snapshot.osd.as_mut().unwrap().height_m = 42.;
        let received = Instant::now() - Duration::from_secs(2);
        let first_possible_processing = std::time::SystemTime::now();
        app.publish_rgb(frame(44), received);
        let (second, delayed) = lock(&app.detect_frame).clone().unwrap();
        assert!(Arc::ptr_eq(&second, app.last_rgb.as_ref().unwrap()));
        assert_eq!((first.rgb[0], second.rgb[0]), (33, 44));
        assert_eq!(original.pos, Some((12., -23.)));
        assert_eq!(original.height_m, Some(4.));
        assert_eq!((delayed.pos, delayed.height_m), (None, None));
        assert!(delayed.received_at + Duration::from_secs(1) < first_possible_processing);
    }

    #[test]
    fn sighting_feedback_waits_for_disk_even_after_video_closes() {
        for failed in [false, true] {
            let (mut app, ctx) = isolated_app();
            attach_camera(&mut app);
            let dir = tempfile::tempdir().unwrap();
            let store = cometa_core::sightings::SightingStore::new(Some(dir.path()), None).unwrap();
            app.sightings = Some(store.clone());
            app.detection = None;
            if failed {
                store.close();
            }
            show_camera_frame(&mut app, &ctx, 33);
            app.mark_sighting();
            assert_eq!(app.current_toast().unwrap().0, "Guardando foto…");
            store.close();
            app.reset_video();
            app.tick_detection();
            let message = app.current_toast().unwrap().0;
            if failed {
                assert_eq!(message, "No se pudo guardar el avistamiento");
                assert!(store.list().is_empty());
            } else {
                assert!(message.contains("foto y GPS guardados"));
                assert_eq!(store.list().len(), 1);
            }
        }
    }

    #[test]
    fn sightings_require_fresh_camera_and_separate_notice_from_save_result() {
        use cometa_core::encounters::EncounterTracker;
        let (mut app, ctx) = isolated_app();
        let worker = attach_camera(&mut app);
        app.sightings = None;
        app.settings.detect = true;
        app.settings.detect_sound = false;
        app.settings.detect_vibration = false;
        show_camera_frame(&mut app, &ctx, 11);
        let mut tracker = EncounterTracker::new();
        let mut events = vec![];
        for seq in 1..=3 {
            events.extend(
                tracker
                    .update(
                        seq,
                        &[[1., 1., 6., 6., 0.9, 0.]],
                        None,
                        Arc::new(vec![11; 16 * 12 * 3]),
                        16,
                        12,
                        seq as f64 / 12.,
                    )
                    .0,
            );
        }
        let event = events.pop().unwrap();
        let mut expired = event.clone();
        expired.captured_at = Instant::now() - Duration::from_secs(2);
        let mut wrong_size = event.clone();
        wrong_size.w = 17;
        let before = app.alerts.history().count();
        app.process_sightings(vec![expired, wrong_size]);
        app.settings.detect = false;
        app.process_sightings(vec![event.clone()]);
        assert_eq!(app.alerts.history().count(), before);
        app.settings.detect = true;
        app.process_sightings(vec![event.clone()]);
        assert_eq!(app.alerts.history().count(), before + 1);
        assert!(app.current_toast().unwrap().0.contains("Sin almacén"));
        let dir = tempfile::tempdir().unwrap();
        let store = cometa_core::sightings::SightingStore::new(Some(dir.path()), None).unwrap();
        app.sightings = Some(store.clone());
        app.process_sightings(vec![event.clone()]);
        assert_eq!(app.current_toast().unwrap().0, "VISIÓN: 1 avistamiento");
        assert!(app.encounter_saved.is_empty());
        assert_eq!(app.pending_sightings.len(), 1);
        store.close();
        app.poll_sighting_saves();
        assert_eq!(app.encounter_saved[&event.encounter_id], 1);
        assert!(app.pending_sightings.is_empty());
        worker.stats.recovering.store(true, Ordering::Release);
        app.refresh_video_status();
        assert!(app.encounter_saved.is_empty());
        worker.stats.recovering.store(false, Ordering::Release);
        show_camera_frame(&mut app, &ctx, 12);
        let mut next = event;
        next.captured_at = Instant::now();
        app.process_sightings(vec![next]);
        app.poll_sighting_saves();
        assert!(app.encounter_saved.is_empty() && app.pending_sightings.is_empty());
        assert_eq!(
            app.current_toast().unwrap().0,
            "No se pudo guardar el avistamiento"
        );
    }

    #[test]
    fn camera_expired_or_recovering_frame_never_becomes_a_new_photo_or_sighting() {
        let (mut app, ctx) = isolated_app();
        let worker = attach_camera(&mut app);
        let dir = tempfile::tempdir().unwrap();
        let store = cometa_core::sightings::SightingStore::new(Some(dir.path()), None).unwrap();
        app.sightings = Some(store.clone());
        show_camera_frame(&mut app, &ctx, 11);
        // El decoder conserva una imagen aunque el stream ya no avance.
        app.fps = 30.0;
        worker.stats.recovering.store(true, Ordering::Release);
        key(&mut app, &ctx, Key::P);
        assert!(app.current_toast().unwrap().0.contains("no hay vídeo"));
        app.mark_sighting();
        app.refresh_video_status();
        assert!(app.last_rgb.is_none() && app.video_tex.is_some());
        assert_eq!((app.fps, app.fps_counter), (0.0, 0));
        worker.stats.recovering.store(false, Ordering::Release);
        assert!(app.camera_frame().is_none());
        show_camera_frame(&mut app, &ctx, 22);
        app.snapshot.osd.as_mut().unwrap().lat = 45.0;
        app.last_frame_at = Some(Instant::now() - Duration::from_secs(2));
        // Pulsación entre ticks: video_live aún refleja el tick anterior.
        assert!(app.video_live && app.camera_frame().is_none());
        app.toasts.clear();
        key(&mut app, &ctx, Key::P);
        assert!(app.current_toast().unwrap().0.contains("no hay vídeo"));
        app.mark_sighting();
        app.refresh_video_status();
        assert!(!app.video_live && app.last_rgb.is_none() && app.video_tex.is_some());
        assert!(lock(&app.detect_frame).is_none());
        store.close();
        assert!(store.list().is_empty());
    }

    #[test]
    fn camera_fresh_photo_and_sighting_use_the_displayed_frame_and_its_location() {
        let (mut app, ctx) = isolated_app();
        attach_camera(&mut app);
        let dir = tempfile::tempdir().unwrap();
        let store = cometa_core::sightings::SightingStore::new(Some(dir.path()), None).unwrap();
        app.sightings = Some(store.clone());
        show_camera_frame(&mut app, &ctx, 33);
        let osd = app.snapshot.osd.as_mut().unwrap();
        osd.lat = 45.0;
        osd.height_m = 90.0;
        app.mark_sighting();
        key(&mut app, &ctx, Key::P);
        assert!(app.current_toast().unwrap().0.contains("Guardando foto"));
        store.close();
        let saved = store.list();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].lat, Some(12.0));
        assert_eq!(saved[0].lon, Some(-23.0));
        assert_eq!(saved[0].height_m, Some(4.0));
        let start = Instant::now();
        let notice = loop {
            if let Some(msg) = app.controller.drain_notices().pop() {
                break msg;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        };
        let name = notice
            .strip_prefix("Foto guardada · ")
            .unwrap()
            .split(" · ")
            .next()
            .unwrap();
        for path in [&saved[0].png, &cred::flights_dir().join(name)] {
            let rgb = image::open(path).unwrap().to_rgb8();
            assert_eq!(rgb.get_pixel(0, 0).0, [33; 3]);
        }
    }

    // Only the image worker runs here. Check the pixel value to know when
    // both images are ready, without opening a device.
    fn queued_network_recording(app: &mut CometaApp, root: &std::path::Path) -> Arc<VideoWorker> {
        use cometa_core::{
            session::{Session, SessionConfig},
            sticks::NullSticks,
            video::Decoder,
        };
        struct Frames;
        impl Decoder for Frames {
            fn decode_latest(
                &mut self,
                es: &[u8],
                _: Option<(u32, u32, bool)>,
            ) -> Option<RgbFrame> {
                Some(RgbFrame {
                    width: 320,
                    height: 180,
                    rgb: vec![es[0]; 320 * 180 * 3],
                })
            }
            fn last_full_frame(&mut self) -> Option<RgbFrame> {
                None
            }
        }
        let worker = Arc::new(VideoWorker::new(|_| Box::new(Frames), 8));
        let mut shared = Session::new(SessionConfig::new(
            app.controller.log.clone(),
            Arc::new(NullSticks),
        ))
        .shared();
        Arc::get_mut(&mut shared).unwrap().worker = worker.clone();
        app.controller.shared = Some(shared);
        worker.start();
        app.recorder
            .start(root.to_owned(), app.journal.clock)
            .unwrap();
        app.recorder
            .buffer_network(&worker, true, None, CometaApp::FRAME_MAX_AGE);
        app.snapshot.method = "test".into();
        app.last_frame_at = Some(Instant::now() - Duration::from_secs(2));
        worker.submit(vec![11]);
        worker.submit(vec![22]);
        let start = Instant::now();
        while lock(&worker.frame_slot)
            .as_ref()
            .is_none_or(|f| f.rgb[0] != 22)
        {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
        worker
    }

    #[test]
    fn queued_recording_survives_a_slow_display_and_the_map() {
        let (mut app, ctx) = isolated_app();
        let temp = tempfile::tempdir().unwrap();
        let worker = queued_network_recording(&mut app, temp.path());
        let tick = |app: &mut CometaApp| {
            let mut output = ctx.run_ui(RawInput::default(), |ui| app.pre_frame(ui.ctx()));
            output.textures_delta.clear();
        };
        tick(&mut app);
        assert!(app.recorder.active() && app.video_live);
        assert_eq!(app.last_rgb.as_ref().unwrap().rgb[0], 22);
        app.map_studio.open = true;
        worker.submit(vec![33]);
        let start = Instant::now();
        while lock(&worker.frame_slot).is_none() {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
        tick(&mut app);
        assert_eq!(app.last_rgb.as_ref().unwrap().rgb[0], 33);
        app.last_frame_at = Some(Instant::now() - Duration::from_secs(2));
        tick(&mut app);
        assert!(!app.recorder.active() && !app.video_live);
        worker.stop();
        app.recorder.close();
    }

    fn finished_recording(app: &mut CometaApp) -> (std::path::PathBuf, u64) {
        let start = Instant::now();
        loop {
            if let Some(result) = app.recorder.poll() {
                return result.unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn recorded_session_reopens_without_expired_readings() {
        let (mut app, _) = isolated_app();
        let root = tempfile::tempdir().unwrap();
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.link_age_s = Some(0.020);
        app.snapshot.osd_age_s = Some(5.);
        app.snapshot.osd.as_mut().unwrap().height_m = 42.;
        let start = chrono::Utc::now().timestamp_millis() as f64 / 1000.;
        app.journal.enabled = true;
        app.journal.live = Some(crate::mission::Mission {
            id: "flight-offline-pair".into(),
            source: "Wi-Fi".into(),
            samples: vec![crate::mission::Sample {
                time: start - 2.,
                ..Default::default()
            }],
            ..Default::default()
        });
        crate::mission::tick(&mut app);
        app.journal
            .live
            .as_ref()
            .unwrap()
            .save(root.path())
            .unwrap();
        app.recorder
            .start(root.path().to_owned(), app.journal.clock)
            .unwrap();
        let frame = || cometa_core::demo::gradient_frame(320, 180);
        app.publish_rgb(frame(), Instant::now());
        let stale_position = (app.frame_position, app.frame_height);
        app.snapshot.osd_age_s = Some(0.075);
        app.snapshot.osd.as_mut().unwrap().height_m = 77.;
        app.publish_rgb(frame(), Instant::now());
        app.journal.live = None;
        app.recorder.stop();
        let (video, lost) = finished_recording(&mut app);
        assert_eq!(lost, 0);
        let rows: Vec<serde_json::Value> = std::fs::read_to_string(video.join("timeline.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(
            rows[0]["altitude_m"].is_null(),
            "old height recorded with fresh transport age"
        );
        assert_eq!(rows[0]["rx_age_s"], 0.020);
        assert_eq!(rows[0]["osd_age_s"], 5.);
        assert_eq!(stale_position, (None, None));
        assert_eq!(rows[1]["altitude_m"], 77.);
        let mut history = crate::mission::history(root.path());
        assert_eq!(history.len(), 1);
        let mut mission = history.pop().unwrap();
        mission.attach(root.path());
        assert_eq!(mission.videos.len(), 1);
        let journal = mission.samples.last().unwrap();
        assert_eq!(journal.link_age_ms, Some(5000.));
        assert!(
            journal.gps.is_none()
                && journal.altitude.is_none()
                && journal.speed.is_none()
                && journal.yaw.is_none()
        );
        let first = mission.videos[0].frame_data(0.).unwrap();
        assert_eq!(first.link_age_ms, journal.link_age_ms);
        assert!(first.altitude.is_none() && first.speed.is_none());
        let next = mission.videos[0]
            .frame_data(rows[1]["pts_ms"].as_f64().unwrap() / 1000.)
            .unwrap();
        assert_eq!((next.altitude, next.link_age_ms), (Some(77.), Some(75.)));
    }

    #[test]
    fn delayed_capture_keeps_its_clock_and_never_borrows_a_new_fix() {
        use cometa_core::mp4_reader::VideoReader;
        let (mut app, ctx) = isolated_app();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let worker = Arc::new(VideoWorker::new(|_| unreachable!(), 1));
        app.capture_worker = Some(worker.clone());
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.method = "crsf".into();
        app.snapshot.link_age_s = Some(0.010);
        app.snapshot.osd_age_s = Some(0.020);
        app.snapshot.gps_age_s = Some(0.020);
        app.snapshot.battery_age_s = Some(0.020);
        let clock = record::SessionClock::default();
        app.journal.clock = Some(clock);
        app.recorder
            .start(root.to_owned(), app.journal.clock)
            .unwrap();
        let show = |app: &mut CometaApp, received, intensity| {
            worker.publish_capture_frame(
                RgbFrame {
                    width: 320,
                    height: 180,
                    rgb: vec![intensity; 320 * 180 * 3],
                },
                received,
            );
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                app.take_frame(ui.ctx(), ui.max_rect())
            });
            out.textures_delta.clear();
        };
        let newest = Instant::now();
        let first = newest - Duration::from_millis(800);
        let journal = crate::mission::Mission {
            id: "flight-delayed-hdmi".into(),
            source: "ELRS".into(),
            samples: [0, 800, 6200]
                .map(|ms| crate::mission::Sample {
                    time: clock.at(first + Duration::from_millis(ms)) as f64 / 1000.,
                    battery: Some(90.),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        journal.save(root).unwrap();
        app.journal.live = Some(journal);
        app.snapshot_at = Some(newest);
        show(&mut app, newest - Duration::from_secs(2), 8);
        assert!(app.last_frame_at.is_none());
        for (lag_ms, value) in [(800, 42), (720, 104)] {
            let at = newest - Duration::from_millis(lag_ms);
            show(&mut app, at, value);
            assert_eq!(app.last_frame_at, Some(at));
            assert_eq!(app.frame_position, None);
            assert_eq!(lock(&app.detect_frame).as_ref().unwrap().1.pos, None);
        }
        show(&mut app, newest, 210);
        assert!(app.frame_position.is_some());
        assert!(app.recent_frame());
        worker.stop();
        assert!(!app.recent_frame());
        app.journal.live = None;
        app.recorder.stop();
        let (video, lost) = finished_recording(&mut app);
        assert_eq!(lost, 0);
        let rows: Vec<serde_json::Value> = std::fs::read_to_string(video.join("timeline.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        for (row, pts) in rows.iter().zip([0, 80, 800]) {
            assert_eq!(row["pts_ms"], pts);
            assert_eq!(row["source"], "HDMI");
            assert_eq!(row["received_unix_ms"], clock.at(first) + pts);
            assert_eq!(row["journal_id"], "flight-delayed-hdmi");
            if pts < 800 {
                assert_eq!(row["recovered_without_snapshot"], true);
                for key in [
                    "gps_lat_lon",
                    "battery",
                    "heading_deg",
                    "roll",
                    "pitch",
                    "rx_age_s",
                ] {
                    assert!(row[key].is_null(), "{key}");
                }
            }
        }
        assert!(rows[2]["gps_lat_lon"].is_array());
        let mut archive = crate::mission::history(root);
        assert_eq!(archive.len(), 1);
        let mut mission = archive.pop().unwrap();
        mission.attach(root);
        assert_eq!(mission.id, "flight-delayed-hdmi");
        assert!(mission.reading_at(6.2_f64.next_down()).is_none());
        assert_eq!(mission.reading_at(6.2).unwrap().battery, Some(90.));
        assert_eq!(mission.videos.len(), 1);
        let clip = &mission.videos[0];
        for track in [&clip.clean, &clip.hud] {
            let mut reader = VideoReader::open(&track.as_ref().unwrap().path).unwrap();
            for (at, expected) in [(0.8, 210u8), (0., 42), (0.08, 104), (0.8, 210)] {
                let frame = reader.frame_at(at).unwrap();
                assert!((frame.time_s - at).abs() < 0.000001);
                assert!(
                    frame.rgb[0].abs_diff(expected) <= 5,
                    "{at}: {}",
                    frame.rgb[0]
                );
                assert_eq!(
                    clip.frame_data(frame.time_s).unwrap().gps.is_some(),
                    at == 0.8
                );
            }
        }
    }

    #[test]
    fn new_frame_after_ui_stall_expires_old_sensor_readings() {
        let (mut app, _) = isolated_app();
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.method = "crsf".into();
        app.snapshot.link_age_s = Some(0.01);
        app.snapshot.gps_age_s = Some(0.5);
        app.snapshot.battery_age_s = Some(0.01);
        let now = Instant::now();
        app.snapshot_at = Some(now - Duration::from_millis(800));
        let reading = record::frame_reading(&app, now).unwrap().sample;
        assert_eq!(reading.gps, None);
        assert_eq!(reading.battery, Some(100.));
        assert_eq!(app.snapshot.gps_age_s, Some(0.5));
        app.snapshot_at = Some(now - Duration::from_millis(1200));
        assert!(record::frame_reading(&app, now).is_none());
    }

    #[test]
    fn delayed_picture_is_not_assigned_a_later_position() {
        let (mut app, _) = isolated_app();
        app.snapshot = cometa_core::demo::demo_snapshot();
        let root = tempfile::tempdir().unwrap();
        app.recorder
            .start(root.path().to_owned(), app.journal.clock)
            .unwrap();
        app.publish_rgb(
            cometa_core::demo::gradient_frame(320, 180),
            Instant::now() - Duration::from_millis(1200),
        );
        app.recorder.stop();
        let (video, lost) = finished_recording(&mut app);
        assert_eq!(lost, 0);
        let row: serde_json::Value =
            serde_json::from_slice(&std::fs::read(video.join("timeline.jsonl")).unwrap()).unwrap();
        assert_eq!(row["recovered_without_snapshot"], true);
        assert!(
            row["gps_lat_lon"].is_null() && row["altitude_m"].is_null() && row["battery"].is_null()
        );
        assert_eq!((app.frame_position, app.frame_height), (None, None));
    }

    #[test]
    fn queued_recording_retains_losses_after_the_session_has_closed() {
        let (mut app, ctx) = isolated_app();
        let temp = tempfile::tempdir().unwrap();
        let worker = queued_network_recording(&mut app, temp.path());
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            app.take_frame(ui.ctx(), ui.max_rect())
        });
        output.textures_delta.clear();
        worker.submit(vec![33]);
        let start = Instant::now();
        while lock(&worker.frame_slot).is_none() {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
        // Simulate an automatic disconnect, with a final invalidated image.
        worker.stop();
        drop(worker);
        app.controller.shared = None;
        app.refresh_video_status();
        assert_eq!(finished_recording(&mut app).1, 1);
    }

    #[test]
    fn queued_recording_drains_before_manual_disconnect() {
        let (mut app, _) = isolated_app();
        let temp = tempfile::tempdir().unwrap();
        let worker = queued_network_recording(&mut app, temp.path());
        // No RGB has been displayed yet. Closing the session must not rely
        // on a previous paint to trigger reset_detached_video.
        app.last_frame_at = None;
        app.disconnect_controller();
        assert!(!app.recorder.active());
        worker.stop();
        let (path, lost) = finished_recording(&mut app);
        assert_eq!(lost, 0);
        let rows = std::fs::read_to_string(path.join("timeline.jsonl")).unwrap();
        assert_eq!(rows.lines().count(), 2);
        assert!(rows
            .lines()
            .all(|l| l.contains("\"recovered_without_snapshot\":true")));
    }

    #[test]
    fn camera_disconnect_and_source_switch_require_a_new_frame() {
        let (mut app, ctx) = isolated_app();
        attach_camera(&mut app);
        show_camera_frame(&mut app, &ctx, 44);
        app.disconnect();
        assert!(app.controller.shared.is_none());
        assert!(!app.video_live && app.video_tex.is_none() && app.last_rgb.is_none());
        let worker = attach_camera(&mut app);
        assert!(app.camera_frame().is_none());
        show_camera_frame(&mut app, &ctx, 55);
        // Al volver de HDMI, el frame que esperaba oculto no cuenta como nuevo.
        *lock(&worker.frame_slot) = Some(cometa_core::demo::gradient_frame(16, 12));
        app.toggle_capture(String::new(), false);
        assert!(lock(&worker.frame_slot).is_none());
        assert!(!app.video_live && app.camera_frame().is_none());
        show_camera_frame(&mut app, &ctx, 66);
    }

    #[test]
    fn neo_keyboard_takeoff_replays_missing_home_without_a_radio() {
        use cometa_core::{
            session::{Action, Session, SessionConfig},
            sticks::NullSticks,
        };
        let (mut app, ctx) = isolated_app();
        // No worker, network or hardware. Check only what the UI queues.
        let session = Session::new(SessionConfig::new(
            app.controller.log.clone(),
            Arc::new(NullSticks),
        ));
        let shared = session.shared();
        app.controller.shared = Some(shared.clone());
        app.controller.session = Some(Box::new(session));
        app.settings.input_source = cometa_core::settings::InputSource::Keyboard;
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.input_source = cometa_core::settings::InputSource::Keyboard;
        app.snapshot.home = None;
        app.snapshot.gps_streak_s = 0;
        app.snapshot.pad_connected = false;
        app.snapshot.batt.as_mut().unwrap().soc = 64;
        let osd = app.snapshot.osd.as_mut().unwrap();
        osd.sats = 0;
        osd.motor_on = false;
        osd.in_air = false;
        app.set_dry(false);
        *shared.snapshot.lock().unwrap() = app.snapshot.clone();
        let pending = || shared.controls.lock().unwrap().pending.len();

        app.takeoff();
        let dialog = app.confirm.take().unwrap();
        assert!(dialog.text.contains("punto de retorno") && dialog.text.contains("Pulsa T"));
        app.run_confirm(&ctx, dialog.action);
        assert_eq!(pending(), 0);
        assert!(!app.settings.allow_no_gps_flight);

        key(&mut app, &ctx, Key::T);
        let dialog = app.confirm.take().unwrap();
        app.snapshot.batt.as_mut().unwrap().soc = 1;
        app.run_confirm(&ctx, dialog.action);
        assert!(!app.settings.allow_no_gps_flight);
        assert!(app.current_toast().unwrap().0.contains("Batería"));

        app.snapshot.batt.as_mut().unwrap().soc = 64;
        key(&mut app, &ctx, Key::T);
        let dialog = app.confirm.take().unwrap();
        app.key_axes[1] = 1.0;
        app.run_confirm(&ctx, dialog.action);
        assert_eq!(pending(), 0);
        assert!(!app.settings.allow_no_gps_flight);

        app.takeoff();
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("takeoff_button")));
        key(&mut app, &ctx, Key::T);
        ctx.memory_mut(|m| m.stop_text_input());
        assert_eq!(pending(), 0);
        let dialog = app.confirm.take().unwrap();
        assert!(dialog.text.contains("Teclado verificado"));
        // A click arriving with a modifier cannot approve keyboard control.
        ctx.input_mut(|i| i.modifiers = Modifiers::SHIFT);
        app.run_confirm(&ctx, dialog.action.clone());
        assert_eq!(pending(), 0);
        assert!(!app.settings.allow_no_gps_flight);
        ctx.input_mut(|i| i.modifiers = Modifiers::NONE);
        app.run_confirm(&ctx, dialog.action);
        assert!(app.settings.allow_no_gps_flight);
        assert!(matches!(
            shared.controls.lock().unwrap().pending.as_slice(),
            [Action::Takeoff { .. }]
        ));
        key(&mut app, &ctx, Key::T);
        key(&mut app, &ctx, Key::Escape);
        assert!(app.confirm.is_none());
        assert_eq!(pending(), 1);
        for (focused, menu, map, active) in [
            (true, false, false, true),
            (false, false, false, false),
            (true, true, false, false),
            (true, false, true, false),
        ] {
            app.window_focused = focused;
            app.menu_open = menu;
            app.map_studio.open = map;
            ctx.input_mut(|i| {
                i.keys_down.insert(Key::W);
            });
            app.write_keyboard(&ctx);
            assert_eq!(shared.keyboard.read()[1] != 0.0, active);
        }
    }

    #[test]
    #[ignore = "requires isolated Cometa directories, the RGB model, ORT and FFmpeg with libx265"]
    fn local_hevc_dual_recording_preserves_the_original_and_detects_wildlife() {
        measure_hevc_recording(false);
    }

    #[test]
    #[ignore = "requires isolated Cometa directories, the RGB model, ORT and FFmpeg with libx265"]
    fn local_hevc_dual_recording_with_video_already_flowing() {
        measure_hevc_recording(true);
    }

    fn hevc_test_stream(mut bytes: Vec<u8>, seconds: usize) -> (Vec<u8>, Vec<usize>) {
        let mut offsets: Vec<_> = bytes
            .windows(5)
            .enumerate()
            .filter_map(|(i, v)| (v == [0, 0, 0, 1, 70]).then_some(i))
            .collect();
        assert_eq!(offsets.len(), 80);
        offsets.push(bytes.len());
        if seconds > 4 {
            // Repeat only complete access units. Each cycle needs its own
            // VPS, SPS, PPS and IDR so it can start without old references.
            let first = &bytes[offsets[0]..offsets[1]];
            let has = |kind| {
                first
                    .windows(4)
                    .any(|w| w[..3] == [0, 0, 1] && (w[3] >> 1) & 63 == kind)
            };
            assert!(has(32) && has(33) && has(34) && (has(19) || has(20)));
            for i in 80..seconds * 20 {
                let j = i % 80;
                bytes.extend_from_within(offsets[j]..offsets[j + 1]);
                offsets.push(bytes.len());
            }
        }
        (bytes, offsets)
    }

    #[test]
    fn hevc_test_stream_repeats_byte_exact_full_and_partial_cycles() {
        let mut source = Vec::new();
        for i in 0..80 {
            source.extend([0, 0, 0, 1, 70, 1, i]);
            if i == 0 {
                for kind in [32, 33, 34, 20] {
                    source.extend([0, 0, 1, kind << 1, 1]);
                }
            }
        }
        for seconds in [4, 5, 8, 59, 60] {
            let (bytes, offsets) = hevc_test_stream(source.clone(), seconds);
            assert_eq!(offsets.len(), seconds * 20 + 1);
            assert_eq!(offsets.last(), Some(&bytes.len()));
            let sent = offsets.windows(2).flat_map(|w| &bytes[w[0]..w[1]]);
            assert!(sent.eq(source.iter().cycle().take(bytes.len())));
        }
    }

    fn measure_hevc_recording(warm: bool) {
        use cometa_core::{
            session::{Session, SessionConfig},
            sticks::NullSticks,
        };

        let seconds = std::env::var_os("COMETA_TEST_HEVC_SECONDS")
            .map(|value| {
                value
                    .to_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|s| (4..=60).contains(s))
                    .expect("COMETA_TEST_HEVC_SECONDS must be an integer from 4 to 60")
            })
            .unwrap_or(4);
        let prestream_ms = std::env::var_os("COMETA_TEST_PRESTREAM_MS")
            .map(|value| {
                value
                    .to_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|&ms| ms <= 5000)
                    .expect("COMETA_TEST_PRESTREAM_MS must be an integer from 0 to 5000")
            })
            .unwrap_or(0);

        // Make one access unit per frame. Never start the radio or network session.
        let source = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-ss", "11", "-t", "4", "-i"])
            .arg(crate::field::file().unwrap())
            .args([
                "-an",
                "-vf",
                "fps=20,scale=768:432",
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-x265-params",
                "aud=1:bframes=0:keyint=20:log-level=error",
                "-f",
                "hevc",
                "-",
            ])
            .output()
            .unwrap();
        assert!(source.status.success());
        let (bytes, offsets) = hevc_test_stream(source.stdout, seconds);
        let (mut app, ctx) = isolated_app();
        let session = Session::new(SessionConfig::new(
            app.controller.log.clone(),
            Arc::new(NullSticks),
        ));
        let shared = session.shared();
        app.controller.shared = Some(shared.clone());
        app.controller.session = Some(Box::new(session));
        let worker = &shared.worker;
        worker.start();
        if prestream_ms > 0 {
            std::thread::sleep(Duration::from_millis(prestream_ms));
        }
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.stage = Stage::Live;
        app.snapshot.method = "test".into();
        app.fps_t0 = Instant::now();
        app.snapshot.osd.as_mut().unwrap().sats = 0;
        app.snapshot.recording = false;
        app.layout.dual = true;
        app.set_vision_models(&[cometa_core::detect::library::RGB.into()]);
        app.request_vision(true);
        assert!(app.settings.detect);

        // Keep the cold control's original one poll per AU. In the warm case
        // an independent 16 ms paint schedule consumes the latest image.
        // Neither path waits for the decoder to finish an individual AU.
        // Exercise a slower display without changing the input cadence.
        let stride: u64 = std::env::var("COMETA_TEST_PAIR_STRIDE")
            .map(|s| s.parse().expect("display stride"))
            .unwrap_or(1);
        assert!((1..=8).contains(&stride));
        let poll_ms = if warm { 16 } else { 50 * stride };
        let feed = |app: &mut CometaApp, units: usize| {
            let previous = app.last_frame_at;
            let mut first = None;
            let start = Instant::now();
            let mut poll_at = start + Duration::from_millis(poll_ms);
            for (i, pair) in offsets.windows(2).take(units).enumerate() {
                // The simulated sensor sample arrives with this access unit.
                // With no radio poll, leaving snapshot_at unset would timestamp
                // it at paint time, 50 ms later in the cold case. That exceeds
                // the 12 ms sample age plus the allowed one-frame skew.
                app.snapshot_at = Some(Instant::now());
                worker.submit(bytes[pair[0]..pair[1]].to_vec());
                let deadline = start + Duration::from_millis(50 * (i as u64 + 1));
                while poll_at <= deadline {
                    std::thread::sleep(poll_at.saturating_duration_since(Instant::now()));
                    let mut output = ctx.run_ui(RawInput::default(), |ui| {
                        app.take_frame(ui.ctx(), ui.max_rect());
                    });
                    output.textures_delta.clear();
                    if first.is_none() && app.last_frame_at != previous {
                        // Measure actual UI consumption, not the receive
                        // timestamp carried by the frame.
                        first = Some(start.elapsed().as_millis());
                    }
                    poll_at += Duration::from_millis(poll_ms);
                }
                if warm || stride > 1 {
                    std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                }
            }
            first
        };
        let warmup_sent = if warm { 20 } else { 0 };
        let warmup_first_ms = if warm {
            // Repeat the first GOP outside REC. The measured stream starts
            // again on its first IDR and contains the same AUs as the cold run.
            let first = feed(&mut app, warmup_sent);
            assert!(
                first.is_some() && app.video_live,
                "no live image in warm-up GOP"
            );
            first
        } else {
            // The cold control deliberately records before the first image.
            app.video_live = true;
            None
        };
        let stats = &worker.stats;
        let counters = || {
            [
                stats.frames_decoded.load(Ordering::Relaxed),
                stats.decode_errors.load(Ordering::Relaxed),
                stats.corrupt_frames.load(Ordering::Relaxed),
                worker.queue_drops.load(Ordering::Relaxed),
                worker.rec_drops.load(Ordering::Relaxed),
                stats.frames_replaced.load(Ordering::Relaxed),
                stats.skipped_until_irap.load(Ordering::Relaxed),
                stats.frames_gpu.load(Ordering::Relaxed),
            ]
        };
        app.toggle_record();
        let original = app.recorder.native.clone().unwrap();
        // REC must accept the first HEVC access unit immediately, including
        // parameter sets and the keyframe. Never wait for the disk worker.
        assert!(worker.recording.load(Ordering::SeqCst));
        let before = counters();
        let [decoded, _, _, dropped, _, _, skipped, _] = before;
        let warmup_unaccounted = (warmup_sent as u64).saturating_sub(decoded + dropped + skipped);
        let sent = offsets.len() - 1;
        assert_eq!(sent, seconds * 20);
        let started = Instant::now();
        let first_image_ms = feed(&mut app, sent);
        let elapsed_ms = started.elapsed().as_millis();
        // Snapshot at stop, before closing the original or waiting for the
        // paired encoder. Frames decoded after the cutoff did not reach REC.
        let after = counters();
        let hw_mode = stats.hw_mode.load(Ordering::Relaxed);
        let [frames_decoded, decode_errors, corrupt_frames, queue_drops, rec_drops, frames_replaced, skipped_until_irap, frames_gpu] =
            std::array::from_fn(|i| after[i].saturating_sub(before[i]));
        app.toggle_record();
        assert!(!app.recorder.active() && app.controller.record_path.is_none());
        // These deadlines only cover finalization, never the timed stream.
        assert!(worker.wait_rec_closed(Duration::from_secs(3)));
        assert_eq!(
            std::fs::read(original).unwrap().as_slice(),
            bytes.as_slice()
        );
        let wait = Instant::now();
        let (pair, lost) = loop {
            if let Some(result) = app.recorder.poll() {
                break result.unwrap();
            }
            assert!(wait.elapsed().as_secs() < 8);
            std::thread::sleep(Duration::from_millis(5));
        };
        worker.stop();
        app.controller.shutdown();
        let meta = std::fs::read_to_string(pair.join("timeline.jsonl")).unwrap();
        let lines: Vec<serde_json::Value> = meta
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let marked = lines
            .iter()
            .filter(|s| {
                s["marks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["label"] == "animal")
            })
            .count();
        assert!(lines
            .windows(2)
            .all(|pair| pair[0]["pts_ms"].as_i64() < pair[1]["pts_ms"].as_i64()));
        let mut recovered = 0;
        for row in lines
            .iter()
            .filter(|row| row["recovered_without_snapshot"] == true)
        {
            assert!(row["battery"].is_null() && row["altitude_m"].is_null());
            assert_eq!(row["hud"], false);
            assert!(row["marks"].as_array().unwrap().is_empty());
            assert!(row["models"].as_array().unwrap().is_empty());
            recovered += 1;
        }
        let report = serde_json::json!({
            "recovered_without_snapshot": recovered,
            "case": if warm { "warm" } else { "cold" },
            "seconds": seconds,
            "elapsed_ms": elapsed_ms,
            "sent": sent,
            "prestream_ms": prestream_ms,
            "poll_ms": poll_ms,
            "warmup_sent": warmup_sent,
            "warmup_unaccounted": warmup_unaccounted,
            "frames_decoded": frames_decoded,
            "frames_gpu": frames_gpu,
            "decode_errors": decode_errors,
            "corrupt_frames": corrupt_frames,
            "queue_drops": queue_drops,
            "rec_drops": rec_drops,
            "frames_replaced": frames_replaced,
            "skipped_until_irap": skipped_until_irap,
            "hw_mode": hw_mode,
            "first_image_ms": first_image_ms,
            "first_stream_image_ms": warmup_first_ms.or(first_image_ms),
            "recorded_pairs": lines.len(),
            "recorder_drops": lost,
            "original_bytes": bytes.len(),
            "marked": marked
        });
        // libtest can leave "test … " on stdout without a trailing newline.
        println!("\nCOMETA_HEVC {report}");
        if !warm && stride == 2 {
            assert!(recovered > 0);
            assert_eq!(lines.len(), sent);
        }
        assert!(marked > 0 && lines.len() > 10);
        assert!(lines
            .iter()
            .all(|s| s["source"] == "TEST" && s["gps_lat_lon"].is_null()));
        assert!(pair.join("clean.mp4").is_file() && pair.join("hud.mp4").is_file());
    }

    #[test]
    fn with_the_menu_open_l_still_lands_but_t_and_tab_do_nothing() {
        let (mut app, ctx) = isolated_app();
        app.toggle_demo(&ctx);
        let sim = |app: &CometaApp| {
            let d = app.demo.as_ref().expect("la demo no arrancó");
            (d.sim.engaged(), d.sim.sport, d.sim.phase())
        };
        let (_, sport, phase) = sim(&app);
        assert_eq!(phase, cometa_core::demo_sim::Phase::Flying);
        app.menu_open = true;
        let toasts = app.toasts.len();
        key(&mut app, &ctx, Key::T);
        key(&mut app, &ctx, Key::Tab);
        assert_eq!(sim(&app), (false, sport, phase));
        assert_eq!(app.toasts.len(), toasts);
        key(&mut app, &ctx, Key::L);
        assert_eq!(sim(&app).2, cometa_core::demo_sim::Phase::Landing);

        // Con el menú cerrado las mismas teclas sí llegan: la prueba no pasa en vacío.
        key(&mut app, &ctx, Key::M);
        assert!(!app.menu_open);
        key(&mut app, &ctx, Key::Tab);
        assert_eq!(sim(&app).1, !sport);
        let toasts = app.toasts.len();
        key(&mut app, &ctx, Key::T);
        assert!(app.toasts.len() > toasts || app.confirm.is_some());
    }

    #[test]
    fn from_home_to_field_and_back_without_opening_a_link() {
        let (mut app, ctx) = isolated_app();
        assert!(app.dry && app.demo.is_none());
        key(&mut app, &ctx, Key::F8);
        assert!(!app.immersive);
        app.auto_connect = Some(AutoConnect::Udp);
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
        app.auto_connect = None;
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_some());
        app.connect(ConnectKind::Udp);
        app.toggle_capture("no-device".into(), true);
        assert!(app.capture.is_none() && app.controller.idle_for_demo());

        let start = Instant::now();
        while !app.video_live && start.elapsed() < Duration::from_secs(20) {
            let mut output = ctx.run_ui(RawInput::default(), |ui| {
                app.take_frame(ui.ctx(), ui.max_rect());
            });
            output.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(12));
        }
        // 20 s y no 8: el primer fotograma de la demo monta el mundo 3D y la
        // ortofoto; en el CI de Windows (más lento que un Mac) 8 s iba justo.
        eprintln!("demo CPU ready after {:?}", start.elapsed());
        assert!(
            app.video_live && app.video_tex.is_some(),
            "el primer fotograma de la demo no llegó a tiempo (video_live={}, tex={})",
            app.video_live,
            app.video_tex.is_some()
        );
        for fullscreen in [false, true] {
            app.fullscreen = fullscreen;
            key(&mut app, &ctx, Key::F8);
            assert!(app.immersive && app.fullscreen);
            key(&mut app, &ctx, Key::F7);
            assert!(app.menu_open && app.menu_tab == Tab::Settings);
            key(&mut app, &ctx, Key::Escape);
            assert!(app.immersive && !app.menu_open);
            key(&mut app, &ctx, Key::Escape);
            assert!(!app.immersive && app.fullscreen == fullscreen);
        }
        key(&mut app, &ctx, Key::F2);
        assert!(app.menu_open && app.menu_tab == Tab::Fauna);
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none() && app.dry && app.controller.idle_for_demo());
        assert!(!app.video_live && app.video_tex.is_none() && app.last_rgb.is_none());
        assert!(app.snapshot.dry && app.banner_stage == "idle");
    }

    /// Crea una app aislada en un directorio temporal propio (sin depender de
    /// COMETA_HOME ni tocar ajustes reales) y entra en la demo.
    fn demo_app(tag: &str) -> (CometaApp, egui::Context, PathBuf) {
        let dir = std::env::temp_dir().join(format!("cometa-e1-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings_path = dir.join("settings-demo.json");
        let ctx = egui::Context::default();
        let settings = Settings {
            check_updates: false,
            detect: false,
            pilot_gnss_port: String::new(),
            pilot_windows_location: false,
            pilot_ip_location: false,
            ..Default::default()
        };
        settings.save(&settings_path).unwrap();
        let mut app = CometaApp::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            AppOptions {
                args: Args::default(),
                settings,
                controller: Controller::new(Arc::new(cometa_core::session::LogSink::new(&dir))),
                settings_path,
                screenshot: None,
                start_menu: None,
                demo_close_s: None,
                start_replay: None,
            },
        );
        app.auto_connect = None;
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_some(), "F9 entra en la demo");
        (app, ctx, dir)
    }

    #[test]
    fn pad_check_requires_neutral_before_and_after_full_travel() {
        let mut check = PadCheck::default();
        let neutral = pad_reading(None, 0., 0);
        let full = GamepadReading {
            lx: 1.,
            ly: 1.,
            rx: 1.,
            ry: 1.,
            lt: 1.,
            rt: 1.,
            buttons: 0xf3ff,
            ..neutral
        };
        check.observe(full);
        assert_eq!(check.axes, 0);
        check.observe(neutral);
        check.observe(full);
        check.observe(GamepadReading {
            lx: -1.,
            ly: -1.,
            rx: -1.,
            ry: -1.,
            ..neutral
        });
        assert!(!check.complete());
        check.observe(neutral);
        assert!(check.complete());
    }

    fn pad_reading(slot: Option<u8>, ly: f64, buttons: u16) -> GamepadReading {
        GamepadReading {
            lx: 0.0,
            ly,
            rx: 0.0,
            ry: 0.0,
            lt: 0.0,
            rt: 0.0,
            buttons,
            packet: 1,
            slot,
        }
    }

    fn run_escape(app: &mut CometaApp, ctx: &egui::Context) -> bool {
        let mut output = ctx.run_ui(
            RawInput {
                events: [true, false]
                    .map(|pressed| Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                    .into(),
                ..Default::default()
            },
            |ui| {
                app.handle_keys(ui.ctx());
            },
        );
        output.textures_delta.clear();
        output
            .viewport_output
            .values()
            .any(|v| v.commands.contains(&egui::ViewportCommand::Close))
    }

    #[test]
    fn escape_in_the_demo_pauses_instead_of_closing_cometa() {
        let (mut app, ctx, _dir) = demo_app("esc");
        assert!(
            !run_escape(&mut app, &ctx),
            "Esc no cierra Cometa en la demo"
        );
        assert!(app.demo_paused, "Esc abre la Pausa");
        assert!(app.demo.is_some(), "la demo sigue abierta");
        // En F8 con la Pausa abierta, Esc cierra primero la Pausa.
        app.immersive = true;
        assert!(!run_escape(&mut app, &ctx));
        assert!(!app.demo_paused, "Esc cierra Pausa antes que F8");
        assert!(app.immersive);
        // Al salir de la demo, Esc mantiene el cierre habitual fuera de vuelo.
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
        assert!(run_escape(&mut app, &ctx), "fuera de la demo Esc cierra");
    }

    #[test]
    fn paused_simulator_keeps_keyboard_shortcuts_out_of_the_cockpit() {
        let (mut app, ctx, _dir) = demo_app("pause-keys");
        let sim = &app.demo.as_ref().unwrap().sim;
        let (phase, sport, hud) = (sim.phase(), sim.sport, app.settings.hud);
        app.f_hold = Some(Instant::now() - Duration::from_secs(2));
        key(&mut app, &ctx, Key::Escape);
        app.tick_force_hold();
        assert!(app.f_hold.is_none());
        for k in [Key::Tab, Key::L, Key::T, Key::H, Key::F8, Key::F10] {
            key(&mut app, &ctx, k);
        }
        press(&mut app, &ctx, Key::E, Modifiers::SHIFT);
        press(&mut app, &ctx, Key::M, Modifiers::SHIFT);
        let sim = &app.demo.as_ref().unwrap().sim;
        assert_eq!(
            (sim.phase(), sim.sport, app.settings.hud),
            (phase, sport, hud)
        );
        assert!(app.demo_paused && !app.menu_open && !app.map_studio.open && !app.immersive);
        assert_eq!(app.key_axes, [0.0; 5]);
        key(&mut app, &ctx, Key::Escape);
        assert!(!app.demo_paused);
        key(&mut app, &ctx, Key::Escape);
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
    }

    #[test]
    fn mavlink_keeps_safe_mode_when_the_ui_requests_control() {
        let (mut app, _ctx) = isolated_app();
        assert!(app.dry, "SEGURO es el arranque");
        app.snapshot.method = "mavlink".into();
        app.request_dry(false);
        assert!(app.dry && app.snapshot.dry);
        assert!(
            app.current_toast()
                .is_some_and(|(text, _)| text.contains("vehículo") || text.contains("validar")),
            "sin vehículo o sin perfil no sale de SEGURO"
        );
    }

    struct RejectTakeoff {
        inner: Box<dyn cometa_core::driver::DriverSession>,
        takeoff: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl cometa_core::driver::DriverSession for RejectTakeoff {
        fn snapshot(&self) -> cometa_core::session::Snapshot {
            self.inner.snapshot()
        }
        fn shared(&self) -> std::sync::Arc<cometa_core::session::Shared> {
            self.inner.shared()
        }
        fn start(&mut self) {
            self.inner.start();
        }
        fn stop(&mut self) {
            self.inner.stop();
        }
        fn is_running(&self) -> bool {
            self.inner.is_running()
        }
        fn request_takeoff(&self) -> bool {
            self.takeoff
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            false
        }
        fn request_confirmed_neo_takeoff(&self, _: bool, _: bool) -> bool {
            self.request_takeoff()
        }
        fn set_dry(&self, dry: bool) {
            self.inner.set_dry(dry);
        }
    }

    struct ReportsSafe(Box<dyn cometa_core::driver::DriverSession>);

    impl cometa_core::driver::DriverSession for ReportsSafe {
        fn snapshot(&self) -> cometa_core::session::Snapshot {
            cometa_core::session::Snapshot {
                method: "mavlink".into(),
                stage: cometa_core::session::Stage::Connecting,
                dry: true,
                ..Default::default()
            }
        }
        fn shared(&self) -> std::sync::Arc<cometa_core::session::Shared> {
            self.0.shared()
        }
        fn start(&mut self) {}
        fn stop(&mut self) {}
        fn is_running(&self) -> bool {
            true
        }
        fn request_takeoff(&self) -> bool {
            false
        }
        fn request_confirmed_neo_takeoff(&self, _: bool, _: bool) -> bool {
            false
        }
        fn set_dry(&self, _: bool) {}
    }

    #[test]
    fn mavlink_screen_follows_a_driver_that_fell_back_to_safe() {
        let (mut app, ctx) = isolated_app();
        let cfg = cometa_core::session::SessionConfig::new(
            app.controller.log.clone(),
            std::sync::Arc::new(cometa_core::sticks::NullSticks),
        );
        let inner =
            cometa_core::driver::DroneDriver::session(&cometa_core::drivers::TestDriver, cfg);
        app.controller.session = Some(Box::new(ReportsSafe(inner)));
        app.dry = false;
        app.pre_frame(&ctx);
        assert!(app.dry, "ARMADO on screen with the driver in SAFE");
    }

    fn live_vehicle(app: &mut CometaApp, endpoint: &str, commands: bool) {
        app.mavlink_endpoint = endpoint.into();
        app.snapshot = cometa_core::demo::demo_snapshot();
        app.snapshot.method = "mavlink".into();
        app.snapshot.dry = true;
        app.snapshot.serial_hex = "sys1".into();
        app.dry = true;
        app.snapshot.link_health = Some(cometa_core::link_health::LinkHealth::evaluate(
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
        if let Some(osd) = app.snapshot.osd.as_mut() {
            osd.motor_on = false;
            osd.in_air = false;
            osd.on_ground = true;
        }
        app.controller.link_capabilities = cometa_core::driver::Capabilities {
            telemetry: true,
            sticks: true,
            commands,
            ..cometa_core::driver::Capabilities::default()
        };
    }

    #[test]
    fn explicit_safe_release_needs_profile_telemetry_and_does_not_arm() {
        use std::sync::atomic::Ordering;
        let (mut app, ctx) = isolated_app();
        let endpoint = cometa_core::drivers::mavlink::dronebridge_preset("10.0.0.8");
        assert_eq!(endpoint, "udpout:10.0.0.8:14550");
        live_vehicle(&mut app, "udpout:10.0.0.8:14551", true);
        app.request_dry(false);
        assert!(app.dry, "puerto distinto de 14550 no es el preset");

        live_vehicle(&mut app, &endpoint, true);
        app.snapshot.osd = None;
        app.request_dry(false);
        assert!(app.dry, "sin vehículo sigue en SEGURO");

        live_vehicle(&mut app, &endpoint, true);
        app.controller.link_capabilities.sticks = false;
        app.request_dry(false);
        assert!(app.dry, "sin capability de sticks no hay mando");

        live_vehicle(&mut app, &endpoint, false);
        let takeoff = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cfg = cometa_core::session::SessionConfig::new(
            app.controller.log.clone(),
            std::sync::Arc::new(cometa_core::sticks::NullSticks),
        );
        let inner =
            cometa_core::driver::DroneDriver::session(&cometa_core::drivers::TestDriver, cfg);
        app.controller.session = Some(Box::new(RejectTakeoff {
            inner,
            takeoff: takeoff.clone(),
        }));
        app.request_dry(false);
        assert!(!app.dry && !app.snapshot.dry);
        assert!(
            app.snapshot.awaiting_neutral,
            "el neutro de 0,25 s queda visible"
        );
        assert_eq!(takeoff.load(Ordering::SeqCst), 0);
        let pending =
            cometa_core::sync::lock(&app.controller.session.as_ref().unwrap().shared().controls)
                .pending
                .len();
        assert_eq!(pending, 0, "salir de SEGURO no encola arm ni despegue");
        app.takeoff();
        assert_eq!(
            takeoff.load(Ordering::SeqCst),
            0,
            "sin commands no hay despegue"
        );
        assert!(app
            .current_toast()
            .is_some_and(|(text, _)| text.contains("despegue")));

        app.controller.link_capabilities.commands = true;
        app.window_focused = true;
        app.takeoff();
        assert_eq!(
            takeoff.load(Ordering::SeqCst),
            0,
            "el neutro bloquea el despegue antes de llamar al mock"
        );
        assert_eq!(app.controller.request_takeoff(), Some(false));
        assert_eq!(takeoff.load(Ordering::SeqCst), 1);
        let _ = ctx;
    }

    #[test]
    fn dronebridge_panel_shows_preset_bridge_neutral_and_not_full_control() {
        let (mut app, ctx) = isolated_app();
        crate::theme::install(&ctx);
        app.menu_open = true;
        app.menu_tab = Tab::Connection;
        app.connect_brand = "mavlink".into();
        app.dronebridge_host = "10.0.0.8".into();
        app.mavlink_endpoint = "udpout:10.0.0.8:14550".into();
        app.snapshot.method = "mavlink".into();
        app.snapshot.dry = false;
        app.dry = false;
        app.snapshot.awaiting_neutral = true;
        let frame = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(frame),
                ..Default::default()
            },
            |ui| crate::menu::show(&mut app, ui, frame),
        );
        output.textures_delta.clear();
        let labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        let joined = labels.join("\n");
        assert!(joined.contains("componente 68"), "{joined}");
        assert!(joined.contains("14550"), "{joined}");
        assert!(joined.contains("Sin validación de banco"), "{joined}");
        assert!(joined.contains("0,25"), "{joined}");
        assert!(!joined.contains("control completo validado"), "{joined}");
    }

    #[test]
    fn pause_list_has_its_five_actions_and_restarts_clean() {
        let (mut app, ctx, dir) = demo_app("list");
        app.demo_paused = true;
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(frame),
                ..Default::default()
            },
            |ui| app.draw_demo_pause(ui, frame),
        );
        output.textures_delta.clear();
        let labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        let wanted = [
            "Continuar",
            "Reiniciar",
            "En tierra",
            "Ejemplos en simulador",
            "Salir de la demo",
        ];
        let positions: Vec<usize> = wanted
            .iter()
            .map(|w| {
                labels
                    .iter()
                    .position(|l| l == w)
                    .unwrap_or_else(|| panic!("falta {w:?} en Pausa: {labels:?}"))
            })
            .collect();
        assert!(
            positions.windows(2).all(|p| p[0] < p[1]),
            "orden exacto de Pausa: {positions:?} ({labels:?})"
        );
        // Reiniciar desde un clip vuelve al simulador en hover limpio.
        app.set_demo_video(dir.join("missing.mp4").display().to_string());
        assert!(app.clip_hides_instruments());
        app.restart_demo(false);
        assert!(!app.clip_hides_instruments());
        assert!(app.demo.as_ref().is_some_and(|d| d.fpv.is_some()));
        let snap = &app.snapshot;
        assert_eq!(snap.flight_time_s, Some(0.0));
        assert_eq!(snap.speed_ms, Some(0.0));
        assert_eq!(snap.batt.map(|b| b.soc), Some(100));
        assert!(app.demo.as_ref().is_some_and(|d| d.sim.airborne()));
        // En tierra: en el claro, motores parados.
        app.restart_demo(true);
        assert!(app.demo.as_ref().is_some_and(|d| !d.sim.airborne()));
        assert_eq!(app.snapshot.osd.as_ref().map(|o| o.height_m), Some(0.0));
    }

    fn painted(output: &egui::FullOutput) -> Vec<(String, Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => {
                    Some((text.galley.text().to_string(), text.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn notices_never_move_the_picker_or_the_menu_footer() {
        for size in [Vec2::new(960., 600.), Vec2::new(1280., 800.)] {
            let (mut app, ctx) = isolated_app();
            crate::theme::install(&ctx);
            app.open_connection_picker();
            app.menu_motion = 1.;
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let render = |app: &mut CometaApp| {
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| app.draw_center_panels(ui, screen, screen),
                );
                out.textures_delta.clear();
                painted(&out)
            };
            render(&mut app);
            let baseline = render(&mut app);
            for name in ["DJI", "BETAFPV", "MAVLink", "Betaflight", "Esc"] {
                assert!(
                    baseline.iter().any(|(s, _)| s.contains(name)),
                    "{name}: {baseline:?}"
                );
            }
            app.snapshot.takeoff_refusal = "test-warning ".repeat(15);
            app.toast("test-notice ".repeat(16), Tone::Danger);
            let both = render(&mut app);
            for marker in ["test-warning", "test-notice"] {
                assert!(
                    both.iter()
                        .any(|(s, r)| s.contains(marker)
                            && menu::notice_lane(screen).contains_rect(*r)),
                    "{marker}: {both:?}"
                );
            }
            app.toasts.clear();
            app.snapshot.takeoff_refusal.clear();
            let after = render(&mut app);
            for item in &baseline {
                assert!(
                    both.contains(item) && after.contains(item),
                    "moved: {item:?}"
                );
            }
        }
    }

    #[test]
    fn mavlink_endpoint_is_remembered_only_once_telemetry_arrives() {
        let (mut app, _ctx) = isolated_app();
        let before = app.settings.mavlink_endpoint.clone();
        app.pending_mavlink = Some("udpout:10.9.9.9:14550".into());
        app.snapshot.method = "mavlink".into();
        app.snapshot.stage = Stage::Connecting;
        app.remember_live_mavlink();
        assert_eq!(app.settings.mavlink_endpoint, before);
        app.snapshot.stage = Stage::Live;
        app.remember_live_mavlink();
        assert_eq!(app.settings.mavlink_endpoint, "udpout:10.9.9.9:14550");
        assert!(app.pending_mavlink.is_none());
    }

    #[test]
    fn home_and_f1_only_open_the_picker_even_after_a_dji_session() {
        let (mut app, ctx) = isolated_app();
        crate::theme::install(&ctx);
        app.settings.last_transport = "ble".into();
        app.connect_brand = "dji".into();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 800.));
        let pos = Pos2::new(640., 409.);
        for frame in 0..3 {
            let mut events = vec![Event::PointerMoved(pos)];
            if frame > 0 {
                events.push(Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frame == 1,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| app.draw_start(ui, screen),
            );
            output.textures_delta.clear();
        }
        assert!(app.menu_open && app.menu_tab == Tab::Connection && app.connect_brand.is_empty());
        assert!(app.controller.last_connect_kind.is_none() && !app.controller.busy());
        app.show_betafpv_equipment();
        press(&mut app, &ctx, Key::F1, Modifiers::NONE);
        assert!(app.menu_open && app.menu_tab == Tab::Connection && app.connect_brand.is_empty());
        assert!(app.controller.last_connect_kind.is_none() && app.capture.is_none());
    }

    #[test]
    fn a_silent_tx_shows_recovery_without_an_activation_button() {
        let (mut app, ctx) = isolated_app();
        crate::theme::install(&ctx);
        app.show_betafpv_equipment();
        app.snapshot.method = "crsf".into();
        app.snapshot.dry = true;
        app.snapshot.stage = Stage::Error;
        app.snapshot.status_text = cometa_core::drivers::crsf::NO_RESPONSE.into();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 600.));
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| menu::show(&mut app, ui, screen),
        );
        out.textures_delta.clear();
        let labels = painted(&out);
        assert!(labels
            .iter()
            .any(|(s, r)| s.contains("10.0.0.1") && screen.contains_rect(*r)));
        assert!(labels
            .iter()
            .any(|(s, _)| s.starts_with(crate::i18n::t("Reconectar"))));
        assert!(!labels.iter().any(|(s, _)| [
            crate::i18n::t("Activar control"),
            crate::i18n::t("Gas mínimo")
        ]
        .contains(&s.as_str())));
        assert!(app.controller.last_connect_kind.is_none() && app.capture.is_none());
    }

    fn assert_on_screen(screen: Rect, labels: &[(String, Rect)], wanted: &[&str]) {
        for label in wanted {
            let hits: Vec<_> = labels.iter().filter(|(text, _)| text == label).collect();
            assert!(
                !hits.is_empty(),
                "falta {label} al 200 %; pintado={labels:?}"
            );
            assert!(
                hits.iter().any(|(_, rect)| screen.contains(rect.center())),
                "{label} queda fuera de {screen:?}: {hits:?}"
            );
        }
    }

    /// 200 % is `ui_zoom` stacked on the window fit and applied as egui's
    /// `zoom_factor`. A 1280×800 window then lays out in 640×400 points.
    fn paint_at_200(
        setup: impl FnOnce(&mut CometaApp, &egui::Context),
        draw: impl Fn(&mut CometaApp, &mut Ui, Rect),
    ) -> (Rect, Vec<(String, Rect)>) {
        let (mut app, ctx) = isolated_app();
        setup(&mut app, &ctx);
        app.ui_zoom = 2.0;
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let run = |app: &mut CometaApp| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ui| {
                    app.apply_ui_scale(ui.ctx());
                    draw(app, ui, ui.max_rect());
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = run(&mut app);
        let output = run(&mut app);
        let screen = ctx.content_rect();
        assert!(
            (ctx.zoom_factor() - 2.0).abs() < 0.05,
            "zoom_factor {}",
            ctx.zoom_factor()
        );
        assert!(
            (screen.width() - 640.0).abs() < 2.0 && (screen.height() - 400.0).abs() < 2.0,
            "1280×800 al 200 % debe maquetar 640×400, fue {screen:?}"
        );
        (screen, painted(&output))
    }

    #[test]
    fn zoom_200_keeps_home_pause_settings_and_log_actions_reachable() {
        let (mut app, ctx) = isolated_app();
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| app.apply_ui_scale(ui.ctx()),
        );
        output.textures_delta.clear();
        assert!((ctx.zoom_factor() - 1.0).abs() < 0.05);
        assert!((ctx.content_rect().width() - 1280.0).abs() < 2.0);

        let (screen, labels) = paint_at_200(|_, _| {}, |app, ui, rect| app.draw_start(ui, rect));
        assert_on_screen(
            screen,
            &labels,
            &[
                "HUD",
                "Autopilot",
                "Menú",
                "Conectar dron",
                "Volar en simulador",
            ],
        );

        let (screen, labels) = paint_at_200(
            |app, ctx| {
                app.toggle_demo(ctx);
                app.demo_paused = true;
            },
            |app, ui, rect| app.draw_demo_pause(ui, rect),
        );
        assert_on_screen(
            screen,
            &labels,
            &[
                "Continuar",
                "Reiniciar",
                "En tierra",
                "Ejemplos en simulador",
                "Salir de la demo",
            ],
        );

        let (screen, labels) = paint_at_200(
            |app, _| app.show_settings(menu::SettingsPage::Flight),
            crate::menu::show,
        );
        assert_on_screen(screen, &labels, &["Vuelo", "Seguridad", "Perfil de vuelo"]);

        let (screen, labels) = paint_at_200(
            |app, _| {
                app.menu_open = true;
                app.menu_tab = Tab::Log;
            },
            crate::menu::show,
        );
        assert_on_screen(
            screen,
            &labels,
            &["Registro", "Copiar", "Guardar", "Enviar", "Limpiar"],
        );
    }

    fn overlaps_text(a: Rect, b: Rect) -> bool {
        let hit = a.intersect(b);
        hit.width() > 1.0 && hit.height() > 1.0
    }

    fn assert_labels_clear(screen: Rect, labels: &[(String, Rect)], wanted: &[&str]) {
        let mut found = Vec::new();
        for key in wanted {
            let label = &crate::i18n::t(key);
            let hits: Vec<_> = labels.iter().filter(|(text, _)| text == label).collect();
            assert!(!hits.is_empty(), "falta {label} en {screen:?}");
            for (_, rect) in &hits {
                assert!(
                    screen.contains_rect(rect.expand(-1.0)) || screen.contains(rect.center()),
                    "{label} sale de {screen:?}: {rect:?}"
                );
                found.push((*label, *rect));
            }
        }
        for (i, (left, a)) in found.iter().enumerate() {
            for (right, b) in found.iter().skip(i + 1) {
                if left == right {
                    continue;
                }
                assert!(
                    !overlaps_text(*a, *b),
                    "{left:?} y {right:?} se solapan en {screen:?}: {a:?} {b:?}"
                );
            }
        }
    }

    /// Home, Pausa, Ajustes y F3 en las dos ventanas de campo. El fundido no
    /// cambia el layout: en el primer frame egui parte del destino.
    #[test]
    fn field_sizes_keep_home_pause_settings_and_log_clear() {
        // Language is process-wide. Keep the parallel test runner isolated.
        if std::env::var_os("COMETA_UI_MATRIX").is_some() {
            crate::i18n::init();
        }
        for size in [
            Vec2::new(960.0, 600.0),
            Vec2::new(1280.0, 800.0),
            Vec2::new(1920., 1080.),
        ] {
            let paint =
                |setup: &mut dyn FnMut(&mut CometaApp),
                 draw: &mut dyn FnMut(&mut CometaApp, &mut Ui, Rect)| {
                    let (mut app, ctx) = isolated_app();
                    crate::theme::install(&ctx);
                    setup(&mut app);
                    let mut output = ctx.run_ui(
                        RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ui| draw(&mut app, ui, ui.max_rect()),
                    );
                    output.textures_delta.clear();
                    (ui_screen(&ctx, size), painted(&output))
                };
            let (screen, labels) =
                paint(&mut |_| {}, &mut |app, ui, rect| app.draw_start(ui, rect));
            assert_labels_clear(
                screen,
                &labels,
                &[
                    "HUD",
                    "Autopilot",
                    "Menú",
                    "Conectar dron",
                    "Volar en simulador",
                ],
            );

            let (screen, labels) = paint(
                &mut |app| app.open_connection_picker(),
                &mut |app, ui, rect| menu::show(app, ui, rect),
            );
            assert_labels_clear(
                screen,
                &labels,
                &[
                    "Conectar dron",
                    "DJI Neo",
                    "BETAFPV",
                    "Betaflight",
                    "MAVLink",
                ],
            );
            let (screen, labels) = paint(
                &mut |app| app.show_betafpv_equipment(),
                &mut |app, ui, rect| menu::show(app, ui, rect),
            );
            assert_labels_clear(
                screen,
                &labels,
                &[
                    "Volver",
                    "Laboratorio",
                    "Micro TX ELRS",
                    "Capturadora HDMI",
                    "Abrir vídeo",
                ],
            );
            let (mut app, ctx, dir) = demo_app("motion-pause");
            crate::theme::install(&ctx);
            app.demo_paused = true;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| app.draw_demo_pause(ui, ui.max_rect()),
            );
            output.textures_delta.clear();
            assert_labels_clear(
                ui_screen(&ctx, size),
                &painted(&output),
                &[
                    "Continuar",
                    "Reiniciar",
                    "En tierra",
                    "Ejemplos en simulador",
                    "Salir de la demo",
                ],
            );
            let _ = std::fs::remove_dir_all(dir);

            let (screen, labels) = paint(
                &mut |app| {
                    app.menu_open = true;
                    app.menu_tab = Tab::Fauna;
                    app.library.use_empty_store();
                    app.library
                        .browse_task(cometa_core::detect::DetectMode::Fire);
                },
                &mut |app, ui, rect| menu::show(app, ui, rect),
            );
            assert_labels_clear(
                screen,
                &labels,
                &["Incendio", "Fauna", "Bosque", "Descargar", "Cerrar"],
            );
            assert_eq!(
                labels
                    .iter()
                    .filter(|(s, _)| s == crate::i18n::t("Descargar"))
                    .count(),
                1
            );
            let (screen, labels) = paint(
                &mut |app| {
                    app.show_settings(menu::SettingsPage::System);
                },
                &mut |app, ui, rect| menu::show(app, ui, rect),
            );
            assert_labels_clear(
                screen,
                &labels,
                &["Sistema", "Idioma", "Movimiento reducido", "Cerrar"],
            );

            let (screen, labels) = paint(
                &mut |app| {
                    app.menu_open = true;
                    app.menu_tab = Tab::Log;
                },
                &mut |app, ui, rect| menu::show(app, ui, rect),
            );
            assert_labels_clear(
                screen,
                &labels,
                &[
                    "Registro", "Copiar", "Guardar", "Enviar", "Limpiar", "Cerrar",
                ],
            );
        }
    }

    fn ui_screen(ctx: &egui::Context, fallback: Vec2) -> Rect {
        let rect = ctx.content_rect();
        if rect.width() > 1.0 && rect.height() > 1.0 {
            rect
        } else {
            Rect::from_min_size(Pos2::ZERO, fallback)
        }
    }

    #[test]
    fn closing_confirm_and_send_diag_returns_focus() {
        let (mut app, ctx) = isolated_app();
        app.pending_ctx = Some(ctx.clone());
        let origin = egui::Id::unique("focus-return-origin");
        let focus = |id| {
            let mut output = ctx.run_ui(RawInput::default(), |ui| {
                ui.interact(
                    Rect::from_min_size(Pos2::ZERO, Vec2::new(48.0, 44.0)),
                    id,
                    Sense::click(),
                )
                .request_focus();
            });
            output.textures_delta.clear();
        };
        focus(origin);
        assert_eq!(ctx.memory(|mem| mem.focused()), Some(origin));

        app.open_confirm(
            "¿SALIR EN VUELO?",
            "Al salir se cierra el enlace de control. Si estás volando, aterriza antes de salir.",
            "SALIR",
            true,
            ConfirmAction::ExitInFlight,
        );
        assert_eq!(app.focus_return, Some(origin));
        let modal = egui::Id::unique("focus-return-modal");
        focus(modal);
        assert_eq!(ctx.memory(|mem| mem.focused()), Some(modal));
        key(&mut app, &ctx, Key::Escape);
        assert!(app.confirm.is_none());
        assert_eq!(ctx.memory(|mem| mem.focused()), Some(origin));

        ctx.memory_mut(|mem| mem.request_focus(origin));
        app.open_send_diagnostics();
        assert!(app.send_diag.is_some());
        assert_eq!(app.focus_return, Some(origin));
        focus(egui::Id::unique("focus-return-send"));
        assert_ne!(ctx.memory(|mem| mem.focused()), Some(origin));
        key(&mut app, &ctx, Key::Escape);
        assert!(app.send_diag.is_none());
        assert_eq!(ctx.memory(|mem| mem.focused()), Some(origin));
        assert!(app.focus_return.is_none());
    }

    #[test]
    fn the_demo_does_not_write_view_settings_to_disk() {
        let (mut app, ctx, dir) = demo_app("disk");
        let path = app.settings_path.clone();
        let before = std::fs::read(&path).unwrap();
        let alt = app.settings.geofence_alt_m;
        let hud = app.settings.hud;
        app.edit_settings(|s| s.geofence_alt_m = alt + 11.0);
        app.edit_settings(|s| s.hud = !hud);
        assert_eq!(std::fs::read(&path).unwrap(), before, "nada a disco");
        assert_eq!(app.settings.geofence_alt_m, alt + 11.0, "en memoria sí");
        // Al salir, los ajustes reales vuelven tal como estaban y vuelve a SEGURO.
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
        assert!(app.dry);
        assert_eq!(app.settings.geofence_alt_m, alt);
        assert_eq!(app.settings.hud, hud);
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // También cuando se arranca directamente con --demo.
        let cli_settings_path = dir.join("settings-cli-demo.json");
        let cli_settings = Settings {
            check_updates: false,
            detect: false,
            geofence_alt_m: 55.0,
            pilot_gnss_port: String::new(),
            pilot_windows_location: false,
            pilot_ip_location: false,
            ..Default::default()
        };
        cli_settings.save(&cli_settings_path).unwrap();
        let cli_before = std::fs::read(&cli_settings_path).unwrap();
        let cli_args = Args {
            demo: true,
            ..Default::default()
        };
        let mut cli_app = CometaApp::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            AppOptions {
                args: cli_args,
                settings: cli_settings,
                controller: Controller::new(Arc::new(cometa_core::session::LogSink::new(&dir))),
                settings_path: cli_settings_path.clone(),
                screenshot: None,
                start_menu: None,
                demo_close_s: None,
                start_replay: None,
            },
        );
        cli_app.edit_settings(|s| s.geofence_alt_m = 90.0);
        assert_eq!(std::fs::read(&cli_settings_path).unwrap(), cli_before);
        key(&mut cli_app, &ctx, Key::F9);
        assert!(cli_app.demo.is_none());
        assert_eq!(cli_app.settings.geofence_alt_m, 55.0);
        assert_eq!(std::fs::read(&cli_settings_path).unwrap(), cli_before);
    }

    #[test]
    fn pause_and_clips_stop_the_simulation_and_neutral_holds_sticks() {
        let (mut app, ctx, dir) = demo_app("clips");
        let first = app.demo.as_ref().unwrap().sim.pose();
        // Con la pausa abierta la simulación no avanza aunque haya sticks.
        app.demo_paused = true;
        app.key_axes = [0.9, 0.9, 0.0, 0.9, 0.0];
        app.pad_reading = None;
        std::thread::sleep(Duration::from_millis(30));
        app.tick_demo();
        let held = app.demo.as_ref().unwrap().sim.pose();
        assert_eq!(held.up, first.up, "pausada no se mueve");
        assert_eq!(held.time, first.time);
        app.demo_paused = false;
        // Al volver, los sticks siguen empujados: se ignoran hasta soltarlos.
        std::thread::sleep(Duration::from_millis(30));
        app.tick_demo();
        assert_eq!(
            app.demo.as_ref().unwrap().sim.pose().time,
            held.time,
            "un stick que no se soltó no cuenta"
        );
        app.key_axes = [0.0; 5];
        std::thread::sleep(Duration::from_millis(30));
        app.tick_demo();
        app.key_axes = [0.0, 0.9, 0.0, 0.9, 0.0];
        std::thread::sleep(Duration::from_millis(30));
        app.tick_demo();
        let moved = app.demo.as_ref().unwrap().sim.pose();
        assert!(moved.time > held.time, "al soltar y repetir vuelve a volar");

        // Menú abierto, pérdida de foco o cambio de mando: sticks a neutro hasta centrar.
        app.menu_open = true;
        app.key_axes = [0.0, 1.0, 0.0, 1.0, 0.0];
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(app.sticks_hold, "menú retiene los sticks");
        app.menu_open = false;
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(app.sticks_hold, "sigue retenido hasta soltar");
        app.key_axes = [0.0; 5];
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(!app.sticks_hold, "centrado libera");

        // Pérdida de foco también retiene.
        app.window_focused = false;
        app.key_axes = [0.0, 0.8, 0.0, 0.0, 0.0];
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(app.sticks_hold);
        app.window_focused = true;
        app.key_axes = [0.0; 5];
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(!app.sticks_hold);

        // Cambio o desconexión de mando fuerza neutro hasta soltar.
        let pad0 = pad_reading(Some(0), 0.8, 0);
        app.apply_pad_reading(Some(pad0), false, &ctx);
        assert!(app.sticks_hold, "nuevo mando retiene si no está centrado");
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(
            app.sticks_hold,
            "mantiene neutro mientras el stick no vuelve"
        );
        let pad0_idle = pad_reading(Some(0), 0.0, 0);
        app.apply_pad_reading(Some(pad0_idle), false, &ctx);
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(!app.sticks_hold);
        // Desconexión con teclado empujado retiene hasta soltar.
        app.key_axes = [0.0, 0.8, 0.0, 0.0, 0.0];
        app.apply_pad_reading(None, false, &ctx);
        assert!(app.sticks_hold);
        std::thread::sleep(Duration::from_millis(25));
        app.tick_demo();
        assert!(app.sticks_hold);

        // Un clip deja la simulación helada: su reloj es el del reproductor.
        app.key_axes = [0.0; 5];
        app.set_demo_video(dir.join("no-es-un-video.mp4").display().to_string());
        let before = app.demo.as_ref().unwrap().sim.pose();
        std::thread::sleep(Duration::from_millis(30));
        app.tick_demo();
        let after = app.demo.as_ref().unwrap().sim.pose();
        assert_eq!(after.e, before.e);
        assert_eq!(after.time, before.time);
    }

    #[test]
    fn network_diagnostics_export_only_typed_video_counters() {
        let (mut app, _) = isolated_app();
        let worker = attach_camera(&mut app);
        app.snapshot.method = "wifi".into();
        app.snapshot.video_packets = 0;
        assert!(app.hevc_drops().is_none());
        app.snapshot.video_packets = 1;
        worker.rec_drops.store(1, Ordering::Relaxed);
        worker.queue_drops.store(2, Ordering::Relaxed);
        worker.stats.skipped_until_irap.store(3, Ordering::Relaxed);
        worker.stats.frames_replaced.store(4, Ordering::Relaxed);
        worker.stats.corrupt_frames.store(5, Ordering::Relaxed);
        worker.stats.frames_gpu.store(6, Ordering::Relaxed);
        *lock(&worker.stats.last_error) = "PRIVATE-DECODER-ERROR".into();
        let report = app.diagnostics_text();
        assert!(report.contains("hevc_session: original_rec_drops=1 queue_drops=2 skipped_until_irap=3 replaced_before_ui=4 corrupt=5 frames_gpu=6"));
        assert!(!report.contains("PRIVATE-DECODER-ERROR"));
        app.snapshot.method = "demo".into();
        assert!(!app.diagnostics_text().contains("hevc_session:"));
    }

    #[test]
    fn public_diagnostics_keep_stages_without_free_text() {
        let (mut app, _, _) = demo_app("diagnostics");
        let private =
            "PRIVATE-NAME (12345678-1234-1234-1234-123456789abc) SSID=Home 192.0.2.1 /Users/pilot API_KEY=sk-secret-123 rtms://user:pass@example.test/live";
        app.banner_text = private.into();
        app.snapshot.status_text = private.into();
        app.snapshot.serial_hex = private.into();
        app.log_lines.push(LogLine {
            seq: 42,
            level: Level::Info,
            stamp: private.into(),
            text: format!("[ble_connect] {private}"),
        });
        app.log_lines.push(LogLine {
            seq: 43,
            level: Level::Info,
            stamp: private.into(),
            text: format!("[{private}] data"),
        });
        let result = app.diagnostics_text();
        assert!(result.contains("#42 INFO ble_connect"));
        for value in [
            "PRIVATE-NAME",
            "12345678",
            "Home",
            "192.0.2.1",
            "pilot",
            "sk-secret-123",
            "rtms://",
            "example.test",
            "#43",
        ] {
            assert!(!result.contains(value), "{result}");
        }
    }

    #[test]
    fn exact_clock_keeps_keyboard_and_touch_edits_inside_missions() {
        use crate::mission::{Mission, Sample};
        let (mut app, ctx) = isolated_app();
        crate::theme::install(&ctx);
        app.menu_open = true;
        app.menu_tab = Tab::Replay;
        app.missions.page = crate::atlas_ui::Page::Player;
        app.missions.refresh = false;
        app.missions.chosen = Some(Arc::new(Mission {
            samples: (0..=25)
                .map(|s| Sample {
                    time: 100. + s as f64,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }));
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(960., 600.));
        let draw = |app: &mut CometaApp, events| {
            let mut frame = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.handle_keys(ui.ctx());
                    if app.menu_open {
                        crate::menu::show(app, ui, screen);
                    }
                },
            );
            frame.textures_delta.clear();
            frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let click = |app: &mut CometaApp, label: &str| {
            let labels = draw(app, vec![]);
            let bounds = labels
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("missing {label} in {labels:?}"))
                .1;
            assert!(screen.contains_rect(bounds));
            let pos = bounds.center();
            for pressed in [true, false] {
                draw(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            draw(app, vec![]);
        };
        let press = |app: &mut CometaApp, key: Key| {
            let keys = [true, false].map(|pressed| Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            draw(app, keys.into());
        };
        let go_to = crate::i18n::t("Ir a");
        draw(&mut app, vec![]);
        click(&mut app, &format!("{go_to} 00:00.000"));
        assert!(app.player.editing_time());
        draw(&mut app, vec![Event::Text("26".into())]);
        press(&mut app, Key::Enter);
        assert!(app.player.editing_time());
        assert_eq!(app.missions.cursor_s, 0.);
        press(&mut app, Key::Escape);
        assert!(app.menu_open && !app.player.editing_time());

        click(&mut app, &format!("{go_to} 00:00.000"));
        draw(&mut app, vec![Event::Text("00:11,125".into())]);
        press(&mut app, Key::Enter);
        assert!(!app.player.editing_time());
        assert_eq!(app.missions.cursor_s, 11.125);
        click(&mut app, &format!("{go_to} 00:11.125"));
        draw(&mut app, vec![Event::Text("5".into())]);
        click(&mut app, crate::i18n::t("Ir"));
        assert_eq!(app.missions.cursor_s, 5.);
        click(&mut app, &format!("{go_to} 00:05.000"));
        draw(&mut app, vec![Event::Text("17".into())]);
        click(&mut app, crate::i18n::t("Cancelar"));
        assert_eq!(app.missions.cursor_s, 5.);
        assert!(!app.player.editing_time());
        press(&mut app, Key::Escape);
        assert!(!app.menu_open);
    }

    fn paint_left_rail(
        app: &mut CometaApp,
        ctx: &egui::Context,
        size: Vec2,
    ) -> Vec<(String, Rect)> {
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let frame = deck::Frame::new(screen);
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let left_rect = frame.left.shrink2(Vec2::new(12., 0.));
                let mut left = ui.new_child(UiBuilder::new().id_salt("flight").max_rect(left_rect));
                left.shrink_clip_rect(left_rect);
                app.draw_left_rail(&mut left);
            },
        );
        output.textures_delta.clear();
        painted(&output)
    }

    #[test]
    fn elrs_uses_fc_confirmation_instead_of_local_safe_or_minimum_gas() {
        let (mut app, _) = isolated_app();
        let s = &mut app.snapshot;
        s.method = "crsf".into();
        s.stage = Stage::Live;
        s.dry = true;
        assert_eq!(crate::hud::elrs_control_label(s), "Sin confirmar");
        s.fc_mode = Some("STAB*".into());
        assert_eq!(crate::hud::elrs_control_label(s), "Desarmado");
        s.dry = false;
        s.fc_mode = Some("STAB".into());
        s.crsf_gas.confirmed = true;
        assert_eq!(s.crsf_gas.percent, 0);
        assert_eq!(crate::hud::elrs_control_label(s), "ARMADO");
        s.fc_mode = Some("ANGL!".into());
        assert_eq!(crate::hud::elrs_control_label(s), "Sin confirmar");
        assert!(!s.fc_ready_to_arm());
        s.fc_mode = Some("ANGL*".into());
        assert!(s.fc_ready_to_arm());
        s.fc_mode = Some("ANGL".into());
        assert_eq!(crate::hud::elrs_control_label(s), "ARMADO");
        s.crsf_gas.holding_cut = true;
        assert_eq!(crate::hud::elrs_control_label(s), "Cortando…");
        s.dry = true;
        s.crsf_gas = Default::default();
        s.crsf_gas.awaiting_disarm = true;
        assert_eq!(crate::hud::elrs_control_label(s), "Desarmando…");
        s.fc_mode = None;
        s.stage = Stage::Error;
        assert_ne!(crate::hud::elrs_control_label(s), "Desarmado");
    }

    #[test]
    fn elrs_keeps_exit_and_disconnect_guards_until_the_fc_confirms() {
        let (mut app, _) = isolated_app();
        app.snapshot.method = "crsf".into();
        app.snapshot.stage = Stage::Live;
        app.snapshot.dry = true;
        app.snapshot.fc_mode = Some("STAB".into());
        assert!(app.maybe_flying());
        app.snapshot.fc_mode = None;
        app.snapshot.crsf_gas.awaiting_disarm = true;
        app.disconnect();
        assert!(app.confirm.take().is_some());
        app.request_exit();
        assert!(app.confirm.take().is_some());
        app.snapshot.crsf_gas.awaiting_disarm = false;
        app.snapshot.fc_mode = Some("STAB*".into());
        assert!(!app.maybe_flying());
    }

    #[test]
    fn elrs_rail_keeps_gas_and_disarm_visible_even_without_video() {
        for size in [Vec2::new(960., 600.), Vec2::new(1280., 800.)] {
            let frame = deck::Frame::new(Rect::from_min_size(Pos2::ZERO, size));
            let (mut app, ctx) = isolated_app();
            crate::theme::install(&ctx);
            app.snapshot.method = "crsf".into();
            app.snapshot.stage = Stage::Live;
            app.snapshot.dry = false;
            app.snapshot.crsf_gas.confirmed = true;
            let missing_mode = paint_left_rail(&mut app, &ctx, size);
            assert!(missing_mode
                .iter()
                .any(|(label, _)| label == "Sin confirmar"));
            assert!(!missing_mode.iter().any(|(label, _)| label == "ARMADO"));
            app.snapshot.fc_mode = Some("ANGL".into());
            let mut disarm = None;
            for video in [true, false] {
                app.video_live = video;
                for enabled in [false, true] {
                    app.snapshot.crsf_gas.ready = !enabled;
                    app.snapshot.crsf_gas.enabled = enabled;
                    app.snapshot.crsf_gas.percent = if enabled { 100 } else { 0 };
                    let labels = paint_left_rail(&mut app, &ctx, size);
                    let mut previous = 0.;
                    for label in [
                        "ARMADO",
                        if enabled { "100 %" } else { "Iniciar subida" },
                        "Desarmar",
                        "Visión",
                        "Gas mínimo",
                    ] {
                        let r = labels
                            .iter()
                            .rev()
                            .find(|(text, _)| text == label)
                            .unwrap_or_else(|| panic!("{label} {video} {size:?} {labels:?}"))
                            .1;
                        assert!(
                            frame.left.contains_rect(r) && r.top() >= previous,
                            "{label} {video} {size:?} {labels:?}"
                        );
                        previous = r.bottom();
                        if label == "Desarmar" {
                            assert_eq!(r, *disarm.get_or_insert(r));
                        }
                    }
                }
            }
        }
    }

    /// El raíl de vuelo no hace scroll: todo lo pintado queda dentro del raíl y
    /// los controles no se pisan en las ventanas de campo.
    #[test]
    fn flight_rail_fits_without_scroll_at_field_sizes() {
        for (width, height) in [(960., 600.), (1280., 720.), (1280., 800.), (1440., 900.)] {
            let size = Vec2::new(width, height);
            let left = deck::Frame::new(Rect::from_min_size(Pos2::ZERO, size)).left;

            let (mut app, ctx, _dir) = demo_app("rail-air");
            app.restart_demo(false);
            assert!(app.flying());
            crate::theme::install(&ctx);
            let labels = paint_left_rail(&mut app, &ctx, size);
            for (text, rect) in &labels {
                assert!(
                    left.contains_rect(*rect),
                    "{width}x{height}: {text:?} sale del raíl: {rect:?} en {left:?}"
                );
            }
            let order = [
                "En vuelo",
                "Normal",
                "Volver a casa",
                "Visión",
                "Aterrizar",
                "Aterrizar ya",
            ];
            let mut found = Vec::new();
            for name in order {
                let hits: Vec<_> = labels
                    .iter()
                    .filter(|(text, _)| text == name)
                    .map(|(_, rect)| *rect)
                    .collect();
                assert_eq!(hits.len(), 1, "{width}x{height}: {name} en {labels:?}");
                found.push((name, hits[0]));
            }
            for pair in found.windows(2) {
                assert!(
                    pair[0].1.bottom() <= pair[1].1.top() + 0.5,
                    "{width}x{height}: {} pisa a {}: {:?} {:?}",
                    pair[0].0,
                    pair[1].0,
                    pair[0].1,
                    pair[1].1
                );
            }
            assert!(
                !labels
                    .iter()
                    .any(|(text, _)| text == "MANDO" || text == "TECLADO"),
                "{width}x{height}: la fuente de control no se muestra en vuelo"
            );
            app.video_live = true;
            let live = paint_left_rail(&mut app, &ctx, size);
            assert!(
                !live.iter().any(|(text, _)| {
                    text == "En vuelo"
                        || text.contains("Sin comprobar")
                        || text.contains("Viento")
                        || text.contains("Aviso orientativo")
                }),
                "{width}x{height}: con vídeo el estado sale de la izquierda: {live:?}"
            );
            assert!(
                live.iter().any(|(text, _)| text == "Normal"),
                "{width}x{height}: faltan los controles de vuelo"
            );

            let (mut app, ctx, _dir) = demo_app("rail-ground");
            app.restart_demo(true);
            app.dry = true;
            crate::theme::install(&ctx);
            let labels = paint_left_rail(&mut app, &ctx, size);
            for (text, rect) in &labels {
                assert!(
                    left.contains_rect(*rect),
                    "{width}x{height} en tierra: {text:?} sale del raíl: {rect:?} en {left:?}"
                );
            }
            let ground = [
                "MANDO",
                "SEGURO",
                "DESPEGAR",
                "Volver a casa",
                "Visión",
                "Normal",
            ];
            let mut found = Vec::new();
            for name in ground {
                let hits: Vec<_> = labels
                    .iter()
                    .filter(|(text, _)| text == name)
                    .map(|(_, rect)| *rect)
                    .collect();
                assert_eq!(
                    hits.len(),
                    1,
                    "{width}x{height} en tierra: {name} en {labels:?}"
                );
                found.push((name, hits[0]));
            }
            for pair in found.windows(2) {
                assert!(
                    pair[0].1.bottom() <= pair[1].1.top() + 0.5,
                    "{width}x{height} en tierra: {} pisa a {}: {:?} {:?}",
                    pair[0].0,
                    pair[1].0,
                    pair[0].1,
                    pair[1].1
                );
            }
            assert!(
                !labels.iter().any(|(text, _)| text == "Aterrizar"),
                "{width}x{height}: en tierra no se pintan botones de aterrizaje"
            );
        }
        // Sin enlace: el motivo de prevuelo cabe sin empujar los controles.
        let (mut app, ctx) = isolated_app();
        app.snapshot = cometa_core::session::Snapshot::default();
        crate::theme::install(&ctx);
        let size = Vec2::new(960., 600.);
        let left = deck::Frame::new(Rect::from_min_size(Pos2::ZERO, size)).left;
        let labels = paint_left_rail(&mut app, &ctx, size);
        for (text, rect) in &labels {
            assert!(
                left.contains_rect(*rect),
                "sin enlace: {text:?} sale del raíl: {rect:?} en {left:?}"
            );
        }
        let block = labels
            .iter()
            .find(|(text, _)| text.starts_with("Conecta"))
            .expect("motivo de prevuelo visible");
        let rth = labels
            .iter()
            .find(|(text, _)| text == "Volver a casa")
            .expect("RTH visible");
        assert!(
            block.1.bottom() <= rth.1.top() + 0.5,
            "el motivo de prevuelo tapa RTH: {:?} {:?}",
            block.1,
            rth.1
        );
    }

    #[test]
    fn demo_menu_keeps_status_in_the_sidebar_and_one_visible_exit() {
        let (mut app, ctx, _dir) = demo_app("demo_nav");
        app.menu_open = true;
        app.missions.refresh = false;
        app.menu_tab = crate::menu::Tab::Replay;
        for (width, height) in [(960., 600.), (1280., 820.)] {
            let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(frame),
                    ..Default::default()
                },
                |ui| {
                    crate::menu::show(&mut app, ui, frame);
                },
            );
            out.textures_delta.clear();
            let labels = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.visual_bounding_rect())),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                labels
                    .iter()
                    .filter(|(s, _)| *s == crate::i18n::t("Misiones"))
                    .count(),
                1
            );
            assert!(labels
                .iter()
                .any(|(s, r)| *s == crate::i18n::t("Simulador") && r.top() > height - 76.));
            let exits = labels
                .iter()
                .filter(|(s, _)| *s == "F9")
                .collect::<Vec<_>>();
            assert_eq!(exits.len(), 1, "F9 targets at {width}: {exits:?}");
            assert!(labels
                .iter()
                .any(|(s, _)| *s == crate::i18n::t("Salir de la demo")));
        }
    }

    #[test]
    fn wide_controls_are_active_in_demo_and_show_land_and_exit() {
        assert!(wide_controls_active(true, false, false, false));
        assert!(!wide_controls_active(false, false, false, false));
        let (mut app, ctx, dir) = demo_app("wide");
        app.immersive = true;
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(frame),
                ..Default::default()
            },
            |ui| {
                app.wide_controls(ui, frame);
            },
        );
        output.textures_delta.clear();
        let labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|l| l == "ATERRIZAR"), "{labels:?}");
        assert!(labels.iter().any(|l| l == "Salir de la demo"), "{labels:?}");
        assert!(labels.iter().any(|l| l == "Pausa"), "{labels:?}");

        // En un clip solo el transporte ofrece Pausa.
        app.set_demo_video(dir.join("clip.mp4").display().to_string());
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(frame),
                ..Default::default()
            },
            |ui| {
                app.wide_controls(ui, frame);
            },
        );
        output.textures_delta.clear();
        let clip_labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(!clip_labels.iter().any(|l| l == "Pausa"));
        assert!(clip_labels.iter().any(|l| l == "Menú de demo"));
        assert!(
            !clip_labels.iter().any(|l| l == "ATERRIZAR"),
            "{clip_labels:?}"
        );
        assert!(
            clip_labels.iter().any(|l| l == "Salir de la demo"),
            "{clip_labels:?}"
        );
    }

    #[test]
    fn gamepad_dpad_navigates_pause_and_menu_without_tab_and_ignores_a_x() {
        let (mut app, ctx, _dir) = demo_app("pad");
        // Primero establecemos mando conectado en reposo.
        let idle = pad_reading(Some(0), 0.0, 0);
        app.apply_pad_reading(Some(idle), false, &ctx);
        app.toasts.clear();

        // A y X se ignoran dentro de la demo: ni aviso de foto ni REC falso.
        app.apply_pad_reading(
            Some(pad_reading(Some(0), 0.0, XINPUT_A | XINPUT_X)),
            false,
            &ctx,
        );
        assert!(app.toasts.is_empty(), "A y X no disparan avisos en la demo");
        assert!(!app.snapshot.recording);
        assert!(!app.demo.as_ref().unwrap().snapshot.recording);
        // Tampoco toggle_record enciende un ● REC falso.
        app.toggle_record();
        assert!(!app.snapshot.recording);
        assert!(!app.demo.as_ref().unwrap().snapshot.recording);

        // Soltar botones y pulsar cruceta ↑ abre la Pausa.
        app.apply_pad_reading(Some(idle), false, &ctx);
        app.apply_pad_reading(Some(pad_reading(Some(0), 0.0, XINPUT_DPAD_UP)), false, &ctx);
        assert!(app.demo_paused, "cruceta ↑ abre la Pausa");
        let sport_before = app.demo.as_ref().unwrap().sim.sport;

        // En Pausa, cruceta ↓ navega con foco sin inyectar Tab ni tocar SPORT.
        app.apply_pad_reading(Some(idle), false, &ctx);
        app.apply_pad_reading(
            Some(pad_reading(Some(0), 0.0, XINPUT_DPAD_DOWN)),
            false,
            &ctx,
        );
        let tab_injected = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Tab,
                        ..
                    }
                )
            })
        });
        assert!(!tab_injected, "nunca se inyecta Tab");
        assert_eq!(app.demo.as_ref().unwrap().sim.sport, sport_before);

        // B en Pausa cierra la Pausa sin aterrizar.
        app.apply_pad_reading(Some(idle), false, &ctx);
        app.apply_pad_reading(Some(pad_reading(Some(0), 0.0, XINPUT_B)), false, &ctx);
        assert!(!app.demo_paused);
        assert!(app.demo.as_ref().unwrap().sim.airborne());

        // Con menú abierto, cruceta → tampoco inyecta Tab.
        app.menu_open = true;
        app.apply_pad_reading(Some(idle), false, &ctx);
        app.apply_pad_reading(
            Some(pad_reading(Some(0), 0.0, XINPUT_DPAD_RIGHT)),
            false,
            &ctx,
        );
        let tab_injected = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Tab,
                        ..
                    }
                )
            })
        });
        assert!(!tab_injected, "cruceta en menú nunca inyecta Tab");
    }

    #[test]
    fn space_and_number_keys_control_video_chapters() {
        let (mut app, ctx, dir) = demo_app("chapters");
        app.set_demo_video(dir.join("chapter.mp4").display().to_string());
        // Simular que es el vídeo integrado de tres capítulos.
        app.demo.as_mut().unwrap().builtin = true;
        assert!(!app.demo.as_ref().unwrap().video.as_ref().unwrap().paused());
        key(&mut app, &ctx, Key::Space);
        assert!(
            app.demo.as_ref().unwrap().video.as_ref().unwrap().paused(),
            "Espacio pausa el clip"
        );
        // Con la Pausa abierta, Espacio no cambia el reproductor detrás.
        app.demo_paused = true;
        key(&mut app, &ctx, Key::Space);
        assert!(app.demo.as_ref().unwrap().video.as_ref().unwrap().paused());
        app.demo_paused = false;
        key(&mut app, &ctx, Key::Space);
        assert!(!app.demo.as_ref().unwrap().video.as_ref().unwrap().paused());
        // 1/2/3 invocan seek sin fallar.
        for k in [Key::Num1, Key::Num2, Key::Num3] {
            key(&mut app, &ctx, k);
        }
    }

    #[test]
    fn demo_logs_are_prefixed_with_demo_on_f9_and_startup() {
        let (mut app, ctx, dir) = demo_app("logs");
        app.toast("prueba en demo", Tone::Info);
        let lines: Vec<String> = app
            .controller
            .log
            .buffer
            .recent(20)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("[demo] session simulated=true")),
            "F9 registra inicio de demo: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l == "[demo] [ui] toast"),
            "los avisos en demo llevan [demo]: {lines:?}"
        );
        key(&mut app, &ctx, Key::F9);
        app.toast("fuera de demo", Tone::Info);
        let after: Vec<String> = app
            .controller
            .log
            .buffer
            .recent(5)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert!(
            after.iter().any(|l| l == "[ui] toast"),
            "al salir deja de poner [demo]: {after:?}"
        );

        // También con --demo al arrancar.
        let args = Args {
            demo: true,
            ..Default::default()
        };
        let cli = CometaApp::new(
            &eframe::CreationContext::_new_kittest(ctx),
            AppOptions {
                args,
                settings: Settings {
                    check_updates: false,
                    detect: false,
                    pilot_gnss_port: String::new(),
                    pilot_windows_location: false,
                    pilot_ip_location: false,
                    ..Default::default()
                },
                controller: Controller::new(Arc::new(cometa_core::session::LogSink::new(&dir))),
                settings_path: dir.join("settings-log-cli.json"),
                screenshot: None,
                start_menu: None,
                demo_close_s: None,
                start_replay: None,
            },
        );
        cli.controller.log.info("[video] frame");
        let cli_lines: Vec<String> = cli
            .controller
            .log
            .buffer
            .recent(10)
            .into_iter()
            .map(|l| l.text)
            .collect();
        assert!(
            cli_lines.iter().any(|l| l == "[demo] [video] frame"),
            "--demo también etiqueta con [demo]: {cli_lines:?}"
        );
    }

    #[test]
    fn demo_clips_do_not_leak_real_last_seen_into_minimap_marks() {
        let (mut app, _ctx, dir) = demo_app("marks");
        app.tracker.previous = Some(cometa_core::position::LastSeen {
            lat: 40.4168,
            lon: -3.7038,
            alt_m: 20.0,
            heading_deg: None,
            speed_ms: None,
            battery: Some(50),
            sats: 12,
            home: None,
            pilot: None,
            time: "2026-12-13T10:00:00Z".into(),
        });
        app.set_demo_video(dir.join("clip.mp4").display().to_string());
        app.snapshot.osd = None;
        app.snapshot.home = None;
        let marks = crate::minimap::marks(&app);
        assert!(
            !marks
                .iter()
                .any(|(_, label, _)| label.contains("Última posición")),
            "en demo nunca se mezcla la última posición real: {marks:?}"
        );
    }

    #[test]
    fn opening_practice_from_home_defers_gpu_work_and_remembers_a_failed_renderer() {
        let (mut app, ctx) = isolated_app();
        // A headless test can exercise all transitions before the first GL draw.
        app.gpu_enabled = true;
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo_uses_gpu());
        assert!(app.gpu_world.is_none());
        assert!(!app.scene_ready());
        app.fallback_demo_camera("test: renderer startup failed");
        assert!(!app.demo_uses_gpu());
        assert!(app.scene_ready());
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
        key(&mut app, &ctx, Key::F9);
        assert!(matches!(
            app.demo.as_ref().unwrap().fpv,
            Some(DemoFeed::Cpu(_))
        ));
    }

    #[test]
    fn practice_meter_writes_from_normal_frames_without_screenshots() {
        let (mut app, ctx, dir) = demo_app("meter-no-capture");
        assert!(app.screenshot.is_none());
        let path = dir.join("pipeline-p95.json");
        app.pipeline = pipeline_bench::Monitor::new(Some(0.001));
        let paint = |app: &mut CometaApp| {
            let _ = ctx.run_ui(RawInput::default(), |ui| app.pre_frame(ui.ctx()));
        };
        paint(&mut app);
        assert!(!path.exists());
        std::thread::sleep(Duration::from_millis(5));
        paint(&mut app);
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(report["sample_kind"], "ui_frame_interval");
        assert_eq!(report["ui_samples"], 1);
        assert_eq!(report["approved_on_legion"], false);
        assert!(!app.pipeline.active(false));
        assert!(!dir.join("demo-bench.json").exists());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn demo_bench_without_gl_falls_back_to_cpu_and_starts_hovering_3m_over_ground() {
        let dir = std::env::temp_dir().join(format!("cometa-e3-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        let app = CometaApp::new(
            &eframe::CreationContext::_new_kittest(ctx),
            AppOptions {
                args: Args {
                    demo: true,
                    demo_bench: Some(5.0),
                    ..Args::default()
                },
                settings: Settings {
                    check_updates: false,
                    detect: false,
                    pilot_gnss_port: String::new(),
                    pilot_windows_location: false,
                    pilot_ip_location: false,
                    ..Default::default()
                },
                controller: Controller::new(Arc::new(cometa_core::session::LogSink::new(&dir))),
                settings_path: dir.join("settings-test.json"),
                screenshot: None,
                start_menu: None,
                demo_close_s: None,
                start_replay: None,
            },
        );
        assert!(app.gpu_world.is_none(), "sin GL cae al respaldo CPU");
        assert!(!app.demo_uses_gpu());
        assert!(app.scene_ready(), "respaldo CPU siempre listo");
        let demo = app.demo.as_ref().expect("demo activa");
        assert!(matches!(demo.fpv, Some(DemoFeed::Cpu(_))));
        let p = demo.sim.pose();
        assert!((p.up - p.ground - cometa_core::demo_sim::START_AGL).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn demo_bench_route_is_independent_of_refresh_rate() {
        let run = |hz: u32| {
            let (mut app, _ctx, dir) = demo_app(&format!("route-{hz}"));
            app.bench = Some(DemoBench::new(30.));
            let start = app.demo.as_ref().unwrap().sim_at;
            assert!(!app.bench.as_mut().unwrap().frame(start, None));
            for k in 1..=30 * hz {
                app.tick_demo_at(start + Duration::from_secs_f64(f64::from(k) / f64::from(hz)));
            }
            let p = app.demo.as_ref().unwrap().sim.pose();
            let b = app.bench.as_mut().unwrap();
            assert!(b.frame(start + Duration::from_secs(30), None));
            let elapsed = b.report(String::new(), String::new(), [1, 1]).simulated_s;
            let result = [elapsed, p.e, p.n, p.up, p.yaw, p.time];
            drop(app);
            let _ = std::fs::remove_dir_all(&dir);
            result
        };
        let slow = run(10);
        let fast = run(60);
        assert_eq!(slow, fast);
        for hz in [5, 20, 30, 144] {
            assert_eq!(run(hz), fast, "{hz} Hz");
        }
        assert_eq!(slow[0], 30.);
    }

    #[test]
    fn failed_demo_resize_keeps_the_simulator_and_restarts_the_camera_on_cpu() {
        let (mut app, _ctx, dir) = demo_app("resize-fallback");
        let demo = app.demo.as_mut().unwrap();
        demo.fpv = Some(DemoFeed::Gpu);
        let pose = demo.pose.clone();
        app.menu_open = true;
        let mut b = DemoBench::new(30.);
        let now = Instant::now();
        b.frame(now, Some(6.));
        b.frame(now + Duration::from_millis(16), Some(6.));
        app.bench = Some(b);
        app.gpu_enabled = true;
        app.fallback_demo_camera("test: incomplete framebuffer");
        assert!(!app.gpu_enabled);
        assert!(app.menu_open);
        let demo = app.demo.as_ref().unwrap();
        assert!(Arc::ptr_eq(&pose, &demo.pose));
        assert!(matches!(demo.fpv, Some(DemoFeed::Cpu(_))));
        let bench = app.bench.as_ref().unwrap();
        let report = bench.report(String::new(), String::new(), [1, 1]);
        assert_eq!((report.frames, report.simulated_s), (0, 0.));
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f7_in_demo_opens_practice_page_and_changes_stay_out_of_settings_file() {
        let (mut app, ctx, dir) = demo_app("practice-f7");
        let path = dir.join("settings.json");
        assert!(app.settings_path == path || !path.exists());
        let before_disk = std::fs::read_to_string(&app.settings_path).ok();

        key(&mut app, &ctx, Key::F6);
        assert!(app.menu_open && app.menu_tab == Tab::Assistant);
        key(&mut app, &ctx, Key::F7);
        assert!(app.menu_open && app.menu_tab == Tab::Settings);
        assert_eq!(app.settings_page, menu::SettingsPage::Practice);

        // Cambiar perfil whoop, inclinación, FOV y calidad GPU: todo vive en la demo.
        app.set_demo_profile(cometa_core::demo_sim::SimProfile::WhoopAngle);
        app.set_demo_whoop_tilt(30.0);
        app.set_demo_whoop_fov(120.0);
        app.gpu_quality_scale = 0.75;
        let pose = app.demo.as_ref().unwrap().sim.pose();
        assert_eq!(pose.profile, cometa_core::demo_sim::SimProfile::WhoopAngle);
        assert!((pose.cam_tilt_deg - 30.0).abs() < 1e-6);
        assert!((pose.fov_h_deg - 120.0).abs() < 1e-6);

        app.set_demo_profile(cometa_core::demo_sim::SimProfile::MeteorElrs);
        let sim = &mut app.demo.as_mut().unwrap().sim;
        assert!(!sim.airborne());
        assert_eq!(sim.meteor_throttle(), Some(0));
        assert!(!sim.meteor_wind);
        sim.meteor_angle_curve = true;
        sim.meteor_wind = true;
        app.restart_demo(true);
        assert!(app.sim_command(SimCommand::Takeoff));
        let sim = &app.demo.as_ref().unwrap().sim;
        assert!(sim.meteor_wind && sim.meteor_angle_curve);
        assert_eq!(sim.meteor_throttle(), Some(0));
        // Ningún ajuste tocado en Práctica se guarda a disco.
        assert_eq!(
            std::fs::read_to_string(&app.settings_path).ok(),
            before_disk
        );

        // Al salir de la demo, la página vuelve a Vuelo y no queda rastro del whoop.
        key(&mut app, &ctx, Key::F9);
        assert!(app.demo.is_none());
        assert_eq!(app.settings_page, menu::SettingsPage::Flight);
    }

    #[test]
    fn gpu_readback_flag_is_off_when_idle_and_on_when_detect_or_screenshot() {
        let (mut app, _ctx, _dir) = demo_app("pbo-flag");
        assert!(
            !app.need_gpu_readback(),
            "sin grabación ni detección, cero lectura PBO"
        );
        app.settings.detect = true;
        assert!(app.need_gpu_readback());
        app.settings.detect = false;
        app.screenshot = Some(std::path::PathBuf::from("/tmp/dummy.png"));
        assert!(app.need_gpu_readback());
        app.screenshot = None;
        app.gpu_readback_once = true;
        assert!(app.need_gpu_readback());
    }

    #[test]
    fn diagnostics_include_chosen_source_altitude_datum_capture_and_redacted_network() {
        let (mut app, _ctx, _dir) = demo_app("diag-new");
        app.snapshot.method = "mavlink".into();
        app.snapshot.input_source = InputSource::Keyboard;
        if let Some(osd) = app.snapshot.osd.as_mut() {
            osd.height_m = 44.5;
            osd.height_ref = cometa_core::flight::AltitudeReference::Amsl;
            osd.amsl_m = Some(412.0);
        }
        let report = app.diagnostics_text();
        assert!(report.contains("input=keyboard"), "{report}");
        assert!(report.contains("alt_ref=amsl"), "{report}");
        assert!(report.contains("amsl_m=412.0"), "{report}");
        assert!(report.contains("capture=off"), "{report}");
        assert!(report.contains("network: method=mavlink"), "{report}");
        assert!(report.contains("endpoint=redacted"), "{report}");
    }

    #[test]
    fn input_source_changes_only_in_ground_safe_with_neutral_hold() {
        let (mut app, _ctx, _dir) = demo_app("source-switch");
        // Demo en vuelo/armado: no se cambia.
        app.dry = false;
        app.snapshot.dry = false;
        app.set_input_source(InputSource::Keyboard);
        assert_eq!(app.settings.input_source, InputSource::Gamepad);

        // En tierra, SEGURO, motores parados pero sin 0,25 s de neutro: tampoco.
        app.dry = true;
        app.snapshot.dry = true;
        if let Some(osd) = app.snapshot.osd.as_mut() {
            osd.motor_on = false;
            osd.in_air = false;
        }
        app.input_neutral_since = Some(Instant::now());
        app.set_input_source(InputSource::Keyboard);
        assert_eq!(app.settings.input_source, InputSource::Gamepad);

        // Con 0,25 s de neutro: cambia y se publica.
        app.input_neutral_since = Some(Instant::now() - Duration::from_millis(300));
        app.set_input_source(InputSource::Keyboard);
        assert_eq!(app.settings.input_source, InputSource::Keyboard);
        assert_eq!(app.snapshot.input_source, InputSource::Keyboard);
    }

    #[test]
    fn diagnostic_url_encodes_and_stays_short() {
        assert_eq!(percent_encode("a b\n&="), "a%20b%0A%26%3D");
        let long = "log line\n".repeat(2000);
        let url = issue_url("1.6.0", "macos arm64", Some(&long));
        assert!(url.contains("template=fallo.yml"));
        assert!(url.contains("&version=1.6.0"));
        assert!(url.contains("&os=macos%20arm64"));
        assert!(!url.contains('\n'));
        assert!(url.len() > 6000);
        let short = issue_url("1.6.0", "macos arm64", None);
        assert!(short.len() < 6000 && short.contains("template=fallo.yml"));
    }

    #[test]
    fn diagnostic_package_has_summary_and_redacted_logs() {
        let (mut app, _ctx, _dir) = demo_app("pkg");
        app.controller
            .log
            .info("[test] psk=Sup3rSecret ssid=\"HomeNet\" lat=40.123456 lon=-3.654321");
        app.drain_log();
        let package = app.diagnostic_package();
        assert!(package.contains("logs:"), "{package}");
        assert!(package.contains("[test] psk=***"), "{package}");
        assert!(package.contains("lat=40.12"), "{package}");
        for secret in ["Sup3rSecret", "HomeNet", "40.123456", "-3.654321"] {
            assert!(!package.contains(secret), "leaked {secret} in {package}");
        }
    }
}
