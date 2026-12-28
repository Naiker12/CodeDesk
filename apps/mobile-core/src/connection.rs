// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::{MobileCoreError, normalize_connection_target};
use codedesk_domain::Permissions;
use codedesk_infra_net::{NetConfig, ViewerConnectControl, ViewerSession, WirePeerInfo};
use codedesk_protocol::WireCodec;
use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionPhase {
    Resolving,
    Connecting,
    WaitingForConsent,
    Connected,
    Failed,
    Cancelled,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionFailure {
    NotFound,
    Authentication,
    Rejected,
    Timeout,
    Network,
    Internal,
}

#[derive(Clone, uniffi::Record)]
pub struct ConnectionSnapshot {
    pub phase: ConnectionPhase,
    pub failure: Option<ConnectionFailure>,
    pub peer_id: String,
    pub input_granted: bool,
}

// Deliberately not Debug: contains the OTP and device secret.
#[derive(uniffi::Record)]
pub struct ConnectRequest {
    pub device_id: String,
    pub rendezvous_url: String,
    pub password: String,
    pub control: bool,
    pub use_relay: bool,
    pub device_name: String,
    pub os_version: String,
    pub secret_key: Vec<u8>,
}

struct Shared {
    control: ViewerConnectControl,
    snapshot: Mutex<ConnectionSnapshot>,
}

impl Shared {
    fn phase(&self, phase: ConnectionPhase) {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .phase = phase;
    }
    fn cancelled(&self) -> bool {
        self.control.cancelled.load(Ordering::Acquire)
    }
}

#[derive(uniffi::Object)]
pub struct MobileConnection {
    shared: Arc<Shared>,
}

#[uniffi::export]
impl MobileConnection {
    pub fn snapshot(&self) -> ConnectionSnapshot {
        let mut snapshot = self
            .shared
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if snapshot.phase == ConnectionPhase::Connecting
            && self.shared.control.consent_pending.load(Ordering::Acquire)
        {
            snapshot.phase = ConnectionPhase::WaitingForConsent;
        }
        snapshot
    }

    /// Never waits for a network mutex; also cancels the handshake before consent.
    pub fn cancel(&self) {
        self.shared.control.cancelled.store(true, Ordering::Release);
    }
}

impl Drop for MobileConnection {
    fn drop(&mut self) {
        self.shared.control.cancelled.store(true, Ordering::Release);
    }
}

#[uniffi::export]
pub fn start_connection(
    mut request: ConnectRequest,
) -> Result<Arc<MobileConnection>, MobileCoreError> {
    let target =
        normalize_connection_target(request.device_id.clone(), request.rendezvous_url.clone())?;
    let password = codedesk_infra_crypto::normalize_otp(&request.password).map_err(|message| {
        MobileCoreError::InvalidRequest {
            message: message.into(),
        }
    })?;
    request.password.clear();
    let secret_key: [u8; 32] =
        request
            .secret_key
            .as_slice()
            .try_into()
            .map_err(|_| MobileCoreError::InvalidRequest {
                message: "Identidad del dispositivo inválida".into(),
            })?;
    request.secret_key.fill(0);
    let config = NetConfig {
        use_relay: request.use_relay,
        secret_key: Some(secret_key),
        codecs: vec![WireCodec::H264Hardware, WireCodec::H264Software],
        max_width: 1920,
        max_height: 1080,
        max_fps: 30,
        bitrate_kbps: 4000,
        permissions: if request.control {
            Permissions::CONTROL
        } else {
            Permissions::VIEW
        },
        local_peer_info: WirePeerInfo {
            name: request.device_name,
            os: request.os_version,
            device_id: String::new(),
        },
    };
    config
        .validate()
        .map_err(|message| MobileCoreError::InvalidRequest { message })?;
    let shared = Arc::new(Shared {
        control: ViewerConnectControl::default(),
        snapshot: Mutex::new(ConnectionSnapshot {
            phase: ConnectionPhase::Resolving,
            failure: None,
            peer_id: String::new(),
            input_granted: false,
        }),
    });
    let worker = shared.clone();
    std::thread::Builder::new()
        .name("codedesk-connect".into())
        .spawn(move || {
            // Lookup has its own 6-second transport timeout; cancellation is checked
            // before dialing so a cancelled lookup cannot leave a prompt on the PC.
            let result = codedesk_infra_net::rendezvous::lookup_id(
                &target.rendezvous_url,
                &target.device_id,
            )
            .and_then(|ticket| run_session(&worker, &ticket, &password, &config));
            if worker.cancelled() {
                worker.phase(ConnectionPhase::Cancelled);
            } else if let Err(error) = result {
                let mut snapshot = worker.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                snapshot.phase = ConnectionPhase::Failed;
                snapshot.failure = Some(classify_error(&error));
            }
        })
        .map_err(|_| MobileCoreError::InvalidRequest {
            message: "No se pudo iniciar la conexión".into(),
        })?;
    Ok(Arc::new(MobileConnection { shared }))
}

fn run_session(
    shared: &Shared,
    ticket: &str,
    password: &str,
    config: &NetConfig,
) -> Result<(), String> {
    if shared.cancelled() {
        return Ok(());
    }
    shared.phase(ConnectionPhase::Connecting);
    let mut session = ViewerSession::connect_with_control(
        ticket,
        password,
        config,
        Duration::from_secs(15),
        None,
        &shared.control,
    )?;
    if shared.cancelled() {
        session.close();
        return Ok(());
    }
    {
        let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        snapshot.phase = ConnectionPhase::Connected;
        snapshot.peer_id = session.negotiated.peer_id.clone();
        snapshot.input_granted = session.negotiated.granted_perms.input;
    }
    // Phase 1 keeps the authenticated connection alive. Drain video so the PC's
    // bounded queue cannot stall while MediaCodec is implemented in phase 2.
    while !shared.cancelled() && !session.is_closed() {
        let _ = session.recv_video(Duration::from_millis(100))?;
    }
    session.close();
    shared.phase(if shared.cancelled() {
        ConnectionPhase::Cancelled
    } else {
        ConnectionPhase::Closed
    });
    Ok(())
}

fn classify_error(error: &str) -> ConnectionFailure {
    let error = error.to_lowercase();
    if error.contains("no se encontró") || error.contains("(404)") {
        ConnectionFailure::NotFound
    } else if error.contains("pake") || error.contains("autenticación") || error.contains("(6)") {
        ConnectionFailure::Authentication
    } else if error.contains("rechaz")
        || error.contains("consentimiento") && !error.contains("timeout")
    {
        ConnectionFailure::Rejected
    } else if error.contains("timeout") || error.contains("tiempo de espera") {
        ConnectionFailure::Timeout
    } else {
        ConnectionFailure::Network
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> NetConfig {
        NetConfig {
            use_relay: false,
            secret_key: None,
            codecs: vec![WireCodec::H264Software],
            max_width: 1920,
            max_height: 1080,
            max_fps: 30,
            bitrate_kbps: 4000,
            permissions: Permissions::CONTROL,
            local_peer_info: WirePeerInfo::default(),
        }
    }
    fn shared() -> Shared {
        Shared {
            control: ViewerConnectControl::default(),
            snapshot: Mutex::new(ConnectionSnapshot {
                phase: ConnectionPhase::Connecting,
                failure: None,
                peer_id: String::new(),
                input_granted: false,
            }),
        }
    }

    #[test]
    fn mobile_session_is_connected_only_after_pc_consent_and_disconnects() {
        let mut host = codedesk_infra_net::HostSession::bind(config(), "TEST2345".into()).unwrap();
        let ticket = host.ticket().unwrap();
        let state = Arc::new(shared());
        let worker_state = state.clone();
        let worker =
            std::thread::spawn(move || run_session(&worker_state, &ticket, "TEST2345", &config()));
        let state_for_consent = state.clone();
        let (accepted_tx, accepted_rx) = std::sync::mpsc::channel();
        let host_worker = std::thread::spawn(move || {
            let info = host
                .accept_viewer_with_consent(
                    Some(Duration::from_secs(10)),
                    &mut move |request: &codedesk_infra_net::IncomingRequest| {
                        assert_eq!(
                            state_for_consent.snapshot.lock().unwrap().phase,
                            ConnectionPhase::Connecting
                        );
                        assert!(request.permissions.input);
                        Ok(true)
                    },
                    &std::sync::atomic::AtomicBool::new(false),
                )
                .unwrap();
            accepted_tx.send(info).unwrap();
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while !host.is_closed() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(host.is_closed());
        });
        accepted_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(3);
        while state.snapshot.lock().unwrap().phase != ConnectionPhase::Connected
            && std::time::Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            state.snapshot.lock().unwrap().phase,
            ConnectionPhase::Connected
        );
        state.control.cancelled.store(true, Ordering::Release);
        worker.join().unwrap().unwrap();
        host_worker.join().unwrap();
    }

    fn pending_case(cancel: bool) {
        use codedesk_infra_net::{ConsentHandler, ConsentPoll, HostSession, IncomingRequest};
        use std::sync::{atomic::AtomicBool, mpsc};
        struct Handler {
            decision: mpsc::Receiver<bool>,
            started: mpsc::Sender<()>,
            dismissed: mpsc::Sender<()>,
        }
        impl ConsentHandler for Handler {
            fn approve(&mut self, _: &IncomingRequest) -> Result<bool, String> {
                unreachable!()
            }
            fn start_request(&mut self, _: &IncomingRequest) -> Result<Option<bool>, String> {
                self.started.send(()).unwrap();
                Ok(None)
            }
            fn poll_request(&mut self) -> Result<ConsentPoll, String> {
                Ok(self
                    .decision
                    .try_recv()
                    .map(ConsentPoll::Decided)
                    .unwrap_or(ConsentPoll::Pending))
            }
            fn rejected(&mut self) {
                let _ = self.dismissed.send(());
            }
        }
        let mut host = HostSession::bind(config(), "TEST2345".into()).unwrap();
        let ticket = host.ticket().unwrap();
        let state = Arc::new(shared());
        let client = MobileConnection {
            shared: state.clone(),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let host_stop = stop.clone();
        let (started_tx, started_rx) = mpsc::channel();
        let (decision_tx, decision_rx) = mpsc::channel();
        let (dismissed_tx, dismissed_rx) = mpsc::channel();
        let host_worker = std::thread::spawn(move || {
            let mut handler = Handler {
                decision: decision_rx,
                started: started_tx,
                dismissed: dismissed_tx,
            };
            assert!(
                host.accept_viewer_with_consent(
                    Some(Duration::from_secs(10)),
                    &mut handler,
                    &host_stop
                )
                .is_err()
            );
        });
        let worker =
            std::thread::spawn(move || run_session(&state, &ticket, "TEST2345", &config()));
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while client.snapshot().phase != ConnectionPhase::WaitingForConsent
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(client.snapshot().phase, ConnectionPhase::WaitingForConsent);
        if cancel {
            client.cancel();
        } else {
            decision_tx.send(false).unwrap();
        }
        let error = worker.join().unwrap().unwrap_err();
        if cancel {
            assert!(error.contains("cancelada"));
        } else {
            assert_eq!(
                classify_error(&error),
                ConnectionFailure::Rejected,
                "{error}"
            );
        }
        dismissed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stop.store(true, Ordering::Release);
        host_worker.join().unwrap();
    }

    #[test]
    fn cancel_during_consent_dismisses_pc_prompt() {
        pending_case(true);
    }

    #[test]
    fn pc_rejection_never_activates_mobile_session() {
        pending_case(false);
    }

    #[test]
    fn ffi_start_resolves_id_and_sends_android_metadata_with_view_only_permissions() {
        use std::io::{Read, Write};
        let mut host = codedesk_infra_net::HostSession::bind(config(), "TEST2345".into()).unwrap();
        let ticket = host.ticket().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let lookup = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0u8; 1];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 4096);
            }
            assert!(
                String::from_utf8(request)
                    .unwrap()
                    .starts_with("GET /v1/lookup/731204556 HTTP/1.1")
            );
            let body = serde_json::json!({"ticket":ticket}).to_string();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let host_worker = std::thread::spawn(move || {
            let info = host
                .accept_viewer_with_consent(
                    Some(Duration::from_secs(10)),
                    &mut |request: &codedesk_infra_net::IncomingRequest| {
                        assert_eq!(request.peer_info.name, "Teléfono de prueba");
                        assert_eq!(request.peer_info.os, "Android 16");
                        assert!(request.peer_info.device_id.is_empty());
                        assert!(!request.permissions.input);
                        Ok(true)
                    },
                    &std::sync::atomic::AtomicBool::new(false),
                )
                .unwrap();
            assert!(!info.granted_perms.input);
            stop_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        });
        let client = start_connection(ConnectRequest {
            device_id: "731 204 556".into(),
            rendezvous_url: server,
            password: "TEST2345".into(),
            control: false,
            use_relay: false,
            device_name: "Teléfono de prueba".into(),
            os_version: "Android 16".into(),
            secret_key: vec![23; 32],
        })
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while client.snapshot().phase != ConnectionPhase::Connected
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(client.snapshot().phase, ConnectionPhase::Connected);
        assert!(!client.snapshot().input_granted);
        assert!(!client.snapshot().peer_id.is_empty());
        client.cancel();
        stop_tx.send(()).unwrap();
        host_worker.join().unwrap();
        lookup.join().unwrap();
    }
}
