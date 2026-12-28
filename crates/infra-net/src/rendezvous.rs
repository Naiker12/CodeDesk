// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! HTTP/HTTPS client for the self-hostable CodeDesk rendezvous server.
//! Strictly bounded response size (8 KiB), no credentials in URL, TLS via rustls+ring.

use codedesk_domain::DeviceId;
use std::{sync::Once, time::Duration};
use tokio::time::timeout;

const MAX_RESPONSE_BYTES: usize = 8 * 1024;
static TLS_INIT: Once = Once::new();

fn ensure_rustls_provider() {
    TLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Validates an http:// or https:// base URL without credentials, paths, query, or whitespace.
pub fn validate_http_base(url: &str) -> Result<String, String> {
    let trimmed = url.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or("Usa http:// o https:// para la dirección de rendezvous")?;
    if rest.is_empty()
        || rest.contains('@')
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.chars().any(char::is_whitespace)
    {
        return Err(
            "Dirección de rendezvous inválida (usa http(s)://host[:puerto] sin credenciales)"
                .into(),
        );
    }
    Ok(trimmed.to_owned())
}

fn client() -> Result<reqwest::Client, String> {
    ensure_rustls_provider();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("No se pudo inicializar cliente HTTP/TLS: {e}"))
}

async fn read_bounded(mut resp: reqwest::Response) -> Result<(u16, String), String> {
    let status = resp.status().as_u16();
    let mut body = Vec::with_capacity(512);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Error leyendo respuesta del rendezvous: {e}"))?
    {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err("Respuesta del rendezvous demasiado grande".into());
        }
        body.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(body).map_err(|_| "Respuesta del rendezvous no es UTF-8")?;
    Ok((status, text))
}

pub fn register_id(
    base_url: &str,
    device_id: &str,
    ticket: &str,
    owner_token: &str,
    signing_key: &[u8; 32],
) -> Result<(), String> {
    register_id_with_ttl(base_url, device_id, ticket, owner_token, signing_key).map(|_| ())
}

fn format_request_error(base: &str, err: &reqwest::Error) -> String {
    if err.is_timeout() {
        format!("Tiempo de espera agotado al conectar con el servidor rendezvous ({base}).")
    } else if err.is_connect() {
        format!(
            "No se pudo conectar al servidor rendezvous ({base}). Verifica que esté encendido o configúralo en Ajustes → Servidor propio."
        )
    } else {
        format!("Error de red al comunicarse con el servidor rendezvous ({base}).")
    }
}

fn register_id_with_ttl(
    base_url: &str,
    device_id: &str,
    ticket: &str,
    owner_token: &str,
    signing_key: &[u8; 32],
) -> Result<Duration, String> {
    let id = DeviceId::parse(device_id).map_err(|e| e.to_string())?;
    let base = validate_http_base(base_url)?;
    let base_err = base.clone();
    let url = format!("{base}/v1/register");
    let key = iroh::SecretKey::from_bytes(signing_key);
    let challenge_url = format!("{base}/v2/challenge");
    let id = id.as_str().to_owned();
    let ticket = ticket.to_owned();
    let token = owner_token.to_owned();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (status, resp) = rt.block_on(async move {
        let http = client()?;
        let (code, raw) = timeout(Duration::from_secs(6), async {
            let challenge_response = http
                .post(challenge_url)
                .header("content-type", "application/json")
                .body(
                    serde_json::to_string(&codedesk_infra_crypto::registration::ChallengeRequest {
                        id: id.clone(),
                        public_key: key.public(),
                    })
                    .map_err(|e| e.to_string())?,
                )
                .send()
                .await
                .map_err(|e| format_request_error(&base_err, &e))?;
            read_bounded(challenge_response).await
        })
        .await
        .map_err(|_| {
            "Tiempo de espera agotado al contactar el servidor rendezvous.".to_string()
        })??;
        if code != 200 {
            return Err(format!("Rendezvous rechazó challenge ({code})"));
        }
        let value: serde_json::Value =
            serde_json::from_str(&raw).map_err(|_| "Challenge inválido")?;
        let challenge = value
            .get("challenge")
            .and_then(|v| v.as_str())
            .filter(|v| v.len() == 64)
            .ok_or("Challenge inválido")?
            .to_owned();
        let body = serde_json::to_string(
            &codedesk_infra_crypto::registration::SignedRegistration::sign(
                id, ticket, token, challenge, &key,
            ),
        )
        .map_err(|e| e.to_string())?;
        let res = timeout(
            Duration::from_secs(6),
            http.post(url)
                .header("content-type", "application/json")
                .body(body)
                .send(),
        )
        .await
        .map_err(|_| {
            "Tiempo de espera agotado al registrar en el servidor rendezvous.".to_string()
        })?
        .map_err(|e| format_request_error(&base_err, &e))?;
        read_bounded(res).await
    })?;
    if status != 200 {
        return Err(format!("Rendezvous rechazó registro ({status}): {resp}"));
    }
    let value: serde_json::Value =
        serde_json::from_str(&resp).map_err(|_| "Respuesta de registro inválida")?;
    let seconds = value
        .get("expires_in_seconds")
        .and_then(|v| v.as_u64())
        .filter(|v| (1..=86400).contains(v))
        .ok_or("El rendezvous no devolvió un TTL válido")?;
    Ok(Duration::from_secs(seconds))
}

