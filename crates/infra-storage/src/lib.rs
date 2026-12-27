// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Local SQLite repository for address book, session history, preferences, and audit log.
//! Uses parameterized queries only, WAL mode, schema versioning, and bounded audit retention.
//! Never stores OTPs, permanent passwords, or raw private keys.

use codedesk_domain::DeviceId;
use rusqlite::{Connection, params};
use std::path::Path;

pub const SCHEMA_VERSION: i32 = 1;
pub const MAX_AUDIT_ROWS: i64 = 10_000;
pub const MAX_TEXT_LEN: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactRecord {
    pub id: String,
    pub name: String,
    pub os: String,
    pub group_name: String,
    pub favorite: bool,
    pub verified: bool,
    pub notes: String,
    pub updated_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRecord {
    pub id: i64,
    pub peer_id: String,
    pub peer_name: String,
    pub started_at_ms: i64,
    pub duration_seconds: i64,
    pub direction: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub id: i64,
    pub at_ms: i64,
    pub event_type: String,
    pub peer_id: Option<String>,
    pub detail: String,
}

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("No se pudo abrir SQLite: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("WAL falló: {e}"))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn =
            Connection::open_in_memory().map_err(|e| format!("SQLite en memoria falló: {e}"))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, String> {
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| e.to_string())?;
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if version > SCHEMA_VERSION {
            return Err(format!(
                "Base local de versión futura ({version} > {SCHEMA_VERSION})"
            ));
        }
        if version < 1 {
            conn.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS contacts (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    os TEXT NOT NULL DEFAULT 'Desconocido',
                    group_name TEXT NOT NULL DEFAULT 'General',
                    favorite INTEGER NOT NULL DEFAULT 0,
                    verified INTEGER NOT NULL DEFAULT 0,
                    notes TEXT NOT NULL DEFAULT '',
                    updated_at_ms INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS session_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    peer_id TEXT NOT NULL,
                    peer_name TEXT NOT NULL,
                    started_at_ms INTEGER NOT NULL,
                    duration_seconds INTEGER NOT NULL,
                    direction TEXT NOT NULL,
                    mode TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS audit_log (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    at_ms INTEGER NOT NULL,
                    event_type TEXT NOT NULL,
                    peer_id TEXT,
                    detail TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_history_started ON session_history(started_at_ms DESC);
                CREATE INDEX IF NOT EXISTS idx_audit_at ON audit_log(at_ms DESC);
                PRAGMA user_version = 1;
                ",
            )
            .map_err(|e| format!("Error inicializando esquema SQLite: {e}"))?;
        }
        Ok(Self { conn })
    }

    pub fn upsert_contact(&self, c: &ContactRecord) -> Result<(), String> {
        let id = DeviceId::parse(&c.id).map_err(|e| e.to_string())?;
        validate_non_empty(&c.name, 80, "Nombre")?;
        validate_len(&c.os, 40, "Sistema")?;
        validate_len(&c.group_name, 40, "Grupo")?;
        validate_len(&c.notes, MAX_TEXT_LEN, "Notas")?;
        self.conn
            .execute(
                "INSERT INTO contacts (id, name, os, group_name, favorite, verified, notes, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   os = excluded.os,
                   group_name = excluded.group_name,
                   favorite = excluded.favorite,
                   verified = excluded.verified,
                   notes = excluded.notes,
                   updated_at_ms = excluded.updated_at_ms",
                params![
                    id.as_str(),
                    c.name.trim(),
                    c.os.trim(),
                    c.group_name.trim(),
                    i32::from(c.favorite),
                    i32::from(c.verified),
                    c.notes,
                    c.updated_at_ms
                ],
            )
            .map_err(|e| format!("Error guardando contacto: {e}"))?;
        Ok(())
    }

    pub fn list_contacts(&self) -> Result<Vec<ContactRecord>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, os, group_name, favorite, verified, notes, updated_at_ms
                 FROM contacts ORDER BY favorite DESC, name COLLATE NOCASE ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ContactRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    os: row.get(2)?,
                    group_name: row.get(3)?,
                    favorite: row.get::<_, i32>(4)? != 0,
                    verified: row.get::<_, i32>(5)? != 0,
                    notes: row.get(6)?,
                    updated_at_ms: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn delete_contact(&self, id: &str) -> Result<bool, String> {
        let parsed = DeviceId::parse(id).map_err(|e| e.to_string())?;
        let changed = self
            .conn
            .execute(
                "DELETE FROM contacts WHERE id = ?1",
                params![parsed.as_str()],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    }

    pub fn record_history(
        &self,
        peer_id: &str,
        peer_name: &str,
        started_at_ms: i64,
        duration_seconds: i64,
        direction: &str,
        mode: &str,
    ) -> Result<i64, String> {
        let parsed = DeviceId::parse(peer_id).map_err(|e| e.to_string())?;
        validate_non_empty(peer_name, 80, "Nombre del equipo")?;
        if !matches!(direction, "in" | "out") {
            return Err("Dirección inválida".into());
        }
        if duration_seconds < 0 {
            return Err("Duración inválida".into());
        }
        validate_non_empty(mode, 32, "Modo")?;
        self.conn
            .execute(
                "INSERT INTO session_history (peer_id, peer_name, started_at_ms, duration_seconds, direction, mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![parsed.as_str(), peer_name.trim(), started_at_ms, duration_seconds, direction, mode],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_history(&self, limit: usize) -> Result<Vec<HistoryRecord>, String> {
        let capped = limit.clamp(1, 500) as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, peer_id, peer_name, started_at_ms, duration_seconds, direction, mode
                 FROM session_history ORDER BY started_at_ms DESC, id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![capped], |row| {
                Ok(HistoryRecord {
                    id: row.get(0)?,
                    peer_id: row.get(1)?,
                    peer_name: row.get(2)?,
                    started_at_ms: row.get(3)?,
                    duration_seconds: row.get(4)?,
                    direction: row.get(5)?,
                    mode: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Appends an audit event (never pass OTPs, passwords, or private keys in `detail`).
    pub fn append_audit(
        &self,
        at_ms: i64,
        event_type: &str,
        peer_id: Option<&str>,
        detail: &str,
    ) -> Result<(), String> {
        validate_non_empty(event_type, 64, "Tipo de evento")?;
        validate_len(detail, MAX_TEXT_LEN, "Detalle de auditoría")?;
        let normalized_peer = match peer_id {
            Some(p) => Some(
                DeviceId::parse(p)
                    .map_err(|e| e.to_string())?
                    .as_str()
                    .to_owned(),
            ),
            None => None,
        };
        self.conn
            .execute(
                "INSERT INTO audit_log (at_ms, event_type, peer_id, detail) VALUES (?1, ?2, ?3, ?4)",
                params![at_ms, event_type, normalized_peer, detail],
            )
            .map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "DELETE FROM audit_log WHERE id NOT IN (
                    SELECT id FROM audit_log ORDER BY id DESC LIMIT ?1
                )",
                params![MAX_AUDIT_ROWS],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditEntry>, String> {
        let capped = limit.clamp(1, 500) as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, at_ms, event_type, peer_id, detail
                 FROM audit_log ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![capped], |row| {
                Ok(AuditEntry {
                    id: row.get(0)?,
                    at_ms: row.get(1)?,
                    event_type: row.get(2)?,
                    peer_id: row.get(3)?,
                    detail: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        validate_non_empty(key, 64, "Clave")?;
        validate_len(value, MAX_TEXT_LEN, "Valor")?;
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![key]).map_err(|e| e.to_string())?;
        match rows.next().map_err(|e| e.to_string())? {
            Some(row) => row.get(0).map(Some).map_err(|e| e.to_string()),
            None => Ok(None),
        }
    }
}

fn validate_non_empty(value: &str, max_bytes: usize, label: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{label} no puede estar vacío"));
    }
    validate_len(value, max_bytes, label)
}

fn validate_len(value: &str, max_bytes: usize, label: &str) -> Result<(), String> {
    if value.len() > max_bytes {
        return Err(format!("{label} supera el límite de {max_bytes} bytes"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_crud_handles_favorites_and_sql_injection_safely() {
        let db = Storage::open_in_memory().unwrap();
        let hostile_name = "PC'); DROP TABLE contacts; --";
        db.upsert_contact(&ContactRecord {
            id: "731 204 556".into(),
            name: hostile_name.into(),
            os: "Windows 11".into(),
            group_name: "Oficina".into(),
            favorite: true,
            verified: false,
            notes: "nota ñandú".into(),
            updated_at_ms: 1000,
        })
        .unwrap();
        db.upsert_contact(&ContactRecord {
            id: "109443720".into(),
            name: "Alfa".into(),
            os: "Linux".into(),
            group_name: "Servidores".into(),
            favorite: false,
            verified: true,
            notes: "".into(),
            updated_at_ms: 1001,
        })
        .unwrap();
        let list = db.list_contacts().unwrap();
        assert_eq!(list.len(), 2);
        // Favorite comes first despite alphabetical order.
        assert_eq!(list[0].id, "731204556");
        assert_eq!(list[0].name, hostile_name);
        assert!(db.delete_contact("731204556").unwrap());
        assert_eq!(db.list_contacts().unwrap().len(), 1);
        assert!(
            db.upsert_contact(&ContactRecord {
                id: "000000000".into(),
                name: "bad".into(),
                os: "".into(),
                group_name: "".into(),
                favorite: false,
                verified: false,
                notes: "".into(),
                updated_at_ms: 0,
            })
            .is_err()
        );
    }

    #[test]
    fn history_audit_and_settings_persist_in_order() {
        let db = Storage::open_in_memory().unwrap();
        db.record_history("731204556", "PC-Oficina", 100, 30, "out", "Control")
            .unwrap();
        db.record_history("109443720", "Servidor-01", 200, 90, "in", "Solo ver")
            .unwrap();
        let hist = db.list_history(10).unwrap();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].peer_id, "109443720");
        assert!(
            db.record_history("731204556", "X", 0, -1, "out", "Control")
                .is_err()
        );

        db.append_audit(1000, "auth_ok", Some("731204556"), "SPAKE2 verified")
            .unwrap();
        db.append_audit(2000, "session_close", None, "Normal close")
            .unwrap();
        let audit = db.list_audit(10).unwrap();
        assert_eq!(audit.len(), 2);
        assert_eq!(audit[0].event_type, "session_close");
        assert_eq!(audit[1].peer_id.as_deref(), Some("731204556"));

        db.set_setting("quality", "Nitidez").unwrap();
        db.set_setting("quality", "Fluidez").unwrap();
        assert_eq!(
            db.get_setting("quality").unwrap().as_deref(),
            Some("Fluidez")
        );
        assert!(db.get_setting("missing").unwrap().is_none());
    }
}
