// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useMemo, useState } from 'react';
import { isTauri } from '@tauri-apps/api/core';
import {
  AlertTriangle,
  ArrowRight,
  Check,
  CheckCircle2,
  Copy,
  Download,
  Loader2,
  RefreshCw,
  ShieldCheck,
} from 'lucide-react';
import { Button } from '../../shared/ui/button';
import { Dialog } from '../../shared/ui/dialog';
import { useUpdaterStore } from './updater-store';
import {
  formatBytes,
  formatEta,
  formatPublishDate,
  formatSpeed,
  parseReleaseNotes,
} from './updater-utils';
import './updater.css';

const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;

export function UpdateButton() {
  const {
    update,
    open,
    phase,
    installError,
    received,
    total,
    speedBps,
    setOpen,
    loadCurrentVersion,
    checkForUpdates,
    installUpdate,
  } = useUpdaterStore();
  const [copiedLink, setCopiedLink] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    void loadCurrentVersion();
    void checkForUpdates(false);
    const timer = window.setInterval(() => void checkForUpdates(false), CHECK_EVERY_MS);
    return () => window.clearInterval(timer);
  }, [loadCurrentVersion, checkForUpdates]);

  useEffect(() => {
    if (!copiedLink) return;
    const t = window.setTimeout(() => setCopiedLink(null), 1800);
    return () => window.clearTimeout(t);
  }, [copiedLink]);

  const parsedNotes = useMemo(() => parseReleaseNotes(update?.body), [update?.body]);
  const publishedLabel = useMemo(() => formatPublishDate(update?.date), [update?.date]);

  if (!update) return null;

  const busy = phase === 'downloading' || phase === 'stopping' || phase === 'installing';
  const percent = total > 0 ? Math.min(100, Math.round((received / total) * 100)) : 0;
  const speedText = phase === 'downloading' ? formatSpeed(speedBps) : null;
  const etaText =
    phase === 'downloading' && total > 0 ? formatEta(total - received, speedBps) : null;

  const step1State =
    phase === 'downloading'
      ? 'active'
      : phase === 'stopping' || phase === 'installing'
        ? 'done'
        : 'pending';
  const step2State =
    phase === 'stopping' ? 'active' : phase === 'installing' ? 'done' : 'pending';
  const step3State = phase === 'installing' ? 'active' : 'pending';

  async function copyUrl(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedLink(url);
    } catch {
      // Clipboard blocked; URL remains visible in code block.
    }
  }

  return (
    <>
      <button
        type="button"
        className="update-pill"
        onClick={() => setOpen(true)}
        aria-label={`Actualización disponible: CodeDesk ${update.version}`}
      >
        <span className="update-pill-dot" aria-hidden="true" />
        <Download size={13} aria-hidden="true" />
        <span>Actualizar</span>
        <span className="update-pill-version">v{update.version}</span>
      </button>

      <Dialog
        open={open}
        onOpenChange={next => {
          if (!busy) setOpen(next);
        }}
        className="update-dialog"
        title="Actualización disponible."
        description="Mantén CodeDesk al día con las últimas mejoras y correcciones."
      >
        <div className="update-card">
          <div className="update-version-row">
            <div className="update-versions">
              <span className="update-version-tag">v{update.currentVersion}</span>
              <ArrowRight size={14} aria-hidden="true" className="update-arrow" />
              <span className="update-version-tag is-new">v{update.version}</span>
            </div>
            {publishedLabel && <span className="update-date">{publishedLabel}</span>}
          </div>

          <div className="update-trust-row">
            <ShieldCheck size={15} aria-hidden="true" />
            <span>Instalador firmado con minisign y verificado antes de ejecutar.</span>
          </div>
        </div>

        {(parsedNotes.text.length > 0 || parsedNotes.links.length > 0) && (
          <div className="update-notes-card">
            <span className="update-section-label">Notas de la versión</span>
            {parsedNotes.text.length > 0 && (
              <ul className="update-notes-list">
                {parsedNotes.text.map((line, i) => (
                  <li key={`${i}-${line.slice(0, 12)}`}>{line}</li>
                ))}
              </ul>
            )}
            {parsedNotes.links.map(link => (
              <div className="update-link-row" key={link}>
                <code title={link}>{link.replace(/^https:\/\//i, '')}</code>
                <button
                  type="button"
                  className="update-copy-btn"
                  onClick={() => void copyUrl(link)}
                  aria-label="Copiar enlace de la versión"
                >
                  {copiedLink === link ? <Check size={13} /> : <Copy size={13} />}
                  <span>{copiedLink === link ? 'Copiado' : 'Copiar'}</span>
                </button>
              </div>
            ))}
          </div>
        )}

        {busy ? (
          <div className="update-progress-card" role="status" aria-live="polite">
            <div className="update-progress-head">
              <strong>
                {phase === 'installing'
                  ? 'Instalando y reiniciando…'
                  : phase === 'stopping'
                    ? 'Cerrando sesiones activas…'
                    : 'Descargando instalador…'}
              </strong>
              <span className="update-progress-percent">
                {phase === 'downloading' ? (total > 0 ? `${percent}%` : '…') : '100%'}
              </span>
            </div>

            <div
              className={`update-bar${phase === 'downloading' && total === 0 ? ' is-indeterminate' : ''}`}
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={phase === 'downloading' ? (total > 0 ? percent : undefined) : 100}
            >
              <span
                className="update-bar-fill"
                style={{
                  width: `${phase === 'downloading' ? (total > 0 ? percent : 38) : 100}%`,
                }}
              />
            </div>

            <div className="update-progress-meta">
              <span>
                {phase === 'downloading'
                  ? total > 0
                    ? `${formatBytes(received)} / ${formatBytes(total)}`
                    : received > 0
                      ? `${formatBytes(received)} descargados`
                      : 'Conectando con GitHub Releases…'
                  : 'Preparando reinicio automático'}
              </span>
              {(speedText || etaText) && (
                <span>
                  {[speedText, etaText].filter(Boolean).join(' · ')}
                </span>
              )}
            </div>

            <ol className="update-steps">
              <li data-state={step1State}>
                <StepIcon state={step1State} />
                <span>Descargar y verificar firma</span>
              </li>
              <li data-state={step2State}>
                <StepIcon state={step2State} />
                <span>Cerrar sesiones activas</span>
              </li>
              <li data-state={step3State}>
                <StepIcon state={step3State} />
                <span>Instalar y reiniciar CodeDesk</span>
              </li>
            </ol>
          </div>
        ) : (
          <div className="update-warning">
            <AlertTriangle size={15} aria-hidden="true" />
            <span>
              Al actualizar se cerrarán las sesiones remotas y vistas previas activas antes de
              reiniciar.
            </span>
          </div>
        )}

        {phase === 'error' && installError && (
          <div className="update-error-card" role="alert">
            <p>{installError.message}</p>
            <details>
              <summary>Ver detalle técnico</summary>
              <code>{installError.detail}</code>
            </details>
          </div>
        )}

        <div className="dialog-actions update-actions">
          <Button variant="outline" disabled={busy} onClick={() => setOpen(false)}>
            Más tarde
          </Button>
          <Button disabled={busy} onClick={() => void installUpdate()}>
            {phase === 'error' ? (
              <>
                <RefreshCw size={15} aria-hidden="true" />
                Reintentar
              </>
            ) : busy ? (
              <>
                <Loader2 size={15} className="update-spin" aria-hidden="true" />
                Actualizando…
              </>
            ) : (
              <>
                <Download size={15} aria-hidden="true" />
                Actualizar y reiniciar
              </>
            )}
          </Button>
        </div>
      </Dialog>
    </>
  );
}

function StepIcon({ state }: { state: 'pending' | 'active' | 'done' }) {
  if (state === 'done') return <CheckCircle2 size={14} aria-hidden="true" />;
  if (state === 'active') return <Loader2 size={14} className="update-spin" aria-hidden="true" />;
  return <span className="update-step-dot" aria-hidden="true" />;
}
