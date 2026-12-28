# CodeDesk

> Escritorio remoto P2P de código abierto con núcleo **100 % Rust** e interfaz **React + shadcn/ui** sobre **Tauri 2**. Español como idioma principal.
>
> **Copyright (C) 2026 Naiker Codes** · Licencia **AGPL-3.0-only** ([LICENSE](LICENSE) · [NOTICE](NOTICE))

CodeDesk está diseñado para **ver y controlar otro equipo** con mínima latencia, cifrado de extremo a extremo obligatorio, consentimiento visible y sin datos de ejemplo ni simulaciones en la interfaz.

---

## Principios

1. **Fluidez primero:** la ventana de sesión remota es nativa (`winit` + **D3D11 zero-copy** / `wgpu`); el video jamás cruza por React ni por el webview.
2. **P2P por defecto:** conexión directa QUIC cifrada con **`iroh` 1.7.0** (TLS 1.3). El relay cifrado (`--relay`) actúa solo como respaldo.
3. **Cifrado y autenticación mutua:** **SPAKE2** ligado a las claves Ed25519 de ambos equipos (`EndpointId`) + OTP temporal CSPRNG de un solo uso + bloqueo progresivo ante intentos fallidos.
4. **Consentimiento visible:** el host decide qué permisos conceder (`pantalla`, `input`, `portapapeles`, `archivos`, `audio`). Sin modo oculto ni acceso desatendido por defecto.
5. **Cero datos falsos:** contactos, historial, ajustes y auditoría parten vacíos y se persisten localmente en **SQLite** (o `localStorage` únicamente en vista previa web).

---

## Capturas de cada función

### Introducción inicial (onboarding animada)

Al abrir CodeDesk por primera vez se muestra un recorrido animado en 4 pasos (conexión P2P, video D3D11/GPU, seguridad/consentimiento y archivos/servidor propio) con **Omitir**, navegación por teclado (`←`/`→`), persistencia local y reapertura en cualquier momento desde **Ayuda → Ver introducción** o `Ctrl+K`.

| Tema oscuro | Tema claro |
| --- | --- |
| ![Introducción inicial en tema oscuro](docs/screenshots/intro-oscuro.png) | ![Introducción inicial en tema claro](docs/screenshots/intro-claro.png) |

### Inicio — Conexiones (tema oscuro y tema claro)

Muestra el ID real de 9 dígitos generado por CSPRNG, la **OTP temporal** renovable, el selector de modo (`Control`, `Solo ver`, `Archivos`), el acceso rápido a **Vista local / P2P** y la tabla de equipos guardados.

Activa **Recibir conexiones** para iniciar el host con acceso solo a la pantalla del monitor 1. Inicio y **Configurar P2P** comparten la misma OTP; mientras el host está activo no se puede editar ni renovar. El estado muestra registro pendiente, recepción confirmada, conexión autenticada o error según los eventos del proceso nativo y la vigencia del registro.

El host espera hasta detenerlo; `--duration-seconds` limita únicamente el video después de autenticar. Para una espera finita usa `--accept-timeout-seconds`. El registro se renueva cada 40 segundos con el TTL predeterminado, y su token de propiedad se conserva en un archivo separado protegido por DPAPI. Una clave incorrecta mantiene el host abierto, con penalización progresiva y bloqueo al alcanzar diez fallos. Detalles y pruebas: [Sprint 1](docs/sprint1.md).

Cada conexión entrante requiere **Aceptar** en una ventana nativa después de autenticar la OTP. **Rechazar**, cerrar o no responder deniega el acceso. La ventana permanece como indicador durante la sesión, con **Terminar sesión**; también aparece un aviso en la parte superior y un modal en la app con la IP directa (o `relay`), los metadatos reportados por el equipo remoto, la clave Ed25519 verificada y los permisos efectivos, además de notificaciones de Windows configurables en Ajustes. El rendezvous exige registros firmados y conserva la asociación ID–clave después de caducar la presencia o reiniciar. Se aplican límites de conexiones, challenges por IP y consultas. Ambos extremos deben usar el protocolo 5 (`codedesk/5`). Diseño, migración y pruebas: [Sprint 2](docs/sprint2.md), [Sprint 3](docs/sprint3.md) y [Sprint 4](docs/sprint4.md).

