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
fn modes() -> impl Iterator<Item = Option<(u32, u32, &'static str)>> {
    WANTED_SIZES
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
/// Linux es `/dev/videoN` y en macOS el índice de avfoundation.
pub fn device_url(device: &str) -> String {
    if cfg!(windows) {
        format!("video={device}")
    } else {
        device.to_string()
    }
}

/// Hilo que lee la capturadora y publica cada frame en el worker.
pub struct CaptureSource {
    worker: Arc<VideoWorker>,
    stop: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    errors: Arc<AtomicU64>,
    last_error: Arc<std::sync::Mutex<String>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl CaptureSource {
    /// Abre el dispositivo y empieza a publicar en `worker`.
    pub fn start(device: String, worker: Arc<VideoWorker>) -> Result<Self, String> {
        if !AVAILABLE {
            return Err("esta build no incluye ffmpeg".into());
        }
        if device.trim().is_empty() || device.contains('\0') {
            return Err("nombre de capturadora no válido".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let errors = Arc::new(AtomicU64::new(0));
        let last_error = Arc::new(std::sync::Mutex::new(String::new()));
        let (s, f, e, le) = (
            stop.clone(),
            frames.clone(),
            errors.clone(),
            last_error.clone(),
        );
        #[cfg(feature = "ffmpeg")]
        let output = worker.clone();
        #[cfg(feature = "ffmpeg")]
        let handle = Some(
            std::thread::Builder::new()
                .name("cometa-capture".into())
                .spawn(move || engine::capture_loop(device, output, s, f, e, le))
                .map_err(|err| format!("no se pudo arrancar la captura: {err}"))?,
        );
        #[cfg(not(feature = "ffmpeg"))]
        {
            let _ = (device, worker, s, f, e, le);
            Err("esta build no incluye ffmpeg".into())
        }
        #[cfg(feature = "ffmpeg")]
        Ok(Self {
            worker,
            stop,
            frames,
            errors,
            last_error,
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

    pub fn stop(&mut self) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            self.worker.disconnect_capture();
        }
        // Algunos controladores bloquean incluso al enumerar formatos. El hilo
        // conserva la propiedad de su contexto y de un buzón exclusivo de la fuente.
        if let Some(h) = self.handle.take().filter(|h| h.is_finished()) {
            let _ = h.join();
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

    /// Lazo de captura: abre con la mejor resolución que negocie y publica.
    pub(super) fn capture_loop(
        device: String,
        worker: Arc<VideoWorker>,
        stop: Arc<AtomicBool>,
        frames: Arc<AtomicU64>,
        errors: Arc<AtomicU64>,
        last_error: Arc<std::sync::Mutex<String>>,
    ) {
        let url = device_url(&device);
        let fmt = input_format();
        while !stop.load(Ordering::SeqCst) {
            let result = open_device(fmt, &url, &stop).and_then(|(mut ictx, idx, mut decoder)| {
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
                        Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => {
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
                            crate::sync::lock(&last_error).clear();
                            frames.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                Ok(())
            });
            if let Err(e) = result {
                worker.disconnect_capture();
                *crate::sync::lock(&last_error) = e;
                errors.fetch_add(1, Ordering::Relaxed);
                for _ in 0..40 {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    type Opened = (
        ffmpeg::format::context::Input,
        usize,
        ffmpeg::decoder::Video,
    );

    /// Abre el dispositivo probando las resoluciones que interesan.
    fn open_device(fmt: &str, url: &str, stop: &AtomicBool) -> Result<Opened, String> {
        crate::decode::init_ffmpeg_public();
        // Sin registrar los dispositivos, avformat no conoce «dshow» ni «v4l2».
        ffmpeg::device::register_all();
        let Some(device) = video_device_by_name(fmt) else {
            return Err(format!(
                "ffmpeg no conoce el formato de entrada «{fmt}» (¿build sin avdevice?)"
            ));
        };
        let mut last = String::new();
        for mode in modes() {
            if stop.load(Ordering::SeqCst) {
                return Err("captura detenida".into());
            }
            let mut opts = ffmpeg::Dictionary::new();
            let profile = if let Some((w, h, fps)) = mode {
                opts.set("framerate", fps);
                opts.set("video_size", &format!("{w}x{h}"));
                format!("{w}x{h}@{fps}")
            } else {
                "auto".into()
            };
            opts.set("probesize", "32");
            opts.set("analyzeduration", "0");
            match ffmpeg::format::open_with(url, &device, opts) {
                Ok(ffmpeg::format::Context::Input(mut ictx)) => {
                    // SAFETY: el contexto es exclusivamente de este hilo y sigue
                    // vivo durante la lectura. DirectShow devuelve EAGAIN sin datos.
                    unsafe {
                        (*ictx.as_mut_ptr()).flags |= ffmpeg::ffi::AVFMT_FLAG_NONBLOCK;
                    }
                    let Some(stream) = ictx.streams().best(ffmpeg::media::Type::Video) else {
                        last = format!("{profile}: sin pista de vídeo");
                        continue;
                    };
                    let index = stream.index();
                    let params = stream.parameters();
                    match ffmpeg::codec::context::Context::from_parameters(params)
                        .and_then(|c| c.decoder().video())
                    {
                        Ok(dec) => return Ok((ictx, index, dec)),
                        Err(e) => last = format!("{profile}: decoder {e:?}"),
                    }
                }
                Ok(_) => last = "no es una entrada".into(),
                Err(e) => last = format!("{profile}: {e:?}"),
            }
        }
        Err(format!("no se pudo abrir «{url}» ({fmt}): {last}"))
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
            return ffmpeg_list(
                "avfoundation",
                &["-f", "avfoundation", "-list_devices", "true", "-i", ""],
                "AVFoundation video devices",
                "AVFoundation audio devices",
            );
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
                        id.clone()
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

    /// Ejecuta `ffmpeg <args>` y extrae los nombres entre comillas de la sección
    /// de vídeo de su stderr. El binario se puede forzar con `FFMPEG_BIN`.
    #[cfg(target_os = "macos")]
    fn ffmpeg_list(_fmt: &str, args: &[&str], start: &str, end: &str) -> Vec<(String, String)> {
        let bin = std::env::var_os("FFMPEG_BIN")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                let exe = std::env::current_exe().ok()?;
                let parent = exe.parent()?;
                let ffmpeg = parent.join("ffmpeg");
                (parent.ends_with("Contents/MacOS") && ffmpeg.is_file()).then_some(ffmpeg)
            })
            .unwrap_or_else(|| "ffmpeg".into());
        let Ok(out) = std::process::Command::new(bin).args(args).output() else {
            return Vec::new();
        };
        let text = String::from_utf8_lossy(&out.stderr);
        let mut devices = Vec::new();
        let mut in_video = false;
        for line in text.lines() {
            if line.contains(start) {
                in_video = true;
                continue;
            }
            if line.contains(end) {
                in_video = false;
            }
            if !in_video {
                continue;
            }
            // Dos formas: [N] Nombre  (mac) o  "Nombre"  (Windows).
            if let Some((idx, name)) = numbered(line) {
                devices.push((idx, name));
            } else if let Some(name) = quoted(line) {
                devices.push((name.clone(), name));
            }
        }
        devices
    }

    /// «[0] FaceTime HD Camera» → ("0", "FaceTime HD Camera").
    #[cfg(target_os = "macos")]
    fn numbered(line: &str) -> Option<(String, String)> {
        let open = line.rfind('[')?;
        let close = line[open..].find(']')?;
        let idx = line[open + 1..open + close].trim();
        if idx.parse::<u32>().is_err() {
            return None;
        }
        let name = line[open + close + 1..].trim();
        if name.is_empty() {
            return None;
        }
        Some((idx.to_string(), name.to_string()))
    }

    /// «"USB Video"» → Some("USB Video").
    #[cfg(target_os = "macos")]
    fn quoted(line: &str) -> Option<String> {
        let parts: Vec<&str> = line.split('"').collect();
        if parts.len() < 3 {
            return None;
        }
        let name = parts[1].trim();
        if name.is_empty() || name.starts_with('@') {
            return None;
        }
        Some(name.to_string())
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
        assert_eq!(modes().last(), Some(None));
        assert!(modes().any(|m| m == Some((1920, 1080, "60000/1001"))));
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
}
