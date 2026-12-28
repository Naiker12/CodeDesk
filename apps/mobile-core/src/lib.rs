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
}
