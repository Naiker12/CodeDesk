// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Pure-Rust channel conversion, linear resampling, and fixed-frame chunking for PCM i16 audio.
//! Bridges arbitrary OS audio callback sizes/rates (e.g. 44.1 kHz, 512 samples) to fixed Opus frames.

use crate::AudioFrame;
use codedesk_protocol::{MAX_AUDIO_CHANNELS, MAX_AUDIO_SAMPLE_RATE, MIN_AUDIO_SAMPLE_RATE};
use std::collections::VecDeque;

/// Standard fullband Opus sample rate used for CodeDesk remote audio.
pub const OPUS_SAMPLE_RATE: u32 = 48_000;
/// Standard Opus frame duration in milliseconds.
pub const OPUS_FRAME_MS: u32 = 20;
/// Samples per channel in a 20 ms frame at 48 kHz (`48_000 * 20 / 1_000`).
pub const OPUS_FRAME_SAMPLES_PER_CHANNEL: usize = 960;

fn validate_channels(channels: u8) -> Result<usize, &'static str> {
    if !(1..=MAX_AUDIO_CHANNELS).contains(&channels) {
        return Err("Número de canales de audio inválido");
    }
    Ok(channels as usize)
}

fn validate_sample_rate(rate: u32) -> Result<(), &'static str> {
    if !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&rate) {
        return Err("Frecuencia de muestreo fuera de rango");
    }
    Ok(())
}

/// Converts interleaved `i16` PCM between mono (1) and stereo (2).
pub fn convert_channels_i16(
    pcm: &[i16],
    src_channels: u8,
    dst_channels: u8,
) -> Result<Vec<i16>, &'static str> {
    let src_ch = validate_channels(src_channels)?;
    let dst_ch = validate_channels(dst_channels)?;
    if !pcm.len().is_multiple_of(src_ch) {
        return Err("Cuadro PCM desalineado respecto a sus canales");
    }
    if src_ch == dst_ch {
        return Ok(pcm.to_vec());
    }
    let frames = pcm.len() / src_ch;
    let mut out = Vec::with_capacity(frames * dst_ch);
    match (src_ch, dst_ch) {
        (1, 2) => {
            for &sample in pcm {
                out.push(sample);
                out.push(sample);
            }
        }
        (2, 1) => {
            for pair in pcm.as_chunks::<2>().0 {
                let mixed = (i32::from(pair[0]) + i32::from(pair[1])) / 2;
                out.push(mixed as i16);
            }
        }
        _ => return Err("Conversión de canales no soportada"),
    }
    Ok(out)
}

/// Linearly resamples interleaved `i16` PCM from `src_rate` to `dst_rate`.
pub fn linear_resample_i16(
    pcm: &[i16],
    channels: u8,
    src_rate: u32,
    dst_rate: u32,
) -> Result<Vec<i16>, &'static str> {
    let ch = validate_channels(channels)?;
    validate_sample_rate(src_rate)?;
    validate_sample_rate(dst_rate)?;
    if !pcm.len().is_multiple_of(ch) {
        return Err("Cuadro PCM desalineado respecto a sus canales");
    }
    if pcm.is_empty() {
        return Ok(Vec::new());
    }
    if src_rate == dst_rate {
        return Ok(pcm.to_vec());
    }

    let in_frames = pcm.len() / ch;
    let out_frames =
        ((in_frames as u64 * u64::from(dst_rate)).div_ceil(u64::from(src_rate))).max(1) as usize;
    let mut out = Vec::with_capacity(out_frames * ch);
    let ratio = src_rate as f64 / dst_rate as f64;
    let max_idx = in_frames - 1;

    for i in 0..out_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(max_idx);
        let idx1 = (idx0 + 1).min(max_idx);
        let frac = (pos - idx0 as f64).clamp(0.0, 1.0);
        for c in 0..ch {
            let s0 = f64::from(pcm[idx0 * ch + c]);
            let s1 = f64::from(pcm[idx1 * ch + c]);
            let val = s0 + (s1 - s0) * frac;
            out.push(val.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16);
        }
    }
    Ok(out)
}

/// Resamples and adapts channels of an [`AudioFrame`] to the requested target format.
pub fn normalize_frame(
    frame: &AudioFrame,
    dst_rate: u32,
    dst_channels: u8,
) -> Result<AudioFrame, &'static str> {
    frame.validate()?;
    validate_sample_rate(dst_rate)?;
    validate_channels(dst_channels)?;

    if frame.sample_rate == dst_rate && frame.channels == dst_channels {
        return Ok(frame.clone());
    }

    let converted = convert_channels_i16(&frame.pcm, frame.channels, dst_channels)?;
    let resampled = linear_resample_i16(&converted, dst_channels, frame.sample_rate, dst_rate)?;
    Ok(AudioFrame {
        sample_rate: dst_rate,
        channels: dst_channels,
        pcm: resampled,
    })
}

/// Bounded accumulator that normalizes variable-size PCM chunks into fixed-duration [`AudioFrame`]s.
/// When the internal queue exceeds `max_buffered_frames`, the oldest whole frames are dropped
/// so end-to-end audio latency cannot grow unbounded.
pub struct AudioFrameChunker {
    target_rate: u32,
    target_channels: u8,
    frame_samples_per_channel: usize,
    max_buffered_samples: usize,
    buffer: VecDeque<i16>,
    pub dropped_frames: u64,
}

