// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, expect, it } from 'vitest';
import { encodeServerUri, parseServerUri, validateServerBaseUrl } from './server-uri';

describe('server-uri provisioning helpers', () => {
  it('validates and roundtrips clean http/https server URIs', () => {
    expect(validateServerBaseUrl('https://codedesk.example.com/')).toBe('https://codedesk.example.com');
    expect(validateServerBaseUrl('http://127.0.0.1:21116')).toBe('http://127.0.0.1:21116');
    const encoded = encodeServerUri('https://codedesk.example.com/');
    expect(encoded).toBe('codedesk://server?url=https%3A%2F%2Fcodedesk.example.com');
    expect(parseServerUri(encoded!)).toBe('https://codedesk.example.com');
    expect(parseServerUri('https://codedesk.example.com')).toBe('https://codedesk.example.com');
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
