# CodeDesk — Guía de release, tag y pruebas en dos equipos

## 1. Versionado y plataforma disponible

| Elemento | Estado actual |
| --- | --- |
| Versión | `0.2.0` (`Cargo.toml`, `package.json`, `apps/desktop/package.json`, `tauri.conf.json`) |
| Windows `x86_64` | **Listo** — instalador NSIS (`.exe`), MSI (`.msi`), versión portable (`.zip`) y `codedesk-rendezvous.exe` |
| Linux `x86_64` | **Solo servidor rendezvous** (`codedesk-rendezvous-*.tar.gz` y Docker). La app de escritorio requiere adaptadores nativos de captura/input/keystore. |
| macOS `arm64` | **Solo servidor rendezvous** (`codedesk-rendezvous-*.tar.gz`). La app de escritorio requiere ScreenCaptureKit/CGEvent/Keychain y firma Apple. |
| Android / iOS | Pendiente (siguiente fase) |

> **Nota sobre firma de código:** los ejecutables de esta v0.2.0 no están firmados todavía. En un segundo PC con Windows aparecerá la advertencia de **SmartScreen** (*Más información → Ejecutar de todas formas*). Para distribución pública se evaluará un programa OSS como SignPath Foundation.

> **Cambios incompatibles en v0.2.0:** el protocolo vigente es `codedesk/5` (no conecta con clientes `v0.1.0` / `codedesk/1`). Actualiza también `codedesk-rendezvous` al mismo tag porque ahora exige registro firmado con Ed25519 (`/v2`). El servicio `apps/agent` (UAC / acceso desatendido) sigue siendo **experimental**.

## 2. Cómo se empaqueta `codedesk-viewer.exe`

La interfaz Tauri ejecuta `codedesk-viewer.exe` como proceso hermano. Para no romper `npm run desktop` en desarrollo:
- `apps/desktop/src-tauri/tauri.conf.json` mantiene `bundle.active: true`, iconos, licencia `AGPL-3.0-only`, copyright `Naiker Codes` e instalador WebView2 (`downloadBootstrapper`).
- `apps/desktop/src-tauri/tauri.release.conf.json` añade `bundle.externalBin: ["binaries/codedesk-viewer"]`, que Tauri copia **junto a `codedesk-desktop.exe`** al empaquetar.
- `local_viewer.rs` busca `codedesk-viewer.exe` al lado del binario principal (y como respaldo en `resources/`).

## 3. Crear release local en Windows

```powershell
npm run release:windows
```

Genera en `dist-release/`:
- `CodeDesk-v0.2.0-portable-windows-x64.zip` (`codedesk-desktop.exe` + `codedesk-viewer.exe` + `LICENSE` + `NOTICE`).
- `codedesk-rendezvous-v0.2.0-x86_64-pc-windows-msvc.exe`.
- `SHA256SUMS.txt`.
- Además de los instaladores NSIS/MSI en `target/release/bundle/`.

## 4. Publicar tag y GitHub Release (`v0.2.0`)

Cuando revises los cambios y quieras publicar:

```powershell
git add .
git commit -m "release: v0.2.0"
git tag -a v0.2.0 -m "CodeDesk v0.2.0"
git push -u origin main --tags
```

Al subir un tag `v*.*.*`, el workflow [release.yml](../.github/workflows/release.yml) ejecuta todas las pruebas, compila en `--release` (`lto = true`, `codegen-units = 1`, `strip = true`), genera los instaladores NSIS/MSI + portable ZIP + `codedesk-rendezvous.exe` + `SHA256SUMS.txt` y publica la **GitHub Release** automáticamente. Los tags con sufijo (`v0.2.0-rc.1`, `v0.2.0-beta.1`) se marcan automáticamente como *pre-release*.

## 5. Probar entre dos PCs Windows

1. **Rendezvous:** en un equipo accesible o VPS ejecuta `codedesk-rendezvous.exe --bind 0.0.0.0:21116` (o `deploy/docker-compose.yml` con HTTPS/Caddy).
2. **Firewall de Windows:** la primera vez que corra `codedesk-viewer.exe` permite UDP/QUIC en red privada (o activa **Usar relay cifrado iroh** para redes distintas).
3. **Host (PC A):**
   - Abre CodeDesk → recorre la **introducción inicial** (o pulsa **Omitir**).
   - Ve a **Ajustes** y guarda la URL del servidor rendezvous (o pega un enlace `codedesk://server?url=…`).
   - En **Inicio → P2P → Compartir este equipo**, elige monitor, permisos explícitos y pulsa **Iniciar host**.
4. **Controlador (PC B):**
   - Instala `CodeDesk` (NSIS/MSI o ZIP portable).
   - En **Inicio**, introduce el **ID de 9 dígitos** del PC A, elige el modo y pulsa **Conectar** con la **OTP** temporal del PC A.
5. **Verifica en la sesión:**
   - Barra de título muestra `CodeDesk — REMOTO (GPU D3D11) · W×H · FPS · directo|relay · audio`.
   - Teclado (`ñ`/tildes), mouse, portapapeles (`Ctrl+Shift+C`), atajos (`Ctrl+Alt+W`, `Ctrl+Alt+Tab`, `Ctrl+Alt+L`).
   - Transferencia real de archivo (botón **Examinar…** + verificación BLAKE3).
   - `Esc` corta la sesión al instante.
   - Botón **Auditoría** refleja eventos sin OTP ni claves.
   - Reiniciar CodeDesk mantiene `localId`, contactos, `device.key` (DPAPI) y no vuelve a mostrar la intro inicial.
