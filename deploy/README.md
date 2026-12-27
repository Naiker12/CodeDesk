# Despliegue de CodeDesk Rendezvous (un solo comando)

Levanta tu propio servidor rendezvous (`ID de 9 dígitos → ticket iroh`) con HTTPS automático mediante Caddy. El servidor **nunca** ve contraseñas OTP ni tráfico de video; solo coordina el hallazgo inicial del `EndpointId`.

```bash
CODEDESK_DOMAIN=codedesk.tu-dominio.com docker compose -f deploy/docker-compose.yml up -d --build
```

Luego en CodeDesk usa `https://codedesk.tu-dominio.com` como dirección de rendezvous.

## Notas de seguridad

- El contenedor `codedesk-rendezvous` corre sin root (`uid 10001`), con sistema de archivos en solo lectura, `cap_drop: ALL` y `no-new-privileges`.
- Caddy limita el cuerpo HTTP a `8 KB` y gestiona certificados TLS automáticamente.
- El registro en memoria caduca tras `120 s` y protege cada ID activo con un `owner_token` CSPRNG (hash `blake3`).
- Para uso solo en LAN sin dominio ni TLS, puedes ejecutar el binario directamente: `cargo run -p codedesk-rendezvous -- --bind 0.0.0.0:21116`.
