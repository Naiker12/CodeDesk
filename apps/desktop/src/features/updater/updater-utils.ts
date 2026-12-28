// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(kb >= 100 ? 0 : 1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(mb >= 100 ? 0 : 1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatSpeed(bytesPerSec: number): string | null {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec < 1024) return null;
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatEta(remainingBytes: number, bytesPerSec: number): string | null {
  if (!Number.isFinite(remainingBytes) || !Number.isFinite(bytesPerSec)) return null;
  if (remainingBytes <= 0 || bytesPerSec < 1024) return null;
  const sec = Math.max(1, Math.round(remainingBytes / bytesPerSec));
  if (sec < 60) return `~${sec} s`;
  const min = Math.floor(sec / 60);
  const rem = sec % 60;
  return rem === 0 ? `~${min} min` : `~${min} min ${rem} s`;
}

export function formatPublishDate(raw?: string | null): string | null {
  if (!raw) return null;
  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return null;
  return parsed.toLocaleDateString('es', {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  });
}

const URL_REGEX = /https:\/\/[^\s<>()]+/gi;

/** Splits release notes into clean text lines and unique HTTPS URLs (e.g. GitHub release page). */
export function parseReleaseNotes(body?: string | null): { text: string[]; links: string[] } {
  if (!body || !body.trim()) return { text: [], links: [] };
  const text: string[] = [];
  const links: string[] = [];
  const seen = new Set<string>();

  for (const rawLine of body.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const found = line.match(URL_REGEX) ?? [];
    for (const url of found) {
      const clean = url.replace(/[.,;]+$/, '');
      if (!seen.has(clean)) {
        seen.add(clean);
        links.push(clean);
      }
    }
    const stripped = line
      .replace(URL_REGEX, '')
      .replace(/^(novedades|release notes|notas)\s*:\s*/i, '')
      .replace(/^[•\-*]\s*/, '')
      .trim();
    if (stripped) text.push(stripped);
  }
  return { text, links };
}

export interface ClassifiedUpdateError {
  kind: 'network' | 'signature' | 'permission' | 'generic';
  message: string;
  detail: string;
}

export function classifyUpdateError(error: unknown): ClassifiedUpdateError {
  const detail = error instanceof Error ? error.message : String(error ?? 'Error desconocido');
  const lower = detail.toLowerCase();

  if (
    lower.includes('signature') ||
    lower.includes('minisign') ||
    lower.includes('pubkey') ||
    lower.includes('verify')
  ) {
    return {
      kind: 'signature',
      message: 'La firma digital del instalador no coincide con la clave oficial. Se canceló por seguridad.',
      detail,
    };
  }
  if (
    lower.includes('permission') ||
    lower.includes('access is denied') ||
    lower.includes('acceso denegado') ||
    lower.includes('locked') ||
    lower.includes('os error 5') ||
    lower.includes('os error 32')
  ) {
    return {
      kind: 'permission',
      message: 'Windows no permitió reemplazar los archivos. Cierra otras ventanas de CodeDesk y reintenta.',
      detail,
    };
  }
  if (
    lower.includes('timeout') ||
    lower.includes('timed out') ||
    lower.includes('network') ||
    lower.includes('connection') ||
    lower.includes('dns') ||
    lower.includes('fetch') ||
    lower.includes('error sending request') ||
    lower.includes('404') ||
    lower.includes('502') ||
    lower.includes('503')
  ) {
    return {
      kind: 'network',
      message: 'No se pudo conectar con GitHub Releases. Revisa tu conexión a Internet e inténtalo de nuevo.',
      detail,
    };
  }
  return {
    kind: 'generic',
    message: 'No se pudo completar la actualización. Puedes reintentar o descargar la última versión manualmente.',
    detail,
  };
}
