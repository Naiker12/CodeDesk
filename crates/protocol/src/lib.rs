// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Versioned wire protocol for CodeDesk P2P sessions (control, PAKE auth, video, input, clipboard).
//! Pure Rust, zero OS/UI/network dependencies. All lengths are validated before allocating.

pub const VERSION: u16 = 5;
pub const ALPN: &[u8] = b"codedesk/5";
pub const MAX_CONTROL_BYTES: usize = 64 * 1024;
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_CHAT_BYTES: usize = 2000;
pub const MAX_INPUT_BYTES: usize = 1024;
pub const MAX_INPUT_TEXT_BYTES: usize = 256;
pub const MAX_FILE_CHUNK_BYTES: usize = 256 * 1024;
pub const MAX_FILE_NAME_BYTES: usize = 128;
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_VIDEO_PACKET_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_AUDIO_PACKET_BYTES: usize = 16 * 1024;
pub const MAX_AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const MIN_AUDIO_SAMPLE_RATE: u32 = 8_000;
pub const MAX_AUDIO_CHANNELS: u8 = 2;
pub const AUDIO_HEADER_LEN: usize = 24;
pub const MAX_VIDEO_DIM: u32 = 4096;
pub const MAX_FPS: u32 = 120;
pub const MAX_BITRATE_KBPS: u32 = 100_000;
pub const MIN_BITRATE_KBPS: u32 = 64;
pub const MAX_CODECS_LIST: usize = 8;
pub const MAX_MONITORS_LIST: usize = 16;
pub const MAX_MONITOR_NAME_BYTES: usize = 64;
pub const MAX_PEER_NAME_BYTES: usize = 64;
pub const MAX_PEER_OS_BYTES: usize = 48;
pub const MAX_PEER_DEVICE_ID_BYTES: usize = 16;
pub const VIDEO_HEADER_LEN: usize = 34;

pub const PERM_VIEW: u8 = 0b0000_0001;
pub const PERM_INPUT: u8 = 0b0000_0010;
pub const PERM_CLIPBOARD: u8 = 0b0000_0100;
pub const PERM_FILES: u8 = 0b0000_1000;
pub const PERM_AUDIO: u8 = 0b0001_0000;
pub const PERM_KNOWN_MASK: u8 = 0b0001_1111;

pub fn validate_envelope(version: u16, payload_len: usize) -> Result<(), &'static str> {
    if version != VERSION {
        return Err("Versión incompatible");
    }
    if payload_len > MAX_CONTROL_BYTES {
        return Err("Mensaje demasiado grande");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WireCodec {
    H264Hardware = 1,
    H264Software = 2,
}
impl WireCodec {
    pub fn from_u8(value: u8) -> Result<Self, &'static str> {
        match value {
            1 => Ok(Self::H264Hardware),
            2 => Ok(Self::H264Software),
            _ => Err("Códec de protocolo desconocido"),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::H264Hardware => "h264-hw",
            Self::H264Software => "h264",
        }
    }
}

