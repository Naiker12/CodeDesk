// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import * as DialogPrimitive from '@radix-ui/react-dialog';
import { ArrowLeft, ArrowRight, Check, X } from 'lucide-react';
import { useRef, useState, type KeyboardEvent } from 'react';
import { Brand } from '../../app/components';
import { Button } from '../../shared/ui/button';
import './onboarding.css';

type StageKind = 'p2p' | 'gpu' | 'security' | 'files';

interface OnboardingStep {
  id: StageKind;
  eyebrow: string;
  title: string;
  description: string;
  points: readonly string[];
}

const STEPS: readonly OnboardingStep[] = [
  {
    id: 'p2p',
    eyebrow: 'Conexión directa',
    title: 'Bienvenido a CodeDesk.',
    description: 'Escritorio remoto P2P de código abierto, creado en Rust por Naiker Codes.',
    points: [
      'Comparte tu ID de 9 dígitos y tu OTP temporal para conectar sin nube obligatoria.',
      'Transporte QUIC cifrado con TLS 1.3 mediante iroh y relay opcional (--relay).',
      'Sin cuentas obligatorias, sin anuncios y sin datos de ejemplo.',
    ],
  },
  {
    id: 'gpu',
    eyebrow: 'Video y audio nativo',
    title: 'Fluidez nativa por GPU.',
    description: 'El video nunca pasa por React ni por el webview.',
    points: [
      'Codificación H.264 por hardware (Quick Sync / Media Foundation) y decodificación DXVA.',
      'Cero copias CPU de cuadros en modo D3D11 zero-copy con bitrate adaptativo AIMD.',
      'Audio remoto estéreo Opus 48 kHz (64 kbps, FEC) vía datagramas QUIC.',
    ],
  },
  {
    id: 'security',
    eyebrow: 'Seguridad y control',
    title: 'Seguridad y control total.',
    description: 'Nadie ve ni controla tu equipo sin tu permiso explícito.',
    points: [
      'Autenticación mutua SPAKE2 con OTP temporal e identidad Ed25519 en Windows DPAPI.',
      'Permisos independientes: ver pantalla, teclado/mouse, portapapeles, archivos y audio.',
      'Pulsa Esc en cualquier momento para cortar la sesión al instante.',
    ],
  },
  {
    id: 'files',
    eyebrow: 'Archivos y servidor',
    title: 'Archivos, auditoría y tu servidor.',
    description: 'Todo lo necesario para soporte técnico y uso diario.',
    points: [
      'Transferencias por bloques de 256 KiB con verificación BLAKE3 y reanudación.',
      'Contactos, historial y auditoría local en SQLite, exportable a CSV.',
      'Servidor rendezvous propio (Docker + Caddy HTTPS) y enlaces codedesk://server?url=…',
    ],
  },
];

function StageP2P() {
  return (
    <div className="onb-stage-p2p" aria-hidden="true">
      <div className="onb-device">
        <div className="onb-screen">
          <div className="onb-screen-dots">
            <span />
            <span />
            <span />
          </div>
          <div className="onb-skel-row w-65" />
          <div className="onb-skel-row w-85" />
          <div className="onb-skel-row w-48" />
          <div className="onb-skel-bar" />
        </div>
        <div className="onb-stand" />
        <span className="onb-device-label">
          <i />
          Este equipo
        </span>
      </div>

      <div className="onb-link">
        <div className="onb-rail onb-rail-left" />
        <div className="onb-hub">
          <span className="onb-hub-ring" />
          <span className="onb-hub-core" />
        </div>
        <div className="onb-rail onb-rail-right" />
      </div>

      <div className="onb-device onb-device-remote">
        <div className="onb-screen">
          <div className="onb-radar">
            <span className="onb-radar-ring" />
            <span className="onb-radar-dot" />
          </div>
          <div className="onb-skel-bar is-remote" />
        </div>
        <div className="onb-stand" />
        <span className="onb-device-label is-muted">Equipo remoto</span>
      </div>

      <div className="onb-meta-strip">
        <span>ID 9 dígitos</span>
        <span>QUIC · TLS 1.3</span>
        <span>P2P directo</span>
      </div>
    </div>
  );
}

