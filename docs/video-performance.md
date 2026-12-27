# Códec y rendimiento: resultados locales

Windows, Intel UHD Graphics 630, backend Vulkan. Builds debug con las dependencias OpenH264, su código nativo y `wide` optimizadas a nivel 3. No se usa aceleración de códec por hardware ni `target-cpu=native`. Todas las pruebas guardan solo métricas y terminan el proceso; no generan video o audio.

## Qué cambió

- Plantilla sintética y copia contigua en vez de dibujar cada píxel en Rust debug.
- Plazos absolutos en vez de sumar la espera al tiempo de generación.
- Buffers reciclados conservan memoria inicializada; las filas sin padding se copian de una vez.
- Captura, conversión, encode y decode viven fuera del hilo de UI.
- Un cuadro pendiente por etapa; se descarta lo viejo antes del encoder o después del decoder. Los paquetes codificados se decodifican todos en orden.
- I420 se sube directamente a tres texturas R8. Son 1,5 bytes/píxel frente a 4 de RGBA: 62,5 % menos por cuadro del mismo tamaño. El shader hace la conversión de color.
- H.264 Baseline Annex-B, contenido de pantalla en tiempo real, complejidad baja, bitrate nominal configurable, IDR periódico y control de cuadros saltados.

## Comparación con la base anterior

Muestras de cinco segundos en la misma máquina, ejecutadas secuencialmente. Son pruebas funcionales cortas, no un benchmark estadístico. La actividad de escritorio no se controló; los resultados de monitor no deben interpretarse como mejoras garantizadas. El patrón de cuatro colores sí es reproducible, pero muy fácil de comprimir.

| Fuente/modo | Resolución | Cuadros enviados al render | Media callback → submit |
|---|---|---|---|
| Patrón anterior | 640×360 | 109 | 15,76 ms |
| Patrón optimizado directo | 640×360 | 149 | 2,78 ms |
| Monitor anterior | 1920×1080 | 96 | 36,17 ms |
| Monitor optimizado directo | 1920×1080 | 195 | 9,06 ms |
| Monitor H.264 software | 1920×1080 | 72 | 87,84 ms |

Informes de la comparación: [patrón anterior](performance-baseline.json), [patrón directo](performance-raw.json), [monitor anterior](benchmarks/monitor-baseline.json), [monitor directo](benchmarks/monitor-raw.json), [monitor H.264](benchmarks/monitor-h264.json).

El modo directo sí mejoró en estas muestras. El códec añade trabajo y **no mejora la latencia local frente a raw**: su propósito es producir video comprimido para un futuro transporte. La prueba de escritorio H.264 alcanzó unos 14,4 FPS y el encoder consumió de media 58,0 ms por cuadro. El principal siguiente paso para ese caso es un backend de hardware, no prometer 60 FPS con este fallback.

## Circuito sintético H.264

El runner secuencial está en `scripts/benchmark-video.mjs`; ejecútalo con `npm run benchmark:video`. Los [informes](benchmarks/summary.json) contienen resolución, FPS observado, media/p95, bytes y verificación GPU. La tasa objetivo del patrón es 30 FPS; WGC no se limita con ese parámetro.

La última ejecución secuencial del circuito optimizado produjo:

| Resolución/modo | FPS observado | Media callback → submit | p95 |
|---|---|---|---|
| 640×360 directo | 29,8 | 2,76 ms | 3,35 ms |
| 640×360 H.264 | 29,8 | 8,44 ms | 15,90 ms |
| 1920×1080 directo | 29,8 | 5,64 ms | 7,40 ms |
| 1920×1080 H.264 | 29,0 | 40,49 ms | 62,01 ms |

Ambos caminos verificaron colores y orientación en GPU. La conversión RGBA→I420 optimizada fue aproximadamente 0,47 ms a 640×360 y 2,48 ms a 1080p en esa muestra. Las cifras del runner pueden variar en nuevas ejecuciones. Los ratios de compresión del patrón simple no se extrapolan a escritorios, texto fino, animaciones o video.

## Interpretación y límites

`callback_to_submit` incluye generación/captura, readback, espera, conversión/códec cuando aplica y upload hasta enviar comandos GPU. No incluye adquisición anterior al callback, finalización de GPU, presentación física, latencia de input ni red. Los percentiles corresponden a las últimas 4096 muestras; medias y máximos a toda la sesión. El primer cuadro incluye inicializaciones y comprobación sintética si se solicita.

La compresión es H.264 por software con pérdidas e I420 4:2:0; no está validada la nitidez equivalente al modo directo. No se ha medido consumo CPU/RAM ni funcionamiento entre equipos. Esta sección conserva las mediciones de la etapa de software. La implementación posterior de encoder Media Foundation/Quick Sync y sus mediciones están en [hardware H.264](hardware-h264.md). Siguen pendientes el decoder hardware, zero-copy, control automático de bitrate por red y recuperación de paquetes perdidos. La UI permite elegir el modo y los parámetros CLI se documentan en [la guía nativa](native-capture.md).

Pruebas automatizadas: 27 pruebas Rust del dominio, aplicación, captura, protocolo, códec y viewer; 3 Vitest y 4 escenarios Playwright. Cubren IDR e interframes, cambios de resolución/bitrate, límites, padding, cierre sin consumidor, colas acotadas, proporciones y selección de códec desde navegador. La comprobación de píxeles GPU se ejecuta solo con fuente sintética. La captura real se probó aparte, sin guardar imágenes.
