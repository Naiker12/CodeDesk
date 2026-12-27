// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { describe, expect, it } from 'vitest';
import {
  MAX_CHUNK_BYTES,
  MAX_FILE_BYTES,
  countChunks,
  formatBytes,
  validateFileName,
  validateFileSize,
} from './files-utils';

describe('files-utils', () => {
  it('mirrors Rust sanitize_file_name guards', () => {
    for (const bad of ['', '.', '..', '../a.txt', 'dir/file.txt', 'a\\b.txt', 'C:x', 'CON', 'nul.txt', 'COM1.log', 'fin.', 'fin ']) {
      expect(validateFileName(bad), bad).not.toBeNull();
    }
    expect(validateFileName('informe_ñandú.pdf')).toBeNull();
    expect(validateFileName('ñ'.repeat(65))).not.toBeNull(); // 130 UTF-8 bytes > 128
  });

  it('validates file size and formats byte counts', () => {
    expect(validateFileSize(0)).toBeNull();
    expect(validateFileSize(MAX_FILE_BYTES)).toBeNull();
    expect(validateFileSize(MAX_FILE_BYTES + 1)).not.toBeNull();
    expect(countChunks(0)).toBe(0);
    expect(countChunks(MAX_CHUNK_BYTES * 2 + 10)).toBe(3);
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2048)).toBe('2.0 KiB');
    expect(formatBytes(5 * 1024 * 1024)).toBe('5.0 MiB');
  });
});
