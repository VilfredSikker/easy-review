// Tests for er-arch-extract's Rust test detection, run on a small git repo made in a temp folder.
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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-cfg-'));
  put('Cargo.toml', '[workspace]\nmembers = ["crates/svc"]\n');
  put('crates/svc/Cargo.toml', '[package]\nname = "svc"\nversion = "0.1.0"\n\n[features]\ntest-support = []\n');
  put('crates/svc/src/lib.rs', [
    '#[cfg(any(test, feature = "test-support"))]',
    'pub mod test_support;',
    '#[cfg(feature = "test-support")]',
    'pub mod fakes;',
    '#[cfg(not(test))]',
    'mod real;',
    '#[cfg(any(unix, test))]',
    'mod either;',
    '#[cfg(any(test, feature = "test-support"))]',
    'mod inline {',
    '    pub fn helper() -> std::process::Child { std::process::Command::new("kill").spawn().unwrap() }',
    '}',
    'pub fn run() -> std::process::Child { std::process::Command::new("kill").spawn().unwrap() }',
    '#[cfg(test)]',
    'pub use crate::real::real as gated;',
    '#[cfg(any(test, feature = "test-support"))]',
    'pub fn seam() -> std::process::Child {',
    '    std::process::Command::new("kill").spawn().unwrap()',
    '}',
    '',
  ].join('\n'));
  for (const m of ['test_support', 'fakes', 'real', 'either']) put('crates/svc/src/' + m + '.rs', 'pub fn ' + m + '() {}\n');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const cat = (rel) => { const f = j.files.find((x) => x[0] === rel); assert.ok(f, rel + ' is in the output'); return f[4] || 'prod'; };
test('a module gated on test, or on a test-named feature, is test code', () => {
  assert.equal(cat('crates/svc/src/test_support.rs'), 'test');
  assert.equal(cat('crates/svc/src/fakes.rs'), 'test');
});
test('a module also built outside tests stays production', () => {
  assert.equal(cat('crates/svc/src/real.rs'), 'prod');
  assert.equal(cat('crates/svc/src/either.rs'), 'prod');
});
test('references inside an inline module gated on a test feature are test references', () => {
  const lib = j.files.findIndex((f) => f[0] === 'crates/svc/src/lib.rs');
  const spawns = j.edges.filter((e) => e[0] === lib && typeof e[1] === 'string' && e[1].startsWith('x-proc-'));
  assert.deepEqual(spawns.map((e) => [e[3], e[4]]).sort(), [[0, 1], [1, 2]]);
});
test('a use or fn gated on a test cfg counts as test code', () => {
  const lib = j.files.findIndex((f) => f[0] === 'crates/svc/src/lib.rs'), real = j.files.findIndex((f) => f[0] === 'crates/svc/src/real.rs');
  assert.deepEqual(j.edges.filter((e) => e[0] === lib && e[1] === real).map((e) => [e[3], e[4]]), [[1, 1]]);
});
