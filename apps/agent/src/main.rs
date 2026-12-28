// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! CodeDesk privileged helper (`codedesk-agent`).
//! Sprint 5 implementation: fail-closed policy, DPAPI unattended vault (PBKDF2 + TOTP anti-replay),
//! bounded JSONL audit log, policy-guarded SendSAS, supervised elevated host, SCM integration
//! and cancelable SDDL-restricted Named Pipe. Never auto-installs a service or disables UAC.

use codedesk_agent::{
    audit::AuditLog,
    desktop,
    policy::AgentPolicy,
    protocol::PIPE_NAME,
    service::{AgentServer, PIPE_SDDL, run_pipe_server, service_spec},
    unattended::{enroll_vault, revoke_vault},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

const HELP: &str = concat!(
    "CodeDesk Agent — servicio auxiliar UAC y acceso desatendido (apagado por defecto)\n\n",
    "  --status                          Muestra estado local y política en JSON (sin secretos)\n",
    "  --state-dir RUTA                  Carpeta de estado (por defecto %ProgramData%\\CodeDesk\\agent)\n",
    "  --policy-init                     Crea policy.json seguro con todo desactivado (no sobrescribe)\n",
    "  --allow-peer HEX64                Añade una identidad Ed25519 completa a la allowlist\n",
    "  --revoke-peer HEX64               Quita una identidad Ed25519 de la allowlist\n",
    "  --enroll-unattended               Aprovisiona bóveda DPAPI (requiere --password-file RUTA)\n",
    "    --password-file RUTA            Archivo con contraseña desatendida (12–128 bytes)\n",
    "    --label NOMBRE                  Etiqueta TOTP (por defecto CodeDesk-Host)\n",
    "    --machine-scope                 Cifra con DPAPI de máquina (solo si lo usará LocalSystem)\n",
    "  --revoke-unattended               Elimina la bóveda DPAPI y apaga unattended_enabled\n",
    "  --run-pipe                        Ejecuta el servidor Named Pipe (ACL SY+BA, sin red)\n",
    "  --run-service                     Ejecuta mediante el SCM Windows (no instala el servicio)\n",
    "  --print-service-spec              Imprime comandos manuales sc.exe (NO instala nada)\n",
    "  --help                            Muestra esta ayuda\n"
);

fn default_state_dir() -> PathBuf {
    if let Some(program_data) = std::env::var_os("ProgramData") {
        return PathBuf::from(program_data).join("CodeDesk").join("agent");
    }
    PathBuf::from("agent-state")
}

fn sibling_viewer_exe() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let name = if cfg!(windows) {
        "codedesk-viewer.exe"
    } else {
        "codedesk-viewer"
    };
    exe_dir.join(name)
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let mut state_dir = default_state_dir();
    let mut action: Option<String> = None;
    let mut peer_arg: Option<String> = None;
    let mut password_file: Option<PathBuf> = None;
    let mut label = String::from("CodeDesk-Host");
    let mut machine_scope = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            "--state-dir" => {
                state_dir = PathBuf::from(args.next().ok_or("Falta la ruta para --state-dir")?);
            }
            "--password-file" => {
                password_file = Some(PathBuf::from(
                    args.next().ok_or("Falta la ruta para --password-file")?,
                ));
            }
            "--label" => {
                label = args.next().ok_or("Falta etiqueta para --label")?;
            }
            "--machine-scope" => machine_scope = true,
            "--allow-peer" | "--revoke-peer" => {
                if action.is_some() {
                    return Err("Indica una sola acción por invocación".into());
                }
                peer_arg = Some(args.next().ok_or("Falta clave Ed25519 de 64 hex")?);
                action = Some(arg);
            }
            "--status"
            | "--policy-init"
            | "--enroll-unattended"
            | "--revoke-unattended"
            | "--run-pipe"
            | "--run-service"
            | "--print-service-spec" => {
                if action.is_some() {
                    return Err("Indica una sola acción por invocación".into());
                }
                action = Some(arg);
            }
            _ => return Err(format!("Argumento desconocido: {arg}. Usa --help.")),
        }
    }

    let policy_path = state_dir.join("policy.json");
    let vault_path = state_dir.join("unattended.vault");
    let audit = AuditLog::new(state_dir.join("audit.jsonl"));

    match action.as_deref().unwrap_or("--status") {
        "--status" => {
            let policy = AgentPolicy::load_or_default(&policy_path)?;
            let desktop_kind = desktop::detect_input_desktop();
            let session_id = desktop::active_console_session_id();
            let status = serde_json::json!({
                "pipe": PIPE_NAME,
                "sddl": PIPE_SDDL,
                "session_id": session_id,
                "desktop": desktop_kind.as_str(),
                "secure_desktop": desktop_kind == codedesk_agent::protocol::DesktopKind::WinlogonSecure,
                "state_dir": state_dir.display().to_string(),
                "policy_exists": policy_path.is_file(),
                "vault_present": vault_path.is_file(),
                "unattended_enabled": policy.unattended_enabled,
                "allow_elevation": policy.allow_elevation,
                "allow_sas": policy.allow_sas,
                "require_totp": policy.require_totp,
                "max_session_minutes": policy.max_session_minutes,
                "allowed_peers_count": policy.allowed_peer_keys.len(),
                "require_visible_banner": policy.require_visible_banner(),
            });
            println!(
                "{}",
                serde_json::to_string(&status).map_err(|e| e.to_string())?
            );
        }
        "--policy-init" => {
            if policy_path.exists() {
                return Err(format!(
                    "Ya existe {}. No se sobrescribió la política.",
                    policy_path.display()
                ));
            }
            let policy = AgentPolicy::default();
            policy.save_to_path(&policy_path)?;
            audit.append_best_effort(
                "policy_init",
                "ok",
                desktop::detect_input_desktop().as_str(),
                None,
                "defaults=deny",
            );
            println!("Política segura creada en {}", policy_path.display());
        }
        "--allow-peer" => {
            let peer = peer_arg.ok_or("Falta clave Ed25519")?;
            let mut policy = AgentPolicy::load_or_default(&policy_path)?;
            let added = policy.allow_peer(&peer)?;
            policy.save_to_path(&policy_path)?;
            audit.append_best_effort(
                "allow_peer",
                if added { "ok" } else { "noop" },
                desktop::detect_input_desktop().as_str(),
                Some(&peer.to_ascii_lowercase()),
                "allowlist updated",
            );
            println!(
                "{}",
                if added {
                    "Identidad Ed25519 añadida a la allowlist."
                } else {
                    "La identidad ya estaba permitida."
                }
            );
        }
        "--revoke-peer" => {
            let peer = peer_arg.ok_or("Falta clave Ed25519")?;
            let mut policy = AgentPolicy::load_or_default(&policy_path)?;
            let removed = policy.revoke_peer(&peer)?;
            if policy.allowed_peer_keys.is_empty() && policy.unattended_enabled {
                policy.unattended_enabled = false;
            }
            policy.save_to_path(&policy_path)?;
            audit.append_best_effort(
                "revoke_peer",
                if removed { "ok" } else { "noop" },
                desktop::detect_input_desktop().as_str(),
                Some(&peer.to_ascii_lowercase()),
                "allowlist updated",
            );
            println!(
                "{}",
                if removed {
                    "Identidad Ed25519 revocada."
                } else {
                    "La identidad no estaba en la allowlist."
                }
            );
        }
        "--enroll-unattended" => {
            let pw_path = password_file
                .ok_or("--enroll-unattended requiere --password-file RUTA (no se pasan contraseñas por CLI)")?;
            let meta = std::fs::symlink_metadata(&pw_path)
                .map_err(|e| format!("No se pudo acceder a --password-file: {e}"))?;
            if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 1024 {
                return Err("Archivo de contraseña inválido o demasiado grande".into());
            }
            let password = std::fs::read_to_string(&pw_path)
                .map_err(|e| format!("No se pudo leer --password-file: {e}"))?;
            let summary = enroll_vault(&vault_path, &label, &password, machine_scope)?;
            audit.append_best_effort(
                "enroll_unattended",
                "ok",
                desktop::detect_input_desktop().as_str(),
                None,
                if machine_scope {
                    "scope=machine"
                } else {
                    "scope=user"
                },
            );
            println!("Bóveda DPAPI creada en {}", vault_path.display());
            println!("Importa esta URI TOTP en tu app autenticadora (se muestra una sola vez):");
            println!("{}", summary.totp_uri);
            println!(
                "NOTA: unattended_enabled sigue en false hasta que lo habilites en policy.json con al menos un peer permitido."
            );
        }
        "--revoke-unattended" => {
            let removed = revoke_vault(&vault_path)?;
            let mut policy = AgentPolicy::load_or_default(&policy_path)?;
            policy.unattended_enabled = false;
            policy.save_to_path(&policy_path)?;
            audit.append_best_effort(
                "revoke_unattended",
                if removed { "ok" } else { "noop" },
                desktop::detect_input_desktop().as_str(),
                None,
                "unattended disabled",
            );
            println!("Acceso desatendido desactivado y bóveda eliminada.");
        }
        "--print-service-spec" => {
            let agent_exe =
                std::env::current_exe().unwrap_or_else(|_| PathBuf::from("codedesk-agent.exe"));
            print!("{}", service_spec(&agent_exe, &state_dir));
        }
        "--run-pipe" => {
            let policy = AgentPolicy::load_or_default(&policy_path)?;
            let mut server =
                AgentServer::new(policy, audit, sibling_viewer_exe()).with_state_dir(state_dir);
            let stop = Arc::new(AtomicBool::new(false));
            #[cfg(windows)]
            codedesk_agent::windows_service::install_console_stop(stop.clone())?;
            run_pipe_server(&mut server, stop)?;
        }
        "--run-service" => {
            #[cfg(windows)]
            codedesk_agent::windows_service::run(state_dir, sibling_viewer_exe())?;
            #[cfg(not(windows))]
            return Err("El servicio requiere Windows".into());
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("CodeDesk Agent: {err}");
        std::process::exit(2);
    }
}
