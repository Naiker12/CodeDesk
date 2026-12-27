# Contribuir

Comienza por leer README y docs/adr/0001-foundation.md. Conserva el dominio sin dependencias del SO o de la interfaz. Agrega adaptadores detrás de traits pequeños y pruebas que comprueben permisos, errores y cierre de sesión.

Antes de proponer cambios ejecuta npm run build, npm test, npm run test:rust y cargo fmt --all --check. Para cambios nativos, agrega cargo check de los paquetes afectados. No incluyas credenciales, capturas de equipos ajenos ni métricas inventadas.

No copies implementaciones de terceros sin conservar sus licencias y atribuciones. Las contribuciones al código original se reciben bajo AGPL-3.0-only.
