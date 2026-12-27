// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useState, type FormEvent } from 'react';
import { ArrowUpRight, Check, Monitor, Plus, RefreshCw, Search, Star, Trash2 } from 'lucide-react';
import { p2pClient } from '../../shared/ipc/client';
import { useStore, validateRemoteId, type Device } from '../../shared/lib/store';
import { Button } from '../../shared/ui/button';
import { DeleteDialog } from '../../shared/ui/delete-dialog';
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '../../shared/ui/combobox';
import { Dialog } from '../../shared/ui/dialog';
import { formatId } from '../../shared/lib/utils';
import { PageTitle, Segments, Status } from '../../app/components';

const GROUP_OPTIONS = ['Trabajo', 'Familia', 'Servidores'] as const;

export default function Contacts({
  onConnect,
  notify,
}: {
  onConnect: (id: string) => Promise<void>;
  notify: (value: string) => void;
}) {
  const { localId, devices, server, addDevice, toggleFavorite, removeDevice } = useStore();
  const [search, setSearch] = useState('');
  const [group, setGroup] = useState('Todos');
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const [id, setId] = useState('');
  const [newGroup, setNewGroup] = useState('Trabajo');
  const [error, setError] = useState('');
  const [pendingDelete, setPendingDelete] = useState<Device | null>(null);
  const [onlineIds, setOnlineIds] = useState<Set<string> | null>(null);
  const [checkingPresence, setCheckingPresence] = useState(false);

  async function refreshPresence() {
    if (!p2pClient.isAvailable() || !server.trim() || !devices.length) return;
    setCheckingPresence(true);
    try {
      const online = await p2pClient.checkPresence(
        server,
        devices.slice(0, 50).map(d => d.id),
      );
      setOnlineIds(new Set(online));
      notify(`Presencia actualizada: ${online.length} en línea`);
    } catch (err) {
      notify(String(err));
    } finally {
      setCheckingPresence(false);
    }
  }

  const visible = devices.filter(
    d =>
      (group === 'Todos' || d.group === group || (group === 'Favoritos' && d.favorite)) &&
      `${d.name} ${d.id}`
        .toLocaleLowerCase()
        .includes(search.replace(/\s(?=\d)/g, '').toLocaleLowerCase()),
  );

  function save(e: FormEvent) {
    e.preventDefault();
    const clean = id.replace(/\s/g, '');
    const validation = validateRemoteId(clean, localId);
    if (validation) {
      setError(validation);
      return;
    }
    if (devices.some(d => d.id === clean)) {
      setError('Ya tienes un equipo con este ID.');
      return;
    }
    if (!name.trim()) {
      setError('Ponle un nombre al equipo.');
      return;
    }
    addDevice({
      id: clean,
      name: name.trim(),
      group: newGroup,
      os: 'Sin verificar',
      favorite: false,
    });
    setOpen(false);
    setName('');
    setId('');
    notify('Equipo guardado en la libreta local');
  }

  return (
    <div className="subpage">
      <div className="list-heading">
        <PageTitle
          title="Contactos."
          description="Guarda tus equipos, organízalos por grupo y conéctate rápido."
        />
        <div style={{ display: 'flex', gap: 8 }}>
          {p2pClient.isAvailable() && server.trim() && devices.length > 0 && (
            <Button
              variant="outline"
              disabled={checkingPresence}
              onClick={() => void refreshPresence()}
            >
              <RefreshCw size={15} />
              Comprobar estado
            </Button>
          )}
          <Button
            onClick={() => {
              setError('');
              setOpen(true);
            }}
          >
            <Plus size={17} />
            Agregar equipo
          </Button>
        </div>
      </div>

      <div className="contacts-tools">
        <div className="search-field">
          <Search size={17} />
          <input
            aria-label="Buscar equipo"
            placeholder="Buscar por nombre o ID…"
            value={search}
            onChange={e => setSearch(e.target.value)}
          />
        </div>
        <Segments
          options={['Todos', 'Favoritos', 'Trabajo', 'Familia', 'Servidores']}
          value={group}
          onChange={setGroup}
        />
      </div>

      {visible.length ? (
        <div className="contact-grid">
          {visible.map(d => (
            <article className="contact-card dotted" key={d.id}>
              <div className="contact-card-top">
                <span className="device-icon">
                  <Monitor size={22} />
                </span>
                <div style={{ display: 'flex', gap: 4 }}>
                  <button
                    className={`icon-button favorite ${d.favorite ? 'is-favorite' : ''}`}
                    aria-label={`Favorito ${d.name}`}
                    onClick={() => toggleFavorite(d.id)}
                  >
                    <Star size={17} fill={d.favorite ? 'currentColor' : 'none'} />
                  </button>
                  <button
                    className="icon-button"
                    aria-label={`Eliminar ${d.name}`}
                    onClick={() => setPendingDelete(d)}
                  >
                    <Trash2 size={15} />
                  </button>
                </div>
              </div>
              <span className="field-eyebrow">{d.group}</span>
              <h2>{d.name}</h2>
              <code>{formatId(d.id)}</code>
              <div className="contact-card-bottom">
                {onlineIds ? (
                  <Status online={onlineIds.has(d.id)} />
                ) : (
                  <span className="muted small-text">{d.os}</span>
                )}
                <Button size="sm" variant="outline" onClick={() => void onConnect(d.id)}>
                  Conectar
                  <ArrowUpRight size={14} />
                </Button>
              </div>
            </article>
          ))}
        </div>
      ) : (
        <div className="empty-state dotted">
          <Search size={32} />
          <h2>{devices.length ? 'No hay equipos con ese filtro.' : 'No hay equipos guardados.'}</h2>
          <p>
            {devices.length
              ? 'Prueba otra búsqueda o cambia de grupo.'
              : 'Agrega tu primer equipo para conectarte en un clic.'}
          </p>
        </div>
      )}

      <p className="muted small-text">
        Los contactos se almacenan localmente en SQLite (app de escritorio) o en este navegador.
      </p>

      <Dialog
        open={open}
        onOpenChange={setOpen}
        title="Un equipo más cerca."
        description="Guarda un contacto en la libreta local."
      >
        <form className="settings-form" onSubmit={save}>
          <label>
            Nombre
            <input
              autoFocus
              value={name}
              onChange={e => setName(e.target.value)}
              placeholder="Portátil de trabajo"
              maxLength={60}
            />
          </label>
          <label>
            ID del equipo
            <input
              value={formatId(id)}
              onChange={e => setId(e.target.value.replace(/\D/g, '').slice(0, 9))}
              placeholder="000 000 000"
              inputMode="numeric"
            />
          </label>
          <div className="field-group">
            <label htmlFor="contact-group">Grupo</label>
            <Combobox
              items={GROUP_OPTIONS}
              value={newGroup}
              onValueChange={(next: string | null) => {
                if (next) setNewGroup(next);
              }}
              autoHighlight
            >
              <ComboboxInput id="contact-group" placeholder="Seleccionar grupo…" />
              <ComboboxContent>
                <ComboboxEmpty>Sin grupos coincidentes.</ComboboxEmpty>
                <ComboboxList>
                  {(g: string) => (
                    <ComboboxItem key={g} value={g}>
                      {g}
                    </ComboboxItem>
                  )}
                </ComboboxList>
              </ComboboxContent>
            </Combobox>
          </div>
          {error && (
            <p className="field-error" role="alert">
              {error}
            </p>
          )}
          <Button type="submit">
            Guardar equipo
            <Check size={16} />
          </Button>
        </form>
      </Dialog>

      <DeleteDialog
        open={!!pendingDelete}
        onOpenChange={next => {
          if (!next) setPendingDelete(null);
        }}
        title="¿Eliminar equipo?"
        description="Se quitará de tu libreta local. Podrás volver a agregarlo con su ID más adelante."
        itemName={pendingDelete?.name ?? ''}
        itemDetail={pendingDelete ? `${formatId(pendingDelete.id)} · ${pendingDelete.group}` : undefined}
        note="Esta acción borra el contacto guardado en SQLite o en este navegador."
        confirmLabel="Eliminar equipo"
        onConfirm={() => {
          if (!pendingDelete) return;
          removeDevice(pendingDelete.id);
          notify(`Equipo eliminado: ${pendingDelete.name}`);
        }}
      />
    </div>
  );
}
