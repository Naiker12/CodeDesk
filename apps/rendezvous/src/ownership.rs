// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::Mutex};

pub struct Ownership(Mutex<Connection>);
impl Ownership {
    pub fn open(path: Option<&Path>) -> Result<Self, String> {
        let conn = match path {
            Some(path) => Connection::open(path),
            None => Connection::open_in_memory(),
        }
        .map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS owners (id TEXT PRIMARY KEY, public_key TEXT NOT NULL, token_hash BLOB NOT NULL);")
            .map_err(|e| e.to_string())?;
        Ok(Self(Mutex::new(conn)))
    }
    /// First verified claimant owns an ID permanently; expiry/deletion only affects presence.
    pub fn claim(&self, id: &str, key: &str, token: &[u8; 32]) -> Result<(), (u16, &'static str)> {
        let conn = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let owner: Option<String> = conn
            .query_row("SELECT public_key FROM owners WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|_| (503, "Almacén de propiedad no disponible"))?;
        if let Some(owner) = owner {
            if owner != key {
                return Err((409, "El ID pertenece a otra identidad"));
            }
        } else {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM owners", [], |r| r.get(0))
                .map_err(|_| (503, "Almacén de propiedad no disponible"))?;
            if count >= 100_000 {
                return Err((503, "Límite de identidades alcanzado"));
            }
        }
        let changed = conn.execute(
            "INSERT INTO owners(id,public_key,token_hash) VALUES (?1,?2,?3)
            ON CONFLICT(id) DO UPDATE SET token_hash=excluded.token_hash WHERE owners.public_key=excluded.public_key",
            params![id, key, token.as_slice()],
        )
        .map_err(|_| (503, "No se pudo persistir la propiedad"))?;
        if changed == 0 {
            return Err((409, "El ID pertenece a otra identidad"));
        }
        Ok(())
    }
}
