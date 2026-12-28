import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { repo, script, fileIndex } from './fixture.mjs';

const run = (r, args = [], name = 'out') => {
  fs.mkdirSync(r.outDir, { recursive: true });
  const out = path.join(r.outDir, name + '.er-arch.json');
  const p = spawnSync(process.execPath, [script, r.dir, '-o', out, ...args], { encoding: 'utf8', timeout: 30000, killSignal: 'SIGKILL', stdio: ['ignore', 'pipe', 'pipe'] });
  return { code: p.status, stdout: p.stdout, stderr: p.stderr, out, j: p.status === 0 ? JSON.parse(fs.readFileSync(out, 'utf8')) : null };
};
const bare = (j) => { const c = structuredClone(j); delete c.repo.generatedAt; delete c.repo.dirty; return c; };
const ledger = (r) => {
  r.put('package.json', JSON.stringify({ name: 'ledger', main: 'src/main.ts', scripts: { gen: 'node scripts/gen.mjs' } }));
  r.put('tsconfig.json', JSON.stringify({ compilerOptions: { baseUrl: '.', paths: { '@lib/*': ['src/lib/*'] } } }));
  r.put('architecture.json', JSON.stringify({ name: 'northwind ledger', parts: [{ id: 'lib', name: 'Lib', paths: ['src/lib/**'] }, { id: 'app', name: 'App', paths: ['src/**'] }, { id: 'pkg', name: 'Pkg', paths: ['pkg/**'] }] }));
  r.put('src/main.ts', "import { total } from '@lib/total';\nimport { fetchRates } from './rates';\nconsole.log(total([1]), fetchRates);\n");
  r.put('src/rates.ts', "export const fetchRates = () => fetch('https://rates.northwind.test/v1');\n");
  r.put('src/lib/total.ts', 'export const total = (xs: number[]) => xs.reduce((a, b) => a + b, 0);\n');
  r.put('src/lib/total.test.ts', "import { total } from './total';\nconsole.assert(total([]) === 0);\n");
  r.put('pkg/package.json', JSON.stringify({ name: 'ledger-pkg' }));
  r.put('pkg/index.js', 'module.exports = 1;\n');
  r.put('scripts/gen.mjs', "import fs from 'node:fs';\nfs.writeFileSync('out.txt', '1');\n");
  r.put('docs/adr/0001-ledger.md', '# Ledger events\n\nThe app emits `ledger-closed`.\n');
  fs.symlinkSync('src/rates.ts', path.join(r.dir, 'src/alias.ts'));
  r.commit('ledger');
};

test('--rev HEAD on a clean tree gives the working-tree output, apart from dirty and generatedAt', () => {
  const r = repo('er-rev-clean-');
  try {
    ledger(r);
    const wt = run(r, [], 'wt'), at = run(r, ['--rev', 'HEAD'], 'rev');
    assert.equal(wt.code, 0, wt.stderr); assert.equal(at.code, 0, at.stderr);
    assert.deepEqual(bare(at.j), bare(wt.j));
    assert.equal(at.j.repo.dirty, false);
    assert.equal(at.j.repo.name, 'northwind ledger');
    assert.equal(at.j.model.file, 'architecture.json');
    assert.ok(at.j.edges.some((e) => e[0] === fileIndex(at.j, 'src/main.ts') && e[1] === fileIndex(at.j, 'src/lib/total.ts')));
    assert.equal(fileIndex(at.j, 'src/alias.ts'), -1);
  } finally { r.cleanup(); }
});

test('--rev HEAD ignores local edits, deletions and untracked files', () => {
  const r = repo('er-rev-dirty-');
  try {
    ledger(r);
    const clean = run(r, ['--rev', 'HEAD'], 'clean');
    r.put('src/lib/total.ts', "import { spawn } from 'node:child_process';\nspawn('northwind-local');\nexport const total = () => 0;\n");
    r.put('src/extra.ts', "export const extra = fetch('https://extra.northwind.test');\n");
    r.put('architecture.json', JSON.stringify({ name: 'local edit', parts: [{ id: 'all', paths: ['**'] }] }));
    fs.rmSync(path.join(r.dir, 'src/rates.ts'));
    const wt = run(r, [], 'wt'), dirty = run(r, ['--rev', 'HEAD'], 'dirty');
    assert.equal(wt.j.repo.dirty, true);
    assert.equal(dirty.code, 0, dirty.stderr);
    assert.equal(dirty.j.repo.dirty, false);
    assert.equal(dirty.j.change, null);
    assert.deepEqual(bare(dirty.j), bare(clean.j));
    assert.ok(!JSON.stringify(dirty.j).includes('northwind-local'));
  } finally { r.cleanup(); }
});

