// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Bounded, versioned binary IPC protocol for `\\.\pipe\codedesk-agent-v1`.
//! Never carries arbitrary shell commands or filesystem paths.

pub const PIPE_NAME: &str = r"\\.\pipe\codedesk-agent-v1";
pub const AGENT_IPC_VERSION: u8 = 1;
pub const MAX_IPC_FRAME_BYTES: usize = 4096;
pub const MAX_IPC_TEXT_BYTES: usize = 256;
pub const MAX_MONITOR_INDEX: u8 = 16;

/// Allowed permission bitmask matching `codedesk_domain::Permissions`.
pub const PERM_VIEW: u8 = 1 << 0;
pub const PERM_INPUT: u8 = 1 << 1;
pub const PERM_CLIPBOARD: u8 = 1 << 2;
pub const PERM_FILES: u8 = 1 << 3;
pub const PERM_AUDIO: u8 = 1 << 4;
pub const ALL_PERMS_MASK: u8 = PERM_VIEW | PERM_INPUT | PERM_CLIPBOARD | PERM_FILES | PERM_AUDIO;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopKind {
    UserDefault = 0,
    WinlogonSecure = 1,
    Unknown = 2,
}

impl DesktopKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserDefault => "default",
            Self::WinlogonSecure => "winlogon",
            Self::Unknown => "unknown",
        }
    }

    fn from_byte(value: u8) -> Result<Self, &'static str> {
        match value {
            0 => Ok(Self::UserDefault),
            1 => Ok(Self::WinlogonSecure),
            2 => Ok(Self::Unknown),
            _ => Err("Tipo de escritorio IPC inválido"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentRequest {
    Ping,
    QueryStatus,
    RequestElevatedHost { monitor: u8, permissions_mask: u8 },
    SendSas,
    StopActiveHost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentResponse {
    Pong {
        version: u8,
        desktop: DesktopKind,
    },
    Status {
        active_session: bool,
        desktop: DesktopKind,
        elevated_allowed: bool,
        sas_allowed: bool,
        unattended_allowed: bool,
    },
    Ok,
    Denied {
        reason: String,
    },
    Error {
        message: String,
    },
}

fn push_frame(tag: u8, payload: &[u8]) -> Result<Vec<u8>, &'static str> {
    let total = 2 + payload.len();
    if total > MAX_IPC_FRAME_BYTES {
        return Err("Mensaje IPC excede el límite permitido");
    }
    let mut out = Vec::with_capacity(total);
    out.push(AGENT_IPC_VERSION);
    out.push(tag);
    out.extend_from_slice(payload);
    Ok(out)
}

fn push_text(out: &mut Vec<u8>, text: &str) -> Result<(), &'static str> {
    let bytes = text.as_bytes();
    if bytes.len() > MAX_IPC_TEXT_BYTES {
        return Err("Texto IPC excede 256 bytes");
    }
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn read_text(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.len() < 2 {
        return Err("Texto IPC truncado");
    }
    let len = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
    if len > MAX_IPC_TEXT_BYTES || bytes.len() != 2 + len {
        return Err("Longitud de texto IPC inválida");
    }
    std::str::from_utf8(&bytes[2..])
        .map(str::to_owned)
        .map_err(|_| "Texto IPC no es UTF-8 válido")
}

pub fn encode_request(req: &AgentRequest) -> Result<Vec<u8>, &'static str> {
    match req {
        AgentRequest::Ping => push_frame(1, &[]),
        AgentRequest::QueryStatus => push_frame(2, &[]),
        AgentRequest::RequestElevatedHost {
            monitor,
            permissions_mask,
        } => {
            if !(1..=MAX_MONITOR_INDEX).contains(monitor) {
                return Err("Índice de monitor IPC inválido (1–16)");
            }
            if permissions_mask & !ALL_PERMS_MASK != 0 {
                return Err("Máscara de permisos IPC contiene bits desconocidos");
            }
            if permissions_mask & PERM_VIEW == 0 {
                return Err("La sesión elevada requiere permiso de vista (PERM_VIEW)");
            }
            push_frame(3, &[*monitor, *permissions_mask])
        }
        AgentRequest::SendSas => push_frame(4, &[]),
        AgentRequest::StopActiveHost => push_frame(5, &[]),
    }
}

pub fn decode_request(frame: &[u8]) -> Result<AgentRequest, &'static str> {
    if frame.len() < 2 || frame.len() > MAX_IPC_FRAME_BYTES {
        return Err("Tamaño de frame IPC inválido");
    }
    if frame[0] != AGENT_IPC_VERSION {
        return Err("Versión de protocolo IPC no soportada");
    }
    let payload = &frame[2..];
    match frame[1] {
        1 if payload.is_empty() => Ok(AgentRequest::Ping),
        2 if payload.is_empty() => Ok(AgentRequest::QueryStatus),
        3 if payload.len() == 2 => {
            let monitor = payload[0];
            let permissions_mask = payload[1];
            if !(1..=MAX_MONITOR_INDEX).contains(&monitor) {
                return Err("Índice de monitor IPC inválido (1–16)");
            }
            if permissions_mask & !ALL_PERMS_MASK != 0 {
                return Err("Máscara de permisos IPC contiene bits desconocidos");
            }
            if permissions_mask & PERM_VIEW == 0 {
                return Err("La sesión elevada requiere permiso de vista (PERM_VIEW)");
            }
            Ok(AgentRequest::RequestElevatedHost {
                monitor,
                permissions_mask,
            })
        }
        4 if payload.is_empty() => Ok(AgentRequest::SendSas),
        5 if payload.is_empty() => Ok(AgentRequest::StopActiveHost),
        _ => Err("Mensaje de solicitud IPC inválido o desconocido"),
    }
}

