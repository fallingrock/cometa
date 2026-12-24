//! Decodificación HEVC en vivo con FFmpeg (ffmpeg-next) y remux del REC a MP4.
//!
//! Port de `HevcDecoder`/`to_rgb`/`remux_to_mp4` de `ally_neo/video.py` (Cometa 1.7.2):
//!   - Una referencia perdida invalida la cadena hasta la siguiente imagen de
//!     acceso aleatorio. Las imágenes dañadas no llegan al visor ni a las fotos.
//!   - Los chunks del reensamblador son unidades de acceso completas (con AUD): se
//!     envían como un packet y se drena receive_frame (FFmpeg trocea los NAL internamente;
//!     ffmpeg-next 9 no expone av_parser, y el chunk ya viene alineado a frame).
//!   - Se decodifica TODO (la cadena de referencias lo exige) y solo sale el frame más
//!     reciente, con sus planos; el nativo se guarda para la foto bajo demanda.
//!   - YUV→RGB24 solo cuando alguien lee los píxeles o hay que reducir: entonces, con el
//!     escalado en la misma pasada de swscale. Sin matriz VUI (unspecified) y
//!     HD (>=1280 o >576): BT.709; si el stream la declara, se respeta.
//!   - Escalado normal: BICUBIC | FULL_CHR_H_INT | ACCURATE_RND; rápido: FAST_BILINEAR.
//!   - remux_to_mp4: copia el .hevc crudo a .mp4 sin recodificar, pts sintéticos a
//!     ritmo fijo (90000/fps). Publica el MP4 terminado sin sustituir otro archivo.

use std::path::{Path, PathBuf};
#[cfg(feature = "ffmpeg")]
use std::sync::{atomic::Ordering, Arc};

#[cfg(feature = "ffmpeg")]
use crate::video::strip_hevc_sei;
#[cfg(feature = "ffmpeg")]
use crate::video::Decoder;
use crate::video::Planes;
#[cfg(feature = "ffmpeg")]
use crate::video::RgbFrame;
#[cfg(feature = "ffmpeg")]
use crate::video::VideoStats;

#[cfg(feature = "ffmpeg")]
use ffmpeg_next as ffmpeg;

#[cfg(feature = "ffmpeg")]
static FFMPEG_INIT: std::sync::Once = std::sync::Once::new();

/// Inicializa ffmpeg una sola vez. Público para la fuente de captura.
#[cfg(feature = "ffmpeg")]
pub fn init_ffmpeg_public() {
    init_ffmpeg();
}

#[cfg(feature = "ffmpeg")]
fn init_ffmpeg() {
    FFMPEG_INIT.call_once(|| {
        let _ = ffmpeg::init();
    });
}

/// Override estático de software (--sw-decode): lo consulta la apertura del decoder.
#[cfg(feature = "ffmpeg")]
static SW_DECODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Fuerza software en los decoders que se abran a partir de ahora (`--sw-decode`).
#[cfg(feature = "ffmpeg")]
pub fn force_sw(on: bool) {
    SW_DECODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// true si se permite decodificar por GPU (Windows y Mac); COMETA_FORCE_SW=1
/// obliga a software y `--sw-decode` llama a `off_hw`.
#[cfg(feature = "ffmpeg")]
pub fn is_hw_enabled() -> bool {
    cfg!(any(windows, target_os = "macos"))
        && !SW_DECODE.load(std::sync::atomic::Ordering::Relaxed)
        && std::env::var("COMETA_FORCE_SW").is_err()
}

/// What decodes on the graphics card of each system.
pub const GPU_NAME: &str = if cfg!(target_os = "macos") {
    "VideoToolbox"
} else {
    "D3D11VA"
};
/// Its device, and the format its pictures come in.
#[cfg(all(feature = "ffmpeg", target_os = "macos"))]
const GPU: (ffmpeg::ffi::AVHWDeviceType, ffmpeg::ffi::AVPixelFormat) = (
    ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
    ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_VIDEOTOOLBOX,
);
#[cfg(all(feature = "ffmpeg", not(target_os = "macos")))]
const GPU: (ffmpeg::ffi::AVHWDeviceType, ffmpeg::ffi::AVPixelFormat) = (
    ffmpeg::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
    ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_D3D11,
);

/// Estado de la ruta hardware del decoder.
#[cfg(feature = "ffmpeg")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwDecode {
    /// Software: sin hwdevice o tras el fallback.
    Off,
    /// El decoder lleva hw_device_ctx y los frames salen en GPU.
    Gpu,
}

#[cfg(feature = "ffmpeg")]
impl HwDecode {
    pub fn as_str(self) -> &'static str {
        match self {
            HwDecode::Off => "sw",
            HwDecode::Gpu => GPU_NAME,
        }
    }
}

/// Clave del cache de scaler: dimensiones/formato de origen, destino, rápido, matriz y rango.
#[cfg(feature = "ffmpeg")]
type ScalerKey = (u32, u32, i32, u32, u32, bool, i32, bool);

/// El scaler de swscale contiene un puntero crudo (no Send por defecto). Solo lo usa
/// el hilo de decode, que lo crea y lo consume: enviarlo entre hilos es seguro.
#[cfg(feature = "ffmpeg")]
struct SendScaler(ffmpeg::software::scaling::Context);
#[cfg(feature = "ffmpeg")]
unsafe impl Send for SendScaler {}

// One attempt at a time. A pending driver call never owns live stats,
// the output slot, the session, or any of its locks.
#[cfg(feature = "ffmpeg")]
enum GpuStartup {
    Disabled,
    Cold,
    Warming {
        shared: Arc<std::sync::Mutex<GpuProbe>>,
        // Dropping the attempt wakes the probe on adoption, cancel or shutdown.
        _lease: std::sync::mpsc::Sender<()>,
    },
}

#[cfg(feature = "ffmpeg")]
#[derive(Default)]
struct GpuProbe {
    pending: std::collections::VecDeque<Vec<u8>>,
    bytes: usize,
    started: Option<std::time::Instant>,
    ready: Option<Result<ffmpeg::decoder::Video, String>>,
}

#[cfg(feature = "ffmpeg")]
impl GpuProbe {
    fn remaining(&self) -> std::time::Duration {
        std::time::Duration::from_secs(3).saturating_sub(
            self.started
                .map(|start| start.elapsed())
                .unwrap_or_default(),
        )
    }

    // Limit both packet count and total bytes, even if a driver stalls.
    fn push(&mut self, au: &[u8]) -> bool {
        self.started.get_or_insert_with(std::time::Instant::now);
        if self.remaining().is_zero()
            || self.pending.len() >= 24
            || au.len() > 8 * 1024 * 1024 - self.bytes
        {
            return false;
        }
        self.bytes += au.len();
        self.pending.push_back(au.to_vec());
        true
    }

    fn run(shared: std::sync::Weak<std::sync::Mutex<Self>>, lease: std::sync::mpsc::Receiver<()>) {
        let mut candidate = HevcDecoder::open_decoder(true);
        while let Some(state) = shared.upgrade() {
            let packet = {
                // Commit when caught up. The same lock gates submission,
                // so no packet can slip between these two operations.
                let mut probe = crate::sync::lock(&state);
                let remaining = probe.remaining();
                if remaining.is_zero() {
                    return;
                }
                if candidate.is_err() || probe.pending.is_empty() {
                    probe.ready = Some(candidate);
                    drop(probe);
                    // Keep the last reference here. An unclaimed hardware decoder
                    // must be destroyed off the live thread and outside the lock.
                    let _ = lease.recv_timeout(remaining);
                    let unused = crate::sync::lock(&state).ready.take();
                    drop(unused);
                    return;
                }
                let packet = probe.pending.pop_front().unwrap();
                probe.bytes -= packet.len();
                packet
            };
            drop(state);
            candidate = candidate.and_then(|mut dec| {
                HevcDecoder::gpu_picture(&mut dec, &packet)?;
                Ok(dec)
            });
        }
    }
}

/// Decoder HEVC en vivo (FFmpeg). Sin la feature `ffmpeg` este tipo no existe.
#[cfg(feature = "ffmpeg")]
pub struct HevcDecoder {
    pub stats: Arc<VideoStats>,
    decoder: Option<ffmpeg::decoder::Video>,
    startup: GpuStartup,
    /// Attempts to use the card cut short by lost pictures.
    gpu_cuts: u8,
    scaler: Option<(ScalerKey, SendScaler)>,
    /// Último frame nativo (foto PNG); se convierte solo al pedirlo.
    last_native: Option<ffmpeg::frame::Video>,
    wait_irap: bool,
    /// Ruta hardware activa, o fallback software.
    hw: HwDecode,
    /// Primer uso tras el sondeo. Sin RGB en 3 s se vuelve a software.
    hw_started: Option<std::time::Instant>,
}

