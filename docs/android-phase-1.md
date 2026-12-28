# Android: conectar y aceptar (fase 1)

`apps/android` es la app Kotlin + Jetpack Compose. `apps/mobile-core` expone la
conexión real al PC mediante UniFFI. Android 7.0/API 24 o superior, arm64-v8a.

## Comportamiento

La pantalla sigue las referencias negro + lima `#D9F24F`: ID en un campo grande
con espacios, contraseña oculta, Control / Solo ver, Conectar y recientes con
filas táctiles. No muestra un ID de host del teléfono. Los recientes son equipos
aceptados realmente; no se inventa su presencia ni se guardan contraseñas.

1. Resuelve el ID mediante el rendezvous configurado.
2. Abre QUIC con la identidad persistente del cliente y la autenticación existente.
3. Muestra «Acepta la solicitud en tu PC» solo al recibir `ConsentPending`.
4. El PC decide mediante su diálogo existente. Tras `AuthOk` aparece «Conexión
   aceptada» y el modo que el PC autorizó realmente.
5. Cancelar cierra la solicitud pendiente. Desconectar envía `Bye`. Al salir de
   la app se cierra la sesión; las rotaciones conservan el ViewModel.

La búsqueda HTTP tiene un límite de seis segundos. Si se cancela durante esa
búsqueda, el trabajador termina al devolver HTTP y no marca ni contacta al PC.
Durante el establecimiento QUIC o el consentimiento, la cancelación se revisa
cada 25 ms. La UI nunca espera al trabajador.

Esta APK comprueba la conexión y el consentimiento. No representa un escritorio
simulado: el video H.264 y los gestos corresponden a las fases 2 y 3. Drena los
frames recibidos para mantener la sesión mientras no existe decodificador.

## Obtener la APK

El workflow [Android client](../.github/workflows/android-core.yml) compila Rust
`release` para arm64, genera los bindings, construye la APK debug y ejecuta las
pruebas unitarias y Android Lint. Publica `codedesk-android-phase1-arm64-v8a`.
Se ejecuta en cambios al código Android/Rust y manualmente desde Actions.

En Windows, con JDK 17, Android SDK (plataforma 36, build-tools 36.0.0, NDK
27.1.12297006), target Rust `aarch64-linux-android` y cargo-ndk 4.1.2:

```powershell
./scripts/build-android.ps1
# Opcional: núcleo Rust optimizado, requiere más memoria y tiempo:
./scripts/build-android.ps1 -Profile release
```

La compilación local usa dos jobs y un núcleo `dev` por defecto para reducir el
consumo del PC. Requiere `JAVA_HOME` y `ANDROID_HOME` correctos. La APK queda en
`apps/android/app/build/outputs/apk/debug/app-debug.apk`. El wrapper Gradle 8.13
verifica el SHA-256 de su distribución. No se requieren emuladores ni Play Store.

## Primera prueba con el PC y el teléfono

1. Inicia el rendezvous escuchando en la LAN, por ejemplo:
   `cargo run -p codedesk-rendezvous -- --bind 0.0.0.0:21116`.
   Confirma los argumentos disponibles con `--help` si usas otro ejecutable.
2. Configura **en ambos dispositivos** `http://IP-DEL-PC:21116`. Nunca pongas
   `127.0.0.1` en el teléfono para acceder al PC. En Android está en Ajustes.
3. Usa la misma Wi-Fi y permite el puerto TCP 21116 y el tráfico de CodeDesk en
   el perfil privado del firewall de Windows. Deja el relay apagado en ambos.
4. En CodeDesk para Windows activa la recepción y anota el ID y la contraseña
   temporal. En Android introdúcelos y pulsa Conectar.
5. Comprueba el nombre del teléfono y los permisos en el diálogo del PC. Acepta:
   Android debe mostrar «Conexión aceptada». Desconecta desde el teléfono y
   comprueba que el PC finalice la sesión.
6. Repite rechazando, cancelando mientras espera, con clave incorrecta y sin red.
   La app debe volver al formulario con un error legible o cancelar sin dejar un
   diálogo pendiente en el PC. Solo una sesión aceptada añade un reciente.

HTTP se permite en la APK debug para la prueba LAN. La variante release exige
HTTPS en el manifiesto y al guardar el servidor. Para redes distintas, configura
un rendezvous HTTPS y activa el relay también en el PC.

## Identidad y TLS

El seed del cliente se genera con `SecureRandom` y se cifra con AES-GCM mediante
una clave no exportable de Android Keystore. Solo el ciphertext y el IV se
persisten en preferencias privadas. Las copias de seguridad están desactivadas.
Si falla Keystore no se recurre a almacenamiento en texto plano.

Al arrancar se carga la `.so` y se inicializa `rustls-platform-verifier` mediante
JNI con el Context de la app antes de abrir conexiones. Gradle obtiene la versión
del componente Kotlin del verificador desde `Cargo.lock`. UniFFI usa JNA en AAR.

## Verificación

Rust comprueba conexiones loopback con consentimiento real del host, rechazo y
cancelación durante la espera; no inyecta entradas ni captura pantalla. El test
unitario Android comprueba todos los offsets del ID mientras se escribe.

Existe además una prueba de instrumentación para cargar UniFFI y recuperar la
identidad del Keystore en un **teléfono real arm64**. Con USB autorizado:

```powershell
./apps/android/gradlew.bat -p apps/android :app:connectedDebugAndroidTest
```

Las pruebas de instrumentación y la validación entre PC y teléfono no se dan por
hechas si no hay un dispositivo conectado. El éxito de la compilación no verifica
la confianza de certificados, el firewall ni la conectividad de una red real.