pub enum LeaseEvent {
    Registered(Duration),
    Unavailable(String),
}

/// Renews presence independently of the blocking authentication/video loops.
/// The owner token must be stable across process restarts and must never be logged.
pub struct RegistrationLease {
    stop: std::sync::mpsc::Sender<()>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl RegistrationLease {
    pub fn start(
        base_url: String,
        device_id: String,
        ticket: String,
        owner_token: String,
        signing_key: [u8; 32],
        notify: impl Fn(LeaseEvent) + Send + 'static,
    ) -> Result<Self, String> {
        let ttl = register_id_with_ttl(&base_url, &device_id, &ticket, &owner_token, &signing_key)?;
        notify(LeaseEvent::Registered(ttl));
        let (stop, rx) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("codedesk-presence".into())
            .spawn(move || {
                let mut delay = renewal_delay(ttl);
                while matches!(
                    rx.recv_timeout(delay),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    match register_id_with_ttl(
                        &base_url,
                        &device_id,
                        &ticket,
                        &owner_token,
                        &signing_key,
                    ) {
                        Ok(ttl) => {
                            delay = renewal_delay(ttl);
                            notify(LeaseEvent::Registered(ttl));
                        }
                        Err(err) => {
                            notify(LeaseEvent::Unavailable(err));
                            delay = Duration::from_secs(5);
                        }
                    }
                }
                unregister_id(&base_url, &device_id, &owner_token);
            })
            .map_err(|e| format!("No se pudo iniciar renovación de presencia: {e}"))?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}

fn renewal_delay(ttl: Duration) -> Duration {
    (ttl / 3).min(Duration::from_secs(40))
}

impl Drop for RegistrationLease {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn lookup_id(base_url: &str, device_id: &str) -> Result<String, String> {
    let id = DeviceId::parse(device_id).map_err(|e| e.to_string())?;
    let base = validate_http_base(base_url)?;
    let url = format!("{base}/v1/lookup/{}", id.as_str());
    let base_err = base.clone();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (status, resp) = rt.block_on(async move {
        let http = client()?;
        let res = timeout(Duration::from_secs(6), http.get(url).send())
            .await
            .map_err(|_| {
                "Tiempo de espera agotado al consultar el servidor rendezvous.".to_string()
            })?
            .map_err(|e| format_request_error(&base_err, &e))?;
        read_bounded(res).await
    })?;
    if status != 200 {
        return Err(format!("No se encontró el equipo ({status}): {resp}"));
    }
    let val: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("JSON inválido del rendezvous: {e}"))?;
    val.get("ticket")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "El rendezvous no devolvió ticket".into())
}

pub const MAX_PRESENCE_IDS: usize = 50;

/// Lightweight GET /health check bounded to 8 KiB and 3 seconds. Returns latency in ms.
pub fn health_check(base_url: &str) -> Result<u32, String> {
    let base = validate_http_base(base_url)?;
    ensure_rustls_provider();
    let base_err = base.clone();
    let url = format!("{base}/health");
    let started = std::time::Instant::now();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (status, resp) = rt.block_on(async move {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("No se pudo inicializar cliente HTTP/TLS: {e}"))?;
        let res = timeout(Duration::from_secs(3), http.get(url).send())
            .await
            .map_err(|_| format!("Tiempo de espera agotado al conectar con {base_err}."))?
            .map_err(|e| format_request_error(&base_err, &e))?;
        read_bounded(res).await
    })?;
    if status != 200 {
        return Err(format!("El servidor respondió con estado HTTP {status}."));
    }
    let val: serde_json::Value =
        serde_json::from_str(&resp).map_err(|_| "Respuesta /health inválida.".to_string())?;
    if val.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err("El endpoint no parece ser un servidor CodeDesk rendezvous.".into());
    }
    Ok(started.elapsed().as_millis().min(u32::MAX as u128) as u32)
}

