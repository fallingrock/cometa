//! Fuente de vídeo de una **capturadora HDMI-USB** (UVC) para recibir la imagen
//! de un VRX externo, como el BETAFPV P1 HD VRX por mini-HDMI.
//!
//! El resto de la app no sabe de dónde viene la imagen: esta fuente escribe en
//! el mismo `frame_slot` del `VideoWorker` que el vídeo HEVC del Neo, y por eso
//! el HUD y las detecciones se dibujan sobre ambos tipos de vídeo.
//!
//! Se apoya en ffmpeg con `avdevice` (ya presente en la build por defecto), así
//! que **no añade dependencias**. Sin la feature `ffmpeg` la API sigue
//! existiendo y `start()` devuelve un error claro, para que la UI compile y
//! pueda explicarlo en vez de romperse.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::video::VideoWorker;

#[cfg(all(feature = "ffmpeg", any(target_os = "macos", test)))]
mod avfoundation;
#[cfg(feature = "ffmpeg")]
mod stream;

/// ¿Esta build puede abrir una capturadora? La UI lo consulta en vez de mirar
/// features de otro crate (un `cfg!` ajeno mentía y decía «no hay ffmpeg»
/// cuando sí lo había).
pub const AVAILABLE: bool = cfg!(feature = "ffmpeg");

/// Resoluciones que interesa intentar, de mejor a peor. Muchos adaptadores
/// baratos no dan 1080p60 y sí 1080p30.
pub const WANTED_SIZES: [(u32, u32, u32); 6] = [
    (1920, 1080, 60),
    (1920, 1080, 50),
    (1920, 1080, 30),
    (1280, 720, 60),
    (1280, 720, 50),
    (1280, 720, 30),
];

/// DirectShow también ofrece 59,94 Hz. Terminar con el modo nativo permite
/// usar adaptadores UVC que solo publican otros tamaños o cadencias.
#[cfg(any(feature = "ffmpeg", test))]
fn modes(reductions: u8) -> impl Iterator<Item = Option<(u32, u32, &'static str)>> {
    let mut sizes = WANTED_SIZES;
    // Keep every fallback, including native. After repeated live I/O
    // failures try a lighter USB mode before the one that just failed.
    if reductions > 0 {
        sizes.sort_by_key(|&(w, _, hz)| (hz != 30, if reductions > 1 { w } else { 0 }));
    }
    sizes
        .into_iter()
        .flat_map(|(w, h, hz)| {
            let rates: &[&str] = match hz {
                60 => &["60", "60000/1001"],
                50 => &["50"],
                _ => &["30", "30000/1001"],
            };
            rates.iter().map(move |&rate| Some((w, h, rate)))
        })
        .chain(std::iter::once(None))
}

/// Sugerencia visual, nunca abre una cámara sin un clic explícito.
pub fn suggested_device(items: &[(String, String)]) -> Option<&str> {
    let mut found = items.iter().filter(|(_, name)| {
        let name = name.to_ascii_lowercase();
        [
            "cam link",
            "camlink",
            "hdmi",
            "usb video",
            "usb capture",
            "game capture",
            "video capture",
            "ezcap",
            "avermedia",
        ]
        .iter()
        .any(|key| name.contains(key))
    });
    let candidate = found.next()?;
    found.next().is_none().then_some(candidate.0.as_str())
}

/// Formato de entrada de ffmpeg para este sistema.
pub fn input_format() -> &'static str {
    if cfg!(windows) {
        "dshow"
    } else if cfg!(target_os = "macos") {
        "avfoundation"
    } else {
        "v4l2"
    }
}

/// URL de entrada para un dispositivo concreto.
///
/// En Windows `dshow` pide `video=<nombre>` (tal cual lo lista el sistema). En
/// Linux es `/dev/videoN`. En macOS AVFoundation resuelve la selección aparte.
pub fn device_url(device: &str) -> String {
    if cfg!(windows) {
        format!("video={device}")
    } else {
        device.to_string()
    }
}

/// Fase observada de la captura HDMI v2 (Fase A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CapturePhase {
    #[default]
    Closed,
    Opening,
    Waiting,
    Live,
    Gap,
    Lost,
    NeedsChoice,
}

impl CapturePhase {
    pub fn code(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Opening => "opening",
            Self::Waiting => "waiting",
            Self::Live => "live",
            Self::Gap => "gap",
            Self::Lost => "lost",
            Self::NeedsChoice => "needs_choice",
        }
    }

    pub fn needs_attention(self) -> bool {
        matches!(self, Self::Gap | Self::Lost | Self::NeedsChoice)
    }
}

const GAP_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
const LOST_AFTER: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Clone, Copy, Debug)]
struct PhaseState {
    phase: CapturePhase,
    since: std::time::Instant,
    last_frame: Option<std::time::Instant>,
    // Survives reopening the same capture. Count intervals between actual frames.
    previous_frame: Option<std::time::Instant>,
    gaps: u64,
    last_gap_ms: u64,
}

impl Default for PhaseState {
    fn default() -> Self {
        Self {
            phase: CapturePhase::Closed,
            since: std::time::Instant::now(),
            last_frame: None,
            previous_frame: None,
            gaps: 0,
            last_gap_ms: 0,
        }
    }
}

impl PhaseState {
    fn new(phase: CapturePhase) -> Self {
        Self {
            phase,
            ..Self::default()
        }
    }

    #[cfg(any(test, feature = "ffmpeg"))]
    fn received(&mut self, at: std::time::Instant) {
        if let Some(previous) = self.previous_frame {
            if at < previous {
                return;
            }
            let gap = at.duration_since(previous);
            if gap >= GAP_AFTER {
                self.gaps = self.gaps.saturating_add(1);
                self.last_gap_ms = gap.as_millis() as u64;
                crate::logbuf::info(
                    "capture",
                    &format!(
                        "recovered gap_ms={} total_gaps={}",
                        self.last_gap_ms, self.gaps
                    ),
                );
            }
        }
        self.previous_frame = Some(at);
        self.last_frame = Some(at);
        self.set(CapturePhase::Live);
    }

    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    fn set(&mut self, phase: CapturePhase) {
        if self.phase != phase {
            crate::logbuf::info(
                "capture",
                &format!("phase {} -> {}", self.phase.code(), phase.code()),
            );
            self.phase = phase;
            self.since = std::time::Instant::now();
        }
        if matches!(
            phase,
            CapturePhase::Opening | CapturePhase::Waiting | CapturePhase::Lost
        ) {
            self.last_frame = None;
        }
    }

