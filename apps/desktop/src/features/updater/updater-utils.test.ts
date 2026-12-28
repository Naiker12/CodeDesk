// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, expect, it } from 'vitest';
import {
  classifyUpdateError,
  formatBytes,
  formatEta,
  formatPublishDate,
  formatSpeed,
  parseReleaseNotes,
} from './updater-utils';

describe('updater-utils', () => {
  it('formats byte sizes, speeds, and ETAs concisely', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(12.4 * 1024 * 1024)).toBe('12.4 MB');
    expect(formatSpeed(400)).toBeNull();
    expect(formatSpeed(3.2 * 1024 * 1024)).toBe('3.2 MB/s');
    expect(formatEta(10 * 1024 * 1024, 2 * 1024 * 1024)).toBe('~5 s');
    expect(formatEta(125 * 1024 * 1024, 1 * 1024 * 1024)).toBe('~2 min 5 s');
    expect(formatEta(0, 10000)).toBeNull();
  });

  it('extracts clickable URLs from release notes without leaving bare prefixes', () => {
    const parsed = parseReleaseNotes(
      'Novedades: https://github.com/Naiker12/CodeDesk/releases/tag/v0.2.3\n- Audio Opus mejorado.',
    );
    expect(parsed.links).toEqual(['https://github.com/Naiker12/CodeDesk/releases/tag/v0.2.3']);
    expect(parsed.text).toEqual(['Audio Opus mejorado.']);
    expect(parseReleaseNotes('')).toEqual({ text: [], links: [] });
  });

  it('classifies updater errors cleanly while preserving details', () => {
    expect(classifyUpdateError(new Error('invalid signature')).kind).toBe('signature');
    expect(classifyUpdateError(new Error('request timed out')).kind).toBe('network');
    expect(classifyUpdateError(new Error('Access is denied (os error 5)')).kind).toBe('permission');
    expect(classifyUpdateError(new Error('unexpected')).kind).toBe('generic');
    expect(formatPublishDate('invalid-date')).toBeNull();
    expect(formatPublishDate('2026-12-28T00:00:00Z')).toBeTruthy();
  });
});
