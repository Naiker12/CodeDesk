// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

// Sprint 3 loopback benchmark harness: real codedesk-viewer + codedesk-rendezvous processes,
// synthetic pattern (no monitor/audio/OS input capture), end-to-end input->present probes,
// FPS & frame-interval smoothness, and QUIC path telemetry (never stores IPs, tickets or OTPs).
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join, resolve, sep } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

assert.equal(process.platform, 'win32', 'El benchmark nativo requiere Windows.');
const includeRelay = process.argv.includes('--with-relay');
const durationArg = process.argv.indexOf('--duration-seconds');
const durationSeconds = durationArg < 0 ? 6 : Number(process.argv[durationArg + 1]);
assert(Number.isInteger(durationSeconds) && durationSeconds >= 3 && durationSeconds <= 60);

const viewerExe = resolve('target/debug/codedesk-viewer.exe');
const rendezvousExe = resolve('target/debug/codedesk-rendezvous.exe');
const outDir = resolve('docs/benchmarks/sprint3');
await mkdir(outDir, { recursive: true });
const tempDir = await mkdtemp(join(tmpdir(), 'codedesk-sprint3-'));
const deviceId = '649281735';
const otpFile = join(tempDir, 'otp.txt');
const keyFile = join(tempDir, 'device.key');
await writeFile(otpFile, 'SPRT3TST');

const active = [];

function spawnProc(exe, args, label) {
  let stderr = '';
  let registered = false;
  const child = spawn(exe, args, { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });
  child.stderr.setEncoding('utf8');
  let pending = '';
  child.stderr.on('data', chunk => {
    stderr = (stderr + chunk).slice(-4000);
    pending += chunk;
    let idx;
    while ((idx = pending.indexOf('\n')) >= 0) {
      const line = pending.slice(0, idx).trim();
      pending = pending.slice(idx + 1);
      if (line.startsWith('CODEDESK_P2P_EVENT=')) {
        try {
          const ev = JSON.parse(line.slice('CODEDESK_P2P_EVENT='.length));
          if (ev.event === 'registered') registered = true;
        } catch {}
      }
    }
    if (pending.length > 8192) pending = '';
  });
  const state = {
    child,
    label,
    exited: false,
    exitCode: null,
    isRegistered: () => registered,
    stderr: () => stderr,
  };
  state.done = new Promise((ok, fail) => {
    child.on('error', err => {
      state.exited = true;
      fail(err);
    });
    child.on('exit', code => {
      state.exited = true;
      state.exitCode = code;
      ok({ code, stderr });
    });
  });
  active.push(state);
  return state;
}

async function waitUntil(check, timeoutMs, label) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await check()) return;
    await delay(100);
  }
  throw new Error(`Timeout esperando: ${label}`);
}

function summarizeCase(name, host, viewer, relayRequested) {
  const vrun = viewer.pipeline_runs?.[0] ?? {};
  return {
    name,
    relay_requested: relayRequested,
    codec: host.negotiated_codec,
    resolution: `${viewer.frame_width}x${viewer.frame_height}`,
    configured_fps: viewer.configured_fps,
    requested_bitrate_kbps: viewer.requested_bitrate_kbps,
    path_kind: viewer.path?.path_kind ?? 'unknown',
    has_direct_path: Boolean(viewer.path?.has_direct_path),
    has_relay_path: Boolean(viewer.path?.has_relay_path),
    path_transitions: viewer.path?.path_transitions ?? 0,
    fps_encoded_mean: host.fps_encoded_mean ?? null,
    fps_received_mean: viewer.fps_received_mean ?? null,
    fps_decoded_mean: viewer.fps_decoded_mean ?? null,
    fps_submitted_mean: viewer.fps_submitted_mean ?? null,
    fps_submitted_window_last: viewer.fps_submitted_window_last ?? null,
    frame_interval_ms: viewer.frame_interval ?? null,
    control_rtt_ms: viewer.latency?.control_rtt ?? null,
    quic_rtt_ms: viewer.latency?.quic_rtt ?? null,
    host_input_to_encode_ms: host.input_to_encode ?? null,
    input_to_recv_ms: viewer.latency?.input_to_recv ?? null,
    input_to_present_ms: viewer.latency?.input_to_present ?? null,
    probes_sent: viewer.latency?.input_probes_sent ?? 0,
    probes_completed: viewer.latency?.input_probes_completed ?? 0,
    probes_timed_out: viewer.latency?.input_probes_timed_out ?? 0,
    visual_probes_verified: viewer.latency?.visual_probes_verified ?? 0,
    visual_probes_failed: viewer.latency?.visual_probes_failed ?? 0,
    host_encode_ms: host.encode ?? null,
    viewer_decode_ms: vrun.decode_and_pack ?? null,
    bytes_sent: host.net?.bytes_sent ?? 0,
    frames_dropped_backpressure: host.net?.frames_dropped_backpressure ?? 0,
    lost_packets: viewer.path?.lost_packets ?? 0,
    packet_loss_ratio: viewer.path?.packet_loss_ratio ?? null,
    zero_copy_gpu: Boolean(vrun.zero_copy_gpu),
    gpu_pattern_verified: viewer.gpu_pattern_verified ?? null,
    encoder_backend: host.encoder_backend ?? null,
    decoder_backend: vrun.decoder_backend ?? null,
  };
}

