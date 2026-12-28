// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Local supervisor heartbeat. Contains public identities and actual granted
//! permissions only; never credentials. The agent owns the protected directory.
use codedesk_domain::Permissions;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

pub struct AgentSession {
    active: Arc<Mutex<Option<serde_json::Value>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl AgentSession {
    pub fn start(path: Option<&PathBuf>) -> Result<Option<Self>, String> {
        let Some(path) = path else {
            return Ok(None);
        };
        let path = path.clone();
        let active = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (state, signal) = (active.clone(), stop.clone());
        // Fail before opening a listener if the supervisor file is inaccessible.
        std::fs::write(&path, b"{\"active\":false}")
            .map_err(|e| format!("Estado del agente inaccesible: {e}"))?;
        let worker = std::thread::Builder::new()
            .name("codedesk-agent-heartbeat".into())
            .spawn(move || {
                while !signal.load(Ordering::Acquire) {
                    let mut snapshot = state
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                        .unwrap_or(serde_json::json!({"active": false}));
                    snapshot["atUnixMs"] = serde_json::json!(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis() as u64
                    );
                    // Partial reads fail closed at the agent; no output is trusted after a stale heartbeat.
                    let _ = std::fs::write(&path, snapshot.to_string());
                    std::thread::sleep(Duration::from_millis(200));
                }
                let _ = std::fs::write(&path, b"{\"active\":false}");
            })
            .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            active,
            stop,
            worker: Some(worker),
        }))
    }
    pub fn authenticated(&self, local_id: &str, peer_id: &str, permissions: Permissions) {
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) = Some(serde_json::json!({
            "active":true, "localId":local_id, "peerId":peer_id,
            "permissions": {"screen":permissions.screen, "input":permissions.input,
                "clipboard":permissions.clipboard, "files":permissions.files, "audio":permissions.audio}
        }));
    }
    pub fn clear(&self) {
        *self.active.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}
impl Drop for AgentSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heartbeat_exposes_real_grants_and_is_cleared_on_disconnect_and_drop() {
        let path = std::env::temp_dir().join(format!(
            "codedesk-agent-session-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let session = AgentSession::start(Some(&path)).unwrap().unwrap();
        let wait_for = |active: bool| {
            let start = std::time::Instant::now();
            loop {
                if let Ok(raw) = std::fs::read(&path) {
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) {
                        if value["active"] == active {
                            return value;
                        }
                    }
                }
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        session.authenticated(&"a".repeat(64), &"b".repeat(64), Permissions::VIEW);
        let snapshot = wait_for(true);
        assert_eq!(snapshot["permissions"]["input"], false);
        assert_eq!(snapshot["peerId"], "b".repeat(64));
        assert!(snapshot["atUnixMs"].as_u64().is_some());
        session.clear();
        wait_for(false);
        session.authenticated(&"a".repeat(64), &"b".repeat(64), Permissions::CONTROL);
        wait_for(true);
        drop(session);
        wait_for(false);
        std::fs::remove_file(path).unwrap();
    }
}
