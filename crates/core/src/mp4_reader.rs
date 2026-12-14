//! Lector sincronizado de grabaciones MP4/HEVC + telemetría CSV para el reproductor
//! de misiones (Fase 4). Sin ffmpeg devuelve metadatos y telemetría interpolada;
//! con la feature `ffmpeg` decodifica fotogramas RGB al instante pedido.

use crate::replay::{load_csv, ReplayData, ReplaySample};
use std::path::{Path, PathBuf};

/// Fotograma RGB decodificado listo para subir a textura egui.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub time_s: f64,
}

/// Estado del reproductor sincronizado (vídeo opcional + CSV opcional).
#[derive(Debug, Clone, Default)]
pub struct MediaSession {
    pub video_path: Option<PathBuf>,
    pub replay: Option<ReplayData>,
    pub duration_s: f64,
}

impl MediaSession {
    pub fn open(video_path: Option<&Path>, csv_path: Option<&Path>) -> Self {
        let replay = csv_path.map(load_csv).filter(|r| !r.is_empty());
        let replay_dur = replay
            .as_ref()
            .map_or(0., |r| crate::replay::duration(&r.samples));
        let video_dur = video_path.and_then(probe_duration_s).unwrap_or(0.0);
        Self {
            video_path: video_path.map(Path::to_path_buf),
            replay,
            duration_s: replay_dur.max(video_dur),
        }
    }

    pub fn sample_at(&self, t_s: f64) -> Option<ReplaySample> {
        self.replay.as_ref()?.sample_at(t_s)
    }

    /// Decodifica el fotograma más cercano a `t_s` (en segundos).
    pub fn frame_at(&self, t_s: f64) -> Result<VideoFrame, String> {
        let path = self
            .video_path
            .as_deref()
            .ok_or_else(|| "Esta misión no tiene vídeo grabado".to_string())?;
        decode_frame_at(path, t_s)
    }
}

#[cfg(feature = "ffmpeg")]
fn probe_duration_s(path: &Path) -> Option<f64> {
    let _ = ffmpeg_next::init();
    let ictx = ffmpeg_next::format::input(path).ok()?;
    let dur = ictx.duration();
    if dur > 0 {
        Some(dur as f64 / f64::from(ffmpeg_next::ffi::AV_TIME_BASE))
    } else {
        None
    }
}

#[cfg(not(feature = "ffmpeg"))]
fn probe_duration_s(_path: &Path) -> Option<f64> {
    None
}

#[cfg(feature = "ffmpeg")]
fn decode_frame_at(path: &Path, t_s: f64) -> Result<VideoFrame, String> {
    use ffmpeg_next as ff;
    let _ = ff::init();
    let mut ictx = ff::format::input(path).map_err(|e| format!("abrir vídeo: {e}"))?;
    let input = ictx
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| "El archivo no tiene pista de vídeo".to_string())?;
    let stream_idx = input.index();
    let time_base = input.time_base();
    let ctx = ff::codec::context::Context::from_parameters(input.parameters())
        .map_err(|e| format!("codec params: {e}"))?;
    let mut decoder = ctx.decoder().video().map_err(|e| format!("decoder: {e}"))?;

    if t_s > 0.05 {
        let ts = (t_s * f64::from(ff::ffi::AV_TIME_BASE)) as i64;
        let _ = ictx.seek(ts, ..ts);
    }

    let mut scaler = ff::software::scaling::Context::get(
        decoder.format(),
        decoder.width(),
        decoder.height(),
        ff::format::Pixel::RGB24,
        decoder.width().min(1280),
        ((decoder.height() as u64 * decoder.width().min(1280) as u64)
            / decoder.width().max(1) as u64)
            .max(1) as u32,
        ff::software::scaling::Flags::BILINEAR,
    )
    .map_err(|e| format!("scaler: {e}"))?;

    let mut frame = ff::util::frame::Video::empty();
    let mut rgb_frame = ff::util::frame::Video::empty();
    let mut last_good: Option<VideoFrame> = None;

    for (stream, packet) in ictx.packets() {
        if stream.index() != stream_idx {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut frame).is_ok() {
            let pts_s = frame
                .pts()
                .map(|p| {
                    p as f64 * f64::from(time_base.numerator())
                        / f64::from(time_base.denominator().max(1))
                })
                .unwrap_or(t_s);
            if scaler.run(&frame, &mut rgb_frame).is_ok() {
                let w = rgb_frame.width();
                let h = rgb_frame.height();
                let stride = rgb_frame.stride(0);
                let data = rgb_frame.data(0);
                let mut packed = Vec::with_capacity((w * h * 3) as usize);
                for row in 0..h as usize {
                    let start = row * stride;
                    packed.extend_from_slice(&data[start..start + (w as usize * 3)]);
                }
                let vf = VideoFrame {
                    width: w,
                    height: h,
                    rgb: packed,
                    time_s: pts_s,
                };
                if pts_s >= t_s - 0.04 {
                    return Ok(vf);
                }
                last_good = Some(vf);
            }
        }
    }
    last_good.ok_or_else(|| "No se pudo decodificar ningún fotograma".into())
}

#[cfg(not(feature = "ffmpeg"))]
fn decode_frame_at(_path: &Path, _t_s: f64) -> Result<VideoFrame, String> {
    Err("Compilado sin FFmpeg: solo telemetría disponible".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_oaks_clock_and_telemetry() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/oaks.csv");
        let s = MediaSession::open(None, Some(&path));
        assert_eq!(s.replay.as_ref().unwrap().samples.len(), 273);
        assert_eq!(s.duration_s, 272.);
        let sample = s.sample_at(194.).unwrap();
        assert_eq!(sample.link_age_ms, Some(74.));
        assert_eq!(sample.altitude, Some(26.8));
        assert_eq!(sample.battery, Some(74.));
    }

    #[test]
    fn empty_session_reports_zero_duration_and_error_on_frame() {
        let s = MediaSession::open(None, None);
        assert_eq!(s.duration_s, 0.0);
        assert!(s.sample_at(1.0).is_none());
        assert!(s.frame_at(0.0).is_err());
    }
}
