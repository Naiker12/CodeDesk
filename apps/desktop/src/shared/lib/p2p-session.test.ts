// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { p2pClient, type HostParams } from '../ipc/client';
import { useP2pSession, stoppedStatus, startP2pHost, stopP2pSession, refreshP2pStatus, receptionLabel } from './p2p-session';

vi.mock('../ipc/client', () => ({
  generateOtp: () => 'FRESH234',
  p2pClient: {
    isAvailable: () => true,
    getStatus: vi.fn(), startHost: vi.fn(), stop: vi.fn(),
  },
}));

const params: HostParams = {
  codec: 'h264', deviceId: '123456789', rendezvousUrl: 'http://127.0.0.1:21116',
  otp: 'STALE234', allowInput: false, allowClipboard: false, relay: false,
};

beforeEach(() => {
  vi.resetAllMocks();
  useP2pSession.setState({ hostOtp: 'SHARED23', status: { ...stoppedStatus }, pending: false });
  vi.mocked(p2pClient.startHost).mockResolvedValue();
  vi.mocked(p2pClient.stop).mockResolvedValue();
});

describe('shared host lifecycle and OTP', () => {
  it('starts with the shared OTP and does not advertise reception before registration', async () => {
    vi.mocked(p2pClient.getStatus).mockResolvedValue({ ...stoppedStatus,
      running: true, role: 'host', phase: 'starting', hostOtp: 'SHARED23' });
    await startP2pHost(params);
    expect(p2pClient.startHost).toHaveBeenCalledWith({ ...params, otp: 'SHARED23' });
    expect(receptionLabel(useP2pSession.getState().status)).toBe('Registrando este equipo…');
    expect(useP2pSession.getState().status.receiving).toBe(false);
    useP2pSession.getState().setHostOtp('CHANGED2');
    expect(useP2pSession.getState().hostOtp).toBe('SHARED23');
  });

  it('restores the actual native OTP and reflects registration failure and recovery', async () => {
    const waiting = { ...stoppedStatus, running: true, role: 'host',
      phase: 'waiting' as const, receiving: true, hostOtp: 'NATIVE23' };
    vi.mocked(p2pClient.getStatus).mockResolvedValue(waiting);
    await refreshP2pStatus();
    expect(useP2pSession.getState().hostOtp).toBe('NATIVE23');
    expect(receptionLabel(useP2pSession.getState().status)).toBe('Recibiendo conexiones');
    vi.mocked(p2pClient.getStatus).mockResolvedValue({ ...waiting, phase: 'unavailable', receiving: false });
    await refreshP2pStatus();
    expect(receptionLabel(useP2pSession.getState().status)).toContain('no disponible');
    vi.mocked(p2pClient.getStatus).mockResolvedValue(waiting);
    await refreshP2pStatus();
    expect(useP2pSession.getState().status.receiving).toBe(true);
    vi.mocked(p2pClient.getStatus).mockRejectedValueOnce(new Error('IPC unavailable'));
    await refreshP2pStatus();
    expect(useP2pSession.getState().status.receiving).toBe(false);
    expect(useP2pSession.getState().hostOtp).toBe('NATIVE23');
    expect(receptionLabel({ ...stoppedStatus, phase: 'unavailable' })).toContain('no disponible');
  });

  it('preserves a live host on duplicate start and rotates its OTP after stopping', async () => {
    useP2pSession.setState({ status: { ...stoppedStatus, role: 'host', running: true,
      phase: 'waiting', receiving: true, hostOtp: 'SHARED23' } });
    await expect(startP2pHost(params)).rejects.toThrow('Detén');
    expect(p2pClient.startHost).not.toHaveBeenCalled();
    vi.mocked(p2pClient.getStatus).mockResolvedValue(stoppedStatus);
    await stopP2pSession();
    expect(useP2pSession.getState().hostOtp).toBe('FRESH234');
    expect(useP2pSession.getState().status.receiving).toBe(false);
  });

  it('ignores a stale poll response arriving after the host has started', async () => {
    let resolveOld!: (value: typeof stoppedStatus) => void;
    vi.mocked(p2pClient.getStatus).mockImplementationOnce(() => new Promise(resolve => { resolveOld = resolve; }));
    const poll = refreshP2pStatus();
    vi.mocked(p2pClient.getStatus).mockResolvedValue({ ...stoppedStatus, role: 'host',
      running: true, phase: 'starting', hostOtp: 'SHARED23' });
    await startP2pHost(params);
    resolveOld(stoppedStatus);
    await poll;
    expect(useP2pSession.getState().status.running).toBe(true);
    expect(useP2pSession.getState().hostOtp).toBe('SHARED23');
  });
});
