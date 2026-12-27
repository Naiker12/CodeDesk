// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

export const MAX_CHUNK_BYTES = 256 * 1024;
export const MAX_FILE_BYTES = 2 * 1024 * 1024 * 1024; // 2 GiB
export const MAX_FILENAME_BYTES = 128;

const WINDOWS_RESERVED = new Set([
  'CON', 'PRN', 'AUX', 'NUL',
  'COM1', 'COM2', 'COM3', 'COM4', 'COM5', 'COM6', 'COM7', 'COM8', 'COM9',
  'LPT1', 'LPT2', 'LPT3', 'LPT4', 'LPT5', 'LPT6', 'LPT7', 'LPT8', 'LPT9',
]);

const utf8Encoder = new TextEncoder();

/** Mirrors `codedesk_infra_files::sanitize_file_name` for instant client-side feedback. */
export function validateFileName(name: string): string | null {
  const byteLen = utf8Encoder.encode(name).length;
  if (!name || byteLen > MAX_FILENAME_BYTES) {
    return 'Nombre de archivo vacío o mayor a 128 bytes.';
  }
  if (name === '.' || name === '..') {
    return 'Nombre de archivo inválido.';
  }
  if (name.endsWith('.') || name.endsWith(' ')) {
    return 'El nombre no puede terminar en punto o espacio.';
  }
  for (const ch of name) {
    const code = ch.codePointAt(0) ?? 0;
    if ('/\\:*?"<>|'.includes(ch) || code < 0x20 || code === 0x7f) {
      return 'El nombre contiene caracteres no permitidos.';
    }
  }
  const stem = name.split('.')[0].toUpperCase();
  if (WINDOWS_RESERVED.has(stem)) {
    return 'Nombre de dispositivo reservado en Windows.';
  }
  return null;
}

export function validateFileSize(bytes: number): string | null {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return 'Tamaño de archivo inválido.';
  }
  if (bytes > MAX_FILE_BYTES) {
    return 'Supera el límite de seguridad de 2 GiB.';
  }
  return null;
}

export function countChunks(bytes: number): number {
  if (bytes <= 0) return 0;
  return Math.ceil(bytes / MAX_CHUNK_BYTES);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kib = bytes / 1024;
  if (kib < 1024) return `${kib.toFixed(kib >= 100 ? 0 : 1)} KiB`;
  const mib = kib / 1024;
  if (mib < 1024) return `${mib.toFixed(mib >= 100 ? 0 : 1)} MiB`;
  return `${(mib / 1024).toFixed(2)} GiB`;
}

export interface StagedFile {
  id: string;
  name: string;
  size: number;
  lastModified: number;
  error: string | null;
}
