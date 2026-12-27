// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, expect, it } from 'vitest';
import {
  classifyAuditEvent,
  filterAuditEntries,
  formatAuditCsv,
  formatAuditEvent,
  type AuditEntry,
} from './audit-utils';

const sample: AuditEntry[] = [
  { id: 1, atMs: 1_760_000_000_000, eventType: 'p2p_host_start', peerId: null, detail: 'codec=h264-hw' },
  { id: 2, atMs: 1_760_000_010_000, eventType: 'auth_failed', peerId: '731204556', detail: 'OTP inválida' },
  { id: 3, atMs: 1_760_000_020_000, eventType: 'file_transfer_completed', peerId: '731204556', detail: '=cmd|calc' },
  { id: 4, atMs: 1_760_000_030_000, eventType: 'setting_updated', peerId: null, detail: 'quality=Nitidez' },
];

describe('audit-utils', () => {
  it('classifies and formats known and custom audit events', () => {
    expect(classifyAuditEvent('auth_failed')).toBe('security');
    expect(classifyAuditEvent('p2p_host_start')).toBe('session');
    expect(classifyAuditEvent('file_transfer_completed')).toBe('files');
    expect(classifyAuditEvent('setting_updated')).toBe('settings');
    expect(formatAuditEvent('p2p_host_start')).toBe('Host P2P iniciado');
    expect(formatAuditEvent('custom_event_name')).toBe('Custom event name');
  });

  it('filters by category and search query across label, peer and detail', () => {
    expect(filterAuditEntries(sample, '', 'security').map(e => e.id)).toEqual([2]);
    expect(filterAuditEntries(sample, '731204556', 'all').map(e => e.id)).toEqual([2, 3]);
    expect(filterAuditEntries(sample, 'Host P2P', 'all').map(e => e.id)).toEqual([1]);
    expect(filterAuditEntries(sample, 'h264-hw', 'files')).toEqual([]);
  });

  it('neutralizes CSV formula injection and escapes quotes/commas', () => {
    const csv = formatAuditCsv(sample);
    expect(csv).toContain("'=cmd|calc");
    expect(csv.split('\r\n')).toHaveLength(5);
  });
});
