// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Minimal self-hostable HTTP/1.1 rendezvous registry mapping 9-digit DeviceId -> iroh EndpointAddr ticket.
//! Security invariants:
//! - Never stores or sees OTPs / passwords.
//! - Registration is protected by a BLAKE3 hash of the host's owner_token so peers cannot hijack active IDs.
//! - Strict bounds on request size (8 KiB), ticket size (4 KiB), entry count (10_000), and TTL (120 s).
//! - Deploy behind TLS (e.g., Caddy/Nginx) for Internet use.

use codedesk_domain::DeviceId;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

pub const MAX_REQUEST_BYTES: usize = 8 * 1024;
pub const MAX_TICKET_BYTES: usize = 4 * 1024;
pub const MAX_ENTRIES: usize = 10_000;
pub const MAX_PRESENCE_IDS: usize = 50;
pub const DEFAULT_TTL: Duration = Duration::from_secs(120);

#[derive(Deserialize, Serialize)]
pub struct PresenceRequest {
    pub ids: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct PresenceResponse {
    pub online: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub struct RegisterRequest {
    pub id: String,
    pub ticket: String,
    pub owner_token: String,
}
#[derive(Serialize, Deserialize)]
pub struct LookupResponse {
    pub id: String,
    pub ticket: String,
    pub expires_in_seconds: u64,
}

struct Entry {
    ticket: String,
    token_hash: [u8; 32],
    expires_at: Instant,
}

#[derive(Default)]
pub struct Registry {
    entries: Mutex<HashMap<String, Entry>>,
    ttl: Duration,
}
impl Registry {
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }
    fn hash_token(token: &str) -> [u8; 32] {
        *blake3::hash(token.as_bytes()).as_bytes()
    }
    pub fn register(&self, req: &RegisterRequest) -> Result<u64, (u16, &'static str)> {
        let device_id =
            DeviceId::parse(&req.id).map_err(|_| (400, "ID de dispositivo inválido"))?;
        if req.owner_token.len() < 16 || req.owner_token.len() > 128 {
            return Err((400, "Token de propiedad inválido"));
        }
        if req.ticket.is_empty() || req.ticket.len() > MAX_TICKET_BYTES {
            return Err((400, "Ticket inválido o demasiado grande"));
        }
        let parsed: serde_json::Value =
            serde_json::from_str(&req.ticket).map_err(|_| (400, "Ticket JSON inválido"))?;
        if !parsed.is_object() {
            return Err((400, "El ticket debe ser un objeto JSON"));
        }
        let now = Instant::now();
        let token_hash = Self::hash_token(&req.owner_token);
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| v.expires_at > now);
        if let Some(existing) = map.get(device_id.as_str()) {
            if !bool::from(existing.token_hash.ct_eq(&token_hash)) {
                return Err((409, "Este ID ya está registrado por otro equipo"));
            }
        } else if map.len() >= MAX_ENTRIES {
            return Err((503, "Registro lleno"));
        }
        map.insert(
            device_id.as_str().to_owned(),
            Entry {
                ticket: req.ticket.clone(),
                token_hash,
                expires_at: now + self.ttl,
            },
        );
        Ok(self.ttl.as_secs())
    }
    pub fn lookup(&self, id: &str) -> Result<LookupResponse, (u16, &'static str)> {
        let device_id = DeviceId::parse(id).map_err(|_| (400, "ID de dispositivo inválido"))?;
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let Some(entry) = map.get(device_id.as_str()) else {
            return Err((404, "Equipo no encontrado o desconectado"));
        };
        if entry.expires_at <= now {
            map.remove(device_id.as_str());
            return Err((404, "Equipo no encontrado o desconectado"));
        }
        Ok(LookupResponse {
            id: device_id.as_str().to_owned(),
            ticket: entry.ticket.clone(),
            expires_in_seconds: entry.expires_at.duration_since(now).as_secs(),
        })
    }
    pub fn unregister(&self, id: &str, owner_token: &str) -> Result<(), (u16, &'static str)> {
        let device_id = DeviceId::parse(id).map_err(|_| (400, "ID de dispositivo inválido"))?;
        let token_hash = Self::hash_token(owner_token);
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let Some(existing) = map.get(device_id.as_str()) else {
            return Ok(());
        };
        if !bool::from(existing.token_hash.ct_eq(&token_hash)) {
            return Err((403, "Token de propiedad inválido"));
        }
        map.remove(device_id.as_str());
        Ok(())
    }
    /// Returns only currently-registered IDs without exposing EndpointAddr tickets.
    pub fn presence(&self, ids: &[String]) -> Result<Vec<String>, (u16, &'static str)> {
        if ids.len() > MAX_PRESENCE_IDS {
            return Err((400, "Máximo 50 IDs por consulta de presencia"));
        }
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| v.expires_at > now);
        let mut online = Vec::new();
        for raw in ids {
            let device_id =
                DeviceId::parse(raw).map_err(|_| (400, "ID de dispositivo inválido"))?;
            let id = device_id.as_str();
            if map.contains_key(id) && !online.iter().any(|s| s == id) {
                online.push(id.to_owned());
            }
        }
        Ok(online)
    }
}

