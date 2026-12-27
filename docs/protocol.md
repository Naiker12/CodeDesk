# Protocolo de CodeDesk (`codedesk/5`)

Especificación fiel a la implementación actual en:
- [crates/protocol/src/lib.rs](../crates/protocol/src/lib.rs) (framing binario puro, sin red ni SO)
- [crates/infra-audio/src/](../crates/infra-audio/src/) (códecs IMA ADPCM y Opus en Rust puro, remuestreo, `cpal` y framing `WireAudioHeader`)
- [crates/infra-crypto/src/lib.rs](../crates/infra-crypto/src/lib.rs) (SPAKE2 + transcript BLAKE3 + MAC en tiempo constante)
- [crates/infra-net/src/lib.rs](../crates/infra-net/src/lib.rs) (transporte QUIC sobre `iroh` 1.7.0)
- [crates/infra-net/src/files.rs](../crates/infra-net/src/files.rs) (transferencia de archivos por bloques con reanudación)
- [apps/rendezvous/src/lib.rs](../apps/rendezvous/src/lib.rs) y [crates/infra-net/src/rendezvous.rs](../crates/infra-net/src/rendezvous.rs) (registro HTTP/HTTPS de IDs)

> **Principios de seguridad:** todos los enteros se codifican en **little-endian (LE)**, todas las longitudes se validan **antes** de asignar memoria y se rechaza cualquier trama con bytes sobrantes, campos reservados distintos de cero o bits de permiso desconocidos. La OTP **nunca** se envía por la red.

---

## 1. Transporte y canales QUIC

- **ALPN:** `codedesk/5`
- **Versión de protocolo (`VERSION`):** `5` (`u16 LE`)
- **Cifrado de transporte:** TLS 1.3 obligatorio mediante `iroh` (identidades Ed25519 por par).
- **Modos de conectividad:**
  - Directo LAN/loopback (`use_relay = false`, `presets::Minimal`).
  - P2P con perforación de NAT y relay cifrado de respaldo (`use_relay = true`, `presets::N0`).

| Canal | Tipo de stream QUIC | Prioridad | Propósito |
|---|---|---|---|
| Control y autenticación | Bidireccional (`open_bi` / `accept_bi`) | Normal | `Hello`, `Negotiated`, `AuthConfirm`, `AuthOk`, `Reject`, `RequestKeyframe`, `ClipboardText`, `Bye` |
| Video | Unidireccional por cuadro (`open_uni`) | Normal (backpressure acotado) | Cabecera fija de 34 bytes + payload H.264 |
| Input | Unidireccional dedicado (`open_uni`) | Dedicado confiable (sin `set_priority` explícito; archivos baja a `-10`) | Eventos compactos de teclado y mouse |
| Archivos | Bidireccional dedicado (`open_bi`) | Baja (`-10`) | Oferta, offset de reanudación, bloques de 256 KiB con BLAKE3, cierre/cancelación |

---

## 2. Límites globales

| Constante | Valor | Ámbito |
|---|---|---|
| `MAX_CONTROL_BYTES` | `65,536` (64 KiB) | Payload de control |
| `MAX_CLIPBOARD_BYTES` | `65,536` (64 KiB) | Texto UTF-8 del portapapeles (`len <= 64 KiB - 16`) |
| `MAX_INPUT_BYTES` | `1,024` (1 KiB) | Payload de evento de entrada |
| `MAX_INPUT_TEXT_BYTES` | `256` bytes | Payload de `WireInput::Text` |
| `MAX_VIDEO_PACKET_BYTES` | `16,777,216` (16 MiB) | Payload de un cuadro de video |
| `VIDEO_HEADER_LEN` | `34` bytes | Cabecera fija de video |
| `MAX_VIDEO_DIM` | `4,096` px | Ancho/alto (rango `2..=4096`, **par**) |
| `MAX_FPS` | `120` | FPS (`1..=120`) |
| `MIN_BITRATE_KBPS` / `MAX_BITRATE_KBPS` | `64` / `100,000` | Bitrate en kbps |
| `MAX_CODECS_LIST` | `8` | Lista de códecs en `Hello` |
| `MAX_FILE_CHUNK_BYTES` | `262,144` (256 KiB) | Payload por bloque de archivo |
| `MAX_FILE_NAME_BYTES` | `128` bytes UTF-8 | Nombre plano de archivo |
| `MAX_FILE_BYTES` | `2,147,483,648` (2 GiB) | Tamaño máximo por archivo |
| `MAX_AUDIO_PACKET_BYTES` | `16,384` (16 KiB) | Payload codificado de un paquete de audio |
| `AUDIO_HEADER_LEN` | `24` bytes | Cabecera fija de audio |
| `MIN_AUDIO_SAMPLE_RATE` / `MAX_AUDIO_SAMPLE_RATE` | `8,000` / `48,000` Hz | Frecuencia de muestreo de audio |
| `MAX_AUDIO_CHANNELS` | `2` | Canales de audio (`1 = mono`, `2 = estéreo`) |

