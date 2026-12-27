# Validación

Comprobaciones de recepción, consentimiento y seguridad del rendezvous (Sprints 1 y 2), ejecutadas en Windows el 27 de diciembre de 2026:

| Comprobación | Resultado |
| --- | --- |
| `npm run build` | Correcto; aviso de tamaño del bundle principal |
| `npm test` | 14 pruebas correctas |
| `npm run test:e2e` | 8 escenarios correctos en Chrome |
| `npm run test:rust` | 83 pruebas ordinarias correctas; 3 interactivas ignoradas |
| Rust: shell desktop y base agent | 7 y 5 pruebas correctas |
| Ventana nativa de consentimiento e indicador | Prueba interactiva explícita correcta, sin captura de monitor/audio |
| Procesos reales con registro firmado y consentimiento | Correcto en loopback, patrón sintético: OTP correcta rechazada sin consentimiento; host sigue disponible; acepta la siguiente. [Informe](benchmarks/sprint2-smoke.json) |
| Espera larga anterior del Sprint 1 | 610,003 s disponibles, 16 confirmaciones y reinicio en 116 ms. No se repitió la espera de diez minutos en Sprint 2. [Informe](benchmarks/sprint1.json) |

Las pruebas Rust se reproducen con:

```powershell
npm run test:rust
cargo test -p codedesk-desktop -p codedesk-agent
cargo test -p codedesk-viewer native_consent_indicator_reject_accept_and_stop -- --ignored
```

Cubren el mismo host sobreviviendo a un cliente incompatible y tres OTPs erradas, la penalización progresiva antes de autenticar con la correcta, renovación real de presencia con TTL de 2 segundos, separación entre espera y duración del video, y cálculo del estado nativo según confirmación/caducidad del registro. Las pruebas de interfaz cubren la OTP compartida, su bloqueo durante la recepción, restauración de la OTP nativa, recuperación tras error de registro y descarte de consultas atrasadas.

El Sprint 2 añade pruebas de consentimiento pendiente/rechazado antes de permitir acceso, permisos limitados por el host, identidades completas en sesiones, firmas y challenges de un solo uso, propiedad persistente tras caducidad/borrado/reinicio y límites de concurrencia/consultas. La ventana nativa se verifica visible, con Rechazar, caducidad, Aceptar e indicador con Terminar sesión. La interfaz web comprueba estado pendiente y aviso de sesión activa. Compatibilidad y alcance en [Sprint 2](sprint2.md).

`npm run test:sprint1` compila los ejecutables y espera 610 segundos antes de probar una OTP incorrecta, reiniciar inmediatamente el mismo ID y verificar video sintético con la contraseña correcta. Usa un rendezvous HTTP en loopback y archivos de credenciales temporales eliminados al terminar. CI ejecuta una variante de 5 segundos, que no acredita la espera de diez minutos. Diseño y límites en [Sprint 1](sprint1.md).

El escenario Playwright de recepción usa una fixture IPC: valida el comportamiento visual, no el arranque e interacción completos de una webview Tauri real. El script nativo sí lanza procesos y conexiones iroh reales. Ninguna de estas comprobaciones equivale a una sesión entre dos PCs en redes distintas; tampoco mide latencia física de entrada a pantalla.

## Mediciones anteriores de video

Los informes anteriores de captura y H.264 se conservan en [rendimiento de video](video-performance.md), [hardware H.264](hardware-h264.md) y [benchmarks](benchmarks). Incluyen DXVA/D3D11 y render sin copias de imágenes por CPU; el documento anterior de validación describía únicamente el decoder software y había quedado desactualizado. No se repitieron esas mediciones de rendimiento en este sprint.

La validación no acredita compatibilidad con todas las GPUs, acceso UAC/pantalla de inicio de sesión, despliegue Docker ni ausencia de vulnerabilidades. El rendezvous conserva una política de primer registro del ID y límites por IP TCP; no evita por sí solo ataques distribuidos ni toda enumeración. No se ha realizado una auditoría independiente.
