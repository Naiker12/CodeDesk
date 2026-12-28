// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! P2P encrypted QUIC transport built on iroh 1.7.0 with SPAKE2 mutual authentication
//! bound to both peers' Ed25519 EndpointIds and negotiated permissions.
//! Channels:
//! - Bi control stream: Hello/Negotiated/AuthConfirm/AuthOk/RequestKeyframe/ClipboardText/Bye
//! - Uni video streams (one per frame, bounded backpressure)
//! - Dedicated high-priority uni input stream (reliable, host-authorized via domain Session)

pub mod files;
pub mod rendezvous;
pub mod telemetry;

pub use codedesk_protocol::WirePeerInfo;
pub use telemetry::{LatencyPongSample, PathKind, PathTelemetry, PathTracker, describe_peer_route};

use codedesk_application::AuthRateLimiter;
use codedesk_domain::{InputCommand, Permissions, PointerButton, VideoPacket};
use codedesk_infra_crypto::{
    AuthTranscript, PakeHost, PakeViewer, compute_resume_proof, generate_session_token, verify_mac,
};
use codedesk_protocol::{
    ALPN, AUDIO_HEADER_LEN, ControlMessage, KeyframeReason, MAX_CHAT_BYTES, MAX_CLIPBOARD_BYTES,
    MAX_VIDEO_PACKET_BYTES, PERM_AUDIO, PERM_CLIPBOARD, PERM_FILES, PERM_INPUT, PERM_VIEW, VERSION,
    VIDEO_HEADER_LEN, VideoFrameHeader, WireAudioHeader, WireCodec, WireInput, WireMonitorInfo,
    negotiate_codec, validate_video_params,
};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, RecvStream, SendStream, presets},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc, time::timeout};

pub fn perms_to_bits(p: Permissions) -> u8 {
    let mut b = 0u8;
    if p.screen {
        b |= PERM_VIEW;
    }
    if p.input {
        b |= PERM_INPUT;
    }
    if p.clipboard {
        b |= PERM_CLIPBOARD;
    }
    if p.files {
        b |= PERM_FILES;
    }
    if p.audio {
        b |= PERM_AUDIO;
    }
    b
}
pub fn bits_to_perms(bits: u8) -> Permissions {
    Permissions {
        screen: bits & PERM_VIEW != 0,
        input: bits & PERM_INPUT != 0,
        clipboard: bits & PERM_CLIPBOARD != 0,
        files: bits & PERM_FILES != 0,
        audio: bits & PERM_AUDIO != 0,
    }
}
pub fn wire_input_to_domain(input: WireInput) -> Result<InputCommand, &'static str> {
    Ok(match input {
        WireInput::PointerMoveNorm { x, y } => InputCommand::PointerMoveNorm { x, y },
        WireInput::PointerButton { button, pressed } => InputCommand::PointerButton {
            button: match button {
                0 => PointerButton::Left,
                1 => PointerButton::Right,
                2 => PointerButton::Middle,
                _ => return Err("Botón desconocido"),
            },
            pressed,
        },
        WireInput::PointerWheel { dx, dy } => InputCommand::PointerWheel { dx, dy },
        WireInput::Key {
            scancode,
            extended,
            pressed,
        } => InputCommand::Key {
            scancode,
            extended,
            pressed,
        },
        WireInput::Text { text } => InputCommand::Text { text },
        WireInput::LatencyProbe { .. } => {
            return Err("La sonda de latencia no es una orden de entrada del sistema");
        }
    })
}
pub fn domain_to_wire_input(cmd: &InputCommand) -> WireInput {
    match cmd {
        InputCommand::PointerMoveNorm { x, y } => WireInput::PointerMoveNorm { x: *x, y: *y },
        InputCommand::PointerButton { button, pressed } => WireInput::PointerButton {
            button: match button {
                PointerButton::Left => 0,
                PointerButton::Right => 1,
                PointerButton::Middle => 2,
            },
            pressed: *pressed,
        },
        InputCommand::PointerWheel { dx, dy } => WireInput::PointerWheel { dx: *dx, dy: *dy },
        InputCommand::Key {
            scancode,
            extended,
            pressed,
        } => WireInput::Key {
            scancode: *scancode,
            extended: *extended,
            pressed: *pressed,
        },
        InputCommand::Text { text } => WireInput::Text { text: text.clone() },
    }
}

#[derive(Clone)]
pub struct NetConfig {
    /// false = direct LAN/loopback only (presets::Minimal, zero external servers).
    /// true = hole-punching + encrypted relay fallback (presets::N0).
    pub use_relay: bool,
    /// Optional persistent Ed25519 device key (32 bytes, e.g. from DPAPI keystore).
    /// Redacted from Debug output and cleared from memory in HostSession after binding.
    pub secret_key: Option<[u8; 32]>,
    pub codecs: Vec<WireCodec>,
    pub max_width: u32,
    pub max_height: u32,
    pub max_fps: u32,
    pub bitrate_kbps: u32,
    /// Host: maximum permissions willing to grant. Viewer: permissions requested.
    pub permissions: Permissions,
    /// Optional self-reported peer info displayed in the host's consent UI (never trusted for auth).
    pub local_peer_info: WirePeerInfo,
}
impl std::fmt::Debug for NetConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetConfig")
            .field("use_relay", &self.use_relay)
            .field(
                "secret_key",
                &self.secret_key.as_ref().map(|_| "[redacted]"),
            )
            .field("codecs", &self.codecs)
            .field("max_width", &self.max_width)
            .field("max_height", &self.max_height)
            .field("max_fps", &self.max_fps)
            .field("bitrate_kbps", &self.bitrate_kbps)
            .field("permissions", &self.permissions)
            .field("local_peer_info", &self.local_peer_info)
            .finish()
    }
}
impl NetConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.codecs.is_empty() {
            return Err("Debes ofrecer al menos un códec".into());
        }
        self.local_peer_info.validate().map_err(str::to_owned)?;
        validate_video_params(
            self.max_width,
            self.max_height,
            self.max_fps,
            self.bitrate_kbps,
        )
        .map_err(Into::into)
    }
}

#[derive(Clone, Debug)]
pub struct NegotiatedInfo {
    pub codec: WireCodec,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub granted_perms: Permissions,
    pub peer_id: String,
}
#[derive(Clone, Debug)]
pub struct IncomingRequest {
    pub peer_id: String,
    pub permissions: Permissions,
    /// Direct transport IP address only when connected directly (`None` via relay).
    /// Never stored in JSON benchmark reports.
    pub remote_ip: Option<String>,
    pub path_kind: PathKind,
    /// Self-reported metadata sent in `Hello` (UNVERIFIED).
    pub peer_info: WirePeerInfo,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentPoll {
    Pending,
    Decided(bool),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MonitorEvent {
    List {
        active_index: u8,
        monitors: Vec<WireMonitorInfo>,
    },
    Changed {
        active_index: u8,
        width: u32,
        height: u32,
        ok: bool,
        message: String,
    },
}

struct ResumeGrant {
    peer_id: String,
    granted_perms: Permissions,
    token: [u8; 32],
    expires_at: Instant,
}
impl Drop for ResumeGrant {
    fn drop(&mut self) {
        self.token.fill(0);
    }
}

pub trait ConsentHandler {
    fn approve(&mut self, request: &IncomingRequest) -> Result<bool, String>;
    /// Optional non-blocking hook so the transport never holds the Tokio runtime while awaiting
    /// human consent and can dismiss the prompt immediately if the peer disconnects or host stops.
    fn start_request(&mut self, request: &IncomingRequest) -> Result<Option<bool>, String> {
        self.approve(request).map(Some)
    }
    fn poll_request(&mut self) -> Result<ConsentPoll, String> {
        Ok(ConsentPoll::Decided(false))
    }
    /// Called when the exact same peer resumes via single-use token + fresh SPAKE2 auth.
    fn resumed(&mut self, _request: &IncomingRequest) {}
    fn rejected(&mut self) {}
}
impl<F: FnMut(&IncomingRequest) -> Result<bool, String>> ConsentHandler for F {
    fn approve(&mut self, request: &IncomingRequest) -> Result<bool, String> {
        self(request)
    }
}

#[derive(Debug)]
pub struct ReceivedFrame {
    pub header: VideoFrameHeader,
    pub packet: VideoPacket,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct NetStats {
    pub frames_sent: u64,
    pub frames_dropped_backpressure: u64,
    pub keyframes_sent: u64,
    pub bytes_sent: u64,
    pub frames_received: u64,
    pub keyframes_received: u64,
    pub bytes_received: u64,
    pub keyframe_requests_sent: u64,
    pub keyframe_requests_received: u64,
    pub input_events_sent: u64,
    pub input_events_received: u64,
    pub input_probes_sent: u64,
    pub input_probes_received: u64,
    pub clipboard_messages_sent: u64,
    pub clipboard_messages_received: u64,
    pub files_received: u64,
    pub file_bytes_received: u64,
    pub audio_packets_sent: u64,
    pub audio_packets_received: u64,
    pub auth_failures: u64,
    pub peer_closed: bool,
}

#[derive(Default)]
struct SharedCounters {
    frames_sent: AtomicU64,
    frames_dropped_backpressure: AtomicU64,
    keyframes_sent: AtomicU64,
    bytes_sent: AtomicU64,
    frames_received: AtomicU64,
    keyframes_received: AtomicU64,
    bytes_received: AtomicU64,
    keyframe_requests_sent: AtomicU64,
    keyframe_requests_received: AtomicU64,
    input_events_sent: AtomicU64,
    input_events_received: AtomicU64,
    input_probes_sent: AtomicU64,
    input_probes_received: AtomicU64,
    clipboard_messages_sent: AtomicU64,
    clipboard_messages_received: AtomicU64,
    files_received: AtomicU64,
    file_bytes_received: AtomicU64,
    audio_packets_sent: AtomicU64,
    audio_packets_received: AtomicU64,
    auth_failures: AtomicU64,
    peer_closed: AtomicBool,
}
impl SharedCounters {
    fn snapshot(&self) -> NetStats {
        NetStats {
            frames_sent: self.frames_sent.load(Ordering::Relaxed),
            frames_dropped_backpressure: self.frames_dropped_backpressure.load(Ordering::Relaxed),
            keyframes_sent: self.keyframes_sent.load(Ordering::Relaxed),
            bytes_sent: self.bytes_sent.load(Ordering::Relaxed),
            frames_received: self.frames_received.load(Ordering::Relaxed),
            keyframes_received: self.keyframes_received.load(Ordering::Relaxed),
            bytes_received: self.bytes_received.load(Ordering::Relaxed),
            keyframe_requests_sent: self.keyframe_requests_sent.load(Ordering::Relaxed),
            keyframe_requests_received: self.keyframe_requests_received.load(Ordering::Relaxed),
            input_events_sent: self.input_events_sent.load(Ordering::Relaxed),
            input_events_received: self.input_events_received.load(Ordering::Relaxed),
            input_probes_sent: self.input_probes_sent.load(Ordering::Relaxed),
            input_probes_received: self.input_probes_received.load(Ordering::Relaxed),
            clipboard_messages_sent: self.clipboard_messages_sent.load(Ordering::Relaxed),
            clipboard_messages_received: self.clipboard_messages_received.load(Ordering::Relaxed),
            files_received: self.files_received.load(Ordering::Relaxed),
            file_bytes_received: self.file_bytes_received.load(Ordering::Relaxed),
            audio_packets_sent: self.audio_packets_sent.load(Ordering::Relaxed),
            audio_packets_received: self.audio_packets_received.load(Ordering::Relaxed),
            auth_failures: self.auth_failures.load(Ordering::Relaxed),
            peer_closed: self.peer_closed.load(Ordering::Acquire),
        }
    }
}

async fn bind_endpoint(use_relay: bool, secret_key: Option<[u8; 32]>) -> Result<Endpoint, String> {
    let builder = if use_relay {
        Endpoint::builder(presets::N0)
    } else {
        Endpoint::builder(presets::Minimal)
    };
    let builder = match secret_key {
        Some(bytes) => builder.secret_key(iroh::SecretKey::from_bytes(&bytes)),
        None => builder,
    };
    let ep = builder
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|e| {
            if use_relay {
                format!("iroh bind (relay): {e}")
            } else {
                format!("iroh bind (directo): {e}")
            }
        })?;
    if use_relay {
        let _ = timeout(Duration::from_secs(10), ep.online()).await;
    }
    Ok(ep)
}

pub fn parse_ticket(ticket: &str) -> Result<EndpointAddr, String> {
    let trimmed = ticket.trim();
    if trimmed.is_empty() || trimmed.len() > 16 * 1024 {
        return Err("Ticket de conexión inválido o demasiado grande".into());
    }
    serde_json::from_str(trimmed).map_err(|e| format!("Ticket JSON inválido: {e}"))
}

async fn write_control(send: &mut SendStream, msg: &ControlMessage) -> Result<(), String> {
    let encoded = msg.encode().map_err(|e| e.to_string())?;
    send.write_all(&encoded)
        .await
        .map_err(|e| format!("Error enviando control: {e}"))
}

async fn read_control(recv: &mut RecvStream) -> Result<ControlMessage, String> {
    let mut header = [0u8; 6];
    recv.read_exact(&mut header)
        .await
        .map_err(|e| format!("Error leyendo cabecera de control: {e}"))?;
    let payload_len = ControlMessage::decode_header(header).map_err(|e| e.to_string())?;
    let mut payload = vec![0u8; payload_len];
    recv.read_exact(&mut payload)
        .await
        .map_err(|e| format!("Error leyendo payload de control: {e}"))?;
    ControlMessage::decode_payload(&payload).map_err(|e| e.to_string())
}

async fn read_input_event(recv: &mut RecvStream) -> Result<WireInput, String> {
    let mut hdr = [0u8; 2];
    recv.read_exact(&mut hdr)
        .await
        .map_err(|e| format!("Error leyendo cabecera de input: {e}"))?;
    let len = WireInput::decode_len(hdr).map_err(|e| e.to_string())?;
    let mut payload = vec![0u8; len];
    recv.read_exact(&mut payload)
        .await
        .map_err(|e| format!("Error leyendo payload de input: {e}"))?;
    WireInput::decode_payload(&payload).map_err(|e| e.to_string())
}

async fn read_video_stream(mut recv: RecvStream) -> Result<ReceivedFrame, String> {
    let mut hdr_bytes = [0u8; VIDEO_HEADER_LEN];
    timeout(Duration::from_secs(2), recv.read_exact(&mut hdr_bytes))
        .await
        .map_err(|_| "Timeout leyendo cabecera de video".to_string())?
        .map_err(|e| format!("Error leyendo cabecera de video: {e}"))?;
    let header = VideoFrameHeader::decode(&hdr_bytes).map_err(|e| e.to_string())?;
    let mut bytes = vec![0u8; header.payload_len as usize];
    timeout(Duration::from_secs(3), recv.read_exact(&mut bytes))
        .await
        .map_err(|_| "Timeout leyendo payload H.264".to_string())?
        .map_err(|e| format!("Error leyendo payload H.264: {e}"))?;
    Ok(ReceivedFrame {
        header,
        packet: VideoPacket {
            bytes,
            width: header.width,
            height: header.height,
            keyframe: header.keyframe,
            timestamp_ms: header.timestamp_ms,
        },
    })
}

fn new_runtime() -> Result<Runtime, String> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("No se pudo iniciar runtime Tokio: {e}"))
}

