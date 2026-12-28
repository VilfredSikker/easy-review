import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { repo, fileIndex } from './fixture.mjs';

let r, j;
const at = (rel) => fileIndex(j, rel);
const rels = (list) => list.map((i) => j.files[i][0]).sort();

before(() => {
  r = repo('er-arch-signals-');
  r.put('package.json', JSON.stringify({
    name: 'app',
    dependencies: { '@supabase/supabase-js': '2' },
    scripts: { gen: 'node scripts/gen.mjs', serve: 'node scripts/serve.mjs' },
    knip: { entry: ['src/k/*.ts', '!src/k/skip.ts'] },
  }));
  r.put('scripts/gen.mjs', 'console.log(1);\n');
  r.put('scripts/serve.mjs', 'console.log(2);\n');
  r.put('src/db.ts', [
    "import { createClient } from '@supabase/supabase-js';",
    "const s = createClient('', '');",
    "export const a = () => s.from('users').select();",
    "export const b = () => s.from('orders').insert({});",
    "export const c = () => s.rpc('do_it');",
    "export const d = () => Buffer.from('x');",
    '',
  ].join('\n'));
  r.put('src/k/a.ts', 'export const a = 1;\n');
  r.put('src/k/skip.ts', 'export const s = 1;\n');
  r.put('src/loader.ts', "export const m = import.meta.glob('./plugins/*.ts');\nexport const p = 'src/target.ts';\nexport const q = 'src/missing.ts';\n");
  r.put('src/plugins/x.ts', 'export const x = 1;\n');
  r.put('src/plugins/y.ts', 'export const y = 1;\n');
  r.put('src/plugins/note.md', '# not code\n');
  r.put('src/target.ts', 'export const t = 1;\n');
  r.commit('fixture');
  j = r.extract();
});
after(() => r?.cleanup());

test('supabase table reads, writes and rpc calls are listed with their line and kind', () => {
  const db = at('src/db.ts');
  assert.deepEqual(j.tables, [[db, 'users', 'read', 3, 0], [db, 'orders', 'write', 4, 0], [db, 'do_it', 'call', 5, 0]]);
});

test('a name that only looks like a table read, such as Buffer.from, is skipped', () => {
  assert.equal(j.tables.some((t) => t[1] === 'x'), false);
});

test('every table call is also a network edge to Supabase, carrying the name', () => {
  const svc = j.externals.find((x) => x.name === 'Supabase');
  const e = j.edges.find((x) => x[0] === at('src/db.ts') && x[1] === svc.id);
  assert.equal(e[2], 'net');
  assert.deepEqual(e[5].map((s) => s[0]).sort(), ['@supabase/supabase-js', 'do_it', 'orders', 'users']);
});

test('no tables are listed when nothing depends on supabase-js', () => {
  const p = repo('er-arch-notables-');
  try {
    p.put('package.json', '{"name":"plain"}');
    p.put('src/db.ts', "export const a = (s) => s.from('users').select();\n");
    p.commit('x');
    assert.deepEqual(p.extract().tables, []);
  } finally { p.cleanup(); }
});

test('a string naming a code file is a path reference, and the file it names is an entry point', () => {
  assert.deepEqual(j.pathRefs, [[at('src/loader.ts'), at('src/target.ts'), 2]]);
  assert.equal(j.entries.includes(at('src/target.ts')), true);
});

test('a path string that names no file in the repository is not a reference', () => {
  assert.equal(j.pathRefs.some((p) => p[2] === 3), false);
});

test('a script that package.json runs is an entry point', () => {
  const entries = rels(j.entries);
  assert.equal(entries.includes('scripts/gen.mjs'), true);
  assert.equal(entries.includes('scripts/serve.mjs'), true);
});

test("knip's entry globs make entry points, and a negated glob takes one back out", () => {
  const entries = rels(j.entries);
  assert.equal(entries.includes('src/k/a.ts'), true);
  assert.equal(entries.includes('src/k/skip.ts'), false);
});

test('import.meta.glob becomes one import edge per matching code file', () => {
  const from = at('src/loader.ts');
  const hits = j.edges.filter((e) => e[0] === from && e[2] === 'import').map((e) => [j.files[e[1]][0], e[5]]).sort();
  assert.deepEqual(hits, [['src/plugins/x.ts', [['import.meta.glob', 1]]], ['src/plugins/y.ts', [['import.meta.glob', 1]]]]);
});
