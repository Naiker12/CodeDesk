// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! RFC 6238 TOTP (2FA) foundation for optional unattended access (disabled by default).
//! Uses HMAC-SHA256, CSPRNG 160-bit secrets, Base32 encoding, and constant-time verification.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

pub const TOTP_SECRET_BYTES: usize = 20;
pub const TOTP_PERIOD_SECONDS: u64 = 30;
pub const TOTP_DIGITS: u32 = 6;
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Generates a fresh 160-bit TOTP shared secret from the OS CSPRNG.
pub fn generate_secret() -> Result<[u8; TOTP_SECRET_BYTES], String> {
    let mut secret = [0u8; TOTP_SECRET_BYTES];
    getrandom::fill(&mut secret).map_err(|e| format!("CSPRNG falló: {e}"))?;
    Ok(secret)
}

/// Encodes bytes as unpadded RFC 4648 Base32 uppercase.
pub fn encode_base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for &b in bytes {
        buffer = (buffer << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32_ALPHABET[((buffer >> bits) & 0x1F) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32_ALPHABET[((buffer << (5 - bits)) & 0x1F) as usize] as char);
    }
    out
}

/// Computes the 6-digit HMAC-SHA256 TOTP code for `unix_seconds`.
pub fn code_at(secret: &[u8], unix_seconds: u64) -> Result<u32, &'static str> {
    if secret.len() < 16 || secret.len() > 64 {
        return Err("Secreto TOTP fuera de rango (16–64 bytes)");
    }
    let counter = unix_seconds / TOTP_PERIOD_SECONDS;
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| "Clave HMAC inválida")?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[digest.len() - 1] & 0x0F) as usize;
    let binary = (u32::from(digest[offset] & 0x7F) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    Ok(binary % 10u32.pow(TOTP_DIGITS))
}

/// Verifies a user-supplied 6-digit code in constant time allowing ±1 time step skew.
pub fn verify_code_at(secret: &[u8], code: &str, unix_seconds: u64) -> bool {
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .collect();
    if cleaned.len() != TOTP_DIGITS as usize || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let candidate = cleaned.as_bytes();
    let mut matched = 0u8;
    for delta in [-1i64, 0, 1] {
        let step_time = if delta < 0 {
            unix_seconds.saturating_sub(TOTP_PERIOD_SECONDS)
        } else if delta > 0 {
            unix_seconds.saturating_add(TOTP_PERIOD_SECONDS)
        } else {
            unix_seconds
        };
        if let Ok(expected) = code_at(secret, step_time) {
            let formatted = format!("{expected:06}");
            matched |= u8::from(bool::from(formatted.as_bytes().ct_eq(candidate)));
        }
    }
    matched != 0
}

/// Builds an `otpauth://totp/...` URI compatible with standard authenticator apps.
pub fn provisioning_uri(label: &str, secret: &[u8]) -> Result<String, &'static str> {
    if secret.len() < 16 || secret.len() > 64 {
        return Err("Secreto TOTP fuera de rango (16–64 bytes)");
    }
    let clean_label: String = label
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        .take(40)
        .collect();
    if clean_label.is_empty() {
        return Err("Etiqueta TOTP inválida");
    }
    let encoded_label = clean_label.replace(' ', "%20");
    let secret_b32 = encode_base32(secret);
    Ok(format!(
        "otpauth://totp/CodeDesk:{encoded_label}?secret={secret_b32}&issuer=CodeDesk&algorithm=SHA256&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECONDS}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_verifies_totp_with_skew_and_rejects_bad_codes() {
        let secret = generate_secret().unwrap();
        let t = 1_700_000_000u64;
        let current = format!("{:06}", code_at(&secret, t).unwrap());
        let prev = format!("{:06}", code_at(&secret, t - TOTP_PERIOD_SECONDS).unwrap());
        let next = format!("{:06}", code_at(&secret, t + TOTP_PERIOD_SECONDS).unwrap());
        let too_old = format!(
            "{:06}",
            code_at(&secret, t - TOTP_PERIOD_SECONDS * 3).unwrap()
        );

        assert!(verify_code_at(&secret, &current, t));
        assert!(verify_code_at(
            &secret,
            &format!("{} {}", &current[..3], &current[3..]),
            t
        ));
        assert!(verify_code_at(&secret, &prev, t));
        assert!(verify_code_at(&secret, &next, t));
        assert!(!verify_code_at(&secret, &too_old, t));
        assert!(!verify_code_at(&secret, "12345", t));
        assert!(!verify_code_at(&secret, "abcdef", t));

        let uri = provisioning_uri("Mi PC", &secret).unwrap();
        assert!(uri.starts_with("otpauth://totp/CodeDesk:Mi%20PC?secret="));
        assert!(uri.contains("algorithm=SHA256"));
    }

    #[test]
    fn rfc4648_base32_encoding_matches_standard_vector() {
        assert_eq!(encode_base32(b"foobar"), "MZXW6YTBOI");
        assert!(code_at(b"short", 100).is_err());
    }
}
