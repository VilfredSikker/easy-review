// er-arch-extract records which commit it read and where that commit can be found again.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
let top;
const git = (cwd, ...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd, stdio: 'pipe', encoding: 'utf8' }).trim();
const run = (dir) => { const out = path.join(top, 'out.er-arch.json'); execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' }); return JSON.parse(fs.readFileSync(out, 'utf8')).repo; };

before(() => {
  top = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-repo-'));
  const origin = path.join(top, 'origin');
  fs.mkdirSync(origin); git(origin, 'init', '-q', '-b', 'release/v2'); fs.writeFileSync(path.join(origin, 'a.ts'), 'export const a = 1;\n'); git(origin, 'add', '.'); git(origin, 'commit', '-q', '-m', 'one');
  git(top, 'clone', '-q', origin, 'clone');
});
after(() => { if (top) fs.rmSync(top, { recursive: true, force: true }); });

test('a detached checkout of a pushed commit names the remote branch that holds it', () => {
  const clone = path.join(top, 'clone');
  git(clone, 'checkout', '-q', '--detach');
  const r = run(clone);
  assert.deepEqual([r.branch, r.detached, r.pushed, r.remoteBranches], ['release/v2', true, true, ['origin/release/v2']]);
});
test('a commit made only locally is marked as not pushed', () => {
  const clone = path.join(top, 'clone');
  git(clone, 'checkout', '-q', '--detach');
  fs.writeFileSync(path.join(clone, 'b.ts'), 'export const b = 2;\n'); git(clone, 'add', '.'); git(clone, 'commit', '-q', '-m', 'local');
  const r = run(clone);
  assert.deepEqual([r.branch, r.detached, r.pushed], ['HEAD', true, false]);
});
