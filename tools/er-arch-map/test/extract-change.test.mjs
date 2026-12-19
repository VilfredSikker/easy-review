import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { repo, fileIndex } from './fixture.mjs';

let r, j, head;
const rel = (k) => j.files[k][0];
const named = (d) => d.map((x) => [rel(x[0]), typeof x[1] === 'number' ? rel(x[1]) : x[1], x[2], x[4]]).sort((a, b) => (a.join() < b.join() ? -1 : 1));

before(() => {
  r = repo('er-arch-change-');
  r.put('src/util.ts', 'export const util = 1;\n');
  r.put('src/keep.ts', 'export const keep = 1;\n');
  r.put('src/mod.ts', "import { util } from './util';\nexport const m = util;\n");
  r.put('src/del.ts', "import { util } from './util';\nexport const d = util;\n");
  r.put('src/old.ts', 'export const old = 1;\n');
  r.put('src/mv.ts', 'export const mv = 1;\n');
  r.put('src/main.ts', "import { util } from './util';\nimport { old } from './old';\nimport { mv } from './mv';\nexport const main = util + old + mv;\n");
  r.commit('base');
  r.put('src/added.ts', "import { util } from './util';\nimport { keep } from './keep';\nexport const a = util + keep;\n");
  r.put('src/mod.ts', "import { keep } from './keep';\nexport const m = keep;\nexport const extra = 2;\n");
  fs.rmSync(path.join(r.dir, 'src/del.ts'));
  fs.rmSync(path.join(r.dir, 'src/old.ts'));
  r.git('mv', 'src/mv.ts', 'src/moved.ts');
  r.put('src/main.ts', "import { util } from './util';\nimport { mv } from './moved';\nexport const main = util + mv;\n");
  r.commit('head');
  head = r.git('rev-parse', 'HEAD~1');
  j = r.extract('--base', 'HEAD~1');
});
after(() => r?.cleanup());

test('the change records the base, its merge base, and every changed code file with its status and line counts', () => {
  assert.equal(j.change.base, 'HEAD~1');
  assert.equal(j.change.mergeBase, head);
  const files = j.change.files.map((f) => [f[1], f[2], f[3], f[4], f[5]]).sort((a, b) => (a[0] < b[0] ? -1 : 1));
  assert.deepEqual(files, [
    ['src/added.ts', 'A', 3, 0, null],
    ['src/del.ts', 'D', 0, 2, null],
    ['src/main.ts', 'M', 2, 3, null],
    ['src/mod.ts', 'M', 3, 2, null],
    ['src/moved.ts', 'R', 0, 0, 'src/mv.ts'],
    ['src/old.ts', 'D', 0, 1, null],
  ]);
});

test('a deleted file has no index in the head, and every other changed file points at its own row', () => {
  for (const f of j.change.files) {
    if (f[2] === 'D') assert.equal(f[0], -1, f[1]);
    else assert.equal(rel(f[0]), f[1]);
  }
});

test('an added file reports all its dependencies as added, and a changed file reports the difference', () => {
  const got = named(j.change.deps).filter((d) => d[0] === 'src/added.ts' || d[0] === 'src/mod.ts');
  assert.deepEqual(got, [
    ['src/added.ts', 'src/keep.ts', 'import', 1],
    ['src/added.ts', 'src/util.ts', 'import', 1],
    ['src/mod.ts', 'src/keep.ts', 'import', 1],
    ['src/mod.ts', 'src/util.ts', 'import', -1],
  ]);
});

test('a dependency whose count did not move is not reported', () => {
  assert.equal(named(j.change.deps).some((d) => d[0] === 'src/main.ts' && d[1] === 'src/util.ts'), false);
});

test('the symbols that moved are named with their delta', () => {
  const d = j.change.deps.find((x) => rel(x[0]) === 'src/mod.ts' && rel(x[1]) === 'src/keep.ts');
  assert.deepEqual(d[5], [['keep', 1]]);
});

test('a file that imports a deleted file loses that dependency in the report', () => {
  const gone = j.change.gone.filter((g) => g[0] === 'src/main.ts');
  assert.deepEqual(gone.map((g) => [g[1], g[2], g[4]]), [['src/old.ts', 'import', -1]]);
});

test('a deleted file reports the dependencies it took away', () => {
  assert.deepEqual(j.change.gone.filter((g) => g[0] === 'src/del.ts').map((g) => [g[1], g[2], g[4]]), [['src/util.ts', 'import', -1]]);
});

