// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

// Reuse the browser preview when desktop development starts in the same workspace.
let response;
try { response = await fetch('http://127.0.0.1:5173/', { signal: AbortSignal.timeout(3000) }); }
catch (error) {
  if (error.name === 'TimeoutError') throw new Error('El puerto 5173 no responde. Revisa el servidor local antes de iniciar Tauri.');
  if (error.cause?.code !== 'ECONNREFUSED') throw error;
}
if (response) {
  if (!response.ok || !(await response.text()).includes('<title>CodeDesk')) {
    throw new Error('El puerto 5173 está ocupado por otra aplicación.');
  }
  console.log('CodeDesk: reutilizando la vista previa en http://127.0.0.1:5173/');
} else {
  const require = createRequire(import.meta.url);
  const vite = join(dirname(require.resolve('vite/package.json')), 'bin/vite.js');
  const child = spawn(process.execPath, [vite, '--host', '127.0.0.1'], {
    cwd: fileURLToPath(new URL('../', import.meta.url)), stdio: 'inherit', windowsHide: true,
  });
  child.on('error', error => { console.error(error); process.exitCode = 1; });
  child.on('exit', code => { process.exitCode = code ?? 1; });
  for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => child.kill());
}
