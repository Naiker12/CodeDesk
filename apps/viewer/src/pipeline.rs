// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Capture and codec work stays off the UI thread. Only decoded pictures may be dropped.
use crate::{options::CodecMode, source::CaptureSource};
use codedesk_domain::{Frame, VideoDecoder, Yuv420Frame};
use codedesk_infra_capture::{CaptureStats, CapturedFrame};
use codedesk_infra_codec::{CodecConfig, EncoderBackend, H264Decoder};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub enum Pixels {
    Rgba(Frame),
    I420(Yuv420Frame),
}
pub struct ProcessedFrame {
    pub pixels: Pixels,
    pub captured_at: Instant,
    pub sequence: u64,
    pub probe_id: u16,
}
impl ProcessedFrame {
    pub fn size(&self) -> (u32, u32) {
        match &self.pixels {
            Pixels::Rgba(p) => (p.width, p.height),
            Pixels::I420(p) => (p.width, p.height),
        }
    }
    pub fn byte_len(&self) -> usize {
        match &self.pixels {
            Pixels::Rgba(p) => p.rgba.len(),
            Pixels::I420(p) => p.data.len(),
        }
    }
}
#[derive(Default)]
pub(crate) struct Output {
    pub(crate) pending: Option<ProcessedFrame>,
    pub(crate) spare: Option<ProcessedFrame>,
    pub(crate) overwritten: u64,
    closed: bool,
}
impl Output {
    pub(crate) fn publish(&mut self, frame: ProcessedFrame) -> bool {
        if self.closed {
            return false;
        }
        let wake = self.pending.is_none();
        if let Some(old) = self.pending.replace(frame) {
            self.overwritten += 1;
            self.spare = Some(old);
        }
        wake
    }
    pub(crate) fn close(&mut self) {
        self.closed = true;
        self.pending = None;
        self.spare = None;
    }
}