function StageGpu() {
  const nodes = [
    { code: 'WGC', label: 'Captura' },
    { code: 'D3D11', label: 'NV12 / H.264' },
    { code: 'DXVA', label: 'Present' },
  ];
  return (
    <div className="onb-stage-gpu" aria-hidden="true">
      <div className="onb-pipeline">
        {nodes.map((node, index) => (
          <div className="onb-pipe-item" key={node.code}>
            <div className={`onb-pipe-node pipe-n-${index}`}>
              <strong>{node.code}</strong>
              <span>{node.label}</span>
            </div>
            {index < nodes.length - 1 && (
              <div className="onb-pipe-connector">
                <span className={`onb-pipe-pulse pipe-p-${index}`} />
              </div>
            )}
          </div>
        ))}
      </div>

      <div className="onb-gpu-bottom">
        <div className="onb-metric-pill">
          <span className="onb-metric-key">Copia CPU</span>
          <strong>0 B</strong>
        </div>
        <div className="onb-metric-pill">
          <span className="onb-metric-key">Audio</span>
          <strong>Opus 48 kHz</strong>
        </div>
        <div className="onb-wave" title="">
          {Array.from({ length: 12 }).map((_, i) => (
            <i key={i} style={{ animationDelay: `${i * 0.08}s` }} />
          ))}
        </div>
      </div>
    </div>
  );
}

function StageSecurity() {
  const perms = [
    { label: 'Ver pantalla', state: 'Permitido', on: true },
    { label: 'Teclado y mouse', state: 'Opt-in', on: true },
    { label: 'Portapapeles', state: 'Opt-in', on: true },
    { label: 'Archivos y audio', state: 'Opt-in', on: false },
  ];
  return (
    <div className="onb-stage-security" aria-hidden="true">
      <div className="onb-perm-card">
        <div className="onb-perm-head">
          <span className="onb-perm-status">
            <i />
            SPAKE2 · Ed25519
          </span>
          <code>OTP 8</code>
        </div>
        <div className="onb-perm-list">
          {perms.map((perm, idx) => (
            <div
              className="onb-perm-row"
              key={perm.label}
              style={{ animationDelay: `${120 + idx * 80}ms` }}
            >
              <span>{perm.label}</span>
              <span className="onb-perm-control">
                <small>{perm.state}</small>
                <span className={`onb-switch ${perm.on ? 'is-on' : ''}`}>
                  <i />
                </span>
              </span>
            </div>
          ))}
        </div>
      </div>
      <div className="onb-esc-hint">
        <kbd>Esc</kbd>
        <span>Corta la sesión al instante</span>
      </div>
    </div>
  );
}

function StageFiles() {
  const totalBlocks = 10;
  return (
    <div className="onb-stage-files" aria-hidden="true">
      <div className="onb-transfer-card">
        <div className="onb-transfer-head">
          <span>Bloques de 256 KiB</span>
          <strong>BLAKE3</strong>
        </div>
        <div className="onb-blocks">
          {Array.from({ length: totalBlocks }).map((_, i) => (
            <span key={i} className="onb-block" style={{ animationDelay: `${i * 0.14}s` }} />
          ))}
        </div>
        <div className="onb-transfer-foot">
          <span>Reanudación automática (.part)</span>
          <span className="onb-verified">Íntegro</span>
        </div>
      </div>

      <div className="onb-uri-bar">
        <span className="onb-uri-dot" />
        <code>codedesk://server?url=https://…</code>
        <span className="onb-uri-tag">SQLite</span>
      </div>
    </div>
  );
}

function StageVisual({ kind }: { kind: StageKind }) {
  switch (kind) {
    case 'p2p':
      return <StageP2P />;
    case 'gpu':
      return <StageGpu />;
    case 'security':
      return <StageSecurity />;
    case 'files':
      return <StageFiles />;
  }
}

