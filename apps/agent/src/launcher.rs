// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::{pipe::Handle, service::LaunchPlan};
use std::{path::Path, time::Instant};
use windows::{
    Win32::{
        Foundation::WAIT_TIMEOUT,
        Security::{
            DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, SetTokenInformation,
            TOKEN_ALL_ACCESS, TOKEN_ELEVATION, TokenElevation, TokenPrimary, TokenSessionId,
        },
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessAsUserW, GetCurrentProcess,
                OpenProcessToken, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
                TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::{PCWSTR, PWSTR},
};

pub struct ElevatedProcess {
    process: Handle,
    _job: Handle,
    pub started: Instant,
}
impl ElevatedProcess {
    pub fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.0, 0) == WAIT_TIMEOUT }
    }
    pub fn stop(&self) {
        unsafe {
            let _ = TerminateProcess(self.process.0, 0);
            let _ = WaitForSingleObject(self.process.0, 5000);
        }
    }
}
impl Drop for ElevatedProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Standard Windows CRT argument quoting; no shell is involved.
pub fn quote(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        if c == '"' {
            out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat_n('\\', slashes));
        }
        slashes = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

pub fn launch(plan: &LaunchPlan) -> Result<ElevatedProcess, String> {
    crate::trusted::validate(&plan.executable, false)?;
    let session_id = crate::desktop::active_console_session_id()
        .ok_or("No hay sesión de consola interactiva")?;
    let mut source = Default::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut source) }
        .map_err(|e| format!("Token del agente: {e}"))?;
    let source = Handle(source);
    let mut elevation = TOKEN_ELEVATION::default();
    let mut needed = 0;
    unsafe {
        GetTokenInformation(
            source.0,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut needed,
        )
    }
    .map_err(|e| e.to_string())?;
    if elevation.TokenIsElevated == 0 {
        return Err(
            "Ejecuta el agente como Administrador o LocalSystem; no se eleva silenciosamente"
                .into(),
        );
    }
    let mut token = Default::default();
    unsafe {
        DuplicateTokenEx(
            source.0,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut token,
        )
    }
    .map_err(|e| e.to_string())?;
    let token = Handle(token);
    let mut token_session = 0u32;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenSessionId,
            Some((&mut token_session as *mut u32).cast()),
            4,
            &mut needed,
        )
    }
    .map_err(|e| e.to_string())?;
    if token_session != session_id {
        // LocalSystem/Session 0 requires SeTcbPrivilege. No linked-token/UAC bypass.
        unsafe {
            SetTokenInformation(
                token.0,
                TokenSessionId,
                (&session_id as *const u32).cast(),
                4,
            )
        }
        .map_err(|e| format!("No se pudo dirigir el host a la sesión interactiva: {e}"))?;
    }
    let executable = wide(&plan.executable);
    let cwd = wide(
        plan.executable
            .parent()
            .ok_or("Carpeta del viewer inválida")?,
    );
    let mut desktop: Vec<u16> = plan.desktop_name.encode_utf16().chain(Some(0)).collect();
    let mut args = vec![quote(&plan.executable.to_string_lossy())];
    args.extend(plan.args.iter().map(|s| quote(s)));
    let mut command: Vec<u16> = args.join(" ").encode_utf16().chain(Some(0)).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let job = Handle(unsafe { CreateJobObjectW(None, None) }.map_err(|e| e.to_string())?);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(|e| e.to_string())?;
    let mut info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessAsUserW(
            Some(token.0),
            PCWSTR(executable.as_ptr()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED | CREATE_NO_WINDOW,
            None,
            PCWSTR(cwd.as_ptr()),
            &startup,
            &mut info,
        )
    }
    .map_err(|e| format!("No se pudo crear el host elevado: {e}"))?;
    let process = ElevatedProcess {
        process: Handle(info.hProcess),
        _job: job,
        started: Instant::now(),
    };
    let thread = Handle(info.hThread);
    unsafe { AssignProcessToJobObject(process._job.0, process.process.0) }
        .map_err(|e| format!("No se pudo supervisar el host: {e}"))?;
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        return Err("No se pudo iniciar el hilo del host".into());
    }
    Ok(process)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_spaces_quotes_and_trailing_backslashes_without_shell() {
        assert_eq!(
            quote("C:\\Program Files\\CodeDesk\\"),
            "\"C:\\Program Files\\CodeDesk\\\\\""
        );
        assert_eq!(quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote(""), "\"\"");
    }
}