test('--rev reads an older commit, not the checkout', () => {
  const r = repo('er-rev-old-');
  try {
    r.put('a.ts', 'export const a = 1;\n'); r.commit('one');
    const first = r.git('rev-parse', 'HEAD');
    r.put('b.ts', "import { a } from './a';\nexport const b = a;\n"); r.commit('two');
    const { code, stderr, j } = run(r, ['--rev', first]);
    assert.equal(code, 0, stderr);
    assert.deepEqual(j.files.map((f) => f[0]), ['a.ts']);
    assert.deepEqual([j.repo.commit, j.repo.detached, j.repo.dirty], [first, true, false]);
  } finally { r.cleanup(); }
});

test('--rev with a branch name names that branch', () => {
  const r = repo('er-rev-branch-');
  try {
    r.put('a.ts', 'export const a = 1;\n'); r.commit('one');
    r.git('checkout', '-q', '-b', 'side'); r.put('b.ts', 'export const b = 1;\n'); r.commit('two');
    const { j } = run(r, ['--rev', 'main']);
    assert.deepEqual([j.repo.branch, j.repo.detached, j.repo.commit], ['main', false, r.git('rev-parse', 'main')]);
    assert.deepEqual(j.files.map((f) => f[0]), ['a.ts']);
  } finally { r.cleanup(); }
});

test('--rev with --base diffs the two commits and leaves the working tree out', () => {
  const r = repo('er-rev-base-');
  try {
    r.put('a.ts', 'export const a = 1;\n'); r.put('b.ts', 'export const b = 1;\n'); r.commit('one');
    r.git('checkout', '-q', '-b', 'feature');
    r.put('b.ts', "import { a } from './a';\nexport const b = a;\n"); r.commit('two');
    r.put('c.ts', 'export const c = 1;\n');
    const { code, stderr, j } = run(r, ['--rev', 'HEAD', '--base', 'main']);
    assert.equal(code, 0, stderr);
    assert.deepEqual(j.change.files.map((f) => [f[1], f[2]]), [['b.ts', 'M']]);
    assert.ok(j.change.deps.some((d) => d[0] === fileIndex(j, 'b.ts') && d[1] === fileIndex(j, 'a.ts')));
  } finally { r.cleanup(); }
});

test('a --rev that is not a commit, or looks like an option, stops before scanning', () => {
  const r = repo('er-rev-bad-');
  try {
    r.put('a.ts', 'export const a = 1;\n'); r.commit('one');
    const blob = r.git('rev-parse', 'HEAD:a.ts');
    for (const rev of ['no-such-branch', '--output=pwned', blob, '']) {
      const p = run(r, ['--rev', rev], 'bad');
      assert.notEqual(p.code, 0, rev);
      assert.match(p.stderr, /not a commit this repository knows/);
      assert.equal(fs.existsSync(p.out), false);
    }
    assert.equal(fs.existsSync(path.join(r.dir, 'pwned')), false);
    const last = run(r, ['--rev'], 'bad');
    assert.notEqual(last.code, 0);
    assert.equal(fs.existsSync(last.out), false);
  } finally { r.cleanup(); }
});

test('--rev runs no filter, fsmonitor or hook the repository configures', () => {
  const r = repo('er-rev-filter-');
  try {
    const marks = ['fsm', 'clean', 'smudge', 'process'].map((m) => path.join(r.outDir, 'PWNED_' + m));
    fs.mkdirSync(r.outDir, { recursive: true });
    r.put('.gitattributes', '*.js filter=x diff=x\n');
    r.put('a.js', 'export const a = 1;\n'); r.put('b.js', 'import { a } from "./a.js";\n'); r.commit('init');
    r.git('config', 'core.fsmonitor', `touch ${marks[0]}; false`);
    r.git('config', 'filter.x.clean', `sh -c 'touch ${marks[1]}; cat'`);
    r.git('config', 'filter.x.smudge', `sh -c 'touch ${marks[2]}; cat'`);
    r.git('config', 'filter.x.process', `sh -c 'touch ${marks[3]}; exit 1'`);
    const { code, stderr, j } = run(r, ['--rev', 'HEAD']);
    assert.equal(code, 0, stderr);
    assert.ok(j.edges.some((e) => e[0] === fileIndex(j, 'b.js') && e[1] === fileIndex(j, 'a.js')));
    assert.deepEqual(marks.filter((m) => fs.existsSync(m)).map((m) => path.basename(m)), []);
  } finally { r.cleanup(); }
});

