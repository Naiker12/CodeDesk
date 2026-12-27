# Transporte P2P con iroh, SPAKE2, entrada y portapapeles

CodeDesk implementa una sesión P2P cifrada de extremo a extremo entre dos procesos separados mediante **iroh 1.7.0** (QUIC + TLS 1.3 con identidad Ed25519 por `EndpointId` y soporte híbrido post-cuántico `tls-ring-ml-kem`) con autenticación mutua **SPAKE2**.

## Arquitectura

- **`crates/infra-crypto`** (`spake2 0.4`, `blake3`, `subtle`, `getrandom`):
  - OTP CSPRNG de 8 caracteres sin símbolos ambiguos (`23456789ABCDEFGHJKLMNPQRSTUVWXYZ`).
  - SPAKE2 ligado criptográficamente a las identidades Ed25519 de ambos extremos (`EndpointId`), versión y permisos solicitados/otorgados.
  - Confirmación mutua por MAC en tiempo constante (`subtle::ConstantTimeEq`). La OTP nunca viaja por la red ni se escribe en reportes JSON.
- **`crates/domain` y `crates/application`**:
  - Puertos `InputInjector` (`PointerMoveNorm`, `PointerButton`, `PointerWheel`, `Key` por scan code, `Text` Unicode) y `Clipboard`.
  - Guards obligatorios en el host: `handle_input`, `apply_clipboard_text` (máx. `64 KiB`) y `AuthRateLimiter` con bloqueo progresivo (5 s → 15 s → 30 s → 60 s, corte definitivo al intento 10).
- **`crates/protocol`** (sin dependencias externas):
  - `ALPN` `codedesk/5`, versión `5`, validación previa a cualquier asignación de memoria.
  - Tramas de control (`Hello`, `Negotiated`, `AuthConfirm`, `AuthOk`, `Reject`, `RequestKeyframe`, `ClipboardText`, `Bye`), cabecera de video (34 bytes) y eventos `WireInput` compactos.
  - `VideoReorderGuard` descarta P-frames tras pérdida o hueco y solicita IDR automáticamente.
- **`crates/infra-input`** (Windows `SendInput` + `CF_UNICODETEXT`):
  - Coordenadas normalizadas `0..=65535` mapeadas al monitor virtual (multimonitor/DPI).
  - Scan codes hardware (`KEYEVENTF_SCANCODE` + `KEYEVENTF_EXTENDEDKEY`) + `KEYEVENTF_UNICODE` para fidelidad de teclado latinoamericano (`áéíóúñ¿¡`).
  - Portapapeles UTF-16 acotado a `64 KiB` con liberación segura en error.
- **`crates/infra-net`**:
  - Canal bidireccional confiable para negociación, SPAKE2, `RequestKeyframe` y `ClipboardText`.
  - Un único worker secuencial acotado (`mpsc::channel(4)`) que envía un stream unidireccional QUIC por cuadro comprimido en orden estricto (si se llena, descarta y fuerza IDR).
  - Stream unidireccional confiable de alta prioridad (`set_priority(10)`) exclusivo para entrada, aceptado únicamente tras confirmar SPAKE2.
  - Por defecto usa `presets::Minimal` (LAN/loopback directo, sin servidores externos); `--relay` activa `presets::N0`.
- **`apps/viewer`**:
  - Host **solo ver por defecto**; `--allow-input` y `--allow-clipboard` son opt-in explícitos con advertencia anti-estafa en consola.
  - `Ctrl+Shift+C` en el viewer envía el portapapeles de texto al host cuando `--request-clipboard` está activo; `Esc` corta la sesión al instante.
  - En modo `--test-pattern`, el host nunca inyecta eventos reales al SO (`NoopInput`/`NoopClipboard`).

## Probar entre dos procesos

En una terminal (host):

```powershell
npm run viewer -- --host --test-pattern --pattern-size 1920x1080 --codec h264-hw --ticket-file docs/ticket.json --otp-file docs/otp.txt
```

*(Para pantalla real y control: usa `--monitor 1 --allow-input --allow-clipboard`. Si omites `--otp-file`, el host muestra la OTP temporal en consola.)*

En otra terminal (viewer):

```powershell
npm run viewer -- --connect-file docs/ticket.json --otp-file docs/otp.txt --codec h264-hw
```

Prueba automatizada de loopback 1080p entre dos procesos reales (auth SPAKE2 + permisos + verificación GPU):

```powershell
npm run test:p2p
```

*(Añade `--relay` en ambos extremos para probar entre dos redes distintas detrás de NAT.)*

## Resultados medidos (`npm run test:p2p`, loopback 1080p, misma Intel UHD 630)

- `auth_ok: true`, `granted_input: true`, `granted_clipboard: true`, códec negociado `h264-hw`.
- Host encoder: `Intel® Quick Sync Video H.264 Encoder MFT` (D3D11 zero-copy) — **101 cuadros enviados**, 2 keyframes, media de encode **10,34 ms**, **2,37 MB** transferidos sobre QUIC cifrado.
- Viewer decoder: `Microsoft H264 Video Decoder MFT` (DXVA D3D11) — **96 cuadros presentados** (~24,0 FPS compartiendo la misma iGPU), media de decode **0,68 ms**, `gpu_upload_bytes: 0`, `cpu_frame_copies: 0`, `gpu_pattern_verified: true`.

Informes completos: [host](benchmarks/p2p/host-h264-hw.json) y [viewer](benchmarks/p2p/viewer-h264-hw.json).

## Pruebas automatizadas

- `codedesk-domain`: 4/4
- `codedesk-application`: 3/3 (permisos de entrada/portapapeles, límite 64 KiB y `AuthRateLimiter` progresivo)
- `codedesk-protocol`: 6/6 (negociación, control, `WireInput`, cabecera de video, recuperación IDR)
- `codedesk-infra-crypto`: 3/3 (CSPRNG OTP, SPAKE2 válido, rechazo por OTP erróneo, suplantación de `EndpointId` y escalada de permisos)
- `codedesk-infra-input`: 1/1 (mapeo normalizado multimonitor)
- `codedesk-infra-net`: 3/3 (auth SPAKE2 + recuperación IDR + input/clipboard, rechazo OTP inválido + host solo ver bloqueando input, códec incompatible)
- `codedesk-infra-codec`: 8/8 (incluidas 2 pruebas de driver hardware con `--include-ignored`)
- `codedesk-viewer`: 13/13 + `npm run test:p2p` (dos procesos OS reales)

Pendiente para el resto del MVP:
1. Servicio de rendezvous (ID de 9 dígitos → `EndpointId`) y flujo de consentimiento visual Aceptar/Rechazar conectado a la UI Tauri/React.
2. Pruebas Windows → Windows en dos redes distintas con `--relay`, adaptación dinámica de bitrate y medición input-to-photon.
3. Guardado seguro de claves por dispositivo en el almacén del SO y manejo de ventanas elevadas/UAC.