pub async fn serve(bind_addr: SocketAddr, registry: Arc<Registry>) -> Result<(), String> {
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("No se pudo abrir puerto {bind_addr}: {e}"))?;
    serve_listener(listener, registry).await
}

pub async fn serve_listener(listener: TcpListener, registry: Arc<Registry>) -> Result<(), String> {
    loop {
        let (stream, _) = listener
            .accept()
            .await
            .map_err(|e| format!("Error aceptando conexión: {e}"))?;
        let reg = registry.clone();
        tokio::spawn(async move {
            let _ = timeout(Duration::from_secs(5), handle_conn(stream, reg)).await;
        });
    }
}

async fn handle_conn(mut stream: TcpStream, registry: Arc<Registry>) -> Result<(), ()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).await.map_err(|_| ())?;
        if n == 0 {
            return Ok(());
        }
        if buf.len() + n > MAX_REQUEST_BYTES {
            write_response(
                &mut stream,
                413,
                r#"{"error":"Solicitud demasiado grande"}"#,
            )
            .await;
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = std::str::from_utf8(&buf[..header_end]).map_err(|_| ())?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    let mut content_length = 0usize;
    let mut auth_token = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(usize::MAX);
            } else if k.eq_ignore_ascii_case("x-owner-token") {
                auth_token = v.trim().to_owned();
            }
        }
    }
    if content_length > MAX_REQUEST_BYTES || header_end + content_length > MAX_REQUEST_BYTES {
        write_response(&mut stream, 413, r#"{"error":"Cuerpo demasiado grande"}"#).await;
        return Ok(());
    }
    while buf.len() < header_end + content_length {
        let n = stream.read(&mut chunk).await.map_err(|_| ())?;
        if n == 0 {
            break;
        }
        if buf.len() + n > MAX_REQUEST_BYTES {
            write_response(&mut stream, 413, r#"{"error":"Cuerpo demasiado grande"}"#).await;
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = &buf[header_end..(header_end + content_length).min(buf.len())];

    match (method.as_str(), path.as_str()) {
        ("GET", "/health") => write_response(&mut stream, 200, r#"{"ok":true}"#).await,
        ("POST", "/v1/register") => {
            let Ok(req) = serde_json::from_slice::<RegisterRequest>(body) else {
                write_response(&mut stream, 400, r#"{"error":"JSON inválido"}"#).await;
                return Ok(());
            };
            match registry.register(&req) {
                Ok(ttl) => {
                    let json = format!(r#"{{"ok":true,"expires_in_seconds":{ttl}}}"#);
                    write_response(&mut stream, 200, &json).await;
                }
                Err((code, msg)) => {
                    write_response(&mut stream, code, &format!(r#"{{"error":"{msg}"}}"#)).await;
                }
            }
        }
        ("POST", "/v1/presence") => {
            let Ok(req) = serde_json::from_slice::<PresenceRequest>(body) else {
                write_response(&mut stream, 400, r#"{"error":"JSON inválido"}"#).await;
                return Ok(());
            };
            match registry.presence(&req.ids) {
                Ok(online) => {
                    let json =
                        serde_json::to_string(&PresenceResponse { online }).unwrap_or_default();
                    write_response(&mut stream, 200, &json).await;
                }
                Err((code, msg)) => {
                    write_response(&mut stream, code, &format!(r#"{{"error":"{msg}"}}"#)).await;
                }
            }
        }
        ("GET", p) if p.starts_with("/v1/lookup/") => {
            let id = &p["/v1/lookup/".len()..];
            match registry.lookup(id) {
                Ok(resp) => {
                    let json = serde_json::to_string(&resp).unwrap_or_default();
                    write_response(&mut stream, 200, &json).await;
                }
                Err((code, msg)) => {
                    write_response(&mut stream, code, &format!(r#"{{"error":"{msg}"}}"#)).await;
                }
            }
        }
        ("DELETE", p) if p.starts_with("/v1/register/") => {
            let id = &p["/v1/register/".len()..];
            match registry.unregister(id, &auth_token) {
                Ok(()) => write_response(&mut stream, 200, r#"{"ok":true}"#).await,
                Err((code, msg)) => {
                    write_response(&mut stream, code, &format!(r#"{{"error":"{msg}"}}"#)).await;
                }
            }
        }
        _ => write_response(&mut stream, 404, r#"{"error":"Ruta no encontrada"}"#).await,
    }
    Ok(())
}

async fn write_response(stream: &mut TcpStream, status: u16, json: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn http_call(addr: SocketAddr, req: String) -> (u16, String) {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        let (head, body) = out.split_once("\r\n\r\n").unwrap();
        let status: u16 = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, body.to_owned())
    }

    #[tokio::test]
    async fn register_lookup_prevent_hijack_and_expire() {
        let reg = Arc::new(Registry::with_ttl(Duration::from_millis(250)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(serve_listener(listener, reg));

        let (code, _) = http_call(
            addr,
            "GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n".into(),
        )
        .await;
        assert_eq!(code, 200);

        let body = serde_json::to_string(&RegisterRequest {
            id: "482917305".into(),
            ticket: r#"{"id":"abc"}"#.into(),
            owner_token: "host-secret-token-12345".into(),
        })
        .unwrap();
        let req = format!(
            "POST /v1/register HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        assert_eq!(http_call(addr, req).await.0, 200);

        // Lookup succeeds
        let (code, resp) = http_call(
            addr,
            "GET /v1/lookup/482917305 HTTP/1.1\r\nHost: localhost\r\n\r\n".into(),
        )
        .await;
        assert_eq!(code, 200);
        let parsed: LookupResponse = serde_json::from_str(&resp).unwrap();
        assert_eq!(parsed.ticket, r#"{"id":"abc"}"#);

        // Another host cannot hijack the active ID
        let hijack = serde_json::to_string(&RegisterRequest {
            id: "482917305".into(),
            ticket: r#"{"id":"evil"}"#.into(),
            owner_token: "evil-secret-token-99999".into(),
        })
        .unwrap();
        let hreq = format!(
            "POST /v1/register HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{hijack}",
            hijack.len()
        );
        assert_eq!(http_call(addr, hreq).await.0, 409);

        // Presence returns only active IDs (never tickets) and bounds batch size.
        let p_body = serde_json::to_string(&PresenceRequest {
            ids: vec!["482917305".into(), "731204556".into()],
        })
        .unwrap();
        let p_req = format!(
            "POST /v1/presence HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{p_body}",
            p_body.len()
        );
        let (p_code, p_resp) = http_call(addr, p_req).await;
        assert_eq!(p_code, 200);
        let p_parsed: PresenceResponse = serde_json::from_str(&p_resp).unwrap();
        assert_eq!(p_parsed.online, vec!["482917305"]);
        assert!(!p_resp.contains("ticket"));

        let too_many = serde_json::to_string(&PresenceRequest {
            ids: (0..=MAX_PRESENCE_IDS)
                .map(|i| format!("{:09}", i + 1))
                .collect(),
        })
        .unwrap();
        let tm_req = format!(
            "POST /v1/presence HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{too_many}",
            too_many.len()
        );
        assert_eq!(http_call(addr, tm_req).await.0, 400);

        // Wrong token cannot delete
        let del_bad = "DELETE /v1/register/482917305 HTTP/1.1\r\nHost: localhost\r\nX-Owner-Token: evil-secret-token-99999\r\n\r\n";
        assert_eq!(http_call(addr, del_bad.into()).await.0, 403);

        // Expiry cleans up entry
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            http_call(
                addr,
                "GET /v1/lookup/482917305 HTTP/1.1\r\nHost: localhost\r\n\r\n".into()
            )
            .await
            .0,
            404
        );

        server.abort();
    }
}