impl AudioFrameChunker {
    pub fn new(
        target_rate: u32,
        target_channels: u8,
        frame_samples_per_channel: usize,
        max_buffered_frames: usize,
    ) -> Result<Self, &'static str> {
        validate_sample_rate(target_rate)?;
        let ch = validate_channels(target_channels)?;
        if frame_samples_per_channel == 0 || frame_samples_per_channel > 4800 {
            return Err("Tamaño de cuadro inválido para chunker");
        }
        let max_frames = max_buffered_frames.clamp(1, 32);
        let frame_total_samples = frame_samples_per_channel * ch;
        Ok(Self {
            target_rate,
            target_channels,
            frame_samples_per_channel,
            max_buffered_samples: frame_total_samples * max_frames,
            buffer: VecDeque::with_capacity(frame_total_samples * max_frames),
            dropped_frames: 0,
        })
    }

    /// Standard 48 kHz / 20 ms chunker holding at most 6 buffered frames (120 ms).
    pub fn for_opus_20ms(channels: u8) -> Result<Self, &'static str> {
        Self::new(
            OPUS_SAMPLE_RATE,
            channels,
            OPUS_FRAME_SAMPLES_PER_CHANNEL,
            6,
        )
    }

    pub fn push_raw(
        &mut self,
        pcm: &[i16],
        sample_rate: u32,
        channels: u8,
    ) -> Result<(), &'static str> {
        if pcm.is_empty() {
            return Ok(());
        }
        let converted = convert_channels_i16(pcm, channels, self.target_channels)?;
        let resampled = linear_resample_i16(
            &converted,
            self.target_channels,
            sample_rate,
            self.target_rate,
        )?;
        self.buffer.extend(resampled);

        let frame_total_samples = self.frame_samples_per_channel * self.target_channels as usize;
        while self.buffer.len() > self.max_buffered_samples {
            let drain_count = frame_total_samples.min(self.buffer.len());
            self.buffer.drain(..drain_count);
            self.dropped_frames += 1;
        }
        Ok(())
    }

    pub fn push_frame(&mut self, frame: &AudioFrame) -> Result<(), &'static str> {
        frame.validate()?;
        self.push_raw(&frame.pcm, frame.sample_rate, frame.channels)
    }

    pub fn pop_frame(&mut self) -> Option<AudioFrame> {
        let needed = self.frame_samples_per_channel * self.target_channels as usize;
        if self.buffer.len() < needed {
            return None;
        }
        let pcm: Vec<i16> = self.buffer.drain(..needed).collect();
        Some(AudioFrame {
            sample_rate: self.target_rate,
            channels: self.target_channels,
            pcm,
        })
    }

    pub fn buffered_samples(&self) -> usize {
        self.buffer.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_conversion_handles_mono_and_stereo() {
        let mono = vec![100i16, -200, 3000];
        let stereo = convert_channels_i16(&mono, 1, 2).unwrap();
        assert_eq!(stereo, vec![100, 100, -200, -200, 3000, 3000]);

        let back = convert_channels_i16(&stereo, 2, 1).unwrap();
        assert_eq!(back, mono);

        let asym = vec![1000i16, -1000, 500, 1500];
        assert_eq!(convert_channels_i16(&asym, 2, 1).unwrap(), vec![0, 1000]);

        assert!(convert_channels_i16(&[1, 2, 3], 2, 1).is_err());
        assert!(convert_channels_i16(&[1, 2], 3, 1).is_err());
    }

    #[test]
    fn linear_resampler_converts_44100_and_48000_cleanly() {
        let in_frames = 441usize; // 10 ms at 44.1 kHz
        let mut pcm = Vec::with_capacity(in_frames * 2);
        for i in 0..in_frames {
            let t = i as f32 / 44_100.0;
            let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16;
            pcm.push(sample);
            pcm.push(-sample);
        }
        let up = linear_resample_i16(&pcm, 2, 44_100, 48_000).unwrap();
        assert_eq!(up.len(), 480 * 2);
        assert!(up.iter().any(|&s| s != 0));

        let down = linear_resample_i16(&up, 2, 48_000, 44_100).unwrap();
        assert_eq!(down.len(), 441 * 2);

        let identity = linear_resample_i16(&pcm, 2, 44_100, 44_100).unwrap();
        assert_eq!(identity, pcm);
        assert!(linear_resample_i16(&pcm, 2, 1_000, 48_000).is_err());
    }

    #[test]
    fn chunker_emits_exact_20ms_frames_and_drops_oldest_on_overflow() {
        let mut chunker = AudioFrameChunker::new(OPUS_SAMPLE_RATE, 2, 960, 2).unwrap();
        // Push three 480-sample (10 ms) stereo chunks -> yields 1 full 20 ms frame + 10 ms buffered.
        let half = vec![1234i16; 480 * 2];
        chunker.push_raw(&half, 48_000, 2).unwrap();
        assert!(chunker.pop_frame().is_none());
        chunker.push_raw(&half, 48_000, 2).unwrap();
        let frame = chunker.pop_frame().unwrap();
        assert_eq!(frame.sample_rate, 48_000);
        assert_eq!(frame.channels, 2);
        assert_eq!(frame.pcm.len(), 960 * 2);
        assert!(chunker.pop_frame().is_none());

        // Overflow past max_buffered_frames = 2 drops oldest whole frame(s).
        let tagged = |v: i16| vec![v; 960 * 2];
        chunker.push_raw(&tagged(1), 48_000, 2).unwrap();
        chunker.push_raw(&tagged(2), 48_000, 2).unwrap();
        chunker.push_raw(&tagged(3), 48_000, 2).unwrap();
        assert_eq!(chunker.dropped_frames, 1);
        let first = chunker.pop_frame().unwrap();
        let second = chunker.pop_frame().unwrap();
        assert_eq!(first.pcm[0], 2);
        assert_eq!(second.pcm[0], 3);
        assert!(chunker.pop_frame().is_none());
    }
}
