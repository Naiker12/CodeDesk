// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Privacy-preserving QUIC path telemetry for iroh connections.
//! Reports path kind (`direct`, `relay`, `custom`, `unknown`), RTT, loss and congestion counters
//! without ever exposing IP addresses, ports, or relay tokens in JSON reports.

use iroh::endpoint::Connection;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    Direct,
    Relay,
    Custom,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct PathTelemetry {
    pub path_kind: PathKind,
    pub has_direct_path: bool,
    pub has_relay_path: bool,
    pub open_paths: usize,
    pub path_transitions: u64,
    pub quic_rtt_ms: Option<f64>,
    pub cwnd_bytes: Option<u64>,
    pub bandwidth_estimate_bps: Option<u64>,
    pub sent_packets: u64,
    pub lost_packets: u64,
    pub packet_loss_ratio: Option<f64>,
    pub congestion_events: u64,
    pub current_mtu: Option<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct PathTracker {
    last_kind: Option<PathKind>,
    transitions: u64,
    latest: PathTelemetry,
}

impl PathTracker {
    pub fn record_snapshot(&mut self, mut snapshot: PathTelemetry) -> PathTelemetry {
        if snapshot.path_kind != PathKind::Unknown {
            if let Some(prev) = self.last_kind {
                if prev != snapshot.path_kind {
                    self.transitions = self.transitions.saturating_add(1);
                }
            }
            self.last_kind = Some(snapshot.path_kind);
        }
        snapshot.path_transitions = self.transitions;
        self.latest = snapshot.clone();
        snapshot
    }

    pub fn sample_connection(&mut self, conn: &Connection) -> PathTelemetry {
        let mut has_direct = false;
        let mut has_relay = false;
        let paths = conn.paths();
        let open_paths = paths.len();
        let mut selected = None;
        let mut fallback = None;
        for path in paths.iter() {
            if path.is_ip() {
                has_direct = true;
            } else if path.is_relay() {
                has_relay = true;
            }
            if path.is_selected() {
                selected = Some(path.clone());
            } else if fallback.is_none() {
                fallback = Some(path);
            }
        }
        let chosen = selected.or(fallback);
        let conn_stats = conn.stats();
        let packet_loss_ratio = (conn_stats.sent_packets > 0)
            .then_some(conn_stats.lost_packets as f64 / conn_stats.sent_packets as f64);

        let snapshot = if let Some(path) = chosen {
            let kind = if path.is_ip() {
                PathKind::Direct
            } else if path.is_relay() {
                PathKind::Relay
            } else {
                PathKind::Custom
            };
            let stats = path.stats();
            PathTelemetry {
                path_kind: kind,
                has_direct_path: has_direct,
                has_relay_path: has_relay,
                open_paths,
                path_transitions: 0,
                quic_rtt_ms: Some(stats.rtt.as_secs_f64() * 1000.0),
                cwnd_bytes: Some(stats.cwnd),
                bandwidth_estimate_bps: stats.bandwidth_estimate,
                sent_packets: conn_stats.sent_packets,
                lost_packets: conn_stats.lost_packets,
                packet_loss_ratio,
                congestion_events: stats.congestion_events,
                current_mtu: Some(stats.current_mtu),
            }
        } else {
            PathTelemetry {
                path_kind: PathKind::Unknown,
                has_direct_path: has_direct,
                has_relay_path: has_relay,
                open_paths,
                path_transitions: 0,
                quic_rtt_ms: None,
                cwnd_bytes: None,
                bandwidth_estimate_bps: None,
                sent_packets: conn_stats.sent_packets,
                lost_packets: conn_stats.lost_packets,
                packet_loss_ratio,
                congestion_events: 0,
                current_mtu: None,
            }
        };
        self.record_snapshot(snapshot)
    }

    pub fn latest(&self) -> PathTelemetry {
        self.latest.clone()
    }
}

pub fn describe_peer_route(
    conn: &Connection,
    incoming_addr: &iroh::endpoint::IncomingAddr,
) -> (PathKind, Option<String>) {
    let paths = conn.paths();
    let mut selected = None;
    let mut fallback = None;
    for path in paths.iter() {
        if path.is_selected() {
            selected = Some(path.clone());
        } else if fallback.is_none() {
            fallback = Some(path);
        }
    }
    let path_kind = if let Some(path) = selected.or(fallback) {
        if path.is_ip() {
            PathKind::Direct
        } else if path.is_relay() {
            PathKind::Relay
        } else {
            PathKind::Custom
        }
    } else {
        PathKind::Unknown
    };
    if path_kind == PathKind::Relay {
        return (PathKind::Relay, None);
    }
    match incoming_addr {
        iroh::endpoint::IncomingAddr::Ip(addr) => (
            if path_kind == PathKind::Unknown {
                PathKind::Direct
            } else {
                path_kind
            },
            Some(addr.ip().to_string()),
        ),
        iroh::endpoint::IncomingAddr::Relay { .. } => (
            if path_kind == PathKind::Unknown {
                PathKind::Relay
            } else {
                path_kind
            },
            None,
        ),
        _ => (path_kind, None),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LatencyPongSample {
    pub probe_id: u32,
    pub sent_at_us: u64,
    pub host_processing_us: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_counts_real_path_transitions_and_ignores_unknown() {
        let mut tracker = PathTracker::default();
        let s1 = tracker.record_snapshot(PathTelemetry {
            path_kind: PathKind::Relay,
            has_relay_path: true,
            ..Default::default()
        });
        assert_eq!(s1.path_transitions, 0);

        let s2 = tracker.record_snapshot(PathTelemetry {
            path_kind: PathKind::Unknown,
            ..Default::default()
        });
        assert_eq!(s2.path_transitions, 0);

        let s3 = tracker.record_snapshot(PathTelemetry {
            path_kind: PathKind::Relay,
            has_relay_path: true,
            ..Default::default()
        });
        assert_eq!(s3.path_transitions, 0);

        let s4 = tracker.record_snapshot(PathTelemetry {
            path_kind: PathKind::Direct,
            has_direct_path: true,
            has_relay_path: true,
            ..Default::default()
        });
        assert_eq!(s4.path_transitions, 1);
        assert_eq!(tracker.latest().path_kind, PathKind::Direct);
    }
}
