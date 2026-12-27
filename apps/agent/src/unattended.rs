// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Unattended access credential vault protected by Windows DPAPI + PBKDF2-HMAC-SHA256
//! + RFC 6238 TOTP (with replay prevention) + progressive rate limiting.
//!
//! Disabled by default; never stores plaintext passwords or TOTP secrets on disk.

use crate::policy::AgentPolicy;
use codedesk_application::AuthRateLimiter;
use codedesk_domain::Permissions;
use codedesk_infra_crypto::totp;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{fmt, path::Path, time::Instant};
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

pub const VAULT_VERSION: u32 = 1;
pub const MAX_VAULT_FILE_BYTES: usize = 8 * 1024;
pub const MIN_UNATTENDED_PASSWORD_LEN: usize = 12;
pub const MAX_UNATTENDED_PASSWORD_LEN: usize = 128;
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 210_000;
const SALT_LEN: usize = 32;
const DERIVED_LEN: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultPayload {
    version: u32,
    pbkdf2_iterations: u32,
    salt_hex: String,
    password_hash_hex: String,
    totp_secret_hex: String,
    last_totp_step: Option<u64>,
}

impl fmt::Debug for VaultPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultPayload")
            .field("version", &self.version)
            .field("pbkdf2_iterations", &self.pbkdf2_iterations)
            .field("salt_hex", &"[redacted]")
            .field("password_hash_hex", &"[redacted]")
            .field("totp_secret_hex", &"[redacted]")
            .field("last_totp_step", &self.last_totp_step)
            .finish()
    }
}

/// Result of enrolling unattended access; the TOTP URI is returned once for QR/app import.
pub struct EnrollmentSummary {
    pub totp_uri: String,
}

impl fmt::Debug for EnrollmentSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrollmentSummary")
            .field("totp_uri", &"[redacted]")
            .finish()
    }
}

/// Authenticated unattended decision carrying clamped permissions and session time cap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnattendedGrant {
    pub peer_id: String,
    pub permissions: Permissions,
    pub max_session_minutes: u32,
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn from_hex(raw: &str, expected_len: usize) -> Result<Vec<u8>, String> {
    if raw.len() != expected_len * 2 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Formato hexadecimal de bóveda inválido".into());
    }
    let mut out = Vec::with_capacity(expected_len);
    let bytes = raw.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let s = std::str::from_utf8(&bytes[i..i + 2]).map_err(|_| "Hex inválido")?;
        out.push(u8::from_str_radix(s, 16).map_err(|_| "Hex inválido")?);
    }
    Ok(out)
}

/// Standard RFC 2898 PBKDF2-HMAC-SHA256 producing 32 bytes.
pub fn pbkdf2_hmac_sha256(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
) -> Result<[u8; DERIVED_LEN], &'static str> {
    if iterations == 0 || salt.len() < 16 {
        return Err("Parámetros PBKDF2 inválidos");
    }
    let mut block_input = Vec::with_capacity(salt.len() + 4);
    block_input.extend_from_slice(salt);
    block_input.extend_from_slice(&1u32.to_be_bytes());
    let mut mac = HmacSha256::new_from_slice(password).map_err(|_| "Clave HMAC inválida")?;
    mac.update(&block_input);
    let mut u = mac.finalize().into_bytes();
    let mut acc = u;
    for _ in 1..iterations {
        let mut iter_mac =
            HmacSha256::new_from_slice(password).map_err(|_| "Clave HMAC inválida")?;
        iter_mac.update(&u);
        u = iter_mac.finalize().into_bytes();
        for (a, b) in acc.iter_mut().zip(u.iter()) {
            *a ^= *b;
        }
    }
    let mut out = [0u8; DERIVED_LEN];
    out.copy_from_slice(&acc);
    Ok(out)
}

fn validate_password(password: &str) -> Result<(), &'static str> {
    let trimmed = password.trim_end_matches(['\r', '\n']);
    if trimmed.len() < MIN_UNATTENDED_PASSWORD_LEN || trimmed.len() > MAX_UNATTENDED_PASSWORD_LEN {
        return Err("La contraseña desatendida debe tener entre 12 y 128 bytes");
    }
    if trimmed.chars().any(char::is_control) {
        return Err("La contraseña desatendida no admite caracteres de control");
    }
    Ok(())
}

