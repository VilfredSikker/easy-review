import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { repo, fileIndex } from './fixture.mjs';

let kit, kj, proc, pj, nf, nj;

before(() => {
  kit = repo('er-arch-kit-');
  kit.put('svelte.config.js', 'export default {};\n');
  kit.put('package.json', '{"name":"kit","devDependencies":{"@sveltejs/kit":"2"}}');
  kit.put('src/routes/+page.svelte', '<p>root</p>\n');
  kit.put('src/routes/(auth)/login/+page.svelte', '<p>login</p>\n');
  kit.put('src/routes/(app)/home/+page.svelte', '<p>home</p>\n');
  kit.put('src/routes/auth/+page.svelte', '<p>plain auth</p>\n');
  kit.put('src/routes/api/ping/+server.ts', 'export const GET = () => new Response();\n');
  for (let k = 0; k < 10; k++) kit.put(`src/lib/server/db/f${k}.ts`, `export const v${k} = ${k};\n`);
  kit.put('src/lib/server/auth.ts', 'export const auth = 1;\n');
  kit.commit('fixture');
  kj = kit.extract();

  proc = repo('er-arch-proc-');
  proc.put('Cargo.toml', '[workspace]\nmembers = ["c"]\n');
  proc.put('c/Cargo.toml', '[package]\nname = "c"\nversion = "0.1.0"\n');
  const names = ['git', 'ls', 'cat', 'sh', 'tar', 'cp', 'mv', 'rm'];
  proc.put('c/src/lib.rs', names.map((n, k) => Array.from({ length: k + 1 }, (_, m) => `pub fn ${n}_${m}() { std::process::Command::new("${n}").spawn().unwrap(); }`).join('\n')).join('\n') + '\n');
  proc.commit('fixture');
  pj = proc.extract();

  nf = repo('er-arch-nf-');
  nf.put('architecture.json', JSON.stringify({ name: 'nf', nonFunctional: { test: ['src/checks/**'], generated: ['src/codegen/*.ts'], dev: ['src/play/**'], tooling: ['src/ops/**'] } }));
  nf.put('src/app.ts', 'export const app = 1;\n');
  nf.put('src/checks/a.ts', 'export const a = 1;\n');
  nf.put('src/codegen/b.ts', 'export const b = 1;\n');
  nf.put('src/codegen/deep/c.ts', 'export const c = 1;\n');
  nf.put('src/play/d.ts', 'export const d = 1;\n');
  nf.put('src/ops/e.ts', 'export const e = 1;\n');
  nf.commit('fixture');
  nj = nf.extract();
});
after(() => { kit?.cleanup(); proc?.cleanup(); nf?.cleanup(); });

const parts = (j) => Object.fromEntries(j.parts.map((p) => [p.id, p.paths]));
const partOf = (j, rel) => j.files[fileIndex(j, rel)][1];

test('a SvelteKit app gets one part per route group, one for api, and one per large lib/server folder', () => {
  const p = parts(kj);
  assert.deepEqual(p['src·routes·auth-group'], ['src/routes/(auth)/**']);
  assert.deepEqual(p['src·routes·app-group'], ['src/routes/(app)/**']);
  assert.deepEqual(p['src·routes·api'], ['src/routes/api/**']);
  assert.deepEqual(p['src·lib·server·db'], ['src/lib/server/db/**']);
});

test('a route folder named like a group stays apart from the group', () => {
  assert.equal(partOf(kj, 'src/routes/auth/+page.svelte'), 'src·routes·other');
  assert.equal(partOf(kj, 'src/routes/(auth)/login/+page.svelte'), 'src·routes·auth-group');
});

test('what is left of routes and lib/server goes to an "other" part that lists what it holds', () => {
  const p = parts(kj);
  assert.deepEqual(p['src·routes·other'], ['src/routes/*.svelte', 'src/routes/auth/**']);
  assert.deepEqual(p['src·lib·server·other'], ['src/lib/server/*.ts']);
});

test('a folder under lib/server with fewer than ten code files is not a part of its own', () => {
  const small = repo('er-arch-kit-small-');
  try {
    small.put('svelte.config.js', 'export default {};\n');
    small.put('package.json', '{"name":"kit","devDependencies":{"@sveltejs/kit":"2"}}');
    small.put('src/routes/+page.svelte', '<p>x</p>\n');
    for (let k = 0; k < 3; k++) small.put(`src/lib/server/db/f${k}.ts`, `export const v${k} = ${k};\n`);
    small.commit('x');
    assert.equal(small.extract().parts.some((x) => x.id === 'src·lib·server·db'), false);
  } finally { small.cleanup(); }
});

test('only the six most used subprocesses keep their own node; the rest fold into "other processes"', () => {
  const procs = pj.externals.filter((x) => x.id.startsWith('x-proc-')).map((x) => x.name).sort();
  assert.deepEqual(procs, ['cat', 'cp', 'mv', 'other processes', 'rm', 'sh', 'tar']);
  const other = pj.externals.find((x) => x.id === 'x-proc-other');
  assert.equal(other.note, 'Folded: git, ls');
});

test('folded subprocesses keep their reference count on the "other processes" edge', () => {
  const lib = fileIndex(pj, 'c/src/lib.rs');
  const e = pj.edges.find((x) => x[0] === lib && x[1] === 'x-proc-other');
  assert.equal(e[4], 3);
  assert.equal(pj.edges.some((x) => x[1] === 'x-proc-git' || x[1] === 'x-proc-ls'), false);
});

test('nonFunctional globs from the model set each file category', () => {
  const cat = (rel) => nj.files[fileIndex(nj, rel)][4];
  assert.equal(cat('src/checks/a.ts'), 'test');
  assert.equal(cat('src/codegen/b.ts'), 'generated');
  assert.equal(cat('src/play/d.ts'), 'dev');
  assert.equal(cat('src/ops/e.ts'), 'tooling');
  assert.equal(cat('src/app.ts'), '');
});

test('a single-star glob stops at the folder, and a double-star glob does not', () => {
  assert.equal(nj.files[fileIndex(nj, 'src/codegen/deep/c.ts')][4], '');
});

test('the model nonFunctional globs are echoed in the output', () => {
  assert.deepEqual(nj.model.nonFunctional.test, ['src/checks/**']);
});
