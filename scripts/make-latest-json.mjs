// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

// Uso: node scripts/make-latest-json.mjs <tag> <carpeta-con-instalador-y-sig>
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const [tag, dir] = process.argv.slice(2);
if (!tag || !dir) throw new Error('Uso: node scripts/make-latest-json.mjs <tag> <dir>');
if (tag.includes('-')) throw new Error(`No se genera latest.json para pre-release (${tag})`);
const { version } = JSON.parse(await readFile('apps/desktop/src-tauri/tauri.conf.json', 'utf8'));
if (tag !== `v${version}`) throw new Error(`El tag ${tag} no coincide con la versión ${version}`);

const installer = (await readdir(dir)).find(name => name.endsWith(`_${version}_x64-setup.exe`));
if (!installer) throw new Error('No se encontró el instalador NSIS');
const signature = (await readFile(join(dir, `${installer}.sig`), 'utf8')).trim();
if (!signature) throw new Error('La firma .sig está vacía');

await writeFile(join(dir, 'latest.json'), JSON.stringify({
  version,
  notes: `Novedades: https://github.com/Naiker12/CodeDesk/releases/tag/${tag}`,
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature,
      url: `https://github.com/Naiker12/CodeDesk/releases/download/${tag}/${installer}`,
    },
  },
}, null, 2));