/// Trocea un buffer Annex-B en unidades de acceso: cada AU empieza en el primer
/// NAL VCL (slice) con first_slice_segment_in_pic_flag=1; los VPS/SPS/PPS/AUD/SEI
/// previos pertenecen a la AU siguiente (regla 7.4.2.4.4 de H.265, como av_parser).
/// ffmpeg-next 9 no expone av_parser; los chunks del reensamblador ya son AU únicas,
/// pero el caso concatenado (out+early) y los ficheros completos necesitan el troceo.
#[cfg(feature = "ffmpeg")]
fn split_aus(data: &[u8]) -> Vec<&[u8]> {
    let mut start = None;
    let mut next_prefix = None;
    let mut picture = false;
    let mut aus = Vec::new();
    for (offset, kind, first) in nals(data) {
        start.get_or_insert(offset);
        if picture && matches!(kind, 32..=35 | 39) {
            next_prefix.get_or_insert(offset);
        }
        if first {
            if picture {
                let next = next_prefix.take().unwrap_or(offset);
                aus.push(&data[start.unwrap()..next]);
                start = Some(next);
            }
            picture = true;
        }
    }
    aus.push(&data[start.unwrap_or(0)..]);
    aus
}

// Offset del start code, tipo NAL y primer segmento de una imagen.
#[cfg(feature = "ffmpeg")]
fn nals(data: &[u8]) -> impl Iterator<Item = (usize, u8, bool)> + '_ {
    data.windows(6).enumerate().filter_map(|(i, w)| {
        if w[..3] != [0, 0, 1] {
            return None;
        }
        let offset = if i > 0 && data[i - 1] == 0 { i - 1 } else { i };
        let kind = (w[3] >> 1) & 63;
        Some((offset, kind, kind < 32 && w[5] & 0x80 != 0))
    })
}

#[cfg(feature = "ffmpeg")]
impl HevcDecoder {
    pub fn new(stats: Arc<VideoStats>) -> Self {
        Self {
            stats,
            decoder: None,
            startup: if is_hw_enabled() {
                GpuStartup::Cold
            } else {
                GpuStartup::Disabled
            },
            gpu_cuts: 0,
            scaler: None,
            last_native: None,
            wait_irap: false,
            hw: HwDecode::Off,
            hw_started: None,
        }
    }

    /// Ruta elegida. VideoStats::hw_mode confirma la última imagen entregada.
    pub fn hw(&self) -> HwDecode {
        self.hw
    }

    /// Fuerza software también si el decoder aún no se ha abierto.
    pub fn off_hw(&mut self) {
        self.startup = GpuStartup::Disabled;
        self.detach_hw("sw_decode_flag");
    }

    /// Evento del decodificador para el registro local de la sesión.
    fn hw_log(&self, msg: &str) {
        eprintln!("{msg}");
        *crate::sync::lock(&self.stats.last_error) = msg.chars().take(120).collect();
        crate::logbuf::warn("video", &format!("hw_fallback detail=\"{msg}\""));
    }

    /// El contexto y sus buffers se liberan juntos. Quitar el puntero a mano
    /// perdía una referencia y podía dejar superficies GPU en la ruta software.
    fn detach_hw(&mut self, motivo: &str) {
        if self.hw == HwDecode::Off {
            return;
        }
        self.hw = HwDecode::Off;
        self.hw_started = None;
        self.stats.hw_mode.store(0, Ordering::Relaxed);
        self.decoder = None;
        self.discontinuity();
        self.hw_log(&format!("[video] fallback software: {motivo}"));
    }

    // A new decoder needs an independent picture with parameter sets.
    fn independent_picture(au: &[u8]) -> bool {
        let mut expected = 32;
        for (_, kind, first) in nals(au) {
            match kind {
                32..=34 if kind == expected => expected += 1,
                19..=21 if first && expected == 35 => return true,
                0..=34 => return false,
                _ => {}
            }
        }
        false
    }

    // Opening the device alone does not allocate the stream-specific
    // surfaces. Decode and transfer an actual keyframe before offering it.
    fn gpu_picture(dec: &mut ffmpeg::decoder::Video, au: &[u8]) -> Result<(), String> {
        dec.send_packet(&ffmpeg::Packet::copy(au))
            .map_err(|e| e.to_string())?;
        let mut picture = ffmpeg::frame::Video::empty();
        dec.receive_frame(&mut picture).map_err(|e| e.to_string())?;
        if picture.is_corrupt() || picture.has_decode_errors() || !Self::hw_transfer(&mut picture)?
        {
            return Err("sin imagen válida de la GPU".into());
        }
        Ok(())
    }

    fn prepare_gpu(au: &[u8]) -> GpuStartup {
        use std::sync::atomic::AtomicBool;
        static BUSY: AtomicBool = AtomicBool::new(false);
        let mut probe = GpuProbe::default();
        // The attempt before this one can still be inside the driver: the next keyframe will do.
        if !probe.push(au) || BUSY.swap(true, Ordering::AcqRel) {
            return GpuStartup::Cold;
        }
        // Reconnecting must not accumulate driver calls. Release the permit
        // even on thread creation failure or panic.
        struct Permit;
        impl Drop for Permit {
            fn drop(&mut self) {
                BUSY.store(false, Ordering::Release);
            }
        }
        let permit = Permit;
        let shared = Arc::new(std::sync::Mutex::new(probe));
        let weak = Arc::downgrade(&shared);
        let (owner, lease) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("cometa-gpu".into())
            .spawn(move || {
                let _permit = permit;
                GpuProbe::run(weak, lease);
            });
        if worker.is_err() {
            return GpuStartup::Disabled;
        }
        GpuStartup::Warming {
            shared,
            _lease: owner,
        }
    }

    // Display software frames until the GPU has decoded exactly the same
    // input, including all references. Never wait for a driver on this path.
    fn advance_gpu(&mut self, au: &[u8]) {
        let result = match &self.startup {
            GpuStartup::Disabled => return,
            GpuStartup::Cold => {
                if Self::independent_picture(au) {
                    self.startup = Self::prepare_gpu(au);
                }
                return;
            }
            GpuStartup::Warming { shared, .. } => {
                let mut probe = crate::sync::lock(shared);
                // Input can pause after the candidate became ready. Check its
                // age even when nothing else has been queued during the pause.
                if probe.remaining().is_zero() {
                    drop(probe);
                    self.startup = GpuStartup::Disabled;
                    return;
                }
                match probe.ready.take() {
                    Some(result) => result,
                    None if probe.push(au) => return,
                    None => Err("sondeo de la GPU demasiado lento".into()),
                }
            }
        };
        self.startup = GpuStartup::Disabled;
        match result {
            Ok(dec) => {
                self.decoder = Some(dec);
                self.hw = HwDecode::Gpu;
                self.hw_started = Some(std::time::Instant::now());
                crate::logbuf::info("video", &format!("hw_decode engine={GPU_NAME}"));
            }
            Err(reason) => {
                eprintln!("[video] fallback software: {reason}");
                crate::logbuf::warn("video", &format!("hw_unavailable err=\"{reason}\""));
            }
        }
    }

    fn open_decoder(accelerated: bool) -> Result<ffmpeg::decoder::Video, String> {
        init_ffmpeg();
        let mut opts = ffmpeg::Dictionary::new();
        opts.set("flags", "+low_delay");
        opts.set("err_detect", "explode");
        opts.set("thread_type", "slice");
        let mut ctx = ffmpeg::codec::context::Context::new();
        if accelerated {
            // SAFETY: this new codec context exclusively owns the successful
            // reference before avcodec_open2, including on failure to open.
            unsafe {
                let mut dev = std::ptr::null_mut();
                let rc = ffmpeg::ffi::av_hwdevice_ctx_create(
                    &mut dev,
                    GPU.0,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                );
                if rc != 0 || dev.is_null() {
                    ffmpeg::ffi::av_buffer_unref(&mut dev);
                    return Err(format!("av_hwdevice_ctx_create rc={rc}"));
                }
                (*ctx.as_mut_ptr()).hw_device_ctx = dev;
            }
        }
        ctx.decoder()
            .open_as_with(ffmpeg::codec::Id::HEVC, opts)
            .map_err(|e| format!("abrir decoder hevc: {e:?}"))?
            .video()
            .map_err(|e| format!("decoder vídeo: {e:?}"))
    }

    fn record_error(&self, msg: &str) {
        self.stats
            .decode_errors
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut last = crate::sync::lock(&self.stats.last_error);
        *last = msg.chars().take(120).collect();
    }

    fn ensure_decoder(&mut self) -> Result<(), String> {
        if self.decoder.is_some() {
            return Ok(());
        }
        self.decoder = Some(Self::open_decoder(false)?);
        Ok(())
    }

