# Sprint 3 — Medición de latencia, FPS y redes distintas

Este sprint añade instrumentación de extremo a extremo para medir rendimiento real en loopback, LAN y entre dos PCs en redes distintas (con o sin relay cifrado de `iroh`), sin guardar capturas, direcciones IP, tickets ni OTPs.

## Qué se mide

| Métrica | Campo JSON | Cómo se obtiene |
| --- | --- | --- |
| Ruta real de transporte | `path.path_kind` (`direct`, `relay`, `custom`, `unknown`) | Snapshot de `iroh::Connection::paths()` (`is_ip` / `is_relay` / `is_selected`). Nunca expone IPs. |
| Cambios de ruta | `path.path_transitions` | Cuenta transiciones reales (por ejemplo `relay` → `direct` tras hole-punching). |
| Pérdida y congestión QUIC | `path.sent_packets`, `lost_packets`, `packet_loss_ratio`, `congestion_events`, `cwnd_bytes`, `current_mtu` | Estadísticas nativas de `noq`/`iroh` sobre la ruta seleccionada. |
| RTT de control | `latency.control_rtt` | `ControlMessage::LatencyPing` → `LatencyPong` en el canal bidireccional de control (mismo reloj monotónico del viewer). |
| RTT QUIC | `latency.quic_rtt` | Estimación suavizada de `PathStats::rtt`. |
| Entrada → encode (host) | `input_to_encode` (reporte del host) | Desde que llega `WireInput::LatencyProbe` al stream de entrada del host hasta que termina la codificación del cuadro etiquetado. |
| Entrada → recepción | `latency.input_to_recv` | Reloj monotónico del viewer: envío de `WireInput::LatencyProbe` → llegada del cuadro con `VideoFrameHeader.probe_id`. |
| **Entrada → Present()** | `latency.input_to_present` | Reloj monotónico del viewer (sin desfase entre PCs): envío de `WireInput::LatencyProbe` por el stream real de entrada → decodificación → GPU `Present()`. |
| Verificación visual (solo patrón) | `latency.visual_probes_verified` / `visual_probes_failed` | Con `--test-pattern --measure-latency`, alterna un marcador cian/magenta en la esquina superior izquierda (fuera de los cuadrantes de `--verify-render`) y comprueba el píxel renderizado. Nunca lee píxeles de un monitor real. |
| FPS reales y fluidez | `fps_submitted_mean`, `fps_submitted_window_last`, `fps_received_mean`, `fps_decoded_mean`, `frame_interval` | Ventana deslizante de 1 segundo para el título en vivo + media total + intervalos entre cuadros (`p50`/`p95`/`max` en ms). |

Las sondas `WireInput::LatencyProbe` **nunca** se envían a `SendInput` ni al dominio de permisos de entrada: son marcadores diagnósticos seguros incluso en sesiones de solo ver.

### Límite importante sobre la latencia

`input_to_present` mide hasta la llamada a `Present()` en el viewer. **No** incluye el escaneo físico del monitor, el polling de un mouse físico ni el tiempo óptico de respuesta del panel (input-to-photon con fotodiodo). En sesiones de monitor real, Windows Graphics Capture solo entrega cuadros cuando la pantalla cambia; si el escritorio está completamente quieto, una sonda espera hasta la siguiente actualización visual. Para una comparación reproducible sin depender de movimiento en pantalla, usa `--mode pattern` primero y después `--mode monitor` con actividad visible (por ejemplo, una ventana moviéndose o video).

## Cambios de protocolo (`codedesk/3`)

- `VERSION` pasa a `3` y `ALPN` a `codedesk/3` (incompatible con `codedesk/2` de Sprint 2; hay que actualizar ambos extremos).
- Nuevos mensajes de control: `LatencyPing` (`tag = 11`) y `LatencyPong` (`tag = 12`).
- Nueva variante de entrada: `WireInput::LatencyProbe { probe_id: u16 }` (`tag = 6`, `probe_id >= 1`).
- Bytes `32..34` de `VideoFrameHeader` (antes `reserved = 0`) ahora llevan `probe_id: u16` (`0` sin sonda), manteniendo la cabecera fija en 34 bytes.

## Benchmark automático local (loopback)

Compila `codedesk-viewer` y `codedesk-rendezvous` y ejecuta la matriz sintética:

```powershell
npm run benchmark:sprint3
```

Para incluir también una prueba con descubrimiento y relay cifrado habilitado (`--relay`, requiere salida a Internet):

