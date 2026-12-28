# Revisión del estado actual de CodeDesk v0.2.1

Base inspeccionada: commit `18e98de`, más los cambios de trabajo presentes durante la revisión. El repositorio continúa recibiendo cambios; esta revisión describe esa instantánea y no es una auditoría de seguridad independiente.

## Qué ya existe

- Captura WGC, H.264 hardware D3D11, decodificación DXVA y ruta GPU sin copias de imágenes por CPU.
- Host persistente, renovación de presencia, OTP compartida, consentimiento nativo, indicador y corte de sesión.
- Registro firmado del rendezvous, propiedad ID–clave persistente y límites de recursos.
- Instrumentación de latencia/FPS/ruta QUIC, sondas visuales y scripts de medición.
- Reconexión, cambio de monitor en sesión y barra flotante nativa.
- Política y bóveda DPAPI del agente, verificador desatendido/TOTP, auditoría y Named Pipe restringido.
- Landing, descargas por plataforma, empaquetado, actualizador Tauri, clave pública y generación de `latest.json`.
- Protocolo vigente `codedesk/5`; versión local `0.2.1`.
- Fase 0 Android en el árbol de trabajo: núcleo Rust/UniFFI, validadores FFI y workflow arm64; todavía sin APK ni conexión desde el teléfono.

No corresponde volver a proponer estas piezas como funcionalidades ausentes. Lo pendiente se concentra en cerrar integraciones, distribución y validación real.

## Hallazgos y trabajo pendiente

Corrección posterior: los dos hallazgos de Archivos descritos abajo se han
abordado en el árbol de trabajo. Véase [estado de transferencias](files-transfer-status.md)
para el comportamiento nuevo y sus comprobaciones. Los párrafos siguientes
conservan el diagnóstico de la instantánea revisada.

### P1 — Archivos muestra «Enviado» antes de que termine la transferencia

`apps/desktop/src/features/files/FilesPage.tsx:173` asigna `setSendOutcome('sent')` inmediatamente después de `connectPeer()`. Esa llamada solo confirma el lanzamiento del proceso viewer; aún puede faltar encontrar el host, autenticar, obtener consentimiento o transferir bytes. `railLabel` en la línea 127 ya muestra «Enviado» y se dibuja un check.

El viewer sí emite `CODEDESK_FILE_SENT` al finalizar, pero lo hace por stdout (`apps/viewer/src/remote.rs:1083`), y el shell descarta stdout en `apps/desktop/src-tauri/src/local_viewer.rs:139`. La UI no está esperando esa confirmación ni recibiendo progreso real del archivo.

Acción: transmitir eventos acotados de transferencia al shell y la UI; separar iniciado, esperando consentimiento, transfiriendo, completado, cancelado y error. Mostrar «Enviado» únicamente después de la confirmación del receptor/verificación. Cubrir la denegación de consentimiento, fallo de autenticación y error a mitad de envío sin falsos éxitos.

### P1 — Se concede permiso de archivos sin tener receptor configurado

`apps/desktop/src-tauri/src/local_viewer.rs:620` permite `allow_files = true` con `receive_dir = None`. El modal también lo envía así cuando la carpeta está vacía. En cambio, `apps/viewer/src/remote.rs:381` solo inicia `start_file_receiver` dentro de `if let Some(dir)`. El peer puede recibir el permiso de archivos y no encontrar ningún receptor que acepte su stream.

Acción: exigir carpeta válida antes de habilitar el permiso o implementar una selección de destino posterior con un receptor activo. Si no hay receptor, no anunciar ese permiso. Esto se deduce del código; no se guardaron archivos de usuarios para reproducirlo.

### P1 — Sprint 5 todavía no es un servicio elevado/desatendido operativo

Actualización posterior: se añadió arranque real supervisado con
`CreateProcessAsUserW`, entrada SCM y contexto SAS con identidades reales del
host. Véase [Sprint 5](sprint5.md). La validación LocalSystem/UAC en VM y la
integración de `UnattendedVerifier` siguen pendientes; el texto siguiente
describe la implementación anterior a esta corrección.

`apps/agent/src/service.rs:150` procesa `RequestElevatedHost`, pero el resultado guarda un `LaunchPlan`, marca `active_session = true` y devuelve `Ok` sin lanzar un proceso. No se encontró integración de `CreateProcessAsUserW` ni del despachador de servicios Windows. El propio `docs/sprint5.md:46` conserva esas tareas como pendientes.

Además, `UnattendedVerifier` existe en `apps/agent/src/unattended.rs:313`, pero sus usos se limitan al módulo y sus pruebas; no está conectado al flujo de conexiones del viewer. `SendSas` en `service.rs:215` construye una sesión con IDs fijos (`100000001`, `100000002`), en lugar de recibir una sesión remota autenticada real. Los IDs fijos se eliminaron del host principal; persisten en este camino experimental del agente.

Acción: mantener el agente desactivado por defecto. Conectar arranque real, ciclo de servicio, identidad/sesión autenticada, revocación y verificador desatendido antes de declarar UAC, Winlogon o acceso desatendido listos. Probar en VM aislada, no habilitar privilegios para satisfacer una prueba local.

