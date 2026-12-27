# Modelo de amenazas inicial

Esta base no tiene red ni input remoto habilitados. Incluye una prueba de captura local en un ejecutable independiente que no transmite ni graba. El ID visible es un ejemplo, no una identidad criptográfica. Los estados de contactos no representan presencia real.

La UI solo puede abrir el viewer con el selector de códec validado raw/h264/h264-hw; el usuario inicia la captura con Espacio en la ventana nativa. La CLI puede iniciarla explícitamente con `--monitor N`. El borde del sistema permanece activo, la ventana del viewer se excluye de la captura y Esc cierra la fuente. La UI de demostración no recibe cuadros ni concede capacidades remotas. El host de sesiones reales sigue pendiente.

Los buffers se limitan por cuadro y la cola guarda solo el más reciente. La parada descarta cuadros pendientes; cerrar el shell termina su auxiliar. La verificación de píxeles de GPU acepta solo patrones sintéticos. No hay archivos de captura ni logs de contenido. Los informes opcionales solo contienen métricas técnicas.

## Invariantes del dominio

- Un ID no basta para conceder acceso.
- Una sesión no salta de solicitud a activa sin pasar por autenticación.
- Los permisos concedidos no exceden los solicitados.
- El host autoriza cada acción antes de llamar al adaptador OS.
- Pausar revoca input; cerrar revoca todas las acciones.
- La UI de demo y su almacenamiento local no son una frontera de confianza.

## Antes de conectar equipos reales

Usar bibliotecas establecidas para TLS/QUIC y autenticación. Vincular la identidad autenticada, consentimiento y permisos al mismo contexto de sesión. Guardar secretos con el almacén del sistema operativo. Implementar expiración, límites de intentos y revocación. Nunca registrar contraseñas o tokens. Validar tamaños y versiones antes de deserializar mensajes. El contrato inicial de `protocol` todavía no es un parser completo.

Cada equipo controlado debe mostrar un indicador permanente y un botón de terminación accesible. El acceso desatendido debe permanecer apagado por defecto. Cambios de permisos requieren una nueva autorización del host.

Limitar rutas de archivos, tamaño, cuota, colas y consumo de recursos. El rendezvous y el relay no deben ser autoridades de autorización. El consentimiento simulado actual no puede trasladarse al protocolo real.

Mantener CSP, capacidades Tauri mínimas, revisión de dependencias y actualizaciones firmadas antes de distribuir. Este documento no sustituye una revisión de seguridad de una implementación funcional.
