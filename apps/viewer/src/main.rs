// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Windows screen -> zero-copy D3D11 (or bounded CPU handoff) -> native GPU texture. Never enters a webview.
mod agent_session;
#[cfg(windows)]
mod d3d11_renderer;
#[cfg(windows)]
mod gpu_pipeline;
mod host_guard;
mod host_presence;
mod metrics;
mod options;
mod pipeline;
mod remote;
mod renderer;
mod session_bar;
mod source;

use options::{CodecMode, Options};
use pipeline::{Pipeline as CpuPipeline, PipelineReport, Timing, TimingSummary};
use renderer::Renderer as WgpuRenderer;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

#[derive(Debug)]
enum Event {
    FrameReady,
    BarAction(session_bar::BarAction),
}

enum VideoBackend {
    Cpu(CpuPipeline),
    RemoteCpu(remote::RemoteCpuPipeline),
    #[cfg(windows)]
    Gpu(gpu_pipeline::GpuPipeline),
    #[cfg(windows)]
    RemoteGpu(remote::RemoteGpuPipeline),
}
impl VideoBackend {
    fn is_finished(&self) -> bool {
        match self {
            Self::Cpu(p) => p.is_finished(),
            Self::RemoteCpu(p) => p.is_finished(),
            #[cfg(windows)]
            Self::Gpu(p) => p.is_finished(),
            #[cfg(windows)]
            Self::RemoteGpu(p) => p.is_finished(),
        }
    }
    fn stop(&mut self) -> Result<(), String> {
        match self {
            Self::Cpu(p) => p.stop(),
            Self::RemoteCpu(p) => p.stop(),
            #[cfg(windows)]
            Self::Gpu(p) => p.stop(),
            #[cfg(windows)]
            Self::RemoteGpu(p) => p.stop(),
        }
    }
    fn stats(&self) -> codedesk_infra_capture::CaptureStats {
        match self {
            Self::Cpu(p) => p.stats(),
            Self::RemoteCpu(p) => p.stats(),
            #[cfg(windows)]
            Self::Gpu(p) => p.stats(),
            #[cfg(windows)]
            Self::RemoteGpu(p) => p.stats(),
        }
    }
    fn report(&self) -> PipelineReport {
        match self {
            Self::Cpu(p) => p.report(),
            Self::RemoteCpu(p) => p.report(),
            #[cfg(windows)]
            Self::Gpu(p) => p.report(),
            #[cfg(windows)]
            Self::RemoteGpu(p) => p.report(),
        }
    }
}

enum ActiveRenderer {
    Wgpu(WgpuRenderer),
    #[cfg(windows)]
    D3d11 {
        renderer: d3d11_renderer::D3d11Renderer,
        adapter_luid: i64,
        displayed: Option<(u64, usize, u64)>,
        pending_at: Option<Instant>,
        pending_probe: u16,
    },
}
impl ActiveRenderer {
    fn window(&self) -> &Arc<Window> {
        match self {
            Self::Wgpu(r) => &r.window,
            #[cfg(windows)]
            Self::D3d11 { renderer, .. } => &renderer.window,
        }
    }
    fn resize(&mut self, width: u32, height: u32) {
        match self {
            Self::Wgpu(r) => r.resize(width, height),
            #[cfg(windows)]
            Self::D3d11 { renderer, .. } => renderer.resize(width, height),
        }
    }
    fn clear(&mut self) {
        match self {
            Self::Wgpu(r) => r.clear(),
            #[cfg(windows)]
            Self::D3d11 {
                renderer,
                displayed,
                pending_at,
                pending_probe,
                ..
            } => {
                *displayed = None;
                *pending_at = None;
                *pending_probe = 0;
                renderer.clear();
            }
        }
    }
}

#[derive(Default, serde::Serialize)]
struct Report {
    source: String,
    adapter: String,
    elapsed_seconds: f64,
    gpu_initialization_seconds: f64,
    capture_active_seconds: f64,
    frames_received: u64,
    pending_frames_overwritten: u64,
    frames_submitted: u64,
    frame_width: u32,
    frame_height: u32,
    fps_submitted_mean: Option<f64>,
    fps_submitted_window_last: Option<f64>,
    fps_received_mean: Option<f64>,
    fps_decoded_mean: Option<f64>,
    frame_interval: TimingSummary,
    mean_callback_to_submit_ms: Option<f64>,
    max_callback_to_submit_ms: Option<f64>,
    first_frame_after_start_ms: Option<f64>,
    gpu_pattern_verified: Option<bool>,
    measurement_note: String,
    error: Option<String>,
    codec: String,
    configured_fps: u32,
    requested_bitrate_kbps: u32,
    gpu_upload_bytes: u64,
    gpu_upload_cpu_time: TimingSummary,
    callback_to_submit: TimingSummary,
    path: codedesk_infra_net::PathTelemetry,
    net: codedesk_infra_net::NetStats,
    latency: metrics::LatencyReport,
    monitor_switches: u64,
    reconnects_succeeded: u64,
    pipeline_runs: Vec<PipelineReport>,
}