---

## 3. Permisos (bitmask `u8`)

| Constante | Valor | Significado |
|---|---|---|
| `PERM_VIEW` | `0b0000_0001` | Ver pantalla |
| `PERM_INPUT` | `0b0000_0010` | Mouse y teclado |
| `PERM_CLIPBOARD` | `0b0000_0100` | Portapapeles de texto |
| `PERM_FILES` | `0b0000_1000` | Transferencia de archivos |
| `PERM_AUDIO` | `0b0001_0000` | Audio remoto (validado por `authorize_audio` / `guard_audio_frame`) |
| `PERM_KNOWN_MASK` | `0b0001_1111` | Cualquier otro bit se rechaza al codificar/decodificar |

Los permisos efectivos siempre son decididos y verificados por el **host** (`Session::authorize`), nunca solo por la interfaz.

---

## 4. Canal de control (`ControlMessage`)

Cada trama tiene la forma:

```text
[version: u16 LE = 5][payload_len: u32 LE][tag: u8][campos...]
```

Restricción: `1 <= payload_len <= MAX_CONTROL_BYTES`.

| Tag | Variante | Campos tras el `tag` |
|---|---|---|
| `1` | `Hello` | `version: u16`, `codecs_len: u8 (1..=8)`, `codecs: [u8; codecs_len]`, `max_width: u32`, `max_height: u32`, `max_fps: u32`, `bitrate_kbps: u32`, `requested_perms: u8`, `pake_len: u8 (1..=128)`, `pake_msg: [u8; pake_len]`, `peer_name_len: u8 (<=64)`, `peer_name`, `peer_os_len: u8 (<=48)`, `peer_os`, `peer_id_len: u8 (<=16; vacío o 9 dígitos)`, `peer_device_id` (autodeclarados, nunca usados para autorizar) |
| `2` | `Negotiated` | `version: u16`, `codec: u8`, `width: u32`, `height: u32`, `fps: u32`, `bitrate_kbps: u32`, `granted_perms: u8`, `pake_len: u8 (1..=128)`, `pake_msg: [u8; pake_len]` |
| `3` | `Reject` | `version: u16`, `code: u16`, `msg_len: u16 (<= 256)`, `message: UTF-8` |
| `4` | `RequestKeyframe` | `reason: u8`, `last_good_seq: u64` |
| `5` | `Bye` | *(sin campos)* |
| `6` | `AuthConfirm` | `mac: [u8; 32]` |
| `7` | `AuthOk` | *(sin campos)* |
| `8` | `ClipboardText` | `len: u32 (<= MAX_CLIPBOARD_BYTES - 16)`, `text: UTF-8` |
| `9` | `ChatMessage` | `len: u16 (1..=2000)`, `text: UTF-8` |
| `10` | `ConsentPending` | *(sin campos; autorización local todavía pendiente)* |
| `11` | `LatencyPing` | `probe_id: u32`, `sent_at_us: u64` |
| `12` | `LatencyPong` | `probe_id: u32`, `sent_at_us: u64`, `host_processing_us: u64` |
| `13` | `MonitorList` | `active_index: u8`, `count: u8 (1..=16)`, `monitors: [{index: u8, width: u32, height: u32, name_len: u8 (<=64), name: UTF-8}]` |
| `14` | `SwitchMonitor` | `index: u8 (1..=16)` |
| `15` | `MonitorChanged` | `active_index: u8`, `width: u32`, `height: u32`, `ok: u8 (0|1)`, `msg_len: u16 (<=256)`, `message: UTF-8` |
| `16` | `ReconnectGrant` | `token: [u8; 32]`, `ttl_seconds: u16 (1..=600)` |
| `17` | `ResumeChallenge` | `nonce: [u8; 32]` |
| `18` | `ResumeProof` | `mac: [u8; 32]` |

