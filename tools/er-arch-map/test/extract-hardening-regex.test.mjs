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

test('a long line of unclosed regex starts is scanned in linear time', () => {
  const d2 = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-rx-long-'));
  try {
    fs.mkdirSync(path.join(d2, 'src'));
    fs.writeFileSync(path.join(d2, 'package.json'), JSON.stringify({ name: 'long' }));
    fs.writeFileSync(path.join(d2, 'src', 'a.ts'), 'export const a = 1;\n');
    fs.writeFileSync(path.join(d2, 'src', 'main.ts'), 'x=' + '(/['.repeat(150000) + "\nimport { a } from './a';\n");
    execFileSync('git', ['init', '-q'], { cwd: d2 });
    const out = path.join(d2, 'out.er-arch.json'), t = Date.now();
    execFileSync(process.execPath, [script, d2, '-o', out], { stdio: 'pipe', timeout: 20000, killSignal: 'SIGKILL' });
    assert.ok(Date.now() - t < 20000);
    const k = JSON.parse(fs.readFileSync(out, 'utf8')), ix = (r) => k.files.findIndex((f) => f[0] === r);
    assert.ok(k.edges.some((e) => e[0] === ix('src/main.ts') && e[1] === ix('src/a.ts')));
  } finally { fs.rmSync(d2, { recursive: true, force: true }); }
});

const runRepo = (files, timeout) => {
  const d2 = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-rx-memo-'));
  try {
    fs.writeFileSync(path.join(d2, 'package.json'), JSON.stringify({ name: 'memo' }));
    for (const [rel, text] of Object.entries(files)) { fs.mkdirSync(path.dirname(path.join(d2, rel)), { recursive: true }); fs.writeFileSync(path.join(d2, rel), text); }
    execFileSync('git', ['init', '-q'], { cwd: d2 });
    const out = path.join(d2, 'out.er-arch.json'), t = Date.now();
    execFileSync(process.execPath, [script, d2, '-o', out], { stdio: 'pipe', timeout, killSignal: 'SIGKILL' });
    return [JSON.parse(fs.readFileSync(out, 'utf8')), Date.now() - t];
  } finally { fs.rmSync(d2, { recursive: true, force: true }); }
};
test('a regex start inside an earlier failed scan is still found', () => {
  const [k] = runRepo({
    'src/a.ts': 'export const a = 1;\n', 'src/b.ts': 'export const b = 1;\n',
    'src/main.ts': 'let i = 0;\nconst q = i++ / 2, r = [/x\\/*/, 1,\n  2];\nimport { a } from "./a";\n/* note */\nimport { b } from "./b";\n',
  }, 20000);
  const ix = (r) => k.files.findIndex((f) => f[0] === r), has = (to) => k.edges.some((e) => e[0] === ix('src/main.ts') && e[1] === ix(to));
  assert.ok(has('src/a.ts')); assert.ok(has('src/b.ts'));
});
test('identical files with a failed regex scan stay fast', () => {
  const body = 'x=(/[\n' + 'a = b / c / d / e;\n'.repeat(40000);
  const [, ms] = runRepo({ 'src/one.ts': body, 'src/two.ts': body, 'src/three.ts': body, 'src/four.ts': body }, 30000);
  assert.ok(ms < 8000, ms + 'ms');
});