/// Picks the highest-priority codec supported by both peers (prefers hardware H.264).
pub fn negotiate_codec(host: &[WireCodec], viewer: &[WireCodec]) -> Option<WireCodec> {
    for preferred in [WireCodec::H264Hardware, WireCodec::H264Software] {
        if host.contains(&preferred) && viewer.contains(&preferred) {
            return Some(preferred);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyframeReason {
    Initial = 1,
    SequenceGap = 2,
    DecodeError = 3,
    ResolutionChange = 4,
}
impl KeyframeReason {
    pub fn from_u8(value: u8) -> Result<Self, &'static str> {
        match value {
            1 => Ok(Self::Initial),
            2 => Ok(Self::SequenceGap),
            3 => Ok(Self::DecodeError),
            4 => Ok(Self::ResolutionChange),
            _ => Err("Razón de keyframe desconocida"),
        }
    }
}

pub fn validate_video_params(
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
) -> Result<(), &'static str> {
    if width < 2 || height < 2 || width > MAX_VIDEO_DIM || height > MAX_VIDEO_DIM {
        return Err("Resolución fuera de rango");
    }
    if width % 2 != 0 || height % 2 != 0 {
        return Err("La resolución debe ser par");
    }
    if !(1..=MAX_FPS).contains(&fps) {
        return Err("FPS fuera de rango");
    }
    if !(MIN_BITRATE_KBPS..=MAX_BITRATE_KBPS).contains(&bitrate_kbps) {
        return Err("Bitrate fuera de rango");
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WirePeerInfo {
    /// Self-reported (UNVERIFIED) display name/alias. Verified identity is the Ed25519 EndpointId.
    pub name: String,
    /// Self-reported OS label (e.g. "Windows 11", "Linux").
    pub os: String,
    /// Self-reported 9-digit display ID if provided (empty when omitted).
    pub device_id: String,
}

impl WirePeerInfo {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.name.len() > MAX_PEER_NAME_BYTES || self.name.chars().any(char::is_control) {
            return Err("Nombre de equipo remoto inválido");
        }
        if self.os.len() > MAX_PEER_OS_BYTES || self.os.chars().any(char::is_control) {
            return Err("Etiqueta de sistema operativo inválida");
        }
        if self.device_id.len() > MAX_PEER_DEVICE_ID_BYTES {
            return Err("ID de equipo remoto inválido");
        }
        if !self.device_id.is_empty()
            && (self.device_id.len() != 9
                || !self.device_id.bytes().all(|b| b.is_ascii_digit())
                || self.device_id == "000000000")
        {
            return Err("ID de equipo remoto debe ser vacío o 9 dígitos válidos");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireMonitorInfo {
    pub index: u8,
    pub width: u32,
    pub height: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlMessage {
    Hello {
        version: u16,
        codecs: Vec<WireCodec>,
        max_width: u32,
        max_height: u32,
        max_fps: u32,
        bitrate_kbps: u32,
        requested_perms: u8,
        pake_msg: Vec<u8>,
        /// Self-reported metadata for host consent UI (never used for authorization).
        peer_info: WirePeerInfo,
    },
    Negotiated {
        version: u16,
        codec: WireCodec,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        granted_perms: u8,
        pake_msg: Vec<u8>,
    },
    AuthConfirm {
        mac: [u8; 32],
    },
    AuthOk,
    ConsentPending,
    Reject {
        version: u16,
        code: u16,
        message: String,
    },
    RequestKeyframe {
        reason: KeyframeReason,
        last_good_seq: u64,
    },
    ClipboardText {
        text: String,
    },
    ChatMessage {
        text: String,
    },
    LatencyPing {
        probe_id: u32,
        sent_at_us: u64,
    },
    LatencyPong {
        probe_id: u32,
        sent_at_us: u64,
        host_processing_us: u64,
    },
    MonitorList {
        active_index: u8,
        monitors: Vec<WireMonitorInfo>,
    },
    SwitchMonitor {
        index: u8,
    },
    MonitorChanged {
        active_index: u8,
        width: u32,
        height: u32,
        ok: bool,
        message: String,
    },
    /// Host -> Viewer after AuthOk: single-use ephemeral secret for secure session resume.
    ReconnectGrant {
        token: [u8; 32],
        ttl_seconds: u16,
    },
    /// Host -> Viewer after SPAKE2 confirms the same peer during the reconnect grace window.
    ResumeChallenge {
        nonce: [u8; 32],
    },
    /// Viewer -> Host proof `blake3_keyed(token, nonce || host_mac)` (or zeros to request prompt).
    ResumeProof {
        mac: [u8; 32],
    },
    Bye,
}

impl ControlMessage {
    /// Encodes as `[version: u16 LE][payload_len: u32 LE][tag: u8][fields...]`.
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let mut payload = Vec::with_capacity(64);
        match self {
            Self::Hello {
                version,
                codecs,
                max_width,
                max_height,
                max_fps,
                bitrate_kbps,
                requested_perms,
                pake_msg,
                peer_info,
            } => {
                if codecs.is_empty() || codecs.len() > MAX_CODECS_LIST {
                    return Err("Lista de códecs inválida");
                }
                if *requested_perms & !PERM_KNOWN_MASK != 0 {
                    return Err("Bits de permiso desconocidos");
                }
                if pake_msg.is_empty() || pake_msg.len() > 128 {
                    return Err("Mensaje SPAKE2 inválido");
                }
                peer_info.validate()?;
                validate_video_params(*max_width, *max_height, *max_fps, *bitrate_kbps)?;
                payload.push(1);
                payload.extend_from_slice(&version.to_le_bytes());
                payload.push(codecs.len() as u8);
                for codec in codecs {
                    payload.push(*codec as u8);
                }
                payload.extend_from_slice(&max_width.to_le_bytes());
                payload.extend_from_slice(&max_height.to_le_bytes());
                payload.extend_from_slice(&max_fps.to_le_bytes());
                payload.extend_from_slice(&bitrate_kbps.to_le_bytes());
                payload.push(*requested_perms);
                payload.push(pake_msg.len() as u8);
                payload.extend_from_slice(pake_msg);
                for field in [
                    peer_info.name.as_bytes(),
                    peer_info.os.as_bytes(),
                    peer_info.device_id.as_bytes(),
                ] {
                    payload.push(field.len() as u8);
                    payload.extend_from_slice(field);
                }
            }
            Self::Negotiated {
                version,
                codec,
                width,
                height,
                fps,
                bitrate_kbps,
                granted_perms,
                pake_msg,
            } => {
                if *granted_perms & !PERM_KNOWN_MASK != 0 {
                    return Err("Bits de permiso desconocidos");
                }
                if pake_msg.is_empty() || pake_msg.len() > 128 {
                    return Err("Mensaje SPAKE2 inválido");
                }
                validate_video_params(*width, *height, *fps, *bitrate_kbps)?;
                payload.push(2);
                payload.extend_from_slice(&version.to_le_bytes());
                payload.push(*codec as u8);
                payload.extend_from_slice(&width.to_le_bytes());
                payload.extend_from_slice(&height.to_le_bytes());
                payload.extend_from_slice(&fps.to_le_bytes());
                payload.extend_from_slice(&bitrate_kbps.to_le_bytes());
                payload.push(*granted_perms);
                payload.push(pake_msg.len() as u8);
                payload.extend_from_slice(pake_msg);
            }
            Self::AuthConfirm { mac } => {
                payload.push(6);
                payload.extend_from_slice(mac);
            }
            Self::AuthOk => {
                payload.push(7);
            }
            Self::ConsentPending => payload.push(10),
            Self::Reject {
                version,
                code,
                message,
            } => {
                let msg = message.as_bytes();
                if msg.len() > 256 {
                    return Err("Mensaje de rechazo demasiado largo");
                }
                payload.push(3);
                payload.extend_from_slice(&version.to_le_bytes());
                payload.extend_from_slice(&code.to_le_bytes());
                payload.extend_from_slice(&(msg.len() as u16).to_le_bytes());
                payload.extend_from_slice(msg);
            }
            Self::RequestKeyframe {
                reason,
                last_good_seq,
            } => {
                payload.push(4);
                payload.push(*reason as u8);
                payload.extend_from_slice(&last_good_seq.to_le_bytes());
            }
            Self::ClipboardText { text } => {
                let raw = text.as_bytes();
                if raw.len() > MAX_CLIPBOARD_BYTES - 16 {
                    return Err("Portapapeles demasiado grande");
                }
                payload.push(8);
                payload.extend_from_slice(&(raw.len() as u32).to_le_bytes());
                payload.extend_from_slice(raw);
            }
            Self::ChatMessage { text } => {
                let raw = text.as_bytes();
                if raw.is_empty() || raw.len() > MAX_CHAT_BYTES {
                    return Err("Mensaje de chat vacío o demasiado largo");
                }
                payload.push(9);
                payload.extend_from_slice(&(raw.len() as u16).to_le_bytes());
                payload.extend_from_slice(raw);
            }
            Self::LatencyPing {
                probe_id,
                sent_at_us,
            } => {
                payload.push(11);
                payload.extend_from_slice(&probe_id.to_le_bytes());
                payload.extend_from_slice(&sent_at_us.to_le_bytes());
            }
            Self::LatencyPong {
                probe_id,
                sent_at_us,
                host_processing_us,
            } => {
                payload.push(12);
                payload.extend_from_slice(&probe_id.to_le_bytes());
                payload.extend_from_slice(&sent_at_us.to_le_bytes());
                payload.extend_from_slice(&host_processing_us.to_le_bytes());
            }
            Self::MonitorList {
                active_index,
                monitors,
            } => {
                if monitors.is_empty() || monitors.len() > MAX_MONITORS_LIST {
                    return Err("Lista de monitores inválida");
                }
                if *active_index == 0 {
                    return Err("Índice de monitor activo inválido");
                }
                payload.push(13);
                payload.push(*active_index);
                payload.push(monitors.len() as u8);
                for m in monitors {
                    let name = m.name.as_bytes();
                    if m.index == 0
                        || m.index as usize > MAX_MONITORS_LIST
                        || m.width == 0
                        || m.height == 0
                        || name.len() > MAX_MONITOR_NAME_BYTES
                    {
                        return Err("Descriptor de monitor inválido");
                    }
                    payload.push(m.index);
                    payload.extend_from_slice(&m.width.to_le_bytes());
                    payload.extend_from_slice(&m.height.to_le_bytes());
                    payload.push(name.len() as u8);
                    payload.extend_from_slice(name);
                }
            }
            Self::SwitchMonitor { index } => {
                if *index == 0 || *index as usize > MAX_MONITORS_LIST {
                    return Err("Índice de monitor fuera de rango");
                }
                payload.push(14);
                payload.push(*index);
            }
            Self::MonitorChanged {
                active_index,
                width,
                height,
                ok,
                message,
            } => {
                let raw = message.as_bytes();
                if *active_index == 0
                    || *active_index as usize > MAX_MONITORS_LIST
                    || raw.len() > 256
                {
                    return Err("Respuesta de cambio de monitor inválida");
                }
                payload.push(15);
                payload.push(*active_index);
                payload.extend_from_slice(&width.to_le_bytes());
                payload.extend_from_slice(&height.to_le_bytes());
                payload.push(u8::from(*ok));
                payload.extend_from_slice(&(raw.len() as u16).to_le_bytes());
                payload.extend_from_slice(raw);
            }
            Self::ReconnectGrant { token, ttl_seconds } => {
                if *ttl_seconds == 0 || *ttl_seconds > 600 {
                    return Err("TTL de reconexión fuera de rango");
                }
                payload.push(16);
                payload.extend_from_slice(token);
                payload.extend_from_slice(&ttl_seconds.to_le_bytes());
            }
            Self::ResumeChallenge { nonce } => {
                payload.push(17);
                payload.extend_from_slice(nonce);
            }
            Self::ResumeProof { mac } => {
                payload.push(18);
                payload.extend_from_slice(mac);
            }
            Self::Bye => {
                payload.push(5);
            }
        }
        validate_envelope(VERSION, payload.len())?;
        let mut frame = Vec::with_capacity(6 + payload.len());
        frame.extend_from_slice(&VERSION.to_le_bytes());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(&payload);
        Ok(frame)
    }

    pub fn decode_header(header: [u8; 6]) -> Result<usize, &'static str> {
        let version = u16::from_le_bytes([header[0], header[1]]);
        let len = u32::from_le_bytes([header[2], header[3], header[4], header[5]]) as usize;
        validate_envelope(version, len)?;
        if len == 0 {
            return Err("Payload de control vacío");
        }
        Ok(len)
    }

    pub fn decode_payload(payload: &[u8]) -> Result<Self, &'static str> {
        if payload.is_empty() || payload.len() > MAX_CONTROL_BYTES {
            return Err("Payload de control inválido");
        }
        let mut cursor = Cursor::new(payload);
        let tag = cursor.read_u8()?;
        let message = match tag {
            1 => {
                let version = cursor.read_u16()?;
                let count = cursor.read_u8()? as usize;
                if count == 0 || count > MAX_CODECS_LIST {
                    return Err("Lista de códecs inválida");
                }
                let mut codecs = Vec::with_capacity(count);
                for _ in 0..count {
                    codecs.push(WireCodec::from_u8(cursor.read_u8()?)?);
                }
                let max_width = cursor.read_u32()?;
                let max_height = cursor.read_u32()?;
                let max_fps = cursor.read_u32()?;
                let bitrate_kbps = cursor.read_u32()?;
                let requested_perms = cursor.read_u8()?;
                if requested_perms & !PERM_KNOWN_MASK != 0 {
                    return Err("Bits de permiso desconocidos");
                }
                let pake_len = cursor.read_u8()? as usize;
                if pake_len == 0 || pake_len > 128 {
                    return Err("Mensaje SPAKE2 inválido");
                }
                let pake_msg = cursor.read_exact(pake_len)?.to_vec();
                let name_len = cursor.read_u8()? as usize;
                if name_len > MAX_PEER_NAME_BYTES {
                    return Err("Nombre de equipo remoto demasiado largo");
                }
                let name = std::str::from_utf8(cursor.read_exact(name_len)?)
                    .map_err(|_| "Nombre de equipo remoto no es UTF-8 válido")?
                    .to_owned();
                let os_len = cursor.read_u8()? as usize;
                if os_len > MAX_PEER_OS_BYTES {
                    return Err("Etiqueta de SO demasiado larga");
                }
                let os = std::str::from_utf8(cursor.read_exact(os_len)?)
                    .map_err(|_| "Etiqueta de SO no es UTF-8 válido")?
                    .to_owned();
                let id_len = cursor.read_u8()? as usize;
                if id_len > MAX_PEER_DEVICE_ID_BYTES {
                    return Err("ID de equipo remoto demasiado largo");
                }
                let device_id = std::str::from_utf8(cursor.read_exact(id_len)?)
                    .map_err(|_| "ID de equipo remoto no es UTF-8 válido")?
                    .to_owned();
                let peer_info = WirePeerInfo {
                    name,
                    os,
                    device_id,
                };
                peer_info.validate()?;
                validate_video_params(max_width, max_height, max_fps, bitrate_kbps)?;
                Self::Hello {
                    version,
                    codecs,
                    max_width,
                    max_height,
                    max_fps,
                    bitrate_kbps,
                    requested_perms,
                    pake_msg,
                    peer_info,
                }
            }
            2 => {
                let version = cursor.read_u16()?;
                let codec = WireCodec::from_u8(cursor.read_u8()?)?;
                let width = cursor.read_u32()?;
                let height = cursor.read_u32()?;
                let fps = cursor.read_u32()?;
                let bitrate_kbps = cursor.read_u32()?;
                let granted_perms = cursor.read_u8()?;
                if granted_perms & !PERM_KNOWN_MASK != 0 {
                    return Err("Bits de permiso desconocidos");
                }
                let pake_len = cursor.read_u8()? as usize;
                if pake_len == 0 || pake_len > 128 {
                    return Err("Mensaje SPAKE2 inválido");
                }
                let pake_msg = cursor.read_exact(pake_len)?.to_vec();
                validate_video_params(width, height, fps, bitrate_kbps)?;
                Self::Negotiated {
                    version,
                    codec,
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                    granted_perms,
                    pake_msg,
                }
            }
            3 => {
                let version = cursor.read_u16()?;
                let code = cursor.read_u16()?;
                let msg_len = cursor.read_u16()? as usize;
                if msg_len > 256 {
                    return Err("Mensaje de rechazo demasiado largo");
                }
                let raw = cursor.read_exact(msg_len)?;
                let message = std::str::from_utf8(raw)
                    .map_err(|_| "Mensaje de rechazo no es UTF-8")?
                    .to_owned();
                Self::Reject {
                    version,
                    code,
                    message,
                }
            }
            4 => {
                let reason = KeyframeReason::from_u8(cursor.read_u8()?)?;
                let last_good_seq = cursor.read_u64()?;
                Self::RequestKeyframe {
                    reason,
                    last_good_seq,
                }
            }
            5 => Self::Bye,
            6 => {
                let raw = cursor.read_exact(32)?;
                let mac: [u8; 32] = raw.try_into().unwrap();
                Self::AuthConfirm { mac }
            }
            7 => Self::AuthOk,
            10 => Self::ConsentPending,
            8 => {
                let len = cursor.read_u32()? as usize;
                if len > MAX_CLIPBOARD_BYTES - 16 {
                    return Err("Portapapeles demasiado grande");
                }
                let raw = cursor.read_exact(len)?;
                let text = std::str::from_utf8(raw)
                    .map_err(|_| "Portapapeles no es UTF-8 válido")?
                    .to_owned();
                Self::ClipboardText { text }
            }
            9 => {
                let len = cursor.read_u16()? as usize;
                if len == 0 || len > MAX_CHAT_BYTES {
                    return Err("Longitud de chat inválida");
                }
                let raw = cursor.read_exact(len)?;
                let text = std::str::from_utf8(raw)
                    .map_err(|_| "Mensaje de chat no es UTF-8 válido")?
                    .to_owned();
                Self::ChatMessage { text }
            }
            11 => Self::LatencyPing {
                probe_id: cursor.read_u32()?,
                sent_at_us: cursor.read_u64()?,
            },
            12 => Self::LatencyPong {
                probe_id: cursor.read_u32()?,
                sent_at_us: cursor.read_u64()?,
                host_processing_us: cursor.read_u64()?,
            },
            13 => {
                let active_index = cursor.read_u8()?;
                let count = cursor.read_u8()? as usize;
                if active_index == 0 || count == 0 || count > MAX_MONITORS_LIST {
                    return Err("Lista de monitores inválida");
                }
                let mut monitors = Vec::with_capacity(count);
                for _ in 0..count {
                    let index = cursor.read_u8()?;
                    let width = cursor.read_u32()?;
                    let height = cursor.read_u32()?;
                    let name_len = cursor.read_u8()? as usize;
                    if index == 0
                        || index as usize > MAX_MONITORS_LIST
                        || width == 0
                        || height == 0
                        || name_len > MAX_MONITOR_NAME_BYTES
                    {
                        return Err("Descriptor de monitor inválido");
                    }
                    let name = std::str::from_utf8(cursor.read_exact(name_len)?)
                        .map_err(|_| "Nombre de monitor no es UTF-8")?
                        .to_owned();
                    monitors.push(WireMonitorInfo {
                        index,
                        width,
                        height,
                        name,
                    });
                }
                Self::MonitorList {
                    active_index,
                    monitors,
                }
            }
            14 => {
                let index = cursor.read_u8()?;
                if index == 0 || index as usize > MAX_MONITORS_LIST {
                    return Err("Índice de monitor fuera de rango");
                }
                Self::SwitchMonitor { index }
            }
            15 => {
                let active_index = cursor.read_u8()?;
                let width = cursor.read_u32()?;
                let height = cursor.read_u32()?;
                let ok_byte = cursor.read_u8()?;
                let msg_len = cursor.read_u16()? as usize;
                if active_index == 0
                    || active_index as usize > MAX_MONITORS_LIST
                    || ok_byte > 1
                    || msg_len > 256
                {
                    return Err("Respuesta de cambio de monitor inválida");
                }
                let message = std::str::from_utf8(cursor.read_exact(msg_len)?)
                    .map_err(|_| "Mensaje de monitor no es UTF-8")?
                    .to_owned();
                Self::MonitorChanged {
                    active_index,
                    width,
                    height,
                    ok: ok_byte == 1,
                    message,
                }
            }
            16 => {
                let token: [u8; 32] = cursor.read_exact(32)?.try_into().unwrap();
                let ttl_seconds = cursor.read_u16()?;
                if ttl_seconds == 0 || ttl_seconds > 600 {
                    return Err("TTL de reconexión fuera de rango");
                }
                Self::ReconnectGrant { token, ttl_seconds }
            }
            17 => Self::ResumeChallenge {
                nonce: cursor.read_exact(32)?.try_into().unwrap(),
            },
            18 => Self::ResumeProof {
                mac: cursor.read_exact(32)?.try_into().unwrap(),
            },
            _ => return Err("Tipo de mensaje de control desconocido"),
        };
        if cursor.remaining() != 0 {
            return Err("Bytes sobrantes en mensaje de control");
        }
        Ok(message)
    }

    pub fn decode(frame: &[u8]) -> Result<Self, &'static str> {
        if frame.len() < 6 {
            return Err("Cabecera de control truncada");
        }
        let header: [u8; 6] = frame[..6].try_into().unwrap();
        let len = Self::decode_header(header)?;
        if frame.len() != 6 + len {
            return Err("Longitud de trama de control inconsistente");
        }
        Self::decode_payload(&frame[6..])
    }
}

/// Compact reliable input event carried on the dedicated high-priority QUIC input stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireInput {
    PointerMoveNorm {
        x: u16,
        y: u16,
    },
    PointerButton {
        button: u8,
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
    /// Diagnostic probe carried over the real input stream without injecting OS input.
    LatencyProbe {
        probe_id: u16,
    },
}
impl WireInput {
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let mut payload = Vec::with_capacity(16);
        match self {
            Self::PointerMoveNorm { x, y } => {
                payload.push(1);
                payload.extend_from_slice(&x.to_le_bytes());
                payload.extend_from_slice(&y.to_le_bytes());
            }
            Self::PointerButton { button, pressed } => {
                if *button > 2 {
                    return Err("Botón de mouse desconocido");
                }
                payload.push(2);
                payload.push(*button);
                payload.push(u8::from(*pressed));
            }
            Self::PointerWheel { dx, dy } => {
                payload.push(3);
                payload.extend_from_slice(&dx.to_le_bytes());
                payload.extend_from_slice(&dy.to_le_bytes());
            }
            Self::Key {
                scancode,
                extended,
                pressed,
            } => {
                payload.push(4);
                payload.extend_from_slice(&scancode.to_le_bytes());
                payload.push(u8::from(*extended));
                payload.push(u8::from(*pressed));
            }
            Self::Text { text } => {
                let raw = text.as_bytes();
                if raw.is_empty() || raw.len() > MAX_INPUT_TEXT_BYTES {
                    return Err("Texto de entrada inválido");
                }
                payload.push(5);
                payload.extend_from_slice(&(raw.len() as u16).to_le_bytes());
                payload.extend_from_slice(raw);
            }
            Self::LatencyProbe { probe_id } => {
                if *probe_id == 0 {
                    return Err("ID de sonda de latencia inválido");
                }
                payload.push(6);
                payload.extend_from_slice(&probe_id.to_le_bytes());
            }
        }
        if payload.len() > MAX_INPUT_BYTES {
            return Err("Evento de entrada demasiado grande");
        }
        let mut frame = Vec::with_capacity(2 + payload.len());
        frame.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        frame.extend_from_slice(&payload);
        Ok(frame)
    }

    pub fn decode_len(header: [u8; 2]) -> Result<usize, &'static str> {
        let len = u16::from_le_bytes(header) as usize;
        if len == 0 || len > MAX_INPUT_BYTES {
            return Err("Longitud de evento de entrada inválida");
        }
        Ok(len)
    }

    pub fn decode_payload(payload: &[u8]) -> Result<Self, &'static str> {
        let mut cursor = Cursor::new(payload);
        let tag = cursor.read_u8()?;
        let msg = match tag {
            1 => Self::PointerMoveNorm {
                x: cursor.read_u16()?,
                y: cursor.read_u16()?,
            },
            2 => {
                let button = cursor.read_u8()?;
                let pressed = cursor.read_u8()?;
                if button > 2 || pressed > 1 {
                    return Err("Botón o estado inválido");
                }
                Self::PointerButton {
                    button,
                    pressed: pressed == 1,
                }
            }
            3 => Self::PointerWheel {
                dx: cursor.read_u16()? as i16,
                dy: cursor.read_u16()? as i16,
            },
            4 => {
                let scancode = cursor.read_u16()?;
                let extended = cursor.read_u8()?;
                let pressed = cursor.read_u8()?;
                if extended > 1 || pressed > 1 {
                    return Err("Flags de teclado inválidos");
                }
                Self::Key {
                    scancode,
                    extended: extended == 1,
                    pressed: pressed == 1,
                }
            }
            5 => {
                let len = cursor.read_u16()? as usize;
                if len == 0 || len > MAX_INPUT_TEXT_BYTES {
                    return Err("Longitud de texto de entrada inválida");
                }
                let raw = cursor.read_exact(len)?;
                let text = std::str::from_utf8(raw)
                    .map_err(|_| "Texto de entrada no es UTF-8 válido")?
                    .to_owned();
                Self::Text { text }
            }
            6 => {
                let probe_id = cursor.read_u16()?;
                if probe_id == 0 {
                    return Err("ID de sonda de latencia inválido");
                }
                Self::LatencyProbe { probe_id }
            }
            _ => return Err("Evento de entrada desconocido"),
        };
        if cursor.remaining() != 0 {
            return Err("Bytes sobrantes en evento de entrada");
        }
        Ok(msg)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoFrameHeader {
    pub codec: WireCodec,
    pub keyframe: bool,
    pub seq: u64,
    pub timestamp_ms: u64,
    pub width: u32,
    pub height: u32,
    pub payload_len: u32,
    /// Optional non-zero latency probe identifier echoed from `WireInput::LatencyProbe`.
    pub probe_id: u16,
}
impl VideoFrameHeader {
    pub fn encode(&self) -> Result<[u8; VIDEO_HEADER_LEN], &'static str> {
        if self.width < 2
            || self.height < 2
            || self.width > MAX_VIDEO_DIM
            || self.height > MAX_VIDEO_DIM
            || self.width % 2 != 0
            || self.height % 2 != 0
        {
            return Err("Dimensiones de cuadro de video inválidas");
        }
        if self.payload_len == 0 || self.payload_len as usize > MAX_VIDEO_PACKET_BYTES {
            return Err("Longitud de paquete de video fuera de límite");
        }
        let mut buf = [0u8; VIDEO_HEADER_LEN];
        buf[0..2].copy_from_slice(&VERSION.to_le_bytes());
        buf[2] = self.codec as u8;
        buf[3] = u8::from(self.keyframe);
        buf[4..12].copy_from_slice(&self.seq.to_le_bytes());
        buf[12..20].copy_from_slice(&self.timestamp_ms.to_le_bytes());
        buf[20..24].copy_from_slice(&self.width.to_le_bytes());
        buf[24..28].copy_from_slice(&self.height.to_le_bytes());
        buf[28..32].copy_from_slice(&self.payload_len.to_le_bytes());
        buf[32..34].copy_from_slice(&self.probe_id.to_le_bytes());
        Ok(buf)
    }

    pub fn decode(bytes: &[u8; VIDEO_HEADER_LEN]) -> Result<Self, &'static str> {
        let version = u16::from_le_bytes([bytes[0], bytes[1]]);
        if version != VERSION {
            return Err("Versión de trama de video incompatible");
        }
        let codec = WireCodec::from_u8(bytes[2])?;
        let flags = bytes[3];
        if flags > 1 {
            return Err("Flags de video inválidos");
        }
        let seq = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
        let timestamp_ms = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
        let width = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
        let height = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let payload_len = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        let probe_id = u16::from_le_bytes([bytes[32], bytes[33]]);
        if width < 2
            || height < 2
            || width > MAX_VIDEO_DIM
            || height > MAX_VIDEO_DIM
            || width % 2 != 0
            || height % 2 != 0
        {
            return Err("Dimensiones de cuadro de video inválidas");
        }
        if payload_len == 0 || payload_len as usize > MAX_VIDEO_PACKET_BYTES {
            return Err("Longitud de paquete de video fuera de límite");
        }
        Ok(Self {
            codec,
            keyframe: flags == 1,
            seq,
            timestamp_ms,
            width,
            height,
            payload_len,
            probe_id,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameDecision {
    Accept,
    DropStale,
    DropAwaitKeyframe { request_idr: bool },
}

/// Strict sequence tracker preventing corrupted interframe decoding after loss or reordering.
#[derive(Debug, Default)]
pub struct VideoReorderGuard {
    next_seq: Option<u64>,
    last_good_seq: u64,
    awaiting_keyframe: bool,
    pub gaps_detected: u64,
    pub stale_dropped: u64,
    pub awaiting_idr_dropped: u64,
}
impl VideoReorderGuard {
    pub fn evaluate(&mut self, seq: u64, keyframe: bool) -> FrameDecision {
        let Some(expected) = self.next_seq else {
            if keyframe {
                self.next_seq = Some(seq.saturating_add(1));
                self.last_good_seq = seq;
                self.awaiting_keyframe = false;
                return FrameDecision::Accept;
            }
            self.awaiting_keyframe = true;
            self.awaiting_idr_dropped += 1;
            return FrameDecision::DropAwaitKeyframe { request_idr: true };
        };
        if keyframe {
            if seq < expected && !self.awaiting_keyframe {
                self.stale_dropped += 1;
                return FrameDecision::DropStale;
            }
            if seq < expected && seq <= self.last_good_seq {
                self.stale_dropped += 1;
                return FrameDecision::DropStale;
            }
            self.next_seq = Some(seq.saturating_add(1));
            self.last_good_seq = seq;
            self.awaiting_keyframe = false;
            return FrameDecision::Accept;
        }
        if seq < expected {
            self.stale_dropped += 1;
            return FrameDecision::DropStale;
        }
        if self.awaiting_keyframe {
            self.awaiting_idr_dropped += 1;
            self.next_seq = Some(seq.saturating_add(1));
            return FrameDecision::DropAwaitKeyframe { request_idr: false };
        }
        if seq == expected {
            self.next_seq = Some(seq.saturating_add(1));
            self.last_good_seq = seq;
            return FrameDecision::Accept;
        }
        self.gaps_detected += 1;
        self.awaiting_keyframe = true;
        self.awaiting_idr_dropped += 1;
        self.next_seq = Some(seq.saturating_add(1));
        FrameDecision::DropAwaitKeyframe { request_idr: true }
    }
    pub fn on_decode_error(&mut self) -> u64 {
        self.awaiting_keyframe = true;
        self.last_good_seq
    }
    pub fn last_good_seq(&self) -> u64 {
        self.last_good_seq
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WireAudioCodec {
    ImaAdpcm = 1,
    Opus = 2,
}
impl WireAudioCodec {
    pub fn from_u8(value: u8) -> Result<Self, &'static str> {
        match value {
            1 => Ok(Self::ImaAdpcm),
            2 => Ok(Self::Opus),
            _ => Err("Códec de audio desconocido"),
        }
    }
}

/// Fixed 24-byte header for real-time audio packets over QUIC datagrams or uni streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireAudioHeader {
    pub codec: WireAudioCodec,
    pub channels: u8,
    pub sample_rate: u32,
    pub seq: u32,
    pub timestamp_ms: u64,
    pub samples_per_channel: u16,
    pub payload_len: u16,
}
impl WireAudioHeader {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=MAX_AUDIO_CHANNELS).contains(&self.channels) {
            return Err("Número de canales de audio inválido");
        }
        if !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&self.sample_rate) {
            return Err("Frecuencia de muestreo fuera de rango");
        }
        if self.samples_per_channel == 0 || self.samples_per_channel > 4800 {
            return Err("Cantidad de muestras por canal fuera de rango");
        }
        if self.payload_len == 0 || self.payload_len as usize > MAX_AUDIO_PACKET_BYTES {
            return Err("Longitud de paquete de audio fuera de límite");
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<[u8; AUDIO_HEADER_LEN], &'static str> {
        self.validate()?;
        let mut buf = [0u8; AUDIO_HEADER_LEN];
        buf[0..2].copy_from_slice(&VERSION.to_le_bytes());
        buf[2] = self.codec as u8;
        buf[3] = self.channels;
        buf[4..8].copy_from_slice(&self.sample_rate.to_le_bytes());
        buf[8..12].copy_from_slice(&self.seq.to_le_bytes());
        buf[12..20].copy_from_slice(&self.timestamp_ms.to_le_bytes());
        buf[20..22].copy_from_slice(&self.samples_per_channel.to_le_bytes());
        buf[22..24].copy_from_slice(&self.payload_len.to_le_bytes());
        Ok(buf)
    }

    pub fn decode(bytes: &[u8; AUDIO_HEADER_LEN]) -> Result<Self, &'static str> {
        let version = u16::from_le_bytes([bytes[0], bytes[1]]);
        if version != VERSION {
            return Err("Versión de paquete de audio incompatible");
        }
        let header = Self {
            codec: WireAudioCodec::from_u8(bytes[2])?,
            channels: bytes[3],
            sample_rate: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            seq: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
            timestamp_ms: u64::from_le_bytes(bytes[12..20].try_into().unwrap()),
            samples_per_channel: u16::from_le_bytes(bytes[20..22].try_into().unwrap()),
            payload_len: u16::from_le_bytes(bytes[22..24].try_into().unwrap()),
        };
        header.validate()?;
        Ok(header)
    }
}