### Códecs (`WireCodec`) y prioridad de negociación
1. `H264Hardware = 1` (`"h264-hw"`) — preferido si ambos pares lo ofrecen.
2. `H264Software = 2` (`"h264"`).

### Motivos de keyframe (`KeyframeReason`)
`1 = Initial`, `2 = SequenceGap`, `3 = DecodeError`, `4 = ResolutionChange`.

---

## 5. Autenticación mutua (SPAKE2 + transcript)

```mermaid
sequenceDiagram
    participant V as Viewer (rol A)
    participant H as Host (rol B)
    V->>H: Hello (códecs, video, requested_perms, pake_msg_V)
    H->>V: Negotiated (códec, video, granted_perms, pake_msg_H)
    V->>H: AuthConfirm (viewer_mac)
    H->>H: Verifica viewer_mac en tiempo constante + AuthRateLimiter
    H->>V: AuthConfirm (host_mac)
    H->>V: ConsentPending
    H->>H: Usuario pulsa Aceptar; indicador visible
    H->>V: AuthOk
    V->>V: Verifica host_mac en tiempo constante
```

- **OTP:** 8 caracteres generados con CSPRNG (`getrandom`) sobre el alfabeto no ambiguo de 32 símbolos `23456789ABCDEFGHJKLMNPQRSTUVWXYZ` (`40 bits` + bloqueo progresivo). La normalización quita espacios/guiones ASCII, pasa a mayúsculas y exige `6..=64` caracteres.
- **Identidades ligadas al grupo Ed25519:** `codedesk/v1/viewer:{viewer_id}` y `codedesk/v1/host:{host_id}` (evita que un rendezvous malicioso suplante el `EndpointId`).
- **Digest de transcript (BLAKE3):**
  - Dominio: `"codedesk/spake2-transcript/v1"`
  - Campos: `version (u16 LE)`, `viewer_id (len u32 LE + bytes)`, `host_id (len u32 LE + bytes)`, `requested_perms (u8)`, `granted_perms (u8)`, `viewer_msg (len u32 LE + bytes)`, `host_msg (len u32 LE + bytes)`.
- **Clave de confirmación:** `confirm_key = blake3::derive_key("codedesk/v1/confirm-key", shared_key)`.
- **MACs con BLAKE3 keyed:**
  - `viewer_mac = blake3_keyed(confirm_key, "viewer-confirm" || transcript_digest)`
  - `host_mac   = blake3_keyed(confirm_key, "host-confirm"   || transcript_digest)`
- Cualquier diferencia en OTP, `EndpointId`, versión o permisos (`requested_perms` / `granted_perms`) invalida la verificación en tiempo constante (`subtle::ConstantTimeEq`).
- `AuthOk` solo se envía después del consentimiento local (o tras verificar un `ResumeProof` de un solo uso ligado al mismo `EndpointId` y permisos dentro de la ventana de gracia). Rechazar, cerrar o caducar la solicitud deniega acceso. El cliente espera hasta 75 segundos tras `ConsentPending`; el diálogo expira en 60. Una conexión rechazada no cierra el endpoint del host. Las versiones 1, 2 y 3 son incompatibles.

---

