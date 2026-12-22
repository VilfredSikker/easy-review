import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { repo, script, fileIndex } from './fixture.mjs';

let r, j;
before(() => {
  r = repo('er-arch-classify-');
  r.put('requirements.txt', 'celery==5\n');
  r.put('worker/tasks.py', 'from celery import shared_task\n\n@shared_task\ndef send():\n    return 1\n');
  r.put('tasks.py', 'from invoke import task\n\n@task\ndef build(c):\n    pass\n');
  r.put('web/package.json', JSON.stringify({ name: 'web', dependencies: { nuxt: '3' } }));
  r.put('web/app.config.ts', 'export default defineAppConfig({ title: "x" });\n');
  r.put('src/http.ts', 'const got = { items: [1] };\nexport const n = got.items.length + got(1);\nconst ky = (x: number) => x;\nexport const m = ky(2);\n');
  r.put('src/real.ts', "import got from 'got';\nimport client from 'ky';\nexport const a = () => got('https://a.example.com');\nexport const b = () => client.get('https://b.example.com');\n");
  r.put('app/lib/parse-error.ts', 'export const parseError = 1;\n');
  r.put('app/items/page.tsx', 'export default function Page() { return null; }\n');
  r.put('src/count.ts', 'export const a = 1;\nexport const b = 2;\n');
  r.put('src/build/index.ts', 'export const b = 1;\n');
  r.put('dist/bundle.js', 'export const d = 1;\n');
  r.put('pkgs/lib/package.json', JSON.stringify({ name: 'lib' }));
  r.put('pkgs/lib/dist/index.js', 'export const d = 1;\n');
  r.put('pkgs/lib/src/target/aim.ts', 'export const t = 1;\n');
  r.put('svc/env/settings.py', 'DEBUG = True\n');
  r.put('svc/venv/pyvenv.cfg', 'home = /usr/bin\n');
  r.put('svc/venv/lib/site.py', 'x = 1\n');
  r.put('bower_components/jq/jq.js', 'export const q = 1;\n');
  r.put('third_party/zlib/z.go', 'package zlib\n');
  r.put('architecture.json', '{ "description": "keep, } and , ] here", "name": "classify" }');
  r.put('scripts/build.sh', '#!/bin/sh\nnode tools/gen.mjs\n');
  r.put('tools/gen.mjs', 'console.log(1);\n');
  r.put('ops/run.sh', '#!/bin/sh\ncd "$(dirname "$0")"\nnode local.mjs\n');
  r.put('ops/local.mjs', 'console.log(2);\n');
  r.put('backend/app/__init__.py', '');
  r.put('backend/app/models.py', 'class Item:\n    pass\n');
  r.put('backend/app/views.py', 'from app.models import Item\n');
  r.commit('fixture');
  j = r.extract();
});
after(() => r?.cleanup());

const row = (rel) => j.files[fileIndex(j, rel)];
const cat = (rel) => row(rel)[4] || 'prod';
const has = (rel) => fileIndex(j, rel) >= 0;
const netOf = (rel) => j.edges.filter((e) => e[0] === fileIndex(j, rel) && e[1] === 'x-net').map((e) => e[5].map((s) => s[0]).sort());

test('a Celery tasks.py is production code; an invoke tasks.py is tooling', () => {
  assert.equal(cat('worker/tasks.py'), 'prod');
  assert.equal(cat('tasks.py'), 'tooling');
});

test('app.config.ts is runtime code, not tooling', () => {
  assert.equal(cat('web/app.config.ts'), 'prod');
});

test('got and ky are network calls only when imported from their packages', () => {
  assert.deepEqual(netOf('src/http.ts'), []);
  assert.deepEqual(netOf('src/real.ts'), [['client', 'got']]);
});

test('a route-convention name must be the whole file name to make an entry', () => {
  assert.ok(!j.entries.includes(fileIndex(j, 'app/lib/parse-error.ts')));
  assert.ok(j.entries.includes(fileIndex(j, 'app/items/page.tsx')));
});

test('a newline-terminated file counts its lines, not one more', () => {
  assert.equal(row('src/count.ts')[2], 2);
});

test('build-output folder names are skipped only where build output goes', () => {
  assert.ok(has('src/build/index.ts'));
  assert.ok(has('pkgs/lib/src/target/aim.ts'));
  assert.ok(has('svc/env/settings.py'));
  for (const rel of ['dist/bundle.js', 'pkgs/lib/dist/index.js', 'svc/venv/lib/site.py', 'bower_components/jq/jq.js', 'third_party/zlib/z.go']) assert.ok(!has(rel), rel);
});

test('JSON comments and trailing commas are stripped outside strings only', () => {
  assert.equal(j.model.description, 'keep, } and , ] here');
});

test('a shell script runs from the caller\'s folder unless it changes to its own', () => {
  assert.ok(j.entries.includes(fileIndex(j, 'tools/gen.mjs')));
  assert.ok(j.entries.includes(fileIndex(j, 'ops/local.mjs')));
});

test('a Python project in a subfolder with no manifest resolves its absolute imports', () => {
  assert.ok(j.edges.some((e) => e[0] === fileIndex(j, 'backend/app/views.py') && e[1] === fileIndex(j, 'backend/app/models.py')));
});

test('a run on a subfolder maps the whole repository', () => {
  const out = path.join(r.outDir, 'sub.er-arch.json');
  execFileSync(process.execPath, [script, path.join(r.dir, 'src'), '-o', out], { stdio: 'pipe' });
  const k = JSON.parse(fs.readFileSync(out, 'utf8'));
  assert.deepEqual(k.files.map((f) => f[0]).sort(), j.files.map((f) => f[0]).sort());
});

test('a file whose name is not UTF-8 is named in the warnings', () => {
  const u = repo('er-arch-classify-utf-');
  try {
    u.put('a.ts', 'export const a = 1;\n');
    fs.writeFileSync(Buffer.concat([Buffer.from(u.dir + '/b'), Buffer.from([0xff, 0xfe]), Buffer.from('.ts')]), 'export const b = 1;\n');
    u.commit('fixture');
    const k = u.extract();
    assert.ok(k.warnings.some((w) => /not valid UTF-8/.test(w)), k.warnings.join('\n'));
  } finally { u.cleanup(); }
});

test('a detached HEAD is named after the remote branch at that commit, not the first that holds it', () => {
  const d = repo('er-arch-classify-head-');
  try {
    d.put('a.ts', 'export const a = 1;\n'); d.commit('one');
    const one = d.git('rev-parse', 'HEAD');
    d.put('b.ts', 'export const b = 1;\n'); d.commit('two');
    d.git('update-ref', 'refs/remotes/origin/aaa', 'HEAD');
    d.git('update-ref', 'refs/remotes/origin/zzz', one);
    d.git('checkout', '-q', '--detach', one);
    assert.equal(d.extract().repo.branch, 'zzz');
  } finally { d.cleanup(); }
});