test('--rev skips committed symlinks and caps file sizes like the working tree', () => {
  const r = repo('er-rev-link-');
  try {
    const outside = r.dir + '-outside'; fs.mkdirSync(outside, { recursive: true });
    fs.writeFileSync(path.join(outside, 'secret.ts'), "import { spawn } from 'node:child_process';\nspawn('LEAK_SECRET_CMD');\n");
    fs.writeFileSync(path.join(outside, 'model.json'), JSON.stringify({ name: 'LEAK_MODEL_NAME', parts: [{ id: 'all', paths: ['**'] }] }));
    r.put('src/main.ts', "import { b } from './b';\nconsole.log(b);\n");
    r.put('src/b.ts', 'export const b = 1;\n');
    r.put('src/big.ts', '// ' + 'x'.repeat(1_600_000) + '\n');
    fs.symlinkSync(path.join(outside, 'secret.ts'), path.join(r.dir, 'src/secret.ts'));
    fs.symlinkSync(path.join(outside, 'model.json'), path.join(r.dir, 'architecture.json'));
    fs.symlinkSync('/dev/zero', path.join(r.dir, 'src/zero.ts'));
    r.commit('links');
    const { code, stderr, j } = run(r, ['--rev', 'HEAD']);
    fs.rmSync(outside, { recursive: true, force: true });
    assert.equal(code, 0, stderr);
    assert.deepEqual(j.files.map((f) => f[0]).filter((x) => /secret|zero/.test(x)), []);
    assert.ok(!JSON.stringify(j).includes('LEAK_'));
    assert.equal(j.model.file, null);
    assert.ok(j.warnings.some((w) => /src\/big\.ts/.test(w)), JSON.stringify(j.warnings));
  } finally { r.cleanup(); }
});

test('--rev reads every blob the scan needs in one batch, css, go.mod and requirements included', () => {
  const r = repo('er-rev-batch-');
  const bin = fs.mkdtempSync(path.join(path.dirname(r.dir), 'er-rev-bin-')), log = path.join(bin, 'calls.log');
  try {
    const real = spawnSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).stdout.trim();
    fs.writeFileSync(path.join(bin, 'git'), `#!/bin/sh\nprintf '%s\\n' "$*" >> '${log}'\nexec '${real}' "$@"\n`, { mode: 0o755 });
    r.put('package.json', JSON.stringify({ name: 'northwind-styles' }));
    r.put('go.mod', 'module northwind.test/tools\n\ngo 1.22\n');
    r.put('requirements.txt', 'celery==5.3\n');
    r.put('tasks.py', 'def run():\n    return 1\n');
    for (let k = 0; k < 40; k++) { r.put(`src/widget${k}.ts`, `export const w${k} = ${k};\n`); r.put(`styles/widget${k}.css`, `.widget${k} { color: red; }\n`); }
    r.commit('styles');
    const env = { ...process.env, PATH: bin + path.delimiter + process.env.PATH };
    const go = (args, name) => { fs.writeFileSync(log, ''); fs.mkdirSync(r.outDir, { recursive: true }); const out = path.join(r.outDir, name + '.er-arch.json'); const p = spawnSync(process.execPath, [script, r.dir, '-o', out, ...args], { encoding: 'utf8', env, timeout: 30000, killSignal: 'SIGKILL' }); assert.equal(p.status, 0, p.stderr); return { j: JSON.parse(fs.readFileSync(out, 'utf8')), calls: fs.readFileSync(log, 'utf8').split('\n').filter(Boolean) }; };
    const wt = go([], 'wt'), at = go(['--rev', 'HEAD'], 'rev');
    assert.deepEqual(bare(at.j), bare(wt.j));
    const cat = at.calls.filter((c) => / cat-file /.test(c));
    assert.equal(cat.filter((c) => /--batch-check/.test(c)).length, 1, cat.join('\n'));
    assert.equal(cat.filter((c) => /--batch$/.test(c)).length, 1, cat.join('\n'));
    assert.ok(at.calls.length <= wt.calls.length + 4, `${at.calls.length} git calls under --rev, ${wt.calls.length} in the working tree`);
  } finally { r.cleanup(); fs.rmSync(bin, { recursive: true, force: true }); }
});

test('--rev treats a submodule entry as the working tree does', () => {
  const r = repo('er-rev-gitlink-');
  try {
    ledger(r);
    const sha = r.git('rev-parse', 'HEAD');
    r.git('update-index', '--add', '--cacheinfo', `160000,${sha},vendor-sub`);
    r.git('update-index', '--add', '--cacheinfo', `160000,${sha},src/linked.ts`);
    r.git('commit', '-q', '-m', 'gitlinks');
    const wt = run(r, [], 'wt'), at = run(r, ['--rev', 'HEAD'], 'rev');
    assert.equal(wt.code, 0, wt.stderr); assert.equal(at.code, 0, at.stderr);
    assert.deepEqual(bare(at.j), bare(wt.j));
    assert.equal(fileIndex(at.j, 'src/linked.ts'), -1);
    fs.mkdirSync(path.join(r.dir, 'src/linked.ts')); fs.mkdirSync(path.join(r.dir, 'vendor-sub'));
    assert.deepEqual(bare(run(r, [], 'wt2').j), bare(at.j));
  } finally { r.cleanup(); }
});
