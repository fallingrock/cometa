//! Seek only across discontinuities. Keep presentation timestamps and one
//! look-ahead frame so a pause always selects the image covering that time.
use super::VideoFrame;
use ffmpeg_next::{self as ff, codec, format, frame::Video, software::scaling, Packet};
use std::path::Path;

const BAD_FILE: &str = "No se puede leer esta grabación";
const NO_FRAME: &str = "Sin fotograma en este instante";
const EPS: f64 = 0.000_001;

struct Track {
    input: format::context::Input,
    stream: usize,
    scale: f64,
    origin: i64,
    duration: f64,
    frame_period: f64,
}
impl Track {
    fn seek(&mut self, time: f64) -> Result<(), String> {
        let ts = ((time + self.origin as f64 * self.scale) * f64::from(ff::ffi::AV_TIME_BASE))
            .floor() as i64;
        self.input.seek(ts, ..ts).map_err(|_| BAD_FILE)?;
        Ok(())
    }

    fn open(path: &Path) -> Result<Self, String> {
        crate::decode::init_ffmpeg_public();
        if path.to_str().is_none_or(|s| s.contains('\0'))
            || !path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            return Err(BAD_FILE.into());
        }
        let mut options = ff::Dictionary::new();
        // These are local MP4 recordings. Do not follow a playlist or contact a server.
        options.set("protocol_whitelist", "file");
        options.set("format_whitelist", "mov,mp4,m4a,3gp,3g2,mj2");
        let input = format::input_with_dictionary(path, options).map_err(|_| BAD_FILE)?;
        let video = input
            .streams()
            .best(ff::media::Type::Video)
            .ok_or(BAD_FILE)?;
        let stream = video.index();
        let scale = f64::from(video.time_base());
        let origin = match video.start_time() {
            ff::ffi::AV_NOPTS_VALUE => 0,
            t => t,
        };
        let duration = if video.duration() > 0 {
            video.duration() as f64 * scale
        } else if input.streams().best(ff::media::Type::Audio).is_none() {
            input.duration() as f64 / f64::from(ff::ffi::AV_TIME_BASE)
        } else {
            return Err(BAD_FILE.into());
        };
        if !scale.is_finite() || scale <= 0. || !duration.is_finite() || duration <= 0. {
            return Err(BAD_FILE.into());
        }
        let fps = f64::from(video.avg_frame_rate());
        let frame_period = if fps.is_finite() && fps > 0. {
            1. / fps
        } else {
            1. / 30.
        };
        Ok(Self {
            input,
            stream,
            scale,
            origin,
            duration,
            frame_period,
        })
    }
}

pub fn probe_duration_s(path: &Path) -> Option<f64> {
    Track::open(path).ok().map(|t| t.duration)
}

/// Confirm the last presentation timestamp, not the last packet in decode
/// order. Only used when opening a standalone clip with a candidate final
/// reading. Never decode the entire recording just to position the map.
pub fn last_video_pts_s(path: &Path) -> Option<f64> {
    let mut track = Track::open(path).ok()?;
    if track.duration > 1. {
        track.seek(track.duration.next_down()).ok()?;
    }
    let mut last: Option<i64> = None;
    for _ in 0..1024 {
        let mut packet = Packet::empty();
        match packet.read(&mut track.input) {
            Ok(()) if packet.stream() != track.stream => continue,
            Ok(()) if !packet.is_corrupt() => {
                let pts = packet.pts()?.checked_sub(track.origin)?;
                if (0.0..track.duration).contains(&(pts as f64 * track.scale)) {
                    last = Some(last.map_or(pts, |prev| prev.max(pts)));
                }
            }
            Err(ff::Error::Eof) => return Some(last? as f64 * track.scale),
            _ => return None,
        }
    }
    None
}

struct Timed {
    pts: f64,
    frame: Video,
}

