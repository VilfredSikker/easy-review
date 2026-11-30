// Tests for er-arch-extract that run it on a small git repo made in a temp folder.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
let dir;
const put = (rel, text) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); };
const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe' });

before(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-adr-'));
  put('crates/app/src/lib.rs', 'pub fn done(app: tauri::AppHandle) {\n    app.emit("job-done", 1).ok();\n}\n');
  put('ui/src/App.ts', "import { listen } from '@tauri-apps/api/event';\nlisten('job-done', () => {});\n");
  put('docs/adr/0001-jobs.md', '# Jobs report over events\n\nA finished job is announced with \x60job-done\x60, so the UI never polls.\n');
  put('docs/adr/0002-other.md', '# Something else\n\nThe word job-done without a code span is prose, not a name.\n');
  put('docs/notes/jobs.md', '# Notes\n\n\x60job-done\x60 named outside an ADR folder.\n');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
});
after(() => { if (dir) fs.rmSync(dir, { recursive: true, force: true }); });

test('an ADR that names an emitted event in a code span is recorded with its line', () => {
  const out = path.join(dir, 'out.er-arch.json');
  execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  const j = JSON.parse(fs.readFileSync(out, 'utf8'));
  assert.ok(j.edges.some((e) => e[2] === 'event'), 'the emit/listen pair is an event edge');
  assert.deepEqual(j.adrs, [['docs/adr/0001-jobs.md', 'Jobs report over events', [['job-done', 3]]]]);
});
