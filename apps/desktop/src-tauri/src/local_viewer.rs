// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::p2p_status::{
    AuditEvent, Lifecycle, ObservedEvent, PeerMeta, PeerPermissions, TransferStatus,
};
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

struct ManagedChild {
    child: Child,
    temp_files: Vec<PathBuf>,
    role: Option<String>,
    last_error: Arc<Mutex<Option<String>>>,
    lifecycle: Arc<Mutex<Lifecycle>>,
    host_otp: Option<String>,
    exit_reported: bool,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
}
impl ManagedChild {
    fn cleanup_temp_files(&mut self) {
        for path in self.temp_files.drain(..) {
            let _ = std::fs::remove_file(path);
        }
    }
    fn stop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.cleanup_temp_files();
    }
}
impl Drop for ManagedChild {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct P2pStatusDto {
    pub running: bool,
    pub exit_code: Option<i32>,
    pub last_error: Option<String>,
    pub role: Option<String>,
    pub phase: String,
    pub receiving: bool,
    pub host_otp: Option<String>,
    pub peer_id: Option<String>,
    pub peer_permissions: Option<PeerPermissions>,
    pub remote_ip: Option<String>,
    pub path_kind: Option<String>,
    pub peer_name: Option<String>,
    pub peer_os: Option<String>,
    pub peer_device_id: Option<String>,
    pub transfer: Option<TransferStatus>,
}

fn flush_host_audit(
    storage: &crate::storage::LocalStorage,
    role: Option<&str>,
    events: Vec<AuditEvent>,
) {
    if role != Some("host") {
        return;
    }
    for event in events {
        match event {
            AuditEvent::ConsentRejected { peer_id } => {
                storage.append_audit_best_effort(
                    "p2p_consent_rejected",
                    peer_id.as_deref(),
                    "Solicitud entrante rechazada o cerrada antes de aceptar",
                );
            }
            AuditEvent::Connected {
                peer_id,
                permissions,
            } => {
                let perms = permissions
                    .as_ref()
                    .map(PeerPermissions::summary)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "screen".into());
                storage.append_audit_best_effort(
                    "p2p_host_connected",
                    peer_id.as_deref(),
                    &format!("consent=accepted perms={perms}"),
                );
            }
        }
    }
}

fn sanitize_stderr_line(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.to_ascii_lowercase().contains("otp") {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(240)
        .collect();
    if clean.trim().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn format_incoming_notification(meta: &PeerMeta, peer_id: &str) -> String {
    let who = meta
        .peer_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(meta.peer_device_id.as_deref())
        .unwrap_or(&peer_id[..peer_id.len().min(12)]);
    let route = match (meta.path_kind.as_deref(), meta.remote_ip.as_deref()) {
        (Some("direct"), Some(ip)) => format!("IP {ip}"),
        (Some("relay"), _) => "vía relay".into(),
        (_, Some(ip)) => format!("IP {ip}"),
        _ => "conexión cifrada".into(),
    };
    format!("{who} ({route}) quiere conectarse. Responde en la ventana de CodeDesk.")
}

fn spawn_managed_p2p(
    mut command: Command,
    temp_files: Vec<PathBuf>,
    role: &str,
    host_otp: Option<String>,
    notifications_enabled: Arc<AtomicBool>,
    sending_file: Option<String>,
) -> Result<ManagedChild, String> {
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            for path in temp_files {
                let _ = std::fs::remove_file(path);
            }
            return Err(format!("No se pudo iniciar el proceso P2P ({role}): {e}"));
        }
    };
    let last_error = Arc::new(Mutex::new(None));
    let mut initial_lifecycle = Lifecycle::default();
    initial_lifecycle.transfer = sending_file.map(|file_name| {
        let mut transfer = TransferStatus::connecting();
        transfer.file_name = Some(file_name);
        transfer
    });
    let lifecycle = Arc::new(Mutex::new(initial_lifecycle));
    let is_host = role == "host";
    let mut stderr_thread = None;
    if let Some(stderr) = child.stderr.take() {
        let store = Arc::clone(&last_error);
        let events = Arc::clone(&lifecycle);
        stderr_thread = std::thread::Builder::new()
            .name("codedesk-p2p-stderr".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let observed = events
                        .lock()
                        .map(|mut state| state.observe_event(&line, std::time::Instant::now()))
                        .unwrap_or(ObservedEvent::Ignored);
                    match observed {
                        ObservedEvent::ConsentPending { peer_id, meta } => {
                            if is_host && notifications_enabled.load(Ordering::Acquire) {
                                let body = format_incoming_notification(&meta, &peer_id);
                                crate::notifications::show_windows_notification(
                                    "CodeDesk · Solicitud entrante",
                                    &body,
                                    true,
                                );
                            }
                            continue;
                        }
                        ObservedEvent::Handled => continue,
                        ObservedEvent::Ignored => {}
                    }
                    if let Some(clean) = sanitize_stderr_line(&line)
                        && let Ok(mut guard) = store.lock()
                    {
                        *guard = Some(clean);
                    }
                }
            })
            .ok();
    }
    if stderr_thread.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        for path in temp_files {
            let _ = std::fs::remove_file(path);
        }
        return Err("No se pudo iniciar la lectura del estado P2P".into());
    }
    Ok(ManagedChild {
        child,
        temp_files,
        role: Some(role.to_owned()),
        last_error,
        lifecycle,
        host_otp,
        exit_reported: false,
        stderr_thread,
    })
}