pub fn encode_response(resp: &AgentResponse) -> Result<Vec<u8>, &'static str> {
    match resp {
        AgentResponse::Pong { version, desktop } => push_frame(1, &[*version, *desktop as u8]),
        AgentResponse::Status {
            active_session,
            desktop,
            elevated_allowed,
            sas_allowed,
            unattended_allowed,
        } => {
            let flags = u8::from(*active_session)
                | (u8::from(*elevated_allowed) << 1)
                | (u8::from(*sas_allowed) << 2)
                | (u8::from(*unattended_allowed) << 3);
            push_frame(2, &[flags, *desktop as u8])
        }
        AgentResponse::Ok => push_frame(3, &[]),
        AgentResponse::Denied { reason } => {
            let mut payload = Vec::new();
            push_text(&mut payload, reason)?;
            push_frame(4, &payload)
        }
        AgentResponse::Error { message } => {
            let mut payload = Vec::new();
            push_text(&mut payload, message)?;
            push_frame(5, &payload)
        }
    }
}

pub fn decode_response(frame: &[u8]) -> Result<AgentResponse, &'static str> {
    if frame.len() < 2 || frame.len() > MAX_IPC_FRAME_BYTES {
        return Err("Tamaño de respuesta IPC inválido");
    }
    if frame[0] != AGENT_IPC_VERSION {
        return Err("Versión de respuesta IPC no soportada");
    }
    let payload = &frame[2..];
    match frame[1] {
        1 if payload.len() == 2 => Ok(AgentResponse::Pong {
            version: payload[0],
            desktop: DesktopKind::from_byte(payload[1])?,
        }),
        2 if payload.len() == 2 => {
            let flags = payload[0];
            if flags & !0b1111 != 0 {
                return Err("Banderas de estado IPC desconocidas");
            }
            Ok(AgentResponse::Status {
                active_session: flags & 1 != 0,
                elevated_allowed: flags & (1 << 1) != 0,
                sas_allowed: flags & (1 << 2) != 0,
                unattended_allowed: flags & (1 << 3) != 0,
                desktop: DesktopKind::from_byte(payload[1])?,
            })
        }
        3 if payload.is_empty() => Ok(AgentResponse::Ok),
        4 => Ok(AgentResponse::Denied {
            reason: read_text(payload)?,
        }),
        5 => Ok(AgentResponse::Error {
            message: read_text(payload)?,
        }),
        _ => Err("Respuesta IPC inválida o desconocida"),
    }
}

