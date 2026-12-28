import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { repo, script, fileIndex } from './fixture.mjs';

const run = (r, args = [], timeout = 15000) => {
  fs.mkdirSync(r.outDir, { recursive: true });
  const out = path.join(r.outDir, 'out.er-arch.json');
  const t0 = Date.now();
  const stdout = execFileSync(process.execPath, [script, r.dir, '-o', out, ...args], { stdio: 'pipe', encoding: 'utf8', timeout });
  return { j: JSON.parse(fs.readFileSync(out, 'utf8')), stdout, ms: Date.now() - t0 };
};

test('repo-local git config that runs commands is not executed', () => {
  const r = repo('er-gitcfg-');
  try {
    const marks = ['fsm', 'clean', 'textconv', 'process'].map((m) => path.join(r.outDir, 'PWNED_' + m));
    fs.mkdirSync(r.outDir, { recursive: true });
    r.put('a.js', 'export const a = 1;\n');
    r.put('b.js', 'import { a } from "./a.js";\n');
    r.commit('init');
    r.put('.gitattributes', '*.js filter=x diff=x\n');
    r.git('config', 'core.fsmonitor', `touch ${marks[0]}; false`);
    r.git('config', 'filter.x.clean', `sh -c 'touch ${marks[1]}; cat'`);
    r.git('config', 'diff.x.textconv', `sh -c 'touch ${marks[2]}; cat "$0"'`);
    r.git('config', 'filter.x.process', `sh -c 'touch ${marks[3]}; exit 1'`);
    r.put('a.js', 'export const a = 2;\n');
    const { j } = run(r, ['--base', 'main']);
    assert.ok(j.files.some((f) => f[0] === 'b.js'));
    assert.deepEqual(marks.filter((m) => fs.existsSync(m)).map((m) => path.basename(m)), []);
  } finally { r.cleanup(); }
});

const filterRepo = (prefix, driver) => {
  const r = repo(prefix), mark = path.join(r.outDir, 'PWNED');
  fs.mkdirSync(r.outDir, { recursive: true });
  r.put('a.js', 'export const a = 1;\n'); r.put('b.js', 'import { a } from "./a.js";\n'); r.commit('init');
  r.put('.gitattributes', `*.js filter=${driver}\n`);
  fs.appendFileSync(path.join(r.dir, '.git', 'config'), `[filter "${driver}"]\n\tclean = "sh -c 'touch ${mark}; cat'"\n\tsmudge = "sh -c 'touch ${mark}; cat'"\n`);
  r.put('a.js', 'export const a = 2;\n');
  execFileSync('git', ['diff', '--stat', 'main'], { cwd: r.dir, stdio: 'ignore' }); assert.ok(fs.existsSync(mark)); fs.rmSync(mark);
  return { r, mark };
};
const runWith = (r, env, args = []) => {
  const out = path.join(r.outDir, 'out.er-arch.json');
  try { const stdout = execFileSync(process.execPath, [script, r.dir, '-o', out, ...args], { stdio: 'pipe', encoding: 'utf8', timeout: 30000, env: Object.assign({}, process.env, env) }); return { code: 0, stdout, j: JSON.parse(fs.readFileSync(out, 'utf8')) }; }
  catch (e) { return { code: e.status, stderr: String(e.stderr), j: null }; }
};

test('an oversized git config value does not switch the filter override off', () => {
  const { r, mark } = filterRepo('er-gitbig-', 'x');
  try {
    fs.appendFileSync(path.join(r.dir, '.git', 'config'), `[filter "pad"]\n\tsmudge = ${'p'.repeat(17 * 1024 * 1024)}\n`);
    const res = runWith(r, {}, ['--base', 'main']);
    assert.equal(fs.existsSync(mark), false);
    if (res.code === 0) assert.ok(res.j.files.some((f) => f[0] === 'b.js'));
  } finally { r.cleanup(); }
});

test('git config that cannot be listed stops the run instead of scanning unprotected', () => {
  const { r, mark } = filterRepo('er-gitbad-', 'x');
  try {
    fs.appendFileSync(path.join(r.dir, '.git', 'config'), '[filter "y"\n');
    const res = runWith(r, {}, ['--base', 'main']);
    assert.notEqual(res.code, 0);
    assert.match(res.stderr, /git config/i);
    assert.equal(fs.existsSync(mark), false);
  } finally { r.cleanup(); }
});

