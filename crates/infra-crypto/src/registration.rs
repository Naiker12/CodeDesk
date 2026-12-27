// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Signed rendezvous claims using the existing Ed25519 device identity library.
//! A one-use server challenge prevents replay; the server persists ownership separately
//! from expiring presence. Signatures include every mutable registration field.
use iroh_base::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeRequest {
    pub id: String,
    pub public_key: PublicKey,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRegistration {
    pub id: String,
    pub ticket: String,
    pub owner_token: String,
    pub public_key: PublicKey,
    pub challenge: String,
    pub signature: Signature,
}

fn payload(id: &str, ticket: &str, token: &str, public: &PublicKey, challenge: &str) -> Vec<u8> {
    let mut bytes = b"codedesk/rendezvous/claim/v2".to_vec();
    for part in [
        id.as_bytes(),
        ticket.as_bytes(),
        token.as_bytes(),
        public.as_bytes(),
        challenge.as_bytes(),
    ] {
        bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
        bytes.extend_from_slice(part);
    }
    bytes
}

impl SignedRegistration {
    pub fn sign(
        id: String,
        ticket: String,
        owner_token: String,
        challenge: String,
        key: &SecretKey,
    ) -> Self {
        let public_key = key.public();
        let signature = key.sign(&payload(
            &id,
            &ticket,
            &owner_token,
            &public_key,
            &challenge,
        ));
        Self {
            id,
            ticket,
            owner_token,
            public_key,
            challenge,
            signature,
        }
    }
    pub fn verify(&self) -> Result<(), &'static str> {
        self.public_key
            .verify(
                &payload(
                    &self.id,
                    &self.ticket,
                    &self.owner_token,
                    &self.public_key,
                    &self.challenge,
                ),
                &self.signature,
            )
            .map_err(|_| "Firma de registro inválida")
    }
}
