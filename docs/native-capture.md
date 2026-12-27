# Prueba nativa de captura local

Requiere Windows con Windows Graphics Capture habilitado, una sesión de escritorio interactiva y GPU compatible con wgpu. Los errores de permisos o del driver se notifican; no se sustituyen por imágenes de ejemplo. No necesita conectar otro equipo.

## Desde la aplicación

```powershell
npm run desktop
```

En Inicio, pulsa **Probar vista local**. La ventana auxiliar abre en reposo. **Espacio** inicia o pausa el monitor 1; **Esc** termina. Pausar libera la fuente y limpia el último cuadro. Si se cierra el shell, también se termina su auxiliar.

La vista previa del navegador explica cómo iniciar la aplicación; no solicita permisos de captura del navegador.

## Solo el viewer

```powershell
npm run viewer
```

Lista los monitores y elige su índice (empieza en 1):

```powershell
npm run viewer -- --list-monitors
npm run viewer -- --monitor 1
```

Para una prueba de duración limitada y un informe de métricas:

```powershell
npm run viewer -- --monitor 1 --duration-seconds 5 --report docs/native-monitor-report.json
```

El plazo empieza después de preparar la GPU y no se reinicia al pausar. El informe contiene dimensiones, adaptador, tiempos y contadores. No contiene píxeles ni nombres de ventanas. No se escriben imágenes, grabaciones o audio, ni se envían datos por red.

## Comprobación GPU reproducible sin capturar el escritorio

```powershell
npm run viewer -- --test-pattern --verify-render --duration-seconds 3 --report docs/native-pattern-report.json
```

El patrón tiene cuatro cuadrantes de color y una marca móvil central. La comprobación renderiza con el shader real y lee muestras de una textura auxiliar para verificar colores y orientación. Debe producir `gpu_pattern_verified: true` y terminar con código 0. La comprobación solo acepta la fuente sintética. También se ejecuta en CI; la captura del monitor se valida localmente.

## Alcance de las mediciones

- `frames_received`: cuadros publicados por la fuente.
- `pending_frames_overwritten`: cuadros pendientes reemplazados por uno más reciente.
- `frames_submitted`: cuadros nuevos enviados a render y entregados a `present()`; no garantiza cuándo los mostró físicamente el monitor.
- `capture_active_seconds`: tiempo con la fuente solicitada/activa, incluyendo su arranque y excluyendo pausas.
- `gpu_initialization_seconds`: preparación de ventana y GPU, separada del plazo de prueba.
- `mean_callback_to_submit_ms` y `max_callback_to_submit_ms`: edad desde la entrada al callback hasta enviar comandos GPU. Incluyen copia por CPU, espera y upload. **No son latencia de extremo a extremo.**
- `first_frame_after_start_ms`: espera desde la primera solicitud de captura hasta entregar el primer cuadro a `present()`.

El modo directo usa RGBA8 con readback CPU y upload GPU. `--codec h264` agrega codificación/decodificación software y render I420 en shader. Descarta cuadros crudos antes del encoder o imágenes después del decoder; conserva todos los paquetes H.264 entre ambos. No implementa conexión remota, audio ni input. Las metas de 60 FPS y menos de 50 ms de extremo a extremo siguen pendientes. Las cifras debug no son un benchmark de producción.

Si Windows niega acceso a captura dentro de un entorno aislado, ejecútalo en tu sesión normal con permiso de captura. En esta máquina se observó el rechazo dentro del sandbox y funcionamiento en la sesión interactiva. No desactives protecciones ni uses elevación de administrador como requisito del producto.

Implementación de captura basada en las [APIs documentadas de windows-capture 2.0.1](https://docs.rs/windows-capture/2.0.1/windows_capture/).

## Códec y mediciones

`npm run viewer -- --monitor 1 --codec h264 --bitrate-kbps 8000` inicia la captura del monitor con circuito H.264. Sin `--monitor`, se espera a Espacio. Para generar un informe, añade `--duration-seconds 5 --report docs/monitor-h264.json`.

Prueba sintética completa: `npm run viewer -- --test-pattern --pattern-size 1920x1080 --fps 30 --codec h264 --verify-render --duration-seconds 5`. Comparación automática: `npm run benchmark:video`.

`--fps` fija el reloj sintético y la tasa nominal del encoder; no limita la captura WGC. El encoder puede saltar cuadros para atender el bitrate solicitado. No hay adaptación automática a red. La CLI configura bitrate y FPS al arrancar. El adaptador soporta solicitud de IDR, cambios de resolución y reinicio para cambiar bitrate.

`pipeline_runs` separa los tiempos de readback, copia, espera, conversión, encode y decode/empaquetado. Los percentiles usan las últimas 4096 muestras; medias y máximos abarcan toda la ejecución. Cada reanudación crea un circuito nuevo. H.264 usa I420 4:2:0 con pérdidas y puede reducir nitidez en bordes de color. Las cifras de compresión de un patrón simple no representan escritorios reales. Consulta [rendimiento](video-performance.md).

## Encoder por hardware de Windows

`npm run viewer -- --codec h264-hw` abre el viewer sin empezar la captura; pulsa Espacio. Para empezar explícitamente desde CLI: `npm run viewer -- --monitor 1 --codec h264-hw`. También está disponible en el selector **H.264 · hardware** del shell.

Se exige un MFT de hardware H.264; no se cambia a software en silencio. El informe muestra `encoder_backend` (nombre real del MFT) y `decoder_backend` (OpenH264 software). La conversión de entrada se llama ahora `input_color_conversion` y en este modo incluye RGBA→I420→NV12. La captura sigue copiando por CPU, por tanto no es zero-copy.

Diagnóstico sin capturar pantalla: `cargo run -p codedesk-infra-codec --example hardware_probe`. Compara patrón y monitor con `npm run benchmark:hardware`; cada captura dura cinco segundos y guarda solo métricas. Más detalles y resultados en [hardware H.264](hardware-h264.md).
