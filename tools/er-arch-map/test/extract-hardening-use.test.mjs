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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-use-'));
  put('Cargo.toml', '[workspace]\nmembers = ["crates/core", "crates/app"]\n');
  put('crates/core/Cargo.toml', '[package]\nname = "core_x"\nversion = "0.1.0"\n');
  put('crates/core/src/lib.rs', 'pub mod hash;\npub mod database;\npub mod assets;\npub mod basis;\npub use basis::Classify;\n');
  put('crates/core/src/hash.rs', 'pub fn compute_diff_hash() {}\n');
  put('crates/core/src/database.rs', 'pub struct Pool;\n');
  put('crates/core/src/assets.rs', 'pub struct Icon;\n');
  put('crates/core/src/basis.rs', 'pub struct Classify;\npub struct HashMap;\n');
  put('crates/app/Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\ncore_x = { path = "../core" }\n');
  put('crates/app/src/main.rs', [
    'use core_x::hash::compute_diff_hash;',
    'use core_x::database::Pool;',
    'use core_x::{assets::Icon as Picture, basis::HashMap};',
    'use core_x::basis::Classify as   Sorter;',
    'fn main() {}',
    '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe', timeout: 60000 });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
const edge = (from, to) => j.edges.find((e) => e[0] === idx(from) && e[1] === idx(to) && e[2] === 'import');
const syms = (from, to) => (edge(from, to) || [, , , , , []])[5].map((s) => s[0]).sort();
const M = 'crates/app/src/main.rs';

test('a use path whose segments contain "as" resolves to its module', () => {
  assert.deepEqual(syms(M, 'crates/core/src/hash.rs'), ['hash::compute_diff_hash']);
  assert.deepEqual(syms(M, 'crates/core/src/database.rs'), ['database::Pool']);
});
test('a braced list with an alias resolves each name to its module', () => {
  assert.deepEqual(syms(M, 'crates/core/src/assets.rs'), ['assets::Icon']);
  assert.deepEqual(syms(M, 'crates/core/src/basis.rs'), ['basis::Classify', 'basis::HashMap']);
});
test('nothing falls back to the crate root with a truncated name', () => {
  assert.equal(edge(M, 'crates/core/src/lib.rs'), undefined);
});
