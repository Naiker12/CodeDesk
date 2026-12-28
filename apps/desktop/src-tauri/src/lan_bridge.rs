// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Embedded opt-in LAN rendezvous server and UDP discovery responder for
//! Ethernet PC <-> Wi-Fi phone (same router) scenarios, plus LocalSubnet firewall helper.
//!
//! Security invariants:
//! - Off by default; starts only on explicit user action.
//! - Binds only to `0.0.0.0` or a detected RFC1918 / loopback IPv4 address.
//! - Discovery replies expose ONLY `{v, name, id, url, relay}` — never OTPs, keys, or tickets.
//! - Discovery ignores probes from non-private/non-loopback IPs and rate-limits per sender IP.
//! - Firewall rules are strictly scoped to `-RemoteAddress LocalSubnet` via Windows UAC.

use codedesk_rendezvous::{DEFAULT_TTL, Registry, serve_listener};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub const DEFAULT_RENDEZVOUS_PORT: u16 = 21116;
pub const DISCOVERY_PORT: u16 = 21117;
const DISCOVER_PROBE: &[u8] = b"CODEDESK_DISCOVER_V1";
const MIN_DISCOVER_GAP: Duration = Duration::from_millis(400);
const MAX_DISCOVER_PEERS: usize = 256;

const RULE_TCP: &str = "CodeDesk LAN Rendezvous";
const RULE_DISCOVERY: &str = "CodeDesk LAN Descubrimiento";
const RULE_VIEWER: &str = "CodeDesk LAN P2P Viewer";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanAdapterDto {
    pub alias: String,
    pub description: String,
    /// `ethernet`, `wifi`, `virtual`, or `other`.
    pub kind: String,
    pub ip: String,
    /// `private`, `public`, `domain`, or `unknown`.
    pub profile: String,
    pub has_gateway: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanInfoDto {
    pub running: bool,
    pub bind_ip: Option<String>,
    pub port: u16,
    pub discovery_port: u16,
    pub url: Option<String>,
    pub local_host_url: Option<String>,
    pub discovery_running: bool,
    pub last_error: Option<String>,
    pub adapters: Vec<LanAdapterDto>,
    pub firewall_ready: bool,
    pub firewall_command: String,
    pub has_public_adapter: bool,
    pub platform_supports_firewall: bool,
}

#[derive(Clone, Default)]
struct LanMeta {
    alias: String,
    device_id: String,
    relay: bool,
}

struct RunningLan {
    bind_ip: String,
    advertised_ip: String,
    port: u16,
    discovery_running: bool,
    stop_tx: watch::Sender<bool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl RunningLan {
    fn stop(&mut self) {
        let _ = self.stop_tx.send(true);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

const PROBE_CACHE_TTL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanUrlsDto {
    pub running: bool,
    pub url: Option<String>,
    pub local_host_url: Option<String>,
}

struct ProbeCache {
    fetched_at: Instant,
    adapters: Vec<LanAdapterDto>,
    firewall_ready: bool,
}

struct LanStateInner {
    db_path: PathBuf,
    running: Mutex<Option<RunningLan>>,
    meta: Arc<Mutex<LanMeta>>,
    last_error: Arc<Mutex<Option<String>>>,
    probe_cache: Mutex<Option<ProbeCache>>,
}

impl Drop for LanStateInner {
    fn drop(&mut self) {
        if let Some(mut r) = self
            .running
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            r.stop();
        }
    }
}

pub struct LanState {
    inner: Arc<LanStateInner>,
}

impl LanState {
    pub fn new(db_path: PathBuf) -> Self {
        Self {
            inner: Arc::new(LanStateInner {
                db_path,
                running: Mutex::new(None),
                meta: Arc::new(Mutex::new(LanMeta::default())),
                last_error: Arc::new(Mutex::new(None)),
                probe_cache: Mutex::new(None),
            }),
        }
    }
}

fn is_allowed_bind_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_unspecified() || ip.is_loopback() || ip.is_private()
}

fn is_private_or_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

fn validate_port(port: u16) -> Result<u16, String> {
    if port < 1024 {
        return Err("Usa un puerto entre 1024 y 65535.".into());
    }
    Ok(port)
}

fn sanitize_label(raw: &str, max_len: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

fn classify_adapter(alias: &str, desc: &str) -> String {
    let hay = format!(
        "{} {}",
        alias.to_ascii_lowercase(),
        desc.to_ascii_lowercase()
    );
    if hay.contains("vethernet")
        || hay.contains("wsl")
        || hay.contains("hyper-v")
        || hay.contains("docker")
        || hay.contains("virtualbox")
        || hay.contains("vmware")
        || hay.contains("loopback")
    {
        return "virtual".into();
    }
    if hay.contains("wi-fi")
        || hay.contains("wifi")
        || hay.contains("wireless")
        || hay.contains("wlan")
        || hay.contains("802.11")
    {
        return "wifi".into();
    }
    if hay.contains("ethernet")
        || hay.contains("realtek")
        || hay.contains("intel(r)")
        || hay.contains("gigabit")
        || hay.contains("lan")
    {
        return "ethernet".into();
    }
    "other".into()
}

fn pick_primary_ip(adapters: &[LanAdapterDto]) -> Option<String> {
    adapters
        .iter()
        .find(|a| a.has_gateway && (a.kind == "ethernet" || a.kind == "wifi"))
        .or_else(|| adapters.iter().find(|a| a.has_gateway))
        .or_else(|| {
            adapters
                .iter()
                .find(|a| a.kind == "ethernet" || a.kind == "wifi")
        })
        .or_else(|| adapters.first())
        .map(|a| a.ip.clone())
}

fn best_reply_ip(peer: IpAddr, adapters: &[LanAdapterDto], fallback: &str) -> String {
    if let IpAddr::V4(peer_v4) = peer {
        let p = peer_v4.octets();
        // Prefer an adapter sharing the same /24 subnet as the phone (e.g. Ethernet 192.168.1.x).
        if let Some(same24) = adapters.iter().find(|a| {
            a.ip.parse::<Ipv4Addr>()
                .is_ok_and(|ip| ip.octets()[..3] == p[..3])
        }) {
            return same24.ip.clone();
        }
        // Fallback to same /16 if VLAN/routed private subnet.
        if let Some(same16) = adapters.iter().find(|a| {
            a.ip.parse::<Ipv4Addr>()
                .is_ok_and(|ip| ip.octets()[..2] == p[..2])
        }) {
            return same16.ip.clone();
        }
    }
    fallback.to_owned()
}

#[cfg(windows)]
fn parse_windows_probe(stdout: &str) -> (Vec<LanAdapterDto>, bool) {
    #[derive(Deserialize)]
    struct RawAdapter {
        alias: Option<String>,
        desc: Option<String>,
        ip: Option<String>,
        profile: Option<String>,
        gw: Option<bool>,
    }
    #[derive(Deserialize)]
    struct RawProbe {
        adapters: Option<Vec<RawAdapter>>,
        fw: Option<bool>,
    }
    let Ok(parsed) = serde_json::from_str::<RawProbe>(stdout.trim()) else {
        return (Vec::new(), false);
    };
    let mut adapters = Vec::new();
    for raw in parsed.adapters.unwrap_or_default() {
        let Some(ip_str) = raw.ip.as_deref() else {
            continue;
        };
        let Ok(v4) = ip_str.parse::<Ipv4Addr>() else {
            continue;
        };
        if v4.is_loopback() || v4.is_link_local() || !v4.is_private() {
            continue;
        }
        let alias = sanitize_label(raw.alias.as_deref().unwrap_or("Red"), 48);
        let description = sanitize_label(raw.desc.as_deref().unwrap_or(""), 96);
        let kind = classify_adapter(&alias, &description);
        let profile = match raw
            .profile
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "private" => "private",
            "public" => "public",
            "domainauthenticated" | "domain" => "domain",
            _ => "unknown",
        }
        .to_owned();
        adapters.push(LanAdapterDto {
            alias,
            description,
            kind,
            ip: v4.to_string(),
            profile,
            has_gateway: raw.gw.unwrap_or(false),
        });
    }
    adapters.sort_by_key(|a| {
        let kind_rank = match a.kind.as_str() {
            "ethernet" => 0,
            "wifi" => 1,
            "other" => 2,
            _ => 3,
        };
        (!a.has_gateway, kind_rank, a.alias.clone())
    });
    (adapters, parsed.fw.unwrap_or(false))
}

#[cfg(windows)]
fn detect_adapters_and_firewall() -> (Vec<LanAdapterDto>, bool) {
    let script = format!(
        "$a=@(Get-NetIPConfiguration | Where-Object {{$_.IPv4Address}} | ForEach-Object {{[PSCustomObject]@{{alias=$_.InterfaceAlias;desc=$_.InterfaceDescription;ip=($_.IPv4Address | Select-Object -First 1).IPAddress;profile=$(if($_.NetProfile){{$_.NetProfile.NetworkCategory.ToString()}}else{{'Unknown'}});gw=[bool]$_.IPv4DefaultGateway}}}});\
$names=@('{RULE_TCP}','{RULE_DISCOVERY}','{RULE_VIEWER}');\
$ok=(@(Get-NetFirewallRule -DisplayName $names -ErrorAction SilentlyContinue | Where-Object {{$_.Enabled -eq 'True' -and $_.Action -eq 'Allow'}}).Count -ge 3);\
[PSCustomObject]@{{adapters=$a;fw=$ok}} | ConvertTo-Json -Depth 4 -Compress"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    crate::local_viewer::hide_console(&mut cmd);
    let Ok(output) = cmd.output() else {
        return (Vec::new(), false);
    };
    if !output.status.success() {
        return (Vec::new(), false);
    }
    parse_windows_probe(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(windows))]
fn detect_adapters_and_firewall() -> (Vec<LanAdapterDto>, bool) {
    let mut adapters = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("192.0.2.1:80").is_ok()
        && let Ok(SocketAddr::V4(local)) = sock.local_addr()
        && local.ip().is_private()
    {
        adapters.push(LanAdapterDto {
            alias: "LAN".into(),
            description: "Interfaz principal".into(),
            kind: "ethernet".into(),
            ip: local.ip().to_string(),
            profile: "private".into(),
            has_gateway: true,
        });
    }
    (adapters, true)
}

fn escape_ps_single_quoted(value: &str) -> Result<String, String> {
    if value.chars().any(char::is_control) {
        return Err("La ruta del ejecutable contiene caracteres inválidos.".into());
    }
    Ok(value.replace('\'', "''"))
}

fn build_firewall_script(port: u16, viewer_exe: &std::path::Path) -> Result<String, String> {
    let port = validate_port(port)?;
    let exe_str = escape_ps_single_quoted(&viewer_exe.to_string_lossy())?;
    Ok(format!(
        "$ErrorActionPreference='Stop';\
Remove-NetFirewallRule -DisplayName '{RULE_TCP}','{RULE_DISCOVERY}','{RULE_VIEWER}' -ErrorAction SilentlyContinue;\
New-NetFirewallRule -DisplayName '{RULE_TCP}' -Direction Inbound -Action Allow -Protocol TCP -LocalPort {port} -RemoteAddress LocalSubnet -Profile Any | Out-Null;\
New-NetFirewallRule -DisplayName '{RULE_DISCOVERY}' -Direction Inbound -Action Allow -Protocol UDP -LocalPort {DISCOVERY_PORT} -RemoteAddress LocalSubnet -Profile Any | Out-Null;\
New-NetFirewallRule -DisplayName '{RULE_VIEWER}' -Direction Inbound -Action Allow -Protocol UDP -Program '{exe_str}' -RemoteAddress LocalSubnet -Profile Any | Out-Null;"
    ))
}

#[cfg(windows)]
fn encode_utf16le_base64(input: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(input.len() * 2);
    for unit in input.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3f] as char);
        out.push(TABLE[(triple >> 12) & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

fn current_firewall_command(port: u16) -> String {
    match crate::local_viewer::sibling_viewer_exe()
        .and_then(|exe| build_firewall_script(port, &exe))
    {
        Ok(script) => script.replace(';', ";\n"),
        Err(_) => format!(
            "New-NetFirewallRule -DisplayName '{RULE_TCP}' -Direction Inbound -Action Allow -Protocol TCP -LocalPort {port} -RemoteAddress LocalSubnet -Profile Any"
        ),
    }
}

fn cached_probe(inner: &LanStateInner, force_refresh: bool) -> (Vec<LanAdapterDto>, bool) {
    if !force_refresh
        && let Ok(guard) = inner.probe_cache.lock()
        && let Some(entry) = guard.as_ref()
        && entry.fetched_at.elapsed() < PROBE_CACHE_TTL
    {
        return (entry.adapters.clone(), entry.firewall_ready);
    }
    let (adapters, firewall_ready) = detect_adapters_and_firewall();
    if let Ok(mut guard) = inner.probe_cache.lock() {
        *guard = Some(ProbeCache {
            fetched_at: Instant::now(),
            adapters: adapters.clone(),
            firewall_ready,
        });
    }
    (adapters, firewall_ready)
}

fn invalidate_probe_cache(inner: &LanStateInner) {
    if let Ok(mut guard) = inner.probe_cache.lock() {
        *guard = None;
    }
}

fn current_urls(inner: &LanStateInner) -> LanUrlsDto {
    let guard = inner.running.lock().unwrap_or_else(|p| p.into_inner());
    match guard.as_ref() {
        Some(r) => {
            let local_host_ip = if r.bind_ip == "0.0.0.0" {
                "127.0.0.1"
            } else {
                r.bind_ip.as_str()
            };
            LanUrlsDto {
                running: true,
                url: Some(format!("http://{}:{}", r.advertised_ip, r.port)),
                local_host_url: Some(format!("http://{local_host_ip}:{}", r.port)),
            }
        }
        None => LanUrlsDto {
            running: false,
            url: None,
            local_host_url: None,
        },
    }
}

fn snapshot_info(inner: &LanStateInner, default_port: u16, force_refresh: bool) -> LanInfoDto {
    let (adapters, firewall_ready) = cached_probe(inner, force_refresh);
    let has_public_adapter = adapters
        .iter()
        .any(|a| a.has_gateway && a.profile == "public");
    let last_error = inner.last_error.lock().ok().and_then(|g| g.clone());
    let guard = inner.running.lock().unwrap_or_else(|p| p.into_inner());
    let (running, bind_ip, port, url, local_host_url, discovery_running) = match guard.as_ref() {
        Some(r) => {
            let local_host_ip = if r.bind_ip == "0.0.0.0" {
                "127.0.0.1"
            } else {
                r.bind_ip.as_str()
            };
            (
                true,
                Some(r.bind_ip.clone()),
                r.port,
                Some(format!("http://{}:{}", r.advertised_ip, r.port)),
                Some(format!("http://{local_host_ip}:{}", r.port)),
                r.discovery_running,
            )
        }
        None => (false, None, default_port, None, None, false),
    };
    LanInfoDto {
        running,
        bind_ip,
        port,
        discovery_port: DISCOVERY_PORT,
        url,
        local_host_url,
        discovery_running,
        last_error,
        adapters,
        firewall_ready,
        firewall_command: current_firewall_command(port),
        has_public_adapter,
        platform_supports_firewall: cfg!(windows),
    }
}

/// Fast in-memory check (never spawns PowerShell) for host startup.
#[tauri::command]
pub fn get_lan_urls(state: tauri::State<LanState>) -> LanUrlsDto {
    current_urls(&state.inner)
}

#[tauri::command]
pub async fn get_lan_info(
    state: tauri::State<'_, LanState>,
    refresh: Option<bool>,
) -> Result<LanInfoDto, String> {
    let inner = Arc::clone(&state.inner);
    let force_refresh = refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        snapshot_info(&inner, DEFAULT_RENDEZVOUS_PORT, force_refresh)
    })
    .await
    .map_err(|e| format!("No se pudo consultar la red local: {e}"))
}

#[tauri::command]
pub fn update_lan_meta(
    state: tauri::State<LanState>,
    alias: String,
    device_id: String,
    relay: bool,
) {
    if let Ok(mut meta) = state.inner.meta.lock() {
        let clean_alias = sanitize_label(&alias, 60);
        if !clean_alias.is_empty() {
            meta.alias = clean_alias;
        }
        if let Ok(parsed) = codedesk_domain::DeviceId::parse(&device_id) {
            meta.device_id = parsed.as_str().to_owned();
        }
        meta.relay = relay;
    }
}

fn start_lan_server_blocking(
    inner: &LanStateInner,
    bind_ip: String,
    port: Option<u16>,
    alias: Option<String>,
    device_id: Option<String>,
    relay: Option<bool>,
) -> Result<(LanInfoDto, String), String> {
    let port = validate_port(port.unwrap_or(DEFAULT_RENDEZVOUS_PORT))?;
    let (adapters, _) = cached_probe(inner, false);
    let trimmed_bind = bind_ip.trim();
    let parsed_bind: Ipv4Addr = trimmed_bind
        .parse()
        .map_err(|_| "Dirección IP de escucha inválida.".to_string())?;
    if !is_allowed_bind_ipv4(parsed_bind) {
        return Err("Solo se permite escuchar en una IP privada LAN o 0.0.0.0.".into());
    }
    if !parsed_bind.is_unspecified()
        && !parsed_bind.is_loopback()
        && !adapters.iter().any(|a| a.ip == trimmed_bind)
    {
        return Err("La IP seleccionada no pertenece a una interfaz activa de este PC.".into());
    }
    let advertised_ip = if parsed_bind.is_unspecified() {
        pick_primary_ip(&adapters).unwrap_or_else(|| "127.0.0.1".into())
    } else {
        trimmed_bind.to_owned()
    };

    if let Ok(mut meta) = inner.meta.lock() {
        if let Some(a) = alias.as_deref() {
            let clean = sanitize_label(a, 60);
            if !clean.is_empty() {
                meta.alias = clean;
            }
        }
        if let Some(id) = device_id.as_deref()
            && let Ok(parsed) = codedesk_domain::DeviceId::parse(id)
        {
            meta.device_id = parsed.as_str().to_owned();
        }
        if let Some(r) = relay {
            meta.relay = r;
        }
    }

    // Stop any previous embedded LAN server cleanly before re-binding.
    {
        let mut guard = inner
            .running
            .lock()
            .map_err(|_| "Estado LAN no disponible")?;
        if let Some(mut prev) = guard.take() {
            prev.stop();
        }
    }
    if let Ok(mut err) = inner.last_error.lock() {
        *err = None;
    }

    let registry = Arc::new(
        Registry::persistent(DEFAULT_TTL, &inner.db_path)
            .map_err(|e| format!("No se pudo abrir el registro LAN: {e}"))?,
    );
    let tcp_addr = SocketAddr::new(IpAddr::V4(parsed_bind), port);
    let std_tcp = std::net::TcpListener::bind(tcp_addr).map_err(|e| {
        format!(
            "No se pudo abrir el puerto TCP {port} en {parsed_bind} ({e}). Si ya tienes codedesk-rendezvous abierto, ciérralo primero."
        )
    })?;
    std_tcp
        .set_nonblocking(true)
        .map_err(|e| format!("No se pudo configurar el socket TCP: {e}"))?;

    let discovery_socket = match std::net::UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) {
        Ok(sock) => {
            let _ = sock.set_broadcast(true);
            let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
            Some(sock)
        }
        Err(_) => None,
    };
    let discovery_running = discovery_socket.is_some();

    let (stop_tx, stop_rx) = watch::channel(false);
    let meta = Arc::clone(&inner.meta);
    let last_error = Arc::clone(&inner.last_error);
    let adv_for_thread = advertised_ip.clone();
    let adapters_for_thread = adapters.clone();

    let worker = std::thread::Builder::new()
        .name("codedesk-lan-bridge".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    if let Ok(mut g) = last_error.lock() {
                        *g = Some(format!("No se pudo iniciar runtime LAN: {e}"));
                    }
                    return;
                }
            };

            let discovery_handle = discovery_socket.map(|sock| {
                let rx = stop_rx.clone();
                let meta_udp = Arc::clone(&meta);
                let fallback_ip = adv_for_thread.clone();
                let known_adapters = adapters_for_thread.clone();
                std::thread::Builder::new()
                    .name("codedesk-lan-discovery".into())
                    .spawn(move || {
                        let mut buf = [0u8; 64];
                        let mut seen: HashMap<IpAddr, Instant> = HashMap::new();
                        while !*rx.borrow() {
                            let Ok((n, peer)) = sock.recv_from(&mut buf) else {
                                continue;
                            };
                            if !is_private_or_loopback(peer.ip()) {
                                continue;
                            }
                            if &buf[..n] != DISCOVER_PROBE {
                                continue;
                            }
                            let now = Instant::now();
                            if seen.get(&peer.ip()).is_some_and(|prev| {
                                now.saturating_duration_since(*prev) < MIN_DISCOVER_GAP
                            }) {
                                continue;
                            }
                            if seen.len() >= MAX_DISCOVER_PEERS {
                                seen.retain(|_, t| now.saturating_duration_since(*t) < Duration::from_secs(10));
                            }
                            seen.insert(peer.ip(), now);
                            let (alias, device_id, relay) = meta_udp
                                .lock()
                                .map(|m| (m.alias.clone(), m.device_id.clone(), m.relay))
                                .unwrap_or_default();
                            let reply_ip = best_reply_ip(peer.ip(), &known_adapters, &fallback_ip);
                            let payload = serde_json::json!({
                                "v": 1,
                                "name": if alias.is_empty() { "CodeDesk PC" } else { alias.as_str() },
                                "id": device_id,
                                "url": format!("http://{reply_ip}:{port}"),
                                "relay": relay,
                            })
                            .to_string();
                            let _ = sock.send_to(payload.as_bytes(), peer);
                        }
                    })
                    .ok()
            });

            rt.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(std_tcp) else {
                    if let Ok(mut g) = last_error.lock() {
                        *g = Some("No se pudo registrar el socket TCP en Tokio.".into());
                    }
                    return;
                };
                let mut rx = stop_rx;
                tokio::select! {
                    res = serve_listener(listener, registry) => {
                        if let Err(err) = res && let Ok(mut g) = last_error.lock() {
                            *g = Some(err);
                        }
                    }
                    _ = rx.changed() => {}
                }
            });

            if let Some(Some(handle)) = discovery_handle {
                let _ = handle.join();
            }
        })
        .map_err(|e| format!("No se pudo crear hilo del servidor LAN: {e}"))?;

    {
        let mut guard = inner
            .running
            .lock()
            .map_err(|_| "Estado LAN no disponible")?;
        *guard = Some(RunningLan {
            bind_ip: parsed_bind.to_string(),
            advertised_ip: advertised_ip.clone(),
            port,
            discovery_running,
            stop_tx,
            worker: Some(worker),
        });
    }
    let audit = format!(
        "bind={parsed_bind}:{port} advertised={advertised_ip} discovery={discovery_running}"
    );
    Ok((snapshot_info(inner, port, false), audit))
}

