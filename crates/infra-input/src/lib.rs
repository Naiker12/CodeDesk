// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Native Windows input injection (SendInput with hardware scan codes + Unicode fallback
//! for Latin American keyboard fidelity) and bounded UTF-16 text clipboard.
//! Always invoked ONLY after host-side `Session::authorize(...)` succeeds.

use codedesk_domain::{Clipboard, InputCommand, InputInjector, PointerButton};

pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_TEXT_INPUT_BYTES: usize = 256;

/// Maps normalized coordinates (0..=65535) inside a monitor rectangle onto virtual desktop
/// absolute SendInput coordinates (0..=65535 across the entire virtual screen).
pub fn map_norm_to_virtual_desktop(
    norm_x: u16,
    norm_y: u16,
    mon_left: i32,
    mon_top: i32,
    mon_width: i32,
    mon_height: i32,
    virt_left: i32,
    virt_top: i32,
    virt_width: i32,
    virt_height: i32,
) -> Result<(i32, i32), &'static str> {
    if mon_width <= 0 || mon_height <= 0 || virt_width <= 1 || virt_height <= 1 {
        return Err("Geometría de monitor inválida");
    }
    let px = mon_left as f64 + (norm_x as f64 / 65535.0) * (mon_width.saturating_sub(1) as f64);
    let py = mon_top as f64 + (norm_y as f64 / 65535.0) * (mon_height.saturating_sub(1) as f64);
    let abs_x = (((px - virt_left as f64) * 65535.0) / ((virt_width - 1) as f64))
        .round()
        .clamp(0.0, 65535.0) as i32;
    let abs_y = (((py - virt_top as f64) * 65535.0) / ((virt_height - 1) as f64))
        .round()
        .clamp(0.0, 65535.0) as i32;
    Ok((abs_x, abs_y))
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
                KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
                MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
                MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY,
            },
            WindowsAndMessaging::{
                GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
                SM_YVIRTUALSCREEN, WHEEL_DELTA,
            },
        },
    };
    use windows::core::BOOL;

    const CF_UNICODETEXT: u32 = 13;

    pub struct WindowsInputInjector {
        mon_rect: RECT,
    }
    impl WindowsInputInjector {
        pub fn for_monitor(index: usize) -> Result<Self, String> {
            if index == 0 {
                return Err("Los monitores se numeran desde 1".into());
            }
            let mut monitors = Vec::<HMONITOR>::new();
            unsafe extern "system" fn cb(
                monitor: HMONITOR,
                _: HDC,
                _: *mut RECT,
                data: windows::Win32::Foundation::LPARAM,
            ) -> BOOL {
                let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
                list.push(monitor);
                BOOL(1)
            }
            unsafe {
                EnumDisplayMonitors(
                    None,
                    None,
                    Some(cb),
                    windows::Win32::Foundation::LPARAM(&raw mut monitors as isize),
                )
                .ok()
                .map_err(|e| format!("EnumDisplayMonitors: {e}"))?;
            }
            let hmon = *monitors
                .get(index - 1)
                .ok_or_else(|| format!("Monitor {index} no encontrado"))?;
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            unsafe {
                GetMonitorInfoW(hmon, &mut info)
                    .ok()
                    .map_err(|e| format!("GetMonitorInfoW: {e}"))?;
            }
            Ok(Self {
                mon_rect: info.rcMonitor,
            })
        }

        fn send(inputs: &[INPUT]) -> Result<(), String> {
            if inputs.is_empty() {
                return Ok(());
            }
            let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
            if sent as usize != inputs.len() {
                return Err(format!(
                    "SendInput envió {sent}/{} eventos (puede haber ventana elevada/UAC)",
                    inputs.len()
                ));
            }
            Ok(())
        }
    }

    impl InputInjector for WindowsInputInjector {
        fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), String> {
            let norm_x = x.clamp(0, 65535) as u16;
            let norm_y = y.clamp(0, 65535) as u16;
            self.inject(&InputCommand::PointerMoveNorm {
                x: norm_x,
                y: norm_y,
            })
        }
        fn inject(&mut self, command: &InputCommand) -> Result<(), String> {
            match command {
                InputCommand::PointerMoveNorm { x, y } => {
                    let (vl, vt, vw, vh) = unsafe {
                        (
                            GetSystemMetrics(SM_XVIRTUALSCREEN),
                            GetSystemMetrics(SM_YVIRTUALSCREEN),
                            GetSystemMetrics(SM_CXVIRTUALSCREEN),
                            GetSystemMetrics(SM_CYVIRTUALSCREEN),
                        )
                    };
                    let (abs_x, abs_y) = map_norm_to_virtual_desktop(
                        *x,
                        *y,
                        self.mon_rect.left,
                        self.mon_rect.top,
                        self.mon_rect.right - self.mon_rect.left,
                        self.mon_rect.bottom - self.mon_rect.top,
                        vl,
                        vt,
                        vw,
                        vh,
                    )?;
                    Self::send(&[INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT {
                                dx: abs_x,
                                dy: abs_y,
                                mouseData: 0,
                                dwFlags: MOUSEEVENTF_MOVE
                                    | MOUSEEVENTF_ABSOLUTE
                                    | MOUSEEVENTF_VIRTUALDESK,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    }])
                }
                InputCommand::PointerButton { button, pressed } => {
                    let flags = match (button, pressed) {
                        (PointerButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                        (PointerButton::Left, false) => MOUSEEVENTF_LEFTUP,
                        (PointerButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                        (PointerButton::Right, false) => MOUSEEVENTF_RIGHTUP,
                        (PointerButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                        (PointerButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
                    };
                    Self::send(&[INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT {
                                dx: 0,
                                dy: 0,
                                mouseData: 0,
                                dwFlags: flags,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    }])
                }
                InputCommand::PointerWheel { dx, dy } => {
                    let mut events = Vec::with_capacity(2);
                    if *dy != 0 {
                        events.push(INPUT {
                            r#type: INPUT_MOUSE,
                            Anonymous: INPUT_0 {
                                mi: MOUSEINPUT {
                                    dx: 0,
                                    dy: 0,
                                    mouseData: (*dy as i32).saturating_mul(WHEEL_DELTA as i32)
                                        as u32,
                                    dwFlags: MOUSEEVENTF_WHEEL,
                                    time: 0,
                                    dwExtraInfo: 0,
                                },
                            },
                        });
                    }
                    if *dx != 0 {
                        events.push(INPUT {
                            r#type: INPUT_MOUSE,
                            Anonymous: INPUT_0 {
                                mi: MOUSEINPUT {
                                    dx: 0,
                                    dy: 0,
                                    mouseData: (*dx as i32).saturating_mul(WHEEL_DELTA as i32)
                                        as u32,
                                    dwFlags: MOUSEEVENTF_HWHEEL,
                                    time: 0,
                                    dwExtraInfo: 0,
                                },
                            },
                        });
                    }
                    Self::send(&events)
                }
                InputCommand::Key {
                    scancode,
                    extended,
                    pressed,
                } => {
                    let mut flags = KEYEVENTF_SCANCODE;
                    if *extended {
                        flags |= KEYEVENTF_EXTENDEDKEY;
                    }
                    if !*pressed {
                        flags |= KEYEVENTF_KEYUP;
                    }
                    Self::send(&[INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0),
                                wScan: *scancode,
                                dwFlags: flags,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    }])
                }
                InputCommand::Text { text } => {
                    if text.is_empty() || text.len() > MAX_TEXT_INPUT_BYTES {
                        return Err("Texto de entrada fuera de límite".into());
                    }
                    let mut events = Vec::with_capacity(text.len() * 2);
                    for unit in text.encode_utf16() {
                        events.push(INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(0),
                                    wScan: unit,
                                    dwFlags: KEYEVENTF_UNICODE,
                                    time: 0,
                                    dwExtraInfo: 0,
                                },
                            },
                        });
                        events.push(INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(0),
                                    wScan: unit,
                                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                                    time: 0,
                                    dwExtraInfo: 0,
                                },
                            },
                        });
                    }
                    Self::send(&events)
                }
            }
        }
    }

    pub struct WindowsClipboard;
    impl Clipboard for WindowsClipboard {
        fn read_text(&mut self) -> Result<Option<String>, String> {
            unsafe {
                if OpenClipboard(None).is_err() {
                    return Ok(None);
                }
                let result = (|| -> Result<Option<String>, String> {
                    let Ok(handle) = GetClipboardData(CF_UNICODETEXT) else {
                        return Ok(None);
                    };
                    if handle.is_invalid() {
                        return Ok(None);
                    }
                    let hmem = HGLOBAL(handle.0);
                    let ptr = GlobalLock(hmem) as *const u16;
                    if ptr.is_null() {
                        return Ok(None);
                    }
                    let max_units = MAX_CLIPBOARD_BYTES / 2 + 1;
                    let mut len = 0usize;
                    while len < max_units && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let text = if len >= max_units {
                        let _ = GlobalUnlock(hmem);
                        return Err("Portapapeles supera el límite de 64 KiB".into());
                    } else {
                        let slice = std::slice::from_raw_parts(ptr, len);
                        let s = String::from_utf16_lossy(slice);
                        let _ = GlobalUnlock(hmem);
                        s
                    };
                    if text.len() > MAX_CLIPBOARD_BYTES {
                        return Err("Portapapeles supera el límite de 64 KiB".into());
                    }
                    Ok(Some(text))
                })();
                let _ = CloseClipboard();
                result
            }
        }

        fn write_text(&mut self, text: &str) -> Result<(), String> {
            if text.len() > MAX_CLIPBOARD_BYTES {
                return Err("Portapapeles supera el límite de 64 KiB".into());
            }
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_len = wide.len() * 2;
            unsafe {
                OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
                let res = (|| -> Result<(), String> {
                    EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
                    let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
                        .map_err(|e| format!("GlobalAlloc: {e}"))?;
                    let ptr = GlobalLock(hmem) as *mut u16;
                    if ptr.is_null() {
                        let _ = GlobalFree(Some(hmem));
                        return Err("GlobalLock devolvió nulo".into());
                    }
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(hmem);
                    if let Err(e) =
                        SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0 as *mut c_void)))
                    {
                        // Free only when ownership did NOT transfer to the system.
                        let _ = GlobalFree(Some(hmem));
                        return Err(format!("SetClipboardData: {e}"));
                    }
                    Ok(())
                })();
                let _ = CloseClipboard();
                res
            }
        }
    }
}

#[cfg(windows)]
pub use win::{WindowsClipboard, WindowsInputInjector};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_normalized_monitor_coords_across_secondary_displays() {
        // Primary 1920x1080 at (0,0), secondary 1920x1080 at (1920,0). Total virtual: 3840x1080.
        let (x0, y0) =
            map_norm_to_virtual_desktop(0, 0, 1920, 0, 1920, 1080, 0, 0, 3840, 1080).unwrap();
        let (x1, y1) =
            map_norm_to_virtual_desktop(65535, 65535, 1920, 0, 1920, 1080, 0, 0, 3840, 1080)
                .unwrap();
        assert!((32760..=32790).contains(&x0));
        assert_eq!(y0, 0);
        assert_eq!(x1, 65535);
        assert_eq!(y1, 65535);
        assert!(map_norm_to_virtual_desktop(0, 0, 0, 0, 0, 1080, 0, 0, 1920, 1080).is_err());
    }
}
