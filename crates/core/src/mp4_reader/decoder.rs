//! Seek only across discontinuities. Keep presentation timestamps and one
//! look-ahead frame so a pause always selects the image covering that time.
use super::VideoFrame;
use crate::video::Planes;
use ffmpeg_next::{self as ff, codec, format, frame::Video, software::scaling, Packet};
use ffmpeg_next::{color, ffi, format::Pixel};
use std::path::Path;

const BAD_FILE: &str = "No se puede leer esta grabación";
const NO_FRAME: &str = "Sin fotograma en este instante";
const EPS: f64 = 0.000_001;
const MAX_PACKET_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PROBE_PACKETS: usize = 8192;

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

/// Presentation times that can be confirmed without decoding or scanning a
/// large recording. The index may be partial, especially on fragmented MP4s.
/// A missing entry is never evidence that a frame is missing.
pub fn indexed_video_pts_s(path: &Path) -> Vec<f64> {
    let Ok(mut track) = Track::open(path) else {
        return Vec::new();
    };
    let mut times = Vec::new();
    let mut push = |t: i64| {
        if let Some(t) = t.checked_sub(track.origin) {
            let pts = t as f64 * track.scale;
            if (0.0..track.duration).contains(&pts) {
                times.push(pts);
            }
        }
    };
    if path
        .metadata()
        .is_ok_and(|m| m.len() <= MAX_PACKET_FILE_BYTES)
    {
        // Small files can have a sparse or unfinished index. Actual packet
        // PTS also work for reordered frames. Bound both bytes and packets.
        for _ in 0..MAX_PROBE_PACKETS {
            let mut packet = Packet::empty();
            if packet.read(&mut track.input).is_err() {
                break;
            }
            if packet.stream() == track.stream && !packet.is_corrupt() {
                if let Some(pts) = packet.pts() {
                    push(pts);
                }
            }
        }
    } else if let Some(stream) = track.input.stream(track.stream) {
        // MOV indexes can contain DTS. Restrict this shortcut to Cometa's
        // MPEG-4 / H.264 output without B frames, where DTS equals PTS.
        let parameters = stream.parameters();
        if matches!(parameters.id(), codec::Id::MPEG4 | codec::Id::H264) {
            // SAFETY: stream and parameters are held for the whole traversal.
            // These read-only queries never seek or invalidate an entry. FFmpeg
            // accepts a mutable stream pointer even for the index getter.
            unsafe {
                let raw = stream.as_ptr();
                if (*parameters.as_ptr()).video_delay == 0 {
                    let count = ffi::avformat_index_get_entries_count(raw);
                    for i in 0..count.min(super::MAX_TIMELINE_ROWS as i32) {
                        let entry = ffi::avformat_index_get_entry(raw.cast_mut(), i);
                        if let Some(entry) = entry.as_ref() {
                            if entry.flags() & ffi::AVINDEX_DISCARD_FRAME == 0 {
                                push(entry.timestamp);
                            }
                        }
                    }
                }
            }
        }
    }
    times.sort_unstable_by(f64::total_cmp);
    times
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
    scaler: Option<RgbScaler>,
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
                    if frame.is_corrupt() {
                        continue;
                    }
                    let pts = frame.timestamp().or_else(|| frame.pts()).ok_or(NO_FRAME)?;
                    let pts = pts.checked_sub(self.track.origin).ok_or(BAD_FILE)? as f64
                        * self.track.scale;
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
                    Ok(()) if packet.is_corrupt() => continue,
                    Ok(()) => {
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

    fn advance_to(&mut self, time: f64) -> Result<(), String> {
        loop {
            if self.next.is_none() {
                self.next = self.read()?;
            }
            if self.next.as_ref().is_none_or(|f| f.pts > time + EPS) {
                return Ok(());
            }
            self.current = self.next.take();
        }
    }

    pub fn frame_at(&mut self, time: f64) -> Result<VideoFrame, String> {
        if !(0.0..self.track.duration).contains(&time) {
            return Err(NO_FRAME.into());
        }
        let prev = self.current.as_ref().map_or(0., |f| f.pts);
        let jumped = time + EPS < prev || time > prev + 1.;
        if jumped {
            self.seek(time)?;
        }
        self.advance_to(time)?;
        // A fragment index or open GOP may land on a key packet whose DTS
        // precedes the target but whose first displayable frame is later.
        // Retry once from an earlier keyframe. Never substitute a future
        // image or relax the stale-frame limit for a genuine gap.
        if jumped && self.current.is_none() && time > 0. {
            let preroll = (16. * self.track.frame_period).clamp(0.5, 2.);
            self.seek((time - preroll).max(0.))?;
            self.advance_to(time)?;
        }
        let timed = self.current.as_ref().ok_or(NO_FRAME)?;
        if time - timed.pts > (self.track.frame_period * 2.).clamp(0.5, 2.) {
            return Err(NO_FRAME.into());
        }
        RgbScaler::render(&mut self.scaler, timed)
    }
}

/// The matrix and whether the range is full.
fn colors(frame: &Video) -> (i32, bool) {
    // Old Cometa MPEG-4 recordings use the swscale default, even at HD.
    // Only override it when the decoded frame actually declares a matrix.
    let matrix = match frame.color_space() {
        color::Space::BT709 => ffi::SWS_CS_ITU709,
        color::Space::BT2020NCL => ffi::SWS_CS_BT2020,
        color::Space::SMPTE240M => ffi::SWS_CS_SMPTE240M,
        color::Space::FCC => ffi::SWS_CS_FCC,
        _ => ffi::SWS_CS_DEFAULT,
    };
    let full_range = frame.color_range() == color::Range::JPEG
        || matches!(
            frame.format(),
            Pixel::YUVJ420P | Pixel::YUVJ422P | Pixel::YUVJ444P | Pixel::YUVJ440P | Pixel::YUVJ411P
        );
    (matrix, full_range)
}

struct RgbScaler {
    context: scaling::Context,
    matrix: i32,
    full_range: bool,
}

impl RgbScaler {
    fn render(cache: &mut Option<Self>, timed: &Timed) -> Result<VideoFrame, String> {
        let frame = &timed.frame;
        let (w, h) = (frame.width(), frame.height());
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(BAD_FILE.into());
        }
        let (matrix, full_range) = colors(frame);
        // Up to 1080p the page shrinks it and makes the color, from the planes.
        let planes = (w <= 1920 && h <= 1080).then(|| Planes::of(frame, matrix, full_range));
        if let Some(planes) = planes.flatten() {
            return Ok(VideoFrame {
                width: w,
                height: h,
                rgb: planes.into(),
                time_s: timed.pts,
            });
        }
        let ratio = (1280. / w as f64).min(1280. / h as f64).min(1.);
        let width = ((w as f64 * ratio).round() as u32).max(1);
        let height = ((h as f64 * ratio).round() as u32).max(1);
        if cache.as_ref().is_none_or(|s| {
            let input = s.context.input();
            input.width != w
                || input.height != h
                || input.format != frame.format()
                || s.matrix != matrix
                || s.full_range != full_range
        }) {
            let mut flags = scaling::Flags::BILINEAR;
            if (width, height) != (w, h) && matrix != ffi::SWS_CS_DEFAULT {
                flags |= scaling::Flags::FULL_CHR_H_INT | scaling::Flags::ACCURATE_RND;
            }
            let mut context =
                scaling::Context::get(frame.format(), w, h, Pixel::RGB24, width, height, flags)
                    .map_err(|_| BAD_FILE)?;
            if matrix != ffi::SWS_CS_DEFAULT || full_range {
                // SAFETY: this new context is exclusively owned, and both tables
                // are static FFmpeg coefficients for the constants above.
                let rc = unsafe {
                    ffi::sws_setColorspaceDetails(
                        context.as_mut_ptr(),
                        ffi::sws_getCoefficients(matrix),
                        i32::from(full_range),
                        ffi::sws_getCoefficients(ffi::SWS_CS_DEFAULT),
                        1,
                        0,
                        1 << 16,
                        1 << 16,
                    )
                };
                if rc < 0 {
                    return Err(BAD_FILE.into());
                }
            }
            *cache = Some(Self {
                context,
                matrix,
                full_range,
            });
        }
        let mut rgb_frame = Video::empty();
        cache
            .as_mut()
            .ok_or(BAD_FILE)?
            .context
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
            rgb: rgb.into(),
            time_s: timed.pts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use color::{Range, Space};

    #[test]
    fn large_cometa_mp4_index_matches_variable_rate_presentation_times() {
        use std::io::{Seek, SeekFrom, Write};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("clean.mp4");
        let mut writer = crate::mp4::Writer::new(&path, 96, 64).unwrap();
        let ticks = [0, 1, 39, 200, 201, 611, 803];
        for ms in ticks {
            writer.append(&[80; 96 * 64 * 3], ms).unwrap();
        }
        writer.finish().unwrap();
        let packets = indexed_video_pts_s(&path);
        assert_eq!(packets.len(), ticks.len());
        // A sparse ISO BMFF free box forces the large-file index path without
        // encoding megabytes or changing any sample offsets.
        let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        let old_size = file.seek(SeekFrom::End(0)).unwrap();
        file.write_all(&(MAX_PACKET_FILE_BYTES as u32).to_be_bytes())
            .unwrap();
        file.write_all(b"free").unwrap();
        file.set_len(old_size + MAX_PACKET_FILE_BYTES).unwrap();
        drop(file);
        let indexed = indexed_video_pts_s(&path);
        assert_eq!(indexed, packets);
        for (t, ms) in indexed.into_iter().zip(ticks) {
            assert!((t - ms as f64 / 1000.).abs() <= EPS, "{t} vs {ms} ms");
        }
    }

    fn patch(w: u32, h: u32) -> Timed {
        crate::decode::init_ffmpeg_public();
        let mut frame = Video::new(Pixel::YUV420P, w, h);
        for (plane, level) in [140, 88, 68].into_iter().enumerate() {
            frame.data_mut(plane).fill(level);
        }
        Timed { pts: 0., frame }
    }

    #[test]
    fn playback_uses_frame_matrix_and_range_even_without_a_size_change() {
        let mut cache = None;
        let mut sample = patch(1280, 720);
        // YUV (140, 88, 68) converted independently with each matrix.
        // swscale's integer implementations can round a level or two down.
        for (matrix, range, expected) in [
            (Space::Unspecified, Range::Unspecified, [49, 209, 64]),
            (Space::BT709, Range::MPEG, [37, 185, 60]),
            (Space::BT709, Range::JPEG, [46, 176, 66]),
            (Space::BT470BG, Range::JPEG, [56, 197, 69]),
            (Space::Unspecified, Range::Unspecified, [49, 209, 64]),
        ] {
            sample.frame.set_color_space(matrix);
            sample.frame.set_color_range(range);
            let image = RgbScaler::render(&mut cache, &sample).unwrap();
            let rgb = &image.rgb[..3];
            assert!(
                rgb.iter().zip(expected).all(|(&x, y)| x.abs_diff(y) <= 2),
                "{matrix:?} {range:?} got {rgb:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn playback_downscales_tagged_hd_without_a_color_cast() {
        let mut sample = patch(2560, 1440);
        sample.frame.set_color_space(Space::BT709);
        sample.frame.set_color_range(Range::MPEG);
        let image = RgbScaler::render(&mut None, &sample).unwrap();
        assert_eq!((image.width, image.height), (1280, 720));
        assert!(
            image.rgb[..3]
                .iter()
                .zip([37, 185, 60])
                .all(|(&x, y)| x.abs_diff(y) <= 2),
            "{:?}",
            &image.rgb[..3]
        );
    }
}
