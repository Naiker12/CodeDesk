// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useMemo, useState } from 'react';
import {
  Check,
  Copy,
  Link2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Terminal,
  Wifi,
} from 'lucide-react';
import { lanClient, type LanInfoDto } from '../../shared/ipc/client';
import { encodePairingUri } from '../../shared/lib/server-uri';
import { useStore } from '../../shared/lib/store';
import { Button } from '../../shared/ui/button';
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '../../shared/ui/combobox';
import { QrCode } from './QrCode';
import './lan.css';

interface LanPanelProps {
  notify: (value: string) => void;
  onServerUrlApplied?: (url: string) => void;
}

interface AdapterOption {
  value: string;
  label: string;
  meta: string;
  isPublic: boolean;
}

export function LanPanel({ notify, onServerUrlApplied }: LanPanelProps) {
  const { localId, alias, server, setServer, allowRelay, setAllowRelay } = useStore();
  const [info, setInfo] = useState<LanInfoDto | null>(null);
  const [bindIp, setBindIp] = useState('');
  const [port, setPort] = useState('21116');
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(lanClient.isAvailable());
  const [error, setError] = useState('');
  const [showCommand, setShowCommand] = useState(false);
  const [copiedKey, setCopiedKey] = useState<'url' | 'uri' | 'cmd' | 'status' | null>(null);
  const desktop = lanClient.isAvailable();

  async function refresh(force = false) {
    if (!desktop) return;
    setLoading(true);
    setError('');
    try {
      const next = await lanClient.getInfo(force);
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
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refresh(false);
  }, [desktop]);

  useEffect(() => {
    if (!info?.running) return;
    void lanClient.updateMeta({ alias, deviceId: localId, relay: allowRelay }).catch(() => {});
  }, [alias, localId, allowRelay, info?.running]);

  useEffect(() => {
    if (!copiedKey) return;
    const timer = window.setTimeout(() => setCopiedKey(null), 1800);
    return () => window.clearTimeout(timer);
  }, [copiedKey]);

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

  async function copyText(
    text: string,
    message: string,
    key: 'url' | 'uri' | 'cmd' | 'status',
  ) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      notify(message);
    } catch {
      notify('No se pudo copiar. Selecciona el texto manualmente.');
    }
  }

  const adapterOptions = useMemo<AdapterOption[]>(() => {
    const rows = (info?.adapters ?? []).map(a => {
      const kindLabel = a.kind === 'ethernet' ? 'Cable' : a.kind === 'wifi' ? 'Wi-Fi' : a.kind;
      const profileLabel =
        a.profile === 'public' ? 'Pública' : a.profile === 'private' ? 'Privada' : '';
      return {
        value: a.ip,
        label: `${a.alias} (${kindLabel}) · ${a.ip}`,
        meta: profileLabel,
        isPublic: a.profile === 'public',
      };
    });
    rows.push({
      value: '0.0.0.0',
      label: 'Todas las redes locales (0.0.0.0)',
      meta: '',
      isPublic: false,
    });
    return rows;
  }, [info?.adapters]);

  const selectedAdapterOption =
    adapterOptions.find(opt => opt.value === bindIp) ?? adapterOptions[0] ?? null;

  const pairingUrl = info?.url ?? (server || null);
  const pairingUri = pairingUrl ? encodePairingUri(pairingUrl, localId) : null;
  const activeAdapter = info?.adapters.find(a => a.ip === bindIp);
  const isRunning = Boolean(info?.running);
  const isPublicProfile = Boolean(info?.hasPublicAdapter || activeAdapter?.profile === 'public');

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
    <div className="lan-panel" data-has-qr={pairingUri && pairingUrl ? 'true' : 'false'}>
      <div className="lan-layout">
        <div className="lan-main-col">
          <div className="lan-status-bar" data-active={isRunning ? 'true' : 'false'}>
            <div className="lan-status-copy">
              <div className="lan-status-head">
                <span className="lan-status-dot" aria-hidden="true" />
                <strong>{isRunning ? 'Servidor LAN activo' : 'Servidor LAN apagado'}</strong>
                {isRunning && (
                  <span className="lan-status-badge">
                    <Wifi size={12} aria-hidden="true" />
                    {info?.discoveryRunning ? `UDP ${info.discoveryPort}` : 'Manual'}
                  </span>
                )}
              </div>
              {isRunning && info?.url ? (
                <div className="lan-url-row">
                  <code>{info.url}</code>
                  <button
                    type="button"
                    className="lan-inline-copy"
                    aria-label="Copiar URL del servidor LAN"
                    title="Copiar URL"
                    onClick={() => void copyText(info.url!, 'URL copiada', 'status')}
                  >
                    {copiedKey === 'status' ? <Check size={13} /> : <Copy size={13} />}
                  </button>
                  <span className="lan-status-note">
                    {info.discoveryRunning
                      ? 'Descubrimiento activo'
                      : `Puerto UDP ${info.discoveryPort} ocupado`}
                  </span>
                </div>
              ) : loading && !info ? (
                <span className="lan-status-note">
                  Detectando redes locales y estado del Firewall…
                </span>
              ) : (
                <span className="lan-status-note">
                  PC por cable Ethernet + celular en Wi-Fi del mismo router.
                </span>
              )}
            </div>
            <div className="lan-status-controls">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="lan-icon-btn"
                aria-label="Actualizar redes locales"
                title="Actualizar redes locales"
                disabled={busy || loading}
                onClick={() => void refresh(true)}
              >
                <RefreshCw size={14} />
              </Button>
              <button
                type="button"
                role="switch"
                className="settings-switch"
                aria-label="Servidor local (LAN)"
                aria-checked={isRunning}
                disabled={busy || (loading && !info)}
                onClick={() => void toggleServer()}
              >
                <span />
              </button>
            </div>
          </div>

          <div className="lan-controls-grid">
            <div className="lan-field">
              <span className="lan-field-label" id="lan-interface-label">
                Interfaz de red
              </span>
              <Combobox
                items={adapterOptions}
                value={selectedAdapterOption}
                itemToStringLabel={(opt: AdapterOption) => opt.label}
                itemToStringValue={(opt: AdapterOption) => opt.value}
                onValueChange={(next: AdapterOption | null) => {
                  if (next) setBindIp(next.value);
                }}
                disabled={busy || isRunning || (loading && !info)}
                autoHighlight
              >
                <ComboboxInput
                  aria-labelledby="lan-interface-label"
                  placeholder={
                    loading && !info ? 'Detectando interfaces…' : 'Seleccionar interfaz…'
                  }
                />
                <ComboboxContent align="start">
                  <ComboboxEmpty>Sin interfaces coincidentes.</ComboboxEmpty>
                  <ComboboxList>
                    {(opt: AdapterOption) => (
                      <ComboboxItem key={opt.value} value={opt}>
                        <span className="lan-option-row">
                          <span className="lan-option-label">{opt.label}</span>
                          {opt.meta && (
                            <span
                              className="lan-option-tag"
                              data-kind={opt.isPublic ? 'warn' : 'ok'}
                            >
                              {opt.meta}
                            </span>
                          )}
                        </span>
                      </ComboboxItem>
                    )}
                  </ComboboxList>
                </ComboboxContent>
              </Combobox>
            </div>
            <label className="lan-field">
              <span className="lan-field-label">Puerto TCP</span>
              <input
                type="number"
                className="lan-port-input"
                min={1024}
                max={65535}
                disabled={busy || isRunning}
                value={port}
                onChange={e => setPort(e.target.value)}
              />
            </label>
          </div>

          {info?.platformSupportsFirewall &&
            (info.firewallReady ? (
              <div className="lan-alert" data-kind="ok">
                <div className="lan-alert-head">
                  <ShieldCheck size={16} aria-hidden="true" />
                  <span>Firewall listo para red local (LocalSubnet).</span>
                </div>
              </div>
            ) : (
              <div className="lan-alert" role="note">
                <div className="lan-alert-head">
                  <ShieldAlert size={16} aria-hidden="true" />
                  <span>
                    {isPublicProfile
                      ? 'Perfil «Pública»: Windows puede bloquear al celular en Wi-Fi.'
                      : 'Reglas de Firewall para red local pendientes.'}
                  </span>
                </div>
                <p className="lan-alert-body">
                  Solo abre tu subred local (<code>LocalSubnet</code>), nunca Internet. No lo
                  actives en redes públicas.
                </p>
                <div className="lan-alert-actions">
                  <Button
                    type="button"
                    size="sm"
                    disabled={busy}
                    onClick={() => void configureFirewall()}
                  >
                    Permitir en Firewall
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => setShowCommand(v => !v)}
                  >
                    <Terminal size={13} aria-hidden="true" />
                    {showCommand ? 'Ocultar' : 'Ver comando'}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => void copyText(info.firewallCommand, 'Comando copiado', 'cmd')}
                  >
                    {copiedKey === 'cmd' ? <Check size={13} /> : <Copy size={13} />}
                    {copiedKey === 'cmd' ? 'Copiado' : 'Copiar'}
                  </Button>
                </div>
                {showCommand && <pre className="lan-command">{info.firewallCommand}</pre>}
              </div>
            ))}

          <div className="lan-relay-card">
            <div>
              <strong>Permitir relay cifrado iroh</strong>
              <p>Para datos móviles (4G/5G), otro router o Wi-Fi aislado.</p>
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
        </div>

        {pairingUri && pairingUrl && (
          <aside className="lan-qr-card" aria-label="Código QR para emparejar celular">
            <div className="lan-qr-head">
              <Smartphone size={15} aria-hidden="true" />
              <strong>Emparejar celular</strong>
            </div>
            <div className="lan-qr-frame">
              <QrCode value={pairingUri} size={164} />
            </div>
            <p className="lan-qr-hint">
              Escanea el QR o pulsa <strong>«Buscar en red»</strong> en Android. La OTP nunca se
              incluye.
            </p>
            <code className="lan-qr-url" title={pairingUrl}>
              {pairingUrl}
            </code>
            <div className="lan-qr-actions">
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void copyText(pairingUri, 'Enlace codedesk:// copiado', 'uri')}
              >
                {copiedKey === 'uri' ? <Check size={13} /> : <Link2 size={13} />}
                {copiedKey === 'uri' ? 'Copiado' : 'Enlace'}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void copyText(pairingUrl, 'URL copiada', 'url')}
              >
                {copiedKey === 'url' ? <Check size={13} /> : <Copy size={13} />}
                {copiedKey === 'url' ? 'Copiado' : 'URL'}
              </Button>
            </div>
          </aside>
        )}
      </div>

      <div className="lan-tips">
        <div>
          <strong>Mismo router:</strong> activa <em>Servidor LAN</em>, permite el Firewall si
          aparece y enciende <em>Recibir conexiones</em> en Inicio.
        </div>
        <div>
          <strong>Fuera de casa:</strong> configura un servidor HTTPS en <em>Servidor propio</em> y
          activa <em>Permitir relay</em> en ambos equipos.
        </div>
      </div>

      {(error || info?.lastError) && (
        <p className="field-error" role="alert">
          {error || info?.lastError}
        </p>
      )}
    </div>
  );
}
