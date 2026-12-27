// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { Download, RefreshCw, Search, ShieldCheck } from 'lucide-react';
import { Segments } from '../../app/components';
import { Button } from '../../shared/ui/button';
import { formatId } from '../../shared/lib/utils';
import {
  AUDIT_CATEGORY_OPTIONS,
  categoryFromLabel,
  classifyAuditEvent,
  filterAuditEntries,
  formatAuditCsv,
  formatAuditEvent,
  formatAuditTime,
  type AuditEntry,
} from './audit-utils';
import './audit.css';

export function AuditPanel({
  entries: controlledEntries,
  notify,
}: {
  entries?: AuditEntry[];
  notify?: (message: string) => void;
}) {
  const [loadedEntries, setLoadedEntries] = useState<AuditEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [categoryLabel, setCategoryLabel] = useState<string>('Todo');

  const isControlled = controlledEntries !== undefined;
  const sourceEntries = isControlled ? controlledEntries : loadedEntries;

  const refresh = useCallback(async () => {
    if (isControlled || !isTauri()) return;
    setLoading(true);
    setError('');
    try {
      const rows = await invoke<AuditEntry[]>('db_list_audit', { limit: 200 });
      setLoadedEntries(rows);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, [isControlled]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const category = categoryFromLabel(categoryLabel);
  const visible = useMemo(
    () => filterAuditEntries(sourceEntries, query, category),
    [sourceEntries, query, category],
  );

  function exportCsv() {
    if (!visible.length) return;
    const csv = formatAuditCsv(visible);
    const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `codedesk-auditoria-${new Date().toISOString().slice(0, 10)}.csv`;
    anchor.click();
    URL.revokeObjectURL(url);
    notify?.('Registro exportado a CSV');
  }

  return (
    <div className="audit-panel">
      <div className="audit-toolbar">
        <div className="audit-search">
          <Search size={15} />
          <input
            aria-label="Buscar en auditoría"
            placeholder="Buscar evento, ID o detalle…"
            value={query}
            onChange={e => setQuery(e.target.value)}
          />
        </div>
        <div className="audit-actions">
          {!isControlled && isTauri() && (
            <Button variant="outline" size="sm" onClick={() => void refresh()} disabled={loading}>
              <RefreshCw size={13} />
              Actualizar
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={exportCsv} disabled={!visible.length}>
            <Download size={13} />
            Exportar CSV
          </Button>
        </div>
      </div>

      <div className="audit-filter-row">
        <Segments
          options={[...AUDIT_CATEGORY_OPTIONS]}
          value={categoryLabel}
          onChange={setCategoryLabel}
        />
        <span className="audit-count">
          {visible.length} / {sourceEntries.length} eventos
        </span>
      </div>

      {error && (
        <p className="audit-error" role="alert">
          {error}
        </p>
      )}

      {visible.length ? (
        <div className="audit-table">
          <div className="audit-head">
            <span>Fecha</span>
            <span>Evento</span>
            <span>Equipo</span>
            <span>Detalle</span>
          </div>
          <div className="audit-list">
            {visible.map(entry => {
              const kind = classifyAuditEvent(entry.eventType);
              return (
                <div className="audit-row" key={entry.id}>
                  <span className="audit-time">{formatAuditTime(entry.atMs)}</span>
                  <span className="audit-event" title={entry.eventType}>
                    <i className={`audit-event-dot is-${kind}`} aria-hidden="true" />
                    <strong>{formatAuditEvent(entry.eventType)}</strong>
                  </span>
                  <span className="audit-peer">
                    {entry.peerId ? formatId(entry.peerId) : 'Local'}
                  </span>
                  <span className="audit-detail" title={entry.detail}>
                    {entry.detail || '—'}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      ) : (
        <div className="audit-empty">
          <ShieldCheck size={28} strokeWidth={1.5} />
          <strong>
            {sourceEntries.length
              ? 'Sin eventos con ese filtro.'
              : isTauri() || isControlled
                ? 'Todavía no hay eventos registrados.'
                : 'La auditoría SQLite requiere la app de escritorio.'}
          </strong>
          <p>
            {sourceEntries.length
              ? 'Prueba otra búsqueda o cambia de categoría.'
              : isTauri() || isControlled
                ? 'Las sesiones P2P, cambios de permisos y errores de autenticación se registrarán aquí localmente.'
                : 'En esta vista web no se inventan eventos. Ejecuta npm run desktop para consultar db_list_audit en SQLite.'}
          </p>
        </div>
      )}
    </div>
  );
}
