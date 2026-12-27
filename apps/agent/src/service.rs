// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Secure Named Pipe server, strict elevated-host launch planner, and manual service spec.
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

/// Pure request dispatcher decoupled from Win32 pipe I/O for deterministic testing.
pub struct AgentServer {
    pub policy: AgentPolicy,
    pub audit: AuditLog,
    pub active_session: bool,
    pub active_input_granted: bool,
    pub viewer_exe: PathBuf,
    pub last_launch: Option<LaunchPlan>,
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
            sas: SasController::default(),
        }
    }

    pub fn handle_request(&mut self, request: AgentRequest, desktop: DesktopKind) -> AgentResponse {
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
                    desktop,
                    monitor,
                    permissions_mask,
                ) {
                    Ok(plan) => {
                        self.audit.append_best_effort(
                            "elevated_host_planned",
                            "ok",
                            desktop.as_str(),
                            None,
                            &format!("monitor={} desktop={}", plan.monitor, plan.desktop_name),
                        );
                        self.active_session = true;
                        self.active_input_granted = plan.permissions.input;
                        self.last_launch = Some(plan);
                        AgentResponse::Ok
                    }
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
                let result = if let (Ok(local), Ok(peer)) = (
                    codedesk_domain::DeviceId::parse("100000001"),
                    codedesk_domain::DeviceId::parse("100000002"),
                ) {
                    codedesk_domain::Session::request(&local, peer, Permissions::CONTROL)
                        .and_then(|mut s| {
                            s.authenticate()?;
                            s.accept(Permissions::CONTROL)?;
                            Ok(s)
                        })
                        .map_err(|e| e.to_string())
                        .and_then(|s| self.sas.trigger_os_sas(&self.policy, &s))
                } else {
                    Err("No se pudo construir contexto de sesión SAS".into())
                };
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
                self.active_session = false;
                self.active_input_granted = false;
                self.last_launch = None;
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
            "  sc.exe create CodeDeskAgent binPath= \"\\\"{exe}\\\" --run-pipe --state-dir \\\"{state}\\\"\" start= demand obj= LocalSystem\n",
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
    use crate::protocol::{
        MAX_IPC_FRAME_BYTES, decode_request, encode_response, encode_wire_frame,
        read_wire_frame_bounded,
    };
    use std::io::Cursor;
    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, LocalFree},
            Security::{
                Authorization::{
                    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
                },
                PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
            },
            Storage::FileSystem::{
                FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
            },
            System::Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
            },
        },
        core::PCWSTR,
    };

    let pipe_wide: Vec<u16> = PIPE_NAME.encode_utf16().chain(Some(0)).collect();
    let sddl_wide: Vec<u16> = PIPE_SDDL.encode_utf16().chain(Some(0)).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_wide.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("No se pudo construir ACL SDDL del pipe: {e}"))?;
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };
    let pipe = unsafe {
        let handle = CreateNamedPipeW(
            PCWSTR(pipe_wide.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            MAX_IPC_FRAME_BYTES as u32 + 4,
            MAX_IPC_FRAME_BYTES as u32 + 4,
            5000,
            Some(&sa),
        );
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(sd.0)));
        handle
    };
    if pipe.is_invalid() {
        return Err("No se pudo crear el Named Pipe restringido (requiere privilegios de Administrador o SYSTEM)".into());
    }
    server.audit.append_best_effort(
        "pipe_server_start",
        "ok",
        desktop::detect_input_desktop().as_str(),
        None,
        "sddl=SY,BA reject_remote=true",
    );

    struct PipeGuard(HANDLE);
    impl Drop for PipeGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let guard = PipeGuard(pipe);

    while !stop.load(Ordering::Acquire) {
        let connected = unsafe { ConnectNamedPipe(guard.0, None) };
        if let Err(err) = connected
            && err.code().0 as u32 != ERROR_PIPE_CONNECTED.0
        {
            continue;
        }
        let mut len_buf = [0u8; 4];
        let mut read = 0u32;
        let ok = unsafe { ReadFile(guard.0, Some(&mut len_buf), Some(&mut read), None) }.is_ok()
            && read == 4;
        if ok {
            let len = u32::from_le_bytes(len_buf) as usize;
            let resp = if !(2..=MAX_IPC_FRAME_BYTES).contains(&len) {
                AgentResponse::Error {
                    message: "Longitud de frame IPC inválida".into(),
                }
            } else {
                let mut body = vec![0u8; len];
                let body_ok = unsafe { ReadFile(guard.0, Some(&mut body), Some(&mut read), None) }
                    .is_ok()
                    && read as usize == len;
                if !body_ok {
                    AgentResponse::Error {
                        message: "Frame IPC truncado".into(),
                    }
                } else {
                    let mut combined = Vec::with_capacity(4 + len);
                    combined.extend_from_slice(&len_buf);
                    combined.extend_from_slice(&body);
                    let mut cursor = Cursor::new(combined);
                    match read_wire_frame_bounded(&mut cursor)
                        .and_then(|b| decode_request(&b).map_err(str::to_owned))
                    {
                        Ok(req) => server.handle_request(req, desktop::detect_input_desktop()),
                        Err(message) => AgentResponse::Error { message },
                    }
                }
            };
            if let Ok(raw) = encode_response(&resp).and_then(|r| encode_wire_frame(&r)) {
                let mut written = 0u32;
                let _ = unsafe { WriteFile(guard.0, Some(&raw), Some(&mut written), None) };
            }
        }
        unsafe {
            let _ = DisconnectNamedPipe(guard.0);
        }
    }
    server.audit.append_best_effort(
        "pipe_server_stop",
        "ok",
        desktop::detect_input_desktop().as_str(),
        None,
        "stopped",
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
    fn builds_strict_launch_plan_when_policy_allows_and_stops_cleanly() {
        let (dir, viewer, audit) = temp_fixture();
        let mut server = AgentServer::new(
            AgentPolicy::new(false, true, false),
            AuditLog::new(audit),
            viewer,
        );
        assert_eq!(
            server.handle_request(
                AgentRequest::RequestElevatedHost {
                    monitor: 2,
                    permissions_mask: PERM_VIEW | PERM_CLIPBOARD,
                },
                DesktopKind::WinlogonSecure
            ),
            AgentResponse::Ok
        );
        let plan = server.last_launch.as_ref().unwrap();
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