/// Checks which of the given 9-digit DeviceIds are currently registered in rendezvous.
/// Never receives or returns tickets / IP addresses.
pub fn check_presence(base_url: &str, ids: &[String]) -> Result<Vec<String>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    if ids.len() > MAX_PRESENCE_IDS {
        return Err("Máximo 50 IDs por consulta de presencia".into());
    }
    let normalized: Vec<String> = ids
        .iter()
        .map(|raw| {
            DeviceId::parse(raw)
                .map(|d| d.as_str().to_owned())
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let base = validate_http_base(base_url)?;
    let base_err = base.clone();
    let url = format!("{base}/v1/presence");
    let body = serde_json::json!({ "ids": normalized }).to_string();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (status, resp) = rt.block_on(async move {
        let http = client()?;
        let res = timeout(
            Duration::from_secs(6),
            http.post(url)
                .header("content-type", "application/json")
                .body(body)
                .send(),
        )
        .await
        .map_err(|_| "Tiempo de espera agotado al consultar presencia en rendezvous.".to_string())?
        .map_err(|e| format_request_error(&base_err, &e))?;
        read_bounded(res).await
    })?;
    if status != 200 {
        return Err(format!("Rendezvous rechazó presencia ({status}): {resp}"));
    }
    let val: serde_json::Value =
        serde_json::from_str(&resp).map_err(|e| format!("JSON inválido de presencia: {e}"))?;
    let list = val
        .get("online")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Respuesta de presencia sin campo online".to_string())?;
    Ok(list
        .iter()
        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
        .collect())
}

pub fn unregister_id(base_url: &str, device_id: &str, owner_token: &str) {
    let Ok(id) = DeviceId::parse(device_id) else {
        return;
    };
    let Ok(base) = validate_http_base(base_url) else {
        return;
    };
    let url = format!("{base}/v1/register/{}", id.as_str());
    let token = owner_token.to_owned();
    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        let _ = rt.block_on(async move {
            if let Ok(http) = client() {
                let _ = timeout(
                    Duration::from_secs(3),
                    http.delete(url).header("x-owner-token", token).send(),
                )
                .await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_renews_past_initial_expiry_and_unregisters_on_stop() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let registry = std::sync::Arc::new(codedesk_rendezvous::Registry::with_ttl(
            Duration::from_secs(2),
        ));
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = rt.spawn(codedesk_rendezvous::serve_listener(
            listener,
            registry.clone(),
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        let lease = RegistrationLease::start(
            url,
            "123456789".into(),
            serde_json::json!({"id": iroh::SecretKey::from_bytes(&[42; 32]).public()}).to_string(),
            "stable-owner-token-for-test".into(),
            [42; 32],
            move |event| {
                if let LeaseEvent::Registered(_) = event {
                    let _ = tx.send(());
                }
            },
        )
        .unwrap();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        std::thread::sleep(Duration::from_millis(3200));
        assert!(
            registry.lookup("123456789").is_ok(),
            "initial 2 s lease must have expired without renewal"
        );
        assert!(rx.try_iter().count() >= 2, "renewal acknowledgements");
        drop(lease);
        assert!(registry.lookup("123456789").is_err());
        server.abort();
    }

    #[test]
    fn validates_http_and_https_base_urls_without_credentials() {
        assert_eq!(
            validate_http_base("https://codedesk.example.com/").unwrap(),
            "https://codedesk.example.com"
        );
        assert_eq!(
            validate_http_base("http://127.0.0.1:21116").unwrap(),
            "http://127.0.0.1:21116"
        );
        for bad in [
            "ftp://example.com",
            "https://user:pass@example.com",
            "https://example.com/subpath",
            "https://example.com?x=1",
            "http://bad host:21116",
        ] {
            assert!(validate_http_base(bad).is_err(), "expected err for {bad}");
        }
    }

    #[test]
    fn closed_port_returns_friendly_spanish_error() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let url = format!("http://{addr}");
        let err = register_id(
            &url,
            "123456789",
            r#"{"id":"test"}"#,
            "stable-owner-token-for-test",
            &[7u8; 32],
        )
        .unwrap_err();
        assert!(
            err.contains("No se pudo conectar al servidor rendezvous"),
            "unexpected: {err}"
        );
        assert!(err.contains("Ajustes"), "unexpected: {err}");
        assert!(
            !err.contains("error sending request"),
            "raw reqwest leaked: {err}"
        );
    }

    #[test]
    fn health_check_reports_ok_on_rendezvous_and_error_on_closed_port() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let registry = std::sync::Arc::new(codedesk_rendezvous::Registry::with_ttl(
            Duration::from_secs(60),
        ));
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = rt.spawn(codedesk_rendezvous::serve_listener(listener, registry));
        assert!(health_check(&url).is_ok());
        server.abort();
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = closed.local_addr().unwrap();
        drop(closed);
        assert!(health_check(&format!("http://{addr}")).is_err());
    }
}
