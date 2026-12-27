// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use codedesk_infra_net::{ConsentPoll, IncomingRequest};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct HostGuard {
    pub stopped: Arc<AtomicBool>,
    #[cfg(windows)]
    native: native::Guard,
    synthetic: Option<bool>,
    pending_consent: bool,
    #[cfg(windows)]
    pending_rx: Option<std::sync::mpsc::Receiver<bool>>,
}
fn path_kind_str(kind: codedesk_infra_net::PathKind) -> &'static str {
    match kind {
        codedesk_infra_net::PathKind::Direct => "direct",
        codedesk_infra_net::PathKind::Relay => "relay",
        codedesk_infra_net::PathKind::Custom => "custom",
        codedesk_infra_net::PathKind::Unknown => "unknown",
    }
}

fn format_route(request: &IncomingRequest) -> String {
    match (request.path_kind, request.remote_ip.as_deref()) {
        (codedesk_infra_net::PathKind::Direct, Some(ip)) => format!("Directa · IP: {ip}"),
        (codedesk_infra_net::PathKind::Relay, _) => "Vía relay cifrado (IP no directa)".into(),
        (_, Some(ip)) => format!("IP: {ip}"),
        _ => "Ruta no determinada".into(),
    }
}

fn format_peer_details(request: &IncomingRequest) -> String {
    let mut parts = Vec::new();
    if !request.peer_info.name.is_empty() {
        parts.push(request.peer_info.name.clone());
    }
    if !request.peer_info.device_id.is_empty() {
        let id = &request.peer_info.device_id;
        parts.push(format!("ID {} {} {}", &id[..3], &id[3..6], &id[6..]));
    }
    if !request.peer_info.os.is_empty() {
        parts.push(format!("SO: {}", request.peer_info.os));
    }
    if parts.is_empty() {
        "Sin metadatos adicionales reportados".into()
    } else {
        parts.join(" · ")
    }
}

fn emit_pending(request: &IncomingRequest) {
    let p = request.permissions;
    crate::host_presence::event(serde_json::json!({
        "event": "consent-pending",
        "peerId": request.peer_id,
        "remoteIp": request.remote_ip,
        "pathKind": path_kind_str(request.path_kind),
        "peerName": (!request.peer_info.name.is_empty()).then_some(&request.peer_info.name),
        "peerOs": (!request.peer_info.os.is_empty()).then_some(&request.peer_info.os),
        "peerDeviceId": (!request.peer_info.device_id.is_empty()).then_some(&request.peer_info.device_id),
        "permissions": {
            "screen": p.screen,
            "input": p.input,
            "clipboard": p.clipboard,
            "files": p.files,
            "audio": p.audio,
        },
    }));
}
impl codedesk_infra_net::ConsentHandler for HostGuard {
    fn approve(&mut self, request: &IncomingRequest) -> Result<bool, String> {
        emit_pending(request);
        self.pending_consent = true;
        HostGuard::approve(self, request)
    }
    fn start_request(&mut self, request: &IncomingRequest) -> Result<Option<bool>, String> {
        if self.stopped.load(Ordering::Acquire) {
            return Ok(Some(false));
        }
        emit_pending(request);
        self.pending_consent = true;
        #[cfg(windows)]
        {
            self.pending_rx = Some(self.native.begin_request(request, self.synthetic)?);
            Ok(None)
        }
        #[cfg(not(windows))]
        {
            if let Some(accept) = self.synthetic {
                return Ok(Some(accept));
            }
            Err("El consentimiento visible requiere Windows".into())
        }
    }
    fn poll_request(&mut self) -> Result<ConsentPoll, String> {
        #[cfg(windows)]
        {
            let Some(rx) = self.pending_rx.as_ref() else {
                return Ok(ConsentPoll::Decided(false));
            };
            match rx.try_recv() {
                Ok(decision) => {
                    self.pending_rx = None;
                    if decision {
                        self.pending_consent = false;
                    }
                    Ok(ConsentPoll::Decided(decision))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => Ok(ConsentPoll::Pending),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending_rx = None;
                    Ok(ConsentPoll::Decided(false))
                }
            }
        }
        #[cfg(not(windows))]
        {
            Ok(ConsentPoll::Decided(false))
        }
    }
    fn rejected(&mut self) {
        #[cfg(windows)]
        {
            self.pending_rx = None;
        }
        if self.pending_consent {
            self.pending_consent = false;
            crate::host_presence::event(serde_json::json!({"event": "consent-rejected"}));
        }
        #[cfg(windows)]
        self.native.reset();
    }
    fn resumed(&mut self, request: &IncomingRequest) {
        self.pending_consent = false;
        crate::host_presence::event(serde_json::json!({
            "event": "reconnected",
            "peerId": request.peer_id,
        }));
        #[cfg(windows)]
        self.native.set_active(request);
    }
}

