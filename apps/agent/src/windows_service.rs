// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::{
    audit::AuditLog,
    policy::AgentPolicy,
    service::{AgentServer, run_pipe_server},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use windows::{
    Win32::System::{
        Console::{
            CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_SHUTDOWN_EVENT,
            SetConsoleCtrlHandler,
        },
        Services::*,
    },
    core::{BOOL, PWSTR, w},
};

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static STATUS_HANDLE: AtomicUsize = AtomicUsize::new(0);
static PATHS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

fn report(state: SERVICE_STATUS_CURRENT_STATE, exit: u32) {
    let raw = STATUS_HANDLE.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: exit,
        dwWaitHint: if state == SERVICE_STOP_PENDING || state == SERVICE_START_PENDING {
            10_000
        } else {
            0
        },
        dwCheckPoint: if state == SERVICE_STOP_PENDING || state == SERVICE_START_PENDING {
            1
        } else {
            0
        },
        ..Default::default()
    };
    unsafe {
        let _ = SetServiceStatus(SERVICE_STATUS_HANDLE(raw as *mut _), &status);
    }
}

unsafe extern "system" fn control(code: u32) {
    if code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN {
        if let Some(stop) = STOP.get() {
            stop.store(true, Ordering::Release);
        }
        report(SERVICE_STOP_PENDING, 0);
    } else if code == SERVICE_CONTROL_INTERROGATE {
        report(
            if STOP.get().is_some_and(|s| s.load(Ordering::Acquire)) {
                SERVICE_STOP_PENDING
            } else {
                SERVICE_RUNNING
            },
            0,
        );
    }
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    let handle = match unsafe { RegisterServiceCtrlHandlerW(w!("CodeDeskAgent"), Some(control)) } {
        Ok(h) => h,
        Err(_) => return,
    };
    STATUS_HANDLE.store(handle.0 as usize, Ordering::Release);
    report(SERVICE_START_PENDING, 0);
    let result = (|| -> Result<(), String> {
        let (state, viewer) = PATHS.get().ok_or("Configuración del servicio ausente")?;
        let policy = AgentPolicy::load_or_default(&state.join("policy.json"))?;
        let mut server = AgentServer::new(
            policy,
            AuditLog::new(state.join("audit.jsonl")),
            viewer.clone(),
        )
        .with_state_dir(state.clone());
        report(SERVICE_RUNNING, 0);
        run_pipe_server(
            &mut server,
            STOP.get().ok_or("Señal de parada ausente")?.clone(),
        )
    })();
    if result.is_err()
        && let Some((state, _)) = PATHS.get()
    {
        AuditLog::new(state.join("audit.jsonl")).append_best_effort(
            "service_exit",
            "error",
            "unknown",
            None,
            "service initialization or IPC failed",
        );
    }
    report(SERVICE_STOPPED, if result.is_ok() { 0 } else { 1 });
    STATUS_HANDLE.store(0, Ordering::Release);
}

pub fn run(state: PathBuf, viewer: PathBuf) -> Result<(), String> {
    PATHS
        .set((state, viewer))
        .map_err(|_| "Servicio ya inicializado")?;
    STOP.set(Arc::new(AtomicBool::new(false)))
        .map_err(|_| "Señal de parada ya inicializada")?;
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(w!("CodeDeskAgent").as_ptr() as *mut _),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
        .map_err(|e| format!("El SCM debe iniciar --run-service: {e}"))
}

unsafe extern "system" fn console_control(code: u32) -> BOOL {
    if matches!(
        code,
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        if let Some(stop) = STOP.get() {
            stop.store(true, Ordering::Release);
        }
        return true.into();
    }
    false.into()
}
pub fn install_console_stop(stop: Arc<AtomicBool>) -> Result<(), String> {
    STOP.set(stop)
        .map_err(|_| "Control de consola ya inicializado")?;
    unsafe { SetConsoleCtrlHandler(Some(console_control), true) }.map_err(|e| e.to_string())
}
