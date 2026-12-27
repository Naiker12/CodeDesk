# H.264 por hardware sin copias CPU (D3D11 + Media Foundation)

CodeDesk incluye un pipeline H.264 nativo en Windows completamente en memoria de GPU (D3D11) para `--codec h264-hw`:

- **Captura:** Windows Graphics Capture (`Direct3D11CaptureFramePool::CreateFreeThreaded`) directo a `ID3D11Texture2D` BGRA8 en VRAM (sin readback ni copia por filas en CPU).
- **Conversión de color:** `ID3D11VideoProcessorBlt` en GPU (`BGRA8` → `NV12`, BT.601 rango limitado `16–235`).
- **Encoder:** Media Foundation hardware (`MFT_ENUM_FLAG_HARDWARE`, **Intel® Quick Sync Video H.264 Encoder MFT**) con `IMFDXGIDeviceManager` y `MFCreateDXGISurfaceBuffer`.
- **Bitstream:** solo los paquetes comprimidos H.264 (`VideoPacket`) cruzan memoria CPU (`compressed_packet_bytes_copied`), separados de las copias de imágenes (`cpu_frame_copies: 0`).
- **Decoder:** Media Foundation DXVA (`Microsoft H264 Video Decoder MFT`, exige `MF_SA_D3D11_AWARE` y salida `IMFDXGIBuffer` — sin fallback silencioso a CPU).
- **Presentación:** triple buffer compartido `DXGI_FORMAT_NV12` (`IDXGIKeyedMutex`) abierto con `OpenSharedResource` en el render nativo D3D11 (`IDXGISwapChain1`, shader HLSL NV12→RGB).

Los modos `--codec raw` y `--codec h264` conservan la ruta CPU + OpenH264 + `wgpu` (Vulkan) para comparación y equipos sin soporte hardware.

## Probar

```powershell
npm run viewer -- --codec h264-hw
```

Espacio inicia/pausa el monitor 1; Esc termina. En el shell también puedes seleccionar **H.264 · hardware** antes de pulsar **Probar vista local**. La selección no inicia la captura por sí sola.

Para una prueba de cinco segundos con captura explícita e informe:

```powershell
npm run viewer -- --monitor 1 --codec h264-hw --duration-seconds 5 --report docs/monitor-hardware.json
```

Prueba sintética sin capturar pantalla:

```powershell
npm run viewer -- --test-pattern --pattern-size 1920x1080 --codec h264-hw --verify-render --duration-seconds 5
```

El modo exige hardware. Si no hay driver/MFT compatible, no admite baja latencia o el decoder no devuelve superficies `IMFDXGIBuffer`, informa del error sin recurrir a OpenH264 bajo la etiqueta hardware. Puedes elegir `--codec h264` para usar software explícitamente.

## Resultados medidos

Intel UHD Graphics 630, Windows, build debug con adaptador de códec y dependencias optimizados. Muestras secuenciales de cinco segundos a 1080p, 8000 kbps solicitados y FPS nominal 30. La actividad del escritorio no se controló; las cifras son muestras cortas, no garantías.

### Comparación por etapas (monitor 1080p)

| Etapa | Media callback → submit | p50 | p95 | Readback | Row copy | Conversión | Encode | Decode | Upload CPU | Copias cuadro CPU |
|---|---|---|---|---|---|---|---|---|---|---|
| OpenH264 SW (muestra previa) | 88,81 ms | — | 105,69 ms | ~4,8 ms | ~2,1 ms | 3,66 ms | 58,24 ms | 4,11 ms | ~1,1 ms | 4/cuadro |
| OpenH264 SW (muestra actual) | 119,57 ms | — | 142,15 ms | 4,09 ms | 2,34 ms | 6,54 ms | 82,96 ms | 7,19 ms | 3,39 ms | 4/cuadro |
| Quick Sync enc + OpenH264 dec (buffers CPU, previa) | 41,74 ms | 38,97 ms | 56,33 ms | 4,84 ms | 2,10 ms | 4,33 ms | 16,38 ms | 5,74 ms | 1,14 ms | 4/cuadro |
| **D3D11 zero-copy (enc HW + dec DXVA + render D3D11)** | **16,43 ms** | **12,00 ms** | **15,32 ms** | **0,00 ms** | **0,00 ms** | **0,42 ms** | **10,44 ms** | **0,61 ms** | **0,003 ms** | **0** |

