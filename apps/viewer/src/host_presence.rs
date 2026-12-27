// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::options::Options;
use codedesk_infra_net::rendezvous::{LeaseEvent, RegistrationLease};
use serde_json::json;

/// Structured lifecycle events contain no ticket, OTP or owner token.
pub fn event(value: serde_json::Value) {
    eprintln!("CODEDESK_P2P_EVENT={value}");
}

pub fn start(options: &Options, ticket: &str) -> Result<Option<RegistrationLease>, String> {
    let (Some(url), Some(id)) = (&options.rendezvous, &options.device_id) else {
        return Ok(None);
    };
    let key_path = options
        .key_file
        .as_ref()
        .ok_or("El registro firmado requiere --key-file para conservar la identidad")?;
    let path = key_path.with_extension(format!("rendezvous-{id}.vault"));
    // Separate random secret, encrypted at rest by DPAPI. Never reuse the Ed25519 secret.
    let secret = codedesk_infra_crypto::keystore::load_or_create_device_key(&path)?;
    let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let key = crate::remote::load_device_key(options)?
        .ok_or("El registro firmado requiere --key-file para conservar la identidad")?;
    RegistrationLease::start(
        url.clone(),
        id.clone(),
        ticket.to_owned(),
        token,
        key,
        |state| match state {
            LeaseEvent::Registered(ttl) => event(json!({
                "event": "registered", "ttlSeconds": ttl.as_secs()
            })),
            LeaseEvent::Unavailable(_) => event(json!({"event": "registration-error"})),
        },
    )
    .map(Some)
}
