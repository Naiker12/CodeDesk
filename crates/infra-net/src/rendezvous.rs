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
) -> Result<(), String> {
    let id = DeviceId::parse(device_id).map_err(|e| e.to_string())?;
    let base = validate_http_base(base_url)?;
    let url = format!("{base}/v1/register");
    let body = serde_json::json!({
        "id": id.as_str(),
        "ticket": ticket,
        "owner_token": owner_token,
    })
    .to_string();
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
        .map_err(|_| "Timeout registrando en rendezvous".to_string())?
        .map_err(|e| format!("No se pudo conectar al rendezvous: {e}"))?;
        read_bounded(res).await
    })?;
    if status != 200 {
        return Err(format!("Rendezvous rechazó registro ({status}): {resp}"));
    }
    Ok(())
}

pub fn lookup_id(base_url: &str, device_id: &str) -> Result<String, String> {
    let id = DeviceId::parse(device_id).map_err(|e| e.to_string())?;
    let base = validate_http_base(base_url)?;
    let url = format!("{base}/v1/lookup/{}", id.as_str());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (status, resp) = rt.block_on(async move {
        let http = client()?;
        let res = timeout(Duration::from_secs(6), http.get(url).send())
            .await
            .map_err(|_| "Timeout consultando rendezvous".to_string())?
            .map_err(|e| format!("No se pudo conectar al rendezvous: {e}"))?;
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
        .map_err(|_| "Timeout consultando presencia en rendezvous".to_string())?
        .map_err(|e| format!("No se pudo conectar al rendezvous: {e}"))?;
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
}
