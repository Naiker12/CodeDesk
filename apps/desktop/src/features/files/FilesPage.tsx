// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useMemo, useRef, useState, type DragEvent } from 'react';
import {
  AlertCircle,
  ArrowRight,
  Check,
  File as FileIcon,
  FileArchive,
  FileCode2,
  FileText,
  FolderOpen,
  Image as ImageIcon,
  Monitor,
  Plus,
  Search,
  Send,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import { PageTitle } from '../../app/components';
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
import {
  countChunks,
  formatBytes,
  validateFileName,
  validateFileSize,
  type StagedFile,
} from './files-utils';
import './files.css';

function pickFileIcon(name: string) {
  const lower = name.toLowerCase();
  if (/\.(png|jpe?g|webp|gif|svg|bmp|ico)$/.test(lower)) return ImageIcon;
  if (/\.(zip|rar|7z|tar|gz|xz)$/.test(lower)) return FileArchive;
  if (/\.(rs|ts|tsx|js|jsx|json|toml|yml|yaml|css|html|md)$/.test(lower)) return FileCode2;
  if (/\.(txt|pdf|docx?|xlsx?|csv|log)$/.test(lower)) return FileText;
  return FileIcon;
}

export default function FilesPage({
  onBack,
  notify,
}: {
  onBack: () => void;
  notify: (message: string) => void;
}) {
  const { localId, devices, server } = useStore();
  const [targetId, setTargetId] = useState<string>(() => devices[0]?.id ?? '');
  const [remoteOtp, setRemoteOtp] = useState('');
  const [rendezvousUrl, setRendezvousUrl] = useState(server || 'http://127.0.0.1:21116');
  const [urlDirty, setUrlDirty] = useState(false);
  const [sendPath, setSendPath] = useState('');
  const [relay, setRelay] = useState(false);
  const [busy, setBusy] = useState(false);
  const [sendStatus, setSendStatus] = useState('');
  const [sendOutcome, setSendOutcome] = useState<'none' | 'sent' | 'error'>('none');
  const [staged, setStaged] = useState<StagedFile[]>([]);
  const [pendingRemove, setPendingRemove] = useState<StagedFile | null>(null);
  const [search, setSearch] = useState('');
  const [dragging, setDragging] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!urlDirty && server) setRendezvousUrl(server);
  }, [server, urlDirty]);

  const selectedDevice = useMemo<Device | undefined>(
    () => devices.find(d => d.id === targetId),
    [devices, targetId],
  );
  const effectiveRemoteId = (selectedDevice?.id ?? targetId).replace(/\s/g, '');
  const peerLabel = selectedDevice?.name ?? (effectiveRemoteId ? `Equipo ${effectiveRemoteId}` : 'Equipo remoto');

  const visibleStaged = useMemo(
    () => staged.filter(f => f.name.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase())),
    [staged, search],
  );

  function stageFiles(fileList: FileList | null) {
    if (!fileList || fileList.length === 0) return;
    const added: StagedFile[] = Array.from(fileList).map(file => ({
      id: crypto.randomUUID(),
      name: file.name,
      size: file.size,
      lastModified: file.lastModified,
      error: validateFileName(file.name) ?? validateFileSize(file.size),
    }));
    setStaged(prev => [...added, ...prev]);
    notify(`${added.length} ${added.length === 1 ? 'archivo validado' : 'archivos validados'}`);
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setDragging(false);
    stageFiles(event.dataTransfer.files);
  }

  const isFormReady =
    effectiveRemoteId.length === 9 && remoteOtp.trim().length >= 6 && Boolean(sendPath.trim());
  const transferState: 'idle' | 'ready' | 'sending' | 'sent' | 'error' = busy
    ? 'sending'
    : sendOutcome === 'error'
      ? 'error'
      : sendOutcome === 'sent'
        ? 'sent'
        : isFormReady
          ? 'ready'
          : 'idle';
  const railLabel =
    transferState === 'sending'
      ? 'Enviando…'
      : transferState === 'sent'
        ? 'Enviado'
        : transferState === 'error'
          ? 'Error'
          : 'P2P';

  async function sendRealFile() {
    setSendStatus('');
    setSendOutcome('none');
    const idErr = validateRemoteId(effectiveRemoteId, localId);
    if (idErr) {
      setSendStatus(idErr);
      setSendOutcome('error');
      return;
    }
    const cleanPath = sendPath.trim();
    if (!cleanPath) {
      setSendStatus('Indica la ruta completa del archivo en este equipo.');
      setSendOutcome('error');
      return;
    }
    const baseName = cleanPath.split(/[\\/]/).pop() ?? '';
    const nameErr = validateFileName(baseName);
    if (nameErr) {
      setSendStatus(nameErr);
      setSendOutcome('error');
      return;
    }
    if (!p2pClient.isAvailable()) {
      setSendStatus('El envío P2P real requiere la app de escritorio (npm run desktop).');
      setSendOutcome('error');
      return;
    }
    setBusy(true);
    try {
      await p2pClient.connectPeer({
        codec: 'h264-hw',
        remoteId: effectiveRemoteId,
        rendezvousUrl,
        otp: remoteOtp,
        requestInput: false,
        requestClipboard: false,
        requestFiles: true,
        sendFile: cleanPath,
        relay,
      });
      setSendStatus(`Envío P2P iniciado hacia ${peerLabel} (${baseName}). Verificación BLAKE3 activa.`);
      setSendOutcome('sent');
      notify('Transferencia P2P iniciada');
    } catch (err) {
      setSendStatus(String(err));
      setSendOutcome('error');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="subpage files-page">
      <PageTitle
        title="Archivos."
        description="Valida nombres y tamaños o inicia una transferencia P2P real por bloques de 256 KiB con BLAKE3."
      />

      <div className="files-toolbar">
        <div className="files-target-picker">
          <span className="files-target-label">Destino:</span>
          <div className="files-target-combobox">
            <Combobox
              items={devices}
              value={selectedDevice ?? null}
              onValueChange={(next: Device | null) => {
                if (next) setTargetId(next.id);
              }}
              itemToStringLabel={(d: Device) => d.name}
              itemToStringValue={(d: Device) => d.id}
              isItemEqualToValue={(a: Device, b: Device) => a.id === b.id}
              autoHighlight
            >
              <ComboboxInput aria-label="Equipo destino" placeholder="Elegir equipo…" />
              <ComboboxContent>
                <ComboboxEmpty>Sin equipos guardados.</ComboboxEmpty>
                <ComboboxList>
                  {(d: Device) => (
                    <ComboboxItem key={d.id} value={d}>
                      {d.name} · {d.group}
                    </ComboboxItem>
                  )}
                </ComboboxList>
              </ComboboxContent>
            </Combobox>
          </div>
        </div>

        <div className="files-toolbar-meta">
          <span className="neutral-pill">
            <ShieldCheck size={13} />
            Bloques 256 KiB · BLAKE3
          </span>
          <span className="neutral-pill">
            {p2pClient.isAvailable() ? 'Motor P2P activo' : 'Vista web · sin red'}
          </span>
        </div>
      </div>

      <input
        ref={fileInputRef}
        className="files-hidden-input"
        type="file"
        multiple
        aria-label="Seleccionar archivos locales"
        onChange={e => {
          stageFiles(e.target.files);
          e.target.value = '';
        }}
      />

      <div className={`files-manager dotted ${dragging ? 'is-dragging' : ''}`} data-transfer={transferState}>
        <section
          className={`files-pane ${dragging ? 'is-drop-active' : ''}`}
          aria-label="Archivos de este equipo"
          onDragOver={e => {
            e.preventDefault();
            if (!dragging) setDragging(true);
          }}
          onDragLeave={e => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragging(false);
          }}
          onDrop={handleDrop}
        >
          <div className="files-pane-header">
            <Monitor size={17} />
            <strong>Este equipo</strong>
            <span className="files-pane-tag">Verificador · {staged.length}</span>
          </div>

          <div className="files-pane-tools">
            <div className="files-pane-search">
              <Search size={14} />
              <input
                aria-label="Filtrar archivos locales"
                placeholder="Filtrar archivos…"
                value={search}
                onChange={e => setSearch(e.target.value)}
              />
            </div>
            <Button variant="outline" size="sm" onClick={() => fileInputRef.current?.click()}>
              <Plus size={14} />
              Verificar archivos
            </Button>
          </div>

          <div className="files-pane-body">
            {visibleStaged.length ? (
              visibleStaged.map(file => {
                const Icon = pickFileIcon(file.name);
                return (
                  <div className={`files-row ${file.error ? 'has-warning' : ''}`} key={file.id}>
                    <span className="files-row-icon">
                      {file.error ? <AlertCircle size={15} /> : <Icon size={15} />}
                    </span>
                    <div className="files-row-info">
                      <strong title={file.name}>{file.name}</strong>
                      {file.error ? (
                        <span className="files-row-error">{file.error}</span>
                      ) : (
                        <span>
                          {formatBytes(file.size)} · {countChunks(file.size)}{' '}
                          {countChunks(file.size) === 1 ? 'bloque' : 'bloques'}
                        </span>
                      )}
                    </div>
                    <div className="files-row-actions">
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={`Quitar ${file.name}`}
                        onClick={() => setPendingRemove(file)}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </div>
                );
              })
            ) : (
              <div className="files-drop-empty">
                <Upload size={26} strokeWidth={1.5} />
                <strong>{search ? 'Sin coincidencias.' : 'Arrastra archivos para validarlos'}</strong>
                <p>
                  {search
                    ? 'Prueba otro nombre o limpia el filtro.'
                    : 'Comprueba nombres reservados de Windows, longitud y límite de 2 GiB antes de enviar.'}
                </p>
              </div>
            )}
          </div>
        </section>

        <div
          className="files-rail"
          data-state={transferState}
          aria-live="polite"
          aria-label={
            transferState === 'sending'
              ? 'Enviando archivo por P2P'
              : transferState === 'sent'
                ? 'Envío P2P iniciado'
                : undefined
          }
        >
          <span className="files-rail-track files-rail-track-start" aria-hidden="true" />
          <span className="files-rail-node" aria-hidden="true">
            {transferState === 'sent' ? (
              <Check size={17} />
            ) : transferState === 'error' ? (
              <AlertCircle size={17} />
            ) : (
              <ArrowRight size={17} />
            )}
          </span>
          <span className="files-rail-label">{railLabel}</span>
          <span className="files-rail-track files-rail-track-end" aria-hidden="true" />
        </div>

        <section className="files-pane" aria-label="Envío P2P de archivos">
          <div className="files-pane-header">
            <FolderOpen size={17} />
            <strong>Envío directo P2P</strong>
            <span className="files-pane-tag">{peerLabel}</span>
          </div>

          <form
            className="settings-form files-form"
            onSubmit={e => {
              e.preventDefault();
              void sendRealFile();
            }}
          >
            <label>
              ID del equipo remoto (9 dígitos)
              <input
                value={targetId}
                onChange={e => {
                  setTargetId(e.target.value.replace(/\D/g, '').slice(0, 9));
                  setSendOutcome('none');
                }}
                placeholder="000000000"
                inputMode="numeric"
              />
            </label>
            <label>
              Servidor rendezvous (HTTP o HTTPS)
              <input
                value={rendezvousUrl}
                onChange={e => {
                  setUrlDirty(true);
                  setRendezvousUrl(e.target.value);
                  setSendOutcome('none');
                }}
                placeholder="https://codedesk.tu-dominio.com"
              />
            </label>
            <label>
              OTP del equipo remoto
              <input
                value={remoteOtp}
                onChange={e => {
                  setRemoteOtp(e.target.value);
                  setSendOutcome('none');
                }}
                placeholder="Introduce la OTP"
                maxLength={64}
              />
            </label>
            <label>
              Ruta completa del archivo
              <div className="p2p-inline">
                <input
                  value={sendPath}
                  onChange={e => {
                    setSendPath(e.target.value);
                    setSendOutcome('none');
                  }}
                  placeholder="D:\Documentos\archivo.pdf"
                />
                {p2pClient.isAvailable() && (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      void p2pClient
                        .pickFile()
                        .then(picked => {
                          if (picked) {
                            setSendPath(picked);
                            setSendOutcome('none');
                          }
                        })
                        .catch(err => {
                          setSendStatus(String(err));
                          setSendOutcome('error');
                        });
                    }}
                  >
                    Examinar…
                  </Button>
                )}
              </div>
            </label>
            <label className="p2p-check">
              <input type="checkbox" checked={relay} onChange={e => setRelay(e.target.checked)} />
              <span>Usar relay cifrado iroh</span>
            </label>
            {sendStatus && (
              <p className="local-preview-message" role="status">
                {sendStatus}
              </p>
            )}
            <Button
              type="submit"
              disabled={busy || !isFormReady}
            >
              <Send size={14} />
              {busy ? 'Enviando…' : 'Enviar por P2P'}
            </Button>
          </form>
        </section>
      </div>

      <div className="files-footer-bar">
        <div className="info-banner">
          <ShieldCheck size={18} />
          <span>
            El host debe iniciar con permiso de archivos y carpeta destino configurada. Cada bloque de 256 KiB y el hash final BLAKE3 se verifican antes de publicar el archivo.
          </span>
        </div>
        <Button variant="outline" onClick={onBack}>
          Volver a conexiones
          <ArrowRight size={16} />
        </Button>
      </div>

      <DeleteDialog
        open={!!pendingRemove}
        onOpenChange={next => {
          if (!next) setPendingRemove(null);
        }}
        title="¿Quitar archivo de la lista?"
        description="Solo se retirará de la verificación actual. El archivo original en tu disco no se modifica."
        itemName={pendingRemove?.name ?? ''}
        itemDetail={
          pendingRemove
            ? pendingRemove.error ??
              `${formatBytes(pendingRemove.size)} · ${countChunks(pendingRemove.size)} ${countChunks(pendingRemove.size) === 1 ? 'bloque' : 'bloques'}`
            : undefined
        }
        confirmLabel="Quitar archivo"
        onConfirm={() => {
          if (!pendingRemove) return;
          setStaged(prev => prev.filter(item => item.id !== pendingRemove.id));
          notify(`Quitado de la lista: ${pendingRemove.name}`);
        }}
      />
    </div>
  );
}
