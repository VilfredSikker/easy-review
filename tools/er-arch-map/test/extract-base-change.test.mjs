import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { repo, script, fileIndex } from './fixture.mjs';

let r, j, said, tauri, tj;
const rel = (k, x = j) => x.files[k][0];
const named = (d, x = j) => d.map((e) => [rel(e[0], x), typeof e[1] === 'number' ? rel(e[1], x) : e[1], e[2], e[4]]).sort((a, b) => (a.join() < b.join() ? -1 : 1));

before(() => {
  r = repo('er-arch-basechg-');
  r.put('src/a/util.ts', 'export const util = 1;\n');
  const body = Array.from({ length: 12 }, (_, k) => `export const x${k} = util + ${k};\n`).join('');
  r.put('src/a/x.ts', "import { util } from './util';\n" + body);
  r.put('src/grow.ts', "import { util } from './a/util';\nexport const g = util;\n");
  r.put('src/net.ts', "export const n = () => fetch('https://api.example.com/x');\n");
  r.commit('base');
  fs.mkdirSync(path.join(r.dir, 'src/b'));
  r.git('mv', 'src/a/x.ts', 'src/b/x.ts');
  r.put('src/b/x.ts', "import { util } from '../a/util';\n" + body + 'export const y = 2;\n');
  r.put('src/grow.ts', "import { util } from './a/util';\nimport * as again from './a/util';\nexport const g = util + again.util;\n");
  r.put('src/net.ts', 'export const n = () => 1;\n');
  r.put('src/fresh.ts', "import { util } from './a/util';\nexport const f = util;\n");
  r.commit('head');
  fs.mkdirSync(r.outDir, { recursive: true });
  const out = path.join(r.outDir, 'said.er-arch.json');
  said = execFileSync(process.execPath, [script, r.dir, '-o', out, '--base', 'HEAD~1'], { encoding: 'utf8' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));

  tauri = repo('er-arch-basechg-tauri-');
  tauri.put('Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\ntauri = "2"\n');
  tauri.put('src/lib.rs', [
    '#[tauri::command]', 'fn save_item() {}', '#[tauri::command]', 'fn load_item() {}',
    'pub fn run() { tauri::Builder::default().invoke_handler(tauri::generate_handler![save_item, load_item]); }',
    'pub fn tell(app: tauri::AppHandle) { app.emit("item-saved", ()).ok(); }', '',
  ].join('\n'));
  tauri.put('src/main.rs', 'fn main() { app_lib::run() }\n');
  tauri.put('ui/package.json', JSON.stringify({ name: 'ui', dependencies: { nuxt: '3', '@tauri-apps/api': '2' } }));
  tauri.put('ui/components/ItemCard.vue', '<template><p>item</p></template>\n');
  tauri.put('ui/pages/index.vue', "<template><div /></template>\n<script setup>\nimport { invoke } from '@tauri-apps/api/core';\ninvoke('load_item');\n</script>\n");
  tauri.commit('base');
  tauri.put('ui/pages/index.vue', "<template><div><ItemCard /></div></template>\n<script setup>\nimport { invoke } from '@tauri-apps/api/core';\nimport { listen } from '@tauri-apps/api/event';\ninvoke('load_item');\ninvoke('save_item');\nlisten('item-saved', () => {});\n</script>\n");
  tauri.commit('head');
  tj = tauri.extract('--base', 'HEAD~1');
});
after(() => { r?.cleanup(); tauri?.cleanup(); });

test('a file renamed into another folder resolves its base imports from where it was', () => {
  assert.deepEqual(named(j.change.deps).filter((d) => d[0] === 'src/b/x.ts'), []);
});

test('an outside system only the base used is not listed as one the repo talks to', () => {
  assert.deepEqual(j.externals.map((x) => x.id), []);
  assert.deepEqual((j.change.gone || []).map((g) => [g[0], g[1], g[2], g[4]]), [['src/net.ts', 'network', 'net', -1]]);
});

test('the summary counts new and removed dependencies, not references that grew', () => {
  assert.match(said, /1 dependencies added, 1 removed/);
});

test('new Tauri command calls, Tauri events and Nuxt auto-imports show in the change', () => {
  const got = named(tj.change.deps, tj);
  assert.deepEqual(got, [
    ['src/lib.rs', 'ui/pages/index.vue', 'event', 1],
    ['ui/pages/index.vue', 'src/lib.rs', 'ipc', 1],
    ['ui/pages/index.vue', 'ui/components/ItemCard.vue', 'import', 1],
  ]);
});

test('a --base with no merge base computes no change and says why', () => {
  const u = repo('er-arch-basechg-unrel-');
  try {
    u.put('a.ts', 'export const a = 1;\n'); u.commit('one');
    u.git('checkout', '-q', '--orphan', 'other'); u.put('b.ts', 'export const b = 1;\n'); u.commit('two');
    u.git('checkout', '-q', 'main');
    const k = u.extract('--base', 'other');
    assert.equal(k.change, null);
    assert.ok(k.warnings.some((w) => /--base other/.test(w) && /merge base/.test(w)), k.warnings.join('\n'));
  } finally { u.cleanup(); }
});

test('the default output file does not make the next run dirty', () => {
  const d = repo('er-arch-basechg-out-');
  try {
    d.put('a.ts', 'export const a = 1;\n'); d.commit('one');
    const run = () => { execFileSync(process.execPath, [script, '.'], { cwd: d.dir, stdio: 'pipe' }); return JSON.parse(fs.readFileSync(path.join(d.dir, path.basename(d.dir) + '.er-arch.json'), 'utf8')); };
    run();
    const k = run();
    assert.equal(k.repo.dirty, false);
    assert.equal(k.change, null);
    assert.equal(fileIndex(k, 'a.ts'), 0);
  } finally { d.cleanup(); }
});

test('a Rust file added since the base is reported with its dependencies', () => {
  const a = repo('er-arch-basechg-rs-');
  try {
    a.put('Cargo.toml', '[package]\nname = "c"\nversion = "0.1.0"\n');
    a.put('src/lib.rs', 'pub mod util;\n');
    a.put('src/util.rs', 'pub fn u() {}\n');
    a.commit('base');
    a.put('src/lib.rs', 'pub mod util;\npub mod added;\n');
    a.put('src/added.rs', 'use crate::util::u;\npub fn a() { u() }\n');
    a.commit('head');
    const k = a.extract('--base', 'HEAD~1');
    assert.deepEqual(named(k.change.deps, k).filter((d) => d[0] === 'src/added.rs'), [['src/added.rs', 'src/util.rs', 'import', 1]]);
  } finally { a.cleanup(); }
});

test('a changed file too large to read at the base is named in a warning', () => {
  const a = repo('er-arch-basechg-big-');
  try {
    a.put('src/util.ts', 'export const u = 1;\n');
    a.put('src/huge.ts', "import { u } from './util';\n" + 'export const pad = 1;\n'.repeat(80000));
    a.commit('base');
    a.put('src/huge.ts', "import { u } from './util';\nexport const h = u;\n");
    a.commit('head');
    const k = a.extract('--base', 'HEAD~1');
    assert.ok(k.warnings.some((w) => /could not be read at the base/.test(w) && /src\/huge\.ts/.test(w)), k.warnings.join('\n'));
    assert.deepEqual(k.change.deps, []);
  } finally { a.cleanup(); }
});
