// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! CodeDesk privileged helper foundation (`codedesk-agent`).
//! Phase 2 skeleton: exposes diagnostic `--status` and safe-default policy/IPC without
//! installing any Windows service or opening TCP listeners.

use codedesk_agent::{desktop, policy::AgentPolicy, protocol::PIPE_NAME};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "CodeDesk Agent — base del servicio auxiliar UAC\n\n\
             --status    Muestra sesión de consola, escritorio activo y política local (JSON)\n\
             --help      Muestra esta ayuda"
        );
        return;
    }
    if args.iter().any(|a| a == "--status") || args.is_empty() {
        let policy = AgentPolicy::default();
        let desktop_kind = desktop::detect_input_desktop();
        let session_id = desktop::active_console_session_id()
            .map(|id| id.to_string())
            .unwrap_or_else(|| "null".into());
        println!(
            "{{\"pipe\":\"{}\",\"session_id\":{},\"desktop\":\"{}\",\"unattended_enabled\":{},\"allow_elevation\":{},\"allow_sas\":{},\"require_visible_banner\":{}}}",
            PIPE_NAME.replace('\\', "\\\\"),
            session_id,
            desktop_kind.as_str(),
            policy.unattended_enabled,
            policy.allow_elevation,
            policy.allow_sas,
            policy.require_visible_banner()
        );
        return;
    }
    eprintln!("Argumento desconocido. Usa --help o --status.");
    std::process::exit(2);
}
