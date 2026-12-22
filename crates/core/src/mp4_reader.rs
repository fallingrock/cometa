//! Lector sincronizado de grabaciones MP4/HEVC + telemetría CSV para el reproductor
//! de misiones (Fase 4). Sin ffmpeg devuelve metadatos y telemetría interpolada;
//! con la feature `ffmpeg` decodifica fotogramas RGB al instante pedido.

use crate::replay::{load_csv, ReplayData, ReplaySample};
use std::path::{Path, PathBuf};

/// Bound the timestamps and metadata kept for one selected recording.
pub const MAX_TIMELINE_ROWS: usize = 500_000;

/// Fotograma RGB decodificado listo para subir a textura egui.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub time_s: f64,
}

/// A replay frame becomes a shareable `RgbFrame` by moving its pixels, not copying them.
impl From<VideoFrame> for crate::video::RgbFrame {
    fn from(frame: VideoFrame) -> Self {
        Self {
            rgb: frame.rgb,
            width: frame.width,
            height: frame.height,
        }
    }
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

    /// Decodifica el fotograma presentado en `t_s` (en segundos).
    pub fn frame_at(&self, t_s: f64) -> Result<VideoFrame, String> {
        let path = self
            .video_path
            .as_deref()
            .ok_or_else(|| "Esta misión no tiene vídeo grabado".to_string())?;
        decode_frame_at(path, t_s)
    }
}

#[cfg(feature = "ffmpeg")]
mod decoder;
#[cfg(feature = "ffmpeg")]
pub use decoder::{indexed_video_pts_s, last_video_pts_s, probe_duration_s, VideoReader};

#[cfg(not(feature = "ffmpeg"))]
pub fn indexed_video_pts_s(_path: &Path) -> Vec<f64> {
    Vec::new()
}

#[cfg(not(feature = "ffmpeg"))]
pub fn last_video_pts_s(_path: &Path) -> Option<f64> {
    None
}

#[cfg(not(feature = "ffmpeg"))]
pub fn probe_duration_s(_path: &Path) -> Option<f64> {
    None
}

#[cfg(feature = "ffmpeg")]
fn decode_frame_at(path: &Path, time_s: f64) -> Result<VideoFrame, String> {
    VideoReader::open(path)?.frame_at(time_s)
}

#[cfg(not(feature = "ffmpeg"))]
fn decode_frame_at(_path: &Path, _t_s: f64) -> Result<VideoFrame, String> {
    Err("Compilado sin FFmpeg: solo telemetría disponible".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_frame_becomes_a_shareable_frame_without_copying() {
        let frame = VideoFrame {
            width: 2,
            height: 1,
            rgb: vec![1, 2, 3, 4, 5, 6],
            time_s: 0.5,
        };
        let pixels = frame.rgb.as_ptr();
        let shared = std::sync::Arc::new(crate::video::RgbFrame::from(frame));
        assert_eq!(shared.rgb.as_ptr(), pixels);
        assert_eq!((shared.width, shared.height), (2, 1));
    }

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
