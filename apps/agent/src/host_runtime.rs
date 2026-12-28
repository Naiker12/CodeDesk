// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::{policy::PolicyPermissions, service::LaunchPlan};
use codedesk_domain::{Permissions, Session};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HostConfig {
    pub device_id: String,
    pub rendezvous_url: String,
    pub receive_dir: Option<PathBuf>,
}
impl HostConfig {
    pub fn validate(&self, files: bool) -> Result<(), String> {
        codedesk_domain::DeviceId::parse(&self.device_id).map_err(|e| e.to_string())?;
        let url = url::Url::parse(&self.rendezvous_url).map_err(|_| "URL rendezvous inválida")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err("Rendezvous requiere HTTP(S) sin credenciales ni fragmento".into());
        }
        if files
            && !self
                .receive_dir
                .as_ref()
                .is_some_and(|p| p.is_absolute() && p.is_dir())
        {
            return Err(
                "Configura receiveDir como carpeta absoluta existente antes de permitir archivos"
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    active: bool,
    at_unix_ms: Option<u64>,
    local_id: Option<String>,
    peer_id: Option<String>,
    permissions: Option<PolicyPermissions>,
}

pub fn verified_session(
    raw: &[u8],
    local_id: &str,
    maximum: Permissions,
    now_ms: u64,
) -> Result<Session, String> {
    if raw.len() > 2048 {
        return Err("Estado del host fuera de límite".into());
    }
    let snapshot: Snapshot =
        serde_json::from_slice(raw).map_err(|_| "Estado del host incompleto")?;
    if !snapshot.active || snapshot.local_id.as_deref() != Some(local_id) {
        return Err("No hay sesión autenticada del host administrado".into());
    }
    let timestamp = snapshot.at_unix_ms.ok_or("Heartbeat ausente")?;
    if timestamp > now_ms.saturating_add(1000) || now_ms.saturating_sub(timestamp) > 2000 {
        return Err("Heartbeat del host caducado".into());
    }
    let granted = snapshot.permissions.ok_or("Permisos ausentes")?.to_domain();
    let cap = PolicyPermissions::from_domain(maximum).intersect(granted);
    if cap != granted {
        return Err("El host reportó permisos superiores a los autorizados".into());
    }
    let mut session = Session::request_authenticated(
        local_id,
        snapshot.peer_id.as_deref().ok_or("Peer ausente")?,
        maximum,
    )
    .map_err(|e| e.to_string())?;
    session.authenticate().map_err(|e| e.to_string())?;
    session.accept(granted).map_err(|e| e.to_string())?;
    Ok(session)
}

pub fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("No se pudo leer estado local: {e}"))?;
    if bytes.len() as u64 > max {
        return Err("Archivo local fuera de límite".into());
    }
    Ok(bytes)
}

#[cfg(windows)]
pub struct HostRuntime {
    process: crate::launcher::ElevatedProcess,
    snapshot: PathBuf,
    credential: PathBuf,
    local_id: String,
    maximum: Permissions,
    max_duration: Duration,
}