    fn hw_active(&self) -> bool {
        self.hw == HwDecode::Gpu
    }

    /// Watchdog de arranque hw: sin imagen en 3 s, fallback (llamar tras drenar,
    /// cuando el borrow del decoder ya terminó).
    fn hw_watchdog(&mut self, has_rgb: bool, hw_fail: bool) {
        if !self.hw_active() {
            self.hw_started = None;
            return;
        }
        if hw_fail {
            self.detach_hw("gpu_failed");
        } else if !has_rgb {
            if let Some(t0) = self.hw_started {
                if t0.elapsed() > std::time::Duration::from_secs(3) {
                    self.detach_hw("no_frame_3s");
                }
            }
        } else {
            self.hw_started = None; // A usable software frame also ends startup.
        }
    }

    // Let FFmpeg choose the device's transfer format (including 10-bit).
    // Copy color space, range and timing from the original surface as well.
    fn hw_transfer(frame: &mut ffmpeg::frame::Video) -> Result<bool, String> {
        let fmt: ffmpeg::ffi::AVPixelFormat = frame.format().into();
        if fmt != GPU.1 {
            return Ok(false);
        }
        let mut out = ffmpeg::frame::Video::empty();
        // SAFETY: disjoint AVFrames, with an empty destination. Both remain
        // owned by their wrappers, including on partial transfer or error.
        unsafe {
            let rc = ffmpeg::ffi::av_hwframe_transfer_data(out.as_mut_ptr(), frame.as_ptr(), 0);
            if rc < 0 {
                return Err(format!("av_hwframe_transfer_data rc={rc}"));
            }
            let rc = ffmpeg::ffi::av_frame_copy_props(out.as_mut_ptr(), frame.as_ptr());
            if rc < 0 {
                return Err(format!("av_frame_copy_props rc={rc}"));
            }
        }
        *frame = out;
        Ok(true)
    }

    /// The planes as they are at the native size, and otherwise RGB24 scaled in one pass
    /// of swscale. The matrix is that of the stream, or BT.709 when HD does not say
    /// (convención de mpv/navegadores, como el original).
    fn convert(
        &mut self,
        frame: &ffmpeg::frame::Video,
        size_for: Option<(u32, u32, bool)>,
    ) -> Option<RgbFrame> {
        let (sw, sh) = (frame.width(), frame.height());
        let (dw, dh, fast) = size_for.unwrap_or((sw, sh, false));
        if dw == 0 || dh == 0 || sw == 0 || sh == 0 {
            return None;
        }
        let matrix = match frame.color_space() {
            ffmpeg::color::Space::Unspecified if sw >= 1280 || sh > 576 => 1, // BT.709
            ffmpeg::color::Space::Unspecified => 5, // BT.601, como PyAV sin src_colorspace
            known => ffmpeg::ffi::AVColorSpace::from(known) as i32,
        };
        let full_range = frame.color_range() == ffmpeg::color::Range::JPEG;
        let planes = ((dw, dh) == (sw, sh)).then(|| Planes::of(frame, matrix, full_range));
        let rgb = if let Some(planes) = planes.flatten() {
            planes.into()
        } else {
            to_rgb24(&mut self.scaler, frame, (dw, dh, fast), matrix, full_range)
                .map_err(|e| {
                    self.record_error(&format!("swscale: {e}"));
                    // Un cambio de geometría invalida el cache: reintentar en el próximo frame.
                    self.scaler = None;
                })
                .ok()?
                .into()
        };
        Some(RgbFrame {
            rgb,
            width: dw,
            height: dh,
        })
    }
}

#[cfg(feature = "ffmpeg")]
fn to_rgb24(
    cache: &mut Option<(ScalerKey, SendScaler)>,
    frame: &ffmpeg::frame::Video,
    (dw, dh, fast): (u32, u32, bool),
    matrix: i32,
    full_range: bool,
) -> Result<Vec<u8>, String> {
    use ffmpeg::software::scaling::{flag::Flags, Context};
    let (sw, sh) = (frame.width(), frame.height());
    let fmt: ffmpeg::ffi::AVPixelFormat = frame.format().into();
    let key: ScalerKey = (sw, sh, fmt as i32, dw, dh, fast, matrix, full_range);
    if cache.as_ref().is_none_or(|(k, _)| *k != key) {
        let flags = if fast {
            Flags::FAST_BILINEAR
        } else if (dw, dh) == (sw, sh) {
            // Sin escalar hay una conversión directa, 40 veces más rápida y a 49 dB de
            // la exacta. ACCURATE_RND la desactiva.
            Flags::BICUBIC | Flags::FULL_CHR_H_INT
        } else {
            // Sin FULL_CHR_H_INT|ACCURATE_RND, al reducir ~0,5x swscale oscurece
            // ~2 niveles y emborrona la croma (verificado en el original).
            Flags::BICUBIC | Flags::FULL_CHR_H_INT | Flags::ACCURATE_RND
        };
        let rgb = ffmpeg::format::Pixel::RGB24;
        let mut scaler =
            Context::get(frame.format(), sw, sh, rgb, dw, dh, flags).map_err(|e| e.to_string())?;
        // SAFETY: the new context has no other owner, and both tables are static.
        unsafe {
            ffmpeg::ffi::sws_setColorspaceDetails(
                scaler.as_mut_ptr(),
                ffmpeg::ffi::sws_getCoefficients(matrix),
                i32::from(full_range),
                ffmpeg::ffi::sws_getCoefficients(5), // SWS_CS_DEFAULT (salida RGB full range)
                1,
                0,
                1 << 16,
                1 << 16,
            );
        }
        *cache = Some((key, SendScaler(scaler)));
    }
    let (_, SendScaler(scaler)) = cache.as_mut().ok_or("scaler")?;
    let mut out = ffmpeg::frame::Video::empty();
    scaler.run(frame, &mut out).map_err(|e| e.to_string())?;
    crate::video::packed_rgb(&out).ok_or_else(|| "plano RGB corto".into())
}

#[cfg(feature = "ffmpeg")]
impl Planes {
    /// `None` when the page could not paint them: other layouts and matrices, or odd sizes.
    pub(crate) fn of(frame: &ffmpeg::frame::Video, matrix: i32, full_range: bool) -> Option<Self> {
        use ffmpeg::format::Pixel;
        let (w, h) = (frame.width() as usize, frame.height() as usize);
        let split = matches!(frame.format(), Pixel::YUV420P | Pixel::YUVJ420P);
        if !(split || frame.format() == Pixel::NV12) || (w | h) % 2 != 0 {
            return None;
        }
        let matrix = u8::try_from(matrix)
            .ok()
            .filter(|m| [1, 5, 6, 9].contains(m))?;
        let rows = |plane: usize| frame.data(plane).chunks_exact(frame.stride(plane));
        let mut bytes = Vec::with_capacity(w * h * 3 / 2);
        for row in rows(0).take(h) {
            bytes.extend_from_slice(row.get(..w)?);
        }
        if split {
            for (u, v) in rows(1).zip(rows(2)).take(h / 2) {
                let from = bytes.len();
                bytes.resize(from + w, 0);
                let pairs = u.get(..w / 2)?.iter().zip(v.get(..w / 2)?);
                for (pair, (u, v)) in bytes[from..].as_chunks_mut().0.iter_mut().zip(pairs) {
                    *pair = [*u, *v];
                }
            }
        } else {
            for row in rows(1).take(h / 2) {
                bytes.extend_from_slice(row.get(..w)?);
            }
        }
        (bytes.len() == w * h * 3 / 2).then_some(Self {
            bytes,
            width: frame.width(),
            height: frame.height(),
            matrix,
            full_range,
        })
    }
}

impl Planes {
    /// Empty if it cannot be: whoever reads pixels already checks how many there are.
    pub(crate) fn to_rgb(&self) -> Vec<u8> {
        #[cfg(feature = "ffmpeg")]
        {
            // Swscale converts directly from three planes, not from NV12.
            let format = ffmpeg::format::Pixel::YUV420P;
            let mut frame = ffmpeg::frame::Video::new(format, self.width, self.height);
            let (w, h) = (self.width as usize, self.height as usize);
            let (luma, chroma) = self.bytes.split_at(w * h);
            let pitch = frame.stride(0);
            for (to, from) in frame.data_mut(0).chunks_mut(pitch).zip(luma.chunks(w)) {
                to[..w].copy_from_slice(from);
            }
            for plane in [1, 2] {
                let pitch = frame.stride(plane);
                for (to, from) in frame
                    .data_mut(plane)
                    .chunks_mut(pitch)
                    .zip(chroma.chunks(w))
                {
                    for (to, pair) in to.iter_mut().zip(from.as_chunks::<2>().0) {
                        *to = pair[plane - 1];
                    }
                }
            }
            let native = (self.width, self.height, false);
            to_rgb24(
                &mut None,
                &frame,
                native,
                self.matrix.into(),
                self.full_range,
            )
            .inspect_err(|e| eprintln!("[video] swscale: {e}"))
            .unwrap_or_default()
        }
        #[cfg(not(feature = "ffmpeg"))]
        Vec::new()
    }
}

