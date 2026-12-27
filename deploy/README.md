# Despliegue de CodeDesk Rendezvous (un solo comando)

Levanta tu propio servidor rendezvous (`ID de 9 dígitos → ticket iroh`) con HTTPS automático mediante Caddy. El servidor **nunca** ve contraseñas OTP ni tráfico de video; solo coordina el hallazgo inicial del `EndpointId`.

```bash
CODEDESK_DOMAIN=codedesk.tu-dominio.com docker compose -f deploy/docker-compose.yml up -d --build
```

Luego en CodeDesk usa `https://codedesk.tu-dominio.com` como dirección de rendezvous.

## Notas de seguridad

- El contenedor `codedesk-rendezvous` corre sin root (`uid 10001`), con sistema de archivos en solo lectura, `cap_drop: ALL` y `no-new-privileges`.
- Caddy limita el cuerpo HTTP a `8 KB` y gestiona certificados TLS automáticamente.
- La presencia en memoria caduca tras `120 s`; el host la renueva cada 40 s. El registro exige firma Ed25519 y challenge de un solo uso. El token por sí solo no permite registrar.
- La propiedad ID–clave se conserva en `/data/ownership.sqlite`, dentro del volumen `rendezvous_data`, incluso al vencer la presencia. Preserva y respalda este volumen; no lo borres durante una actualización.
- Se admiten hasta 128 conexiones, 8 por IP TCP; presupuesto de ráfaga de 120 unidades por IP y recuperación de una por segundo. Presencia consume unidades por cada ID. Detrás de Caddy se comparte el presupuesto del proxy; no se confía en cabeceras de IP externas. Detalles en [Sprint 2](../docs/sprint2.md).
- Actualiza cliente y servidor juntos: los clientes antiguos sin firma no pueden registrar. El protocolo de sesión actual usa `codedesk/5`.
- Para uso solo en LAN sin dominio ni TLS, puedes ejecutar el binario directamente: `cargo run -p codedesk-rendezvous -- --bind 0.0.0.0:21116`.
