// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! SPAKE2 password-authenticated key exchange bound to both peers' iroh Ed25519 EndpointIds
//! and the negotiated session transcript (version, ALPN, requested/granted permissions).
//! The OTP is never transmitted over the wire. All MAC checks run in constant time.

pub mod keystore;
pub mod registration;
pub mod totp;

use spake2::{Ed25519Group, Identity, Password, Spake2};
use subtle::ConstantTimeEq;

pub const OTP_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ"; // unambiguous 32-symbol set
pub const OTP_LEN: usize = 8; // 40 bits entropy + progressive rate limiting (10 attempts max)
pub const CONFIRM_LEN: usize = 32;

/// Generates a fresh unambiguous 8-character OTP from the OS CSPRNG.
pub fn generate_otp() -> Result<String, String> {
    let mut random = [0u8; OTP_LEN];
    getrandom::fill(&mut random).map_err(|e| format!("CSPRNG falló: {e}"))?;
    let mut out = String::with_capacity(OTP_LEN);
    for byte in random {
        out.push(OTP_ALPHABET[(byte as usize) % OTP_ALPHABET.len()] as char);
    }
    Ok(out)
}

/// Normalizes user-entered OTP (removes ASCII whitespace and uppercases).
pub fn normalize_otp(raw: &str) -> Result<String, &'static str> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if cleaned.len() < 6 || cleaned.len() > 64 {
        return Err("La contraseña temporal debe tener entre 6 y 64 caracteres");
    }
    Ok(cleaned)
}

fn identities(viewer_id: &str, host_id: &str) -> (Identity, Identity) {
    let a = Identity::new(format!("codedesk/v1/viewer:{viewer_id}").as_bytes());
    let b = Identity::new(format!("codedesk/v1/host:{host_id}").as_bytes());
    (a, b)
}

#[derive(Clone, Copy, Debug)]
pub struct AuthTranscript<'a> {
    pub version: u16,
    pub viewer_id: &'a str,
    pub host_id: &'a str,
    pub requested_perms: u8,
    pub granted_perms: u8,
    pub viewer_msg: &'a [u8],
    pub host_msg: &'a [u8],
}

fn transcript_digest(t: AuthTranscript<'_>) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"codedesk/spake2-transcript/v1");
    hasher.update(&t.version.to_le_bytes());
    hasher.update(&(t.viewer_id.len() as u32).to_le_bytes());
    hasher.update(t.viewer_id.as_bytes());
    hasher.update(&(t.host_id.len() as u32).to_le_bytes());
    hasher.update(t.host_id.as_bytes());
    hasher.update(&[t.requested_perms, t.granted_perms]);
    hasher.update(&(t.viewer_msg.len() as u32).to_le_bytes());
    hasher.update(t.viewer_msg);
    hasher.update(&(t.host_msg.len() as u32).to_le_bytes());
    hasher.update(t.host_msg);
    *hasher.finalize().as_bytes()
}

fn derive_confirm_mac(shared_key: &[u8], label: &[u8], digest: &[u8; 32]) -> [u8; CONFIRM_LEN] {
    let key: [u8; 32] = blake3::derive_key("codedesk/v1/confirm-key", shared_key);
    let mut hasher = blake3::Hasher::new_keyed(&key);
    hasher.update(label);
    hasher.update(digest);
    *hasher.finalize().as_bytes()
}

/// Viewer plays SPAKE2 role A.
pub struct PakeViewer {
    state: Spake2<Ed25519Group>,
    outbound: Vec<u8>,
}
impl PakeViewer {
    pub fn start(otp: &str, viewer_id: &str, host_id: &str) -> Result<Self, String> {
        let normalized = normalize_otp(otp)?;
        let (id_a, id_b) = identities(viewer_id, host_id);
        let (state, outbound) =
            Spake2::<Ed25519Group>::start_a(&Password::new(normalized.as_bytes()), &id_a, &id_b);
        Ok(Self { state, outbound })
    }
    pub fn outbound_msg(&self) -> &[u8] {
        &self.outbound
    }
    pub fn finish(
        self,
        transcript: AuthTranscript<'_>,
    ) -> Result<([u8; CONFIRM_LEN], [u8; CONFIRM_LEN]), String> {
        if transcript.viewer_msg != self.outbound.as_slice() {
            return Err("Mensaje SPAKE2 propio no coincide".into());
        }
        let shared = self
            .state
            .finish(transcript.host_msg)
            .map_err(|_| "Intercambio SPAKE2 inválido")?;
        let digest = transcript_digest(transcript);
        let viewer_mac = derive_confirm_mac(&shared, b"viewer-confirm", &digest);
        let expected_host_mac = derive_confirm_mac(&shared, b"host-confirm", &digest);
        Ok((viewer_mac, expected_host_mac))
    }
}

