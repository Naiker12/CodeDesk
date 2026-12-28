// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodecMode {
    #[default]
    Raw,
    H264,
    H264Hardware,
}
#[derive(Debug)]
pub struct Options {
    pub agent_session_file: Option<PathBuf>,
    pub monitor: Option<usize>,
    pub list_monitors: bool,
    pub test_pattern: bool,
    pub verify_render: bool,
    pub duration_seconds: Option<u64>,
    pub accept_timeout_seconds: Option<u64>,
    pub test_consent: Option<bool>,
    pub report: Option<PathBuf>,
    pub help: bool,
    pub codec: CodecMode,
    pub bitrate_kbps: u32,
    pub fps: u32,
    pub pattern_size: (u32, u32),
    pub host: bool,
    pub connect: Option<String>,
    pub connect_file: Option<PathBuf>,
    pub connect_id: Option<String>,
    pub device_id: Option<String>,
    pub rendezvous: Option<String>,
    pub check_presence: Vec<String>,
    pub ticket_file: Option<PathBuf>,
    pub otp_file: Option<PathBuf>,
    pub key_file: Option<PathBuf>,
    pub relay: bool,
    pub allow_input: bool,
    pub allow_clipboard: bool,
    pub allow_files: bool,
    pub allow_audio: bool,
    pub receive_dir: Option<PathBuf>,
    pub request_input: bool,
    pub request_clipboard: bool,
    pub request_files: bool,
    pub request_audio: bool,
    pub send_file: Option<PathBuf>,
    pub measure_latency: bool,
    pub probe_interval_ms: u64,
    pub reconnect_attempts: Option<u32>,
    pub reconnect_grace_seconds: Option<u64>,
    pub no_toolbar: bool,
    pub peer_name: Option<String>,
    pub peer_id: Option<String>,
    pub peer_os: Option<String>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            agent_session_file: None,
            monitor: None,
            list_monitors: false,
            test_pattern: false,
            verify_render: false,
            duration_seconds: None,
            accept_timeout_seconds: None,
            test_consent: None,
            report: None,
            help: false,
            codec: CodecMode::Raw,
            bitrate_kbps: 8000,
            fps: 30,
            pattern_size: (640, 360),
            host: false,
            connect: None,
            connect_file: None,
            connect_id: None,
            device_id: None,
            rendezvous: None,
            check_presence: Vec::new(),
            ticket_file: None,
            otp_file: None,
            key_file: None,
            relay: false,
            allow_input: false,
            allow_clipboard: false,
            allow_files: false,
            allow_audio: false,
            receive_dir: None,
            request_input: false,
            request_clipboard: false,
            request_files: false,
            request_audio: false,
            send_file: None,
            measure_latency: false,
            probe_interval_ms: 250,
            reconnect_attempts: None,
            reconnect_grace_seconds: None,
            no_toolbar: false,
            peer_name: None,
            peer_id: None,
            peer_os: None,
        }
    }
}
impl Options {
    pub fn is_remote_viewer(&self) -> bool {
        self.connect.is_some() || self.connect_file.is_some() || self.connect_id.is_some()
    }
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--monitor" => {
                    let index = args
                        .next()
                        .ok_or("Falta el índice del monitor")?
                        .parse::<usize>()
                        .map_err(|_| "Índice de monitor inválido")?;
                    if index == 0 {
                        return Err("Los monitores se numeran desde 1".into());
                    }
                    options.monitor = Some(index);
                }
                "--duration-seconds" => {
                    let seconds = args
                        .next()
                        .ok_or("Falta la duración")?
                        .parse::<u64>()
                        .map_err(|_| "Duración inválida")?;
                    if seconds == 0 || seconds > 3600 {
                        return Err("La duración debe estar entre 1 y 3600 segundos".into());
                    }
                    options.duration_seconds = Some(seconds);
                }
                "--accept-timeout-seconds" => {
                    let seconds = args
                        .next()
                        .ok_or("Falta el tiempo de espera")?
                        .parse::<u64>()
                        .map_err(|_| "Tiempo de espera inválido")?;
                    if !(1..=86400).contains(&seconds) {
                        return Err("La espera debe estar entre 1 y 86400 segundos".into());
                    }
                    options.accept_timeout_seconds = Some(seconds);
                }
                "--report" => {
                    options.report = Some(args.next().ok_or("Falta la ruta del informe")?.into())
                }
                "--codec" => {
                    options.codec = match args.next().as_deref() {
                        Some("raw") => CodecMode::Raw,
                        Some("h264") => CodecMode::H264,
                        Some("h264-hw") => CodecMode::H264Hardware,
                        _ => return Err("El códec debe ser raw, h264 o h264-hw".into()),
                    }
                }
                "--fps" => {
                    options.fps = args
                        .next()
                        .ok_or("Faltan FPS")?
                        .parse()
                        .map_err(|_| "FPS inválidos")?
                }
                "--bitrate-kbps" => {
                    options.bitrate_kbps = args
                        .next()
                        .ok_or("Falta el bitrate")?
                        .parse()
                        .map_err(|_| "Bitrate inválido")?
                }
                "--pattern-size" => {
                    let size = args.next().ok_or("Falta la resolución WxH")?;
                    let (w, h) = size
                        .split_once('x')
                        .ok_or("Usa WxH, por ejemplo 1920x1080")?;
                    options.pattern_size = (
                        w.parse().map_err(|_| "Anchura inválida")?,
                        h.parse().map_err(|_| "Altura inválida")?,
                    );
                }
                "--connect" => {
                    options.connect = Some(args.next().ok_or("Falta el ticket iroh")?);
                }
                "--connect-file" => {
                    options.connect_file =
                        Some(args.next().ok_or("Falta la ruta del ticket")?.into());
                }
                "--connect-id" => {
                    let id = args.next().ok_or("Falta el ID de 9 dígitos")?;
                    let parsed =
                        codedesk_domain::DeviceId::parse(&id).map_err(|e| e.to_string())?;
                    options.connect_id = Some(parsed.as_str().to_owned());
                }
                "--device-id" => {
                    let id = args.next().ok_or("Falta el ID propio de 9 dígitos")?;
                    let parsed =
                        codedesk_domain::DeviceId::parse(&id).map_err(|e| e.to_string())?;
                    options.device_id = Some(parsed.as_str().to_owned());
                }
                "--rendezvous" => {
                    options.rendezvous = Some(args.next().ok_or("Falta la URL de rendezvous")?);
                }
                "--check-presence" => {
                    let list = args.next().ok_or("Faltan IDs para --check-presence")?;
                    for raw in list.split(',').filter(|s| !s.trim().is_empty()) {
                        let parsed =
                            codedesk_domain::DeviceId::parse(raw).map_err(|e| e.to_string())?;
                        options.check_presence.push(parsed.as_str().to_owned());
                    }
                    if options.check_presence.len() > 50 {
                        return Err("Máximo 50 IDs en --check-presence".into());
                    }
                }
                "--ticket-file" => {
                    options.ticket_file = Some(
                        args.next()
                            .ok_or("Falta la ruta para guardar el ticket")?
                            .into(),
                    );
                }
                "--otp-file" => {
                    options.otp_file =
                        Some(args.next().ok_or("Falta la ruta del archivo OTP")?.into());
                }
                "--key-file" => {
                    options.key_file = Some(
                        args.next()
                            .ok_or("Falta la ruta del almacén de clave DPAPI")?
                            .into(),
                    );
                }
                "--host" => options.host = true,
                "--test-consent" => {
                    options.test_consent = Some(match args.next().as_deref() {
                        Some("accept") => true,
                        Some("reject") => false,
                        _ => {
                            return Err(
                                "Usa --test-consent accept|reject solo con patrón sintético".into(),
                            );
                        }
                    })
                }
                "--relay" => options.relay = true,
                "--allow-input" => options.allow_input = true,
                "--allow-clipboard" => options.allow_clipboard = true,
                "--agent-session-file" => {
                    options.agent_session_file = Some(PathBuf::from(
                        args.next().ok_or("Falta ruta de estado del agente")?,
                    ))
                }
                "--allow-files" => options.allow_files = true,
                "--allow-audio" => options.allow_audio = true,
                "--receive-dir" => {
                    options.receive_dir = Some(
                        args.next()
                            .ok_or("Falta la carpeta destino de archivos")?
                            .into(),
                    );
                }
                "--request-input" => options.request_input = true,
                "--request-clipboard" => options.request_clipboard = true,
                "--request-files" => options.request_files = true,
                "--request-audio" => options.request_audio = true,
                "--send-file" => {
                    options.send_file = Some(
                        args.next()
                            .ok_or("Falta la ruta del archivo a enviar")?
                            .into(),
                    );
                }
                "--measure-latency" => options.measure_latency = true,
                "--no-toolbar" => options.no_toolbar = true,
                "--peer-name" => {
                    let raw = args.next().ok_or("Falta nombre para --peer-name")?;
                    let clean: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
                    if clean.len() > codedesk_protocol::MAX_PEER_NAME_BYTES {
                        return Err("El nombre --peer-name excede 64 bytes".into());
                    }
                    options.peer_name = (!clean.is_empty()).then_some(clean);
                }
                "--peer-id" => {
                    let raw = args.next().ok_or("Falta ID para --peer-id")?;
                    let parsed =
                        codedesk_domain::DeviceId::parse(&raw).map_err(|e| e.to_string())?;
                    options.peer_id = Some(parsed.as_str().to_owned());
                }
                "--peer-os" => {
                    let raw = args.next().ok_or("Falta etiqueta para --peer-os")?;
                    let clean: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
                    if clean.len() > codedesk_protocol::MAX_PEER_OS_BYTES {
                        return Err("La etiqueta --peer-os excede 48 bytes".into());
                    }
                    options.peer_os = (!clean.is_empty()).then_some(clean);
                }
                "--reconnect-attempts" => {
                    let count = args
                        .next()
                        .ok_or("Falta el número de reintentos")?
                        .parse::<u32>()
                        .map_err(|_| "Número de reintentos inválido")?;
                    if count > 20 {
                        return Err("Los reintentos deben estar entre 0 y 20".into());
                    }
                    options.reconnect_attempts = Some(count);
                }
                "--reconnect-grace-seconds" => {
                    let secs = args
                        .next()
                        .ok_or("Falta el tiempo de gracia de reconexión")?
                        .parse::<u64>()
                        .map_err(|_| "Tiempo de gracia inválido")?;
                    if secs > 600 {
                        return Err("El tiempo de gracia debe estar entre 0 y 600 segundos".into());
                    }
                    options.reconnect_grace_seconds = Some(secs);
                }
                "--probe-interval-ms" => {
                    let ms = args
                        .next()
                        .ok_or("Falta el intervalo en ms")?
                        .parse::<u64>()
                        .map_err(|_| "Intervalo de sondas inválido")?;
                    if !(50..=5000).contains(&ms) {
                        return Err("El intervalo de sondas debe estar entre 50 y 5000 ms".into());
                    }
                    options.probe_interval_ms = ms;
                }
                "--test-pattern" => options.test_pattern = true,
                "--verify-render" => options.verify_render = true,
                "--list-monitors" => options.list_monitors = true,
                "--help" | "-h" => options.help = true,
                _ => return Err(format!("Argumento desconocido: {arg}")),
            }
        }
        if options.monitor.is_some() && options.test_pattern {
            return Err("Elige --monitor o --test-pattern".into());
        }
        if [
            options.connect.is_some(),
            options.connect_file.is_some(),
            options.connect_id.is_some(),
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
            > 1
        {
            return Err("Elige solo uno: --connect, --connect-file o --connect-id".into());
        }
        if !options.check_presence.is_empty() && options.rendezvous.is_none() {
            return Err("--check-presence requiere --rendezvous URL".into());
        }
        if options.connect_id.is_some() && options.rendezvous.is_none() {
            return Err("--connect-id requiere --rendezvous URL".into());
        }
        if options.device_id.is_some() && (!options.host || options.rendezvous.is_none()) {
            return Err("--device-id requiere --host y --rendezvous URL".into());
        }
        if options.device_id.is_some() && options.key_file.is_none() {
            return Err(
                "--device-id requiere --key-file RUTA para conservar la identidad firmada".into(),
            );
        }
        if let Some(url) = &options.rendezvous {
            codedesk_infra_net::rendezvous::validate_http_base(url)?;
        }
        if options.host && options.is_remote_viewer() {
            return Err("Elige --host o --connect/--connect-file".into());
        }
        if options.agent_session_file.is_some() && (!options.host || options.test_consent.is_some())
        {
            return Err("--agent-session-file requiere un host con consentimiento real".into());
        }
        if options.test_consent.is_some()
            && (!options.host || !options.test_pattern || options.monitor.is_some())
        {
            return Err(
                "--test-consent requiere host con patrón sintético; no admite captura de monitor"
                    .into(),
            );
        }
        if options.host && !options.test_pattern && options.monitor.is_none() {
            return Err("--host requiere --monitor N o --test-pattern".into());
        }
        if options.host && options.codec == CodecMode::Raw {
            return Err("--host requiere --codec h264 o --codec h264-hw (no envía raw)".into());
        }
        if options.is_remote_viewer() && options.codec == CodecMode::Raw {
            return Err("--connect requiere --codec h264 o --codec h264-hw".into());
        }
        if options.is_remote_viewer() && options.monitor.is_some() {
            return Err("--connect no captura monitores locales".into());
        }
        if (options.allow_input
            || options.allow_clipboard
            || options.allow_files
            || options.allow_audio)
            && !options.host
        {
            return Err(
                "--allow-input, --allow-clipboard, --allow-files y --allow-audio solo aplican con --host"
                    .into(),
            );
        }
        if options.receive_dir.is_some() && (!options.host || !options.allow_files) {
            return Err("--receive-dir requiere --host y --allow-files".into());
        }
        if options.allow_files && options.receive_dir.is_none() {
            return Err("--allow-files requiere una carpeta de destino con --receive-dir".into());
        }
        if (options.request_input
            || options.request_clipboard
            || options.request_files
            || options.request_audio)
            && !options.is_remote_viewer()
        {
            return Err(
                "--request-input, --request-clipboard, --request-files y --request-audio solo aplican con --connect"
                    .into(),
            );
        }
        if options.send_file.is_some() && (!options.is_remote_viewer() || !options.request_files) {
            return Err("--send-file requiere --connect* y --request-files".into());
        }
        if options.measure_latency && !options.is_remote_viewer() {
            return Err("--measure-latency solo aplica con --connect*".into());
        }
        if (options.peer_name.is_some() || options.peer_id.is_some() || options.peer_os.is_some())
            && !options.is_remote_viewer()
        {
            return Err("--peer-name, --peer-id y --peer-os solo aplican con --connect*".into());
        }
        if options.reconnect_attempts.is_some() && !options.is_remote_viewer() {
            return Err("--reconnect-attempts solo aplica con --connect*".into());
        }
        if options.reconnect_grace_seconds.is_some() && !options.host {
            return Err("--reconnect-grace-seconds solo aplica con --host".into());
        }
        if options.verify_render && !options.test_pattern {
            return Err(
                "--verify-render requiere --test-pattern; nunca lee píxeles de un monitor".into(),
            );
        }
        if options.ticket_file.is_some() && !options.host {
            return Err("--ticket-file solo aplica con --host".into());
        }
        if options.accept_timeout_seconds.is_some() && !options.host {
            return Err("--accept-timeout-seconds solo aplica con --host".into());
        }
        if options.key_file.is_some() && !options.host && !options.is_remote_viewer() {
            return Err("--key-file solo aplica con --host o --connect".into());
        }
        codedesk_infra_codec::CodecConfig {
            bitrate_kbps: options.bitrate_kbps,
            fps: options.fps,
        }
        .validate()?;
        codedesk_domain::yuv420_len(options.pattern_size.0, options.pattern_size.1)?;
        if options.verify_render && options.pattern_size.0.min(options.pattern_size.1) < 32 {
            return Err("La verificación necesita un patrón de al menos 32×32".into());
        }
        Ok(options)
    }
}
pub const HELP: &str = concat!(
    "CodeDesk — viewer nativo local y P2P (iroh QUIC + SPAKE2)\n\n",
    "Sin argumentos: Espacio inicia/pausa el monitor 1; Esc termina.\n",
    "--list-monitors                 Lista monitores y sale\n",
    "--monitor N                     Inicia captura del monitor N (desde 1)\n",
    "--test-pattern                  Prueba GPU con patrón sintético, sin captura\n",
    "--verify-render                 Verifica colores GPU del patrón sintético\n",
    "--codec raw|h264|h264-hw        Directo, H.264 software o H.264 hardware D3D11/MF sin copias CPU\n",
    "--host                          Sirve video H.264 por iroh (solo ver por defecto)\n",
    "--accept-timeout-seconds N      Espera del host (1–86400 s; por defecto hasta detenerlo)\n",
    "--test-consent accept|reject    Automatiza consentimiento SOLO con host y patrón sintético\n",
    "--allow-input                   Permite teclado/mouse remoto en --host (requiere SPAKE2 OTP)\n",
    "--allow-clipboard               Permite portapapeles de texto en --host\n",
    "--allow-files                   Permite recepción de archivos en --host\n",
    "--allow-audio                   Permite audio del sistema (WASAPI loopback) en --host\n",
    "--receive-dir RUTA              Carpeta destino para archivos recibidos (requiere --allow-files)\n",
    "--ticket-file RUTA              Guarda el ticket JSON de conexión del host\n",
    "--otp-file RUTA                 Archivo de contraseña temporal OTP (nunca se incluye en reportes)\n",
    "--key-file RUTA                 Almacén DPAPI de clave Ed25519 persistente del equipo\n",
    "--connect TICKET                Conecta a un host iroh por ticket JSON\n",
    "--connect-file RUTA             Conecta leyendo el ticket JSON desde un archivo\n",
    "--connect-id ID                 Conecta buscando un ID de 9 dígitos en --rendezvous\n",
    "--device-id ID                  Registra este host con un ID de 9 dígitos en --rendezvous\n",
    "                               Requiere --key-file; cada sesión real exige Aceptar en la ventana nativa\n",
    "--rendezvous URL                Servidor rendezvous HTTP (p. ej. http://127.0.0.1:21116)\n",
    "--check-presence ID1,ID2        Consulta presencia sin revelar tickets y sale\n",
    "--request-input                 Solicita control de teclado/mouse al host\n",
    "--request-clipboard             Solicita portapapeles de texto al host\n",
    "--request-files                 Solicita permiso de envío de archivos al host\n",
    "--request-audio                 Solicita audio remoto del sistema al host\n",
    "--send-file RUTA                Envía un archivo al host tras autenticar (requiere --request-files)\n",
    "--measure-latency               Envía sondas periódicas input->present (con --test-pattern verifica píxeles)\n",
    "--probe-interval-ms N           Intervalo entre sondas de latencia (50–5000 ms, por defecto 250)\n",
    "--reconnect-attempts N          Reintentos automáticos del viewer ante corte abrupto (0–20)\n",
    "--reconnect-grace-seconds N     Ventana de reconexión segura del host tras corte abrupto (0–600 s)\n",
    "--no-toolbar                    Oculta la barra flotante nativa en la sesión remota\n",
    "--peer-name TEXTO               Alias reportado al host para la solicitud entrante (máx. 64 B)\n",
    "--peer-id ID                    ID propio de 9 dígitos reportado al host\n",
    "--peer-os TEXTO                 Sistema operativo reportado al host (máx. 48 B)\n",
    "--relay                         Habilita discovery/relay cifrado iroh (por defecto directo LAN/loopback)\n",
    "--fps N                         Cadencia del patrón y límite configurado del encoder (1–120)\n",
    "--bitrate-kbps N                Bitrate solicitado para H.264 (por defecto 8000)\n",
    "--pattern-size WxH              Resolución sintética, por defecto 640x360\n",
    "--duration-seconds N            Duración del video; en host empieza tras autenticar (1–3600 s)\n",
    "--report RUTA                   Guarda solo métricas JSON, nunca imágenes ni OTP\n\n",
    "Con --codec h264-hw en Windows usa ruta D3D11 sin copias CPU (solo viaja el bitstream H.264).\n",
);
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(|a| a.to_string()))
    }
    #[test]
    fn default_requires_explicit_start() {
        let o = parse(&[]).unwrap();
        assert!(o.monitor.is_none());
        assert!(!o.test_pattern);
        assert!(!o.host);
        assert!(!o.allow_input);
        assert!(!o.is_remote_viewer());
    }
    #[test]
    fn host_wait_is_unbounded_and_independent_of_video_duration() {
        let host = [
            "--host",
            "--test-pattern",
            "--codec",
            "h264",
            "--duration-seconds",
            "6",
        ];
        let options = parse(&host).unwrap();
        assert_eq!(options.accept_timeout_seconds, None);
        assert_eq!(options.duration_seconds, Some(6));
        let mut limited = host.to_vec();
        limited.extend(["--accept-timeout-seconds", "700"]);
        assert_eq!(parse(&limited).unwrap().accept_timeout_seconds, Some(700));
        assert!(parse(&["--accept-timeout-seconds", "0"]).is_err());
        assert!(parse(&["--accept-timeout-seconds", "10"]).is_err());
    }

    #[test]
    fn consent_test_override_cannot_capture_a_monitor_or_apply_to_a_viewer() {
        assert!(
            parse(&[
                "--host",
                "--codec",
                "h264",
                "--monitor",
                "1",
                "--test-consent",
                "accept"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--connect",
                "{}",
                "--codec",
                "h264",
                "--test-pattern",
                "--test-consent",
                "accept"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--host",
                "--codec",
                "h264",
                "--test-pattern",
                "--test-consent",
                "accept"
            ])
            .unwrap()
            .test_consent
            .unwrap()
        );
    }
    #[test]
    fn rejects_invalid_flags_and_conflicting_sources() {
        for args in [
            vec!["--monitor", "0"],
            vec!["--monitor"],
            vec!["--duration-seconds", "0"],
            vec!["--duration-seconds", "9999999"],
            vec!["--test-pattern", "--monitor", "1"],
            vec!["--hidden"],
            vec!["--verify-render"],
            vec!["--codec", "hardware"],
            vec!["--fps", "0"],
            vec!["--pattern-size", "63x64"],
            vec!["--host"],
            vec!["--host", "--test-pattern", "--codec", "raw"],
            vec!["--connect", "{}", "--codec", "raw"],
            vec![
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--connect",
                "{}",
            ],
            vec!["--connect", "{}", "--codec", "h264", "--monitor", "1"],
            vec!["--ticket-file", "t.json"],
            vec!["--key-file", "device.key"],
            vec!["--allow-input"],
            vec!["--allow-files"],
            vec!["--allow-audio"],
            vec![
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--receive-dir",
                "rx",
            ],
            vec!["--request-input"],
            vec!["--request-files"],
            vec!["--request-audio"],
            vec!["--connect", "{}", "--codec", "h264", "--send-file", "a.bin"],
            vec![
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--measure-latency",
            ],
            vec![
                "--connect",
                "{}",
                "--codec",
                "h264",
                "--probe-interval-ms",
                "10",
            ],
            vec![
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--reconnect-attempts",
                "3",
            ],
            vec![
                "--connect",
                "{}",
                "--codec",
                "h264",
                "--reconnect-grace-seconds",
                "30",
            ],
            vec![
                "--connect",
                "{}",
                "--codec",
                "h264",
                "--reconnect-attempts",
                "99",
            ],
            vec![
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--device-id",
                "123456789",
                "--rendezvous",
                "http://127.0.0.1:21116",
            ],
        ] {
            assert!(parse(&args).is_err(), "expected error for {args:?}");
        }
    }
    #[test]
    fn accepts_finite_capture_with_report() {
        let o = parse(&[
            "--monitor",
            "2",
            "--duration-seconds",
            "5",
            "--report",
            "metrics.json",
        ])
        .unwrap();
        assert_eq!(o.monitor, Some(2));
        assert_eq!(o.duration_seconds, Some(5));
        assert!(o.report.is_some());
    }
    #[test]
    fn hardware_mode_is_explicit_and_does_not_start_capture() {
        let o = parse(&["--codec", "h264-hw"]).unwrap();
        assert_eq!(o.codec, CodecMode::H264Hardware);
        assert!(o.monitor.is_none());
        assert!(!o.test_pattern);
    }
    #[test]
    fn accepts_p2p_host_and_viewer_flags_with_auth_and_permissions() {
        assert!(parse(&["--agent-session-file", "state.json"]).is_err());
        assert!(
            parse(&[
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--test-consent",
                "accept",
                "--agent-session-file",
                "state.json"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "--host",
                "--test-pattern",
                "--codec",
                "h264",
                "--allow-files"
            ])
            .unwrap_err()
            .contains("--receive-dir")
        );
        let h = parse(&[
            "--host",
            "--test-pattern",
            "--codec",
            "h264-hw",
            "--ticket-file",
            "t.json",
            "--otp-file",
            "otp.txt",
            "--allow-input",
            "--allow-clipboard",
            "--allow-files",
            "--receive-dir",
            "rx",
            "--key-file",
            "device.key",
        ])
        .unwrap();
        assert!(h.host && h.allow_input && h.allow_clipboard && h.allow_files);
        assert!(
            h.receive_dir.is_some()
                && h.ticket_file.is_some()
                && h.otp_file.is_some()
                && h.key_file.is_some()
        );
        let v = parse(&[
            "--connect-file",
            "t.json",
            "--otp-file",
            "otp.txt",
            "--codec",
            "h264-hw",
            "--test-pattern",
            "--verify-render",
            "--request-input",
            "--request-clipboard",
            "--request-files",
            "--send-file",
            "a.bin",
        ])
        .unwrap();
        assert!(
            v.is_remote_viewer()
                && v.verify_render
                && v.request_input
                && v.request_clipboard
                && v.request_files
                && v.send_file.is_some()
        );
    }
}
