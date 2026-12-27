// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Pure-Rust Opus codec adapter backed by `opus1` (RFC 6716 port, zero C/CMake dependencies).
//! Implements [`AudioCodec`] for [`WireAudioCodec::Opus`] with live bitrate control, PLC, and FEC.

use crate::{AudioCodec, AudioFrame, EncodedAudio};
use codedesk_protocol::{MAX_AUDIO_CHANNELS, MAX_AUDIO_PACKET_BYTES, WireAudioCodec};
use core::num::NonZeroU32;
use opus1::{Application, Bitrate, Channels, InbandFec, OpusDecoder, OpusEncoder, SampleRate};

/// Recommended output buffer size for a 20 ms Opus packet so bitrate alone governs quality.
pub const MAX_OPUS_PACKET_BYTES: usize = 1276;

/// Encoder tuning mode matching libopus application presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpusApplication {
    /// Speech-oriented (favors SILK + in-band FEC under loss).
    Voip,
    /// General desktop/system audio and music.
    Audio,
    /// Lowest latency CELT-only coding (no 4 ms look-ahead).
    RestrictedLowDelay,
}

impl OpusApplication {
    fn to_opus(self) -> Application {
        match self {
            Self::Voip => Application::Voip,
            Self::Audio => Application::Audio,
            Self::RestrictedLowDelay => Application::RestrictedLowDelay,
        }
    }
}

/// Validated configuration for [`OpusCodec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpusConfig {
    pub sample_rate: u32,
    pub channels: u8,
    pub bitrate_bps: u32,
    pub application: OpusApplication,
    pub complexity: u8,
    pub inband_fec: bool,
    pub packet_loss_perc: u8,
    pub dtx: bool,
}

impl Default for OpusConfig {
    fn default() -> Self {
        Self::desktop_stereo()
    }
}

impl OpusConfig {
    /// 48 kHz stereo desktop audio at 64 kbps with low CPU complexity and in-band FEC enabled.
    pub const fn desktop_stereo() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 2,
            bitrate_bps: 64_000,
            application: OpusApplication::Audio,
            complexity: 5,
            inband_fec: true,
            packet_loss_perc: 5,
            dtx: false,
        }
    }

    /// 48 kHz mono voice preset at 32 kbps tuned for speech with DTX and in-band FEC.
    pub const fn voip_mono() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 1,
            bitrate_bps: 32_000,
            application: OpusApplication::Voip,
            complexity: 5,
            inband_fec: true,
            packet_loss_perc: 10,
            dtx: true,
        }
    }

    pub fn validate(&self) -> Result<(SampleRate, Channels), &'static str> {
        let rate = sample_rate_from_u32(self.sample_rate)?;
        let channels = channels_from_u8(self.channels)?;
        let max_bps = 750_000u32 * u32::from(self.channels);
        if !(500..=max_bps).contains(&self.bitrate_bps) {
            return Err("Bitrate Opus fuera de rango");
        }
        if self.complexity > 10 {
            return Err("Complejidad Opus fuera de rango (0..=10)");
        }
        if self.packet_loss_perc > 100 {
            return Err("Porcentaje de pérdida Opus inválido (0..=100)");
        }
        Ok((rate, channels))
    }
}

fn sample_rate_from_u32(rate: u32) -> Result<SampleRate, &'static str> {
    match rate {
        8_000 => Ok(SampleRate::Hz8000),
        12_000 => Ok(SampleRate::Hz12000),
        16_000 => Ok(SampleRate::Hz16000),
        24_000 => Ok(SampleRate::Hz24000),
        48_000 => Ok(SampleRate::Hz48000),
        _ => Err("Frecuencia de muestreo no soportada por Opus (use 8/12/16/24/48 kHz)"),
    }
}

fn channels_from_u8(channels: u8) -> Result<Channels, &'static str> {
    match channels {
        1 => Ok(Channels::Mono),
        2 => Ok(Channels::Stereo),
        _ => Err("Número de canales no soportado por Opus"),
    }
}

/// Returns `true` when `per_channel` equals a valid RFC 6716 frame duration
/// (2.5, 5, 10, 20, 40, or 60 ms) for `sample_rate`.
pub fn is_valid_opus_frame_len(sample_rate: u32, per_channel: usize) -> bool {
    let fs = sample_rate as usize;
    if fs == 0 || per_channel == 0 {
        return false;
    }
    matches!(
        per_channel * 400,
        n if n == fs
            || n == fs * 2
            || n == fs * 4
            || n == fs * 8
            || n == fs * 16
            || n == fs * 24
    )
}