    fn effective(&self, now: std::time::Instant) -> CapturePhase {
        effective_phase(self.phase, self.last_frame, now)
    }
}

fn effective_phase(
    base: CapturePhase,
    last_frame: Option<std::time::Instant>,
    now: std::time::Instant,
) -> CapturePhase {
    match base {
        CapturePhase::Live | CapturePhase::Gap => match last_frame {
            Some(t) if now.saturating_duration_since(t) >= LOST_AFTER => CapturePhase::Lost,
            Some(t) if now.saturating_duration_since(t) >= GAP_AFTER => CapturePhase::Gap,
            _ => CapturePhase::Live,
        },
        other => other,
    }
}

/// Rechaza 4K y 422 (YUYV/UYVY) 1080p sin comprimir antes de publicar el formato.
/// `allow_raw_hd` (segunda pasada sin MJPEG) admite 1080p sin comprimir: la
/// capturadora solo ofrece formatos crudos y suele ser USB 3.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
fn reject_format(
    width: u32,
    height: u32,
    pixel_format: &str,
    allow_raw_hd: bool,
) -> Option<String> {
    if width >= 3840 || height >= 2160 {
        return Some(format!("{width}x{height} 4K rechazado"));
    }
    if !allow_raw_hd
        && matches!(pixel_format, "YUYV422" | "UYVY422")
        && width >= 1920
        && height >= 1080
    {
        return Some(format!(
            "{width}x{height} {pixel_format} sin comprimir rechazado (USB 2.0)"
        ));
    }
    None
}

#[cfg(any(test, feature = "ffmpeg"))]
#[derive(Default)]
struct Recovery {
    losses: u8,
    open_failures: u8,
}

#[cfg(any(test, feature = "ffmpeg"))]
impl Recovery {
    fn failed(&mut self, live: bool) -> std::time::Duration {
        if live {
            // A 60 s reset made periodic USB interruptions promote a failing
            // 1080p60 device again. Keep the lighter preference until closed.
            self.losses = self.losses.saturating_add(1);
            self.open_failures = 0;
        } else {
            self.open_failures = (self.open_failures + 1).min(3);
        }
        std::time::Duration::from_millis(250 << self.open_failures)
    }
    fn reductions(&self) -> u8 {
        self.losses.min(2)
    }
}

/// Qué hacer con el id guardado tras un fallo de apertura en Windows.
#[derive(Debug, PartialEq, Eq)]
#[cfg(any(test, all(windows, feature = "ffmpeg")))]
enum Rebind {
    Keep,
    Wait,
    Switch(String),
    Choose,
}

/// An absent, previously identified dongle is not an invitation to
/// open another camera. Only follow a changed ID for a unique label.
#[cfg(any(test, all(windows, feature = "ffmpeg")))]
fn rebind(list: &[(String, String)], id: &str, label: Option<&str>) -> Rebind {
    let Some(label) = label else {
        return Rebind::Keep;
    };
    if let Some((_, current)) = list.iter().find(|(i, _)| i == id) {
        return if current == label {
            Rebind::Keep
        } else {
            Rebind::Choose
        };
    }
    let mut same = list.iter().filter(|(_, l)| l == label);
    match (same.next(), same.next()) {
        (Some((new, _)), None) => Rebind::Switch(new.clone()),
        (Some(_), Some(_)) => Rebind::Choose,
        _ => Rebind::Wait,
    }
}