#[cfg(windows)]
fn seal_bytes(plaintext: &[u8], machine_scope: bool) -> Result<Vec<u8>, String> {
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            Security::Cryptography::{
                CRYPT_INTEGER_BLOB, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN,
                CryptProtectData,
            },
        },
        core::w,
    };
    let flags = if machine_scope {
        CRYPTPROTECT_UI_FORBIDDEN | CRYPTPROTECT_LOCAL_MACHINE
    } else {
        CRYPTPROTECT_UI_FORBIDDEN
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            w!("CodeDesk Agent Unattended Vault"),
            None,
            None,
            None,
            flags,
            &mut output,
        )
        .map_err(|e| format!("DPAPI CryptProtectData falló: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}

#[cfg(windows)]
fn unseal_bytes(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI CryptUnprotectData falló: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}

#[cfg(not(windows))]
fn seal_bytes(_: &[u8], _: bool) -> Result<Vec<u8>, String> {
    Err("La bóveda DPAPI requiere Windows".into())
}

#[cfg(not(windows))]
fn unseal_bytes(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("La bóveda DPAPI requiere Windows".into())
}

fn save_payload(path: &Path, payload: &VaultPayload, machine_scope: bool) -> Result<(), String> {
    let raw = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let sealed = seal_bytes(&raw, machine_scope)?;
    if sealed.is_empty() || sealed.len() > MAX_VAULT_FILE_BYTES {
        return Err("La bóveda cifrada excede el tamaño máximo permitido".into());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("No se pudo crear carpeta de bóveda: {e}"))?;
    }
    let tmp = path.with_extension("vault.tmp");
    std::fs::write(&tmp, sealed).map_err(|e| format!("Error guardando bóveda temporal: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Error publicando bóveda: {e}")
    })
}

fn load_payload(path: &Path) -> Result<VaultPayload, String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("Bóveda no accesible ({}): {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("La bóveda debe ser un archivo regular (no enlace)".into());
    }
    if meta.len() == 0 || meta.len() > MAX_VAULT_FILE_BYTES as u64 {
        return Err("Archivo de bóveda corrupto o fuera de límite".into());
    }
    let sealed = std::fs::read(path).map_err(|e| format!("Error leyendo bóveda: {e}"))?;
    let plaintext = unseal_bytes(&sealed)?;
    let payload: VaultPayload = serde_json::from_slice(&plaintext)
        .map_err(|_| "Contenido de bóveda inválido".to_owned())?;
    if payload.version != VAULT_VERSION || payload.pbkdf2_iterations < 10_000 {
        return Err("Versión o coste PBKDF2 de bóveda no válidos".into());
    }
    let _ = from_hex(&payload.salt_hex, SALT_LEN)?;
    let _ = from_hex(&payload.password_hash_hex, DERIVED_LEN)?;
    let _ = from_hex(&payload.totp_secret_hex, totp::TOTP_SECRET_BYTES)?;
    Ok(payload)
}

/// Provisions a new DPAPI-encrypted unattended vault (password hash + TOTP secret).
/// Never echoes the password back.
pub fn enroll_vault(
    path: &Path,
    label: &str,
    password: &str,
    machine_scope: bool,
) -> Result<EnrollmentSummary, String> {
    enroll_vault_with_cost(
        path,
        label,
        password,
        DEFAULT_PBKDF2_ITERATIONS,
        machine_scope,
    )
}

fn enroll_vault_with_cost(
    path: &Path,
    label: &str,
    password: &str,
    iterations: u32,
    machine_scope: bool,
) -> Result<EnrollmentSummary, String> {
    let password = password.trim_end_matches(['\r', '\n']);
    validate_password(password)?;
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|e| format!("CSPRNG falló: {e}"))?;
    let derived = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iterations)?;
    let totp_secret = totp::generate_secret()?;
    let totp_uri = totp::provisioning_uri(label, &totp_secret)?;
    let payload = VaultPayload {
        version: VAULT_VERSION,
        pbkdf2_iterations: iterations,
        salt_hex: to_hex(&salt),
        password_hash_hex: to_hex(&derived),
        totp_secret_hex: to_hex(&totp_secret),
        last_totp_step: None,
    };
    save_payload(path, &payload, machine_scope)?;
    Ok(EnrollmentSummary { totp_uri })
}

