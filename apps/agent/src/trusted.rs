// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Privileged code/config must not be replaceable by an unprivileged account.
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{ConvertStringSidToSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, OWNER_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR, PSID,
        },
    },
    core::PCWSTR,
};

pub fn validate(path: &Path, private: bool) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("El agente requiere rutas absolutas protegidas".into());
    }
    let mut current = Some(path);
    while let Some(part) = current {
        let meta =
            std::fs::symlink_metadata(part).map_err(|e| format!("Ruta no accesible: {e}"))?;
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("No se permiten puntos de reanálisis en rutas privilegiadas".into());
        }
        let common_data_root =
            std::env::var_os("ProgramData").is_some_and(|p| Path::new(&p) == part);
        check_acl(
            part,
            private && part == path,
            part.parent().is_none() || common_data_root,
        )?;
        current = part.parent();
    }
    Ok(())
}

fn check_acl(path: &Path, private: bool, root: bool) -> Result<(), String> {
    let mut trusted = Vec::new();
    for text in [
        "S-1-5-18",
        "S-1-5-32-544",
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
    ] {
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let mut sid = PSID::default();
        unsafe { ConvertStringSidToSidW(PCWSTR(wide.as_ptr()), &mut sid) }
            .map_err(|e| e.to_string())?;
        trusted.push(sid);
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let result = (|| {
        unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(wide.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                Some(&mut owner),
                None,
                Some(&mut dacl),
                None,
                &mut descriptor,
            )
        }
        .ok()
        .map_err(|e| e.to_string())?;
        let is_trusted = |sid: PSID| trusted.iter().any(|t| unsafe { EqualSid(*t, sid) }.is_ok());
        if dacl.is_null() || !is_trusted(owner) {
            return Err("Ruta privilegiada sin propietario/ACL de Administradores o SYSTEM".into());
        }
        // At the volume root, creating siblings does not replace existing children.
        let mut forbidden =
            0x10000000 | 0x40000000 | 0x10000 | 0x40000 | 0x80000 | 0x40 | 0x100 | 0x10;
        if !root {
            forbidden |= 2 | 4;
        }
        if private {
            forbidden |= 1 | 0x80000000;
        }
        for index in 0..unsafe { (*dacl).AceCount } as u32 {
            let mut raw = std::ptr::null_mut();
            unsafe { GetAce(dacl, index, &mut raw) }.map_err(|e| e.to_string())?;
            let header = unsafe { &*(raw as *const ACE_HEADER) };
            if header.AceFlags & 0x08 != 0 {
                continue;
            } // INHERIT_ONLY does not apply to this object.
            if header.AceType == 0 {
                let ace = unsafe { &*(raw as *const ACCESS_ALLOWED_ACE) };
                let sid = PSID(std::ptr::addr_of!(ace.SidStart) as *mut _);
                if ace.Mask & forbidden != 0 && !is_trusted(sid) {
                    return Err("La ruta permite escritura (o lectura de secretos) a cuentas no privilegiadas".into());
                }
            } else if header.AceType != 1 {
                return Err(
                    "ACL privilegiada con ACE no admitida; revisión local requerida".into(),
                );
            }
        }
        Ok(())
    })();
    unsafe {
        if !descriptor.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        for sid in trusted {
            let _ = LocalFree(Some(HLOCAL(sid.0)));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn privileged_paths_reject_relative_and_user_writable_locations() {
        assert!(validate(Path::new("viewer.exe"), false).is_err());
        let file =
            std::env::temp_dir().join(format!("codedesk-untrusted-{}.txt", std::process::id()));
        std::fs::write(&file, b"not privileged code").unwrap();
        assert!(validate(&file, true).is_err());
        std::fs::remove_file(file).unwrap();
    }
}
