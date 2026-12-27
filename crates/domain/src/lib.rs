// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Rules and ports. No dependency on the UI, OS, network, or database.
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceId(String);
impl DeviceId {
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let value: String = value.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        if value.len() != 9 || !value.bytes().all(|b| b.is_ascii_digit()) || value == "000000000" {
            return Err(DomainError::InvalidDeviceId);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", &self.0[..3], &self.0[3..6], &self.0[6..])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub screen: bool,
    pub input: bool,
    pub clipboard: bool,
    pub files: bool,
    pub audio: bool,
}
impl Permissions {
    pub const VIEW: Self = Self {
        screen: true,
        input: false,
        clipboard: false,
        files: false,
        audio: false,
    };
    pub const CONTROL: Self = Self {
        input: true,
        ..Self::VIEW
    };
    pub const FILES: Self = Self {
        screen: false,
        files: true,
        ..Self::VIEW
    };
    pub fn contains(self, requested: Self) -> bool {
        (!requested.screen || self.screen)
            && (!requested.input || self.input)
            && (!requested.clipboard || self.clipboard)
            && (!requested.files || self.files)
            && (!requested.audio || self.audio)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Requesting,
    Authenticating,
    Active,
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    View,
    Input,
    Clipboard,
    Files,
    Audio,
}
#[derive(Debug, PartialEq, Eq)]
pub enum DomainError {
    InvalidDeviceId,
    InvalidPeerIdentity,
    SelfConnection,
    InvalidTransition,
    PermissionDenied,
}
impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidDeviceId => "El ID debe contener 9 dígitos y ser distinto de cero.",
            Self::InvalidPeerIdentity => "Identidad autenticada inválida.",
            Self::SelfConnection => "Elige otro equipo: este es tu propio ID.",
            Self::InvalidTransition => "La sesión no permite esta operación.",
            Self::PermissionDenied => "La sesión no tiene permiso para esta acción.",
        })
    }
}
impl std::error::Error for DomainError {}

#[derive(Debug)]
pub struct Session {
    pub peer: SessionPeer,
    state: SessionState,
    requested: Permissions,
    granted: Permissions,
    paused: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum SessionPeer {
    Device(DeviceId),
    AuthenticatedEndpoint(String),
}
impl Session {
    /// Uses the full transport-authenticated endpoint identity, never a display ID or hash.
    pub fn request_authenticated(
        local: &str,
        peer: &str,
        requested: Permissions,
    ) -> Result<Self, DomainError> {
        for key in [local, peer] {
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(DomainError::InvalidPeerIdentity);
            }
        }
        if local.eq_ignore_ascii_case(peer) {
            return Err(DomainError::SelfConnection);
        }
        Ok(Self {
            peer: SessionPeer::AuthenticatedEndpoint(peer.to_ascii_lowercase()),
            state: SessionState::Requesting,
            requested,
            granted: Permissions::default(),
            paused: false,
        })
    }
    pub fn request(
        local: &DeviceId,
        peer: DeviceId,
        requested: Permissions,
    ) -> Result<Self, DomainError> {
        if local == &peer {
            return Err(DomainError::SelfConnection);
        }
        Ok(Self {
            peer: SessionPeer::Device(peer),
            state: SessionState::Requesting,
            requested,
            granted: Permissions::default(),
            paused: false,
        })
    }
    pub fn state(&self) -> SessionState {
        self.state
    }
    pub fn authenticate(&mut self) -> Result<(), DomainError> {
        if self.state != SessionState::Requesting {
            return Err(DomainError::InvalidTransition);
        }
        self.state = SessionState::Authenticating;
        Ok(())
    }
    /// Called by the host application only after explicit consent and transport authentication.
    pub fn accept(&mut self, granted: Permissions) -> Result<(), DomainError> {
        if self.state != SessionState::Authenticating {
            return Err(DomainError::InvalidTransition);
        }
        if !self.requested.contains(granted) {
            return Err(DomainError::PermissionDenied);
        }
        self.granted = granted;
        self.state = SessionState::Active;
        Ok(())
    }
    pub fn set_paused(&mut self, paused: bool) -> Result<(), DomainError> {
        if self.state != SessionState::Active {
            return Err(DomainError::InvalidTransition);
        }
        self.paused = paused;
        Ok(())
    }
    pub fn authorize(&self, action: Action) -> Result<(), DomainError> {
        let allowed = match action {
            Action::View => self.granted.screen,
            Action::Input => self.granted.input && !self.paused,
            Action::Clipboard => self.granted.clipboard,
            Action::Files => self.granted.files,
            Action::Audio => self.granted.audio,
        };
        if self.state != SessionState::Active || !allowed {
            return Err(DomainError::PermissionDenied);
        }
        Ok(())
    }
    pub fn close(&mut self) -> Result<(), DomainError> {
        if self.state == SessionState::Closed {
            return Err(DomainError::InvalidTransition);
        }
        self.state = SessionState::Closed;
        self.granted = Permissions::default();
        Ok(())
    }
}

