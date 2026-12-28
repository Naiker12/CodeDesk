// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState } from 'react';
import {
  Check,
  Copy,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Wifi,
} from 'lucide-react';
import { lanClient, type LanInfoDto } from '../../shared/ipc/client';
import { encodePairingUri } from '../../shared/lib/server-uri';
import { useStore } from '../../shared/lib/store';
import { Button } from '../../shared/ui/button';
import { QrCode } from './QrCode';
import './lan.css';

interface LanPanelProps {
  notify: (value: string) => void;
  onServerUrlApplied?: (url: string) => void;
}

export function LanPanel({ notify, onServerUrlApplied }: LanPanelProps) {
  const { localId, alias, server, setServer, allowRelay, setAllowRelay } = useStore();
  const [info, setInfo] = useState<LanInfoDto | null>(null);
  const [bindIp, setBindIp] = useState('');
  const [port, setPort] = useState('21116');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [showCommand, setShowCommand] = useState(false);
  const desktop = lanClient.isAvailable();

  async function refresh() {
    if (!desktop) return;
    try {
      const next = await lanClient.getInfo();
      if (!next) return;
      setInfo(next);
      setPort(String(next.port));
      setBindIp(prev => {
        if (prev) return prev;
        if (next.bindIp) return next.bindIp;
        const primary =
          next.adapters.find(a => a.hasGateway && (a.kind === 'ethernet' || a.kind === 'wifi')) ??
          next.adapters[0];
        return primary?.ip ?? '0.0.0.0';
      });
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    void refresh();
  }, [desktop]);

  useEffect(() => {
    if (!info?.running) return;
    void lanClient.updateMeta({ alias, deviceId: localId, relay: allowRelay }).catch(() => {});
  }, [alias, localId, allowRelay, info?.running]);

  async function toggleServer() {
    if (!desktop || busy) return;
    setError('');
    setBusy(true);
    try {
      if (info?.running) {
        const next = await lanClient.stop();
        setInfo(next);
        notify('Servidor LAN detenido');
      } else {
        const parsedPort = Number(port);
        if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
          setError('Usa un puerto válido entre 1024 y 65535.');
          return;
        }
        const selected = bindIp || '0.0.0.0';
        const next = await lanClient.start({
          bindIp: selected,
          port: parsedPort,
          alias,
          deviceId: localId,
          relay: allowRelay,
        });
        setInfo(next);
        if (next.url) {
          setServer(next.url);
          onServerUrlApplied?.(next.url);
          notify(`Servidor LAN activo en ${next.url}`);
        }
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function configureFirewall() {
    if (!desktop || busy) return;
    setError('');
    setBusy(true);
    try {
      const parsedPort = Number(port);
      const next = await lanClient.allowFirewall(
        Number.isInteger(parsedPort) && parsedPort >= 1024 && parsedPort <= 65535
          ? parsedPort
          : undefined,
      );
      setInfo(next);
      notify('Firewall configurado solo para tu red local');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function copyText(text: string, message: string) {
    try {
      await navigator.clipboard.writeText(text);
      notify(message);
    } catch {
      notify('No se pudo copiar. Selecciona el texto manualmente.');
    }
  }

  const pairingUrl = info?.url ?? (server || null);
  const pairingUri = pairingUrl ? encodePairingUri(pairingUrl, localId) : null;
  const activeAdapter = info?.adapters.find(a => a.ip === bindIp);

  if (!desktop) {
    return (
      <div className="lan-panel">
        <p className="muted small-text">
          El servidor local integrado (Ethernet ↔ Wi-Fi) y la configuración de Firewall requieren la
          app de escritorio de CodeDesk.
        </p>
      </div>
    );
  }

  return (
    <div className="lan-panel">
      <div className="lan-status-bar" data-active={info?.running ? 'true' : 'false'}>
        <div className="lan-status-copy">
          <strong>
            <Wifi size={15} />
            {info?.running ? 'Servidor LAN activo' : 'Servidor LAN apagado'}
          </strong>
          {info?.running && info.url ? (
            <>
              <code>{info.url}</code>
              <span>
                {info.discoveryRunning
                  ? `Descubrimiento automático activo (UDP ${info.discoveryPort})`
                  : `Descubrimiento UDP ${info.discoveryPort} ocupado; usa el QR o la URL`}
              </span>
            </>
          ) : (
            <span>
              Ideal cuando el PC usa cable Ethernet y el celular Wi-Fi en el mismo router.
            </span>
          )}
        </div>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <Button
            type="button"
            variant="outline"
            size="sm"
            aria-label="Actualizar redes locales"
            disabled={busy}
            onClick={() => void refresh()}
          >
            <RefreshCw size={14} />
          </Button>
          <button
            type="button"
            role="switch"
            className="settings-switch"
            aria-label="Servidor local (LAN)"
            aria-checked={Boolean(info?.running)}
            disabled={busy}
            onClick={() => void toggleServer()}
          >
            <span />
          </button>
        </div>
      </div>

      <div className="lan-controls-grid">
        <label>
          Interfaz de red (Ethernet / Wi-Fi)
          <select
            aria-label="Interfaz de red local"
            value={bindIp}
            disabled={busy || Boolean(info?.running)}
            onChange={e => setBindIp(e.target.value)}
          >
            {info?.adapters.map(a => (
              <option key={a.ip} value={a.ip}>
                {a.alias} ({a.kind === 'ethernet' ? 'Cable' : a.kind === 'wifi' ? 'Wi-Fi' : a.kind}) · {a.ip}
                {a.profile === 'public' ? ' · Pública' : a.profile === 'private' ? ' · Privada' : ''}
              </option>
            ))}
            <option value="0.0.0.0">Todas las redes locales (0.0.0.0)</option>
          </select>
        </label>
        <label>
          Puerto TCP
          <input
            type="number"
            min={1024}
            max={65535}
            disabled={busy || Boolean(info?.running)}
            value={port}
            onChange={e => setPort(e.target.value)}
          />
        </label>
      </div>

      {info?.platformSupportsFirewall && (info.firewallReady ? (
        <div className="lan-alert" data-kind="ok">
          <div className="lan-alert-head">
            <ShieldCheck size={16} />
            Firewall listo para red local (LocalSubnet).
          </div>
        </div>
      ) : (
        <div className="lan-alert" role="note">
          <div className="lan-alert-head">
            <ShieldAlert size={16} />
            {info.hasPublicAdapter || activeAdapter?.profile === 'public'
              ? 'Tu conexión está en perfil «Pública». Windows puede bloquear el celular en Wi-Fi.'
              : 'Reglas de Firewall para red local pendientes.'}
          </div>
          <span>
            Al permitirlo se crean reglas únicamente para tu subred local (<code>LocalSubnet</code>),
            nunca abiertas a Internet. Si estás en una red pública (café/hotel), no actives el servidor LAN.
          </span>
          <div className="lan-alert-actions">
            <Button type="button" size="sm" disabled={busy} onClick={() => void configureFirewall()}>
              Permitir en Firewall (solo red local)
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => setShowCommand(v => !v)}
            >
              {showCommand ? 'Ocultar comando' : 'Ver comando'}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void copyText(info.firewallCommand, 'Comando copiado')}
            >
              <Copy size={13} />
              Copiar comando
            </Button>
          </div>
          {showCommand && <pre className="lan-command">{info.firewallCommand}</pre>}
        </div>
      ))}

      {pairingUri && pairingUrl && (
        <div className="lan-qr-card">
          <QrCode value={pairingUri} size={146} />
          <div className="lan-qr-copy">
            <strong>
              <Smartphone size={14} style={{ display: 'inline', verticalAlign: '-2px', marginRight: 6 }} />
              Emparejar celular
            </strong>
            <p>
              Escanea este QR con la cámara de tu teléfono o usa «Buscar PC en mi red» en la app
              Android. La OTP temporal nunca se incluye en el QR.
            </p>
            <div className="lan-qr-actions">
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void copyText(pairingUri, 'Enlace codedesk:// copiado')}
              >
                <Check size={13} />
                Copiar enlace
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void copyText(pairingUrl, 'URL copiada')}
              >
                <Copy size={13} />
                Copiar URL
              </Button>
            </div>
          </div>
        </div>
      )}

      <div className="setting-row">
        <div>
          <strong>Permitir relay cifrado iroh (otras redes)</strong>
          <p>
            Úsalo si el celular está en datos móviles (4G/5G), otro router o una red Wi-Fi con
            aislamiento de clientes.
          </p>
        </div>
        <button
          type="button"
          role="switch"
          className="settings-switch"
          aria-label="Permitir relay cifrado iroh"
          aria-checked={allowRelay}
          onClick={() => {
            const next = !allowRelay;
            setAllowRelay(next);
            notify(next ? 'Relay cifrado activado' : 'Relay cifrado desactivado');
          }}
        >
          <span />
        </button>
      </div>

      <div className="lan-tips">
        <span>
          <strong>Cable Ethernet + Wi-Fi:</strong> activa el servidor LAN arriba, permite el Firewall
          si sale el aviso y luego enciende «Recibir conexiones» en Inicio.
        </span>
        <span>
          <strong>Internet / datos móviles:</strong> usa un servidor rendezvous propio con HTTPS
          (Caddy/Docker) en «Servidor propio» y activa «Permitir relay» en ambos equipos.
        </span>
      </div>

      {(error || info?.lastError) && (
        <p className="field-error" role="alert">
          {error || info?.lastError}
        </p>
      )}
    </div>
  );
}
