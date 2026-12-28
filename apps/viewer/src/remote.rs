// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! P2P iroh host & remote viewer runners:
//! - SPAKE2 mutual auth bound to both peers' Ed25519 EndpointIds and negotiated permissions.
//! - View-only by default; --allow-input / --allow-clipboard opt-in and enforced on the host via
//!   codedesk_domain::Session + codedesk_application::handle_input / apply_clipboard_text.

use crate::{
    options::{CodecMode, Options},
    pipeline::{PipelineReport, Timing, TimingSummary},
    source::CaptureSource,
};
use codedesk_application::{BitrateController, apply_clipboard_text, handle_input};
use codedesk_domain::{Clipboard, InputCommand, InputInjector, Permissions, Session};
use codedesk_infra_codec::{CodecConfig, EncoderBackend, H264Decoder};
use codedesk_infra_net::{HostSession, MonitorEvent, NetConfig, NetStats, ViewerSession};
use codedesk_protocol::{
    FrameDecision, KeyframeReason, VideoReorderGuard, WireCodec, WireMonitorInfo,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Default, serde::Serialize)]
pub struct HostReport {
    pub role: String,
    pub endpoint_id: String,
    pub peer_id: Option<String>,
    pub negotiated_codec: Option<String>,
    pub auth_ok: bool,
    pub granted_input: bool,
    pub granted_clipboard: bool,
    pub granted_files: bool,
    pub granted_audio: bool,
    pub input_events_applied: u64,
    pub input_events_denied: u64,
    pub clipboard_events_applied: u64,
    pub files_received: u64,
    pub file_bytes_received: u64,
    pub file_transfer_errors: Vec<String>,
    pub final_bitrate_kbps: u32,
    pub bitrate_adjustments: u64,
    pub encoder_backend: String,
    pub zero_copy_gpu: bool,
    pub cpu_frame_copies: u64,
    pub compressed_packet_bytes_copied: u64,
    pub frames_encoded: u64,
    pub keyframes_encoded: u64,
    pub elapsed_seconds: f64,
    pub fps_encoded_mean: Option<f64>,
    pub input_probes_received: u64,
    pub monitor_switches: u64,
    pub active_monitor: u8,
    pub reconnects_accepted: u64,
    pub input_to_encode: TimingSummary,
    pub input_color_conversion: TimingSummary,
    pub encode: TimingSummary,
    pub net: NetStats,
    pub path: codedesk_infra_net::PathTelemetry,
    pub error: Option<String>,
}

fn wire_codecs_for_mode(mode: CodecMode) -> Result<Vec<WireCodec>, String> {
    match mode {
        CodecMode::H264Hardware => Ok(vec![WireCodec::H264Hardware]),
        CodecMode::H264 => Ok(vec![WireCodec::H264Software]),
        CodecMode::Raw => Err("El modo P2P requiere --codec h264 o --codec h264-hw".into()),
    }
}

fn resolve_host_otp(options: &Options) -> Result<String, String> {
    if let Some(path) = &options.otp_file {
        if path.is_file() {
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("No se pudo leer --otp-file: {e}"))?;
            return codedesk_infra_crypto::normalize_otp(&content).map_err(Into::into);
        }
        let otp = codedesk_infra_crypto::generate_otp()?;
        std::fs::write(path, &otp).map_err(|e| format!("No se pudo escribir --otp-file: {e}"))?;
        return Ok(otp);
    }
    let otp = codedesk_infra_crypto::generate_otp()?;
    eprintln!("Contraseña temporal (OTP, un solo uso): {}", otp);
    Ok(otp)
}

pub fn load_viewer_otp(options: &Options) -> Result<String, String> {
    let path = options
        .otp_file
        .as_ref()
        .ok_or("La conexión P2P autenticada requiere --otp-file RUTA")?;
    let content =
        std::fs::read_to_string(path).map_err(|e| format!("No se pudo leer --otp-file: {e}"))?;
    codedesk_infra_crypto::normalize_otp(&content).map_err(Into::into)
}

pub fn load_device_key(options: &Options) -> Result<Option<[u8; 32]>, String> {
    let Some(path) = &options.key_file else {
        return Ok(None);
    };
    codedesk_infra_crypto::keystore::load_or_create_device_key(path).map(Some)
}

#[derive(Default)]
struct NoopInput;
impl InputInjector for NoopInput {
    fn move_pointer(&mut self, _: i32, _: i32) -> Result<(), String> {
        Ok(())
    }
    fn inject(&mut self, _: &InputCommand) -> Result<(), String> {
        Ok(())
    }
}
#[derive(Default)]
struct NoopClipboard {
    text: Option<String>,
}
impl Clipboard for NoopClipboard {
    fn read_text(&mut self) -> Result<Option<String>, String> {
        Ok(self.text.clone())
    }
    fn write_text(&mut self, text: &str) -> Result<(), String> {
        self.text = Some(text.to_owned());
        Ok(())
    }
}

fn drain_host_controls(
    host: &mut HostSession,
    cancelled: &AtomicBool,
    session: &Session,
    injector: &mut dyn InputInjector,
    clipboard: &mut dyn Clipboard,
    report: &mut HostReport,
) {
    while let Some(cmd) = host.try_recv_input() {
        if cancelled.load(Ordering::Acquire) {
            report.input_events_denied += 1;
            continue;
        }
        match handle_input(session, injector, &cmd) {
            Ok(()) => report.input_events_applied += 1,
            Err(_) => report.input_events_denied += 1,
        }
    }
    while let Some(text) = host.try_recv_clipboard() {
        if cancelled.load(Ordering::Acquire) {
            continue;
        }
        if apply_clipboard_text(session, clipboard, &text).is_ok() {
            report.clipboard_events_applied += 1;
        }
    }
    while let Some(text) = host.try_recv_chat() {
        println!("CODEDESK_CHAT_RX={text}");
    }
    while let Some(ev) = host.try_recv_file_event() {
        match ev {
            Ok((path, summary)) => {
                report.files_received += 1;
                report.file_bytes_received += summary.bytes_transferred;
                eprintln!(
                    "Archivo recibido (BLAKE3 ok): {} ({} B, reanudado desde {} B)",
                    path.display(),
                    summary.bytes_transferred,
                    summary.resumed_from
                );
            }
            Err(err) => {
                eprintln!("Error recibiendo archivo: {err}");
                report.file_transfer_errors.push(err);
            }
        }
    }
}

fn alternate_synthetic_size(primary: (u32, u32)) -> (u32, u32) {
    if primary == (1280, 720) {
        (960, 540)
    } else {
        (1280, 720)
    }
}

fn available_monitors(options: &Options) -> Vec<WireMonitorInfo> {
    if options.test_pattern {
        let s1 = options.pattern_size;
        let s2 = alternate_synthetic_size(s1);
        return vec![
            WireMonitorInfo {
                index: 1,
                width: s1.0,
                height: s1.1,
                name: "Patrón 1".into(),
            },
            WireMonitorInfo {
                index: 2,
                width: s2.0,
                height: s2.1,
                name: "Patrón 2".into(),
            },
        ];
    }
    #[cfg(windows)]
    {
        if let Ok(list) = codedesk_infra_capture::list_monitors() {
            return list
                .into_iter()
                .take(codedesk_protocol::MAX_MONITORS_LIST)
                .map(|m| {
                    let mut name = m.name;
                    while name.len() > codedesk_protocol::MAX_MONITOR_NAME_BYTES {
                        name.pop();
                    }
                    WireMonitorInfo {
                        index: m.index as u8,
                        width: m.width,
                        height: m.height,
                        name,
                    }
                })
                .collect();
        }
    }
    Vec::new()
}

fn make_host_injector(
    options: &Options,
    granted_input: bool,
    monitor_index: usize,
) -> Result<Box<dyn InputInjector>, String> {
    if !options.test_pattern && granted_input {
        #[cfg(windows)]
        {
            return Ok(Box::new(
                codedesk_infra_input::WindowsInputInjector::for_monitor(monitor_index)?,
            ));
        }
        #[cfg(not(windows))]
        {
            let _ = monitor_index;
            return Ok(Box::new(NoopInput));
        }
    }
    Ok(Box::new(NoopInput))
}

fn synthetic_size_for_monitor(primary: (u32, u32), monitor_index: usize) -> (u32, u32) {
    if monitor_index == 2 {
        alternate_synthetic_size(primary)
    } else {
        primary
    }
}

fn local_peer_info(options: &Options) -> codedesk_infra_net::WirePeerInfo {
    let os = options.peer_os.clone().unwrap_or_else(|| {
        if cfg!(windows) {
            "Windows".into()
        } else if cfg!(target_os = "macos") {
            "macOS".into()
        } else if cfg!(target_os = "linux") {
            "Linux".into()
        } else {
            "Otro".into()
        }
    });
    codedesk_infra_net::WirePeerInfo {
        name: options.peer_name.clone().unwrap_or_default(),
        os,
        device_id: options.peer_id.clone().unwrap_or_default(),
    }
}

