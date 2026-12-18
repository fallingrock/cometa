//! Apertura de una entrada AVDevice con cancelación cooperativa y cierre por RAII.

use ffmpeg::format::context::Input;
use ffmpeg::{ffi, Dictionary, Error, Format};
use ffmpeg_next as ffmpeg;
use std::ffi::{c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Device open/probe budget. AVFoundation enumeration runs before open
// (~1 s), so 3 s here keeps the total no-signal wait within 4 s.
const OPEN_TIMEOUT: Duration = Duration::from_secs(3);

struct Control {
    stop: Arc<AtomicBool>,
    started: Instant,
    opening: AtomicBool,
}

impl Control {
    fn check(&self, now: Instant) -> Result<(), Error> {
        if self.stop.load(Ordering::Acquire) {
            return Err(Error::Exit);
        }
        if self.opening.load(Ordering::Acquire)
            && now.saturating_duration_since(self.started) >= OPEN_TIMEOUT
        {
            return Err(Error::Other {
                errno: ffmpeg::error::ETIMEDOUT,
            });
        }
        Ok(())
    }
}

unsafe extern "C" fn interrupted(opaque: *mut c_void) -> c_int {
    // SAFETY: el guard del contexto retiene el Arc hasta después de cerrar
    // la entrada. Incluso si dos hilos consultan a la vez, solo leen &Control.
    let Some(control) = (unsafe { opaque.cast::<Control>().as_ref() }) else {
        return 1;
    };
    c_int::from(control.check(Instant::now()).is_err())
}

pub(super) fn open(
    url: &str,
    device: &Format,
    opts: Dictionary<'_>,
    stop: &Arc<AtomicBool>,
    force_mjpeg: bool,
) -> Result<Input, Error> {
    let started = Instant::now();
    open_with_probe(url, device, opts, stop, force_mjpeg, |input| {
        // Con NONBLOCK, find_stream_info reintenta EAGAIN sin dormir. Esperar
        // aquí el primer paquete con pausas evita quemar un núcleo sin señal.
        if is_dshow(device) {
            let waited = wait_first_packet(input, stop, started);
            if waited < 0 {
                return waited;
            }
        }
        // SAFETY: la entrada ya está abierta y pertenece a este hilo.
        unsafe { ffi::avformat_find_stream_info(input.as_mut_ptr(), std::ptr::null_mut()) }
    })
}

fn is_dshow(device: &Format) -> bool {
    device
        .name()
        .split(',')
        .any(|alias| alias.trim().eq_ignore_ascii_case("dshow"))
}

/// Espera el primer paquete durmiendo 2 ms en EAGAIN. Devuelve 0 o un código
/// de error negativo (parada o ETIMEDOUT al agotar OPEN_TIMEOUT desde `started`,
/// el inicio de la apertura: dshow no consulta la interrupción al leer).
fn wait_first_packet(input: &mut Input, stop: &AtomicBool, started: Instant) -> c_int {
    loop {
        if stop.load(Ordering::Acquire) {
            return Error::Exit.into();
        }
        if started.elapsed() >= OPEN_TIMEOUT {
            return Error::Other {
                errno: ffmpeg::error::ETIMEDOUT,
            }
            .into();
        }
        match ffmpeg::Packet::empty().read(input) {
            Ok(()) => return 0,
            Err(Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return e.into(),
        }
    }
}

fn open_with_probe(
    url: &str,
    device: &Format,
    opts: Dictionary<'_>,
    stop: &Arc<AtomicBool>,
    force_mjpeg: bool,
    probe: impl FnOnce(&mut Input) -> c_int,
) -> Result<Input, Error> {
    if stop.load(Ordering::Acquire) {
        return Err(Error::Exit);
    }
    let Format::Input(format) = device else {
        return Err(Error::DemuxerNotFound);
    };
    let url = CString::new(url).map_err(|_| Error::InvalidData)?;
    let control = Arc::new(Control {
        stop: Arc::clone(stop),
        started: Instant::now(),
        opening: AtomicBool::new(true),
    });
    // ffmpeg-next conserva el guard en el destructor de Input. Usamos solo
    // ese dueño, no su trampolín FnMut, que toma &mut en cada llamada de C.
    let keep_alive = Arc::clone(&control);
    let guard =
        ffmpeg::util::interrupt::new(Box::new(move || keep_alive.check(Instant::now()).is_err()))
            .guard;
    // SAFETY: el formato es el del dispositivo seleccionado. FFmpeg libera
    // el contexto si falla open_input y devuelve las opciones sin consumir.
    // Tras el éxito, Input asume el cierre ANTES de cualquier fallo de sondeo.
    let mut input = unsafe {
        let mut ctx = ffi::avformat_alloc_context();
        if ctx.is_null() {
            return Err(Error::Other {
                errno: ffmpeg::error::ENOMEM,
            });
        }
        (*ctx).flags |= ffi::AVFMT_FLAG_NONBLOCK;
        #[cfg(windows)]
        if force_mjpeg && is_dshow(device) {
            // DirectShow: ask for compressed MJPEG instead of raw YUYV over USB 2.0.
            // dshow then rejects every non-MJPEG mode, so the caller retries
            // without it for raw-only devices.
            (*ctx).video_codec_id = ffi::AVCodecID::AV_CODEC_ID_MJPEG;
        }
        #[cfg(not(windows))]
        let _ = force_mjpeg;
        (*ctx).interrupt_callback = ffi::AVIOInterruptCB {
            callback: Some(interrupted),
            opaque: Arc::as_ptr(&control).cast_mut().cast(),
        };
        let mut options = opts.disown();
        let result =
            ffi::avformat_open_input(&mut ctx, url.as_ptr(), format.as_ptr(), &mut options);
        let unused = Dictionary::own(options);
        if result < 0 {
            control.check(Instant::now())?;
            return Err(Error::from(result));
        }
        let input = Input::wrap_with_interrupt(ctx, guard);
        // Una biblioteca anterior a la herramienta que enumeró las cámaras
        // puede ignorar el UID. Cerrar antes de sondear una entrada distinta.
        if unused.get("video_device_id").is_some() {
            return Err(Error::OptionNotFound);
        }
        input
    };
    control.check(Instant::now())?;
    let result = probe(&mut input);
    // Hay demuxers que devuelven éxito parcial aunque se haya interrumpido.
    control.check(Instant::now())?;
    if result < 0 {
        return Err(Error::from(result));
    }
    // El bucle de lectura vigila el tiempo sin imágenes. Tras abrir, mantener
    // activo solo el aviso de parada, sin cortar el vídeo a los cuatro segundos.
    control.opening.store(false, Ordering::Release);
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_video() -> (tempfile::TempPath, Format, Dictionary<'static>) {
        crate::decode::init_ffmpeg_public();
        let path = tempfile::NamedTempFile::new().unwrap().into_temp_path();
        std::fs::write(&path, [73u8; 4 * 4 * 3 * 2]).unwrap();
        // SAFETY: descriptor estático de libavformat, solo para lectura.
        let format = unsafe {
            let ptr = ffi::av_find_input_format(c"rawvideo".as_ptr());
            assert!(!ptr.is_null());
            Format::Input(ffmpeg::format::Input::wrap(ptr.cast_mut()))
        };
        let mut opts = Dictionary::new();
        opts.set("video_size", "4x4");
        opts.set("pixel_format", "rgb24");
        opts.set("framerate", "30");
        opts.set("probesize", "32");
        (path, format, opts)
    }

    #[test]
    fn timeout_is_only_for_open_and_probe() {
        let control = Control {
            stop: Arc::new(AtomicBool::new(false)),
            started: Instant::now(),
            opening: AtomicBool::new(true),
        };
        let limit = control.started + OPEN_TIMEOUT;
        assert_eq!(control.check(limit - Duration::from_millis(1)), Ok(()));
        assert_eq!(
            control.check(limit),
            Err(Error::Other {
                errno: ffmpeg::error::ETIMEDOUT
            })
        );
        control.opening.store(false, Ordering::Release);
        assert_eq!(control.check(limit), Ok(()));
        control.stop.store(true, Ordering::Release);
        assert_eq!(control.check(limit), Err(Error::Exit));
    }

    #[test]
    fn failed_open_releases_callback() {
        let (path, format, opts) = raw_video();
        let stop = Arc::new(AtomicBool::new(false));
        let absent = path.join("absent");
        assert!(open(absent.to_str().unwrap(), &format, opts, &stop, false).is_err());
        assert_eq!(Arc::strong_count(&stop), 1);
    }

    #[test]
    fn ignored_video_device_id_closes_before_probe() {
        let (path, format, mut opts) = raw_video();
        opts.set("video_device_id", "uid:synthetic");
        let stop = Arc::new(AtomicBool::new(false));
        let result = open_with_probe(path.to_str().unwrap(), &format, opts, &stop, false, |_| {
            panic!("rawvideo no admite elegir cámara por UID")
        });
        assert!(matches!(result, Err(Error::OptionNotFound)));
        assert_eq!(Arc::strong_count(&stop), 1);
    }

    #[test]
    fn wait_first_packet_returns_on_data_and_honours_stop() {
        let (path, format, opts) = raw_video();
        let stop = Arc::new(AtomicBool::new(false));
        let mut seen = None;
        let result = open_with_probe(
            path.to_str().unwrap(),
            &format,
            opts,
            &stop,
            false,
            |input| {
                seen = Some(wait_first_packet(input, &stop, Instant::now()));
                0
            },
        );
        assert!(result.is_ok());
        assert_eq!(seen, Some(0));
        let mut input = open(path.to_str().unwrap(), &format, raw_video().2, &stop, false).unwrap();
        stop.store(true, Ordering::Release);
        assert_eq!(
            wait_first_packet(&mut input, &stop, Instant::now()),
            c_int::from(Error::Exit)
        );
    }

    #[test]
    fn failed_probe_closes_input_and_releases_callback() {
        let (path, format, opts) = raw_video();
        let stop = Arc::new(AtomicBool::new(false));
        let mut owner = None;
        let result = open_with_probe(
            path.to_str().unwrap(),
            &format,
            opts,
            &stop,
            false,
            |input| {
                // SAFETY: referencia débil al destructor real, sin impedir el cierre.
                owner = Some(Arc::downgrade(&unsafe { input.destructor() }));
                Error::InvalidData.into()
            },
        );
        assert!(matches!(result, Err(Error::InvalidData)));
        assert!(owner.unwrap().upgrade().is_none());
        assert_eq!(Arc::strong_count(&stop), 1);
    }

    #[test]
    fn cancellation_before_open_and_during_probe() {
        let (path, format, opts) = raw_video();
        let stop = Arc::new(AtomicBool::new(true));
        assert!(matches!(
            open("bad\0url", &format, Dictionary::new(), &stop, false),
            Err(Error::Exit)
        ));
        stop.store(false, Ordering::Release);
        assert!(matches!(
            open("bad\0url", &format, Dictionary::new(), &stop, false),
            Err(Error::InvalidData)
        ));
        let result = open_with_probe(path.to_str().unwrap(), &format, opts, &stop, false, |_| {
            stop.store(true, Ordering::Release);
            0
        });
        assert!(matches!(result, Err(Error::Exit)));
        assert_eq!(Arc::strong_count(&stop), 1);
    }

    #[test]
    fn synthetic_input_decodes_and_remains_interruptible() {
        let (path, format, opts) = raw_video();
        let stop = Arc::new(AtomicBool::new(false));
        let mut input = open(path.to_str().unwrap(), &format, opts, &stop, false).unwrap();
        // SAFETY: el contexto sigue vivo y el callback se consulta dentro de su vida.
        let callback = unsafe {
            let ctx = &*input.as_ptr();
            assert_ne!(ctx.flags & ffi::AVFMT_FLAG_NONBLOCK, 0);
            ctx.interrupt_callback
        };
        let cancelled = || unsafe { callback.callback.unwrap()(callback.opaque) };
        assert_eq!(cancelled(), 0);
        let stream = input.streams().best(ffmpeg::media::Type::Video).unwrap();
        let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .unwrap()
            .decoder()
            .video()
            .unwrap();
        let mut packet = ffmpeg::Packet::empty();
        packet.read(&mut input).unwrap();
        decoder.send_packet(&packet).unwrap();
        let mut frame = ffmpeg::frame::Video::empty();
        decoder.receive_frame(&mut frame).unwrap();
        assert_eq!((frame.width(), frame.height()), (4, 4));
        assert_eq!(&frame.data(0)[..12], &[73; 12]);
        stop.store(true, Ordering::Release);
        assert_eq!(cancelled(), 1);
        drop(input);
        assert_eq!(Arc::strong_count(&stop), 1);
    }
}
