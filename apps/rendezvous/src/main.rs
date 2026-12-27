// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use codedesk_rendezvous::{DEFAULT_TTL, Registry, serve};
use std::{net::SocketAddr, sync::Arc};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bind: SocketAddr = "127.0.0.1:21116".parse()?;
    let mut state_path = std::path::PathBuf::from("codedesk-rendezvous.sqlite");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                bind = args.next().ok_or("Falta dirección IP:PUERTO")?.parse()?;
            }
            "--state" => {
                state_path = args
                    .next()
                    .ok_or("Falta ruta del estado persistente")?
                    .into()
            }
            "--help" | "-h" => {
                println!(
                    "CodeDesk Rendezvous (ID 9 dígitos -> ticket iroh firmado)\n--bind IP:PUERTO  (por defecto 127.0.0.1:21116)\n--state RUTA  Base SQLite de propiedad de IDs (por defecto codedesk-rendezvous.sqlite)\nColoca TLS (Caddy/Nginx) delante si lo expones en Internet."
                );
                return Ok(());
            }
            other => return Err(format!("Argumento desconocido: {other}").into()),
        }
    }
    eprintln!(
        "CodeDesk rendezvous escuchando en http://{bind} (TTL {} s)",
        DEFAULT_TTL.as_secs()
    );
    let registry = Arc::new(Registry::persistent(DEFAULT_TTL, &state_path)?);
    tokio::select! {
        res = serve(bind, registry) => res?,
        _ = tokio::signal::ctrl_c() => {
            eprintln!("Rendezvous detenido.");
        }
    }
    Ok(())
}