pub fn run_host(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let agent_session =
        crate::agent_session::AgentSession::start(options.agent_session_file.as_ref())?;
    if options.allow_files && !options.receive_dir.as_ref().is_some_and(|dir| dir.is_dir()) {
        return Err(
            "Selecciona una carpeta de destino válida antes de permitir recibir archivos".into(),
        );
    }
    let started = Instant::now();
    let codecs = wire_codecs_for_mode(options.codec)?;
    let otp = resolve_host_otp(options)?;
    let permissions = Permissions {
        screen: true,
        input: options.allow_input,
        clipboard: options.allow_clipboard,
        files: options.allow_files,
        audio: options.allow_audio,
    };
    let (max_width, max_height) = if options.test_pattern {
        options.pattern_size
    } else {
        (4096, 4096)
    };
    let net_cfg = NetConfig {
        use_relay: options.relay,
        secret_key: load_device_key(options)?,
        codecs,
        max_width,
        max_height,
        max_fps: options.fps,
        bitrate_kbps: options.bitrate_kbps,
        permissions,
        local_peer_info: codedesk_infra_net::WirePeerInfo::default(),
    };
    let mut host = HostSession::bind(net_cfg, otp)?;
    let ticket = host.ticket()?;
    if let Some(path) = &options.ticket_file {
        std::fs::write(path, &ticket)?;
    }
    let rendezvous_reg = crate::host_presence::start(options, &ticket)?;
    println!("CODEDESK_TICKET={ticket}");
    if options.allow_input {
        eprintln!(
            "ATENCIÓN: ¿Te llamaron por teléfono? Puede ser una estafa. Control de entrada ACTIVO (protegido por SPAKE2 OTP). Cierra esta ventana o pulsa Ctrl+C para cortar."
        );
    } else {
        eprintln!("CodeDesk host listo (solo ver, iroh + SPAKE2). Esperando conexión...");
    }

    let accept_timeout = options.accept_timeout_seconds.map(Duration::from_secs);
    let reconnect_grace_secs =
        options
            .reconnect_grace_seconds
            .unwrap_or(if options.duration_seconds.is_some() {
                0
            } else {
                120
            });
    let mut guard = crate::host_guard::HostGuard::new(options.test_consent)?;
    let cancelled = guard.stopped.clone();
    let mut active_monitor = options.monitor.unwrap_or(1);
    let mut report = HostReport {
        role: "iroh-host".into(),
        endpoint_id: host.endpoint_id(),
        zero_copy_gpu: options.codec == CodecMode::H264Hardware && cfg!(windows),
        active_monitor: active_monitor as u8,
        ..Default::default()
    };

    let result = (|| -> Result<(), String> {
        let mut info = host.accept_viewer_with_consent(accept_timeout, &mut guard, &cancelled)?;
        crate::host_presence::event(serde_json::json!({"event": "connected"}));
        let mut convert_t = Timing::default();
        let mut encode_t = Timing::default();
        let mut input_to_encode_t = Timing::default();
        let stream_started = Instant::now();
        let max_duration = options.duration_seconds.map(Duration::from_secs);

        loop {
            report.auth_ok = true;
            report.peer_id = Some(info.peer_id.clone());
            report.negotiated_codec = Some(info.codec.label().into());
            report.granted_input = info.granted_perms.input;
            report.granted_clipboard = info.granted_perms.clipboard;
            report.granted_files = info.granted_perms.files;
            report.granted_audio = info.granted_perms.audio;
            report.final_bitrate_kbps = info.bitrate_kbps;

            if reconnect_grace_secs > 0 {
                let _ = host.issue_reconnect_grant(Duration::from_secs(reconnect_grace_secs));
            }
            let monitors = available_monitors(options);
            if !monitors.is_empty() {
                let _ = host.send_monitor_list(active_monitor as u8, monitors.clone());
            }

            let local_id = host.endpoint_id();
            let mut session =
                Session::request_authenticated(&local_id, &info.peer_id, info.granted_perms)
                    .map_err(|e| e.to_string())?;
            session.authenticate().map_err(|e| e.to_string())?;
            session
                .accept(info.granted_perms)
                .map_err(|e| e.to_string())?;
            if let Some(supervisor) = &agent_session {
                supervisor.authenticated(&local_id, &info.peer_id, info.granted_perms);
            }

            if info.granted_perms.files {
                if let Some(dir) = &options.receive_dir {
                    let mut file_session = Session::request_authenticated(
                        &local_id,
                        &info.peer_id,
                        info.granted_perms,
                    )
                    .map_err(|e| e.to_string())?;
                    file_session.authenticate().map_err(|e| e.to_string())?;
                    file_session
                        .accept(info.granted_perms)
                        .map_err(|e| e.to_string())?;
                    host.start_file_receiver(file_session, dir.clone())?;
                    eprintln!("Recepción de archivos activa en {}", dir.display());
                }
            }

            // Never inject real OS mouse/keyboard during synthetic test-pattern runs.
            let mut injector =
                make_host_injector(options, info.granted_perms.input, active_monitor)?;
            let mut clipboard: Box<dyn Clipboard> =
                if !options.test_pattern && info.granted_perms.clipboard {
                    #[cfg(windows)]
                    {
                        Box::new(codedesk_infra_input::WindowsClipboard)
                    }
                    #[cfg(not(windows))]
                    {
                        Box::new(NoopClipboard::default())
                    }
                } else {
                    Box::new(NoopClipboard::default())
                };

            eprintln!(
                "Peer autenticado: {} · códec={} · input={} · clipboard={}",
                info.peer_id,
                info.codec.label(),
                info.granted_perms.input,
                info.granted_perms.clipboard
            );
            let audio_stop = Arc::new(AtomicBool::new(false));
            let audio_task = spawn_host_audio_tx(
                &host,
                info.peer_id.clone(),
                cancelled.clone(),
                info.granted_perms,
                !options.test_pattern,
                audio_stop.clone(),
            );
            let config = CodecConfig {
                bitrate_kbps: info.bitrate_kbps,
                fps: info.fps,
            };
            let mut last_path_sample = Instant::now();
            let mut bitrate_ctrl = BitrateController::new(info.bitrate_kbps, Instant::now());
            report.path = host.path_telemetry();

            let mut used_hw = false;
            #[cfg(windows)]
            if info.codec == WireCodec::H264Hardware {
                used_hw = true;
                let mut d3d = codedesk_infra_codec::d3d11_codec::D3d11VideoSession::new(config)?;
                let wake = thread::current();
                let mut gpu_cap = if !options.test_pattern {
                    let w = wake.clone();
                    Some(codedesk_infra_capture::start_monitor_gpu(
                        active_monitor,
                        &d3d.device,
                        move || w.unpark(),
                    )?)
                } else {
                    None
                };
                let mut gpu_pat = if options.test_pattern {
                    Some(crate::gpu_pipeline::GpuPatternSource::new(
                        &d3d.device,
                        config.fps,
                        synthetic_size_for_monitor(options.pattern_size, active_monitor),
                    )?)
                } else {
                    None
                };
                let origin = Instant::now();
                while !cancelled.load(Ordering::Acquire)
                    && !host.is_closed()
                    && max_duration.is_none_or(|d| stream_started.elapsed() < d)
                {
                    drain_host_controls(
                        &mut host,
                        &cancelled,
                        &session,
                        injector.as_mut(),
                        clipboard.as_mut(),
                        &mut report,
                    );
                    if let Some(target_idx) = host.try_recv_monitor_switch() {
                        let avail = available_monitors(options);
                        let target_info = avail.iter().find(|m| m.index == target_idx).cloned();
                        if let Some(mon) = target_info {
                            let switch_res: Result<(), String> = if options.test_pattern {
                                let new_size = synthetic_size_for_monitor(
                                    options.pattern_size,
                                    target_idx as usize,
                                );
                                match crate::gpu_pipeline::GpuPatternSource::new(
                                    &d3d.device,
                                    config.fps,
                                    new_size,
                                ) {
                                    Ok(new_pat) => {
                                        gpu_pat = Some(new_pat);
                                        Ok(())
                                    }
                                    Err(e) => Err(e),
                                }
                            } else {
                                let w = wake.clone();
                                match codedesk_infra_capture::start_monitor_gpu(
                                    target_idx as usize,
                                    &d3d.device,
                                    move || w.unpark(),
                                ) {
                                    Ok(new_cap) => {
                                        if let Some(mut old) = gpu_cap.replace(new_cap) {
                                            let _ = old.stop();
                                        }
                                        Ok(())
                                    }
                                    Err(e) => Err(e),
                                }
                            };
                            match switch_res {
                                Ok(()) => {
                                    active_monitor = target_idx as usize;
                                    report.active_monitor = target_idx;
                                    report.monitor_switches += 1;
                                    if let Ok(new_inj) = make_host_injector(
                                        options,
                                        info.granted_perms.input,
                                        active_monitor,
                                    ) {
                                        injector = new_inj;
                                    }
                                    d3d.request_keyframe();
                                    let _ = host.send_monitor_changed(
                                        target_idx,
                                        mon.width,
                                        mon.height,
                                        true,
                                        String::new(),
                                    );
                                }
                                Err(err) => {
                                    let _ = host.send_monitor_changed(
                                        active_monitor as u8,
                                        0,
                                        0,
                                        false,
                                        err,
                                    );
                                }
                            }
                        } else {
                            let _ = host.send_monitor_changed(
                                active_monitor as u8,
                                0,
                                0,
                                false,
                                format!("Monitor {target_idx} no disponible"),
                            );
                        }
                    }
                    let net_snap = host.stats();
                    if let Some(next_kbps) = bitrate_ctrl.update(
                        Instant::now(),
                        net_snap.frames_dropped_backpressure,
                        net_snap.keyframe_requests_received,
                    ) {
                        if d3d.set_bitrate(next_kbps).is_ok() {
                            report.final_bitrate_kbps = next_kbps;
                            report.bitrate_adjustments += 1;
                        }
                    }
                    if host.poll_keyframe_request().is_some() {
                        d3d.request_keyframe();
                    }
                    if last_path_sample.elapsed() >= Duration::from_millis(500) {
                        last_path_sample = Instant::now();
                        report.path = host.path_telemetry();
                    }
                    let mut pending_probe = None;
                    let frame = if let Some(cap) = gpu_cap.as_mut() {
                        match cap.take_latest()? {
                            Some(f) => {
                                pending_probe = host.poll_latency_probe();
                                Some((f.texture.clone(), f.width, f.height, f.captured_at, Some(f)))
                            }
                            None => {
                                if cap.is_finished() {
                                    return Err("La fuente de captura se cerró".into());
                                }
                                thread::park_timeout(Duration::from_millis(20));
                                continue;
                            }
                        }
                    } else if let Some(pat) = gpu_pat.as_mut() {
                        let (at, _, _) = pat.next_frame(&d3d.context);
                        pending_probe = host.poll_latency_probe();
                        if let Some((probe_id, _)) = pending_probe {
                            pat.set_probe_marker(&d3d.context, probe_id);
                        }
                        Some((pat.texture.clone(), pat.size.0, pat.size.1, at, None))
                    } else {
                        None
                    };
                    let Some((src, width, height, captured_at, guard_frame)) = frame else {
                        break;
                    };
                    let nv12 = d3d.convert_to_nv12(&src, width, height)?;
                    drop(guard_frame);
                    let ts = captured_at.saturating_duration_since(origin).as_millis() as u64;
                    let packet = d3d.encode_nv12(&nv12, width, height, ts)?;
                    if let Some((_, recv_at)) = pending_probe {
                        input_to_encode_t.record(recv_at.elapsed().as_secs_f64() * 1000.0);
                    }
                    report.encoder_backend = d3d.encoder_name.clone();
                    convert_t.record(d3d.conversion_ms);
                    encode_t.record(d3d.encode_ms);
                    report.frames_encoded += 1;
                    report.keyframes_encoded += u64::from(packet.keyframe);
                    report.compressed_packet_bytes_copied += packet.bytes.len() as u64;
                    let probe_id = pending_probe.map_or(0, |(id, _)| id);
                    if cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    match host.send_video_with_probe(&packet, info.codec, probe_id) {
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            if let Some(p) = pending_probe {
                                host.restore_latency_probe(p);
                            }
                        }
                        Err(_) => break,
                    }
                }
                if let Some(mut cap) = gpu_cap.take() {
                    cap.stop()?;
                }
            }

            if !used_hw {
                let mut encoder = EncoderBackend::new(config, false)?;
                let wake = thread::current();
                let mut source = CaptureSource::start(
                    options.test_pattern,
                    active_monitor,
                    config.fps,
                    synthetic_size_for_monitor(options.pattern_size, active_monitor),
                    {
                        let w = wake.clone();
                        move || w.unpark()
                    },
                )?;
                let origin = Instant::now();
                while !cancelled.load(Ordering::Acquire)
                    && !host.is_closed()
                    && max_duration.is_none_or(|d| stream_started.elapsed() < d)
                {
                    drain_host_controls(
                        &mut host,
                        &cancelled,
                        &session,
                        injector.as_mut(),
                        clipboard.as_mut(),
                        &mut report,
                    );
                    if let Some(target_idx) = host.try_recv_monitor_switch() {
                        let avail = available_monitors(options);
                        if let Some(mon) = avail.iter().find(|m| m.index == target_idx).cloned() {
                            let new_size = synthetic_size_for_monitor(
                                options.pattern_size,
                                target_idx as usize,
                            );
                            let w = wake.clone();
                            match CaptureSource::start(
                                options.test_pattern,
                                target_idx as usize,
                                config.fps,
                                new_size,
                                move || w.unpark(),
                            ) {
                                Ok(new_src) => {
                                    let _ = source.stop();
                                    source = new_src;
                                    active_monitor = target_idx as usize;
                                    report.active_monitor = target_idx;
                                    report.monitor_switches += 1;
                                    if let Ok(new_inj) = make_host_injector(
                                        options,
                                        info.granted_perms.input,
                                        active_monitor,
                                    ) {
                                        injector = new_inj;
                                    }
                                    encoder.request_keyframe();
                                    let _ = host.send_monitor_changed(
                                        target_idx,
                                        mon.width,
                                        mon.height,
                                        true,
                                        String::new(),
                                    );
                                }
                                Err(err) => {
                                    let _ = host.send_monitor_changed(
                                        active_monitor as u8,
                                        0,
                                        0,
                                        false,
                                        err,
                                    );
                                }
                            }
                        } else {
                            let _ = host.send_monitor_changed(
                                active_monitor as u8,
                                0,
                                0,
                                false,
                                format!("Monitor {target_idx} no disponible"),
                            );
                        }
                    }
                    let net_snap = host.stats();
                    if let Some(next_kbps) = bitrate_ctrl.update(
                        Instant::now(),
                        net_snap.frames_dropped_backpressure,
                        net_snap.keyframe_requests_received,
                    ) {
                        if encoder.set_bitrate(next_kbps).is_ok() {
                            report.final_bitrate_kbps = next_kbps;
                            report.bitrate_adjustments += 1;
                        }
                    }
                    if host.poll_keyframe_request().is_some() {
                        encoder.request_keyframe();
                    }
                    if last_path_sample.elapsed() >= Duration::from_millis(500) {
                        last_path_sample = Instant::now();
                        report.path = host.path_telemetry();
                    }
                    let pending_probe = host.poll_latency_probe();
                    let Some(mut frame) = source.take() else {
                        if let Some(p) = pending_probe {
                            host.restore_latency_probe(p);
                        }
                        if source.is_finished() {
                            return Err("La fuente de captura se cerró".into());
                        }
                        thread::park_timeout(Duration::from_millis(20));
                        continue;
                    };
                    if options.test_pattern {
                        if let Some((probe_id, _)) = pending_probe {
                            crate::metrics::paint_probe_marker_rgba(
                                &mut frame.pixels.rgba,
                                frame.pixels.width,
                                frame.pixels.height,
                                probe_id,
                            );
                        }
                    }
                    let ts = frame
                        .captured_at
                        .saturating_duration_since(origin)
                        .as_millis() as u64;
                    let packet = encoder.encode(&frame.pixels, ts)?;
                    if let Some((_, recv_at)) = pending_probe {
                        if packet.is_some() {
                            input_to_encode_t.record(recv_at.elapsed().as_secs_f64() * 1000.0);
                        }
                    }
                    source.recycle(frame);
                    report.encoder_backend = encoder.name();
                    convert_t.record(encoder.conversion_ms());
                    encode_t.record(encoder.encode_ms());
                    let Some(packet) = packet else {
                        if let Some(p) = pending_probe {
                            host.restore_latency_probe(p);
                        }
                        continue;
                    };
                    report.frames_encoded += 1;
                    report.keyframes_encoded += u64::from(packet.keyframe);
                    report.cpu_frame_copies += 2;
                    report.compressed_packet_bytes_copied += packet.bytes.len() as u64;
                    let probe_id = pending_probe.map_or(0, |(id, _)| id);
                    if cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    match host.send_video_with_probe(&packet, info.codec, probe_id) {
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            if let Some(p) = pending_probe {
                                host.restore_latency_probe(p);
                            }
                        }
                        Err(_) => break,
                    }
                }
                source.stop()?;
            }

            let _ = session.close();
            drain_host_controls(
                &mut host,
                &cancelled,
                &session,
                injector.as_mut(),
                clipboard.as_mut(),
                &mut report,
            );
            audio_stop.store(true, Ordering::Release);
            if let Some(t) = audio_task {
                let _ = t.join();
            }
            report.path = host.path_telemetry();

            let allow_reconnect = host.is_closed()
                && !host.received_bye()
                && !cancelled.load(Ordering::Acquire)
                && reconnect_grace_secs > 0
                && max_duration.is_none_or(|d| stream_started.elapsed() < d);
            if let Some(supervisor) = &agent_session {
                supervisor.clear();
            }
            if allow_reconnect {
                guard.set_reconnecting(&info.peer_id, reconnect_grace_secs);
                host.prepare_for_reconnect();
                match host.accept_viewer_with_consent(
                    Some(Duration::from_secs(reconnect_grace_secs)),
                    &mut guard,
                    &cancelled,
                ) {
                    Ok(next_info) => {
                        info = next_info;
                        report.reconnects_accepted += 1;
                        continue;
                    }
                    Err(err) => {
                        host.clear_reconnect_grant();
                        if !cancelled.load(Ordering::Acquire) {
                            eprintln!("Ventana de reconexión finalizada: {err}");
                        }
                        break;
                    }
                }
            }
            if cancelled.load(Ordering::Acquire) {
                host.close();
            }
            break;
        }

        let stream_secs = stream_started.elapsed().as_secs_f64();
        if stream_secs > 0.0 && report.frames_encoded > 0 {
            report.fps_encoded_mean = Some(report.frames_encoded as f64 / stream_secs);
        }
        report.input_to_encode = input_to_encode_t.summary();
        report.input_color_conversion = convert_t.summary();
        report.encode = encode_t.summary();
        Ok(())
    })();

    if let Err(err) = result {
        if !cancelled.load(Ordering::Acquire) {
            report.error = Some(err);
        }
    }
    thread::sleep(Duration::from_millis(120));
    report.net = host.stats();
    report.input_probes_received = report.net.input_probes_received;
    host.close();
    if let Some(supervisor) = &agent_session {
        supervisor.clear();
    }
    crate::host_presence::event(serde_json::json!({"event": "stopped"}));
    drop(rendezvous_reg);
    report.elapsed_seconds = started.elapsed().as_secs_f64();
    let json = serde_json::to_string_pretty(&report)?;
    println!("{json}");
    if let Some(path) = &options.report {
        std::fs::write(path, json)?;
    }
    if let Some(err) = report.error {
        return Err(err.into());
    }
    Ok(())
}