/// Pure-Rust Opus encoder/decoder pair implementing [`AudioCodec`].
pub struct OpusCodec {
    config: OpusConfig,
    encoder: OpusEncoder,
    decoder: OpusDecoder,
    scratch: Vec<u8>,
}

impl OpusCodec {
    pub fn new(config: OpusConfig) -> Result<Self, &'static str> {
        let (rate, channels) = config.validate()?;
        let mut encoder = OpusEncoder::new(rate, channels, config.application.to_opus())
            .map_err(|_| "No se pudo crear el codificador Opus")?;
        let bps = NonZeroU32::new(config.bitrate_bps).ok_or("Bitrate Opus inválido")?;
        encoder.set_bitrate(Bitrate::BitsPerSecond(bps));
        encoder
            .set_complexity(config.complexity)
            .map_err(|_| "No se pudo ajustar la complejidad Opus")?;
        encoder.set_inband_fec(if config.inband_fec {
            InbandFec::On
        } else {
            InbandFec::Off
        });
        encoder
            .set_packet_loss_perc(config.packet_loss_perc)
            .map_err(|_| "No se pudo ajustar el porcentaje de pérdida Opus")?;
        encoder.set_dtx(config.dtx);

        let decoder = OpusDecoder::new(rate, channels)
            .map_err(|_| "No se pudo crear el decodificador Opus")?;

        Ok(Self {
            config,
            encoder,
            decoder,
            scratch: vec![0u8; MAX_OPUS_PACKET_BYTES],
        })
    }

    pub fn config(&self) -> OpusConfig {
        self.config
    }

    /// Updates target encoding bitrate live without resetting encoder state.
    pub fn set_bitrate(&mut self, bps: u32) -> Result<(), &'static str> {
        let max_bps = 750_000u32 * u32::from(self.config.channels);
        if !(500..=max_bps).contains(&bps) {
            return Err("Bitrate Opus fuera de rango");
        }
        let value = NonZeroU32::new(bps).ok_or("Bitrate Opus inválido")?;
        self.encoder.set_bitrate(Bitrate::BitsPerSecond(value));
        self.config.bitrate_bps = bps;
        Ok(())
    }

    pub fn bitrate_bps(&self) -> i32 {
        self.encoder.bitrate()
    }

    pub fn set_complexity(&mut self, complexity: u8) -> Result<(), &'static str> {
        self.encoder
            .set_complexity(complexity)
            .map_err(|_| "Complejidad Opus fuera de rango (0..=10)")?;
        self.config.complexity = complexity;
        Ok(())
    }

    /// Conceals a lost packet using Opus Packet Loss Concealment (PLC).
    pub fn decode_plc(&mut self, samples_per_channel: usize) -> Result<AudioFrame, &'static str> {
        if !is_valid_opus_frame_len(self.config.sample_rate, samples_per_channel) {
            return Err("Duración de cuadro PLC Opus inválida");
        }
        let ch = self.config.channels as usize;
        let mut pcm = vec![0i16; samples_per_channel * ch];
        let decoded = self
            .decoder
            .decode_i16(&[], samples_per_channel, &mut pcm)
            .map_err(|_| "Fallo en PLC Opus")?;
        pcm.truncate(decoded * ch);
        Ok(AudioFrame {
            sample_rate: self.config.sample_rate,
            channels: self.config.channels,
            pcm,
        })
    }

    /// Attempts to recover a lost packet from in-band FEC carried by the following packet.
    pub fn decode_fec(
        &mut self,
        next_packet: &EncodedAudio,
        lost_samples_per_channel: usize,
    ) -> Result<AudioFrame, &'static str> {
        self.validate_packet_header(next_packet)?;
        if !is_valid_opus_frame_len(self.config.sample_rate, lost_samples_per_channel) {
            return Err("Duración de cuadro FEC Opus inválida");
        }
        let ch = self.config.channels as usize;
        let mut pcm = vec![0i16; lost_samples_per_channel * ch];
        let decoded = self
            .decoder
            .decode_fec_i16(&next_packet.bytes, lost_samples_per_channel, &mut pcm)
            .map_err(|_| "Fallo al decodificar FEC Opus")?;
        pcm.truncate(decoded * ch);
        Ok(AudioFrame {
            sample_rate: self.config.sample_rate,
            channels: self.config.channels,
            pcm,
        })
    }

    fn validate_packet_header(&self, packet: &EncodedAudio) -> Result<usize, &'static str> {
        if packet.codec != WireAudioCodec::Opus {
            return Err("Códec incompatible para OpusCodec");
        }
        if !(1..=MAX_AUDIO_CHANNELS).contains(&packet.channels)
            || packet.channels != self.config.channels
        {
            return Err("Canales no coinciden con OpusCodec");
        }
        if packet.sample_rate != self.config.sample_rate {
            return Err("Frecuencia de muestreo no coincide con OpusCodec");
        }
        if packet.bytes.is_empty() || packet.bytes.len() > MAX_AUDIO_PACKET_BYTES {
            return Err("Longitud de paquete Opus inválida");
        }
        let per_channel = packet.samples_per_channel as usize;
        if !is_valid_opus_frame_len(packet.sample_rate, per_channel) {
            return Err("Duración de cuadro Opus inválida");
        }
        Ok(per_channel)
    }
}

