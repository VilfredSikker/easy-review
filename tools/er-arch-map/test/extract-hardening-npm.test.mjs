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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-npm-'));
  put('package.json', JSON.stringify({ name: 'mono', private: true, workspaces: ['packages/*', 'apps/*'] }));
  put('packages/ui/package.json', JSON.stringify({ name: '@x/ui', main: 'dist/index.js' }));
  put('packages/ui/src/index.ts', 'export const Button = 1;\n');
  put('packages/ui/src/utils.ts', 'export const u = 1;\n');
  put('packages/kit/package.json', JSON.stringify({ name: '@x/kit', exports: { '.': { types: './dist/index.d.ts', import: './dist/index.mjs', default: './dist/index.cjs' }, './forms': { import: './build/forms/index.js' }, './icons/*': './dist/icons/*.js' } }));
  put('packages/kit/src/index.ts', 'export const k = 1;\n');
  put('packages/kit/src/forms/index.ts', 'export const f = 1;\n');
  put('packages/kit/src/icons/star.tsx', 'export const star = 1;\n');
  put('packages/plain/package.json', JSON.stringify({ name: '@x/plain' }));
  put('packages/plain/index.ts', 'export const p = 1;\n');
  put('packages/cond/package.json', JSON.stringify({ name: '@x/cond', exports: { import: './dist/main.mjs', require: './dist/main.cjs' } }));
  put('packages/cond/src/main.ts', 'export const c = 1;\n');
  put('packages/lib/package.json', JSON.stringify({ name: '@x/lib', main: 'index.js', exports: { '.': { types: './index.d.ts', default: './index.js' } } }));
  put('packages/lib/index.js', 'export const l = 1;\n');
  put('packages/lib/index.d.ts', 'export declare const l: number;\n');
  put('packages/typed/package.json', JSON.stringify({ name: '@x/typed', exports: { '.': { types: './dist/index.d.ts' } } }));
  put('packages/typed/src/index.ts', 'export const t = 1;\n');
  put('packages/pat/package.json', JSON.stringify({ name: '@x/pat', exports: { './*': './src/*.ts', './deep/*': './src/deep/special/*.ts', './internal/*': null, './blocked': null } }));
  put('packages/pat/src/deep/a.ts', 'export const wrong = 1;\n');
  put('packages/pat/src/deep/special/a.ts', 'export const right = 1;\n');
  put('packages/pat/src/internal/x.ts', 'export const hidden = 1;\n');
  put('packages/pat/blocked.ts', 'export const blocked = 1;\n');
  put('apps/web/package.json', JSON.stringify({ name: 'web' }));
  put('apps/web/src/main.ts', [
    "import { Button } from '@x/ui';",
    "import { nope } from '@x/ui/missing';",
    "import { k } from '@x/kit';",
    "import { f } from '@x/kit/forms';",
    "import { star } from '@x/kit/icons/star';",
    "import { c } from '@x/cond';",
    "import { p } from '@x/plain';",
    "import { gone } from '@x/plain/gone';",
    "import { l } from '@x/lib';",
    "import { t } from '@x/typed';",
    "import { right } from '@x/pat/deep/a';",
    "import { hidden } from '@x/pat/internal/x';",
    "import { blocked } from '@x/pat/blocked';",
    'console.log(Button, nope, k, f, star, c, p, gone, l, t, right, hidden, blocked);',
    '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe', timeout: 60000 });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
const syms = (from, to) => j.edges.filter((e) => e[0] === idx(from) && e[1] === idx(to) && e[2] === 'import').flatMap((e) => e[5].map((s) => s[0])).sort();
const M = 'apps/web/src/main.ts';

test('a package whose main points at build output resolves to its src entry', () => {
  assert.deepEqual(syms(M, 'packages/ui/src/index.ts'), ['Button']);
});
test('an unresolved subpath does not fall back to the package index', () => {
  assert.ok(!syms(M, 'packages/ui/src/index.ts').includes('nope'));
  assert.ok(!syms(M, 'packages/ui/src/utils.ts').includes('nope'));
  assert.deepEqual(syms(M, 'packages/plain/index.ts'), ['p']);
});
test('condition values in exports resolve the root and subpaths to src', () => {
  assert.deepEqual(syms(M, 'packages/kit/src/index.ts'), ['k']);
  assert.deepEqual(syms(M, 'packages/kit/src/forms/index.ts'), ['f']);
  assert.deepEqual(syms(M, 'packages/kit/src/icons/star.tsx'), ['star']);
});
test('a bare condition object in exports is the root entry', () => {
  assert.deepEqual(syms(M, 'packages/cond/src/main.ts'), ['c']);
});
test('a types condition does not win over the runtime entry', () => {
  assert.deepEqual(syms(M, 'packages/lib/index.js'), ['l']);
  assert.deepEqual(syms(M, 'packages/lib/index.d.ts'), []);
});
test('a types-only export still maps build output to src', () => {
  assert.deepEqual(syms(M, 'packages/typed/src/index.ts'), ['t']);
});
test('the most specific * pattern wins', () => {
  assert.deepEqual(syms(M, 'packages/pat/src/deep/special/a.ts'), ['right']);
  assert.deepEqual(syms(M, 'packages/pat/src/deep/a.ts'), []);
});
test('a null export blocks the subpath', () => {
  assert.deepEqual(syms(M, 'packages/pat/src/internal/x.ts'), []);
  assert.deepEqual(syms(M, 'packages/pat/blocked.ts'), []);
});
