// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Cancelable Named Pipe server and supervised elevated-host lifecycle.
//! Security invariants:
//! - Never auto-installs a Windows service or modifies registry / UAC settings.
//! - Named Pipe ACL restricts access strictly to SYSTEM (`SY`) and local Administrators (`BA`).
//! - Remote SMB clients are rejected (`PIPE_REJECT_REMOTE_CLIENTS`).
//! - Never accepts arbitrary shell commands, paths, or `--hidden` flags.

use crate::{
    audit::AuditLog,
    desktop,
    policy::AgentPolicy,
    protocol::{
        AGENT_IPC_VERSION, AgentRequest, AgentResponse, DesktopKind, PERM_AUDIO, PERM_CLIPBOARD,
        PERM_FILES, PERM_INPUT, PERM_VIEW, PIPE_NAME,
    },
    sas::SasController,
};
use codedesk_domain::Permissions;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Only LocalSystem (SY) and local Administrators (BA) may connect to the agent pipe.
pub const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub executable: PathBuf,
    pub desktop: DesktopKind,
    pub desktop_name: &'static str,
    pub monitor: u8,
    pub permissions: Permissions,
    pub args: Vec<String>,
}

pub fn perms_from_mask(mask: u8) -> Permissions {
    Permissions {
        screen: mask & PERM_VIEW != 0,
        input: mask & PERM_INPUT != 0,
        clipboard: mask & PERM_CLIPBOARD != 0,
        files: mask & PERM_FILES != 0,
        audio: mask & PERM_AUDIO != 0,
    }
}