pub fn load_ticket(options: &Options) -> Result<String, String> {
    if let Some(t) = &options.connect {
        return Ok(t.clone());
    }
    if let Some(id) = &options.connect_id {
        let url = options
            .rendezvous
            .as_deref()
            .ok_or("--connect-id requiere --rendezvous")?;
        return codedesk_infra_net::rendezvous::lookup_id(url, id);
    }
    let path = options
        .connect_file
        .as_ref()
        .ok_or("Falta --connect, --connect-file o --connect-id")?;
    std::fs::read_to_string(path).map_err(|e| format!("No se pudo leer el ticket: {e}"))
}

fn requested_perms(options: &Options) -> Permissions {
    Permissions {
        screen: true,
        input: options.request_input,
        clipboard: options.request_clipboard,
        files: options.request_files,
        audio: options.request_audio,
    }
}

#[cfg(windows)]
fn spawn_host_audio_tx(
    host: &HostSession,
    peer_id: String,
    cancelled: Arc<AtomicBool>,
    granted: Permissions,
    enabled: bool,
    stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    if !enabled || !granted.audio {
        return None;
    }
    let sender = host.audio_sender().ok()?;
    let local_id = host.endpoint_id();
    thread::Builder::new()
        .name("codedesk-audio-tx".into())
        .spawn(move || {
            use codedesk_infra_audio::{
                AudioCapturer, AudioCodec, ImaAdpcmCodec, guard_audio_frame,
                wasapi::WasapiLoopbackCapturer,
            };
            let Ok(mut session) = Session::request_authenticated(&local_id, &peer_id, granted)
            else {
                return;
            };
            if session.authenticate().is_err() || session.accept(granted).is_err() {
                return;
            }
            let mut capturer = match WasapiLoopbackCapturer::start() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Audio loopback no disponible: {e}");
                    return;
                }
            };
            let mut opus_state = codedesk_infra_audio::OpusCodec::new(
                codedesk_infra_audio::OpusConfig::desktop_stereo(),
            )
            .ok()
            .zip(codedesk_infra_audio::AudioFrameChunker::for_opus_20ms(2).ok());
            if opus_state.is_some() {
                eprintln!("Audio loopback activo: Opus 48 kHz estéreo (64 kbps, FEC)");
            } else {
                eprintln!("Audio loopback activo: respaldo IMA ADPCM");
            }
            let mut adpcm = ImaAdpcmCodec::default();
            let origin = Instant::now();
            let mut seq = 1u32;
            while !stop.load(Ordering::Acquire) && !cancelled.load(Ordering::Acquire) {
                match capturer.next_frame() {
                    Ok(Some(frame)) => {
                        if guard_audio_frame(&session, &frame).is_err() {
                            break;
                        }
                        if let Some((opus, chunker)) = opus_state.as_mut() {
                            if chunker.push_frame(&frame).is_ok() {
                                while let Some(chunk) = chunker.pop_frame() {
                                    if let Ok(encoded) = opus.encode(&chunk) {
                                        let hdr = codedesk_protocol::WireAudioHeader {
                                            codec: encoded.codec,
                                            channels: encoded.channels,
                                            sample_rate: encoded.sample_rate,
                                            seq,
                                            timestamp_ms: origin.elapsed().as_millis() as u64,
                                            samples_per_channel: encoded.samples_per_channel,
                                            payload_len: encoded.bytes.len() as u16,
                                        };
                                        seq = seq.wrapping_add(1);
                                        let _ = sender.send_audio(&hdr, &encoded.bytes);
                                    }
                                }
                            }
                        } else if let Ok(encoded) = adpcm.encode(&frame) {
                            let hdr = codedesk_protocol::WireAudioHeader {
                                codec: encoded.codec,
                                channels: encoded.channels,
                                sample_rate: encoded.sample_rate,
                                seq,
                                timestamp_ms: origin.elapsed().as_millis() as u64,
                                samples_per_channel: encoded.samples_per_channel,
                                payload_len: encoded.bytes.len() as u16,
                            };
                            seq = seq.wrapping_add(1);
                            let _ = sender.send_audio(&hdr, &encoded.bytes);
                        }
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(5)),
                    Err(e) => {
                        eprintln!("Audio loopback detenido: {e}");
                        break;
                    }
                }
            }
        })
        .ok()
}

