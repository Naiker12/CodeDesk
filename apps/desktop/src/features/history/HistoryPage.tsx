// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useState } from 'react';
import { ArrowDownLeft, ArrowRight, ArrowUpRight, History, Monitor, RefreshCw } from 'lucide-react';
import { useStore } from '../../shared/lib/store';
import { Button } from '../../shared/ui/button';
import { formatId } from '../../shared/lib/utils';
import { PageTitle, Segments } from '../../app/components';

export default function HistoryPage({ onConnect }: { onConnect: (id: string) => Promise<void> }) {
  const { history } = useStore();
  const [filter, setFilter] = useState('Todo');
  const entries = history.filter(
    e => filter === 'Todo' || (filter === 'Salientes' ? e.direction === 'out' : e.direction === 'in'),
  );

  return (
    <div className="subpage">
      <div className="list-heading">
        <PageTitle
          title="Historial."
          description={`${history.length} ${history.length === 1 ? 'sesión guardada' : 'sesiones guardadas'} en este dispositivo.`}
        />
        <Segments options={['Todo', 'Salientes', 'Entrantes']} value={filter} onChange={setFilter} />
      </div>
      {entries.length ? (
        <div className="history-list">
          {entries.map(entry => (
            <div className="history-row" key={entry.key}>
              <span className="timeline-icon">
                <Monitor size={21} />
              </span>
              <div>
                <strong>{entry.name}</strong>
                <code>{formatId(entry.id)}</code>
              </div>
              <span>
                {entry.direction === 'out' ? <ArrowUpRight size={16} /> : <ArrowDownLeft size={16} />}{' '}
                {entry.direction === 'out' ? 'Saliente' : 'Entrante'}
              </span>
              <span>
                {entry.duration > 0
                  ? `${Math.floor(entry.duration / 60)} min ${entry.duration % 60} s`
                  : entry.mode}
              </span>
              <span>
                {new Date(entry.at).toLocaleString('es', {
                  day: 'numeric',
                  month: 'short',
                  hour: '2-digit',
                  minute: '2-digit',
                })}
              </span>
              <button
                className="icon-button"
                aria-label={`Reconectar a ${entry.name}`}
                onClick={() => void onConnect(entry.id)}
              >
                <RefreshCw size={17} />
              </button>
            </div>
          ))}
        </div>
      ) : (
        <div className="empty-state dotted">
          <History size={36} />
          <h2>Sin sesiones registradas.</h2>
          <p>Las conexiones que inicies aparecerán aquí automáticamente.</p>
          <Button variant="outline" onClick={() => useStore.getState().setPage('Inicio')}>
            Ir a conexiones
            <ArrowRight size={16} />
          </Button>
        </div>
      )}
    </div>
  );
}
