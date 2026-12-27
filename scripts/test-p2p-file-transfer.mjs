// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

const directory = resolve('docs/benchmarks/p2p');
const rxDir = resolve(directory, 'rx-files');
await rm(rxDir, { recursive: true, force: true });
await mkdir(rxDir, { recursive: true });

const exe = resolve('target/debug/codedesk-viewer.exe');
const ticketFile = resolve(directory, 'file-test-ticket.json');
const otpFile = resolve(directory, 'file-test-otp.txt');
const hostReport = resolve(directory, 'file-host-h264-hw.json');
const viewerReport = resolve(directory, 'file-viewer-h264-hw.json');
const srcFile = resolve(directory, 'prueba_ñandú.bin');
const rxFile = resolve(rxDir, 'prueba_ñandú.bin');

await rm(ticketFile, { force: true });
await rm(otpFile, { force: true });

// 1.2 MiB deterministic binary payload (5 chunks of 256 KiB).
const payload = Buffer.alloc(1280 * 1024);
for (let i = 0; i < payload.length; i += 1) {
  payload[i] = (i * 37 + 11) % 251;
}
const expectedSha256 = createHash('sha256').update(payload).digest('hex');
await writeFile(srcFile, payload);

function runProcess(args, label) {
  let stdout = '';
  let stderr = '';
  const child = spawn(exe, args, { windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
  child.stdout.on('data', d => { stdout += d.toString(); });
  child.stderr.on('data', d => { stderr = (stderr + d.toString()).slice(-8000); });
  const done = new Promise((ok, fail) => {
    const timer = setTimeout(() => { child.kill(); fail(Error(`${label} timeout`)); }, 45000);
    child.on('error', e => { clearTimeout(timer); fail(e); });
    child.on('exit', code => {
      clearTimeout(timer);
      code === 0 ? ok({ stdout, stderr }) : fail(Error(`${label} exit ${code}: ${stderr}`));
    });
  });
  return { child, done };
}

async function waitForFile(path, prefix, timeoutMs = 15000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const content = (await readFile(path, 'utf8')).trim();
      if (content.length >= 6 && (!prefix || content.startsWith(prefix))) return content;
    } catch {}
    await new Promise(r => setTimeout(r, 100));
  }
  throw Error(`Timeout esperando ${path}`);
}

let viewerStdout = '';
const host = runProcess([
  '--host', '--test-pattern', '--pattern-size', '1920x1080',
  '--codec', 'h264-hw', '--allow-files', '--receive-dir', rxDir,
  '--duration-seconds', '6',
  '--ticket-file', ticketFile, '--otp-file', otpFile, '--report', hostReport,
], 'host');

try {
  await waitForFile(ticketFile, '{');
  await waitForFile(otpFile);
  const viewer = runProcess([
    '--connect-file', ticketFile, '--otp-file', otpFile,
    '--test-pattern', '--pattern-size', '1920x1080',
    '--codec', 'h264-hw', '--request-files', '--send-file', srcFile,
    '--verify-render', '--duration-seconds', '4',
    '--report', viewerReport,
  ], 'viewer');
  const [, vRes] = await Promise.all([host.done, viewer.done]);
  viewerStdout = vRes.stdout;

  const h = JSON.parse(await readFile(hostReport, 'utf8'));
  const v = JSON.parse(await readFile(viewerReport, 'utf8'));
  const vrun = v.pipeline_runs[0];
  if (h.error || v.error) throw Error(`Error reportado: host=${h.error} viewer=${v.error}`);
  if (!h.auth_ok || !h.granted_files) throw Error('Host no confirmó auth o permiso de archivos');
  if (h.files_received !== 1 || h.file_bytes_received !== payload.length) {
    throw Error(`Recepción inesperada: count=${h.files_received} bytes=${h.file_bytes_received}`);
  }
  if (!v.gpu_pattern_verified) throw Error('Verificación GPU fallida durante transferencia');
  if (!vrun?.zero_copy_gpu || v.gpu_upload_bytes !== 0) throw Error('Se perdió ruta zero-copy GPU');
  if (!viewerStdout.includes('CODEDESK_FILE_SENT=')) throw Error('Viewer no imprimió confirmación de envío');

  const received = await readFile(rxFile);
  const actualSha256 = createHash('sha256').update(received).digest('hex');
  if (actualSha256 !== expectedSha256) {
    throw Error(`SHA-256 no coincide: ${actualSha256} != ${expectedSha256}`);
  }

  console.log(JSON.stringify({
    auth_ok: h.auth_ok,
    granted_files: h.granted_files,
    files_received: h.files_received,
    file_bytes_received: h.file_bytes_received,
    sha256_match: true,
    final_bitrate_kbps: h.final_bitrate_kbps,
    bitrate_adjustments: h.bitrate_adjustments,
    host_frames_sent: h.net.frames_sent,
    viewer_frames_submitted: v.frames_submitted,
    viewer_fps: Number((v.frames_submitted / v.capture_active_seconds).toFixed(2)),
    viewer_gpu_upload_bytes: v.gpu_upload_bytes,
    viewer_pattern_verified: v.gpu_pattern_verified,
  }, null, 2));
} finally {
  await rm(ticketFile, { force: true });
  await rm(otpFile, { force: true });
  await rm(srcFile, { force: true });
  await rm(rxDir, { recursive: true, force: true });
}
