// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Real-time audio codec traits, pure-Rust packet-loss-resilient IMA ADPCM and Opus codecs
//! (zero C/CMake dependencies), resampling/chunking, optional `cpal` device I/O,
//! permission guard (`Action::Audio`), and bounded jitter buffer.

#[cfg(feature = "device")]
pub mod device;
#[cfg(feature = "opus")]
pub mod opus_codec;
pub mod resample;
#[cfg(windows)]
pub mod wasapi;
pub mod wire;

#[cfg(feature = "device")]
pub use device::{
    AudioDeviceInfo, CpalCapturer, CpalPlayer, list_input_devices, list_output_devices,
};
#[cfg(feature = "opus")]
pub use opus_codec::{MAX_OPUS_PACKET_BYTES, OpusApplication, OpusCodec, OpusConfig};
pub use resample::{
    AudioFrameChunker, OPUS_FRAME_MS, OPUS_FRAME_SAMPLES_PER_CHANNEL, OPUS_SAMPLE_RATE,
    convert_channels_i16, linear_resample_i16, normalize_frame,
};
pub use wire::{decode_audio_packet, encode_audio_packet, receive_audio_packet};

use codedesk_application::authorize_audio;
use codedesk_domain::Session;
use codedesk_protocol::{
    MAX_AUDIO_CHANNELS, MAX_AUDIO_PACKET_BYTES, MAX_AUDIO_SAMPLE_RATE, MIN_AUDIO_SAMPLE_RATE,
    WireAudioCodec,
};
use std::collections::VecDeque;

const INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioFrame {
    pub sample_rate: u32,
    pub channels: u8,
    /// Interleaved 16-bit signed PCM samples.
    pub pcm: Vec<i16>,
}

impl AudioFrame {
    pub fn validate(&self) -> Result<usize, &'static str> {
        if !(1..=MAX_AUDIO_CHANNELS).contains(&self.channels) {
            return Err("Número de canales de audio inválido");
        }
        if !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&self.sample_rate) {
            return Err("Frecuencia de muestreo fuera de rango");
        }
        let ch = self.channels as usize;
        if self.pcm.is_empty() || !self.pcm.len().is_multiple_of(ch) {
            return Err("Cuadro PCM vacío o desalineado");
        }
        let per_channel = self.pcm.len() / ch;
        if per_channel > 4800 {
            return Err("Cuadro de audio demasiado largo");
        }
        Ok(per_channel)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedAudio {
    pub codec: WireAudioCodec,
    pub sample_rate: u32,
    pub channels: u8,
    pub samples_per_channel: u16,
    pub bytes: Vec<u8>,
}

pub trait AudioCodec: Send {
    fn codec_id(&self) -> WireAudioCodec;
    fn encode(&mut self, frame: &AudioFrame) -> Result<EncodedAudio, &'static str>;
    fn decode(&mut self, packet: &EncodedAudio) -> Result<AudioFrame, &'static str>;
}

pub trait AudioCapturer: Send {
    fn next_frame(&mut self) -> Result<Option<AudioFrame>, String>;
}

pub trait AudioPlayer: Send {
    fn push_frame(&mut self, frame: &AudioFrame) -> Result<(), String>;
}

