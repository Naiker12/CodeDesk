# ADR 0001 — Separar la interfaz del camino de video

Estado: aceptada para esta base.

La interfaz usa Tauri 2 con React, TypeScript, Tailwind, componentes shadcn/ui (Button y Dialog con Radix) y Zustand. El dominio es Rust sin dependencias externas. Los casos de uso dependen del dominio; Tauri es un adaptador.

El viewer es un ejecutable winit + wgpu. Tras la prueba inicial de superficie, implementa captura de un monitor Windows y render de una textura RGBA con letterbox. No intercambia cuadros con React. La fase 0 usa readback CPU y upload a GPU; los códecs, zero-copy y rendimiento objetivo siguen pendientes. Los detalles de esta evolución están en ADR 0002.

La UI usa un adaptador de demostración intercambiable: llamadas Tauri en escritorio y un modelo en memoria en navegador. No se implementa un transporte inseguro provisional. Los comandos demo están identificados y la aceptación nativa concede cero permisos OS. La aceptación real futura será una operación local del host después de autenticar a los pares, nunca una autorización proveniente del controlador.

Persistencia inicial de preferencias y contactos en localStorage. No es almacén de claves ni registro de auditoría confiable. Sustituir por SQLite y almacenamiento del SO cuando existan identidad y transporte reales.

No se crean crates vacíos para capacidades futuras: se añadirán cuando tengan implementación y contrato verificable.
