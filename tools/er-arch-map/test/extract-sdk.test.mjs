// er-arch-extract: importing an SDK's types is not a call to the service, and an import is reported on its own line.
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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-sdk-'));
  put('package.json', '{"name":"app","dependencies":{"@supabase/supabase-js":"2","stripe":"1"}}');
  put('src/lib/utils/client-type.ts', 'import type { SupabaseClient } from "@supabase/supabase-js";\nexport type C = SupabaseClient;\n');
  put('src/lib/utils/errors.ts', 'import { type PostgrestError, type User } from "@supabase/supabase-js";\nexport const msg = (e: PostgrestError, u: User) => e.message + u.id;\n');
  put('src/lib/server/db.ts', 'import { createClient } from "@supabase/supabase-js";\nexport const db = createClient("u", "k");\n');
  put('src/lib/server/health.ts', 'import { json } from "@sveltejs/kit";\nimport { createClient } from "@supabase/supabase-js";\n\nimport type { PostgrestError } from "@supabase/supabase-js";\nimport { db } from "./db";\nexport const h = () => json([createClient, db]);\nexport type E = PostgrestError;\n');
  put('src/lib/schema.ts', 'export type S = { spec?: import("./server/db").Db };\nexport const load = () => import("./server/pay").then((m) => m);\n');
  put('src/lib/server/pay.ts', 'import Stripe, { type Stripe as S } from "stripe";\nexport const s: S = new Stripe("k");\n');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const svcFrom = (id) => j.edges.filter((e) => e[1] === id).map((e) => j.files[e[0]][0]).sort();

test('a type-only import of an SDK is not a door to the service', () => {
  assert.deepEqual(svcFrom('x-svc-supabase'), ['src/lib/server/db.ts', 'src/lib/server/health.ts']);
});

test('an import that brings in a value as well as a type still is', () => {
  assert.deepEqual(svcFrom('x-svc-stripe'), ['src/lib/server/pay.ts']);
});

test('an import below the first line is reported on the line it is on', () => {
  const F = (rel) => j.files.findIndex((f) => f[0] === rel), h = F('src/lib/server/health.ts');
  const lines = (to) => j.edges.filter((e) => e[0] === h && e[1] === to).flatMap((e) => e[6]);
  assert.deepEqual(lines('x-svc-supabase'), [2]);
  assert.deepEqual(lines(F('src/lib/server/db.ts')), [5]);
});

test('import() in a type position is a type-only reference; a dynamic import() is not', () => {
  const F = (rel) => j.files.findIndex((f) => f[0] === rel), s = F('src/lib/schema.ts');
  const typeRefs = (to) => j.edges.filter((e) => e[0] === s && e[1] === F(to)).map((e) => [e[4], e[7]]);
  assert.deepEqual(typeRefs('src/lib/server/db.ts'), [[1, 1]]);
  assert.deepEqual(typeRefs('src/lib/server/pay.ts'), [[1, 0]]);
});
