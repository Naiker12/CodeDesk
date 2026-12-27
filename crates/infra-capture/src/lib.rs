// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Native capture adapters and a bounded, latest-frame handoff. No UI or network dependency.
use codedesk_domain::Frame;
use std::{sync::Mutex, time::Instant};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_gpu;
#[cfg(windows)]
pub use windows::{CaptureStream, MonitorInfo, list_monitors, start_monitor};
#[cfg(windows)]
pub use windows_gpu::{CapturedGpuFrame, GpuCaptureStream, start_monitor_gpu};

/// Limit owned frames to 64 MiB (e.g. 5120x2880 RGBA). Reject larger modes explicitly.
pub const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

pub fn rgba_len(width: u32, height: u32) -> Result<usize, String> {
    if width == 0 || height == 0 {
        return Err("El monitor no tiene dimensiones válidas".into());
    }
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("Las dimensiones del cuadro desbordan la memoria")?;
    if len > MAX_FRAME_BYTES {
        return Err("El cuadro supera el límite de 64 MiB de esta prueba".into());
    }
    Ok(len)
}

/// Copy rows without D3D staging padding; preserve RGBA channel order.
pub fn copy_rgba_rows(
    source: &[u8],
    width: u32,
    height: u32,
    pitch: usize,
    target: &mut Vec<u8>,
) -> Result<(), String> {
    let len = rgba_len(width, height)?;
    let row = width as usize * 4;
    if pitch < row {
        return Err("El stride es menor que una fila RGBA".into());
    }
    let required = pitch
        .checked_mul(height as usize - 1)
        .and_then(|n| n.checked_add(row))
        .ok_or("Stride fuera de rango")?;
    if source.len() < required {
        return Err("El buffer de captura está incompleto".into());
    }
    if pitch == row {
        target.clear();
        target.extend_from_slice(&source[..len]);
        return Ok(());
    }
    target.resize(len, 0);
    for y in 0..height as usize {
        target[y * row..(y + 1) * row].copy_from_slice(&source[y * pitch..y * pitch + row]);
    }
    Ok(())
}

#[derive(Debug)]
pub struct CapturedFrame {
    pub pixels: Frame,
    /// Timestamp at callback entry, before CPU readback. Not input-to-photon latency.
    pub captured_at: Instant,
    pub sequence: u64,
    pub readback_ms: f64,
    pub copy_ms: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CaptureStats {
    pub received: u64,
    pub overwritten: u64,
}

#[derive(Default)]
struct Slot {
    pending: Option<CapturedFrame>,
    recycled: Option<Vec<u8>>,
    closed: bool,
    stats: CaptureStats,
}

/// At most one pending frame and one reusable CPU buffer. Producer never waits on a queue.
#[derive(Default)]
pub struct LatestFrame {
    slot: Mutex<Slot>,
}
impl LatestFrame {
    pub fn take_buffer(&self) -> Vec<u8> {
        self.slot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .recycled
            .take()
            .unwrap_or_default()
    }
    /// true requests a consumer wakeup; replacement needs no extra queued event.
    pub fn publish(&self, frame: CapturedFrame) -> bool {
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        if slot.closed {
            return false;
        }
        slot.stats.received += 1;
        let wake = slot.pending.is_none();
        if let Some(old) = slot.pending.replace(frame) {
            slot.stats.overwritten += 1;
            slot.recycled = Some(old.pixels.rgba);
        }
        wake
    }
    pub fn take(&self) -> Option<CapturedFrame> {
        self.slot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending
            .take()
    }
    pub fn recycle(&self, frame: CapturedFrame) {
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        if !slot.closed {
            slot.recycled = Some(frame.pixels.rgba);
        }
    }
    pub fn close(&self) {
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        slot.closed = true;
        slot.pending = None;
        slot.recycled = None;
    }
    pub fn stats(&self) -> CaptureStats {
        self.slot.lock().unwrap_or_else(|p| p.into_inner()).stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(sequence: u64) -> CapturedFrame {
        CapturedFrame {
            pixels: Frame {
                width: 1,
                height: 1,
                rgba: vec![sequence as u8, 2, 3, 255],
            },
            captured_at: Instant::now(),
            sequence,
            readback_ms: 0.0,
            copy_ms: 0.0,
        }
    }
    #[test]
    fn removes_padding_without_swapping_channels() {
        let mut out = vec![];
        copy_rgba_rows(&[1, 2, 3, 4, 99, 99, 99, 99, 5, 6, 7, 8], 1, 2, 8, &mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 4, 5, 6, 7, 8]);
    }
    #[test]
    fn rejects_invalid_dimensions_stride_and_truncation() {
        let mut out = vec![];
        for (w, h, pitch, data) in [
            (0, 1, 4, vec![0; 4]),
            (1, 1, 3, vec![0; 4]),
            (2, 2, 8, vec![0; 15]),
            (u32::MAX, u32::MAX, 4, vec![]),
        ] {
            assert!(copy_rgba_rows(&data, w, h, pitch, &mut out).is_err());
        }
        assert!(rgba_len(8192, 8192).is_err());
    }
    #[test]
    fn retains_only_latest_frame_and_coalesces_wakeups() {
        let slot = LatestFrame::default();
        assert!(slot.publish(frame(1)));
        for seq in 2..=1000 {
            assert!(!slot.publish(frame(seq)));
        }
        assert_eq!(slot.take().unwrap().sequence, 1000);
        assert!(slot.take().is_none());
        assert_eq!(slot.stats().received, 1000);
        assert_eq!(slot.stats().overwritten, 999);
        assert!(slot.publish(frame(1001)));
    }
    #[test]
    fn close_discards_frames_and_prevents_late_callbacks() {
        let slot = LatestFrame::default();
        slot.publish(frame(1));
        slot.close();
        assert!(!slot.publish(frame(2)));
        assert!(slot.take().is_none());
    }
    #[test]
    fn recycles_buffers() {
        let slot = LatestFrame::default();
        slot.publish(frame(1));
        slot.recycle(slot.take().unwrap());
        let buffer = slot.take_buffer();
        assert_eq!(buffer.len(), 4);
        assert!(buffer.capacity() >= 4);
    }
    #[test]
    fn concurrent_producer_never_builds_a_backlog() {
        let slot = std::sync::Arc::new(LatestFrame::default());
        let producer = slot.clone();
        let worker = std::thread::spawn(move || {
            for sequence in 1..=2000 {
                producer.publish(frame(sequence));
            }
        });
        worker.join().unwrap();
        assert_eq!(slot.take().unwrap().sequence, 2000);
        assert!(slot.take().is_none());
    }
}