pub struct ViewerProcess {
    local: Mutex<Option<ManagedChild>>,
    p2p: Mutex<Option<ManagedChild>>,
    key_file: Option<PathBuf>,
    windows_notifications: Arc<AtomicBool>,
}

impl Default for ViewerProcess {
    fn default() -> Self {
        Self {
            local: Mutex::new(None),
            p2p: Mutex::new(None),
            key_file: None,
            windows_notifications: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl ViewerProcess {
    pub fn with_config(key_file: PathBuf, windows_notifications: bool) -> Self {
        Self {
            local: Mutex::new(None),
            p2p: Mutex::new(None),
            key_file: Some(key_file),
            windows_notifications: Arc::new(AtomicBool::new(windows_notifications)),
        }
    }
}

pub(crate) fn sibling_viewer_exe() -> Result<PathBuf, String> {
    let directory = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("No se encontró la carpeta de la aplicación")?
        .to_owned();
    let name = if cfg!(windows) {
        "codedesk-viewer.exe"
    } else {
        "codedesk-viewer"
    };
    for candidate in [directory.join(name), directory.join("resources").join(name)] {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("Compila el viewer con npm run viewer:build o inicia con npm run desktop.".into())
}

pub(crate) fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let _ = command;
}

/// Fixed sibling executable and allowlisted codec mode only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorDto {
    pub index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

fn validate_monitor(monitor: Option<u32>) -> Result<Option<u32>, String> {
    match monitor {
        None => Ok(None),
        Some(n) if (1..=16).contains(&n) => Ok(Some(n)),
        Some(_) => Err("Índice de monitor inválido (usa 1–16)".into()),
    }
}

fn parse_monitors_output(output: &str) -> Vec<MonitorDto> {
    let mut monitors = Vec::new();
    for line in output.lines() {
        let Some((idx_str, rest)) = line.trim().split_once(':') else {
            continue;
        };
        let Ok(index) = idx_str.trim().parse::<u32>() else {
            continue;
        };
        if !(1..=16).contains(&index) {
            continue;
        }
        let rest = rest.trim();
        let Some((name_part, dims_part)) = rest.rsplit_once('(') else {
            continue;
        };
        let Some(dims) = dims_part.strip_suffix(')') else {
            continue;
        };
        let Some((w_str, h_str)) = dims.split_once('×').or_else(|| dims.split_once('x')) else {
            continue;
        };
        let (Ok(width), Ok(height)) = (w_str.trim().parse::<u32>(), h_str.trim().parse::<u32>())
        else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }
        monitors.push(MonitorDto {
            index,
            name: name_part.trim().to_owned(),
            width,
            height,
        });
        if monitors.len() >= 16 {
            break;
        }
    }
    monitors
}

#[tauri::command]
pub fn list_monitors() -> Result<Vec<MonitorDto>, String> {
    let mut command = Command::new(sibling_viewer_exe()?);
    command.arg("--list-monitors");
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|e| format!("No se pudo enumerar monitores: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(parse_monitors_output(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

#[tauri::command]
pub fn check_peer_presence(
    rendezvous_url: String,
    ids: Vec<String>,
) -> Result<Vec<String>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    if ids.len() > 50 {
        return Err("Máximo 50 IDs por consulta de presencia".into());
    }
    let url = validate_rendezvous_url(&rendezvous_url)?;
    let normalized: Vec<String> = ids
        .iter()
        .map(|raw| {
            codedesk_domain::DeviceId::parse(raw)
                .map(|d| d.as_str().to_owned())
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut command = Command::new(sibling_viewer_exe()?);
    command.args([
        "--check-presence",
        &normalized.join(","),
        "--rendezvous",
        &url,
    ]);
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|e| format!("No se pudo consultar presencia: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err("Respuesta de presencia inválida".into());
    }
    let mut out = Vec::new();
    for token in trimmed[1..trimmed.len() - 1].split(',') {
        let clean = token.trim().trim_matches('"');
        if let Ok(parsed) = codedesk_domain::DeviceId::parse(clean) {
            out.push(parsed.as_str().to_owned());
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn open_local_viewer(
    state: tauri::State<ViewerProcess>,
    codec: Option<String>,
    monitor: Option<u32>,
) -> Result<(), String> {
    let codec = validate_codec(codec.as_deref())?;
    let monitor = validate_monitor(monitor)?;
    let mut slot = state
        .local
        .lock()
        .map_err(|_| "Estado del viewer no disponible")?;
    if let Some(entry) = slot.as_mut() {
        if entry.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            return Err(
                "El viewer ya está abierto. Usa Espacio para iniciar o pausar y Esc para terminar."
                    .into(),
            );
        }
        entry.stop();
    }
    let mut command = Command::new(sibling_viewer_exe()?);
    command.args(["--codec", codec]);
    if let Some(n) = monitor {
        command.args(["--monitor", &n.to_string()]);
    }
    hide_console(&mut command);
    *slot = Some(ManagedChild {
        child: command
            .spawn()
            .map_err(|e| format!("No se pudo abrir el viewer: {e}"))?,
        temp_files: Vec::new(),
        role: None,
        last_error: Arc::new(Mutex::new(None)),
        lifecycle: Arc::new(Mutex::new(Lifecycle::default())),
        host_otp: None,
        exit_reported: false,
        stderr_thread: None,
    });
    Ok(())
}

fn validate_codec(codec: Option<&str>) -> Result<&'static str, String> {
    match codec {
        None | Some("raw") => Ok("raw"),
        Some("h264") => Ok("h264"),
        Some("h264-hw") => Ok("h264-hw"),
        _ => Err("Códec no permitido".into()),
    }
}

fn validate_p2p_codec(codec: &str) -> Result<&'static str, String> {
    match codec {
        "h264" => Ok("h264"),
        "h264-hw" => Ok("h264-hw"),
        _ => Err("El modo P2P solo admite h264 o h264-hw".into()),
    }
}

fn validate_otp(otp: &str) -> Result<String, String> {
    let cleaned: String = otp
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !(6..=64).contains(&cleaned.len()) || !cleaned.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(
            "La contraseña temporal debe tener entre 6 y 64 caracteres alfanuméricos".into(),
        );
    }
    Ok(cleaned)
}

fn validate_rendezvous_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or("Usa http:// o https:// (sin credenciales) para rendezvous")?;
    if rest.is_empty()
        || rest.contains('@')
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.chars().any(char::is_whitespace)
    {
        return Err("URL de rendezvous inválida".into());
    }
    Ok(trimmed.to_owned())
}

fn write_temp_secret(prefix: &str, value: &str) -> Result<PathBuf, String> {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("codedesk-{prefix}-{pid}-{nanos}.tmp"));
    std::fs::write(&path, value)
        .map_err(|e| format!("No se pudo escribir archivo temporal: {e}"))?;
    Ok(path)
}

fn validate_receive_dir(dir: &str) -> Result<PathBuf, String> {
    let trimmed = dir.trim();
    if trimmed.is_empty() {
        return Err("La carpeta destino no puede estar vacía".into());
    }
    let path = PathBuf::from(trimmed);
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|e| format!("Carpeta destino no accesible: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("La ruta destino debe ser una carpeta real".into());
    }
    Ok(path)
}

fn validate_file_destination(
    allow_files: bool,
    dir: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    match (allow_files, dir.filter(|s| !s.trim().is_empty())) {
        (true, Some(raw)) => validate_receive_dir(raw).map(Some),
        (true, None) => {
            Err("Selecciona una carpeta de destino antes de permitir recibir archivos".into())
        }
        (false, Some(_)) => Err("Activa el permiso de archivos para elegir carpeta destino".into()),
        (false, None) => Ok(None),
    }
}

fn validate_send_file(file: &str) -> Result<PathBuf, String> {
    let trimmed = file.trim();
    if trimmed.is_empty() {
        return Err("La ruta del archivo no puede estar vacía".into());
    }
    let path = PathBuf::from(trimmed);
    let meta =
        std::fs::symlink_metadata(&path).map_err(|e| format!("Archivo no accesible: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Solo se permiten archivos regulares".into());
    }
    Ok(path)
}

#[cfg(windows)]
fn open_native_dialog(folder: bool) -> Result<Option<String>, String> {
    std::thread::Builder::new()
        .name("codedesk-file-dialog".into())
        .spawn(move || -> Result<Option<String>, String> {
            use windows::{
                Win32::{
                    System::Com::{
                        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance,
                        CoInitializeEx, CoTaskMemFree, CoUninitialize,
                    },
                    UI::Shell::{
                        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS,
                        FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
                    },
                },
                core::{HRESULT, w},
            };
            const ERROR_CANCELLED: HRESULT = HRESULT(0x8007_04C7u32 as i32);
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                    .ok()
                    .map_err(|e| format!("CoInitializeEx diálogo: {e}"))?;
                let res = (|| -> Result<Option<String>, String> {
                    let dialog: IFileOpenDialog =
                        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                            .map_err(|e| format!("FileOpenDialog: {e}"))?;
                    let mut opts = FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
                    if folder {
                        opts |= FOS_PICKFOLDERS;
                        let _ = dialog.SetTitle(w!("Elegir carpeta destino"));
                    } else {
                        opts |= FOS_FILEMUSTEXIST;
                        let _ = dialog.SetTitle(w!("Elegir archivo para enviar"));
                    }
                    let current = dialog.GetOptions().unwrap_or(Default::default());
                    dialog
                        .SetOptions(current | opts)
                        .map_err(|e| format!("SetOptions: {e}"))?;
                    if let Err(err) = dialog.Show(None) {
                        if err.code() == ERROR_CANCELLED {
                            return Ok(None);
                        }
                        return Err(format!("No se pudo abrir el selector: {err}"));
                    }
                    let item = dialog.GetResult().map_err(|e| format!("GetResult: {e}"))?;
                    let raw_path = item
                        .GetDisplayName(SIGDN_FILESYSPATH)
                        .map_err(|e| format!("GetDisplayName: {e}"))?;
                    let path_str = raw_path
                        .to_string()
                        .map_err(|e| format!("Ruta no UTF-16 válida: {e}"))?;
                    CoTaskMemFree(Some(raw_path.0.cast()));
                    Ok(Some(path_str))
                })();
                CoUninitialize();
                res
            }
        })
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| "El selector nativo cerró inesperadamente".to_string())?
}

