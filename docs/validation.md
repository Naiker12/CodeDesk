# Validación de esta base

Comprobaciones ejecutadas en Windows el 27 de diciembre de 2026:

- Build de producción React/TypeScript: correcto.
- Vitest: 3 pruebas correctas (validación de IDs y ciclo de sesión demo).
- Rust: 29 pruebas ordinarias correctas en dominio, aplicación, protocolo, captura, códec y viewer. La prueba adicional del shell también pasa. La prueba que requiere hardware está ignorada en CI normal y se ejecutó explícitamente en este equipo: correcta. Total local: 31 pruebas Rust distintas.
- Playwright en Chrome: 4 escenarios correctos (ayuda para abrir captura nativa desde navegador; flujo de sesión; contactos, tema y persistencia; escritorio y móvil sin desbordamiento horizontal).
- Cargo check de Tauri y viewer wgpu: correcto.
- npm audit tras actualizar herramientas: 0 vulnerabilidades reportadas.
- `cargo build -p codedesk-viewer`: ejecutable nativo generado.
- Prueba GPU con `--test-pattern --verify-render`: correcta; colores y orientación comprobados leyendo muestras del render sintético.
- Captura real con `--monitor 1 --duration-seconds 5`: correcta, sin imágenes guardadas y sin conexión de red.
- Helper de Tauri: comprobado que reutiliza el Vite ya abierto.

La validación del selector Tauri cubre raw, h264 y h264-hw y rechaza argumentos arbitrarios. Los informes del circuito software están en [rendimiento de video](video-performance.md); el backend Media Foundation/Quick Sync y la comparación actual están en [hardware H.264](hardware-h264.md).

Capturas producidas por las pruebas: inicio oscuro, claro y móvil en `docs/screenshots/`.

## Últimas mediciones locales

Compilación debug, Intel UHD Graphics 630, backend Vulkan. Son muestras funcionales, sin carga visual controlada ni medición física de pantalla; no son un benchmark de producción.

| Fuente | Resolución | Fuente activa | Cuadros recibidos | Enviados al render | Media callback → submit |
|---|---|---|---|---|---|
| Patrón sintético | 640×360 | 3,000 s | 70 | 69 | 15,08 ms |
| Monitor local | 1920×1080 | 5,000 s | 96 | 96 | 34,99 ms |

En el monitor, máximo callback → submit de 59,98 ms y primer cuadro tras 168,50 ms desde solicitar la captura. La comprobación del patrón devolvió `gpu_pattern_verified: true`. Ambos procesos terminaron con código 0 y `error: null`.

Informes completos: [patrón](native-pattern-report.json) y [monitor](native-monitor-report.json). No contienen píxeles. El acceso al monitor fue rechazado dentro del sandbox y funcionó al ejecutar la misma prueba en la sesión interactiva permitida.

Se han validado los circuitos H.264 locales por software y con encoder hardware Media Foundation/Quick Sync, conservando decoder software y render I420 GPU. La comparación hardware más reciente y sus informes están en [hardware H.264](hardware-h264.md). No se han validado transporte, decoder hardware, 60 FPS, latencia de extremo a extremo, sesión entre dos equipos, empaquetado/distribución ni arranque completo del shell Tauri con interacción de su webview. El viewer sí fue ejecutado en GPU y con captura real. Cargo check y la prueba del comando Tauri no equivalen a probar su ejecutable completo en funcionamiento. Los resultados no garantizan ausencia de vulnerabilidades.
