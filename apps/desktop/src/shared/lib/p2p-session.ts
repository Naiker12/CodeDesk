// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { create } from 'zustand';
import {
  generateOtp,
  p2pClient,
  type P2pStatusDto,
  type HostParams,
  type ConnectParams,
} from '../ipc/client';

export const stoppedStatus: P2pStatusDto = {
  running: false,
  exitCode: null,
  lastError: null,
  role: null,
  phase: 'stopped',
  receiving: false,
  hostOtp: null,
};

interface State {
  hostOtp: string;
  status: P2pStatusDto;
  pending: boolean;
  setHostOtp: (otp: string) => void;
}

// Intentionally memory-only: OTPs and process lifecycle never enter localStorage or SQLite.
export const useP2pSession = create<State>((set, get) => ({
  hostOtp: generateOtp(),
  status: stoppedStatus,
  pending: false,
  setHostOtp: hostOtp => {
    if (!get().status.running && !get().pending) set({ hostOtp });
  },
}));

function applyStatus(status: P2pStatusDto) {
  const previous = useP2pSession.getState();
  const hostOtp = status.running && status.role === 'host' && status.hostOtp
    ? status.hostOtp
    : previous.status.running && previous.status.role === 'host' && !status.running
      ? generateOtp()
      : previous.hostOtp;
  useP2pSession.setState({ status, hostOtp });
}

let pollInFlight = false;
let lifecycleRevision = 0;
export async function refreshP2pStatus() {
  if (pollInFlight || useP2pSession.getState().pending || !p2pClient.isAvailable()) return;
  pollInFlight = true;
  const revision = lifecycleRevision;
  try {
    const status = await p2pClient.getStatus();
    if (revision === lifecycleRevision && !useP2pSession.getState().pending) applyStatus(status);
  } catch {
    if (revision === lifecycleRevision && !useP2pSession.getState().pending) {
      const { status } = useP2pSession.getState();
      applyStatus({
        ...status,
        receiving: false,
        phase: 'unavailable',
        lastError: 'No se pudo consultar el estado del proceso P2P.',
      });
    }
  } finally {
    pollInFlight = false;
  }
}

async function operate(role: 'host' | 'viewer' | null, operation: () => Promise<void>) {
  const current = useP2pSession.getState();
  if (current.pending) throw new Error('Hay una operación P2P en curso.');
  if (role && current.status.running) throw new Error('Detén el proceso P2P activo antes de iniciar otro.');
  lifecycleRevision++;
  useP2pSession.setState({ pending: true });
  try {
    await operation();
    applyStatus(await p2pClient.getStatus());
  } catch (error) {
    // A refused start must not hide an already-running native host or replace its OTP.
    const actual = await p2pClient.getStatus().catch(() => null);
    applyStatus(actual?.running ? actual : {
      ...stoppedStatus,
      role,
      phase: 'error',
      lastError: String(error),
    });
    throw error;
  } finally {
    useP2pSession.setState({ pending: false });
  }
}

export function startP2pHost(params: HostParams) {
  return operate('host', () => p2pClient.startHost({
    ...params,
    otp: useP2pSession.getState().hostOtp,
  }));
}

export function connectP2pPeer(params: ConnectParams) {
  return operate('viewer', () => p2pClient.connectPeer(params));
}

export function stopP2pSession() {
  return operate(null, () => p2pClient.stop());
}

export function receptionLabel(status: P2pStatusDto): string {
  if (status.receiving) return 'Recibiendo conexiones';
  if (status.phase === 'unavailable' && status.role !== 'host') return 'Estado de recepción no disponible';
  if (status.role === 'host') {
    switch (status.phase) {
      case 'starting': return 'Registrando este equipo…';
      case 'awaiting-consent': return 'Solicitud entrante · responde en la ventana de CodeDesk';
      case 'connected': return 'Conexión entrante autenticada';
      case 'unavailable': return 'Recepción no disponible · reintentando';
      case 'error': return 'Error al recibir conexiones';
    }
  }
  return 'Recepción desactivada';
}