#[cfg(not(windows))]
fn open_native_dialog(_: bool) -> Result<Option<String>, String> {
    Err("El selector nativo requiere Windows".into())
}

#[tauri::command]
pub fn pick_file() -> Result<Option<String>, String> {
    let Some(path) = open_native_dialog(false)? else {
        return Ok(None);
    };
    let validated = validate_send_file(&path)?;
    Ok(Some(validated.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn pick_folder() -> Result<Option<String>, String> {
    let Some(path) = open_native_dialog(true)? else {
        return Ok(None);
    };
    let validated = validate_receive_dir(&path)?;
    Ok(Some(validated.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn start_p2p_host(
    state: tauri::State<ViewerProcess>,
    storage: tauri::State<crate::storage::LocalStorage>,
    codec: String,
    device_id: String,
    rendezvous_url: String,
    otp: String,
    allow_input: bool,
    allow_clipboard: bool,
    allow_files: Option<bool>,
    allow_audio: Option<bool>,
    receive_dir: Option<String>,
    monitor: Option<u32>,
    relay: bool,
) -> Result<(), String> {
    let codec = validate_p2p_codec(&codec)?;
    let monitor = validate_monitor(monitor)?.unwrap_or(1);
    let id = codedesk_domain::DeviceId::parse(&device_id).map_err(|e| e.to_string())?;
    let url = validate_rendezvous_url(&rendezvous_url)?;
    let otp = validate_otp(&otp)?;
    let allow_files = allow_files.unwrap_or(false);
    let allow_audio = allow_audio.unwrap_or(false);
    let rx_dir = validate_file_destination(allow_files, receive_dir.as_deref())?;
    let mut slot = state.p2p.lock().map_err(|_| "Estado P2P no disponible")?;
    if let Some(prev) = slot.as_mut() {
        if prev.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            return Err("Detén el proceso P2P activo antes de iniciar otro".into());
        }
        prev.stop();
    }
    let otp_path = write_temp_secret("host-otp", &otp)?;
    let monitor_str = monitor.to_string();
    let mut command = Command::new(sibling_viewer_exe()?);
    command.args([
        "--host",
        "--monitor",
        &monitor_str,
        "--codec",
        codec,
        "--device-id",
        id.as_str(),
        "--rendezvous",
        &url,
        "--otp-file",
        &otp_path.to_string_lossy(),
    ]);
    if let Some(key_path) = &state.key_file {
        command.arg("--key-file").arg(key_path);
    }
    if allow_input {
        command.arg("--allow-input");
    }
    if allow_clipboard {
        command.arg("--allow-clipboard");
    }
    if allow_files {
        command.arg("--allow-files");
        if let Some(dir) = &rx_dir {
            command.arg("--receive-dir").arg(dir);
        }
    }
    if allow_audio {
        command.arg("--allow-audio");
    }
    if relay {
        command.arg("--relay");
    }
    let managed = spawn_managed_p2p(
        command,
        vec![otp_path],
        "host",
        Some(otp),
        Arc::clone(&state.windows_notifications),
        None,
    )?;
    *slot = Some(managed);
    storage.append_audit_best_effort(
        "p2p_host_start",
        Some(id.as_str()),
        &format!(
            "codec={codec} relay={relay} input={allow_input} clipboard={allow_clipboard} files={allow_files} audio={allow_audio}"
        ),
    );
    Ok(())
}

#[tauri::command]
pub fn connect_p2p_peer(
    state: tauri::State<ViewerProcess>,
    storage: tauri::State<crate::storage::LocalStorage>,
    codec: String,
    remote_id: String,
    rendezvous_url: String,
    otp: String,
    request_input: bool,
    request_clipboard: bool,
    request_files: Option<bool>,
    request_audio: Option<bool>,
    send_file: Option<String>,
    relay: bool,
) -> Result<(), String> {
    let codec = validate_p2p_codec(&codec)?;
    let id = codedesk_domain::DeviceId::parse(&remote_id).map_err(|e| e.to_string())?;
    let url = validate_rendezvous_url(&rendezvous_url)?;
    let otp = validate_otp(&otp)?;
    let request_files = request_files.unwrap_or(false);
    let request_audio = request_audio.unwrap_or(false);
    let tx_file = match send_file.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(raw) if request_files => Some(validate_send_file(raw)?),
        Some(_) => return Err("Activa el permiso de archivos para enviar un archivo".into()),
        None => None,
    };
    let mut slot = state.p2p.lock().map_err(|_| "Estado P2P no disponible")?;
    if let Some(prev) = slot.as_mut() {
        if prev.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            return Err("Detén el proceso P2P activo antes de iniciar otro".into());
        }
        prev.stop();
    }
    let otp_path = write_temp_secret("viewer-otp", &otp)?;
    let mut command = Command::new(sibling_viewer_exe()?);
    command.args([
        "--connect-id",
        id.as_str(),
        "--rendezvous",
        &url,
        "--codec",
        codec,
        "--otp-file",
        &otp_path.to_string_lossy(),
    ]);
    if let Some(key_path) = &state.key_file {
        command.arg("--key-file").arg(key_path);
    }
    if request_input {
        command.arg("--request-input");
    }
    if request_clipboard {
        command.arg("--request-clipboard");
    }
    if request_files {
        command.arg("--request-files");
        if let Some(file) = &tx_file {
            command.arg("--send-file").arg(file);
        }
    }
    if request_audio {
        command.arg("--request-audio");
    }
    if relay {
        command.arg("--relay");
    }
    if let Ok(db) = storage.0.lock() {
        if let Ok(Some(alias)) = db.get_setting("alias") {
            let clean: String = alias.trim().chars().filter(|c| !c.is_control()).collect();
            if !clean.is_empty() && clean.len() <= 64 {
                command.args(["--peer-name", &clean]);
            }
        }
        if let Ok(Some(local_id)) = db.get_setting("local_device_id")
            && let Ok(parsed) = codedesk_domain::DeviceId::parse(&local_id)
        {
            command.args(["--peer-id", parsed.as_str()]);
        }
    }
    let managed = spawn_managed_p2p(
        command,
        vec![otp_path],
        "viewer",
        None,
        Arc::clone(&state.windows_notifications),
        tx_file
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned()),
    )?;
    *slot = Some(managed);
    storage.append_audit_best_effort(
        "p2p_connect_start",
        Some(id.as_str()),
        &format!(
            "codec={codec} relay={relay} input={request_input} clipboard={request_clipboard} files={request_files} audio={request_audio}"
        ),
    );
    Ok(())
}

#[tauri::command]
pub fn get_p2p_status(
    state: tauri::State<ViewerProcess>,
    storage: tauri::State<crate::storage::LocalStorage>,
) -> Result<P2pStatusDto, String> {
    let mut slot = state.p2p.lock().map_err(|_| "Estado P2P no disponible")?;
    let Some(entry) = slot.as_mut() else {
        return Ok(P2pStatusDto {
            phase: "stopped".into(),
            ..Default::default()
        });
    };
    match entry.child.try_wait().map_err(|e| e.to_string())? {
        None => {
            let (phase, peer_id, peer_permissions, peer_meta, audit_events) = {
                let mut lifecycle = entry
                    .lifecycle
                    .lock()
                    .map_err(|_| "Estado P2P no disponible")?;
                let phase = lifecycle
                    .phase(
                        entry.role.as_deref() == Some("host"),
                        std::time::Instant::now(),
                    )
                    .to_owned();
                (
                    phase,
                    lifecycle.peer_id.clone(),
                    lifecycle.peer_permissions.clone(),
                    lifecycle.peer_meta.clone(),
                    lifecycle.take_audit_events(),
                )
            };
            flush_host_audit(&storage, entry.role.as_deref(), audit_events);
            let meta = peer_meta.unwrap_or_default();
            Ok(P2pStatusDto {
                running: true,
                exit_code: None,
                last_error: (phase == "unavailable")
                    .then(|| "No se puede confirmar el registro. Reintentando…".into()),
                role: entry.role.clone(),
                receiving: phase == "waiting",
                phase,
                host_otp: entry.host_otp.clone(),
                peer_id,
                peer_permissions,
                remote_ip: meta.remote_ip,
                path_kind: meta.path_kind,
                peer_name: meta.peer_name,
                peer_os: meta.peer_os,
                peer_device_id: meta.peer_device_id,
                transfer: entry.lifecycle.lock().ok().and_then(|l| l.transfer.clone()),
            })
        }
        Some(status) => {
            // Drain final stderr events before interpreting process exit. Exit success
            // alone must never be mistaken for receiver confirmation.
            if let Some(reader) = entry.stderr_thread.take() {
                let _ = reader.join();
            }
            entry.cleanup_temp_files();
            let role = entry.role.clone();
            let audit_events = entry
                .lifecycle
                .lock()
                .ok()
                .map(|mut l| l.take_audit_events())
                .unwrap_or_default();
            flush_host_audit(&storage, role.as_deref(), audit_events);
            let exit_code = status.code();
            let transfer = entry.lifecycle.lock().ok().and_then(|mut l| {
                l.finish_transfer();
                l.transfer.clone()
            });
            let cancelled = transfer.as_ref().is_some_and(|t| t.phase == "cancelled");
            let last_error = if status.success() || cancelled {
                None
            } else {
                entry.last_error.lock().ok().and_then(|g| g.clone())
            };
            if !entry.exit_reported {
                entry.exit_reported = true;
                storage.append_audit_best_effort(
                    "p2p_exit",
                    None,
                    &format!(
                        "role={} code={}",
                        role.as_deref().unwrap_or("unknown"),
                        exit_code
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "signal".into())
                    ),
                );
            }
            Ok(P2pStatusDto {
                running: false,
                exit_code,
                last_error,
                role,
                phase: if status.success() || cancelled {
                    "stopped"
                } else {
                    "error"
                }
                .into(),
                receiving: false,
                host_otp: None,
                peer_id: None,
                peer_permissions: None,
                remote_ip: None,
                path_kind: None,
                peer_name: None,
                peer_os: None,
                peer_device_id: None,
                transfer,
            })
        }
    }
}

#[tauri::command]
pub fn set_windows_notifications(state: tauri::State<ViewerProcess>, enabled: bool) {
    state
        .windows_notifications
        .store(enabled, Ordering::Release);
}

#[tauri::command]
pub fn notify_windows(
    state: tauri::State<ViewerProcess>,
    title: String,
    body: String,
    warning: Option<bool>,
) {
    if !state.windows_notifications.load(Ordering::Acquire) {
        return;
    }
    crate::notifications::show_windows_notification(&title, &body, warning.unwrap_or(false));
}

#[tauri::command]
pub fn stop_p2p_processes(
    state: tauri::State<ViewerProcess>,
    storage: tauri::State<crate::storage::LocalStorage>,
) -> Result<(), String> {
    let mut slot = state.p2p.lock().map_err(|_| "Estado P2P no disponible")?;
    let stopped = if let Some(entry) = slot.as_mut() {
        if let Ok(mut lifecycle) = entry.lifecycle.lock() {
            lifecycle.cancel_transfer();
        }
        entry.stop();
        true
    } else {
        false
    };
    // Retain terminal file results for the Files page, including cancellation.
    // Other sessions keep the existing stopped/no-process lifecycle.
    if slot
        .as_ref()
        .is_some_and(|entry| entry.lifecycle.lock().is_ok_and(|l| l.transfer.is_none()))
    {
        *slot = None;
    }
    if stopped {
        storage.append_audit_best_effort("p2p_stop", None, "Proceso P2P detenido por usuario");
    }
    Ok(())
}

/// Cierra todos los procesos viewer antes de instalar una actualización.
#[tauri::command]
pub fn stop_all_for_update(state: tauri::State<ViewerProcess>) -> Result<(), String> {
    for slot in [&state.local, &state.p2p] {
        let entry = slot.lock().map_err(|_| "Estado no disponible")?.take();
        if let Some(mut entry) = entry {
            entry.stop();
        }
    }
    Ok(())
}

impl Drop for ViewerProcess {
    fn drop(&mut self) {
        if let Some(mut entry) = self
            .local
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            entry.stop();
        }
        if let Some(mut entry) = self.p2p.get_mut().unwrap_or_else(|p| p.into_inner()).take() {
            entry.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codec_selection_never_accepts_arbitrary_arguments() {
        assert_eq!(validate_codec(None).unwrap(), "raw");
        assert_eq!(validate_codec(Some("h264")).unwrap(), "h264");
        assert_eq!(validate_codec(Some("h264-hw")).unwrap(), "h264-hw");
        for value in ["--monitor 1", "h264 --hidden", "../other.exe", "hardware"] {
            assert!(validate_codec(Some(value)).is_err());
        }
        assert!(validate_p2p_codec("raw").is_err());
        assert_eq!(validate_p2p_codec("h264-hw").unwrap(), "h264-hw");
    }
    #[test]
    fn validates_p2p_otp_and_rendezvous_url() {
        assert_eq!(validate_otp("abcd-2345").unwrap(), "ABCD2345");
        assert!(validate_otp("12").is_err());
        assert!(validate_otp("bad otp;calc").is_err());
        assert_eq!(
            validate_rendezvous_url("http://127.0.0.1:21116/").unwrap(),
            "http://127.0.0.1:21116"
        );
        assert_eq!(
            validate_rendezvous_url("https://codedesk.example.com/").unwrap(),
            "https://codedesk.example.com"
        );
        assert!(validate_rendezvous_url("http://user:pass@host:21116").is_err());
        assert!(validate_rendezvous_url("file:///etc/passwd").is_err());
    }
    #[test]
    fn validates_receive_dir_and_send_file_paths() {
        assert!(validate_file_destination(true, None).is_err());
        assert!(validate_file_destination(true, Some("  ")).is_err());
        assert!(validate_file_destination(false, None).unwrap().is_none());
        let dir = std::env::temp_dir().join(format!(
            "codedesk-lv-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ok.bin");
        std::fs::write(&file, b"abc").unwrap();

        assert!(validate_receive_dir(&dir.to_string_lossy()).is_ok());
        assert!(
            validate_file_destination(true, Some(&dir.to_string_lossy()))
                .unwrap()
                .is_some()
        );
        assert!(validate_file_destination(true, Some(&file.to_string_lossy())).is_err());
        assert!(validate_receive_dir(&file.to_string_lossy()).is_err());
        assert!(validate_receive_dir("").is_err());
        assert!(validate_send_file(&file.to_string_lossy()).is_ok());
        assert!(validate_send_file(&dir.to_string_lossy()).is_err());
        assert!(validate_send_file("").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn parses_monitors_and_validates_bounds() {
        let parsed = parse_monitors_output(
            "1: \\\\.\\DISPLAY1 (1920×1080)\n2: Monitor Externo (1280x720)\n0: Bad (800x600)\nbad line\n3: Zero (0x720)\n",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].index, 1);
        assert_eq!(parsed[0].width, 1920);
        assert_eq!(parsed[1].index, 2);
        assert_eq!(parsed[1].name, "Monitor Externo");
        assert!(validate_monitor(Some(1)).is_ok());
        assert!(validate_monitor(Some(0)).is_err());
        assert!(validate_monitor(Some(99)).is_err());
    }
    #[test]
    fn sanitizes_stderr_lines_and_redacts_otp() {
        assert_eq!(sanitize_stderr_line("   "), None);
        assert_eq!(
            sanitize_stderr_line("Contraseña temporal (OTP): ABCD2345"),
            None
        );
        assert_eq!(
            sanitize_stderr_line("  No se pudo contactar rendezvous\r\n"),
            Some("No se pudo contactar rendezvous".into())
        );
        let long = "x".repeat(400);
        assert_eq!(sanitize_stderr_line(&long).unwrap().len(), 240);
    }
}
