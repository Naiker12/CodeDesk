// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Minimal self-hostable HTTP/1.1 rendezvous registry mapping 9-digit DeviceId -> iroh EndpointAddr ticket.
//! Security invariants:
//! - Never stores or sees OTPs / passwords.
//! - Ed25519-signed, one-use-challenge registration binds IDs to persistent public keys.
//! - Expiring presence never removes ownership; token hashes authenticate presence deletion only.
//! - Strict bounds on request size (8 KiB), ticket size (4 KiB), entry count (10_000), and TTL (120 s).
//! - Deploy behind TLS (e.g., Caddy/Nginx) for Internet use.

use codedesk_domain::DeviceId;
mod limits;
mod ownership;
pub use codedesk_infra_crypto::registration::{
    ChallengeRequest, SignedRegistration as RegisterRequest,
};
use ownership::Ownership;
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
pub const MAX_PENDING_CHALLENGES: usize = 4096;
pub const MAX_PENDING_CHALLENGES_PER_IP: usize = 64;
pub const DEFAULT_TTL: Duration = Duration::from_secs(120);

#[derive(Deserialize, Serialize)]
pub struct PresenceRequest {
    pub ids: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct PresenceResponse {
    pub online: Vec<String>,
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

struct ChallengeEntry {
    device_id: String,
    public_key: String,
    expires_at: Instant,
    ip: Option<std::net::IpAddr>,
}

pub struct Registry {
    entries: Mutex<HashMap<String, Entry>>,
    ttl: Duration,
    owners: Ownership,
    challenges: Mutex<HashMap<String, ChallengeEntry>>,
}
impl Registry {
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
            owners: Ownership::open(None).expect("in-memory ownership database"),
            challenges: Mutex::new(HashMap::new()),
        }
    }
    pub fn persistent(ttl: Duration, path: &std::path::Path) -> Result<Self, String> {
        Ok(Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
            owners: Ownership::open(Some(path))?,
            challenges: Mutex::new(HashMap::new()),
        })
    }
    pub fn challenge(&self, req: &ChallengeRequest) -> Result<String, (u16, &'static str)> {
        self.challenge_from(req, None)
    }
    pub fn challenge_from(
        &self,
        req: &ChallengeRequest,
        ip: Option<std::net::IpAddr>,
    ) -> Result<String, (u16, &'static str)> {
        let id = DeviceId::parse(&req.id).map_err(|_| (400, "ID inválido"))?;
        let now = Instant::now();
        let mut pending = self.challenges.lock().unwrap_or_else(|p| p.into_inner());
        pending.retain(|_, entry| entry.expires_at > now);
        if pending.len() >= MAX_PENDING_CHALLENGES {
            return Err((503, "Demasiados challenges pendientes"));
        }
        if let Some(addr) = ip {
            let from_ip = pending
                .values()
                .filter(|entry| entry.ip == Some(addr))
                .count();
            if from_ip >= MAX_PENDING_CHALLENGES_PER_IP {
                return Err((429, "Demasiados challenges pendientes para esta IP"));
            }
        }
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| (503, "No se pudo crear challenge"))?;
        let token: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        pending.insert(
            token.clone(),
            ChallengeEntry {
                device_id: id.as_str().into(),
                public_key: req.public_key.to_string(),
                expires_at: now + Duration::from_secs(30),
                ip,
            },
        );
        Ok(token)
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
        let ticket_key = parsed
            .get("id")
            .and_then(|v| v.as_str())
            .and_then(|v| v.parse::<iroh_base::PublicKey>().ok())
            .ok_or((400, "Identidad de ticket inválida"))?;
        if ticket_key != req.public_key {
            return Err((403, "El ticket no corresponde a la clave firmante"));
        }
        req.verify()
            .map_err(|_| (403, "Firma de registro inválida"))?;
        let challenge = self
            .challenges
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&req.challenge)
            .ok_or((403, "Challenge ausente, usado o caducado"))?;
        if challenge.device_id != device_id.as_str()
            || challenge.public_key != req.public_key.to_string()
            || challenge.expires_at <= Instant::now()
        {
            return Err((403, "Challenge no corresponde al registro"));
        }
        let now = Instant::now();
        let token_hash = Self::hash_token(&req.owner_token);
        self.owners
            .claim(device_id.as_str(), &req.public_key.to_string(), &token_hash)?;
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| v.expires_at > now);
        if !map.contains_key(device_id.as_str()) && map.len() >= MAX_ENTRIES {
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
    let limits = Arc::new(limits::Limits::default());
    loop {
        let (stream, peer) = listener
            .accept()
            .await
            .map_err(|e| format!("Error aceptando conexión: {e}"))?;
        let reg = registry.clone();
        let Ok(permit) = limits.admit(peer.ip()) else {
            // Reject without spawning a task or spending time writing to an untrusted socket.
            drop(stream);
            continue;
        };
        let limits = limits.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = timeout(
                Duration::from_secs(5),
                handle_conn(stream, reg, limits, peer.ip()),
            )
            .await;
        });
    }
}

