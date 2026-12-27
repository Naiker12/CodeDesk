// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Security policy enforced locally by `codedesk-agent`.
//! All privileged capabilities start disabled and stealth mode is structurally disallowed.

use codedesk_domain::{Action, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentPolicy {
    pub unattended_enabled: bool,
    pub allow_elevation: bool,
    pub allow_sas: bool,
    /// Must always remain `true`; remote control without a visible notice is forbidden.
    require_visible_banner: bool,
}

impl Default for AgentPolicy {
    fn default() -> Self {
        Self {
            unattended_enabled: false,
            allow_elevation: false,
            allow_sas: false,
            require_visible_banner: true,
        }
    }
}

impl AgentPolicy {
    pub fn new(unattended_enabled: bool, allow_elevation: bool, allow_sas: bool) -> Self {
        Self {
            unattended_enabled,
            allow_elevation,
            allow_sas,
            require_visible_banner: true,
        }
    }

    pub fn require_visible_banner(&self) -> bool {
        let _ = self.require_visible_banner;
        true
    }

    pub fn can_elevate(&self) -> Result<(), &'static str> {
        if !self.allow_elevation {
            return Err("La elevación UAC está desactivada en la política local");
        }
        Ok(())
    }

    pub fn can_send_sas(&self, session: &Session) -> Result<(), &'static str> {
        if !self.allow_sas {
            return Err("El envío de Ctrl+Alt+Supr (SAS) está desactivado en la política local");
        }
        if session.authorize(Action::Input).is_err() {
            return Err("SAS requiere sesión autenticada con permiso de teclado y mouse");
        }
        Ok(())
    }

    pub fn can_accept_unattended(&self) -> Result<(), &'static str> {
        if !self.unattended_enabled {
            return Err("El acceso desatendido está desactivado por defecto");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codedesk_domain::{DeviceId, Permissions, Session};

    fn active_session(allow_input: bool) -> Session {
        let host = DeviceId::parse("123456789").unwrap();
        let peer = DeviceId::parse("987654321").unwrap();
        let perms = Permissions {
            screen: true,
            input: allow_input,
            clipboard: false,
            files: false,
            audio: false,
        };
        let mut session = Session::request(&host, peer, perms).unwrap();
        session.authenticate().unwrap();
        session.accept(perms).unwrap();
        session
    }

    #[test]
    fn default_policy_denies_all_privileged_actions_and_forces_banner() {
        let policy = AgentPolicy::default();
        assert!(policy.require_visible_banner());
        assert!(policy.can_elevate().is_err());
        assert!(policy.can_accept_unattended().is_err());
        let session = active_session(true);
        assert!(policy.can_send_sas(&session).is_err());
    }

    #[test]
    fn sas_requires_both_local_policy_and_session_input_permission() {
        let policy = AgentPolicy::new(false, true, true);
        assert!(policy.require_visible_banner());
        assert!(policy.can_elevate().is_ok());

        let view_only = active_session(false);
        assert!(policy.can_send_sas(&view_only).is_err());

        let full_control = active_session(true);
        assert!(policy.can_send_sas(&full_control).is_ok());
    }
}
