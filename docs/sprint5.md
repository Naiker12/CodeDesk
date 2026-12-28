# Sprint 5 — Servicio `codedesk-agent`, UAC y acceso desatendido

Implementación en [apps/agent/](../apps/agent/) coordinada con el heartbeat del host en `apps/viewer`. No instala servicios Windows, no modifica el registro ni desactiva UAC automáticamente.

## Regla de seguridad

> El acceso desatendido, la elevación UAC y el envío de `Ctrl+Alt+Supr` (`SendSAS`) **permanecen apagados por defecto** (`false`). El indicador visible (`require_visible_banner`) es estructuralmente obligatorio (`true`): el archivo de política rechaza cualquier campo desconocido que intente desactivarlo.

## Qué se implementó

| Módulo | Función |
| --- | --- |
| [policy.rs](../apps/agent/src/policy.rs) | Política persistente `policy.json` (versión 1, `deny_unknown_fields`, fail-closed ante archivos corruptos o enlaces simbólicos). Allowlist explícita de claves públicas Ed25519 completas (64 hex, comparación en tiempo constante). Sin allowlist no se admite acceso desatendido. Permisos máximos (`Permissions::VIEW` por defecto) y duración máxima (`1..=480` min). |
| [unattended.rs](../apps/agent/src/unattended.rs) | Bóveda cifrada con **Windows DPAPI** (`CRYPTPROTECT_UI_FORBIDDEN`, `LocalFree`; `--machine-scope` opcional para cuentas de servicio). Contraseña permanente de 12–128 bytes almacenada solo como verificador **PBKDF2-HMAC-SHA256** (salt CSPRNG de 32 bytes, 210 000 iteraciones, comparación en tiempo constante). **TOTP RFC 6238** obligatorio por defecto (`require_totp: true`) con protección anti-replay (`last_totp_step` persistido en la bóveda). Limitación progresiva con `AuthRateLimiter` y errores genéricos anti-oráculo. |
| [audit.rs](../apps/agent/src/audit.rs) | Log JSONL local acotado (rotación a `.1` al llegar a 2 MiB), sanitización de caracteres de control, filtrado de `peer_id` inválidos y redacción de líneas con `otp`/`password`/`totp`/`secret`/`token`. |
| [protocol.rs](../apps/agent/src/protocol.rs) | Protocolo IPC binario versionado (`\\.\pipe\codedesk-agent-v1`, máx. 4096 bytes) con prefijo `u32 LE` validado antes de asignar memoria. `RequestElevatedHost` exige `PERM_VIEW`. No transporta contraseñas, OTPs, secretos TOTP ni comandos shell. |
| [sas.rs](../apps/agent/src/sas.rs) | Adaptador `sas.dll!SendSAS(false)` protegido por política (`allow_sas`), permiso `Action::Input` de sesión activa y cooldown de 3 s. Devuelve error explícito cuando se invoca sin privilegios de servicio o sin `SoftwareSASGeneration`. |
| [service.rs](../apps/agent/src/service.rs) | Arranque supervisado real, estado de sesión basado en heartbeat autenticado y Named Pipe asíncrono/cancelable. ACL **SDDL `D:P(A;;GA;;;SY)(A;;GA;;;BA)`**, clientes remotos rechazados. |
| [launcher.rs](../apps/agent/src/launcher.rs) | `CreateProcessAsUserW`, token primario elevado dirigido a la sesión de consola, escritorio visible `winsta0\default`, proceso suspendido hasta asignarlo a un Job Object con kill-on-close. No hay shell ni herencia de handles entre sesiones. |
| [host_runtime.rs](../apps/agent/src/host_runtime.rs) | `host.json` local, identidad DPAPI persistente, OTP por arranque, heartbeat con identidades Ed25519 reales/permisos concedidos, límite de duración y limpieza al detener. |
| [windows_service.rs](../apps/agent/src/windows_service.rs) | Despachador SCM y controles STOP/SHUTDOWN; Ctrl+C en modo consola. No registra el servicio automáticamente. |
| [pipe.rs](../apps/agent/src/pipe.rs) | Conexión, lectura exacta y escritura con OVERLAPPED, `CancelIoEx` y drenaje de cancelación. Plazos de petición/respuesta de 5 segundos. |
| [desktop.rs](../apps/agent/src/desktop.rs) | Detección de escritorio activo (`default` vs `winlogon`/UAC), `is_secure_desktop()` y mapeo canónico `winsta0\default` / `winsta0\winlogon`. |
| [main.rs](../apps/agent/src/main.rs) | CLI completa: `--status`, `--state-dir`, `--policy-init`, `--allow-peer`, `--revoke-peer`, `--enroll-unattended --password-file`, `--revoke-unattended`, `--run-pipe`, `--print-service-spec`. |

## Uso de la CLI (sin instalar servicio)

