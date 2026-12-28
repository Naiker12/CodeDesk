// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState } from 'react';
import { Check, ChevronDown, Download, Loader2, LockKeyhole, Moon, RefreshCw, ShieldCheck, Sun } from 'lucide-react';
import { isTauri } from '@tauri-apps/api/core';
import { useStore } from '../../shared/lib/store';
import { encodeServerUri, parseServerUri } from '../../shared/lib/server-uri';
import { storageClient, type AuditDto } from '../../shared/ipc/storage';
import { Button } from '../../shared/ui/button';
import { Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxList } from '../../shared/ui/combobox';
import { formatId } from '../../shared/lib/utils';
import { PageTitle } from '../../app/components';
import { LanPanel } from '../lan/LanPanel';
import { useUpdaterStore } from '../updater/updater-store';

const QUALITY_OPTIONS = ['Fluidez', 'Equilibrado', 'Nitidez'] as const;
export default function Settings({ notify }: { notify: (value: string) => void }) {
  const {
    theme,
    toggleTheme,
    alias,
    setAlias,
    quality,
    setQuality,
    server,
    setServer,
    windowsNotifications,
    setWindowsNotifications,
    inAppToasts,
    setInAppToasts,
  } = useStore();
  const [name, setName] = useState(alias);
  const [address, setAddress] = useState(server);
  const [audit, setAudit] = useState<AuditDto[]>([]);
  const desktopStorage = storageClient.isAvailable();
  const desktopApp = isTauri();
  const {
    currentVersion,
    update,
    checkState,
    checkError,
    lastCheckedAt,
    setOpen: setUpdateOpen,
    checkForUpdates,
  } = useUpdaterStore();
  useEffect(() => { setName(alias); }, [alias]);
  useEffect(() => { setAddress(server); }, [server]);
  async function loadAudit() {
    if (!desktopStorage) return;
    try {
      const rows = await storageClient.listAudit(20);
      if (rows) setAudit(rows);
    } catch (err) {
      notify(`No se pudo leer la auditoría local: ${String(err)}`);
    }
  }
  useEffect(() => { void loadAudit(); }, [desktopStorage]);
  return <div className="subpage settings-page"><PageTitle title="Ajustes." description="Configura el nombre del equipo, apariencia, calidad y servidor."/><section className="settings-section"><div><h2>General</h2><p>Tu equipo y tu experiencia.</p></div><div className="settings-fields"><form onSubmit={e => { e.preventDefault(); if (!name.trim()) return; setAlias(name.trim()); notify('Nombre del equipo guardado'); }} className="alias-form"><label>Nombre de este equipo<input value={name} onChange={e => setName(e.target.value)} maxLength={60} required/></label><Button variant="outline" size="sm" type="submit">Guardar</Button></form><div className="setting-row"><div><strong>Apariencia</strong><p>Elige el ambiente de tu espacio.</p></div><Button variant="outline" size="sm" onClick={toggleTheme}>{theme === 'dark' ? <Moon size={15}/> : <Sun size={15}/>} {theme === 'dark' ? 'Oscuro' : 'Claro'}<ChevronDown size={13}/></Button></div><div className="setting-row"><div><strong>Calidad preferida</strong><p>Se aplicará cuando esté disponible la transmisión.</p></div><div className="settings-combobox"><Combobox items={QUALITY_OPTIONS} value={quality} onValueChange={(next: string | null) => { if (next && next !== quality) { setQuality(next); notify('Preferencia guardada'); } }} autoHighlight><ComboboxInput aria-label="Calidad preferida" placeholder="Seleccionar calidad…" /><ComboboxContent align="end"><ComboboxEmpty>Sin opciones coincidentes.</ComboboxEmpty><ComboboxList>{(q: string) => <ComboboxItem key={q} value={q}>{q}</ComboboxItem>}</ComboboxList></ComboboxContent></Combobox></div></div></div></section><section className="settings-section"><div><h2>Seguridad</h2><p>Siempre visible. Siempre con permiso.</p></div><div className="settings-fields"><div className="setting-row"><div><strong>Acceso desatendido</strong><p>Desactivado. Disponible en una fase posterior.</p></div><span className="neutral-pill"><LockKeyhole size={14}/>Desactivado</span></div><div className="setting-row"><div><strong>Consentimiento explícito</strong><p>El host debe aceptar cada solicitud y sus permisos.</p></div><ShieldCheck className="green" size={21}/></div>{desktopStorage && <div className="setting-row" style={{ alignItems: 'flex-start', flexDirection: 'column', gap: 8 }}><div style={{ display: 'flex', width: '100%', justifyContent: 'space-between', alignItems: 'center' }}><div><strong>Auditoría local (SQLite)</strong><p>Últimos eventos P2P sin OTP ni claves.</p></div><Button variant="outline" size="sm" onClick={() => void loadAudit()}><RefreshCw size={14}/>Actualizar</Button></div>{audit.length ? <div style={{ width: '100%', display: 'grid', gap: 4 }}>{audit.map(item => <div key={item.id} className="muted small-text" style={{ display: 'flex', justifyContent: 'space-between', gap: 12 }}><span><code>{item.eventType}</code>{item.peerId ? ` · ${formatId(item.peerId)}` : ''} — {item.detail}</span><span>{new Date(item.atMs).toLocaleString('es', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}</span></div>)}</div> : <p className="muted small-text">Sin eventos registrados todavía.</p>}</div>}</div></section><section className="settings-section"><div><h2>Notificaciones</h2><p>Controla los avisos de escritorio y de la interfaz.</p></div><div className="settings-fields"><div className="setting-row"><div><strong>Notificaciones de Windows</strong><p>Muestra un aviso del sistema cuando llega una solicitud de conexión entrante.</p></div><button type="button" role="switch" className="settings-switch" aria-label="Notificaciones de Windows" aria-checked={windowsNotifications} onClick={() => { const next = !windowsNotifications; setWindowsNotifications(next); notify(next ? 'Notificaciones de Windows activadas' : 'Notificaciones de Windows desactivadas'); }}><span /></button></div><div className="setting-row"><div><strong>Avisos informativos en la app (toast)</strong><p>Muestra avisos breves arriba (por ejemplo «Copiado»). Nunca desactiva el diálogo obligatorio de Aceptar / Rechazar.</p></div><button type="button" role="switch" className="settings-switch" aria-label="Avisos informativos en la app" aria-checked={inAppToasts} onClick={() => { const next = !inAppToasts; setInAppToasts(next); }}><span /></button></div></div></section><section className="settings-section"><div><h2>Red local y móvil</h2><p>Conecta tu celular por Wi-Fi a este PC por cable Ethernet, o prepara otras redes.</p></div><div className="settings-fields"><LanPanel notify={notify}/></div></section><section className="settings-section"><div><h2>Servidor propio</h2><p>Tu infraestructura, tus reglas.</p></div><div className="settings-fields"><form className="settings-form" onSubmit={e => { e.preventDefault(); let next = ''; if (address.trim()) { const parsed = parseServerUri(address); if (!parsed) { notify('Introduce una URL http/https o enlace codedesk://server?url=… válido, sin credenciales.'); return; } next = parsed; } setAddress(next); setServer(next); notify('Dirección guardada como preferencia local'); }}><label>Dirección del servidor o enlace codedesk://<input type="text" placeholder="https://codedesk.empresa.com o codedesk://server?url=…" value={address} onChange={e => setAddress(e.target.value)}/></label><p className="muted small-text">Se usa como servidor rendezvous predeterminado en sesiones P2P. Puedes pegar un enlace <code>codedesk://server?url=…</code> para configurarlo.</p><div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}><Button variant="outline" type="submit">Guardar dirección<Check size={15}/></Button>{parseServerUri(address) && <Button variant="outline" type="button" onClick={() => { const uri = encodeServerUri(parseServerUri(address)!); if (!uri) return; void navigator.clipboard.writeText(uri).then(() => notify('Enlace codedesk:// copiado')).catch(() => notify('No se pudo copiar el enlace')); }}>Copiar enlace QR</Button>}</div></form></div></section><section className="settings-section"><div><h2>Actualizaciones</h2><p>Instaladores firmados verificados contra GitHub Releases.</p></div><div className="settings-fields"><div className="setting-row"><div><strong>{currentVersion ? `CodeDesk v${currentVersion}` : desktopApp ? 'CodeDesk' : 'Vista previa web'}</strong><p>{!desktopApp ? 'Las actualizaciones automáticas funcionan en la app de escritorio.' : checkState === 'checking' ? 'Buscando nuevas versiones…' : checkState === 'available' && update ? `Nueva versión disponible: v${update.version}` : checkState === 'up-to-date' ? `Estás al día${lastCheckedAt ? ` · comprobado ${new Date(lastCheckedAt).toLocaleTimeString('es', { hour: '2-digit', minute: '2-digit' })}` : ''}` : checkState === 'error' ? (checkError?.message ?? 'No se pudo comprobar actualizaciones.') : 'Se comprueba automáticamente cada 6 horas.'}</p></div>{update ? <Button size="sm" onClick={() => setUpdateOpen(true)}><Download size={14}/>Ver v{update.version}</Button> : <Button variant="outline" size="sm" disabled={!desktopApp || checkState === 'checking'} onClick={() => void checkForUpdates(true)}>{checkState === 'checking' ? <Loader2 size={14} className="update-spin"/> : <RefreshCw size={14}/>}{checkState === 'checking' ? 'Comprobando…' : 'Buscar actualizaciones'}</Button>}</div></div></section></div>;
}