/// Owned by a single playback worker. FFmpeg buffers never cross the UI boundary.
pub struct VideoReader {
    track: Track,
    decoder: codec::decoder::Video,
    scaler: Option<scaling::Context>,
    current: Option<Timed>,
    next: Option<Timed>,
    draining: bool,
}
impl VideoReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let track = Track::open(path)?;
        let stream = track.input.stream(track.stream).ok_or(BAD_FILE)?;
        let ctx =
            codec::context::Context::from_parameters(stream.parameters()).map_err(|_| BAD_FILE)?;
        let decoder = ctx.decoder().video().map_err(|_| BAD_FILE)?;
        Ok(Self {
            track,
            decoder,
            scaler: None,
            current: None,
            next: None,
            draining: false,
        })
    }

    fn seek(&mut self, time: f64) -> Result<(), String> {
        self.current = None;
        self.next = None;
        self.track.seek(time)?;
        self.decoder.flush();
        self.draining = false;
        Ok(())
    }

    fn read(&mut self) -> Result<Option<Timed>, String> {
        let mut frame = Video::empty();
        loop {
            match self.decoder.receive_frame(&mut frame) {
                Ok(()) => {
                    let pts = frame.timestamp().or_else(|| frame.pts()).ok_or(NO_FRAME)?;
                    let pts = pts.checked_sub(self.track.origin).ok_or(BAD_FILE)? as f64
                        * self.track.scale;
                    if frame.is_corrupt() {
                        return Err(BAD_FILE.into());
                    }
                    return Ok(Some(Timed { pts, frame }));
                }
                Err(ff::Error::Eof) => return Ok(None),
                Err(ff::Error::Other {
                    errno: ff::error::EAGAIN,
                }) if !self.draining => (),
                Err(_) => return Err(BAD_FILE.into()),
            }
            loop {
                let mut packet = Packet::empty();
                match packet.read(&mut self.track.input) {
                    Ok(()) if packet.stream() != self.track.stream => continue,
                    Ok(()) if !packet.is_corrupt() => {
                        self.decoder.send_packet(&packet).map_err(|_| BAD_FILE)?;
                    }
                    Err(ff::Error::Eof) => {
                        // B-frames may still be queued even after the last packet.
                        self.decoder.send_eof().map_err(|_| BAD_FILE)?;
                        self.draining = true;
                    }
                    _ => return Err(BAD_FILE.into()),
                }
                break;
            }
        }
    }

    pub fn frame_at(&mut self, time: f64) -> Result<VideoFrame, String> {
        if !(0.0..self.track.duration).contains(&time) {
            return Err(NO_FRAME.into());
        }
        let prev = self.current.as_ref().map_or(0., |f| f.pts);
        if time + EPS < prev || time > prev + 1. {
            self.seek(time)?;
        }
        loop {
            if self.next.is_none() {
                self.next = self.read()?;
            }
            if self.next.as_ref().is_none_or(|f| f.pts > time + EPS) {
                break;
            }
            self.current = self.next.take();
        }
        let timed = self.current.as_ref().ok_or(NO_FRAME)?;
        if time - timed.pts > (self.track.frame_period * 2.).clamp(0.5, 2.) {
            return Err(NO_FRAME.into());
        }
        let frame = &timed.frame;
        let (w, h) = (frame.width(), frame.height());
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(BAD_FILE.into());
        }
        let ratio = (1280. / w as f64).min(1280. / h as f64).min(1.);
        let width = ((w as f64 * ratio).round() as u32).max(1);
        let height = ((h as f64 * ratio).round() as u32).max(1);
        if self.scaler.as_ref().is_none_or(|s| {
            let input = s.input();
            input.width != w || input.height != h || input.format != frame.format()
        }) {
            self.scaler = Some(
                scaling::Context::get(
                    frame.format(),
                    w,
                    h,
                    format::Pixel::RGB24,
                    width,
                    height,
                    scaling::Flags::BILINEAR,
                )
                .map_err(|_| BAD_FILE)?,
            );
        }
        let mut rgb_frame = Video::empty();
        self.scaler
            .as_mut()
            .ok_or(BAD_FILE)?
            .run(frame, &mut rgb_frame)
            .map_err(|_| BAD_FILE)?;
        let stride = rgb_frame.stride(0);
        let row = width as usize * 3;
        if stride < row {
            return Err(BAD_FILE.into());
        }
        let mut rgb = Vec::with_capacity(row * height as usize);
        for bytes in rgb_frame.data(0).chunks_exact(stride).take(height as usize) {
            rgb.extend_from_slice(&bytes[..row]);
        }
        if rgb.len() != row * height as usize {
            return Err(BAD_FILE.into());
        }
        Ok(VideoFrame {
            width,
            height,
            rgb,
            time_s: timed.pts,
        })
    }
}