#[tauri::command]
pub async fn start_lan_server(
    state: tauri::State<'_, LanState>,
    storage: tauri::State<'_, crate::storage::LocalStorage>,
    bind_ip: String,
    port: Option<u16>,
    alias: Option<String>,
    device_id: Option<String>,
    relay: Option<bool>,
) -> Result<LanInfoDto, String> {
    let inner = Arc::clone(&state.inner);
    let (info, audit) = tauri::async_runtime::spawn_blocking(move || {
        start_lan_server_blocking(&inner, bind_ip, port, alias, device_id, relay)
    })
    .await
    .map_err(|e| format!("No se pudo iniciar el servidor LAN: {e}"))??;
    storage.append_audit_best_effort("lan_server_start", None, &audit);
    Ok(info)
}

#[tauri::command]
pub async fn stop_lan_server(
    state: tauri::State<'_, LanState>,
    storage: tauri::State<'_, crate::storage::LocalStorage>,
) -> Result<LanInfoDto, String> {
    let inner = Arc::clone(&state.inner);
    let (info, stopped) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let stopped = {
            let mut guard = inner
                .running
                .lock()
                .map_err(|_| "Estado LAN no disponible")?;
            if let Some(mut running) = guard.take() {
                running.stop();
                true
            } else {
                false
            }
        };
        Ok((
            snapshot_info(&inner, DEFAULT_RENDEZVOUS_PORT, false),
            stopped,
        ))
    })
    .await
    .map_err(|e| format!("No se pudo detener el servidor LAN: {e}"))??;
    if stopped {
        storage.append_audit_best_effort("lan_server_stop", None, "Servidor LAN detenido");
    }
    Ok(info)
}