/// Checks `Action::Audio` on the host before capturing or playing any audio frame.
pub fn guard_audio_frame(session: &Session, frame: &AudioFrame) -> Result<(), String> {
    authorize_audio(session)?;
    frame.validate()?;
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct AdpcmState {
    predictor: i32,
    step_index: i32,
}

fn adpcm_encode_sample(sample: i16, state: &mut AdpcmState) -> u8 {
    let step = STEP_TABLE[state.step_index as usize];
    let mut diff = sample as i32 - state.predictor;
    let mut code = 0u8;
    if diff < 0 {
        code = 8;
        diff = -diff;
    }
    let mut delta = step >> 3;
    if diff >= step {
        code |= 4;
        diff -= step;
        delta += step;
    }
    if diff >= step >> 1 {
        code |= 2;
        diff -= step >> 1;
        delta += step >> 1;
    }
    if diff >= step >> 2 {
        code |= 1;
        delta += step >> 2;
    }
    state.predictor = if code & 8 != 0 {
        state.predictor - delta
    } else {
        state.predictor + delta
    }
    .clamp(i16::MIN as i32, i16::MAX as i32);
    state.step_index = (state.step_index + INDEX_TABLE[code as usize]).clamp(0, 88);
    code
}

fn adpcm_decode_nibble(nibble: u8, state: &mut AdpcmState) -> i16 {
    let step = STEP_TABLE[state.step_index as usize];
    let mut delta = step >> 3;
    if nibble & 4 != 0 {
        delta += step;
    }
    if nibble & 2 != 0 {
        delta += step >> 1;
    }
    if nibble & 1 != 0 {
        delta += step >> 2;
    }
    state.predictor = if nibble & 8 != 0 {
        state.predictor - delta
    } else {
        state.predictor + delta
    }
    .clamp(i16::MIN as i32, i16::MAX as i32);
    state.step_index = (state.step_index + INDEX_TABLE[(nibble & 0x0F) as usize]).clamp(0, 88);
    state.predictor as i16
}

/// Self-contained per-packet IMA ADPCM codec: each packet embeds its initial predictor/step
/// state (4 bytes per channel) so a dropped packet never corrupts subsequent audio frames.
#[derive(Default)]
pub struct ImaAdpcmCodec {
    step_indices: [i32; 2],
}

impl AudioCodec for ImaAdpcmCodec {
    fn codec_id(&self) -> WireAudioCodec {
        WireAudioCodec::ImaAdpcm
    }

    fn encode(&mut self, frame: &AudioFrame) -> Result<EncodedAudio, &'static str> {
        let per_channel = frame.validate()?;
        let ch = frame.channels as usize;
        let tail_samples = per_channel.saturating_sub(1);
        let nibbles = tail_samples * ch;
        let payload_len = ch * 4 + nibbles.div_ceil(2);
        if payload_len > MAX_AUDIO_PACKET_BYTES {
            return Err("Paquete ADPCM supera el límite permitido");
        }
        let mut bytes = Vec::with_capacity(payload_len);
        let mut states = [AdpcmState::default(); 2];
        for c in 0..ch {
            let initial = frame.pcm[c];
            let step_index = self.step_indices[c].clamp(0, 88);
            states[c] = AdpcmState {
                predictor: initial as i32,
                step_index,
            };
            bytes.extend_from_slice(&initial.to_le_bytes());
            bytes.push(step_index as u8);
            bytes.push(0); // reserved
        }
        let mut pending: Option<u8> = None;
        for i in 1..per_channel {
            for c in 0..ch {
                let nibble = adpcm_encode_sample(frame.pcm[i * ch + c], &mut states[c]);
                if let Some(low) = pending.take() {
                    bytes.push(low | (nibble << 4));
                } else {
                    pending = Some(nibble);
                }
            }
        }
        if let Some(low) = pending {
            bytes.push(low);
        }
        for c in 0..ch {
            self.step_indices[c] = states[c].step_index;
        }
        Ok(EncodedAudio {
            codec: WireAudioCodec::ImaAdpcm,
            sample_rate: frame.sample_rate,
            channels: frame.channels,
            samples_per_channel: per_channel as u16,
            bytes,
        })
    }

    fn decode(&mut self, packet: &EncodedAudio) -> Result<AudioFrame, &'static str> {
        if packet.codec != WireAudioCodec::ImaAdpcm {
            return Err("Códec incompatible para ImaAdpcmCodec");
        }
        if !(1..=MAX_AUDIO_CHANNELS).contains(&packet.channels) {
            return Err("Número de canales inválido");
        }
        if !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&packet.sample_rate) {
            return Err("Frecuencia de muestreo fuera de rango");
        }
        let per_channel = packet.samples_per_channel as usize;
        if per_channel == 0 || per_channel > 4800 {
            return Err("Cantidad de muestras por canal inválida");
        }
        let ch = packet.channels as usize;
        let expected_len = ch * 4 + (per_channel.saturating_sub(1) * ch).div_ceil(2);
        if packet.bytes.len() != expected_len || packet.bytes.len() > MAX_AUDIO_PACKET_BYTES {
            return Err("Longitud de paquete ADPCM inconsistente");
        }
        let mut states = [AdpcmState::default(); 2];
        let mut pcm = Vec::with_capacity(per_channel * ch);
        for c in 0..ch {
            let base = c * 4;
            let predictor = i16::from_le_bytes([packet.bytes[base], packet.bytes[base + 1]]) as i32;
            let step_index = packet.bytes[base + 2];
            if step_index > 88 || packet.bytes[base + 3] != 0 {
                return Err("Estado ADPCM inválido");
            }
            states[c] = AdpcmState {
                predictor,
                step_index: step_index as i32,
            };
            pcm.push(predictor as i16);
        }
        let nibble_bytes = &packet.bytes[ch * 4..];
        let mut nibble_idx = 0usize;
        for _ in 1..per_channel {
            for c in 0..ch {
                let byte = nibble_bytes[nibble_idx / 2];
                let nibble = if nibble_idx.is_multiple_of(2) {
                    byte & 0x0F
                } else {
                    (byte >> 4) & 0x0F
                };
                nibble_idx += 1;
                pcm.push(adpcm_decode_nibble(nibble, &mut states[c]));
            }
        }
        Ok(AudioFrame {
            sample_rate: packet.sample_rate,
            channels: packet.channels,
            pcm,
        })
    }
}

