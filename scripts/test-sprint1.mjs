// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

// Windows native regression: synthetic pixels, local rendezvous, no monitor/audio/input capture.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { mkdtemp, readFile, writeFile, rm, mkdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve, join, sep, basename } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const waitIndex = process.argv.indexOf('--wait-seconds');
const waitSeconds = waitIndex < 0 ? 610 : Number(process.argv[waitIndex + 1]);
assert(Number.isInteger(waitSeconds) && waitSeconds >= 1 && waitSeconds <= 3600);
assert.equal(process.platform, 'win32', 'This regression uses the native Windows viewer and DPAPI vault.');
const directory = await mkdtemp(join(tmpdir(), 'codedesk-sprint1-'));
const processes = [];
const viewer = resolve('target/debug/codedesk-viewer.exe');
const id = '581392746';
const otpFile = join(directory, 'otp.txt');
const badOtpFile = join(directory, 'wrong-otp.txt');
const keyFile = join(directory, 'device.key');
await writeFile(otpFile, 'SHARED23');
await writeFile(badOtpFile, 'WRNG9999');

function run(exe, args) {
  const child = spawn(exe, args, { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });
  const state = { child, exitCode: null, exited: false, registered: 0, connected: false,
    consentRequests: 0, consentRejected: 0, error: null };
  let pending = '';
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', data => {
    pending += data;
    let newline;
    while ((newline = pending.indexOf('\n')) >= 0) {
      const line = pending.slice(0, newline).trim();
      pending = pending.slice(newline + 1);
      if (line.startsWith('CODEDESK_P2P_EVENT=')) {
        const event = JSON.parse(line.slice('CODEDESK_P2P_EVENT='.length));
        if (event.event === 'registered') state.registered++;
        if (event.event === 'connected') state.connected = true;
        if (event.event === 'consent-pending') state.consentRequests++;
        if (event.event === 'consent-rejected') state.consentRejected++;
      }
    }
    // No tickets, passwords or unbounded stderr are saved to the report.
    if (pending.length > 8192) pending = '';
  });
  state.done = new Promise(resolveDone => {
    child.on('error', error => { state.error = error.message; state.exited = true; resolveDone(state); });
    child.on('exit', code => { state.exitCode = code; state.exited = true; resolveDone(state); });
  });
  processes.push(state);
  return state;
}

async function waitUntil(check, timeoutMs, label) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await check()) return;
    await delay(100);
  }
  throw new Error(`Timeout: ${label}`);
}

async function finish(state, expectedSuccess) {
  await waitUntil(() => state.exited, 45000, 'native process exit');
  assert.equal(state.error, null, state.error ?? 'spawn');
  if (expectedSuccess) assert.equal(state.exitCode, 0);
  else assert.notEqual(state.exitCode, 0);
}