#[cfg(windows)]
#[tauri::command]
pub async fn allow_lan_firewall(
    state: tauri::State<'_, LanState>,
    storage: tauri::State<'_, crate::storage::LocalStorage>,
    port: Option<u16>,
) -> Result<LanInfoDto, String> {
    let port = validate_port(port.unwrap_or(DEFAULT_RENDEZVOUS_PORT))?;
    let inner = Arc::clone(&state.inner);
    let info = tauri::async_runtime::spawn_blocking(move || -> Result<LanInfoDto, String> {
        let viewer_exe = crate::local_viewer::sibling_viewer_exe()?;
        let script = build_firewall_script(port, &viewer_exe)?;
        let encoded = encode_utf16le_base64(&script);
        let wrapper = format!(
            "try {{ $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -ArgumentList @('-NoProfile','-NonInteractive','-EncodedCommand','{encoded}'); exit $p.ExitCode }} catch {{ exit 1223 }}"
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &wrapper]);
        crate::local_viewer::hide_console(&mut cmd);
        let status = cmd
            .status()
            .map_err(|e| format!("No se pudo abrir la solicitud de Firewall: {e}"))?;
        if !status.success() {
            return Err(if status.code() == Some(1223) {
                "Permiso UAC cancelado. Puedes ejecutar el comando manualmente si prefieres."
                    .into()
            } else {
                "Windows no pudo crear las reglas de Firewall para red local.".into()
            });
        }
        invalidate_probe_cache(&inner);
        Ok(snapshot_info(&inner, port, true))
    })
    .await
    .map_err(|e| format!("No se pudo configurar el Firewall: {e}"))??;
    storage.append_audit_best_effort(
        "lan_firewall_allow",
        None,
        &format!("Reglas LocalSubnet configuradas (TCP {port}, UDP {DISCOVERY_PORT}, viewer)"),
    );
    Ok(info)
}

