// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Device, HistoryEntry, Mode } from '../lib/store';

export interface ContactDto {
  id: string;
  name: string;
  os: string;
  groupName: string;
  favorite: boolean;
  verified: boolean;
  notes: string;
  updatedAtMs: number | null;
}

export interface HistoryDto {
  id: number;
  peerId: string;
  peerName: string;
  startedAtMs: number;
  durationSeconds: number;
  direction: string;
  mode: string;
}

export interface AuditDto {
  id: number;
  atMs: number;
  eventType: string;
  peerId: string | null;
  detail: string;
}

const VALID_MODES: readonly Mode[] = ['Control', 'Solo ver', 'Archivos'];

export function deviceToContact(device: Device, updatedAtMs = Date.now()): ContactDto {
  return {
    id: device.id,
    name: device.name,
    os: device.os,
    groupName: device.group,
    favorite: device.favorite,
    verified: false,
    notes: '',
    updatedAtMs,
  };
}

export function contactToDevice(contact: ContactDto): Device {
  return {
    id: contact.id,
    name: contact.name,
    os: contact.os,
    group: contact.groupName,
    favorite: contact.favorite,
  };
}

export function historyDtoToEntry(record: HistoryDto): HistoryEntry {
  const mode: Mode = VALID_MODES.includes(record.mode as Mode)
    ? (record.mode as Mode)
    : 'Control';
  const direction: 'out' | 'in' = record.direction === 'in' ? 'in' : 'out';
  return {
    key: `db-${record.id}`,
    id: record.peerId,
    name: record.peerName,
    at: new Date(record.startedAtMs).toISOString(),
    duration: record.durationSeconds,
    direction,
    mode,
  };
}

// Desktop (Tauri) persists contacts, history, audit events, and non-secret preferences in SQLite.
// Browser preview / Playwright falls back safely to Zustand localStorage persistence.
export const storageClient = {
  isAvailable(): boolean {
    return isTauri();
  },
  async listContacts(): Promise<ContactDto[] | null> {
    if (!isTauri()) return null;
    return invoke<ContactDto[]>('db_list_contacts');
  },
  async upsertContact(contact: ContactDto): Promise<void> {
    if (!isTauri()) return;
    await invoke('db_upsert_contact', { contact });
  },
  async deleteContact(id: string): Promise<boolean> {
    if (!isTauri()) return false;
    return invoke<boolean>('db_delete_contact', { id });
  },
  async listHistory(limit = 200): Promise<HistoryDto[] | null> {
    if (!isTauri()) return null;
    return invoke<HistoryDto[]>('db_list_history', { limit });
  },
  async recordHistory(entry: HistoryEntry): Promise<number | null> {
    if (!isTauri()) return null;
    return invoke<number>('db_record_history', {
      peerId: entry.id,
      peerName: entry.name,
      startedAtMs: Date.parse(entry.at) || Date.now(),
      durationSeconds: Math.max(0, Math.floor(entry.duration)),
      direction: entry.direction,
      mode: entry.mode,
    });
  },
  async listAudit(limit = 20): Promise<AuditDto[] | null> {
    if (!isTauri()) return null;
    return invoke<AuditDto[]>('db_list_audit', { limit });
  },
  async getSetting(key: string): Promise<string | null> {
    if (!isTauri()) return null;
    return invoke<string | null>('db_get_setting', { key });
  },
  async setSetting(key: string, value: string): Promise<void> {
    if (!isTauri()) return;
    await invoke('db_set_setting', { key, value });
  },
};
