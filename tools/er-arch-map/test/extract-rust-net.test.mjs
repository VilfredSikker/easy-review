// er-arch-extract: a Rust HTTP client's type names the network; a call reaches it.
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
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-rsnet-'));
  put('Cargo.toml', '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nureq = "2"\n');
  put('src/main.rs', 'mod handed;\nmod builds;\nmod plain;\nfn main() {}\n');
  // only types: it sends through an agent it is given
  put('src/handed.rs', 'pub struct Proxy {\n    pub response: ureq::Response,\n}\npub fn send(agent: &ureq::Agent) -> Result<ureq::Response, ureq::Error> {\n    agent.get("x").call()\n}\n');
  // a constructor, then types
  put('src/builds.rs', 'pub fn get() -> Result<ureq::Response, ureq::Error> {\n    let a = ureq::AgentBuilder::new().build();\n    let r: ureq::Response = a.get("x").call()?;\n    Ok(r)\n}\n');
  put('src/plain.rs', 'pub fn add(a: u8, b: u8) -> u8 { a + b }\n');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  j = JSON.parse(fs.readFileSync(out, 'utf8'));
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

const netOf = (rel) => { const k = j.files.findIndex((f) => f[0] === rel); return j.edges.filter((e) => e[0] === k && e[1] === 'x-net').map((e) => [e[4], e[6]]); };

test('a call or constructor counts on its own line; the types around it do not', () => {
  assert.deepEqual(netOf('src/builds.rs'), [[1, [2]]]);
});

test('a file that only names the client types still reaches the network, once', () => {
  assert.deepEqual(netOf('src/handed.rs'), [[1, [2]]]);
  assert.deepEqual(netOf('src/plain.rs'), []);
});
