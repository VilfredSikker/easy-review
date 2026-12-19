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
  r.put('src/keep.ts', "import { util } from './util';\nexport const keep = util;\n");
  const k = r.extract();
  assert.equal(k.change.base, 'HEAD');
  assert.deepEqual(named(k.change.deps), [['src/keep.ts', 'src/util.ts', 'import', 1]]);
  assert.equal(fileIndex(k, 'src/keep.ts') >= 0, true);
});

test('a base the repository does not know is a warning, not a change report', () => {
  r.git('checkout', '-q', '--', '.');
  const k = r.extract('--base', 'no-such-ref');
  assert.equal(k.change, null);
  assert.match(k.warnings.join('\n'), /no-such-ref/);
});
