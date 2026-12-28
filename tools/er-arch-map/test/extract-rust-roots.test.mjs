import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { repo, fileIndex } from './fixture.mjs';

let r, j;
const crate = (dir, name, extra = '') => r.put(dir + '/Cargo.toml', `[package]\nname = "${name}"\nversion = "0.1.0"\n${extra}`);

before(() => {
  r = repo('er-arch-rsroots-');
  r.put('Cargo.toml', '[workspace]\nmembers = ["corex", "user", "tool", "app", "long", "short-user"]\n');
  crate('corex', 'corex');
  r.put('corex/src/lib.rs', 'pub struct Thing;\n');
  r.put('corex/src/main.rs', 'fn main() {}\n');
  crate('user', 'user', '\n[dependencies]\ncorex = { path = "../corex" }\n');
  r.put('user/src/lib.rs', 'use corex::Thing;\npub fn f(_: Thing) {}\n');

  crate('tool', 'tool', '\n[lib]\npath = "src/mylib.rs"\n\n[[bin]]\nname = "cli"\npath = "src/cli.rs"\n');
  r.put('tool/src/mylib.rs', 'pub fn lib() {}\n');
  r.put('tool/src/cli.rs', 'mod inner;\nfn main() { inner::go(); }\n');
  r.put('tool/src/inner.rs', 'pub fn go() {}\n');
  r.put('tool/src/bin/agent/main.rs', 'mod helper;\nfn main() { helper::h(); }\n');
  r.put('tool/src/bin/agent/helper.rs', 'pub fn h() {}\n');
  r.put('corex/src/bin/agent.rs', 'fn main() {}\n');
  r.put('corex/src/bin/legend.rs', 'fn main() {}\n');
  r.put('corex/src/bin/gen-schema.rs', 'fn main() {}\n');

  crate('app', 'app', '\n[lib]\nname = "app_lib"\ncrate-type = ["staticlib", "cdylib", "rlib"]\n\n[dependencies]\ntauri = "2"\n');
  r.put('app/src/lib.rs', 'pub fn run() {}\n');
  r.put('app/src/main.rs', 'fn main() { app_lib::run() }\n');

  crate('long', 'long-name');
  r.put('long/src/lib.rs', 'pub struct X;\n');
  crate('short-user', 'short_user', '\n[dependencies]\nshort = { package = "long-name", path = "../long" }\n');
  r.put('short-user/src/lib.rs', 'use short::X;\npub fn g(_: X) {}\n');
  r.commit('fixture');
  j = r.extract();
});
after(() => r?.cleanup());

const targets = (from) => j.edges.filter((e) => e[0] === fileIndex(j, from) && e[2] === 'import').map((e) => j.files[e[1]][0]).sort();
const orphanRels = () => j.orphans.map((i) => j.files[i][0]).sort();
const cat = (rel) => j.files[fileIndex(j, rel)][4] || 'prod';

test('a crate with both lib.rs and main.rs is imported through its library', () => {
  assert.deepEqual(targets('user/src/lib.rs'), ['corex/src/lib.rs']);
});

test('binary targets and the modules they declare are not orphans', () => {
  assert.deepEqual(orphanRels(), []);
  for (const rel of ['tool/src/bin/agent/main.rs', 'tool/src/cli.rs', 'tool/src/mylib.rs']) assert.ok(j.entries.includes(fileIndex(j, rel)), rel);
});

test('a crate root declares its modules from its own folder', () => {
  assert.deepEqual(targets('tool/src/cli.rs'), ['tool/src/inner.rs']);
  assert.deepEqual(targets('tool/src/bin/agent/main.rs'), ['tool/src/bin/agent/helper.rs']);
});

test("a Tauri binary depends on its own library through the [lib] name", () => {
  assert.deepEqual(targets('app/src/main.rs'), ['app/src/lib.rs']);
});

test('a dependency renamed with package = names the crate it renames', () => {
  assert.deepEqual(targets('short-user/src/lib.rs'), ['long/src/lib.rs']);
});

test('a binary is a code generator only when a word of its name says so', () => {
  assert.equal(cat('corex/src/bin/agent.rs'), 'prod');
  assert.equal(cat('corex/src/bin/legend.rs'), 'prod');
  assert.equal(cat('corex/src/bin/gen-schema.rs'), 'tooling');
});
