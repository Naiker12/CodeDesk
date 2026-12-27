// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Active interactive desktop detection (Default vs Winlogon/UAC secure desktop).

use crate::protocol::DesktopKind;

/// Classifies a Windows desktop name obtained from `GetUserObjectInformationW`.
pub fn classify_desktop_name(name: &str) -> DesktopKind {
    match name.trim().to_ascii_lowercase().as_str() {
        "default" => DesktopKind::UserDefault,
        "winlogon" => DesktopKind::WinlogonSecure,
        _ => DesktopKind::Unknown,
    }
}

#[cfg(windows)]
pub fn detect_input_desktop() -> DesktopKind {
    use windows::Win32::{
        Foundation::HANDLE,
        System::StationsAndDesktops::{
            CloseDesktop, DESKTOP_ACCESS_FLAGS, GetUserObjectInformationW, OpenInputDesktop,
            UOI_NAME,
        },
    };
    unsafe {
        let Ok(desktop) = OpenInputDesktop(Default::default(), false, DESKTOP_ACCESS_FLAGS(0x0001))
        else {
            // Access denied from a standard user typically indicates the Winlogon/UAC secure desktop.
            return DesktopKind::WinlogonSecure;
        };
        let mut buffer = [0u16; 128];
        let mut needed = 0u32;
        let ok = GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast()),
            (buffer.len() * std::mem::size_of::<u16>()) as u32,
            Some(&mut needed),
        )
        .is_ok();
        let _ = CloseDesktop(desktop);
        if !ok {
            return DesktopKind::Unknown;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let name = String::from_utf16_lossy(&buffer[..len]);
        classify_desktop_name(&name)
    }
}

#[cfg(not(windows))]
pub fn detect_input_desktop() -> DesktopKind {
    DesktopKind::Unknown
}

/// Returns `true` when the active input desktop is Winlogon / UAC secure desktop.
pub fn is_secure_desktop() -> bool {
    detect_input_desktop() == DesktopKind::WinlogonSecure
}

/// Returns the canonical Windows desktop path for a `DesktopKind`.
pub fn desktop_object_name(kind: DesktopKind) -> Option<&'static str> {
    match kind {
        DesktopKind::UserDefault => Some(r"winsta0\default"),
        DesktopKind::WinlogonSecure => Some(r"winsta0\winlogon"),
        DesktopKind::Unknown => None,
    }
}

#[cfg(windows)]
pub fn active_console_session_id() -> Option<u32> {
    use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
    let id = unsafe { WTSGetActiveConsoleSessionId() };
    (id != u32::MAX).then_some(id)
}

#[cfg(not(windows))]
pub fn active_console_session_id() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_desktop_names_case_insensitively() {
        assert_eq!(classify_desktop_name("Default"), DesktopKind::UserDefault);
        assert_eq!(
            classify_desktop_name("Winlogon"),
            DesktopKind::WinlogonSecure
        );
        assert_eq!(classify_desktop_name("custom"), DesktopKind::Unknown);
    }
}
