// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Persistent, fail-closed security policy enforced locally by `codedesk-agent`.
//! All privileged capabilities start disabled and stealth mode is structurally disallowed.

use codedesk_domain::{Action, Permissions, Session};
use serde::{Deserialize, Serialize};
use std::path::Path;
use subtle::ConstantTimeEq;

pub const POLICY_VERSION: u32 = 1;
pub const MAX_POLICY_BYTES: usize = 32 * 1024;
pub const MAX_ALLOWED_PEERS: usize = 64;
pub const MIN_SESSION_MINUTES: u32 = 1;
pub const MAX_SESSION_MINUTES: u32 = 480;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyPermissions {
    pub screen: bool,
    pub input: bool,
    pub clipboard: bool,
    pub files: bool,
    pub audio: bool,
}

impl Default for PolicyPermissions {
    fn default() -> Self {
        Self::from_domain(Permissions::VIEW)
    }
}

impl PolicyPermissions {
    pub fn from_domain(p: Permissions) -> Self {
        Self {
            screen: p.screen,
            input: p.input,
            clipboard: p.clipboard,
            files: p.files,
            audio: p.audio,
        }
    }

    pub fn to_domain(self) -> Permissions {
        Permissions {
            screen: self.screen,
            input: self.input,
            clipboard: self.clipboard,
            files: self.files,
            audio: self.audio,
        }
    }

