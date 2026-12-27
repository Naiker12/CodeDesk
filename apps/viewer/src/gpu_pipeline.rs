// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Zero-copy D3D11 hardware video pipeline:
//! WGC D3D11 texture (or GPU synthetic pattern) -> VideoProcessor NV12 ->
//! MF Quick Sync D3D11 Encoder -> H.264 VideoPacket -> MF DXVA D3D11 Decoder ->
//! Triple-buffered shared NV12 texture pool -> native D3D11 renderer.
//! No raw frame bytes pass through CPU memory; only compressed H.264 bitstream packets do.
use crate::pipeline::{PipelineReport, Timing};
use codedesk_domain::yuv420_len;
use codedesk_infra_capture::CaptureStats;
use codedesk_infra_codec::{
    CodecConfig,
    d3d11_codec::{D3d11VideoSession, SharedNv12Pool},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::Graphics::{
    Direct3D11::*,
    Dxgi::{Common::*, *},
};

pub fn default_adapter_luid() -> Result<i64, String> {
    unsafe {
        let factory: IDXGIFactory1 =
            CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
        let adapter = factory
            .EnumAdapters1(0)
            .map_err(|e| format!("No se encontró adaptador DXGI principal: {e}"))?;
        let desc = adapter.GetDesc1().map_err(|e| e.to_string())?;
        Ok(((desc.AdapterLuid.HighPart as i64) << 32) | (desc.AdapterLuid.LowPart as u32 as i64))
    }
}

#[derive(Clone, Copy)]
pub struct GpuFrameHandle {
    pub pool_id: u64,
    pub handles: [usize; 3],
    pub size: (u32, u32),
    pub slot: usize,
    pub expected_key: u64,
    pub captured_at: Instant,
    pub probe_id: u16,
}

#[derive(Clone, Copy)]
pub(crate) struct SlotMeta {
    pub(crate) pool_id: u64,
    pub(crate) slot: usize,
    pub(crate) key: u64,
    pub(crate) captured_at: Instant,
    pub(crate) probe_id: u16,
}

pub(crate) struct GpuMailbox {
    pool_id: u64,
    handles: [usize; 3],
    size: (u32, u32),
    /// Keys owned per slot inside the current pool (0 = ready for worker/resize, 1 = written for UI).
    slot_keys: [u64; 3],
    free: Vec<usize>,
    pending: Option<SlotMeta>,
    displayed: Option<usize>,
    pub(crate) overwritten: u64,
    pub(crate) renderer_ack_pool_id: u64,
    closed: bool,
}
impl Default for GpuMailbox {
    fn default() -> Self {
        Self {
            pool_id: 0,
            handles: [0; 3],
            size: (0, 0),
            slot_keys: [0; 3],
            free: Vec::new(),
            pending: None,
            displayed: None,
            overwritten: 0,
            renderer_ack_pool_id: 0,
            closed: false,
        }
    }
}
impl GpuMailbox {
    pub(crate) fn set_pool(&mut self, pool_id: u64, handles: [usize; 3], size: (u32, u32)) {
        self.pool_id = pool_id;
        self.handles = handles;
        self.size = size;
        self.slot_keys = [0; 3];
        self.free = vec![0, 1, 2];
        self.pending = None;
        self.displayed = None;
    }
    pub(crate) fn take_free_slot(&mut self) -> Option<(usize, u64)> {
        let slot = self.free.pop()?;
        Some((slot, self.slot_keys[slot]))
    }
    pub(crate) fn return_unused_slot(&mut self, slot: usize, key: u64) {
        self.slot_keys[slot] = key;
        self.free.push(slot);
    }
    pub(crate) fn publish(&mut self, meta: SlotMeta) -> bool {
        if self.closed || meta.pool_id != self.pool_id {
            return false;
        }
        self.slot_keys[meta.slot] = meta.key;
        let wake = self.pending.is_none();
        if let Some(old) = self.pending.replace(meta) {
            if old.pool_id == self.pool_id {
                self.overwritten += 1;
                self.free.push(old.slot);
            }
        }
        wake
    }
    pub(crate) fn take_pending(&mut self) -> Option<GpuFrameHandle> {
        if self.closed {
            return None;
        }
        let meta = self.pending.take()?;
        if meta.pool_id != self.pool_id {
            return None;
        }
        if let Some(prev) = self.displayed.replace(meta.slot) {
            if prev != meta.slot {
                // Keep self.slot_keys[prev] as-is (1 if never drawn, 0 if renderer released it).
                self.free.push(prev);
            }
        }
        Some(GpuFrameHandle {
            pool_id: self.pool_id,
            handles: self.handles,
            size: self.size,
            slot: meta.slot,
            expected_key: meta.key,
            captured_at: meta.captured_at,
            probe_id: meta.probe_id,
        })
    }
    pub(crate) fn mark_slot_released(&mut self, pool_id: u64, slot: usize) {
        if pool_id == self.pool_id {
            self.slot_keys[slot] = 0;
        }
    }
    pub(crate) fn close(&mut self) {
        self.closed = true;
        self.pending = None;
        self.displayed = None;
        self.free.clear();
    }
}

#[derive(Default, Clone)]
struct GpuStats {
    source: CaptureStats,
    processed: u64,
    packets: u64,
    keyframes: u64,
    skipped: u64,
    decoded: u64,
    encoded_bytes: u64,
    raw_bytes_encoded: u64,
    readback: Timing,
    copy: Timing,
    queue_wait: Timing,
    conversion: Timing,
    encode: Timing,
    decode: Timing,
    encoder_backend: String,
    decoder_backend: String,
    error: Option<String>,
}

/// GPU-resident synthetic test pattern: template uploaded once; each frame updates only an 8x8 box.
pub(crate) struct GpuPatternSource {
    pub(crate) texture: ID3D11Texture2D,
    clean: ID3D11Texture2D,
    pub(crate) size: (u32, u32),
    prev_rect: Option<(u32, u32, u32, u32)>,
    white_box: [u8; 8 * 8 * 4],
    marker_size: (u32, u32),
    cyan_marker: Vec<u8>,
    magenta_marker: Vec<u8>,
    interval: Duration,
    next_deadline: Instant,
    sequence: u64,
}
impl GpuPatternSource {
    pub(crate) fn new(device: &ID3D11Device, fps: u32, size: (u32, u32)) -> Result<Self, String> {
        yuv420_len(size.0, size.1)?;
        let w = size.0 as usize;
        let h = size.1 as usize;
        // Native BGRA8 byte order matching WGC monitor capture.
        let top = [
            [30u8, 30, 240, 255].repeat(w / 2), // Red
            [30, 220, 30, 255].repeat(w / 2),   // Green
        ]
        .concat();
        let bottom = [
            [240u8, 30, 30, 255].repeat(w / 2), // Blue
            [80, 240, 210, 255].repeat(w / 2),  // Yellow
        ]
        .concat();
        let template = [top.repeat(h / 2), bottom.repeat(h / 2)].concat();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: template.as_ptr().cast(),
            SysMemPitch: size.0 * 4,
            SysMemSlicePitch: 0,
        };
        let (texture, clean) = unsafe {
            let mut tex = None;
            let mut clean = None;
            device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
                .map_err(|e| format!("CreateTexture2D patrón GPU: {e}"))?;
            device
                .CreateTexture2D(&desc, Some(&init), Some(&mut clean))
                .map_err(|e| format!("CreateTexture2D respaldo patrón GPU: {e}"))?;
            (
                tex.ok_or("Textura patrón nula")?,
                clean.ok_or("Respaldo patrón nulo")?,
            )
        };
        let marker_size = crate::metrics::probe_marker_rect(size.0, size.1);
        let marker_pixels = (marker_size.0 * marker_size.1) as usize;
        let cyan_marker = [240u8, 220, 30, 255].repeat(marker_pixels);
        let magenta_marker = [240u8, 30, 220, 255].repeat(marker_pixels);
        Ok(Self {
            texture,
            clean,
            size,
            prev_rect: None,
            white_box: [255u8; 8 * 8 * 4],
            marker_size,
            cyan_marker,
            magenta_marker,
            interval: Duration::from_secs_f64(1.0 / fps as f64),
            next_deadline: Instant::now(),
            sequence: 0,
        })
    }
    pub(crate) fn set_probe_marker(&mut self, context: &ID3D11DeviceContext, probe_id: u16) {
        if probe_id == 0 {
            return;
        }
        let (mw, mh) = self.marker_size;
        let data = if probe_id & 1 == 1 {
            &self.cyan_marker
        } else {
            &self.magenta_marker
        };
        let dst = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: mw,
            bottom: mh,
            back: 1,
        };
        unsafe {
            context.UpdateSubresource(
                &self.texture,
                0,
                Some(&dst),
                data.as_ptr().cast(),
                mw * 4,
                0,
            );
        }
    }
    pub(crate) fn next_frame(&mut self, context: &ID3D11DeviceContext) -> (Instant, u64, f64) {
        let now = Instant::now();
        if now < self.next_deadline {
            thread::park_timeout(self.next_deadline.saturating_duration_since(now));
        }
        let captured_at = Instant::now();
        self.sequence += 1;
        unsafe {
            if let Some((lx, ty, rx, by)) = self.prev_rect.take() {
                let restore = D3D11_BOX {
                    left: lx,
                    top: ty,
                    front: 0,
                    right: rx,
                    bottom: by,
                    back: 1,
                };
                context.CopySubresourceRegion(
                    &self.texture,
                    0,
                    lx,
                    ty,
                    0,
                    &self.clean,
                    0,
                    Some(&restore),
                );
            }
            let cx = ((self.sequence * 5) % self.size.0 as u64) as u32;
            let lx = cx.saturating_sub(4);
            let rx = (cx + 4).min(self.size.0);
            let ty = (self.size.1 / 2).saturating_sub(4);
            let by = (self.size.1 / 2 + 4).min(self.size.1);
            if rx > lx && by > ty {
                let dst = D3D11_BOX {
                    left: lx,
                    top: ty,
                    front: 0,
                    right: rx,
                    bottom: by,
                    back: 1,
                };
                let bw = rx - lx;
                context.UpdateSubresource(
                    &self.texture,
                    0,
                    Some(&dst),
                    self.white_box.as_ptr().cast(),
                    bw * 4,
                    0,
                );
                self.prev_rect = Some((lx, ty, rx, by));
            }
        }
        self.next_deadline += self.interval;
        if self.next_deadline < Instant::now() {
            self.next_deadline = Instant::now() + self.interval;
        }
        (
            captured_at,
            self.sequence,
            captured_at.elapsed().as_secs_f64() * 1000.0,
        )
    }
}

