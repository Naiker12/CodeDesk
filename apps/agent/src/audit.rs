// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Bounded, secret-redacting JSONL security audit log for `codedesk-agent`.

use crate::policy::is_valid_peer_key;
use serde::Serialize;
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_AUDIT_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DETAIL_CHARS: usize = 200;

#[derive(Serialize)]
struct AuditLine<'a> {
    at_unix_ms: u64,
    event: &'a str,
    result: &'a str,
    desktop: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    peer_id: Option<&'a str>,
    detail: String,
}

fn sanitize_detail(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    for forbidden in ["otp", "password", "contraseña", "totp", "secret", "token"] {
        if lower.contains(forbidden) {
            return "[detalle redactado por seguridad]".into();
        }
    }
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(MAX_DETAIL_CHARS)
        .collect()
}

pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append_best_effort(
        &self,
        event: &str,
        result: &str,
        desktop: &str,
        peer_id: Option<&str>,
        detail: &str,
    ) {
        let _ = self.append(event, result, desktop, peer_id, detail);
    }

    pub fn append(
        &self,
        event: &str,
        result: &str,
        desktop: &str,
        peer_id: Option<&str>,
        detail: &str,
    ) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear carpeta de auditoría: {e}"))?;
        }
        if let Ok(meta) = std::fs::symlink_metadata(&self.path) {
            if meta.file_type().is_symlink() {
                return Err("El archivo de auditoría no puede ser un enlace simbólico".into());
            }
            if meta.len() >= MAX_AUDIT_FILE_BYTES {
                let rotated = self.path.with_extension("jsonl.1");
                let _ = std::fs::remove_file(&rotated);
                let _ = std::fs::rename(&self.path, &rotated);
            }
        }
        let at_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let safe_peer = peer_id.filter(|p| is_valid_peer_key(p));
        let line = AuditLine {
            at_unix_ms,
            event,
            result,
            desktop,
            peer_id: safe_peer,
            detail: sanitize_detail(detail),
        };
        let mut encoded = serde_json::to_string(&line).map_err(|e| e.to_string())?;
        encoded.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("No se pudo abrir auditoría: {e}"))?;
        file.write_all(encoded.as_bytes())
            .map_err(|e| format!("No se pudo escribir auditoría: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_filters_invalid_peer_ids() {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-agent-audit-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let log = AuditLog::new(dir.join("audit.jsonl"));
        log.append(
            "unattended_auth",
            "denied",
            "winlogon",
            Some("not-a-key"),
            "password=SUPERSECRET",
        )
        .unwrap();
        let peer = "d".repeat(64);
        log.append(
            "elevate_request",
            "ok",
            "default",
            Some(&peer),
            "monitor=1\ncontrol",
        )
        .unwrap();
        let text = std::fs::read_to_string(log.path()).unwrap();
        assert!(!text.contains("SUPERSECRET"));
        assert!(!text.contains("not-a-key"));
        assert!(text.contains("[detalle redactado por seguridad]"));
        assert!(text.contains(&peer));
        assert!(text.contains("monitor=1control"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
