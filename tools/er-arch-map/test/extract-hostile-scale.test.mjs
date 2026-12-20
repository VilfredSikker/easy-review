import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { repo, script } from './fixture.mjs';

const made = [];
after(() => made.forEach((r) => r.cleanup()));
const timed = (r, LIMIT, ...args) => {
  const t = Date.now(), res = spawnSync(process.execPath, [script, r.dir, '-o', path.join(r.dir + '-out.er-arch.json'), ...args], { encoding: 'utf8', timeout: LIMIT, killSignal: 'SIGKILL', stdio: ['ignore', 'pipe', 'pipe'] });
  assert.equal(res.status, 0, `finished in under ${LIMIT} ms (took ${Date.now() - t} ms): ${res.stderr}`);
};
const fresh = (prefix) => { const r = repo(prefix); made.push(r); return r; };

test('a file stem with many dots does not make the mention scan quadratic', () => {
  const r = fresh('er-arch-scale-dots-');
  r.put('src/' + Array.from({ length: 120 }, () => 'a').join('.') + '.ts', 'export const q = 1;\n');
  r.put('src/main.ts', 'export const m = 1;\n');
  r.put('src/big.json', JSON.stringify({ x: Array.from({ length: 700000 }, () => 'a').join('.') }));
  r.commit('fixture');
  timed(r, 8000);
});

test('a shell script with many rm -rf lines does not rescan the file list for each', () => {
  const r = fresh('er-arch-scale-rm-');
  r.put('build.sh', 'mkdir -p g\n' + Array.from({ length: 150000 }, () => 'rm -rf g').join('\n'));
  for (let k = 0; k < 20000; k++) r.put(`d${k % 50}/f${k}.txt`, 'x');
  r.commit('fixture');
  timed(r, 8000);
});

test('many changed event emitters and listeners do not make the change pass quadratic', () => {
  const r = fresh('er-arch-scale-events-'), N = 700;
  r.put('Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n[dependencies]\ntauri = "2"\n');
  r.put('src/lib.rs', Array.from({ length: N }, (_, k) => `mod m${k};`).join('\n') + '\n');
  for (let k = 0; k < N; k++) r.put(`src/m${k}.rs`, 'pub fn e(app: tauri::AppHandle) { app.emit("ev", ()).ok(); }\n');
  r.put('ui/package.json', JSON.stringify({ name: 'ui', dependencies: { '@tauri-apps/api': '2' } }));
  for (let k = 0; k < N; k++) r.put(`ui/src/l${k}.ts`, "import { listen } from '@tauri-apps/api/event';\nlisten('ev', () => {});\n");
  r.commit('base');
  for (let k = 0; k < N; k++) r.put(`ui/src/l${k}.ts`, "import { listen } from '@tauri-apps/api/event';\nlisten('ev', () => {});\nexport const z = 1;\n");
  for (let k = 0; k < N; k++) r.put(`src/m${k}.rs`, 'pub fn e(app: tauri::AppHandle) { app.emit("ev", ()).ok(); }\npub fn z() {}\n');
  timed(r, 15000);
});