#[derive(Default, Clone)]
pub struct Timing {
    count: u64,
    sum: f64,
    max: f64,
    recent: VecDeque<f64>,
}
#[derive(Default, Clone, serde::Serialize)]
pub struct TimingSummary {
    pub samples: u64,
    mean_ms: Option<f64>,
    p50_ms: Option<f64>,
    p95_ms: Option<f64>,
    max_ms: Option<f64>,
}
impl Timing {
    pub fn record(&mut self, value: f64) {
        self.count += 1;
        self.sum += value;
        self.max = self.max.max(value);
        if self.recent.len() == 4096 {
            self.recent.pop_front();
        }
        self.recent.push_back(value);
    }
    pub fn summary(&self) -> TimingSummary {
        if self.count == 0 {
            return TimingSummary::default();
        }
        let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let percentile =
            |p: f64| sorted[((sorted.len() as f64 * p).ceil() as usize).saturating_sub(1)];
        TimingSummary {
            samples: self.count,
            mean_ms: Some(self.sum / self.count as f64),
            p50_ms: Some(percentile(0.5)),
            p95_ms: Some(percentile(0.95)),
            max_ms: Some(self.max),
        }
    }
}
#[derive(Default, Clone)]
struct Stats {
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
    error: Option<String>,
    encoder_backend: String,
}
#[derive(Default, serde::Serialize)]
pub struct PipelineReport {
    pub encoder_backend: String,
    pub decoder_backend: String,
    pub zero_copy_gpu: bool,
    pub cpu_frame_copies: u64,
    pub compressed_packet_bytes_copied: u64,
    pub source_frames_received: u64,
    pub source_frames_overwritten: u64,
    pub decoded_frames_overwritten: u64,
    pub frames_processed: u64,
    pub encoded_packets: u64,
    pub keyframes: u64,
    pub encoder_skipped_frames: u64,
    pub decoded_frames: u64,
    pub encoded_bytes: u64,
    pub raw_rgba_bytes_encoded: u64,
    pub compression_ratio: Option<f64>,
    pub readback: TimingSummary,
    pub row_copy: TimingSummary,
    pub capture_queue_wait: TimingSummary,
    pub input_color_conversion: TimingSummary,
    pub encode: TimingSummary,
    pub decode_and_pack: TimingSummary,
}
pub struct Pipeline {
    worker: Option<JoinHandle<Result<(), String>>>,
    stop: Arc<AtomicBool>,
    output: Arc<Mutex<Output>>,
    stats: Arc<Mutex<Stats>>,
}
impl Pipeline {
    pub fn start(
        pattern: bool,
        monitor: usize,
        mode: CodecMode,
        config: CodecConfig,
        size: (u32, u32),
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        config.validate()?;
        let stop = Arc::new(AtomicBool::new(false));
        let output = Arc::new(Mutex::new(Output::default()));
        let stats = Arc::new(Mutex::new(Stats::default()));
        let (signal, target, measurements) = (stop.clone(), output.clone(), stats.clone());
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("codedesk-video-pipeline".into())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    let mut encoder = if mode != CodecMode::Raw {
                        Some(EncoderBackend::new(
                            config,
                            mode == CodecMode::H264Hardware,
                        )?)
                    } else {
                        None
                    };
                    let mut decoder = if mode != CodecMode::Raw {
                        Some(H264Decoder::new()?)
                    } else {
                        None
                    };
                    let wake_worker = thread::current();
                    let mut source =
                        CaptureSource::start(pattern, monitor, config.fps, size, move || {
                            wake_worker.unpark()
                        })?;
                    let origin = Instant::now();
                    let mut decoded_buffer = Vec::new();
                    let _ = ready_tx.send(Ok(()));
                    while !signal.load(Ordering::Acquire) {
                        // Return consumed/replaced buffers to their producer, never grow a FIFO.
                        let spare = target
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .spare
                            .take();
                        if let Some(spare) = spare {
                            match spare.pixels {
                                Pixels::Rgba(pixels) => source.recycle(CapturedFrame {
                                    pixels,
                                    captured_at: spare.captured_at,
                                    sequence: spare.sequence,
                                    readback_ms: 0.0,
                                    copy_ms: 0.0,
                                }),
                                Pixels::I420(pixels) => decoded_buffer = pixels.data,
                            }
                        }
                        if let Some(frame) = source.take() {
                            let queue_wait = (frame.captured_at.elapsed().as_secs_f64() * 1000.0
                                - frame.readback_ms
                                - frame.copy_ms)
                                .max(0.0);
                            {
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.source = source.stats();
                                s.processed += 1;
                                s.readback.record(frame.readback_ms);
                                s.copy.record(frame.copy_ms);
                                s.queue_wait.record(queue_wait);
                            }
                            let (captured_at, sequence) = (frame.captured_at, frame.sequence);
                            let processed = if let (Some(enc), Some(dec)) =
                                (&mut encoder, &mut decoder)
                            {
                                let timestamp =
                                    captured_at.saturating_duration_since(origin).as_millis()
                                        as u64;
                                let packet = enc.encode(&frame.pixels, timestamp)?;
                                let raw_bytes = frame.pixels.rgba.len() as u64;
                                source.recycle(frame);
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.encoder_backend = enc.name();
                                s.conversion.record(enc.conversion_ms());
                                s.encode.record(enc.encode_ms());
                                let Some(packet) = packet else {
                                    s.skipped += 1;
                                    continue;
                                };
                                s.packets += 1;
                                s.keyframes += u64::from(packet.keyframe);
                                s.encoded_bytes += packet.bytes.len() as u64;
                                s.raw_bytes_encoded += raw_bytes;
                                drop(s);
                                // Every emitted packet reaches the decoder, in order. Never drop a P-frame in transit.
                                let before = Instant::now();
                                let decoded =
                                    dec.decode(&packet, std::mem::take(&mut decoded_buffer))?;
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.decode.record(before.elapsed().as_secs_f64() * 1000.0);
                                let Some(decoded) = decoded else {
                                    continue;
                                };
                                s.decoded += 1;
                                drop(s);
                                ProcessedFrame {
                                    pixels: Pixels::I420(decoded),
                                    captured_at,
                                    sequence,
                                    probe_id: 0,
                                }
                            } else {
                                ProcessedFrame {
                                    pixels: Pixels::Rgba(frame.pixels),
                                    captured_at,
                                    sequence,
                                    probe_id: 0,
                                }
                            };
                            if target
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .publish(processed)
                            {
                                notify();
                            }
                        } else {
                            if source.is_finished() {
                                source.stop()?;
                                return Err("La fuente de captura se cerró".into());
                            }
                            thread::park_timeout(Duration::from_millis(100));
                        }
                    }
                    source.stop()?;
                    measurements
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .source = source.stats();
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
                output,
                stats,
            }),
            Err(error) => {
                let _ = worker.join();
                Err(error)
            }
        }
    }
    pub fn take(&self) -> Option<ProcessedFrame> {
        self.output
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending
            .take()
    }
    pub fn recycle(&self, frame: ProcessedFrame) {
        let mut out = self.output.lock().unwrap_or_else(|p| p.into_inner());
        if !out.closed {
            out.spare = Some(frame);
        }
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
            encoder_backend: s.encoder_backend.clone(),
            decoder_backend: if s.packets > 0 {
                "OpenH264 software".into()
            } else {
                "none".into()
            },
            zero_copy_gpu: false,
            cpu_frame_copies: if s.packets > 0 {
                // Capture row copy + RGBA->I420 (+ NV12 for MF CPU) + decoder pack + GPU upload.
                s.processed * 3 + s.decoded
            } else {
                s.processed * 2
            },
            compressed_packet_bytes_copied: s.encoded_bytes,
            source_frames_received: s.source.received,
            source_frames_overwritten: s.source.overwritten,
            decoded_frames_overwritten: self
                .output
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
        self.output
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .close();
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            worker
                .join()
                .map_err(|_| "El worker de video terminó inesperadamente")??;
        }
        Ok(())
    }
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            eprintln!("Cierre del pipeline: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(sequence: u64) -> ProcessedFrame {
        ProcessedFrame {
            pixels: Pixels::Rgba(Frame {
                width: 2,
                height: 2,
                rgba: vec![0; 16],
            }),
            captured_at: Instant::now(),
            sequence,
            probe_id: 0,
        }
    }
    #[test]
    fn decoded_output_is_bounded_and_close_discards_it() {
        let mut output = Output::default();
        assert!(output.publish(sample(1)));
        assert!(!output.publish(sample(2)));
        assert_eq!(output.pending.as_ref().unwrap().sequence, 2);
        assert_eq!(output.overwritten, 1);
        output.close();
        assert!(!output.publish(sample(3)));
        assert!(output.pending.is_none());
        assert!(output.spare.is_none());
    }
    #[test]
    fn timing_percentiles_are_bounded_and_correct() {
        let mut t = Timing::default();
        for i in 1..=100 {
            t.record(i as f64);
        }
        let s = t.summary();
        assert_eq!(s.mean_ms, Some(50.5));
        assert_eq!(s.p95_ms, Some(95.0));
        for _ in 0..5000 {
            t.record(1.0);
        }
        assert_eq!(t.recent.len(), 4096);
    }
    #[test]
    fn worker_roundtrips_h264_and_stops_with_no_ui_consumer() {
        let mut pipeline = Pipeline::start(
            true,
            1,
            CodecMode::H264,
            CodecConfig::default(),
            (64, 32),
            || {},
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while pipeline.stats().received < 3 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let frame = pipeline.take().expect("decoded picture");
        assert!(matches!(frame.pixels, Pixels::I420(_)));
        pipeline.recycle(frame);
        pipeline.stop().unwrap();
        assert!(pipeline.is_finished());
        assert!(pipeline.take().is_none());
        assert!(pipeline.report().encoded_packets >= 1);
    }
}