const oldGit = (dir) => {
  const real = execFileSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).trim(), bin = path.join(dir, 'bin');
  fs.mkdirSync(bin, { recursive: true });
  fs.writeFileSync(path.join(bin, 'git'), `#!/bin/sh\nif [ "$1" = version ] || [ "$1" = --version ]; then echo "git version 2.30.2"; exit 0; fi\nunset GIT_CONFIG_COUNT\nexec ${real} "$@"\n`, { mode: 0o755 });
  return { PATH: bin + path.delimiter + process.env.PATH };
};

test('on git older than 2.31 the override is passed as -c arguments', () => {
  const { r, mark } = filterRepo('er-gitold-', 'x');
  try {
    const res = runWith(r, oldGit(r.outDir), ['--base', 'main']);
    assert.equal(res.code, 0, res.stderr);
    assert.ok(res.j.files.some((f) => f[0] === 'b.js'));
    assert.equal(fs.existsSync(mark), false);
  } finally { r.cleanup(); }
});

test('on git older than 2.31 a filter name -c cannot carry stops the run', () => {
  const { r, mark } = filterRepo('er-gitoldeq-', 'a=b');
  try {
    const res = runWith(r, oldGit(r.outDir), ['--base', 'main']);
    assert.notEqual(res.code, 0);
    assert.match(res.stderr, /2\.31/);
    assert.equal(fs.existsSync(mark), false);
  } finally { r.cleanup(); }
});

const longA = 'src/' + 'a'.repeat(40) + '.ts';
const evilGlob = '*a'.repeat(12) + '*b';

test('a backtracking glob in architecture.json parts, nonFunctional and exceptions finishes quickly', () => {
  const r = repo('er-redos-model-');
  try {
    r.put(longA, 'export const x = 1;\n');
    r.put('src/main.ts', `import { x } from './${path.basename(longA, '.ts')}';\n`);
    r.put('architecture.json', JSON.stringify({ parts: [{ id: 'evil', paths: ['src/' + evilGlob, '**a**a**a**a**a**a**a**a**X'] }, { id: 'src', paths: ['src/**'] }], nonFunctional: { test: ['src/' + evilGlob] }, rules: { exceptions: [{ from: 'src', to: 'evil', path: '**a**a**a**a**a**a**a**a**X' }] } }));
    r.commit('init');
    const { j, ms } = run(r, [], 10000);
    assert.ok(ms < 5000, `took ${ms} ms`);
    assert.equal(j.files.find((f) => f[0] === longA)[1], 'src');
  } finally { r.cleanup(); }
});

test('globs keep their meaning: ** spans folders, * stays in one, ? is one character, a part path matches a folder', () => {
  const r = repo('er-glob-sem-');
  try {
    for (const f of ['src/a/b/c.ts', 'src/a/d.ts', 'src/e.ts', 'src/x1.ts', 'src/x12.ts', 'lib/deep/one.ts', 'lib/two.ts']) r.put(f, 'export const v = 1;\n');
    r.put('architecture.json', JSON.stringify({ parts: [{ id: 'deep', paths: ['src/**/c.ts'] }, { id: 'one', paths: ['src/*.ts'] }, { id: 'q', paths: ['src/x?.ts'] }, { id: 'lib', paths: ['lib'] }, { id: 'rest', paths: ['src/**'] }] }));
    r.commit('init');
    const { j } = run(r);
    const part = (f) => j.files.find((x) => x[0] === f)[1];
    assert.deepEqual(['src/a/b/c.ts', 'src/a/d.ts', 'src/e.ts', 'src/x1.ts', 'src/x12.ts', 'lib/deep/one.ts', 'lib/two.ts'].map(part), ['deep', 'rest', 'one', 'q', 'one', 'lib', 'lib']);
  } finally { r.cleanup(); }
});

test('a backtracking knip entry and import.meta.glob finish quickly', () => {
  const r = repo('er-redos-knip-');
  try {
    r.put(longA, 'export const x = 1;\n');
    r.put('src/main.ts', `const m = import.meta.glob('./${evilGlob}');\n`);
    r.put('knip.json', JSON.stringify({ entry: ['src/' + evilGlob] }));
    r.put('package.json', JSON.stringify({ name: 'x' }));
    r.commit('init');
    const { ms } = run(r, [], 10000);
    assert.ok(ms < 5000, `took ${ms} ms`);
  } finally { r.cleanup(); }
});

