# Recepción de conexiones — Sprint 1

La recepción se inicia desde Inicio o desde Configurar P2P. El arranque rápido de Inicio comparte solo la pantalla del monitor 1, con H.264 software y los demás permisos desactivados. Configurar P2P permite elegir monitor, códec, relay y permisos antes de iniciar. El servidor se configura en Ajustes; el valor inicial es `http://127.0.0.1:21116`.

## Ciclo del host

- Sin `--accept-timeout-seconds`, la espera de autenticación no tiene límite. `--duration-seconds` empieza a contar al comenzar el video, después de autenticar.
- Un cliente incompatible o una OTP incorrecta no cierran el endpoint. Se conserva el contador de fallos y se espera la penalización progresiva: 5, 15, 30 y 60 segundos a partir del tercer fallo. El décimo bloquea y finaliza el host; para volver a compartir se inicia otro host.
- La presencia se renueva en un hilo independiente a un tercio del TTL, con un máximo de 40 segundos. Si falla, se reintenta cada 5 segundos y la UI deja de afirmar que la recepción está disponible. Una confirmación posterior recupera el estado.
- El token de propiedad es un secreto aleatorio independiente de la clave Ed25519. Se guarda cifrado con DPAPI junto a `--key-file`, con extensión `rendezvous-ID.vault`; sin ese argumento, usa `%LOCALAPPDATA%/CodeDesk/rendezvous-ID.vault`. No se incluye en logs ni reportes. El mismo archivo permite registrar inmediatamente el ID tras un cierre abrupto, incluso si su entrada anterior sigue vigente.
- Un registro creado por una versión anterior, sin token persistente, puede devolver 409 hasta que venza su TTL. No se sobrescribe una entrada cuyo token no se conoce.

## OTP y estado de la interfaz

Inicio y el formulario avanzado usan un único estado en memoria. Al consultar el proceso nativo se recupera la OTP normalizada que realmente recibió el host; así también se sincroniza una recarga de la interfaz. No se guarda en SQLite ni localStorage. Se bloquea su edición mientras el proceso está activo y la interfaz genera otra al finalizar el host.

Los eventos estructurados del proceso no contienen OTPs, tickets ni tokens. El shell calcula la recepción a partir de la confirmación del registro, su caducidad y la autenticación del peer:

| Estado | Significado |
| --- | --- |
| `starting` | Proceso iniciado, registro todavía sin confirmar |
| `waiting` | Registro confirmado y vigente; esperando un peer autenticado |
| `connected` | Autenticación completada; la renovación no devuelve la UI a espera |
| `unavailable` | Renovación fallida, registro caducado o consulta de estado no disponible |
| `error` | El proceso terminó con error; se conserva hasta detener o iniciar de nuevo |
| `stopped` | Recepción detenida |

La línea de Inicio refleja esos estados. Abrir el diálogo de conexión o escribir un ID no equivale a una conexión autenticada. El shell rechaza iniciar otro proceso P2P mientras haya uno activo; una consulta atrasada tampoco puede sobrescribir el estado de un arranque posterior.

## Verificación reproducible

`npm run test:sprint1` compila los ejecutables de Windows y ejecuta una prueba de 610 segundos de espera con un rendezvous local y patrón sintético. Comprueba presencia durante la espera, rechazo de una OTP incorrecta sin cerrar el host, reinicio inmediato con el mismo ID y video verificado por GPU tras autenticación correcta. El cierre abrupto del primer host deja deliberadamente su entrada activa para comprobar la persistencia del token. El informe es [benchmarks/sprint1.json](benchmarks/sprint1.json); los archivos temporales de credenciales se eliminan al terminar.

CI ejecuta la variante corta con `node scripts/test-sprint1.mjs --wait-seconds 5`. Esta variante no acredita diez minutos; la renovación también se comprueba por separado con TTL de 2 segundos en las pruebas Rust. Las pruebas Playwright de recepción usan una fixture IPC y comprueban la interfaz, no una webview Tauri real.

Resultado local de la prueba completa: 610,003 segundos disponibles, 16 confirmaciones de registro, OTP incorrecta rechazada sin finalizar el host y recuperación del mismo ID en 116 ms tras un cierre abrupto. La autenticación posterior y el render del patrón sintético también pasaron.

El alcance es Windows y procesos locales. La prueba no sustituye una sesión entre dos PCs en redes distintas. Al cerrar este sprint quedaron para el Sprint 2 la asociación persistente ID–clave en el servidor, los límites del rendezvous y el diálogo Aceptar/Rechazar.

Actualización posterior: esas funciones están implementadas en [Sprint 2](sprint2.md), con registro firmado, propiedad persistente y consentimiento nativo obligatorio. Los informes de diez minutos de este documento corresponden a la versión previa; la prueba corta actual también comprueba consentimiento y se guarda en `benchmarks/sprint2-smoke.json`.
