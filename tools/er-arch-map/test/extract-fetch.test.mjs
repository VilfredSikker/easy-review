// er-arch-extract: a web app calling its own server is not a call to an outside system.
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
const T = '\x60';

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-fetch-'));
  put('package.json', '{"name":"app","dependencies":{"@sveltejs/kit":"2"}}');
  put('svelte.config.js', 'export default {};\n');
  put('src/routes/api/search/+server.ts', 'export const GET = () => new Response("");\n');
  put('src/routes/api/items/[id]/+server.ts', 'export const GET = () => new Response("");\n');
  put('src/routes/(app)/edit/+page.server.ts', 'export const actions = { save: async () => {} };\n');
  put('src/routes/(app)/edit/+page.svelte', [
    '<script lang="ts">',
    '  const ENDPOINT = "/api/search";',
    '  const a = () => fetch("/api/search?q=1");',
    '  const b = () => fetch("?/save", { method: "POST" });',
    '  const c = () => fetch(ENDPOINT);',
    '  const d = (id: string) => fetch(',
    '    ' + T + '/api/items/$\{id}' + T + ',',
    '  );',
    '  const e = () => fetch("https://example.com/hook");',
    '</script>', '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
const from = (rel) => j.edges.filter((e) => e[0] === idx(rel));
test('a fetch to the app\'s own routes is a call to the route file, not network access', () => {
  const calls = from('src/routes/(app)/edit/+page.svelte').filter((e) => e[2] === 'ipc').map((e) => [j.files[e[1]][0], e[4]]).sort();
  assert.deepEqual(calls, [['src/routes/(app)/edit/+page.server.ts', 1], ['src/routes/api/items/[id]/+server.ts', 1], ['src/routes/api/search/+server.ts', 2]]);
});
test('a fetch to another host is still network access', () => {
  const net = from('src/routes/(app)/edit/+page.svelte').filter((e) => e[1] === 'x-net');
  assert.deepEqual(net.map((e) => [e[4], e[6]]), [[1, [9]]]);
});