| Tema oscuro | Tema claro |
| --- | --- |
| ![Inicio en tema oscuro](docs/screenshots/inicio-oscuro.png) | ![Inicio en tema claro](docs/screenshots/inicio-claro.png) |

### Vista móvil (`390×844`)

Interfaz adaptable que mantiene todos los controles dentro del viewport sin scroll horizontal.

![Inicio en vista móvil](docs/screenshots/inicio-movil.png)

### Sesión P2P cifrada (`iroh` + SPAKE2)

Modal unificado para **Compartir este equipo** (host) o **Conectar a otro equipo** (viewer): selección de monitor, servidor rendezvous HTTP/HTTPS, OTP temporal, permisos opt-in independientes (teclado/mouse, portapapeles, archivos con selector nativo Win32, audio WASAPI/Opus) y respaldo por relay cifrado.

![Modal de conexión P2P](docs/screenshots/modal-p2p.png)

### Paleta de comandos (`Ctrl+K`)

Acceso instantáneo a equipos guardados, copia de ID, auditoría, cambio de tema y navegación entre vistas.

![Paleta de comandos Ctrl+K](docs/screenshots/paleta-comandos.png)

### Contactos y presencia real

Libreta local persistida en SQLite con búsqueda, filtros por grupo (`Trabajo`, `Familia`, `Servidores`, `Favoritos`), favoritos y botón **Comprobar estado** conectado a `POST /v1/presence` (sin exponer tickets ni IPs).

![Contactos](docs/screenshots/contactos.png)

### Diálogo de confirmación de borrado (`DeleteDialog`)

Toda acción destructiva (eliminar un contacto o quitar un archivo de la lista) exige confirmación explícita con el mismo fondo punteado `.dotted` del sistema de diseño, acentos `--danger` y foco inicial seguro en **Cancelar**.

| Confirmación (tema oscuro) | Confirmación (tema claro) |
| --- | --- |
| ![Diálogo de eliminación en tema oscuro](docs/screenshots/delete-dialog-oscuro.png) | ![Diálogo de eliminación en tema claro](docs/screenshots/delete-dialog-claro.png) |

### Archivos — Validador y envío directo P2P

Valida en local nombres reservados de Windows (`CON`, `NUL`, `COM1..9`, etc.), longitud UTF-8 (`≤ 128 B`), traversal y límite de `2 GiB`, y permite lanzar transferencias P2P reales por bloques de `256 KiB` con verificación **BLAKE3** y selector nativo **Examinar…**.

![Archivos](docs/screenshots/archivos.png)

### Historial de sesiones

Registro cronológico local de sesiones salientes y entrantes almacenado en SQLite con filtros y reconexión rápida.

![Historial](docs/screenshots/historial.png)

### Ajustes y enlaces `codedesk://`

Configuración del alias del equipo, tema, calidad preferida (`Fluidez`, `Equilibrado`, `Nitidez`), estado de seguridad y servidor rendezvous con soporte para copiar/pegar enlaces `codedesk://server?url=…` (**Copiar enlace QR**).

![Ajustes](docs/screenshots/ajustes.png)

### Registro de auditoría local (SQLite)

Muestra eventos de seguridad, sesiones, permisos otorgados/denegados y errores registrados en SQLite (nunca almacena OTPs, contraseñas ni claves privadas), con búsqueda, filtros por categoría y exportación CSV.

![Auditoría](docs/screenshots/auditoria.png)

---

## Arquitectura

```mermaid
flowchart LR
    V["Controlador (apps/viewer + apps/desktop)"] <-->|"QUIC cifrado P2P (iroh + TLS 1.3)"| H["Host (apps/viewer --host)"]
    V -->|"Buscar ID / Presencia"| R["Rendezvous (apps/rendezvous)"]
    H -->|"Registrar ID (owner_token BLAKE3)"| R
    V -. "Respaldo (--relay)" .-> X["Relay cifrado iroh"]
    X -.-> H
```

```mermaid
flowchart TD
    UI["Presentación: React + shadcn/ui + Tauri commands"] --> APP["Aplicación: casos de uso, rate limiter, bitrate AIMD"]
    APP --> DOM["Dominio: DeviceId, Session, Permissions, traits"]
    INF["Infraestructura: captura, códec, red, audio, input, archivos, crypto, SQLite"] --> DOM
```

### Canales de sesión (`codedesk/5`)