struct QueuedVideo {
    header: [u8; VIDEO_HEADER_LEN],
    payload: Vec<u8>,
    keyframe: bool,
}

pub struct HostSession {
    runtime: Runtime,
    endpoint: Endpoint,
    config: NetConfig,
    otp: String,
    rate_limiter: AuthRateLimiter,
    connection: Option<Connection>,
    control_send: Option<Arc<tokio::sync::Mutex<SendStream>>>,
    video_tx: Option<mpsc::Sender<QueuedVideo>>,
    input_rx: Option<mpsc::Receiver<InputCommand>>,
    clipboard_rx: Option<mpsc::Receiver<String>>,
    chat_rx: Option<mpsc::Receiver<String>>,
    monitor_switch_rx: Option<mpsc::Receiver<u8>>,
    file_events_rx:
        Option<mpsc::Receiver<Result<(std::path::PathBuf, files::TransferSummary), String>>>,
    next_seq: AtomicU64,
    counters: Arc<SharedCounters>,
    received_bye: Arc<AtomicBool>,
    resume_grant: Option<ResumeGrant>,
    keyframe_request: Arc<Mutex<Option<KeyframeReason>>>,
    need_idr_after_drop: AtomicBool,
    pending_input_probe: Arc<Mutex<Option<(u16, Instant)>>>,
    path_tracker: Arc<Mutex<PathTracker>>,
    pub negotiated: Option<NegotiatedInfo>,
}

impl HostSession {
    pub fn bind(mut config: NetConfig, otp: String) -> Result<Self, String> {
        config.validate()?;
        codedesk_infra_crypto::normalize_otp(&otp)?;
        let secret_key = config.secret_key.take();
        let runtime = new_runtime()?;
        let endpoint = runtime.block_on(bind_endpoint(config.use_relay, secret_key))?;
        Ok(Self {
            runtime,
            endpoint,
            config,
            otp,
            rate_limiter: AuthRateLimiter::default(),
            connection: None,
            control_send: None,
            video_tx: None,
            input_rx: None,
            clipboard_rx: None,
            chat_rx: None,
            monitor_switch_rx: None,
            file_events_rx: None,
            next_seq: AtomicU64::new(0),
            counters: Arc::new(SharedCounters::default()),
            received_bye: Arc::new(AtomicBool::new(false)),
            resume_grant: None,
            keyframe_request: Arc::new(Mutex::new(None)),
            need_idr_after_drop: AtomicBool::new(false),
            pending_input_probe: Arc::new(Mutex::new(None)),
            path_tracker: Arc::new(Mutex::new(PathTracker::default())),
            negotiated: None,
        })
    }

