// Tests for how er-arch-extract credits Rust names that one crate re-exports from another.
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
const crate = (name, deps) => put('crates/' + name + '/Cargo.toml', '[package]\nname = "' + name + '"\nversion = "0.1.0"\n\n[dependencies]\n' + deps.map((d) => d + ' = { path = "../' + d + '" }\n').join(''));

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-rx-'));
  put('Cargo.toml', '[workspace]\nmembers = ["crates/eng", "crates/svc", "crates/fe"]\n');
  crate('eng', []); crate('svc', ['eng']); crate('fe', ['svc']);
  put('crates/eng/src/lib.rs', 'pub mod thing;\npub mod config;\npub use config::Settings;\npub fn load() -> config::Settings { config::Settings }\n');
  put('crates/eng/src/config.rs', 'pub struct Settings;\n');
  put('crates/eng/src/thing.rs', 'pub struct Thing;\n');
  put('crates/svc/src/lib.rs', 'pub mod front;\npub mod inside;\n');
  put('crates/svc/src/front.rs', 'pub use eng::thing::Thing;\n');
  put('crates/svc/src/inside.rs', 'pub fn make() -> crate::front::Thing { crate::front::Thing }\n');
  put('crates/fe/src/main.rs', 'use svc::front::Thing;\nfn main() { let _t: Thing = svc::front::Thing; }\n');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
const refs = (from, to) => j.edges.filter((e) => e[0] === idx(from) && e[1] === idx(to)).reduce((s, e) => s + e[4], 0);
test('a name used through another crate\'s re-export counts against the crate named in the path', () => {
  assert.equal(refs('crates/fe/src/main.rs', 'crates/eng/src/thing.rs'), 0);
  assert.equal(refs('crates/fe/src/main.rs', 'crates/svc/src/front.rs'), 2);
});
test('the crate that defines it is kept in reexports', () => {
  assert.deepEqual(j.reexports, [[idx('crates/fe/src/main.rs'), idx('crates/svc/src/front.rs'), idx('crates/eng/src/thing.rs'), 2]]);
});
test('inside the re-exporting crate, the name still resolves to where it is defined', () => {
  assert.equal(refs('crates/svc/src/inside.rs', 'crates/eng/src/thing.rs'), 2);
});

test('a module the file declares is referenced by its bare name', () => {
  assert.equal(refs('crates/eng/src/lib.rs', 'crates/eng/src/config.rs'), 3);
});