test('a dependency on a renamed file is neither added nor removed', () => {
  const touches = (d) => named(d).filter((x) => x[0] === 'src/main.ts' && /mv|moved/.test(x[1]));
  assert.deepEqual(touches(j.change.deps), []);
  assert.deepEqual((j.change.gone || []).filter((g) => g[0] === 'src/main.ts' && /mv|moved/.test(g[1])), []);
});

test('without --base, the uncommitted edits are reported against HEAD', () => {
  const p = repo('er-arch-dirty-');
  try {
    p.put('src/util.ts', 'export const util = 1;\n');
    p.put('src/keep.ts', 'export const keep = 1;\n');
    p.commit('base');
    p.put('src/keep.ts', "import { util } from './util';\nexport const keep = util;\n");
    const k = p.extract();
    assert.equal(k.change.base, 'HEAD');
    const n = (x) => k.files[x][0];
    assert.deepEqual(k.change.deps.map((d) => [n(d[0]), n(d[1]), d[2], d[4]]), [['src/keep.ts', 'src/util.ts', 'import', 1]]);
  } finally { p.cleanup(); }
});

test('a base the repository does not know is a warning, not a change report', () => {
  const p = repo('er-arch-nobase-');
  try {
    p.put('src/a.ts', 'export const a = 1;\n');
    p.commit('base');
    const k = p.extract('--base', 'no-such-ref');
    assert.equal(k.change, null);
    assert.match(k.warnings.join('\n'), /no-such-ref/);
  } finally { p.cleanup(); }
});

const rm = (p, rel) => fs.rmSync(path.join(p.dir, rel));
const without = (m) => { const c = structuredClone(m); delete c.change; delete c.repo.generatedAt; return c; };

test('the base scan leaves the head output as it would be without --base', () => {
  const p = repo('er-arch-leak-');
  try {
    p.put('package.json', '{"name":"app","dependencies":{"@supabase/supabase-js":"2"}}');
    p.put('src/live.ts', "export const live = () => 1;\n");
    p.put('src/old.ts', [
      "import { createClient } from '@supabase/supabase-js';",
      "import fs from 'node:fs';",
      "import { live } from './live';",
      'const s = createClient("", "");',
      "export const a = () => { fs.writeFileSync('x', 'y'); fetch('https://example.com'); return s.from('users').select() && live(); };",
      '',
    ].join('\n'));
    p.commit('base');
    rm(p, 'src/old.ts');
    p.commit('head');
    const plain = p.extract(), based = p.extract('--base', 'HEAD~1');
    assert.deepEqual(plain.externals, []);
    assert.deepEqual(without(based), without(plain));
    const targets = based.change.gone.map((g) => g[1]).sort();
    assert.deepEqual(targets, ['network', 'files on disk', 'Supabase', 'src/live.ts'].sort());
  } finally { p.cleanup(); }
});

test('a dependency dropped by a changed file on an outside system the head no longer has is named, not left as a dangling id', () => {
  const p = repo('er-arch-dropped-');
  try {
    p.put('src/a.ts', "import fs from 'node:fs';\nexport const a = () => fs.writeFileSync('x', 'y');\n");
    p.commit('base');
    p.put('src/a.ts', 'export const a = () => 1;\n');
    p.commit('head');
    const k = p.extract('--base', 'HEAD~1');
    assert.deepEqual(k.externals, []);
    assert.deepEqual(k.change.deps, []);
    assert.deepEqual(k.change.gone.map((g) => [g[0], g[1], g[4]]), [['src/a.ts', 'files on disk', -1]]);
  } finally { p.cleanup(); }
});

test('a dependency on a subprocess folded into "other processes" is remapped there too', () => {
  const p = repo('er-arch-foldgone-');
  try {
    p.put('Cargo.toml', '[workspace]\nmembers = ["c"]\n');
    p.put('c/Cargo.toml', '[package]\nname = "c"\nversion = "0.1.0"\n');
    const names = ['git', 'ls', 'cat', 'sh', 'tar', 'cp', 'mv', 'rm'];
    p.put('c/src/lib.rs', names.map((n, k) => Array.from({ length: k + 1 }, (_, m) => `pub fn ${n}_${m}() { std::process::Command::new("${n}").spawn().unwrap(); }`).join('\n')).join('\n') + '\n');
    p.put('tools/old.mjs', "import { spawn } from 'node:child_process';\nspawn('git', ['status']);\n");
    p.commit('base');
    rm(p, 'tools/old.mjs');
    p.commit('head');
    const k = p.extract('--base', 'HEAD~1');
    assert.equal(k.externals.find((x) => x.id === 'x-proc-other').note, 'Folded: git, ls');
    assert.deepEqual(k.change.gone.map((g) => [g[0], g[1]]), [['tools/old.mjs', 'x-proc-other']]);
  } finally { p.cleanup(); }
});