impl HostGuard {
    pub fn set_reconnecting(&self, peer_id: &str, grace_seconds: u64) {
        crate::host_presence::event(serde_json::json!({
            "event": "reconnecting",
            "peerId": peer_id,
            "graceSeconds": grace_seconds,
        }));
        #[cfg(windows)]
        self.native.set_reconnecting(peer_id, grace_seconds);
    }
    pub fn new(synthetic: Option<bool>) -> Result<Self, String> {
        let stopped = Arc::new(AtomicBool::new(false));
        Ok(Self {
            #[cfg(windows)]
            native: native::Guard::new(stopped.clone())?,
            stopped,
            synthetic,
            pending_consent: false,
            #[cfg(windows)]
            pending_rx: None,
        })
    }
    pub fn approve(&mut self, request: &IncomingRequest) -> Result<bool, String> {
        if self.stopped.load(Ordering::Acquire) {
            return Ok(false);
        }
        #[cfg(windows)]
        {
            self.native.approve(request, self.synthetic)
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            if let Some(accept) = self.synthetic {
                return Ok(accept);
            }
            Err("El consentimiento visible requiere Windows".into())
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    use windows::Win32::{Graphics::Gdi::COLOR_WINDOW, UI::Input::KeyboardAndMouse::SetFocus};
    use windows::{
        Win32::{
            Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
        },
        core::{PCWSTR, w},
    };

    enum Command {
        Request(IncomingRequest, mpsc::SyncSender<bool>, Option<bool>),
        #[cfg(test)]
        Inspect(mpsc::SyncSender<(bool, bool, bool)>),
        #[cfg(test)]
        Click(usize),
        #[cfg(test)]
        Expire,
        Shutdown,
        Reset,
        Reconnecting(String, u64),
        Resumed(IncomingRequest),
    }
    struct State {
        rx: mpsc::Receiver<Command>,
        stopped: Arc<AtomicBool>,
        pending: Option<(mpsc::SyncSender<bool>, Instant)>,
        active_text: String,
        active: bool,
        label: HWND,
        accept: HWND,
        reject: HWND,
        stop: HWND,
    }
    pub struct Guard {
        tx: mpsc::Sender<Command>,
        worker: Option<thread::JoinHandle<()>>,
    }
    impl Guard {
        pub fn reset(&self) {
            let _ = self.tx.send(Command::Reset);
        }
        pub fn set_reconnecting(&self, peer_id: &str, grace_seconds: u64) {
            let _ = self
                .tx
                .send(Command::Reconnecting(peer_id.to_owned(), grace_seconds));
        }
        pub fn set_active(&self, request: &IncomingRequest) {
            let _ = self.tx.send(Command::Resumed(request.clone()));
        }
        pub fn new(stopped: Arc<AtomicBool>) -> Result<Self, String> {
            let (tx, rx) = mpsc::channel();
            let (ready, initialized) = mpsc::sync_channel(1);
            let worker = thread::Builder::new()
                .name("codedesk-host-indicator".into())
                .spawn(move || {
                    if let Err(err) = unsafe { run(rx, stopped.clone(), &ready) } {
                        stopped.store(true, Ordering::Release);
                        let _ = ready.send(Err(err));
                    }
                })
                .map_err(|e| e.to_string())?;
            match initialized.recv_timeout(Duration::from_secs(5)) {
                Ok(Err(err)) => {
                    let _ = worker.join();
                    return Err(err);
                }
                Ok(Ok(())) => {}
                Err(_) => {
                    let _ = tx.send(Command::Shutdown);
                    return Err("No se pudo abrir el indicador".into());
                }
            }
            Ok(Self {
                tx,
                worker: Some(worker),
            })
        }
        pub fn begin_request(
            &self,
            request: &IncomingRequest,
            automatic: Option<bool>,
        ) -> Result<mpsc::Receiver<bool>, String> {
            let (tx, rx) = mpsc::sync_channel(1);
            self.tx
                .send(Command::Request(request.clone(), tx, automatic))
                .map_err(|_| "Indicador cerrado")?;
            Ok(rx)
        }
        pub fn approve(
            &self,
            request: &IncomingRequest,
            automatic: Option<bool>,
        ) -> Result<bool, String> {
            let rx = self.begin_request(request, automatic)?;
            Ok(rx.recv_timeout(Duration::from_secs(65)).unwrap_or(false))
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.tx.send(Command::Shutdown);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    unsafe fn text(hwnd: HWND, s: &str) {
        let text = wide(s);
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr()));
        }
    }
    unsafe fn finish(hwnd: HWND, state: &mut State, accept: bool) {
        if let Some((reply, deadline)) = state.pending.take() {
            let accept = accept
                && Instant::now() < deadline
                && unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
            // Keep a visible, topmost indicator before authorizing the network session.
            unsafe {
                let _ = ShowWindow(state.accept, SW_HIDE);
                let _ = ShowWindow(state.reject, SW_HIDE);
                if accept {
                    state.active = true;
                    text(state.label, &state.active_text);
                    let _ = ShowWindow(state.stop, SW_SHOW);
                } else {
                    text(state.label, "Solicitud rechazada. Esperando otra conexión.");
                }
            }
            let _ = reply.send(accept);
        }
    }
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            // Window APIs synchronously re-enter the procedure for paint/focus/destroy messages.
            // Do not borrow State for those messages while a command holds its mutable borrow.
            if msg == WM_DESTROY {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            if !matches!(msg, WM_TIMER | WM_COMMAND | WM_CLOSE) {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
            if !ptr.is_null() {
                let state = &mut *ptr;
                match msg {
                    WM_TIMER => {
                        if state.active
                            && (!IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool())
                        {
                            state.stopped.store(true, Ordering::Release);
                            let _ = DestroyWindow(hwnd);
                            return LRESULT(0);
                        }
                        while let Ok(command) = state.rx.try_recv() {
                            match command {
                                #[cfg(test)]
                                Command::Expire => {
                                    if let Some((_, deadline)) = state.pending.as_mut() {
                                        *deadline = Instant::now() - Duration::from_secs(1);
                                    }
                                }
                                Command::Reset => {
                                    finish(hwnd, state, false);
                                    state.active = false;
                                    let _ = ShowWindow(state.stop, SW_HIDE);
                                    text(
                                        state.label,
                                        "Recepción activa. Esperando otra conexión con consentimiento.",
                                    );
                                }
                                Command::Reconnecting(peer_id, grace_seconds) => {
                                    finish(hwnd, state, false);
                                    state.active = true;
                                    let _ = ShowWindow(state.accept, SW_HIDE);
                                    let _ = ShowWindow(state.reject, SW_HIDE);
                                    let _ = ShowWindow(state.stop, SW_SHOW);
                                    text(
                                        state.label,
                                        &format!(
                                            "CONEXIÓN INTERRUMPIDA — reconectando\r\nIdentidad: {peer_id}\r\n\r\nSolo este peer puede reanudar durante {grace_seconds} s.\r\nPulsa Terminar sesión o cierra esta ventana para revocar el acceso."
                                        ),
                                    );
                                }
                                Command::Resumed(request) => {
                                    finish(hwnd, state, false);
                                    let p = request.permissions;
                                    let permissions = [
                                        (p.screen, "Ver pantalla"),
                                        (p.input, "Controlar mouse y teclado"),
                                        (p.clipboard, "Portapapeles"),
                                        (p.files, "Transferir archivos"),
                                        (p.audio, "Audio del sistema"),
                                    ]
                                    .into_iter()
                                    .filter_map(|(yes, label)| yes.then_some(label))
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                    state.active_text = format!(
                                        "SESIÓN REMOTA ACTIVA (reconectada)\r\nIdentidad: {}\r\n\r\nPermisos: {permissions}\r\n\r\nTerminar sesión o cerrar esta ventana corta el acceso remoto.",
                                        request.peer_id
                                    );
                                    state.active = true;
                                    let _ = ShowWindow(state.accept, SW_HIDE);
                                    let _ = ShowWindow(state.reject, SW_HIDE);
                                    let _ = ShowWindow(state.stop, SW_SHOW);
                                    text(state.label, &state.active_text);
                                }
                                Command::Shutdown => {
                                    let _ = DestroyWindow(hwnd);
                                    return LRESULT(0);
                                }
                                Command::Request(request, reply, automatic) => {
                                    finish(hwnd, state, false);
                                    let p = request.permissions;
                                    let permissions = [
                                        (p.screen, "Ver pantalla"),
                                        (p.input, "Controlar mouse y teclado"),
                                        (p.clipboard, "Portapapeles"),
                                        (p.files, "Transferir archivos"),
                                        (p.audio, "Audio del sistema"),
                                    ]
                                    .into_iter()
                                    .filter_map(|(yes, label)| yes.then_some(label))
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                    let route = format_route(&request);
                                    let peer_details = format_peer_details(&request);
                                    text(
                                        state.label,
                                        &format!(
                                            "Solicitud entrante autenticada\r\nEquipo (reportado): {peer_details}\r\nConexión: {route}\r\nIdentidad verificada (Ed25519): {}\r\n\r\nPermisos: {permissions}\r\n\r\nAcepta solo si esperabas esta conexión. Al aceptar, esta ventana indica que la sesión está activa.",
                                            request.peer_id
                                        ),
                                    );
                                    state.active_text = format!(
                                        "SESIÓN REMOTA ACTIVA\r\nEquipo (reportado): {peer_details}\r\nConexión: {route}\r\nIdentidad verificada (Ed25519): {}\r\n\r\nPermisos: {permissions}\r\n\r\nTerminar sesión o cerrar esta ventana corta el acceso remoto.",
                                        request.peer_id
                                    );
                                    state.active = false;
                                    state.pending =
                                        Some((reply, Instant::now() + Duration::from_secs(60)));
                                    let _ = ShowWindow(state.accept, SW_SHOW);
                                    let _ = ShowWindow(state.reject, SW_SHOW);
                                    let _ = ShowWindow(state.stop, SW_HIDE);
                                    let _ = ShowWindow(hwnd, SW_RESTORE);
                                    let _ = SetForegroundWindow(hwnd);
                                    let _ = SetFocus(Some(state.reject));
                                    if let Some(accept) = automatic {
                                        finish(hwnd, state, accept);
                                    }
                                }
                                #[cfg(test)]
                                Command::Inspect(reply) => {
                                    let _ = reply.send((
                                        IsWindowVisible(hwnd).as_bool(),
                                        IsWindowVisible(state.accept).as_bool(),
                                        IsWindowVisible(state.stop).as_bool(),
                                    ));
                                }
                                #[cfg(test)]
                                Command::Click(id) => match id {
                                    101 => finish(hwnd, state, true),
                                    102 => finish(hwnd, state, false),
                                    103 => {
                                        state.stopped.store(true, Ordering::Release);
                                        let _ = DestroyWindow(hwnd);
                                        return LRESULT(0);
                                    }
                                    _ => {}
                                },
                            }
                        }
                        if state
                            .pending
                            .as_ref()
                            .is_some_and(|(_, end)| Instant::now() >= *end)
                        {
                            finish(hwnd, state, false);
                        }
                        return LRESULT(0);
                    }
                    WM_COMMAND => {
                        match wp.0 & 0xffff {
                            101 => {
                                finish(hwnd, state, true);
                                text(state.accept, "Aceptar");
                            }
                            102 | 2 => finish(hwnd, state, false),
                            103 => {
                                state.stopped.store(true, Ordering::Release);
                                let _ = DestroyWindow(hwnd);
                            }
                            _ => {}
                        }
                        return LRESULT(0);
                    }
                    WM_CLOSE => {
                        finish(hwnd, state, false);
                        state.stopped.store(true, Ordering::Release);
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                    WM_DESTROY => {
                        PostQuitMessage(0);
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
    unsafe fn run(
        rx: mpsc::Receiver<Command>,
        stopped: Arc<AtomicBool>,
        ready: &mpsc::SyncSender<Result<(), String>>,
    ) -> Result<(), String> {
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = w!("CodeDeskHostConsent");
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?,
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
                    (COLOR_WINDOW.0 + 1) as *mut _,
                ),
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                class,
                w!("CodeDesk · recepción y sesión remota"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                640,
                360,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let label = CreateWindowExW(Default::default(), w!("STATIC"), w!("Recepción activa. Cada conexión requiere Aceptar.\r\nCerrar esta ventana detiene el host."),
                WS_CHILD | WS_VISIBLE, 18, 18, 590, 230, Some(hwnd), None, Some(instance.into()), None).map_err(|e| e.to_string())?;
            let button = |title: PCWSTR, x, id| {
                CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    title,
                    WS_CHILD | WS_TABSTOP,
                    x,
                    265,
                    170,
                    32,
                    Some(hwnd),
                    Some(HMENU(id as *mut _)),
                    Some(instance.into()),
                    None,
                )
            };
            let accept = button(w!("Aceptar"), 400, 101).map_err(|e| e.to_string())?;
            let reject = button(w!("Rechazar"), 210, 102).map_err(|e| e.to_string())?;
            let stop = button(w!("Terminar sesión"), 400, 103).map_err(|e| e.to_string())?;
            let mut state = Box::new(State {
                rx,
                stopped: stopped.clone(),
                pending: None,
                active_text: String::new(),
                active: false,
                label,
                accept,
                reject,
                stop,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state as *mut State) as isize);
            if SetTimer(Some(hwnd), 1, 50, None) == 0 {
                let _ = DestroyWindow(hwnd);
                return Err("No se pudo iniciar el indicador".into());
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ready.send(Ok(()));
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                if !IsDialogMessageW(hwnd, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            stopped.store(true, Ordering::Release);
            finish(hwnd, &mut state, false);
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn inspect(guard: &Guard) -> (bool, bool, bool) {
            let (tx, rx) = mpsc::sync_channel(1);
            guard.tx.send(Command::Inspect(tx)).unwrap();
            rx.recv_timeout(Duration::from_secs(2)).unwrap()
        }
        #[test]
        #[ignore = "Requires an interactive Windows desktop; exercises only the native consent UI, no capture/input/audio"]
        fn native_consent_indicator_reject_accept_and_stop() {
            let stopped = Arc::new(AtomicBool::new(false));
            let guard = Guard::new(stopped.clone()).unwrap();
            assert_eq!(inspect(&guard), (true, false, false));
            let request = IncomingRequest {
                peer_id: "1".repeat(64),
                permissions: codedesk_domain::Permissions::CONTROL,
                remote_ip: Some("192.168.1.42".into()),
                path_kind: codedesk_infra_net::PathKind::Direct,
                peer_info: codedesk_infra_net::WirePeerInfo {
                    name: "PC Oficina".into(),
                    os: "Windows".into(),
                    device_id: "731204556".into(),
                },
            };
            let (tx, rx) = mpsc::sync_channel(1);
            guard
                .tx
                .send(Command::Request(request.clone(), tx, None))
                .unwrap();
            thread::sleep(Duration::from_millis(100));
            assert_eq!(inspect(&guard), (true, true, false));
            assert!(
                rx.try_recv().is_err(),
                "a pending window never grants access"
            );
            guard.tx.send(Command::Click(102)).unwrap();
            assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
            assert_eq!(inspect(&guard), (true, false, false));
            let (tx, rx) = mpsc::sync_channel(1);
            guard
                .tx
                .send(Command::Request(request.clone(), tx, None))
                .unwrap();
            guard.tx.send(Command::Expire).unwrap();
            assert!(
                !rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                "expired requests deny access"
            );
            assert!(guard.approve(&request, Some(true)).unwrap());
            assert_eq!(inspect(&guard), (true, false, true));
            guard.tx.send(Command::Click(103)).unwrap();
            thread::sleep(Duration::from_millis(150));
            assert!(stopped.load(Ordering::Acquire));
        }
    }
}
