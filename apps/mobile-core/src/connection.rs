// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::{MobileCoreError, normalize_connection_target};
use codedesk_domain::{InputCommand, Permissions, PointerButton};
use codedesk_infra_net::{
    MonitorEvent, NetConfig, PathKind, ViewerConnectControl, ViewerSession, WirePeerInfo,
};
use codedesk_protocol::{KeyframeReason, WireCodec};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const MAX_VIDEO_QUEUE_FRAMES: usize = 16;
const MAX_INPUT_QUEUE: usize = 128;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MobilePointerButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MobileInput {
    PointerMoveNorm {
        x: u16,
        y: u16,
    },
    PointerButton {
        button: MobilePointerButton,
        pressed: bool,
    },
    PointerWheel {
        dx: i16,
        dy: i16,
    },
    Key {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    Text {
        text: String,
    },
}

impl From<MobileInput> for InputCommand {
    fn from(value: MobileInput) -> Self {
        match value {
            MobileInput::PointerMoveNorm { x, y } => Self::PointerMoveNorm { x, y },
            MobileInput::PointerButton { button, pressed } => Self::PointerButton {
                button: match button {
                    MobilePointerButton::Left => PointerButton::Left,
                    MobilePointerButton::Right => PointerButton::Right,
                    MobilePointerButton::Middle => PointerButton::Middle,
                },
                pressed,
            },
            MobileInput::PointerWheel { dx, dy } => Self::PointerWheel { dx, dy },
            MobileInput::Key {
                scancode,
                extended,
                pressed,
            } => Self::Key {
                scancode,
                extended,
                pressed,
            },
            MobileInput::Text { text } => Self::Text { text },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MobileMonitor {
    pub index: u8,
    pub width: u32,
    pub height: u32,
    pub name: String,
}

#[derive(Clone, uniffi::Record)]
pub struct MobileVideoFrame {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub width: u32,
    pub height: u32,
    pub keyframe: bool,
    pub payload: Vec<u8>,
}

#[derive(Clone, uniffi::Record)]
pub struct ConnectionSnapshot {
    pub phase: ConnectionPhase,
    pub failure: Option<ConnectionFailure>,
    pub peer_id: String,
    pub input_granted: bool,
    pub video_width: u32,
    pub video_height: u32,
    pub active_monitor: u8,
    pub monitors: Vec<MobileMonitor>,
    pub frames_received: u64,
    pub bytes_received: u64,
    pub rtt_ms: Option<u32>,
    pub path_kind: String,
}

// Deliberately not Debug: contains the OTP and device secret.
#[derive(uniffi::Record)]
pub struct ConnectRequest {
    pub device_id: String,
    pub rendezvous_url: String,
    pub password: String,
    pub control: bool,
    pub use_relay: bool,
    pub max_width: u32,
    pub max_height: u32,
    pub max_fps: u32,
    pub bitrate_kbps: u32,
    pub device_name: String,
    pub os_version: String,
    pub secret_key: Vec<u8>,
}

enum SessionCommand {
    Input(InputCommand),
    RequestKeyframe(KeyframeReason),
    SwitchMonitor(u8),
}

struct VideoQueue {
    frames: Mutex<VecDeque<MobileVideoFrame>>,
    ready: Condvar,
    closed: AtomicBool,
}

impl VideoQueue {
    fn new() -> Self {
        Self {
            frames: Mutex::new(VecDeque::with_capacity(MAX_VIDEO_QUEUE_FRAMES)),
            ready: Condvar::new(),
            closed: AtomicBool::new(false),
        }
    }

    fn push(&self, frame: MobileVideoFrame) -> bool {
        let mut queue = self.frames.lock().unwrap_or_else(|p| p.into_inner());
        let mut dropped_for_overflow = false;
        if queue.len() >= MAX_VIDEO_QUEUE_FRAMES {
            // Drop stale buffered frames cleanly so live latency stays low; caller requests IDR.
            queue.clear();
            dropped_for_overflow = true;
        }
        queue.push_back(frame);
        self.ready.notify_one();
        dropped_for_overflow
    }

    fn pop_timeout(&self, timeout: Duration) -> Option<MobileVideoFrame> {
        let deadline = Instant::now() + timeout;
        let mut queue = self.frames.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(frame) = queue.pop_front() {
                return Some(frame);
            }
            if self.closed.load(Ordering::Acquire) {
                return None;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (guard, result) = self
                .ready
                .wait_timeout(queue, remaining)
                .unwrap_or_else(|p| p.into_inner());
            queue = guard;
            if result.timed_out() {
                return queue.pop_front();
            }
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.ready.notify_all();
    }
}

struct Shared {
    control: ViewerConnectControl,
    snapshot: Mutex<ConnectionSnapshot>,
    video: VideoQueue,
    cmd_tx: Mutex<Option<mpsc::SyncSender<SessionCommand>>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            control: ViewerConnectControl::default(),
            snapshot: Mutex::new(ConnectionSnapshot {
                phase: ConnectionPhase::Resolving,
                failure: None,
                peer_id: String::new(),
                input_granted: false,
                video_width: 0,
                video_height: 0,
                active_monitor: 0,
                monitors: Vec::new(),
                frames_received: 0,
                bytes_received: 0,
                rtt_ms: None,
                path_kind: "unknown".into(),
            }),
            video: VideoQueue::new(),
            cmd_tx: Mutex::new(None),
        }
    }

    fn phase(&self, phase: ConnectionPhase) {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .phase = phase;
    }

    fn cancelled(&self) -> bool {
        self.control.cancelled.load(Ordering::Acquire)
    }

    fn enqueue(&self, cmd: SessionCommand) {
        if let Some(tx) = self
            .cmd_tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = tx.try_send(cmd);
        }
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

    /// Waits up to `timeout_ms` (clamped to 1..=250 ms) for the next H.264 Annex-B video frame.
    pub fn poll_video_frame(&self, timeout_ms: u32) -> Option<MobileVideoFrame> {
        let clamped = timeout_ms.clamp(1, 250);
        self.shared
            .video
            .pop_timeout(Duration::from_millis(clamped as u64))
    }

    /// Enqueues an input command without blocking the UI thread.
    pub fn send_input(&self, input: MobileInput) {
        self.shared.enqueue(SessionCommand::Input(input.into()));
    }

    /// Requests a fresh H.264 keyframe (e.g., when MediaCodec initializes or resets).
    pub fn request_keyframe(&self) {
        self.shared
            .enqueue(SessionCommand::RequestKeyframe(KeyframeReason::DecodeError));
    }

    /// Requests switching the remote host to the selected monitor index.
    pub fn switch_monitor(&self, index: u8) {
        self.shared.enqueue(SessionCommand::SwitchMonitor(index));
    }

    /// Never waits for a network mutex; also cancels the handshake before consent.
    pub fn cancel(&self) {
        self.shared.control.cancelled.store(true, Ordering::Release);
        self.shared.video.close();
    }
}

impl Drop for MobileConnection {
    fn drop(&mut self) {
        self.shared.control.cancelled.store(true, Ordering::Release);
        self.shared.video.close();
    }
}

#[uniffi::export]
pub fn start_connection(
    mut request: ConnectRequest,
) -> Result<Arc<MobileConnection>, MobileCoreError> {
    let target =
        normalize_connection_target(request.device_id.clone(), request.rendezvous_url.clone())?;
    let password = codedesk_infra_crypto::normalize_otp(&request.password).map_err(|detail| {
        MobileCoreError::InvalidRequest {
            detail: detail.into(),
        }
    })?;
    request.password.clear();
    let secret_key: [u8; 32] =
        request
            .secret_key
            .as_slice()
            .try_into()
            .map_err(|_| MobileCoreError::InvalidRequest {
                detail: "Identidad del dispositivo inválida".into(),
            })?;
    request.secret_key.fill(0);
    let config = NetConfig {
        use_relay: request.use_relay,
        secret_key: Some(secret_key),
        codecs: vec![WireCodec::H264Hardware, WireCodec::H264Software],
        max_width: request.max_width,
        max_height: request.max_height,
        max_fps: request.max_fps,
        bitrate_kbps: request.bitrate_kbps,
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
        .map_err(|detail| MobileCoreError::InvalidRequest { detail })?;
    let shared = Arc::new(Shared::new());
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
            worker.video.close();
            *worker.cmd_tx.lock().unwrap_or_else(|p| p.into_inner()) = None;
            if worker.cancelled() {
                worker.phase(ConnectionPhase::Cancelled);
            } else if let Err(error) = result {
                let mut snapshot = worker.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                snapshot.phase = ConnectionPhase::Failed;
                snapshot.failure = Some(classify_error(&error));
            }
        })
        .map_err(|_| MobileCoreError::InvalidRequest {
            detail: "No se pudo iniciar la conexión".into(),
        })?;
    Ok(Arc::new(MobileConnection { shared }))
}

fn path_kind_label(kind: PathKind) -> &'static str {
    match kind {
        PathKind::Direct => "direct",
        PathKind::Relay => "relay",
        PathKind::Custom => "custom",
        PathKind::Unknown => "unknown",
    }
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
    let (cmd_tx, cmd_rx) = mpsc::sync_channel::<SessionCommand>(MAX_INPUT_QUEUE);
    *shared.cmd_tx.lock().unwrap_or_else(|p| p.into_inner()) = Some(cmd_tx);
    let input_granted = session.negotiated.granted_perms.input;
    {
        let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        snapshot.phase = ConnectionPhase::Connected;
        snapshot.peer_id = session.negotiated.peer_id.clone();
        snapshot.input_granted = input_granted;
    }
    let _ = session.request_keyframe(KeyframeReason::Initial, 0);
    let mut last_seq = 0u64;
    let mut last_telemetry = Instant::now() - Duration::from_secs(1);

    while !shared.cancelled() && !session.is_closed() {
        drain_commands(&session, &cmd_rx, input_granted, last_seq);
        if let Some(frame) = session.recv_video(Duration::from_millis(8))? {
            last_seq = frame.header.seq;
            let overflowed = shared.video.push(MobileVideoFrame {
                seq: frame.header.seq,
                timestamp_ms: frame.packet.timestamp_ms,
                width: frame.packet.width,
                height: frame.packet.height,
                keyframe: frame.packet.keyframe,
                payload: frame.packet.bytes,
            });
            if overflowed {
                let _ = session.request_keyframe(KeyframeReason::SequenceGap, last_seq);
            }
            let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snapshot.video_width = frame.packet.width;
            snapshot.video_height = frame.packet.height;
        }
        drain_commands(&session, &cmd_rx, input_granted, last_seq);
        while let Some(event) = session.try_recv_monitor_event() {
            let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            match event {
                MonitorEvent::List {
                    active_index,
                    monitors,
                } => {
                    snapshot.active_monitor = active_index;
                    snapshot.monitors = monitors
                        .into_iter()
                        .map(|m| MobileMonitor {
                            index: m.index,
                            width: m.width,
                            height: m.height,
                            name: m.name,
                        })
                        .collect();
                }
                MonitorEvent::Changed {
                    active_index,
                    width,
                    height,
                    ok,
                    ..
                } => {
                    if ok {
                        snapshot.active_monitor = active_index;
                        snapshot.video_width = width;
                        snapshot.video_height = height;
                    }
                }
            }
        }
        if last_telemetry.elapsed() >= Duration::from_millis(500) {
            let stats = session.stats();
            let path = session.path_telemetry();
            let mut snapshot = shared.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snapshot.frames_received = stats.frames_received;
            snapshot.bytes_received = stats.bytes_received;
            snapshot.rtt_ms = path
                .quic_rtt_ms
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v.round().clamp(0.0, u32::MAX as f64) as u32);
            snapshot.path_kind = path_kind_label(path.path_kind).into();
            last_telemetry = Instant::now();
        }
    }
    *shared.cmd_tx.lock().unwrap_or_else(|p| p.into_inner()) = None;
    shared.video.close();
    session.close();
    shared.phase(if shared.cancelled() {
        ConnectionPhase::Cancelled
    } else {
        ConnectionPhase::Closed
    });
    Ok(())
}

