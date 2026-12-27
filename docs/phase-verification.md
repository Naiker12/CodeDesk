# CodeDesk — Lista de verificación final de la fase

Todo el código base está listo para probar sin datos de ejemplo ni simulaciones en la UI.

## 1. Pruebas automatizadas locales (un solo equipo)

```powershell
npm run test:rust
cargo test -p codedesk-desktop
cargo test -p codedesk-infra-codec -- --include-ignored
cargo check -p codedesk-infra-audio --no-default-features
cargo check -p codedesk-infra-audio --no-default-features --features opus
cargo fmt --all -- --check
npm run build
npm test
npm run test:e2e
```

## 2. Video 1080p D3D11 zero-copy + transferencia simultánea P2P (loopback)

```powershell
cargo build -p codedesk-viewer
npm run test:p2p
node scripts/test-p2p-file-transfer.mjs
```

Criterios de salida:
- `auth_ok: true`, `granted_files: true`, `sha256_match: true`
- `viewer_gpu_upload_bytes: 0`
- `viewer_pattern_verified: true`

## 3. Prueba real con servidor rendezvous + dos equipos Windows (`--relay`)

Revisa el paso a paso completo de empaquetado, firewall y SmartScreen en [release-and-testing.md](release-and-testing.md).

1. Levantar rendezvous (`deploy/docker-compose.yml` con Caddy HTTPS o binario local):
   ```powershell
   cargo run -p codedesk-rendezvous -- --bind 0.0.0.0:21116
   ```
2. En el equipo **Host**, iniciar `npm run desktop` (o el instalador/portable `v0.1.0`) → botón **P2P**:
   - Elegir monitor, códec (`H.264 · hardware` o `H.264 · software` como respaldo), servidor rendezvous y permisos explícitos (`teclado/mouse`, `portapapeles`, `archivos` + carpeta destino, `audio WASAPI`).
   - Activar **Usar relay cifrado iroh** si los equipos están en redes distintas.
   - Comprobar que se genera `device.key` (cifrada con DPAPI) y `codedesk.sqlite` en `app_data_dir()`.
3. En el equipo **Controlador**:
   - Ingresar el ID real de 9 dígitos del host, la OTP temporal y el servidor rendezvous.
   - Verificar fluidez, audio Opus, control de teclado (incluida distribución latinoamericana / `ñ`), portapapeles (`Ctrl+Shift+C`), atajos (`Ctrl+Alt+W`, `Ctrl+Alt+Tab`, `Ctrl+Alt+L`), envío de archivo desde **Archivos** y registro de auditoría desde la barra lateral.
   - Verificar que `Esc` corta la sesión al instante y que la app detecta el cierre y limpia el archivo temporal de OTP.

## 4. Compilación de producción y release (`Windows x64`)

`lto = true`, `codegen-units = 1`, `strip = true`:

```powershell
npm run release:windows
```

## Pendientes para la siguiente fase
- Servicio auxiliar `apps/agent` para UAC / Winlogon / ventanas elevadas en Windows (ver [agent-uac.md](agent-uac.md)).
- Acceso desatendido (apagado por defecto) enlazando `totp.rs` y hash `argon2`.
- Medición física de latencia entrada → pantalla entre dos equipos en redes distintas.
- Firma de código (p. ej. SignPath Foundation) y soporte Linux/macOS/móvil.