    pub fn endpoint_id(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn ticket(&self) -> Result<String, String> {
        serde_json::to_string(&self.endpoint.addr())
            .map_err(|e| format!("No se pudo serializar ticket iroh: {e}"))
    }

    /// Accepts connections until one authenticates via SPAKE2 (bound to both EndpointIds)
    /// or until the explicit wait timeout / permanent lockout expires.
    #[cfg(test)]
    fn accept_viewer(&mut self, wait_timeout: Duration) -> Result<NegotiatedInfo, String> {
        self.accept_viewer_until(Some(wait_timeout))
    }

    /// With no deadline the host stays available until its owner stops the process.
    /// A rejected connection never tears down the listening endpoint.
    #[cfg(test)]
    fn accept_viewer_until(
        &mut self,
        wait_timeout: Option<Duration>,
    ) -> Result<NegotiatedInfo, String> {
        self.accept_viewer_with_consent(
            wait_timeout,
            &mut |_: &IncomingRequest| Ok(true),
            &AtomicBool::new(false),
        )
    }

    pub fn accept_viewer_with_consent(
        &mut self,
        wait_timeout: Option<Duration>,
        approve: &mut dyn ConsentHandler,
        cancelled: &AtomicBool,
    ) -> Result<NegotiatedInfo, String> {
        let deadline = wait_timeout.map(|wait| Instant::now() + wait);
        let host_id = self.endpoint.id().to_string();
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err("Recepción detenida por el usuario".into());
            }
            self.rate_limiter
                .check_at(Instant::now())
                .map_err(|e| e.to_string())?;
            let remaining = deadline.map_or(Duration::from_secs(1), |end| {
                end.saturating_duration_since(Instant::now())
            });
            if remaining.is_zero() {
                return Err("Timeout esperando conexión autenticada del viewer".into());
            }
            match self.try_accept_one(
                &host_id,
                remaining.min(Duration::from_secs(1)),
                approve,
                cancelled,
            ) {
                Ok(info) => {
                    self.rate_limiter.record_success();
                    return Ok(info);
                }
                Err(AttemptOutcome::AuthFailed(msg)) => {
                    approve.rejected();
                    self.counters.auth_failures.fetch_add(1, Ordering::Relaxed);
                    let penalty = self.rate_limiter.record_failure_at(Instant::now());
                    if penalty.is_none() {
                        return Err(format!("{msg} (host bloqueado por exceso de intentos)"));
                    }
                    if let Some(wait) = penalty {
                        if !wait.is_zero() {
                            eprintln!(
                                "Intento rechazado; espera de {} s antes del siguiente",
                                wait.as_secs()
                            );
                            let allowed = deadline.map_or(wait, |end| {
                                wait.min(end.saturating_duration_since(Instant::now()))
                            });
                            let until = Instant::now() + allowed;
                            while Instant::now() < until {
                                if cancelled.load(Ordering::Acquire) {
                                    return Err("Recepción detenida por el usuario".into());
                                }
                                std::thread::sleep(
                                    until
                                        .saturating_duration_since(Instant::now())
                                        .min(Duration::from_millis(50)),
                                );
                            }
                            if allowed < wait {
                                return Err(
                                    "Timeout esperando conexión autenticada del viewer".into()
                                );
                            }
                        }
                    }
                }
                Err(AttemptOutcome::Closed) => return Err("El endpoint iroh se cerró".into()),
                Err(AttemptOutcome::Idle) => {}
                Err(AttemptOutcome::Rejected(msg)) => {
                    approve.rejected();
                    // Malformed/incompatible peers do not tear down the endpoint.
                    // Keep the endpoint alive; back off to avoid a tight rejection loop.
                    eprintln!("Conexión no aceptada: {msg}");
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }

    fn try_accept_one(
        &mut self,
        host_id: &str,
        wait_timeout: Duration,
        approve: &mut dyn ConsentHandler,
        cancelled: &AtomicBool,
    ) -> Result<NegotiatedInfo, AttemptOutcome> {
        let endpoint = self.endpoint.clone();
        let host_cfg = self.config.clone();
        let otp = self.otp.clone();
        let host_id_owned = host_id.to_owned();
        let (connection, incoming_addr, mut send_ctrl, mut recv_ctrl, info, host_mac, peer_info) =
            self.runtime.block_on(async move {
                let incoming = timeout(wait_timeout, endpoint.accept())
                    .await
                    .map_err(|_| AttemptOutcome::Idle)?
                    .ok_or(AttemptOutcome::Closed)?;
                let incoming_addr = incoming.remote_addr();
                let conn = timeout(Duration::from_secs(10), incoming)
                    .await
                    .map_err(|_| AttemptOutcome::Rejected("Timeout estableciendo QUIC".into()))?
                    .map_err(|e| AttemptOutcome::Rejected(format!("Conexión QUIC fallida: {e}")))?;
                let viewer_id = conn.remote_id().to_string();
                let (mut send_ctrl, mut recv_ctrl) =
                    timeout(Duration::from_secs(5), conn.accept_bi())
                        .await
                        .map_err(|_| AttemptOutcome::Rejected("Timeout abriendo control".into()))?
                        .map_err(|e| {
                            AttemptOutcome::Rejected(format!("Error aceptando control: {e}"))
                        })?;

                let hello = timeout(Duration::from_secs(5), read_control(&mut recv_ctrl))
                    .await
                    .map_err(|_| AttemptOutcome::Rejected("Timeout leyendo Hello".into()))?
                    .map_err(AttemptOutcome::Rejected)?;
                let ControlMessage::Hello {
                    version,
                    codecs,
                    max_width,
                    max_height,
                    max_fps,
                    bitrate_kbps,
                    requested_perms,
                    pake_msg: viewer_pake_msg,
                    peer_info,
                } = hello
                else {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 1,
                            message: "Se esperaba Hello".into(),
                        },
                    )
                    .await;
                    return Err(AttemptOutcome::Rejected("El viewer no envió Hello".into()));
                };
                if version != VERSION {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 2,
                            message: "Versión de protocolo incompatible".into(),
                        },
                    )
                    .await;
                    return Err(AttemptOutcome::Rejected(format!(
                        "Versión incompatible: {version}"
                    )));
                }
                let Some(codec) = negotiate_codec(&host_cfg.codecs, &codecs) else {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 3,
                            message: "No hay códec común compatible".into(),
                        },
                    )
                    .await;
                    return Err(AttemptOutcome::Rejected("Sin códec común".into()));
                };
                // Host never grants more permissions than requested OR allowed locally.
                let granted_bits = requested_perms & perms_to_bits(host_cfg.permissions);
                if granted_bits & PERM_VIEW == 0 {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 4,
                            message: "Permiso de vista requerido".into(),
                        },
                    )
                    .await;
                    return Err(AttemptOutcome::Rejected("Sin permiso de vista".into()));
                }
                let pake = PakeHost::start(&otp, &viewer_id, &host_id_owned)
                    .map_err(AttemptOutcome::AuthFailed)?;
                let host_pake_msg = pake.outbound_msg().to_vec();
                let width = host_cfg.max_width.min(max_width);
                let height = host_cfg.max_height.min(max_height);
                let fps = host_cfg.max_fps.min(max_fps);
                let bitrate_kbps = host_cfg.bitrate_kbps.min(bitrate_kbps);
                let reply = ControlMessage::Negotiated {
                    version: VERSION,
                    codec,
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                    granted_perms: granted_bits,
                    pake_msg: host_pake_msg.clone(),
                };
                write_control(&mut send_ctrl, &reply)
                    .await
                    .map_err(AttemptOutcome::Rejected)?;

                let (expected_viewer_mac, host_mac) = pake
                    .finish(AuthTranscript {
                        version: VERSION,
                        viewer_id: &viewer_id,
                        host_id: &host_id_owned,
                        requested_perms,
                        granted_perms: granted_bits,
                        viewer_msg: &viewer_pake_msg,
                        host_msg: &host_pake_msg,
                    })
                    .map_err(AttemptOutcome::AuthFailed)?;

                let confirm = timeout(Duration::from_secs(5), read_control(&mut recv_ctrl))
                    .await
                    .map_err(|_| {
                        AttemptOutcome::AuthFailed("Timeout esperando AuthConfirm".into())
                    })?
                    .map_err(AttemptOutcome::AuthFailed)?;
                let ControlMessage::AuthConfirm { mac } = confirm else {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 5,
                            message: "Autenticación PAKE requerida".into(),
                        },
                    )
                    .await;
                    return Err(AttemptOutcome::AuthFailed("Falta AuthConfirm".into()));
                };
                if !verify_mac(&expected_viewer_mac, &mac) {
                    let _ = write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 6,
                            message: "Contraseña temporal incorrecta o identidad no coincidente"
                                .into(),
                        },
                    )
                    .await;
                    conn.close(6u32.into(), b"auth-failed");
                    return Err(AttemptOutcome::AuthFailed(
                        "Autenticación PAKE fallida (OTP o identidad inválida)".into(),
                    ));
                }
                // Mutual confirmation: send host MAC inside AuthConfirm, then resume or consent.
                write_control(
                    &mut send_ctrl,
                    &ControlMessage::AuthConfirm { mac: host_mac },
                )
                .await
                .map_err(AttemptOutcome::Rejected)?;

                Ok((
                    conn,
                    incoming_addr,
                    send_ctrl,
                    recv_ctrl,
                    NegotiatedInfo {
                        codec,
                        width,
                        height,
                        fps,
                        bitrate_kbps,
                        granted_perms: bits_to_perms(granted_bits),
                        peer_id: viewer_id,
                    },
                    host_mac,
                    peer_info,
                ))
            })?;

        let (path_kind, remote_ip) = describe_peer_route(&connection, &incoming_addr);
        let request = IncomingRequest {
            peer_id: info.peer_id.clone(),
            permissions: info.granted_perms,
            remote_ip,
            path_kind,
            peer_info,
        };
        let mut resumed_ok = false;
        // Take the single-use grant only after mutual PAKE auth succeeds so 1 s Idle polls
        // and pre-auth handshake failures never wipe an unexpired reconnect grant.
        let mut active_grant = self.resume_grant.take();
        let matching_grant = if active_grant.as_ref().is_some_and(|g| {
            Instant::now() < g.expires_at
                && g.peer_id == info.peer_id
                && (perms_to_bits(info.granted_perms) & !perms_to_bits(g.granted_perms)) == 0
        }) {
            active_grant.take()
        } else {
            // Preserve unexpired grant if a different peer attempted to connect.
            if active_grant
                .as_ref()
                .is_some_and(|g| Instant::now() < g.expires_at)
            {
                self.resume_grant = active_grant;
            }
            None
        };
        if let Some(grant) = matching_grant {
            if let Ok(nonce) = generate_session_token() {
                let proof_mac = self.runtime.block_on(async {
                    timeout(
                        Duration::from_secs(2),
                        write_control(&mut send_ctrl, &ControlMessage::ResumeChallenge { nonce }),
                    )
                    .await
                    .ok()?
                    .ok()?;
                    match timeout(Duration::from_secs(5), read_control(&mut recv_ctrl))
                        .await
                        .ok()?
                        .ok()?
                    {
                        ControlMessage::ResumeProof { mac } => Some(mac),
                        _ => None,
                    }
                });
                if let Some(mac) = proof_mac {
                    let expected = compute_resume_proof(&grant.token, &nonce, &host_mac);
                    if verify_mac(&expected, &mac) && !cancelled.load(Ordering::Acquire) {
                        resumed_ok = true;
                        approve.resumed(&request);
                    }
                }
            }
            // Grant is always dropped (zeroed) after a single attempt.
        }

        let approved = if resumed_ok {
            true
        } else {
            self.runtime.block_on(async {
                timeout(
                    Duration::from_secs(2),
                    write_control(&mut send_ctrl, &ControlMessage::ConsentPending),
                )
                .await
                .map_err(|_| AttemptOutcome::Rejected("Timeout enviando ConsentPending".into()))?
                .map_err(AttemptOutcome::Rejected)
            })?;
            // Wait for local consent outside runtime.block_on so the prompt stays responsive to
            // peer disconnects and host stop signals instead of blocking a Tokio worker for 60 s.
            match approve.start_request(&request) {
                Ok(Some(decision)) => decision,
                Ok(None) => {
                    let consent_deadline = Instant::now() + Duration::from_secs(65);
                    loop {
                        if cancelled.load(Ordering::Acquire) {
                            connection.close(7u32.into(), b"consent-cancelled");
                            return Err(AttemptOutcome::Rejected(
                                "Recepción detenida por el usuario".into(),
                            ));
                        }
                        if connection.close_reason().is_some() {
                            return Err(AttemptOutcome::Rejected(
                                "El viewer cerró la solicitud antes de recibir consentimiento"
                                    .into(),
                            ));
                        }
                        match approve.poll_request() {
                            Ok(ConsentPoll::Decided(decision)) => break decision,
                            Ok(ConsentPoll::Pending) => {
                                if Instant::now() >= consent_deadline {
                                    break false;
                                }
                                std::thread::sleep(Duration::from_millis(25));
                            }
                            Err(_) => break false,
                        }
                    }
                }
                Err(_) => false,
            }
        };
        if !approved || cancelled.load(Ordering::Acquire) {
            let conn_to_close = connection.clone();
            self.runtime.block_on(async move {
                let _ = timeout(
                    Duration::from_secs(1),
                    write_control(
                        &mut send_ctrl,
                        &ControlMessage::Reject {
                            version: VERSION,
                            code: 7,
                            message: "Solicitud rechazada o sin consentimiento".into(),
                        },
                    ),
                )
                .await;
                conn_to_close.close(7u32.into(), b"consent-denied");
            });
            return Err(AttemptOutcome::Rejected(
                "Consentimiento no otorgado".into(),
            ));
        }
        self.runtime.block_on(async {
            timeout(
                Duration::from_secs(2),
                write_control(&mut send_ctrl, &ControlMessage::AuthOk),
            )
            .await
            .map_err(|_| AttemptOutcome::Rejected("Timeout enviando AuthOk".into()))?
            .map_err(AttemptOutcome::Rejected)
        })?;

        let (input_tx, input_rx) = mpsc::channel(64);
        let (clip_tx, clip_rx) = mpsc::channel(8);
        let (chat_tx, chat_rx) = mpsc::channel(32);
        let (mon_tx, mon_rx) = mpsc::channel(8);
        let ctrl_send_shared = Arc::new(tokio::sync::Mutex::new(send_ctrl));

        self.received_bye.store(false, Ordering::Release);
        self.counters.peer_closed.store(false, Ordering::Release);
        let counters = self.counters.clone();
        let received_bye = self.received_bye.clone();
        let kf_slot = self.keyframe_request.clone();
        let ctrl_reply = ctrl_send_shared.clone();
        self.runtime.spawn(async move {
            loop {
                match read_control(&mut recv_ctrl).await {
                    Ok(ControlMessage::RequestKeyframe { reason, .. }) => {
                        counters
                            .keyframe_requests_received
                            .fetch_add(1, Ordering::Relaxed);
                        *kf_slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(reason);
                    }
                    Ok(ControlMessage::SwitchMonitor { index }) => {
                        let _ = mon_tx.try_send(index);
                    }
                    Ok(ControlMessage::LatencyPing {
                        probe_id,
                        sent_at_us,
                    }) => {
                        let received = Instant::now();
                        let mut s = ctrl_reply.lock().await;
                        let host_processing_us = received.elapsed().as_micros() as u64;
                        let _ = timeout(
                            Duration::from_secs(1),
                            write_control(
                                &mut s,
                                &ControlMessage::LatencyPong {
                                    probe_id,
                                    sent_at_us,
                                    host_processing_us,
                                },
                            ),
                        )
                        .await;
                    }
                    Ok(ControlMessage::ClipboardText { text }) => {
                        if text.len() <= MAX_CLIPBOARD_BYTES {
                            counters
                                .clipboard_messages_received
                                .fetch_add(1, Ordering::Relaxed);
                            let _ = clip_tx.try_send(text);
                        }
                    }
                    Ok(ControlMessage::ChatMessage { text }) => {
                        if !text.is_empty() && text.len() <= MAX_CHAT_BYTES {
                            let _ = chat_tx.try_send(text);
                        }
                    }
                    Ok(ControlMessage::Bye) => {
                        received_bye.store(true, Ordering::Release);
                        counters.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                    Err(_) => {
                        counters.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                    Ok(_) => {}
                }
            }
        });

        // Dedicated reliable input stream accepted only after PAKE authentication completed.
        let conn_in = connection.clone();
        let counters_in = self.counters.clone();
        let probe_slot = self.pending_input_probe.clone();
        self.runtime.spawn(async move {
            let Ok(mut recv_in) = conn_in.accept_uni().await else {
                return;
            };
            while let Ok(wire) = read_input_event(&mut recv_in).await {
                if let WireInput::LatencyProbe { probe_id } = wire {
                    counters_in
                        .input_probes_received
                        .fetch_add(1, Ordering::Relaxed);
                    *probe_slot.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some((probe_id, Instant::now()));
                    continue;
                }
                let Ok(cmd) = wire_input_to_domain(wire) else {
                    continue;
                };
                counters_in
                    .input_events_received
                    .fetch_add(1, Ordering::Relaxed);
                if input_tx.send(cmd).await.is_err() {
                    break;
                }
            }
        });

        // Single ordered sender task keeps uni-stream creation order deterministic across tokio workers.
        let (video_tx, mut video_rx) = mpsc::channel::<QueuedVideo>(4);
        let conn_vid = connection.clone();
        let counters_vid = self.counters.clone();
        self.runtime.spawn(async move {
            while let Some(item) = video_rx.recv().await {
                let result = async {
                    let mut stream = timeout(Duration::from_secs(2), conn_vid.open_uni())
                        .await
                        .map_err(|_| "Timeout abriendo uni stream")?
                        .map_err(|e| e.to_string())?;
                    stream
                        .write_all(&item.header)
                        .await
                        .map_err(|e| e.to_string())?;
                    stream
                        .write_all(&item.payload)
                        .await
                        .map_err(|e| e.to_string())?;
                    stream.finish().map_err(|e| e.to_string())?;
                    Ok::<(), String>(())
                }
                .await;
                match result {
                    Ok(()) => {
                        counters_vid.frames_sent.fetch_add(1, Ordering::Relaxed);
                        if item.keyframe {
                            counters_vid.keyframes_sent.fetch_add(1, Ordering::Relaxed);
                        }
                        counters_vid.bytes_sent.fetch_add(
                            (VIDEO_HEADER_LEN + item.payload.len()) as u64,
                            Ordering::Relaxed,
                        );
                    }
                    Err(_) => {
                        counters_vid.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                }
            }
        });

        self.connection = Some(connection);
        self.control_send = Some(ctrl_send_shared);
        self.video_tx = Some(video_tx);
        self.input_rx = Some(input_rx);
        self.clipboard_rx = Some(clip_rx);
        self.chat_rx = Some(chat_rx);
        self.monitor_switch_rx = Some(mon_rx);
        self.negotiated = Some(info.clone());
        Ok(info)
    }

    pub fn try_recv_monitor_switch(&mut self) -> Option<u8> {
        self.monitor_switch_rx.as_mut()?.try_recv().ok()
    }

    pub fn send_monitor_list(
        &self,
        active_index: u8,
        monitors: Vec<WireMonitorInfo>,
    ) -> Result<(), String> {
        let Some(ctrl) = self.control_send.clone() else {
            return Err("No hay viewer conectado".into());
        };
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(
                    &mut s,
                    &ControlMessage::MonitorList {
                        active_index,
                        monitors,
                    },
                ),
            )
            .await
            .map_err(|_| "Timeout enviando lista de monitores".to_string())?
        })
    }

    pub fn send_monitor_changed(
        &self,
        active_index: u8,
        width: u32,
        height: u32,
        ok: bool,
        message: String,
    ) -> Result<(), String> {
        let Some(ctrl) = self.control_send.clone() else {
            return Err("No hay viewer conectado".into());
        };
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(
                    &mut s,
                    &ControlMessage::MonitorChanged {
                        active_index,
                        width,
                        height,
                        ok,
                        message,
                    },
                ),
            )
            .await
            .map_err(|_| "Timeout confirmando cambio de monitor".to_string())?
        })
    }

    /// Issues an ephemeral single-use reconnect token bound to the currently authenticated peer
    /// and its granted permissions. Never written to disk or logs.
    pub fn issue_reconnect_grant(&mut self, ttl: Duration) -> Result<(), String> {
        let Some(info) = self.negotiated.clone() else {
            return Err("No hay sesión autenticada".into());
        };
        let Some(ctrl) = self.control_send.clone() else {
            return Err("No hay viewer conectado".into());
        };
        let ttl_secs = ttl.as_secs().clamp(10, 600) as u16;
        let token = generate_session_token()?;
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(
                    &mut s,
                    &ControlMessage::ReconnectGrant {
                        token,
                        ttl_seconds: ttl_secs,
                    },
                ),
            )
            .await
            .map_err(|_| "Timeout enviando token de reconexión".to_string())?
        })?;
        self.resume_grant = Some(ResumeGrant {
            peer_id: info.peer_id,
            granted_perms: info.granted_perms,
            token,
            expires_at: Instant::now() + Duration::from_secs(ttl_secs as u64),
        });
        Ok(())
    }

    pub fn clear_reconnect_grant(&mut self) {
        self.resume_grant = None;
    }

    pub fn received_bye(&self) -> bool {
        self.received_bye.load(Ordering::Acquire)
    }

    /// Drops the current peer connection while keeping the listening endpoint, OTP, rate limiter,
    /// and any unexpired single-use resume grant alive for immediate reconnection.
    pub fn prepare_for_reconnect(&mut self) {
        self.video_tx = None;
        self.control_send = None;
        self.input_rx = None;
        self.clipboard_rx = None;
        self.chat_rx = None;
        self.monitor_switch_rx = None;
        self.file_events_rx = None;
        self.negotiated = None;
        *self
            .keyframe_request
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        *self
            .pending_input_probe
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        self.need_idr_after_drop.store(false, Ordering::Release);
        self.counters.peer_closed.store(false, Ordering::Release);
        self.received_bye.store(false, Ordering::Release);
        if let Some(conn) = self.connection.take() {
            conn.close(0u32.into(), b"reset");
        }
    }

    pub fn try_recv_input(&mut self) -> Option<InputCommand> {
        self.input_rx.as_mut()?.try_recv().ok()
    }
    pub fn try_recv_clipboard(&mut self) -> Option<String> {
        self.clipboard_rx.as_mut()?.try_recv().ok()
    }
    pub fn try_recv_chat(&mut self) -> Option<String> {
        self.chat_rx.as_mut()?.try_recv().ok()
    }
    pub fn send_chat(&self, text: String) -> Result<(), String> {
        if text.is_empty() || text.len() > MAX_CHAT_BYTES {
            return Err("Mensaje de chat vacío o supera 2000 bytes".into());
        }
        let Some(ctrl) = self.control_send.clone() else {
            return Err("No hay viewer conectado".into());
        };
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(&mut s, &ControlMessage::ChatMessage { text }),
            )
            .await
            .map_err(|_| "Timeout enviando chat".to_string())?
        })
    }
    pub fn audio_sender(&self) -> Result<AudioSenderHandle, String> {
        let Some(conn) = self.connection.clone() else {
            return Err("No hay viewer conectado".into());
        };
        let allowed = self
            .negotiated
            .as_ref()
            .is_some_and(|n| n.granted_perms.audio);
        Ok(AudioSenderHandle {
            connection: conn,
            allowed,
            counters: self.counters.clone(),
        })
    }
    pub fn try_recv_file_event(
        &mut self,
    ) -> Option<Result<(std::path::PathBuf, files::TransferSummary), String>> {
        self.file_events_rx.as_mut()?.try_recv().ok()
    }
    /// Starts sequential low-priority file reception on subsequent bi-streams.
    /// Verifies `Action::Files` permission and directory validity before accepting streams.
    pub fn start_file_receiver(
        &mut self,
        session: codedesk_domain::Session,
        dest_dir: std::path::PathBuf,
    ) -> Result<(), String> {
        if self.file_events_rx.is_some() {
            return Err("El receptor de archivos ya está iniciado".into());
        }
        codedesk_application::authorize_file_transfer(&session)?;
        let meta = std::fs::symlink_metadata(&dest_dir)
            .map_err(|e| format!("Carpeta destino no accesible: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err("La ruta destino debe ser una carpeta real".into());
        }
        let Some(conn) = self.connection.clone() else {
            return Err("No hay viewer conectado".into());
        };
        let (tx, rx) = mpsc::channel(16);
        let counters = self.counters.clone();
        self.runtime.spawn(async move {
            loop {
                let Ok((mut send, mut recv)) = conn.accept_bi().await else {
                    break;
                };
                let res =
                    files::receive_file_stream(&session, &mut send, &mut recv, &dest_dir, false)
                        .await;
                if let Ok((_, summary)) = &res {
                    counters.files_received.fetch_add(1, Ordering::Relaxed);
                    counters
                        .file_bytes_received
                        .fetch_add(summary.bytes_transferred, Ordering::Relaxed);
                }
                let _ = tx.try_send(res);
            }
        });
        self.file_events_rx = Some(rx);
        Ok(())
    }
    pub fn send_clipboard(&self, text: String) -> Result<(), String> {
        if text.len() > MAX_CLIPBOARD_BYTES - 16 {
            return Err("Portapapeles supera el límite de 64 KiB".into());
        }
        let Some(ctrl) = self.control_send.clone() else {
            return Err("No hay viewer conectado".into());
        };
        let counters = self.counters.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(&mut s, &ControlMessage::ClipboardText { text }),
            )
            .await
            .map_err(|_| "Timeout enviando portapapeles".to_string())??;
            counters
                .clipboard_messages_sent
                .fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    }

    pub fn poll_keyframe_request(&self) -> Option<KeyframeReason> {
        self.keyframe_request
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .or_else(|| {
                self.need_idr_after_drop
                    .swap(false, Ordering::AcqRel)
                    .then_some(KeyframeReason::SequenceGap)
            })
    }

    pub fn is_closed(&self) -> bool {
        self.counters.peer_closed.load(Ordering::Acquire)
    }

    pub fn poll_latency_probe(&self) -> Option<(u16, Instant)> {
        self.pending_input_probe
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    pub fn restore_latency_probe(&self, probe: (u16, Instant)) {
        let mut slot = self
            .pending_input_probe
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            *slot = Some(probe);
        }
    }

    pub fn path_telemetry(&self) -> PathTelemetry {
        let mut tracker = self.path_tracker.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(conn) = self.connection.as_ref() {
            tracker.sample_connection(conn)
        } else {
            tracker.latest()
        }
    }

    pub fn send_video(
        &self,
        packet: &VideoPacket,
        codec: WireCodec,
    ) -> Result<Option<u64>, String> {
        self.send_video_with_probe(packet, codec, 0)
    }

    pub fn send_video_with_probe(
        &self,
        packet: &VideoPacket,
        codec: WireCodec,
        probe_id: u16,
    ) -> Result<Option<u64>, String> {
        if packet.bytes.is_empty() || packet.bytes.len() > MAX_VIDEO_PACKET_BYTES {
            return Err("Longitud de paquete H.264 inválida".into());
        }
        let Some(tx) = self.video_tx.as_ref() else {
            return Err("No hay viewer conectado".into());
        };
        if self.is_closed() {
            return Err("El viewer cerró la conexión".into());
        }
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let header = VideoFrameHeader {
            codec,
            keyframe: packet.keyframe,
            seq,
            timestamp_ms: packet.timestamp_ms,
            width: packet.width,
            height: packet.height,
            payload_len: packet.bytes.len() as u32,
            probe_id,
        };
        let hdr_bytes = header.encode().map_err(|e| e.to_string())?;
        let item = QueuedVideo {
            header: hdr_bytes,
            payload: packet.bytes.clone(),
            keyframe: packet.keyframe,
        };
        match tx.try_send(item) {
            Ok(()) => Ok(Some(seq)),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.counters
                    .frames_dropped_backpressure
                    .fetch_add(1, Ordering::Relaxed);
                self.need_idr_after_drop.store(true, Ordering::Release);
                Ok(None)
            }
            Err(mpsc::error::TrySendError::Closed(_)) => Err("El viewer cerró la conexión".into()),
        }
    }

    pub fn stats(&self) -> NetStats {
        self.counters.snapshot()
    }

    pub fn close(&mut self) {
        self.video_tx = None;
        let ctrl = self.control_send.take();
        let conn = self.connection.take();
        if let Some(c) = conn.as_ref() {
            let _ = self
                .path_tracker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .sample_connection(c);
        }
        let endpoint = self.endpoint.clone();
        self.runtime.block_on(async move {
            if let Some(ctrl) = ctrl {
                let mut s = ctrl.lock().await;
                let _ = timeout(
                    Duration::from_millis(250),
                    write_control(&mut s, &ControlMessage::Bye),
                )
                .await;
                let _ = s.finish();
            }
            if let Some(conn) = conn {
                conn.close(0u32.into(), b"bye");
            }
            let _ = timeout(Duration::from_millis(500), endpoint.close()).await;
        });
    }
}
impl Drop for HostSession {
    fn drop(&mut self) {
        self.close();
    }
}

