# ADR 0004 — Encoder H.264 por hardware con Media Foundation

Estado: implementado y probado en Windows con Intel Quick Sync. La decodificación continúa en OpenH264 por software.

## Selección explícita

`--codec h264-hw` enumera exclusivamente `MFT_ENUM_FLAG_HARDWARE` con salida H.264. No usa el encoder software de Microsoft ni sustituye el backend en silencio. Si no hay hardware compatible, la prueba termina con error. Los informes registran el nombre de la transformación activada y el backend de decodificación por separado. `--codec h264` conserva OpenH264 para comparación.

El backend se crea dentro del worker de video. Inicializa COM MTA y Media Foundation, negocia H.264 Baseline de salida y NV12 de entrada, solicita baja latencia y exige cero B-frames. Bitrate, resolución, proporción de píxel y espacio de color BT.601 limitado se expresan en los media types. La preferencia de control de tasa LowDelayVBR y el tamaño nominal de GOP se envían si el driver los admite; no se presenta su aceptación como garantizada.

## Eventos y cierre

El encoder asíncrono se desbloquea con `MF_TRANSFORM_ASYNC_UNLOCK`. Se respetan los créditos de `METransformNeedInput` y los avisos `METransformHaveOutput`. Los cambios de formato de salida se renegocian con un máximo de tres intentos; se espera un nuevo evento de salida después de renegociar. Cada espera de eventos tiene un límite de dos segundos. Un driver que necesite almacenar más cuadros antes de producir el primero se rechaza por timeout en este adaptador de baja latencia, en lugar de acumular una cola.

Los eventos se consultan sin bloqueo, con esperas de 1 ms solo en el worker; la UI no ejecuta esas llamadas. Los métodos COM del propio driver pueden bloquear fuera de nuestro control. Los objetos se mantienen en el hilo que los creó mediante un marcador `!Send`; no se agregan implementaciones `unsafe Send`. Se libera el transform y su activación antes de cerrar MF/COM. Se envían fin de stream, flush y cierre al terminar o cambiar resolución.

El adaptador valida dimensiones, longitudes, timestamp, tamaño de salida y capacidad de los buffers antes de copiar. Se comprueba que el timestamp de salida corresponda al cuadro enviado, para no atribuir métricas a otro cuadro. Las referencias COM de `MFT_OUTPUT_DATA_BUFFER` y los arrays devueltos por `MFTEnumEx` se liberan explícitamente. Los límites no sustituyen la seguridad del driver del sistema.

## Copias y límites

El recorrido actual es captura RGBA CPU → I420 → NV12 CPU → sample MF → encoder hardware → H.264 → OpenH264 software → I420 → GPU de render. Se reutilizan los buffers de conversión y se optimiza también el adaptador Rust en builds debug. Todavía no se comparten texturas D3D11 entre captura, encoder y renderer; no es zero-copy. El siguiente paso es integrar superficies GPU y decodificación hardware, manteniendo el camino local medible.

## Pruebas

La prueba de driver `hardware_roundtrip_resize_and_restart` está ignorada en CI normal porque requiere hardware. Se ejecuta explícitamente con `cargo test -p codedesk-infra-codec -- --include-ignored`. Comprueba IDR, P-frames, timestamps, dimensiones, luma, cambio de resolución y recreación de la sesión. La sonda `cargo run -p codedesk-infra-codec --example hardware_probe` enumera los encoders y hace un circuito sintético sin capturar ni grabar.

Fuentes: [MFTs asíncronos](https://learn.microsoft.com/en-us/windows/win32/medfound/asynchronous-mfts), [MFTEnumEx](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mftenumex), [H.264 encoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder).