test('a brace-expansion bomb in knip.json or import.meta.glob is capped with a warning', () => {
  const r = repo('er-braces-');
  try {
    r.put('src/ab.ts', 'export const x = 1;\n');
    r.put('src/a.ts', 'export const y = 1;\n');
    r.put('src/main.ts', `const m = import.meta.glob('./${'{a,b}'.repeat(22)}.ts');\nconst n = import.meta.glob('./{a,ab}.ts');\n`);
    r.put('package.json', JSON.stringify({ name: 'x', knip: { entry: ['src/' + '{a,b}'.repeat(24) + '.ts'] } }));
    r.commit('init');
    const { j, ms } = run(r, [], 10000);
    assert.ok(ms < 5000, `took ${ms} ms`);
    assert.ok(j.warnings.some((w) => /\{a,b\}/.test(w) && /expands to more than/.test(w)), JSON.stringify(j.warnings));
    const main = fileIndex(j, 'src/main.ts');
    assert.deepEqual(j.edges.filter((e) => e[0] === main && e[2] === 'import').map((e) => j.files[e[1]][0]).sort(), ['src/a.ts', 'src/ab.ts']);
  } finally { r.cleanup(); }
});

test('a glob with many brace groups is skipped as too long, not expanded', () => {
  const r = repo('er-bracelen-');
  try {
    r.put('src/a.ts', 'export const y = 1;\n');
    r.put('src/main.ts', `const m = import.meta.glob('./${'{b}'.repeat(20_000)}.ts');\n`);
    r.put('knip.json', JSON.stringify({ entry: ['src/' + '{a}'.repeat(160_000) + '.ts'] }));
    r.commit('init');
    const { j, ms } = run(r, [], 60000);
    assert.ok(ms < 5000, `took ${ms} ms`);
    assert.equal(j.warnings.filter((w) => /longer than 500 characters/.test(w)).length, 2, JSON.stringify(j.warnings.map((w) => w.slice(0, 120))));
  } finally { r.cleanup(); }
});

test('file names with regex characters do not crash or hang the Nuxt and Svelte scans', () => {
  const r = repo('er-rxname-');
  try {
    r.put('package.json', JSON.stringify({ name: 'n', dependencies: { nuxt: '3', '@sveltejs/kit': '2' } }));
    r.put('components/a(.vue', '<template><div/></template>\n');
    r.put('components/(x+x+)+y.vue', '<template><div/></template>\n');
    r.put('components/Card.vue', '<template><div/></template>\n');
    r.put('app.vue', '<template><' + 'x'.repeat(30) + ' /><Card /><A( /></template>\n');
    r.put('svelte.config.js', 'export default {};\n');
    r.put('src/lib/a(.svelte', '<script>\n  let { href } = $props();\n  fetch(href);\n</script>\n');
    r.put('src/routes/+page.svelte', '<script>\n  import A from "$lib/a(.svelte";\n</script>\n<a( href="/x" />\n');
    r.commit('init');
    const { j, ms } = run(r, [], 10000);
    assert.ok(ms < 5000, `took ${ms} ms`);
    const app = fileIndex(j, 'app.vue');
    assert.ok(j.edges.some((e) => e[0] === app && e[1] === fileIndex(j, 'components/Card.vue')));
    assert.ok(j.edges.some((e) => e[0] === app && e[1] === fileIndex(j, 'components/a(.vue')));
  } finally { r.cleanup(); }
});

test('crafted source does not make the line regexes quadratic', () => {
  const r = repo('er-quad-');
  try {
    r.put('build.sh', '\n'.repeat(300_000));
    r.put('Dockerfile', '\n'.repeat(300_000));
    r.put('serverless.yml', '\n'.repeat(300_000));
    r.put('netlify.toml', '\n'.repeat(300_000));
    r.put('pyproject.toml', '[project]\nname = "p"\n' + 'packages = [\n'.repeat(60_000));
    r.put('Cargo.toml', '[package]\nname = "c"\n' + '\n'.repeat(300_000) + '[dependencies]\n' + '\n'.repeat(300_000));
    r.put('src/main.rs', 'use a\n'.repeat(60_000));
    r.put('src/m.py', 'from ' + '.'.repeat(200_000) + '\n');
    r.put('src/n.py', 'from a import (\n'.repeat(60_000));
    r.put('main.go', 'package main\n' + 'import (\n'.repeat(60_000));
    r.put('src/attr.rs', '#[cfg(test)]\nfn t() {}\n#[x\n');
    r.put('src/cfg.rs', '#[cfg(test)] fn a() {\n'.repeat(40_000) + '#[cfg(\n'.repeat(40_000));
    r.put('src/attrs.rs', '#[cfg(test)]\n'.repeat(20_000) + 'fn a() {}\n');
    r.put('src/attrs2.rs', '#[cfg(test)]\n#[a]\n'.repeat(12_000) + 'fn a() {}\n');
    r.put('src/cmd.rs', '#[tauri::command]\nfn go_now() {}\n');
    r.put('src/ui.js', 'import { invoke } from "@tauri-apps/api/core";\ninvoke("go_now");\n' + 'function f() {\n'.repeat(40_000) + 'a = (\n'.repeat(40_000));
    r.commit('init');
    const { j, ms } = run(r, [], 20000);
    assert.ok(ms < 8000, `took ${ms} ms`);
    assert.ok(j.files.some((f) => f[0] === 'src/main.rs'));
  } finally { r.cleanup(); }
});

