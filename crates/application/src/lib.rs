// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use codedesk_domain::{
    Action, Clipboard, DeviceId, DomainError, InputCommand, InputInjector, Permissions, Session,
};
use std::time::{Duration, Instant};

pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
pub const MAX_INPUT_TEXT_BYTES: usize = 256;

pub struct RequestSession;
impl RequestSession {
    pub fn execute(
        local: &DeviceId,
        remote: &str,
        permissions: Permissions,
    ) -> Result<Session, DomainError> {
        Session::request(local, DeviceId::parse(remote)?, permissions)
    }
}

/// The host checks permissions before invoking any OS adapter.
pub fn move_pointer(
    session: &Session,
    injector: &mut dyn InputInjector,
    x: i32,
    y: i32,
) -> Result<(), String> {
    session
        .authorize(Action::Input)
        .map_err(|e| e.to_string())?;
    injector.move_pointer(x, y)
}

pub fn handle_input(
    session: &Session,
    injector: &mut dyn InputInjector,
    command: &InputCommand,
) -> Result<(), String> {
    session
        .authorize(Action::Input)
        .map_err(|e| e.to_string())?;
    if let InputCommand::Text { text } = command {
        if text.is_empty() || text.len() > MAX_INPUT_TEXT_BYTES {
            return Err("Texto de entrada vacío o demasiado largo".into());
        }
    }
    injector.inject(command)
}

pub fn apply_clipboard_text(
    session: &Session,
    clipboard: &mut dyn Clipboard,
    text: &str,
) -> Result<(), String> {
    session
        .authorize(Action::Clipboard)
        .map_err(|e| e.to_string())?;
    if text.len() > MAX_CLIPBOARD_BYTES {
        return Err("Portapapeles supera el límite de 64 KiB".into());
    }
    clipboard.write_text(text)
}

pub fn authorize_file_transfer(session: &Session) -> Result<(), String> {
    session.authorize(Action::Files).map_err(|e| e.to_string())
}

pub fn authorize_audio(session: &Session) -> Result<(), String> {
    session.authorize(Action::Audio).map_err(|e| e.to_string())
}

/// Progressive lockout for failed authentication attempts (prevents online OTP brute force).
#[derive(Debug)]
pub struct AuthRateLimiter {
    failures: u32,
    locked_until: Option<Instant>,
    max_failures: u32,
}
impl Default for AuthRateLimiter {
    fn default() -> Self {
        Self::new(10)
    }
}
impl AuthRateLimiter {
    pub fn new(max_failures: u32) -> Self {
        Self {
            failures: 0,
            locked_until: None,
            max_failures,
        }
    }
    pub fn check_at(&self, now: Instant) -> Result<(), &'static str> {
        if self.failures >= self.max_failures {
            return Err("Sesión bloqueada por demasiados intentos fallidos");
        }
        if let Some(until) = self.locked_until {
            if now < until {
                return Err("Demasiados intentos; espera antes de reintentar");
            }
        }
        Ok(())
    }
    pub fn record_failure_at(&mut self, now: Instant) -> Option<Duration> {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= self.max_failures {
            self.locked_until = None;
            return None;
        }
        let penalty = match self.failures {
            0..=2 => return Some(Duration::ZERO),
            3 => Duration::from_secs(5),
            4 => Duration::from_secs(15),
            5 => Duration::from_secs(30),
            _ => Duration::from_secs(60),
        };
        self.locked_until = Some(now + penalty);
        Some(penalty)
    }
    pub fn record_success(&mut self) {
        self.failures = 0;
        self.locked_until = None;
    }
    pub fn failures(&self) -> u32 {
        self.failures
    }
    pub fn is_permanently_locked(&self) -> bool {
        self.failures >= self.max_failures
    }
}

