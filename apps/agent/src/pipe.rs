// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! One outstanding operation per pipe. Cancellation is drained before its
//! OVERLAPPED or buffer is dropped. No FlushFileBuffers (it can wait on a client).
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, LocalFree, WAIT_OBJECT_0,
            WAIT_TIMEOUT,
        },
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile,
            WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
            },
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::PCWSTR,
};

pub(crate) struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) struct Pipe(Handle);
struct Pending<'a> {
    pipe: HANDLE,
    overlapped: &'a mut OVERLAPPED,
    finished: bool,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if !self.finished {
            unsafe {
                let _ = CancelIoEx(self.pipe, Some(self.overlapped));
                let mut drained = 0;
                let _ = GetOverlappedResult(self.pipe, self.overlapped, &mut drained, true);
            }
        }
    }
}
impl Pipe {
    pub fn create(name: &str, sddl: Option<&str>) -> Result<Self, String> {
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        if let Some(sddl) = sddl {
            let sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(sddl.as_ptr()),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    None,
                )
            }
            .map_err(|e| format!("ACL del pipe: {e}"))?;
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                8192,
                8192,
                5000,
                sddl.map(|_| &attributes as *const _),
            )
        };
        if !descriptor.0.is_null() {
            unsafe {
                let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(descriptor.0)));
            }
        }
        if handle.is_invalid() {
            return Err("No se pudo crear el pipe exclusivo del agente".into());
        }
        Ok(Self(Handle(handle)))
    }

    fn operation(
        &self,
        stop: &AtomicBool,
        deadline: Option<Instant>,
        tick: &mut impl FnMut(),
        issue: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> Result<u32, String> {
        if stop.load(Ordering::Acquire) {
            return Err("Agente detenido".into());
        }
        let event =
            Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.to_string())?);
        let mut overlapped = OVERLAPPED {
            hEvent: event.0,
            ..Default::default()
        };
        match issue(&mut overlapped) {
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => return Ok(0),
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => {
                return Err(format!("Canal IPC cerrado: {e}"));
            }
            _ => {}
        }
        // Also drains on unwinding, timeout and error paths; OVERLAPPED and
        // buffers may never be freed while the kernel still owns the operation.
        let mut pending = Pending {
            pipe: self.0.0,
            overlapped: &mut overlapped,
            finished: false,
        };
        loop {
            tick();
            if stop.load(Ordering::Acquire) || deadline.is_some_and(|d| Instant::now() >= d) {
                return Err("Operación IPC cancelada o fuera de plazo".into());
            }
            let waited = unsafe { WaitForSingleObject(event.0, 50) };
            if waited == WAIT_OBJECT_0 {
                let mut transferred = 0;
                unsafe {
                    GetOverlappedResult(self.0.0, pending.overlapped, &mut transferred, false)
                }
                .map_err(|e| format!("Operación IPC incompleta: {e}"))?;
                pending.finished = true;
                return Ok(transferred);
            } else if waited != WAIT_TIMEOUT {
                return Err("No se pudo esperar la operación IPC".into());
            }
        }
    }

    pub fn connect(&self, stop: &AtomicBool, tick: &mut impl FnMut()) -> Result<(), String> {
        self.operation(stop, None, tick, |o| unsafe {
            ConnectNamedPipe(self.0.0, Some(o))
        })
        .map(|_| ())
    }
    pub fn read_exact(
        &self,
        mut buffer: &mut [u8],
        stop: &AtomicBool,
        deadline: Instant,
        tick: &mut impl FnMut(),
    ) -> Result<(), String> {
        while !buffer.is_empty() {
            let n = self.operation(stop, Some(deadline), tick, |o| unsafe {
                ReadFile(self.0.0, Some(&mut *buffer), None, Some(o))
            })? as usize;
            if n == 0 {
                return Err("Cliente IPC desconectado".into());
            }
            buffer = &mut buffer[n..];
        }
        Ok(())
    }
    pub fn write_all(
        &self,
        mut buffer: &[u8],
        stop: &AtomicBool,
        deadline: Instant,
        tick: &mut impl FnMut(),
    ) -> Result<(), String> {
        while !buffer.is_empty() {
            let n = self.operation(stop, Some(deadline), tick, |o| unsafe {
                WriteFile(self.0.0, Some(buffer), None, Some(o))
            })? as usize;
            if n == 0 {
                return Err("Cliente IPC desconectado".into());
            }
            buffer = &buffer[n..];
        }
        Ok(())
    }
    pub fn disconnect(&self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::OpenOptions,
        io::Write,
        sync::{Arc, mpsc},
        time::Duration,
    };

    #[test]
    fn stalled_client_read_has_a_deadline_without_needing_a_stop_signal() {
        let name = format!(
            r"\\.\pipe\codedesk-agent-timeout-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let server_name = name.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let pipe = Pipe::create(&server_name, None).unwrap();
            ready_tx.send(()).unwrap();
            let stop = AtomicBool::new(false);
            pipe.connect(&stop, &mut || {}).unwrap();
            assert!(
                pipe.read_exact(
                    &mut [0; 4],
                    &stop,
                    Instant::now() + Duration::from_millis(150),
                    &mut || {}
                )
                .is_err()
            );
            done_tx.send(()).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let client = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .unwrap();
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("read deadline must cancel I/O while client remains open");
        worker.join().unwrap();
        drop(client);
    }

    #[test]
    fn stop_interrupts_idle_accept_partial_header_body_and_blocked_write() {
        for stage in 0..4 {
            let name = format!(
                r"\\.\pipe\codedesk-agent-test-{}-{stage}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let stop = Arc::new(AtomicBool::new(false));
            let signal = stop.clone();
            let (ready_tx, ready_rx) = mpsc::channel();
            let (done_tx, done_rx) = mpsc::channel();
            let server_name = name.clone();
            let worker = std::thread::spawn(move || {
                let pipe = Pipe::create(&server_name, None).unwrap();
                ready_tx.send(()).unwrap();
                let deadline = Instant::now() + Duration::from_secs(10);
                let result = pipe.connect(&signal, &mut || {}).and_then(|_| {
                    if stage == 3 {
                        return pipe.write_all(
                            &vec![0; 1024 * 1024],
                            &signal,
                            deadline,
                            &mut || {},
                        );
                    }
                    let mut header = [0; 4];
                    pipe.read_exact(&mut header, &signal, deadline, &mut || {})?;
                    pipe.read_exact(&mut [0; 20], &signal, deadline, &mut || {})
                });
                assert!(result.is_err());
                done_tx.send(()).unwrap();
            });
            ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            let mut client = if stage > 0 {
                Some(
                    OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(&name)
                        .unwrap(),
                )
            } else {
                None
            };
            if stage == 1 {
                client.as_mut().unwrap().write_all(&[20]).unwrap();
            }
            if stage == 2 {
                client
                    .as_mut()
                    .unwrap()
                    .write_all(&[20, 0, 0, 0, 1])
                    .unwrap();
            }
            std::thread::sleep(Duration::from_millis(100));
            stop.store(true, Ordering::Release);
            done_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("stop must wake pending I/O while client stays open");
            worker.join().unwrap();
            drop(client);
        }
    }
}
