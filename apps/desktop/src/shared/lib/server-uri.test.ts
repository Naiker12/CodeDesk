// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, expect, it } from 'vitest';
import {
  encodePairingUri,
  encodeServerUri,
  parsePairingUri,
  parseServerUri,
  validateServerBaseUrl,
} from './server-uri';

describe('server-uri provisioning helpers', () => {
  it('validates and roundtrips clean http/https server URIs', () => {
    expect(validateServerBaseUrl('https://codedesk.example.com/')).toBe('https://codedesk.example.com');
    expect(validateServerBaseUrl('http://127.0.0.1:21116')).toBe('http://127.0.0.1:21116');
    const encoded = encodeServerUri('https://codedesk.example.com/');
    expect(encoded).toBe('codedesk://server?url=https%3A%2F%2Fcodedesk.example.com');
    expect(parseServerUri(encoded!)).toBe('https://codedesk.example.com');
    expect(parseServerUri('https://codedesk.example.com')).toBe('https://codedesk.example.com');
  });

  it('encodes and parses pairing links with optional 9-digit device ID without OTP', () => {
    const pairing = encodePairingUri('http://192.168.1.212:21116/', '731 204 556');
    expect(pairing).toBe('codedesk://server?url=http%3A%2F%2F192.168.1.212%3A21116&id=731204556');
    expect(parsePairingUri(pairing!)).toEqual({
      url: 'http://192.168.1.212:21116',
      id: '731204556',
    });
    expect(parsePairingUri('codedesk://server?url=http%3A%2F%2F192.168.1.212%3A21116&id=000000000')).toEqual({
      url: 'http://192.168.1.212:21116',
      id: null,
    });
    expect(parsePairingUri('http://192.168.1.212:21116')).toEqual({
      url: 'http://192.168.1.212:21116',
      id: null,
    });
  });

  it('rejects credentials, subpaths, scripts, and malformed schemes', () => {
    for (const bad of [
      '',
      'ftp://example.com',
      'javascript:alert(1)',
      'https://user:pass@example.com',
      'https://example.com/api',
      'https://example.com?a=1',
      'codedesk://server?url=file:///etc/passwd',
      'codedesk://other?url=https://example.com',
    ]) {
      expect(parseServerUri(bad), bad).toBeNull();
    }
  });
});
