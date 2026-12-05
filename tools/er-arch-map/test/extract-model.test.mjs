// er-arch-extract's checks of architecture.json.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
let dir, j;
const put = (rel, text) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); };
const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe' });

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-model-'));
  put('app/main.ts', "import { save } from '../store/save';\nsave();\n");
  put('app/update.ts', "import fs from 'node:fs';\nfs.writeFileSync('x', '');\n");
  put('store/save.ts', "import fs from 'node:fs';\nexport const save = () => fs.writeFileSync('y', '');\n");
  put('architecture.json', JSON.stringify({ layers: ['App', 'Store'], parts: [{ id: 'app', layer: 'App', paths: ['app/**'] }, { id: 'store', layer: 'Store', paths: ['store/**'] }],
    rules: { ports: { disk: 'store' }, exceptions: [
      { from: 'app', to: 'disk', kind: 'fs', path: 'app/update.ts', why: 'self-update' },
      { from: 'app', to: 'network', path: 'app/gone.ts', why: 'a file that was removed' },
      { from: 'app', to: 'nowhere', why: 'a typo' },
    ] } }));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

test('an exception may name an outside system as rules.ports does, and a path that matches no file is reported', () => {
  assert.deepEqual(j.warnings, ['rules.exceptions[1].path "app/gone.ts" matches no file.', 'rules.exceptions[2].to names "nowhere", which is not a part or group.']);
});

test('a file goes to the part with the most specific matching path, whatever the order the model lists them in', () => {
  const d2 = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-model-spec-'));
  try {
    const put2 = (rel, text) => { fs.mkdirSync(path.dirname(path.join(d2, rel)), { recursive: true }); fs.writeFileSync(path.join(d2, rel), text); };
    put2('lib/api/client.ts', "import type { T } from './types';\nexport const c = 1;\n");
    put2('lib/api/types.ts', 'export type T = number;\n');
    put2('lib/api/sub/deep.ts', 'export const d = 1;\n');
    // the broad part comes first; the exact file and the narrower folder must still win
    put2('architecture.json', JSON.stringify({ layers: ['Client', 'Foundation'], parts: [{ id: 'client', layer: 'Client', paths: ['lib/api/**'] }, { id: 'types', layer: 'Foundation', paths: ['lib/api/types.ts'] }, { id: 'sub', layer: 'Foundation', paths: ['lib/api/sub/**'] }] }));
    const g2 = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: d2, stdio: 'pipe' });
    g2('init', '-q'); g2('add', '.'); g2('commit', '-q', '-m', 'fixture');
    const out = path.join(d2, 'out.er-arch.json'); execFileSync(process.execPath, [script, d2, '-o', out], { stdio: 'pipe' });
    const k = JSON.parse(fs.readFileSync(out, 'utf8')), partOfFile = (rel) => k.files.find((f) => f[0] === rel)[1];
    assert.deepEqual(['lib/api/client.ts', 'lib/api/types.ts', 'lib/api/sub/deep.ts'].map(partOfFile), ['client', 'types', 'sub']);
  } finally { fs.rmSync(d2, { recursive: true, force: true }); }
});
