import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { repo, script } from './fixture.mjs';

const made = [];
after(() => made.forEach((r) => r.cleanup()));
const HANG = 60000;
const timings = (r, ...args) => {
  const res = spawnSync(process.execPath, [script, r.dir, '-o', r.dir + '-out.er-arch.json', '--timings', ...args], { encoding: 'utf8', timeout: HANG, killSignal: 'SIGKILL', stdio: ['ignore', 'pipe', 'pipe'] });
  assert.equal(res.status, 0, `finished within the ${HANG} ms hang guard: ${res.stderr}`);
  const t = Object.create(null); for (const m of res.stdout.matchAll(/^\s+(\d+) ms  (\S+)$/gm)) t[m[2]] = (t[m[2]] || 0) + +m[1];
  return (...names) => names.reduce((s, n) => { assert.ok(n in t, `--timings printed no ${n} phase: ${Object.keys(t).join(', ')}`); return s + t[n]; }, 0);
};
const fresh = (prefix) => { const r = repo(prefix); made.push(r); return r; };
const FLOOR = 250;
const within = (cost, base, k, what) => { const b = Math.max(base, FLOOR); assert.ok(cost < k * b, `${what}: ${cost} ms against a ${base} ms baseline (floor ${FLOOR} ms), over ${k}x`); };

test('a file stem with many dots does not make the mention scan quadratic', () => {
  const r = fresh('er-arch-scale-dots-'), big = Array.from({ length: 200000 }, () => 'a').join('.');
  r.put('src/' + Array.from({ length: 120 }, () => 'a').join('.') + '.ts', 'export const q = 1;\n');
  r.put('src/main.ts', 'export const m = 1;\n');
  r.put('src/big.json', JSON.stringify({ x: big }));
  r.put('src/big.ts', 'export const x = "' + big + '";\n');
  r.commit('fixture');
  const t = timings(r);
  within(t('reachability'), t('files', 'resolution', 'scan'), 8, 'the mention scan, against reading and scanning the same text');
});

test('a shell script with many rm -rf lines does not rescan the file list for each', () => {
  const r = fresh('er-arch-scale-rm-');
  r.put('build.sh', 'mkdir -p g\n' + Array.from({ length: 150000 }, () => 'rm -rf g').join('\n'));
  for (let k = 0; k < 20000; k++) r.put(`d${k % 50}/f${k}.txt`, 'x');
  r.commit('fixture');
  const t = timings(r);
  within(t('non-functional'), t('files'), 5, 'the build-script scan, against listing the files');
});

test('many changed event emitters and listeners do not make the change pass quadratic', () => {
  const r = fresh('er-arch-scale-events-'), N = 600;
  r.put('Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n[dependencies]\ntauri = "2"\n');
  r.put('src/lib.rs', Array.from({ length: N }, (_, k) => `mod m${k};`).join('\n') + '\n');
  for (let k = 0; k < N; k++) r.put(`src/m${k}.rs`, 'pub fn e(app: tauri::AppHandle) { app.emit("ev", ()).ok(); }\n');
  r.put('ui/package.json', JSON.stringify({ name: 'ui', dependencies: { '@tauri-apps/api': '2' } }));
  for (let k = 0; k < N; k++) r.put(`ui/src/l${k}.ts`, "import { listen } from '@tauri-apps/api/event';\nlisten('ev', () => {});\n");
  r.commit('base');
  for (let k = 0; k < N; k++) r.put(`ui/src/l${k}.ts`, "import { listen } from '@tauri-apps/api/event';\nlisten('ev', () => {});\nexport const z = 1;\n");
  for (let k = 0; k < N; k++) r.put(`src/m${k}.rs`, 'pub fn e(app: tauri::AppHandle) { app.emit("ev", ()).ok(); }\npub fn z() {}\n');
  const t = timings(r);
  within(t('change'), t('events'), 8, 'the change pass, against pairing the head events once');
});
