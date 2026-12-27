// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Native Win32 floating toolbar anchored inside the remote viewer window.
//! Never enters a webview, never alters captured/rendered video pixels, and works identically
//! across both D3D11 zero-copy hardware and wgpu software rendering paths.

use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    CycleMonitor,
    ToggleInput,
    SendClipboard,
    ToggleCollapse,
    Disconnect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarSnapshot {
    pub status_text: String,
    pub monitor_label: String,
    pub monitor_enabled: bool,
    pub input_label: String,
    pub input_enabled: bool,
    pub clipboard_enabled: bool,
}

/// Computes `(x, y, width, height)` in screen coordinates for the floating toolbar.
pub fn compute_bar_rect(
    origin_x: i32,
    origin_y: i32,
    client_width: u32,
    collapsed: bool,
) -> (i32, i32, i32, i32) {
    if collapsed {
        let w = 116i32;
        let h = 28i32;
        let x = origin_x + (client_width as i32 - w - 12).max(8);
        return (x, origin_y + 8, w, h);
    }
    let avail = (client_width as i32 - 24).max(360);
    let w = 740.min(avail);
    let h = 38;
    let x = origin_x + ((client_width as i32 - w) / 2).max(8);
    (x, origin_y + 10, w, h)
}

#[cfg(windows)]
pub struct SessionBar {
    tx: mpsc::Sender<Command>,
    worker: Option<std::thread::JoinHandle<()>>,
}

#[cfg(not(windows))]
pub struct SessionBar;

#[cfg(windows)]
enum Command {
    Update(BarSnapshot),
    ToggleCollapse,
    #[cfg(test)]
    Inspect(mpsc::SyncSender<(bool, bool)>),
    #[cfg(test)]
    Click(usize),
    Shutdown,
}

impl SessionBar {
    #[cfg(windows)]
    pub fn start(
        owner_hwnd: usize,
        initial: BarSnapshot,
        on_action: impl Fn(BarAction) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("codedesk-session-bar".into())
            .spawn(move || {
                if let Err(err) =
                    unsafe { native::run(owner_hwnd, initial, rx, Box::new(on_action), &ready_tx) }
                {
                    let _ = ready_tx.send(Err(err));
                }
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                tx,
                worker: Some(worker),
            }),
            Ok(Err(err)) => {
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                let _ = tx.send(Command::Shutdown);
                Err("No se pudo abrir la barra flotante".into())
            }
        }
    }

    #[cfg(not(windows))]
    pub fn start(
        _owner_hwnd: usize,
        _initial: BarSnapshot,
        _on_action: impl Fn(BarAction) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Err("La barra flotante nativa requiere Windows".into())
    }

    pub fn update(&self, snapshot: BarSnapshot) {
        #[cfg(windows)]
        let _ = self.tx.send(Command::Update(snapshot));
        #[cfg(not(windows))]
        let _ = snapshot;
    }

    pub fn toggle_collapse(&self) {
        #[cfg(windows)]
        let _ = self.tx.send(Command::ToggleCollapse);
    }
}

#[cfg(windows)]
impl Drop for SessionBar {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::c_void;
    use windows::{
        Win32::{
            Foundation::*,
            Graphics::Gdi::{ClientToScreen, CreateSolidBrush, DeleteObject, HBRUSH},
            System::LibraryLoader::GetModuleHandleW,
            UI::{Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
        },
        core::{PCWSTR, w},
    };

    const ID_MONITOR: usize = 201;
    const ID_INPUT: usize = 202;
    const ID_CLIPBOARD: usize = 203;
    const ID_COLLAPSE: usize = 204;
    const ID_DISCONNECT: usize = 205;

    struct State {
        owner: HWND,
        rx: mpsc::Receiver<Command>,
        on_action: Box<dyn Fn(BarAction) + Send + Sync>,
        collapsed: bool,
        last_rect: (i32, i32, i32, i32),
        status: HWND,
        monitor_btn: HWND,
        input_btn: HWND,
        clip_btn: HWND,
        collapse_btn: HWND,
        disconnect_btn: HWND,
        bg_brush: HBRUSH,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe fn set_text(hwnd: HWND, s: &str) {
        let buf = wide(s);
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(buf.as_ptr()));
        }
    }

    unsafe fn apply_snapshot(state: &State, snap: &BarSnapshot) {
        unsafe {
            set_text(state.status, &snap.status_text);
            set_text(state.monitor_btn, &snap.monitor_label);
            let _ = EnableWindow(state.monitor_btn, snap.monitor_enabled);
            set_text(state.input_btn, &snap.input_label);
            let _ = EnableWindow(state.input_btn, snap.input_enabled);
            let _ = EnableWindow(state.clip_btn, snap.clipboard_enabled);
        }
    }

