// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

// Guided helper for real two-PC Sprint 3 measurements (direct LAN or WAN --relay).
// Produces JSON metrics only (no screenshots, IPs, tickets or OTPs persisted in reports).
import { spawn } from 'node:child_process';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';

function arg(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : null;
}

const role = arg('--role');
const mode = arg('--mode') ?? 'pattern'; // 'pattern' | 'monitor'
const codec = arg('--codec') ?? 'h264-hw';
const relay = process.argv.includes('--relay');
const duration = arg('--duration-seconds') ?? '30';
const label = (arg('--label') ?? `${role}-${mode}-${relay ? 'relay' : 'direct'}`).replace(/[^a-zA-Z0-9_-]/g, '-');
const rendezvous = arg('--rendezvous');
const id = arg('--id');
const otpArg = arg('--otp');
const keyFile = arg('--key-file');

if (!['host', 'viewer'].includes(role) || !['pattern', 'monitor'].includes(mode)) {
  console.error(`Uso:
  Host:   node scripts/run-sprint3-session.mjs --role host --id 123456789 --rendezvous https://... --key-file RUTA [--mode pattern|monitor] [--codec h264-hw|h264] [--relay] [--duration-seconds 30] [--label nombre]
  Viewer: node scripts/run-sprint3-session.mjs --role viewer --id 123456789 --rendezvous https://... --otp CLAVE [--mode pattern|monitor] [--codec h264-hw|h264] [--relay] [--duration-seconds 30] [--label nombre]`);
  process.exit(2);
}

if (!rendezvous || !id) {
  console.error('Falta --rendezvous URL o --id de 9 dígitos.');
  process.exit(2);
}

const exe = resolve('target/debug/codedesk-viewer.exe');
const outDir = resolve('docs/benchmarks/sprint3-remote');
await mkdir(outDir, { recursive: true });
const reportPath = join(outDir, `${label}.json`);
const tempOtpPath = join(tmpdir(), `codedesk-s3-${role}-${process.pid}-${randomBytes(4).toString('hex')}.tmp`);

const args = ['--codec', codec, '--fps', '30', '--duration-seconds', duration, '--report', reportPath];
if (relay) args.push('--relay');

if (role === 'host') {
  if (!keyFile) {
    console.error('El registro firmado del host requiere --key-file RUTA.');
    process.exit(2);
  }
  const otp = otpArg ?? Array.from(randomBytes(8), b => '23456789ABCDEFGHJKLMNPQRSTUVWXYZ'[b % 32]).join('');
  await writeFile(tempOtpPath, otp);
  console.log(`OTP temporal (compártela solo con la otra PC): ${otp}`);
  console.log('NOTA: deberás pulsar Aceptar en la ventana nativa de consentimiento al conectar.');
  args.push('--host', '--device-id', id, '--rendezvous', rendezvous, '--key-file', keyFile, '--otp-file', tempOtpPath);
  if (mode === 'pattern') args.push('--test-pattern', '--pattern-size', '1920x1080');
  else args.push('--monitor', '1');
} else {
  if (!otpArg) {
    console.error('El viewer requiere --otp CLAVE.');
    process.exit(2);
  }
  await writeFile(tempOtpPath, otpArg);
  args.push('--connect-id', id, '--rendezvous', rendezvous, '--otp-file', tempOtpPath, '--measure-latency', '--probe-interval-ms', '250');
  if (mode === 'pattern') args.push('--test-pattern', '--pattern-size', '1920x1080', '--verify-render');
}

try {
  await new Promise((ok, fail) => {
    const child = spawn(exe, args, { stdio: 'inherit' });
    child.on('error', fail);
    child.on('exit', code => (code === 0 ? ok() : fail(new Error(`Proceso terminó con código ${code}`))));
  });
  const data = JSON.parse(await readFile(reportPath, 'utf8'));
  console.log(`Informe guardado en ${reportPath}`);
  console.log(JSON.stringify({
    path_kind: data.path?.path_kind,
    has_direct_path: data.path?.has_direct_path,
    has_relay_path: data.path?.has_relay_path,
    fps_submitted_mean: data.fps_submitted_mean,
    fps_encoded_mean: data.fps_encoded_mean,
    control_rtt_ms: data.latency?.control_rtt,
    quic_rtt_ms: data.latency?.quic_rtt,
    input_to_present_ms: data.latency?.input_to_present,
    visual_probes_verified: data.latency?.visual_probes_verified,
    visual_probes_failed: data.latency?.visual_probes_failed,
  }, null, 2));
} finally {
  await rm(tempOtpPath, { force: true });
}
