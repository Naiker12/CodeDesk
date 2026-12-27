// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Policy- and session-guarded Software Attention Sequence (`Ctrl+Alt+Supr`) sender.
//! Calls `sas.dll!SendSAS(false)` only when explicitly enabled in local policy, the active
//! session holds `Action::Input`, and the cooldown interval has elapsed.

use crate::policy::AgentPolicy;
use codedesk_domain::Session;
use std::time::{Duration, Instant};

pub const SAS_COOLDOWN: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct SasController {
    last_sent: Option<Instant>,
}

impl SasController {
    /// Checks policy, session permission, and cooldown before dispatching to the OS adapter.
    pub fn authorize_and_reserve(
        &mut self,
        policy: &AgentPolicy,
        session: &Session,
        now: Instant,
    ) -> Result<(), &'static str> {
        policy.can_send_sas(session)?;
        if let Some(prev) = self.last_sent
            && now.saturating_duration_since(prev) < SAS_COOLDOWN
        {
            return Err("Espera unos segundos antes de enviar Ctrl+Alt+Supr de nuevo");
        }
        self.last_sent = Some(now);
        Ok(())
    }

    pub fn trigger_os_sas(
        &mut self,
        policy: &AgentPolicy,
        session: &Session,
    ) -> Result<(), String> {
        self.authorize_and_reserve(policy, session, Instant::now())
            .map_err(str::to_owned)?;
        send_sas_native()
    }
}

#[cfg(windows)]
fn send_sas_native() -> Result<(), String> {
    use windows::{
        Win32::{
            Foundation::FreeLibrary,
            System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        },
        core::{s, w},
    };
    type SendSasFn = unsafe extern "system" fn(i32);
    unsafe {
        let module = LoadLibraryW(w!("sas.dll")).map_err(|e| {
            format!("sas.dll no está disponible (requiere Windows con soporte SAS): {e}")
        })?;
        let proc = GetProcAddress(module, s!("SendSAS"));
        let Some(addr) = proc else {
            let _ = FreeLibrary(module);
            return Err("No se encontró SendSAS en sas.dll".into());
        };
        let send_sas: SendSasFn = std::mem::transmute(addr);
        // `asUser = FALSE` (0): requires service running in Session 0 / SYSTEM with
        // Group Policy SoftwareSASGeneration enabled. Fails harmlessly without privileges.
        send_sas(0);
        let _ = FreeLibrary(module);
        Ok(())
    }
}

#[cfg(not(windows))]
fn send_sas_native() -> Result<(), String> {
    Err("SendSAS solo está disponible en Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::{DeviceId, Permissions};

    fn session_with(perms: Permissions) -> Session {
        let mut s = Session::request(
            &DeviceId::parse("123456789").unwrap(),
            DeviceId::parse("987654321").unwrap(),
            perms,
        )
        .unwrap();
        s.authenticate().unwrap();
        s.accept(perms).unwrap();
        s
    }

    #[test]
    fn enforces_policy_input_permission_and_cooldown() {
        let mut ctrl = SasController::default();
        let now = Instant::now();
        let control = session_with(Permissions::CONTROL);
        let view = session_with(Permissions::VIEW);
        let off = AgentPolicy::default();
        let on = AgentPolicy::new(false, true, true);

        assert!(ctrl.authorize_and_reserve(&off, &control, now).is_err());
        assert!(ctrl.authorize_and_reserve(&on, &view, now).is_err());
        assert!(ctrl.authorize_and_reserve(&on, &control, now).is_ok());
        assert!(
            ctrl.authorize_and_reserve(&on, &control, now + Duration::from_secs(1))
                .is_err(),
            "SAS must enforce cooldown"
        );
        assert!(
            ctrl.authorize_and_reserve(&on, &control, now + SAS_COOLDOWN)
                .is_ok()
        );
    }
}