#[cfg(windows)]
impl HostRuntime {
    pub fn start(plan: &mut LaunchPlan, state: &Path, max_minutes: u32) -> Result<Self, String> {
        crate::trusted::validate(state, true)?;
        let config_path = state.join("host.json");
        crate::trusted::validate(&config_path, true)?;
        let config: HostConfig = serde_json::from_slice(&read_bounded(&config_path, 4096)?)
            .map_err(|_| "host.json inválido")?;
        config.validate(plan.permissions.files)?;
        if plan.permissions.files {
            crate::trusted::validate(config.receive_dir.as_ref().unwrap(), false)?;
        }
        let key_path = state.join("host.key");
        if key_path.exists() {
            crate::trusted::validate(&key_path, true)?;
        }
        let key = codedesk_infra_crypto::keystore::load_or_create_device_key(&key_path)?;
        let local_id = iroh_base::SecretKey::from_bytes(&key).public().to_string();
        let credential = state.join("host-otp.txt");
        if credential.exists() {
            crate::trusted::validate(&credential, true)?;
            std::fs::remove_file(&credential).map_err(|e| e.to_string())?;
        }
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let unique: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let snapshot = state.join(format!("session-{unique}.json"));
        let result = (|| {
            use std::io::Write;
            let otp = codedesk_infra_crypto::generate_otp()?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&credential)
                .and_then(|mut f| f.write_all(otp.as_bytes()))
                .map_err(|e| e.to_string())?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&snapshot)
                .and_then(|mut f| f.write_all(b"{\"active\":false}"))
                .map_err(|e| e.to_string())?;
            plan.args.extend([
                "--device-id".into(),
                config.device_id,
                "--rendezvous".into(),
                config.rendezvous_url,
                "--key-file".into(),
                key_path.to_string_lossy().into_owned(),
                "--otp-file".into(),
                credential.to_string_lossy().into_owned(),
                "--agent-session-file".into(),
                snapshot.to_string_lossy().into_owned(),
                "--duration-seconds".into(),
                (max_minutes as u64 * 60).to_string(),
                "--accept-timeout-seconds".into(),
                (max_minutes as u64 * 60).to_string(),
            ]);
            if plan.permissions.files {
                plan.args.extend([
                    "--receive-dir".into(),
                    config.receive_dir.unwrap().to_string_lossy().into_owned(),
                ]);
            }
            crate::launcher::launch(plan)
        })();
        match result {
            Ok(process) => Ok(Self {
                process,
                snapshot,
                credential,
                local_id,
                maximum: plan.permissions,
                max_duration: Duration::from_secs(max_minutes as u64 * 60),
            }),
            Err(e) => {
                let _ = std::fs::remove_file(&snapshot);
                let _ = std::fs::remove_file(&credential);
                Err(e)
            }
        }
    }
    pub fn running(&self) -> bool {
        self.process.running() && self.process.started.elapsed() < self.max_duration
    }
    pub fn session(&self) -> Option<Session> {
        if !self.running() {
            return None;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis() as u64;
        verified_session(
            &read_bounded(&self.snapshot, 2048).ok()?,
            &self.local_id,
            self.maximum,
            now,
        )
        .ok()
    }
}
#[cfg(windows)]
impl Drop for HostRuntime {
    fn drop(&mut self) {
        self.process.stop();
        let _ = std::fs::remove_file(&self.snapshot);
        let _ = std::fs::remove_file(&self.credential);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_configuration_requires_real_destination_and_bounded_safe_server() {
        let mut config = HostConfig {
            device_id: "731204556".into(),
            rendezvous_url: "https://example.com".into(),
            receive_dir: None,
        };
        assert!(config.validate(false).is_ok());
        assert!(config.validate(true).is_err());
        config.rendezvous_url = "https://user:pass@example.com".into();
        assert!(config.validate(false).is_err());
        config.rendezvous_url = "file:///C:/state".into();
        assert!(config.validate(false).is_err());
    }
    #[test]
    fn sas_context_requires_real_endpoint_grants_fresh_heartbeat_and_host_identity() {
        let local = "a".repeat(64);
        let peer = "b".repeat(64);
        let raw = |local: &str, input, at| {
            serde_json::json!({"active":true,"atUnixMs":at,"localId":local,"peerId":peer,
            "permissions":{"screen":true,"input":input,"clipboard":false,"files":false,"audio":false}}).to_string()
        };
        let session = verified_session(
            raw(&local, true, 10_000).as_bytes(),
            &local,
            Permissions::CONTROL,
            10_100,
        )
        .unwrap();
        assert!(session.authorize(codedesk_domain::Action::Input).is_ok());
        assert!(
            verified_session(
                raw(&local, true, 10_000).as_bytes(),
                &local,
                Permissions::VIEW,
                10_100
            )
            .is_err()
        );
        assert!(
            verified_session(
                raw(&local, true, 100).as_bytes(),
                &local,
                Permissions::CONTROL,
                10_100
            )
            .is_err()
        );
        assert!(
            verified_session(
                raw(&peer, true, 10_000).as_bytes(),
                &local,
                Permissions::CONTROL,
                10_100
            )
            .is_err()
        );
        assert!(
            verified_session(b"{\"active\":false}", &local, Permissions::CONTROL, 10_100).is_err()
        );
    }
}