| Canal | Transporte QUIC | Características |
| --- | --- | --- |
| Control, auth, portapapeles y chat | Stream bidireccional confiable | `Hello`/`Negotiated`, **SPAKE2**, `RequestKeyframe`, `ClipboardText` (`≤ 64 KiB`), `ChatMessage` (`≤ 2000 B`) |
| Video | 1 uni-stream por cuadro | H.264 hardware D3D11/DXVA o OpenH264 SW, `VideoReorderGuard`, recuperación por IDR y bitrate AIMD |
| Audio | Datagramas QUIC | **Opus 48 kHz estéreo (64 kbps, FEC)** en Rust puro con respaldo `IMA ADPCM` y `JitterBuffer` acotado |
| Entrada (teclado/mouse) | Uni-stream confiable, prioridad `10` | Scan codes físicos (conserva teclado latinoamericano), Unicode y coordenadas normalizadas `VIRTUALDESK` |
| Archivos | Bi-stream confiable, prioridad `-10` | Bloques `256 KiB`, reanudación `.part`, verificación por bloque y final **BLAKE3**, bloqueo de symlinks/traversal |

---

## Funcionalidades implementadas

- **Identidad y criptografía (`codedesk-infra-crypto`):** ID de 9 dígitos por CSPRNG, clave Ed25519 persistida cifrada con **Windows DPAPI** (`device.key`), OTP de 8 caracteres no ambiguos, **SPAKE2** mutuo ligado a las identidades y permisos, y base **2FA TOTP** (RFC 6238, HMAC-SHA256).
- **Video zero-copy (`codedesk-infra-capture` + `codedesk-infra-codec`):** Windows Graphics Capture directo a `ID3D11Texture2D`, conversión RGB→NV12 por `ID3D11VideoProcessorBlt`, codificación H.264 por hardware (Intel Quick Sync / Media Foundation) y decodificación **DXVA** con texturas compartidas (`SHARED_KEYEDMUTEX`, `0 B` de copia por CPU). Incluye **bitrate adaptativo AIMD** (`BitrateController`), probado en vivo con `set_bitrate` sobre Quick Sync.
- **Control, portapapeles y atajos (`codedesk-infra-input`):** `SendInput` nativo validado siempre en el host (`Session::authorize`), `CF_UNICODETEXT` (`Ctrl+Shift+C`), `Ctrl+Alt+W` (tecla Windows), `Ctrl+Alt+Tab` (`Alt+Tab`), `Ctrl+Alt+L` (pausa local de input) y `Esc` para cortar al instante.
- **Audio remoto (`codedesk-infra-audio`):** captura **WASAPI loopback** y reproducción compartida en Windows (`windows 0.62`), codec **Opus** puro Rust (`opus1`), `IMA ADPCM`, remuestreo/chunking 20 ms y `JitterBuffer`.
- **Transferencia de archivos (`codedesk-infra-files`):** bloques de `256 KiB`, límite `2 GiB`, verificación **BLAKE3** por bloque y archivo completo, reanudación, rechazo de nombres reservados de Windows, symlinks y path traversal, más selectores nativos Win32 (`IFileOpenDialog`).
- **Servidor rendezvous autohospedable (`apps/rendezvous`):** challenge de un solo uso, registro firmado Ed25519, propiedad persistente en SQLite y límites de conexiones y consultas. `POST /v1/presence` devuelve presencia sin tickets (máx. 50 IDs y presupuesto por IP). Docker + Caddy HTTPS y volumen persistente en [deploy/](deploy/).
- **Persistencia local (`codedesk-infra-storage`):** SQLite con WAL, `user_version = 1`, consultas parametrizadas, tablas `contacts`, `session_history`, `audit_log` (máx. 10 000 filas) y `settings` (bloquea almacenamiento de claves sensibles).
- **UI de escritorio (`apps/desktop`):** React + TypeScript + Tailwind + shadcn/ui + Zustand, sin mocks, con `DeleteDialog` punteado, `AuditPanel` exportable a CSV, selector de monitor y validación de enlaces `codedesk://server?url=…`.

---

## Rendimiento medido (Intel UHD Graphics 630, 1080p)

| Ruta | Tiempo medio / p50 / p95 | FPS | Subida CPU→GPU | Compresión |
| --- | --- | --- | --- | --- |
| OpenH264 software | 119,57 ms / — / 142,15 ms | 9,8 | — | — |
| HW encoder solo (buffers CPU) | 41,74 ms / — / 56,33 ms | — | 513,2 MB | — |
| **D3D11 zero-copy (`--codec h264-hw`)** | **16,43 ms / 12,00 ms / 15,32 ms** | **26,2** | **0 B** | **301,8×** |