struct App {
    renderer: Option<ActiveRenderer>,
    source: Option<VideoBackend>,
    proxy: EventLoopProxy<Event>,
    options: Options,
    started: Instant,
    duration_started: Instant,
    capture_active_since: Option<Instant>,
    capture_requested: Option<Instant>,
    last_title: Instant,
    age_sum: f64,
    age_max: f64,
    report: Report,
    upload_timing: Timing,
    submit_timing: Timing,
    fps_tracker: metrics::FpsTracker,
    pending_wgpu_probe: u16,
    session_bar: Option<session_bar::SessionBar>,
    modifiers: winit::keyboard::ModifiersState,
    input_paused: bool,
}
impl App {
    fn new(options: Options, proxy: EventLoopProxy<Event>) -> Self {
        let zero_copy_note = options.codec == CodecMode::H264Hardware && cfg!(windows);
        let report = Report {
            source: if options.is_remote_viewer() {
                "iroh-remote-host".into()
            } else if options.test_pattern {
                "synthetic-pattern".into()
            } else {
                "windows-monitor".into()
            },
            codec: match options.codec {
                CodecMode::H264 => "H.264 / OpenH264 software / I420 GPU".into(),
                CodecMode::H264Hardware => {
                    "H.264 / D3D11 zero-copy / MF hardware encoder / MF DXVA decoder".into()
                }
                CodecMode::Raw => "raw RGBA".into(),
            },
            configured_fps: options.fps,
            requested_bitrate_kbps: options.bitrate_kbps,
            measurement_note: if options.is_remote_viewer() {
                "Remote latency: control_rtt measures viewer->host->viewer echo over the QUIC control stream; quic_rtt comes from iroh PathStats; input_to_present measures viewer sending WireInput::LatencyProbe on the real input stream until the tagged video frame finishes Present() (zero inter-PC clock skew). With --test-pattern --measure-latency, the top-left cyan/magenta marker verifies pixels end-to-end. Present() submission is NOT optical photodiode input-to-photon latency. Frames and IP addresses are never saved.".into()
            } else if zero_copy_note {
                "Zero-copy D3D11 pipeline: no CPU readback, conversion or upload of raw frames. Only compressed H.264 packets cross CPU memory. Callback-to-submit measures frame capture to D3D11 Present submission (NOT input-to-photon or network latency). Frames are never saved.".into()
            } else {
                "Callback-to-submit age includes CPU readback, handoff and GPU upload submission. It is NOT input-to-photon latency, GPU completion or network latency. Frames are never saved.".into()
            },
            ..Default::default()
        };
        Self {
            renderer: None,
            source: None,
            proxy,
            options,
            started: Instant::now(),
            duration_started: Instant::now(),
            capture_active_since: None,
            capture_requested: None,
            last_title: Instant::now(),
            age_sum: 0.0,
            age_max: 0.0,
            report,
            upload_timing: Timing::default(),
            submit_timing: Timing::default(),
            fps_tracker: metrics::FpsTracker::default(),
            pending_wgpu_probe: 0,
            session_bar: None,
            modifiers: winit::keyboard::ModifiersState::empty(),
            input_paused: false,
        }
    }
    fn start(&mut self) -> Result<(), String> {
        if self.source.is_some() {
            return Ok(());
        }
        self.capture_requested = Some(Instant::now());
        self.capture_active_since = self.capture_requested;
        let proxy = self.proxy.clone();
        let config = codedesk_infra_codec::CodecConfig {
            bitrate_kbps: self.options.bitrate_kbps,
            fps: self.options.fps,
        };
        if self.options.is_remote_viewer() {
            let ticket = remote::load_ticket(&self.options)?;
            let otp = remote::load_viewer_otp(&self.options)?;
            #[cfg(windows)]
            if let Some(ActiveRenderer::D3d11 { adapter_luid, .. }) = self.renderer.as_ref() {
                self.source = Some(VideoBackend::RemoteGpu(remote::RemoteGpuPipeline::start(
                    ticket,
                    otp,
                    &self.options,
                    *adapter_luid,
                    move || {
                        let _ = proxy.send_event(Event::FrameReady);
                    },
                )?));
                if let Some(renderer) = &self.renderer {
                    renderer.window().set_title(
                        "CodeDesk — SESIÓN REMOTA iroh + SPAKE2 (GPU D3D11) · Esc: cortar",
                    );
                }
                self.ensure_session_bar();
                return Ok(());
            }
            self.source = Some(VideoBackend::RemoteCpu(remote::RemoteCpuPipeline::start(
                ticket,
                otp,
                &self.options,
                move || {
                    let _ = proxy.send_event(Event::FrameReady);
                },
            )?));
            if let Some(renderer) = &self.renderer {
                renderer
                    .window()
                    .set_title("CodeDesk — SESIÓN REMOTA iroh + SPAKE2 · Esc: cortar");
            }
            self.ensure_session_bar();
            return Ok(());
        }
        #[cfg(windows)]
        if let Some(ActiveRenderer::D3d11 { adapter_luid, .. }) = self.renderer.as_ref() {
            self.source = Some(VideoBackend::Gpu(gpu_pipeline::GpuPipeline::start(
                self.options.test_pattern,
                self.options.monitor.unwrap_or(1),
                config,
                self.options.pattern_size,
                *adapter_luid,
                move || {
                    let _ = proxy.send_event(Event::FrameReady);
                },
            )?));
            if let Some(renderer) = &self.renderer {
                renderer.window().set_title(
                    "CodeDesk — VISTA LOCAL ACTIVA (GPU D3D11) · Espacio: pausar · Esc: terminar",
                );
            }
            return Ok(());
        }
        self.source = Some(VideoBackend::Cpu(CpuPipeline::start(
            self.options.test_pattern,
            self.options.monitor.unwrap_or(1),
            self.options.codec,
            config,
            self.options.pattern_size,
            move || {
                let _ = proxy.send_event(Event::FrameReady);
            },
        )?));
        if let Some(renderer) = &self.renderer {
            renderer
                .window()
                .set_title("CodeDesk — VISTA LOCAL ACTIVA · Espacio: pausar · Esc: terminar");
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        self.session_bar = None;
        if let Some(since) = self.capture_active_since.take() {
            self.report.capture_active_seconds += since.elapsed().as_secs_f64();
        }
        if self.report.frames_submitted > 0 && self.report.fps_submitted_window_last.is_none() {
            self.report.fps_submitted_window_last =
                Some(self.fps_tracker.window_fps(Instant::now()));
        }
        if let Some(mut source) = self.source.take() {
            let result = source.stop();
            let stats = source.stats();
            let run = source.report();
            match &source {
                VideoBackend::RemoteCpu(s) => {
                    let ui = s.ui_state();
                    self.report.latency = s.latency_report();
                    self.report.path = s.path_telemetry();
                    self.report.net = s.net_stats();
                    self.report.monitor_switches = ui.monitor_switches;
                    self.report.reconnects_succeeded = ui.reconnects_succeeded;
                }
                #[cfg(windows)]
                VideoBackend::RemoteGpu(s) => {
                    let ui = s.ui_state();
                    self.report.latency = s.latency_report();
                    self.report.path = s.path_telemetry();
                    self.report.net = s.net_stats();
                    self.report.monitor_switches = ui.monitor_switches;
                    self.report.reconnects_succeeded = ui.reconnects_succeeded;
                }
                _ => {}
            }
            self.report.pipeline_runs.push(run);
            self.report.frames_received += stats.received;
            self.report.pending_frames_overwritten += stats.overwritten;
            result?;
        }
        if let Some(renderer) = &mut self.renderer {
            renderer.clear();
            renderer
                .window()
                .set_title("CodeDesk — captura pausada · Espacio: iniciar · Esc: terminar");
        }
        Ok(())
    }
    fn forward_input(&self, cmd: codedesk_domain::InputCommand) {
        match &self.source {
            Some(VideoBackend::RemoteCpu(s)) => s.send_input(cmd),
            #[cfg(windows)]
            Some(VideoBackend::RemoteGpu(s)) => s.send_input(cmd),
            _ => {}
        }
    }
    fn forward_clipboard(&self, text: String) {
        match &self.source {
            Some(VideoBackend::RemoteCpu(s)) => s.send_clipboard(text),
            #[cfg(windows)]
            Some(VideoBackend::RemoteGpu(s)) => s.send_clipboard(text),
            _ => {}
        }
    }
    fn switch_monitor(&self, index: u8) {
        match &self.source {
            Some(VideoBackend::RemoteCpu(s)) => s.send_switch_monitor(index),
            #[cfg(windows)]
            Some(VideoBackend::RemoteGpu(s)) => s.send_switch_monitor(index),
            _ => {}
        }
    }
    fn remote_ui_state(&self) -> Option<remote::SessionUiState> {
        match &self.source {
            Some(VideoBackend::RemoteCpu(s)) => Some(s.ui_state()),
            #[cfg(windows)]
            Some(VideoBackend::RemoteGpu(s)) => Some(s.ui_state()),
            _ => None,
        }
    }
    fn build_bar_snapshot(&mut self, now: Instant) -> session_bar::BarSnapshot {
        let ui = self.remote_ui_state().unwrap_or_default();
        let fps = self.fps_tracker.window_fps(now);
        let (path_label, rtt_text) = match &self.source {
            Some(VideoBackend::RemoteCpu(s)) => {
                let label = match s.path_telemetry().path_kind {
                    codedesk_infra_net::PathKind::Direct => "directo",
                    codedesk_infra_net::PathKind::Relay => "relay",
                    codedesk_infra_net::PathKind::Custom => "otro",
                    codedesk_infra_net::PathKind::Unknown => "conectando",
                };
                let rtt = s
                    .latest_rtt_ms()
                    .map(|ms| format!(" · {ms:.0} ms"))
                    .unwrap_or_default();
                (label, rtt)
            }
            #[cfg(windows)]
            Some(VideoBackend::RemoteGpu(s)) => {
                let label = match s.path_telemetry().path_kind {
                    codedesk_infra_net::PathKind::Direct => "directo",
                    codedesk_infra_net::PathKind::Relay => "relay",
                    codedesk_infra_net::PathKind::Custom => "otro",
                    codedesk_infra_net::PathKind::Unknown => "conectando",
                };
                let rtt = s
                    .latest_rtt_ms()
                    .map(|ms| format!(" · {ms:.0} ms"))
                    .unwrap_or_default();
                (label, rtt)
            }
            _ => ("directo", String::new()),
        };
        let status_text = if let Some((attempt, max)) = ui.reconnecting {
            format!("Reconectando ({attempt}/{max})…")
        } else {
            format!(
                "{}×{} · {:.0} FPS{rtt_text} · {path_label}",
                self.report.frame_width, self.report.frame_height, fps
            )
        };
        let input_label = if !ui.granted_input {
            "Solo ver".into()
        } else if self.input_paused {
            "Input: Pausa".into()
        } else {
            "Input: ON".into()
        };
        session_bar::BarSnapshot {
            status_text,
            monitor_label: ui.monitor_label(),
            monitor_enabled: ui.monitors.len() >= 2,
            input_label,
            input_enabled: ui.granted_input,
            clipboard_enabled: ui.granted_clipboard,
        }
    }
    fn ensure_session_bar(&mut self) {
        if self.options.no_toolbar || self.session_bar.is_some() || !self.options.is_remote_viewer()
        {
            return;
        }
        #[cfg(windows)]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let Some(renderer) = &self.renderer else {
                return;
            };
            let Ok(handle) = renderer.window().window_handle() else {
                return;
            };
            let RawWindowHandle::Win32(raw) = handle.as_raw() else {
                return;
            };
            let hwnd = raw.hwnd.get() as usize;
            let initial = self.build_bar_snapshot(Instant::now());
            let proxy = self.proxy.clone();
            match session_bar::SessionBar::start(hwnd, initial, move |action| {
                let _ = proxy.send_event(Event::BarAction(action));
            }) {
                Ok(bar) => self.session_bar = Some(bar),
                Err(err) => eprintln!("Barra flotante no disponible: {err}"),
            }
        }
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: String) {
        eprintln!("CodeDesk: {error}");
        self.report.error = Some(error);
        event_loop.exit();
    }
    fn save_report(&mut self) {
        self.report.gpu_upload_cpu_time = self.upload_timing.summary();
        self.report.callback_to_submit = self.submit_timing.summary();
        self.report.frame_interval = self.fps_tracker.interval_summary();
        self.report.elapsed_seconds = self.started.elapsed().as_secs_f64();
        let active_secs = self.report.capture_active_seconds;
        self.report.fps_submitted_mean = self.fps_tracker.mean_fps(active_secs);
        if self.report.frames_submitted > 0 && self.report.fps_submitted_window_last.is_none() {
            self.report.fps_submitted_window_last =
                Some(self.fps_tracker.window_fps(Instant::now()));
        }
        if active_secs > 0.0 {
            if self.report.frames_received > 0 {
                self.report.fps_received_mean =
                    Some(self.report.frames_received as f64 / active_secs);
            }
            let total_decoded: u64 = self
                .report
                .pipeline_runs
                .iter()
                .map(|r| r.decoded_frames)
                .sum();
            if total_decoded > 0 {
                self.report.fps_decoded_mean = Some(total_decoded as f64 / active_secs);
            }
        }
        if self.report.frames_submitted > 0 {
            self.report.mean_callback_to_submit_ms =
                Some(self.age_sum / self.report.frames_submitted as f64);
            self.report.max_callback_to_submit_ms = Some(self.age_max);
        }
        if self.options.duration_seconds.is_some()
            && self.report.frames_submitted == 0
            && self.report.error.is_none()
        {
            self.report.error = Some("La prueba terminó sin presentar ningún cuadro".into());
        }
        match serde_json::to_string_pretty(&self.report) {
            Ok(json) => {
                println!("{json}");
                if let Some(path) = &self.options.report {
                    if let Err(error) = std::fs::write(path, json) {
                        let message = format!("No se pudo guardar el informe: {error}");
                        eprintln!("{message}");
                        self.report.error = Some(message);
                    }
                }
            }
            Err(error) => {
                self.report.error = Some(format!("No se pudo serializar el informe: {error}"))
            }
        }
    }
}
impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_title("CodeDesk — vista local · Espacio: iniciar monitor 1 · Esc: terminar")
                .with_inner_size(winit::dpi::LogicalSize::new(1100.0, 700.0)),
        ) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.fail(event_loop, error.to_string());
                return;
            }
        };
        if !self.options.test_pattern && !self.options.is_remote_viewer() {
            if let Err(error) = exclude_viewer_from_capture(&window) {
                self.fail(event_loop, error);
                return;
            }
        }
        #[cfg(windows)]
        if self.options.codec == CodecMode::H264Hardware {
            let luid = match gpu_pipeline::default_adapter_luid() {
                Ok(luid) => luid,
                Err(error) => {
                    self.fail(event_loop, error);
                    return;
                }
            };
            match d3d11_renderer::D3d11Renderer::new(window, luid) {
                Ok(renderer) => {
                    self.report.gpu_initialization_seconds = self.started.elapsed().as_secs_f64();
                    self.duration_started = Instant::now();
                    self.report.adapter = renderer.adapter_name.clone();
                    renderer.window.request_redraw();
                    self.renderer = Some(ActiveRenderer::D3d11 {
                        renderer,
                        adapter_luid: luid,
                        displayed: None,
                        pending_at: None,
                        pending_probe: 0,
                    });
                }
                Err(error) => {
                    self.fail(event_loop, error);
                    return;
                }
            }
            if self.options.monitor.is_some()
                || self.options.test_pattern
                || self.options.is_remote_viewer()
            {
                if let Err(error) = self.start() {
                    self.fail(event_loop, error);
                }
            }
            return;
        }
        match pollster::block_on(WgpuRenderer::new(window)) {
            Ok(renderer) => {
                self.report.gpu_initialization_seconds = self.started.elapsed().as_secs_f64();
                self.duration_started = Instant::now();
                self.report.adapter = renderer.adapter_name.clone();
                renderer.window.request_redraw();
                self.renderer = Some(ActiveRenderer::Wgpu(renderer));
            }
            Err(error) => {
                self.fail(event_loop, error.to_string());
                return;
            }
        }
        if self.options.monitor.is_some()
            || self.options.test_pattern
            || self.options.is_remote_viewer()
        {
            if let Err(error) = self.start() {
                self.fail(event_loop, error);
            }
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        if let Event::BarAction(action) = event {
            match action {
                session_bar::BarAction::CycleMonitor => {
                    if let Some(next) = self.remote_ui_state().and_then(|u| u.next_monitor_index())
                    {
                        self.switch_monitor(next);
                    }
                }
                session_bar::BarAction::ToggleInput => {
                    if self.remote_ui_state().is_some_and(|u| u.granted_input) {
                        self.input_paused = !self.input_paused;
                        if self.session_bar.is_some() {
                            let snap = self.build_bar_snapshot(Instant::now());
                            if let Some(bar) = &self.session_bar {
                                bar.update(snap);
                            }
                        }
                    }
                }
                session_bar::BarAction::SendClipboard => {
                    #[cfg(windows)]
                    {
                        use codedesk_domain::Clipboard;
                        if self.remote_ui_state().is_some_and(|u| u.granted_clipboard) {
                            if let Ok(Some(text)) =
                                codedesk_infra_input::WindowsClipboard.read_text()
                            {
                                self.forward_clipboard(text);
                            }
                        }
                    }
                }
                session_bar::BarAction::ToggleCollapse => {}
                session_bar::BarAction::Disconnect => event_loop.exit(),
            }
            return;
        }
        match (&self.source, &mut self.renderer) {
            (Some(src), Some(ActiveRenderer::Wgpu(renderer))) => {
                let maybe_frame = match src {
                    VideoBackend::Cpu(s) => s.take(),
                    VideoBackend::RemoteCpu(s) => s.take(),
                    #[cfg(windows)]
                    _ => return,
                };
                let Some(frame) = maybe_frame else {
                    return;
                };
                self.pending_wgpu_probe = frame.probe_id;
                (self.report.frame_width, self.report.frame_height) = frame.size();
                let upload_started = Instant::now();
                let result = renderer.upload(&frame);
                self.upload_timing
                    .record(upload_started.elapsed().as_secs_f64() * 1000.0);
                self.report.gpu_upload_bytes += frame.byte_len() as u64;
                match src {
                    VideoBackend::Cpu(s) => s.recycle(frame),
                    VideoBackend::RemoteCpu(s) => s.recycle(frame),
                    #[cfg(windows)]
                    _ => {}
                }
                if let Err(error) = result {
                    self.fail(event_loop, error);
                    return;
                }
                if self.options.verify_render && self.report.gpu_pattern_verified.is_none() {
                    if let Err(error) = renderer.verify_pattern() {
                        self.report.gpu_pattern_verified = Some(false);
                        self.fail(event_loop, error);
                        return;
                    }
                    self.report.gpu_pattern_verified = Some(true);
                }
                renderer.window.request_redraw();
            }
            #[cfg(windows)]
            (
                Some(src),
                Some(ActiveRenderer::D3d11 {
                    renderer,
                    displayed,
                    pending_at,
                    pending_probe,
                    ..
                }),
            ) => {
                let maybe_frame = match src {
                    VideoBackend::Gpu(s) => s.take_pending(),
                    VideoBackend::RemoteGpu(s) => s.take_pending(),
                    _ => return,
                };
                let Some(frame) = maybe_frame else {
                    return;
                };
                (self.report.frame_width, self.report.frame_height) = frame.size;
                let open_started = Instant::now();
                let pool_changed =
                    match renderer.ensure_pool(frame.pool_id, frame.handles, frame.size) {
                        Ok(changed) => changed,
                        Err(error) => {
                            self.fail(event_loop, error);
                            return;
                        }
                    };
                if pool_changed {
                    match src {
                        VideoBackend::Gpu(s) => s.ack_pool(frame.pool_id),
                        VideoBackend::RemoteGpu(s) => s.ack_pool(frame.pool_id),
                        _ => {}
                    }
                }
                self.upload_timing
                    .record(open_started.elapsed().as_secs_f64() * 1000.0);
                *displayed = Some((frame.pool_id, frame.slot, frame.expected_key));
                *pending_at = Some(frame.captured_at);
                *pending_probe = frame.probe_id;
                renderer.window.request_redraw();
            }
            _ => {}
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = new_mods.state();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && event.logical_key == Key::Named(NamedKey::Escape)
                {
                    event_loop.exit();
                    return;
                }
                if self.options.is_remote_viewer()
                    && self.options.request_clipboard
                    && event.state == ElementState::Pressed
                    && !event.repeat
                    && self.modifiers.control_key()
                    && self.modifiers.shift_key()
                    && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("c"))
                {
                    #[cfg(windows)]
                    {
                        use codedesk_domain::Clipboard;
                        if let Ok(Some(text)) = codedesk_infra_input::WindowsClipboard.read_text() {
                            self.forward_clipboard(text);
                        }
                    }
                    return;
                }
                if !self.options.is_remote_viewer() {
                    if event.state == ElementState::Pressed
                        && !event.repeat
                        && event.logical_key == Key::Named(NamedKey::Space)
                    {
                        let result = if self.source.is_some() {
                            self.stop()
                        } else {
                            self.start()
                        };
                        if let Err(error) = result {
                            self.fail(event_loop, error);
                        }
                    }
                    return;
                }
                if self.options.is_remote_viewer()
                    && event.state == ElementState::Pressed
                    && !event.repeat
                    && self.modifiers.control_key()
                    && self.modifiers.alt_key()
                {
                    match &event.logical_key {
                        Key::Character(c) if c.eq_ignore_ascii_case("m") => {
                            if let Some(next) =
                                self.remote_ui_state().and_then(|u| u.next_monitor_index())
                            {
                                self.switch_monitor(next);
                            }
                            return;
                        }
                        Key::Character(c) if c.eq_ignore_ascii_case("b") => {
                            if let Some(bar) = &self.session_bar {
                                bar.toggle_collapse();
                            }
                            return;
                        }
                        Key::Character(c) if c.len() == 1 => {
                            let b = c.as_bytes()[0];
                            if (b'1'..=b'9').contains(&b) {
                                self.switch_monitor(b - b'0');
                                return;
                            }
                        }
                        _ => {}
                    }
                }
                if self.options.is_remote_viewer()
                    && self.options.request_input
                    && event.state == ElementState::Pressed
                    && !event.repeat
                    && self.modifiers.control_key()
                    && self.modifiers.alt_key()
                {
                    match &event.logical_key {
                        Key::Character(c) if c.eq_ignore_ascii_case("l") => {
                            self.input_paused = !self.input_paused;
                            return;
                        }
                        Key::Character(c) if c.eq_ignore_ascii_case("w") && !self.input_paused => {
                            self.forward_input(codedesk_domain::InputCommand::Key {
                                scancode: 0x5B,
                                extended: true,
                                pressed: true,
                            });
                            self.forward_input(codedesk_domain::InputCommand::Key {
                                scancode: 0x5B,
                                extended: true,
                                pressed: false,
                            });
                            return;
                        }
                        Key::Named(NamedKey::Tab) if !self.input_paused => {
                            for (scancode, pressed) in
                                [(0x38, true), (0x0F, true), (0x0F, false), (0x38, false)]
                            {
                                self.forward_input(codedesk_domain::InputCommand::Key {
                                    scancode,
                                    extended: false,
                                    pressed,
                                });
                            }
                            return;
                        }
                        _ => {}
                    }
                }
                if self.options.request_input && !self.input_paused {
                    use winit::platform::scancode::PhysicalKeyExtScancode;
                    let pressed = event.state == ElementState::Pressed;
                    if let Some(raw_sc) = event.physical_key.to_scancode() {
                        let extended = raw_sc > 0xFF;
                        let cmd = codedesk_domain::InputCommand::Key {
                            scancode: (raw_sc & 0xFF) as u16,
                            extended,
                            pressed,
                        };
                        self.forward_input(cmd);
                    } else if pressed {
                        if let Some(text) = event.text.as_ref().map(|s| s.as_str()) {
                            if !text.is_empty()
                                && text.len() <= codedesk_protocol::MAX_INPUT_TEXT_BYTES
                            {
                                self.forward_input(codedesk_domain::InputCommand::Text {
                                    text: text.to_owned(),
                                });
                            }
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.options.request_input
                    && !self.input_paused
                    && self.report.frame_width > 0
                    && self.report.frame_height > 0
                {
                    if let Some(renderer) = &self.renderer {
                        let size = renderer.window().inner_size();
                        if size.width > 0 && size.height > 0 {
                            let (vx, vy, vw, vh) = renderer::viewport(
                                (size.width, size.height),
                                (self.report.frame_width, self.report.frame_height),
                            );
                            let px = position.x as f32;
                            let py = position.y as f32;
                            if vw > 1.0
                                && vh > 1.0
                                && px >= vx
                                && px <= vx + vw
                                && py >= vy
                                && py <= vy + vh
                            {
                                let nx =
                                    (((px - vx) / vw).clamp(0.0, 1.0) * 65535.0).round() as u16;
                                let ny =
                                    (((py - vy) / vh).clamp(0.0, 1.0) * 65535.0).round() as u16;
                                self.forward_input(
                                    codedesk_domain::InputCommand::PointerMoveNorm { x: nx, y: ny },
                                );
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.options.request_input && !self.input_paused {
                    let btn = match button {
                        winit::event::MouseButton::Left => {
                            Some(codedesk_domain::PointerButton::Left)
                        }
                        winit::event::MouseButton::Right => {
                            Some(codedesk_domain::PointerButton::Right)
                        }
                        winit::event::MouseButton::Middle => {
                            Some(codedesk_domain::PointerButton::Middle)
                        }
                        _ => None,
                    };
                    if let Some(button) = btn {
                        self.forward_input(codedesk_domain::InputCommand::PointerButton {
                            button,
                            pressed: state == ElementState::Pressed,
                        });
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.options.request_input && !self.input_paused {
                    let (dx, dy) = match delta {
                        winit::event::MouseScrollDelta::LineDelta(x, y) => {
                            (x.round() as i16, y.round() as i16)
                        }
                        winit::event::MouseScrollDelta::PixelDelta(pos) => (
                            (pos.x / 120.0).round() as i16,
                            (pos.y / 120.0).round() as i16,
                        ),
                    };
                    if dx != 0 || dy != 0 {
                        self.forward_input(codedesk_domain::InputCommand::PointerWheel { dx, dy });
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                    renderer.window().request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let mut presented_probe = 0u16;
                let draw_result = match &mut self.renderer {
                    Some(ActiveRenderer::Wgpu(renderer)) => {
                        let size = renderer.window.inner_size();
                        if size.width == 0 || size.height == 0 {
                            return;
                        }
                        let res = renderer.draw();
                        if matches!(res, Ok(Some(_))) {
                            presented_probe = std::mem::take(&mut self.pending_wgpu_probe);
                        }
                        res
                    }
                    #[cfg(windows)]
                    Some(ActiveRenderer::D3d11 {
                        renderer,
                        displayed,
                        pending_at,
                        pending_probe,
                        ..
                    }) => {
                        let size = renderer.window.inner_size();
                        if size.width == 0 || size.height == 0 {
                            return;
                        }
                        let slot_info = displayed.map(|(_, slot, key)| (slot, key));
                        let new_at = pending_at.take();
                        let res = renderer.draw_slot(slot_info, new_at);
                        if res.is_ok() {
                            if matches!(res, Ok(Some(_))) {
                                presented_probe = std::mem::take(pending_probe);
                            }
                            if let Some((_, _, key)) = displayed.as_mut() {
                                *key = 0;
                            }
                            if self.options.verify_render
                                && self.report.gpu_pattern_verified.is_none()
                            {
                                if let Some((_, slot, key)) = *displayed {
                                    if let Err(error) = renderer.verify_pattern(slot, key) {
                                        if let Some((pool_id, slot, _)) = *displayed {
                                            if let Some(VideoBackend::Gpu(src)) = &self.source {
                                                src.mark_slot_released(pool_id, slot);
                                            } else if let Some(VideoBackend::RemoteGpu(src)) =
                                                &self.source
                                            {
                                                src.mark_slot_released(pool_id, slot);
                                            }
                                        }
                                        self.report.gpu_pattern_verified = Some(false);
                                        self.fail(event_loop, error);
                                        return;
                                    }
                                    self.report.gpu_pattern_verified = Some(true);
                                }
                            }
                        }
                        res
                    }
                    None => return,
                };
                match draw_result {
                    Ok(Some(age)) => {
                        let presented_at = Instant::now();
                        self.report.frames_submitted += 1;
                        self.fps_tracker.record_frame(presented_at);
                        self.age_sum += age;
                        self.submit_timing.record(age);
                        self.age_max = self.age_max.max(age);
                        if presented_probe != 0 {
                            match &self.source {
                                Some(VideoBackend::RemoteCpu(s)) => {
                                    s.record_probe_presented(presented_probe, presented_at);
                                }
                                #[cfg(windows)]
                                Some(VideoBackend::RemoteGpu(s)) => {
                                    s.record_probe_presented(presented_probe, presented_at);
                                }
                                _ => {}
                            }
                            if self.options.test_pattern && self.options.measure_latency {
                                let probe_verified = match &self.renderer {
                                    Some(ActiveRenderer::Wgpu(renderer)) => {
                                        renderer.verify_probe_marker(presented_probe).ok()
                                    }
                                    #[cfg(windows)]
                                    Some(ActiveRenderer::D3d11 {
                                        renderer,
                                        displayed: Some((_, slot, key)),
                                        ..
                                    }) => renderer
                                        .verify_probe_marker(*slot, *key, presented_probe)
                                        .ok(),
                                    _ => None,
                                };
                                if let Some(ok) = probe_verified {
                                    match &self.source {
                                        Some(VideoBackend::RemoteCpu(s)) => {
                                            s.record_visual_probe(ok);
                                        }
                                        #[cfg(windows)]
                                        Some(VideoBackend::RemoteGpu(s)) => {
                                            s.record_visual_probe(ok);
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        #[cfg(windows)]
                        if let Some(ActiveRenderer::D3d11 {
                            displayed: Some((pool_id, slot, _)),
                            ..
                        }) = &self.renderer
                        {
                            // Release the slot back to the decoder only after offscreen checks finish.
                            if let Some(VideoBackend::Gpu(src)) = &self.source {
                                src.mark_slot_released(*pool_id, *slot);
                            } else if let Some(VideoBackend::RemoteGpu(src)) = &self.source {
                                src.mark_slot_released(*pool_id, *slot);
                            }
                        }
                        if self.report.first_frame_after_start_ms.is_none() {
                            self.report.first_frame_after_start_ms = self
                                .capture_requested
                                .map(|t| t.elapsed().as_secs_f64() * 1000.0);
                        }
                    }
                    Ok(None) => {
                        #[cfg(windows)]
                        if let Some(ActiveRenderer::D3d11 {
                            displayed: Some((pool_id, slot, _)),
                            ..
                        }) = &self.renderer
                        {
                            if let Some(VideoBackend::Gpu(src)) = &self.source {
                                src.mark_slot_released(*pool_id, *slot);
                            } else if let Some(VideoBackend::RemoteGpu(src)) = &self.source {
                                src.mark_slot_released(*pool_id, *slot);
                            }
                        }
                    }
                    Err(error) => self.fail(event_loop, error),
                }
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let duration_started = self.duration_started;
        if self
            .options
            .duration_seconds
            .is_some_and(|seconds| duration_started.elapsed() >= Duration::from_secs(seconds))
        {
            event_loop.exit();
            return;
        }
        if self.source.as_ref().is_some_and(|s| s.is_finished()) {
            let remote_clean = self.options.is_remote_viewer() && self.report.frames_submitted > 0;
            if let Err(error) = self.stop() {
                self.fail(event_loop, error);
            } else if remote_clean {
                event_loop.exit();
            } else {
                self.fail(event_loop, "La fuente de captura se cerró".into());
            }
            return;
        }
        if self.source.is_some() && now.duration_since(self.last_title) >= Duration::from_secs(1) {
            self.last_title = now;
            if self.renderer.is_some() {
                if self.options.is_remote_viewer() {
                    let ui = self.remote_ui_state().unwrap_or_default();
                    let snap = self.build_bar_snapshot(now);
                    if let Some(bar) = &self.session_bar {
                        bar.update(snap.clone());
                    }
                    let audio = if self.options.request_audio {
                        " · audio"
                    } else {
                        ""
                    };
                    let paused = if self.input_paused {
                        " · INPUT PAUSADO"
                    } else {
                        ""
                    };
                    let mon_tag = if ui.monitors.len() >= 2 {
                        format!(" · {}", ui.monitor_label())
                    } else {
                        String::new()
                    };
                    if let Some(renderer) = &self.renderer {
                        let tag = if matches!(renderer, ActiveRenderer::Wgpu(_)) {
                            ""
                        } else {
                            " (GPU D3D11)"
                        };
                        renderer.window().set_title(&format!(
                            "CodeDesk — REMOTO{tag} · {}{mon_tag}{audio}{paused} · Esc: cortar",
                            snap.status_text
                        ));
                    }
                } else if let Some(renderer) = &self.renderer {
                    let tag = if matches!(renderer, ActiveRenderer::Wgpu(_)) {
                        ""
                    } else {
                        " (GPU D3D11)"
                    };
                    renderer.window().set_title(&format!(
                        "CodeDesk — VISTA LOCAL ACTIVA{tag} · {}×{} · {} cuadros · Espacio: pausar · Esc: terminar",
                        self.report.frame_width, self.report.frame_height, self.report.frames_submitted
                    ));
                }
            }
        }
        let deadline = self
            .options
            .duration_seconds
            .map(|seconds| duration_started + Duration::from_secs(seconds));
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            deadline.map_or(now + Duration::from_millis(250), |d| {
                d.min(now + Duration::from_millis(250))
            }),
        ));
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Err(error) = self.stop() {
            self.report.error = Some(error);
        }
        self.save_report();
    }
}
#[cfg(windows)]
fn exclude_viewer_from_capture(window: &Window) -> Result<(), String> {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE},
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("No se obtuvo una ventana Win32".into());
    };
    // SAFETY: winit owns this live HWND, called on its creating UI thread.
    unsafe {
        SetWindowDisplayAffinity(
            HWND(handle.hwnd.get() as *mut std::ffi::c_void),
            WDA_EXCLUDEFROMCAPTURE,
        )
    }
    .map_err(|e| format!("No se pudo excluir el viewer de su propia captura: {e}"))
}
#[cfg(not(windows))]
fn exclude_viewer_from_capture(_: &Window) -> Result<(), String> {
    Err("La captura local requiere Windows".into())
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse(std::env::args().skip(1))?;
    if options.help {
        println!("{}", options::HELP);
        return Ok(());
    }
    if options.list_monitors {
        #[cfg(windows)]
        for monitor in codedesk_infra_capture::list_monitors()? {
            println!(
                "{}: {} ({}×{})",
                monitor.index, monitor.name, monitor.width, monitor.height
            );
        }
        #[cfg(not(windows))]
        return Err("La enumeración requiere Windows".into());
        return Ok(());
    }
    if !options.check_presence.is_empty() {
        let url = options
            .rendezvous
            .as_deref()
            .ok_or("--check-presence requiere --rendezvous")?;
        let online = codedesk_infra_net::rendezvous::check_presence(url, &options.check_presence)?;
        println!("{}", serde_json::to_string(&online)?);
        return Ok(());
    }
    if options.host {
        return remote::run_host(&options);
    }
    println!("{}", options::HELP);
    let event_loop = EventLoop::<Event>::with_user_event().build()?;
    let mut app = App::new(options, event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.report.error {
        return Err(error.into());
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("CodeDesk: {error}");
        #[cfg(windows)]
        if !std::env::args().any(|a| {
            a == "--duration-seconds"
                || a == "--test-pattern"
                || a == "--help"
                || a == "--list-monitors"
                || a == "--check-presence"
                || a == "--host"
                || a == "--connect"
                || a == "--connect-file"
                || a == "--connect-id"
        }) {
            use windows::{
                Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
                core::{HSTRING, w},
            };
            let text = HSTRING::from(format!("No se pudo iniciar la vista local.\n\n{error}"));
            // SAFETY: the strings live for the entire synchronous dialog call; no owner HWND.
            unsafe {
                MessageBoxW(
                    None,
                    &text,
                    w!("CodeDesk — captura local"),
                    MB_ICONERROR | MB_OK,
                );
            }
        }
        std::process::exit(1);
    }
}
