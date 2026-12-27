// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Windows WASAPI loopback system-audio capturer and shared-mode audio player.
//! Uses `windows 0.62` COM APIs directly (zero C/CMake dependencies).
//! All COM/WASAPI objects stay pinned to a dedicated worker thread so the public
//! handles implement `Send` soundly without `unsafe impl Send`.
//!
//! Security note: host audio capture must only be started after `Session::authorize(Action::Audio)`.

use crate::{AudioCapturer, AudioFrame, AudioPlayer};
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
            IAudioCaptureClient, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
            MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
    },
    core::GUID,
};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const BUFFER_DURATION_100NS: i64 = 1_000_000; // 100 ms shared buffer
const MAX_CAPTURE_QUEUE_FRAMES: usize = 12;
const MAX_PLAYBACK_QUEUE_FRAMES: usize = 12;
const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(4);

struct ComGuard(PhantomData<Rc<()>>);
impl ComGuard {
    fn new() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|e| format!("CoInitializeEx audio: {e}"))?;
        }
        Ok(Self(PhantomData))
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

#[derive(Clone, Copy)]
enum SampleFmt {
    Float32,
    Pcm16,
}

#[derive(Clone, Copy)]
struct EndpointFormat {
    sample_rate: u32,
    src_channels: usize,
    out_channels: u8,
    bytes_per_sample: usize,
    sample_fmt: SampleFmt,
}

unsafe fn parse_mix_format(raw: *const WAVEFORMATEX) -> Result<EndpointFormat, String> {
    if raw.is_null() {
        return Err("WASAPI devolvió WAVEFORMATEX nulo".into());
    }
    let wf = unsafe { std::ptr::read_unaligned(raw) };
    let sample_rate = wf.nSamplesPerSec;
    let src_channels = wf.nChannels as usize;
    let format_tag = wf.wFormatTag;
    let bits_per_sample = wf.wBitsPerSample;
    let cb_size = wf.cbSize;
    if !(8_000..=48_000).contains(&sample_rate) {
        return Err(format!(
            "Frecuencia de audio no soportada ({sample_rate} Hz; usa 8–48 kHz)"
        ));
    }
    if src_channels == 0 {
        return Err("El dispositivo de audio reportó 0 canales".into());
    }
    let sample_fmt = if format_tag == WAVE_FORMAT_IEEE_FLOAT && bits_per_sample == 32 {
        SampleFmt::Float32
    } else if format_tag == WAVE_FORMAT_PCM && bits_per_sample == 16 {
        SampleFmt::Pcm16
    } else if format_tag == WAVE_FORMAT_EXTENSIBLE && cb_size >= 22 {
        let sub_ptr = unsafe { (raw as *const u8).add(std::mem::size_of::<WAVEFORMATEX>() + 6) };
        let sub = unsafe { std::ptr::read_unaligned(sub_ptr as *const GUID) };
        if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits_per_sample == 32 {
            SampleFmt::Float32
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits_per_sample == 16 {
            SampleFmt::Pcm16
        } else {
            return Err("Formato WASAPI extensible no soportado".into());
        }
    } else {
        return Err(format!(
            "Formato WASAPI no soportado (tag={format_tag}, bits={bits_per_sample})"
        ));
    };
    let bytes_per_sample = (bits_per_sample / 8) as usize;
    let out_channels = if src_channels >= 2 { 2 } else { 1 };
    Ok(EndpointFormat {
        sample_rate,
        src_channels,
        out_channels,
        bytes_per_sample,
        sample_fmt,
    })
}

fn open_default_render_client(flags: u32) -> Result<(IAudioClient, EndpointFormat), String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("Sin dispositivo de audio predeterminado: {e}"))?;
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioClient Activate: {e}"))?;
        let raw_fmt = client
            .GetMixFormat()
            .map_err(|e| format!("GetMixFormat: {e}"))?;
        let parsed = parse_mix_format(raw_fmt);
        let init_res = parsed.and_then(|fmt| {
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    flags,
                    BUFFER_DURATION_100NS,
                    0,
                    raw_fmt,
                    None,
                )
                .map_err(|e| format!("IAudioClient Initialize: {e}"))?;
            Ok(fmt)
        });
        CoTaskMemFree(Some(raw_fmt.cast()));
        Ok((client, init_res?))
    }
}

struct LoopbackInner {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    fmt: EndpointFormat,
    frame_samples_per_ch: usize,
    staging: Vec<i16>,
    _com: ComGuard,
}

impl LoopbackInner {
    fn start() -> Result<Self, String> {
        let com = ComGuard::new()?;
        let (client, fmt) = open_default_render_client(AUDCLNT_STREAMFLAGS_LOOPBACK)?;
        let capture: IAudioCaptureClient = unsafe {
            client
                .GetService()
                .map_err(|e| format!("IAudioCaptureClient: {e}"))?
        };
        unsafe {
            client
                .Start()
                .map_err(|e| format!("WASAPI loopback Start: {e}"))?;
        }
        // Keep encoded IMA ADPCM packets <= ~520 B so every packet fits any QUIC datagram MTU.
        let divisor = if fmt.out_channels == 2 { 100 } else { 50 };
        let frame_samples_per_ch = (fmt.sample_rate as usize / divisor).max(80);
        Ok(Self {
            client,
            capture,
            fmt,
            frame_samples_per_ch,
            staging: Vec::with_capacity(frame_samples_per_ch * fmt.out_channels as usize * 2),
            _com: com,
        })
    }