try {
  const reservation = createServer();
  await new Promise((ok, fail) => { reservation.once('error', fail); reservation.listen(0, '127.0.0.1', ok); });
  const port = reservation.address().port;
  await new Promise(ok => reservation.close(ok));
  const url = `http://127.0.0.1:${port}`;
  const server = run(resolve('target/debug/codedesk-rendezvous.exe'), ['--bind', `127.0.0.1:${port}`, '--state', join(directory, 'ownership.sqlite')]);
  await waitUntil(async () => {
    if (server.exited) throw new Error('Rendezvous failed to start');
    return fetch(`${url}/health`).then(r => r.ok).catch(() => false);
  }, 10000, 'rendezvous health');

  const hostArgs = ['--host', '--test-pattern', '--test-consent', 'accept', '--codec', 'h264', '--fps', '10',
    '--device-id', id, '--rendezvous', url, '--key-file', keyFile, '--otp-file', otpFile,
    '--duration-seconds', '3']; // Video duration MUST NOT limit the preceding idle wait.
  let host = run(viewer, hostArgs);
  await waitUntil(() => { assert(!host.exited, 'Host exited during startup'); return host.registered > 0; }, 20000, 'host registration');
  const began = Date.now();
  while (Date.now() - began < waitSeconds * 1000) {
    assert(!host.exited, 'Host stopped while waiting for a viewer');
    const response = await fetch(`${url}/v1/lookup/${id}`);
    assert.equal(response.status, 200, 'Host presence expired');
    await delay(Math.min(10000, Math.max(1, waitSeconds * 1000 - (Date.now() - began))));
    console.log(`Sprint 1: host disponible ${Math.floor((Date.now() - began) / 1000)} s`);
  }
  const idleSeconds = (Date.now() - began) / 1000;
  const acknowledgements = host.registered;
  if (waitSeconds >= 600) assert(acknowledgements >= 10, 'Presence was not renewed throughout the wait');

  const connectArgs = ['--connect-id', id, '--rendezvous', url, '--codec', 'h264',
    '--test-pattern', '--duration-seconds', '1'];
  const wrong = run(viewer, [...connectArgs, '--otp-file', badOtpFile]);
  await finish(wrong, false);
  await delay(300);
  assert(!host.exited, 'A wrong OTP terminated the host');
  assert.equal((await fetch(`${url}/v1/lookup/${id}`)).status, 200);

  // A correct OTP must still be denied when local consent is rejected.
  host.child.kill();
  await host.done;
  const rejectArgs = [...hostArgs];
  rejectArgs[rejectArgs.indexOf('--test-consent') + 1] = 'reject';
  host = run(viewer, rejectArgs);
  await waitUntil(() => { assert(!host.exited); return host.registered > 0; }, 20000, 'rejecting host registration');
  const rejected = run(viewer, [...connectArgs, '--otp-file', otpFile]);
  await finish(rejected, false);
  await waitUntil(() => host.consentRejected > 0, 2000, 'consent rejection');
  assert(host.consentRequests > 0 && !host.connected && !host.exited,
    'Correct OTP bypassed consent or rejection closed the host');

  // Abrupt stop deliberately leaves the old registration live. Reuse must work immediately.
  host.child.kill();
  await host.done;
  const restartedAt = Date.now();
  host = run(viewer, [...hostArgs, '--report', join(directory, 'host.json')]);
  await waitUntil(() => { assert(!host.exited, 'Host could not reclaim its live ID'); return host.registered > 0; }, 20000, 'immediate restart');
  const restartSeconds = (Date.now() - restartedAt) / 1000;
  const good = run(viewer, [...connectArgs, '--otp-file', otpFile, '--verify-render', '--report', join(directory, 'viewer.json')]);
  await finish(good, true);
  await finish(host, true);
  const hostReport = JSON.parse(await readFile(join(directory, 'host.json'), 'utf8'));
  const viewerReport = JSON.parse(await readFile(join(directory, 'viewer.json'), 'utf8'));
  assert(hostReport.auth_ok && host.connected, 'Correct OTP did not authenticate after restart');
  assert(viewerReport.gpu_pattern_verified, 'Synthetic video did not render correctly');
  const report = { idle_seconds: idleSeconds, ten_minute_wait_verified: idleSeconds >= 600,
    registration_acknowledgements: acknowledgements, wrong_otp_keeps_host_alive: true,
    immediate_restart_same_id: true, restart_seconds: restartSeconds,
    correct_otp_authenticates: true, synthetic_video_verified: true,
    correct_otp_without_consent_denied: true, rejection_keeps_host_alive: true,
    scope: 'Windows native processes on loopback; no physical two-PC session or monitor/audio capture' };
  await mkdir(resolve('docs/benchmarks'), { recursive: true });
  await writeFile(resolve(`docs/benchmarks/${waitSeconds >= 600 ? 'sprint1' : 'sprint2-smoke'}.json`), `${JSON.stringify(report, null, 2)}\n`);
  console.log(JSON.stringify(report, null, 2));
} finally {
  for (const state of processes) if (!state.exited) state.child.kill();
  await Promise.all(processes.map(p => p.done));
  const target = resolve(directory);
  assert(target.startsWith(resolve(tmpdir()) + sep) && basename(target).startsWith('codedesk-sprint1-'));
  await rm(target, { recursive: true, force: true });
}
