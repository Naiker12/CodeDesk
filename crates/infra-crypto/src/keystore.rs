// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Encrypted-at-rest device identity key vault backed by Windows DPAPI (per-user scope).
//! Never writes plaintext private key material to disk and enforces strict size bounds.

use std::path::Path;

pub const DEVICE_KEY_LEN: usize = 32;
pub const MAX_VAULT_BYTES: usize = 4096;

#[cfg(windows)]
pub fn load_or_create_device_key(path: &Path) -> Result<[u8; DEVICE_KEY_LEN], String> {
    if path.is_file() {
        let encrypted = std::fs::read(path).map_err(|e| format!("Error leyendo keystore: {e}"))?;
        if encrypted.is_empty() || encrypted.len() > MAX_VAULT_BYTES {
            return Err("Archivo keystore corrupto o fuera de límite".into());
        }
        return dpapi_unprotect(&encrypted);
    }
    let mut secret = [0u8; DEVICE_KEY_LEN];
    getrandom::fill(&mut secret).map_err(|e| format!("CSPRNG falló: {e}"))?;
    let encrypted = dpapi_protect(&secret)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear carpeta: {e}"))?;
    }
    std::fs::write(path, encrypted).map_err(|e| format!("Error guardando keystore: {e}"))?;
    Ok(secret)
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::{
        Win32::{
            Foundation::LocalFree,
            Security::Cryptography::{
                CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
            },
        },
        core::w,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            w!("CodeDesk Device Identity Key"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("DPAPI CryptProtectData falló: {e}"))?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            output.pbData.cast(),
        )));
        Ok(bytes)
    }
}

#[cfg(windows)]
fn dpapi_unprotect(ciphertext: &[u8]) -> Result<[u8; DEVICE_KEY_LEN], String> {
    use windows::Win32::{
        Foundation::LocalFree,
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
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = if slice.len() == DEVICE_KEY_LEN {
            let mut key = [0u8; DEVICE_KEY_LEN];
            key.copy_from_slice(slice);
            Ok(key)
        } else {
            Err("Longitud de clave descifrada inesperada".into())
        };
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            output.pbData.cast(),
        )));
        result
    }
}

#[cfg(not(windows))]
pub fn load_or_create_device_key(_: &Path) -> Result<[u8; DEVICE_KEY_LEN], String> {
    Err("El almacén DPAPI requiere Windows".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_vault_persists_encrypted_key_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-dpapi-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("device.key");
        let k1 = load_or_create_device_key(&path).unwrap();
        let disk = std::fs::read(&path).unwrap();
        assert_ne!(disk.as_slice(), &k1);
        assert!(disk.len() > DEVICE_KEY_LEN);
        let k2 = load_or_create_device_key(&path).unwrap();
        assert_eq!(k1, k2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
