// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { Download } from 'lucide-react';
import { Button } from '../../shared/ui/button';
import { Dialog } from '../../shared/ui/dialog';
import './updater.css';

const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
type Phase = 'idle' | 'downloading' | 'installing' | 'error';

export function UpdateButton() {
  const [update, setUpdate] = useState<Update | null>(null);
  const [open, setOpen] = useState(false);
  const [phase, setPhase] = useState<Phase>('idle');
  const [received, setReceived] = useState(0);
  const [total, setTotal] = useState(0);

  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    const look = () =>
      check({ timeout: 15000 })
        .then(found => alive && found && setUpdate(found))
        .catch(error => console.warn('No se pudo buscar actualizaciones', error));
    void look();
    const timer = window.setInterval(look, CHECK_EVERY_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);

  if (!update) return null;
  const busy = phase === 'downloading' || phase === 'installing';
  const percent = total ? Math.min(100, Math.round((received / total) * 100)) : 0;

  async function install() {
    if (!update) return;
    setPhase('downloading');
    setReceived(0);
    setTotal(0);
    try {
      await update.download(event => {
        if (event.event === 'Started') setTotal(event.data.contentLength ?? 0);
        if (event.event === 'Progress') setReceived(n => n + event.data.chunkLength);
      });
      setPhase('installing');
      // El viewer en ejecución bloquearía su .exe durante la instalación.
      await invoke('stop_all_for_update');
      await update.install();
      // En Windows el instalador cierra y reabre la app; esto cubre las demás plataformas.
      await relaunch();
    } catch (error) {
      console.error('Falló la actualización', error);
      setPhase('error');
    }
  }

  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <Download size={14} />
        Actualizar
      </Button>
      <Dialog
        open={open}
        onOpenChange={next => !busy && setOpen(next)}
        title={`CodeDesk ${update.version} está disponible`}
        description={`Tienes la versión ${update.currentVersion}. Al actualizar se cierran las sesiones activas y la app se reinicia.`}
      >
        {update.body && <p className="update-notes">{update.body}</p>}
        {busy && (
          <div className="update-progress">
            <progress max={100} value={phase === 'installing' ? 100 : total ? percent : undefined} />
            <span aria-live="polite">
              {phase === 'installing' ? 'Instalando y reiniciando…' : `Descargando… ${total ? `${percent} %` : ''}`}
            </span>
          </div>
        )}
        {phase === 'error' && <p className="field-error">No se pudo actualizar. Revisa tu conexión e inténtalo de nuevo.</p>}
        <div className="dialog-actions">
          <Button variant="outline" disabled={busy} onClick={() => setOpen(false)}>Más tarde</Button>
          <Button disabled={busy} onClick={() => void install()}>
            {phase === 'error' ? 'Reintentar' : 'Actualizar y reiniciar'}
          </Button>
        </div>
      </Dialog>
    </>
  );
}
