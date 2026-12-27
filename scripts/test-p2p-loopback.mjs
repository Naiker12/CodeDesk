// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawn } from 'node:child_process';
import { mkdir, readFile, rm } from 'node:fs/promises';
import { resolve } from 'node:path';

const directory = resolve('docs/benchmarks/p2p');
await mkdir(directory, { recursive: true });
const exe = resolve('target/debug/codedesk-viewer.exe');
const ticketFile = resolve(directory, 'loopback-ticket.json');
const otpFile = resolve(directory, 'loopback-otp.txt');
const hostReport = resolve(directory, 'host-h264-hw.json');
const viewerReport = resolve(directory, 'viewer-h264-hw.json');
await rm(ticketFile, { force: true });
await rm(otpFile, { force: true });

function runProcess(args, label) {
  let stdout = '';
  let stderr = '';
  const child = spawn(exe, args, { windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
  child.stdout.on('data', d => { stdout += d.toString(); });
  child.stderr.on('data', d => { stderr = (stderr + d.toString()).slice(-6000); });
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

const host = runProcess([
  '--host', '--test-pattern', '--test-consent', 'accept', '--pattern-size', '1920x1080',
  '--codec', 'h264-hw', '--allow-input', '--allow-clipboard',
  '--duration-seconds', '6',
  '--ticket-file', ticketFile, '--otp-file', otpFile, '--report', hostReport,
], 'host');

try {
  await waitForFile(ticketFile, '{');
  await waitForFile(otpFile);
  const viewer = runProcess([
    '--connect-file', ticketFile, '--otp-file', otpFile,
    '--test-pattern', '--pattern-size', '1920x1080',
    '--codec', 'h264-hw', '--request-input', '--request-clipboard',
    '--verify-render', '--duration-seconds', '4',
    '--report', viewerReport,
  ], 'viewer');
  await Promise.all([host.done, viewer.done]);
} finally {
  await rm(ticketFile, { force: true });
  await rm(otpFile, { force: true });
}

const h = JSON.parse(await readFile(hostReport, 'utf8'));
const v = JSON.parse(await readFile(viewerReport, 'utf8'));
const vrun = v.pipeline_runs[0];
if (h.error || v.error) throw Error(`Error reportado: host=${h.error} viewer=${v.error}`);
if (!h.auth_ok) throw Error('Host no confirmó autenticación SPAKE2');
if (!h.granted_input || !h.granted_clipboard) throw Error('Permisos negociados incompletos');
if (!v.gpu_pattern_verified) throw Error('Verificación GPU P2P fallida');
if (h.negotiated_codec !== 'h264-hw') throw Error(`Códec negociado inesperado: ${h.negotiated_codec}`);
if (!vrun?.zero_copy_gpu || vrun.cpu_frame_copies !== 0) throw Error('Viewer P2P no usó ruta zero-copy GPU');
if (!vrun.decoder_backend.startsWith('Media Foundation DXVA D3D11:')) throw Error(`Decoder inesperado: ${vrun.decoder_backend}`);
console.log(JSON.stringify({
  auth_ok: h.auth_ok,
  granted_input: h.granted_input,
  granted_clipboard: h.granted_clipboard,
  negotiated_codec: h.negotiated_codec,
  host_encoder: h.encoder_backend,
  host_frames_sent: h.net.frames_sent,
  host_keyframes_sent: h.net.keyframes_sent,
  host_encode_mean_ms: h.encode.mean_ms,
  viewer_decoder: vrun.decoder_backend,
  viewer_frames_submitted: v.frames_submitted,
  viewer_fps: v.frames_submitted / v.capture_active_seconds,
  viewer_decode_mean_ms: vrun.decode_and_pack.mean_ms,
  viewer_gpu_upload_bytes: v.gpu_upload_bytes,
  viewer_pattern_verified: v.gpu_pattern_verified,
  bytes_transferred: h.net.bytes_sent,
}, null, 2));
