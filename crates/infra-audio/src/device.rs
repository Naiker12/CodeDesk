// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! `cpal` audio capture/playback adapters behind [`AudioCapturer`] and [`AudioPlayer`].
//! Real-time audio callbacks never block on I/O or contention: capture uses bounded `try_send`
//! and playback uses `try_lock` with silence fallback and drop-oldest latency clamping.
//!
//! Security note: host audio capture must only be started after `Session::authorize(Action::Audio)`.
//! [`CpalCapturer::start_authorized`] enforces this check before opening any input device.

use crate::resample::{AudioFrameChunker, normalize_frame};
use crate::{AudioCapturer, AudioFrame, AudioPlayer};
use codedesk_application::authorize_audio;
use codedesk_domain::Session;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, DeviceId, SampleFormat, Stream, StreamConfig};
use std::collections::VecDeque;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};

/// Maximum raw device callback chunks buffered between capture callback and consumer.
const MAX_CAPTURE_QUEUE_CHUNKS: usize = 12;
/// Maximum playback buffer duration before oldest whole frames are dropped to cap latency.
const MAX_PLAYBACK_LATENCY_MS: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub id: String,
    pub is_default: bool,
}

fn collect_devices(is_input: bool) -> Result<Vec<AudioDeviceInfo>, String> {
    let host = cpal::default_host();
    let default_id = if is_input {
        host.default_input_device().and_then(|d| d.id().ok())
    } else {
        host.default_output_device().and_then(|d| d.id().ok())
    };
    let devices = if is_input {
        host.input_devices()
            .map_err(|e| format!("No se pudieron listar micrófonos: {e}"))?
            .collect::<Vec<_>>()
    } else {
        host.output_devices()
            .map_err(|e| format!("No se pudieron listar salidas de audio: {e}"))?
            .collect::<Vec<_>>()
    };

    let mut result = Vec::with_capacity(devices.len());
    for device in devices {
        let id = device
            .id()
            .map_err(|e| format!("Error leyendo ID de audio: {e}"))?;
        let name = device.to_string();
        let is_default = default_id.as_ref() == Some(&id);
        result.push(AudioDeviceInfo {
            name,
            id: id.to_string(),
            is_default,
        });
    }
    Ok(result)
}

pub fn list_input_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    collect_devices(true)
}

pub fn list_output_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    collect_devices(false)
}

fn resolve_device(device_id: Option<&str>, is_input: bool) -> Result<Device, String> {
    let host = cpal::default_host();
    if let Some(raw_id) = device_id {
        let parsed = DeviceId::from_str(raw_id)
            .map_err(|e| format!("Identificador de dispositivo de audio inválido: {e}"))?;
        host.device_by_id(&parsed)
            .ok_or_else(|| "No se encontró el dispositivo de audio solicitado".to_owned())
    } else if is_input {
        host.default_input_device()
            .ok_or_else(|| "No hay dispositivo de entrada de audio disponible".to_owned())
    } else {
        host.default_output_device()
            .ok_or_else(|| "No hay dispositivo de salida de audio disponible".to_owned())
    }
}

#[inline]
fn f32_to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
}

#[inline]
fn f64_to_i16(sample: f64) -> i16 {
    (sample.clamp(-1.0, 1.0) * f64::from(i16::MAX)).round() as i16
}

#[inline]
fn i16_to_f32(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0
}

#[inline]
fn i16_to_f64(sample: i16) -> f64 {
    f64::from(sample) / 32_768.0
}

fn push_capture_chunk(
    tx: &SyncSender<AudioFrame>,
    dropped: &AtomicU64,
    sample_rate: u32,
    channels: u8,
    pcm: Vec<i16>,
) {
    if pcm.is_empty() {
        return;
    }
    let frame = AudioFrame {
        sample_rate,
        channels,
        pcm,
    };
    if tx.try_send(frame).is_err() {
        dropped.fetch_add(1, Ordering::Relaxed);
    }
}

