// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, it, expect } from 'vitest';
import { generateLocalId, validateRemoteId, useStore } from './store';
import { generateOtp, p2pClient } from '../ipc/client';
import { contactToDevice, deviceToContact, historyDtoToEntry, storageClient } from '../ipc/storage';

describe('device validation and identity generation', () => {
  it('generates valid 9-digit IDs and unambiguous 8-char OTPs', () => {
    const id = generateLocalId();
    expect(id).toMatch(/^[1-9][0-9]{8}$/);
    expect(validateRemoteId('731 204 556', id)).toBeNull();
    expect(validateRemoteId(id, id)).not.toBeNull();
    for (const bad of ['000000000', '12345', '12345678a']) {
      expect(validateRemoteId(bad, id)).not.toBeNull();
    }
    const otp = generateOtp();
    expect(otp).toMatch(/^[23456789ABCDEFGHJKLMNPQRSTUVWXYZ]{8}$/);
  });
});

describe('browser safety without Tauri', () => {
  it('keeps P2P actions guarded outside desktop runtime', async () => {
    expect(p2pClient.isAvailable()).toBe(false);
    expect(await p2pClient.listMonitors()).toEqual([]);
    await expect(p2pClient.openLocalViewer('raw')).rejects.toThrow();
    await expect(
      p2pClient.connectPeer({
        codec: 'h264-hw',
        remoteId: '731204556',
        rendezvousUrl: 'http://127.0.0.1:21116',
        otp: 'ABCD2345',
        requestInput: false,
        requestClipboard: false,
        relay: false,
      }),
    ).rejects.toThrow();
  });
});

describe('storage mapping and empty defaults', () => {
  it('starts with zero mock devices and maps DTOs cleanly', async () => {
    expect(useStore.getState().devices).toEqual([]);
    expect(storageClient.isAvailable()).toBe(false);
    expect(await storageClient.listContacts()).toBeNull();
    const dto = deviceToContact(
      { id: '731204556', name: 'PC-Test', group: 'Trabajo', os: 'Windows 11', favorite: true },
      1234,
    );
    expect(dto).toMatchObject({ id: '731204556', groupName: 'Trabajo', favorite: true, updatedAtMs: 1234 });
    expect(contactToDevice(dto)).toMatchObject({ id: '731204556', name: 'PC-Test', group: 'Trabajo', favorite: true });
    const entry = historyDtoToEntry({
      id: 7,
      peerId: '731204556',
      peerName: 'PC-Test',
      startedAtMs: 1700000000000,
      durationSeconds: 45,
      direction: 'in',
      mode: 'Solo ver',
    });
    expect(entry).toMatchObject({ key: 'db-7', direction: 'in', mode: 'Solo ver', duration: 45 });
    expect(await useStore.getState().hydrateFromStorage()).toBeNull();
    useStore.getState().addDevice({ id: '999888777', name: 'Temp', group: 'Trabajo', os: 'Windows', favorite: false });
    expect(useStore.getState().devices.some(d => d.id === '999888777')).toBe(true);
    useStore.getState().removeDevice('999888777');
    expect(useStore.getState().devices).toEqual([]);
  });
});
