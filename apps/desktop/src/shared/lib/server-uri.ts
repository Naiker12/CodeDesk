// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

/**
 * Validates and encodes CodeDesk self-hosted rendezvous server URIs (`codedesk://server?url=...`).
 * Designed for safe clipboard/QR provisioning without allowing credentials, paths, or query smuggling.
 */
export function validateServerBaseUrl(raw: string): string | null {
  const trimmed = raw.trim().replace(/\/+$/, '');
  if (!trimmed) return null;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null;
  if (parsed.username || parsed.password) return null;
  if (parsed.pathname !== '/' || parsed.search || parsed.hash) return null;
  if (/\s/.test(trimmed)) return null;
  return `${parsed.protocol}//${parsed.host}`;
}

export function encodeServerUri(baseUrl: string): string | null {
  const clean = validateServerBaseUrl(baseUrl);
  if (!clean) return null;
  return `codedesk://server?url=${encodeURIComponent(clean)}`;
}

export function parseServerUri(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 512) return null;
  if (trimmed.startsWith('http://') || trimmed.startsWith('https://')) {
    return validateServerBaseUrl(trimmed);
  }
  if (!trimmed.startsWith('codedesk://server?')) return null;
  const query = trimmed.slice('codedesk://server?'.length);
  const params = new URLSearchParams(query);
  const target = params.get('url');
  if (!target) return null;
  return validateServerBaseUrl(target);
}

/**
 * Encodes a pairing deep link (`codedesk://server?url=...&id=...`) for QR scanning.
 * Intentionally never includes OTPs or credentials.
 */
export function encodePairingUri(baseUrl: string, deviceId?: string): string | null {
  const clean = validateServerBaseUrl(baseUrl);
  if (!clean) return null;
  const params = new URLSearchParams({ url: clean });
  if (deviceId) {
    const digits = deviceId.replace(/\s/g, '');
    if (/^[0-9]{9}$/.test(digits) && digits !== '000000000') {
      params.set('id', digits);
    }
  }
  return `codedesk://server?${params.toString()}`;
}

export function parsePairingUri(raw: string): { url: string; id: string | null } | null {
  const url = parseServerUri(raw);
  if (!url) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith('codedesk://server?')) return { url, id: null };
  const params = new URLSearchParams(trimmed.slice('codedesk://server?'.length));
  const rawId = params.get('id')?.replace(/\s/g, '') ?? '';
  const id = /^[0-9]{9}$/.test(rawId) && rawId !== '000000000' ? rawId : null;
  return { url, id };
}
