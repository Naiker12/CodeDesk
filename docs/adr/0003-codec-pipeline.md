# ADR 0003 — H.264 local y render I420

Estado: implementado como circuito local opcional.

Se usa OpenH264 0.9.10, compilado desde fuentes mediante el crate oficial `openh264`, para codificar y decodificar H.264 Annex-B. Es una implementación **por software**, no un codificador de hardware. No requiere FFmpeg instalado ni descarga bibliotecas de códec durante la ejecución. El modo directo sigue disponible con `--codec raw`.

El encoder usa contenido de pantalla en tiempo real, perfil Baseline, complejidad baja, un hilo, bitrate solicitado y fotogramas IDR cada dos segundos nominales. Puede saltar cuadros para controlar la tasa; los saltos se cuentan. `set_bitrate` recrea el encoder y por tanto reinicia referencias y produce un nuevo IDR. El adaptador permite pedir un IDR, y reinicializa la conversión al cambiar resolución. La CLI configura bitrate y FPS al arrancar; no implementa todavía adaptación automática a la red.

```text
captura → último RGBA → worker: RGBA a I420 → encoder → paquete H.264
                                                    ↓
viewer GPU ← último I420 ← decoder ← todos los paquetes en orden
```

El hilo de UI recibe imágenes procesadas, nunca ejecuta conversión o códec. Hay un slot por etapa y buffers reciclados. Se pueden reemplazar imágenes crudas antes del encoder o imágenes después del decoder. **No se descartan paquetes H.264 entre encoder y decoder**, ya que un P-frame puede ser referencia de otro. Todavía no existe transporte ni recuperación ante pérdida de paquetes.

El render sube tres texturas `R8Unorm` Y/U/V y convierte BT.601 de rango limitado en el shader. Esto evita una conversión adicional a RGBA en CPU y sube 1,5 bytes/píxel en lugar de 4 (62,5 % menos por imagen del mismo tamaño). El destino sRGB recibe valores lineales. La prueba sintética verifica canales y orientación después del circuito H.264 y del shader, con una tolerancia mayor para el códec con pérdidas.

Optimizaciones adicionales: generador sintético por plantilla y copia de memoria, reloj con plazos absolutos, copia contigua de filas cuando no hay padding, conservación de buffers inicializados y dependencias del códec optimizadas también en builds debug. No se usa `target-cpu=native`. NASM es opcional según el build de OpenH264; no se instala automáticamente.

Se validan dimensiones pares hasta 4096, longitudes RGBA/I420, tamaño de paquete y coherencia de resolución antes/después de decodificar. Estas comprobaciones son para el circuito de paquetes producidos localmente; no hacen del decoder una frontera de seguridad para tráfico no confiable. Los futuros mensajes de red necesitan límites, autenticación, aislamiento y pruebas propias.

Los percentiles corresponden a las últimas 4096 muestras por etapa; las medias y máximos abarcan toda la sesión. Los informes distinguen readback, copia, espera de cola, RGBA→I420, encode, decode/empaquetado y upload. `callback_to_submit` no mide finalización GPU, presentación física ni red. La duración de la fuente incluye arranque/parada; el tiempo total también incluye inicialización de la GPU.

ADR 0004 añade un encoder Media Foundation por hardware. Quedan pendientes: decodificación hardware, texturas compartidas sin readback CPU, escalado/calidad adaptativos, paquetes de transporte, medición input-to-photon y pruebas de interoperabilidad entre equipos.

API consultada: [OpenH264](https://docs.rs/openh264/latest/openh264/), [configuración del encoder](https://docs.rs/openh264/latest/openh264/encoder/struct.EncoderConfig.html), [salida del decoder](https://docs.rs/openh264/latest/openh264/decoder/struct.DecodedYUV.html).