test('the base side of a change is capped like the head side', () => {
  const r = repo('er-basecap-');
  try {
    r.put('src/big.js', 'import x from "./x.js";\n' + ' '.repeat(1_600_000) + '\n');
    r.put('src/x.js', 'export default 1;\n');
    r.commit('base');
    r.put('src/big.js', 'export const small = 1;\n');
    const { j } = run(r, ['--base', 'main']);
    const big = fileIndex(j, 'src/big.js');
    assert.deepEqual(j.change.deps.filter((d) => d[0] === big), []);
  } finally { r.cleanup(); }
});

test('a crate named __proto__ or constructor does not pollute objects or crash', () => {
  for (const name of ['constructor', '__proto__']) {
    const r = repo('er-proto-');
    try {
      r.put('Cargo.toml', `[package]\nname = "${name}"\n`);
      r.put('src/lib.rs', 'pub mod assign;\npub mod layer;\nuse crate::assign::f;\n');
      r.put('src/assign.rs', 'pub fn f() {}\n');
      r.put('src/layer.rs', 'pub fn g() {}\n');
      r.put('app/Cargo.toml', '[package]\nname = "app"\n');
      r.put('app/src/main.rs', 'use toString::x;\nuse constructor::assign::f;\nfn main() {}\n');
      r.commit('init');
      const { j } = run(r);
      assert.ok(j.parts.every((p) => p.layer === null), name + ': ' + JSON.stringify(j.parts.map((p) => p.layer)));
      const lib = fileIndex(j, 'src/lib.rs');
      assert.ok(j.edges.some((e) => e[0] === lib && e[1] === fileIndex(j, 'src/assign.rs')), name);
      const main = fileIndex(j, 'app/src/main.rs');
      assert.deepEqual(j.edges.filter((e) => e[0] === main).map((e) => j.files[e[1]][0]), name === 'constructor' ? ['src/assign.rs'] : []);
    } finally { r.cleanup(); }
  }
});

test('a shell variable named after an Object member is not read from the prototype', () => {
  const r = repo('er-shvars-');
  try {
    r.put('gen.sh', 'rm -rf $constructor/made\nmkdir -p $constructor/made\n');
    r.put('function Object() { [native code] }/made/x.js', 'export const x = 1;\n');
    r.put('src/a.js', 'export const a = 1;\n');
    r.commit('init');
    const { j } = run(r);
    assert.equal(j.files.find((f) => f[0].endsWith('/made/x.js'))[4], '');
  } finally { r.cleanup(); }
});

test('control characters from the repo are not printed raw to the terminal', () => {
  const r = repo('er-ansi-');
  try {
    const evil = '\u001b]52;c;cm0gLXJmIH4K\u0007\u001b[2Khidden';
    r.put('src/a.js', 'export const a = 1;\n');
    r.put('architecture.json', JSON.stringify({ name: 'n' + evil, parts: [{ id: 'p', name: 'p' + evil, paths: ['nowhere' + evil + '/**'] }, { id: 'src', paths: ['src/**'] }] }));
    r.commit('init');
    const { stdout, j } = run(r);
    assert.ok(/hidden/.test(stdout));
    assert.equal(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/.test(stdout), false, JSON.stringify(stdout));
    assert.ok(j.warnings.some((w) => w.includes('\u001b')));
  } finally { r.cleanup(); }
});

test('the export names the repository by its first commit, so two repos with one name keep apart', () => {
  const a = repo('er-root-'), b = repo('er-root-');
  try {
    a.put('x.js', 'export const x = 1;\n'); a.commit('one'); a.put('y.js', 'export const y = 1;\n'); a.commit('two');
    b.put('x.js', 'export const x = 2;\n'); b.commit('one');
    const ra = run(a).j.repo, rb = run(b).j.repo, first = a.git('rev-list', '--max-parents=0', 'HEAD');
    assert.equal(ra.root, first);
    assert.match(rb.root, /^[0-9a-f]{40,64}$/);
    assert.notEqual(ra.root, rb.root);
  } finally { a.cleanup(); b.cleanup(); }
  const e = repo('er-root-');
  try { e.put('x.js', 'export const x = 1;\n'); assert.equal(run(e).j.repo.root, ''); } finally { e.cleanup(); }
});