### Última ejecución secuencial (`npm run benchmark:hardware`)

| Fuente / modo | Cuadros enviados | FPS* | Media callback → submit | p95 | Conversión | Encode | Decode | Bytes upload CPU | Copias cuadro CPU |
|---|---|---|---|---|---|---|---|---|---|
| Patrón / OpenH264 SW | 144 | 28,8 | 42,00 ms | 64,90 ms | 2,73 ms | 26,17 ms | 2,99 ms | 447,9 MB | 580 |
| Patrón / D3D11 HW zero-copy | 142 | 28,4 | **14,49 ms** | **14,71 ms** | **0,53 ms** | **10,85 ms** | **0,60 ms** | **0 B** | **0** |
| Monitor / OpenH264 SW | 49 | 9,8 | 119,57 ms | 142,15 ms | 6,54 ms | 82,96 ms | 7,19 ms | 152,4 MB | 200 |
| Monitor / D3D11 HW zero-copy | 131 | 26,2 | **16,43 ms** | **15,32 ms** | **0,42 ms** | **10,44 ms** | **0,61 ms** | **0 B** | **0** |

*Contados al entregar un cuadro nuevo a `Present()`, no medidos físicamente en la pantalla. WGC solo entrega cuadros cuando la pantalla cambia (161 recibidos en los 5 s de la muestra de monitor; 131 procesados y 131 enviados, 0 descartados tras decodificar). El patrón sintético verificó colores y orientación de los 4 cuadrantes en GPU (`gpu_pattern_verified: true`) en ambos modos. En monitor HW, la media incluye el primer cuadro con inicialización de drivers (max 554 ms); en régimen estable p50 fue 12,00 ms y p95 15,32 ms.

En monitor HW, `compressed_packet_bytes_copied` fue 3,60 MB frente a 1.086,57 MB de RGBA equivalente (ratio 301,8×), con **0 bytes** de subida raw a GPU (`gpu_upload_bytes: 0`). `callback_to_submit` no mide finalización GPU física, input-to-photon ni latencia de red.

Informes completos: [resumen](benchmarks/hardware/summary.json), [software monitor](benchmarks/hardware/monitor-h264.json), [hardware monitor](benchmarks/hardware/monitor-h264-hw.json), [software patrón](benchmarks/hardware/pattern-h264.json), [hardware patrón](benchmarks/hardware/pattern-h264-hw.json).

Reproducir: `npm run benchmark:hardware`.

## Validación y límites

- Circuito WGC D3D11 → VideoProcessor NV12 → Quick Sync D3D11 → H.264 → DXVA D3D11 → NV12 compartido → render D3D11 verificado a 1080p.
- `gpu_pattern_verified: true` en patrón 1080p con colores BT.601 correctos y orientación verificada.
- Pruebas explícitas de driver (`cargo test -p codedesk-infra-codec -- --include-ignored`): `hardware_roundtrip_resize_and_restart` y `d3d11_zero_copy_roundtrip_resize_and_restart` aprobadas (IDR/P-frames, timestamps, cambio 640×360 → 1920×1080 y recreación ×2).
- No se instalaron drivers, FFmpeg ni SDKs externos. Sin `unsafe impl Send`.

Siguen pendientes negociación de capacidades entre equipos, transporte P2P (iroh), adaptación de bitrate por red, medición de CPU/RAM, pruebas input-to-photon y validación en GPUs NVIDIA/AMD.

Detalles del diseño inicial en [ADR 0004](adr/0004-hardware-h264.md).