export function OnboardingDialog({
  open,
  onComplete,
}: {
  open: boolean;
  onComplete: () => void;
}) {
  const [stepIndex, setStepIndex] = useState(0);
  const [direction, setDirection] = useState<'forward' | 'back'>('forward');
  const dialogRef = useRef<HTMLDivElement>(null);

  const step = STEPS[stepIndex];
  const isFirst = stepIndex === 0;
  const isLast = stepIndex === STEPS.length - 1;

  function goTo(nextIndex: number) {
    const clamped = Math.max(0, Math.min(STEPS.length - 1, nextIndex));
    if (clamped === stepIndex) return;
    setDirection(clamped > stepIndex ? 'forward' : 'back');
    setStepIndex(clamped);
  }

  function finish() {
    setStepIndex(0);
    setDirection('forward');
    onComplete();
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'ArrowRight' && !isLast) {
      event.preventDefault();
      goTo(stepIndex + 1);
    } else if (event.key === 'ArrowLeft' && !isFirst) {
      event.preventDefault();
      goTo(stepIndex - 1);
    }
  }

  return (
    <DialogPrimitive.Root
      open={open}
      onOpenChange={next => {
        if (!next) finish();
      }}
    >
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="onb-overlay" />
        <DialogPrimitive.Content
          ref={dialogRef}
          tabIndex={-1}
          className="onb-dialog dotted"
          onOpenAutoFocus={event => {
            event.preventDefault();
            dialogRef.current?.focus();
          }}
          onKeyDown={handleKeyDown}
        >
          <header className="onb-header">
            <div className="onb-brand">
              <Brand small />
              <span className="onb-brand-name">CodeDesk</span>
            </div>
            <div className="onb-header-right">
              <span className="onb-step-counter">Paso {stepIndex + 1} de {STEPS.length}</span>
              <DialogPrimitive.Close className="onb-close" aria-label="Cerrar">
                <X size={16} />
              </DialogPrimitive.Close>
            </div>
          </header>

          <div className="onb-stage">
            <div className="onb-stage-glow" aria-hidden="true" />
            <div
              key={step.id}
              className={`onb-stage-inner ${direction === 'forward' ? 'dir-forward' : 'dir-back'}`}
            >
              <StageVisual kind={step.id} />
            </div>
          </div>

          <div className="onb-content">
            <div
              key={step.id}
              className={`onb-copy ${direction === 'forward' ? 'dir-forward' : 'dir-back'}`}
            >
              <span className="onb-eyebrow">{step.eyebrow}</span>
              <DialogPrimitive.Title className="onb-title">{step.title}</DialogPrimitive.Title>
              <DialogPrimitive.Description className="onb-description">
                {step.description}
              </DialogPrimitive.Description>

              <ul className="onb-points">
                {step.points.map((point, idx) => (
                  <li key={point} style={{ animationDelay: `${80 + idx * 55}ms` }}>
                    <span className="onb-point-mark" aria-hidden="true" />
                    <span>{point}</span>
                  </li>
                ))}
              </ul>
            </div>

            <div className="onb-progress" role="tablist" aria-label="Pasos de introducción">
              {STEPS.map((s, idx) => (
                <button
                  key={s.id}
                  type="button"
                  role="tab"
                  aria-selected={idx === stepIndex}
                  aria-label={`Ir al paso ${idx + 1}`}
                  className={`onb-progress-seg ${idx === stepIndex ? 'is-active' : ''} ${idx < stepIndex ? 'is-done' : ''}`}
                  onClick={() => goTo(idx)}
                >
                  <span />
                </button>
              ))}
            </div>

            <footer className="onb-footer">
              <Button type="button" variant="ghost" onClick={finish}>
                Omitir
              </Button>
              <div className="onb-nav">
                {!isFirst && (
                  <Button type="button" variant="outline" onClick={() => goTo(stepIndex - 1)}>
                    <ArrowLeft size={15} />
                    Anterior
                  </Button>
                )}
                {isLast ? (
                  <Button type="button" onClick={finish}>
                    Empezar
                    <Check size={15} />
                  </Button>
                ) : (
                  <Button type="button" onClick={() => goTo(stepIndex + 1)}>
                    Siguiente
                    <ArrowRight size={15} />
                  </Button>
                )}
              </div>
            </footer>
          </div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