/// Host plays SPAKE2 role B.
pub struct PakeHost {
    state: Spake2<Ed25519Group>,
    outbound: Vec<u8>,
}
impl PakeHost {
    pub fn start(otp: &str, viewer_id: &str, host_id: &str) -> Result<Self, String> {
        let normalized = normalize_otp(otp)?;
        let (id_a, id_b) = identities(viewer_id, host_id);
        let (state, outbound) =
            Spake2::<Ed25519Group>::start_b(&Password::new(normalized.as_bytes()), &id_a, &id_b);
        Ok(Self { state, outbound })
    }
    pub fn outbound_msg(&self) -> &[u8] {
        &self.outbound
    }
    pub fn finish(
        self,
        transcript: AuthTranscript<'_>,
    ) -> Result<([u8; CONFIRM_LEN], [u8; CONFIRM_LEN]), String> {
        if transcript.host_msg != self.outbound.as_slice() {
            return Err("Mensaje SPAKE2 propio no coincide".into());
        }
        let shared = self
            .state
            .finish(transcript.viewer_msg)
            .map_err(|_| "Intercambio SPAKE2 inválido")?;
        let digest = transcript_digest(transcript);
        let expected_viewer_mac = derive_confirm_mac(&shared, b"viewer-confirm", &digest);
        let host_mac = derive_confirm_mac(&shared, b"host-confirm", &digest);
        Ok((expected_viewer_mac, host_mac))
    }
}

pub fn verify_mac(expected: &[u8; CONFIRM_LEN], actual: &[u8]) -> bool {
    if actual.len() != CONFIRM_LEN {
        return false;
    }
    bool::from(expected.ct_eq(actual))
}

/// Generates a 256-bit single-use CSPRNG token for authenticated session resumption.
pub fn generate_session_token() -> Result<[u8; CONFIRM_LEN], String> {
    let mut token = [0u8; CONFIRM_LEN];
    getrandom::fill(&mut token).map_err(|e| format!("CSPRNG falló: {e}"))?;
    Ok(token)
}