pub struct GpuPipeline {
    worker: Option<JoinHandle<Result<(), String>>>,
    stop: Arc<AtomicBool>,
    mailbox: Arc<Mutex<GpuMailbox>>,
    stats: Arc<Mutex<GpuStats>>,
}

impl GpuPipeline {
    pub fn start(
        pattern: bool,
        monitor: usize,
        config: CodecConfig,
        size: (u32, u32),
        expected_adapter_luid: i64,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        config.validate()?;
        let stop = Arc::new(AtomicBool::new(false));
        let mailbox = Arc::new(Mutex::new(GpuMailbox::default()));
        let stats = Arc::new(Mutex::new(GpuStats::default()));
        let (signal, mail, measurements) = (stop.clone(), mailbox.clone(), stats.clone());
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("codedesk-gpu-video-pipeline".into())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    let mut session = D3d11VideoSession::new(config)?;
                    if session.adapter_luid != expected_adapter_luid {
                        return Err("El dispositivo D3D11 de video no coincide con el adaptador del renderer".into());
                    }
                    let wake_worker = thread::current();
                    let mut gpu_capture = if !pattern {
                        Some(codedesk_infra_capture::start_monitor_gpu(
                            monitor,
                            &session.device,
                            move || wake_worker.unpark(),
                        )?)
                    } else {
                        None
                    };
                    let mut gpu_pattern = if pattern {
                        Some(GpuPatternSource::new(&session.device, config.fps, size)?)
                    } else {
                        None
                    };
                    let mut pool: Option<SharedNv12Pool> = None;
                    let mut pool_id = 0u64;
                    let mut retired_pools: Vec<(u64, SharedNv12Pool)> = Vec::new();
                    let origin = Instant::now();
                    let _ = ready_tx.send(Ok(()));

                    while !signal.load(Ordering::Acquire) {
                        // Drop old shared pools only once the renderer switched to the newer pool.
                        let ack = mail
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .renderer_ack_pool_id;
                        retired_pools.retain(|(id, _)| *id > ack);

                        let frame_meta = if let Some(cap) = gpu_capture.as_mut() {
                            match cap.take_latest()? {
                                Some(frame) => {
                                    let queue_wait =
                                        frame.captured_at.elapsed().as_secs_f64() * 1000.0;
                                    {
                                        let mut s = measurements
                                            .lock()
                                            .unwrap_or_else(|p| p.into_inner());
                                        s.source = cap.stats();
                                        s.processed += 1;
                                        s.readback.record(0.0);
                                        s.copy.record(0.0);
                                        s.queue_wait.record(queue_wait);
                                    }
                                    Some((
                                        frame.texture.clone(),
                                        frame.width,
                                        frame.height,
                                        frame.captured_at,
                                        Some(frame),
                                    ))
                                }
                                None => {
                                    if cap.is_finished() {
                                        cap.stop()?;
                                        return Err("La fuente de captura se cerró".into());
                                    }
                                    thread::park_timeout(Duration::from_millis(100));
                                    continue;
                                }
                            }
                        } else if let Some(pat) = gpu_pattern.as_mut() {
                            let (captured_at, _sequence, update_ms) =
                                pat.next_frame(&session.context);
                            if signal.load(Ordering::Acquire) {
                                break;
                            }
                            {
                                let mut s =
                                    measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.source.received += 1;
                                s.processed += 1;
                                s.readback.record(0.0);
                                s.copy.record(update_ms);
                                s.queue_wait.record(0.0);
                            }
                            Some((
                                pat.texture.clone(),
                                pat.size.0,
                                pat.size.1,
                                captured_at,
                                None,
                            ))
                        } else {
                            break;
                        };

                        let Some((src_tex, width, height, captured_at, capture_guard)) =
                            frame_meta
                        else {
                            continue;
                        };

                        let nv12 = session.convert_to_nv12(&src_tex, width, height)?;
                        // Release the WGC frame back to the 2-buffer pool right after GPU blit is flushed.
                        drop(capture_guard);

                        let timestamp =
                            captured_at.saturating_duration_since(origin).as_millis() as u64;
                        let packet = session.encode_nv12(&nv12, width, height, timestamp)?;
                        let raw_bytes = width as u64 * height as u64 * 4;
                        {
                            let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                            s.encoder_backend = session.encoder_name.clone();
                            s.conversion.record(session.conversion_ms);
                            s.encode.record(session.encode_ms);
                            s.packets += 1;
                            s.keyframes += u64::from(packet.keyframe);
                            s.encoded_bytes += packet.bytes.len() as u64;
                            s.raw_bytes_encoded += raw_bytes;
                        }

                        // Compressed H.264 bitstream packet travels to the DXVA hardware decoder.
                        let decoded = session.decode_to_nv12(&packet)?;
                        {
                            let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                            s.decoder_backend = session.decoder_name.clone();
                            s.decode.record(session.decode_ms);
                        }
                        let Some(decoded) = decoded else {
                            continue;
                        };
                        measurements
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .decoded += 1;

                        if pool.as_ref().is_none_or(|p| p.size != (width, height)) {
                            if let Some(old_pool) = pool.take() {
                                retired_pools.push((pool_id, old_pool));
                            }
                            let new_pool =
                                SharedNv12Pool::new(&session.device, width, height)?;
                            pool_id += 1;
                            let handles = new_pool.handles;
                            pool = Some(new_pool);
                            mail.lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .set_pool(pool_id, handles, (width, height));
                        }
                        let active_pool = pool.as_ref().unwrap();
                        let free_slot = mail
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .take_free_slot();
                        let Some((slot, expected_key)) = free_slot else {
                            continue;
                        };
                        if let Err(err) = active_pool.copy_into_slot(
                            &session.context,
                            slot,
                            expected_key,
                            &decoded,
                        ) {
                            mail.lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .return_unused_slot(slot, expected_key);
                            return Err(err);
                        }
                        let wake = mail.lock().unwrap_or_else(|p| p.into_inner()).publish(
                            SlotMeta {
                                pool_id,
                                slot,
                                key: 1,
                                captured_at,
                                probe_id: 0,
                            },
                        );
                        if wake {
                            notify();
                        }
                    }

                    if let Some(mut cap) = gpu_capture.take() {
                        cap.stop()?;
                        measurements
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .source = cap.stats();
                    }
                    mail.lock().unwrap_or_else(|p| p.into_inner()).close();
                    Ok(())
                })();
                if let Err(error) = &result {
                    measurements.lock().unwrap_or_else(|p| p.into_inner()).error =
                        Some(error.clone());
                    let _ = ready_tx.send(Err(error.clone()));
                    notify();
                }
                result
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv().map_err(|e| e.to_string())? {
            Ok(()) => Ok(Self {
                worker: Some(worker),
                stop,
                mailbox,
                stats,
            }),
            Err(error) => {
                let _ = worker.join();
                Err(error)
            }
        }
    }
    pub fn take_pending(&self) -> Option<GpuFrameHandle> {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_pending()
    }
    pub fn ack_pool(&self, pool_id: u64) {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .renderer_ack_pool_id = pool_id;
    }
    pub fn mark_slot_released(&self, pool_id: u64, slot: usize) {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .mark_slot_released(pool_id, slot);
    }
    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }
    pub fn stats(&self) -> CaptureStats {
        self.stats.lock().unwrap_or_else(|p| p.into_inner()).source
    }
    pub fn report(&self) -> PipelineReport {
        let s = self.stats.lock().unwrap_or_else(|p| p.into_inner()).clone();
        PipelineReport {
            encoder_backend: s.encoder_backend,
            decoder_backend: s.decoder_backend,
            zero_copy_gpu: true,
            cpu_frame_copies: 0,
            compressed_packet_bytes_copied: s.encoded_bytes,
            source_frames_received: s.source.received,
            source_frames_overwritten: s.source.overwritten,
            decoded_frames_overwritten: self
                .mailbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .overwritten,
            frames_processed: s.processed,
            encoded_packets: s.packets,
            keyframes: s.keyframes,
            encoder_skipped_frames: s.skipped,
            decoded_frames: s.decoded,
            encoded_bytes: s.encoded_bytes,
            raw_rgba_bytes_encoded: s.raw_bytes_encoded,
            compression_ratio: if s.encoded_bytes > 0 {
                Some(s.raw_bytes_encoded as f64 / s.encoded_bytes as f64)
            } else {
                None
            },
            readback: s.readback.summary(),
            row_copy: s.copy.summary(),
            capture_queue_wait: s.queue_wait.summary(),
            input_color_conversion: s.conversion.summary(),
            encode: s.encode.summary(),
            decode_and_pack: s.decode.summary(),
        }
    }
    pub fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .close();
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            worker
                .join()
                .map_err(|_| "El worker GPU de video terminó inesperadamente")??;
        }
        Ok(())
    }
}
impl Drop for GpuPipeline {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            eprintln!("Cierre del pipeline GPU: {e}");
        }
    }
}
