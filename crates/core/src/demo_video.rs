//! Vídeo de demostración: reproduce un fichero (o un patrón si no hay) en el
//! mismo `frame_slot` que el vídeo real.
//!
//! Para qué sirve: comprobar de verdad que la app funciona —HUD, detección,
//! avistamientos, grabación— sin dron, con imagen que se mueve y no un degradado
//! sintético. El vídeo se lee con ffmpeg y se reproduce en bucle.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::video::VideoWorker;

/// El reloj sigue los frames entregados, no el reloj de la interfaz.
struct Playback {
    position: AtomicU64,
    jump: AtomicU64,
    paused: AtomicBool,
    fallback: AtomicBool,
}

const CONTINUE: u64 = u64::MAX;

/// Estado de la demo de vídeo.
pub struct DemoVideo {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    pub path: String,
    playback: Arc<Playback>,
}

impl DemoVideo {
    /// Arranca la reproducción en bucle de `path` hacia `worker`.
    ///
    /// Sin fichero (o si ffmpeg no puede abrirlo) se cae al patrón sintético:
    /// la demo nunca deja la pantalla en negro.
    pub fn start(path: String, worker: Arc<VideoWorker>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let playback = Arc::new(Playback {
            position: AtomicU64::new(0),
            jump: AtomicU64::new(CONTINUE),
            paused: AtomicBool::new(false),
            fallback: AtomicBool::new(false),
        });
        let clock = playback.clone();
        let s = stop.clone();
        let p = path.clone();
        let handle = std::thread::Builder::new()
            .name("cometa-demo-video".into())
            .spawn(move || engine::play(p, worker, s, clock))
            .ok();
        Self {
            stop,
            handle,
            path,
            playback,
        }
    }