pub fn revoke_vault(path: &Path) -> Result<bool, String> {
    if !path.exists() {
        return Ok(false);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err("La bóveda no puede ser un enlace simbólico".into());
    }
    std::fs::remove_file(path).map_err(|e| format!("No se pudo eliminar la bóveda: {e}"))?;
    Ok(true)
}

/// Verifies unattended access strictly against local policy, Ed25519 allowlist,
/// PBKDF2 password verifier, TOTP (with anti-replay step tracking), and rate limiter.
pub struct UnattendedVerifier {
    payload: VaultPayload,
    limiter: AuthRateLimiter,
    machine_scope: bool,
}

/// Input bundle for verifying an unattended access attempt.
pub struct UnattendedAttempt<'a> {
    pub peer_id: &'a str,
    pub password: &'a str,
    pub totp_code: Option<&'a str>,
    pub requested_perms: Permissions,
    pub unix_seconds: u64,
    pub now: Instant,
}

impl UnattendedVerifier {
    pub fn from_path(path: &Path, machine_scope: bool) -> Result<Self, String> {
        Ok(Self {
            payload: load_payload(path)?,
            limiter: AuthRateLimiter::default(),
            machine_scope,
        })
    }

    pub fn verify(
        &mut self,
        policy: &AgentPolicy,
        attempt: &UnattendedAttempt<'_>,
        persist_path: Option<&Path>,
    ) -> Result<UnattendedGrant, String> {
        policy.can_accept_unattended().map_err(str::to_owned)?;
        self.limiter.check_at(attempt.now).map_err(str::to_owned)?;

        let peer_ok = policy.is_peer_allowed(attempt.peer_id);
        let password = attempt.password.trim_end_matches(['\r', '\n']);
        let pass_ok = match (
            validate_password(password),
            from_hex(&self.payload.salt_hex, SALT_LEN),
            from_hex(&self.payload.password_hash_hex, DERIVED_LEN),
        ) {
            (Ok(()), Ok(salt), Ok(expected)) => {
                pbkdf2_hmac_sha256(password.as_bytes(), &salt, self.payload.pbkdf2_iterations)
                    .is_ok_and(|derived| bool::from(derived.as_slice().ct_eq(&expected)))
            }
            _ => false,
        };

        let current_step = attempt.unix_seconds / totp::TOTP_PERIOD_SECONDS;
        let totp_ok = if policy.require_totp {
            match (
                attempt.totp_code,
                from_hex(&self.payload.totp_secret_hex, totp::TOTP_SECRET_BYTES),
            ) {
                (Some(code), Ok(secret)) => {
                    let valid = totp::verify_code_at(&secret, code, attempt.unix_seconds);
                    let fresh_step = self
                        .payload
                        .last_totp_step
                        .is_none_or(|last| current_step > last);
                    valid && fresh_step
                }
                _ => false,
            }
        } else {
            true
        };

        if !(peer_ok && pass_ok && totp_ok) {
            let penalty = self.limiter.record_failure_at(attempt.now);
            return Err(match penalty {
                Some(wait) if !wait.is_zero() => format!(
                    "Acceso desatendido denegado (bloqueo temporal de {} s)",
                    wait.as_secs()
                ),
                Some(_) => "Acceso desatendido denegado".into(),
                None => "Acceso desatendido bloqueado tras demasiados intentos fallidos".into(),
            });
        }

        self.limiter.record_success();
        if policy.require_totp {
            self.payload.last_totp_step = Some(current_step);
            if let Some(path) = persist_path {
                save_payload(path, &self.payload, self.machine_scope)?;
            }
        }
        let permissions = policy.effective_unattended_perms(attempt.requested_perms);
        if !permissions.screen {
            return Err("La política local no autoriza acceso de pantalla".into());
        }
        Ok(UnattendedGrant {
            peer_id: attempt.peer_id.to_ascii_lowercase(),
            permissions,
            max_session_minutes: policy.max_session_minutes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pbkdf2_is_deterministic_cost_sensitive_and_validates_inputs() {
        let derived = pbkdf2_hmac_sha256(b"password", b"salt_with_16_byt", 1).unwrap();
        let derived_again = pbkdf2_hmac_sha256(b"password", b"salt_with_16_byt", 1).unwrap();
        assert_eq!(derived, derived_again);
        let derived2 = pbkdf2_hmac_sha256(b"password", b"salt_with_16_byt", 2).unwrap();
        assert_ne!(derived, derived2);
        let derived_other_salt = pbkdf2_hmac_sha256(b"password", b"other_salt_16_by", 1).unwrap();
        assert_ne!(derived, derived_other_salt);
        assert!(pbkdf2_hmac_sha256(b"password", b"short", 1).is_err());
        assert!(pbkdf2_hmac_sha256(b"password", b"salt_with_16_byt", 0).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn vault_enforces_allowlist_totp_anti_replay_and_rate_limit() {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-agent-vault-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("unattended.vault");
        assert!(enroll_vault_with_cost(&path, "PC-Test", "short", 10_000, false).is_err());
        enroll_vault_with_cost(&path, "PC-Test", "ClaveSegura-2026!", 10_000, false).unwrap();

        let disk = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&disk).contains("ClaveSegura-2026!"));
        assert!(!String::from_utf8_lossy(&disk).contains("totp_secret_hex"));

        let mut verifier = UnattendedVerifier::from_path(&path, false).unwrap();
        let peer = "e".repeat(64);
        let mut policy = AgentPolicy::new(true, false, false);
        assert!(
            verifier
                .verify(
                    &policy,
                    &UnattendedAttempt {
                        peer_id: &peer,
                        password: "ClaveSegura-2026!",
                        totp_code: None,
                        requested_perms: Permissions::CONTROL,
                        unix_seconds: 1_700_000_000,
                        now: Instant::now(),
                    },
                    None,
                )
                .is_err(),
            "empty allowlist must deny"
        );
        policy.allow_peer(&peer).unwrap();
        let secret = from_hex(&verifier.payload.totp_secret_hex, totp::TOTP_SECRET_BYTES).unwrap();
        let t0 = 1_700_000_000u64;
        let code = format!("{:06}", totp::code_at(&secret, t0).unwrap());

        let now = Instant::now();
        // Wrong password fails and records failure.
        assert!(
            verifier
                .verify(
                    &policy,
                    &UnattendedAttempt {
                        peer_id: &peer,
                        password: "OtraClaveLarga-99",
                        totp_code: Some(&code),
                        requested_perms: Permissions::CONTROL,
                        unix_seconds: t0,
                        now,
                    },
                    None,
                )
                .is_err()
        );
        // Unauthorized peer fails even with valid password + TOTP.
        assert!(
            verifier
                .verify(
                    &policy,
                    &UnattendedAttempt {
                        peer_id: &"f".repeat(64),
                        password: "ClaveSegura-2026!",
                        totp_code: Some(&code),
                        requested_perms: Permissions::CONTROL,
                        unix_seconds: t0,
                        now: now + Duration::from_secs(1),
                    },
                    None,
                )
                .is_err()
        );
        // Valid attempt succeeds and clamps permissions to VIEW.
        let grant = verifier
            .verify(
                &policy,
                &UnattendedAttempt {
                    peer_id: &peer,
                    password: "ClaveSegura-2026!",
                    totp_code: Some(&code),
                    requested_perms: Permissions::CONTROL,
                    unix_seconds: t0,
                    now: now + Duration::from_secs(2),
                },
                Some(&path),
            )
            .unwrap();
        assert_eq!(grant.permissions, Permissions::VIEW);
        // Replaying the same TOTP step must fail even after reloading from disk.
        let mut reloaded = UnattendedVerifier::from_path(&path, false).unwrap();
        assert!(
            reloaded
                .verify(
                    &policy,
                    &UnattendedAttempt {
                        peer_id: &peer,
                        password: "ClaveSegura-2026!",
                        totp_code: Some(&code),
                        requested_perms: Permissions::VIEW,
                        unix_seconds: t0,
                        now: now + Duration::from_secs(3),
                    },
                    Some(&path),
                )
                .is_err()
        );
        // Next TOTP window succeeds.
        let t1 = t0 + totp::TOTP_PERIOD_SECONDS;
        let code1 = format!("{:06}", totp::code_at(&secret, t1).unwrap());
        assert!(
            reloaded
                .verify(
                    &policy,
                    &UnattendedAttempt {
                        peer_id: &peer,
                        password: "ClaveSegura-2026!",
                        totp_code: Some(&code1),
                        requested_perms: Permissions::VIEW,
                        unix_seconds: t1,
                        now: now + Duration::from_secs(4),
                    },
                    Some(&path),
                )
                .is_ok()
        );
        assert!(revoke_vault(&path).unwrap());
        assert!(!revoke_vault(&path).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
