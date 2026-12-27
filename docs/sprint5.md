# Sprint 5 — Servicio `codedesk-agent`, UAC y acceso desatendido

Implementación contenida exclusivamente en [apps/agent/](../apps/agent/) mientras concluye el Sprint 4. No instala servicios Windows, no modifica el registro ni desactiva UAC automáticamente.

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
| [service.rs](../apps/agent/src/service.rs) | Planificador estricto `LaunchPlan` (sin enlaces simbólicos, sin `--hidden`, argumentos fijos para `codedesk-viewer.exe`, escritorio `winsta0\default` o `winsta0\winlogon`), despachador puro `AgentServer` y servidor Named Pipe con ACL **SDDL `D:P(A;;GA;;;SY)(A;;GA;;;BA)`** (solo `SYSTEM` y Administradores locales) y `PIPE_REJECT_REMOTE_CLIENTS`. |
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
2. Integrar `CreateProcessAsUserW` / duplicación de token en Sesión 0 para lanzar `codedesk-viewer.exe` sobre `winsta0\winlogon` (el planificador `LaunchPlan` ya valida escritorio, binario y argumentos; no se instaló ni ejecutó servicio `LocalSystem` todavía).
3. Conectar el flujo de sesión de `apps/viewer` con `UnattendedVerifier` y con el Named Pipe del agente una vez terminado el Sprint 4 (manteniendo el protocolo unificado en `codedesk/5`).
4. Migrar el KDF de contraseña de PBKDF2-HMAC-SHA256 a Argon2id cuando se apruebe añadir la dependencia al workspace.
5. Probar en una VM Windows aislada la instalación manual del servicio (`LocalSystem`), el escritorio UAC y `SoftwareSASGeneration` (`SendSAS`).