#[cfg(not(windows))]
fn spawn_host_audio_tx(
    _: &HostSession,
    _: String,
    _: Arc<AtomicBool>,
    _: Permissions,
    _: bool,
    _: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    None
}

#[cfg(windows)]
#[derive(Default)]
struct AudioDecoderSet {
    opus: Option<codedesk_infra_audio::OpusCodec>,
    adpcm: codedesk_infra_audio::ImaAdpcmCodec,
}

#[cfg(windows)]
fn drain_viewer_audio(
    viewer: &mut ViewerSession,
    decoders: &mut AudioDecoderSet,
    jitter: &mut codedesk_infra_audio::JitterBuffer,
    player: &mut Option<codedesk_infra_audio::wasapi::WasapiAudioPlayer>,
) {
    use codedesk_infra_audio::{AudioCodec, AudioPlayer, EncodedAudio, OpusCodec, OpusConfig};
    use codedesk_protocol::WireAudioCodec;
    while let Some((hdr, bytes)) = viewer.try_recv_audio() {
        let packet = EncodedAudio {
            codec: hdr.codec,
            sample_rate: hdr.sample_rate,
            channels: hdr.channels,
            samples_per_channel: hdr.samples_per_channel,
            bytes,
        };
        let decoded = match hdr.codec {
            WireAudioCodec::Opus => {
                if decoders.opus.is_none() {
                    let cfg = if hdr.channels == 1 {
                        OpusConfig::voip_mono()
                    } else {
                        OpusConfig::desktop_stereo()
                    };
                    decoders.opus = OpusCodec::new(cfg).ok();
                }
                decoders.opus.as_mut().and_then(|d| d.decode(&packet).ok())
            }
            WireAudioCodec::ImaAdpcm => decoders.adpcm.decode(&packet).ok(),
        };
        if let Some(frame) = decoded {
            jitter.push(hdr.seq, frame);
        }
    }
    if let Some(out) = player.as_mut() {
        while let Some(frame) = jitter.pop() {
            let _ = out.push_frame(&frame);
        }
    }
}