/// Hilo que lee la capturadora y publica cada frame en el worker.
pub struct CaptureSource {
    worker: Arc<VideoWorker>,
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    errors: Arc<AtomicU64>,
    last_error: Arc<std::sync::Mutex<String>>,
    negotiated: Arc<std::sync::Mutex<String>>,
    phase: Arc<std::sync::Mutex<PhaseState>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl CaptureSource {
    /// Abre el dispositivo y empieza a publicar en `worker`.
    pub fn start(device: String, worker: Arc<VideoWorker>) -> Result<Self, String> {
        if !AVAILABLE {
            crate::logbuf::warn("capture", "start_rejected reason=no_ffmpeg");
            return Err("esta build no incluye ffmpeg".into());
        }
        if device.trim().is_empty() || device.contains('\0') {
            crate::logbuf::warn("capture", "start_rejected reason=invalid_device_name");
            return Err("nombre de capturadora no válido".into());
        }
        crate::logbuf::info("capture", "start_requested");
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let errors = Arc::new(AtomicU64::new(0));
        let last_error = Arc::new(std::sync::Mutex::new(String::new()));
        let negotiated = Arc::new(std::sync::Mutex::new(String::new()));
        let phase = Arc::new(std::sync::Mutex::new(PhaseState::new(
            CapturePhase::Opening,
        )));
        let (s, f, e, le, n, ph) = (
            stop.clone(),
            frames.clone(),
            errors.clone(),
            last_error.clone(),
            negotiated.clone(),
            phase.clone(),
        );
        #[cfg(feature = "ffmpeg")]
        let output = worker.clone();
        #[cfg(feature = "ffmpeg")]
        let handle = Some(
            std::thread::Builder::new()
                .name("cometa-capture".into())
                .spawn(move || engine::capture_loop(device, output, s, f, e, le, n, ph))
                .map_err(|err| format!("no se pudo arrancar la captura: {err}"))?,
        );
        #[cfg(not(feature = "ffmpeg"))]
        {
            let _ = (device, worker, s, f, e, le, n, ph);
            Err("esta build no incluye ffmpeg".into())
        }
        #[cfg(feature = "ffmpeg")]
        Ok(Self {
            worker,
            stop,
            frames,
            errors,
            last_error,
            negotiated,
            phase,
            handle,
        })
    }

    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    /// Veces que ha fallado la apertura o la lectura (diagnóstico).
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    pub fn last_error(&self) -> String {
        crate::sync::lock(&self.last_error).clone()
    }

    /// Negotiated format kept for diagnostics (never free-form device text).
    pub fn negotiated(&self) -> String {
        crate::sync::lock(&self.negotiated).clone()
    }

    /// Effective capture phase, including a signal gap or loss while the
    /// reader thread is still blocked on the device.
    pub fn phase(&self) -> CapturePhase {
        if self.stop.load(Ordering::Acquire) {
            return CapturePhase::Closed;
        }
        let now = std::time::Instant::now();
        crate::sync::lock(&self.phase).effective(now)
    }

    /// Recovered HDMI gaps, duration of the last gap, age of the last picture.
    pub fn gap_stats(&self) -> (u64, u64, Option<std::time::Duration>) {
        let state = *crate::sync::lock(&self.phase);
        (
            state.gaps,
            state.last_gap_ms,
            state.previous_frame.map(|t| t.elapsed()),
        )
    }

    /// When the current effective phase started. Used only for diagnostics/UI.
    pub fn phase_since(&self) -> Option<std::time::Instant> {
        let now = std::time::Instant::now();
        let state = *crate::sync::lock(&self.phase);
        if self.stop.load(Ordering::Acquire) {
            return Some(state.since);
        }
        match state.effective(now) {
            CapturePhase::Gap => state.last_frame.map(|t| t + GAP_AFTER),
            CapturePhase::Lost => Some(state.last_frame.map_or(state.since, |t| t + LOST_AFTER)),
            _ => Some(state.since),
        }
    }

    pub fn stop(&mut self) {
        crate::logbuf::info(
            "capture",
            &format!("stop frames={} errors={}", self.frames(), self.errors()),
        );
        if !self.stop.swap(true, Ordering::SeqCst) {
            self.worker.disconnect_capture();
        }
        {
            let mut state = crate::sync::lock(&self.phase);
            state.phase = CapturePhase::Closed;
            state.since = std::time::Instant::now();
            state.last_frame = None;
        }
        // Wait briefly so a restart on the same dongle finds DirectShow free, but
        // never long on the caller (the UI thread): a driver that ignores the
        // interrupt callback goes to a detached reaper (2 s bound) instead.
        if let Some(h) = self.handle.take() {
            let brief = std::time::Instant::now() + std::time::Duration::from_millis(250);
            while !h.is_finished() && std::time::Instant::now() < brief {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if h.is_finished() {
                let _ = h.join();
                return;
            }
            let reaper = std::thread::Builder::new()
                .name("cometa-capture-reaper".into())
                .spawn(move || {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
                    while !h.is_finished() && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    if h.is_finished() {
                        let _ = h.join();
                    }
                });
            drop(reaper);
        }
    }
}

impl Drop for CaptureSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Lista los dispositivos de vídeo que el sistema ofrece. Con la feature
/// `ffmpeg` se pregunta a ffmpeg; sin ella, se enumeran las rutas del sistema.
pub fn candidates() -> Vec<(String, String)> {
    #[cfg(feature = "ffmpeg")]
    {
        engine::candidates()
    }
    #[cfg(not(feature = "ffmpeg"))]
    {
        Vec::new()
    }
}

#[cfg(feature = "ffmpeg")]
mod engine {
    use super::*;
    use ffmpeg_next as ffmpeg;
    use std::time::Duration;

    const SELECT_AGAIN: &str = "Cierra el vídeo y vuelve a buscar la capturadora.";

    fn resolve(device: &str) -> Option<(String, Option<String>)> {
        #[cfg(target_os = "macos")]
        {
            avfoundation::devices()
                .into_iter()
                .find(|d| d.key == device)
                .map(|source| (source.url, source.uid))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Some((device_url(device), None))
        }
    }

    /// Lazo de captura: abre con la mejor resolución que negocie y publica.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn capture_loop(
        device: String,
        worker: Arc<VideoWorker>,
        stop: Arc<AtomicBool>,
        frames: Arc<AtomicU64>,
        errors: Arc<AtomicU64>,
        last_error: Arc<std::sync::Mutex<String>>,
        negotiated: Arc<std::sync::Mutex<String>>,
        phase: Arc<std::sync::Mutex<PhaseState>>,
    ) {
        let fmt = input_format();
        let mut first_attempt = true;
        let mut recovery = Recovery::default();
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut device = device;
        // Friendly name, to find the dongle again if its DirectShow id changes.
        #[cfg(windows)]
        let label = dshow_devices()
            .into_iter()
            .find(|(id, name)| *id == device || *name == device)
            .map(|(_, name)| name);
        while !stop.load(Ordering::Acquire) {
            // Revalidate before every attempt. Never reopen whatever now
            // occupies an old numeric slot (including a screen).
            let Some((url, uid)) = resolve(&device) else {
                if !stop.load(Ordering::Acquire) {
                    crate::logbuf::warn("capture", "device_unresolved needs_choice=true");
                    worker.disconnect_capture();
                    crate::sync::lock(&phase).set(CapturePhase::NeedsChoice);
                    *crate::sync::lock(&last_error) = SELECT_AGAIN.into();
                    errors.fetch_add(1, Ordering::Relaxed);
                }
                return;
            };
            crate::sync::lock(&phase).set(if first_attempt {
                CapturePhase::Opening
            } else {
                CapturePhase::Waiting
            });
            let before = frames.load(Ordering::Relaxed);
            let reductions = if cfg!(windows) {
                recovery.reductions()
            } else {
                0
            };
            let result = open_device(fmt, &url, uid.as_deref(), &stop, reductions).and_then(
                |(mut ictx, idx, mut decoder, mode)| {
                    crate::logbuf::info("capture", &format!("opened format={mode}"));
                    *crate::sync::lock(&negotiated) = mode;
                    crate::sync::lock(&phase).set(CapturePhase::Waiting);
                    let mut scaler = None;
                    let mut last_frame = std::time::Instant::now();
                    while !stop.load(Ordering::Acquire) {
                        if last_frame.elapsed() > Duration::from_secs(4) {
                            return Err("sin fotogramas de vídeo".into());
                        }
                        let mut packet = ffmpeg::Packet::empty();
                        // Hora de recepción en el equipo, antes del decoder y de la conversión RGB.
                        let received_at = match packet.read(&mut ictx) {
                            Ok(()) => std::time::Instant::now(),
                            Err(ffmpeg::Error::Other { errno })
                                if errno == ffmpeg::error::EAGAIN =>
                            {
                                std::thread::sleep(Duration::from_millis(2));
                                continue;
                            }
                            Err(e) => return Err(format!("captura interrumpida · {e}")),
                        };
                        if packet.stream() != idx || decoder.send_packet(&packet).is_err() {
                            continue;
                        }
                        let mut frame = ffmpeg::frame::Video::empty();
                        while decoder.receive_frame(&mut frame).is_ok() {
                            if stop.load(Ordering::Acquire) {
                                return Ok(());
                            }
                            if let Some(rgb) = to_rgb(&mut scaler, &frame) {
                                worker.publish_capture_frame(rgb, received_at);
                                last_frame = received_at;
                                {
                                    let mut state = crate::sync::lock(&phase);
                                    state.received(received_at);
                                }
                                crate::sync::lock(&last_error).clear();
                                frames.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    Ok(())
                },
            );
            first_attempt = false;
            if let Err(e) = result {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                crate::logbuf::warn("capture", &format!("attempt_failed err=\"{e}\""));
                worker.disconnect_capture();
                // Old AVFoundation versions expose only names. Require an
                // explicit choice again rather than trusting a replacement.
                let manual = cfg!(target_os = "macos") && uid.is_none();
                let mut state = crate::sync::lock(&phase);
                state.set(if manual {
                    CapturePhase::NeedsChoice
                } else {
                    CapturePhase::Lost
                });
                drop(state);
                *crate::sync::lock(&last_error) = if manual { SELECT_AGAIN.into() } else { e };
                errors.fetch_add(1, Ordering::Relaxed);
                if manual {
                    return;
                }
                let retry = recovery.failed(frames.load(Ordering::Relaxed) != before);
                if cfg!(windows) {
                    crate::logbuf::info(
                        "capture",
                        &format!(
                            "recover live_losses={} preference={} retry_ms={}",
                            recovery.losses,
                            recovery.reductions(),
                            retry.as_millis()
                        ),
                    );
                }
                let wait = |delay: Duration| {
                    let until = std::time::Instant::now() + delay;
                    while !stop.load(Ordering::Acquire) {
                        let remaining = until.saturating_duration_since(std::time::Instant::now());
                        if remaining.is_zero() {
                            return true;
                        }
                        std::thread::sleep(remaining.min(Duration::from_millis(50)));
                    }
                    false
                };
                if !wait(if cfg!(windows) {
                    retry
                } else {
                    Duration::from_secs(2)
                }) {
                    return;
                }
                #[cfg(windows)]
                {
                    let mut missing = false;
                    loop {
                        match rebind(&dshow_devices(), &device, label.as_deref()) {
                            Rebind::Keep => break,
                            Rebind::Wait => {
                                if !missing {
                                    crate::logbuf::warn("capture", "waiting_for_usb");
                                    *crate::sync::lock(&last_error) =
                                        "Esperando que vuelva la capturadora USB…".into();
                                    missing = true;
                                }
                                if !wait(Duration::from_millis(250)) {
                                    return;
                                }
                            }
                            Rebind::Switch(id) => {
                                crate::logbuf::info("capture", "device_id_changed rebound=true");
                                device = id;
                                break;
                            }
                            Rebind::Choose => {
                                crate::logbuf::warn(
                                    "capture",
                                    "device_ambiguous needs_choice=true",
                                );
                                crate::sync::lock(&phase).set(CapturePhase::NeedsChoice);
                                *crate::sync::lock(&last_error) = SELECT_AGAIN.into();
                                return;
                            }
                        }
                    }
                }
            }
        }
    }

    type Opened = (
        ffmpeg::format::context::Input,
        usize,
        ffmpeg::decoder::Video,
        String,
    );

    /// Abre el dispositivo probando las resoluciones que interesan.
    fn open_device(
        fmt: &str,
        url: &str,
        uid: Option<&str>,
        stop: &Arc<AtomicBool>,
        reductions: u8,
    ) -> Result<Opened, String> {
        crate::decode::init_ffmpeg_public();
        // Sin registrar los dispositivos, avformat no conoce «dshow» ni «v4l2».
        ffmpeg::device::register_all();
        let Some(device) = video_device_by_name(fmt) else {
            return Err(format!(
                "ffmpeg no conoce el formato de entrada «{fmt}» (¿build sin avdevice?)"
            ));
        };
        let mut last = String::new();
        let mut first = String::new();
        // Windows asks for MJPEG first (raw YUYV is too heavy over USB 2.0). dshow
        // then refuses raw-only devices, so a second pass leaves the codec free.
        let passes: &[bool] = if cfg!(windows) {
            &[true, false]
        } else {
            &[true]
        };
        // macOS AVFoundation exposes uncompressed YUYV first unless NV12 is
        // requested. Try NV12 first and fall back to the device default, never
        // hardcoding a chip table.
        let formats: &[Option<&str>] = if cfg!(target_os = "macos") {
            &[Some("nv12"), None]
        } else {
            &[None]
        };
        for &force_mjpeg in passes {
            if !force_mjpeg {
                crate::logbuf::info("capture", "retry_without_forced_mjpeg");
            }
            for mode in modes(reductions) {
                for pixel in formats {
                    if stop.load(Ordering::SeqCst) {
                        return Err("captura detenida".into());
                    }
                    let mut opts = ffmpeg::Dictionary::new();
                    if let Some(id) = uid {
                        opts.set("video_device_id", id);
                    }
                    if let Some(pixel) = pixel {
                        opts.set("pixel_format", pixel);
                    }
                    let profile = match (mode, pixel) {
                        (Some((w, h, fps)), Some(pixel)) => {
                            opts.set("framerate", fps);
                            opts.set("video_size", &format!("{w}x{h}"));
                            format!("{w}x{h}@{fps} {pixel}")
                        }
                        (Some((w, h, fps)), None) => {
                            opts.set("framerate", fps);
                            opts.set("video_size", &format!("{w}x{h}"));
                            format!("{w}x{h}@{fps}")
                        }
                        (None, Some(pixel)) => format!("auto {pixel}"),
                        (None, None) => "auto".into(),
                    };
                    opts.set("probesize", "32");
                    opts.set("analyzeduration", "0");
                    #[cfg(windows)]
                    opts.set(
                        "rtbufsize",
                        if force_mjpeg { "2097152" } else { "16777216" },
                    );
                    match stream::open(url, &device, opts, stop, force_mjpeg) {
                        Ok(ictx) => {
                            let Some(stream) = ictx.streams().best(ffmpeg::media::Type::Video)
                            else {
                                last = format!("{profile}: sin pista de vídeo");
                                continue;
                            };
                            let index = stream.index();
                            let params = stream.parameters();
                            match ffmpeg::codec::context::Context::from_parameters(params)
                                .and_then(|c| c.decoder().video())
                            {
                                Ok(dec) => {
                                    let (w, h, pixel) = (dec.width(), dec.height(), dec.format());
                                    let pixel_name = match pixel {
                                        ffmpeg::format::Pixel::YUYV422 => "YUYV422",
                                        ffmpeg::format::Pixel::UYVY422 => "UYVY422",
                                        _ => "",
                                    };
                                    if let Some(reason) =
                                        reject_format(w, h, pixel_name, !force_mjpeg)
                                    {
                                        last = format!("{profile}: {reason}");
                                        continue;
                                    }
                                    let negotiated = format!("{profile} → {w}x{h} {pixel:?}");
                                    return Ok((ictx, index, dec, negotiated));
                                }
                                Err(e) => last = format!("{profile}: decoder {}", describe(e)),
                            }
                        }
                        Err(ffmpeg::Error::Other { errno })
                            if errno == ffmpeg::error::ETIMEDOUT =>
                        {
                            // The first ETIMEDOUT ends the open. `stream` already
                            // interrupts one attempt at 3 s, and AVFoundation
                            // enumeration costs about 1 s, so another profile would
                            // pass the 4 s no-signal budget. A different error still
                            // tries the next profile.
                            //
                            // Not verified on hardware: only the ignored MS2109 test
                            // can show that a capture card with no signal returns
                            // this timeout inside that budget.
                            return Err("sin señal: apertura interrumpida".into());
                        }
                        Err(ffmpeg::Error::Exit) => return Err("captura detenida".into()),
                        Err(e) => last = format!("{profile}: {}", describe(e)),
                    }
                }
            }
            if first.is_empty() {
                first = last.clone();
            }
        }
        if first == last {
            Err(format!("{fmt} · {last}"))
        } else {
            Err(format!("{fmt} · {first} / {last}"))
        }
    }

    /// Texto legible de un fallo de apertura (sin volcado Debug de ffmpeg).
    fn describe(e: ffmpeg::Error) -> String {
        use ffmpeg::error::{EACCES, EBUSY, EIO, ENOENT, ETIMEDOUT};
        match e {
            ffmpeg::Error::Other { errno } if errno == EIO && cfg!(windows) => {
                // dshow also answers EIO when another app holds the device.
                "no se pudo abrir (¿en uso por otra app o bloqueada por la privacidad de la cámara de Windows?)".into()
            }
            ffmpeg::Error::Other { errno } if errno == EIO => "no se pudo abrir".into(),
            ffmpeg::Error::Other { errno } if errno == EBUSY => {
                "capturadora en uso por otra aplicación".into()
            }
            ffmpeg::Error::Other { errno } if errno == EACCES => {
                "acceso denegado a la capturadora".into()
            }
            ffmpeg::Error::Other { errno } if errno == ENOENT => "capturadora no encontrada".into(),
            ffmpeg::Error::Other { errno } if errno == ETIMEDOUT => "sin respuesta".into(),
            other => other.to_string(),
        }
    }

    /// Formato de dispositivo de vídeo por nombre (dshow, v4l2, avfoundation).
    fn video_device_by_name(name: &str) -> Option<ffmpeg::Format> {
        ffmpeg::device::input::video().find(|f| {
            f.name()
                .split(',')
                .any(|alias| alias.eq_ignore_ascii_case(name))
        })
    }

    /// Frame → RGB listo para la textura de egui.
    fn to_rgb(
        scaler: &mut Option<ffmpeg::software::scaling::Context>,
        frame: &ffmpeg::frame::Video,
    ) -> Option<crate::video::RgbFrame> {
        let (w, h) = (frame.width(), frame.height());
        if w == 0 || h == 0 {
            return None;
        }
        if scaler.as_ref().is_none_or(|s| {
            let f = s.input();
            f.width != w || f.height != h || f.format != frame.format()
        }) {
            *scaler = Some(
                ffmpeg::software::scaling::Context::get(
                    frame.format(),
                    w,
                    h,
                    ffmpeg::format::Pixel::RGB24,
                    w,
                    h,
                    ffmpeg::software::scaling::Flags::FAST_BILINEAR,
                )
                .ok()?,
            );
        }
        let mut rgb = ffmpeg::frame::Video::empty();
        scaler.as_mut()?.run(frame, &mut rgb).ok()?;
        Some(crate::video::RgbFrame {
            rgb: crate::video::packed_rgb(&rgb)?,
            width: w,
            height: h,
        })
    }

    /// Dispositivos de vídeo del sistema.
    pub(super) fn candidates() -> Vec<(String, String)> {
        #[cfg(target_os = "macos")]
        {
            return avfoundation::devices()
                .into_iter()
                .map(|d| (d.key, d.label))
                .collect();
        }
        #[cfg(windows)]
        {
            return dshow_devices();
        }
        #[cfg(target_os = "linux")]
        {
            let mut out = Vec::new();
            for i in 0..16 {
                let path = format!("/dev/video{i}");
                if std::path::Path::new(&path).exists() {
                    out.push((path.clone(), format!("cámara {i}")));
                }
            }
            return out;
        }
        #[allow(unreachable_code)]
        Vec::new()
    }

    /// Usa la misma DLL avdevice que la captura. El nombre alternativo
    /// distingue dos adaptadores USB con la misma descripción comercial.
    #[cfg(any(windows, test))]
    fn dshow_devices() -> Vec<(String, String)> {
        use ffmpeg::ffi::*;
        use std::{ffi::CStr, ptr};
        crate::decode::init_ffmpeg_public();
        ffmpeg::device::register_all();
        let mut out = Vec::new();
        // SAFETY: libavdevice proporciona la lista y sus longitudes. Se copian
        // los C strings antes de liberar la lista una sola vez, incluso si falla.
        unsafe {
            let input = av_find_input_format(c"dshow".as_ptr());
            if input.is_null() {
                return out;
            }
            let mut list = ptr::null_mut();
            let status =
                avdevice_list_input_sources(input, ptr::null(), ptr::null_mut(), &mut list);
            if status >= 0 && !list.is_null() && !(*list).devices.is_null() {
                for i in 0..(*list).nb_devices {
                    let info = *(*list).devices.add(i as usize);
                    if info.is_null() {
                        continue;
                    }
                    let dev = &*info;
                    if dev.device_name.is_null()
                        || dev.media_types.is_null()
                        || !(0..dev.nb_media_types).any(|j| {
                            *dev.media_types.add(j as usize) == AVMediaType::AVMEDIA_TYPE_VIDEO
                        })
                    {
                        continue;
                    }
                    let id = CStr::from_ptr(dev.device_name)
                        .to_string_lossy()
                        .into_owned();
                    let name = if dev.device_description.is_null() {
                        format!("DirectShow #{}", i + 1)
                    } else {
                        CStr::from_ptr(dev.device_description)
                            .to_string_lossy()
                            .into_owned()
                    };
                    if !id.is_empty() {
                        out.push((id, name));
                    }
                }
            }
            avdevice_free_list_devices(&mut list);
        }
        out
    }

    #[cfg(all(test, windows))]
    #[test]
    #[ignore = "enumera fuentes DirectShow del equipo sin abrirlas"]
    fn enumerate_directshow_without_opening_a_camera() {
        let devices = dshow_devices();
        assert!(video_device_by_name("dshow").is_some());
        assert!(devices.iter().all(|(id, _)| !id.is_empty()));
        println!("DirectShow · {} fuentes de vídeo", devices.len());
    }

    #[cfg(test)]
    #[test]
    fn usb_formats_and_resolution_changes_have_no_row_padding() {
        use ffmpeg::format::Pixel;
        let mut scaler = None;
        for (fmt, w, h) in [
            (Pixel::YUYV422, 642, 360),
            (Pixel::NV12, 1280, 720),
            (Pixel::YUV420P, 1920, 1080),
            (Pixel::BGR24, 854, 480),
        ] {
            let mut input = ffmpeg::frame::Video::new(fmt, w, h);
            for plane in 0..input.planes() {
                input.data_mut(plane).fill(128);
            }
            let frame = to_rgb(&mut scaler, &input).unwrap();
            assert_eq!((frame.width, frame.height), (w, h));
            assert_eq!(frame.rgb.len(), (w * h * 3) as usize);
            assert!(frame.rgb.iter().all(|&b| (120..=138).contains(&b)));
        }
    }

    #[cfg(all(test, not(windows)))]
    #[test]
    fn dshow_absent_means_no_windows_sources() {
        assert!(dshow_devices().is_empty());
    }

    #[cfg(all(test, target_os = "macos"))]
    #[test]
    #[ignore = "enumera fuentes AVFoundation sin abrir ninguna cámara"]
    fn enumerate_avfoundation_without_opening_a_camera() {
        let sources = candidates();
        assert!(video_device_by_name("avfoundation").is_some());
        assert!(sources.iter().all(|(key, name)| {
            key.starts_with("avf:")
                && !name.is_empty()
                && !name.contains("[uid:")
                && !name.contains("[serial:")
        }));
        let again = avfoundation::devices();
        let same = sources
            .iter()
            .filter(|(key, name)| again.iter().any(|d| d.key == *key && d.label == *name))
            .count();
        let stable = again.iter().filter(|d| d.uid.is_some()).count();
        println!(
            "AVFoundation sources={} stable={} matched={same}",
            sources.len(),
            stable
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_disconnect_clears_unread_frames_and_rejects_late_conversion() {
        use std::time::{Duration, Instant};
        let worker = Arc::new(VideoWorker::new(|_| unreachable!(), 1));
        let mut source = CaptureSource {
            worker: worker.clone(),
            stop: Arc::default(),
            frames: Arc::default(),
            errors: Arc::default(),
            last_error: Arc::default(),
            negotiated: Arc::default(),
            phase: Arc::default(),
            handle: None,
        };
        let frame = || crate::demo::gradient_frame(32, 24);
        let received = Instant::now();
        worker.publish_capture_frame(frame(), received);
        assert!(worker.capture_frame_current(received));
        source.stop();
        assert!(!worker.capture_frame_current(received));
        assert!(worker.take_recent_frame(Duration::MAX).is_none());
        worker.publish_capture_frame(frame(), received);
        assert!(worker.take_recent_frame(Duration::MAX).is_none());
        // A later input packet after reopening the device is independent.
        let next = Instant::now() + Duration::from_millis(1);
        worker.publish_capture_frame(frame(), next);
        assert!(!worker.capture_frame_current(received));
        assert!(worker.capture_frame_current(next));
        assert_eq!(worker.take_recent_frame(Duration::MAX).unwrap().1, next);
        worker.stop();
        worker.publish_capture_frame(frame(), next);
        assert!(worker.take_recent_frame(Duration::MAX).is_none());
    }

    #[test]
    fn stop_does_not_block_the_caller_when_driver_ignores_cancel() {
        let worker = Arc::new(VideoWorker::new(|_| unreachable!(), 1));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                // Simulates a driver stuck in a blocking read that ignores stop.
                let _ = stop;
                std::thread::sleep(std::time::Duration::from_millis(2500));
            })
        };
        let mut source = CaptureSource {
            worker,
            stop,
            frames: Arc::default(),
            errors: Arc::default(),
            last_error: Arc::default(),
            negotiated: Arc::default(),
            phase: Arc::default(),
            handle: Some(handle),
        };
        let start = std::time::Instant::now();
        source.stop();
        let elapsed = start.elapsed();
        // stop() waits up to 250 ms for a clean release, never the 2.5 s stall.
        assert!(
            elapsed <= std::time::Duration::from_millis(800),
            "stop() no debe bloquear al llamador: {elapsed:?}"
        );
    }

    #[cfg(all(test, feature = "ffmpeg", target_os = "macos"))]
    #[test]
    #[ignore = "no verificado aquí: abre la capturadora USB real (MS2109) sin señal; requiere FFmpeg parcheado"]
    fn ms2109_without_signal_fails_within_open_budget_and_stop_is_bounded() {
        use std::time::{Duration, Instant};
        let Some((key, label)) = candidates()
            .into_iter()
            .find(|(_, name)| name.to_ascii_lowercase().contains("usb video"))
        else {
            eprintln!("sin capturadora USB Video; nada que probar");
            return;
        };
        let worker = Arc::new(VideoWorker::new(
            |stats| Box::new(crate::video::NullDecoder { stats }),
            4,
        ));
        worker.start();
        let started = Instant::now();
        let mut source = CaptureSource::start(key, worker.clone()).expect("arrancar captura");
        let mut reported = false;
        while started.elapsed() < Duration::from_millis(5200) {
            if source.errors() > 0 || source.frames() > 0 {
                reported = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let err = source.last_error();
        let elapsed = started.elapsed();
        println!(
            "captura {label}: frames={} errors={} mode={:?} err={:?} elapsed={:?}",
            source.frames(),
            source.errors(),
            source.negotiated(),
            err,
            elapsed
        );
        let stop_at = Instant::now();
        source.stop();
        assert!(
            stop_at.elapsed() <= Duration::from_millis(2200),
            "stop() excedió 2 s: {:?}",
            stop_at.elapsed()
        );
        worker.stop();
        assert!(
            reported && elapsed <= Duration::from_millis(4500),
            "sin señal debió volver dentro de ~4 s; elapsed={elapsed:?}"
        );
    }

    #[test]
    fn the_format_matches_the_platform() {
        let f = input_format();
        assert!(
            ["dshow", "avfoundation", "v4l2"].contains(&f),
            "formato: {f}"
        );
        if cfg!(windows) {
            assert_eq!(f, "dshow");
        }
    }

    #[test]
    fn windows_devices_use_the_dshow_syntax() {
        let url = device_url("USB Video");
        if cfg!(windows) {
            assert_eq!(url, "video=USB Video");
        } else {
            assert_eq!(url, "USB Video");
        }
    }

    #[test]
    fn suggestion_only_when_unambiguous() {
        let mut devices = vec![("0".into(), "Integrated Camera".into())];
        assert_eq!(suggested_device(&devices), None);
        devices.push(("1".into(), "Elgato Cam Link 4K".into()));
        assert_eq!(suggested_device(&devices), Some("1"));
        devices.push(("2".into(), "USB Video".into()));
        assert_eq!(suggested_device(&devices), None);
        assert_eq!(suggested_device(&devices[2..]), Some("2"));
    }

    #[test]
    fn wanted_sizes_start_at_1080p60_and_degrade() {
        assert_eq!(modes(0).last(), Some(None));
        assert!(modes(0).any(|m| m == Some((1920, 1080, "60000/1001"))));
        assert_eq!(WANTED_SIZES[0], (1920, 1080, 60));
        assert!(WANTED_SIZES.iter().any(|(w, h, _)| *w == 1280 && *h == 720));
    }

    /// La disponibilidad tiene que contar la feature real del crate, no una
    /// ajena: un `cfg!` mal puesto decía «no hay ffmpeg» con ffmpeg presente.
    #[test]
    fn availability_reflects_this_crate_feature() {
        assert_eq!(AVAILABLE, cfg!(feature = "ffmpeg"));
    }

    /// Sin ffmpeg, `start` falla con un motivo legible en vez de entrar en pánico.
    #[cfg(not(feature = "ffmpeg"))]
    #[test]
    fn without_ffmpeg_start_explains_itself() {
        let worker = Arc::new(crate::video::VideoWorker::new(
            |stats| Box::new(crate::video::NullDecoder { stats }),
            1,
        ));
        let Err(err) = CaptureSource::start("nada".into(), worker) else {
            panic!("start sin ffmpeg debería fallar");
        };
        assert!(err.contains("ffmpeg"), "{err}");
    }

    #[test]
    fn phase_codes_and_attention() {
        assert_eq!(CapturePhase::Closed.code(), "closed");
        assert_eq!(CapturePhase::Opening.code(), "opening");
        assert_eq!(CapturePhase::Waiting.code(), "waiting");
        assert_eq!(CapturePhase::Live.code(), "live");
        assert_eq!(CapturePhase::Gap.code(), "gap");
        assert_eq!(CapturePhase::Lost.code(), "lost");
        assert_eq!(CapturePhase::NeedsChoice.code(), "needs_choice");
        assert!(!CapturePhase::Live.needs_attention());
        assert!(CapturePhase::Gap.needs_attention());
        assert!(CapturePhase::Lost.needs_attention());
        assert!(CapturePhase::NeedsChoice.needs_attention());
    }

    #[test]
    fn capture_counts_real_frame_gaps_once_across_retry_attempts() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut state = PhaseState::new(CapturePhase::Opening);
        state.received(now);
        state.received(now + Duration::from_millis(499));
        assert_eq!(state.gaps, 0);
        let mut at = now + Duration::from_millis(499);
        for (i, ms) in [1464, 2929, 500].into_iter().enumerate() {
            state.set(CapturePhase::Lost);
            state.set(CapturePhase::Opening);
            state.set(CapturePhase::Lost);
            at += Duration::from_millis(ms);
            state.received(at);
            state.received(at);
            assert_eq!(state.gaps, i as u64 + 1);
            assert_eq!(state.last_gap_ms, ms);
            assert_eq!(state.effective(at), CapturePhase::Live);
        }
    }

    #[test]
    fn effective_phase_marks_gap_at_500ms_and_loss_at_4s() {
        let now = std::time::Instant::now();
        let last = now - std::time::Duration::from_millis(499);
        assert_eq!(
            effective_phase(CapturePhase::Live, Some(last), now),
            CapturePhase::Live
        );
        let gap = now - GAP_AFTER;
        assert_eq!(
            effective_phase(CapturePhase::Live, Some(gap), now),
            CapturePhase::Gap
        );
        let lost = now - LOST_AFTER;
        assert_eq!(
            effective_phase(CapturePhase::Live, Some(lost), now),
            CapturePhase::Lost
        );
        assert_eq!(
            effective_phase(CapturePhase::Waiting, Some(lost), now),
            CapturePhase::Waiting
        );
        assert_eq!(
            effective_phase(CapturePhase::NeedsChoice, None, now),
            CapturePhase::NeedsChoice
        );
    }

    #[test]
    fn stop_sets_closed_and_never_falls_back_to_live() {
        let worker = Arc::new(VideoWorker::new(|_| unreachable!(), 1));
        let mut source = CaptureSource {
            worker,
            stop: Arc::new(AtomicBool::new(false)),
            frames: Arc::default(),
            errors: Arc::default(),
            last_error: Arc::default(),
            negotiated: Arc::default(),
            phase: Arc::new(std::sync::Mutex::new(PhaseState::new(CapturePhase::Live))),
            handle: None,
        };
        assert_eq!(source.phase(), CapturePhase::Live);
        source.stop();
        assert_eq!(source.phase(), CapturePhase::Closed);
        assert_eq!(crate::sync::lock(&source.phase).phase, CapturePhase::Closed);
    }

    #[test]
    fn first_etimedout_keeps_the_open_inside_four_seconds() {
        // Mirrors `stream::OPEN_TIMEOUT` (3 s) plus the ~1 s AVFoundation
        // enumeration that runs before `open_device`. Returning on the first
        // ETIMEDOUT is what keeps a no-signal open inside 4 s. Walking every
        // profile would not. The card itself is not exercised here.
        const OPEN_TIMEOUT_S: u32 = 3;
        const ENUMERATION_S: u32 = 1;
        const BUDGET_S: u32 = 4;
        let pixel_formats = if cfg!(target_os = "macos") { 2 } else { 1 };
        let profiles = modes(0).count() * pixel_formats;
        assert!(
            profiles > 1,
            "hace falta más de un perfil para el presupuesto"
        );
        const { assert!(ENUMERATION_S + OPEN_TIMEOUT_S <= BUDGET_S) };
        assert!(
            ENUMERATION_S + OPEN_TIMEOUT_S * profiles as u32 > BUDGET_S,
            "reintentar cada perfil tras ETIMEDOUT superaría 4 s ({profiles} perfiles)"
        );
    }

    #[test]
    fn rejects_4k_and_uncompressed_1080p_yuyv() {
        assert!(reject_format(3840, 2160, "", false).is_some());
        assert!(reject_format(4096, 2160, "", false).is_some());
        let yuyv = reject_format(1920, 1080, "YUYV422", false).unwrap();
        let uyvy = reject_format(1920, 1080, "UYVY422", false).unwrap();
        assert!(
            yuyv.contains("YUYV422") && !yuyv.contains("UYVY422"),
            "{yuyv}"
        );
        assert!(
            uyvy.contains("UYVY422") && !uyvy.contains("YUYV422"),
            "{uyvy}"
        );
        assert!(reject_format(1920, 1080, "", false).is_none());
        assert!(reject_format(1280, 720, "YUYV422", false).is_none());
        // Raw-only fallback pass: 1080p raw is allowed, 4K never.
        assert!(reject_format(1920, 1080, "YUYV422", true).is_none());
        assert!(reject_format(3840, 2160, "", true).is_some());
    }

    #[test]
    fn legion_live_losses_reduce_usb_load_but_absence_does_not_count() {
        use std::time::Duration;
        let mut r = Recovery::default();
        assert_eq!(modes(r.reductions()).next(), Some(Some((1920, 1080, "60"))));
        for (width, height, rate) in [
            (1920, 1080, "30"),
            (1280, 720, "30"),
            (1280, 720, "30"),
            (1280, 720, "30"),
        ] {
            assert_eq!(r.failed(true), Duration::from_millis(250));
            for ms in [500, 1000, 2000, 2000] {
                assert_eq!(r.failed(false), Duration::from_millis(ms));
            }
            assert_eq!(
                modes(r.reductions()).next(),
                Some(Some((width, height, rate)))
            );
            assert_eq!(modes(r.reductions()).last(), Some(None));
        }
    }

    #[test]
    fn rebind_follows_the_dongle_to_another_port() {
        let dev = |i: &str, l: &str| (i.to_string(), l.to_string());
        let list = [dev("new", "USB Video"), dev("cam", "Integrated Camera")];
        assert_eq!(rebind(&list, "new", Some("USB Video")), Rebind::Keep);
        assert_eq!(
            rebind(&list, "old", Some("USB Video")),
            Rebind::Switch("new".into())
        );
        // Unknown label (manual name) or unplugged: keep waiting.
        assert_eq!(rebind(&list, "old", None), Rebind::Keep);
        assert_eq!(rebind(&[], "old", Some("USB Video")), Rebind::Wait);
        assert_eq!(rebind(&list, "old", Some("Other")), Rebind::Wait);
        assert_eq!(rebind(&list, "cam", Some("USB Video")), Rebind::Choose);
        let twins = [dev("a", "USB Video"), dev("b", "USB Video")];
        assert_eq!(rebind(&twins, "old", Some("USB Video")), Rebind::Choose);
    }
}