#[cfg(not(windows))]
#[tauri::command]
pub async fn allow_lan_firewall(
    _state: tauri::State<'_, LanState>,
    _storage: tauri::State<'_, crate::storage::LocalStorage>,
    _port: Option<u16>,
) -> Result<LanInfoDto, String> {
    Err("La configuración automática de Firewall solo está disponible en Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_private_bind_addresses_and_ports() {
        assert!(is_allowed_bind_ipv4("0.0.0.0".parse().unwrap()));
        assert!(is_allowed_bind_ipv4("127.0.0.1".parse().unwrap()));
        assert!(is_allowed_bind_ipv4("192.168.1.212".parse().unwrap()));
        assert!(is_allowed_bind_ipv4("10.0.0.5".parse().unwrap()));
        assert!(is_allowed_bind_ipv4("172.16.0.1".parse().unwrap()));
        assert!(!is_allowed_bind_ipv4("8.8.8.8".parse().unwrap()));
        assert!(!is_allowed_bind_ipv4("169.254.1.2".parse().unwrap()));
        assert!(validate_port(80).is_err());
        assert!(validate_port(21116).is_ok());
    }

    #[test]
    fn classifies_and_picks_same_subnet_adapter() {
        let adapters = vec![
            LanAdapterDto {
                alias: "Ethernet".into(),
                description: "Realtek Gaming GbE".into(),
                kind: classify_adapter("Ethernet", "Realtek Gaming GbE"),
                ip: "192.168.1.212".into(),
                profile: "public".into(),
                has_gateway: true,
            },
            LanAdapterDto {
                alias: "Wi-Fi".into(),
                description: "Intel Wi-Fi 6".into(),
                kind: classify_adapter("Wi-Fi", "Intel Wi-Fi 6"),
                ip: "10.0.5.10".into(),
                profile: "private".into(),
                has_gateway: false,
            },
        ];
        assert_eq!(adapters[0].kind, "ethernet");
        assert_eq!(adapters[1].kind, "wifi");
        assert_eq!(
            best_reply_ip("192.168.1.50".parse().unwrap(), &adapters, "10.0.5.10"),
            "192.168.1.212"
        );
        assert_eq!(
            best_reply_ip("10.0.5.88".parse().unwrap(), &adapters, "192.168.1.212"),
            "10.0.5.10"
        );
    }

    #[test]
    fn builds_localsubnet_firewall_script_and_escapes_quotes() {
        let script = build_firewall_script(
            21116,
            std::path::Path::new(r"C:\Users\O'Connor\CodeDesk\codedesk-viewer.exe"),
        )
        .unwrap();
        assert!(script.contains("-RemoteAddress LocalSubnet"));
        assert!(script.contains("O''Connor"));
        assert!(script.contains("-LocalPort 21116"));
        assert!(script.contains("-LocalPort 21117"));
        assert!(build_firewall_script(443, std::path::Path::new("viewer.exe")).is_err());
    }

    #[test]
    fn urls_helper_and_probe_cache_work_without_spawning_powershell() {
        let state = LanState::new(std::env::temp_dir().join("codedesk-lan-cache-test.sqlite"));
        assert!(!current_urls(&state.inner).running);
        assert!(current_urls(&state.inner).url.is_none());
        let seeded = vec![LanAdapterDto {
            alias: "Ethernet".into(),
            description: "Test NIC".into(),
            kind: "ethernet".into(),
            ip: "192.168.1.212".into(),
            profile: "public".into(),
            has_gateway: true,
        }];
        {
            let mut cache = state.inner.probe_cache.lock().unwrap();
            *cache = Some(ProbeCache {
                fetched_at: Instant::now(),
                adapters: seeded.clone(),
                firewall_ready: true,
            });
        }
        let (adapters, fw) = cached_probe(&state.inner, false);
        assert_eq!(adapters, seeded);
        assert!(fw);
        invalidate_probe_cache(&state.inner);
        assert!(state.inner.probe_cache.lock().unwrap().is_none());
    }
}
