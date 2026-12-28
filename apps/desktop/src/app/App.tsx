// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { Brand, Computer, Segments } from './components';
import { UpdateButton } from '../features/updater/UpdateButton';
import { LanPanel } from '../features/lan/LanPanel';
import LocalPreview from '../features/local-preview/LocalPreview';
import { OnboardingDialog } from '../features/onboarding/OnboardingDialog';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
const Settings = lazy(() => import('../features/settings/Settings'));
const HistoryPage = lazy(() => import('../features/history/HistoryPage'));
const Contacts = lazy(() => import('../features/address-book/Contacts'));
const FilesPage = lazy(() => import('../features/files/FilesPage'));
const AuditPanel = lazy(() =>
  import('../features/audit/AuditPanel').then(m => ({ default: m.AuditPanel })),
);
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  CheckCheck,
  CircleHelp,
  Copy,
  Folder,
  History,
  Home,
  Keyboard,
  Link2,
  Monitor,
  Moon,
  Plus,
  RefreshCw,
  ScrollText,
  Search,
  Server,
  Settings2,
  ShieldCheck,
  Smartphone,
  Square,
  Star,
  Sun,
  Users,
  X,
} from 'lucide-react';
import { Button } from '../shared/ui/button';
import { Dialog } from '../shared/ui/dialog';
import { ErrorBoundary } from '../shared/ui/error-boundary';
import { IdCodeInput } from '../shared/ui/id-code-input';
import { formatId } from '../shared/lib/utils';
import { useStore, validateRemoteId, type Mode, type Page } from '../shared/lib/store';
import {
  generateOtp,
  lanClient,
  p2pClient,
  type P2pStatusDto,
  type PeerPermissionsDto,
} from '../shared/ipc/client';
import {
  useP2pSession,
  refreshP2pStatus,
  startP2pHost,
  connectP2pPeer,
  stopP2pSession,
  receptionLabel,
} from '../shared/lib/p2p-session';
import './reception.css';

const navigation = [
  { name: 'Inicio', icon: Home },
  { name: 'Contactos', icon: Users },
  { name: 'Archivos', icon: Folder },
  { name: 'Historial', icon: History },
] as const;

function formatPeerPermissions(perms?: PeerPermissionsDto | null): string {
  if (!perms) return 'Ver pantalla';
  const labels = [
    perms.screen && 'Ver pantalla',
    perms.input && 'Controlar mouse y teclado',
    perms.clipboard && 'Portapapeles',
    perms.files && 'Transferir archivos',
    perms.audio && 'Audio del sistema',
  ].filter(Boolean) as string[];
  return labels.length > 0 ? labels.join(' · ') : 'Ver pantalla';
}

function formatPeerRoute(status: P2pStatusDto): string {
  if (status.pathKind === 'direct' && status.remoteIp) return `Directa · ${status.remoteIp}`;
  if (status.pathKind === 'relay') return 'Vía relay cifrado (IP no directa)';
  if (status.remoteIp) return status.remoteIp;
  return 'Conexión cifrada';
}

function formatPeerSummary(status: P2pStatusDto): string {
  const parts: string[] = [];
  if (status.peerName) parts.push(status.peerName);
  if (status.peerDeviceId) parts.push(`ID ${formatId(status.peerDeviceId)}`);
  if (status.peerOs) parts.push(status.peerOs);
  return parts.length > 0 ? parts.join(' · ') : 'Sin metadatos adicionales reportados';
}