    pub fn seconds(&self) -> f64 {
        self.playback.position.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn seek(&self, ms: u64) {
        self.playback.jump.store(ms, Ordering::Release);
        self.playback.paused.store(false, Ordering::Release);
    }

    pub fn paused(&self) -> bool {
        self.playback.paused.load(Ordering::Acquire)
    }
    pub fn pause(&self, value: bool) {
        self.playback.paused.store(value, Ordering::Release);
    }
    pub fn fallback(&self) -> bool {
        self.playback.fallback.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for DemoVideo {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(feature = "ffmpeg")]
mod engine {
    use super::*;
    use ffmpeg_next as ffmpeg;
    use std::time::Instant;

    pub(super) fn play(
        path: String,
        worker: Arc<VideoWorker>,
        stop: Arc<AtomicBool>,
        clock: Arc<Playback>,
    ) {
        // Bucle: al acabar el vídeo se vuelve a empezar. Es una demo.
        while !stop.load(Ordering::SeqCst) {
            if path.is_empty() || !std::path::Path::new(&path).is_file() {
                clock.fallback.store(true, Ordering::Release);
                synthetic(&worker, &stop);
                continue;
            }
            if !play_once(&path, &worker, &stop, &clock) {
                // No se pudo abrir/decodificar: patrón para no dejar negro.
                clock.fallback.store(true, Ordering::Release);
                synthetic(&worker, &stop);
            }
        }
    }

    /// Reproduce el fichero una vez. Devuelve false si no pudo.
    fn play_once(
        path: &str,
        worker: &Arc<VideoWorker>,
        stop: &Arc<AtomicBool>,
        clock: &Playback,
    ) -> bool {
        crate::decode::init_ffmpeg_public();
        let Ok(mut ictx) = ffmpeg::format::input(&path) else {
            return false;
        };
        let Some(stream) = ictx.streams().best(ffmpeg::media::Type::Video) else {
            return false;
        };
        let index = stream.index();
        let params = stream.parameters();
        // Tiempo real del fichero, para no reproducirlo a toda velocidad.
        let tb = stream.time_base();
        let Ok(mut decoder) = ffmpeg::codec::context::Context::from_parameters(params)
            .and_then(|c| c.decoder().open_as(stream.parameters().id()))
            .and_then(|d| d.video())
        else {
            return false;
        };
        let mut scaler: Option<ffmpeg::software::scaling::Context> = None;
        let mut t0: Option<Instant> = None;
        let mut pts0: Option<f64> = None;

        let jump = clock.jump.swap(CONTINUE, Ordering::AcqRel);
        if jump != CONTINUE && jump > 0 {
            let at = jump.saturating_mul(1000).min(i64::MAX as u64) as i64;
            let _ = ictx.seek(at, ..at);
        }
        let mut delivered = false;
        for (s, packet) in ictx.packets() {
            if stop.load(Ordering::SeqCst) {
                return true;
            }
            if s.index() != index {
                continue;
            }

            if decoder.send_packet(&packet).is_err() {
                continue;
            }
            let mut frame = ffmpeg::frame::Video::empty();
            while decoder.receive_frame(&mut frame).is_ok() {
                let pts = frame
                    .timestamp()
                    .or_else(|| frame.pts())
                    .or_else(|| packet.pts())
                    .unwrap_or(0) as f64
                    * f64::from(tb);
                if jump != CONTINUE && pts * 1000.0 + 1.0 < jump as f64 {
                    continue;
                }
                let (tw, th) = demo_size(frame.width(), frame.height());
                if scaler.as_ref().is_none_or(|sc| {
                    let i = sc.input();
                    i.width != frame.width()
                        || i.height != frame.height()
                        || i.format != frame.format()
                }) {
                    scaler = ffmpeg::software::scaling::Context::get(
                        frame.format(),
                        frame.width(),
                        frame.height(),
                        ffmpeg::format::Pixel::RGB24,
                        tw,
                        th,
                        ffmpeg::software::scaling::Flags::FAST_BILINEAR,
                    )
                    .ok();
                }
                let Some(sc) = scaler.as_mut() else { continue };
                let mut rgb = ffmpeg::frame::Video::empty();
                if sc.run(&frame, &mut rgb).is_err() {
                    continue;
                }
                // Ritmo de reproducción: si el frame va por delante del reloj,
                // se espera, para que la demo dure lo que el vídeo.
                let base = t0.get_or_insert_with(Instant::now);
                let p0 = *pts0.get_or_insert(pts);
                let goal = Duration::from_secs_f64((pts - p0).clamp(0.0, 86400.0));
                while base.elapsed() < goal || clock.paused.load(Ordering::Acquire) {
                    if stop.load(Ordering::Acquire)
                        || clock.jump.load(Ordering::Acquire) != CONTINUE
                    {
                        return true;
                    }
                    if clock.paused.load(Ordering::Acquire) {
                        let paused = Instant::now();
                        std::thread::sleep(Duration::from_millis(12));
                        *base += paused.elapsed();
                    } else {
                        std::thread::sleep(
                            goal.saturating_sub(base.elapsed())
                                .min(Duration::from_millis(8)),
                        );
                    }
                }
                if clock.jump.load(Ordering::Acquire) != CONTINUE {
                    return true;
                }
                let Some(data) = crate::video::packed_rgb(&rgb) else {
                    continue;
                };
                delivered = true;
                clock
                    .position
                    .store((pts.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
                *crate::sync::lock(&worker.frame_slot) = Some(crate::video::RgbFrame {
                    rgb: data.into(),
                    width: rgb.width(),
                    height: rgb.height(),
                });
            }
        }
        delivered
    }

    /// Patrón animado cuando no hay vídeo: bandas que se desplazan.
    fn synthetic(worker: &Arc<VideoWorker>, stop: &Arc<AtomicBool>) {
        let mut t = 0.0f64;
        while !stop.load(Ordering::SeqCst) {
            let (w, h) = (640u32, 360u32);
            let mut rgb = vec![0u8; (w * h * 3) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 3) as usize;
                    let phase = (x as f64 * 0.02 + t).sin() * 0.5 + 0.5;
                    rgb[i] = (phase * 200.0) as u8 + 40;
                    rgb[i + 1] = ((y as f64 / h as f64) * 160.0) as u8 + 60;
                    rgb[i + 2] = 90;
                }
            }
            *crate::sync::lock(&worker.frame_slot) = Some(crate::video::RgbFrame {
                rgb: rgb.into(),
                width: w,
                height: h,
            });
            t += 0.06;
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

#[cfg(not(feature = "ffmpeg"))]
mod engine {
    use super::*;

    /// Sin ffmpeg no hay decodificador: patrón simple, para que la demo siga
    /// sirviendo de banco de pruebas de la interfaz.
    pub(super) fn play(
        _path: String,
        worker: Arc<VideoWorker>,
        stop: Arc<AtomicBool>,
        clock: Arc<Playback>,
    ) {
        clock.fallback.store(true, Ordering::Release);
        while !stop.load(Ordering::SeqCst) {
            *crate::sync::lock(&worker.frame_slot) = Some(crate::demo::gradient_frame(640, 360));
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_demo_without_file_still_paints() {
        // Sin fichero no puede quedarse en negro: el motor sintético escribe.
        let worker = Arc::new(VideoWorker::new(
            |stats| Box::new(crate::video::NullDecoder { stats }),
            4,
        ));
        let mut d = DemoVideo::start(String::new(), worker.clone());
        std::thread::sleep(Duration::from_millis(150));
        let hay = worker.frame_slot.lock().unwrap().is_some();
        d.stop();
        assert!(hay, "la demo sin vídeo debe pintar algo");
    }
}

/// A chosen 4K clip would copy 25 MB per frame through texture, vision and photo:
/// wider than the Legion's 1920 px screen, it is scaled down (even sizes for YUV).
#[cfg(any(test, feature = "ffmpeg"))]
fn demo_size(w: u32, h: u32) -> (u32, u32) {
    const MAX_W: u32 = 1920;
    if w <= MAX_W {
        return (w, h);
    }
    let th = (u64::from(h) * u64::from(MAX_W) / u64::from(w)) as u32;
    (MAX_W, th.max(2) & !1)
}

#[cfg(test)]
mod size_tests {
    #[test]
    fn big_clips_scale_to_the_screen_width() {
        assert_eq!(super::demo_size(960, 540), (960, 540));
        assert_eq!(super::demo_size(3840, 2160), (1920, 1080));
        assert_eq!(super::demo_size(4096, 2161), (1920, 1012));
    }
}