#[cfg(feature = "ffmpeg")]
impl Decoder for HevcDecoder {
    fn discontinuity(&mut self) {
        // A probe that saw a different reference chain is never reusable. The next keyframe
        // tries again, but not forever: starting the card can be what makes us lose pictures.
        if matches!(self.startup, GpuStartup::Warming { .. }) {
            self.gpu_cuts += 1;
            self.startup = if self.gpu_cuts < 3 {
                GpuStartup::Cold
            } else {
                crate::logbuf::warn("video", "hw_unavailable err=\"3 cortes al prepararla\"");
                GpuStartup::Disabled
            };
        }
        if let Some(dec) = &mut self.decoder {
            dec.flush();
        }
        self.wait_irap = true;
        self.last_native = None;
        self.stats.recovering.store(true, Ordering::Release);
    }

    fn decode_latest(&mut self, es: &[u8], size_for: Option<(u32, u32, bool)>) -> Option<RgbFrame> {
        if es.is_empty() {
            return None;
        }
        let data = strip_hevc_sei(es);
        if data.is_empty() {
            return None;
        }
        if let Err(e) = self.ensure_decoder() {
            self.record_error(&e);
            return None;
        }
        let stats = self.stats.clone();
        let mut last: Option<ffmpeg::frame::Video> = None;
        let mut hw_fail = false;
        let mut last_on_gpu = false;
        for au in split_aus(&data) {
            if self.wait_irap {
                // IDR, CRA o BLA. FFmpeg conserva los parámetros al vaciar el DPB.
                // Allow fresh parameter sets to reach a reopened decoder.
                if let Some((_, kind, _)) = nals(au).find(|(_, _, first)| *first) {
                    if !(16..=21).contains(&kind) {
                        stats.skipped_until_irap.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    self.wait_irap = false;
                }
            }
            self.advance_gpu(au);
            let hw = self.hw_active();
            let dec = self.decoder.as_mut().unwrap();
            let pkt = ffmpeg::Packet::copy(au);
            if let Err(e) = dec.send_packet(&pkt) {
                self.record_error(&format!("send_packet: {e:?}"));
                // Damaged data fails anywhere; the rest is the card giving up on a good picture.
                hw_fail |= hw && e != ffmpeg::Error::InvalidData;
                self.discontinuity();
                last = None;
                continue;
            }
            // Drenar todo: la cadena de referencias exige decodificar cada frame; solo
            // el más reciente se convierte (el resto se pintaría y se tiraría).
            loop {
                let mut frame = ffmpeg::frame::Video::empty();
                match dec.receive_frame(&mut frame) {
                    Ok(()) => {
                        if frame.is_corrupt() || frame.has_decode_errors() {
                            stats.corrupt_frames.fetch_add(1, Ordering::Relaxed);
                            self.record_error("HEVC: imagen dañada, esperando referencia");
                            self.discontinuity();
                            last = None;
                            break;
                        }
                        if hw {
                            match Self::hw_transfer(&mut frame) {
                                Ok(gpu) => last_on_gpu = gpu,
                                Err(reason) => {
                                    stats.decode_errors.fetch_add(1, Ordering::Relaxed);
                                    *crate::sync::lock(&stats.last_error) = reason;
                                    // Surface GPU no bajable: descartado; el watchdog
                                    // detachea y la sesión sigue en software.
                                    hw_fail = true;
                                    continue;
                                }
                            }
                        }
                        stats.frames_decoded.fetch_add(1, Ordering::Relaxed);
                        last = Some(frame);
                    }
                    Err(
                        ffmpeg::Error::Other {
                            errno: ffmpeg::error::EAGAIN,
                        }
                        | ffmpeg::Error::Eof,
                    ) => break,
                    Err(e) => {
                        self.record_error(&format!("receive_frame: {e:?}"));
                        self.discontinuity();
                        last = None;
                        break;
                    }
                }
            }
        }
        // Watchdog de la GPU: sin frame utilizable en 3 s, fallback sin perder la sesión.
        let rgb = last
            .as_ref()
            .and_then(|frame| self.convert(frame, size_for));
        self.hw_watchdog(rgb.is_some(), hw_fail);
        self.decoder.as_ref()?;
        let rgb = rgb?;
        // A configured device is not proof of hardware decoding. Report the
        // path only once a transferred image has come out.
        if last_on_gpu {
            stats.frames_gpu.fetch_add(1, Ordering::Relaxed);
        }
        if stats.hw_mode.swap(u8::from(last_on_gpu), Ordering::Relaxed) == 0 && last_on_gpu {
            eprintln!("[video] {GPU_NAME} OK");
        }
        stats.recovering.store(false, Ordering::Release);
        self.last_native = last;
        Some(rgb)
    }

    fn last_full_frame(&mut self) -> Option<RgbFrame> {
        let frame = self.last_native.clone()?;
        self.convert(&frame, None)
    }
}

/// FFmpeg reopens the staging file by name. Never use the final MP4 as
/// a reservation or reuse a partial recording from an earlier process.
#[cfg(feature = "ffmpeg")]
fn stage_remux(
    dst: PathBuf,
    mux: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    // Older versions used a fixed .mp4.part. Its contents can be valuable.
    for path in [&dst, &dst.with_extension("mp4.part")] {
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
            Ok(_) => {
                return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).to_string())
            }
        }
    }
    let dir = dst
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let part = tempfile::Builder::new()
        .prefix(".cometa-")
        .suffix(".mp4.part")
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    mux(&part)?;
    // All FFmpeg handles have closed. Another writer can have created dst
    // during the conversion, even if it did not exist when we started.
    part.persist_noclobber(&dst).map_err(|e| e.to_string())?;
    Ok(dst)
}

/// Copia el HEVC crudo del REC a un .mp4 al lado, sin recodificar; el .hevc se conserva.
/// pts sintéticos a ritmo fijo en orden de decodificación (sin B-frames), como el original.
pub fn remux_to_mp4(src: &Path, fps: u32) -> Result<PathBuf, String> {
    remux(src, src.with_extension("mp4"), fps)
}

/// Manual recovery leaves both the original and any older MP4 or partial
/// output intact, including empty reservations from earlier releases.
pub fn recover_hevc(src: &Path) -> Result<PathBuf, String> {
    if !src
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("hevc"))
    {
        return Err("Se necesita una grabación .hevc".into());
    }
    remux(src, src.with_extension("recovered.mp4"), 30)
}

fn remux(src: &Path, dst: PathBuf, fps: u32) -> Result<PathBuf, String> {
    #[cfg(feature = "ffmpeg")]
    {
        let stamp = || {
            let m = src.symlink_metadata().map_err(|e| e.to_string())?;
            if !m.is_file() || m.len() == 0 || src.to_str().is_none() {
                return Err("El archivo HEVC no es válido".to_owned());
            }
            Ok((m.len(), m.modified().map_err(|e| e.to_string())?))
        };
        let original = stamp()?;
        init_ffmpeg();
        stage_remux(dst, |part| {
            let mut options = ffmpeg::Dictionary::new();
            options.set("protocol_whitelist", "file");
            options.set("format_whitelist", "hevc");
            let mut ictx = ffmpeg::format::input_with_dictionary(src, options)
                .map_err(|e| format!("abrir {}: {e:?}", src.display()))?;
            let (ist_index, params) = {
                let ist = ictx
                    .streams()
                    .best(ffmpeg::media::Type::Video)
                    .ok_or("el .hevc no tiene stream de vídeo")?;
                (ist.index(), ist.parameters())
            };
            let mut octx = ffmpeg::format::output_as(part, "mp4")
                .map_err(|e| format!("abrir {}: {e:?}", part.display()))?;
            let ost_index = {
                let mut ost = octx
                    .add_stream(ffmpeg::codec::Id::None)
                    .map_err(|e| format!("add_stream: {e:?}"))?;
                ost.set_parameters(params);
                ost.set_time_base(ffmpeg::Rational::new(1, 90000));
                ost.index()
            };
            octx.write_header()
                .map_err(|e| format!("write_header: {e:?}"))?;
            let fps = if fps == 0 { 30 } else { fps };
            let step = 90000i64 / fps as i64;
            let mut n = 0i64;
            for (stream, mut packet) in ictx.packets() {
                if stream.index() != ist_index || packet.size() == 0 {
                    continue;
                }
                packet.set_time_base(ffmpeg::Rational::new(1, 90000));
                packet.set_pts(Some(n * step));
                packet.set_dts(Some(n * step));
                packet.set_duration(step);
                packet.set_position(-1);
                packet.set_stream(ost_index);
                packet
                    .write_interleaved(&mut octx)
                    .map_err(|e| format!("mux: {e:?}"))?;
                n += 1;
            }
            octx.write_trailer()
                .map_err(|e| format!("write_trailer: {e:?}"))?;
            if n == 0 {
                return Err("el .hevc no contiene paquetes".into());
            }
            drop(octx);
            if crate::mp4_reader::probe_duration_s(part).is_none() {
                return Err("No se pudo leer el MP4 convertido".into());
            }
            if original != stamp()? {
                return Err("La grabación cambió durante la conversión".into());
            }
            Ok(())
        })
    }
    #[cfg(not(feature = "ffmpeg"))]
    {
        let _ = (src, dst, fps);
        Err("remux no disponible: compilado sin la feature ffmpeg".into())
    }
}