async fn handle_conn(
    mut stream: TcpStream,
    registry: Arc<Registry>,
    limits: Arc<limits::Limits>,
    ip: std::net::IpAddr,
) -> Result<(), ()> {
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
    let mut has_content_length = false;
    let mut auth_token = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                if has_content_length
                    || v.trim().is_empty()
                    || !v.trim().bytes().all(|b| b.is_ascii_digit())
                {
                    write_response(&mut stream, 400, r#"{"error":"Content-Length inválido"}"#)
                        .await;
                    return Ok(());
                }
                has_content_length = true;
                content_length = v.trim().parse::<usize>().unwrap_or(usize::MAX);
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                write_response(
                    &mut stream,
                    400,
                    r#"{"error":"Transfer-Encoding no admitido"}"#,
                )
                .await;
                return Ok(());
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
    if buf.len() != header_end + content_length {
        write_response(
            &mut stream,
            400,
            r#"{"error":"Cuerpo incompleto o datos adicionales"}"#,
        )
        .await;
        return Ok(());
    }
    let body = &buf[header_end..];

    match (method.as_str(), path.as_str()) {
        ("POST", "/v2/challenge") => {
            let result = serde_json::from_slice::<ChallengeRequest>(body)
                .map_err(|_| (400, "JSON inválido"))
                .and_then(|req| registry.challenge_from(&req, Some(ip)));
            match result {
                Ok(challenge) => {
                    write_response(
                        &mut stream,
                        200,
                        &serde_json::json!({"challenge": challenge}).to_string(),
                    )
                    .await
                }
                Err((code, msg)) => {
                    write_response(
                        &mut stream,
                        code,
                        &serde_json::json!({"error": msg}).to_string(),
                    )
                    .await
                }
            }
        }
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
            if !limits.charge(ip, req.ids.len().max(1) as u32) {
                write_response(
                    &mut stream,
                    429,
                    r#"{"error":"Límite de consultas de presencia"}"#,
                )
                .await;
                return Ok(());
            }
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
        429 => "Too Many Requests",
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
    use iroh_base::SecretKey;

    fn signed(reg: &Registry, id: &str, key: &SecretKey) -> RegisterRequest {
        let challenge = reg
            .challenge(&ChallengeRequest {
                id: id.into(),
                public_key: key.public(),
            })
            .unwrap();
        RegisterRequest::sign(
            id.into(),
            serde_json::json!({"id": key.public()}).to_string(),
            "stable-owner-token-test-12345".into(),
            challenge,
            key,
        )
    }

    #[test]
    fn verifies_signature_ticket_and_single_use_challenge() {
        let reg = Registry::with_ttl(Duration::from_secs(120));
        let key = SecretKey::from_bytes(&[7; 32]);
        let req = signed(&reg, "123456789", &key);
        let mut tampered = req.clone();
        tampered.ticket = serde_json::json!({"id": key.public(), "extra": "tampered"}).to_string();
        assert_eq!(reg.register(&tampered).unwrap_err().0, 403);
        let mut bad_token = req.clone();
        bad_token.owner_token.push('x');
        assert_eq!(reg.register(&bad_token).unwrap_err().0, 403);
        let mut bad_id = req.clone();
        bad_id.id = "987654321".into();
        assert_eq!(reg.register(&bad_id).unwrap_err().0, 403);
        assert!(reg.register(&req).is_ok());
        assert_eq!(reg.register(&req).unwrap_err().0, 403, "replay must fail");
        let other = SecretKey::from_bytes(&[8; 32]);
        let mismatch = RegisterRequest::sign(
            "123456789".into(),
            req.ticket.clone(),
            req.owner_token.clone(),
            reg.challenge(&ChallengeRequest {
                id: "123456789".into(),
                public_key: other.public(),
            })
            .unwrap(),
            &other,
        );
        assert_eq!(reg.register(&mismatch).unwrap_err().0, 403);
        let expired = signed(&reg, "987654321", &key);
        reg.challenges
            .lock()
            .unwrap()
            .get_mut(&expired.challenge)
            .unwrap()
            .expires_at = Instant::now() - Duration::from_secs(1);
        assert_eq!(reg.register(&expired).unwrap_err().0, 403);
        assert_eq!(
            reg.unregister("123456789", "wrong-token").unwrap_err().0,
            403
        );
    }

    #[test]
    fn ownership_survives_expiry_deletion_and_database_restart() {
        let root = std::env::temp_dir().join(format!(
            "codedesk-registry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("ownership.sqlite");
        let key = SecretKey::from_bytes(&[1; 32]);
        let other = SecretKey::from_bytes(&[2; 32]);
        {
            let reg = Registry::persistent(Duration::from_millis(30), &path).unwrap();
            reg.register(&signed(&reg, "123456789", &key)).unwrap();
            std::thread::sleep(Duration::from_millis(40));
            assert!(reg.lookup("123456789").is_err());
            assert_eq!(
                reg.register(&signed(&reg, "123456789", &other))
                    .unwrap_err()
                    .0,
                409
            );
            reg.register(&signed(&reg, "123456789", &key)).unwrap();
            reg.unregister("123456789", "stable-owner-token-test-12345")
                .unwrap();
            assert_eq!(
                reg.register(&signed(&reg, "123456789", &other))
                    .unwrap_err()
                    .0,
                409
            );
        }
        {
            let reg = Registry::persistent(Duration::from_secs(120), &path).unwrap();
            assert_eq!(
                reg.register(&signed(&reg, "123456789", &other))
                    .unwrap_err()
                    .0,
                409
            );
            reg.register(&signed(&reg, "123456789", &key)).unwrap();
            assert_eq!(
                reg.presence(&["123456789".into()]).unwrap(),
                vec!["123456789"]
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    async fn http_call(addr: SocketAddr, req: String) -> (u16, String) {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        let (head, body) = out.split_once("\r\n\r\n").unwrap();
        (
            head.split_whitespace().nth(1).unwrap().parse().unwrap(),
            body.into(),
        )
    }
    #[tokio::test]
    async fn http_rejects_unsigned_registration_and_bounds_presence_scanning() {
        let reg = Arc::new(Registry::with_ttl(Duration::from_secs(120)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(serve_listener(listener, reg));
        assert_eq!(
            http_call(
                addr,
                "GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n".into()
            )
            .await
            .0,
            200
        );
        let unsigned = r#"{"id":"123456789","ticket":"{}","owner_token":"old-unsigned-token"}"#;
        assert_eq!(
            http_call(
                addr,
                format!(
                    "POST /v1/register HTTP/1.1\r\nContent-Length: {}\r\n\r\n{unsigned}",
                    unsigned.len()
                )
            )
            .await
            .0,
            400
        );
        let body =
            serde_json::json!({"ids": (1..=50).map(|n| format!("{n:09}")).collect::<Vec<_>>()})
                .to_string();
        let query = format!(
            "POST /v1/presence HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        assert_eq!(http_call(addr, query.clone()).await.0, 200);
        assert_eq!(http_call(addr, query.clone()).await.0, 200);
        assert_eq!(http_call(addr, query).await.0, 429);
        server.abort();
    }

    #[test]
    fn limits_pending_challenges_per_ip_without_blocking_other_ips() {
        let reg = Registry::with_ttl(Duration::from_secs(120));
        let key = SecretKey::from_bytes(&[9; 32]);
        let ip_a: std::net::IpAddr = "203.0.113.10".parse().unwrap();
        let ip_b: std::net::IpAddr = "203.0.113.20".parse().unwrap();
        let req = ChallengeRequest {
            id: "123456789".into(),
            public_key: key.public(),
        };
        for _ in 0..MAX_PENDING_CHALLENGES_PER_IP {
            assert!(reg.challenge_from(&req, Some(ip_a)).is_ok());
        }
        assert_eq!(reg.challenge_from(&req, Some(ip_a)).unwrap_err().0, 429);
        assert!(reg.challenge_from(&req, Some(ip_b)).is_ok());
    }
}