enum AttemptOutcome {
    AuthFailed(String),
    Rejected(String),
    Closed,
    Idle,
}

/// Cancellation and observable consent state for interactive clients. No authentication
/// or permission decision can be changed through this handle.
#[derive(Default)]
pub struct ViewerConnectControl {
    pub cancelled: AtomicBool,
    pub consent_pending: AtomicBool,
}

async fn viewer_cancelled(control: &ViewerConnectControl) {
    while !control.cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn read_viewer_control(
    conn: &Connection,
    recv: &mut RecvStream,
) -> Result<ControlMessage, String> {
    read_control(recv).await.map_err(|error| {
        // A QUIC application close can overtake the final Reject stream bytes.
        // Preserve the host's existing close codes so clients display the correct error.
        match conn.close_reason() {
            Some(iroh::endpoint::ConnectionError::ApplicationClosed(reason))
                if reason.error_code == 7u32.into() =>
            {
                "Solicitud rechazada (7): consentimiento no otorgado".into()
            }
            Some(iroh::endpoint::ConnectionError::ApplicationClosed(reason))
                if reason.error_code == 6u32.into() =>
            {
                "Autenticación rechazada (6)".into()
            }
            _ => error,
        }
    })
}

pub struct ViewerSession {
    runtime: Runtime,
    endpoint: Endpoint,
    connection: Option<Connection>,
    control_send: Arc<tokio::sync::Mutex<SendStream>>,
    input_send: Option<Arc<tokio::sync::Mutex<SendStream>>>,
    video_rx: mpsc::Receiver<ReceivedFrame>,
    audio_rx: mpsc::Receiver<(WireAudioHeader, Vec<u8>)>,
    clipboard_rx: mpsc::Receiver<String>,
    chat_rx: mpsc::Receiver<String>,
    pong_rx: mpsc::Receiver<LatencyPongSample>,
    monitor_rx: mpsc::Receiver<MonitorEvent>,
    reconnect_token: Arc<Mutex<Option<[u8; 32]>>>,
    received_bye: Arc<AtomicBool>,
    counters: Arc<SharedCounters>,
    path_tracker: Arc<Mutex<PathTracker>>,
    pub negotiated: NegotiatedInfo,
}

impl ViewerSession {
    pub fn connect(
        ticket: &str,
        otp: &str,
        config: &NetConfig,
        connect_timeout: Duration,
    ) -> Result<Self, String> {
        Self::connect_with_resume(ticket, otp, config, connect_timeout, None)
    }

    pub fn connect_with_resume(
        ticket: &str,
        otp: &str,
        config: &NetConfig,
        connect_timeout: Duration,
        resume_token: Option<[u8; 32]>,
    ) -> Result<Self, String> {
        Self::connect_with_control(
            ticket,
            otp,
            config,
            connect_timeout,
            resume_token,
            &ViewerConnectControl::default(),
        )
    }

    pub fn connect_with_control(
        ticket: &str,
        otp: &str,
        config: &NetConfig,
        connect_timeout: Duration,
        resume_token: Option<[u8; 32]>,
        control: &ViewerConnectControl,
    ) -> Result<Self, String> {
        control.consent_pending.store(false, Ordering::Release);
        config.validate()?;
        let addr = parse_ticket(ticket)?;
        let runtime = new_runtime()?;
        let endpoint = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = viewer_cancelled(control) => Err("Conexión cancelada".to_owned()),
                result = bind_endpoint(config.use_relay, config.secret_key) => result,
            }
        })?;
        let viewer_id = endpoint.id().to_string();
        let host_id = addr.id.to_string();
        let pake = PakeViewer::start(otp, &viewer_id, &host_id)?;
        let viewer_pake_msg = pake.outbound_msg().to_vec();
        let requested_perms = perms_to_bits(config.permissions) | PERM_VIEW;

        let cfg = config.clone();
        let dial_ep = endpoint.clone();
        let handshake = async move {
            let conn = timeout(connect_timeout, dial_ep.connect(addr, ALPN))
                .await
                .map_err(|_| "Timeout conectando al host iroh".to_string())?
                .map_err(|e| format!("Conexión iroh fallida: {e}"))?;
            let peer_id = conn.remote_id().to_string();
            if peer_id != host_id {
                return Err("La identidad Ed25519 del host no coincide con el ticket".into());
            }
            let (mut send_ctrl, mut recv_ctrl) = timeout(Duration::from_secs(5), conn.open_bi())
                .await
                .map_err(|_| "Timeout abriendo canal de control".to_string())?
                .map_err(|e| format!("Error abriendo canal de control: {e}"))?;
            let hello = ControlMessage::Hello {
                version: VERSION,
                codecs: cfg.codecs,
                max_width: cfg.max_width,
                max_height: cfg.max_height,
                max_fps: cfg.max_fps,
                bitrate_kbps: cfg.bitrate_kbps,
                requested_perms,
                pake_msg: viewer_pake_msg.clone(),
                peer_info: cfg.local_peer_info,
            };
            write_control(&mut send_ctrl, &hello).await?;
            let reply = timeout(
                Duration::from_secs(5),
                read_viewer_control(&conn, &mut recv_ctrl),
            )
            .await
            .map_err(|_| "Timeout esperando respuesta de negociación".to_string())??;
            let ControlMessage::Negotiated {
                version,
                codec,
                width,
                height,
                fps,
                bitrate_kbps,
                granted_perms,
                pake_msg: host_pake_msg,
            } = reply
            else {
                return match reply {
                    ControlMessage::Reject { message, code, .. } => {
                        Err(format!("El host rechazó la sesión ({code}): {message}"))
                    }
                    other => Err(format!("Respuesta inesperada del host: {other:?}")),
                };
            };
            if version != VERSION {
                return Err("Versión incompatible del host".into());
            }
            if (granted_perms & !requested_perms) != 0 {
                return Err("El host intentó otorgar permisos no solicitados".into());
            }
            let (viewer_mac, expected_host_mac) = pake.finish(AuthTranscript {
                version: VERSION,
                viewer_id: &viewer_id,
                host_id: &peer_id,
                requested_perms,
                granted_perms,
                viewer_msg: &viewer_pake_msg,
                host_msg: &host_pake_msg,
            })?;
            write_control(
                &mut send_ctrl,
                &ControlMessage::AuthConfirm { mac: viewer_mac },
            )
            .await?;
            let host_confirm = timeout(
                Duration::from_secs(5),
                read_viewer_control(&conn, &mut recv_ctrl),
            )
            .await
            .map_err(|_| "Timeout esperando confirmación PAKE del host".to_string())??;
            match host_confirm {
                ControlMessage::AuthConfirm { mac } => {
                    if !verify_mac(&expected_host_mac, &mac) {
                        conn.close(6u32.into(), b"host-auth-failed");
                        return Err("La confirmación PAKE del host no coincide".into());
                    }
                }
                ControlMessage::Reject { message, code, .. } => {
                    return Err(format!("Autenticación rechazada ({code}): {message}"));
                }
                other => return Err(format!("Confirmación PAKE inesperada: {other:?}")),
            }
            let mut auth_ok = timeout(
                Duration::from_secs(5),
                read_viewer_control(&conn, &mut recv_ctrl),
            )
            .await
            .map_err(|_| "Timeout esperando AuthOk".to_string())??;
            if let ControlMessage::ResumeChallenge { nonce } = auth_ok {
                let mac = resume_token
                    .map(|tok| compute_resume_proof(&tok, &nonce, &expected_host_mac))
                    .unwrap_or([0u8; 32]);
                write_control(&mut send_ctrl, &ControlMessage::ResumeProof { mac }).await?;
                auth_ok = timeout(
                    Duration::from_secs(5),
                    read_viewer_control(&conn, &mut recv_ctrl),
                )
                .await
                .map_err(|_| "Timeout esperando resultado de reconexión".to_string())??;
            }
            if auth_ok == ControlMessage::ConsentPending {
                control.consent_pending.store(true, Ordering::Release);
                auth_ok = timeout(
                    Duration::from_secs(75),
                    read_viewer_control(&conn, &mut recv_ctrl),
                )
                .await
                .map_err(|_| "Timeout esperando consentimiento del host".to_owned())??;
            }
            if auth_ok != ControlMessage::AuthOk {
                return match auth_ok {
                    ControlMessage::Reject { message, code, .. } => {
                        Err(format!("Solicitud rechazada ({code}): {message}"))
                    }
                    _ => Err("El host no confirmó AuthOk".into()),
                };
            }

            // Open dedicated high-priority reliable input stream after auth succeeds.
            let input_stream = conn
                .open_uni()
                .await
                .map_err(|e| format!("No se pudo abrir stream de input: {e}"))?;
            let _ = input_stream.set_priority(10);

            Ok::<_, String>((
                conn,
                send_ctrl,
                recv_ctrl,
                Some(Arc::new(tokio::sync::Mutex::new(input_stream))),
                NegotiatedInfo {
                    codec,
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                    granted_perms: bits_to_perms(granted_perms),
                    peer_id,
                },
            ))
        };
        let result = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = viewer_cancelled(control) => Err("Conexión cancelada".to_owned()),
                result = handshake => result,
            }
        });
        let (conn, send_ctrl, mut recv_ctrl, input_send, negotiated) = match result {
            Ok(connected) => connected,
            Err(error) => {
                runtime.block_on(async {
                    let _ = timeout(Duration::from_millis(500), endpoint.close()).await;
                });
                return Err(error);
            }
        };

        let counters = Arc::new(SharedCounters::default());
        let (video_tx, video_rx) = mpsc::channel(8);
        let (audio_tx, audio_rx) = mpsc::channel(16);
        let (clip_tx, clip_rx) = mpsc::channel(8);
        let (chat_tx, chat_rx) = mpsc::channel(32);
        let (pong_tx, pong_rx) = mpsc::channel(32);
        let (mon_tx, mon_rx) = mpsc::channel(16);
        let reconnect_token = Arc::new(Mutex::new(None));
        let received_bye = Arc::new(AtomicBool::new(false));

        if negotiated.granted_perms.audio {
            let conn_aud = conn.clone();
            let counters_aud = counters.clone();
            runtime.spawn(async move {
                while let Ok(datagram) = conn_aud.read_datagram().await {
                    if datagram.len() <= AUDIO_HEADER_LEN {
                        continue;
                    }
                    let Ok(hdr_bytes) =
                        <[u8; AUDIO_HEADER_LEN]>::try_from(&datagram[..AUDIO_HEADER_LEN])
                    else {
                        continue;
                    };
                    let Ok(header) = WireAudioHeader::decode(&hdr_bytes) else {
                        continue;
                    };
                    let payload = &datagram[AUDIO_HEADER_LEN..];
                    if payload.len() != header.payload_len as usize {
                        continue;
                    }
                    counters_aud
                        .audio_packets_received
                        .fetch_add(1, Ordering::Relaxed);
                    let _ = audio_tx.try_send((header, payload.to_vec()));
                }
            });
        }

        let conn_vid = conn.clone();
        let counters_vid = counters.clone();
        runtime.spawn(async move {
            loop {
                let recv = match conn_vid.accept_uni().await {
                    Ok(stream) => stream,
                    Err(_) => {
                        counters_vid.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                };
                match read_video_stream(recv).await {
                    Ok(frame) => {
                        counters_vid.frames_received.fetch_add(1, Ordering::Relaxed);
                        if frame.header.keyframe {
                            counters_vid
                                .keyframes_received
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        counters_vid.bytes_received.fetch_add(
                            (VIDEO_HEADER_LEN + frame.packet.bytes.len()) as u64,
                            Ordering::Relaxed,
                        );
                        if video_tx.send(frame).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => {
                        counters_vid.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                }
            }
        });

        let counters_ctrl = counters.clone();
        let token_store = reconnect_token.clone();
        let bye_flag = received_bye.clone();
        runtime.spawn(async move {
            loop {
                match read_control(&mut recv_ctrl).await {
                    Ok(ControlMessage::ClipboardText { text }) => {
                        if text.len() <= MAX_CLIPBOARD_BYTES {
                            counters_ctrl
                                .clipboard_messages_received
                                .fetch_add(1, Ordering::Relaxed);
                            let _ = clip_tx.try_send(text);
                        }
                    }
                    Ok(ControlMessage::ChatMessage { text }) => {
                        if !text.is_empty() && text.len() <= MAX_CHAT_BYTES {
                            let _ = chat_tx.try_send(text);
                        }
                    }
                    Ok(ControlMessage::LatencyPong {
                        probe_id,
                        sent_at_us,
                        host_processing_us,
                    }) => {
                        let _ = pong_tx.try_send(LatencyPongSample {
                            probe_id,
                            sent_at_us,
                            host_processing_us,
                        });
                    }
                    Ok(ControlMessage::MonitorList {
                        active_index,
                        monitors,
                    }) => {
                        let _ = mon_tx.try_send(MonitorEvent::List {
                            active_index,
                            monitors,
                        });
                    }
                    Ok(ControlMessage::MonitorChanged {
                        active_index,
                        width,
                        height,
                        ok,
                        message,
                    }) => {
                        let _ = mon_tx.try_send(MonitorEvent::Changed {
                            active_index,
                            width,
                            height,
                            ok,
                            message,
                        });
                    }
                    Ok(ControlMessage::ReconnectGrant { token, .. }) => {
                        *token_store.lock().unwrap_or_else(|p| p.into_inner()) = Some(token);
                    }
                    Ok(ControlMessage::Bye) => {
                        bye_flag.store(true, Ordering::Release);
                        counters_ctrl.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                    Err(_) => {
                        counters_ctrl.peer_closed.store(true, Ordering::Release);
                        break;
                    }
                    Ok(_) => {}
                }
            }
        });

        Ok(Self {
            runtime,
            endpoint,
            connection: Some(conn),
            control_send: Arc::new(tokio::sync::Mutex::new(send_ctrl)),
            input_send,
            video_rx,
            audio_rx,
            clipboard_rx: clip_rx,
            chat_rx,
            pong_rx,
            monitor_rx: mon_rx,
            reconnect_token,
            received_bye,
            counters,
            path_tracker: Arc::new(Mutex::new(PathTracker::default())),
            negotiated,
        })
    }

    pub fn recv_video(&mut self, wait_timeout: Duration) -> Result<Option<ReceivedFrame>, String> {
        let result = self
            .runtime
            .block_on(async { timeout(wait_timeout, self.video_rx.recv()).await });
        match result {
            Ok(Some(frame)) => Ok(Some(frame)),
            Ok(None) => {
                self.counters.peer_closed.store(true, Ordering::Release);
                Ok(None)
            }
            Err(_) => Ok(None),
        }
    }

    pub fn send_input(&self, command: &InputCommand) -> Result<(), String> {
        let Some(stream) = self.input_send.clone() else {
            return Err("Stream de input no disponible".into());
        };
        let framed = domain_to_wire_input(command)
            .encode()
            .map_err(|e| e.to_string())?;
        let counters = self.counters.clone();
        self.runtime.block_on(async move {
            let mut s = stream.lock().await;
            timeout(Duration::from_secs(2), s.write_all(&framed))
                .await
                .map_err(|_| "Timeout enviando input".to_string())?
                .map_err(|e| format!("Error enviando input: {e}"))?;
            counters.input_events_sent.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    }

    pub fn send_clipboard(&self, text: String) -> Result<(), String> {
        if text.len() > MAX_CLIPBOARD_BYTES - 16 {
            return Err("Portapapeles supera el límite de 64 KiB".into());
        }
        let ctrl = self.control_send.clone();
        let counters = self.counters.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(&mut s, &ControlMessage::ClipboardText { text }),
            )
            .await
            .map_err(|_| "Timeout enviando portapapeles".to_string())??;
            counters
                .clipboard_messages_sent
                .fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    }

    pub fn try_recv_clipboard(&mut self) -> Option<String> {
        self.clipboard_rx.try_recv().ok()
    }

    pub fn try_recv_chat(&mut self) -> Option<String> {
        self.chat_rx.try_recv().ok()
    }

    pub fn send_chat(&self, text: String) -> Result<(), String> {
        if text.is_empty() || text.len() > MAX_CHAT_BYTES {
            return Err("Mensaje de chat vacío o supera 2000 bytes".into());
        }
        let ctrl = self.control_send.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(&mut s, &ControlMessage::ChatMessage { text }),
            )
            .await
            .map_err(|_| "Timeout enviando chat".to_string())?
        })
    }

    pub fn try_recv_audio(&mut self) -> Option<(WireAudioHeader, Vec<u8>)> {
        self.audio_rx.try_recv().ok()
    }

    pub fn file_sender(&self) -> Result<FileSenderHandle, String> {
        let Some(conn) = self.connection.clone() else {
            return Err("Conexión cerrada".into());
        };
        Ok(FileSenderHandle {
            runtime: self.runtime.handle().clone(),
            connection: conn,
            allowed: self.negotiated.granted_perms.files,
        })
    }

    pub fn request_keyframe(
        &self,
        reason: KeyframeReason,
        last_good_seq: u64,
    ) -> Result<(), String> {
        let ctrl = self.control_send.clone();
        let counters = self.counters.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(
                    &mut s,
                    &ControlMessage::RequestKeyframe {
                        reason,
                        last_good_seq,
                    },
                ),
            )
            .await
            .map_err(|_| "Timeout enviando RequestKeyframe".to_string())??;
            counters
                .keyframe_requests_sent
                .fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    }

    pub fn is_closed(&self) -> bool {
        self.counters.peer_closed.load(Ordering::Acquire)
    }

    pub fn stats(&self) -> NetStats {
        self.counters.snapshot()
    }

    pub fn send_input_probe(&self, probe_id: u16) -> Result<(), String> {
        let Some(stream) = self.input_send.clone() else {
            return Err("Stream de input no disponible".into());
        };
        let framed = WireInput::LatencyProbe { probe_id }
            .encode()
            .map_err(|e| e.to_string())?;
        let counters = self.counters.clone();
        self.runtime.block_on(async move {
            let mut s = stream.lock().await;
            timeout(Duration::from_secs(2), s.write_all(&framed))
                .await
                .map_err(|_| "Timeout enviando sonda de input".to_string())?
                .map_err(|e| format!("Error enviando sonda de input: {e}"))?;
            counters.input_probes_sent.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
    }

    pub fn send_latency_ping(&self, probe_id: u32, sent_at_us: u64) -> Result<(), String> {
        let ctrl = self.control_send.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(1),
                write_control(
                    &mut s,
                    &ControlMessage::LatencyPing {
                        probe_id,
                        sent_at_us,
                    },
                ),
            )
            .await
            .map_err(|_| "Timeout enviando ping de latencia".to_string())?
        })
    }

    pub fn try_recv_latency_pong(&mut self) -> Option<LatencyPongSample> {
        self.pong_rx.try_recv().ok()
    }

    pub fn try_recv_monitor_event(&mut self) -> Option<MonitorEvent> {
        self.monitor_rx.try_recv().ok()
    }

    pub fn send_switch_monitor(&self, index: u8) -> Result<(), String> {
        let ctrl = self.control_send.clone();
        self.runtime.block_on(async move {
            let mut s = ctrl.lock().await;
            timeout(
                Duration::from_secs(2),
                write_control(&mut s, &ControlMessage::SwitchMonitor { index }),
            )
            .await
            .map_err(|_| "Timeout solicitando cambio de monitor".to_string())?
        })
    }

    pub fn take_reconnect_token(&self) -> Option<[u8; 32]> {
        self.reconnect_token
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    pub fn received_bye(&self) -> bool {
        self.received_bye.load(Ordering::Acquire)
    }

    pub fn path_telemetry(&self) -> PathTelemetry {
        let mut tracker = self.path_tracker.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(conn) = self.connection.as_ref() {
            tracker.sample_connection(conn)
        } else {
            tracker.latest()
        }
    }

    pub fn close(&mut self) {
        if let Some(mut tok) = self
            .reconnect_token
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            tok.fill(0);
        }
        if let Some(conn) = self.connection.take() {
            let _ = self
                .path_tracker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .sample_connection(&conn);
            let ctrl = self.control_send.clone();
            let input = self.input_send.take();
            let endpoint = self.endpoint.clone();
            self.runtime.block_on(async move {
                if let Some(inp) = input {
                    let mut s = inp.lock().await;
                    let _ = s.finish();
                }
                let mut s = ctrl.lock().await;
                let _ = timeout(
                    Duration::from_millis(250),
                    write_control(&mut s, &ControlMessage::Bye),
                )
                .await;
                let _ = s.finish();
                conn.close(0u32.into(), b"bye");
                let _ = timeout(Duration::from_millis(500), endpoint.close()).await;
            });
        }
    }
}
impl Drop for ViewerSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone)]
pub struct AudioSenderHandle {
    connection: Connection,
    allowed: bool,
    counters: Arc<SharedCounters>,
}
impl AudioSenderHandle {
    /// Sends an encoded audio packet as a QUIC datagram (zero head-of-line blocking).
    /// Returns `Ok(false)` when dropped cleanly due to MTU or buffer limits.
    pub fn send_audio(&self, header: &WireAudioHeader, payload: &[u8]) -> Result<bool, String> {
        if !self.allowed {
            return Err("El host no otorgó permiso de audio".into());
        }
        let hdr = header.encode().map_err(|e| e.to_string())?;
        if payload.len() != header.payload_len as usize {
            return Err("Longitud de payload de audio inconsistente".into());
        }
        let total = AUDIO_HEADER_LEN + payload.len();
        let max_dgram = self.connection.max_datagram_size().unwrap_or(1200);
        if total > max_dgram {
            return Ok(false);
        }
        let mut buf = Vec::with_capacity(total);
        buf.extend_from_slice(&hdr);
        buf.extend_from_slice(payload);
        match self.connection.send_datagram(buf.into()) {
            Ok(()) => {
                self.counters
                    .audio_packets_sent
                    .fetch_add(1, Ordering::Relaxed);
                Ok(true)
            }
            Err(_) => Ok(false),
        }
    }
}

