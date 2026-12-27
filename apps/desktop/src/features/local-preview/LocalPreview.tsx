// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState } from 'react';
import { ArrowUpRight, Monitor, Radio, ShieldCheck, Square } from 'lucide-react';
import { Button } from '../../shared/ui/button';
import { Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxList } from '../../shared/ui/combobox';
import { Dialog } from '../../shared/ui/dialog';
import { useStore } from '../../shared/lib/store';
import { generateOtp, p2pClient, requireDesktopMessage, type MonitorDto } from '../../shared/ipc/client';
import './local-preview.css';

const CODEC_OPTIONS = [
  { value: 'raw', label: 'Vista directa' },
  { value: 'h264', label: 'H.264 · software' },
  { value: 'h264-hw', label: 'H.264 · hardware' },
] as const;

type CodecOption = (typeof CODEC_OPTIONS)[number];

export default function LocalPreview() {
  const localId = useStore(s => s.localId);
  const savedServer = useStore(s => s.server);
  const [instructions, setInstructions] = useState(false);
  const [p2pOpen, setP2pOpen] = useState(false);
  const [p2pTab, setP2pTab] = useState<'host' | 'viewer'>('host');
  const [rendezvousUrl, setRendezvousUrl] = useState(savedServer || 'http://127.0.0.1:21116');
  const [urlDirty, setUrlDirty] = useState(false);
  const [hostOtp, setHostOtp] = useState(() => generateOtp());
  const [allowInput, setAllowInput] = useState(false);
  const [allowClipboard, setAllowClipboard] = useState(false);
  const [allowFiles, setAllowFiles] = useState(false);
  const [allowAudio, setAllowAudio] = useState(false);
  const [receiveDir, setReceiveDir] = useState('');
  const [monitors, setMonitors] = useState<MonitorDto[]>([]);
  const [monitor, setMonitor] = useState(1);
  const [relay, setRelay] = useState(false);
  const [remoteId, setRemoteId] = useState('');
  const [viewerOtp, setViewerOtp] = useState('');
  const [requestInput, setRequestInput] = useState(false);
  const [requestClipboard, setRequestClipboard] = useState(false);
  const [requestFiles, setRequestFiles] = useState(false);
  const [requestAudio, setRequestAudio] = useState(false);
  const [sendFile, setSendFile] = useState('');
  const [p2pStatus, setP2pStatus] = useState('');
  const [p2pRunning, setP2pRunning] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [codec, setCodec] = useState<CodecOption['value']>('raw');
  const selectedCodec = CODEC_OPTIONS.find(option => option.value === codec) ?? CODEC_OPTIONS[0];
  const p2pCodec = codec === 'raw' ? 'h264-hw' : codec;

  useEffect(() => {
    if (!urlDirty && savedServer) setRendezvousUrl(savedServer);
  }, [savedServer, urlDirty]);

  useEffect(() => {
    if (!p2pOpen || !p2pClient.isAvailable()) return;
    void p2pClient
      .listMonitors()
      .then(list => {
        if (list.length) setMonitors(list);
      })
      .catch(() => {});
  }, [p2pOpen]);

  useEffect(() => {
    if (!p2pRunning || !p2pClient.isAvailable()) return;
    let active = true;
    const timer = setInterval(() => {
      void p2pClient
        .getStatus()
        .then(status => {
          if (!active || status.running) return;
          setP2pRunning(false);
          if (status.lastError) {
            setP2pStatus(`Proceso P2P finalizado: ${status.lastError}`);
          } else if (status.exitCode && status.exitCode !== 0) {
            setP2pStatus(`Proceso P2P finalizado (código ${status.exitCode}).`);
          } else {
            setP2pStatus('Proceso P2P finalizado.');
          }
        })
        .catch(() => {});
    }, 1500);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [p2pRunning]);

  async function launch() {
    if (!p2pClient.isAvailable()) {
      setInstructions(true);
      return;
    }
    setBusy(true);
    setMessage('');
    try {
      await p2pClient.openLocalViewer(codec);
      setMessage('Viewer abierto. Pulsa Espacio allí para iniciar o pausar; Esc para terminar.');
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function startHost() {
    if (!p2pClient.isAvailable()) {
      setP2pStatus(requireDesktopMessage());
      return;
    }
    setBusy(true);
    setP2pStatus('');
    try {
      await p2pClient.startHost({
        codec: p2pCodec,
        deviceId: localId,
        rendezvousUrl,
        otp: hostOtp,
        allowInput,
        allowClipboard,
        allowFiles,
        allowAudio,
        receiveDir: allowFiles && receiveDir.trim() ? receiveDir.trim() : null,
        monitor,
        relay,
      });
      setP2pRunning(true);
      setP2pStatus(`Host iniciado con ID ${localId} (${p2pCodec}). Comparte la OTP solo con quien confíes.`);
    } catch (error) {
      setP2pStatus(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function connectPeer() {
    if (!p2pClient.isAvailable()) {
      setP2pStatus(requireDesktopMessage());
      return;
    }
    setBusy(true);
    setP2pStatus('');
    try {
      await p2pClient.connectPeer({
        codec: p2pCodec,
        remoteId,
        rendezvousUrl,
        otp: viewerOtp,
        requestInput,
        requestClipboard,
        requestFiles,
        requestAudio,
        sendFile: requestFiles && sendFile.trim() ? sendFile.trim() : null,
        relay,
      });
      setP2pRunning(true);
      setP2pStatus('Conectando por iroh + SPAKE2… Pulsa Esc en el viewer para cortar.');
    } catch (error) {
      setP2pStatus(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function stopP2p() {
    if (!p2pClient.isAvailable()) return;
    setBusy(true);
    try {
      await p2pClient.stop();
      setP2pRunning(false);
      setP2pStatus('Sesión P2P detenida.');
    } catch (error) {
      setP2pStatus(String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="local-preview" aria-label="Vista local de pantalla">
      <span className="local-preview-icon">
        <Monitor size={23} />
      </span>
      <div className="local-preview-copy">
        <span className="field-eyebrow">CAPTURA NATIVA Y P2P</span>
        <h2>Tu pantalla, en una ventana nativa.</h2>
        <p>Inicia la captura de Windows o abre una sesión P2P cifrada. Tú decides cuándo empieza y termina.</p>
        {message && (
          <p className="local-preview-message" role="status">
            {message}
          </p>
        )}
      </div>
      <div className="local-codec-combobox">
        <Combobox
          items={CODEC_OPTIONS}
          value={selectedCodec}
          onValueChange={(next: CodecOption | null) => {
            if (next) setCodec(next.value);
          }}
          itemToStringLabel={(option: CodecOption) => option.label}
          itemToStringValue={(option: CodecOption) => option.value}
          isItemEqualToValue={(a: CodecOption, b: CodecOption) => a.value === b.value}
          autoHighlight
        >
          <ComboboxInput aria-label="Códec de vista local" placeholder="Seleccionar códec…" />
          <ComboboxContent align="end">
            <ComboboxEmpty>Sin códecs coincidentes.</ComboboxEmpty>
            <ComboboxList>
              {(option: CodecOption) => (
                <ComboboxItem key={option.value} value={option}>
                  {option.label}
                </ComboboxItem>
              )}
            </ComboboxList>
          </ComboboxContent>
        </Combobox>
      </div>
      <div className="local-preview-actions">
        <Button variant="outline" onClick={() => setP2pOpen(true)} disabled={busy}>
          <Radio size={15} />
          P2P
        </Button>
        <Button variant="outline" onClick={() => void launch()} disabled={busy}>
          Probar vista local
          <ArrowUpRight size={15} />
        </Button>
      </div>

      <Dialog
        open={instructions}
        onOpenChange={setInstructions}
        title="La vista local necesita el escritorio."
        description="La captura se ejecuta en una ventana nativa de CodeDesk para Windows."
      >
        <p className="muted">Desde la carpeta del proyecto, inicia la aplicación:</p>
        <pre className="local-preview-command">npm run desktop</pre>
        <p className="muted">También puedes abrir solo el viewer con:</p>
        <pre className="local-preview-command">npm run viewer</pre>
        <p className="muted">Para usar aceleración H.264 por hardware (D3D11 zero-copy):</p>
        <pre className="local-preview-command">npm run viewer -- --codec h264-hw</pre>
        <div className="info-banner">
          <ShieldCheck size={20} />
          <p>Pulsa Espacio en el viewer para iniciar o pausar la captura. Esc la termina.</p>
        </div>
        <Button onClick={() => setInstructions(false)}>Entendido</Button>
      </Dialog>

      <Dialog
        open={p2pOpen}
        onOpenChange={setP2pOpen}
        title="Sesión P2P cifrada (iroh + SPAKE2)."
        description="Usa tu propio servidor rendezvous (cargo run -p codedesk-rendezvous). Solo comparte la OTP con alguien de confianza."
      >
        <div className="p2p-tabs" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={p2pTab === 'host'}
            className={p2pTab === 'host' ? 'active' : ''}
            onClick={() => setP2pTab('host')}
          >
            Compartir este equipo
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={p2pTab === 'viewer'}
            className={p2pTab === 'viewer' ? 'active' : ''}
            onClick={() => setP2pTab('viewer')}
          >
            Conectar a otro equipo
          </button>
        </div>
        <div className="p2p-form">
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
          {p2pTab === 'host' ? (
            <>
              <label>
                OTP temporal (un solo uso)
                <div className="p2p-inline">
                  <input value={hostOtp} onChange={e => setHostOtp(e.target.value)} maxLength={64} />
                  <Button variant="outline" size="sm" onClick={() => setHostOtp(generateOtp())}>
                    Renovar
                  </Button>
                </div>
              </label>
              {monitors.length > 0 && (
                <label>
                  Monitor a compartir
                  <select
                    aria-label="Monitor a compartir"
                    value={monitor}
                    onChange={e => setMonitor(Number(e.target.value))}
                  >
                    {monitors.map(m => (
                      <option key={m.index} value={m.index}>
                        {m.index}: {m.name} ({m.width}×{m.height})
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={allowInput}
                  onChange={e => setAllowInput(e.target.checked)}
                />
                Permitir teclado y mouse remoto
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={allowClipboard}
                  onChange={e => setAllowClipboard(e.target.checked)}
                />
                Permitir portapapeles de texto
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={allowFiles}
                  onChange={e => setAllowFiles(e.target.checked)}
                />
                Permitir recepción de archivos
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={allowAudio}
                  onChange={e => setAllowAudio(e.target.checked)}
                />
                Permitir audio del sistema (WASAPI)
              </label>
              {allowFiles && (
                <label>
                  Carpeta destino para archivos
                  <div className="p2p-inline">
                    <input
                      value={receiveDir}
                      onChange={e => setReceiveDir(e.target.value)}
                      placeholder="D:\Recibidos"
                    />
                    {p2pClient.isAvailable() && (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={busy}
                        onClick={() => {
                          void p2pClient
                            .pickFolder()
                            .then(picked => {
                              if (picked) setReceiveDir(picked);
                            })
                            .catch(err => setP2pStatus(String(err)));
                        }}
                      >
                        Examinar…
                      </Button>
                    )}
                  </div>
                </label>
              )}
            </>
          ) : (
            <>
              <label>
                ID del equipo remoto (9 dígitos)
                <input
                  value={remoteId}
                  onChange={e => setRemoteId(e.target.value.replace(/\D/g, '').slice(0, 9))}
                  placeholder="000000000"
                  inputMode="numeric"
                />
              </label>
              <label>
                OTP del equipo remoto
                <input
                  value={viewerOtp}
                  onChange={e => setViewerOtp(e.target.value)}
                  placeholder="Introduce la OTP"
                  maxLength={64}
                />
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={requestInput}
                  onChange={e => setRequestInput(e.target.checked)}
                />
                Solicitar teclado y mouse
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={requestClipboard}
                  onChange={e => setRequestClipboard(e.target.checked)}
                />
                Solicitar portapapeles (Ctrl+Shift+C)
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={requestFiles}
                  onChange={e => setRequestFiles(e.target.checked)}
                />
                Solicitar envío de archivos
              </label>
              <label className="p2p-check">
                <input
                  type="checkbox"
                  checked={requestAudio}
                  onChange={e => setRequestAudio(e.target.checked)}
                />
                Solicitar audio remoto del sistema
              </label>
              {requestFiles && (
                <label>
                  Ruta del archivo a enviar
                  <div className="p2p-inline">
                    <input
                      value={sendFile}
                      onChange={e => setSendFile(e.target.value)}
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
                              if (picked) setSendFile(picked);
                            })
                            .catch(err => setP2pStatus(String(err)));
                        }}
                      >
                        Examinar…
                      </Button>
                    )}
                  </div>
                </label>
              )}
            </>
          )}
          <label className="p2p-check">
            <input type="checkbox" checked={relay} onChange={e => setRelay(e.target.checked)} />
            Usar relay cifrado iroh (redes distintas)
          </label>
          {p2pStatus && (
            <p className="local-preview-message" role="status">
              {p2pStatus}
            </p>
          )}
          <div className="info-banner">
            <ShieldCheck size={18} />
            <p>
              {allowInput && p2pTab === 'host'
                ? '¿Te llamaron por teléfono? Puede ser una estafa. Pulsa Detener o cierra el host para cortar.'
                : `Códec P2P: ${p2pCodec}. La OTP nunca se envía en claro.`}
            </p>
          </div>
          <div className="dialog-actions">
            <Button variant="outline" onClick={() => void stopP2p()} disabled={busy}>
              <Square size={14} />
              Detener
            </Button>
            {p2pTab === 'host' ? (
              <Button onClick={() => void startHost()} disabled={busy}>
                Iniciar host
              </Button>
            ) : (
              <Button
                onClick={() => void connectPeer()}
                disabled={busy || remoteId.length !== 9 || viewerOtp.trim().length < 6}
              >
                Conectar P2P
              </Button>
            )}
          </div>
        </div>
      </Dialog>
    </section>
  );
}