/// AIMD congestion controller adjusting video bitrate from transport backpressure signals.
#[derive(Debug)]
pub struct BitrateController {
    min_kbps: u32,
    max_kbps: u32,
    current_kbps: u32,
    prev_drops: u64,
    prev_idr_requests: u64,
    last_change: Instant,
    drop_cooldown: Duration,
    ramp_interval: Duration,
}
impl BitrateController {
    pub fn new(initial_kbps: u32, now: Instant) -> Self {
        let clamped = initial_kbps.clamp(64, 100_000);
        let min_kbps = (clamped / 8).max(500).min(clamped);
        Self {
            min_kbps,
            max_kbps: clamped,
            current_kbps: clamped,
            prev_drops: 0,
            prev_idr_requests: 0,
            last_change: now,
            drop_cooldown: Duration::from_secs(1),
            ramp_interval: Duration::from_secs(3),
        }
    }
    pub fn current_kbps(&self) -> u32 {
        self.current_kbps
    }
    /// Returns `Some(new_kbps)` only when the target bitrate changes.
    pub fn update(
        &mut self,
        now: Instant,
        total_drops: u64,
        total_idr_requests: u64,
    ) -> Option<u32> {
        let congested =
            total_drops > self.prev_drops || total_idr_requests > self.prev_idr_requests;
        if congested {
            if now.saturating_duration_since(self.last_change) < self.drop_cooldown {
                return None;
            }
            self.prev_drops = total_drops;
            self.prev_idr_requests = total_idr_requests;
            self.last_change = now;
            let next = ((self.current_kbps as u64 * 3) / 4).max(self.min_kbps as u64) as u32;
            if next != self.current_kbps {
                self.current_kbps = next;
                return Some(next);
            }
            return None;
        }
        if self.current_kbps < self.max_kbps
            && now.saturating_duration_since(self.last_change) >= self.ramp_interval
        {
            self.last_change = now;
            let next = (self.current_kbps as u64 * 11 / 10)
                .max(self.current_kbps as u64 + 100)
                .min(self.max_kbps as u64) as u32;
            if next != self.current_kbps {
                self.current_kbps = next;
                return Some(next);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::PointerButton;

    #[derive(Default)]
    struct FakeInput {
        calls: usize,
        injected: Vec<InputCommand>,
    }
    impl InputInjector for FakeInput {
        fn move_pointer(&mut self, _: i32, _: i32) -> Result<(), String> {
            self.calls += 1;
            Ok(())
        }
        fn inject(&mut self, cmd: &InputCommand) -> Result<(), String> {
            self.injected.push(cmd.clone());
            Ok(())
        }
    }
    #[derive(Default)]
    struct FakeClipboard {
        value: Option<String>,
    }
    impl Clipboard for FakeClipboard {
        fn read_text(&mut self) -> Result<Option<String>, String> {
            Ok(self.value.clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), String> {
            self.value = Some(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn unauthorized_input_never_reaches_os() {
        let local = DeviceId::parse("482917305").unwrap();
        let mut session =
            RequestSession::execute(&local, "731204556", Permissions::CONTROL).unwrap();
        let mut input = FakeInput::default();
        let click = InputCommand::PointerButton {
            button: PointerButton::Left,
            pressed: true,
        };
        assert!(move_pointer(&session, &mut input, 1, 2).is_err());
        assert!(handle_input(&session, &mut input, &click).is_err());
        assert_eq!(input.calls, 0);
        assert!(input.injected.is_empty());
        session.authenticate().unwrap();
        session.accept(Permissions::CONTROL).unwrap();
        move_pointer(&session, &mut input, 1, 2).unwrap();
        handle_input(&session, &mut input, &click).unwrap();
        assert_eq!(input.calls, 1);
        assert_eq!(input.injected.len(), 1);
        session.set_paused(true).unwrap();
        assert!(handle_input(&session, &mut input, &click).is_err());
        assert_eq!(input.injected.len(), 1);
        session.close().unwrap();
        assert!(move_pointer(&session, &mut input, 1, 2).is_err());
        assert_eq!(input.calls, 1);
    }

    #[test]
    fn clipboard_requires_permission_and_size_limit() {
        let local = DeviceId::parse("482917305").unwrap();
        let mut view_only =
            RequestSession::execute(&local, "731204556", Permissions::VIEW).unwrap();
        view_only.authenticate().unwrap();
        view_only.accept(Permissions::VIEW).unwrap();
        let mut cb = FakeClipboard::default();
        assert!(apply_clipboard_text(&view_only, &mut cb, "hola").is_err());
        assert!(cb.value.is_none());

        let perms = Permissions {
            clipboard: true,
            ..Permissions::VIEW
        };
        let mut s = RequestSession::execute(&local, "731204556", perms).unwrap();
        s.authenticate().unwrap();
        s.accept(perms).unwrap();
        apply_clipboard_text(&s, &mut cb, "ñandú ¿cómo estás?").unwrap();
        assert_eq!(cb.value.as_deref(), Some("ñandú ¿cómo estás?"));
        let big = "a".repeat(MAX_CLIPBOARD_BYTES + 1);
        assert!(apply_clipboard_text(&s, &mut cb, &big).is_err());
        assert!(authorize_file_transfer(&s).is_err());
        assert!(authorize_audio(&s).is_err());
        let mut files = RequestSession::execute(&local, "731204556", Permissions::FILES).unwrap();
        files.authenticate().unwrap();
        files.accept(Permissions::FILES).unwrap();
        assert!(authorize_file_transfer(&files).is_ok());
        let audio_perms = Permissions {
            audio: true,
            ..Permissions::VIEW
        };
        let mut audio = RequestSession::execute(&local, "731204556", audio_perms).unwrap();
        audio.authenticate().unwrap();
        audio.accept(audio_perms).unwrap();
        assert!(authorize_audio(&audio).is_ok());
    }

    #[test]
    fn rate_limiter_applies_progressive_lockout() {
        let t0 = Instant::now();
        let mut limiter = AuthRateLimiter::new(5);
        assert!(limiter.check_at(t0).is_ok());
        assert_eq!(limiter.record_failure_at(t0), Some(Duration::ZERO));
        assert_eq!(limiter.record_failure_at(t0), Some(Duration::ZERO));
        assert!(limiter.check_at(t0).is_ok());
        assert_eq!(limiter.record_failure_at(t0), Some(Duration::from_secs(5)));
        assert!(limiter.check_at(t0 + Duration::from_secs(4)).is_err());
        assert!(limiter.check_at(t0 + Duration::from_secs(5)).is_ok());
        assert_eq!(limiter.record_failure_at(t0), Some(Duration::from_secs(15)));
        assert_eq!(limiter.record_failure_at(t0), None);
        assert!(limiter.is_permanently_locked());
        assert!(limiter.check_at(t0 + Duration::from_secs(3600)).is_err());
    }

    #[test]
    fn bitrate_controller_cuts_on_congestion_and_ramps_back_safely() {
        let t0 = Instant::now();
        let mut bc = BitrateController::new(8000, t0);
        assert_eq!(bc.current_kbps(), 8000);
        // Inside drop cooldown: no immediate cut.
        assert_eq!(bc.update(t0 + Duration::from_millis(500), 1, 0), None);
        // After cooldown: cut by 25%.
        assert_eq!(bc.update(t0 + Duration::from_secs(1), 1, 0), Some(6000));
        // Second congestion signal after cooldown (IDR request): cut again.
        assert_eq!(bc.update(t0 + Duration::from_secs(2), 1, 1), Some(4500));
        // Stable for 2s (< 3s ramp interval): hold steady.
        assert_eq!(bc.update(t0 + Duration::from_secs(4), 1, 1), None);
        // Stable for 3s: ramp up by +10%.
        assert_eq!(bc.update(t0 + Duration::from_secs(5), 1, 1), Some(4950));
        // Floor check with repeated drops.
        let mut cur = 4950;
        let mut t = t0 + Duration::from_secs(6);
        for d in 2..20 {
            if let Some(next) = bc.update(t, d, 1) {
                cur = next;
            }
            t += Duration::from_secs(2);
        }
        assert_eq!(cur, 1000); // 8000 / 8 = 1000 floor
    }
}