```powershell
node scripts/benchmark-sprint3.mjs --with-relay --duration-seconds 8
```

El resumen sin IPs ni credenciales se guarda en `docs/benchmarks/sprint3-loopback.json`.

### Resultados locales de referencia (Windows, Intel UHD Graphics 630, loopback)

Muestra de 6 segundos por escenario con patrón sintético a 30 FPS objetivo (`docs/benchmarks/sprint3-loopback.json`, 27 de diciembre de 2026):

| Escenario | Ruta | FPS medio (última ventana) | Intervalo p95 | `quic_rtt` p50 | `control_rtt` p50 | `input_to_present` p50 (p95) | Sondas visuales |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `640x360` H.264 SW | `direct` | 28,7 (30) | 42,4 ms | 3,0 ms | 8,5 ms | **34,6 ms** (46,1 ms) | 22/22 ok |
| `1920x1080` H.264 SW | `direct` | 25,0 (25) | 75,4 ms | 3,4 ms | 3,1 ms | **90,7 ms** (139,8 ms) | 23/23 ok |
| `1920x1080` H.264 HW D3D11 | `direct` | 27,2 (31) | 47,8 ms | 3,4 ms | 9,7 ms | **41,8 ms** (59,0 ms) | 22/22 ok |

- `quic_rtt` proviene directamente de las confirmaciones QUIC (`PathStats::rtt`); `control_rtt` añade el intervalo de sondeo del loop de video (~5 ms), por eso suele ser ligeramente mayor en loopback.
- Todos los escenarios reportaron `lost_packets: 0`, `frames_dropped_backpressure: 0`, `gpu_pattern_verified: true` y `visual_probes_failed: 0`.
- En `1920x1080` H.264 HW (`h264-hw`), la ruta zero-copy D3D11 (Quick Sync + DXVA) redujo `input_to_present` p50 en más de 2× frente a OpenH264 software (41,8 ms vs 90,7 ms).
- En la muestra HW el `max` de `input_to_present` (458 ms) incluye la inicialización fría de Media Foundation/DXVA en la primera sonda.

## Cómo medir entre dos PCs en redes distintas

Requisitos: dos PCs con Windows compiladas desde el mismo commit (el protocolo actual es `codedesk/5`, con `WirePeerInfo` en `Hello` sobre el protocolo de [Sprint 4](sprint4.md)), en redes distintas (por ejemplo casa + datos móviles / otra Wi-Fi), y un rendezvous accesible por HTTPS.

1. **En la PC host:**

```powershell
node scripts/run-sprint3-session.mjs --role host --id 123456789 --rendezvous https://tu-rendezvous.ejemplo --key-file "$env:LOCALAPPDATA\CodeDesk\device.key" --mode pattern --codec h264-hw --relay --duration-seconds 30 --label wan-pattern-host
```

El script imprime una OTP temporal y abre la ventana nativa de consentimiento; pulsa **Aceptar** cuando conecte la otra PC.

2. **En la PC viewer (otra red):**

```powershell
node scripts/run-sprint3-session.mjs --role viewer --id 123456789 --rendezvous https://tu-rendezvous.ejemplo --otp TU_OTP --mode pattern --codec h264-hw --relay --duration-seconds 30 --label wan-pattern-viewer
```

3. Repite con `--mode monitor` (moviendo una ventana durante los 30 s para que WGC entregue cuadros continuos) y, si comparas software frente a hardware, con `--codec h264`.

En la barra de título del viewer verás en vivo: resolución, FPS de la ventana del último segundo, RTT y si `iroh` va en `directo` o `relay`.

## Criterio para cerrar el Sprint 3

- `npm run benchmark:sprint3` pasa en local verificando `control_rtt`, `quic_rtt`, `input_to_present`, `visual_probes_verified > 0` y `visual_probes_failed == 0`.
- Sesión real **PC A ↔ PC B en redes distintas** completada con consentimiento nativo (`Aceptar`), registrando:
  - Ruta efectiva (`direct` tras hole-punching o `relay`).
  - FPS medios y `frame_interval.p95_ms`.
  - `control_rtt` y `input_to_present` (`p50`/`p95`/`max`).
  - Pérdida de paquetes y descartes por backpressure (`frames_dropped_backpressure`).
  - Ambos reportes (`--mode pattern` y `--mode monitor`) archivados en `docs/benchmarks/sprint3-remote/`.

Estado actual: la instrumentación y la batería local en Windows están implementadas; la **sesión física entre dos PCs en redes distintas queda pendiente** de ejecutar en una segunda máquina fuera de esta red.
