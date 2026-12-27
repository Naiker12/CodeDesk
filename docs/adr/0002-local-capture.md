# ADR 0002 — Validar captura y render local antes del transporte

Estado: implementada como prueba de fase 0 en Windows.

## Decisión

Agregar `codedesk-infra-capture` con Windows Graphics Capture mediante `windows-capture` 2.0.1 (MIT). Mantener `winit` y `wgpu` en `codedesk-viewer`. La interfaz puede abrir el ejecutable auxiliar, pero no recibe píxeles.

Primer camino verificable:

```text
Monitor → WGC/D3D11 → readback RGBA CPU → LatestFrame → upload wgpu → textura → superficie
```

Esta copia por CPU es provisional. No se afirma zero-copy ni 60 FPS. Permite aislar problemas de formato, stride, dimensiones, orientación, aspect ratio, cierre y sincronización antes de añadir hardware de codificación o transporte.

## Handoff

`LatestFrame` conserva un solo cuadro pendiente y recicla un buffer. Una llegada nueva reemplaza el cuadro viejo; nunca hay una cola creciente ni se bloquea esperando al consumidor. El evento de despertar se emite solo cuando el slot pasa de vacío a ocupado. Los contadores distinguen cuadros recibidos, reemplazados en el slot y enviados al render.

Las dimensiones y el stride se validan antes de copiar. El límite actual es 64 MiB de RGBA por cuadro y el límite de dimensión de la GPU. El límite de 64 MiB aplica a cada cuadro, no a toda la memoria del proceso; hay buffers en captura, handoff y subida, además de recursos gráficos. El port `ScreenCapturer::next_frame` ahora devuelve `Option<Frame>` para representar una fuente sin cuadros nuevos sin bloquear.

## Consentimiento y ciclo de vida

Sin argumentos no hay captura hasta pulsar Espacio en la ventana nativa. `--monitor N` es el inicio explícito por CLI. Espacio detiene/reanuda la fuente y limpia la textura; Esc o cerrar finaliza el proceso. Se mantiene el borde de captura de Windows. El viewer se excluye de su propia captura para evitar realimentación.

El comando Tauri solo puede lanzar el ejecutable `codedesk-viewer` de su misma carpeta, con el selector validado raw/h264/h264-hw (ADR 0003 y 0004), sin rutas ni argumentos arbitrarios recibidos de React. No inicia la captura. Se permite un auxiliar a la vez y se termina al destruir el estado de la aplicación. Es integración de desarrollo; el empaquetado y firma del auxiliar todavía no están configurados.

## Validación

Un generador de patrón sintético pasa por el mismo handoff y shader. `--verify-render` renderiza ese patrón en una textura auxiliar y comprueba cuatro muestras GPU para detectar canales invertidos u orientación vertical incorrecta. Este modo se rechaza para una fuente de monitor. No se guardan capturas.

`callback_to_submit` mide desde la entrada al callback hasta el envío de comandos GPU; incluye readback, espera y upload. No mide adquisición anterior al callback, finalización GPU, presentación física, input ni red. La duración automática empieza tras inicializar la GPU y no se prolonga al pausar/reanudar. La inicialización y el tiempo de fuente activa se informan por separado.

Fuentes de API: [captura y control](https://docs.rs/windows-capture/2.0.1/windows_capture/capture/index.html), [buffer y stride](https://docs.rs/windows-capture/2.0.1/windows_capture/frame/struct.FrameBuffer.html), [selección de monitores](https://docs.rs/windows-capture/2.0.1/windows_capture/monitor/struct.Monitor.html).