    fn poll_frame(&mut self) -> Result<Option<AudioFrame>, String> {
        let out_ch = self.fmt.out_channels as usize;
        let target_len = self.frame_samples_per_ch * out_ch;
        if self.staging.len() < target_len {
            unsafe {
                let mut packet_len = self
                    .capture
                    .GetNextPacketSize()
                    .map_err(|e| format!("GetNextPacketSize: {e}"))?;
                while packet_len > 0 {
                    let mut data_ptr = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    self.capture
                        .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                        .map_err(|e| format!("IAudioCaptureClient GetBuffer: {e}"))?;
                    let silent = flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                    if silent || data_ptr.is_null() {
                        self.staging
                            .resize(self.staging.len() + frames as usize * out_ch, 0);
                    } else {
                        let stride = self.fmt.src_channels * self.fmt.bytes_per_sample;
                        let slice = std::slice::from_raw_parts(data_ptr, frames as usize * stride);
                        for f in 0..frames as usize {
                            let row = &slice[f * stride..];
                            for c in 0..out_ch {
                                let off = c * self.fmt.bytes_per_sample;
                                let sample = match self.fmt.sample_fmt {
                                    SampleFmt::Float32 => {
                                        let v = f32::from_le_bytes(
                                            row[off..off + 4].try_into().unwrap(),
                                        );
                                        (v.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
                                    }
                                    SampleFmt::Pcm16 => {
                                        i16::from_le_bytes(row[off..off + 2].try_into().unwrap())
                                    }
                                };
                                self.staging.push(sample);
                            }
                        }
                    }
                    self.capture
                        .ReleaseBuffer(frames)
                        .map_err(|e| format!("ReleaseBuffer: {e}"))?;
                    // Cap staging to ~120 ms, aligned to whole frames so channels never swap.
                    let cap = target_len * 12;
                    if self.staging.len() > cap {
                        let excess = self.staging.len() - cap;
                        let drop_count = (excess.div_ceil(out_ch) * out_ch).min(self.staging.len());
                        self.staging.drain(..drop_count);
                    }
                    if self.staging.len() >= target_len {
                        break;
                    }
                    packet_len = self
                        .capture
                        .GetNextPacketSize()
                        .map_err(|e| format!("GetNextPacketSize: {e}"))?;
                }
            }
        }
        if self.staging.len() < target_len {
            return Ok(None);
        }
        let pcm: Vec<i16> = self.staging.drain(..target_len).collect();
        Ok(Some(AudioFrame {
            sample_rate: self.fmt.sample_rate,
            channels: self.fmt.out_channels,
            pcm,
        }))
    }
}

impl Drop for LoopbackInner {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// Captures system render output via WASAPI loopback on a dedicated MTA COM thread into
/// 10 ms (stereo) or 20 ms (mono) PCM16 frames sized for single QUIC datagrams.
pub struct WasapiLoopbackCapturer {
    rx: Receiver<Result<AudioFrame, String>>,
    format: (u32, u8),
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiLoopbackCapturer {
    pub fn start() -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(u32, u8), String>>(1);
        let (frame_tx, frame_rx) =
            mpsc::sync_channel::<Result<AudioFrame, String>>(MAX_CAPTURE_QUEUE_FRAMES);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let worker = thread::Builder::new()
            .name("codedesk-wasapi-capture".into())
            .spawn(move || {
                let mut inner = match LoopbackInner::start() {
                    Ok(inner) => {
                        let _ = ready_tx.send(Ok((inner.fmt.sample_rate, inner.fmt.out_channels)));
                        inner
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };
                while !stop_flag.load(Ordering::Relaxed) {
                    match inner.poll_frame() {
                        Ok(Some(frame)) => {
                            let _ = frame_tx.try_send(Ok(frame));
                        }
                        Ok(None) => thread::sleep(WORKER_POLL_INTERVAL),
                        Err(err) => {
                            let _ = frame_tx.try_send(Err(err));
                            break;
                        }
                    }
                }
            })
            .map_err(|e| format!("No se pudo crear el hilo de captura WASAPI: {e}"))?;

        let format = ready_rx
            .recv()
            .map_err(|_| "El hilo de captura WASAPI terminó inesperadamente".to_owned())??;

        Ok(Self {
            rx: frame_rx,
            format,
            stop,
            worker: Some(worker),
        })
    }

    pub fn format(&self) -> (u32, u8) {
        self.format
    }
}

impl Drop for WasapiLoopbackCapturer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl AudioCapturer for WasapiLoopbackCapturer {
    fn next_frame(&mut self) -> Result<Option<AudioFrame>, String> {
        match self.rx.try_recv() {
            Ok(Ok(frame)) => Ok(Some(frame)),
            Ok(Err(err)) => Err(err),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("La captura WASAPI se cerró".into()),
        }
    }
}

struct PlayerInner {
    client: IAudioClient,
    render: IAudioRenderClient,
    fmt: EndpointFormat,
    buffer_frames: u32,
    _com: ComGuard,
}

impl PlayerInner {
    fn start() -> Result<Self, String> {
        let com = ComGuard::new()?;
        let (client, fmt) = open_default_render_client(0)?;
        let buffer_frames = unsafe {
            client
                .GetBufferSize()
                .map_err(|e| format!("GetBufferSize: {e}"))?
        };
        let render: IAudioRenderClient = unsafe {
            client
                .GetService()
                .map_err(|e| format!("IAudioRenderClient: {e}"))?
        };
        unsafe {
            client
                .Start()
                .map_err(|e| format!("WASAPI render Start: {e}"))?;
        }
        Ok(Self {
            client,
            render,
            fmt,
            buffer_frames,
            _com: com,
        })
    }

