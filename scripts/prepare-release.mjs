// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFile, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

const TARGET_TRIPLE = 'x86_64-pc-windows-msvc';
const root = resolve('.');
const releaseDir = resolve(root, 'target/release');
const binariesDir = resolve(root, 'apps/desktop/src-tauri/binaries');
const outDir = resolve(root, 'dist-release');

function run(cmd, args, cwd = root) {
  const res = spawnSync(cmd, args, {
    cwd,
    stdio: 'inherit',
    shell: process.platform === 'win32' && cmd === 'npm',
  });
  if (res.status !== 0) {
    throw new Error(`Fallo ejecutando ${cmd} ${args.join(' ')} (exit ${res.status})`);
  }
}

async function sha256(filePath) {
  const data = await readFile(filePath);
  return createHash('sha256').update(data).digest('hex');
}

const pkg = JSON.parse(await readFile(resolve(root, 'package.json'), 'utf8'));
const version = pkg.version;

console.log(`Preparando release CodeDesk v${version} (${TARGET_TRIPLE})...`);

// 1. Build native release binaries with LTO + strip.
run('cargo', ['build', '--release', '-p', 'codedesk-viewer', '-p', 'codedesk-rendezvous']);

// 2. Stage codedesk-viewer as Tauri externalBin sidecar.
await mkdir(binariesDir, { recursive: true });
const viewerSrc = resolve(releaseDir, 'codedesk-viewer.exe');
const viewerSidecar = resolve(binariesDir, `codedesk-viewer-${TARGET_TRIPLE}.exe`);
await copyFile(viewerSrc, viewerSidecar);

// 3. Build Tauri installers (NSIS .exe + .msi) bundling codedesk-viewer.exe alongside codedesk-desktop.exe.
run('npm', [
  'run',
  'tauri',
  '-w',
  '@codedesk/desktop',
  '--',
  'build',
  '--config',
  'src-tauri/tauri.release.conf.json',
]);

// 4. Collect portable & standalone artifacts and generate SHA256SUMS.txt.
await rm(outDir, { recursive: true, force: true });
await mkdir(outDir, { recursive: true });

const portableDir = resolve(outDir, `CodeDesk-v${version}-portable-windows-x64`);
await mkdir(portableDir, { recursive: true });
await copyFile(resolve(releaseDir, 'codedesk-desktop.exe'), resolve(portableDir, 'codedesk-desktop.exe'));
await copyFile(viewerSrc, resolve(portableDir, 'codedesk-viewer.exe'));
await copyFile(resolve(releaseDir, 'codedesk-rendezvous.exe'), resolve(outDir, `codedesk-rendezvous-v${version}-${TARGET_TRIPLE}.exe`));
await copyFile(resolve(root, 'LICENSE'), resolve(portableDir, 'LICENSE'));
await copyFile(resolve(root, 'NOTICE'), resolve(portableDir, 'NOTICE'));

const portableZip = resolve(outDir, `CodeDesk-v${version}-portable-windows-x64.zip`);
run('powershell', [
  '-NoProfile',
  '-Command',
  `Compress-Archive -Path '${portableDir}\\*' -DestinationPath '${portableZip}' -Force`,
]);

const collected = [
  portableZip,
  resolve(outDir, `codedesk-rendezvous-v${version}-${TARGET_TRIPLE}.exe`),
];
for (const [sub, ext] of [
  ['bundle/nsis', '.exe'],
  ['bundle/msi', '.msi'],
]) {
  const dir = resolve(releaseDir, sub);
  const files = await readdir(dir).catch(() => []);
  for (const name of files.filter(n => n.toLowerCase().endsWith(ext))) {
    const dest = resolve(outDir, name);
    await copyFile(resolve(dir, name), dest);
    collected.push(dest);
  }
}

const checksums = [];
for (const entry of collected) {
  const hash = await sha256(entry);
  checksums.push(`${hash}  ${entry.split(/[\\/]/).pop()}`);
}
await writeFile(resolve(outDir, 'SHA256SUMS.txt'), `${checksums.join('\n')}\n`, 'utf8');
console.log(`Release lista en ${outDir}`);