fn build_input_stream_for_format(
    device: &Device,
    config: StreamConfig,
    format: SampleFormat,
    tx: SyncSender<AudioFrame>,
    dropped: Arc<AtomicU64>,
    last_error: Arc<Mutex<Option<String>>>,
) -> Result<Stream, String> {
    let sample_rate = config.sample_rate;
    let channels =
        u8::try_from(config.channels).map_err(|_| "El dispositivo tiene demasiados canales")?;
    if channels == 0 || channels > 2 {
        return Err("Solo se admiten dispositivos mono o estéreo (1-2 canales)".to_owned());
    }

    let err_cb = {
        let last_error = Arc::clone(&last_error);
        move |err: cpal::Error| {
            if let Ok(mut slot) = last_error.lock() {
                *slot = Some(err.to_string());
            }
        }
    };

    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _| {
                let pcm = data.iter().copied().map(f32_to_i16).collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _| {
                push_capture_chunk(&tx, &dropped, sample_rate, channels, data.to_vec());
            },
            err_cb,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _| {
                let pcm = data
                    .iter()
                    .map(|&s| (i32::from(s) - 32_768) as i16)
                    .collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => device.build_input_stream(
            config,
            move |data: &[i32], _| {
                let pcm = data.iter().map(|&s| (s >> 16) as i16).collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        SampleFormat::F64 => device.build_input_stream(
            config,
            move |data: &[f64], _| {
                let pcm = data.iter().copied().map(f64_to_i16).collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        SampleFormat::I8 => device.build_input_stream(
            config,
            move |data: &[i8], _| {
                let pcm = data.iter().map(|&s| i16::from(s) << 8).collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        SampleFormat::U8 => device.build_input_stream(
            config,
            move |data: &[u8], _| {
                let pcm = data.iter().map(|&s| (i16::from(s) - 128) << 8).collect();
                push_capture_chunk(&tx, &dropped, sample_rate, channels, pcm);
            },
            err_cb,
            None,
        ),
        other => {
            return Err(format!(
                "Formato de muestra de captura no soportado: {other:?}"
            ));
        }
    };

    stream.map_err(|e| format!("No se pudo abrir el stream de captura: {e}"))
}

fn fill_output_slice<T, F>(
    out: &mut [T],
    silence: T,
    queue: &Mutex<VecDeque<i16>>,
    underrun_samples: &AtomicU64,
    convert: F,
) where
    T: Copy,
    F: Fn(i16) -> T,
{
    if let Ok(mut guard) = queue.try_lock() {
        for slot in out.iter_mut() {
            if let Some(sample) = guard.pop_front() {
                *slot = convert(sample);
            } else {
                *slot = silence;
                underrun_samples.fetch_add(1, Ordering::Relaxed);
            }
        }
    } else {
        out.fill(silence);
        underrun_samples.fetch_add(out.len() as u64, Ordering::Relaxed);
    }
}

fn build_output_stream_for_format(
    device: &Device,
    config: StreamConfig,
    format: SampleFormat,
    queue: Arc<Mutex<VecDeque<i16>>>,
    underrun_samples: Arc<AtomicU64>,
    last_error: Arc<Mutex<Option<String>>>,
) -> Result<Stream, String> {
    let err_cb = {
        let last_error = Arc::clone(&last_error);
        move |err: cpal::Error| {
            if let Ok(mut slot) = last_error.lock() {
                *slot = Some(err.to_string());
            }
        }
    };

    let stream = match format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |out: &mut [f32], _| {
                fill_output_slice(out, 0.0f32, &queue, &underrun_samples, i16_to_f32);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |out: &mut [i16], _| {
                fill_output_slice(out, 0i16, &queue, &underrun_samples, |s| s);
            },
            err_cb,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |out: &mut [u16], _| {
                fill_output_slice(out, 32_768u16, &queue, &underrun_samples, |s| {
                    (i32::from(s) + 32_768) as u16
                });
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => device.build_output_stream(
            config,
            move |out: &mut [i32], _| {
                fill_output_slice(out, 0i32, &queue, &underrun_samples, |s| i32::from(s) << 16);
            },
            err_cb,
            None,
        ),
        SampleFormat::F64 => device.build_output_stream(
            config,
            move |out: &mut [f64], _| {
                fill_output_slice(out, 0.0f64, &queue, &underrun_samples, i16_to_f64);
            },
            err_cb,
            None,
        ),
        SampleFormat::I8 => device.build_output_stream(
            config,
            move |out: &mut [i8], _| {
                fill_output_slice(out, 0i8, &queue, &underrun_samples, |s| (s >> 8) as i8);
            },
            err_cb,
            None,
        ),
        SampleFormat::U8 => device.build_output_stream(
            config,
            move |out: &mut [u8], _| {
                fill_output_slice(out, 128u8, &queue, &underrun_samples, |s| {
                    ((s >> 8) + 128) as u8
                });
            },
            err_cb,
            None,
        ),
        other => {
            return Err(format!(
                "Formato de muestra de salida no soportado: {other:?}"
            ));
        }
    };

    stream.map_err(|e| format!("No se pudo abrir el stream de salida: {e}"))
}

/// Live OS audio capture stream implementing [`AudioCapturer`].
pub struct CpalCapturer {
    _stream: Stream,
    rx: Receiver<AudioFrame>,
    chunker: AudioFrameChunker,
    device_name: String,
    dropped_chunks: Arc<AtomicU64>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl CpalCapturer {
    /// Verifies `Action::Audio` on `session` before opening the input device.
    pub fn start_authorized(
        session: &Session,
        device_id: Option<&str>,
        target_sample_rate: u32,
        target_channels: u8,
        frame_samples_per_channel: usize,
    ) -> Result<Self, String> {
        authorize_audio(session)?;
        let device = resolve_device(device_id, true)?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("No se pudo leer la configuración de entrada: {e}"))?;
        let chunker = AudioFrameChunker::new(
            target_sample_rate,
            target_channels,
            frame_samples_per_channel,
            6,
        )?;
        let (tx, rx) = mpsc::sync_channel(MAX_CAPTURE_QUEUE_CHUNKS);
        let dropped_chunks = Arc::new(AtomicU64::new(0));
        let last_error = Arc::new(Mutex::new(None));
        let device_name = device.to_string();

        let stream = build_input_stream_for_format(
            &device,
            supported.config(),
            supported.sample_format(),
            tx,
            Arc::clone(&dropped_chunks),
            Arc::clone(&last_error),
        )?;
        stream
            .play()
            .map_err(|e| format!("No se pudo iniciar la captura de audio: {e}"))?;

        Ok(Self {
            _stream: stream,
            rx,
            chunker,
            device_name,
            dropped_chunks,
            last_error,
        })
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn dropped_chunks(&self) -> u64 {
        self.dropped_chunks.load(Ordering::Relaxed)
    }

    pub fn dropped_frames(&self) -> u64 {
        self.chunker.dropped_frames
    }

    pub fn take_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|mut slot| slot.take())
    }
}

impl AudioCapturer for CpalCapturer {
    fn next_frame(&mut self) -> Result<Option<AudioFrame>, String> {
        if let Some(err) = self.take_error() {
            return Err(format!("Error en captura de audio: {err}"));
        }
        loop {
            match self.rx.try_recv() {
                Ok(chunk) => self.chunker.push_frame(&chunk)?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err("El stream de captura de audio se cerró".to_owned());
                }
            }
        }
        Ok(self.chunker.pop_frame())
    }
}

/// Live OS audio playback stream implementing [`AudioPlayer`] with bounded drop-oldest queue.
pub struct CpalPlayer {
    _stream: Stream,
    queue: Arc<Mutex<VecDeque<i16>>>,
    device_name: String,
    device_rate: u32,
    device_channels: u8,
    max_buffered_samples: usize,
    dropped_frames: AtomicU64,
    underrun_samples: Arc<AtomicU64>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl CpalPlayer {
    pub fn start(device_id: Option<&str>) -> Result<Self, String> {
        let device = resolve_device(device_id, false)?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("No se pudo leer la configuración de salida: {e}"))?;
        let device_rate = supported.sample_rate();
        let device_channels = u8::try_from(supported.channels())
            .map_err(|_| "La salida de audio tiene demasiados canales")?;
        if device_channels == 0 || device_channels > 2 {
            return Err("Solo se admiten salidas mono o estéreo (1-2 canales)".to_owned());
        }

        let max_frames = (device_rate as usize * MAX_PLAYBACK_LATENCY_MS / 1_000).max(960);
        let max_buffered_samples = max_frames * usize::from(device_channels);
        let queue = Arc::new(Mutex::new(VecDeque::with_capacity(max_buffered_samples)));
        let underrun_samples = Arc::new(AtomicU64::new(0));
        let last_error = Arc::new(Mutex::new(None));
        let device_name = device.to_string();

        let stream = build_output_stream_for_format(
            &device,
            supported.config(),
            supported.sample_format(),
            Arc::clone(&queue),
            Arc::clone(&underrun_samples),
            Arc::clone(&last_error),
        )?;
        stream
            .play()
            .map_err(|e| format!("No se pudo iniciar la reproducción de audio: {e}"))?;

        Ok(Self {
            _stream: stream,
            queue,
            device_name,
            device_rate,
            device_channels,
            max_buffered_samples,
            dropped_frames: AtomicU64::new(0),
            underrun_samples,
            last_error,
        })
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn device_sample_rate(&self) -> u32 {
        self.device_rate
    }

    pub fn device_channels(&self) -> u8 {
        self.device_channels
    }

    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames.load(Ordering::Relaxed)
    }

    pub fn underrun_samples(&self) -> u64 {
        self.underrun_samples.load(Ordering::Relaxed)
    }

    pub fn take_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|mut slot| slot.take())
    }
}

impl AudioPlayer for CpalPlayer {
    fn push_frame(&mut self, frame: &AudioFrame) -> Result<(), String> {
        if let Some(err) = self.take_error() {
            return Err(format!("Error en reproducción de audio: {err}"));
        }
        let converted = normalize_frame(frame, self.device_rate, self.device_channels)?;
        let mut guard = self
            .queue
            .lock()
            .map_err(|_| "Cola de reproducción de audio bloqueada".to_owned())?;
        guard.extend(converted.pcm);

        let ch = usize::from(self.device_channels);
        if guard.len() > self.max_buffered_samples {
            let excess = guard.len() - self.max_buffered_samples;
            let drop_samples = (excess.div_ceil(ch) * ch).min(guard.len());
            guard.drain(..drop_samples);
            self.dropped_frames.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }
}