const scenarios = [
  { name: '640x360-h264-sw-direct', size: '640x360', codec: 'h264', bitrate: '4000', relay: false },
  { name: '1920x1080-h264-sw-direct', size: '1920x1080', codec: 'h264', bitrate: '8000', relay: false },
  { name: '1920x1080-h264-hw-direct', size: '1920x1080', codec: 'h264-hw', bitrate: '8000', relay: false },
];
if (includeRelay) {
  scenarios.push({
    name: '1920x1080-h264-hw-relay-enabled',
    size: '1920x1080',
    codec: 'h264-hw',
    bitrate: '8000',
    relay: true,
  });
}

let server;
try {
  const reservation = createServer();
  await new Promise((ok, fail) => {
    reservation.once('error', fail);
    reservation.listen(0, '127.0.0.1', ok);
  });
  const port = reservation.address().port;
  await new Promise(ok => reservation.close(ok));
  const rendezvousUrl = `http://127.0.0.1:${port}`;
  server = spawnProc(
    rendezvousExe,
    ['--bind', `127.0.0.1:${port}`, '--state', join(tempDir, 'ownership.sqlite')],
    'rendezvous',
  );
  await waitUntil(
    () => fetch(`${rendezvousUrl}/health`).then(r => r.ok).catch(() => false),
    10000,
    'rendezvous health',
  );

  const results = [];
  for (const s of scenarios) {
    const hostReportPath = join(outDir, `${s.name}-host.json`);
    const viewerReportPath = join(outDir, `${s.name}-viewer.json`);
    const hostArgs = [
      '--host',
      '--test-pattern',
      '--test-consent', 'accept',
      '--pattern-size', s.size,
      '--codec', s.codec,
      '--fps', '30',
      '--bitrate-kbps', s.bitrate,
      '--device-id', deviceId,
      '--rendezvous', rendezvousUrl,
      '--key-file', keyFile,
      '--otp-file', otpFile,
      '--duration-seconds', String(durationSeconds + 2),
      '--report', hostReportPath,
    ];
    if (s.relay) hostArgs.push('--relay');
    const host = spawnProc(viewerExe, hostArgs, `host:${s.name}`);
    await waitUntil(() => {
      assert(!host.exited, `Host salió antes de registrar (${s.name}): ${host.stderr()}`);
      return host.isRegistered();
    }, 25000, `host registro ${s.name}`);

    const viewerArgs = [
      '--connect-id', deviceId,
      '--rendezvous', rendezvousUrl,
      '--otp-file', otpFile,
      '--test-pattern',
      '--pattern-size', s.size,
      '--codec', s.codec,
      '--fps', '30',
      '--bitrate-kbps', s.bitrate,
      '--verify-render',
      '--measure-latency',
      '--probe-interval-ms', '250',
      '--duration-seconds', String(durationSeconds),
      '--report', viewerReportPath,
    ];
    if (s.relay) viewerArgs.push('--relay');
    const viewer = spawnProc(viewerExe, viewerArgs, `viewer:${s.name}`);
    const vExit = await Promise.race([
      viewer.done,
      delay(45000).then(() => { throw new Error(`Timeout en viewer (${s.name})`); }),
    ]);
    if (vExit.code !== 0) {
      if (!host.exited) host.child.kill();
      await host.done.catch(() => {});
      throw new Error(`Viewer falló en ${s.name} (code ${vExit.code}): ${vExit.stderr}`);
    }
    const hExit = await Promise.race([
      host.done,
      delay(15000).then(() => { throw new Error(`Timeout esperando cierre de host (${s.name})`); }),
    ]);
    assert.equal(hExit.code, 0, `Host falló en ${s.name}: ${hExit.stderr}`);

    const hostJson = JSON.parse(await readFile(hostReportPath, 'utf8'));
    const viewerJson = JSON.parse(await readFile(viewerReportPath, 'utf8'));
    assert(!hostJson.error && !viewerJson.error, `Error en ${s.name}: host=${hostJson.error} viewer=${viewerJson.error}`);
    assert(hostJson.auth_ok, `Auth falló en ${s.name}`);
    assert(viewerJson.gpu_pattern_verified, `Verificación GPU falló en ${s.name}`);
    assert(viewerJson.latency?.input_probes_completed > 0, `Sin sondas completadas en ${s.name}`);
    assert(viewerJson.latency?.visual_probes_verified > 0, `Sin verificación visual de sondas en ${s.name}`);
    assert.equal(viewerJson.latency?.visual_probes_failed ?? 0, 0, `Sondas visuales fallaron en ${s.name}`);
    assert(viewerJson.latency?.pongs_received > 0, `Sin ping/pong de control en ${s.name}`);
    results.push(summarizeCase(s.name, hostJson, viewerJson, s.relay));
  }

  const summary = {
    generated_at: new Date().toISOString(),
    duration_seconds: durationSeconds,
    include_relay: includeRelay,
    scope: 'Windows native processes on loopback with synthetic pattern; does NOT replace a two-PC cross-network session or optical photodiode input-to-photon measurement.',
    scenarios: results,
  };
  await writeFile(resolve('docs/benchmarks/sprint3-loopback.json'), `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify(summary, null, 2));
} finally {
  for (const p of active) if (!p.exited) p.child.kill();
  await Promise.allSettled(active.map(p => p.done));
  const target = resolve(tempDir);
  assert(target.startsWith(resolve(tmpdir()) + sep) && basename(target).startsWith('codedesk-sprint3-'));
  await rm(target, { recursive: true, force: true });
}