fn spawn_viewer_file_send(
    viewer: &ViewerSession,
    send_file: Option<std::path::PathBuf>,
) -> Option<JoinHandle<()>> {
    let path = send_file?;
    let sender = match viewer.file_sender() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("CODEDESK_FILE_ERROR={e}");
            emit_file_event("error", 0, 0, Some(&e));
            return None;
        }
    };
    let transfer_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(1);
    thread::Builder::new()
        .name("codedesk-file-sender".into())
        .spawn(move || {
            emit_file_event("awaiting-receiver", 0, 0, None);
            let mut last_progress = Instant::now();
            let result = sender.send_file_with_progress(transfer_id, &path, |phase, bytes, total| {
                // Bound IPC volume even on fast local networks.
                if phase != "transferring" || bytes == 0 || bytes == total
                    || last_progress.elapsed() >= Duration::from_millis(200) {
                    emit_file_event(phase, bytes, total, None);
                    last_progress = Instant::now();
                }
            });
            match result {
            Ok(summary) => {
                emit_file_event("completed", summary.total_bytes, summary.total_bytes, None);
                println!(
                    "CODEDESK_FILE_SENT={{\"transfer_id\":{},\"total_bytes\":{},\"resumed_from\":{},\"bytes_transferred\":{}}}",
                    summary.transfer_id,
                    summary.total_bytes,
                    summary.resumed_from,
                    summary.bytes_transferred
                );
            }
            Err(err) => {
                emit_file_event("error", 0, 0, Some(&err));
                eprintln!("CODEDESK_FILE_ERROR={err}");
            }
            }
        })
        .map_err(|_| emit_file_event("error", 0, 0, Some("No se pudo iniciar el envío")))
        .ok()
}

fn emit_file_event(phase: &str, bytes: u64, total: u64, error: Option<&str>) {
    eprintln!(
        "CODEDESK_FILE_EVENT={}",
        serde_json::json!({
            "phase": phase, "bytes": bytes, "total": total,
            "error": error.map(|s| s.chars().filter(|c| !c.is_control()).take(240).collect::<String>())
        })
    );
}

#[derive(Default, Clone)]
struct RemoteStats {
    received: u64,
    decoded: u64,
    keyframes: u64,
    encoded_bytes: u64,
    raw_bytes: u64,
    decode: Timing,
    decoder_backend: String,
    net: NetStats,
    path: codedesk_infra_net::PathTelemetry,
    gaps_detected: u64,
    stale_dropped: u64,
    awaiting_idr_dropped: u64,
    error: Option<String>,
}