/// Bounded binary framing for chunked file transfers over low-priority QUIC streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireFileMessage {
    Offer {
        transfer_id: u64,
        file_name: String,
        total_bytes: u64,
        blake3_digest: [u8; 32],
    },
    Accept {
        transfer_id: u64,
        resume_offset: u64,
    },
    Chunk {
        transfer_id: u64,
        offset: u64,
        chunk_hash: [u8; 32],
        data: Vec<u8>,
    },
    Complete {
        transfer_id: u64,
        ok: bool,
    },
    Cancel {
        transfer_id: u64,
    },
}
impl WireFileMessage {
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let mut payload = Vec::with_capacity(64);
        match self {
            Self::Offer {
                transfer_id,
                file_name,
                total_bytes,
                blake3_digest,
            } => {
                let raw = file_name.as_bytes();
                if raw.is_empty()
                    || raw.len() > MAX_FILE_NAME_BYTES
                    || *total_bytes > MAX_FILE_BYTES
                {
                    return Err("Oferta de archivo fuera de límite");
                }
                payload.push(1);
                payload.extend_from_slice(&transfer_id.to_le_bytes());
                payload.extend_from_slice(&(raw.len() as u16).to_le_bytes());
                payload.extend_from_slice(raw);
                payload.extend_from_slice(&total_bytes.to_le_bytes());
                payload.extend_from_slice(blake3_digest);
            }
            Self::Accept {
                transfer_id,
                resume_offset,
            } => {
                if *resume_offset > MAX_FILE_BYTES {
                    return Err("Offset de reanudación fuera de límite");
                }
                payload.push(2);
                payload.extend_from_slice(&transfer_id.to_le_bytes());
                payload.extend_from_slice(&resume_offset.to_le_bytes());
            }
            Self::Chunk {
                transfer_id,
                offset,
                chunk_hash,
                data,
            } => {
                if data.is_empty() || data.len() > MAX_FILE_CHUNK_BYTES || *offset > MAX_FILE_BYTES
                {
                    return Err("Bloque de archivo fuera de límite");
                }
                payload.push(3);
                payload.extend_from_slice(&transfer_id.to_le_bytes());
                payload.extend_from_slice(&offset.to_le_bytes());
                payload.extend_from_slice(chunk_hash);
                payload.extend_from_slice(&(data.len() as u32).to_le_bytes());
                payload.extend_from_slice(data);
            }
            Self::Complete { transfer_id, ok } => {
                payload.push(4);
                payload.extend_from_slice(&transfer_id.to_le_bytes());
                payload.push(u8::from(*ok));
            }
            Self::Cancel { transfer_id } => {
                payload.push(5);
                payload.extend_from_slice(&transfer_id.to_le_bytes());
            }
        }
        let mut frame = Vec::with_capacity(6 + payload.len());
        frame.extend_from_slice(&VERSION.to_le_bytes());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(&payload);
        Ok(frame)
    }

    pub fn decode_header(header: [u8; 6]) -> Result<usize, &'static str> {
        let version = u16::from_le_bytes([header[0], header[1]]);
        let len = u32::from_le_bytes([header[2], header[3], header[4], header[5]]) as usize;
        if version != VERSION {
            return Err("Versión incompatible en transferencia");
        }
        if len == 0 || len > MAX_FILE_CHUNK_BYTES + 128 {
            return Err("Trama de archivo demasiado grande o vacía");
        }
        Ok(len)
    }

    pub fn decode_payload(payload: &[u8]) -> Result<Self, &'static str> {
        if payload.is_empty() || payload.len() > MAX_FILE_CHUNK_BYTES + 128 {
            return Err("Payload de archivo fuera de límite");
        }
        let mut cursor = Cursor::new(payload);
        let tag = cursor.read_u8()?;
        let msg = match tag {
            1 => {
                let transfer_id = cursor.read_u64()?;
                let name_len = cursor.read_u16()? as usize;
                if name_len == 0 || name_len > MAX_FILE_NAME_BYTES {
                    return Err("Nombre de archivo inválido");
                }
                let file_name = std::str::from_utf8(cursor.read_exact(name_len)?)
                    .map_err(|_| "Nombre de archivo no es UTF-8")?
                    .to_owned();
                let total_bytes = cursor.read_u64()?;
                if total_bytes > MAX_FILE_BYTES {
                    return Err("Archivo supera el límite");
                }
                let blake3_digest: [u8; 32] = cursor.read_exact(32)?.try_into().unwrap();
                Self::Offer {
                    transfer_id,
                    file_name,
                    total_bytes,
                    blake3_digest,
                }
            }
            2 => {
                let transfer_id = cursor.read_u64()?;
                let resume_offset = cursor.read_u64()?;
                if resume_offset > MAX_FILE_BYTES {
                    return Err("Offset de reanudación fuera de límite");
                }
                Self::Accept {
                    transfer_id,
                    resume_offset,
                }
            }
            3 => {
                let transfer_id = cursor.read_u64()?;
                let offset = cursor.read_u64()?;
                let chunk_hash: [u8; 32] = cursor.read_exact(32)?.try_into().unwrap();
                let data_len = cursor.read_u32()? as usize;
                if data_len == 0 || data_len > MAX_FILE_CHUNK_BYTES || offset > MAX_FILE_BYTES {
                    return Err("Bloque de archivo fuera de límite");
                }
                let data = cursor.read_exact(data_len)?.to_vec();
                Self::Chunk {
                    transfer_id,
                    offset,
                    chunk_hash,
                    data,
                }
            }
            4 => {
                let transfer_id = cursor.read_u64()?;
                let ok = cursor.read_u8()?;
                if ok > 1 {
                    return Err("Estado de cierre inválido");
                }
                Self::Complete {
                    transfer_id,
                    ok: ok == 1,
                }
            }
            5 => Self::Cancel {
                transfer_id: cursor.read_u64()?,
            },
            _ => return Err("Mensaje de archivo desconocido"),
        };
        if cursor.remaining() != 0 {
            return Err("Bytes sobrantes en mensaje de archivo");
        }
        Ok(msg)
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }
    fn read_exact(&mut self, len: usize) -> Result<&'a [u8], &'static str> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or("Desbordamiento leyendo mensaje")?;
        if end > self.bytes.len() {
            return Err("Mensaje truncado");
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn read_u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.read_exact(1)?[0])
    }
    fn read_u16(&mut self) -> Result<u16, &'static str> {
        Ok(u16::from_le_bytes(self.read_exact(2)?.try_into().unwrap()))
    }
    fn read_u32(&mut self) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }
    fn read_u64(&mut self) -> Result<u64, &'static str> {
        Ok(u64::from_le_bytes(self.read_exact(8)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_versions_and_oversized_messages() {
        assert!(validate_envelope(VERSION, MAX_CONTROL_BYTES).is_ok());
        assert!(validate_envelope(0, 1).is_err());
        assert!(validate_envelope(VERSION, MAX_CONTROL_BYTES + 1).is_err());
        assert!(validate_envelope(1, 1).is_err());
        assert!(validate_envelope(2, 1).is_err());
        assert!(validate_envelope(3, 1).is_err());
        assert!(validate_envelope(4, 1).is_err());
    }

    #[test]
    fn negotiates_preferred_common_codec() {
        assert_eq!(
            negotiate_codec(
                &[WireCodec::H264Hardware, WireCodec::H264Software],
                &[WireCodec::H264Software, WireCodec::H264Hardware],
            ),
            Some(WireCodec::H264Hardware)
        );
        assert_eq!(
            negotiate_codec(
                &[WireCodec::H264Software],
                &[WireCodec::H264Hardware, WireCodec::H264Software],
            ),
            Some(WireCodec::H264Software)
        );
        assert_eq!(
            negotiate_codec(&[WireCodec::H264Hardware], &[WireCodec::H264Software]),
            None
        );
    }

    #[test]
    fn control_messages_roundtrip_and_reject_bad_inputs() {
        let messages = [
            ControlMessage::Hello {
                version: VERSION,
                codecs: vec![WireCodec::H264Hardware, WireCodec::H264Software],
                max_width: 1920,
                max_height: 1080,
                max_fps: 60,
                bitrate_kbps: 8000,
                requested_perms: PERM_VIEW | PERM_INPUT | PERM_CLIPBOARD,
                pake_msg: vec![7; 33],
                peer_info: WirePeerInfo {
                    name: "PC Oficina".into(),
                    os: "Windows".into(),
                    device_id: "731204556".into(),
                },
            },
            ControlMessage::Negotiated {
                version: VERSION,
                codec: WireCodec::H264Hardware,
                width: 1920,
                height: 1080,
                fps: 30,
                bitrate_kbps: 8000,
                granted_perms: PERM_VIEW | PERM_INPUT,
                pake_msg: vec![9; 33],
            },
            ControlMessage::AuthConfirm { mac: [3; 32] },
            ControlMessage::AuthOk,
            ControlMessage::ConsentPending,
            ControlMessage::Reject {
                version: VERSION,
                code: 42,
                message: "Versión incompatible".into(),
            },
            ControlMessage::RequestKeyframe {
                reason: KeyframeReason::SequenceGap,
                last_good_seq: 99,
            },
            ControlMessage::ClipboardText {
                text: "Hola ñandú ¿listo?".into(),
            },
            ControlMessage::ChatMessage {
                text: "Mensaje directo cifrado".into(),
            },
            ControlMessage::LatencyPing {
                probe_id: 42,
                sent_at_us: 1_234_567,
            },
            ControlMessage::LatencyPong {
                probe_id: 42,
                sent_at_us: 1_234_567,
                host_processing_us: 890,
            },
            ControlMessage::MonitorList {
                active_index: 1,
                monitors: vec![
                    WireMonitorInfo {
                        index: 1,
                        width: 1920,
                        height: 1080,
                        name: "Principal".into(),
                    },
                    WireMonitorInfo {
                        index: 2,
                        width: 1280,
                        height: 720,
                        name: "Secundario".into(),
                    },
                ],
            },
            ControlMessage::SwitchMonitor { index: 2 },
            ControlMessage::MonitorChanged {
                active_index: 2,
                width: 1280,
                height: 720,
                ok: true,
                message: String::new(),
            },
            ControlMessage::ReconnectGrant {
                token: [0xAB; 32],
                ttl_seconds: 120,
            },
            ControlMessage::ResumeChallenge { nonce: [0xCD; 32] },
            ControlMessage::ResumeProof { mac: [0xEF; 32] },
            ControlMessage::Bye,
        ];
        for msg in messages {
            let encoded = msg.encode().unwrap();
            assert_eq!(ControlMessage::decode(&encoded).unwrap(), msg);
        }
        let mut bad = ControlMessage::Bye.encode().unwrap();
        bad.push(0);
        assert!(ControlMessage::decode(&bad).is_err());
        let mut bad_ver = ControlMessage::Bye.encode().unwrap();
        bad_ver[0] = 99;
        assert!(ControlMessage::decode(&bad_ver).is_err());
        let oversized = ControlMessage::ClipboardText {
            text: "x".repeat(MAX_CLIPBOARD_BYTES),
        };
        assert!(oversized.encode().is_err());
        assert!(
            ControlMessage::ChatMessage {
                text: "x".repeat(MAX_CHAT_BYTES + 1)
            }
            .encode()
            .is_err()
        );
        assert!(
            ControlMessage::ChatMessage {
                text: String::new()
            }
            .encode()
            .is_err()
        );
    }

    #[test]
    fn wire_input_roundtrips_and_rejects_invalid_values() {
        for event in [
            WireInput::PointerMoveNorm { x: 32768, y: 1024 },
            WireInput::PointerButton {
                button: 0,
                pressed: true,
            },
            WireInput::PointerWheel { dx: -1, dy: 2 },
            WireInput::Key {
                scancode: 0x1E,
                extended: false,
                pressed: true,
            },
            WireInput::Text {
                text: "áéíóúñ¿¡".into(),
            },
            WireInput::LatencyProbe { probe_id: 17 },
        ] {
            let framed = event.encode().unwrap();
            let len = WireInput::decode_len([framed[0], framed[1]]).unwrap();
            assert_eq!(
                WireInput::decode_payload(&framed[2..2 + len]).unwrap(),
                event
            );
        }
        assert!(
            WireInput::PointerButton {
                button: 9,
                pressed: true
            }
            .encode()
            .is_err()
        );
        assert!(
            WireInput::Text {
                text: "a".repeat(MAX_INPUT_TEXT_BYTES + 1)
            }
            .encode()
            .is_err()
        );
        assert!(WireInput::LatencyProbe { probe_id: 0 }.encode().is_err());
    }

    #[test]
    fn video_header_roundtrips_and_enforces_limits() {
        let hdr = VideoFrameHeader {
            codec: WireCodec::H264Hardware,
            keyframe: true,
            seq: 123,
            timestamp_ms: 4567,
            width: 1920,
            height: 1080,
            payload_len: 32_000,
            probe_id: 513,
        };
        let raw = hdr.encode().unwrap();
        assert_eq!(VideoFrameHeader::decode(&raw).unwrap(), hdr);
        let mut bad_ver = raw;
        bad_ver[0..2].copy_from_slice(&4u16.to_le_bytes());
        assert!(VideoFrameHeader::decode(&bad_ver).is_err());
        assert!(
            WirePeerInfo {
                name: "ok".into(),
                os: "Windows".into(),
                device_id: "123".into(),
            }
            .validate()
            .is_err()
        );
        assert!(
            WirePeerInfo {
                name: "bad\nname".into(),
                os: "Windows".into(),
                device_id: String::new(),
            }
            .validate()
            .is_err()
        );
        let mut oversized = raw;
        oversized[28..32].copy_from_slice(&((MAX_VIDEO_PACKET_BYTES as u32) + 1).to_le_bytes());
        assert!(VideoFrameHeader::decode(&oversized).is_err());
        let mut odd = raw;
        odd[20..24].copy_from_slice(&1921u32.to_le_bytes());
        assert!(VideoFrameHeader::decode(&odd).is_err());
        let mut bad_flag = raw;
        bad_flag[3] = 2;
        assert!(VideoFrameHeader::decode(&bad_flag).is_err());
    }

    #[test]
    fn wire_file_messages_roundtrip_and_enforce_chunk_bounds() {
        for msg in [
            WireFileMessage::Offer {
                transfer_id: 42,
                file_name: "respaldo_ñ.zip".into(),
                total_bytes: 512_000,
                blake3_digest: [7; 32],
            },
            WireFileMessage::Accept {
                transfer_id: 42,
                resume_offset: 262_144,
            },
            WireFileMessage::Chunk {
                transfer_id: 42,
                offset: 0,
                chunk_hash: [9; 32],
                data: vec![1, 2, 3, 4],
            },
            WireFileMessage::Complete {
                transfer_id: 42,
                ok: true,
            },
            WireFileMessage::Cancel { transfer_id: 42 },
        ] {
            let framed = msg.encode().unwrap();
            let hdr: [u8; 6] = framed[..6].try_into().unwrap();
            let len = WireFileMessage::decode_header(hdr).unwrap();
            assert_eq!(
                WireFileMessage::decode_payload(&framed[6..6 + len]).unwrap(),
                msg
            );
        }
        let too_big = WireFileMessage::Chunk {
            transfer_id: 1,
            offset: 0,
            chunk_hash: [0; 32],
            data: vec![0; MAX_FILE_CHUNK_BYTES + 1],
        };
        assert!(too_big.encode().is_err());
    }

    #[test]
    fn reorder_guard_recovers_with_idr_after_gap() {
        let mut guard = VideoReorderGuard::default();
        assert_eq!(
            guard.evaluate(0, false),
            FrameDecision::DropAwaitKeyframe { request_idr: true }
        );
        assert_eq!(guard.evaluate(1, true), FrameDecision::Accept);
        assert_eq!(guard.evaluate(2, false), FrameDecision::Accept);
        assert_eq!(
            guard.evaluate(4, false),
            FrameDecision::DropAwaitKeyframe { request_idr: true }
        );
        assert_eq!(
            guard.evaluate(5, false),
            FrameDecision::DropAwaitKeyframe { request_idr: false }
        );
        assert_eq!(guard.evaluate(3, false), FrameDecision::DropStale);
        assert_eq!(guard.evaluate(6, true), FrameDecision::Accept);
        assert_eq!(guard.evaluate(7, false), FrameDecision::Accept);
        assert_eq!(guard.gaps_detected, 1);
        assert_eq!(guard.stale_dropped, 1);
    }

    #[test]
    fn audio_header_roundtrips_and_enforces_bounds() {
        let hdr = WireAudioHeader {
            codec: WireAudioCodec::ImaAdpcm,
            channels: 2,
            sample_rate: 48_000,
            seq: 42,
            timestamp_ms: 9876,
            samples_per_channel: 960,
            payload_len: 968,
        };
        let raw = hdr.encode().unwrap();
        assert_eq!(WireAudioHeader::decode(&raw).unwrap(), hdr);
        let mut bad_ch = raw;
        bad_ch[3] = 8;
        assert!(WireAudioHeader::decode(&bad_ch).is_err());
        let mut bad_len = raw;
        bad_len[22..24].copy_from_slice(&0u16.to_le_bytes());
        assert!(WireAudioHeader::decode(&bad_len).is_err());
        let mut bad_rate = raw;
        bad_rate[4..8].copy_from_slice(&192_000u32.to_le_bytes());
        assert!(WireAudioHeader::decode(&bad_rate).is_err());
    }
}