Prueba loopback P2P de 2 procesos simultáneos (`1920×1080`, `h264-hw` + envío de archivo `1,25 MiB` con `prueba_ñandú.bin`):

- `auth_ok: true`, `granted_files: true`, `sha256_match: true`
- `viewer_gpu_upload_bytes: 0`, `viewer_pattern_verified: true`
- `18,25 FPS` compartiendo la misma GPU Intel UHD 630 entre encode y DXVA decode.

> *Nota:* estas métricas miden captura → envío `Present` en el mismo equipo. La latencia real entrada → pantalla entre dos equipos en redes distintas sigue pendiente de medición física.

---

## Estructura del proyecto

```text
codedesk/
├── Cargo.toml                  # Workspace y perfiles dev (ligero) / release (LTO + strip)
├── .cargo/config.toml          # jobs = 2 para evitar picos de RAM
├── deny.toml                   # Política de licencias, fuentes y prohibiciones (cargo-deny)
├── LICENSE                     # Texto completo GNU AGPL v3.0
├── NOTICE                      # Aviso de copyright (Naiker Codes)
├── apps/
│   ├── desktop/                # React, TypeScript, Tailwind, shadcn/ui, Zustand
│   │   ├── src-tauri/          # Comandos Tauri, DPAPI, SQLite, selectores Win32 y spawn viewer
│   │   └── e2e/                # Pruebas Playwright (escritorio y móvil)
│   ├── viewer/                 # Ventana nativa GPU, captura, P2P iroh, audio, archivos y chat
│   └── rendezvous/             # Registro HTTP/1.1 de IDs hacia tickets iroh + presencia
├── crates/
│   ├── domain/                 # DeviceId, Session, Permissions y traits
│   ├── application/            # Casos de uso, AuthRateLimiter y BitrateController AIMD
│   ├── protocol/               # Framing binario versionado (codedesk/5)
│   ├── infra-capture/          # Windows Graphics Capture (CPU y D3D11 GPU zero-copy)
│   ├── infra-codec/            # H.264 SW (OpenH264) y HW (D3D11 + Media Foundation / DXVA)
│   ├── infra-net/              # iroh 1.7.0, SPAKE2, datagramas audio, archivos y rendezvous
│   ├── infra-crypto/           # OTP CSPRNG, SPAKE2, bóveda DPAPI y TOTP RFC 6238
│   ├── infra-input/            # SendInput (scan codes + Unicode) y CF_UNICODETEXT
│   ├── infra-files/            # Bloques 256 KiB, BLAKE3, reanudación y guardas de ruta
│   ├── infra-audio/            # ADPCM, Opus (opus1), remuestreo, cpal y WASAPI loopback
│   └── infra-storage/          # SQLite WAL, contactos, historial, auditoría y ajustes
├── deploy/                     # Dockerfile, docker-compose.yml y Caddyfile HTTPS
├── scripts/                    # Benchmarks de video/hardware y pruebas loopback P2P
└── docs/                       # Protocolo, modelo de amenazas, UAC agent y capturas
```

---

## Instalación y ejecución

Requisitos: **Node.js 24**, **npm**, **Rust estable**; en Windows también **MSVC Build Tools** y **WebView2**.

```powershell
# Instalar dependencias
npm ci

# Iniciar la app completa de escritorio (compila viewer + Tauri dev)
npm run desktop

# Solo interfaz web (sin captura nativa ni red P2P)
npm run dev

# Solo viewer nativo (Espacio inicia/pausa, Esc termina)
npm run viewer
npm run viewer -- --codec h264-hw

# Servidor rendezvous propio (sin ver OTPs ni video)
cargo run -p codedesk-rendezvous -- --bind 0.0.0.0:21116
```

### Despliegue del servidor rendezvous con HTTPS

Revisa [deploy/README.md](deploy/README.md) (`docker-compose.yml` con contenedor no root, sistema de archivos de solo lectura, `cap_drop: ALL` y proxy **Caddy** con TLS automático y límite de 8 KB por solicitud).

### Compilación de producción y release (`Windows x64`)