    unsafe fn layout_children(hwnd: HWND, state: &mut State, force: bool) {
        unsafe {
            let show = if state.owner.0.is_null() {
                true
            } else {
                IsWindow(Some(state.owner)).as_bool()
                    && IsWindowVisible(state.owner).as_bool()
                    && !IsIconic(state.owner).as_bool()
                    && {
                        let fg = GetForegroundWindow();
                        fg.0.is_null() || fg == state.owner || fg == hwnd
                    }
            };
            if !show {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return;
            }
            let (ox, oy, cw) = if !state.owner.0.is_null() {
                let mut rc = RECT::default();
                let _ = GetClientRect(state.owner, &mut rc);
                let mut pt = POINT { x: 0, y: 0 };
                let _ = ClientToScreen(state.owner, &mut pt);
                (pt.x, pt.y, (rc.right - rc.left).max(360) as u32)
            } else {
                (120, 80, 960)
            };
            let rect = compute_bar_rect(ox, oy, cw, state.collapsed);
            if force || rect != state.last_rect {
                state.last_rect = rect;
                let (x, y, w, h) = rect;
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                if state.collapsed {
                    for child in [
                        state.status,
                        state.monitor_btn,
                        state.input_btn,
                        state.clip_btn,
                        state.disconnect_btn,
                    ] {
                        let _ = ShowWindow(child, SW_HIDE);
                    }
                    set_text(state.collapse_btn, "Barra ▾");
                    let _ = MoveWindow(state.collapse_btn, 4, 3, w - 8, h - 6, true);
                } else {
                    let right_pad = 6;
                    let disconnect_w = 88;
                    let collapse_w = 34;
                    let clip_w = 52;
                    let input_w = 96;
                    let mon_w = 78;
                    let mut rx = w - right_pad;
                    rx -= disconnect_w;
                    let _ = MoveWindow(state.disconnect_btn, rx, 5, disconnect_w, 28, true);
                    rx -= 4 + collapse_w;
                    set_text(state.collapse_btn, "▴");
                    let _ = MoveWindow(state.collapse_btn, rx, 5, collapse_w, 28, true);
                    rx -= 4 + clip_w;
                    let _ = MoveWindow(state.clip_btn, rx, 5, clip_w, 28, true);
                    rx -= 4 + input_w;
                    let _ = MoveWindow(state.input_btn, rx, 5, input_w, 28, true);
                    rx -= 4 + mon_w;
                    let _ = MoveWindow(state.monitor_btn, rx, 5, mon_w, 28, true);
                    let status_w = (rx - 14).max(80);
                    let _ = MoveWindow(state.status, 10, 9, status_w, 20, true);
                    for child in [
                        state.status,
                        state.monitor_btn,
                        state.input_btn,
                        state.clip_btn,
                        state.collapse_btn,
                        state.disconnect_btn,
                    ] {
                        let _ = ShowWindow(child, SW_SHOW);
                    }
                }
            } else {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_DESTROY {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
            if !ptr.is_null() {
                let state = &mut *ptr;
                match msg {
                    WM_CTLCOLORSTATIC => {
                        let hdc = windows::Win32::Graphics::Gdi::HDC(wp.0 as *mut c_void);
                        let _ =
                            windows::Win32::Graphics::Gdi::SetTextColor(hdc, COLORREF(0x00F4F8F4));
                        let _ = windows::Win32::Graphics::Gdi::SetBkMode(
                            hdc,
                            windows::Win32::Graphics::Gdi::TRANSPARENT,
                        );
                        return LRESULT(state.bg_brush.0 as isize);
                    }
                    WM_TIMER => {
                        while let Ok(cmd) = state.rx.try_recv() {
                            match cmd {
                                Command::Update(snap) => apply_snapshot(state, &snap),
                                Command::ToggleCollapse => {
                                    state.collapsed = !state.collapsed;
                                    layout_children(hwnd, state, true);
                                    (state.on_action)(BarAction::ToggleCollapse);
                                }
                                #[cfg(test)]
                                Command::Inspect(reply) => {
                                    let _ = reply
                                        .send((IsWindowVisible(hwnd).as_bool(), state.collapsed));
                                }
                                #[cfg(test)]
                                Command::Click(id) => match id {
                                    ID_MONITOR => (state.on_action)(BarAction::CycleMonitor),
                                    ID_INPUT => (state.on_action)(BarAction::ToggleInput),
                                    ID_CLIPBOARD => (state.on_action)(BarAction::SendClipboard),
                                    ID_COLLAPSE => {
                                        state.collapsed = !state.collapsed;
                                        layout_children(hwnd, state, true);
                                        (state.on_action)(BarAction::ToggleCollapse);
                                    }
                                    ID_DISCONNECT => (state.on_action)(BarAction::Disconnect),
                                    _ => {}
                                },
                                Command::Shutdown => {
                                    let _ = DestroyWindow(hwnd);
                                    return LRESULT(0);
                                }
                            }
                        }
                        layout_children(hwnd, state, false);
                        return LRESULT(0);
                    }
                    WM_COMMAND => {
                        match wp.0 & 0xffff {
                            ID_MONITOR => (state.on_action)(BarAction::CycleMonitor),
                            ID_INPUT => (state.on_action)(BarAction::ToggleInput),
                            ID_CLIPBOARD => (state.on_action)(BarAction::SendClipboard),
                            ID_COLLAPSE => {
                                state.collapsed = !state.collapsed;
                                layout_children(hwnd, state, true);
                                (state.on_action)(BarAction::ToggleCollapse);
                            }
                            ID_DISCONNECT => (state.on_action)(BarAction::Disconnect),
                            _ => {}
                        }
                        return LRESULT(0);
                    }
                    WM_CLOSE => {
                        state.collapsed = true;
                        layout_children(hwnd, state, true);
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    pub unsafe fn run(
        owner_hwnd: usize,
        initial: BarSnapshot,
        rx: mpsc::Receiver<Command>,
        on_action: Box<dyn Fn(BarAction) + Send + Sync>,
        ready: &mpsc::SyncSender<Result<(), String>>,
    ) -> Result<(), String> {
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = w!("CodeDeskSessionBar");
            let bg_brush = CreateSolidBrush(COLORREF(0x001D241C));
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?,
                hbrBackground: bg_brush,
                lpszClassName: class,
                ..Default::default()
            });
            let owner = HWND(owner_hwnd as *mut c_void);
            // Never pass a cross-thread HWND as CreateWindowExW owner (avoids synchronous Win32
            // input-queue attachment/deadlocks with the winit event loop thread).
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("CodeDesk · barra de sesión"),
                WS_POPUP | WS_BORDER,
                120,
                80,
                740,
                38,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let status = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Conectando…"),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x0000_000C), // SS_LEFTNOWORDWRAP
                10,
                9,
                260,
                20,
                Some(hwnd),
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let mk_btn = |title: PCWSTR, id: usize| {
                CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    title,
                    WS_CHILD | WS_VISIBLE,
                    0,
                    5,
                    80,
                    28,
                    Some(hwnd),
                    Some(HMENU(id as *mut c_void)),
                    Some(instance.into()),
                    None,
                )
            };
            let monitor_btn = mk_btn(w!("Mon 1"), ID_MONITOR).map_err(|e| e.to_string())?;
            let input_btn = mk_btn(w!("Solo ver"), ID_INPUT).map_err(|e| e.to_string())?;
            let clip_btn = mk_btn(w!("Clip"), ID_CLIPBOARD).map_err(|e| e.to_string())?;
            let collapse_btn = mk_btn(w!("▴"), ID_COLLAPSE).map_err(|e| e.to_string())?;
            let disconnect_btn =
                mk_btn(w!("Desconectar"), ID_DISCONNECT).map_err(|e| e.to_string())?;

            let mut state = Box::new(State {
                owner,
                rx,
                on_action,
                collapsed: false,
                last_rect: (0, 0, 0, 0),
                status,
                monitor_btn,
                input_btn,
                clip_btn,
                collapse_btn,
                disconnect_btn,
                bg_brush,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state as *mut State) as isize);
            apply_snapshot(&state, &initial);
            layout_children(hwnd, &mut state, true);
            if SetTimer(Some(hwnd), 1, 80, None) == 0 {
                let _ = DestroyWindow(hwnd);
                let _ = DeleteObject(bg_brush.into());
                return Err("No se pudo iniciar el temporizador de la barra".into());
            }
            let _ = ready.send(Ok(()));
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let _ = DeleteObject(bg_brush.into());
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        #[ignore = "Requires an interactive Windows desktop; verifies only the floating toolbar controls"]
        fn native_floating_bar_actions_and_collapse() {
            let (tx, rx) = mpsc::channel();
            let bar = SessionBar::start(
                0,
                BarSnapshot {
                    status_text: "1920x1080 · 30 FPS".into(),
                    monitor_label: "Mon 1/2".into(),
                    monitor_enabled: true,
                    input_label: "Input: ON".into(),
                    input_enabled: true,
                    clipboard_enabled: true,
                },
                move |action| {
                    let _ = tx.send(action);
                },
            )
            .unwrap();
            let inspect = || {
                let (itx, irx) = mpsc::sync_channel(1);
                bar.tx.send(Command::Inspect(itx)).unwrap();
                irx.recv_timeout(std::time::Duration::from_secs(2)).unwrap()
            };
            assert_eq!(inspect(), (true, false));
            bar.tx.send(Command::Click(ID_MONITOR)).unwrap();
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
                BarAction::CycleMonitor
            );
            bar.tx.send(Command::Click(ID_COLLAPSE)).unwrap();
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
                BarAction::ToggleCollapse
            );
            assert_eq!(inspect(), (true, true));
            bar.tx.send(Command::Click(ID_DISCONNECT)).unwrap();
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
                BarAction::Disconnect
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_rect_centers_expanded_and_pins_collapsed_pill() {
        let (x, y, w, h) = compute_bar_rect(100, 50, 1200, false);
        assert_eq!(w, 740);
        assert_eq!(h, 38);
        assert_eq!(x, 100 + (1200 - 740) / 2);
        assert_eq!(y, 60);

        let (_, _, nw, _) = compute_bar_rect(0, 0, 500, false);
        assert_eq!(nw, 476);

        let (cx, cy, cw, ch) = compute_bar_rect(100, 50, 1200, true);
        assert_eq!((cx, cy, cw, ch), (100 + 1200 - 116 - 12, 58, 116, 28));
    }
}
