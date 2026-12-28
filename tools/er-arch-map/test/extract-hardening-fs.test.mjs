import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
let top, dir, outside, run, j;
const put = (rel, text) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); };
const link = (rel, target) => { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.symlinkSync(target, path.join(dir, rel)); };
const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe' });
const extract = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: 'utf8', timeout: 30000, killSignal: 'SIGKILL', stdio: ['ignore', 'pipe', 'pipe'] });

before(() => {
  top = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-fs-'));
  dir = path.join(top, 'repo'); outside = path.join(top, 'outside'); fs.mkdirSync(dir); fs.mkdirSync(outside);
  fs.writeFileSync(path.join(outside, 'secret.ts'), "import { spawn } from 'node:child_process';\nspawn('LEAK_SECRET_CMD');\n");
  fs.writeFileSync(path.join(outside, 'model.json'), JSON.stringify({ name: 'LEAK_MODEL_NAME', parts: [{ id: 'all', paths: ['**'] }] }));
  fs.writeFileSync(path.join(outside, 'tool.sh'), 'out=leakgen\nrm -rf "$out"\nmkdir -p "$out"\n');
  put('package.json', JSON.stringify({ name: 'app' }));
  put('src/main.ts', "import { b } from './b';\nconsole.log(b);\n");
  put('src/b.ts', 'export const b = 1;\n');
  put('leakgen/x.ts', 'export const x = 1;\n');
  link('src/zero.js', '/dev/zero');
  link('src/zero.py', '/dev/zero');
  link('src/secret.ts', path.join(outside, 'secret.ts'));
  link('architecture.json', path.join(outside, 'model.json'));
  link('scripts/gen.sh', path.join(outside, 'tool.sh'));
  link('scripts/zero.sh', '/dev/zero');
  link('justfile', '/dev/zero');
  link('pkg/package.json', '/dev/zero');
  link('tsconfig.json', '/dev/zero');
  link('notes.yaml', '/dev/zero');
  link('index.html', '/dev/zero');
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  fs.mkdirSync(path.join(top, 'plain')); execFileSync('git', ['init', '-q'], { cwd: path.join(top, 'plain') }); fs.writeFileSync(path.join(top, 'plain', 'a.ts'), 'export const a = 1;\n');
  const out = path.join(top, 'out.er-arch.json');
  run = extract(dir, '-o', out);
  j = run.status === 0 ? JSON.parse(fs.readFileSync(out, 'utf8')) : null;
});
after(() => { if (top) fs.rmSync(top, { recursive: true, force: true }); });

test('a repo with symlinks to devices and outside files finishes and writes output', () => {
  assert.equal(run.signal, null, 'killed: ' + run.signal);
  assert.equal(run.status, 0, run.stderr);
  assert.ok(j);
});
test('symlinked files are not read or listed', () => {
  const rels = j.files.map((f) => f[0]);
  assert.deepEqual(rels.filter((r) => /zero|secret/.test(r)), []);
  assert.ok(rels.includes('src/main.ts'));
  assert.ok(!JSON.stringify(j).includes('LEAK_SECRET_CMD'));
});
test('a symlinked architecture.json is not read', () => {
  assert.notEqual(j.repo.name, 'LEAK_MODEL_NAME');
  assert.equal(j.model.file, null);
});
test('a symlinked shell script does not mark folders generated', () => {
  const x = j.files.find((f) => f[0] === 'leakgen/x.ts');
  assert.notEqual(x[4], 'generated');
});
test('the ordinary imports are still found', () => {
  const idx = (rel) => j.files.findIndex((f) => f[0] === rel);
  assert.ok(j.edges.some((e) => e[0] === idx('src/main.ts') && e[1] === idx('src/b.ts')));
});

test('the output file is not written through a symlink', () => {
  const victim = path.join(outside, 'victim.txt'), out = path.join(top, 'linked.er-arch.json');
  fs.writeFileSync(victim, 'precious'); fs.symlinkSync(victim, out);
  const r = extract(path.join(top, 'plain'), '-o', out);
  assert.notEqual(r.status, 0);
  assert.equal(fs.readFileSync(victim, 'utf8'), 'precious');
});
test('the draft file is not written through a symlink', () => {
  const victim = path.join(outside, 'victim2.txt'), out = path.join(top, 'd.er-arch.json'), draft = path.join(top, 'd.architecture.draft.json');
  fs.writeFileSync(victim, 'precious'); fs.symlinkSync(victim, draft);
  const r = extract(path.join(top, 'plain'), '-o', out);
  assert.notEqual(r.status, 0);
  assert.equal(fs.readFileSync(victim, 'utf8'), 'precious');
});
test('--model reads a pipe the user passes', () => {
  const out = path.join(top, 'piped.er-arch.json'), fifo = path.join(top, 'model.fifo');
  execFileSync('mkfifo', [fifo]);
  const writer = spawn('sh', ['-c', 'printf %s "$1" > "$2"', 'sh', JSON.stringify({ name: 'piped-model', parts: [{ id: 'all', paths: ['**'] }] }), fifo], { stdio: 'ignore' });
  const r = extract(path.join(top, 'plain'), '-o', out, '--model', fifo);
  writer.kill('SIGKILL');
  assert.equal(r.status, 0, r.stderr);
  assert.equal(JSON.parse(fs.readFileSync(out, 'utf8')).repo.name, 'piped-model');
});
