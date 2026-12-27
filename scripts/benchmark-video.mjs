// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawn } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

// Run one configuration at a time; do not compete for GPU/CPU during measurements.
const executable = resolve('target/debug/codedesk-viewer.exe');
const directory = resolve('docs/benchmarks');
await mkdir(directory, { recursive: true });
const results = [];
for (const size of ['640x360', '1920x1080']) {
  for (const codec of ['raw', 'h264']) {
    const report = resolve(directory, `${size}-${codec}.json`);
    const args = ['--test-pattern', '--pattern-size', size, '--codec', codec, '--fps', '30', '--duration-seconds', '5', '--verify-render', '--report', report];
    await new Promise((done, reject) => {
      const child = spawn(executable, args, { windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'] });
      let error = ''; child.stderr.on('data', data => { error = (error + data.toString()).slice(-4000); });
      const timer = setTimeout(() => { child.kill(); reject(new Error(`Timeout: ${size} ${codec}`)); }, 60000);
      child.on('error', e => { clearTimeout(timer); reject(e); });
      child.on('exit', code => { clearTimeout(timer); if (code === 0) done(); else reject(new Error(`Exit ${code}: ${error}`)); });
    });
    const data = JSON.parse(await readFile(report, 'utf8'));
    if (data.error || !data.gpu_pattern_verified || data.frames_submitted < 1) throw new Error(`Invalid report: ${report}`);
    const run = data.pipeline_runs[0];
    if (codec === 'h264' && (!run.encoded_packets || !run.decoded_frames)) throw new Error('Codec did not process video');
    const summary = { size, codec, seconds: data.capture_active_seconds, frames: data.frames_submitted,
      fps: data.frames_submitted / data.capture_active_seconds, mean_ms: data.mean_callback_to_submit_ms,
      p95_ms: data.callback_to_submit.p95_ms, gpu_upload_bytes: data.gpu_upload_bytes,
      encode_ms: run.encode.mean_ms, conversion_ms: (run.input_color_conversion ?? run.rgba_to_i420).mean_ms,
      encoded_bytes: run.encoded_bytes, verified: data.gpu_pattern_verified };
    results.push(summary); console.log(JSON.stringify(summary));
  }
}
await writeFile(resolve(directory, 'summary.json'), JSON.stringify({ note: 'Single debug-build runs, simple synthetic pattern. Not a general codec compression or latency benchmark.', results }, null, 2));