### P1 — El cierre del pipe del agente puede quedar bloqueado

Actualización posterior: el pipe utiliza OVERLAPPED, cancelación y plazos;
se añadieron pruebas Windows de parada con clientes bloqueados. El párrafo
siguiente conserva el diagnóstico original.

`apps/agent/src/service.rs:374` utiliza `ConnectNamedPipe(..., None)` y después `ReadFile(..., None)` de forma síncrona. La bandera de parada se consulta fuera de esas llamadas. No aparece una cancelación de la operación pendiente que garantice detener el servidor mientras espera un cliente o un cuerpo incompleto. El plazo indicado al crear el pipe no sustituye esa cancelación.

Acción: integrar I/O cancelable y comprobar parada durante conexión y lectura pendientes, además del arranque/parada mediante el administrador de servicios. Es un requisito operativo antes de instalar el agente como servicio.

### P1 de validación — Falta cerrar la prueba entre dos PCs

`docs/sprint3.md:96` deja explícitamente pendiente la sesión en redes distintas. `docs/sprint4.md:55` conserva la validación con dos monitores físicos y reconexión ante una caída real de Wi-Fi/NAT.

La instrumentación y los benchmarks locales ya están implementados; falta evidencia de ejecución en ese entorno. Los informes de loopback no acreditan comportamiento WAN, captura de dos pantallas físicas ni latencia óptica de entrada a pantalla.

Acción: completar una matriz PC A/PC B con patrón y monitor, ruta directa/relay, FPS e intervalos, latencia de sondas, pérdida/backpressure, audio/portapapeles/archivos, reconexión y corte de sesión. Archivar informes de ambas PCs sin secretos ni capturas privadas.

### P2 — CI y documentación no cubren todavía todo lo añadido

- `.github/workflows/ci.yml:16` construye desktop, pero no la landing; faltan `build:landing`, Clippy y Cargo Deny como comprobaciones continuas.
- `docs/validation.md:10` conserva cifras de pruebas de Sprints 1–2.
- `docs/phase-verification.md` sigue presentando agente/desatendido como piezas aún por empezar.
- `docs/release-and-testing.md:7` declara `0.2.0` como versión actual, frente a `0.2.1` en los manifiestos locales.
- La clave y la firma del actualizador ya están configuradas. La prueba de actualización de un Windows limpio y la firma Authenticode del ejecutable siguen requiriendo validación aparte.
- `useLatestRelease.ts:450` ya resuelve descargas mediante caché, snapshot del build y consulta a GitHub; `pages.yml` genera ese snapshot. Mi observación inicial de que la landing siempre entregaba v0.1.0 era incorrecta. Solo el respaldo estático sigue en v0.1.0: se utiliza si no hay caché ni snapshot válido y falla la consulta. Conviene actualizar ese respaldo o mostrar el enlace a la última release en ese caso.

### Android — Fase 0 presente, funcionamiento móvil pendiente

`apps/mobile-core/src/lib.rs` exporta información de compilación y normalización de destino; no abre conexiones. El workflow nuevo compila la biblioteca Android y genera Kotlin. `docs/android-phase-0.md` distingue correctamente el código añadido de una ejecución CI validada: esta revisión no acredita un artefacto arm64 publicado.

El siguiente paso móvil es cargar la biblioteca desde una app Kotlin/Compose en un teléfono, integrar identidad protegida, conexión/cancelación y consentimiento del PC. MediaCodec, video, gestos y teclado siguen siendo fases posteriores. No corresponde presentar el núcleo actual como cliente Android funcional.

## Orden recomendado

1. Corregir estado real de Archivos y validar carpeta/receptor antes de conceder el permiso.
2. Verificar instalación/actualización de los artefactos publicados; actualizar el respaldo estático de descargas.
3. Ejecutar la matriz real de dos PCs para cerrar Sprints 3 y 4 con evidencia.
4. Completar la integración y parada cancelable del agente; enlazar SAS y desatendido a una sesión autenticada real.
5. Actualizar documentación y ampliar CI a landing/Clippy/Cargo Deny.

## Comprobaciones de esta pasada

- Build desktop: correcto; aviso de tamaño del bundle principal.
- Build landing: correcto.
- Vitest: 14/14.
- Playwright: 8/8; la fixture de recepción no implementa la consulta del actualizador y genera un aviso de consola, aunque el escenario pasa.
- Rust workspace: la ejecución iniciada durante la revisión terminó correctamente. Tras corregir Archivos también pasaron desktop 9/9, infra-net 16/16 y viewer 19/19 (dos pruebas interactivas ignoradas). El núcleo Android se añadió durante la ejecución inicial y no quedó incluido; requiere su comprobación propia con `--locked` y el workflow arm64.
- No se instalaron servicios, no se habilitó UAC/SAS, no se publicaron releases y no se probó una segunda PC.

Fuentes públicas consultadas (solo metadatos y manifiesto):
- [Metadatos de la última release](https://api.github.com/repos/Naiker12/CodeDesk/releases/latest)
- [Manifiesto del actualizador](https://github.com/Naiker12/CodeDesk/releases/latest/download/latest.json)