## 6. Canal de video (`VideoFrameHeader`)

Cada stream unidireccional de video comienza con una cabecera fija de `34` bytes seguida exactamente por `payload_len` bytes H.264:

| Offset | Tamaño | Campo | Restricción |
|---|---|---|---|
| `0..2` | 2 | `version: u16 LE` | `== 5` |
| `2` | 1 | `codec: u8` | `1` o `2` |
| `3` | 1 | `flags: u8` | `0` (interframe) o `1` (keyframe/IDR) |
| `4..12` | 8 | `seq: u64 LE` | Secuencia monótona |
| `12..20` | 8 | `timestamp_ms: u64 LE` | Marca de tiempo |
| `20..24` | 4 | `width: u32 LE` | Par, `2..=4096` |
| `24..28` | 4 | `height: u32 LE` | Par, `2..=4096` |
| `28..32` | 4 | `payload_len: u32 LE` | `1..=16 MiB` |
| `32..34` | 2 | `probe_id: u16 LE` | `0` sin sonda; `1..=65535` eco de `WireInput::LatencyProbe` |

**Protección de orden (`VideoReorderGuard`):** si el primer cuadro no es keyframe o se detecta un salto en `seq` (o un error de decodificación), descarta cuadros dependientes y emite `RequestKeyframe` hasta recibir un nuevo IDR válido. Los cuadros antiguos (`seq < expected`) se descartan como `DropStale`.

---

## 7. Canal de entrada (`WireInput`)

Trama sobre stream unidireccional confiable dedicado:

```text
[payload_len: u16 LE (1..=1024)][tag: u8][campos...]
```

| Tag | Variante | Campos tras el `tag` |
|---|---|---|
| `1` | `PointerMoveNorm` | `x: u16`, `y: u16` (coordenadas normalizadas) |
| `2` | `PointerButton` | `button: u8 (0=izq, 1=der, 2=med)`, `pressed: u8 (0|1)` |
| `3` | `PointerWheel` | `dx: i16`, `dy: i16` |
| `4` | `Key` | `scancode: u16`, `extended: u8 (0|1)`, `pressed: u8 (0|1)` |
| `5` | `Text` | `len: u16 (1..=256)`, `text: UTF-8` |
| `6` | `LatencyProbe` | `probe_id: u16 (>= 1; nunca se inyecta al SO)` |

---

## 8. Canal de archivos (`WireFileMessage`)

Stream bidireccional dedicado con prioridad `-10`:

```text
[version: u16 LE = 5][payload_len: u32 LE (1..=MAX_FILE_CHUNK_BYTES+128)][tag: u8][campos...]
```

| Tag | Variante | Campos tras el `tag` |
|---|---|---|
| `1` | `Offer` | `transfer_id: u64`, `name_len: u16 (1..=128)`, `file_name: UTF-8`, `total_bytes: u64 (<= 2 GiB)`, `blake3_digest: [u8; 32]` |
| `2` | `Accept` | `transfer_id: u64`, `resume_offset: u64 (<= 2 GiB)` |
| `3` | `Chunk` | `transfer_id: u64`, `offset: u64 (<= 2 GiB)`, `chunk_hash: [u8; 32]`, `data_len: u32 (1..=256 KiB)`, `data: [u8; data_len]` |
| `4` | `Complete` | `transfer_id: u64`, `ok: u8 (0|1)` |
| `5` | `Cancel` | `transfer_id: u64` |

**Reglas del receptor (`receive_file_stream` + `FileReceiver`):**
1. Verifica `authorize_file_transfer(session)` (`Action::Files`) **antes** de tocar el disco.
2. Valida nombre plano (sin traversal, caracteres prohibidos, punto/espacio final ni nombres reservados de Windows `CON`/`PRN`/`AUX`/`NUL`/`COM1..9`/`LPT1..9`) y rechaza enlaces simbólicos.
3. Escribe en temporal `.{file_name}.codedesk-{transfer_id}.part`, verifica el BLAKE3 de cada bloque y admite reanudación con `resume_offset`.
4. Al completar, recalcula el hash BLAKE3 del archivo completo: si coincide, publica por `rename`; si no coincide, borra el archivo temporal y responde `Complete { ok: false }`.

