// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use codedesk_domain::Frame;
use codedesk_infra_capture::{CaptureStats, CapturedFrame, LatestFrame};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
pub enum CaptureSource {
    Pattern(PatternSource),
    #[cfg(windows)]
    Monitor(codedesk_infra_capture::CaptureStream),
}
impl CaptureSource {
    pub fn start(
        pattern: bool,
        monitor: usize,
        fps: u32,
        size: (u32, u32),
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        if pattern {
            return Ok(Self::Pattern(PatternSource::start(fps, size, notify)?));
        }
        #[cfg(windows)]
        {
            codedesk_infra_capture::start_monitor(monitor, notify).map(Self::Monitor)
        }
        #[cfg(not(windows))]
        {
            let _ = (monitor, notify);
            Err("La captura de monitores está disponible solo en Windows".into())
        }
    }
    pub fn take(&self) -> Option<CapturedFrame> {
        match self {
            Self::Pattern(p) => p.slot.take(),
            #[cfg(windows)]
            Self::Monitor(m) => m.take_latest(),
        }
    }
    pub fn recycle(&self, frame: CapturedFrame) {
        match self {
            Self::Pattern(p) => p.slot.recycle(frame),
            #[cfg(windows)]
            Self::Monitor(m) => m.recycle(frame),
        }
    }
    pub fn stats(&self) -> CaptureStats {
        match self {
            Self::Pattern(p) => p.slot.stats(),
            #[cfg(windows)]
            Self::Monitor(m) => m.stats(),
        }
    }
    pub fn is_finished(&self) -> bool {
        match self {
            Self::Pattern(p) => p.worker.as_ref().is_none_or(|w| w.is_finished()),
            #[cfg(windows)]
            Self::Monitor(m) => m.is_finished(),
        }
    }
    pub fn stop(&mut self) -> Result<(), String> {
        match self {
            Self::Pattern(p) => p.stop(),
            #[cfg(windows)]
            Self::Monitor(m) => m.stop(),
        }
    }
}
pub struct PatternSource {
    slot: Arc<LatestFrame>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl PatternSource {
    fn start(
        fps: u32,
        size: (u32, u32),
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        codedesk_domain::yuv420_len(size.0, size.1)?;
        if !(1..=120).contains(&fps) {
            return Err("FPS inválidos".into());
        }
        let slot = Arc::new(LatestFrame::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (target, signal) = (slot.clone(), stop.clone());
        let worker = thread::Builder::new()
            .name("codedesk-test-pattern".into())
            .spawn(move || {
                let mut sequence = 0;
                let interval = Duration::from_secs_f64(1.0 / fps as f64);
                let mut deadline = Instant::now();
                let template = pattern_template(size);
                while !signal.load(Ordering::Acquire) {
                    let captured_at = Instant::now();
                    sequence += 1;
                    let mut rgba = target.take_buffer();
                    fill_pattern(&mut rgba, &template, size, sequence);
                    if target.publish(CapturedFrame {
                        pixels: Frame {
                            width: size.0,
                            height: size.1,
                            rgba,
                        },
                        captured_at,
                        sequence,
                        readback_ms: 0.0,
                        copy_ms: captured_at.elapsed().as_secs_f64() * 1000.0,
                    }) {
                        notify();
                    }
                    // Absolute deadlines avoid adding drawing time to each interval.
                    deadline += interval;
                    if deadline < Instant::now() {
                        deadline = Instant::now() + interval;
                    }
                    while !signal.load(Ordering::Acquire) && Instant::now() < deadline {
                        thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            slot,
            stop,
            worker: Some(worker),
        })
    }
    fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.slot.close();
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            worker
                .join()
                .map_err(|_| "El generador de prueba terminó inesperadamente")?;
        }
        Ok(())
    }
}
impl Drop for PatternSource {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
fn pattern_template(size: (u32, u32)) -> Vec<u8> {
    let w = size.0 as usize;
    let h = size.1 as usize;
    let top = [
        [240, 30, 30, 255].repeat(w / 2),
        [30, 220, 30, 255].repeat(w / 2),
    ]
    .concat();
    let bottom = [
        [30, 30, 240, 255].repeat(w / 2),
        [210, 240, 80, 255].repeat(w / 2),
    ]
    .concat();
    [top.repeat(h / 2), bottom.repeat(h / 2)].concat()
}
fn fill_pattern(rgba: &mut Vec<u8>, template: &[u8], size: (u32, u32), sequence: u64) {
    rgba.clear();
    rgba.extend_from_slice(template);
    let w = size.0 as usize;
    let h = size.1 as usize;
    let x = (sequence * 5 % w as u64) as usize;
    for y in (h / 2).saturating_sub(4)..(h / 2 + 4).min(h) {
        let offset = (y * w + x.saturating_sub(4)) * 4;
        let end = (y * w + (x + 4).min(w)) * 4;
        rgba[offset..end].fill(255);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_source_has_known_channel_order_and_orientation() {
        let mut pixels = vec![];
        fill_pattern(&mut pixels, &pattern_template((640, 360)), (640, 360), 1);
        for (x, y, expected) in [
            (100, 100, [240, 30, 30, 255]),
            (500, 100, [30, 220, 30, 255]),
            (100, 300, [30, 30, 240, 255]),
            (500, 300, [210, 240, 80, 255]),
        ] {
            assert_eq!(&pixels[(y * 640 + x) * 4..(y * 640 + x) * 4 + 4], &expected);
        }
    }
    #[test]
    fn source_stops_without_a_waiting_consumer() {
        let mut source = PatternSource::start(30, (640, 360), || {}).unwrap();
        source.stop().unwrap();
        assert!(source.worker.is_none());
        assert!(source.slot.take().is_none());
    }
}
