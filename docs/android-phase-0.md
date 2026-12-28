# Android: fase 0 (núcleo Rust)

El teléfono será **cliente del PC**. Esta fase añade `apps/mobile-core`, una
biblioteca Rust con UniFFI, y el workflow `Android core (phase 0)`. No genera una
APK ni permite todavía conectarse, recibir video o controlar el PC.

## Criterio de salida

El workflow debe terminar correctamente y publicar el artefacto
`codedesk-mobile-core-arm64-v8a`, que contiene:

- `jniLibs/arm64-v8a/libcodedesk_mobile_core.so`: ELF AArch64 para Android API 24+.
- `kotlin/com/naikercodes/codedesk/core/codedesk_mobile_core.kt`: bindings UniFFI.
- `elf-header.txt` y `exports.txt`: comprobación de arquitectura y símbolos FFI.

El workflow se ejecuta en pushes y PR que afectan al núcleo, y admite ejecución
manual desde Actions. No exige emulador, dispositivo ni secretos. No se debe dar
esta fase por validada en CI hasta que exista una ejecución verde con artefacto.

Verificación local realizada en Windows con el NDK indicado: compilación Android
en perfil `dev`, ELF64 AArch64 y símbolos UniFFI comprobados con LLVM del NDK;
dos pruebas unitarias del contrato FFI pasaron, y `cargo fmt` pasó. Se generaron
los bindings Kotlin desde esa `.so` y se comprobó el paquete configurado. La
compilación `release` en Linux queda a cargo del workflow. Aún no se ha probado
la carga de la biblioteca en un teléfono.

## Compilar

Requisitos: Rust estable, Android SDK con NDK `27.1.12297006`, target
`aarch64-linux-android`, cargo-ndk `4.1.2`. UniFFI está fijado a `0.33.0` tanto para
la biblioteca como para el generador. `Cargo.lock` se versiona y CI usa `--locked`.
El generador es una función opcional de host y no se incluye en la `.so` Android.

Desde la raíz, con `ANDROID_NDK_HOME` apuntando al NDK indicado:

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
cargo test --locked -p codedesk-mobile-core --lib
cargo ndk -t arm64-v8a --platform 24 -o target/android-core/jniLibs build --locked --release -p codedesk-mobile-core --lib
cargo run --locked -p codedesk-mobile-core --features bindgen --bin codedesk-uniffi-bindgen -- generate target/android-core/jniLibs/arm64-v8a/libcodedesk_mobile_core.so --language kotlin --out-dir target/android-core/kotlin --no-format --metadata-no-deps
```

En PowerShell se puede seleccionar el NDK instalado así:

```powershell
$env:ANDROID_NDK_HOME = Join-Path $env:ANDROID_HOME 'ndk/27.1.12297006'
```

La compilación está limitada a dos jobs por `.cargo/config.toml`. Para un PC con
poca memoria se puede usar `$env:CARGO_BUILD_JOBS = '1'`, o descargar el artefacto
de Actions sin compilar localmente.

## Contrato inicial Kotlin

- `coreBuildInfo()`: versión de la biblioteca, protocolo, arquitectura y sistema.
- `normalizeConnectionTarget(deviceId, rendezvousUrl)`: valida y normaliza usando
  las reglas existentes de `domain` e `infra-net`; devuelve errores tipados por
  ID o servidor inválido. No abre conexiones ni guarda contraseñas.

La dependencia de `infra-net` incluye el transporte existente, `application`,
`protocol`, `infra-crypto` e `infra-files` en la compilación Android. No se enlazan
el viewer Windows, la captura, la inyección de entrada ni los códecs nativos del
PC. Compilarlos no verifica todavía su funcionamiento en un teléfono.

Los bindings Kotlin generados requieren el runtime JNA compatible con Android;
su empaquetado y la carga de la biblioteca se verificarán al crear la app en la
fase 1. Se deben conservar las bibliotecas auxiliares que cargo-ndk produzca en
`jniLibs`, si las hay.

## Pendiente para la fase 1

- App Kotlin + Compose y prueba en teléfono real de carga de la `.so`.
- Envolver `ViewerSession::connect` fuera del hilo UI, con espera de consentimiento
  del PC y cancelación. Las llamadas actuales de Rust son bloqueantes.
- Resolver ID por rendezvous, y comprobar HTTPS/certificados en Android real.
  `iroh` arrastra `rustls-platform-verifier`: hay que empaquetar su componente
  Kotlin compatible con `Cargo.lock` e inicializar el acceso al JVM/Context antes
  de verificar certificados. Una `.so` compilada no cubre esa integración Gradle.
- Implementar identidad del cliente con almacenamiento respaldado por Android
  Keystore. El almacén DPAPI existente devuelve un error fuera de Windows; esta
  fase no lo llama ni añade almacenamiento alternativo en texto plano.
- En la primera prueba LAN, usar `http://IP-DEL-PC:21116` en ambos dispositivos.
  `127.0.0.1` en el teléfono apunta al teléfono. Abrir el puerto en el firewall
  privado del PC y usar la misma Wi-Fi. Para Internet, rendezvous HTTPS.

La decodificación H.264 con MediaCodec, los gestos y el teclado pertenecen a las
fases 2 y 3. La interfaz seguirá las referencias negro + lima (`#D9F24F`), sin
mostrar un ID de host del teléfono.

Referencias: [UniFFI, macros](https://mozilla.github.io/uniffi-rs/next/proc_macro/index.html),
[configuración Kotlin](https://mozilla.github.io/uniffi-rs/latest/kotlin/configuration.html),
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk).
