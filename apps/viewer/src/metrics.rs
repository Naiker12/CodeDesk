// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! FPS, frame-interval smoothness, and monotonic closed-loop latency tracking.
//! All end-to-end timings use the viewer's own `Instant` clock (zero inter-PC clock skew).

use crate::pipeline::{Timing, TimingSummary};
use codedesk_infra_net::LatencyPongSample;
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const FPS_WINDOW: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct FpsTracker {
    presented_at: VecDeque<Instant>,
    last_frame: Option<Instant>,
    intervals: Timing,
    total_frames: u64,
}

impl FpsTracker {
    pub fn record_frame(&mut self, now: Instant) {
        self.total_frames += 1;
        if let Some(prev) = self.last_frame.replace(now) {
            self.intervals
                .record(now.saturating_duration_since(prev).as_secs_f64() * 1000.0);
        }
        self.presented_at.push_back(now);
        self.prune(now);
    }

    fn prune(&mut self, now: Instant) {
        while let Some(front) = self.presented_at.front() {
            if now.saturating_duration_since(*front) > FPS_WINDOW {
                self.presented_at.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn window_fps(&mut self, now: Instant) -> f64 {
        self.prune(now);
        self.presented_at.len() as f64 / FPS_WINDOW.as_secs_f64()
    }

    pub fn mean_fps(&self, active_seconds: f64) -> Option<f64> {
        (active_seconds > 0.0 && self.total_frames > 0)
            .then_some(self.total_frames as f64 / active_seconds)
    }

    pub fn interval_summary(&self) -> TimingSummary {
        self.intervals.summary()
    }
}

#[derive(Default, Clone, serde::Serialize)]
pub struct LatencyReport {
    pub control_rtt: TimingSummary,
    pub host_control_processing: TimingSummary,
    pub quic_rtt: TimingSummary,
    pub input_to_recv: TimingSummary,
    pub input_to_present: TimingSummary,
    pub pings_sent: u64,
    pub pongs_received: u64,
    pub input_probes_sent: u64,
    pub input_probes_completed: u64,
    pub input_probes_timed_out: u64,
    pub visual_probes_verified: u64,
    pub visual_probes_failed: u64,
}

pub struct LatencyTracker {
    origin: Instant,
    next_ping_id: u32,
    next_input_id: u16,
    pending_pings: HashMap<u32, Instant>,
    pending_input_probes: HashMap<u16, Instant>,
    control_rtt: Timing,
    host_control_processing: Timing,
    quic_rtt: Timing,
    input_to_recv: Timing,
    input_to_present: Timing,
    last_rtt_ms: Option<f64>,
    pings_sent: u64,
    pongs_received: u64,
    input_probes_sent: u64,
    input_probes_completed: u64,
    input_probes_timed_out: u64,
    visual_probes_verified: u64,
    visual_probes_failed: u64,
}

impl Default for LatencyTracker {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl LatencyTracker {
    pub fn new(origin: Instant) -> Self {
        Self {
            origin,
            next_ping_id: 1,
            next_input_id: 1,
            pending_pings: HashMap::new(),
            pending_input_probes: HashMap::new(),
            control_rtt: Timing::default(),
            host_control_processing: Timing::default(),
            quic_rtt: Timing::default(),
            input_to_recv: Timing::default(),
            input_to_present: Timing::default(),
            last_rtt_ms: None,
            pings_sent: 0,
            pongs_received: 0,
            input_probes_sent: 0,
            input_probes_completed: 0,
            input_probes_timed_out: 0,
            visual_probes_verified: 0,
            visual_probes_failed: 0,
        }
    }

    pub fn expire_stale(&mut self, now: Instant) {
        self.pending_pings
            .retain(|_, sent| now.saturating_duration_since(*sent) < PROBE_TIMEOUT);
        let before = self.pending_input_probes.len();
        self.pending_input_probes
            .retain(|_, sent| now.saturating_duration_since(*sent) < PROBE_TIMEOUT);
        self.input_probes_timed_out += (before - self.pending_input_probes.len()) as u64;
    }

    pub fn next_ping(&mut self, now: Instant) -> (u32, u64) {
        self.expire_stale(now);
        let id = self.next_ping_id;
        self.next_ping_id = self.next_ping_id.wrapping_add(1).max(1);
        let sent_at_us = now.saturating_duration_since(self.origin).as_micros() as u64;
        self.pending_pings.insert(id, now);
        self.pings_sent += 1;
        (id, sent_at_us)
    }

    pub fn on_pong(&mut self, sample: LatencyPongSample, now: Instant) {
        if let Some(sent_at) = self.pending_pings.remove(&sample.probe_id) {
            let rtt_ms = now.saturating_duration_since(sent_at).as_secs_f64() * 1000.0;
            self.control_rtt.record(rtt_ms);
            self.host_control_processing
                .record(sample.host_processing_us as f64 / 1000.0);
            self.last_rtt_ms = Some(rtt_ms);
            self.pongs_received += 1;
        }
    }

    pub fn next_input_probe(&mut self, now: Instant) -> Option<u16> {
        self.expire_stale(now);
        for _ in 0..16 {
            let id = self.next_input_id;
            self.next_input_id = if self.next_input_id == u16::MAX {
                1
            } else {
                self.next_input_id + 1
            };
            if !self.pending_input_probes.contains_key(&id) {
                self.pending_input_probes.insert(id, now);
                self.input_probes_sent += 1;
                return Some(id);
            }
        }
        None
    }

    pub fn on_probe_received(&mut self, probe_id: u16, now: Instant) {
        if probe_id == 0 {
            return;
        }
        if let Some(sent_at) = self.pending_input_probes.get(&probe_id) {
            self.input_to_recv
                .record(now.saturating_duration_since(*sent_at).as_secs_f64() * 1000.0);
        }
    }

    pub fn on_probe_presented(&mut self, probe_id: u16, now: Instant) {
        if probe_id == 0 {
            return;
        }
        if let Some(sent_at) = self.pending_input_probes.remove(&probe_id) {
            self.input_to_present
                .record(now.saturating_duration_since(sent_at).as_secs_f64() * 1000.0);
            self.input_probes_completed += 1;
        }
    }

    pub fn record_visual_probe(&mut self, verified: bool) {
        if verified {
            self.visual_probes_verified += 1;
        } else {
            self.visual_probes_failed += 1;
        }
    }

    pub fn record_quic_rtt_ms(&mut self, rtt_ms: f64) {
        if rtt_ms.is_finite() && rtt_ms >= 0.0 {
            self.quic_rtt.record(rtt_ms);
            if self.last_rtt_ms.is_none() {
                self.last_rtt_ms = Some(rtt_ms);
            }
        }
    }

    pub fn latest_rtt_ms(&self) -> Option<f64> {
        self.last_rtt_ms
    }

    pub fn report(&self) -> LatencyReport {
        LatencyReport {
            control_rtt: self.control_rtt.summary(),
            host_control_processing: self.host_control_processing.summary(),
            quic_rtt: self.quic_rtt.summary(),
            input_to_recv: self.input_to_recv.summary(),
            input_to_present: self.input_to_present.summary(),
            pings_sent: self.pings_sent,
            pongs_received: self.pongs_received,
            input_probes_sent: self.input_probes_sent,
            input_probes_completed: self.input_probes_completed,
            input_probes_timed_out: self.input_probes_timed_out,
            visual_probes_verified: self.visual_probes_verified,
            visual_probes_failed: self.visual_probes_failed,
        }
    }
}

/// Top-left marker rectangle for synthetic closed-loop probes (stays far from verify quadrants).
pub fn probe_marker_rect(width: u32, height: u32) -> (u32, u32) {
    let mw = (width / 10).clamp(32, 192).min((width / 3).max(2));
    let mh = (height / 6).clamp(32, 180).min((height / 3).max(2));
    (mw, mh)
}

/// Paints an odd (cyan) or even (magenta) marker onto an RGBA buffer.
pub fn paint_probe_marker_rgba(rgba: &mut [u8], width: u32, height: u32, probe_id: u16) {
    if probe_id == 0 {
        return;
    }
    let color = if probe_id & 1 == 1 {
        [30u8, 220, 240, 255] // Cyan
    } else {
        [220u8, 30, 240, 255] // Magenta
    };
    let (mw, mh) = probe_marker_rect(width, height);
    let stride = width as usize * 4;
    for y in 0..mh as usize {
        let row = &mut rgba[y * stride..y * stride + mw as usize * 4];
        for px in row.chunks_exact_mut(4) {
            px.copy_from_slice(&color);
        }
    }
}

/// Checks dominance of cyan (odd probe) or magenta (even probe) in RGBA or BGRA byte order.
pub fn matches_probe_color(pixel: &[u8], probe_id: u16, bgra: bool) -> bool {
    if pixel.len() < 3 || probe_id == 0 {
        return false;
    }
    let (r, g, b) = if bgra {
        (pixel[2], pixel[1], pixel[0])
    } else {
        (pixel[0], pixel[1], pixel[2])
    };
    if probe_id & 1 == 1 {
        // Cyan: high G & B, low R
        g >= 140 && b >= 140 && r <= 120
    } else {
        // Magenta: high R & B, low G
        r >= 140 && b >= 140 && g <= 120
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_tracker_reports_window_and_intervals() {
        let t0 = Instant::now();
        let mut tracker = FpsTracker::default();
        for i in 0..10 {
            tracker.record_frame(t0 + Duration::from_millis(i * 100));
        }
        assert_eq!(tracker.window_fps(t0 + Duration::from_millis(900)), 10.0);
        assert_eq!(tracker.window_fps(t0 + Duration::from_millis(1500)), 5.0);
        assert_eq!(tracker.mean_fps(1.0), Some(10.0));
        assert!(tracker.interval_summary().samples == 9);
    }

    #[test]
    fn latency_tracker_records_rtt_probes_and_timeouts() {
        let t0 = Instant::now();
        let mut tracker = LatencyTracker::new(t0);
        let (ping_id, sent_us) = tracker.next_ping(t0);
        tracker.on_pong(
            LatencyPongSample {
                probe_id: ping_id,
                sent_at_us: sent_us,
                host_processing_us: 250,
            },
            t0 + Duration::from_millis(24),
        );
        let probe_id = tracker.next_input_probe(t0).unwrap();
        tracker.on_probe_received(probe_id, t0 + Duration::from_millis(35));
        tracker.on_probe_presented(probe_id, t0 + Duration::from_millis(42));
        tracker.record_visual_probe(true);

        let stale = tracker.next_input_probe(t0).unwrap();
        tracker.expire_stale(t0 + Duration::from_secs(3));
        tracker.on_probe_presented(stale, t0 + Duration::from_secs(4));

        let report = tracker.report();
        assert_eq!(report.pongs_received, 1);
        assert_eq!(report.input_probes_sent, 2);
        assert_eq!(report.input_probes_completed, 1);
        assert_eq!(report.input_probes_timed_out, 1);
        assert_eq!(report.visual_probes_verified, 1);
        assert_eq!(tracker.latest_rtt_ms(), Some(24.0));
    }

    #[test]
    fn probe_marker_stays_clear_of_verify_quadrants_and_toggles_color() {
        let (w, h) = (1920u32, 1080u32);
        let (mw, mh) = probe_marker_rect(w, h);
        assert!(mw < w / 4 && mh < h / 4);
        let mut buf = vec![0u8; 640 * 360 * 4];
        paint_probe_marker_rgba(&mut buf, 640, 360, 1);
        assert!(matches_probe_color(&buf[0..4], 1, false));
        assert!(!matches_probe_color(&buf[0..4], 2, false));
        paint_probe_marker_rgba(&mut buf, 640, 360, 2);
        assert!(matches_probe_color(&buf[0..4], 2, false));
        assert!(!matches_probe_color(&buf[0..4], 1, false));
        // BGRA parity check.
        assert!(matches_probe_color(&[240, 220, 30, 255], 3, true));
        assert!(matches_probe_color(&[240, 30, 220, 255], 4, true));
    }
}