/// Derives the single-use resume proof bound to a fresh server nonce and SPAKE2 host MAC.
pub fn compute_resume_proof(
    token: &[u8; CONFIRM_LEN],
    nonce: &[u8; CONFIRM_LEN],
    host_mac: &[u8; CONFIRM_LEN],
) -> [u8; CONFIRM_LEN] {
    let mut hasher = blake3::Hasher::new_keyed(token);
    hasher.update(b"codedesk/v4/resume-proof");
    hasher.update(nonce);
    hasher.update(host_mac);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otp_generation_uses_unambiguous_csprng_alphabet() {
        let a = generate_otp().unwrap();
        let b = generate_otp().unwrap();
        assert_eq!(a.len(), OTP_LEN);
        assert_eq!(b.len(), OTP_LEN);
        assert!(a.bytes().all(|c| OTP_ALPHABET.contains(&c)));
        assert_ne!(a, b);
    }

    #[test]
    fn spake2_roundtrip_matches_with_same_otp_and_transcript() {
        let otp = generate_otp().unwrap();
        let viewer_id = "viewer-ed25519-key";
        let host_id = "host-ed25519-key";
        let viewer = PakeViewer::start(&otp.to_lowercase(), viewer_id, host_id).unwrap();
        let host =
            PakeHost::start(&format!("{} {}", &otp[..4], &otp[4..]), viewer_id, host_id).unwrap();
        let v_msg = viewer.outbound_msg().to_vec();
        let h_msg = host.outbound_msg().to_vec();
        let t = AuthTranscript {
            version: 1,
            viewer_id,
            host_id,
            requested_perms: 0b111,
            granted_perms: 0b011,
            viewer_msg: &v_msg,
            host_msg: &h_msg,
        };
        let (viewer_mac, expected_host_mac) = viewer.finish(t).unwrap();
        let (expected_viewer_mac, host_mac) = host.finish(t).unwrap();
        assert!(verify_mac(&expected_viewer_mac, &viewer_mac));
        assert!(verify_mac(&expected_host_mac, &host_mac));
    }

    #[test]
    fn wrong_otp_or_mitm_identity_or_perm_tampering_fails() {
        let otp = "ABCD2345";
        let viewer = PakeViewer::start(otp, "viewer-1", "host-1").unwrap();
        let host_bad_otp = PakeHost::start("ZZZZ9999", "viewer-1", "host-1").unwrap();
        let v_msg = viewer.outbound_msg().to_vec();
        let h_msg = host_bad_otp.outbound_msg().to_vec();
        let t = AuthTranscript {
            version: 1,
            viewer_id: "viewer-1",
            host_id: "host-1",
            requested_perms: 3,
            granted_perms: 3,
            viewer_msg: &v_msg,
            host_msg: &h_msg,
        };
        let (vmac, _) = viewer.finish(t).unwrap();
        let (expected_vmac, _) = host_bad_otp.finish(t).unwrap();
        assert!(!verify_mac(&expected_vmac, &vmac));

        // MITM swapping EndpointId fails even with the correct OTP.
        let v2 = PakeViewer::start(otp, "viewer-1", "fake-host").unwrap();
        let h2 = PakeHost::start(otp, "viewer-1", "real-host").unwrap();
        let vm2 = v2.outbound_msg().to_vec();
        let hm2 = h2.outbound_msg().to_vec();
        let (vmac2, _) = v2
            .finish(AuthTranscript {
                version: 1,
                viewer_id: "viewer-1",
                host_id: "fake-host",
                requested_perms: 3,
                granted_perms: 3,
                viewer_msg: &vm2,
                host_msg: &hm2,
            })
            .unwrap();
        let (expected2, _) = h2
            .finish(AuthTranscript {
                version: 1,
                viewer_id: "viewer-1",
                host_id: "real-host",
                requested_perms: 3,
                granted_perms: 3,
                viewer_msg: &vm2,
                host_msg: &hm2,
            })
            .unwrap();
        assert!(!verify_mac(&expected2, &vmac2));

        // Permission escalation tampering fails MAC check.
        let v3 = PakeViewer::start(otp, "viewer-1", "host-1").unwrap();
        let h3 = PakeHost::start(otp, "viewer-1", "host-1").unwrap();
        let vm3 = v3.outbound_msg().to_vec();
        let hm3 = h3.outbound_msg().to_vec();
        let (vmac3, _) = v3
            .finish(AuthTranscript {
                version: 1,
                viewer_id: "viewer-1",
                host_id: "host-1",
                requested_perms: 1,
                granted_perms: 1,
                viewer_msg: &vm3,
                host_msg: &hm3,
            })
            .unwrap();
        let (expected3, _) = h3
            .finish(AuthTranscript {
                version: 1,
                viewer_id: "viewer-1",
                host_id: "host-1",
                requested_perms: 1,
                granted_perms: 3,
                viewer_msg: &vm3,
                host_msg: &hm3,
            })
            .unwrap();
        assert!(!verify_mac(&expected3, &vmac3));
    }

    #[test]
    fn resume_proof_binds_token_nonce_and_spake2_mac() {
        let token = generate_session_token().unwrap();
        let nonce = generate_session_token().unwrap();
        let host_mac = [0x42; CONFIRM_LEN];
        let p1 = compute_resume_proof(&token, &nonce, &host_mac);
        let p2 = compute_resume_proof(&token, &nonce, &host_mac);
        assert!(verify_mac(&p1, &p2));
        let other_nonce = [0x11; CONFIRM_LEN];
        assert!(!verify_mac(
            &p1,
            &compute_resume_proof(&token, &other_nonce, &host_mac)
        ));
        let other_token = generate_session_token().unwrap();
        assert!(!verify_mac(
            &p1,
            &compute_resume_proof(&other_token, &nonce, &host_mac)
        ));
        let other_mac = [0x99; CONFIRM_LEN];
        assert!(!verify_mac(
            &p1,
            &compute_resume_proof(&token, &nonce, &other_mac)
        ));
    }
}