#[derive(Clone)]
pub struct FileSenderHandle {
    runtime: tokio::runtime::Handle,
    connection: Connection,
    allowed: bool,
}
impl FileSenderHandle {
    /// Streams a file over a dedicated low-priority QUIC bi-stream without blocking video.
    pub fn send_file(
        &self,
        transfer_id: u64,
        source_path: &std::path::Path,
    ) -> Result<files::TransferSummary, String> {
        self.send_file_with_progress(transfer_id, source_path, |_, _, _| {})
    }

    pub fn send_file_with_progress(
        &self,
        transfer_id: u64,
        source_path: &std::path::Path,
        progress: impl FnMut(&str, u64, u64) + Send,
    ) -> Result<files::TransferSummary, String> {
        if !self.allowed {
            return Err("El host no otorgó permiso de archivos".into());
        }
        let conn = self.connection.clone();
        let path = source_path.to_path_buf();
        self.runtime.block_on(async move {
            let (mut send, mut recv) = timeout(Duration::from_secs(5), conn.open_bi())
                .await
                .map_err(|_| "Timeout abriendo canal de archivo".to_string())?
                .map_err(|e| format!("No se pudo abrir canal de archivo: {e}"))?;
            let summary = files::send_file_stream_with_progress(
                &mut send,
                &mut recv,
                transfer_id,
                &path,
                progress,
            )
            .await?;
            let _ = send.finish();
            Ok(summary)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_application::{apply_clipboard_text, handle_input};
    use codedesk_domain::{Clipboard, DeviceId, InputInjector, Session};
    use codedesk_protocol::{FrameDecision, VideoReorderGuard};

    fn config(codecs: Vec<WireCodec>, permissions: Permissions) -> NetConfig {
        NetConfig {
            use_relay: false,
            secret_key: None,
            codecs,
            max_width: 1920,
            max_height: 1080,
            max_fps: 30,
            bitrate_kbps: 8000,
            permissions,
            local_peer_info: WirePeerInfo::default(),
        }
    }

    #[test]
    fn persistent_secret_key_keeps_endpoint_id_and_redacts_debug() {
        let key_a = [0x11u8; 32];
        let key_b = [0x22u8; 32];
        let mut cfg = config(vec![WireCodec::H264Software], Permissions::VIEW);
        cfg.secret_key = Some(key_a);
        let dbg = format!("{cfg:?}");
        assert!(dbg.contains("[redacted]"));
        assert!(!dbg.contains("17, 17"));

        let mut h1 = HostSession::bind(cfg.clone(), "TEST2345".into()).unwrap();
        let id1 = h1.endpoint_id();
        h1.close();

        let mut h2 = HostSession::bind(cfg, "TEST2345".into()).unwrap();
        let id2 = h2.endpoint_id();
        h2.close();
        assert_eq!(id1, id2);

        let mut cfg_b = config(vec![WireCodec::H264Software], Permissions::VIEW);
        cfg_b.secret_key = Some(key_b);
        let mut h3 = HostSession::bind(cfg_b, "TEST2345".into()).unwrap();
        let id3 = h3.endpoint_id();
        h3.close();
        assert_ne!(id1, id3);
    }

    fn packet(seq_byte: u8, keyframe: bool) -> VideoPacket {
        VideoPacket {
            bytes: vec![0, 0, 0, 1, seq_byte, 42],
            width: 640,
            height: 360,
            keyframe,
            timestamp_ms: seq_byte as u64 * 33,
        }
    }

    #[derive(Default)]
    struct SpyInput {
        events: Vec<InputCommand>,
    }
    impl InputInjector for SpyInput {
        fn move_pointer(&mut self, _: i32, _: i32) -> Result<(), String> {
            Ok(())
        }
        fn inject(&mut self, cmd: &InputCommand) -> Result<(), String> {
            self.events.push(cmd.clone());
            Ok(())
        }
    }
    #[derive(Default)]
    struct SpyClipboard {
        text: Option<String>,
    }
    impl Clipboard for SpyClipboard {
        fn read_text(&mut self) -> Result<Option<String>, String> {
            Ok(self.text.clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), String> {
            self.text = Some(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn iroh_loopback_authenticates_recovers_idr_and_enforces_input_clipboard() {
        let otp = codedesk_infra_crypto::generate_otp().unwrap();
        let perms = Permissions {
            clipboard: true,
            ..Permissions::CONTROL
        };
        let mut host = HostSession::bind(
            config(
                vec![WireCodec::H264Hardware, WireCodec::H264Software],
                perms,
            ),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let viewer_cfg = config(
            vec![WireCodec::H264Software, WireCodec::H264Hardware],
            perms,
        );

        let accept_thread = std::thread::spawn(move || {
            let info = host.accept_viewer(Duration::from_secs(10)).unwrap();
            assert_eq!(info.codec, WireCodec::H264Hardware);
            assert!(info.granted_perms.input && info.granted_perms.clipboard);

            let local = DeviceId::parse("482917305").unwrap();
            let peer = DeviceId::parse("731204556").unwrap();
            let mut domain_session = Session::request(&local, peer, info.granted_perms).unwrap();
            domain_session.authenticate().unwrap();
            domain_session.accept(info.granted_perms).unwrap();
            let mut injector = SpyInput::default();
            let mut clipboard = SpyClipboard::default();

            assert_eq!(
                host.send_video(&packet(1, true), info.codec).unwrap(),
                Some(0)
            );
            assert_eq!(
                host.send_video(&packet(2, false), info.codec).unwrap(),
                Some(1)
            );
            host.next_seq.fetch_add(1, Ordering::Relaxed);
            assert_eq!(
                host.send_video(&packet(4, false), info.codec).unwrap(),
                Some(3)
            );

            let deadline = Instant::now() + Duration::from_secs(5);
            let mut got_req = None;
            let mut got_chat = None;
            while (got_req.is_none()
                || injector.events.len() < 2
                || clipboard.text.is_none()
                || got_chat.is_none())
                && Instant::now() < deadline
            {
                if got_req.is_none() {
                    got_req = host.poll_keyframe_request();
                }
                while let Some(cmd) = host.try_recv_input() {
                    handle_input(&domain_session, &mut injector, &cmd).unwrap();
                }
                while let Some(text) = host.try_recv_clipboard() {
                    apply_clipboard_text(&domain_session, &mut clipboard, &text).unwrap();
                }
                if got_chat.is_none() {
                    got_chat = host.try_recv_chat();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(got_req, Some(KeyframeReason::SequenceGap));
            assert_eq!(injector.events.len(), 2);
            assert_eq!(clipboard.text.as_deref(), Some("Hola ñandú P2P"));
            assert_eq!(got_chat.as_deref(), Some("Hola desde viewer"));
            host.send_chat("Hola desde host".into()).unwrap();
            let probe = {
                let deadline = Instant::now() + Duration::from_secs(3);
                loop {
                    if let Some(p) = host.poll_latency_probe() {
                        break Some(p);
                    }
                    if Instant::now() >= deadline {
                        break None;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            .expect("expected input latency probe");
            assert_eq!(probe.0, 77);
            assert_eq!(
                host.send_video_with_probe(&packet(5, true), info.codec, probe.0)
                    .unwrap(),
                Some(4)
            );
            std::thread::sleep(Duration::from_millis(200));
            let stats = host.stats();
            assert_eq!(stats.keyframe_requests_received, 1);
            assert_eq!(stats.keyframes_sent, 2);
            assert_eq!(stats.input_events_received, 2);
            assert_eq!(stats.input_probes_received, 1);
            assert_eq!(host.path_telemetry().path_kind, PathKind::Direct);
            host.close();
        });

        let mut viewer =
            ViewerSession::connect(&ticket, &otp, &viewer_cfg, Duration::from_secs(10)).unwrap();
        assert_eq!(viewer.negotiated.codec, WireCodec::H264Hardware);
        let mut guard = VideoReorderGuard::default();

        let f0 = viewer.recv_video(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(
            guard.evaluate(f0.header.seq, f0.header.keyframe),
            FrameDecision::Accept
        );
        let f1 = viewer.recv_video(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(
            guard.evaluate(f1.header.seq, f1.header.keyframe),
            FrameDecision::Accept
        );
        let f3 = viewer.recv_video(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(
            guard.evaluate(f3.header.seq, f3.header.keyframe),
            FrameDecision::DropAwaitKeyframe { request_idr: true }
        );
        viewer
            .request_keyframe(KeyframeReason::SequenceGap, guard.last_good_seq())
            .unwrap();
        viewer
            .send_input(&InputCommand::PointerMoveNorm { x: 1000, y: 2000 })
            .unwrap();
        viewer
            .send_input(&InputCommand::Text {
                text: "áéíóúñ".into(),
            })
            .unwrap();
        viewer.send_clipboard("Hola ñandú P2P".into()).unwrap();
        viewer.send_chat("Hola desde viewer".into()).unwrap();
        viewer.send_latency_ping(99, 123_456).unwrap();
        viewer.send_input_probe(77).unwrap();

        let f4 = viewer.recv_video(Duration::from_secs(5)).unwrap().unwrap();
        assert!(f4.header.keyframe);
        assert_eq!(f4.header.probe_id, 77);
        assert_eq!(
            guard.evaluate(f4.header.seq, f4.header.keyframe),
            FrameDecision::Accept
        );
        let chat_deadline = Instant::now() + Duration::from_secs(3);
        let mut host_chat = None;
        let mut got_pong = None;
        while (host_chat.is_none() || got_pong.is_none()) && Instant::now() < chat_deadline {
            if host_chat.is_none() {
                host_chat = viewer.try_recv_chat();
            }
            if got_pong.is_none() {
                got_pong = viewer.try_recv_latency_pong();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(host_chat.as_deref(), Some("Hola desde host"));
        let pong = got_pong.expect("expected latency pong");
        assert_eq!(pong.probe_id, 99);
        assert_eq!(pong.sent_at_us, 123_456);
        assert_eq!(viewer.path_telemetry().path_kind, PathKind::Direct);
        viewer.close();
        accept_thread.join().unwrap();
    }

    #[test]
    fn authenticated_peer_cannot_complete_until_local_consent_and_rejection_keeps_host_alive() {
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            "TEST2345".into(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let (request_tx, request_rx) = std::sync::mpsc::channel();
        let (decision_tx, decision_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let info = host
                .accept_viewer_with_consent(
                    Some(Duration::from_secs(20)),
                    &mut |request: &IncomingRequest| {
                        assert_eq!(request.permissions, Permissions::VIEW);
                        request_tx.send(request.peer_id.clone()).unwrap();
                        Ok(decision_rx
                            .recv_timeout(Duration::from_secs(5))
                            .unwrap_or(false))
                    },
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert!(!info.granted_perms.input);
            std::thread::sleep(Duration::from_millis(250));
            host.close();
        });
        for accepted in [false, true] {
            let ticket = ticket.clone();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let viewer = std::thread::spawn(move || {
                let session = ViewerSession::connect(
                    &ticket,
                    "TEST2345",
                    &config(vec![WireCodec::H264Software], Permissions::CONTROL),
                    Duration::from_secs(5),
                );
                done_tx.send(session.is_ok()).unwrap();
                if let Ok(mut session) = session {
                    session.close();
                }
            });
            assert_eq!(
                request_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .len(),
                64
            );
            assert!(
                done_rx.recv_timeout(Duration::from_millis(200)).is_err(),
                "no access while consent is pending"
            );
            decision_tx.send(accepted).unwrap();
            assert_eq!(
                done_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                accepted
            );
            viewer.join().unwrap();
        }
        worker.join().unwrap();
    }

    #[test]
    fn peer_disconnect_during_pending_consent_dismisses_prompt_and_keeps_host_alive() {
        struct PendingThenReset {
            pending: bool,
            started: std::sync::mpsc::Sender<()>,
            rejected: std::sync::mpsc::Sender<()>,
        }
        impl ConsentHandler for PendingThenReset {
            fn approve(&mut self, _: &IncomingRequest) -> Result<bool, String> {
                unreachable!("non-blocking path should be used");
            }
            fn start_request(&mut self, _: &IncomingRequest) -> Result<Option<bool>, String> {
                self.pending = true;
                let _ = self.started.send(());
                Ok(None)
            }
            fn poll_request(&mut self) -> Result<ConsentPoll, String> {
                Ok(ConsentPoll::Pending)
            }
            fn rejected(&mut self) {
                if self.pending {
                    self.pending = false;
                    let _ = self.rejected.send(());
                }
            }
        }
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            "TEST2345".into(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (rejected_tx, rejected_rx) = std::sync::mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_worker = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let mut handler = PendingThenReset {
                pending: false,
                started: started_tx,
                rejected: rejected_tx,
            };
            host.accept_viewer_with_consent(
                Some(Duration::from_secs(10)),
                &mut handler,
                &cancel_worker,
            )
        });
        let viewer = std::thread::spawn(move || {
            let _ = ViewerSession::connect(
                &ticket,
                "TEST2345",
                &config(vec![WireCodec::H264Software], Permissions::VIEW),
                Duration::from_secs(5),
            );
        });
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // Cancel the host wait after seeing ConsentPending; ensure prompt dismissal triggers quickly.
        std::thread::sleep(Duration::from_millis(50));
        cancelled.store(true, Ordering::Release);
        rejected_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(worker.join().unwrap().is_err());
        viewer.join().unwrap();
    }

    #[test]
    fn host_survives_rejected_peer_and_three_wrong_passwords_then_authenticates() {
        let otp = "TEST2345".to_owned();
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let (stop, stopped) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let info = host.accept_viewer_until(None).unwrap();
            assert_eq!(host.stats().auth_failures, 3);
            assert!(!info.granted_perms.input);
            stopped.recv_timeout(Duration::from_secs(5)).unwrap();
            host.close();
        });
        assert!(
            ViewerSession::connect(
                &ticket,
                &otp,
                &config(vec![WireCodec::H264Hardware], Permissions::VIEW),
                Duration::from_secs(10)
            )
            .is_err()
        );
        for _ in 0..3 {
            assert!(
                ViewerSession::connect(
                    &ticket,
                    "WRNG9999",
                    &config(vec![WireCodec::H264Software], Permissions::VIEW),
                    Duration::from_secs(10)
                )
                .is_err()
            );
        }
        let began = Instant::now();
        let mut viewer = ViewerSession::connect(
            &ticket,
            &otp,
            &config(vec![WireCodec::H264Software], Permissions::CONTROL),
            Duration::from_secs(15),
        )
        .unwrap();
        assert!(
            began.elapsed() >= Duration::from_secs(4),
            "third failure must impose the progressive delay"
        );
        assert!(!viewer.negotiated.granted_perms.input);
        stop.send(()).unwrap();
        viewer.close();
        worker.join().unwrap();
    }

    #[test]
    fn iroh_rejects_wrong_otp_and_view_only_blocks_input() {
        let otp = "TEST2345".to_string();
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let t = std::thread::spawn(move || host.accept_viewer(Duration::from_secs(5)));
        let res = ViewerSession::connect(
            &ticket,
            "WRNG9999",
            &config(vec![WireCodec::H264Software], Permissions::CONTROL),
            Duration::from_secs(5),
        );
        assert!(res.is_err());
        assert!(t.join().unwrap().is_err());

        // Right OTP on VIEW-only host must NEVER grant input permission.
        let mut host2 = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket2 = host2.ticket().unwrap();
        let t2 = std::thread::spawn(move || {
            let info = host2.accept_viewer(Duration::from_secs(5)).unwrap();
            assert!(!info.granted_perms.input);
            let local = DeviceId::parse("482917305").unwrap();
            let peer = DeviceId::parse("731204556").unwrap();
            let mut s = Session::request(&local, peer, info.granted_perms).unwrap();
            s.authenticate().unwrap();
            s.accept(info.granted_perms).unwrap();
            let mut spy = SpyInput::default();
            let deadline = Instant::now() + Duration::from_millis(400);
            while Instant::now() < deadline {
                if let Some(cmd) = host2.try_recv_input() {
                    assert!(handle_input(&s, &mut spy, &cmd).is_err());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(spy.events.is_empty());
            host2.close();
        });
        let mut v2 = ViewerSession::connect(
            &ticket2,
            &otp,
            &config(vec![WireCodec::H264Software], Permissions::CONTROL),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(!v2.negotiated.granted_perms.input);
        let _ = v2.send_input(&InputCommand::PointerButton {
            button: PointerButton::Left,
            pressed: true,
        });
        std::thread::sleep(Duration::from_millis(200));
        v2.close();
        t2.join().unwrap();
    }

    #[test]
    fn iroh_rejects_incompatible_codec_list() {
        let otp = "CODEC234".to_string();
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Hardware], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let t = std::thread::spawn(move || host.accept_viewer(Duration::from_secs(5)));
        let viewer_res = ViewerSession::connect(
            &ticket,
            &otp,
            &config(vec![WireCodec::H264Software], Permissions::VIEW),
            Duration::from_secs(5),
        );
        assert!(viewer_res.is_err());
        assert!(t.join().unwrap().is_err());
    }

    #[test]
    fn host_and_viewer_transfer_file_over_authenticated_session() {
        let root = std::env::temp_dir().join(format!(
            "codedesk-session-files-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dst = root.join("rx");
        std::fs::create_dir_all(&dst).unwrap();
        let src = root.join("envio_ñ.txt");
        let payload = b"contenido P2P verificado con BLAKE3 y SPAKE2";
        std::fs::write(&src, payload).unwrap();

        let otp = codedesk_infra_crypto::generate_otp().unwrap();
        let perms = Permissions {
            screen: true,
            input: false,
            clipboard: false,
            files: true,
            audio: false,
        };
        let mut host =
            HostSession::bind(config(vec![WireCodec::H264Software], perms), otp.clone()).unwrap();
        let ticket = host.ticket().unwrap();
        let dst_clone = dst.clone();
        let t = std::thread::spawn(move || {
            let info = host.accept_viewer(Duration::from_secs(5)).unwrap();
            assert!(info.granted_perms.files);
            let local = DeviceId::parse("482917305").unwrap();
            let peer = DeviceId::parse("731204556").unwrap();
            let mut s = Session::request(&local, peer, info.granted_perms).unwrap();
            s.authenticate().unwrap();
            s.accept(info.granted_perms).unwrap();
            host.start_file_receiver(s, dst_clone).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut received = None;
            while received.is_none() && Instant::now() < deadline {
                received = host.try_recv_file_event();
                std::thread::sleep(Duration::from_millis(10));
            }
            let (path, summary) = received.unwrap().unwrap();
            assert_eq!(std::fs::read(path).unwrap(), payload);
            assert_eq!(summary.total_bytes, payload.len() as u64);
            let stats = host.stats();
            assert_eq!(stats.files_received, 1);
            assert_eq!(stats.file_bytes_received, payload.len() as u64);
            host.close();
        });

        let mut viewer = ViewerSession::connect(
            &ticket,
            &otp,
            &config(vec![WireCodec::H264Software], perms),
            Duration::from_secs(5),
        )
        .unwrap();
        let sender = viewer.file_sender().unwrap();
        let summary = sender.send_file(9001, &src).unwrap();
        assert_eq!(summary.total_bytes, payload.len() as u64);
        viewer.close();
        t.join().unwrap();

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn host_and_viewer_stream_audio_datagrams_only_when_authorized() {
        use codedesk_infra_audio::{AudioCodec, AudioFrame, ImaAdpcmCodec};
        let otp = codedesk_infra_crypto::generate_otp().unwrap();
        let audio_perms = Permissions {
            audio: true,
            ..Permissions::VIEW
        };
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], audio_perms),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let t = std::thread::spawn(move || {
            let info = host.accept_viewer(Duration::from_secs(5)).unwrap();
            assert!(info.granted_perms.audio);
            let sender = host.audio_sender().unwrap();
            let mut codec = ImaAdpcmCodec::default();
            let frame = AudioFrame {
                sample_rate: 48_000,
                channels: 2,
                pcm: vec![1200; 480 * 2], // 10 ms stereo -> fits single QUIC datagram
            };
            let encoded = codec.encode(&frame).unwrap();
            let header = WireAudioHeader {
                codec: encoded.codec,
                channels: encoded.channels,
                sample_rate: encoded.sample_rate,
                seq: 1,
                timestamp_ms: 10,
                samples_per_channel: encoded.samples_per_channel,
                payload_len: encoded.bytes.len() as u16,
            };
            assert!(sender.send_audio(&header, &encoded.bytes).unwrap());
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(host.stats().audio_packets_sent, 1);
            host.close();
        });
        let mut viewer = ViewerSession::connect(
            &ticket,
            &otp,
            &config(vec![WireCodec::H264Software], audio_perms),
            Duration::from_secs(5),
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut got = None;
        while got.is_none() && Instant::now() < deadline {
            got = viewer.try_recv_audio();
            std::thread::sleep(Duration::from_millis(10));
        }
        let (hdr, payload) = got.expect("expected audio datagram");
        assert_eq!(hdr.seq, 1);
        assert_eq!(hdr.channels, 2);
        let mut decoder = ImaAdpcmCodec::default();
        let decoded = decoder
            .decode(&codedesk_infra_audio::EncodedAudio {
                codec: hdr.codec,
                sample_rate: hdr.sample_rate,
                channels: hdr.channels,
                samples_per_channel: hdr.samples_per_channel,
                bytes: payload,
            })
            .unwrap();
        assert_eq!(decoded.pcm.len(), 480 * 2);
        viewer.close();
        t.join().unwrap();

        // View-only host rejects audio sending immediately.
        let mut host_no_audio = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket2 = host_no_audio.ticket().unwrap();
        let (v2_done_tx, v2_done_rx) = std::sync::mpsc::channel();
        let t2 = std::thread::spawn(move || {
            let _ = host_no_audio.accept_viewer(Duration::from_secs(5)).unwrap();
            let sender = host_no_audio.audio_sender().unwrap();
            let hdr = WireAudioHeader {
                codec: codedesk_protocol::WireAudioCodec::ImaAdpcm,
                channels: 1,
                sample_rate: 48_000,
                seq: 1,
                timestamp_ms: 0,
                samples_per_channel: 480,
                payload_len: 4,
            };
            assert!(sender.send_audio(&hdr, &[0; 4]).is_err());
            let _ = v2_done_rx.recv_timeout(Duration::from_secs(3));
            host_no_audio.close();
        });
        let mut v2 = ViewerSession::connect(
            &ticket2,
            &otp,
            &config(vec![WireCodec::H264Software], audio_perms),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(!v2.negotiated.granted_perms.audio);
        std::thread::sleep(Duration::from_millis(150));
        v2.close();
        let _ = v2_done_tx.send(());
        t2.join().unwrap();
    }

    #[test]
    fn monitor_switch_and_single_use_reconnect_grant_work_and_block_replay_or_wrong_peer() {
        let otp = "SPRT4TST".to_owned();
        let viewer_key = [0x33u8; 32];
        let other_key = [0x44u8; 32];
        let mut host = HostSession::bind(
            config(vec![WireCodec::H264Software], Permissions::VIEW),
            otp.clone(),
        )
        .unwrap();
        let ticket = host.ticket().unwrap();
        let (consent_tx, consent_rx) = std::sync::mpsc::channel::<bool>();
        let (resumed_tx, resumed_rx) = std::sync::mpsc::channel::<()>();
        let (viewer2_done_tx, viewer2_done_rx) = std::sync::mpsc::channel::<()>();

        struct TrackConsent {
            prompts: std::sync::mpsc::Sender<bool>,
            resumed: std::sync::mpsc::Sender<()>,
            allow_prompt: bool,
        }
        impl ConsentHandler for TrackConsent {
            fn approve(&mut self, _: &IncomingRequest) -> Result<bool, String> {
                let _ = self.prompts.send(self.allow_prompt);
                Ok(self.allow_prompt)
            }
            fn resumed(&mut self, _: &IncomingRequest) {
                let _ = self.resumed.send(());
            }
        }

        let worker = std::thread::spawn(move || {
            let mut consent = TrackConsent {
                prompts: consent_tx,
                resumed: resumed_tx,
                allow_prompt: true,
            };
            let _info = host
                .accept_viewer_with_consent(
                    Some(Duration::from_secs(10)),
                    &mut consent,
                    &AtomicBool::new(false),
                )
                .unwrap();
            host.issue_reconnect_grant(Duration::from_secs(60)).unwrap();
            host.send_monitor_list(
                1,
                vec![
                    WireMonitorInfo {
                        index: 1,
                        width: 1920,
                        height: 1080,
                        name: "Mon 1".into(),
                    },
                    WireMonitorInfo {
                        index: 2,
                        width: 1280,
                        height: 720,
                        name: "Mon 2".into(),
                    },
                ],
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let sw = loop {
                if let Some(idx) = host.try_recv_monitor_switch() {
                    break idx;
                }
                assert!(Instant::now() < deadline, "expected SwitchMonitor");
                std::thread::sleep(Duration::from_millis(10));
            };
            assert_eq!(sw, 2);
            host.send_monitor_changed(2, 1280, 720, true, String::new())
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !host.is_closed() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(15));
            }
            assert!(!host.received_bye(), "abrupt drop must not set Bye");
            // Simulate reconnect wait: deny any fallback prompt so only valid single-use proof passes.
            consent.allow_prompt = false;
            host.prepare_for_reconnect();
            let _info2 = host
                .accept_viewer_with_consent(
                    Some(Duration::from_secs(10)),
                    &mut consent,
                    &AtomicBool::new(false),
                )
                .unwrap();
            // Wait until viewer2 has received AuthOk and closed before replacing the session.
            let _ = viewer2_done_rx.recv_timeout(Duration::from_secs(5));
            // Do NOT issue a second grant; next replay must hit fallback consent (denied).
            host.prepare_for_reconnect();
            let replay_res = host.accept_viewer_with_consent(
                Some(Duration::from_secs(5)),
                &mut consent,
                &AtomicBool::new(false),
            );
            assert!(replay_res.is_err(), "replayed token must not auto-resume");
            host.close();
        });

        let mut v_cfg = config(vec![WireCodec::H264Software], Permissions::VIEW);
        v_cfg.secret_key = Some(viewer_key);
        let mut viewer =
            ViewerSession::connect(&ticket, &otp, &v_cfg, Duration::from_secs(5)).unwrap();
        assert_eq!(
            consent_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            true
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_list = false;
        let mut got_token = None;
        while (!got_list || got_token.is_none()) && Instant::now() < deadline {
            if let Some(MonitorEvent::List {
                active_index,
                monitors,
            }) = viewer.try_recv_monitor_event()
            {
                assert_eq!(active_index, 1);
                assert_eq!(monitors.len(), 2);
                got_list = true;
            }
            if got_token.is_none() {
                got_token = viewer.take_reconnect_token();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(got_list && got_token.is_some());
        let saved_token = got_token.unwrap();
        viewer.send_switch_monitor(2).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let changed = loop {
            if let Some(MonitorEvent::Changed {
                active_index,
                width,
                height,
                ok,
                ..
            }) = viewer.try_recv_monitor_event()
            {
                break (active_index, width, height, ok);
            }
            assert!(Instant::now() < deadline, "expected MonitorChanged");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(changed, (2, 1280, 720, true));
        // Abruptly drop QUIC connection without sending ControlMessage::Bye.
        if let Some(conn) = viewer.connection.take() {
            conn.close(99u32.into(), b"network-drop");
        }
        drop(viewer);

        // Wait past one 1 s Idle poll cycle inside accept_viewer_with_consent to ensure
        // Idle timeouts do not wipe the unexpired single-use reconnect grant.
        std::thread::sleep(Duration::from_millis(1200));

        // Wrong peer with stolen token cannot bypass consent.
        let mut thief_cfg = config(vec![WireCodec::H264Software], Permissions::VIEW);
        thief_cfg.secret_key = Some(other_key);
        let thief_res = ViewerSession::connect_with_resume(
            &ticket,
            &otp,
            &thief_cfg,
            Duration::from_secs(5),
            Some(saved_token),
        );
        assert!(thief_res.is_err());
        assert_eq!(
            consent_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            false
        );

        // Legitimate peer with same Ed25519 key resumes cleanly without re-prompting.
        let mut viewer2 = ViewerSession::connect_with_resume(
            &ticket,
            &otp,
            &v_cfg,
            Duration::from_secs(5),
            Some(saved_token),
        )
        .unwrap();
        resumed_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        if let Some(conn) = viewer2.connection.take() {
            conn.close(99u32.into(), b"network-drop");
        }
        drop(viewer2);
        let _ = viewer2_done_tx.send(());

        // Replay of the consumed token must fall back to consent (denied).
        let replay = ViewerSession::connect_with_resume(
            &ticket,
            &otp,
            &v_cfg,
            Duration::from_secs(5),
            Some(saved_token),
        );
        assert!(replay.is_err());
        assert_eq!(
            consent_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            false
        );
        worker.join().unwrap();
    }
}
