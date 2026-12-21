//! Variable frame-rate MP4 from display RGB frames. Owned by the export worker.
use ff::{codec, encoder, format, frame::Video, software::scaling, Packet};
use ffmpeg_next as ff;
use std::path::Path;
const MS: (i32, i32) = (1, 1000);

pub struct Writer {
    output: format::context::Output,
    video: encoder::video::Encoder,
    convert: scaling::Context,
    rgb: Video,
    yuv: Video,
}
/// H.264 encoders in platform order, reused from the live-stream selection
/// (`emit::encoder_candidates`). The LGPL macOS FFmpeg only has VideoToolbox.
fn h264_encoders() -> Vec<&'static str> {
    crate::emit::encoder_candidates()
        .iter()
        .copied()
        .filter(|name| !name.starts_with("hevc"))
        .collect()
}

fn open_encoder(
    name: &str,
    w: u32,
    h: u32,
    global_header: bool,
) -> Result<(encoder::video::Encoder, ff::Codec), ff::Error> {
    let codec = encoder::find_by_name(name).ok_or(ff::Error::EncoderNotFound)?;
    let mut enc = codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()?;
    if global_header {
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
    }
    enc.set_width(w);
    enc.set_height(h);
    enc.set_format(format::Pixel::YUV420P);
    enc.set_time_base(MS);
    enc.set_frame_rate(Some((30, 1)));
    enc.set_max_b_frames(0);
    enc.set_gop(30);
    enc.set_bit_rate((w as usize * h as usize * 6).clamp(800_000, 42_000_000));
    let mut opts = ff::Dictionary::new();
    if name == "libx264" {
        opts.set("preset", "veryfast");
    } else if name.contains("videotoolbox") {
        opts.set("allow_sw", "1");
    }
    Ok((enc.open_with(opts)?, codec))
}

impl Writer {
    /// H.264 (plays in every browser) with the old MPEG-4 Part 2 as fallback.
    pub fn new(path: &Path, w: u32, h: u32) -> Result<Self, ff::Error> {
        Self::with_encoders(path, w, h, &h264_encoders())
    }

