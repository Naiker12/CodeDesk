# Sprint 4 — Uso diario: reconexión, cambio de monitor y barra flotante

Este sprint añade tres funciones pensadas para sesiones diarias sobre el transporte seguro `codedesk/4`, sin relajar el consentimiento del host ni la autenticación SPAKE2.

## 1. Reconexión automática segura

- **Token efímero de un solo uso:** tras completar SPAKE2 y aceptar la sesión, el host genera en RAM un secreto CSPRNG de 32 bytes (`ControlMessage::ReconnectGrant`) ligado al `EndpointId` Ed25519 exacto del viewer y a los permisos otorgados. Nunca se escribe a disco ni a logs.
- **Solo ante cortes abruptos:** si el viewer envía `ControlMessage::Bye` (`Esc` o botón **Desconectar**), o si el host detiene la sesión / cierra el indicador nativo, **no** se permite reconectar.
- **Ventana de gracia en el host (`--reconnect-grace-seconds N`, `0–600`):** por defecto `120 s` en sesiones interactivas sin `--duration-seconds` y `0` en pruebas finitas. Durante la espera, la ventana nativa superior del host sigue visible mostrando «CONEXIÓN INTERRUMPIDA — reconectando» y su botón **Terminar sesión** revoca el acceso inmediatamente.
- **Prueba criptográfica fresca (`ResumeChallenge` / `ResumeProof`):** el viewer mantiene su identidad Ed25519 (desde `--key-file` o una clave efímera en memoria para esa ejecución), vuelve a consultar el ticket en el rendezvous si se conectó por ID, completa SPAKE2 completo desde cero y responde al `nonce` de un solo uso con `blake3_keyed(token, "codedesk/v4/resume-proof" || nonce || host_mac)`.
- **Consumo estricto y defensa contra robo/replay:** el grant se borra en cuanto se verifica un intento. Un replay o un `EndpointId` distinto **no** pueden saltar el consentimiento local (`ConsentPending`).
- **Backoff en el viewer (`--reconnect-attempts N`, `0–20`):** por defecto `5` en sesiones interactivas y `0` con `--duration-seconds`. Reintenta con espera exponencial acotada (`1, 2, 4, 8, 12 s`), cancelable en cualquier momento con `Esc` o **Desconectar**.

## 2. Cambio de monitor en sesión

- El host anuncia los monitores disponibles al conectar (`ControlMessage::MonitorList`: índice `1..=16`, ancho, alto y nombre UTF-8 de hasta 64 bytes). En modo `--test-pattern`, expone dos fuentes sintéticas (`Patrón 1` y `Patrón 2` con distinta resolución) para probar redimensionamiento real en un solo equipo.
- El viewer puede solicitar el cambio desde la barra flotante (`Mon 1/2`), con `Ctrl+Alt+M` (ciclar) o `Ctrl+Alt+1..9` (`ControlMessage::SwitchMonitor`).
- El host reemplaza la captura (WGC D3D11 o CPU), actualiza `WindowsInputInjector::for_monitor` cuando el control de entrada está autorizado, fuerza un keyframe IDR y responde `ControlMessage::MonitorChanged`.
- Tanto `D3d11Renderer`/`SharedNv12Pool` como `wgpu` recrean texturas automáticamente cuando cambia la resolución del monitor destino.

## 3. Barra flotante nativa

Implementada en [apps/viewer/src/session_bar.rs](../apps/viewer/src/session_bar.rs) con Win32 nativo (`WS_POPUP`, `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), sin webview y sin tocar píxeles del video:

- Estado en vivo: resolución, FPS, RTT y ruta (`directo` / `relay`), o `Reconectando (N/M)…`.
- **Monitor** (`Mon 1/2`): habilitado cuando el host ofrece al menos 2 monitores.
- **Input** (`Input: ON` / `Input: Pausa` / `Solo ver`): sincronizado con `Ctrl+Alt+L`.
- **Clip**: envía el portapapeles de texto si fue otorgado (`Ctrl+Shift+C`).
- **Contraer (`▴` / `Barra ▾`)**: se pliega a una píldora compacta en la esquina superior derecha (`Ctrl+Alt+B`).
- **Desconectar**: cierra limpiamente enviando `Bye`.
- Se oculta automáticamente si la ventana principal se minimiza. Se puede desactivar por CLI con `--no-toolbar`.

## Protocolo (`codedesk/4`)

- `VERSION = 4`, `ALPN = b"codedesk/4"` (incompatible con v1–v3).
- Nuevos mensajes `ControlMessage`: `MonitorList` (`13`), `SwitchMonitor` (`14`), `MonitorChanged` (`15`), `ReconnectGrant` (`16`), `ResumeChallenge` (`17`), `ResumeProof` (`18`).
- Nota posterior: el protocolo vigente pasó a `codedesk/5` para incluir `WirePeerInfo` (nombre, sistema operativo e ID reportados) en `ControlMessage::Hello`.

## Verificación

```powershell
cargo test -p codedesk-protocol -p codedesk-infra-crypto -p codedesk-infra-net -p codedesk-viewer
cargo test -p codedesk-viewer native_floating_bar_actions_and_collapse -- --ignored --nocapture
npm run benchmark:sprint3
node scripts/test-sprint1.mjs --wait-seconds 5
node scripts/test-p2p-loopback.mjs
```

Las pruebas automatizadas validan:
- Cambio de monitor (`MonitorList` → `SwitchMonitor` → `MonitorChanged`) sobre QUIC real.
- Reconexión transparente con el mismo peer Ed25519 y token de un solo uso tras corte abrupto sin `Bye`.
- Rechazo de replay del token ya consumido y rechazo de suplantación desde otro `EndpointId` (ambos caen al consentimiento obligatorio).
- Cálculos de posición/colapso de la barra flotante y controles nativos en Windows (prueba interactiva explícita).

Límite honesto: el cambio físico entre dos monitores reales requiere una PC con 2 pantallas conectadas, y la prueba de reconexión tras caída de Wi-Fi/NAT entre dos PCs en redes distintas queda junto con la validación pendiente del Sprint 3.