/// Bounded audio jitter queue preventing latency accumulation under bursts.
pub struct JitterBuffer {
    max_packets: usize,
    last_seq: Option<u32>,
    queue: VecDeque<(u32, AudioFrame)>,
    pub dropped_overflow: u64,
    pub dropped_stale: u64,
}
impl JitterBuffer {
    pub fn new(max_packets: usize) -> Self {
        Self {
            max_packets: max_packets.clamp(1, 32),
            last_seq: None,
            queue: VecDeque::new(),
            dropped_overflow: 0,
            dropped_stale: 0,
        }
    }
    pub fn push(&mut self, seq: u32, frame: AudioFrame) {
        if let Some(last) = self.last_seq {
            // Wrap-aware signed delta check.
            if (seq.wrapping_sub(last) as i32) <= 0 {
                self.dropped_stale += 1;
                return;
            }
        }
        self.last_seq = Some(seq);
        if self.queue.len() >= self.max_packets {
            self.queue.pop_front();
            self.dropped_overflow += 1;
        }
        self.queue.push_back((seq, frame));
    }
    pub fn pop(&mut self) -> Option<AudioFrame> {
        self.queue.pop_front().map(|(_, frame)| frame)
    }
    pub fn len(&self) -> usize {
        self.queue.len()
    }
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::{DeviceId, Permissions};

    #[test]
    fn ima_adpcm_stereo_roundtrip_compresses_4x_with_high_fidelity() {
        let mut codec = ImaAdpcmCodec::default();
        let sample_rate = 48_000u32;
        let frames = 960usize; // 20 ms stereo
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / sample_rate as f32;
            let left = (t * 440.0 * std::f32::consts::TAU).sin() * 14000.0;
            let right = (t * 880.0 * std::f32::consts::TAU).sin() * 10000.0;
            pcm.push(left as i16);
            pcm.push(right as i16);
        }
        let input = AudioFrame {
            sample_rate,
            channels: 2,
            pcm: pcm.clone(),
        };
        let encoded = codec.encode(&input).unwrap();
        let raw_bytes = pcm.len() * 2;
        // ~4x compression (plus 8-byte independent state header).
        assert!(encoded.bytes.len() * 3 < raw_bytes);
        let decoded = codec.decode(&encoded).unwrap();
        assert_eq!(decoded.pcm.len(), pcm.len());
        let mean_abs_err: f64 = pcm
            .iter()
            .zip(&decoded.pcm)
            .map(|(a, b)| (*a as f64 - *b as f64).abs())
            .sum::<f64>()
            / pcm.len() as f64;
        assert!(mean_abs_err < 700.0, "MAE too high: {mean_abs_err}");

        // Packet-loss resilience: decoding the next packet with a fresh decoder still succeeds cleanly.
        let encoded2 = codec.encode(&input).unwrap();
        let mut fresh = ImaAdpcmCodec::default();
        assert_eq!(fresh.decode(&encoded2).unwrap().pcm.len(), pcm.len());

        // Rejects truncated / corrupt packets.
        let mut bad = encoded;
        bad.bytes.pop();
        assert!(codec.decode(&bad).is_err());
    }

    #[test]
    fn jitter_buffer_and_audio_permission_guard_enforce_limits() {
        let local = DeviceId::parse("482917305").unwrap();
        let peer = DeviceId::parse("731204556").unwrap();
        let mut view = Session::request(&local, peer.clone(), Permissions::VIEW).unwrap();
        view.authenticate().unwrap();
        view.accept(Permissions::VIEW).unwrap();
        let sample = AudioFrame {
            sample_rate: 48_000,
            channels: 1,
            pcm: vec![0; 480],
        };
        assert!(guard_audio_frame(&view, &sample).is_err());

        let audio_perms = Permissions {
            audio: true,
            ..Permissions::VIEW
        };
        let mut audio = Session::request(&local, peer, audio_perms).unwrap();
        audio.authenticate().unwrap();
        audio.accept(audio_perms).unwrap();
        assert!(guard_audio_frame(&audio, &sample).is_ok());

        let mut jb = JitterBuffer::new(2);
        jb.push(1, sample.clone());
        jb.push(1, sample.clone()); // stale duplicate
        jb.push(2, sample.clone());
        jb.push(3, sample); // overflows, drops seq 1
        assert_eq!(jb.len(), 2);
        assert_eq!(jb.dropped_stale, 1);
        assert_eq!(jb.dropped_overflow, 1);
        assert!(jb.pop().is_some());
    }
}
