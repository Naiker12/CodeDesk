// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Tauri adapter over codedesk-infra-storage (local SQLite repository).
//! Never stores OTPs, permanent passwords, or private keys.

use codedesk_infra_storage::{AuditEntry, ContactRecord, HistoryRecord, Storage};
use serde::{Deserialize, Serialize};
use std::{
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct LocalStorage(pub Mutex<Storage>);

impl LocalStorage {
    pub fn new(storage: Storage) -> Self {
        Self(Mutex::new(storage))
    }

    pub fn append_audit_best_effort(&self, event_type: &str, peer_id: Option<&str>, detail: &str) {
        if let Ok(db) = self.0.lock() {
            let _ = db.append_audit(now_ms(), event_type, peer_id, detail);
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn is_forbidden_setting_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "otp" | "password" | "contrasena" | "secret" | "secret_key" | "private_key" | "device_key"
    ) || lower.ends_with("_otp")
        || lower.ends_with("_password")
        || lower.ends_with("_secret")
        || lower.ends_with("_private_key")
        || lower.ends_with("_secret_key")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactDto {
    pub id: String,
    pub name: String,
    pub os: String,
    pub group_name: String,
    pub favorite: bool,
    pub verified: bool,
    pub notes: String,
    pub updated_at_ms: Option<i64>,
}

impl From<ContactRecord> for ContactDto {
    fn from(r: ContactRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            os: r.os,
            group_name: r.group_name,
            favorite: r.favorite,
            verified: r.verified,
            notes: r.notes,
            updated_at_ms: Some(r.updated_at_ms),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDto {
    pub id: i64,
    pub peer_id: String,
    pub peer_name: String,
    pub started_at_ms: i64,
    pub duration_seconds: i64,
    pub direction: String,
    pub mode: String,
}

impl From<HistoryRecord> for HistoryDto {
    fn from(r: HistoryRecord) -> Self {
        Self {
            id: r.id,
            peer_id: r.peer_id,
            peer_name: r.peer_name,
            started_at_ms: r.started_at_ms,
            duration_seconds: r.duration_seconds,
            direction: r.direction,
            mode: r.mode,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditDto {
    pub id: i64,
    pub at_ms: i64,
    pub event_type: String,
    pub peer_id: Option<String>,
    pub detail: String,
}

impl From<AuditEntry> for AuditDto {
    fn from(r: AuditEntry) -> Self {
        Self {
            id: r.id,
            at_ms: r.at_ms,
            event_type: r.event_type,
            peer_id: r.peer_id,
            detail: r.detail,
        }
    }
}

fn upsert_contact_inner(db: &Storage, contact: ContactDto) -> Result<(), String> {
    db.upsert_contact(&ContactRecord {
        id: contact.id,
        name: contact.name,
        os: contact.os,
        group_name: contact.group_name,
        favorite: contact.favorite,
        verified: contact.verified,
        notes: contact.notes,
        updated_at_ms: contact.updated_at_ms.unwrap_or_else(now_ms),
    })
}

fn set_setting_inner(db: &Storage, key: &str, value: &str) -> Result<(), String> {
    if is_forbidden_setting_key(key) {
        return Err("No se permite guardar contraseñas, OTP ni claves en ajustes".into());
    }
    db.set_setting(key, value)
}

#[tauri::command]
pub fn db_list_contacts(state: tauri::State<LocalStorage>) -> Result<Vec<ContactDto>, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    Ok(db.list_contacts()?.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub fn db_upsert_contact(
    state: tauri::State<LocalStorage>,
    contact: ContactDto,
) -> Result<(), String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    upsert_contact_inner(&db, contact)
}

#[tauri::command]
pub fn db_delete_contact(state: tauri::State<LocalStorage>, id: String) -> Result<bool, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    db.delete_contact(&id)
}

#[tauri::command]
pub fn db_list_history(
    state: tauri::State<LocalStorage>,
    limit: Option<usize>,
) -> Result<Vec<HistoryDto>, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    Ok(db
        .list_history(limit.unwrap_or(100))?
        .into_iter()
        .map(Into::into)
        .collect())
}

#[tauri::command]
pub fn db_record_history(
    state: tauri::State<LocalStorage>,
    peer_id: String,
    peer_name: String,
    started_at_ms: i64,
    duration_seconds: i64,
    direction: String,
    mode: String,
) -> Result<i64, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    db.record_history(
        &peer_id,
        &peer_name,
        started_at_ms,
        duration_seconds,
        &direction,
        &mode,
    )
}

#[tauri::command]
pub fn db_list_audit(
    state: tauri::State<LocalStorage>,
    limit: Option<usize>,
) -> Result<Vec<AuditDto>, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    Ok(db
        .list_audit(limit.unwrap_or(100))?
        .into_iter()
        .map(Into::into)
        .collect())
}

#[tauri::command]
pub fn db_get_setting(
    state: tauri::State<LocalStorage>,
    key: String,
) -> Result<Option<String>, String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    db.get_setting(&key)
}

#[tauri::command]
pub fn db_set_setting(
    state: tauri::State<LocalStorage>,
    key: String,
    value: String,
) -> Result<(), String> {
    let db = state.0.lock().map_err(|_| "Base local no disponible")?;
    set_setting_inner(&db, &key, &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_adapter_roundtrips_and_blocks_secret_settings() {
        let db = Storage::open_in_memory().unwrap();
        upsert_contact_inner(
            &db,
            ContactDto {
                id: "731 204 556".into(),
                name: "Equipo Oficina".into(),
                os: "Windows 11".into(),
                group_name: "Soporte".into(),
                favorite: true,
                verified: false,
                notes: "Prueba".into(),
                updated_at_ms: None,
            },
        )
        .unwrap();
        let contacts = db.list_contacts().unwrap();
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].id, "731204556");

        db.record_history("731204556", "Equipo Oficina", 500, 12, "out", "Control")
            .unwrap();
        assert_eq!(db.list_history(10).unwrap().len(), 1);

        db.append_audit(600, "p2p_host_start", Some("731204556"), "codec=h264-hw")
            .unwrap();
        assert_eq!(db.list_audit(10).unwrap().len(), 1);

        set_setting_inner(&db, "quality_mode", "Fluidez").unwrap();
        assert_eq!(
            db.get_setting("quality_mode").unwrap().as_deref(),
            Some("Fluidez")
        );
        for forbidden in ["otp", "host_otp", "password", "device_key", "private_key"] {
            assert!(set_setting_inner(&db, forbidden, "secret").is_err());
        }
    }
}
