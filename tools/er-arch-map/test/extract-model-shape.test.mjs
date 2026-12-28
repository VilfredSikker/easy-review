import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { repo, script, fileIndex } from './fixture.mjs';

const made = [];
after(() => made.forEach((r) => r.cleanup()));
const withModel = (model, files) => {
  const r = repo('er-arch-shape-'); made.push(r);
  r.put('architecture.json', typeof model === 'string' ? model : JSON.stringify(model));
  for (const [rel, text] of Object.entries(files)) r.put(rel, text);
  r.commit('fixture');
  return r;
};
const partOf = (j, rel) => j.files[fileIndex(j, rel)][1];

test('a malformed architecture.json is reported, not a crash', () => {
  const r = withModel({
    parts: [null, 5, { name: 3 }, { id: 'app', paths: 'src/**' }, { id: 'list', paths: ['lib/**', 7] }],
    groups: 'none', layers: 'one', nonFunctional: { test: 'src/t/**', dev: [null] },
    rules: { allowed: { app: 'list' }, independent: 'app', exceptions: [null, { from: 'app', to: 'list', path: 9 }], ports: [] },
    flows: [null, { name: 'f', steps: 'app' }, { name: 'g', steps: [null, ['app', 'list']] }], decisions: 'x',
  }, { 'src/a.ts': 'export const a = 1;\n', 'src/t/b.ts': 'export const b = 1;\n', 'lib/c.ts': 'export const c = 1;\n' });
  const j = r.extract();
  assert.equal(partOf(j, 'src/a.ts'), 'app');
  assert.equal(partOf(j, 'lib/c.ts'), 'list');
  assert.equal(j.files[fileIndex(j, 'src/t/b.ts')][4], 'test');
  assert.ok(j.warnings.some((w) => /architecture\.json/.test(w) && /parts\[0\]/.test(w)), j.warnings.join('\n'));
  assert.deepEqual(j.model.groups, []);
  assert.deepEqual(j.model.flows, [{ name: 'g', steps: [['app', 'list']] }]);
});

test('an architecture.json that is not an object stops with a message, not a stack trace', () => {
  const r = withModel('[1, 2]', { 'a.ts': 'export const a = 1;\n' });
  let err = null;
  try { execFileSync(process.execPath, [script, r.dir, '-o', path.join(r.dir, 'x.er-arch.json')], { stdio: 'pipe' }); } catch (e) { err = String(e.stderr); }
  assert.ok(err, 'the run fails');
  assert.match(err, /architecture\.json/);
  assert.doesNotMatch(err, /TypeError|at file:/);
});

test('an exact path with brackets beats a broader glob listed first', () => {
  const j = withModel({ parts: [{ id: 'items', paths: ['src/routes/items/**'] }, { id: 'item', paths: ['src/routes/items/[id]/+page.svelte'] }] }, {
    'src/routes/items/+page.svelte': '<p>list</p>\n', 'src/routes/items/[id]/+page.svelte': '<p>one</p>\n',
  }).extract();
  assert.equal(partOf(j, 'src/routes/items/[id]/+page.svelte'), 'item');
  assert.equal(partOf(j, 'src/routes/items/+page.svelte'), 'items');
});

test('declared parts expand braces and read globs', () => {
  const j = withModel({ parts: [{ id: 'ui', paths: ['src/{a,b}/**'] }, { id: 'core', globs: ['src/c/**'] }] }, {
    'src/a/x.ts': 'export const x = 1;\n', 'src/b/y.ts': 'export const y = 1;\n', 'src/c/z.ts': 'export const z = 1;\n',
  }).extract();
  assert.deepEqual(['src/a/x.ts', 'src/b/y.ts', 'src/c/z.ts'].map((f) => partOf(j, f)), ['ui', 'ui', 'core']);
  assert.deepEqual(j.parts.find((p) => p.id === 'core').paths, ['src/c/**']);
  assert.deepEqual(j.warnings, []);
});

test('a folder named files and the loose files beside it get different inferred parts', () => {
  const r = repo('er-arch-shape-ids-'); made.push(r);
  r.put('src/files/a.ts', 'export const a = 1;\n' + 'export const pad = 1;\n'.repeat(20));
  r.put('src/files/b.ts', 'export const b = 1;\n');
  r.put('src/loose.ts', 'export const l = 1;\n' + 'export const pad = 1;\n'.repeat(20));
  r.put('src/other/c.ts', 'export const c = 1;\n' + 'export const pad = 1;\n'.repeat(20));
  r.commit('fixture');
  const j = r.extract();
  const a = partOf(j, 'src/files/a.ts'), l = partOf(j, 'src/loose.ts');
  assert.notEqual(a, l);
  assert.equal(new Set(j.parts.map((p) => p.id)).size, j.parts.length);
  const draft = JSON.parse(fs.readFileSync(path.join(r.outDir, 'out.architecture.draft.json'), 'utf8'));
  assert.equal(new Set(draft.parts.map((p) => p.id)).size, draft.parts.length);
});

test('a __proto__ key in architecture.json is skipped with a warning, not merged', () => {
  const r = withModel('{"parts":[{"id":"app","paths":["src/**"]}],"rules":{"allowed":{"__proto__":["app"],"app":["app"]},"ports":{"__proto__":"app"},"exceptions":[{"__proto__":{"from":5}},{"from":"app","to":"app","why":"ok","kind":"x","__proto__":{"to":3}}]},"flows":[{"name":"f","__proto__":{"steps":5},"steps":[["app","app","does",7]]}]}', { 'src/a.ts': 'export const a = 1;\n' });
  const j = r.extract();
  assert.equal(partOf(j, 'src/a.ts'), 'app');
  assert.deepEqual(Object.keys(j.model.rules.allowed), ['app']);
  assert.deepEqual(j.model.rules.ports, {});
  assert.deepEqual(j.model.rules.exceptions, [{}, { from: 'app', to: 'app', why: 'ok', kind: 'x' }]);
  assert.deepEqual(j.model.flows, [{ name: 'f', steps: [['app', 'app', 'does', '']] }]);
  assert.ok(j.warnings.some((w) => /__proto__/.test(w)), j.warnings.join('\n'));
});

test('decisions keep only objects with string fields', () => {
  const r = withModel({ decisions: [null, 'x', { ref: 'ADR 1', title: 'One', door: 'one', why: 'because' }, { ref: 2, title: 'bad' }, { why: 'no name' }] }, { 'a.ts': 'export const a = 1;\n' });
  const j = r.extract();
  assert.deepEqual(j.model.decisions, [{ ref: 'ADR 1', title: 'One', door: 'one', why: 'because' }]);
  assert.equal(j.warnings.filter((w) => /decisions\[/.test(w)).length, 4);
});