/// Validates and builds the fixed argument list for spawning an elevated `codedesk-viewer.exe`.
/// Refuses symlinks, missing executables, disabled elevation policy, and stealth flags.
pub fn build_elevated_launch_plan(
    policy: &AgentPolicy,
    viewer_exe: &Path,
    desktop: DesktopKind,
    monitor: u8,
    permissions_mask: u8,
) -> Result<LaunchPlan, String> {
    policy.can_elevate().map_err(str::to_owned)?;
    if !policy.require_visible_banner() {
        return Err("El indicador visible es obligatorio".into());
    }
    if !(1..=16).contains(&monitor) {
        return Err("Índice de monitor inválido (1–16)".into());
    }
    let permissions = perms_from_mask(permissions_mask);
    if permissions_mask & !crate::protocol::ALL_PERMS_MASK != 0 {
        return Err("Máscara de permisos con bits desconocidos".into());
    }
    if !permissions.screen {
        return Err("La sesión elevada requiere permiso de vista".into());
    }
    let desktop_name = desktop::desktop_object_name(desktop)
        .ok_or("No se reconoce el escritorio destino para la sesión elevada")?;
    let meta = std::fs::symlink_metadata(viewer_exe).map_err(|e| {
        format!(
            "Ejecutable viewer no encontrado ({}): {e}",
            viewer_exe.display()
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("El ejecutable viewer debe ser un archivo regular (no enlace)".into());
    }
    let mut args = vec![
        "--host".to_owned(),
        "--monitor".to_owned(),
        monitor.to_string(),
        "--codec".to_owned(),
        "h264-hw".to_owned(),
    ];
    if permissions.input {
        args.push("--allow-input".into());
    }
    if permissions.clipboard {
        args.push("--allow-clipboard".into());
    }
    if permissions.files {
        args.push("--allow-files".into());
    }
    if permissions.audio {
        args.push("--allow-audio".into());
    }
    Ok(LaunchPlan {
        executable: viewer_exe.to_path_buf(),
        desktop,
        desktop_name,
        monitor,
        permissions,
        args,
    })
}

/// Request dispatcher. Success requires a real supervised process; active session
/// additionally requires a fresh authenticated-session heartbeat from that process.
pub struct AgentServer {
    pub policy: AgentPolicy,
    pub audit: AuditLog,
    pub active_session: bool,
    pub active_input_granted: bool,
    pub viewer_exe: PathBuf,
    pub last_launch: Option<LaunchPlan>,
    state_dir: Option<PathBuf>,
    authenticated_session: Option<codedesk_domain::Session>,
    #[cfg(windows)]
    host: Option<crate::host_runtime::HostRuntime>,
    sas: SasController,
}

impl AgentServer {
    pub fn new(policy: AgentPolicy, audit: AuditLog, viewer_exe: PathBuf) -> Self {
        Self {
            policy,
            audit,
            active_session: false,
            active_input_granted: false,
            viewer_exe,
            last_launch: None,
            state_dir: None,
            authenticated_session: None,
            #[cfg(windows)]
            host: None,
            sas: SasController::default(),
        }
    }

    pub fn with_state_dir(mut self, state_dir: PathBuf) -> Self {
        self.state_dir = Some(state_dir);
        self
    }

    /// Called also during idle pipe waits: revoke on exit, stale heartbeat or deadline.
    pub fn tick(&mut self) {
        #[cfg(windows)]
        {
            if self.host.as_ref().is_some_and(|h| !h.running()) {
                self.host = None;
                self.last_launch = None;
                self.audit.append_best_effort(
                    "elevated_host_exit",
                    "ok",
                    "unknown",
                    None,
                    "process exited or deadline reached",
                );
            }
            self.authenticated_session = self.host.as_ref().and_then(|h| h.session());
        }
        self.active_session = self.authenticated_session.is_some();
        self.active_input_granted = self
            .authenticated_session
            .as_ref()
            .is_some_and(|s| s.authorize(codedesk_domain::Action::Input).is_ok());
    }

    fn stop_host(&mut self) {
        #[cfg(windows)]
        {
            self.host = None;
        }
        self.authenticated_session = None;
        self.active_session = false;
        self.active_input_granted = false;
        self.last_launch = None;
    }

    fn launch_host(&mut self, mut plan: LaunchPlan) -> Result<(), String> {
        self.policy.validate()?;
        #[cfg(windows)]
        {
            if self.host.is_some() {
                return Err("Detén el host elevado existente antes de iniciar otro".into());
            }
            let state = self
                .state_dir
                .as_ref()
                .ok_or("Configura el directorio de estado y host.json antes de iniciar el host")?;
            self.host = Some(crate::host_runtime::HostRuntime::start(
                &mut plan,
                state,
                self.policy.max_session_minutes,
            )?);
            self.last_launch = Some(plan);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = &mut plan;
            Err("El host elevado requiere Windows".into())
        }
    }

    pub fn handle_request(&mut self, request: AgentRequest, desktop: DesktopKind) -> AgentResponse {
        self.tick();
        match request {
            AgentRequest::Ping => AgentResponse::Pong {
                version: AGENT_IPC_VERSION,
                desktop,
            },
            AgentRequest::QueryStatus => AgentResponse::Status {
                active_session: self.active_session,
                desktop,
                elevated_allowed: self.policy.allow_elevation,
                sas_allowed: self.policy.allow_sas,
                unattended_allowed: self.policy.can_accept_unattended().is_ok(),
            },
            AgentRequest::RequestElevatedHost {
                monitor,
                permissions_mask,
            } => {
                match build_elevated_launch_plan(
                    &self.policy,
                    &self.viewer_exe,
                    // Consent must start on the interactive user desktop, never
                    // the agent's Session 0 desktop or an invisible window station.
                    DesktopKind::UserDefault,
                    monitor,
                    permissions_mask,
                ) {
                    Ok(plan) => match self.launch_host(plan) {
                        Ok(()) => {
                            self.audit.append_best_effort(
                                "elevated_host_started",
                                "ok",
                                desktop.as_str(),
                                None,
                                "managed process created; consent required",
                            );
                            AgentResponse::Ok
                        }
                        Err(message) => {
                            self.audit.append_best_effort(
                                "elevated_host_start_failed",
                                "error",
                                desktop.as_str(),
                                None,
                                &message,
                            );
                            AgentResponse::Error { message }
                        }
                    },
                    Err(reason) => {
                        self.audit.append_best_effort(
                            "elevated_host_denied",
                            "denied",
                            desktop.as_str(),
                            None,
                            &reason,
                        );
                        AgentResponse::Denied { reason }
                    }
                }
            }
            AgentRequest::SendSas => {
                if !self.policy.allow_sas {
                    let reason =
                        "El envío de Ctrl+Alt+Supr (SAS) está desactivado en la política local";
                    self.audit.append_best_effort(
                        "send_sas",
                        "denied",
                        desktop.as_str(),
                        None,
                        reason,
                    );
                    return AgentResponse::Denied {
                        reason: reason.into(),
                    };
                }
                if !self.active_session || !self.active_input_granted {
                    let reason = "SAS requiere una sesión activa con permiso de entrada";
                    self.audit.append_best_effort(
                        "send_sas",
                        "denied",
                        desktop.as_str(),
                        None,
                        reason,
                    );
                    return AgentResponse::Denied {
                        reason: reason.into(),
                    };
                }
                let result = self
                    .authenticated_session
                    .as_ref()
                    .ok_or_else(|| {
                        "No hay sesión autenticada vigente del host administrado".to_string()
                    })
                    .and_then(|session| self.sas.trigger_os_sas(&self.policy, session));
                match result {
                    Ok(()) => {
                        self.audit.append_best_effort(
                            "send_sas",
                            "ok",
                            desktop.as_str(),
                            None,
                            "dispatched",
                        );
                        AgentResponse::Ok
                    }
                    Err(message) => {
                        self.audit.append_best_effort(
                            "send_sas",
                            "error",
                            desktop.as_str(),
                            None,
                            &message,
                        );
                        AgentResponse::Error { message }
                    }
                }
            }
            AgentRequest::StopActiveHost => {
                self.stop_host();
                self.audit.append_best_effort(
                    "stop_active_host",
                    "ok",
                    desktop.as_str(),
                    None,
                    "requested",
                );
                AgentResponse::Ok
            }
        }
    }
}

/// Returns human-readable manual service registration instructions (never auto-executes).
pub fn service_spec(agent_exe: &Path, state_dir: &Path) -> String {
    format!(
        concat!(
            "CodeDesk Agent — especificación manual de servicio Windows (NO instalada automáticamente)\n",
            "ADVERTENCIA: No instales este servicio hasta completar la auditoría de seguridad de Sprints 1–4.\n\n",
            "Pipe IPC:  {pipe}\n",
            "ACL SDDL:  {sddl}  (solo SYSTEM y Administradores locales; clientes remotos rechazados)\n\n",
            "Crear servicio bajo demanda (PowerShell como Administrador):\n",
            "  sc.exe create CodeDeskAgent binPath= \"\\\"{exe}\\\" --run-service --state-dir \\\"{state}\\\"\" start= demand obj= LocalSystem\n",
            "  sc.exe description CodeDeskAgent \"Servicio auxiliar opcional de CodeDesk para UAC y acceso desatendido\"\n\n",
            "Política opcional para SendSAS (Ctrl+Alt+Supr):\n",
            "  gpedit.msc -> Configuración del equipo -> Plantillas administrativas -> Componentes de Windows ->\n",
            "  Opciones de inicio de sesión de Windows -> Deshabilitar o habilitar Secuencia de atención segura de software -> Servicios\n\n",
            "Desinstalar limpiamente:\n",
            "  sc.exe stop CodeDeskAgent\n",
            "  sc.exe delete CodeDeskAgent\n"
        ),
        pipe = PIPE_NAME,
        sddl = PIPE_SDDL,
        exe = agent_exe.display(),
        state = state_dir.display(),
    )
}

#[cfg(windows)]
pub fn run_pipe_server(server: &mut AgentServer, stop: Arc<AtomicBool>) -> Result<(), String> {
    run_named_pipe_server(server, stop, PIPE_NAME, Some(PIPE_SDDL))
}

#[cfg(windows)]
fn run_named_pipe_server(
    server: &mut AgentServer,
    stop: Arc<AtomicBool>,
    name: &str,
    sddl: Option<&str>,
) -> Result<(), String> {
    use crate::protocol::{
        MAX_IPC_FRAME_BYTES, decode_request, encode_response, encode_wire_frame,
    };
    use std::time::{Duration, Instant};
    let pipe = crate::pipe::Pipe::create(name, sddl)?;
    server.audit.append_best_effort(
        "pipe_server_start",
        "ok",
        "unknown",
        None,
        "restricted local pipe",
    );
    while !stop.load(Ordering::Acquire) {
        if pipe.connect(&stop, &mut || server.tick()).is_err() {
            pipe.disconnect();
            if stop.load(Ordering::Acquire) {
                break;
            }
            continue;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let exchange = (|| -> Result<(), String> {
            let mut header = [0u8; 4];
            pipe.read_exact(&mut header, &stop, deadline, &mut || server.tick())?;
            let len = u32::from_le_bytes(header) as usize;
            if !(2..=MAX_IPC_FRAME_BYTES).contains(&len) {
                return Err("Longitud IPC inválida".into());
            }
            let mut payload = vec![0u8; len];
            pipe.read_exact(&mut payload, &stop, deadline, &mut || server.tick())?;
            if stop.load(Ordering::Acquire) {
                return Err("Agente detenido".into());
            }
            let response = match decode_request(&payload) {
                Ok(request) => server.handle_request(request, desktop::detect_input_desktop()),
                Err(message) => AgentResponse::Error {
                    message: message.into(),
                },
            };
            let raw = encode_response(&response)
                .or_else(|_| {
                    encode_response(&AgentResponse::Error {
                        message: "La operación falló; consulta la auditoría local del agente"
                            .into(),
                    })
                })
                .and_then(|r| encode_wire_frame(&r))
                .map_err(str::to_owned)?;
            let response_deadline = Instant::now() + Duration::from_secs(5);
            pipe.write_all(&raw, &stop, response_deadline, &mut || server.tick())?;
            // Disconnecting immediately can discard an unread response. Wait
            // for client close/ACK with cancelable I/O, never FlushFileBuffers.
            let _ = pipe.read_exact(&mut [0u8; 1], &stop, response_deadline, &mut || {
                server.tick()
            });
            Ok(())
        })();
        let _ = exchange;
        pipe.disconnect();
    }
    server.stop_host();
    server.audit.append_best_effort(
        "pipe_server_stop",
        "ok",
        "unknown",
        None,
        "host and IPC stopped",
    );
    Ok(())
}
#[cfg(not(windows))]
pub fn run_pipe_server(_: &mut AgentServer, _: Arc<AtomicBool>) -> Result<(), String> {
    Err("El servidor Named Pipe de CodeDesk Agent requiere Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_fixture() -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "codedesk-agent-service-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let viewer = dir.join("codedesk-viewer.exe");
        std::fs::write(&viewer, b"stub").unwrap();
        let audit = dir.join("audit.jsonl");
        (dir, viewer, audit)
    }

    #[test]
    fn denies_elevation_and_sas_by_default_and_never_emits_hidden() {
        let (dir, viewer, audit) = temp_fixture();
        let mut server = AgentServer::new(AgentPolicy::default(), AuditLog::new(audit), viewer);
        assert!(matches!(
            server.handle_request(AgentRequest::Ping, DesktopKind::WinlogonSecure),
            AgentResponse::Pong {
                version: AGENT_IPC_VERSION,
                desktop: DesktopKind::WinlogonSecure
            }
        ));
        assert!(matches!(
            server.handle_request(
                AgentRequest::RequestElevatedHost {
                    monitor: 1,
                    permissions_mask: PERM_VIEW | PERM_INPUT,
                },
                DesktopKind::WinlogonSecure
            ),
            AgentResponse::Denied { .. }
        ));
        assert!(matches!(
            server.handle_request(AgentRequest::SendSas, DesktopKind::WinlogonSecure),
            AgentResponse::Denied { .. }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_strict_plan_but_never_reports_success_without_an_actual_process() {
        let (dir, viewer, audit) = temp_fixture();
        let mut server = AgentServer::new(
            AgentPolicy::new(false, true, false),
            AuditLog::new(audit),
            viewer,
        );
        assert!(matches!(
            server.handle_request(
                AgentRequest::RequestElevatedHost {
                    monitor: 2,
                    permissions_mask: PERM_VIEW | PERM_CLIPBOARD,
                },
                DesktopKind::WinlogonSecure
            ),
            AgentResponse::Error { .. }
        ));
        assert!(!server.active_session);
        assert!(server.last_launch.is_none());
        let plan = build_elevated_launch_plan(
            &server.policy,
            &server.viewer_exe,
            DesktopKind::WinlogonSecure,
            2,
            PERM_VIEW | PERM_CLIPBOARD,
        )
        .unwrap();
        assert_eq!(plan.desktop_name, r"winsta0\winlogon");
        assert!(!plan.args.iter().any(|a| a == "--hidden"));
        assert!(plan.args.contains(&"--allow-clipboard".to_owned()));
        assert!(!plan.args.contains(&"--allow-input".to_owned()));
        // SAS must remain denied when allow_sas is false and input wasn't granted.
        assert!(matches!(
            server.handle_request(AgentRequest::SendSas, DesktopKind::WinlogonSecure),
            AgentResponse::Denied { .. }
        ));
        assert_eq!(
            server.handle_request(AgentRequest::StopActiveHost, DesktopKind::WinlogonSecure),
            AgentResponse::Ok
        );
        assert!(!server.active_session);
        assert!(server.last_launch.is_none());
        let spec = service_spec(Path::new(r"C:\CodeDesk\codedesk-agent.exe"), &dir);
        assert!(spec.contains("D:P(A;;GA;;;SY)(A;;GA;;;BA)"));
        assert!(spec.contains("start= demand"));
        assert!(spec.contains("--run-service"));
        // Public status flags must never authorize SAS without the managed host context.
        server.policy.allow_sas = true;
        server.active_session = true;
        server.active_input_granted = true;
        assert!(matches!(
            server.handle_request(AgentRequest::SendSas, DesktopKind::UserDefault),
            AgentResponse::Denied { .. }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn fragmented_pipe_request_gets_complete_response_and_stop_wakes_next_accept() {
        use std::{
            io::{Read, Write},
            sync::mpsc,
            time::{Duration, Instant},
        };
        let (dir, viewer, audit) = temp_fixture();
        let name = format!(
            r"\\.\pipe\codedesk-agent-exchange-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let worker_name = name.clone();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut server = AgentServer::new(AgentPolicy::default(), AuditLog::new(audit), viewer);
            let result = run_named_pipe_server(&mut server, signal, &worker_name, None);
            done_tx.send(result).unwrap();
        });
        let started = Instant::now();
        let mut client = loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&name)
            {
                Ok(file) => break file,
                Err(_) if started.elapsed() < Duration::from_secs(3) => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("pipe did not start: {e}"),
            }
        };
        let frame = crate::protocol::encode_wire_frame(
            &crate::protocol::encode_request(&AgentRequest::Ping).unwrap(),
        )
        .unwrap();
        for byte in frame {
            client.write_all(&[byte]).unwrap();
        }
        let mut header = [0u8; 4];
        client.read_exact(&mut header).unwrap();
        let mut payload = vec![0; u32::from_le_bytes(header) as usize];
        client.read_exact(&mut payload).unwrap();
        assert!(matches!(
            crate::protocol::decode_response(&payload).unwrap(),
            AgentResponse::Pong { .. }
        ));
        drop(client);
        stop.store(true, Ordering::Release);
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
