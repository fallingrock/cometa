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
impl Writer {
    pub fn new(path: &Path, w: u32, h: u32) -> Result<Self, ff::Error> {
        crate::decode::init_ffmpeg_public();
        let mut output = format::output(path)?;
        let codec = encoder::find(codec::Id::MPEG4).ok_or(ff::Error::EncoderNotFound)?;
        let mut enc = codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()?;
        if output
            .format()
            .flags()
            .contains(format::Flags::GLOBAL_HEADER)
        {
            enc.set_flags(codec::Flags::GLOBAL_HEADER);
        }
        let dest = format::Pixel::YUV420P;
        let src = format::Pixel::RGB24;
        enc.set_width(w);
        enc.set_height(h);
        enc.set_format(dest);
        enc.set_time_base(MS);
        enc.set_frame_rate(Some((30, 1)));
        enc.set_max_b_frames(0);
        enc.set_gop(30);
        enc.set_bit_rate((w as usize * h as usize * 6).clamp(800_000, 42_000_000));
        let video = enc.open_as(codec)?;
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
            convert: scaling::Context::get(src, w, h, dest, w, h, scaling::Flags::BILINEAR)?,
            rgb: Video::new(src, w, h),
            yuv: Video::new(dest, w, h),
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
