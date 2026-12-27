// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

/** Mirrors `codedesk_desktop::storage::AuditDto` (camelCase IPC payload). */
export interface AuditEntry {
  id: number;
  atMs: number;
  eventType: string;
  peerId: string | null;
  detail: string;
}

export type AuditCategory = 'all' | 'security' | 'session' | 'files' | 'settings';

export const AUDIT_CATEGORY_OPTIONS = ['Todo', 'Seguridad', 'Sesiones', 'Archivos', 'Ajustes'] as const;

export function categoryFromLabel(label: string): AuditCategory {
  switch (label) {
    case 'Seguridad':
      return 'security';
    case 'Sesiones':
      return 'session';
    case 'Archivos':
      return 'files';
    case 'Ajustes':
      return 'settings';
    default:
      return 'all';
  }
}

export function classifyAuditEvent(eventType: string): Exclude<AuditCategory, 'all'> {
  const lower = eventType.toLowerCase();
  if (/(auth|otp|pake|key|perm|deny|denied|reject|lock|block)/.test(lower)) return 'security';
  if (/(file|transfer|chunk|blake)/.test(lower)) return 'files';
  if (/(setting|config|alias|server|contact|theme|quality)/.test(lower)) return 'settings';
  return 'session';
}

const KNOWN_LABELS: Record<string, string> = {
  p2p_host_start: 'Host P2P iniciado',
  p2p_host_stop: 'Host P2P detenido',
  p2p_connect_start: 'Conexión P2P iniciada',
  p2p_stop: 'Sesión P2P detenida',
  local_viewer_open: 'Vista local abierta',
  auth_failed: 'Autenticación fallida',
  auth_ok: 'Autenticación confirmada',
  auth_locked: 'Bloqueo por intentos',
  permission_denied: 'Permiso denegado',
  file_transfer_start: 'Transferencia iniciada',
  file_transfer_completed: 'Transferencia completada',
  file_transfer_failed: 'Transferencia fallida',
  file_transfer_cancelled: 'Transferencia cancelada',
  setting_updated: 'Ajuste actualizado',
  contact_saved: 'Contacto guardado',
  contact_deleted: 'Contacto eliminado',
};

export function formatAuditEvent(eventType: string): string {
  const known = KNOWN_LABELS[eventType];
  if (known) return known;
  const cleaned = eventType.replace(/[_-]+/g, ' ').trim();
  if (!cleaned) return 'Evento';
  return cleaned.charAt(0).toUpperCase() + cleaned.slice(1);
}

export function formatAuditTime(atMs: number): string {
  if (!Number.isFinite(atMs) || atMs <= 0) return '—';
  return new Date(atMs).toLocaleString('es', {
    day: '2-digit',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

export function filterAuditEntries(
  entries: AuditEntry[],
  query: string,
  category: AuditCategory,
): AuditEntry[] {
  const normalizedQuery = query.trim().toLocaleLowerCase();
  return entries.filter(entry => {
    if (category !== 'all' && classifyAuditEvent(entry.eventType) !== category) {
      return false;
    }
    if (!normalizedQuery) return true;
    const haystack = [
      entry.eventType,
      formatAuditEvent(entry.eventType),
      entry.peerId ?? '',
      entry.detail,
    ]
      .join(' ')
      .toLocaleLowerCase();
    return haystack.includes(normalizedQuery);
  });
}

function escapeCsvCell(raw: string): string {
  const neutralized = /^[=+\-@\t\r]/.test(raw) ? `'${raw}` : raw;
  if (/[",\r\n]/.test(neutralized)) {
    return `"${neutralized.replace(/"/g, '""')}"`;
  }
  return neutralized;
}

export function formatAuditCsv(entries: AuditEntry[]): string {
  const header = ['id', 'timestamp_ms', 'fecha', 'evento', 'tipo', 'peer_id', 'detalle'].join(',');
  const rows = entries.map(entry =>
    [
      String(entry.id),
      String(entry.atMs),
      formatAuditTime(entry.atMs),
      formatAuditEvent(entry.eventType),
      entry.eventType,
      entry.peerId ?? '',
      entry.detail,
    ]
      .map(escapeCsvCell)
      .join(','),
  );
  return [header, ...rows].join('\r\n');
}