/// Wraps an encoded IPC frame with a 4-byte LE length prefix for stream/pipe transport.
pub fn encode_wire_frame(payload: &[u8]) -> Result<Vec<u8>, &'static str> {
    if payload.len() < 2 || payload.len() > MAX_IPC_FRAME_BYTES {
        return Err("Tamaño de frame IPC fuera de límite");
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Reads a strictly bounded length-prefixed IPC frame before allocating the buffer.
pub fn read_wire_frame_bounded<R: std::io::Read>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    reader
        .read_exact(&mut len_buf)
        .map_err(|e| format!("Error leyendo longitud IPC: {e}"))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if !(2..=MAX_IPC_FRAME_BYTES).contains(&len) {
        return Err("Longitud de frame IPC inválida o demasiado grande".into());
    }
    let mut payload = vec![0u8; len];
    reader
        .read_exact(&mut payload)
        .map_err(|e| format!("Error leyendo cuerpo IPC: {e}"))?;
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_requests_and_responses() {
        for req in [
            AgentRequest::Ping,
            AgentRequest::QueryStatus,
            AgentRequest::RequestElevatedHost {
                monitor: 1,
                permissions_mask: PERM_VIEW | PERM_INPUT,
            },
            AgentRequest::SendSas,
            AgentRequest::StopActiveHost,
        ] {
            let bytes = encode_request(&req).unwrap();
            assert_eq!(decode_request(&bytes).unwrap(), req);
        }

        for resp in [
            AgentResponse::Pong {
                version: AGENT_IPC_VERSION,
                desktop: DesktopKind::UserDefault,
            },
            AgentResponse::Status {
                active_session: true,
                desktop: DesktopKind::WinlogonSecure,
                elevated_allowed: false,
                sas_allowed: false,
                unattended_allowed: false,
            },
            AgentResponse::Ok,
            AgentResponse::Denied {
                reason: "Política local".into(),
            },
            AgentResponse::Error {
                message: "Escritorio no accesible".into(),
            },
        ] {
            let bytes = encode_response(&resp).unwrap();
            assert_eq!(decode_response(&bytes).unwrap(), resp);
        }
    }

    #[test]
    fn rejects_bad_version_oversize_and_invalid_fields() {
        assert!(decode_request(&[]).is_err());
        assert!(decode_request(&[99, 1]).is_err());
        assert!(decode_request(&[AGENT_IPC_VERSION, 9]).is_err());
        assert!(decode_request(&[AGENT_IPC_VERSION, 1, 0]).is_err());
        assert!(
            encode_request(&AgentRequest::RequestElevatedHost {
                monitor: 0,
                permissions_mask: PERM_VIEW,
            })
            .is_err()
        );
        assert!(
            encode_request(&AgentRequest::RequestElevatedHost {
                monitor: 1,
                permissions_mask: 0x80,
            })
            .is_err()
        );
        assert!(decode_request(&vec![AGENT_IPC_VERSION; MAX_IPC_FRAME_BYTES + 1]).is_err());
        assert!(
            encode_response(&AgentResponse::Denied {
                reason: "x".repeat(MAX_IPC_TEXT_BYTES + 1),
            })
            .is_err()
        );
        assert!(decode_response(&[AGENT_IPC_VERSION, 2, 0b10000, 0]).is_err());
        assert!(
            encode_request(&AgentRequest::RequestElevatedHost {
                monitor: 1,
                permissions_mask: PERM_INPUT,
            })
            .is_err(),
            "RequestElevatedHost must require PERM_VIEW"
        );
        let framed = encode_wire_frame(&encode_request(&AgentRequest::Ping).unwrap()).unwrap();
        let mut cursor = std::io::Cursor::new(framed);
        let read_back = read_wire_frame_bounded(&mut cursor).unwrap();
        assert_eq!(decode_request(&read_back).unwrap(), AgentRequest::Ping);
        let mut oversized = std::io::Cursor::new(((MAX_IPC_FRAME_BYTES as u32) + 1).to_le_bytes());
        assert!(read_wire_frame_bounded(&mut oversized).is_err());
    }
}
