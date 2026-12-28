// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Android client FFI. Blocking network operations run on a dedicated Rust worker.
//! Android supplies its Keystore-protected identity; this crate never writes it.

mod connection;
pub use connection::*;

#[cfg(target_os = "android")]
mod android;

uniffi::setup_scaffolding!();

#[derive(uniffi::Record)]
pub struct CoreBuildInfo {
    pub version: String,
    pub protocol_version: u16,
    pub architecture: String,
    pub operating_system: String,
}

/// Used by the future Android application to verify it loaded the expected library.
#[uniffi::export]
pub fn core_build_info() -> CoreBuildInfo {
    CoreBuildInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: codedesk_protocol::VERSION,
        architecture: std::env::consts::ARCH.to_owned(),
        operating_system: std::env::consts::OS.to_owned(),
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MobileCoreError {
    #[error("{detail}")]
    InvalidDeviceId { detail: String },
    #[error("{detail}")]
    InvalidServer { detail: String },
    #[error("{detail}")]
    InvalidRequest { detail: String },
}

#[derive(Debug, uniffi::Record)]
pub struct ConnectionTarget {
    pub device_id: String,
    pub rendezvous_url: String,
}

#[derive(Debug, uniffi::Record)]
pub struct ServerProbe {
    pub ok: bool,
    pub latency_ms: Option<u32>,
    pub detail: String,
}

#[derive(Debug, uniffi::Record)]
pub struct PresenceCheckResult {
    pub ok: bool,
    pub online_ids: Vec<String>,
    pub detail: String,
}

/// Checks POST /v1/presence via the same rustls-platform-verifier client used for P2P lookup,
/// chunked to MAX_PRESENCE_IDS (50). Runs in Rust so private LAN HTTP presence works in release
/// APKs without weakening Android's `usesCleartextTraffic="false"` policy for Java HTTP clients.
#[uniffi::export]
pub fn check_server_presence(
    rendezvous_url: String,
    device_ids: Vec<String>,
) -> PresenceCheckResult {
    let base = match codedesk_infra_net::rendezvous::validate_http_base(&rendezvous_url) {
        Ok(url) => url,
        Err(detail) => {
            return PresenceCheckResult {
                ok: false,
                online_ids: Vec::new(),
                detail,
            };
        }
    };
    let mut seen = std::collections::HashSet::new();
    let unique_ids: Vec<String> = device_ids
        .into_iter()
        .filter_map(|raw| {
            codedesk_domain::DeviceId::parse(&raw)
                .ok()
                .map(|id| id.as_str().to_owned())
        })
        .filter(|id| seen.insert(id.clone()))
        .collect();
    if unique_ids.is_empty() {
        return PresenceCheckResult {
            ok: true,
            online_ids: Vec::new(),
            detail: String::new(),
        };
    }
    let mut online_ids = Vec::new();
    for chunk in unique_ids.chunks(codedesk_infra_net::rendezvous::MAX_PRESENCE_IDS) {
        match codedesk_infra_net::rendezvous::check_presence(&base, chunk) {
            Ok(batch) => online_ids.extend(batch),
            Err(detail) => {
                return PresenceCheckResult {
                    ok: false,
                    online_ids: Vec::new(),
                    detail,
                };
            }
        }
    }
    PresenceCheckResult {
        ok: true,
        online_ids,
        detail: String::new(),
    }
}

/// Checks GET /health via the same rustls-platform-verifier client used for P2P lookup.
#[uniffi::export]
pub fn probe_server(rendezvous_url: String) -> ServerProbe {
    match codedesk_infra_net::rendezvous::health_check(&rendezvous_url) {
        Ok(ms) => ServerProbe {
            ok: true,
            latency_ms: Some(ms),
            detail: format!("Servidor activo ({ms} ms)"),
        },
        Err(detail) => ServerProbe {
            ok: false,
            latency_ms: None,
            detail,
        },
    }
}

/// Reuses the desktop domain and transport validators. Does not contact a server.
/// Kotlin receives typed errors instead of a Rust panic or an ambiguous string.
#[uniffi::export]
pub fn normalize_connection_target(
    device_id: String,
    rendezvous_url: String,
) -> Result<ConnectionTarget, MobileCoreError> {
    let id = codedesk_domain::DeviceId::parse(&device_id).map_err(|error| {
        MobileCoreError::InvalidDeviceId {
            detail: error.to_string(),
        }
    })?;
    let url = codedesk_infra_net::rendezvous::validate_http_base(&rendezvous_url)
        .map_err(|detail| MobileCoreError::InvalidServer { detail })?;
    Ok(ConnectionTarget {
        device_id: id.as_str().to_owned(),
        rendezvous_url: url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_target_accepts_formatted_id_and_lan_server() {
        let target = normalize_connection_target(
            "731 204 556".into(),
            " http://192.168.1.10:21116/ ".into(),
        )
        .unwrap();
        assert_eq!(target.device_id, "731204556");
        assert_eq!(target.rendezvous_url, "http://192.168.1.10:21116");
    }

    #[test]
    fn ffi_preserves_distinct_validation_errors() {
        assert!(matches!(
            normalize_connection_target("000000000".into(), "https://example.com".into()),
            Err(MobileCoreError::InvalidDeviceId { .. })
        ));
        assert!(matches!(
            normalize_connection_target("731204556".into(), "https://user:pass@example.com".into()),
            Err(MobileCoreError::InvalidServer { .. })
        ));
    }

    #[test]
    fn presence_check_rejects_invalid_url_and_skips_invalid_ids() {
        let bad = check_server_presence("ftp://example.com".into(), vec!["731204556".into()]);
        assert!(!bad.ok);
        assert!(bad.online_ids.is_empty());

        let empty = check_server_presence(
            "http://127.0.0.1:21116".into(),
            vec!["000000000".into(), "abc".into()],
        );
        assert!(empty.ok);
        assert!(empty.online_ids.is_empty());
    }

    #[test]
    fn presence_check_queries_and_chunks_over_max_batch_size() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut seen_batches = Vec::new();
            for expected_online in [vec!["100000001"], vec!["100000055"]] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let mut data = Vec::new();
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&data);
                    if let Some(split) = text.find("\r\n\r\n") {
                        let headers = &text[..split];
                        let content_len = headers
                            .lines()
                            .find_map(|line| {
                                let lower = line.to_ascii_lowercase();
                                lower
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= split + 4 + content_len {
                            let body: serde_json::Value =
                                serde_json::from_slice(&data[split + 4..split + 4 + content_len])
                                    .unwrap();
                            seen_batches.push(body["ids"].as_array().unwrap().len());
                            break;
                        }
                    }
                }
                let resp_body = serde_json::json!({ "online": expected_online }).to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
            seen_batches
        });

        let mut ids: Vec<String> = (1..=55).map(|i| format!("{}", 100_000_000 + i)).collect();
        ids.push("100000001".into()); // duplicate should be deduplicated
        ids.push("000000000".into()); // invalid ID should be ignored

        let res = check_server_presence(format!("http://{addr}"), ids);
        let batches = server.join().unwrap();
        assert!(res.ok, "unexpected error: {}", res.detail);
        assert_eq!(batches, vec![50, 5]);
        assert_eq!(res.online_ids, vec!["100000001", "100000055"]);
    }
}