/// Selftest: coste de pasar un 1080p a RGB, entero (una foto, la IA) y para una ventana
/// pequeña.
pub fn video_convert_check() -> Result<String, String> {
    #[cfg(feature = "ffmpeg")]
    {
        init_ffmpeg();
        let frame = ffmpeg::frame::Video::new(ffmpeg::format::Pixel::NV12, 1920, 1080);
        let planes = Planes::of(&frame, 1, false).ok_or("nv12")?;
        let mut scaler = None;
        let ms = |run: &mut dyn FnMut() -> Result<Vec<u8>, String>| -> Result<f64, String> {
            run()?; // the first one prepares the tables
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                run()?;
            }
            Ok(t0.elapsed().as_secs_f64() * 100.0)
        };
        let whole = ms(&mut || match planes.to_rgb() {
            rgb if rgb.is_empty() => Err("rgb".into()),
            rgb => Ok(rgb),
        })?;
        let small = ms(&mut || to_rgb24(&mut scaler, &frame, (640, 360, false), 1, false))?;
        Ok(format!("rgb 1080p {whole:.1} ms (a 640x360 {small:.1} ms)"))
    }
    #[cfg(not(feature = "ffmpeg"))]
    {
        Err("vídeo n/a (compilado sin ffmpeg)".into())
    }
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    /// El switch hw depende del SO, del flag --sw-decode y de COMETA_FORCE_SW.
    /// COMETA_FORCE_SW es env global: cada caso lo fija y lo limpia.
    #[test]
    fn hw_enabled_follows_platform_flag_and_env() {
        std::env::remove_var("COMETA_FORCE_SW");
        // Sin GPU conocida nunca hay ruta GPU, empezando por fuera.
        if !cfg!(any(windows, target_os = "macos")) {
            assert!(!is_hw_enabled());
        }
        // --sw-decode (force_sw) apaga aunque la plataforma lo permita.
        force_sw(true);
        assert!(!is_hw_enabled());
        force_sw(false);
        // COMETA_FORCE_SW=1 igual que --sw-decode y gana igual.
        if cfg!(any(windows, target_os = "macos")) {
            std::env::set_var("COMETA_FORCE_SW", "1");
            assert!(!is_hw_enabled());
            std::env::remove_var("COMETA_FORCE_SW");
            assert!(is_hw_enabled());
        }
    }

    #[test]
    fn hw_decode_labels_match_heartbeat() {
        assert_eq!(HwDecode::Off.as_str(), "sw");
        assert_eq!(HwDecode::Gpu.as_str(), GPU_NAME);
    }

    /// El fallback no toca nada antes de que exista decoder y respeta el estado.
    #[test]
    fn off_hw_keeps_session_decoder_and_flags_stats() {
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        // Sin decoder ni hw: off_hw es no-op y los stats quedan en sw.
        dec.off_hw();
        assert_eq!(dec.hw(), HwDecode::Off);
        assert_eq!(stats.hw_mode.load(Ordering::Relaxed), 0);
        // La preferencia se mantiene al abrir el decoder por primera vez.
        let out = dec.decode_latest(&[0xAB; 64], None);
        assert!(out.is_none());
        assert_eq!(dec.hw(), HwDecode::Off);
        // Simular el fallo tras una transferencia y comprobar la reapertura en CPU.
        dec.hw = HwDecode::Gpu;
        dec.hw_watchdog(false, true);
        assert!(dec.decoder.is_none() && dec.wait_irap);
        dec.ensure_decoder().unwrap();
        dec.off_hw();
        assert_eq!(dec.hw(), HwDecode::Off);
        assert_eq!(stats.hw_mode.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_card_that_fails_gives_way_to_software_and_damaged_data_does_not() {
        let keyframe = [0, 0, 1, 19 << 1, 1, 0x80, 0x80];
        for (ended, after) in [(false, HwDecode::Gpu), (true, HwDecode::Off)] {
            let mut dec = HevcDecoder::new(Arc::new(VideoStats::default()));
            dec.off_hw();
            dec.ensure_decoder().unwrap();
            if ended {
                // Refuses everything from here on, whatever the picture is like.
                dec.decoder.as_mut().unwrap().send_eof().unwrap();
            }
            dec.hw = HwDecode::Gpu;
            assert!(dec.decode_latest(&keyframe, None).is_none());
            assert_eq!(dec.stats.decode_errors.load(Ordering::Relaxed), 1);
            assert_eq!((dec.hw(), dec.decoder.is_some()), (after, !ended));
        }
    }

    #[test]
    fn gpu_probe_needs_a_complete_random_access_picture() {
        let picture = |kinds: &[u8]| {
            let au: Vec<_> = kinds
                .iter()
                .flat_map(|k| [0, 0, 1, k << 1, 1, 0x80])
                .collect();
            HevcDecoder::independent_picture(&au)
        };
        assert!(picture(&[35, 32, 33, 34, 20]));
        assert!(picture(&[32, 33, 34, 21]));
        assert!(!picture(&[32, 33, 34, 1]));
        assert!(!picture(&[32, 34, 19]));
        assert!(!picture(&[1, 32, 33, 34, 19]));
        assert!(!picture(&[19]));
    }

    fn simulated_probe(shared: Arc<std::sync::Mutex<GpuProbe>>) -> GpuStartup {
        GpuStartup::Warming {
            shared,
            _lease: std::sync::mpsc::channel().0,
        }
    }

    #[test]
    fn slow_or_failed_probe_keeps_the_software_decoder_and_stats() {
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        dec.ensure_decoder().unwrap();
        for error in [true, false] {
            let shared = Arc::new(std::sync::Mutex::new(GpuProbe::default()));
            dec.startup = simulated_probe(shared.clone());
            for n in 0..24 {
                dec.advance_gpu(&[n]);
            }
            {
                let mut probe = crate::sync::lock(&shared);
                assert_eq!(probe.pending.len(), 24);
                assert_eq!(probe.bytes, 24);
                if error {
                    probe.ready = Some(Err("driver".into()));
                }
            }
            dec.advance_gpu(&[24]);
            assert!(matches!(dec.startup, GpuStartup::Disabled));
            assert_eq!(dec.hw(), HwDecode::Off);
            assert!(dec.decoder.is_some());
            assert!(!dec.wait_irap);
            assert_eq!(stats.decode_errors.load(Ordering::Relaxed), 0);
            assert_eq!(stats.frames_gpu.load(Ordering::Relaxed), 0);
        }
        let mut probe = GpuProbe {
            bytes: 8 * 1024 * 1024,
            ..Default::default()
        };
        assert!(!probe.push(&[1]));
        probe.bytes = 0;
        probe.started = Some(std::time::Instant::now() - std::time::Duration::from_secs(4));
        assert!(!probe.push(&[1]));
    }

    #[test]
    fn expired_gpu_probe_cannot_replace_the_live_software_decoder() {
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        dec.ensure_decoder().unwrap();
        *crate::sync::lock(&stats.last_error) = "previous error".into();
        for ready in [
            Some(Ok(HevcDecoder::open_decoder(false).unwrap())),
            Some(Err("late driver error".into())),
            None,
        ] {
            dec.startup = simulated_probe(Arc::new(std::sync::Mutex::new(GpuProbe {
                started: Some(std::time::Instant::now() - std::time::Duration::from_secs(4)),
                ready,
                ..Default::default()
            })));
            // A pause in input let the deadline pass without another push.
            dec.advance_gpu(&[1]);
            assert!(matches!(dec.startup, GpuStartup::Disabled));
            assert_eq!(dec.hw(), HwDecode::Off);
            assert!(dec.decoder.is_some() && !dec.wait_irap && dec.hw_started.is_none());
            assert!(!stats.recovering.load(Ordering::Acquire));
            assert_eq!(stats.decode_errors.load(Ordering::Relaxed), 0);
            assert_eq!(stats.frames_gpu.load(Ordering::Relaxed), 0);
            assert_eq!(stats.hw_mode.load(Ordering::Relaxed), 0);
            assert_eq!(*crate::sync::lock(&stats.last_error), "previous error");
        }
    }

    #[test]
    fn discontinuity_and_software_override_invalidate_even_a_ready_probe() {
        for gap in [false, true] {
            let mut dec = HevcDecoder::new(Arc::new(VideoStats::default()));
            dec.ensure_decoder().unwrap();
            let shared = Arc::new(std::sync::Mutex::new(GpuProbe {
                ready: Some(HevcDecoder::open_decoder(false)),
                ..Default::default()
            }));
            dec.startup = simulated_probe(shared.clone());
            if gap {
                dec.discontinuity();
            } else {
                dec.off_hw();
            }
            dec.advance_gpu(&[1]);
            // Lost pictures leave it waiting for another keyframe; the pilot's choice is final.
            assert_eq!(matches!(dec.startup, GpuStartup::Cold), gap);
            for cut in 2..=3 {
                dec.startup = simulated_probe(shared.clone());
                dec.discontinuity();
                assert_eq!(
                    matches!(dec.startup, GpuStartup::Cold),
                    gap && cut < 3 || !gap
                );
            }
            assert_eq!(dec.hw(), HwDecode::Off);
            assert!(crate::sync::lock(&shared).ready.is_some());
            assert_eq!(dec.stats.hw_mode.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn unverified_device_is_not_reported_as_gpu_output() {
        let mut dec = HevcDecoder::new(Arc::new(VideoStats::default()));
        dec.ensure_decoder().unwrap();
        dec.startup = simulated_probe(Arc::new(std::sync::Mutex::new(GpuProbe {
            ready: Some(HevcDecoder::open_decoder(false)),
            ..Default::default()
        })));
        dec.advance_gpu(&[1]);
        assert!(dec.hw_active());
        assert_eq!(dec.stats.hw_mode.load(Ordering::Relaxed), 0);
        assert_eq!(dec.stats.frames_gpu.load(Ordering::Relaxed), 0);
        dec.hw_started = Some(std::time::Instant::now() - std::time::Duration::from_secs(4));
        dec.hw_watchdog(true, false);
        assert!(dec.decoder.is_some() && dec.hw_started.is_none());
        assert!(!dec.wait_irap);
    }

    /// Genera un .hevc real con libx265 (CLI de FFmpeg del sistema). None si no hay CLI.
    fn hevc_fixture(dir: &Path, name: &str) -> Option<PathBuf> {
        let out = dir.join(name);
        let status = crate::proc::command("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=30:duration=1",
                "-c:v",
                "libx265",
                "-x265-params",
                "keyint=10:log-level=none",
                "-f",
                "hevc",
                "-y",
            ])
            .arg(&out)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok()?;
        if status.success() && out.exists() {
            Some(out)
        } else {
            None
        }
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cometa-decode-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn decodes_real_hevc_fixture() {
        let dir = tmp_dir("fixture");
        let Some(path) = hevc_fixture(&dir, "test.hevc") else {
            eprintln!("SKIP: ffmpeg CLI con libx265 no disponible");
            return;
        };
        let es = std::fs::read(&path).unwrap();
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        let frame = dec.decode_latest(&es, None).expect("frame decodificado");
        assert_eq!((frame.width, frame.height), (320, 240));
        assert_eq!(frame.rgb.len(), 320 * 240 * 3);
        assert!(
            stats.frames_decoded.load(Ordering::Relaxed) >= 20,
            "esperados ~30 frames"
        );
        // El nativo queda guardado para la foto.
        let photo = dec.last_full_frame().expect("foto nativa");
        assert_eq!((photo.width, photo.height), (320, 240));
        // Escalado a tamaño de canvas.
        let small = dec
            .decode_latest(&es, Some((160, 120, false)))
            .expect("frame escalado");
        assert_eq!((small.width, small.height), (160, 120));
        assert_eq!(small.rgb.len(), 160 * 120 * 3);
        let fast = dec
            .decode_latest(&es, Some((160, 120, true)))
            .expect("frame rápido");
        assert_eq!(fast.rgb.len(), 160 * 120 * 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn planes_are_the_same_from_any_decoder_and_become_rgb_only_when_read() {
        use ffmpeg::format::Pixel;
        // What a card leaves (NV12) and what the processor does (three planes).
        let picture = |format, chroma: &[&[u8]]| {
            let mut frame = ffmpeg::frame::Video::new(format, 4, 2);
            for (plane, rows) in [&[1u8, 2, 3, 4, 5, 6, 7, 8][..]]
                .iter()
                .chain(chroma)
                .enumerate()
            {
                let (width, pitch) = (if plane == 0 { 4 } else { rows.len() }, frame.stride(plane));
                for (to, from) in frame
                    .data_mut(plane)
                    .chunks_mut(pitch)
                    .zip(rows.chunks(width))
                {
                    to[..width].copy_from_slice(from);
                }
            }
            Planes::of(&frame, 1, false)
        };
        let split = picture(Pixel::YUV420P, &[&[90, 91], &[200, 201]]).unwrap();
        let joined = picture(Pixel::NV12, &[&[90, 200, 91, 201]]).unwrap();
        assert_eq!(split.bytes, [1, 2, 3, 4, 5, 6, 7, 8, 90, 200, 91, 201]);
        assert_eq!(split.bytes, joined.bytes);
        // The page does not know how to paint the rest.
        assert!(picture(Pixel::YUV422P, &[&[0; 2], &[0; 2]]).is_none());
        let odd = ffmpeg::frame::Video::new(Pixel::YUV420P, 3, 2);
        assert!(Planes::of(&odd, 1, false).is_none());
        let even = ffmpeg::frame::Video::new(Pixel::YUV420P, 4, 2);
        assert!(Planes::of(&even, 7, false).is_none());

        let pixels = crate::video::Pixels::from(split);
        assert_eq!(pixels.held(), 12);
        assert_eq!(pixels.len(), 4 * 2 * 3);
        assert_eq!(pixels.held(), 12 + 24);
        assert_eq!(pixels.planes().unwrap().matrix, 1);
        assert_eq!(pixels.clone().into_vec(), *pixels);
    }

    fn reference_loss_fixture() -> Option<Vec<u8>> {
        let result = crate::proc::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "testsrc2=size=160x96:rate=30:duration=1", "-c:v", "libx265",
                "-x265-params", "keyint=10:min-keyint=10:scenecut=0:bframes=0:ref=1:open-gop=0:repeat-headers=1:log-level=none",
                "-f", "hevc", "-"])
            .output().ok()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Some(result.stdout)
    }

    #[test]
    #[ignore = "Long synthetic HEVC chain, requires ffmpeg with libx265"]
    fn synthetic_long_chain_poc_14695() {
        // Force a reference loss after several POC wraps. Compare every
        // delivered image against an intact decoder using the same backend.
        let result = crate::proc::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "testsrc2=size=160x96:rate=30", "-frames:v", "14710", "-c:v",
                "libx265", "-preset", "ultrafast", "-threads", "2", "-x265-params",
                "pools=2:frame-threads=1:keyint=14700:min-keyint=14700:scenecut=0:bframes=0:ref=1:open-gop=0:repeat-headers=1:log-level=none",
                "-f", "hevc", "-"])
            .output().expect("ffmpeg with libx265");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let data = result.stdout;
        let aus = split_aus(&data);
        assert_eq!(aus.len(), 14710);
        assert!(nals(aus[14700]).any(|(_, k, first)| first && matches!(k, 19 | 20)));
        let gpu = std::env::var_os("COMETA_TEST_GPU").is_some();
        assert!(!gpu || is_hw_enabled(), "GPU requested but unavailable");
        let create = || {
            let mut d = HevcDecoder::new(Arc::new(VideoStats::default()));
            d.off_hw();
            if gpu {
                d.decoder = Some(HevcDecoder::open_decoder(true).unwrap());
                d.hw = HwDecode::Gpu;
                d.hw_started = Some(std::time::Instant::now());
            }
            d
        };
        let mut good = create();
        let mut dec = create();
        let mut images = 0usize;
        let mut photos = 0usize;
        let mut blocked = 0usize;
        for (i, au) in aus.iter().enumerate() {
            let want = good
                .decode_latest(au, None)
                .unwrap_or_else(|| panic!("reference missing {i}"));
            if i == 14695 {
                continue;
            }
            let out = dec.decode_latest(au, None);
            if (14696..14700).contains(&i) {
                assert!(out.is_none(), "unexpected image {i}");
                assert!(dec.last_full_frame().is_none(), "unexpected photo {i}");
                assert!(dec.stats.recovering.load(Ordering::Acquire));
                blocked += 1;
            } else {
                let got = out.unwrap_or_else(|| panic!("image missing {i}"));
                assert!(got.rgb == want.rgb, "image mismatch {i}");
                assert!(!dec.stats.recovering.load(Ordering::Acquire));
                images += 1;
                if i >= 14690 {
                    assert!(
                        dec.last_full_frame().unwrap().rgb == want.rgb,
                        "photo mismatch {i}"
                    );
                    photos += 1;
                }
            }
        }
        let gpu_count = dec.stats.frames_gpu.load(Ordering::Relaxed);
        assert_eq!(gpu_count, if gpu { 14705 } else { 0 });
        assert_eq!(images, 14705);
        assert_eq!(photos, 15);
        assert_eq!(blocked, 4);
        let errors = dec.stats.decode_errors.load(Ordering::Relaxed);
        let skipped = dec.stats.skipped_until_irap.load(Ordering::Relaxed);
        assert_eq!((errors, skipped), (1, 3));
        println!("SYNTHETIC_POC omitted=14695 matched={images} photos={photos} blocked={blocked} gpu={gpu_count} decoded_errors={errors} skipped={skipped} idr=14700");
    }
    #[test]
    fn lost_hevc_reference_recovers_at_next_idr_without_showing_damage() {
        let Some(data) = reference_loss_fixture() else {
            eprintln!("SKIP: ffmpeg CLI no disponible");
            return;
        };
        let aus = split_aus(&data);
        assert_eq!(aus.len(), 30);
        assert!(nals(aus[10]).any(|(_, k, _)| k == 32));
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        // An unsuccessful parallel probe must not reset valid references.
        dec.off_hw();
        assert!(dec.decode_latest(aus[0], None).is_some());
        dec.startup = simulated_probe(Arc::new(std::sync::Mutex::new(GpuProbe {
            ready: Some(Err("driver".into())),
            ..Default::default()
        })));
        assert!(dec.decode_latest(aus[1], None).is_some());
        // An expired, otherwise usable candidate must preserve the CPU references too.
        dec.startup = simulated_probe(Arc::new(std::sync::Mutex::new(GpuProbe {
            started: Some(std::time::Instant::now() - std::time::Duration::from_secs(4)),
            ready: Some(Ok(HevcDecoder::open_decoder(false).unwrap())),
            ..Default::default()
        })));
        assert!(dec.decode_latest(aus[2], None).is_some());
        // Omitir POC 3 sin avisar al decoder, igual que una pérdida invisible al RX.
        for au in &aus[4..10] {
            assert!(dec.decode_latest(au, None).is_none());
        }
        assert!(stats.recovering.load(Ordering::Acquire));
        assert_eq!(stats.frames_decoded.load(Ordering::Relaxed), 3);
        assert!(dec.last_full_frame().is_none());
        let mut clean = HevcDecoder::new(Arc::new(VideoStats::default()));
        clean.off_hw();
        for au in &aus[10..20] {
            let frame = dec.decode_latest(au, None).unwrap();
            assert_eq!(frame.rgb, clean.decode_latest(au, None).unwrap().rgb);
        }
        assert!(!stats.recovering.load(Ordering::Acquire));
        dec.discontinuity();
        let skipped = stats.skipped_until_irap.load(Ordering::Relaxed);
        assert!(dec.decode_latest(aus[19], None).is_none());
        assert_eq!(
            stats.skipped_until_irap.load(Ordering::Relaxed),
            skipped + 1
        );
        assert!(dec.decode_latest(aus[20], None).is_some());
    }

    #[test]
    fn worker_rejects_pending_frames_and_photos_until_idr_after_reference_loss() {
        use crate::video::VideoWorker;
        use std::{sync::mpsc, time::Duration};

        // A sentinel after the last AU lets the test inspect the previous
        // publication, without racing the worker or assuming a decoding speed.
        struct TestDecoder(HevcDecoder, mpsc::Sender<()>);
        impl Decoder for TestDecoder {
            fn discontinuity(&mut self) {
                self.0.discontinuity();
            }

            fn decode_latest(
                &mut self,
                es: &[u8],
                size: Option<(u32, u32, bool)>,
            ) -> Option<RgbFrame> {
                if es[0] == 0xff {
                    self.1.send(()).unwrap();
                    return None;
                }
                self.0.decode_latest(es, size)
            }

            fn last_full_frame(&mut self) -> Option<RgbFrame> {
                self.0.last_full_frame()
            }
        }

        let Some(data) = reference_loss_fixture() else {
            eprintln!("SKIP: ffmpeg CLI no disponible");
            return;
        };
        let aus = split_aus(&data);
        assert_eq!(aus.len(), 30);
        assert!(nals(aus[10]).any(|(_, k, first)| first && matches!(k, 19 | 20)));
        let mut clean = HevcDecoder::new(Arc::new(VideoStats::default()));
        clean.off_hw();
        let reference: Vec<_> = aus[..20]
            .iter()
            .map(|au| clean.decode_latest(au, None).unwrap().rgb)
            .collect();
        let timeout = Duration::from_secs(5);
        // Keep the third picture pending in one run and consume every
        // picture in the other. Check both transport and decoder detection.
        for (explicit_gap, pending) in [(false, true), (true, true), (false, false), (true, false)]
        {
            let (tx, rx) = mpsc::channel();
            let worker = VideoWorker::new(
                move |stats| {
                    let mut dec = HevcDecoder::new(stats);
                    dec.off_hw();
                    Box::new(TestDecoder(dec, tx.clone()))
                },
                8,
            );
            let drain = || {
                worker.submit(vec![0xff]);
                rx.recv_timeout(timeout).unwrap();
            };
            worker.start();
            for (i, au) in aus[..20].iter().enumerate() {
                if i == 3 {
                    continue;
                }
                worker.submit_with_gap(au.to_vec(), explicit_gap && i == 4);
                drain();
                let lost = (4..10).contains(&i);
                assert_eq!(worker.stats.recovering.load(Ordering::Acquire), lost);
                if lost {
                    assert!(crate::sync::lock(&worker.frame_slot).is_none());
                    assert!(worker.take_recent_frame(timeout).is_none());
                    assert!(worker.request_photo(timeout).is_none());
                } else {
                    if pending && i < 3 {
                        assert!(crate::sync::lock(&worker.frame_slot).is_some());
                    } else {
                        assert_eq!(
                            worker.take_recent_frame(timeout).unwrap().0.rgb,
                            reference[i]
                        );
                    }
                    assert_eq!(worker.request_photo(timeout).unwrap().rgb, reference[i]);
                }
            }
            assert_eq!(worker.stats.frames_decoded.load(Ordering::Relaxed), 13);
            assert_eq!(
                worker.stats.skipped_until_irap.load(Ordering::Relaxed),
                if explicit_gap { 6 } else { 5 }
            );
            assert_eq!(
                worker.stats.frames_replaced.load(Ordering::Relaxed),
                if pending { 2 } else { 0 }
            );
            assert_eq!(worker.queue_drops.load(Ordering::Relaxed), 0);
            worker.stop();
        }
    }

    #[test]
    fn remux_never_replaces_a_file_that_appears_during_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("vuelo número 1.hevc");
        let dst = src.with_extension("mp4");
        std::fs::write(&src, b"recording").unwrap();
        let result = stage_remux(dst.clone(), |part| {
            assert!(!dst.exists());
            std::fs::write(part, b"new video").unwrap();
            std::fs::write(&dst, b"arrived from another device").unwrap();
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"arrived from another device");
        assert_eq!(std::fs::read(&src).unwrap(), b"recording");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn remux_retries_after_interruption_without_publishing_a_partial_movie() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("sample.hevc");
        let dst = src.with_extension("mp4");
        let abandoned = dir.path().join(".cometa-old.mp4.part");
        std::fs::write(&src, b"original").unwrap();
        std::fs::write(&abandoned, b"interrupted").unwrap();
        assert!(stage_remux(dst.clone(), |part| {
            std::fs::write(part, b"incomplete").unwrap();
            assert!(!dst.exists());
            Err("conversion failed".into())
        })
        .is_err());
        assert!(!dst.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        let published = stage_remux(dst.clone(), |part| {
            assert!(!dst.exists());
            std::fs::write(part, b"complete").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(dst, published);
        assert_eq!(std::fs::read(published).unwrap(), b"complete");
        assert_eq!(std::fs::read(abandoned).unwrap(), b"interrupted");
        assert_eq!(std::fs::read(src).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn manual_recovery_rejects_non_hevc_and_empty_recordings() {
        let dir = tempfile::tempdir().unwrap();
        for (name, data) in [
            ("empty.hevc", ""),
            ("not.hevc", "#EXTM3U\nlocal.ts\n"),
            ("empty.mp4", "test"),
        ] {
            let src = dir.path().join(name);
            std::fs::write(&src, data).unwrap();
            assert!(recover_hevc(&src).is_err());
            assert_eq!(std::fs::read_to_string(&src).unwrap(), data);
            assert!(!src.with_extension("recovered.mp4").exists());
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn remux_produces_playable_mp4() {
        let dir = tmp_dir("remux");
        let Some(path) = hevc_fixture(&dir, "rec.hevc") else {
            eprintln!("SKIP: ffmpeg CLI con libx265 no disponible");
            return;
        };
        let mp4 = remux_to_mp4(&path, 30).expect("remux");
        assert!(mp4.exists());
        assert!(path.exists(), "el .hevc se conserva");
        // Oráculo independiente: FFmpeg decodifica el .mp4 completo sin errores.
        let check = crate::proc::command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&mp4)
            .args(["-f", "null", "-"])
            .output()
            .expect("ffmpeg CLI");
        assert!(
            check.status.success(),
            "mp4 inválido: {}",
            String::from_utf8_lossy(&check.stderr)
        );
        assert!(mp4.metadata().unwrap().len() > 1000);
        let original = std::fs::read(&path).unwrap();
        let valid = std::fs::read(&mp4).unwrap();
        std::fs::write(&mp4, []).unwrap();
        let legacy = path.with_extension("mp4.part");
        std::fs::write(&legacy, b"unfinished").unwrap();
        let recovered = recover_hevc(&path).unwrap();
        assert_eq!(recovered, dir.join("rec.recovered.mp4"));
        assert_eq!(std::fs::read(&recovered).unwrap(), valid);
        assert!(recover_hevc(&path).is_err());
        assert_eq!(std::fs::read(&recovered).unwrap(), valid);
        assert_eq!(std::fs::read(path).unwrap(), original);
        assert_eq!(std::fs::read(legacy).unwrap(), b"unfinished");
        assert_eq!(mp4.metadata().unwrap().len(), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn garbage_does_not_panic_and_counts_errors() {
        let stats = Arc::new(VideoStats::default());
        let mut dec = HevcDecoder::new(stats.clone());
        // Bytes sin start codes: el decoder los traga o los rechaza, nunca pánico.
        let out = dec.decode_latest(&[0xAB; 512], None);
        assert!(out.is_none());
        let _ = dec.decode_latest(&[], None);
        assert!(dec.last_full_frame().is_none());
    }

    #[test]
    fn split_aus_groups_parameter_sets_with_first_slice() {
        fn nal(t: u8, first_slice: bool, body: &[u8]) -> Vec<u8> {
            let mut v = vec![0x00, 0x00, 0x00, 0x01, t << 1, 0x01];
            if t < 32 {
                v.push(if first_slice { 0x80 } else { 0x00 });
            }
            v.extend_from_slice(body);
            v
        }
        let mut es = nal(32, false, b"vps");
        es.extend_from_slice(&nal(33, false, b"sps"));
        es.extend_from_slice(&nal(34, false, b"pps"));
        es.extend_from_slice(&nal(19, true, b"idr"));
        es.extend_from_slice(&nal(1, false, b"slice2"));
        es.extend_from_slice(&nal(1, true, b"p1"));
        es.extend_from_slice(&nal(1, true, b"p2"));
        let aus = split_aus(&es);
        assert_eq!(aus.len(), 3, "VPS+SPS+PPS+IDR(2 slices) | P1 | P2");
        assert_eq!(
            split_aus(b"sin start codes"),
            vec![b"sin start codes".as_slice()]
        );
        let solo_ps = nal(32, false, b"vps");
        assert_eq!(split_aus(&solo_ps).len(), 1);
    }

    #[test]
    fn convert_check_reports_timings() {
        let s = video_convert_check().unwrap();
        assert!(s.starts_with("rgb 1080p "), "s={s}");
        eprintln!("{s}");
    }

    #[test]
    fn hd_video_colors_are_exact_bt709_native_and_scaled() {
        // Port del oráculo matemático de test_video_decode.py:
        // 3 muestras YUV420P limited-range sin VUI en 1280x720 (HD -> BT.709):
        //   (32, 128, 128)  -> RGB (19, 19, 19)
        //   (224, 128, 128) -> RGB (242, 242, 242)
        //   (128, 90, 200)  -> RGB (255, 100, 50)
        // Con BT.601 por error la tercera daría (229, 105, 61) (desvío de 26 niveles en R).
        let dir = tmp_dir("bt709");
        let yuv_cases = [
            ((32u8, 128u8, 128u8), [19i32, 19, 19]),
            ((224u8, 128u8, 128u8), [242i32, 242, 242]),
            ((128u8, 90u8, 200u8), [255i32, 100, 50]),
        ];
        let w = 1280usize;
        let h = 720usize;
        let raw_yuv_path = dir.join("patches.yuv");
        let hevc_path = dir.join("patches.hevc");
        let mut raw = Vec::with_capacity(yuv_cases.len() * w * h * 3 / 2);
        for &((y, u, v), _) in &yuv_cases {
            raw.extend(std::iter::repeat_n(y, w * h));
            raw.extend(std::iter::repeat_n(u, (w / 2) * (h / 2)));
            raw.extend(std::iter::repeat_n(v, (w / 2) * (h / 2)));
        }
        std::fs::write(&raw_yuv_path, &raw).unwrap();
        let status = crate::proc::command("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-s",
                "1280x720",
                "-r",
                "30",
                "-i",
            ])
            .arg(&raw_yuv_path)
            .args([
                "-c:v",
                "libx265",
                "-x265-params",
                "lossless=1:keyint=1:log-level=none",
                "-f",
                "hevc",
                "-y",
            ])
            .arg(&hevc_path)
            .status();
        let Ok(st) = status else {
            eprintln!("SKIP: ffmpeg CLI no disponible");
            return;
        };
        if !st.success() {
            eprintln!("SKIP: libx265 lossless no disponible");
            return;
        }
        let es = std::fs::read(&hevc_path).unwrap();
        let aus = split_aus(&es);
        assert_eq!(aus.len(), 3, "esperadas 3 AUs lossless");
        for target in [None, Some((640u32, 360u32, false))] {
            let stats = Arc::new(VideoStats::default());
            let mut dec = HevcDecoder::new(stats);
            for (idx, (&(_, expected), au)) in yuv_cases.iter().zip(aus.iter()).enumerate() {
                let frame = dec
                    .decode_latest(au, target)
                    .unwrap_or_else(|| panic!("AU {idx} no decodificada"));
                let cx = (frame.width / 2) as usize;
                let cy = (frame.height / 2) as usize;
                let off = (cy * frame.width as usize + cx) * 3;
                let got = [
                    frame.rgb[off] as i32,
                    frame.rgb[off + 1] as i32,
                    frame.rgb[off + 2] as i32,
                ];
                for c in 0..3 {
                    assert!(
                        (got[c] - expected[c]).abs() <= 1,
                        "target={target:?} caso #{idx} canal {c}: got={got:?} != expected={expected:?}"
                    );
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn remux_broken_hevc_leaves_no_partial_mp4() {
        let dir = tmp_dir("remux-bad");
        let bad = dir.join("broken.hevc");
        std::fs::write(&bad, b"basura que no es HEVC").unwrap();
        assert!(remux_to_mp4(&bad, 30).is_err());
        assert!(!bad.with_extension("mp4").exists());
        assert!(!dir.join("broken.mp4.part").exists());
        assert!(bad.exists(), "el .hevc original nunca se borra");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn remux_concatenated_reconnect_hevc_preserves_both_segments() {
        let dir = tmp_dir("remux-concat");
        let Some(seg) = hevc_fixture(&dir, "seg.hevc") else {
            eprintln!("SKIP: ffmpeg CLI con libx265 no disponible");
            return;
        };
        let bytes = std::fs::read(&seg).unwrap();
        let joined = dir.join("joined.hevc");
        let mut two = bytes.clone();
        two.extend_from_slice(&bytes);
        std::fs::write(&joined, &two).unwrap();
        let mp4 = remux_to_mp4(&joined, 30).expect("remux concatenado");
        let probe = crate::proc::command("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames",
                "-of",
                "default=nw=1:nk=1",
            ])
            .arg(&mp4)
            .output();
        if let Ok(out) = probe {
            if out.status.success() {
                let frames: u32 = String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .parse()
                    .unwrap_or(0);
                assert!(
                    frames >= 55,
                    "esperados ~60 frames concatenados, leídos {frames}"
                );
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
