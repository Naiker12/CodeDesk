// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Low-latency H.264 adapter. No networking, file IO or dynamic codec downloads.
use codedesk_domain::{Frame, VideoDecoder, VideoEncoder, VideoPacket, Yuv420Frame, yuv420_len};
use openh264::{
    OpenH264API, Timestamp,
    decoder::Decoder,
    encoder::{
        BitRate, Complexity, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod,
        Profile, RateControlMode, UsageType, VuiConfig,
    },
    formats::{RgbaSliceU8, YUVBuffer, YUVSource},
};
use std::time::Instant;
#[cfg(windows)]
pub mod d3d11_codec;
#[cfg(windows)]
pub mod media_foundation;

/// Created and used on a video worker; the Media Foundation variant is deliberately !Send.
pub enum EncoderBackend {
    Software(H264Encoder),
    #[cfg(windows)]
    Hardware(media_foundation::MfEncoder),
}
impl EncoderBackend {
    pub fn new(config: CodecConfig, hardware: bool) -> Result<Self, String> {
        if !hardware {
            return H264Encoder::new(config).map(Self::Software);
        }
        #[cfg(windows)]
        {
            media_foundation::MfEncoder::new(config).map(Self::Hardware)
        }
        #[cfg(not(windows))]
        {
            Err("Media Foundation requiere Windows".into())
        }
    }
    pub fn encode(
        &mut self,
        frame: &Frame,
        timestamp_ms: u64,
    ) -> Result<Option<VideoPacket>, String> {
        match self {
            Self::Software(e) => e.encode(frame, timestamp_ms),
            #[cfg(windows)]
            Self::Hardware(e) => e.encode(frame, timestamp_ms),
        }
    }
    pub fn conversion_ms(&self) -> f64 {
        match self {
            Self::Software(e) => e.conversion_ms,
            #[cfg(windows)]
            Self::Hardware(e) => e.conversion_ms,
        }
    }
    pub fn encode_ms(&self) -> f64 {
        match self {
            Self::Software(e) => e.encode_ms,
            #[cfg(windows)]
            Self::Hardware(e) => e.encode_ms,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Self::Software(_) => "OpenH264 software".into(),
            #[cfg(windows)]
            Self::Hardware(e) => format!("Media Foundation hardware: {}", e.backend_name),
        }
    }
    pub fn request_keyframe(&mut self) {
        match self {
            Self::Software(e) => e.request_keyframe(),
            #[cfg(windows)]
            Self::Hardware(e) => e.request_keyframe(),
        }
    }
    pub fn set_bitrate(&mut self, kbps: u32) -> Result<(), String> {
        match self {
            Self::Software(e) => e.set_bitrate(kbps),
            #[cfg(windows)]
            Self::Hardware(e) => e.set_bitrate(kbps),
        }
    }
}

pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;
#[derive(Debug, Clone, Copy)]
pub struct CodecConfig {
    pub bitrate_kbps: u32,
    pub fps: u32,
}
impl Default for CodecConfig {
    fn default() -> Self {
        Self {
            bitrate_kbps: 8000,
            fps: 30,
        }
    }
}
impl CodecConfig {
    pub fn validate(self) -> Result<(), String> {
        if !(64..=100_000).contains(&self.bitrate_kbps) || !(1..=120).contains(&self.fps) {
            return Err("Bitrate (64–100000 kbps) o FPS (1–120) fuera de rango".into());
        }
        Ok(())
    }
}
fn encoder(config: CodecConfig) -> Result<Encoder, String> {
    config.validate()?;
    let settings = EncoderConfig::new()
        .bitrate(BitRate::from_bps(config.bitrate_kbps * 1000))
        .max_frame_rate(FrameRate::from_hz(config.fps as f32))
        .usage_type(UsageType::ScreenContentRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .skip_frames(true)
        .complexity(Complexity::Low)
        .adaptive_quantization(false)
        .background_detection(false)
        .profile(Profile::Baseline)
        .num_threads(1)
        .intra_frame_period(IntraFramePeriod::from_num_frames(config.fps * 2))
        .vui(VuiConfig::bt601());
    Encoder::with_api_config(OpenH264API::from_source(), settings).map_err(|e| e.to_string())
}

pub struct H264Encoder {
    inner: Encoder,
    config: CodecConfig,
    yuv: Option<YUVBuffer>,
    pub conversion_ms: f64,
    pub encode_ms: f64,
}
impl H264Encoder {
    pub fn new(config: CodecConfig) -> Result<Self, String> {
        Ok(Self {
            inner: encoder(config)?,
            config,
            yuv: None,
            conversion_ms: 0.0,
            encode_ms: 0.0,
        })
    }
}
impl VideoEncoder for H264Encoder {
    fn encode(&mut self, frame: &Frame, timestamp_ms: u64) -> Result<Option<VideoPacket>, String> {
        yuv420_len(frame.width, frame.height)?;
        if timestamp_ms > i64::MAX as u64 {
            return Err("Timestamp fuera de rango".into());
        }
        if frame.rgba.len() != frame.width as usize * frame.height as usize * 4 {
            return Err("Longitud RGBA incorrecta".into());
        }
        let size = (frame.width as usize, frame.height as usize);
        let before = Instant::now();
        if self.yuv.as_ref().is_none_or(|yuv| yuv.dimensions() != size) {
            self.yuv = Some(YUVBuffer::new(size.0, size.1));
        }
        let yuv = self.yuv.as_mut().unwrap();
        // Uses the library's optimized RGBA conversion, retaining the I420 allocation.
        yuv.read_rgba8(RgbaSliceU8::new(&frame.rgba, size));
        self.conversion_ms = before.elapsed().as_secs_f64() * 1000.0;
        let before = Instant::now();
        let stream = self
            .inner
            .encode_at(yuv, Timestamp::from_millis(timestamp_ms))
            .map_err(|e| e.to_string())?;
        let keyframe = matches!(stream.frame_type(), FrameType::IDR);
        let bytes = stream.to_vec();
        self.encode_ms = before.elapsed().as_secs_f64() * 1000.0;
        if bytes.is_empty() {
            return Ok(None);
        }
        if bytes.len() > MAX_PACKET_BYTES {
            return Err("El paquete H.264 excede el límite local".into());
        }
        Ok(Some(VideoPacket {
            bytes,
            width: frame.width,
            height: frame.height,
            keyframe,
            timestamp_ms,
        }))
    }
    fn set_bitrate(&mut self, kbps: u32) -> Result<(), String> {
        let config = CodecConfig {
            bitrate_kbps: kbps,
            ..self.config
        };
        let inner = encoder(config)?;
        self.inner = inner;
        self.config = config;
        Ok(())
    }
    fn request_keyframe(&mut self) {
        self.inner.force_intra_frame();
    }
}

pub struct H264Decoder {
    inner: Decoder,
}
impl H264Decoder {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            inner: Decoder::new().map_err(|e| e.to_string())?,
        })
    }
}
impl VideoDecoder for H264Decoder {
    fn decode(
        &mut self,
        packet: &VideoPacket,
        mut buffer: Vec<u8>,
    ) -> Result<Option<Yuv420Frame>, String> {
        let len = yuv420_len(packet.width, packet.height)?;
        if packet.bytes.is_empty() || packet.bytes.len() > MAX_PACKET_BYTES {
            return Err("Longitud de paquete H.264 inválida".into());
        }
        let Some(yuv) = self
            .inner
            .decode(&packet.bytes)
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        if yuv.dimensions() != (packet.width as usize, packet.height as usize) {
            return Err("La resolución decodificada no coincide con el paquete".into());
        }
        buffer.resize(len, 0);
        let width = packet.width as usize;
        let height = packet.height as usize;
        let y_len = width * height;
        let strides = yuv.strides();
        for (input, pitch, w, h, offset) in [
            (yuv.y(), strides.0, width, height, 0),
            (yuv.u(), strides.1, width / 2, height / 2, y_len),
            (yuv.v(), strides.2, width / 2, height / 2, y_len + y_len / 4),
        ] {
            copy_plane(input, pitch, w, h, &mut buffer[offset..offset + w * h])?;
        }
        Ok(Some(Yuv420Frame {
            width: packet.width,
            height: packet.height,
            data: buffer,
        }))
    }
}
fn copy_plane(
    input: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    output: &mut [u8],
) -> Result<(), String> {
    if stride < width
        || height == 0
        || input.len() < stride.saturating_mul(height - 1).saturating_add(width)
        || output.len() != width * height
    {
        return Err("Plano I420 o stride inválido".into());
    }
    if stride == width {
        output.copy_from_slice(&input[..output.len()]);
    } else {
        for row in 0..height {
            output[row * width..(row + 1) * width]
                .copy_from_slice(&input[row * stride..row * stride + width]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(w: u32, h: u32, color: [u8; 4]) -> Frame {
        Frame {
            width: w,
            height: h,
            rgba: color.repeat(w as usize * h as usize),
        }
    }
    #[test]
    fn roundtrip_idr_and_interframes_preserves_dimensions_and_luma() {
        let mut encoder = H264Encoder::new(CodecConfig::default()).unwrap();
        let mut decoder = H264Decoder::new().unwrap();
        for sequence in 0..4 {
            let packet = encoder
                .encode(&frame(64, 32, [240, 30, 30, 255]), sequence * 33)
                .unwrap()
                .unwrap();
            if sequence == 0 {
                assert!(packet.keyframe);
            }
            assert!(packet.bytes.starts_with(&[0, 0, 0, 1]));
            let decoded = decoder.decode(&packet, vec![]).unwrap().unwrap();
            assert_eq!((decoded.width, decoded.height), (64, 32));
            decoded.validate().unwrap();
            // BT.601 limited luma of this red is approximately 95.
            assert!(decoded.data[16 * 64 + 32].abs_diff(96) < 5);
        }
    }
    #[test]
    fn resolution_change_and_keyframe_request_work() {
        let mut encoder = H264Encoder::new(CodecConfig::default()).unwrap();
        let mut decoder = H264Decoder::new().unwrap();
        for (w, h) in [(64, 32), (96, 64)] {
            encoder.request_keyframe();
            let packet = encoder
                .encode(&frame(w, h, [20, 200, 40, 255]), 0)
                .unwrap()
                .unwrap();
            assert!(packet.keyframe);
            assert_eq!(
                decoder.decode(&packet, vec![]).unwrap().unwrap().data.len(),
                yuv420_len(w, h).unwrap()
            );
        }
        encoder.set_bitrate(4000).unwrap();
        assert!(
            encoder
                .encode(&frame(96, 64, [20, 200, 40, 255]), 33)
                .unwrap()
                .unwrap()
                .keyframe
        );
        assert!(encoder.set_bitrate(0).is_err());
    }
    #[test]
    fn validates_configuration_and_lengths_before_native_calls() {
        assert!(
            H264Encoder::new(CodecConfig {
                bitrate_kbps: 0,
                fps: 30
            })
            .is_err()
        );
        let mut encoder = H264Encoder::new(CodecConfig::default()).unwrap();
        for bad in [
            frame(3, 4, [0; 4]),
            frame(0, 0, [0; 4]),
            Frame {
                width: 4,
                height: 4,
                rgba: vec![0; 2],
            },
        ] {
            assert!(encoder.encode(&bad, 0).is_err());
        }
        let mut decoder = H264Decoder::new().unwrap();
        let packet = VideoPacket {
            bytes: vec![],
            width: 64,
            height: 32,
            keyframe: true,
            timestamp_ms: 0,
        };
        assert!(decoder.decode(&packet, vec![]).is_err());
    }
    #[test]
    fn plane_copy_handles_padding_and_rejects_truncated_data() {
        let mut out = [0; 4];
        copy_plane(&[1, 2, 99, 3, 4], 3, 2, 2, &mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 4]);
        assert!(copy_plane(&[0; 4], 3, 2, 2, &mut out).is_err());
    }
}
