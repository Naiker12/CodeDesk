// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Optional native Windows notifications via Shell_NotifyIconW (`NIF_INFO`).
//! Respects the user's in-app toggle and Windows Focus Assist / notification settings.
//! Never blocks callers or leaks notification strings to logs.

#[cfg(windows)]
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
const MIN_NOTIFICATION_GAP: Duration = Duration::from_secs(2);

#[cfg(windows)]
fn allow_now() -> bool {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let lock = LAST.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = lock.lock() else {
        return false;
    };
    let now = Instant::now();
    if guard.is_some_and(|prev| now.saturating_duration_since(prev) < MIN_NOTIFICATION_GAP) {
        return false;
    }
    *guard = Some(now);
    true
}

#[cfg(windows)]
fn copy_wide_truncated(dst: &mut [u16], text: &str) {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    let max_units = dst.len().saturating_sub(1);
    let mut idx = 0;
    for unit in clean.encode_utf16() {
        if idx >= max_units {
            break;
        }
        dst[idx] = unit;
        idx += 1;
    }
    dst[idx] = 0;
}

#[cfg(windows)]
pub fn show_windows_notification(title: &str, body: &str, warning: bool) {
    if !allow_now() {
        return;
    }
    let title = title.to_owned();
    let body = body.to_owned();
    let _ = std::thread::Builder::new()
        .name("codedesk-os-notify".into())
        .spawn(move || {
            use windows::{
                Win32::{
                    System::LibraryLoader::GetModuleHandleW,
                    UI::{
                        Shell::{
                            NIF_ICON, NIF_INFO, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
                            NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
                        },
                        WindowsAndMessaging::{
                            CreateWindowExW, DestroyWindow, HWND_MESSAGE, IDI_APPLICATION,
                            IDI_WARNING, LoadIconW,
                        },
                    },
                },
                core::w,
            };
            unsafe {
                let Ok(instance) = GetModuleHandleW(None) else {
                    return;
                };
                let Ok(hwnd) = CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    w!("CodeDeskNotify"),
                    Default::default(),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    Some(instance.into()),
                    None,
                ) else {
                    return;
                };
                let icon = LoadIconW(
                    None,
                    if warning {
                        IDI_WARNING
                    } else {
                        IDI_APPLICATION
                    },
                )
                .ok();
                let mut nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_ICON | NIF_TIP | NIF_INFO,
                    hIcon: icon.unwrap_or_default(),
                    dwInfoFlags: if warning { NIIF_WARNING } else { NIIF_INFO },
                    ..Default::default()
                };
                copy_wide_truncated(&mut nid.szTip, "CodeDesk");
                copy_wide_truncated(&mut nid.szInfoTitle, &title);
                copy_wide_truncated(&mut nid.szInfo, &body);
                let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
                if added {
                    std::thread::sleep(Duration::from_secs(8));
                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                }
                let _ = DestroyWindow(hwnd);
            }
        });
}

#[cfg(not(windows))]
pub fn show_windows_notification(_title: &str, _body: &str, _warning: bool) {}