#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub struct Packet(pub Vec<u8>);
/// Packed I420, BT.601 limited-range, eight bits per sample.
#[derive(Debug)]
pub struct Yuv420Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
pub fn yuv420_len(width: u32, height: u32) -> Result<usize, String> {
    if width < 2 || height < 2 || width > 4096 || height > 4096 || width % 2 != 0 || height % 2 != 0
    {
        return Err("H.264 requiere dimensiones pares entre 2 y 4096".into());
    }
    Ok(width as usize * height as usize * 3 / 2)
}
impl Yuv420Frame {
    pub fn validate(&self) -> Result<(), String> {
        if self.data.len() != yuv420_len(self.width, self.height)? {
            return Err("Longitud I420 incorrecta".into());
        }
        Ok(())
    }
}
#[derive(Debug)]
pub struct VideoPacket {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub keyframe: bool,
    pub timestamp_ms: u64,
}
pub trait ScreenCapturer: Send {
    /// Nonblocking: None means no new frame. An ended/failed source returns Err.
    fn next_frame(&mut self) -> Result<Option<Frame>, String>;
}
pub trait VideoEncoder: Send {
    fn encode(&mut self, frame: &Frame, timestamp_ms: u64) -> Result<Option<VideoPacket>, String>;
    fn set_bitrate(&mut self, kbps: u32) -> Result<(), String>;
    fn request_keyframe(&mut self);
}
pub trait VideoDecoder: Send {
    fn decode(
        &mut self,
        packet: &VideoPacket,
        buffer: Vec<u8>,
    ) -> Result<Option<Yuv420Frame>, String>;
}
pub trait Transport: Send + Sync {
    fn send_video(&self, packet: Packet) -> Result<(), String>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputCommand {
    /// Normalized coordinates inside the captured monitor: 0..=65535 on both axes.
    PointerMoveNorm { x: u16, y: u16 },
    PointerButton {
        button: PointerButton,
        pressed: bool,
    },
    /// Wheel deltas in standard notches (positive dy = scroll up).
    PointerWheel { dx: i16, dy: i16 },
    /// Hardware scan code (Set 1) preserving Latin American / physical key layout.
    Key {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    /// Unicode text fallback for accented/layout-dependent characters.
    Text { text: String },
}
pub trait InputInjector: Send {
    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), String>;
    fn inject(&mut self, command: &InputCommand) -> Result<(), String> {
        match command {
            InputCommand::PointerMoveNorm { x, y } => self.move_pointer(*x as i32, *y as i32),
            _ => Err("Acción de entrada no implementada en este adaptador".into()),
        }
    }
}
pub trait Clipboard: Send {
    fn read_text(&mut self) -> Result<Option<String>, String>;
    fn write_text(&mut self, text: &str) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session(p: Permissions) -> Session {
        Session::request(
            &DeviceId::parse("482917305").unwrap(),
            DeviceId::parse("731204556").unwrap(),
            p,
        )
        .unwrap()
    }
    #[test]
    fn validates_identity() {
        for bad in [
            "123",
            "１２３４５６７８９",
            "000000000",
            "12345678a",
            "123-456-789",
        ] {
            assert!(DeviceId::parse(bad).is_err());
        }
        assert_eq!(
            DeviceId::parse("482 917 305").unwrap().to_string(),
            "482 917 305"
        );
    }
    #[test]
    fn endpoint_sessions_keep_full_real_identity_and_reject_self_or_invalid_keys() {
        let local = "1".repeat(64);
        let remote = "2".repeat(64);
        let session = Session::request_authenticated(&local, &remote, Permissions::VIEW).unwrap();
        assert_eq!(session.peer, SessionPeer::AuthenticatedEndpoint(remote));
        assert_eq!(
            Session::request_authenticated(&local, &local, Permissions::VIEW).unwrap_err(),
            DomainError::SelfConnection
        );
        assert_eq!(
            Session::request_authenticated(&local, "123456789", Permissions::VIEW).unwrap_err(),
            DomainError::InvalidPeerIdentity
        );
    }

    #[test]
    fn self_connection_is_rejected() {
        let id = DeviceId::parse("482917305").unwrap();
        assert!(matches!(
            Session::request(&id, id.clone(), Permissions::VIEW),
            Err(DomainError::SelfConnection)
        ));
    }
    #[test]
    fn cannot_skip_authentication_or_escalate_permissions() {
        let mut s = session(Permissions::VIEW);
        assert_eq!(
            s.accept(Permissions::VIEW),
            Err(DomainError::InvalidTransition)
        );
        s.authenticate().unwrap();
        assert_eq!(
            s.accept(Permissions::CONTROL),
            Err(DomainError::PermissionDenied)
        );
        s.accept(Permissions::VIEW).unwrap();
        assert!(s.authorize(Action::View).is_ok());
        assert_eq!(
            s.authorize(Action::Input),
            Err(DomainError::PermissionDenied)
        );
    }
    #[test]
    fn pause_and_close_revoke_input() {
        let mut s = session(Permissions::CONTROL);
        assert!(s.authorize(Action::Input).is_err());
        s.authenticate().unwrap();
        s.accept(Permissions::CONTROL).unwrap();
        assert!(s.authorize(Action::Input).is_ok());
        s.set_paused(true).unwrap();
        assert!(s.authorize(Action::Input).is_err());
        s.set_paused(false).unwrap();
        assert!(s.authorize(Action::Input).is_ok());
        s.close().unwrap();
        assert!(s.authorize(Action::View).is_err());
        assert!(s.authenticate().is_err());
        assert!(s.set_paused(false).is_err());
    }
}