    /// Try each named encoder in order, then MPEG-4 Part 2 if none opens.
    pub fn with_encoders(
        path: &Path,
        w: u32,
        h: u32,
        names: &[&str],
    ) -> Result<Self, ff::Error> {
        crate::decode::init_ffmpeg_public();
        let mut output = format::output(path)?;
        let global = output
            .format()
            .flags()
            .contains(format::Flags::GLOBAL_HEADER);
        // yuv420p needs even sides; crop one pixel instead of refusing the size.
        let (ew, eh) = (w & !1, h & !1);
        let (video, codec) = names
            .iter()
            .copied()
            .chain(["mpeg4"])
            .find_map(|name| open_encoder(name, ew, eh, global).ok())
            .ok_or(ff::Error::EncoderNotFound)?;
        let dest = format::Pixel::YUV420P;
        let src = format::Pixel::RGB24;
        {
            let mut stream = output.add_stream(codec)?;
            stream.set_time_base(MS);
            stream.set_parameters(&video);
        }
        // Fragmented MP4: a battery cut or crash keeps every fragment written so far
        // playable (a plain MP4 only gets its index in write_trailer).
        let mut opts = ff::Dictionary::new();
        opts.set("movflags", "frag_keyframe+empty_moov+default_base_moof");
        output.write_header_with(opts)?;
        Ok(Self {
            output,
            video,
            convert: scaling::Context::get(src, w, h, dest, ew, eh, scaling::Flags::BILINEAR)?,
            rgb: Video::new(src, w, h),
            yuv: Video::new(dest, ew, eh),
        })
    }
    fn drain(&mut self) -> Result<(), ff::Error> {
        let mut packet = Packet::empty();
        loop {
            match self.video.receive_packet(&mut packet) {
                Ok(()) => {
                    packet.set_stream(0);
                    if packet.duration() == 0 {
                        packet.set_duration(33);
                    }
                    packet.rescale_ts(
                        MS,
                        self.output
                            .stream(0)
                            .ok_or(ff::Error::StreamNotFound)?
                            .time_base(),
                    );
                    packet.write_interleaved(&mut self.output)?;
                }
                Err(ff::Error::Eof)
                | Err(ff::Error::Other {
                    errno: ff::error::EAGAIN,
                }) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
    pub fn append(&mut self, bytes: &[u8], pts: i64) -> Result<(), ff::Error> {
        let row = self.rgb.width() as usize * 3;
        let stride = self.rgb.stride(0);
        if bytes.len() != row * self.rgb.height() as usize {
            return Err(ff::Error::InvalidData);
        }
        for (src, dst) in bytes
            .chunks_exact(row)
            .zip(self.rgb.data_mut(0).chunks_mut(stride))
        {
            dst[..row].copy_from_slice(src);
        }
        self.convert.run(&self.rgb, &mut self.yuv)?;
        self.yuv.set_pts(Some(pts));
        self.video.send_frame(&self.yuv)?;
        self.drain()
    }
    pub fn finish(mut self) -> Result<(), ff::Error> {
        self.video.send_eof()?;
        self.drain()?;
        self.output.write_trailer()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICKS: [i64; 7] = [0, 1, 39, 200, 201, 611, 803];

    fn write(path: &Path, w: u32, h: u32, names: Option<&[&str]>) {
        let mut writer = match names {
            Some(names) => Writer::with_encoders(path, w, h, names).unwrap(),
            None => Writer::new(path, w, h).unwrap(),
        };
        for ms in TICKS {
            writer.append(&vec![80; (w * h * 3) as usize], ms).unwrap();
        }
        writer.finish().unwrap();
    }

    fn stream_info(path: &Path) -> (codec::Id, format::Pixel, u32, u32) {
        let input = format::input(path).unwrap();
        let stream = input.streams().best(ff::media::Type::Video).unwrap();
        let ctx = codec::context::Context::from_parameters(stream.parameters()).unwrap();
        let v = ctx.decoder().video().unwrap();
        (stream.parameters().id(), v.format(), v.width(), v.height())
    }

    fn assert_readable(path: &Path) {
        let pts = crate::mp4_reader::indexed_video_pts_s(path);
        assert_eq!(pts.len(), TICKS.len());
        for (t, ms) in pts.into_iter().zip(TICKS) {
            assert!((t - ms as f64 / 1000.).abs() < 1e-6, "{t} vs {ms} ms");
        }
        let mut reader = crate::mp4_reader::VideoReader::open(path).unwrap();
        // Exact seeks back and forth: each time shows the frame presented at or before it.
        for t in [0.5, 0.0, 0.7, 0.25, 0.803] {
            let f = reader.frame_at(t).unwrap();
            let want = TICKS
                .iter()
                .rev()
                .find(|&&ms| ms as f64 / 1000. <= t)
                .unwrap();
            assert!(
                (f.time_s - *want as f64 / 1000.).abs() < 1e-6,
                "{t}: {}",
                f.time_s
            );
        }
    }

    #[test]
    fn records_h264_yuv420p_that_reads_back_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        write(&path, 96, 64, None);
        let (id, pix, w, h) = stream_info(&path);
        assert_eq!(
            (id, pix, w, h),
            (codec::Id::H264, format::Pixel::YUV420P, 96, 64)
        );
        assert_readable(&path);
    }

    #[test]
    fn odd_sizes_are_cropped_to_even_h264() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("odd.mp4");
        write(&path, 97, 63, None);
        let (id, _, w, h) = stream_info(&path);
        assert_eq!((id, w, h), (codec::Id::H264, 96, 62));
    }

    #[test]
    fn falls_back_to_mpeg4_without_an_h264_encoder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.mp4");
        write(&path, 96, 64, Some(&["no_such_h264"]));
        assert_eq!(stream_info(&path).0, codec::Id::MPEG4);
        assert_readable(&path);
    }
}