impl AudioCodec for OpusCodec {
    fn codec_id(&self) -> WireAudioCodec {
        WireAudioCodec::Opus
    }

    fn encode(&mut self, frame: &AudioFrame) -> Result<EncodedAudio, &'static str> {
        let per_channel = frame.validate()?;
        if frame.sample_rate != self.config.sample_rate {
            return Err("Frecuencia de muestreo no coincide con OpusCodec");
        }
        if frame.channels != self.config.channels {
            return Err("Canales no coinciden con OpusCodec");
        }
        if !is_valid_opus_frame_len(frame.sample_rate, per_channel) {
            return Err("Duración de cuadro Opus inválida (use 2.5, 5, 10, 20, 40 o 60 ms)");
        }
        // Per libopus, allow >= 1276 bytes per 20 ms frame (capped by MAX_AUDIO_PACKET_BYTES).
        let max_bytes =
            (MAX_OPUS_PACKET_BYTES * per_channel.div_ceil(960).max(1)).min(MAX_AUDIO_PACKET_BYTES);
        if self.scratch.len() < max_bytes {
            self.scratch.resize(max_bytes, 0);
        }
        let encoded_len = self
            .encoder
            .encode_i16(&frame.pcm, per_channel, &mut self.scratch[..max_bytes])
            .map_err(|_| "Error al codificar cuadro Opus")?;
        Ok(EncodedAudio {
            codec: WireAudioCodec::Opus,
            sample_rate: frame.sample_rate,
            channels: frame.channels,
            samples_per_channel: per_channel as u16,
            bytes: self.scratch[..encoded_len].to_vec(),
        })
    }

    fn decode(&mut self, packet: &EncodedAudio) -> Result<AudioFrame, &'static str> {
        let per_channel = self.validate_packet_header(packet)?;
        let ch = packet.channels as usize;
        let mut pcm = vec![0i16; per_channel * ch];
        let decoded = self
            .decoder
            .decode_i16(&packet.bytes, per_channel, &mut pcm)
            .map_err(|_| "Error al decodificar paquete Opus")?;
        pcm.truncate(decoded * ch);
        Ok(AudioFrame {
            sample_rate: packet.sample_rate,
            channels: packet.channels,
            pcm,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_frame(
        sample_rate: u32,
        channels: u8,
        per_channel: usize,
        phase_offset: usize,
    ) -> AudioFrame {
        let mut pcm = Vec::with_capacity(per_channel * channels as usize);
        for i in 0..per_channel {
            let t = (phase_offset + i) as f32 / sample_rate as f32;
            let left = ((t * 440.0 * std::f32::consts::TAU).sin() * 14_000.0) as i16;
            pcm.push(left);
            if channels == 2 {
                let right = ((t * 880.0 * std::f32::consts::TAU).sin() * 10_000.0) as i16;
                pcm.push(right);
            }
        }
        AudioFrame {
            sample_rate,
            channels,
            pcm,
        }
    }

    fn rms(samples: &[i16]) -> f64 {
        let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
        (sum_sq / samples.len().max(1) as f64).sqrt()
    }

    #[test]
    fn config_validation_rejects_invalid_values() {
        assert!(OpusConfig::desktop_stereo().validate().is_ok());
        assert!(OpusConfig::voip_mono().validate().is_ok());
        assert!(
            OpusConfig {
                sample_rate: 44_100,
                ..OpusConfig::desktop_stereo()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpusConfig {
                channels: 3,
                ..OpusConfig::desktop_stereo()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpusConfig {
                bitrate_bps: 100,
                ..OpusConfig::desktop_stereo()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpusConfig {
                complexity: 11,
                ..OpusConfig::desktop_stereo()
            }
            .validate()
            .is_err()
        );
        assert!(
            OpusConfig {
                packet_loss_perc: 101,
                ..OpusConfig::desktop_stereo()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn opus_48khz_stereo_20ms_roundtrip_compresses_and_preserves_energy() {
        let mut codec = OpusCodec::new(OpusConfig::desktop_stereo()).unwrap();
        assert_eq!(codec.codec_id(), WireAudioCodec::Opus);
        let mut total_encoded = 0usize;
        let mut total_raw = 0usize;
        let mut last_decoded = None;

        for idx in 0..8usize {
            let input = sine_frame(48_000, 2, 960, idx * 960);
            total_raw += input.pcm.len() * 2;
            let pkt = codec.encode(&input).unwrap();
            assert_eq!(pkt.codec, WireAudioCodec::Opus);
            assert_eq!(pkt.samples_per_channel, 960);
            assert!(pkt.bytes.len() <= MAX_OPUS_PACKET_BYTES);
            total_encoded += pkt.bytes.len();
            let decoded = codec.decode(&pkt).unwrap();
            assert_eq!(decoded.pcm.len(), 960 * 2);
            last_decoded = Some(decoded);
        }

        // 64 kbps stereo 20 ms = ~160 bytes vs 3840 bytes raw (>10x smaller).
        assert!(
            total_encoded * 6 < total_raw,
            "compression weaker than expected: encoded={total_encoded}, raw={total_raw}"
        );
        let energy = rms(&last_decoded.unwrap().pcm);
        assert!(energy > 3_000.0, "decoded signal energy too low: {energy}");
    }

    #[test]
    fn opus_mono_bitrate_change_plc_and_fec_work_without_hardware() {
        let mut codec = OpusCodec::new(OpusConfig::voip_mono()).unwrap();
        let mut last_pkt = None;
        for idx in 0..4usize {
            let input = sine_frame(48_000, 1, 960, idx * 960);
            let pkt = codec.encode(&input).unwrap();
            let _ = codec.decode(&pkt).unwrap();
            last_pkt = Some(pkt);
        }

        codec.set_bitrate(24_000).unwrap();
        assert!(codec.bitrate_bps() <= 24_000);
        codec.set_bitrate(96_000).unwrap();
        assert_eq!(codec.bitrate_bps(), 96_000);
        assert!(codec.set_bitrate(100).is_err());

        let plc = codec.decode_plc(960).unwrap();
        assert_eq!(plc.sample_rate, 48_000);
        assert_eq!(plc.channels, 1);
        assert_eq!(plc.pcm.len(), 960);

        let fec = codec.decode_fec(&last_pkt.unwrap(), 960).unwrap();
        assert_eq!(fec.pcm.len(), 960);
    }

    #[test]
    fn opus_rejects_mismatched_and_corrupt_inputs() {
        let mut codec = OpusCodec::new(OpusConfig::desktop_stereo()).unwrap();
        let bad_rate = sine_frame(44_100, 2, 882, 0);
        assert!(codec.encode(&bad_rate).is_err());

        let bad_len = sine_frame(48_000, 2, 500, 0);
        assert!(codec.encode(&bad_len).is_err());

        let bad_codec_pkt = EncodedAudio {
            codec: WireAudioCodec::ImaAdpcm,
            sample_rate: 48_000,
            channels: 2,
            samples_per_channel: 960,
            bytes: vec![1, 2, 3],
        };
        assert!(codec.decode(&bad_codec_pkt).is_err());

        let empty_pkt = EncodedAudio {
            codec: WireAudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
            samples_per_channel: 960,
            bytes: vec![],
        };
        assert!(codec.decode(&empty_pkt).is_err());

        let wrong_ch = EncodedAudio {
            codec: WireAudioCodec::Opus,
            sample_rate: 48_000,
            channels: 1,
            samples_per_channel: 960,
            bytes: vec![0xFC, 0x00, 0x00],
        };
        assert!(codec.decode(&wrong_ch).is_err());

        let oversized = EncodedAudio {
            codec: WireAudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
            samples_per_channel: 960,
            bytes: vec![0u8; MAX_AUDIO_PACKET_BYTES + 1],
        };
        assert!(codec.decode(&oversized).is_err());
    }
}