```powershell
# Ver estado actual (JSON sin secretos)
cargo run -p codedesk-agent -- --status

# Inicializar política segura en una carpeta controlada
cargo run -p codedesk-agent -- --state-dir C:\ProgramData\CodeDesk\agent --policy-init

# Autorizar una identidad Ed25519 completa (64 hex)
cargo run -p codedesk-agent -- --state-dir C:\ProgramData\CodeDesk\agent --allow-peer <HEX64>

# Aprovisionar bóveda DPAPI (sin pasar contraseñas por línea de comandos)
cargo run -p codedesk-agent -- --state-dir C:\ProgramData\CodeDesk\agent --enroll-unattended --password-file C:\ruta\segura\pw.txt --label MiPC

# Ver comandos manuales para registrar o eliminar el servicio Windows (no ejecuta nada)
cargo run -p codedesk-agent -- --print-service-spec
```

Elimina el archivo temporal de contraseña inmediatamente después de `--enroll-unattended`.

## Pendiente antes de uso real con UAC / pantalla de inicio de sesión

1. Cerrar la revisión/validación de seguridad de Sprints 1–4 y ejecutar pruebas reales entre dos PCs en redes distintas.
2. Validar en VM el arranque elevado y desde LocalSystem/Sesión 0 ya implementado. Las solicitudes inician en `winsta0\default` para mostrar consentimiento; no se declara soporte de captura/control de Winlogon ni cambio automático al escritorio seguro UAC.
3. Conectar el flujo de sesión de `apps/viewer` con `UnattendedVerifier` y con el Named Pipe del agente una vez terminado el Sprint 4 (manteniendo el protocolo unificado en `codedesk/5`).
4. Migrar el KDF de contraseña de PBKDF2-HMAC-SHA256 a Argon2id cuando se apruebe añadir la dependencia al workspace.
5. Probar en una VM Windows aislada la instalación manual del servicio (`LocalSystem`), el escritorio UAC y `SoftwareSASGeneration` (`SendSAS`).

## Arranque elevado y estado real

El agente requiere un binario y directorios no modificables por cuentas no
privilegiadas. Comprueba propietario, DACL y ausencia de puntos de reanálisis en
las rutas. La carpeta de estado y `host.json` también deben impedir la lectura de
secretos por cuentas normales. Los propietarios/escritores admitidos son SYSTEM,
Administradores y TrustedInstaller. No modifica ACL automáticamente.

Instala los binarios del agente y viewer en una carpeta protegida, por ejemplo
`C:\Program Files\CodeDesk`. El viewer debe incluir esta versión del soporte de
heartbeat. En la carpeta de estado protegida, crea `host.json`:

```json
{
  "deviceId": "<ID_REAL_DE_9_DIGITOS>",
  "rendezvousUrl": "https://<TU_SERVIDOR>",
  "receiveDir": null
}
```

`receiveDir` es obligatorio si la solicitud concede archivos: debe ser una
carpeta absoluta existente y protegida. `host.key` mantiene la identidad DPAPI;
`host-otp.txt` contiene una OTP nueva por arranque y se elimina al detener o fallar
el host. Solo un operador local autorizado debe leerla y compartirla. No se
incluye en argumentos, respuestas IPC ni auditoría. La identidad pertenece a la
cuenta que ejecuta el agente; cambiar de Administrador a LocalSystem requiere
aprovisionar su estado DPAPI bajo esa cuenta.

`allow_elevation` sigue en `false` por defecto. Con la política local habilitada,
una solicitud IPC `RequestElevatedHost` crea realmente el proceso; solo devuelve
`Ok` si la creación y supervisión tuvieron éxito. Un segundo host se rechaza.
`QueryStatus.active_session` permanece falso hasta que el host informe una
conexión autenticada y aceptada. No equivale a «proceso iniciado».

SAS utiliza exclusivamente esa sesión: identidades Ed25519 completas, permisos
realmente concedidos y heartbeat de menos de 2 segundos del host administrado.
No acepta IDs/permisos declarados por un cliente IPC. Rechazo, desconexión,
heartbeat incompleto/caducado, salida del proceso o parada revocan el contexto.
No construye sesiones con IDs de ejemplo.

El proceso tiene un límite total desde su arranque según `max_session_minutes`;
también se limita la espera inicial. Detener el agente termina el host y limpia
los archivos efímeros. Un Job Object evita dejar el host vivo tras una caída del
agente. Después de un cierre abrupto puede quedar una OTP antigua en el disco
protegido: el siguiente arranque la reemplaza y nunca la reutiliza.

`--run-pipe` se ejecuta en una consola elevada y admite Ctrl+C.
`--run-service` debe iniciarlo el SCM; `--print-service-spec` imprime los comandos
manuales correspondientes. No se instaló ni se activó un servicio durante esta
corrección.

El pipe admite solicitudes fragmentadas. Tras la respuesta espera cierre/ACK del
cliente con plazo para no descartar datos pendientes; no utiliza
`FlushFileBuffers`. STOP cancela las operaciones pendientes y espera su
finalización antes de liberar buffers/OVERLAPPED.

Referencias de implementación: [CreateProcessAsUserW](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw),
[CancelIoEx](https://learn.microsoft.com/windows/win32/fileio/cancelioex-func) y
[Named Pipe con OVERLAPPED](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-server-using-overlapped-i-o).
