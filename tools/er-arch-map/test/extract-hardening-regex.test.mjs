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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-rx-lit-'));
  put('package.json', JSON.stringify({ name: 'app' }));
  for (const n of ['a', 'b', 'c', 'd', 'e', 'f', 'g']) put(`src/${n}.ts`, `export const ${n} = 1;\n`);
  put('src/main.ts', [
    'const trim = (s: string) => s.replace(/\\/*$/, "");',
    "import { a } from './a';",
    'const tick = /`/g;',
    "import { b } from './b';",
    'function f(x) { return /[/*]+/.test(x); }',
    "import { c } from './c';",
    'const half = 10 / 2 / 1;',
    "import { d } from './d';",
    'const r = (x) => x.split(/\\//);',
    "import { e } from './e';",
    '/* real comment',
    "import { g } from './g';",
    '*/',
    "import { f as ff } from './f';",
    'console.log(trim, tick, f, half, r, a, b, c, d, e, ff);',
    '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe', timeout: 60000 });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
const has = (from, to) => j.edges.some((e) => e[0] === idx(from) && e[1] === idx(to) && e[2] === 'import');

test('imports after regex literals that contain /* or a backtick are still found', () => {
  for (const n of ['a', 'b', 'c', 'd', 'e', 'f']) assert.ok(has('src/main.ts', `src/${n}.ts`), n);
});
test('a real block comment still hides what it holds', () => {
  assert.ok(!has('src/main.ts', 'src/g.ts'));
});
