# Sprint 2 — consentimiento, indicador y rendezvous

## Conexiones entrantes

La OTP autentica a los dos peers, pero ya no autoriza por sí sola el acceso. Tras verificar la confirmación SPAKE2 del cliente, el host envía `ConsentPending` y abre una ventana nativa con la identidad Ed25519 completa y los permisos efectivos, limitados tanto por lo solicitado como por la configuración local. Todavía no se inicia captura, audio, archivos ni controles.

La ventana tiene **Aceptar** y **Rechazar**, con el foco inicial en Rechazar. Cerrar o dejar pasar 60 segundos deniega la solicitud. La UI de Inicio muestra «Solicitud entrante»; abrir un diálogo o escribir un ID no representa consentimiento. El viewer espera hasta 75 segundos la decisión del host.

Antes de conceder acceso, la ventana nativa debe estar visible. Al aceptar se convierte en un indicador superior permanente con la identidad, los permisos y **Terminar sesión**. Cerrar el indicador, ocultarlo/minimizarlo o pulsar Terminar detiene el host. La aplicación de escritorio muestra además un aviso de sesión activa con su propio botón de corte. El indicador nativo funciona aunque la interfaz React esté minimizada; no depende de la webview.

Rechazar o desconectarse durante la autorización devuelve al host a espera. El callback de consentimiento es obligatorio en la API pública del transporte; los helpers de aceptación automática del transporte solo existen dentro de las pruebas Rust. `--test-consent accept|reject` está limitado por el parser a un host de patrón sintético y no puede utilizarse con captura de monitor. Los scripts automatizados lo usan para probar sus circuitos sin conceder acceso al escritorio.

Las sesiones de pantalla, archivos y audio usan ahora las identidades completas autenticadas por iroh, mediante `Session::request_authenticated`. Los IDs públicos de nueve cifras siguen siendo direcciones de búsqueda y etiquetas de interfaz. No se sustituyen por números fijos ni por un hash truncado para autorizar una sesión.

## Registro firmado y propiedad persistente

El cliente solicita un challenge con `POST /v2/challenge` indicando ID público y clave pública Ed25519. El servidor genera un nonce aleatorio de 32 bytes, válido durante 30 segundos y utilizable una sola vez. El registro firma con la biblioteca Ed25519 existente el ID, el ticket completo, el token de borrado, la clave y el challenge, con separación de dominio y longitudes explícitas.

`POST /v1/register` exige esa firma. Rechaza registros antiguos sin firma, challenges caducados/repetidos y tickets cuyo EndpointId no corresponde a la clave firmante. Cada renovación obtiene un challenge nuevo. El host necesita `--key-file` para conservar la misma identidad Ed25519 entre arranques; la app de escritorio ya lo proporciona.

El servidor guarda la asociación ID–clave en SQLite, separada de la presencia en memoria. Caducar o eliminar la presencia nunca libera la propiedad. Un reinicio del servidor tampoco la pierde. El primer registro válido reclama el ID; otro firmante recibe 409 incluso si el propietario está desconectado. Esta política es de primer registro: no demuestra que un ID nunca usado pertenezca de antemano a un equipo determinado. Si se pierde la clave privada, no existe recuperación automática que permita sobrescribir al propietario.

El token de propietario se conserva como credencial para borrar presencia, pero ya no basta para registrar ni cambiar la clave del ID. La clave privada nunca se envía al servidor. Debe usarse HTTPS fuera de loopback: el servidor sigue siendo un punto de confianza para la búsqueda inicial y ve los tickets de conectividad.

El binario acepta `--state RUTA` (por defecto `codedesk-rendezvous.sqlite`). Docker guarda este archivo en `/data/ownership.sqlite`, dentro del volumen persistente `rendezvous_data`. Hay que preservar y respaldar esta base; borrar el volumen elimina las asociaciones. No se despliega nada automáticamente con este cambio.

## Límites del servidor

| Recurso | Límite |
| --- | --- |
| Conexiones simultáneas | 128 globales; 8 por IP TCP |
| Presupuesto por IP | Ráfaga de 120 unidades, recuperando 1 por segundo |
| Coste | 1 por conexión; presencia añade una unidad por ID consultado |
| IPs rastreadas | 8192; solo se desalojan entradas inactivas antiguas |
| Challenges pendientes | 4096 globales; 64 por IP TCP, con caducidad de 30 segundos |
| Presencias | 10 000; TTL predeterminado 120 segundos |
| Propietarios persistentes | 100 000 |
| Solicitud / ticket / lote de presencia | 8 KiB / 4 KiB / 50 IDs |
| Tiempo de atención HTTP | 5 segundos |

Una consulta de presencia sin presupuesto recibe 429. Cuando se supera la admisión de conexiones se cierra el socket antes de crear otra tarea. No se confía en `X-Forwarded-For` ni en cabeceras de identidad que un cliente pueda falsificar: detrás de Caddy los clientes comparten los límites de la IP del proxy. Son valores conservadores para el despliegue pequeño actual, no una garantía frente a ataques distribuidos ni una prohibición absoluta de enumerar IDs.

El parser también rechaza `Transfer-Encoding`, `Content-Length` duplicado/inválido, cuerpos incompletos y datos extra. Se atiende una sola solicitud por conexión.

## Compatibilidad y verificación

El protocolo de sesión pasó en Sprint 2 a versión 2 (`codedesk/2`), luego a `codedesk/3` en [Sprint 3](sprint3.md), `codedesk/4` en [Sprint 4](sprint4.md) y actualmente `codedesk/5` (metadatos reportados en `Hello` para el diálogo de consentimiento), conservando todos los controles de consentimiento. Hay que actualizar ambos extremos; se rechazan las versiones 1–4. También se deben actualizar juntos cliente y rendezvous para los registros firmados. La versión antigua no tenía propiedad persistente del servidor: el primer registro firmado debe hacerse desde el equipo legítimo.

Las pruebas comprueban bloqueo hasta consentimiento, rechazo seguido de nueva conexión, preservación de permisos, identidad completa, firmas alteradas, ticket de otra clave, challenge usado/caducado, persistencia tras caducidad/borrado/reinicio y límites HTTP/concurrencia. La prueba nativa de Windows comprueba visibilidad, Rechazar, caducidad, Aceptar y Terminar sin capturar monitor ni audio:

```powershell
cargo test -p codedesk-viewer native_consent_indicator_reject_accept_and_stop -- --ignored --nocapture
cargo build -p codedesk-viewer -p codedesk-rendezvous
node scripts/test-sprint1.mjs --wait-seconds 5
```

La prueba de procesos usa rendezvous e iroh reales en loopback: rechaza una OTP incorrecta, rechaza una OTP correcta cuando se deniega consentimiento, recupera el mismo ID tras cierre abrupto y verifica video sintético tras aceptar. Informe: [benchmarks/sprint2-smoke.json](benchmarks/sprint2-smoke.json). Playwright comprueba el indicador de la interfaz mediante fixture IPC; no sustituye una sesión entre dos PCs ni una interacción completa con Tauri. Docker y los drivers de otras GPUs no se validan con estas pruebas.
