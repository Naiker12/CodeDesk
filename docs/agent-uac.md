# CodeDesk — Diseño del servicio auxiliar para UAC y ventanas elevadas (`apps/agent`)

## Problema en Windows
Un proceso iniciado por el usuario estándar (`codedesk-viewer.exe --host`) no puede:
- Capturar ni inyectar entrada sobre el escritorio seguro (`Winlogon`: pantalla de bloqueo y diálogos **UAC**).
- Enviar teclas ni clics a ventanas ejecutadas como administrador (UIPI).
- Inyectar `Ctrl+Alt+Supr` (Secure Attention Sequence, requiere `SendSAS` o privilegio SYSTEM).

## Arquitectura propuesta (consentimiento visible obligatorio)
1. **Servicio Windows (`codedesk-agent.exe`)** ejecutado en Session 0 como `LocalSystem`, **desactivado para acceso desatendido por defecto**.
2. **Proceso auxiliar por sesión (`codedesk-viewer.exe --host`)** lanzado en la sesión interactiva activa (obtenida con `WTSGetActiveConsoleSessionId` + `DuplicateTokenEx` / `CreateProcessAsUserW`).
3. **IPC local endurecido** (`\\.\pipe\codedesk-agent-v1`):
   - Named pipe creado con DACL estricta (solo `SYSTEM` y el SID del usuario interactivo actual / administradores).
   - Sin TCP local abierto.
   - Protocolo binario acotado (mismos límites que `codedesk-protocol`, nunca ejecuta shell arbitrario).
4. **Reglas de seguridad irrenunciables**:
   - **Sin modo oculto**: toda sesión activa mantiene aviso visible y botón de corte en la sesión interactiva.
   - **Permisos verificados en el host**: el agente solo eleva acciones previamente autorizadas en `codedesk_domain::Session`.
   - **Auditoría**: cada transición (inicio, elevación solicitada, cambio de escritorio, cierre) se registra localmente en SQLite sin OTP ni claves.
   - **SAS (`Ctrl+Alt+Supr`)**: solo permitido si el permiso `Action::Input` está activo **y** la política local del equipo lo autoriza explícitamente.

## Plan de implementación (siguiente fase)
1. Crear `apps/agent` con `windows-service` y cliente IPC para `apps/desktop`.
2. Detectar cambio de escritorio vía `OpenInputDesktop` y reiniciar captura DXGI/WGC al volver al escritorio de usuario.
3. Añadir política local en `Ajustes` (desactivada por defecto) + verificación con `cargo-audit` y pruebas en VM Windows limpia.