    pub fn intersect(self, requested: Permissions) -> Permissions {
        Permissions {
            screen: self.screen && requested.screen,
            input: self.input && requested.input,
            clipboard: self.clipboard && requested.clipboard,
            files: self.files && requested.files,
            audio: self.audio && requested.audio,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPolicy {
    pub unattended_enabled: bool,
    pub allow_elevation: bool,
    pub allow_sas: bool,
    pub require_totp: bool,
    pub unattended_max_perms: Permissions,
    pub max_session_minutes: u32,
    /// Full 64-hex Ed25519 EndpointIds authorized for unattended access (empty = deny all).
    pub allowed_peer_keys: Vec<String>,
    /// Must always remain `true`; remote control without a visible notice is forbidden.
    require_visible_banner: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyFile {
    version: u32,
    unattended_enabled: bool,
    allow_elevation: bool,
    allow_sas: bool,
    require_totp: bool,
    unattended_max_perms: PolicyPermissions,
    max_session_minutes: u32,
    allowed_peer_keys: Vec<String>,
}

impl Default for AgentPolicy {
    fn default() -> Self {
        Self {
            unattended_enabled: false,
            allow_elevation: false,
            allow_sas: false,
            require_totp: true,
            unattended_max_perms: Permissions::VIEW,
            max_session_minutes: 60,
            allowed_peer_keys: Vec::new(),
            require_visible_banner: true,
        }
    }
}

pub fn is_valid_peer_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

impl AgentPolicy {
    pub fn new(unattended_enabled: bool, allow_elevation: bool, allow_sas: bool) -> Self {
        Self {
            unattended_enabled,
            allow_elevation,
            allow_sas,
            require_visible_banner: true,
            ..Self::default()
        }
    }

    /// Always returns `true`; stealth operation is structurally prohibited.
    pub fn require_visible_banner(&self) -> bool {
        let _ = self.require_visible_banner;
        true
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_SESSION_MINUTES..=MAX_SESSION_MINUTES).contains(&self.max_session_minutes) {
            return Err(format!(
                "max_session_minutes debe estar entre {MIN_SESSION_MINUTES} y {MAX_SESSION_MINUTES}"
            ));
        }
        if self.allowed_peer_keys.len() > MAX_ALLOWED_PEERS {
            return Err(format!(
                "La lista de peers permitidos supera el máximo de {MAX_ALLOWED_PEERS}"
            ));
        }
        for key in &self.allowed_peer_keys {
            if !is_valid_peer_key(key) {
                return Err(
                    "Cada identidad permitida debe ser una clave pública Ed25519 de 64 caracteres hexadecimales".into(),
                );
            }
        }
        Ok(())
    }

    pub fn allow_peer(&mut self, peer_key: &str) -> Result<bool, String> {
        let normalized = peer_key.trim().to_ascii_lowercase();
        if !is_valid_peer_key(&normalized) {
            return Err("Identidad Ed25519 inválida (se esperan 64 caracteres hex)".into());
        }
        if self.allowed_peer_keys.iter().any(|k| k == &normalized) {
            return Ok(false);
        }
        if self.allowed_peer_keys.len() >= MAX_ALLOWED_PEERS {
            return Err(format!(
                "Límite alcanzado: máximo {MAX_ALLOWED_PEERS} identidades permitidas"
            ));
        }
        self.allowed_peer_keys.push(normalized);
        Ok(true)
    }

    pub fn revoke_peer(&mut self, peer_key: &str) -> Result<bool, String> {
        let normalized = peer_key.trim().to_ascii_lowercase();
        if !is_valid_peer_key(&normalized) {
            return Err("Identidad Ed25519 inválida (se esperan 64 caracteres hex)".into());
        }
        let before = self.allowed_peer_keys.len();
        self.allowed_peer_keys.retain(|k| k != &normalized);
        Ok(self.allowed_peer_keys.len() != before)
    }

    /// Constant-time check against the normalized Ed25519 allowlist.
    pub fn is_peer_allowed(&self, peer_key: &str) -> bool {
        if !is_valid_peer_key(peer_key) || self.allowed_peer_keys.is_empty() {
            return false;
        }
        let normalized = peer_key.to_ascii_lowercase();
        let needle = normalized.as_bytes();
        let mut matched = 0u8;
        for allowed in &self.allowed_peer_keys {
            let candidate = allowed.to_ascii_lowercase();
            matched |= u8::from(bool::from(candidate.as_bytes().ct_eq(needle)));
        }
        matched != 0
    }

    pub fn effective_unattended_perms(&self, requested: Permissions) -> Permissions {
        PolicyPermissions::from_domain(self.unattended_max_perms).intersect(requested)
    }

    pub fn can_elevate(&self) -> Result<(), &'static str> {
        if !self.allow_elevation {
            return Err("La elevación UAC está desactivada en la política local");
        }
        Ok(())
    }

    pub fn can_send_sas(&self, session: &Session) -> Result<(), &'static str> {
        if !self.allow_sas {
            return Err("El envío de Ctrl+Alt+Supr (SAS) está desactivado en la política local");
        }
        if session.authorize(Action::Input).is_err() {
            return Err("SAS requiere sesión autenticada con permiso de teclado y mouse");
        }
        Ok(())
    }

    pub fn can_accept_unattended(&self) -> Result<(), &'static str> {
        if !self.unattended_enabled {
            return Err("El acceso desatendido está desactivado por defecto");
        }
        if self.allowed_peer_keys.is_empty() {
            return Err("El acceso desatendido requiere al menos una identidad Ed25519 permitida");
        }
        Ok(())
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| format!("No se pudo leer política ({}): {e}", path.display()))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("El archivo de política debe ser un archivo regular (no enlace)".into());
        }
        if meta.len() == 0 || meta.len() > MAX_POLICY_BYTES as u64 {
            return Err("Archivo de política vacío o fuera de límite".into());
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("No se pudo leer archivo de política: {e}"))?;
        let parsed: PolicyFile = serde_json::from_str(&raw)
            .map_err(|e| format!("Política inválida o con campos desconocidos: {e}"))?;
        if parsed.version != POLICY_VERSION {
            return Err(format!(
                "Versión de política no soportada: {} (esperada {POLICY_VERSION})",
                parsed.version
            ));
        }
        let mut policy = Self {
            unattended_enabled: parsed.unattended_enabled,
            allow_elevation: parsed.allow_elevation,
            allow_sas: parsed.allow_sas,
            require_totp: parsed.require_totp,
            unattended_max_perms: parsed.unattended_max_perms.to_domain(),
            max_session_minutes: parsed.max_session_minutes,
            allowed_peer_keys: parsed
                .allowed_peer_keys
                .into_iter()
                .map(|k| k.to_ascii_lowercase())
                .collect(),
            require_visible_banner: true,
        };
        policy.validate()?;
        policy.allowed_peer_keys.sort();
        policy.allowed_peer_keys.dedup();
        Ok(policy)
    }

    /// Loads policy if present, otherwise returns safe-default (all privileged features off).
    /// A corrupt or invalid file returns `Err` (fail closed) rather than silently resetting.
    pub fn load_or_default(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::load_from_path(path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let mut normalized = self.allowed_peer_keys.clone();
        for key in &mut normalized {
            *key = key.to_ascii_lowercase();
        }
        normalized.sort();
        normalized.dedup();
        let file = PolicyFile {
            version: POLICY_VERSION,
            unattended_enabled: self.unattended_enabled,
            allow_elevation: self.allow_elevation,
            allow_sas: self.allow_sas,
            require_totp: self.require_totp,
            unattended_max_perms: PolicyPermissions::from_domain(self.unattended_max_perms),
            max_session_minutes: self.max_session_minutes,
            allowed_peer_keys: normalized,
        };
        let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear carpeta de política: {e}"))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, format!("{json}\n"))
            .map_err(|e| format!("No se pudo escribir política temporal: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("No se pudo publicar política: {e}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::{DeviceId, Permissions, Session};

    fn active_session(allow_input: bool) -> Session {
        let host = DeviceId::parse("123456789").unwrap();
        let peer = DeviceId::parse("987654321").unwrap();
        let perms = Permissions {
            screen: true,
            input: allow_input,
            clipboard: false,
            files: false,
            audio: false,
        };
        let mut session = Session::request(&host, peer, perms).unwrap();
        session.authenticate().unwrap();
        session.accept(perms).unwrap();
        session
    }

    #[test]
    fn default_policy_denies_all_privileged_actions_and_forces_banner() {
        let policy = AgentPolicy::default();
        assert!(policy.require_visible_banner());
        assert!(policy.require_totp);
        assert!(policy.can_elevate().is_err());
        assert!(policy.can_accept_unattended().is_err());
        assert_eq!(policy.unattended_max_perms, Permissions::VIEW);
        let session = active_session(true);
        assert!(policy.can_send_sas(&session).is_err());
    }

    #[test]
    fn sas_requires_both_local_policy_and_session_input_permission() {
        let policy = AgentPolicy::new(false, true, true);
        assert!(policy.require_visible_banner());
        assert!(policy.can_elevate().is_ok());

        let view_only = active_session(false);
        assert!(policy.can_send_sas(&view_only).is_err());

        let full_control = active_session(true);
        assert!(policy.can_send_sas(&full_control).is_ok());
    }

    #[test]
    fn unattended_requires_non_empty_allowlist_and_clamps_permissions() {
        let mut policy = AgentPolicy::new(true, false, false);
        assert!(policy.can_accept_unattended().is_err());
        let peer = "A".repeat(64);
        assert!(policy.allow_peer(&peer).unwrap());
        assert!(!policy.allow_peer(&peer.to_ascii_lowercase()).unwrap());
        assert!(policy.can_accept_unattended().is_ok());
        assert!(policy.is_peer_allowed(&peer.to_ascii_lowercase()));
        assert!(!policy.is_peer_allowed(&"b".repeat(64)));
        assert!(!policy.is_peer_allowed("123456789"));

        let clamped = policy.effective_unattended_perms(Permissions::CONTROL);
        assert!(clamped.screen);
        assert!(!clamped.input);
        assert!(policy.revoke_peer(&peer).unwrap());
        assert!(policy.can_accept_unattended().is_err());
    }

    #[test]
    fn persists_policy_and_rejects_unknown_fields_or_corrupt_files() {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-agent-policy-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("policy.json");
        assert_eq!(
            AgentPolicy::load_or_default(&path).unwrap(),
            AgentPolicy::default()
        );
        let mut policy = AgentPolicy {
            allow_elevation: true,
            ..AgentPolicy::default()
        };
        policy.allow_peer(&"c".repeat(64)).unwrap();
        policy.save_to_path(&path).unwrap();

        let loaded = AgentPolicy::load_from_path(&path).unwrap();
        assert_eq!(loaded, policy);
        assert!(loaded.require_visible_banner());

        std::fs::write(
            &path,
            r#"{"version":1,"unattended_enabled":false,"allow_elevation":false,"allow_sas":false,"require_totp":true,"unattended_max_perms":{"screen":true,"input":false,"clipboard":false,"files":false,"audio":false},"max_session_minutes":60,"allowed_peer_keys":[],"require_visible_banner":false}"#,
        )
        .unwrap();
        assert!(AgentPolicy::load_from_path(&path).is_err());

        std::fs::write(&path, "{broken").unwrap();
        assert!(AgentPolicy::load_or_default(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
