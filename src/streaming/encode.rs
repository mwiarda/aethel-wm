//! Software VP8 encoding behind a small adapter so libvpx can replace it later.

use vp8_encoder::{Encoder, EncoderConfig, Picture};
use yuv::{
    rgba_to_yuv420, YuvChromaSubsampling, YuvConversionMode, YuvPlanarImageMut, YuvRange,
    YuvStandardMatrix,
};

use crate::render::readback::{Frame, FrameFormat};

pub const STREAM_FPS: u32 = 30;
pub const STREAM_BITRATE_BPS: u32 = 2_000_000;

#[derive(Debug)]
pub struct EncodedVideoFrame {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

pub trait VideoEncoder {
    fn encode(
        &mut self,
        frame: &Frame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedVideoFrame>, String>;
    fn set_bitrate(&mut self, bitrate_bps: u32);
}

pub struct Vp8VideoEncoder {
    encoder: Encoder,
    width: u32,
    height: u32,
    i420: Vec<u8>,
}

impl Vp8VideoEncoder {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let config = EncoderConfig::new(width, height, STREAM_FPS, STREAM_BITRATE_BPS);
        let encoder = Encoder::new(config).map_err(|err| format!("vp8 encoder init: {err:?}"))?;
        let y_len = width as usize * height as usize;
        let cw = (width as usize).div_ceil(2);
        let ch = (height as usize).div_ceil(2);
        Ok(Self {
            encoder,
            width,
            height,
            i420: vec![0; y_len + cw * ch * 2],
        })
    }
}

impl VideoEncoder for Vp8VideoEncoder {
    fn encode(
        &mut self,
        frame: &Frame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedVideoFrame>, String> {
        if frame.format != FrameFormat::Rgba8 {
            return Err("unsupported frame format".into());
        }
        if frame.width != self.width || frame.height != self.height {
            return Err(format!(
                "frame size {}x{} does not match encoder {}x{}",
                frame.width, frame.height, self.width, self.height
            ));
        }
        if frame.bytes.len() < self.width as usize * self.height as usize * 4 {
            return Err("frame buffer too short".into());
        }
        let mut planar = YuvPlanarImageMut::alloc(
            self.width,
            self.height,
            YuvChromaSubsampling::Yuv420,
        );
        rgba_to_yuv420(
            &mut planar,
            &frame.bytes,
            frame.stride,
            YuvRange::Limited,
            YuvStandardMatrix::Bt601,
            YuvConversionMode::Balanced,
        )
        .map_err(|err| format!("rgba->i420 conversion failed: {err:?}"))?;

        let y = planar.y_plane.borrow();
        let u = planar.u_plane.borrow();
        let v = planar.v_plane.borrow();
        let y_len = self.width as usize * self.height as usize;
        let cw = (self.width as usize).div_ceil(2);
        let ch = (self.height as usize).div_ceil(2);
        let u_len = cw * ch;
        let total = y_len + u_len * 2;
        if y.len() < y_len || u.len() < u_len || v.len() < u_len || self.i420.len() != total {
            return Err("invalid planar I420 sizes".into());
        }
        self.i420[..y_len].copy_from_slice(&y[..y_len]);
        self.i420[y_len..y_len + u_len].copy_from_slice(&u[..u_len]);
        self.i420[y_len + u_len..total].copy_from_slice(&v[..u_len]);

        let picture = Picture::from_i420(&self.i420, self.width, self.height)
            .ok_or_else(|| "failed to build I420 picture".to_string())?;
        let encoded = self
            .encoder
            .encode(&picture, force_keyframe)
            .map_err(|err| format!("vp8 encode failed: {err:?}"))?;
        Ok(encoded.map(|frame| EncodedVideoFrame {
            data: frame.data,
            keyframe: frame.keyframe,
        }))
    }

    fn set_bitrate(&mut self, bitrate_bps: u32) {
        self.encoder.set_rates(bitrate_bps.max(1), STREAM_FPS);
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::readback::{Frame, FrameFormat};

    #[test]
    fn encodes_a_vp8_keyframe() {
        let width = 64u32;
        let height = 64u32;
        let mut bytes = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let i = ((y * width + x) * 4) as usize;
                bytes[i] = (x * 4) as u8;
                bytes[i + 1] = (y * 4) as u8;
                bytes[i + 2] = 128;
                bytes[i + 3] = 255;
            }
        }
        let frame = Frame {
            width,
            height,
            format: FrameFormat::Rgba8,
            stride: width * 4,
            bytes,
        };
        let mut enc = Vp8VideoEncoder::new(width, height).unwrap();
        let out = enc.encode(&frame, true).unwrap().unwrap();
        assert!(out.keyframe);
        assert!(!out.data.is_empty());
    }

}