El perfil `[profile.release]` ya incluye `lto = true`, `codegen-units = 1` y `strip = true`. Para generar los instaladores NSIS/MSI (empaquetando `codedesk-viewer.exe` junto a `codedesk-desktop.exe`), la versión portable `.zip`, `codedesk-rendezvous.exe` y `SHA256SUMS.txt`:

```powershell
npm run release:windows
```

Consulta la guía completa de versionado, tags (`v0.2.0`) y pruebas entre dos PCs en [docs/release-and-testing.md](docs/release-and-testing.md).

---

## Pruebas y verificación

```powershell
npm run test:rust                  # Pruebas de los crates núcleo/infra/apps
cargo test -p codedesk-desktop     # Pruebas de comandos Tauri y SQLite
cargo test -p codedesk-infra-codec -- --include-ignored  # Pruebas reales de GPU D3D11/MF
npm run build                      # TypeScript (tsc --noEmit) + Vite
npm test                           # Pruebas unitarias Vitest
npm run test:e2e                   # Pruebas E2E Playwright (escritorio y móvil)
npm run test:p2p                   # Loopback P2P 1080p h264-hw
node scripts/test-p2p-file-transfer.mjs  # Loopback P2P video + archivo 1,25 MiB SHA-256
```

Estado verificado en el último corte local: **79 pruebas Rust** (77 por defecto + 2 hardware `--include-ignored`), **10 pruebas Vitest**, **7 pruebas Playwright E2E** y `cargo fmt --all -- --check` sin diferencias. Consulta la lista de cierre en [docs/phase-verification.md](docs/phase-verification.md).

---

## Documentación adicional

- [docs/android-phase-0.md](docs/android-phase-0.md) — Núcleo móvil Rust + UniFFI y compilación Android arm64 en CI (fase 0, sin APK todavía).
- [docs/android-phase-1.md](docs/android-phase-1.md) — App Android: conectar al PC, esperar consentimiento, cancelar y desconectar; APK de pruebas y guía LAN.
- [docs/protocol.md](docs/protocol.md) — Especificación del protocolo binario `codedesk/5`.
- [docs/hardware-h264.md](docs/hardware-h264.md) — Aceleración D3D11 / Media Foundation / DXVA.
- [docs/p2p-iroh.md](docs/p2p-iroh.md) — Red P2P `iroh`, SPAKE2 y pruebas loopback.
- [docs/threat-model.md](docs/threat-model.md) — Modelo de amenazas y mitigaciones.
- [docs/agent-uac.md](docs/agent-uac.md) — Arquitectura del servicio auxiliar para UAC y ventanas elevadas.
- [docs/release-and-testing.md](docs/release-and-testing.md) — Release `v0.2.0`, empaquetado NSIS/MSI/portable y guía de pruebas en dos PCs Windows.
- [docs/phase-verification.md](docs/phase-verification.md) — Checklist de pruebas finales.
- [CONTRIBUTING.md](CONTRIBUTING.md) y [SECURITY.md](SECURITY.md).

---

## Hoja de ruta pendiente

- Pruebas reales entre dos equipos Windows en redes distintas con `--relay` y medición de latencia entrada → pantalla.
- Servicio auxiliar `apps/agent` para pantalla de inicio de sesión, **UAC** y ventanas elevadas (ver [docs/agent-uac.md](docs/agent-uac.md)).
- Acceso desatendido (apagado por defecto) enlazando `totp.rs` y hash de contraseña permanente (`argon2`).
- Grabación local de sesión, reconexión tras reinicio y firma de código.
- Soporte Linux (PipeWire/X11), macOS y clientes móviles.

---

## Licencia y Copyright

**Copyright (C) 2026 Naiker Codes**

Este proyecto se distribuye bajo la licencia **GNU Affero General Public License v3.0 (`AGPL-3.0-only`)**. Consulta el texto completo en [LICENSE](LICENSE) y el aviso en [NOTICE](NOTICE).

Todos los archivos de código fuente incluyen el encabezado:

```text
Copyright (c) 2026 Naiker Codes
SPDX-License-Identifier: AGPL-3.0-only
```

- Política de dependencias y licencias de terceros: [deny.toml](deny.toml).
- Notas sobre patentes de códecs de video (H.264): [docs/third-party-codecs.md](docs/third-party-codecs.md).
- CodeDesk es una implementación original; **no se ha copiado código de RustDesk**.
