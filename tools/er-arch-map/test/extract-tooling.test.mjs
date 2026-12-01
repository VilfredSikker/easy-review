// er-arch-extract: build and quality tools and method names that look like network calls.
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
const crate = (name, deps = '', dev = '') => put('crates/' + name + '/Cargo.toml', '[package]\nname = "' + name + '"\nversion = "0.1.0"\n\n[dependencies]\n' + deps + '\n[dev-dependencies]\n' + dev);

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-tool-'));
  put('Cargo.toml', '[workspace]\nmembers = ["crates/app", "crates/gate", "crates/shared", "crates/proto"]\n');
  crate('app', 'shared = { path = "../shared" }\nproto = { path = "../proto" }\n', 'gate = { path = "../gate" }\n');
  crate('gate'); crate('shared'); crate('proto');
  put('crates/app/src/main.rs', 'fn main() { std::fs::write("x", "").ok(); }\n');
  put('crates/gate/src/main.rs', 'fn main() { std::fs::write("baseline", "").ok(); }\n');
  put('crates/shared/src/main.rs', 'fn main() {}\n'); put('crates/shared/src/lib.rs', 'pub fn s() {}\n');
  put('crates/proto/src/lib.rs', 'pub struct Wire;\n'); put('crates/proto/src/bin/wirecheck.rs', 'fn main() {}\n');
  put('justfile', [
    'run *ARGS:', '    cargo run -p app -- {{ARGS}}',
    'clippy *ARGS:', '    cargo run -q -p gate -- {{ARGS}}',
    'lint-shared:', '    cargo run -p shared',
    'check-wire:', '    cargo run -q -p proto --bin wirecheck', '',
  ].join('\n'));
  put('docs/flows/run-item.js', "export const meta = { name: 'run-item' };\n");
  put('ui/src/client.ts', [
    'export interface Client {', '  fetch(keys: string[]): Promise<number[]>;', '}',
    'export class Live {', '  private async fetch(key: string): Promise<number> { return 1; }', '}',
    'export const load = () => fetch("https://api.example.com/x").then((r) => r.json());', '',
  ].join('\n'));
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const cat = (rel) => (j.files.find((f) => f[0] === rel) || [])[4] || 'prod';
test('a crate a justfile runs from a lint or quality step is tooling', () => {
  assert.equal(cat('crates/gate/src/main.rs'), 'tooling');
  assert.equal(cat('crates/app/src/main.rs'), 'prod');
});
test('a crate another crate depends on at run time stays production, and --bin names only that binary', () => {
  assert.equal(cat('crates/shared/src/lib.rs'), 'prod');
  assert.equal(cat('crates/proto/src/bin/wirecheck.rs'), 'tooling');
  assert.equal(cat('crates/proto/src/lib.rs'), 'prod');
});
test('code under docs/ is tooling', () => {
  assert.equal(cat('docs/flows/run-item.js'), 'tooling');
});
test('a method named fetch is not a network call; calling fetch is', () => {
  const ui = j.files.findIndex((f) => f[0] === 'ui/src/client.ts');
  assert.deepEqual(j.edges.filter((e) => e[0] === ui && e[1] === 'x-net').map((e) => [e[4], e[6]]), [[1, [7]]]);
});