---

## 9. Canal de audio (`WireAudioHeader`)

Cabecera fija de `24` bytes seguida exactamente por `payload_len` bytes del códec negociado (implementado en `codedesk-infra-audio::wire` sobre `WireAudioHeader`):

| Offset | Tamaño | Campo | Restricción |
|---|---|---|---|
| `0..2` | 2 | `version: u16 LE` | `== 5` |
| `2` | 1 | `codec: u8` | `1 = ImaAdpcm`, `2 = Opus` |
| `3` | 1 | `channels: u8` | `1..=2` |
| `4..8` | 4 | `sample_rate: u32 LE` | `8,000..=48,000` Hz |
| `8..12` | 4 | `seq: u32 LE` | Secuencia (wrap-aware en `JitterBuffer`) |
| `12..20` | 8 | `timestamp_ms: u64 LE` | Marca de tiempo |
| `20..22` | 2 | `samples_per_channel: u16 LE` | `1..=4,800` (en Opus: `2.5/5/10/20/40/60 ms`) |
| `22..24` | 2 | `payload_len: u16 LE` | `1..=16 KiB` |

- **Autorización:** `encode_audio_packet` y `CpalCapturer::start_authorized` verifican `authorize_audio(session)` (`Action::Audio`) antes de capturar o codificar.
- **Códecs en `codedesk-infra-audio`:** `ImaAdpcmCodec` (sin dependencias externas, estado independiente por paquete) y `OpusCodec` (feature `opus`, `opus1` en Rust puro a `48 kHz / 20 ms`, `set_bitrate`, PLC y FEC).
- **Resiliencia:** `JitterBuffer` acotado descarta paquetes antiguos/duplicados (delta con signo `wrapping_sub`) y el cuadro más viejo al desbordar.

---

## 10. Registro Rendezvous (HTTP/1.1, desplegable tras TLS)

Solo mapea `ID de 9 dígitos → ticket JSON de iroh`. **Nunca** recibe OTPs, contraseñas ni video.

| Método y ruta | Cuerpo / Cabecera | Respuesta |
|---|---|---|
| `GET /health` | — | `200 {"ok":true}` |
| `POST /v2/challenge` | `{"id","public_key"}` | `200 {"challenge"}`; nonce de un solo uso, válido 30 s |
| `POST /v1/register` | `{"id","ticket","owner_token","public_key","challenge","signature"}`; ticket con EndpointId correspondiente a la clave firmante | `200 {"ok":true,"expires_in_seconds":120}` / `403` si firma/challenge no válido / `409` si otra clave posee el ID / `503` si se alcanza el límite |
| `GET /v1/lookup/{id}` | — | `200 {"id","ticket","expires_in_seconds"}` / `404` si no existe o expiró |
| `DELETE /v1/register/{id}` | Cabecera `X-Owner-Token` | `200 {"ok":true}` / `403` si no coincide el hash BLAKE3 del token |
| `POST /v1/presence` | `{"ids":[...]}` (máx. 50) | `200 {"online":[...]}` / `429` si supera el presupuesto por IP |

- **Límites:** solicitud total `<= 8 KiB`, TTL por defecto `120 s`, máximo `10,000` entradas activas, timeout por conexión `5 s` en servidor y `6 s` en cliente (sin redirecciones).
- **Validación cliente (`rendezvous.rs`):** solo `http://` o `https://` (`host[:puerto]`), sin credenciales, ruta, query ni espacios. TLS con `rustls` + `ring`.
- **Propiedad:** primer registro firmado vincula ID–clave en SQLite; caducidad, borrado de presencia y reinicio del servidor no liberan esa asociación. El token solo autoriza borrar presencia. El registro sin firma ya no se acepta. Persistencia, límites por IP y migración en [Sprint 2](sprint2.md).