fn tick_viewer_telemetry(
    viewer: &mut ViewerSession,
    stats: &Arc<Mutex<RemoteStats>>,
    latency: &Arc<Mutex<crate::metrics::LatencyTracker>>,
    last_ping: &mut Option<Instant>,
    last_path: &mut Option<Instant>,
    last_input_probe: &mut Option<Instant>,
    probe_interval: Option<Duration>,
) {
    let now = Instant::now();
    while let Some(pong) = viewer.try_recv_latency_pong() {
        latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .on_pong(pong, now);
    }
    if last_ping.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(1)) {
        let (id, sent_at_us) = latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .next_ping(now);
        let _ = viewer.send_latency_ping(id, sent_at_us);
        *last_ping = Some(now);
    }
    if last_path.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(500)) {
        let snap = viewer.path_telemetry();
        if let Some(rtt_ms) = snap.quic_rtt_ms {
            latency
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .record_quic_rtt_ms(rtt_ms);
        }
        stats.lock().unwrap_or_else(|p| p.into_inner()).path = snap;
        *last_path = Some(now);
    }
    if let Some(interval) = probe_interval {
        if last_input_probe.is_none_or(|t| now.saturating_duration_since(t) >= interval) {
            let probe_id = latency
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .next_input_probe(now);
            if let Some(id) = probe_id {
                let _ = viewer.send_input_probe(id);
            }
            *last_input_probe = Some(now);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionUiState {
    pub granted_input: bool,
    pub granted_clipboard: bool,
    pub active_monitor: u8,
    pub monitors: Vec<WireMonitorInfo>,
    pub monitor_switches: u64,
    pub reconnecting: Option<(u32, u32)>,
    pub reconnects_succeeded: u64,
}
impl SessionUiState {
    pub fn next_monitor_index(&self) -> Option<u8> {
        if self.monitors.len() < 2 {
            return None;
        }
        let pos = self
            .monitors
            .iter()
            .position(|m| m.index == self.active_monitor)
            .unwrap_or(0);
        Some(self.monitors[(pos + 1) % self.monitors.len()].index)
    }
    pub fn monitor_label(&self) -> String {
        if self.monitors.len() >= 2 {
            format!("Mon {}/{}", self.active_monitor.max(1), self.monitors.len())
        } else {
            format!("Mon {}", self.active_monitor.max(1))
        }
    }
}

fn drain_viewer_monitor_events(viewer: &mut ViewerSession, ui_state: &Arc<Mutex<SessionUiState>>) {
    while let Some(ev) = viewer.try_recv_monitor_event() {
        let mut st = ui_state.lock().unwrap_or_else(|p| p.into_inner());
        match ev {
            MonitorEvent::List {
                active_index,
                monitors,
            } => {
                st.active_monitor = active_index;
                st.monitors = monitors;
            }
            MonitorEvent::Changed {
                active_index,
                ok,
                message,
                ..
            } => {
                if ok {
                    st.active_monitor = active_index;
                    st.monitor_switches += 1;
                } else if !message.is_empty() {
                    eprintln!("Cambio de monitor rechazado: {message}");
                }
            }
        }
    }
}

fn wait_reconnect_backoff(stop: &AtomicBool, attempt: u32) -> bool {
    let secs = (1u64 << attempt.min(4)).min(12);
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    !stop.load(Ordering::Acquire)
}

fn lookup_reconnect_ticket(fallback: &str, rendezvous: &Option<(String, String)>) -> String {
    if let Some((url, id)) = rendezvous {
        if let Ok(fresh) = codedesk_infra_net::rendezvous::lookup_id(url, id) {
            return fresh;
        }
    }
    fallback.to_owned()
}

fn drain_viewer_outbound(
    viewer: &mut ViewerSession,
    input_rx: &mpsc::Receiver<InputCommand>,
    clip_rx: &mpsc::Receiver<String>,
    mon_rx: &mpsc::Receiver<u8>,
) {
    while let Ok(cmd) = input_rx.try_recv() {
        if viewer.negotiated.granted_perms.input {
            let _ = viewer.send_input(&cmd);
        }
    }
    while let Ok(text) = clip_rx.try_recv() {
        if viewer.negotiated.granted_perms.clipboard {
            let _ = viewer.send_clipboard(text);
        }
    }
    while let Ok(idx) = mon_rx.try_recv() {
        let _ = viewer.send_switch_monitor(idx);
    }
    while let Some(text) = viewer.try_recv_chat() {
        println!("CODEDESK_CHAT_RX={text}");
    }
}

#[cfg(windows)]
pub struct RemoteGpuPipeline {
    worker: Option<JoinHandle<Result<(), String>>>,
    stop: Arc<AtomicBool>,
    mailbox: Arc<Mutex<crate::gpu_pipeline::GpuMailbox>>,
    stats: Arc<Mutex<RemoteStats>>,
    latency: Arc<Mutex<crate::metrics::LatencyTracker>>,
    ui_state: Arc<Mutex<SessionUiState>>,
    input_tx: mpsc::SyncSender<InputCommand>,
    clip_tx: mpsc::SyncSender<String>,
    mon_tx: mpsc::SyncSender<u8>,
}

#[cfg(windows)]
impl RemoteGpuPipeline {
    pub fn start(
        ticket: String,
        otp: String,
        options: &Options,
        expected_adapter_luid: i64,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let mailbox = Arc::new(Mutex::new(crate::gpu_pipeline::GpuMailbox::default()));
        let stats = Arc::new(Mutex::new(RemoteStats::default()));
        let latency = Arc::new(Mutex::new(crate::metrics::LatencyTracker::default()));
        let ui_state = Arc::new(Mutex::new(SessionUiState::default()));
        let (input_tx, input_rx) = mpsc::sync_channel(64);
        let (clip_tx, clip_rx) = mpsc::sync_channel(8);
        let (mon_tx, mon_rx) = mpsc::sync_channel(8);
        let (signal, mail, measurements, lat, ui) = (
            stop.clone(),
            mailbox.clone(),
            stats.clone(),
            latency.clone(),
            ui_state.clone(),
        );
        let probe_interval = options
            .measure_latency
            .then_some(Duration::from_millis(options.probe_interval_ms));
        let max_reconnects =
            options
                .reconnect_attempts
                .unwrap_or(if options.duration_seconds.is_some() {
                    0
                } else {
                    5
                });
        let rendezvous_lookup = options.rendezvous.clone().zip(options.connect_id.clone());
        let session_secret_key = match load_device_key(options)? {
            Some(k) => Some(k),
            None => codedesk_infra_crypto::generate_session_token().ok(),
        };
        let net_cfg = NetConfig {
            use_relay: options.relay,
            secret_key: session_secret_key,
            codecs: wire_codecs_for_mode(options.codec)?,
            max_width: 4096,
            max_height: 4096,
            max_fps: options.fps,
            bitrate_kbps: options.bitrate_kbps,
            permissions: requested_perms(options),
            local_peer_info: local_peer_info(options),
        };
        let mut pending_send_file = options.send_file.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("codedesk-iroh-gpu-viewer".into())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    let mut signaled_ready = false;
                    let mut resume_token: Option<[u8; 32]> = None;
                    let mut reconnect_attempt = 0u32;
                    let mut session: Option<codedesk_infra_codec::d3d11_codec::D3d11VideoSession> =
                        None;
                    let mut pool: Option<codedesk_infra_codec::d3d11_codec::SharedNv12Pool> = None;
                    let mut pool_id = 0u64;
                    let mut retired_pools = Vec::new();
                    let mut file_task: Option<JoinHandle<()>> = None;

                    loop {
                        let current_ticket = if reconnect_attempt == 0 {
                            ticket.clone()
                        } else {
                            lookup_reconnect_ticket(&ticket, &rendezvous_lookup)
                        };
                        let mut viewer = match ViewerSession::connect_with_resume(
                            &current_ticket,
                            &otp,
                            &net_cfg,
                            Duration::from_secs(15),
                            resume_token.take(),
                        ) {
                            Ok(v) => v,
                            Err(err) => {
                                if !signaled_ready {
                                    return Err(err);
                                }
                                if reconnect_attempt >= max_reconnects
                                    || signal.load(Ordering::Acquire)
                                {
                                    break;
                                }
                                reconnect_attempt += 1;
                                ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting =
                                    Some((reconnect_attempt, max_reconnects));
                                if !wait_reconnect_backoff(&signal, reconnect_attempt - 1) {
                                    break;
                                }
                                continue;
                            }
                        };
                        if viewer.negotiated.codec != WireCodec::H264Hardware {
                            return Err(format!(
                                "El host negoció {} en vez de h264-hw",
                                viewer.negotiated.codec.label()
                            ));
                        }
                        {
                            let mut st = ui.lock().unwrap_or_else(|p| p.into_inner());
                            st.granted_input = viewer.negotiated.granted_perms.input;
                            st.granted_clipboard = viewer.negotiated.granted_perms.clipboard;
                            if st.reconnecting.take().is_some() {
                                st.reconnects_succeeded += 1;
                            }
                        }
                        if session.is_none() {
                            let codec_cfg = CodecConfig {
                                bitrate_kbps: viewer.negotiated.bitrate_kbps,
                                fps: viewer.negotiated.fps,
                            };
                            let created =
                                codedesk_infra_codec::d3d11_codec::D3d11VideoSession::new(
                                    codec_cfg,
                                )?;
                            if created.adapter_luid != expected_adapter_luid {
                                return Err(
                                    "El dispositivo D3D11 del decoder no coincide con el renderer"
                                        .into(),
                                );
                            }
                            session = Some(created);
                        }
                        let d3d = session.as_mut().unwrap();
                        crate::host_presence::event(serde_json::json!({"event": "connected"}));
                        if file_task.is_none() {
                            file_task = spawn_viewer_file_send(&viewer, pending_send_file.take());
                        }
                        let mut audio_decoder = AudioDecoderSet::default();
                        let mut audio_jitter = codedesk_infra_audio::JitterBuffer::new(12);
                        let mut audio_player = if viewer.negotiated.granted_perms.audio {
                            match codedesk_infra_audio::wasapi::WasapiAudioPlayer::start() {
                                Ok(p) => Some(p),
                                Err(e) => {
                                    eprintln!("Audio remoto no disponible: {e}");
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        let poll_timeout = Duration::from_millis(
                            if audio_player.is_some() || probe_interval.is_some() {
                                5
                            } else {
                                50
                            },
                        );
                        let mut guard = VideoReorderGuard::default();
                        let mut last_ping = None;
                        let mut last_path = None;
                        let mut last_input_probe = None;
                        if !signaled_ready {
                            signaled_ready = true;
                            let _ = ready_tx.send(Ok(()));
                        }
                        reconnect_attempt = 0;

                        while !signal.load(Ordering::Acquire) {
                            drain_viewer_outbound(&mut viewer, &input_rx, &clip_rx, &mon_rx);
                            drain_viewer_monitor_events(&mut viewer, &ui);
                            drain_viewer_audio(
                                &mut viewer,
                                &mut audio_decoder,
                                &mut audio_jitter,
                                &mut audio_player,
                            );
                            tick_viewer_telemetry(
                                &mut viewer,
                                &measurements,
                                &lat,
                                &mut last_ping,
                                &mut last_path,
                                &mut last_input_probe,
                                probe_interval,
                            );
                            let ack = mail
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .renderer_ack_pool_id;
                            retired_pools.retain(|(id, _)| *id > ack);

                            let Some(frame) = viewer.recv_video(poll_timeout)? else {
                                if viewer.is_closed() {
                                    break;
                                }
                                continue;
                            };
                            let recv_at = Instant::now();
                            if frame.header.probe_id != 0 {
                                lat.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .on_probe_received(frame.header.probe_id, recv_at);
                            }
                            {
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.received += 1;
                                s.keyframes += u64::from(frame.header.keyframe);
                                s.encoded_bytes += frame.packet.bytes.len() as u64;
                                s.raw_bytes +=
                                    frame.header.width as u64 * frame.header.height as u64 * 4;
                            }
                            match guard.evaluate(frame.header.seq, frame.header.keyframe) {
                                FrameDecision::Accept => {}
                                FrameDecision::DropStale => continue,
                                FrameDecision::DropAwaitKeyframe { request_idr } => {
                                    if request_idr {
                                        let _ = viewer.request_keyframe(
                                            KeyframeReason::SequenceGap,
                                            guard.last_good_seq(),
                                        );
                                    }
                                    continue;
                                }
                            }
                            let decoded = match d3d.decode_to_nv12(&frame.packet) {
                                Ok(d) => d,
                                Err(err) => {
                                    let last = guard.on_decode_error();
                                    let _ =
                                        viewer.request_keyframe(KeyframeReason::DecodeError, last);
                                    return Err(err);
                                }
                            };
                            {
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.decoder_backend = d3d.decoder_name.clone();
                                s.decode.record(d3d.decode_ms);
                            }
                            let Some(decoded) = decoded else {
                                continue;
                            };
                            measurements
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .decoded += 1;
                            let size = (decoded.width, decoded.height);
                            if pool.as_ref().is_none_or(|p| p.size != size) {
                                if let Some(old) = pool.take() {
                                    retired_pools.push((pool_id, old));
                                }
                                let new_pool =
                                    codedesk_infra_codec::d3d11_codec::SharedNv12Pool::new(
                                        &d3d.device,
                                        size.0,
                                        size.1,
                                    )?;
                                pool_id += 1;
                                let handles = new_pool.handles;
                                pool = Some(new_pool);
                                mail.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .set_pool(pool_id, handles, size);
                            }
                            let active_pool = pool.as_ref().unwrap();
                            let Some((slot, expected_key)) = mail
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .take_free_slot()
                            else {
                                continue;
                            };
                            if let Err(err) = active_pool.copy_into_slot(
                                &d3d.context,
                                slot,
                                expected_key,
                                &decoded,
                            ) {
                                mail.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .return_unused_slot(slot, expected_key);
                                return Err(err);
                            }
                            let wake = mail.lock().unwrap_or_else(|p| p.into_inner()).publish(
                                crate::gpu_pipeline::SlotMeta {
                                    pool_id,
                                    slot,
                                    key: 1,
                                    captured_at: recv_at,
                                    probe_id: frame.header.probe_id,
                                },
                            );
                            if wake {
                                notify();
                            }
                        }
                        drain_viewer_outbound(&mut viewer, &input_rx, &clip_rx, &mon_rx);
                        drain_viewer_monitor_events(&mut viewer, &ui);
                        let should_reconnect = viewer.is_closed()
                            && !viewer.received_bye()
                            && !signal.load(Ordering::Acquire)
                            && max_reconnects > 0;
                        {
                            let snap = viewer.path_telemetry();
                            if let Some(rtt_ms) = snap.quic_rtt_ms {
                                lat.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .record_quic_rtt_ms(rtt_ms);
                            }
                            let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                            s.net = viewer.stats();
                            s.path = snap;
                            s.gaps_detected += guard.gaps_detected;
                            s.stale_dropped += guard.stale_dropped;
                            s.awaiting_idr_dropped += guard.awaiting_idr_dropped;
                        }
                        if should_reconnect {
                            resume_token = viewer.take_reconnect_token();
                            viewer.close();
                            reconnect_attempt += 1;
                            ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting =
                                Some((reconnect_attempt, max_reconnects));
                            if wait_reconnect_backoff(&signal, reconnect_attempt - 1) {
                                continue;
                            }
                        } else {
                            viewer.close();
                        }
                        break;
                    }
                    ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting = None;
                    if let Some(t) = file_task {
                        let _ = t.join();
                    }
                    mail.lock().unwrap_or_else(|p| p.into_inner()).close();
                    Ok(())
                })();
                if let Err(err) = &result {
                    measurements.lock().unwrap_or_else(|p| p.into_inner()).error =
                        Some(err.clone());
                    let _ = ready_tx.send(Err(err.clone()));
                    notify();
                }
                result
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv().map_err(|e| e.to_string())? {
            Ok(()) => Ok(Self {
                worker: Some(worker),
                stop,
                mailbox,
                stats,
                latency,
                ui_state,
                input_tx,
                clip_tx,
                mon_tx,
            }),
            Err(err) => {
                let _ = worker.join();
                Err(err)
            }
        }
    }
    pub fn ui_state(&self) -> SessionUiState {
        self.ui_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn send_switch_monitor(&self, index: u8) {
        let _ = self.mon_tx.try_send(index);
    }
    pub fn record_probe_presented(&self, probe_id: u16, at: Instant) {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .on_probe_presented(probe_id, at);
    }
    pub fn record_visual_probe(&self, verified: bool) {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record_visual_probe(verified);
    }
    pub fn latency_report(&self) -> crate::metrics::LatencyReport {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .report()
    }
    pub fn latest_rtt_ms(&self) -> Option<f64> {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .latest_rtt_ms()
    }
    pub fn path_telemetry(&self) -> codedesk_infra_net::PathTelemetry {
        self.stats
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .path
            .clone()
    }
    pub fn net_stats(&self) -> NetStats {
        self.stats.lock().unwrap_or_else(|p| p.into_inner()).net
    }
    pub fn send_input(&self, cmd: InputCommand) {
        let _ = self.input_tx.try_send(cmd);
    }
    pub fn send_clipboard(&self, text: String) {
        let _ = self.clip_tx.try_send(text);
    }
    pub fn take_pending(&self) -> Option<crate::gpu_pipeline::GpuFrameHandle> {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_pending()
    }
    pub fn ack_pool(&self, pool_id: u64) {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .renderer_ack_pool_id = pool_id;
    }
    pub fn mark_slot_released(&self, pool_id: u64, slot: usize) {
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .mark_slot_released(pool_id, slot);
    }
    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }
    pub fn stats(&self) -> codedesk_infra_capture::CaptureStats {
        let s = self.stats.lock().unwrap_or_else(|p| p.into_inner());
        codedesk_infra_capture::CaptureStats {
            received: s.received,
            overwritten: s.stale_dropped + s.awaiting_idr_dropped,
        }
    }
    pub fn report(&self) -> PipelineReport {
        let s = self.stats.lock().unwrap_or_else(|p| p.into_inner()).clone();
        PipelineReport {
            encoder_backend: "remote iroh peer".into(),
            decoder_backend: s.decoder_backend,
            zero_copy_gpu: true,
            cpu_frame_copies: 0,
            compressed_packet_bytes_copied: s.encoded_bytes,
            source_frames_received: s.received,
            source_frames_overwritten: s.stale_dropped + s.awaiting_idr_dropped,
            decoded_frames_overwritten: self
                .mailbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .overwritten,
            frames_processed: s.decoded,
            encoded_packets: s.received,
            keyframes: s.keyframes,
            encoder_skipped_frames: 0,
            decoded_frames: s.decoded,
            encoded_bytes: s.encoded_bytes,
            raw_rgba_bytes_encoded: s.raw_bytes,
            compression_ratio: if s.encoded_bytes > 0 {
                Some(s.raw_bytes as f64 / s.encoded_bytes as f64)
            } else {
                None
            },
            readback: TimingSummary::default(),
            row_copy: TimingSummary::default(),
            capture_queue_wait: TimingSummary::default(),
            input_color_conversion: TimingSummary::default(),
            encode: TimingSummary::default(),
            decode_and_pack: s.decode.summary(),
        }
    }
    pub fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.mailbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .close();
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| "El worker remoto GPU terminó inesperadamente")??;
        }
        Ok(())
    }
}
#[cfg(windows)]
impl Drop for RemoteGpuPipeline {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub struct RemoteCpuPipeline {
    worker: Option<JoinHandle<Result<(), String>>>,
    stop: Arc<AtomicBool>,
    output: Arc<Mutex<crate::pipeline::Output>>,
    stats: Arc<Mutex<RemoteStats>>,
    latency: Arc<Mutex<crate::metrics::LatencyTracker>>,
    ui_state: Arc<Mutex<SessionUiState>>,
    input_tx: mpsc::SyncSender<InputCommand>,
    clip_tx: mpsc::SyncSender<String>,
    mon_tx: mpsc::SyncSender<u8>,
}
impl RemoteCpuPipeline {
    pub fn start(
        ticket: String,
        otp: String,
        options: &Options,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let output = Arc::new(Mutex::new(crate::pipeline::Output::default()));
        let stats = Arc::new(Mutex::new(RemoteStats::default()));
        let latency = Arc::new(Mutex::new(crate::metrics::LatencyTracker::default()));
        let ui_state = Arc::new(Mutex::new(SessionUiState::default()));
        let (input_tx, input_rx) = mpsc::sync_channel(64);
        let (clip_tx, clip_rx) = mpsc::sync_channel(8);
        let (mon_tx, mon_rx) = mpsc::sync_channel(8);
        let (signal, target, measurements, lat, ui) = (
            stop.clone(),
            output.clone(),
            stats.clone(),
            latency.clone(),
            ui_state.clone(),
        );
        let probe_interval = options
            .measure_latency
            .then_some(Duration::from_millis(options.probe_interval_ms));
        let max_reconnects =
            options
                .reconnect_attempts
                .unwrap_or(if options.duration_seconds.is_some() {
                    0
                } else {
                    5
                });
        let rendezvous_lookup = options.rendezvous.clone().zip(options.connect_id.clone());
        let session_secret_key = match load_device_key(options)? {
            Some(k) => Some(k),
            None => codedesk_infra_crypto::generate_session_token().ok(),
        };
        let net_cfg = NetConfig {
            use_relay: options.relay,
            secret_key: session_secret_key,
            codecs: wire_codecs_for_mode(options.codec)?,
            max_width: 4096,
            max_height: 4096,
            max_fps: options.fps,
            bitrate_kbps: options.bitrate_kbps,
            permissions: requested_perms(options),
            local_peer_info: local_peer_info(options),
        };
        let mut pending_send_file = options.send_file.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("codedesk-iroh-sw-viewer".into())
            .spawn(move || {
                let result = (|| -> Result<(), String> {
                    let mut signaled_ready = false;
                    let mut resume_token: Option<[u8; 32]> = None;
                    let mut reconnect_attempt = 0u32;
                    let mut decoder = H264Decoder::new()?;
                    let mut buffer = Vec::new();
                    let mut file_task: Option<JoinHandle<()>> = None;

                    loop {
                        let current_ticket = if reconnect_attempt == 0 {
                            ticket.clone()
                        } else {
                            lookup_reconnect_ticket(&ticket, &rendezvous_lookup)
                        };
                        let mut viewer = match ViewerSession::connect_with_resume(
                            &current_ticket,
                            &otp,
                            &net_cfg,
                            Duration::from_secs(15),
                            resume_token.take(),
                        ) {
                            Ok(v) => v,
                            Err(err) => {
                                if !signaled_ready {
                                    return Err(err);
                                }
                                if reconnect_attempt >= max_reconnects
                                    || signal.load(Ordering::Acquire)
                                {
                                    break;
                                }
                                reconnect_attempt += 1;
                                ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting =
                                    Some((reconnect_attempt, max_reconnects));
                                if !wait_reconnect_backoff(&signal, reconnect_attempt - 1) {
                                    break;
                                }
                                continue;
                            }
                        };
                        {
                            let mut st = ui.lock().unwrap_or_else(|p| p.into_inner());
                            st.granted_input = viewer.negotiated.granted_perms.input;
                            st.granted_clipboard = viewer.negotiated.granted_perms.clipboard;
                            if st.reconnecting.take().is_some() {
                                st.reconnects_succeeded += 1;
                            }
                        }
                        crate::host_presence::event(serde_json::json!({"event": "connected"}));
                        if file_task.is_none() {
                            file_task = spawn_viewer_file_send(&viewer, pending_send_file.take());
                        }
                        let mut audio_decoder = AudioDecoderSet::default();
                        let mut audio_jitter = codedesk_infra_audio::JitterBuffer::new(12);
                        let mut audio_player = if viewer.negotiated.granted_perms.audio {
                            match codedesk_infra_audio::wasapi::WasapiAudioPlayer::start() {
                                Ok(p) => Some(p),
                                Err(e) => {
                                    eprintln!("Audio remoto no disponible: {e}");
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        let poll_timeout = Duration::from_millis(
                            if audio_player.is_some() || probe_interval.is_some() {
                                5
                            } else {
                                50
                            },
                        );
                        let mut guard = VideoReorderGuard::default();
                        let mut last_ping = None;
                        let mut last_path = None;
                        let mut last_input_probe = None;
                        if !signaled_ready {
                            signaled_ready = true;
                            let _ = ready_tx.send(Ok(()));
                        }
                        reconnect_attempt = 0;

                        while !signal.load(Ordering::Acquire) {
                            drain_viewer_outbound(&mut viewer, &input_rx, &clip_rx, &mon_rx);
                            drain_viewer_monitor_events(&mut viewer, &ui);
                            #[cfg(windows)]
                            drain_viewer_audio(
                                &mut viewer,
                                &mut audio_decoder,
                                &mut audio_jitter,
                                &mut audio_player,
                            );
                            tick_viewer_telemetry(
                                &mut viewer,
                                &measurements,
                                &lat,
                                &mut last_ping,
                                &mut last_path,
                                &mut last_input_probe,
                                probe_interval,
                            );
                            if let Some(spare) = target
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .spare
                                .take()
                            {
                                if let crate::pipeline::Pixels::I420(yuv) = spare.pixels {
                                    buffer = yuv.data;
                                }
                            }
                            let Some(frame) = viewer.recv_video(poll_timeout)? else {
                                if viewer.is_closed() {
                                    break;
                                }
                                continue;
                            };
                            let recv_at = Instant::now();
                            if frame.header.probe_id != 0 {
                                lat.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .on_probe_received(frame.header.probe_id, recv_at);
                            }
                            {
                                let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                                s.received += 1;
                                s.keyframes += u64::from(frame.header.keyframe);
                                s.encoded_bytes += frame.packet.bytes.len() as u64;
                                s.raw_bytes +=
                                    frame.header.width as u64 * frame.header.height as u64 * 4;
                            }
                            match guard.evaluate(frame.header.seq, frame.header.keyframe) {
                                FrameDecision::Accept => {}
                                FrameDecision::DropStale => continue,
                                FrameDecision::DropAwaitKeyframe { request_idr } => {
                                    if request_idr {
                                        let _ = viewer.request_keyframe(
                                            KeyframeReason::SequenceGap,
                                            guard.last_good_seq(),
                                        );
                                    }
                                    continue;
                                }
                            }
                            use codedesk_domain::VideoDecoder;
                            let before = Instant::now();
                            let decoded =
                                match decoder.decode(&frame.packet, std::mem::take(&mut buffer)) {
                                    Ok(d) => d,
                                    Err(err) => {
                                        let last = guard.on_decode_error();
                                        let _ = viewer
                                            .request_keyframe(KeyframeReason::DecodeError, last);
                                        return Err(err);
                                    }
                                };
                            let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                            s.decoder_backend = "OpenH264 software".into();
                            s.decode.record(before.elapsed().as_secs_f64() * 1000.0);
                            let Some(yuv) = decoded else {
                                continue;
                            };
                            s.decoded += 1;
                            drop(s);
                            if target.lock().unwrap_or_else(|p| p.into_inner()).publish(
                                crate::pipeline::ProcessedFrame {
                                    pixels: crate::pipeline::Pixels::I420(yuv),
                                    captured_at: recv_at,
                                    sequence: frame.header.seq,
                                    probe_id: frame.header.probe_id,
                                },
                            ) {
                                notify();
                            }
                        }
                        drain_viewer_outbound(&mut viewer, &input_rx, &clip_rx, &mon_rx);
                        drain_viewer_monitor_events(&mut viewer, &ui);
                        let should_reconnect = viewer.is_closed()
                            && !viewer.received_bye()
                            && !signal.load(Ordering::Acquire)
                            && max_reconnects > 0;
                        {
                            let snap = viewer.path_telemetry();
                            if let Some(rtt_ms) = snap.quic_rtt_ms {
                                lat.lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .record_quic_rtt_ms(rtt_ms);
                            }
                            let mut s = measurements.lock().unwrap_or_else(|p| p.into_inner());
                            s.net = viewer.stats();
                            s.path = snap;
                            s.gaps_detected += guard.gaps_detected;
                            s.stale_dropped += guard.stale_dropped;
                            s.awaiting_idr_dropped += guard.awaiting_idr_dropped;
                        }
                        if should_reconnect {
                            resume_token = viewer.take_reconnect_token();
                            viewer.close();
                            reconnect_attempt += 1;
                            ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting =
                                Some((reconnect_attempt, max_reconnects));
                            if wait_reconnect_backoff(&signal, reconnect_attempt - 1) {
                                continue;
                            }
                        } else {
                            viewer.close();
                        }
                        break;
                    }
                    ui.lock().unwrap_or_else(|p| p.into_inner()).reconnecting = None;
                    if let Some(t) = file_task {
                        let _ = t.join();
                    }
                    Ok(())
                })();
                if let Err(err) = &result {
                    measurements.lock().unwrap_or_else(|p| p.into_inner()).error =
                        Some(err.clone());
                    let _ = ready_tx.send(Err(err.clone()));
                    notify();
                }
                result
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv().map_err(|e| e.to_string())? {
            Ok(()) => Ok(Self {
                worker: Some(worker),
                stop,
                output,
                stats,
                latency,
                ui_state,
                input_tx,
                clip_tx,
                mon_tx,
            }),
            Err(err) => {
                let _ = worker.join();
                Err(err)
            }
        }
    }
    pub fn ui_state(&self) -> SessionUiState {
        self.ui_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn send_switch_monitor(&self, index: u8) {
        let _ = self.mon_tx.try_send(index);
    }
    pub fn record_probe_presented(&self, probe_id: u16, at: Instant) {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .on_probe_presented(probe_id, at);
    }
    pub fn record_visual_probe(&self, verified: bool) {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record_visual_probe(verified);
    }
    pub fn latency_report(&self) -> crate::metrics::LatencyReport {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .report()
    }
    pub fn latest_rtt_ms(&self) -> Option<f64> {
        self.latency
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .latest_rtt_ms()
    }
    pub fn path_telemetry(&self) -> codedesk_infra_net::PathTelemetry {
        self.stats
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .path
            .clone()
    }
    pub fn net_stats(&self) -> NetStats {
        self.stats.lock().unwrap_or_else(|p| p.into_inner()).net
    }
    pub fn send_input(&self, cmd: InputCommand) {
        let _ = self.input_tx.try_send(cmd);
    }
    pub fn send_clipboard(&self, text: String) {
        let _ = self.clip_tx.try_send(text);
    }
    pub fn take(&self) -> Option<crate::pipeline::ProcessedFrame> {
        self.output
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending
            .take()
    }
    pub fn recycle(&self, frame: crate::pipeline::ProcessedFrame) {
        let mut out = self.output.lock().unwrap_or_else(|p| p.into_inner());
        out.spare = Some(frame);
    }
    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|w| w.is_finished())
    }
    pub fn stats(&self) -> codedesk_infra_capture::CaptureStats {
        let s = self.stats.lock().unwrap_or_else(|p| p.into_inner());
        codedesk_infra_capture::CaptureStats {
            received: s.received,
            overwritten: s.stale_dropped + s.awaiting_idr_dropped,
        }
    }
    pub fn report(&self) -> PipelineReport {
        let s = self.stats.lock().unwrap_or_else(|p| p.into_inner()).clone();
        PipelineReport {
            encoder_backend: "remote iroh peer".into(),
            decoder_backend: s.decoder_backend,
            zero_copy_gpu: false,
            cpu_frame_copies: s.decoded * 2,
            compressed_packet_bytes_copied: s.encoded_bytes,
            source_frames_received: s.received,
            source_frames_overwritten: s.stale_dropped + s.awaiting_idr_dropped,
            decoded_frames_overwritten: self
                .output
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .overwritten,
            frames_processed: s.decoded,
            encoded_packets: s.received,
            keyframes: s.keyframes,
            encoder_skipped_frames: 0,
            decoded_frames: s.decoded,
            encoded_bytes: s.encoded_bytes,
            raw_rgba_bytes_encoded: s.raw_bytes,
            compression_ratio: if s.encoded_bytes > 0 {
                Some(s.raw_bytes as f64 / s.encoded_bytes as f64)
            } else {
                None
            },
            readback: TimingSummary::default(),
            row_copy: TimingSummary::default(),
            capture_queue_wait: TimingSummary::default(),
            input_color_conversion: TimingSummary::default(),
            encode: TimingSummary::default(),
            decode_and_pack: s.decode.summary(),
        }
    }
    pub fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.output
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .close();
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| "El worker remoto SW terminó inesperadamente")??;
        }
        Ok(())
    }
}
impl Drop for RemoteCpuPipeline {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
