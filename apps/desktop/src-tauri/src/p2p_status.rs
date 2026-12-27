// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeerPermissions {
    pub screen: bool,
    pub input: bool,
    pub clipboard: bool,
    pub files: bool,
    pub audio: bool,
}

impl PeerPermissions {
    pub fn summary(&self) -> String {
        [
            (self.screen, "screen"),
            (self.input, "input"),
            (self.clipboard, "clipboard"),
            (self.files, "files"),
            (self.audio, "audio"),
        ]
        .into_iter()
        .filter_map(|(yes, label)| yes.then_some(label))
        .collect::<Vec<_>>()
        .join(",")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditEvent {
    ConsentRejected {
        peer_id: Option<String>,
    },
    Connected {
        peer_id: Option<String>,
        permissions: Option<PeerPermissions>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerMeta {
    pub remote_ip: Option<String>,
    pub path_kind: Option<String>,
    pub peer_name: Option<String>,
    pub peer_os: Option<String>,
    pub peer_device_id: Option<String>,
}

fn clean_opt_text(raw: Option<String>, max_bytes: usize) -> Option<String> {
    let text = raw?;
    let clean: String = text.trim().chars().filter(|c| !c.is_control()).collect();
    if clean.is_empty() || clean.len() > max_bytes {
        None
    } else {
        Some(clean)
    }
}

fn clean_opt_ip(raw: Option<String>) -> Option<String> {
    let ip: std::net::IpAddr = raw?.trim().parse().ok()?;
    Some(ip.to_string())
}

fn clean_opt_device_id(raw: Option<String>) -> Option<String> {
    let id = raw?;
    let parsed = codedesk_domain::DeviceId::parse(&id).ok()?;
    Some(parsed.as_str().to_owned())
}

fn clean_opt_path_kind(raw: Option<String>) -> Option<String> {
    match raw.as_deref() {
        Some("direct") => Some("direct".into()),
        Some("relay") => Some("relay".into()),
        Some("custom") => Some("custom".into()),
        Some("unknown") => Some("unknown".into()),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservedEvent {
    Ignored,
    Handled,
    ConsentPending { peer_id: String, meta: PeerMeta },
}

#[derive(Default)]
pub struct Lifecycle {
    registered_until: Option<Instant>,
    registration_failed: bool,
    connected: bool,
    stopped: bool,
    awaiting_consent: bool,
    pub peer_id: Option<String>,
    pub peer_permissions: Option<PeerPermissions>,
    pub peer_meta: Option<PeerMeta>,
    pending_audit: VecDeque<AuditEvent>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    event: String,
    ttl_seconds: Option<u64>,
    peer_id: Option<String>,
    permissions: Option<PeerPermissions>,
    remote_ip: Option<String>,
    path_kind: Option<String>,
    peer_name: Option<String>,
    peer_os: Option<String>,
    peer_device_id: Option<String>,
}

impl Lifecycle {
    /// Returns recognized events only. Never accepts credentials from child logs.
    pub fn observe(&mut self, line: &str, now: Instant) -> bool {
        !matches!(self.observe_event(line, now), ObservedEvent::Ignored)
    }

    pub fn observe_event(&mut self, line: &str, now: Instant) -> ObservedEvent {
        let Some(raw) = line.strip_prefix("CODEDESK_P2P_EVENT=") else {
            return ObservedEvent::Ignored;
        };
        if raw.len() > 2048 {
            return ObservedEvent::Ignored;
        }
        let Ok(event) = serde_json::from_str::<Event>(raw) else {
            return ObservedEvent::Ignored;
        };
        match event.event.as_str() {
            "registered" => {
                let Some(seconds) = event.ttl_seconds.filter(|v| (1..=86400).contains(v)) else {
                    return ObservedEvent::Ignored;
                };
                let ttl = Duration::from_secs(seconds);
                // Stop advertising availability before the server lease actually expires.
                self.registered_until = Some(now + ttl - (ttl / 10).min(Duration::from_secs(5)));
                self.registration_failed = false;
            }
            "registration-error" => self.registration_failed = true,
            "consent-pending" => {
                let Some(peer) = event
                    .peer_id
                    .filter(|p| p.len() == 64 && p.bytes().all(|b| b.is_ascii_hexdigit()))
                else {
                    return ObservedEvent::Ignored;
                };
                let meta = PeerMeta {
                    remote_ip: clean_opt_ip(event.remote_ip),
                    path_kind: clean_opt_path_kind(event.path_kind),
                    peer_name: clean_opt_text(event.peer_name, 64),
                    peer_os: clean_opt_text(event.peer_os, 48),
                    peer_device_id: clean_opt_device_id(event.peer_device_id),
                };
                self.peer_id = Some(peer.clone());
                self.peer_permissions = event.permissions;
                self.peer_meta = Some(meta.clone());
                self.awaiting_consent = true;
                return ObservedEvent::ConsentPending {
                    peer_id: peer,
                    meta,
                };
            }
            "consent-rejected" => {
                self.awaiting_consent = false;
                let peer_id = self.peer_id.take();
                self.peer_permissions = None;
                self.peer_meta = None;
                self.push_audit(AuditEvent::ConsentRejected { peer_id });
            }
            "connected" => {
                self.awaiting_consent = false;
                self.connected = true;
                self.push_audit(AuditEvent::Connected {
                    peer_id: self.peer_id.clone(),
                    permissions: self.peer_permissions.clone(),
                });
            }
            "stopped" => {
                self.stopped = true;
                self.awaiting_consent = false;
                self.peer_id = None;
                self.peer_permissions = None;
                self.peer_meta = None;
            }
            _ => return ObservedEvent::Ignored,
        }
        ObservedEvent::Handled
    }

    fn push_audit(&mut self, event: AuditEvent) {
        if self.pending_audit.len() >= 64 {
            self.pending_audit.pop_front();
        }
        self.pending_audit.push_back(event);
    }

    pub fn take_audit_events(&mut self) -> Vec<AuditEvent> {
        self.pending_audit.drain(..).collect()
    }

    pub fn phase(&self, host: bool, now: Instant) -> &'static str {
        if self.stopped {
            return "stopped";
        }
        if self.connected {
            return "connected";
        }
        if self.awaiting_consent {
            return "awaiting-consent";
        }
        if !host {
            return "connecting";
        }
        if self.registration_failed {
            return "unavailable";
        }
        match self.registered_until {
            Some(until) if now < until => "waiting",
            Some(_) => "unavailable",
            None => "starting",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reception_requires_a_live_acknowledged_lease_and_recovers_after_renewal() {
        let mut state = Lifecycle::default();
        let now = Instant::now();
        assert_eq!(state.phase(true, now), "starting");
        assert!(!state.observe(
            "CODEDESK_P2P_EVENT={\"event\":\"registered\",\"ttlSeconds\":0}",
            now
        ));
        let ack = "CODEDESK_P2P_EVENT={\"event\":\"registered\",\"ttlSeconds\":120}";
        assert!(state.observe(ack, now));
        assert_eq!(state.phase(true, now), "waiting");
        assert!(!state.observe(
            "CODEDESK_P2P_EVENT={\"event\":\"consent-pending\",\"peerId\":\"bad\"}",
            now
        ));
        let pending = format!(
            "CODEDESK_P2P_EVENT={{\"event\":\"consent-pending\",\"peerId\":\"{}\",\"remoteIp\":\"192.168.1.42\",\"pathKind\":\"direct\",\"peerName\":\"PC Oficina\",\"peerOs\":\"Windows\",\"peerDeviceId\":\"731204556\",\"permissions\":{{\"screen\":true,\"input\":true,\"clipboard\":false,\"files\":false,\"audio\":false}}}}",
            "1".repeat(64)
        );
        assert!(state.observe(&pending, now));
        assert_eq!(state.phase(true, now), "awaiting-consent");
        assert_eq!(
            state
                .peer_meta
                .as_ref()
                .and_then(|m| m.remote_ip.as_deref()),
            Some("192.168.1.42")
        );
        assert_eq!(
            state
                .peer_meta
                .as_ref()
                .and_then(|m| m.peer_name.as_deref()),
            Some("PC Oficina")
        );
        assert_eq!(
            state.peer_permissions.as_ref().unwrap().summary(),
            "screen,input"
        );
        assert!(state.observe(ack, now));
        assert_eq!(state.phase(true, now), "awaiting-consent");
        state.observe("CODEDESK_P2P_EVENT={\"event\":\"consent-rejected\"}", now);
        assert_eq!(state.phase(true, now), "waiting");
        assert!(state.peer_id.is_none());
        assert!(state.peer_permissions.is_none());
        assert_eq!(
            state.take_audit_events(),
            vec![AuditEvent::ConsentRejected {
                peer_id: Some("1".repeat(64))
            }]
        );
        assert_eq!(
            state.phase(true, now + Duration::from_secs(116)),
            "unavailable"
        );
        assert!(state.observe("CODEDESK_P2P_EVENT={\"event\":\"registration-error\"}", now));
        assert_eq!(state.phase(true, now), "unavailable");
        state.observe(ack, now + Duration::from_secs(120));
        assert_eq!(state.phase(true, now + Duration::from_secs(121)), "waiting");
        state.observe("CODEDESK_P2P_EVENT={\"event\":\"connected\"}", now);
        state.observe(ack, now);
        assert_eq!(state.phase(true, now), "connected");
        assert_eq!(state.phase(false, now), "connected");
        assert_eq!(
            state.take_audit_events(),
            vec![AuditEvent::Connected {
                peer_id: None,
                permissions: None
            }]
        );
        state.observe("CODEDESK_P2P_EVENT={\"event\":\"stopped\"}", now);
        state.observe(ack, now);
        assert_eq!(state.phase(true, now), "stopped");
    }
}
