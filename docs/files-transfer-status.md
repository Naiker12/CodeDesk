# Estado real de transferencias de archivos

Archivos consulta el ciclo de vida P2P compartido. Iniciar el proceso no confirma
el envío: el viewer comunica eventos `CODEDESK_FILE_EVENT` por stderr, que el
shell recoge y expone en `get_p2p_status.transfer`.

- `connecting`: conexión/autenticación y autorización remota pendientes.
- `awaiting-receiver`: preparación del archivo y espera del receptor.
- `transferring`: bytes escritos al stream QUIC, incluido el offset de reanudación.
- `verifying`: todos los bytes enviados; falta la confirmación del receptor.
- `completed`: llegó `Complete { ok: true }` después de la verificación BLAKE3.
- `error` / `cancelled`: no se declara recepción completa.

La barra representa bytes enviados, no bytes ya verificados. El resultado incluye
el nombre del archivo original y se conserva al navegar por la app. Cerrar la
conexión no cambia un resultado confirmado. Cancelar corta el proceso dedicado
del viewer y conserva un resultado de cancelación; los parciales siguen sujetos
al mecanismo de reanudación existente.

Un proceso que termina sin confirmación se marca como error, incluso con código
de salida cero. Antes de interpretar su salida se drenan los eventos pendientes,
para no perder una confirmación final que ya llegó.

La recepción requiere carpeta no vacía y existente antes de iniciar el host. Se
comprueba en el modal, en el comando Tauri y en el host nativo; la ruta Tauri
rechaza archivos y enlaces simbólicos. El permiso sigue requiriendo el
consentimiento del host y los controles de acceso del receptor.

Pruebas: `e2e/files-transfer.spec.ts` cubre carpeta obligatoria, estados,
verificación al 100 %, rechazo y cancelación mediante una fixture IPC. Las
pruebas Rust cubren validación de destino, eventos y progreso de una
transferencia QUIC local con reanudación y verificación. Estas pruebas no
sustituyen la sesión entre dos PCs en redes distintas.

Validación local de esta corrección: build de escritorio correcto, Vitest 14/14,
dos escenarios nuevos de Playwright correctos y el escenario existente de
recepción correcto. Rust: desktop 9/9, infra-net 16/16 y viewer 19/19;
dos pruebas nativas interactivas del viewer permanecen ignoradas por diseño.