export default function App() {
  const {
    page,
    setPage,
    localId,
    theme,
    toggleTheme,
    devices,
    server,
    allowRelay,
    setAllowRelay,
    onboardingDone,
    setOnboardingDone,
    storageHydrated,
    inAppToasts,
    addHistory,
    hydrateFromStorage,
  } = useStore();
  const [mode, setMode] = useState<Mode>('Control');
  const [remoteId, setRemoteId] = useState('');
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [consentDismissed, setConsentDismissed] = useState(false);
  const { hostOtp, setHostOtp, status: p2pStatus, pending: p2pPending } = useP2pSession();
  const [palette, setPalette] = useState(false);
  const [query, setQuery] = useState('');
  const [help, setHelp] = useState(false);
  const [lanOpen, setLanOpen] = useState(false);
  const [onboardingReplay, setOnboardingReplay] = useState(false);
  const [auditOpen, setAuditOpen] = useState(false);
  const [connectTarget, setConnectTarget] = useState<{ id: string; mode: Mode } | null>(null);
  const [connectOtp, setConnectOtp] = useState('');
  const [rendezvousUrl, setRendezvousUrl] = useState(server || 'http://127.0.0.1:21116');
  const [urlDirty, setUrlDirty] = useState(false);
  const relay = allowRelay;
  const setRelay = setAllowRelay;
  const [connectCodec, setConnectCodec] = useState<'h264-hw' | 'h264'>('h264-hw');
  const [connectAudio, setConnectAudio] = useState(false);
  const [busy, setBusy] = useState(false);
  const p2pActive = p2pStatus.running;
  const [connectError, setConnectError] = useState('');
  const idInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  useEffect(() => {
    if (!urlDirty && server) setRendezvousUrl(server);
  }, [server, urlDirty]);
  useEffect(() => {
    void hydrateFromStorage().then(err => {
      if (err) setNotice(err);
    });
  }, [hydrateFromStorage]);
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setPalette(s => !s);
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, []);
  useEffect(() => {
    void refreshP2pStatus();
    const timer = setInterval(() => void refreshP2pStatus(), 1000);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(''), 3500);
    return () => clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    if (p2pStatus.phase !== 'awaiting-consent') setConsentDismissed(false);
  }, [p2pStatus.phase]);

  function notify(message: string) {
    if (inAppToasts) setNotice(message);
  }

  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      notify('Copiado al portapapeles');
    } catch {
      setNotice('No se pudo copiar. Selecciona el texto para copiarlo.');
    }
  }

  async function requestConnect(id = remoteId, nextMode: Mode = mode) {
    if (busy) return;
    if (p2pActive || p2pPending) {
      setError('Detén el proceso P2P activo antes de iniciar otra conexión.');
      return;
    }
    const clean = id.replace(/\s/g, '');
    const validation = validateRemoteId(clean, localId);
    if (validation) {
      setError(validation);
      idInput.current?.focus();
      return;
    }
    setError('');
    setConnectError('');
    setConnectOtp('');
    setConnectTarget({ id: clean, mode: nextMode });
  }

  async function launchP2pConnect() {
    if (!connectTarget || busy) return;
    if (!p2pClient.isAvailable()) {
      setConnectError('La conexión P2P nativa requiere la app de escritorio (npm run desktop).');
      return;
    }
    setBusy(true);
    setConnectError('');
    try {
      await connectP2pPeer({
        codec: connectCodec,
        remoteId: connectTarget.id,
        rendezvousUrl,
        otp: connectOtp,
        requestInput: connectTarget.mode === 'Control',
        requestClipboard: connectTarget.mode === 'Control',
        requestFiles: connectTarget.mode === 'Archivos',
        requestAudio: connectTarget.mode !== 'Archivos' && connectAudio,
        relay,
      });
      const known = devices.find(d => d.id === connectTarget.id);
      addHistory({
        key: crypto.randomUUID(),
        id: connectTarget.id,
        name: known?.name ?? `Equipo ${formatId(connectTarget.id)}`,
        at: new Date().toISOString(),
        duration: 0,
        direction: 'out',
        mode: connectTarget.mode,
      });
      setConnectTarget(null);
      setConnectOtp('');
      setNotice('Conectando por iroh + SPAKE2… Pulsa Esc en el viewer para cortar.');
    } catch (e) {
      setConnectError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function stopP2p() {
    if (!p2pClient.isAvailable() || busy) return;
    setBusy(true);
    try {
      await stopP2pSession();
      setNotice('Proceso P2P detenido');
    } catch (e) {
      setNotice(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function toggleReception() {
    if (busy || p2pPending) return;
    if (!p2pClient.isAvailable()) {
      setNotice('Recibir conexiones requiere la app de escritorio (npm run desktop).');
      return;
    }
    if (p2pStatus.running) {
      if (p2pStatus.role === 'host') await stopP2p();
      return;
    }
    setBusy(true);
    try {
      const lan = await lanClient.getUrls().catch(() => null);
      const effectiveUrl =
        lan?.running && lan.localHostUrl && (!server || server === lan.url || rendezvousUrl === lan.url)
          ? lan.localHostUrl
          : rendezvousUrl;
      await startP2pHost({
        codec: 'h264', deviceId: localId, rendezvousUrl: effectiveUrl, otp: hostOtp,
        allowInput: false, allowClipboard: false, allowFiles: false, allowAudio: false,
        monitor: 1, relay,
      });
    } catch (error) {
      setNotice(String(error));
    } finally {
      setBusy(false);
    }
  }

  const commands = [
    ...devices.map(d => ({
      label: `Conectar a ${d.name}`,
      icon: Monitor,
      action: () => {
        setPage('Inicio');
        void requestConnect(d.id, mode);
      },
    })),
    { label: 'Copiar mi ID', icon: Copy, action: () => void copy(formatId(localId)) },
    { label: 'Ver registro de auditoría', icon: ScrollText, action: () => setAuditOpen(true) },
    { label: 'Ver introducción inicial', icon: CircleHelp, action: () => setOnboardingReplay(true) },
    { label: `Cambiar a modo ${theme === 'dark' ? 'claro' : 'oscuro'}`, icon: Sun, action: toggleTheme },
    ...(['Contactos', 'Archivos', 'Historial', 'Ajustes'] as Page[]).map(name => ({
      label: `Abrir ${name.toLowerCase()}`,
      icon: ArrowRight,
      action: () => setPage(name),
    })),
  ].filter(c => c.label.toLocaleLowerCase().includes(query.toLocaleLowerCase()));

  const cleanRemote = remoteId.replace(/\s/g, '');
  const wireState = p2pStatus.phase === 'connected'
    ? 'connected'
    : p2pStatus.phase === 'error' || p2pStatus.phase === 'unavailable'
      ? 'error'
      : p2pStatus.receiving
        ? 'waiting'
        : p2pStatus.phase === 'starting' || p2pStatus.phase === 'connecting' || p2pStatus.phase === 'awaiting-consent' || p2pPending
          ? 'connecting'
          : error
            ? 'error'
            : cleanRemote.length === 9
              ? 'ready'
              : cleanRemote.length > 0
                ? 'typing'
                : 'idle';
  const wireLabel = p2pStatus.phase === 'awaiting-consent' ? 'Esperando tu aceptación'
    : p2pStatus.phase === 'connected' ? 'Conectado'
    : p2pStatus.receiving ? 'Esperando conexiones'
      : wireState === 'connecting' ? 'Conectando…'
        : wireState === 'error' ? 'Conexión no disponible' : 'Sin conexión activa';

  return (
    <div className="app-shell">
      {p2pStatus.running &&
        p2pStatus.role === 'host' &&
        (p2pStatus.phase === 'awaiting-consent' || p2pStatus.phase === 'connected') && (
          <aside
            className="host-session-banner"
            data-phase={p2pStatus.phase}
            role="alert"
            aria-label={
              p2pStatus.phase === 'awaiting-consent'
                ? 'Solicitud entrante pendiente'
                : 'Sesión remota activa'
            }
          >
            <ShieldCheck size={18} />
            <div>
              <strong>
                {p2pStatus.phase === 'awaiting-consent'
                  ? 'Solicitud entrante · responde en la ventana de CodeDesk'
                  : 'Sesión remota activa en este equipo'}
              </strong>
              <span className="banner-perms">
                {formatPeerSummary(p2pStatus)} · {formatPeerRoute(p2pStatus)}
              </span>
              {p2pStatus.peerId && <code title={p2pStatus.peerId}>{p2pStatus.peerId}</code>}
              <span className="banner-perms">
                Permisos: {formatPeerPermissions(p2pStatus.peerPermissions)}
              </span>
            </div>
            <Button
              variant="destructive"
              onClick={() => void stopP2p()}
              disabled={busy || p2pPending}
            >
              {p2pStatus.phase === 'awaiting-consent'
                ? 'Rechazar y detener'
                : 'Terminar acceso remoto'}
            </Button>
          </aside>
        )}
      <header className="titlebar">
        <Brand />
        <span className="titlebar-divider" />
        <span className="titlebar-caption">Tu espacio de conexión</span>
        <div className="titlebar-actions">
          <UpdateButton />
          <button
            className="command-trigger"
            onClick={() => {
              setQuery('');
              setPalette(true);
            }}
            aria-label="Abrir paleta de comandos"
          >
            <Search size={14} />
            <span>Buscar o ejecutar…</span>
            <kbd>Ctrl K</kbd>
          </button>
          <button
            className="icon-button"
            aria-label={theme === 'dark' ? 'Activar modo claro' : 'Activar modo oscuro'}
            onClick={toggleTheme}
          >
            {theme === 'dark' ? <Sun size={17} /> : <Moon size={17} />}
          </button>
        </div>
      </header>

      <aside className="sidebar">
        <nav aria-label="Navegación principal">
          {navigation.map(({ name, icon: Icon }) => (
            <button
              key={name}
              className={`nav-item ${page === name ? 'active' : ''}`}
              onClick={() => setPage(name)}
            >
              <Icon size={22} strokeWidth={1.6} />
              <span>{name}</span>
            </button>
          ))}
        </nav>
        <div className="sidebar-bottom">
          <button className="nav-item audit-nav-trigger" onClick={() => setAuditOpen(true)}>
            <ScrollText size={22} strokeWidth={1.6} />
            <span>Auditoría</span>
          </button>
          <button className="nav-item" onClick={() => setHelp(true)}>
            <CircleHelp size={22} strokeWidth={1.6} />
            <span>Ayuda</span>
          </button>
          <button
            className={`nav-item ${page === 'Ajustes' ? 'active' : ''}`}
            onClick={() => setPage('Ajustes')}
          >
            <Settings2 size={22} strokeWidth={1.6} />
            <span>Ajustes</span>
          </button>
        </div>
      </aside>

      <main className="main-content">
        {page === 'Inicio' && (
          <>
            <div className="section-title home-heading">
              <div>
                <h1>
                  Conexiones<span className="accent">.</span>
                </h1>
                <p>Comparte tu ID o ingresa el de otro equipo para iniciar una sesión P2P cifrada.</p>
              </div>
              {p2pActive ? (
                <Button variant="destructive" size="sm" onClick={() => void stopP2p()} disabled={busy}>
                  <Square size={14} />
                  Detener sesión P2P
                </Button>
              ) : (
                <span className="version-chip">v0.2.3</span>
              )}
            </div>

            <section
              className="connection-card dotted"
              data-state={wireState}
              aria-label="Conectar a otro equipo"
            >
              <div className="connection-visual" data-state={wireState}>
                <div className="visual-device">
                  <Computer />
                  <span className="device-tag">
                    <i />
                    Este equipo
                  </span>
                </div>
                <div className="connection-wire" aria-hidden="true">
                  <span className="wire-dash wire-dash-left" />
                  <span className="wire-node">
                    <Link2 size={18} />
                  </span>
                  <span className="wire-dash wire-dash-right" />
                  <span className="wire-label">{wireLabel}</span>
                </div>
                <div className="visual-device">
                  <Computer remote />
                  <span className="device-tag remote-tag">Equipo remoto</span>
                </div>
              </div>

              <div className="connection-forms">
                <div className="own-device">
                  <span className="field-eyebrow">TU ID</span>
                  <button
                    className="device-id"
                    onClick={() => void copy(formatId(localId))}
                    title="Copiar mi ID"
                  >
                    {localId.slice(0, 3)} <span>{localId.slice(3, 6)}</span> {localId.slice(6)}
                    <Copy size={17} />
                  </button>
                  <div className="password-row">
                    <span>OTP temporal</span>
                    <code>{hostOtp}</code>
                    <button
                      className="icon-button"
                      aria-label="Copiar OTP temporal"
                      onClick={() => void copy(hostOtp)}
                    >
                      <Copy size={15} />
                    </button>
                    <button
                      className="icon-button"
                      aria-label="Renovar OTP temporal"
                      disabled={p2pActive || p2pPending}
                      onClick={() => {
                        setHostOtp(generateOtp());
                        setNotice('OTP temporal renovada');
                      }}
                    >
                      <RefreshCw size={16} />
                    </button>
                  </div>
                  <span className="id-caption">Comparte tu ID y la OTP solo con quien confíes.</span>
                  <div className="reception-control" data-phase={p2pStatus.phase}>
                    <label className="reception-toggle">
                      <span>Recibir conexiones</span>
                      <button
                        type="button"
                        role="switch"
                        aria-label="Recibir conexiones"
                        aria-checked={p2pStatus.running && p2pStatus.role === 'host'}
                        disabled={busy || p2pPending || (p2pActive && p2pStatus.role !== 'host') || !storageHydrated}
                        onClick={() => void toggleReception()}
                      ><span /></button>
                    </label>
                    <span role="status" className="reception-status">
                      {p2pPending ? 'Actualizando recepción…' : receptionLabel(p2pStatus)}
                    </span>
                    <span className="id-caption">Inicio comparte solo pantalla del monitor 1. Más permisos en «Configurar P2P».</span>
                    <div className="lan-reception-row">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => setLanOpen(true)}
                      >
                        <Smartphone size={14} />
                        Conectar celular / LAN
                      </Button>
                    </div>
                    {p2pStatus.lastError && (() => {
                      const isRendezvousError =
                        /rendezvous|21116|\/v2\/challenge|error sending request/i.test(
                          p2pStatus.lastError,
                        );
                      const displayError = /error sending request/i.test(p2pStatus.lastError)
                        ? `No se pudo conectar al servidor rendezvous (${rendezvousUrl}). Verifica que esté encendido o configúralo en Ajustes → Servidor propio.`
                        : p2pStatus.lastError;
                      return (
                        <div className="reception-error-box" role="alert">
                          <p className="field-error">{displayError}</p>
                          {isRendezvousError && (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              onClick={() => setPage('Ajustes')}
                            >
                              Configurar servidor
                            </Button>
                          )}
                        </div>
                      );
                    })()}
                  </div>
                </div>

                <form
                  className="remote-form"
                  onSubmit={e => {
                    e.preventDefault();
                    void requestConnect();
                  }}
                >
                  <div className="remote-label-row">
                    <label htmlFor="remote-id">¿A cuál te conectas?</label>
                    <span className="input-count">{cleanRemote.length}/9</span>
                  </div>
                  <IdCodeInput
                    id="remote-id"
                    inputRef={idInput}
                    value={remoteId}
                    onChange={digits => {
                      setRemoteId(digits);
                      setError('');
                    }}
                    invalid={!!error}
                    ready={cleanRemote.length === 9 && !error}
                    describedBy={error ? 'connect-error' : 'remote-hint'}
                  />
                  <div className="connect-actions">
                    <Segments
                      options={['Control', 'Solo ver', 'Archivos']}
                      value={mode}
                      onChange={v => setMode(v as Mode)}
                    />
                    <Button type="submit" disabled={busy}>
                      Conectar
                      <ArrowRight size={17} />
                    </Button>
                  </div>
                  {error ? (
                    <p className="field-error" id="connect-error" role="alert">
                      {error}
                    </p>
                  ) : (
                    <p className="input-hint" id="remote-hint">
                      <ShieldCheck size={13} />
                      Cifrado iroh QUIC + autenticación SPAKE2.
                    </p>
                  )}
                </form>
              </div>
            </section>

            <div className="trust-strip">
              <span>
                <ShieldCheck size={15} />
                El control siempre está en tus manos
              </span>
              <i />
              <span>Permisos explícitos</span>
              <i />
              <span>Sin acceso desatendido</span>
              <button onClick={() => setHelp(true)}>
                Conoce cómo funciona
                <ArrowUpRight size={13} />
              </button>
            </div>

            <LocalPreview />

            <section className="recents">
              <div className="list-heading">
                <div>
                  <h2>
                    Equipos guardados<span>{devices.length.toString().padStart(2, '0')}</span>
                  </h2>
                  <p>Tus accesos frecuentes almacenados localmente.</p>
                </div>
                <button className="text-button" onClick={() => setPage('Contactos')}>
                  Ver todos los equipos
                  <ArrowRight size={15} />
                </button>
              </div>
              {devices.length ? (
                <div className="device-table">
                  <div className="table-head">
                    <span>EQUIPO</span>
                    <span>ID DEL EQUIPO</span>
                    <span>GRUPO</span>
                    <span />
                  </div>
                  {devices.map(device => (
                    <div className="device-row" key={device.id}>
                      <div className="device-name">
                        <span className="device-icon">
                          {device.group === 'Servidores' ? (
                            <Server size={19} />
                          ) : (
                            <Monitor size={19} />
                          )}
                        </span>
                        <div>
                          <strong>{device.name}</strong>
                          <span>{device.os}</span>
                        </div>
                      </div>
                      <code>{formatId(device.id)}</code>
                      <span className="muted small-text">{device.group}</span>
                      <div className="row-actions">
                        <button
                          className={`icon-button favorite ${device.favorite ? 'is-favorite' : ''}`}
                          aria-label={`${device.favorite ? 'Quitar' : 'Marcar'} favorito ${device.name}`}
                          onClick={() => useStore.getState().toggleFavorite(device.id)}
                        >
                          <Star size={15} fill={device.favorite ? 'currentColor' : 'none'} />
                        </button>
                        <Button
                          variant="outline"
                          size="sm"
                          onClick={() => void requestConnect(device.id, mode)}
                        >
                          Conectar
                          <ArrowUpRight size={14} />
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              ) : (
                <div className="empty-state dotted">
                  <Monitor size={32} />
                  <h2>No hay equipos guardados.</h2>
                  <p>Agrega tus equipos en Contactos o ingresa un ID arriba para conectarte.</p>
                  <Button variant="outline" onClick={() => setPage('Contactos')}>
                    <Plus size={15} />
                    Agregar equipo
                  </Button>
                </div>
              )}
            </section>

            <div className="bottom-tip">
              <Keyboard size={15} />
              <span>Menos clics, más conexión.</span>
              <span>Abre cualquier equipo con</span>
              <button
                onClick={() => {
                  setQuery('');
                  setPalette(true);
                }}
              >
                <kbd>Ctrl</kbd>
                <kbd>K</kbd>
              </button>
            </div>
          </>
        )}

        <ErrorBoundary compact resetKey={page} title="No se pudo cargar esta sección.">
          <Suspense fallback={<p className="muted small-text" role="status">Cargando…</p>}>
            {page === 'Contactos' && (
              <Contacts onConnect={id => requestConnect(id, mode)} notify={notify} />
            )}
            {page === 'Historial' && (
              <HistoryPage onConnect={id => requestConnect(id, mode)} />
            )}
            {page === 'Archivos' && (
              <FilesPage onBack={() => setPage('Inicio')} notify={notify} />
            )}
            {page === 'Ajustes' && <Settings notify={notify} />}
          </Suspense>
        </ErrorBoundary>

        <footer className="app-footer">
          <span>
            <Brand small /> Hecho para conectar.
          </span>
        </footer>
      </main>

      <div className="statusbar">
        <span>
          <span className="status-dot" />
          {p2pClient.isAvailable() ? (
            <>
              Listo <span className="statusbar-dim">· P2P iroh + SPAKE2</span>
            </>
          ) : (
            <>
              Vista web <span className="statusbar-dim">· P2P requiere app de escritorio</span>
            </>
          )}
        </span>
        <span>
          <ShieldCheck size={12} />
          Permisos bajo tu control
          <span className="statusbar-divider" />
          CodeDesk 0.2.3
        </span>
      </div>

      {notice && (
        <div role="status" className="toast">
          <CheckCheck size={17} />
          {notice}
          <button aria-label="Cerrar aviso" onClick={() => setNotice('')}>
            <X size={14} />
          </button>
        </div>
      )}

      <Dialog
        open={
          p2pStatus.running &&
          p2pStatus.role === 'host' &&
          p2pStatus.phase === 'awaiting-consent' &&
          !consentDismissed
        }
        onOpenChange={open => {
          if (!open) setConsentDismissed(true);
        }}
        title="Solicitud de conexión entrante"
        description="Un equipo remoto completó la autenticación OTP y espera tu decisión."
      >
        <div className="incoming-details">
          <div className="incoming-row">
            <span>Equipo (reportado)</span>
            <strong>{p2pStatus.peerName || 'Sin nombre'}</strong>
          </div>
          {p2pStatus.peerDeviceId && (
            <div className="incoming-row">
              <span>ID (reportado)</span>
              <code>{formatId(p2pStatus.peerDeviceId)}</code>
            </div>
          )}
          {p2pStatus.peerOs && (
            <div className="incoming-row">
              <span>Sistema (reportado)</span>
              <strong>{p2pStatus.peerOs}</strong>
            </div>
          )}
          <div className="incoming-row">
            <span>Dirección / Ruta</span>
            <strong>{formatPeerRoute(p2pStatus)}</strong>
          </div>
          <div className="incoming-row">
            <span>Permisos</span>
            <strong>{formatPeerPermissions(p2pStatus.peerPermissions)}</strong>
          </div>
          {p2pStatus.peerId && (
            <div className="incoming-row">
              <span>Identidad Ed25519</span>
              <code className="incoming-key" title={p2pStatus.peerId}>
                {p2pStatus.peerId}
              </code>
            </div>
          )}
        </div>
        <p className="incoming-note">
          El nombre, ID y SO son reportados por el equipo remoto (no verificados). La identidad
          criptográfica verificada es la clave Ed25519. Para permitir el acceso, pulsa{' '}
          <strong>Aceptar</strong> en la ventana flotante protegida de CodeDesk.
        </p>
        <div className="dialog-actions">
          <Button variant="outline" onClick={() => setConsentDismissed(true)}>
            Ocultar aviso
          </Button>
          <Button
            variant="destructive"
            onClick={() => void stopP2p()}
            disabled={busy || p2pPending}
          >
            Rechazar y detener
          </Button>
        </div>
      </Dialog>

      <Dialog
        open={palette}
        onOpenChange={setPalette}
        title="¿Qué quieres hacer?"
        description="Busca un equipo o una acción. Ctrl + K para abrir la paleta."
        className="command-dialog"
      >
        <div className="palette-search">
          <Search size={20} />
          <input
            autoFocus
            aria-label="Buscar comando"
            placeholder="Busca un equipo o una acción…"
            value={query}
            onChange={e => setQuery(e.target.value)}
          />
          <kbd>ESC</kbd>
        </div>
        <div className="command-list">
          {commands.length ? (
            commands.map(({ label, icon: Icon, action }) => (
              <button
                key={label}
                onClick={() => {
                  setPalette(false);
                  action();
                }}
              >
                <Icon size={18} />
                <span>{label}</span>
                <ArrowUpRight size={14} />
              </button>
            ))
          ) : (
            <p className="muted">No encontramos acciones con ese nombre.</p>
          )}
        </div>
      </Dialog>

      <Dialog
        open={auditOpen}
        onOpenChange={setAuditOpen}
        title="Registro de auditoría."
        description="Eventos de seguridad, sesiones, archivos y ajustes guardados localmente en SQLite."
        className="audit-dialog"
      >
        <ErrorBoundary compact resetKey={auditOpen} title="No se pudo cargar la auditoría.">
          <Suspense fallback={<p className="muted small-text" role="status">Cargando auditoría…</p>}>
            <AuditPanel notify={setNotice} />
          </Suspense>
        </ErrorBoundary>
      </Dialog>

      <Dialog
        open={help}
        onOpenChange={setHelp}
        title="Conectar debería ser sencillo."
        description="CodeDesk · Escritorio remoto P2P"
      >
        <div className="help-steps">
          <p>
            <span>01</span>Comparte tu ID y tu OTP temporal de un solo uso.
          </p>
          <p>
            <span>02</span>El otro equipo se conecta usando tu servidor rendezvous.
          </p>
          <p>
            <span>03</span>El host decide qué permisos conceder y puede cortar al instante.
          </p>
        </div>
        <div className="info-banner">
          <ShieldCheck size={21} />
          <p>
            Transporte cifrado QUIC (iroh) con autenticación SPAKE2 ligada a las claves Ed25519 de
            ambos equipos. La OTP nunca se envía en texto plano.
          </p>
        </div>
        <div className="dialog-actions">
          <Button
            variant="outline"
            type="button"
            onClick={() => {
              setHelp(false);
              setOnboardingReplay(true);
            }}
          >
            Ver introducción
          </Button>
          <Button onClick={() => setHelp(false)}>
            Entendido
            <Check size={16} />
          </Button>
        </div>
      </Dialog>

      <OnboardingDialog
        open={onboardingReplay || (storageHydrated && !onboardingDone)}
        onComplete={() => {
          setOnboardingReplay(false);
          setOnboardingDone(true);
        }}
      />

      <Dialog
        open={lanOpen}
        onOpenChange={setLanOpen}
        className="lan-dialog"
        title="Conectar celular / Red local."
        description="Configura la red local, el Firewall y el código QR para vincular tu teléfono."
      >
        <LanPanel
          notify={setNotice}
          onServerUrlApplied={url => {
            setUrlDirty(false);
            setRendezvousUrl(url);
          }}
        />
      </Dialog>

      <Dialog
        open={!!connectTarget}
        onOpenChange={open => {
          if (!open) setConnectTarget(null);
        }}
        title="Conectar por P2P."
        description="Autenticación SPAKE2 sobre QUIC cifrado (iroh)."
      >
        <form
          className="settings-form"
          onSubmit={e => {
            e.preventDefault();
            void launchP2pConnect();
          }}
        >
          <p className="consent-id">
            {connectTarget ? `${formatId(connectTarget.id)} · ${connectTarget.mode}` : ''}
          </p>
          <label>
            Servidor rendezvous (HTTP o HTTPS)
            <input
              value={rendezvousUrl}
              onChange={e => {
                setUrlDirty(true);
                setRendezvousUrl(e.target.value);
              }}
              placeholder="https://codedesk.tu-dominio.com"
            />
          </label>
          <label>
            OTP del equipo remoto
            <input
              autoFocus
              value={connectOtp}
              onChange={e => setConnectOtp(e.target.value)}
              placeholder="Introduce la OTP"
              maxLength={64}
            />
          </label>
          <label>
            Códec de video
            <select
              aria-label="Códec de video P2P"
              value={connectCodec}
              onChange={e => setConnectCodec(e.target.value as 'h264-hw' | 'h264')}
            >
              <option value="h264-hw">H.264 · hardware (D3D11 zero-copy)</option>
              <option value="h264">H.264 · software (respaldo compatible)</option>
            </select>
          </label>
          {connectTarget?.mode !== 'Archivos' && (
            <label className="p2p-check">
              <input
                type="checkbox"
                checked={connectAudio}
                onChange={e => setConnectAudio(e.target.checked)}
              />
              Solicitar audio remoto (Opus 48 kHz)
            </label>
          )}
          <label className="p2p-check">
            <input
              type="checkbox"
              checked={relay}
              onChange={e => setRelay(e.target.checked)}
            />
            Usar relay cifrado iroh (redes distintas)
          </label>
          {connectError && (
            <p className="field-error" role="alert">
              {connectError}
            </p>
          )}
          <div className="dialog-actions">
            <Button variant="outline" type="button" onClick={() => setConnectTarget(null)}>
              Cancelar
            </Button>
            <Button type="submit" disabled={busy || connectOtp.trim().length < 6}>
              Conectar P2P
              <ArrowRight size={16} />
            </Button>
          </div>
        </form>
      </Dialog>
    </div>
  );
}