fn drain_commands(
    session: &ViewerSession,
    cmd_rx: &mpsc::Receiver<SessionCommand>,
    input_granted: bool,
    last_seq: u64,
) {
    while let Ok(cmd) = cmd_rx.try_recv() {
        match cmd {
            SessionCommand::Input(input) if input_granted => {
                let _ = session.send_input(&input);
            }
            SessionCommand::Input(_) => {}
            SessionCommand::RequestKeyframe(reason) => {
                let _ = session.request_keyframe(reason, last_seq);
            }
            SessionCommand::SwitchMonitor(index) => {
                let _ = session.send_switch_monitor(index);
            }
        }
    }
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
    use codedesk_domain::VideoPacket;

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
        let s = Shared::new();
        s.phase(ConnectionPhase::Connecting);
        s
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
                    &AtomicBool::new(false),
                )
                .unwrap();
            accepted_tx.send(info).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while !host.is_closed() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(host.is_closed());
        });
        accepted_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while state.snapshot.lock().unwrap().phase != ConnectionPhase::Connected
            && Instant::now() < until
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

    #[test]
    fn mobile_session_streams_video_frames_and_forwards_input() {
        let mut host = codedesk_infra_net::HostSession::bind(config(), "TEST2345".into()).unwrap();
        let ticket = host.ticket().unwrap();
        let state = Arc::new(shared());
        let client = MobileConnection {
            shared: state.clone(),
        };
        let worker_state = state.clone();
        let worker =
            std::thread::spawn(move || run_session(&worker_state, &ticket, "TEST2345", &config()));
        let (got_input_tx, got_input_rx) = mpsc::channel();
        let host_worker = std::thread::spawn(move || {
            host.accept_viewer_with_consent(
                Some(Duration::from_secs(10)),
                &mut |_: &codedesk_infra_net::IncomingRequest| Ok(true),
                &AtomicBool::new(false),
            )
            .unwrap();
            let pkt = VideoPacket {
                bytes: vec![0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1F],
                width: 640,
                height: 360,
                keyframe: true,
                timestamp_ms: 42,
            };
            host.send_video(&pkt, WireCodec::H264Software).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while !host.is_closed() && Instant::now() < until {
                while let Some(cmd) = host.try_recv_input() {
                    let _ = got_input_tx.send(cmd);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let frame = client.poll_video_frame(250).or_else(|| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Some(f) = client.poll_video_frame(100) {
                    return Some(f);
                }
            }
            None
        });
        let frame = frame.expect("expected H.264 frame");
        assert!(frame.keyframe);
        assert_eq!((frame.width, frame.height), (640, 360));
        assert_eq!(frame.payload, vec![0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1F]);
        client.send_input(MobileInput::PointerMoveNorm { x: 1234, y: 5678 });
        client.send_input(MobileInput::Text {
            text: "hola ñ".into(),
        });
        assert_eq!(
            got_input_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            InputCommand::PointerMoveNorm { x: 1234, y: 5678 }
        );
        assert_eq!(
            got_input_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            InputCommand::Text {
                text: "hola ñ".into()
            }
        );
        client.cancel();
        worker.join().unwrap().unwrap();
        host_worker.join().unwrap();
    }

    fn pending_case(cancel: bool) {
        use codedesk_infra_net::{ConsentHandler, ConsentPoll, HostSession, IncomingRequest};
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
        let deadline = Instant::now() + Duration::from_secs(2);
        while client.snapshot().phase != ConnectionPhase::WaitingForConsent
            && Instant::now() < deadline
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
        let (stop_tx, stop_rx) = mpsc::channel();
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
                    &AtomicBool::new(false),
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
            max_width: 1280,
            max_height: 720,
            max_fps: 30,
            bitrate_kbps: 3000,
            device_name: "Teléfono de prueba".into(),
            os_version: "Android 16".into(),
            secret_key: vec![23; 32],
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while client.snapshot().phase != ConnectionPhase::Connected && Instant::now() < deadline {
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