    fn write_frame(&mut self, frame: &AudioFrame) -> Result<(), String> {
        let per_ch = frame.validate()?;
        let padding = unsafe {
            self.client
                .GetCurrentPadding()
                .map_err(|e| format!("GetCurrentPadding: {e}"))?
        };
        let available = self.buffer_frames.saturating_sub(padding) as usize;
        if available < per_ch {
            // Drop frame rather than blocking or growing playback latency.
            return Ok(());
        }
        let in_ch = frame.channels as usize;
        unsafe {
            let ptr = self
                .render
                .GetBuffer(per_ch as u32)
                .map_err(|e| format!("IAudioRenderClient GetBuffer: {e}"))?;
            if ptr.is_null() {
                let _ = self.render.ReleaseBuffer(0, 0);
                return Ok(());
            }
            let stride = self.fmt.src_channels * self.fmt.bytes_per_sample;
            let out = std::slice::from_raw_parts_mut(ptr, per_ch * stride);
            for f in 0..per_ch {
                let row = &mut out[f * stride..(f + 1) * stride];
                for c in 0..self.fmt.src_channels {
                    let src_c = if in_ch == 1 { 0 } else { c.min(in_ch - 1) };
                    let sample = frame.pcm[f * in_ch + src_c];
                    let off = c * self.fmt.bytes_per_sample;
                    if c >= 2 {
                        // Silence extra surround channels.
                        row[off..off + self.fmt.bytes_per_sample].fill(0);
                    } else {
                        match self.fmt.sample_fmt {
                            SampleFmt::Float32 => {
                                let v = sample as f32 / i16::MAX as f32;
                                row[off..off + 4].copy_from_slice(&v.to_le_bytes());
                            }
                            SampleFmt::Pcm16 => {
                                row[off..off + 2].copy_from_slice(&sample.to_le_bytes());
                            }
                        }
                    }
                }
            }
            self.render
                .ReleaseBuffer(per_ch as u32, 0)
                .map_err(|e| format!("ReleaseBuffer: {e}"))?;
        }
        Ok(())
    }
}

impl Drop for PlayerInner {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// Shared-mode WASAPI audio renderer pinned to a dedicated MTA COM thread accepting PCM16 frames.
pub struct WasapiAudioPlayer {
    tx: Option<SyncSender<AudioFrame>>,
    last_error: Receiver<String>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiAudioPlayer {
    pub fn start() -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let (frame_tx, frame_rx) = mpsc::sync_channel::<AudioFrame>(MAX_PLAYBACK_QUEUE_FRAMES);
        let (err_tx, err_rx) = mpsc::sync_channel::<String>(1);

        let worker = thread::Builder::new()
            .name("codedesk-wasapi-render".into())
            .spawn(move || {
                let mut inner = match PlayerInner::start() {
                    Ok(inner) => {
                        let _ = ready_tx.send(Ok(()));
                        inner
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };
                while let Ok(frame) = frame_rx.recv() {
                    if let Err(err) = inner.write_frame(&frame) {
                        let _ = err_tx.try_send(err);
                        break;
                    }
                }
            })
            .map_err(|e| format!("No se pudo crear el hilo de salida WASAPI: {e}"))?;

        ready_rx
            .recv()
            .map_err(|_| "El hilo de salida WASAPI terminó inesperadamente".to_owned())??;

        Ok(Self {
            tx: Some(frame_tx),
            last_error: err_rx,
            worker: Some(worker),
        })
    }
}

impl Drop for WasapiAudioPlayer {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl AudioPlayer for WasapiAudioPlayer {
    fn push_frame(&mut self, frame: &AudioFrame) -> Result<(), String> {
        frame.validate()?;
        if let Ok(err) = self.last_error.try_recv() {
            return Err(err);
        }
        let Some(tx) = self.tx.as_ref() else {
            return Err("La salida WASAPI está cerrada".into());
        };
        match tx.try_send(frame.clone()) {
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                Err("El hilo de salida WASAPI se cerró".into())
            }
        }
    }
}
