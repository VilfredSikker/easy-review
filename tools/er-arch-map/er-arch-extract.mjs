#!/usr/bin/env node
// er-arch-extract — reads a git repository and writes the dependency facts that
// er Map imports. No dependencies; needs git and Node 18+ or Bun (bun er-arch-extract.mjs …).
//
//   node er-arch-extract.mjs [repo-path] [-o out.json] [--model architecture.json] [--base <ref>] [--timings]
//
// --base main records what changed since the merge base with main (committed and uncommitted),
// including which dependencies the change adds or removes. Without it, uncommitted changes are
// recorded against HEAD.
//
// Writes <name>.er-arch.json (import this into er Map). When the repo has no
// architecture.json, it also writes <name>.architecture.draft.json: the parts and
// layers it inferred, ready to edit, copy into the repo as architecture.json, and
// rerun with.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const VERSION = '2026.12.01.8';
const SELF = (() => { try { return createHash('sha256').update(fs.readFileSync(fileURLToPath(import.meta.url))).digest('hex').slice(0, 10); } catch { return 'unknown'; } })();
const FEATURES = ['imports', 'processes', 'network', 'files', 'service-sdks', 'tauri-commands', 'tauri-events', 'tests-inline', 'generated-headers', 'entry-points', 'undeclared-modules', 'name-mentions', 'auto-tooling', 'model-validation', 'change', 'script-entries', 'import-meta-glob', 'framework-parts', 'knip-entries', 'tables', 'type-only-refs', 'path-string-entries', 'test-support-names', 'adr-event-names', 'test-feature-gates', 'reexports-by-path', 'run-identity', 'sdk-type-imports', 'rust-local-mods', 'ipc-call-position', 'ipc-wrappers', 'rust-net-calls', 'framework-entries', 'python-reachability', 'recipe-runs', 'generated-dirs', 'framework-conventions', 'deploy-configs', 'same-origin-helpers', 'specific-part-paths', 'type-position-import'];

const argv = process.argv.slice(2);
const opt = (name) => { const i = argv.indexOf(name); if (i < 0) return null; const v = argv[i + 1]; argv.splice(i, 2); return v; };
const TIMINGS = argv.includes('--timings') || !!process.env.ER_TIMINGS; if (argv.includes('--timings')) argv.splice(argv.indexOf('--timings'), 1);
const outArg = opt('-o') || opt('--out'), modelArg = opt('--model'), baseArg = opt('--base');
const __times = []; let __t = performance.now(), __sec = 'start';
const mark = (name) => { const t = performance.now(); __times.push([__sec, t - __t]); __t = t; __sec = name; };
const repoArg = argv[0] || '.';
const git = (...a) => execFileSync('git', ['-C', repoArg, ...a], { encoding: 'utf8', maxBuffer: 1 << 30 }).trim();
const tryGit = (...a) => { try { return git(...a); } catch { return ''; } };

let ROOT;
try { ROOT = git('rev-parse', '--show-toplevel'); } catch { console.error(`Not a git repository: ${path.resolve(repoArg)}`); process.exit(1); }
const NAME = path.basename(ROOT);
const COMMIT = tryGit('rev-parse', 'HEAD') || 'uncommitted';
const HEAD_REF = tryGit('rev-parse', '--abbrev-ref', 'HEAD') || '';
// where the commit can be found again: the remote branches that contain it, read from local refs (no fetch)
const ON_REMOTE = COMMIT === 'uncommitted' ? [] : (tryGit('branch', '-r', '--contains', 'HEAD', '--format=%(refname:short)') || '').split('\n').map((s) => s.trim()).filter((s) => s && !s.endsWith('/HEAD') && s.includes('/')).sort();
// a detached checkout is named after the remote branch that holds it
const BRANCH = HEAD_REF === 'HEAD' && ON_REMOTE.length ? ON_REMOTE[0].slice(ON_REMOTE[0].indexOf('/') + 1) : HEAD_REF;
const DIRTY = tryGit('status', '--porcelain').length > 0;
const t0 = Date.now();

mark("files");
// ── files ───────────────────────────────────────────────────────────────────
const NOFOLLOW = fs.constants.O_NOFOLLOW || 0, NONBLOCK = fs.constants.O_NONBLOCK || 0;
const readCapped = (p, max = 16_000_000) => {
  let fd = null;
  try {
    const st = fs.lstatSync(p); if (!st.isFile() || st.size > max) return null;
    fd = fs.openSync(p, fs.constants.O_RDONLY | NOFOLLOW | NONBLOCK); const st2 = fs.fstatSync(fd); if (!st2.isFile() || st2.size > max) return null;
    return fs.readFileSync(fd, 'utf8');
  } catch { return null; } finally { if (fd != null) try { fs.closeSync(fd); } catch {} }
};
const read = (p) => readCapped(path.join(ROOT, p)) ?? '';
const REAL_ROOT = (() => { try { return fs.realpathSync(ROOT); } catch { return ROOT; } })(), ROOT_PREFIX = REAL_ROOT.endsWith(path.sep) ? REAL_ROOT : REAL_ROOT + path.sep;
const inTree = (p) => { try { const abs = path.join(ROOT, p); return !fs.lstatSync(abs).isSymbolicLink() && fs.realpathSync(abs).startsWith(ROOT_PREFIX); } catch { return false; } };
const CODE = /\.(rs|ts|tsx|mts|cts|js|jsx|mjs|cjs|svelte|vue|astro|py|go)$/;
const SKIP = /(^|\/)(node_modules|vendor|dist|build|out|target|\.next|\.nuxt|\.svelte-kit|\.output|coverage|__pycache__|\.venv|venv|env|site-packages|\.git)(\/|$)|\.min\.(js|mjs)$|\.bundle\.js$/;
const listed = git('ls-files', '-z', '--cached', '--others', '--exclude-standard').split('\0').filter(Boolean);
const all = listed.filter(inTree);
const rels = all.filter((p) => CODE.test(p) && !SKIP.test(p));
const fileSet = new Map(rels.map((p, i) => [p, i]));
const langOf = (p) => /\.rs$/.test(p) ? 'rust' : /\.py$/.test(p) ? 'python' : /\.go$/.test(p) ? 'go' : 'js';
const F = rels.map((rel) => {
  const text = readCapped(path.join(ROOT, rel), 1_499_999) ?? '';
  return { rel, lang: langOf(rel), text, lines: text ? text.split('\n').length : 0 };
});

mark("model");
// ── model file ──────────────────────────────────────────────────────────────
const stripJsonc = (s) => { let o = '', q = null; for (let i = 0; i < s.length; i++) { const c = s[i], d = s[i + 1]; if (q) { o += c; if (c === '\\') { o += d; i++; } else if (c === q) q = null; continue; } if (c === '"' || c === "'") { q = c; o += c; continue; } if (c === '/' && d === '/') { while (i < s.length && s[i] !== '\n') i++; o += '\n'; continue; } if (c === '/' && d === '*') { i += 2; while (i < s.length && !(s[i] === '*' && s[i + 1] === '/')) i++; i++; continue; } o += c; } return o.replace(/,(\s*[}\]])/g, '$1'); };
const readJson = (p) => { const t = readCapped(p); if (t == null) return null; try { return JSON.parse(stripJsonc(t)); } catch { return null; } };
const modelPath = modelArg ? path.resolve(modelArg) : ['architecture.json', '.architecture.json'].map((f) => path.join(ROOT, f)).find((p) => { try { return fs.lstatSync(p).isFile(); } catch { return false; } });
const MODEL = !modelPath ? null : modelArg ? (() => { try { return JSON.parse(stripJsonc(fs.readFileSync(modelPath, 'utf8'))); } catch { return null; } })() : readJson(modelPath);
if (modelPath && !MODEL) { console.error(`Could not parse ${modelPath}. It must be JSON (comments allowed).`); process.exit(1); }
const warnings = [];

const globRe = (g, exact) => { let s = ''; for (let i = 0; i < g.length; i++) { const c = g[i]; if (c === '*') { if (g[i + 1] === '*') { if (g[i + 2] === '/') { s += '(?:.*/)?'; i += 2; } else { s += '.*'; i++; } } else s += '[^/]*'; } else if (c === '?') s += '[^/]'; else s += c.replace(/[.+^${}()|[\]\\]/g, '\\$&'); } return new RegExp('^' + s + (exact ? '$' : '(/.*)?$')); };
// {a,b} alternatives, expanded before matching (globRe treats braces as literal text)
const expandBraces = (g) => { const m = g.match(/\{([^{}]*)\}/); return m ? m[1].split(',').flatMap((x) => expandBraces(g.slice(0, m.index) + x + g.slice(m.index + m[0].length))) : [g]; };
const anyGlob = (globs) => { const rs = (globs || []).map(globRe); return (p) => rs.some((r) => r.test(p)); };

mark("non-functional");
// ── non-functional code ─────────────────────────────────────────────────────
const NF = MODEL && MODEL.nonFunctional ? MODEL.nonFunctional : {};
const userNf = { test: anyGlob(NF.test), generated: anyGlob(NF.generated), dev: anyGlob(NF.dev), tooling: anyGlob(NF.tooling) };
const RX = {
  test: /(^|\/)(tests?|__tests__|spec|specs|e2e|__mocks__|fixtures?|testdata|test[-_]data|test[-_]utils|test[-_]support|testing)(\/|$)|\.(test|spec)\.[a-z]+$|[-.]fixtures\.[\w.]+$|-test-utils\.[\w.]+$|\.types\.svelte$|_test\.(go|py|ts|tsx|js|mjs)$|(^|\/)test_[^/]*\.py$|(^|\/)conftest\.py$|_tests?\.rs$|(^|\/)tests?\.rs$|golden/,
  generated: /(^|\/)(generated|__generated__|gen|autogen)(\/|$)|\.(gen|generated|pb)\.[a-z]+$|_pb2(_grpc)?\.py$|\.pb\.go$|\.d\.ts$/,
  dev: /\.stories\.[a-z]+$|-story-data\.[\w.]+$|(^|\/)(stories|storybook|\.storybook|playgrounds?|examples?|demos?|benches|benchmarks?|sandbox)(\/|$)/,
  tooling: /(^|\/)\.github(\/|$)|(^|\/)[\w.-]+\.config\.(js|ts|mjs|cjs)$|(^|\/)(gulpfile|gruntfile|webpack\.[\w.]+|rollup\.[\w.]+|babel\.config)\.(js|ts|mjs|cjs)$|(^|\/)(setup|noxfile|fabfile|tasks)\.py$|(^|\/)build\.rs$/,
};
// A scripts/ or tools/ folder is build tooling, except under src/, where the name is the code's own
// word (an MCP server's tools/, say) and production code imports it.
const TOOL_DIRS = new Set(['scripts', 'tools', 'tooling', 'ci', 'docs']); // code under docs/ is run by hand or by an agent, not shipped
const toolingDir = (rel) => { const s = rel.split('/'); for (let k = 0; k < s.length - 1; k++) { if (s[k] === 'src') return false; if (TOOL_DIRS.has(s[k])) return true; } return false; };
// Test support named by its suffix (test-data.ts, api-test-helpers.ts, supabase-mocks.ts). Checked after the
// tooling folders, so a mocks generator under scripts/ stays tooling.
// Also harnesses, fixtures, stories and mock folders: code that exists so tests can run, used by tests on purpose.
const TEST_SUPPORT = /(^|\/|-)test-(data|helpers|utils)\.[\w.]+$|[-.]mocks\.[\w.]+$|(^|\/)mocks\.[\w.]+$|\.mock\.[\w.]+$|[-.](test-)?harness\.[\w.]+$|Test(Harness|Wrapper|Helpers?)?\.svelte$|TestHelpers?\.[\w.]+$|Story\.svelte$|[-.]fixture\.[\w.]+$|\.cases\.[\w.]+$|(^|\/)mock[-_][\w.-]+\.[\w.]+$|(^|\/)(__fixtures__|test-setup|mock-data)\//;
// A folder a shell script wipes and recreates (`out=gen/types; rm -rf "$out"; mkdir -p "$out"`) holds generated files.
const GEN_DIRS = [];
for (const p of all.filter((x) => /\.sh$/.test(x) && !SKIP.test(x))) {
  const t = read(p);
  const vars = {}, d = p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '';
  for (const m of t.matchAll(/^\s*([A-Za-z_]\w*)=["']?([\w./-]+)["']?\s*$/gm)) vars[m[1]] = m[2];
  for (const m of t.matchAll(/\brm\s+-r[f]?\s+["']?((?:\$\{?\w+\}?|[\w.-])[\w./${}-]*)["']?/g)) { const raw = /\$\{?(\w+)\}?/.test(m[1]) && m[1].match(/\$\{?(\w+)\}?/g).some((x) => !vars[x.replace(/[${}]/g, '')]) ? '' : m[1].replace(/\$\{?(\w+)\}?/g, (_, v) => vars[v]); if (raw && !raw.startsWith('/') && raw !== '.' && new RegExp('mkdir\\s+-p\\s+["\']?' + m[1].replace(/[$.{}]/g, '\\$&')).test(t)) GEN_DIRS.push(path.posix.normalize(path.posix.join(d, raw)).replace(/\/$/, '') + '/'); }
}
const category = (f) => {
  if (GEN_DIRS.some((g) => f.rel.startsWith(g))) return 'generated';
  for (const k of ['test', 'generated', 'dev', 'tooling']) if (userNf[k](f.rel)) return k;
  if (/^\s*(\/\/|#|\/\*)[^\n]*(@generated|Code generated|DO NOT EDIT|this file (?:was|is) (?:auto-?)?generated|auto-?generated (?:file|code|by))/im.test(f.text.slice(0, 600)) || /^\s*(\/\/|#|\/\*)\s*generated by\b/im.test(f.text.slice(0, 300))) return 'generated'; // `# generated by datamodel-codegen:`
  for (const k of ['test', 'generated', 'dev', 'tooling']) if (RX[k].test(f.rel)) return k;
  if (toolingDir(f.rel)) return 'tooling';
  return TEST_SUPPORT.test(f.rel) ? 'test' : '';
};
F.forEach((f) => {
  f.cat = category(f);
  f.t0 = f.cat ? 0 : -1;
  if (!f.cat && f.lang === 'rust') { let pend = false; const ls = f.text.split('\n'); for (let i = 0; i < ls.length; i++) { const ln = ls[i]; if (/^#\[cfg\(test\)\]/.test(ln)) pend = true; else if (pend && /^(pub(\([a-z]+\))?\s+)?mod\s+\w+/.test(ln)) { f.t0 = i; break; } else if (pend && ln.trim() && !/^#\[/.test(ln)) pend = false; } }
  f.nf = f.t0 < 0 ? 0 : f.lines - f.t0;
});

mark("packages");
// ── packages and manifests ──────────────────────────────────────────────────
const dirOf = (p) => { const d = path.posix.dirname(p); return d === '.' ? '' : d; };
const manifests = all.filter((p) => !SKIP.test(p) && /(^|\/)(Cargo\.toml|package\.json|go\.mod|pyproject\.toml|setup\.py)$/.test(p));
const TYPE_KEYS = new Set(['types', 'typings']);
const condLeaves = (v, types, inTypes) => typeof v === 'string' ? (inTypes === types ? [v] : []) : Array.isArray(v) ? v.flatMap((x) => condLeaves(x, types, inTypes)) : v && typeof v === 'object' ? Object.entries(v).flatMap(([k, x]) => condLeaves(x, types, inTypes || TYPE_KEYS.has(k))) : [];
const exportLeaves = (v) => [...condLeaves(v, false, false), ...condLeaves(v, true, false)];
const crates = new Map(); // snake name → { dir, src }
const npm = new Map(); // package name → { dir, entry }
const gomods = []; // { mod, dir }
const pkgDirs = new Map(); // dir → display name
let tauriCrate = null;
for (const m of manifests) {
  const dir = dirOf(m), base = path.posix.basename(m), t = read(m);
  if (base === 'Cargo.toml') { const sec = t.split(/^\[/m).find((s) => s.startsWith('package]')); const nm = sec && (sec.match(/^\s*name\s*=\s*"([^"]+)"/m) || [])[1]; if (nm) { crates.set(nm.replace(/-/g, '_'), { dir, src: (dir ? dir + '/' : '') + 'src' }); pkgDirs.set(dir, nm); if (/^\s*tauri\s*=/m.test(t)) tauriCrate = nm.replace(/-/g, '_'); } }
  else if (base === 'package.json') { const j = readJson(path.join(ROOT, m)); if (j && j.name) { const ex = j.exports, subMap = ex && typeof ex === 'object' && !Array.isArray(ex) && Object.keys(ex).some((k) => k.startsWith('.')) ? ex : null; const root = subMap ? subMap['.'] : ex; npm.set(j.name, { dir, entries: [j.source, j.module, ...condLeaves(root, false, false), j.main, ...condLeaves(root, true, false)].filter((x) => typeof x === 'string' && x), subpaths: subMap || {} }); if (!j.workspaces || dir) pkgDirs.set(dir, j.name); } }
  else if (base === 'go.mod') { const mm = t.match(/^module\s+(\S+)/m); if (mm) { gomods.push({ mod: mm[1], dir }); pkgDirs.set(dir, mm[1].split('/').pop()); } }
  else { const nm = (t.match(/^\s*name\s*=\s*["']([^"']+)/m) || [])[1]; pkgDirs.set(dir, nm || path.posix.basename(dir) || NAME); }
}

mark("build");
// ── files a package.json script names: [file, script name, run by a runner]. Every one is an entry point.
// The build tooling step below takes those a runner (node, bun, …) executes from a build, generate, seed or
// similar step; a file handed to a bundler or linter (`tsup src/index.ts`) is the product, not tooling.
const TOOL_STEPS = new Set(['gen', 'codegen', 'generate', 'build', 'lint', 'format', 'fmt', 'check', 'typecheck', 'migrate', 'seed', 'release', 'deploy', 'prepare', 'postinstall']);
const RUNNERS = new Set(['node', 'tsx', 'ts-node', 'bun', 'deno', 'python', 'python3', 'vite-node', 'esno', 'jiti']);
const scriptRuns = [];
for (const m of manifests.filter((x) => /package\.json$/.test(x))) {
  const j = readJson(path.join(ROOT, m)) || {}, d = dirOf(m);
  for (const [name, cmd] of Object.entries(j.scripts || {})) for (const seg of String(cmd).split(/&&|\|\||[;|]/)) {
    let runner = false, ran = false;
    for (const w of seg.split(/\s+/)) {
      const tok = w.replace(/^['"]|['"]$/g, ''); if (RUNNERS.has(tok)) runner = true; if (!CODE.test(tok)) continue;
      const rel = path.posix.normalize(path.posix.join(d, tok)); if (!fileSet.has(rel)) continue;
      scriptRuns.push([rel, name, runner && !ran]); if (runner) ran = true;
    }
  }
}
// Recipes in a justfile (or a `name.just` module) and Makefile run scripts too: `uv run python schemas.py` under
// `[working-directory('packages/api')]`, `cd tools && node gen.mjs`.
for (const jf of all.filter((p) => /(^|\/)(justfile|Justfile|\.justfile|[\w.-]+\.just|Makefile|makefile|GNUmakefile)$|\.sh$/.test(p) && !SKIP.test(p))) {
  const d = dirOf(jf), sh = /\.sh$/.test(jf); let recipe = sh ? path.posix.basename(jf, '.sh') : '', wd = '', setWd = '', recipeWd = '';
  for (const line of (read(jf) || '').split('\n')) {
    const sw = /^set\s+working-directory\s*:=\s*['"]([^'"]+)['"]/.exec(line); if (sw) { setWd = sw[1]; continue; }
    const at = /^\[working-directory\(\s*['"]([^'"]+)['"]\s*\)\]/.exec(line); if (at) { wd = at[1]; continue; }
    if (!sh && /^[A-Za-z_]/.test(line)) { const h = /^([A-Za-z_][\w-]*)[^:=]*:(?!=)/.exec(line); recipe = h ? h[1] : ''; recipeWd = wd || setWd; wd = ''; continue; }
    if (!recipe || (!sh && !/^\s/.test(line))) continue;
    let cwd = path.posix.join(d, recipeWd);
    for (const seg of line.split(/&&|\|\||[;|]/)) {
      const cd = /^\s*cd\s+(\S+)\s*$/.exec(seg); if (cd) { cwd = path.posix.join(cwd, cd[1]); continue; }
      let runner = false, ran = false;
      for (const w of seg.trim().split(/\s+/)) {
        const tok = w.replace(/^['"]|['"]$/g, ''); if (RUNNERS.has(tok)) runner = true; if (!CODE.test(tok)) continue;
        const rel = path.posix.normalize(path.posix.join(cwd, tok)); if (!fileSet.has(rel)) continue;
        scriptRuns.push([rel, recipe, runner && !ran]); if (runner) ran = true;
      }
    }
  }
}
// ── build tooling by convention: code generators in a library crate, xtask crates, and files that
// package.json runs from a build, lint, codegen, migration or release script
let AUTO_TOOLING = 0;
{
  const auto = new Set();
  for (const [, c] of crates) {
    const hasLib = fileSet.has(c.src + '/lib.rs');
    for (const f of F) { if (hasLib && f.rel.startsWith(c.src + '/bin/') && /gen|codegen|export|schema|bindings|xtask/i.test(path.posix.basename(f.rel))) auto.add(f.rel); if (/(^|\/)xtask$/.test(c.dir) && f.rel.startsWith(c.dir + '/')) auto.add(f.rel); }
  }
  for (const [rel, name, run] of scriptRuns) if (run && name.split(/[^a-z0-9]+/i).some((w) => TOOL_STEPS.has(w.toLowerCase()))) auto.add(rel);
  // a crate a justfile or Makefile runs from a build, lint or quality step (`clippy: cargo run -p er-lint-gate`) is tooling,
  // unless another crate depends on it at run time; with --bin, only that binary
  const QUALITY_STEPS = new Set([...TOOL_STEPS, 'clippy', 'crap', 'coverage', 'mutants', 'bench', 'audit']);
  const runtimeDeps = new Set();
  for (const [, c] of crates) { const t = read(path.posix.join(c.dir, 'Cargo.toml')); for (const sec of t.split(/^\[/m)) { const head = sec.slice(0, sec.indexOf(']')); if (!/(^|\.)dependencies$/.test(head) || /dev-dependencies$/.test(head)) continue; for (const m of sec.matchAll(/^\s*([A-Za-z_][\w-]*)\s*=/gm)) runtimeDeps.add(m[1].replace(/-/g, '_')); } }
  for (const jf of all.filter((p) => /^(justfile|Justfile|\.justfile|Makefile|makefile|GNUmakefile)$/.test(p))) {
    let recipe = ''; const text = read(jf);
    for (const line of text.split('\n')) {
      if (/^[A-Za-z_]/.test(line)) { const h = /^([A-Za-z_][\w-]*)[^:=]*:(?!=)/.exec(line); recipe = h ? h[1] : ''; continue; }
      const m = /\bcargo\s+run\b.*?(?:-p|--package)\s+([\w-]+)/.exec(line); if (!m || !recipe || !recipe.split(/[^a-z0-9]+/i).some((w) => QUALITY_STEPS.has(w.toLowerCase()))) continue;
      const name = m[1].replace(/-/g, '_'), c = crates.get(name), bin = (/--bin\s+([\w-]+)/.exec(line) || [])[1]; if (!c) continue;
      if (bin) { for (const f of [c.src + '/bin/' + bin + '.rs', c.src + '/bin/' + bin + '/main.rs']) if (fileSet.has(f)) auto.add(f); }
      else if (!runtimeDeps.has(name)) F.forEach((f) => { if (f.rel.startsWith((c.dir ? c.dir + '/' : '') + 'src/')) auto.add(f.rel); });
    }
  }
  F.forEach((f) => { if (!f.cat && auto.has(f.rel)) { f.cat = 'tooling'; f.nf = f.lines; f.t0 = 0; AUTO_TOOLING++; } });
}

mark("parts");
// ── parts ───────────────────────────────────────────────────────────────────
// A SvelteKit route group keeps its parentheses apart from a same-named folder: src/routes/(auth) → src·routes·auth-group
const slug = (s) => s.replace(/\/\(([^/()]*)\)/g, '/$1-group').replace(/^\(|\)$/g, '').replace(/[^\w.-]+/g, '·').replace(/^·|·$/g, '') || 'root';
let partOf, partsMeta = [], partSource;
if (MODEL && Array.isArray(MODEL.parts) && MODEL.parts.length) {
  partSource = 'declared';
  const ms = MODEL.parts.map((p) => ({ id: slug(p.id || p.name), name: p.name || p.id, layer: p.layer, group: p.group ? slug(p.group) : '', desc: p.description || '', kind: p.kind || '', m: anyGlob(p.paths || p.globs || []), paths: p.paths || [] }));
  // the most specific matching pattern wins (an exact path over a glob, a longer fixed prefix over a shorter one), so a
  // part listed after a broader one still gets its files; model order breaks ties
  const spec = (g) => (/[*?{[]/.test(g) ? g.replace(/[*?{[].*$/, '').length : 1000 + g.length);
  ms.forEach((p) => { p.each = (p.paths || []).map((g) => [anyGlob([g]), spec(g)]); });
  partOf = (rel) => { let best = null, score = -1; for (const p of ms) for (const [m, s] of p.each) if (s > score && m(rel)) { best = p; score = s; } return best ? best.id : 'unassigned'; };
  partsMeta = ms.map(({ id, name, layer, group, desc, kind, paths }) => ({ id, name, layer, group, desc, kind, paths }));
  ms.forEach((p) => { if (!rels.some((r) => p.m(r))) warnings.push(`Part "${p.name}" matches no files: ${JSON.stringify(p.paths)}`); });
} else {
  partSource = 'inferred';
  const dirs = [...pkgDirs.keys()].filter((d) => d !== '' || pkgDirs.size === 1).sort((a, b) => b.length - a.length);
  const inPkg = (rel) => dirs.find((d) => d === '' || rel === d || rel.startsWith(d + '/'));
  const code = F.filter((f) => !f.cat);
  const lines = (pred) => code.filter((f) => pred(f.rel)).reduce((s, f) => s + f.lines, 0) || 0;
  const total = lines(() => true) || 1;
  if (dirs.filter((d) => d !== '').length >= 2) {
    partOf = (rel) => { const d = inPkg(rel); if (d != null && d !== '') return d; const s = rel.split('/'); return s.length > 1 ? s[0] : '(root files)'; };
  } else {
    const roots = ['src', 'lib', 'app', 'pkg', 'internal', 'cmd', 'source', 'packages', 'apps', 'services'].filter((r) => lines((p) => p.startsWith(r + '/')) / total >= 0.12);
    partOf = (rel) => { const r = roots.find((x) => rel.startsWith(x + '/')); if (r) { const rest = rel.slice(r.length + 1).split('/'); return rest.length > 1 ? `${r}/${rest[0]}` : `${r} (files)`; } const s = rel.split('/'); return s.length > 1 ? s[0] : '(root files)'; };
  }
  // split a part that holds most of the code, one level at a time
  for (let round = 0; round < 3; round++) {
    const sizes = new Map(); code.forEach((f) => { const p = partOf(f.rel); sizes.set(p, (sizes.get(p) || 0) + f.lines); });
    const [big, n] = [...sizes.entries()].sort((a, b) => b[1] - a[1])[0] || [];
    if (!big || n / total < 0.6 || big.endsWith('(files)') || big.startsWith('(')) break;
    const sub = new Set(code.filter((f) => partOf(f.rel) === big).map((f) => f.rel.slice(big.length + 1).split('/')).filter((s) => s.length > 1).map((s) => s[0]));
    if (sub.size < 2) break;
    const prev = partOf; partOf = (rel) => { const p = prev(rel); if (p !== big) return p; const rest = rel.slice(big.length + 1).split('/'); return rest.length > 1 ? `${big}/${rest[0]}` : `${big} (files)`; };
  }
  // SvelteKit: each route group (src/routes/(app)) and src/routes/api is a part, and so is each src/lib/server
  // folder of 10 or more code files. Other route folders, small server folders and loose files go to "<dir> (other)".
  for (const d of all.filter((p) => /(^|\/)svelte\.config\.(js|ts|mjs|cjs)$/.test(p)).map(dirOf)) {
    const pre = d ? d + '/' : '', routes = pre + 'src/routes', server = pre + 'src/lib/server';
    if (!rels.some((r) => r.startsWith(routes + '/'))) continue;
    const nIn = new Map(); for (const r of rels) if (r.startsWith(server + '/')) { const s = r.slice(server.length + 1).split('/'); if (s.length > 1) nIn.set(s[0], (nIn.get(s[0]) || 0) + 1); }
    const own = (r, seg) => r === routes ? seg.startsWith('(') || seg === 'api' : (nIn.get(seg) || 0) >= 10;
    const prev = partOf; partOf = (rel) => { for (const r of [routes, server]) if (rel.startsWith(r + '/')) { const rest = rel.slice(r.length + 1).split('/'); return rest.length > 1 && own(r, rest[0]) ? `${r}/${rest[0]}` : `${r} (other)`; } return prev(rel); };
  }
  const ids = new Set(F.map((f) => partOf(f.rel)));
  // cap the number of parts
  let preCap = null;
  if (ids.size > 28) { const sizes = new Map(); F.forEach((f) => { const p = partOf(f.rel); sizes.set(p, (sizes.get(p) || 0) + f.lines); }); const fn = new Map(); F.forEach((f) => { const p = partOf(f.rel); fn.set(p, (fn.get(p) || 0) + f.lines - f.nf); });
    // keep the parts with the most functional code, so tests and tooling fold before production folders do
    const keep = new Set([...sizes.entries()].sort((a, b) => fn.get(b[0]) - fn.get(a[0]) || b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).slice(0, 27).map((x) => x[0])); const prev = partOf; preCap = prev; partOf = (rel) => { const p = prev(rel); return keep.has(p) ? p : '(small folders)'; }; }
  const raw = [...new Set(F.map((f) => partOf(f.rel)))];
  // Paths that match exactly a part's files, so the draft works as a model. A "(files)", "(other)" or
  // "(root files)" part lists its folders (dir/**) and its loose files by extension (dir/*.ts); "(small
  // folders)" lists the paths of each part it folded.
  const members = new Map(); F.forEach((f) => { const p = partOf(f.rel); if (!members.has(p)) members.set(p, []); members.get(p).push(f.rel); });
  const pathsFor = (p, rs) => {
    if (p === '(small folders)') { const by = new Map(); rs.forEach((r) => { const q = preCap(r); if (!by.has(q)) by.set(q, []); by.get(q).push(r); }); return [...new Set([...by].flatMap(([q, qs]) => pathsFor(q, qs)))].sort(); }
    const m = p.match(/^(.*) \((files|other)\)$/), b = p === '(root files)' ? '' : m ? m[1] : null;
    if (b == null) return [p + '/**'];
    return [...new Set(rs.map((r) => { const s = (b ? r.slice(b.length + 1) : r).split('/'), pre = b ? b + '/' : ''; return s.length > 1 ? `${pre}${s[0]}/**` : `${pre}*${path.posix.extname(r)}`; }))].sort();
  };
  partsMeta = raw.map((p) => ({ id: slug(p), name: pkgDirs.get(p) || p, paths: pathsFor(p, members.get(p)) }));
  const prev = partOf; partOf = (rel) => slug(prev(rel));
}
F.forEach((f) => { f.part = partOf(f.rel); });
if (partSource === 'declared') { const un = F.filter((f) => f.part === 'unassigned' && !f.cat).length; if (un) { warnings.push(`${un} code files match no part in architecture.json; they are grouped as "unassigned".`); partsMeta.push({ id: 'unassigned', name: 'unassigned', desc: 'Files that match no part in architecture.json.' }); } }

mark("model");
// ── model validation: names in architecture.json that point at nothing
if (MODEL) {
  const gidOf = (g) => slug(g.id || g.name), gids = new Set((MODEL.groups || []).map(gidOf)), pids = new Set(partsMeta.map((p) => p.id)), known = (x) => pids.has(slug(x)) || gids.has(slug(x)) || /^x-/.test(String(x));
  const rootL = Array.isArray(MODEL.layers) ? MODEL.layers : [], gLayers = new Map((MODEL.groups || []).map((g) => [gidOf(g), g.layers || []]));
  const layersFor = (grp) => (grp && gLayers.has(slug(grp)) ? gLayers.get(slug(grp)) : rootL);
  for (const g of (MODEL.groups || [])) { if (g.group && !gids.has(slug(g.group))) warnings.push(`Group "${g.id || g.name}" sits in group "${g.group}", which is not declared.`); const ls = layersFor(g.group); if (g.layer && ls.length && !ls.includes(g.layer)) warnings.push(`Group "${g.id || g.name}" is in layer "${g.layer}", which ${g.group ? `group "${g.group}"` : 'the model'} does not declare.`); }
  for (const p of (MODEL.parts || [])) { if (p.group && !gids.has(slug(p.group))) warnings.push(`Part "${p.id || p.name}" sits in group "${p.group}", which is not declared.`); const ls = layersFor(p.group); if (p.layer && ls.length && !ls.includes(p.layer)) warnings.push(`Part "${p.id || p.name}" is in layer "${p.layer}", which ${p.group ? `group "${p.group}"` : 'the model'} does not declare.`); }
  const r = MODEL.rules || {}, chk = (x, where) => { if (x && !known(x)) warnings.push(`${where} names "${x}", which is not a part or group.`); };
  for (const [k, v] of Object.entries(r.allowed || {})) { chk(k, 'rules.allowed'); (v || []).forEach((x) => chk(x, `rules.allowed.${k}`)); }
  (r.independent || []).forEach((x) => chk(x, 'rules.independent'));
  // an exception's "to" may name an outside system the way rules.ports does; a "path" must still match a file
  (r.exceptions || []).forEach((x, n) => { chk(x.from, `rules.exceptions[${n}].from`); if (!/^(network|disk|ipc|process:.+|service:.+)$/.test(x.to || '')) chk(x.to, `rules.exceptions[${n}].to`); if (x.path) { const re = globRe(x.path, true); if (!all.some((p) => re.test(p))) warnings.push(`rules.exceptions[${n}].path "${x.path}" matches no file.`); } });
  for (const [k, v] of Object.entries(r.ports || {})) { chk(v, `rules.ports["${k}"]`); if (!/^(network|disk|ipc|process:.+|service:.+)$/.test(k)) warnings.push(`rules.ports key "${k}" should be network, disk, ipc, process:<command> or service:<name>.`); }
  (MODEL.flows || []).forEach((fl) => (fl.steps || []).forEach((s) => { chk(s[0], `flow "${fl.name}"`); chk(s[1], `flow "${fl.name}"`); }));
}

mark("resolution");
// ── resolution indexes ──────────────────────────────────────────────────────
// Rust: crate → module path → file
const crateOfFile = (rel) => { let best = null; for (const [nm, c] of crates) if (rel.startsWith(c.src + '/') && (!best || c.src.length > crates.get(best).src.length)) best = nm; return best; };
const rsMod = {};
F.forEach((f, i) => { if (f.lang !== 'rust') return; const c = crateOfFile(f.rel); if (!c) return; const segs = f.rel.slice(crates.get(c).src.length + 1).replace(/\.rs$/, '').split('/'); if (['mod', 'lib', 'main'].includes(segs[segs.length - 1])) segs.pop(); f.crate = c; f.mod = segs; (rsMod[c] = rsMod[c] || {})[segs.join('::')] = i; });
// Comments always go; string contents go when blankStrings is set. Newlines and
// offsets are kept, so line numbers still point at the source.
const RX_PREV = new Set('(,=:[!&|?{};+-*%~^');
const RX_WORDS = new Set(['return', 'typeof', 'instanceof', 'in', 'of', 'new', 'delete', 'void', 'throw', 'case', 'do', 'else', 'yield', 'await']);
function regexEnd(t, i, rx) {
  let k = i - 1; while (k >= 0 && /\s/.test(t[k])) k--;
  if (k >= 0) {
    const p = t[k];
    if (/[\w$]/.test(p)) { let s = k; while (s > 0 && /[\w$]/.test(t[s - 1])) s--; if (!RX_WORDS.has(t.slice(s, k + 1)) || t[s - 1] === '.') return -1; }
    else if (!RX_PREV.has(p) && !(p === '>' && t[k - 1] === '=')) return -1;
  }
  let cls = false, j = i + 1;
  if (i < rx.failEnd) {
    for (; j < t.length; j++) { const c = t[j]; if (c === '\n') return -1; if (c === '\\') { if (t[j + 1] === '\n') return -1; j++; continue; } if (c === '/') return j + 1; if (c === '[' || c === ']') return -1; }
    return -1;
  }
  for (; j < t.length; j++) {
    const c = t[j];
    if (c === '\n') break;
    if (c === '\\') { if (t[j + 1] === '\n') break; j++; continue; }
    if (cls) { if (c === ']') cls = false; } else if (c === '[') cls = true; else if (c === '/') return j + 1;
  }
  rx.failEnd = j;
  return -1;
}
function codeOnly(t, lang, blankStrings) {
  const out = [], n = t.length, blank = (s) => s.replace(/[^\n]/g, ' '), rx = { failEnd: -1 };
  let i = 0, run = 0; // run: start of the plain text not yet copied
  const flush = () => { if (run < i) out.push(t.slice(run, i)); };
  while (i < n) {
    const c = t.charCodeAt(i);
    // fast path: anything that cannot start a comment or a string
    if (c !== 47 && c !== 35 && c !== 34 && c !== 39 && c !== 96 && c !== 114) { i++; continue; }
    const ch = t[i], d = t[i + 1];
    if (lang !== 'python' && ch === '/' && d === '/') { flush(); let j = t.indexOf('\n', i); if (j < 0) j = n; out.push(' '.repeat(j - i)); i = run = j; continue; }
    if (lang !== 'python' && ch === '/' && d === '*') { flush(); let j = t.indexOf('*/', i + 2); j = j < 0 ? n : j + 2; out.push(blank(t.slice(i, j))); i = run = j; continue; }
    if (lang === 'js' && ch === '/') { const j = regexEnd(t, i, rx); if (j > 0) { flush(); out.push(blankStrings ? '/' + blank(t.slice(i + 1, j - 1)) + '/' : t.slice(i, j)); i = run = j; continue; } }
    if (lang === 'python' && ch === '#') { flush(); let j = t.indexOf('\n', i); if (j < 0) j = n; out.push(' '.repeat(j - i)); i = run = j; continue; }
    if (lang === 'rust' && ch === 'r' && /^r#*"/.test(t.slice(i, i + 12)) && !/\w/.test(t[i - 1] || '')) {
      flush(); const hs = t.slice(i + 1).match(/^#*/)[0], end = '"' + hs, j0 = i + 2 + hs.length;
      let j = t.indexOf(end, j0); j = j < 0 ? n : j + end.length;
      out.push(blankStrings ? t.slice(i, j0) + blank(t.slice(j0, Math.max(j0, j - end.length))) + t.slice(Math.max(j0, j - end.length), j) : t.slice(i, j)); i = run = j; continue;
    }
    const rustChar = lang === 'rust' && ch === "'" && /^'(\\.|[^\\'\n])'/.test(t.slice(i, i + 4));
    if (ch === '"' || rustChar || (lang !== 'rust' && (ch === "'" || ch === '`'))) {
      flush(); const triple = lang === 'python' && t.startsWith(ch.repeat(3), i), q = triple ? ch.repeat(3) : ch;
      let j = i + q.length;
      while (j < n) { if (t[j] === '\\') { j += 2; continue; } if (t.startsWith(q, j)) { j += q.length; break; } if (!triple && ch !== '`' && lang !== 'rust' && t[j] === '\n') break; j++; }
      const a = i + q.length, b = Math.max(a, j - q.length);
      out.push(blankStrings ? t.slice(i, a) + blank(t.slice(a, b)) + t.slice(b, j) : t.slice(i, j)); i = run = j; continue;
    }
    i++;
  }
  flush();
  return out.join('');
}
F.forEach((f) => { f.code = f.lang === 'rust' || f.lang === 'python' ? codeOnly(f.text, f.lang, true) : codeOnly(f.text, f.lang, false); });
// Rust cfg gates that build an item only for tests: cfg(test), a feature named for tests (test-support, testing),
// any(...) of those, or all(...) with one of them. not(test) and any(unix, test) are also built outside tests.
const TEST_WORDS = new Set(['test', 'tests', 'testing']);
const splitTop = (s) => { const out = []; let d = 0, q = false, a = 0; for (let i = 0; i < s.length; i++) { const c = s[i]; if (c === '"') q = !q; else if (!q && c === '(') d++; else if (!q && c === ')') d--; else if (!q && c === ',' && d === 0) { out.push(s.slice(a, i)); a = i + 1; } } out.push(s.slice(a)); return out.map((x) => x.trim()).filter(Boolean); };
function cfgTestOnly(e) {
  e = e.trim(); if (e === 'test') return true;
  const fm = /^feature\s*=\s*"([^"]+)"$/.exec(e); if (fm) return fm[1].split(/[-_]/).some((w) => TEST_WORDS.has(w));
  const m = /^(any|all)\s*\(([\s\S]*)\)$/.exec(e); if (!m) return false;
  const args = splitTop(m[2]); return m[1] === 'any' ? args.length > 0 && args.every(cfgTestOnly) : args.some(cfgTestOnly);
}
// whether a run of attributes holds a cfg that builds the item only for tests
const testGated = (attrs) => { for (const m of attrs.matchAll(/#\[cfg\(/g)) { let d = 1, i = m.index + m[0].length; const a = i; for (; i < attrs.length && d; i++) { if (attrs[i] === '(') d++; else if (attrs[i] === ')') d--; } if (cfgTestOnly(attrs.slice(a, i - 1))) return true; } return false; };
// Rust inline modules: which `mod x { }` each line sits in, and whether that block is test code
function innerMods(f) {
  if (f.lang !== 'rust') return;
  const C = f.code, mods = [[]], test = [0]; let depth = 0, line = 0; const stack = [];
  for (let i = 0; i < C.length; i++) {
    const c = C[i];
    if (c === '\n') { line++; mods[line] = stack.map((s) => s.name); test[line] = stack.some((s) => s.test) ? 1 : 0; continue; }
    if (c === '{') { depth++; const pre = C.slice(Math.max(0, i - 160), i), m = pre.match(/\bmod\s+([A-Za-z_]\w*)\s*$/); if (m) { const attr = f.text.slice(Math.max(0, i - 160), i); stack.push({ name: m[1], depth, test: m[1] === 'tests' || testGated((attr.match(/((?:#\[[^\]]*\]\s*)+)(?:pub(?:\([^)]*\))?\s*)?mod\s+\w+\s*$/) || [])[1] || '') }); } }
    else if (c === '}') { if (stack.length && stack[stack.length - 1].depth === depth) stack.pop(); depth--; }
  }
  // other items gated on a test-only cfg (a `use`, a fn, an impl): their lines are test code too
  // 0-based line of a position, from line starts built once per file (slicing per match made big files quadratic)
  const T = f.text; let LS = null;
  const lineOf = (p) => { if (!LS) { LS = [0]; for (let q = 0; q < T.length; q++) if (T.charCodeAt(q) === 10) LS.push(q + 1); } let lo = 0, hi = LS.length - 1; while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (LS[mid] <= p) lo = mid; else hi = mid - 1; } return lo; };
  for (const m of C.matchAll(/#\[cfg\(/g)) {
    let d = 1, j = m.index + m[0].length; for (; j < C.length && d; j++) { if (C[j] === '(') d++; else if (C[j] === ')') d--; }
    if (!cfgTestOnly(T.slice(m.index + m[0].length, j - 1))) continue; // the original text: the code copy blanks the feature name
    let k = j; while (k < C.length && /[\s\]]/.test(C[k])) k++; while (C.startsWith('#[', k)) { k = C.indexOf(']', k) + 1; while (k < C.length && /\s/.test(C[k])) k++; }
    if (/^(pub(\([^)]*\))?\s+)?mod\s/.test(C.slice(k, k + 40))) continue; // modules are handled above
    const semi = C.indexOf(';', k), brace = C.indexOf('{', k); let end;
    if (semi >= 0 && (brace < 0 || semi < brace)) end = semi; else if (brace >= 0) { let b = 1; end = brace + 1; for (; end < C.length && b; end++) { if (C[end] === '{') b++; else if (C[end] === '}') b--; } } else continue;
    for (let L = lineOf(m.index); L <= lineOf(end); L++) test[L] = 1;
  }
  f.modsAt = mods; f.testAt = test;
  if (!f.cat) f.nf = test.reduce((s, x) => s + x, 0);
}
F.forEach(innerMods);
const isTestLine = (f, line) => (f.cat ? true : f.testAt ? !!f.testAt[line - 1] : false);

const rsReexp = {}; // crate → module key → name → raw path
F.forEach((f) => { if (f.lang !== 'rust' || !f.crate) return; for (const m of f.code.matchAll(/\bpub(?:\([^)]*\))?\s+use\s+([^;]+);/g)) for (const p of expandUse(m[1])) { const nm = p.split('::').pop(); if (!nm || nm === '*') continue; const k = f.mod.join('::'); ((rsReexp[f.crate] = rsReexp[f.crate] || {})[k] = rsReexp[f.crate][k] || {})[nm] = { f, p }; } });
const resolveRs = (f, full, depth = 0, inner = null) => {
  const segs = full.split('::'); let head = segs.shift(), crate = f.crate, base = [];
  const here = (f.mod || []).concat(inner || []); // code in `mod tests` sits one module deeper
  if (head === 'crate') { if (!crate) return null; } else if (head === 'self') { base = here.slice(); } else if (head === 'super') { base = here.slice(0, -1); while (segs[0] === 'super') { segs.shift(); base.pop(); } } else if (rsMod[head]) crate = head; else return null;
  const idx = rsMod[crate]; if (!idx) return null; const all2 = base.concat(segs);
  for (let k = all2.length; k >= 0; k--) { const hit = idx[all2.slice(0, k).join('::')]; if (hit != null && k < all2.length && depth < 4) { const rx = ((rsReexp[crate] || {})[all2.slice(0, k).join('::')] || {})[all2[k]]; if (rx) { const p2 = rx.p.replace(/^::/, ''), r2 = resolveRs(rx.f, /^(crate|self|super)\b/.test(p2) || rsMod[p2.split('::')[0]] ? p2 : 'self::' + p2, depth + 1); if (r2) { // a name another crate re-exports counts against the crate named in the path; where it is defined is kept apart
        if (depth === 0 && f.crate !== crate && F[r2.i].crate !== crate) return { i: hit, sym: all2.slice(Math.max(0, k - 1)).slice(-2).join('::') || '(module)', def: r2.i }; return r2; } } } if (hit != null) return { i: hit, sym: all2.slice(Math.max(0, k - 1)).slice(-2).join('::') || '(module)' }; }
  return null;
};
function expandUse(s) { s = s.replace(/\s+as\s+[A-Za-z_]\w*/g, '').replace(/\s+/g, ''); const out = []; (function go(pre, str) { let depth = 0, cur = ''; const parts = []; for (const ch of str) { if (ch === '{') depth++; if (ch === '}') depth--; if (ch === ',' && depth === 0) { parts.push(cur); cur = ''; } else cur += ch; } if (cur) parts.push(cur); for (const p of parts) { const i = p.indexOf('{'); if (i < 0) { let q = p; if (q === 'self' || q === '*') q = ''; out.push(pre + (q ? (pre ? '::' : '') + q : '')); } else { const head = p.slice(0, i).replace(/::$/, ''), inner = p.slice(i + 1, p.lastIndexOf('}')); go(pre + (pre && head ? '::' : '') + head, inner); } } })('', s); return out.map((x) => x.replace(/::\*$/, '')); };

// JS/TS: tsconfig paths, svelte $lib, workspace packages
const tsconfigs = all.filter((p) => !SKIP.test(p) && /(^|\/)(tsconfig|jsconfig)(\.[\w-]+)?\.json$/.test(p)).map((p) => { const j = readJson(path.join(ROOT, p)) || {}; const co = j.compilerOptions || {}; return { dir: dirOf(p), base: co.baseUrl || '.', paths: co.paths || {} }; }).filter((t) => Object.keys(t.paths).length);
// a SvelteKit app: the folder of a svelte.config, or of a package.json that depends on @sveltejs/kit (the config is optional,
// and $lib still means src/lib)
const svelteDirs = [...new Set(all.filter((p) => /(^|\/)svelte\.config\.(js|ts|mjs|cjs)$/.test(p)).map(dirOf).concat(all.filter((p) => /(^|\/)package\.json$/.test(p) && !SKIP.test(p) && /"@sveltejs\/kit"/.test(read(p) || '')).map(dirOf)))];
// import.meta.glob('./x/*.ts') and its array form: every file the patterns match is an import. A leading /
// is the Vite root (the folder with vite.config or svelte.config); aliases such as $lib are not followed.
const viteDirs = all.filter((p) => /(^|\/)(vite|vitest|svelte)\.config\.(js|ts|mjs|cjs|mts)$/.test(p)).map(dirOf);
const globHits = new Map();
const resolveGlob = (rel, pats) => {
  const key = dirOf(rel) + '\0' + pats.join('\0'); if (globHits.has(key)) return globHits.get(key);
  // aliases resolve as imports do: $lib through svelte.config's folder, then tsconfig paths
  const alias = (p) => {
    if (p === '$lib' || p.startsWith('$lib/')) { const d = near(svelteDirs, rel); if (d != null) return path.posix.join(d, 'src/lib', p.slice(4)); }
    for (const t of tsconfigs.filter((x) => x.dir === '' || rel.startsWith(x.dir + '/')).sort((a, b) => b.dir.length - a.dir.length)) for (const [pat, targets] of Object.entries(t.paths)) {
      const star = pat.indexOf('*'), pre = star < 0 ? pat : pat.slice(0, star); if (star < 0 ? p !== pat : !p.startsWith(pre)) continue;
      if (targets[0]) return path.posix.join(t.dir, t.base, targets[0].replace('*', star < 0 ? '' : p.slice(pre.length)));
    }
    return null;
  };
  const abs = (p) => p.startsWith('/') ? path.posix.join(near(viteDirs, rel) ?? '', p.slice(1)) : p.startsWith('.') ? path.posix.join(dirOf(rel), p) : alias(p);
  const pos = [], neg = [];
  for (const p of pats) { const neg1 = p.startsWith('!'), a = abs(neg1 ? p.slice(1) : p); if (a == null) continue; for (const g of expandBraces(a)) (neg1 ? neg : pos).push(globRe(path.posix.normalize(g), true)); }
  const hits = pos.length ? rels.filter((r) => pos.some((x) => x.test(r)) && !neg.some((x) => x.test(r))).map((r) => fileSet.get(r)) : [];
  globHits.set(key, hits); return hits;
};
const JS_EXT = ['', '.ts', '.tsx', '.mts', '.cts', '.js', '.jsx', '.mjs', '.cjs', '.svelte', '.vue', '.astro', '.svelte.ts', '.svelte.js'];
const findFile = (base) => { base = path.posix.normalize(base).replace(/^\.\//, ''); const cands = []; for (const e of JS_EXT) cands.push(base + e); for (const e of JS_EXT.slice(1)) cands.push(base + '/index' + e); if (/\.(js|jsx|mjs|cjs)$/.test(base)) { const s = base.replace(/\.(js|jsx|mjs|cjs)$/, ''); for (const e of ['.ts', '.tsx', '.mts', '.cts']) cands.push(s + e); } for (const c of cands) if (fileSet.has(c)) return fileSet.get(c); return null; };
const toSrc = (t) => { const m = /^(?:dist|build|lib|out)\/(.+?)(?:\.d)?\.[mc]?[jt]sx?$/.exec(t); return m ? ['src/' + m[1]] : []; };
const pkgFile = (dir, targets) => { for (const t0 of targets) { const t = t0.replace(/^\.\//, ''); for (const c of [t, ...toSrc(t)]) { const hit = findFile(path.posix.join(dir, c)); if (hit != null) return hit; } } return null; };
const subTargets = (map, sub) => {
  const key = './' + sub; if (Object.hasOwn(map, key)) return map[key] === null ? null : exportLeaves(map[key]);
  let best = null;
  for (const [k, v] of Object.entries(map)) { const star = k.indexOf('*'); if (star < 0 || k.indexOf('*', star + 1) >= 0) continue; const pre = k.slice(0, star), post = k.slice(star + 1); if (key.length >= k.length && key.startsWith(pre) && key.endsWith(post) && (!best || pre.length > best[0].length || (pre.length === best[0].length && k.length > best[2]))) best = [pre, v, k.length, key.slice(pre.length, key.length - post.length)]; }
  if (!best) return []; if (best[1] === null) return null;
  return exportLeaves(best[1]).map((x) => x.split('*').join(best[3]));
};
const near = (list, rel) => list.filter((d) => d === '' || rel.startsWith(d + '/')).sort((a, b) => b.length - a.length)[0];
const resolveJs = (rel, spec) => {
  if (spec.startsWith('.')) return findFile(path.posix.join(dirOf(rel), spec));
  if (spec.startsWith('/')) return findFile(spec.slice(1));
  const tcs = tsconfigs.filter((t) => t.dir === '' || rel.startsWith(t.dir + '/')).sort((a, b) => b.dir.length - a.dir.length);
  for (const t of tcs) for (const [pat, targets] of Object.entries(t.paths)) { const star = pat.indexOf('*'); const pre = star < 0 ? pat : pat.slice(0, star); if (star < 0 ? spec !== pat : !spec.startsWith(pre)) continue; const rest = star < 0 ? '' : spec.slice(pre.length); for (const tg of targets) { const hit = findFile(path.posix.join(t.dir, t.base, tg.replace('*', rest))); if (hit != null) return hit; } }
  if (spec === '$lib' || spec.startsWith('$lib/')) { const d = near(svelteDirs, rel); if (d != null) return findFile(path.posix.join(d, 'src/lib', spec.slice(4))); }
  for (const [nm, p] of npm) if (spec === nm || spec.startsWith(nm + '/')) { const sub = spec.slice(nm.length + 1); if (sub) { const st = subTargets(p.subpaths, sub); return st === null ? null : pkgFile(p.dir, [...st, sub]); } return pkgFile(p.dir, [...p.entries, 'src/index', 'index']); }
  return null;
};

// Python: module name → file, under every plausible root
const pyRoots = new Set(['']); for (const [d] of pkgDirs) { pyRoots.add(d); pyRoots.add(d ? d + '/src' : 'src'); }
const pyMod = new Map();
F.forEach((f, i) => { if (f.lang !== 'python') return; for (const r of pyRoots) { if (r && !f.rel.startsWith(r + '/')) continue; const m = f.rel.slice(r ? r.length + 1 : 0).replace(/\.py$/, '').replace(/\/__init__$/, '').split('/').join('.'); if (!pyMod.has(m)) pyMod.set(m, i); } });
const pyModOf = (f) => { for (const r of [...pyRoots].sort((a, b) => b.length - a.length)) if (!r || f.rel.startsWith(r + '/')) return f.rel.slice(r ? r.length + 1 : 0).replace(/\.py$/, '').split('/'); return f.rel.replace(/\.py$/, '').split('/'); };
const resolvePy = (mod) => { const s = mod.split('.'); for (let k = s.length; k > 0; k--) { const hit = pyMod.get(s.slice(0, k).join('.')); if (hit != null) return hit; } return null; };

// Go: import path → a representative file in that package
const goPkg = new Map();
F.forEach((f, i) => { if (f.lang !== 'go' || /_test\.go$/.test(f.rel)) return; const d = dirOf(f.rel); if (!goPkg.has(d)) goPkg.set(d, []); goPkg.get(d).push(i); });
const resolveGo = (imp) => { const m = gomods.filter((g) => imp === g.mod || imp.startsWith(g.mod + '/')).sort((a, b) => b.mod.length - a.mod.length)[0]; if (!m) return null; const d = path.posix.join(m.dir, imp.slice(m.mod.length + 1)).replace(/^\.\/?/, ''); const fs2 = goPkg.get(d === '.' ? '' : d); if (!fs2) return null; const base = path.posix.basename(d); return fs2.find((i) => path.posix.basename(F[i].rel) === base + '.go') ?? fs2.find((i) => /\/doc\.go$/.test(F[i].rel)) ?? fs2.slice().sort((a, b) => F[a].rel.localeCompare(F[b].rel))[0]; };

// in-repo IPC targets (Tauri / Electron)
const tauriEntry = tauriCrate && (rsMod[tauriCrate] ? rsMod[tauriCrate][''] : null);
const electronMain = F.findIndex((f) => f.lang === 'js' && /\bipcMain\.(handle|on)\(/.test(f.text));

mark("Rust");
// ── Rust module declarations: `mod x;` and `#[path = "..."] mod x;`. A module declared inside
// test code is test code, and so is everything it declares in turn.
const declared = new Set(), declaredFiles = new Set();
{
  const decls = []; // [declaring file, line, target file]
  F.forEach((f, i) => {
    if (f.lang !== 'rust' || !f.crate) return;
    for (const m of f.code.matchAll(/(?:^|[;{}\s])(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)\s*;/g)) {
      const ln = f.code.slice(0, m.index + m[0].length - 1).split('\n').length, inner = (f.modsAt && f.modsAt[ln - 1]) || [], key = (f.mod || []).concat(inner, [m[1]]).join('::');
      declared.add(f.crate + '::' + key);
      const attr = f.text.slice(Math.max(0, m.index - 240), m.index + 1).match(/#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?$/);
      let to = null;
      if (attr) { to = fileSet.get(path.posix.normalize(path.posix.join(dirOf(f.rel), attr[1]))); if (to != null) declaredFiles.add(to); }
      else to = (rsMod[f.crate] || {})[key];
      const attrs = (f.text.slice(Math.max(0, m.index - 240), m.index + 1).match(/((?:#\[[^\]]*\]\s*)+)(?:pub(?:\([^)]*\))?\s+)?$/) || [])[1] || '';
      if (to != null) decls.push([i, ln, to, testGated(attrs)]);
    }
  });
  for (let changed = true, n = 0; changed && n < 10; n++) {
    changed = false;
    for (const [i, ln, to, cfgTest] of decls) { const g = F[to]; const fromTest = F[i].cat === 'test' || (!F[i].cat && F[i].testAt && !!F[i].testAt[ln - 1]);
      if ((cfgTest || fromTest) && !g.cat) { g.cat = 'test'; g.nf = g.lines; changed = true; } }
  }
}

mark("scan");
// ── scan ────────────────────────────────────────────────────────────────────
const EXT = new Map();
const ext = (id, name, kind) => { if (!EXT.has(id)) EXT.set(id, { id, name, ext: kind }); return id; };
const OPENER = /^(open|xdg-open|explorer(\.exe)?|start|gio|wslview|rundll32(\.exe)?)$/;
const KILLER = /^(kill|pkill|killall|taskkill(\.exe)?)$/;
const procId = (cmd) => OPENER.test(cmd || '') ? ext('x-proc-os-open', 'OS opener', 'subprocess') : KILLER.test(cmd || '') ? ext('x-proc-os-kill', 'OS process control', 'subprocess') : ext('x-proc-' + (cmd || 'dynamic').replace(/[^\w.-]/g, '_').slice(0, 40), cmd ? cmd : 'other processes', 'subprocess');
const E = new Map();
const lineIndex = (text) => { const a = [0]; for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) a.push(i + 1); return a; };
const lineAt = (idx, pos) => { let lo = 0, hi = idx.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; if (idx[m] <= pos) lo = m; else hi = m - 1; } return lo + 1; };
let CUR = null;
// typeOnly: an `import type` or `{ type X }` reference, which the compiler erases. Counted per edge (typeRefs).
const add = (i, to, kind, sym, line, typeOnly = 0) => {
  if (to == null || to === i) return; const f = F[i], nf = isTestLine(f, line) ? 1 : 0, M = CUR || E;
  const k = `${i}|${to}|${kind}|${nf}`; let e = M.get(k); if (!e) { e = { i, to, kind, nf, w: 0, typeRefs: 0, s: new Map(), l: [] }; M.set(k, e); }
  e.w++; if (typeOnly) e.typeRefs++; e.s.set(sym, (e.s.get(sym) || 0) + 1); if (e.l.length < 3) e.l.push(line);
};
const writers = new Map();
const write = (i, line) => { const f = F[i], nf = isTestLine(f, line); if (!CUR) { const w = writers.get(i) || [0, 0]; w[nf ? 1 : 0]++; writers.set(i, w); } add(i, ext('x-disk', 'files on disk', 'on disk'), 'fs', 'file write', line); };
const net = (i, line, sym) => add(i, ext('x-net', 'network', 'network'), 'net', sym, line);
// Outside services reached through an SDK. A bare import of one of these packages is a dependency on that service.
const SDK = [
  [/^@supabase\/|^supabase$/, 'supabase', 'Supabase'], [/^stripe$|^@stripe\//, 'stripe', 'Stripe'], [/^firebase(-admin)?$|^@firebase\//, 'firebase', 'Firebase'],
  [/^@aws-sdk\/|^aws-sdk$|^boto3$|^botocore$|^aws_sdk_|^github\.com\/aws\//, 'aws', 'AWS'], [/^@google-cloud\/|^google\.cloud|^cloud\.google\.com\//, 'gcp', 'Google Cloud'],
  [/^@prisma\/client$|^drizzle-orm|^pg$|^postgres$|^mysql2?$|^mongodb$|^mongoose$|^better-sqlite3$|^kysely$|^typeorm$|^sequelize$|^knex$|^psycopg2?$|^sqlalchemy$|^asyncpg$|^pymongo$|^sqlx$|^diesel$|^tokio_postgres$|^rusqlite$|^sea_orm$|^database\/sql$|^gorm\.io\/|^github\.com\/jackc\/pgx/, 'database', 'database'],
  [/^redis$|^ioredis$|^@upstash\/redis$/, 'redis', 'Redis'], [/^openai$|^@anthropic-ai\/|^anthropic$|^@google\/generative-ai$|^async_openai$/, 'llm', 'AI model APIs'],
  [/^resend$|^@sendgrid\/|^nodemailer$|^postmark$|^mailgun|^lettre$/, 'email', 'email'], [/^twilio$/, 'sms', 'Twilio'],
  [/^@sentry\/|^sentry_sdk$|^sentry$/, 'sentry', 'Sentry'], [/^posthog|^@posthog\/|^mixpanel|^@segment\//, 'analytics', 'analytics'], [/^@octokit\/|^octokit$/, 'github-api', 'GitHub API'],
];
// Tables and database functions reached through supabase-js: .from('table') and .rpc('fn'). Only when a
// package.json depends on @supabase/*, since .from('x') means other things elsewhere. When the repo has SQL,
// a name counts only if a CREATE TABLE, VIEW or FUNCTION declares it.
const usesSupabase = manifests.some((m) => /package\.json$/.test(m) && /"@supabase\/(supabase-js|ssr)"/.test(read(m)));
const sqlNames = new Set();
if (usesSupabase) for (const p of all.filter((x) => /\.sql$/.test(x) && !SKIP.test(x))) for (const m of read(p).matchAll(/\bcreate\s+(?:or\s+replace\s+)?(?:table|view|materialized\s+view|function)\s+(?:if\s+not\s+exists\s+)?(?:"?\w+"?\.)?"?(\w+)"?/gi)) sqlNames.add(m[1].toLowerCase());
const NOT_TABLE = new Set(['storage', 'Array', 'Buffer', 'Uint8Array', 'Uint16Array', 'Uint32Array', 'Int8Array', 'Int16Array', 'Int32Array', 'Float32Array', 'Float64Array', 'Set', 'Map', 'Object', 'String', 'Readable', 'Observable', 'Iterator']);
const tables = []; // [file, name, read | write | call, line, test]
// `import type { SupabaseClient }` or `import { type PostgrestError }` names the SDK's types and calls nothing
const typeOnlyImport = (allType, names) => !!allType || (!!names && /^\s*\{/.test(names) && names.replace(/[{}]/g, '').split(',').map((s) => s.trim()).filter(Boolean).every((s) => /^type\s/.test(s)));
const sdkOf = (spec) => { for (const [re, id, name] of SDK) if (re.test(spec)) return ext('x-svc-' + id, name, 'service'); return null; };


// [from, via, defined in, references]: names used through another crate's re-export
const reexports = new Map();
const addRs = (i, r, line) => { add(i, r.i, 'import', r.sym, line); if (r.def != null) { const k = i + '|' + r.i + '|' + r.def; reexports.set(k, (reexports.get(k) || 0) + 1); } };
// A literal same-origin URL (`fetch("/api/x")`, `fetch(\`/api/files/${id}\`)`, `fetch("?/save")`) reaches the app's own
// server, not an outside system. In a SvelteKit app it resolves to the route's +server file, or to the page's own
// +page.server form actions; a request to its own backend is recorded as an ipc call to that file.
const svRoutes = svelteDirs.map((d) => { const base = (d ? d + '/' : '') + 'src/routes/'; return { base, list: rels.filter((p) => p.startsWith(base) && /(^|\/)\+server\.(ts|js)$/.test(p)).map((p) => ({ file: p, segs: p.slice(base.length).split('/').slice(0, -1).filter((s) => !/^\(.*\)$/.test(s)) })) }; });
const routeMatch = (rs, us) => { let k = 0; for (; k < rs.length; k++) { const r = rs[k]; if (/^\[\.\.\./.test(r)) return 1; if (/^\[\[/.test(r)) { if (k >= us.length) continue; } else if (k >= us.length) return 0; if (/^\[/.test(r)) continue; if (us[k] !== r) return 0; } return k === us.length ? 2 : 0; };
// A URL built by a helper (`fetch(lectureVoiceSampleHref(v))`, `const href = attachmentFileHref(id)`) is same-origin when
// the helper, in this file or the module it is imported from, returns a literal path (one wrapper call allowed:
// `appPath(\`/api/x\`)`). A helper that only prefixes its argument with a base that is '' (`apiUrl(path)` returning
// `\`${getApiBase()}${path}\`` with `getApiBase() { return ''; }`) passes a literal path argument through.
const SAME_ORIGIN = Symbol('same origin, route unknown');
const findDef = (rel, text, name) => {
  const esc = name.replace(/\$/g, '\\$'), re = new RegExp('(?:function\\s+' + esc + '\\b|(?:const|let)\\s+' + esc + '\\s*[:=])');
  const at = re.exec(text || ''); if (at) return { rel, text, body: text.slice(at.index, at.index + 900) };
  const im = new RegExp('import\\s*\\{[^}]*\\b' + esc + '\\b[^}]*\\}\\s*from\\s*[\'"]([^\'"]+)[\'"]').exec(text || ''); if (!im) return null;
  const to = resolveJs(rel, im[1]); if (to == null) return null; const t2 = F[to].text || '', at2 = re.exec(t2); return at2 ? { rel: F[to].rel, text: t2, body: t2.slice(at2.index, at2.index + 900) } : null;
};
const literalOf = (rel, text, name, depth = 0) => {
  const d = findDef(rel, text, name); if (!d || depth > 2) return null;
  // a constant counts only when its own value is a literal; only a function definition is searched for its return
  const lit = /^[^=]*=\s*(['"`])([^'"`]*)\1/.exec(d.body); if (lit) return lit[2];
  if (!/^function\b|^(?:const|let)\s+[\w$]+\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[\w$]+\s*=>)/.test(d.body)) return null;
  const r = /(?:\breturn\s*|=>\s*)(?:[A-Za-z_$][\w$]*\s*\(\s*)?(['"`])([^'"`]*)/.exec(d.body); return r ? r[2] : null;
};
const fnReturnsPath = (rel, text, name, arg) => {
  const d = findDef(rel, text, name); if (!d) return null;
  const p = (/\(\s*([A-Za-z_$][\w$]*)/.exec(d.body) || [])[1];
  const pass = p && new RegExp('(?:\\breturn\\s*|=>\\s*)`\\$\\{\\s*([A-Za-z_$][\\w$]*)(\\(\\))?\\s*\\}\\$\\{\\s*' + p.replace(/\$/g, '\\$') + '\\s*\\}`').exec(d.body);
  if (pass) { const base = literalOf(d.rel, d.text, pass[1], 1); return base === '' ? (arg != null ? arg : SAME_ORIGIN) : null; }
  if (!/^function\b|^(?:const|let)\s+[\w$]+\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[\w$]+\s*=>)/.test(d.body)) return null;
  const r = /(?:\breturn\s*|=>\s*)(?:[A-Za-z_$][\w$]*\s*\(\s*)?(['"`])([^'"`]*)/.exec(d.body); return r ? r[2] : null;
};
// A fetched name that is an alias, a parameter of a function in the same file, or a Svelte component prop: follow it to the
// values passed in (`poll(href)` ← `const href = statusHref` ← `<LectureAudioStatus statusHref={lectureAudioStatusHref(id)}>`)
const traceName = (rel, text, name, depth = 0) => {
  if (depth > 3 || !text) return null; const esc = name.replace(/\$/g, '\\$');
  const lit = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([\'"`])([^\'"`]*)\\1').exec(text); if (lit) return lit[2];
  const call = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*\\(\\s*(?:([\'"`])([^\'"`]*)\\2)?').exec(text); if (call) return fnReturnsPath(rel, text, call[1], call[3] ?? null);
  const alias = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*;').exec(text); if (alias && alias[1] !== name) return traceName(rel, text, alias[1], depth + 1);
  const fn = new RegExp('function\\s+([A-Za-z_$][\\w$]*)\\s*\\(\\s*' + esc + '\\b').exec(text);
  if (fn) { const vals = [...text.matchAll(new RegExp('\\b' + fn[1].replace(/\$/g, '\\$') + '\\(\\s*([A-Za-z_$][\\w$]*)\\s*\\)', 'g'))].filter((m) => m.index !== fn.index + fn[0].indexOf(fn[1])).map((m) => (m[1] === name ? null : traceName(rel, text, m[1], depth + 1))); return vals.length && vals.every((v) => typeof v === 'string' && v.startsWith('/')) ? vals[0] : null; }
  if (/\.svelte$/.test(rel) && new RegExp('\\$props\\(\\)').test(text) && new RegExp('[{,\\s]' + esc + '\\s*[=,}:]').test(text.slice(0, text.indexOf('$props()')))) {
    const comp = path.posix.basename(rel, '.svelte'), vals = [];
    for (const g of F) {
      if (g.lang !== 'js' || !g.text || g.rel === rel || !g.text.includes('<' + comp)) continue;
      for (const m of g.text.matchAll(new RegExp('\\b' + esc + '=\\{\\s*([A-Za-z_$][\\w$]*)\\s*\\(\\s*(?:([\'"`])([^\'"`]*)\\2)?', 'g'))) vals.push(fnReturnsPath(g.rel, g.text, m[1], m[3] ?? null));
      // passed through: `<Comp {statusHref}>` or `statusHref={href}` hands on a value the caller got as its own prop or name
      for (const m of g.text.matchAll(new RegExp('<' + comp + '\\b[^>]*?(?:\\{\\s*' + esc + '\\s*\\}|\\b' + esc + '=\\{\\s*([A-Za-z_$][\\w$]*)\\s*\\})', 'g'))) vals.push(traceName(g.rel, g.text, m[1] || name, depth + 1));
    }
    return vals.length && vals.every((v) => typeof v === 'string' && v.startsWith('/')) ? vals[0] : null;
  }
  return null;
};
const sameOrigin = (rel, ln, text) => {
  // the URL is a literal, a name assigned a literal or a helper's result in the same file, or a helper call
  const m = /\b\$?fetch\s*\(\s*(?:(['"`])([^'"`]*)|([A-Za-z_$][\w$]*)\s*([,)(]))/.exec(ln); if (!m) return null;
  let url = m[2];
  if (m[3]) {
    if (m[4] === '(') { const a = /^\s*(['"`])([^'"`]*)\1/.exec(ln.slice(m.index + m[0].length)); url = fnReturnsPath(rel, text, m[3], a ? a[2] : null); }
    else { const nm = m[3].replace(/\$/g, '\\$'), d = new RegExp('\\b(?:const|let|var)\\s+' + nm + '\\s*(?::[^=]+)?=\\s*([\'"`])([^\'"`]*)').exec(text || ''); if (d) url = d[2]; else { const c = new RegExp('\\b(?:const|let|var)\\s+' + nm + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*\\(').exec(text || ''); url = c ? fnReturnsPath(rel, text, c[1]) : (literalOf(rel, text, m[3]) ?? traceName(rel, text, m[3])); } }
    if (url == null) return null;
  }
  if (url === SAME_ORIGIN) return { to: null };
  // `${base()}?/${action}`: the page's own form action, whatever path base() gives
  if (/^\$\{[^}]*\}\?\//.test(url)) url = url.replace(/^\$\{[^}]*\}/, '');
  if (url.startsWith('?/') || url.startsWith('?')) { const d = dirOf(rel); for (const ext of ['ts', 'js']) { const t = fileSet.get(d + '/+page.server.' + ext); if (t != null) return { to: t, sym: 'action ' + url }; } return { to: null }; }
  if (!url.startsWith('/') || url.startsWith('//')) return url.startsWith('./') || url.startsWith('../') ? { to: null } : null;
  const us = url.split(/[?#]/)[0].split('/').filter(Boolean).map((s) => (s.includes('${') ? '*' : s));
  const R = svRoutes.find((r) => rel.startsWith(r.base.slice(0, -'src/routes/'.length)));
  if (R) { let best = null, score = 0; for (const r of R.list) { const s = routeMatch(r.segs, us); if (s > score || (s === score && s && best && r.segs.filter((x) => !x.startsWith('[')).length > best.segs.filter((x) => !x.startsWith('[')).length)) { best = r; score = s; } } if (best) return { to: fileSet.get(best.file), sym: 'fetch ' + url.split(/[?#]/)[0] }; }
  return { to: null };
};
// a line that defines or declares a method named like a network call (`private async fetch(key) {`, an interface's
// `fetch(keys: Key[]): Promise<R>;`) is not a call: modifiers, or a `:` or `{` right after the parameter list
const NET_NAMES = new Set(['fetch', 'axios', 'got', 'ky', 'ofetch']);
const methodDef = (ln) => {
  const t = ln.trim(), m = /^((?:(?:public|private|protected|static|async|override|readonly)\s+)*)([\w$]+)\s*(?:<[^>]*>)?\s*\(/.exec(t);
  if (!m || !NET_NAMES.has(m[2])) return false; if (m[1]) return true;
  let d = 0, k = m[0].length - 1; for (; k < t.length; k++) { if (t[k] === '(') d++; else if (t[k] === ')' && --d === 0) break; }
  const after = t.slice(k + 1).trimStart(); return after.startsWith(':') || after.startsWith('{');
};
function scanFile(f, i) {
  if (!f.text) return; const T = f.text, LI = lineIndex(T), at = (pos) => lineAt(LI, pos);
  const C = f.code, CL = C.split('\n'), OL = T.split('\n');
  // detection runs on the original line (string literals intact) but only where the comment-free text still has code
  const eachLine = (fn) => OL.forEach((ln, li) => { if (!(CL[li] || '').trim()) return; fn(ln, li + 1, CL[li]); });
  // the same text with string contents blanked, built only when a network call might be on the page
  let SBL; const netView = (L) => { if (SBL === undefined) SBL = /\b(fetch|axios|got|ky|ofetch|WebSocket|EventSource|https?\.)/.test(T) ? codeOnly(T, f.lang, true).split('\n') : null; return SBL ? SBL[L - 1] : null; };
  if (f.lang === 'rust') {
    const tst = (L) => (f.modsAt && f.modsAt[L - 1]) || [];
    // a module this file declares (`pub mod config;`) is in scope here by its bare name: `use config::X` and `config::f()` mean self::config
    const localMods = new Set([...C.matchAll(/^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+([a-z_][a-z0-9_]*)[ \t]*;/gm)].map((x) => x[1]));
    const local = (p) => (localMods.has(p.split('::')[0]) ? 'self::' + p : p);
    for (const m of C.matchAll(/\buse\s+([^;]+);/g)) { const ln = at(m.index); { const head = m[1].trim().split('::')[0]; if (!rsMod[head] && !['crate', 'self', 'super', 'std', 'core', 'alloc'].includes(head)) { const svc = sdkOf(head); if (svc) add(i, svc, 'net', head, ln); } } for (const p of expandUse(m[1])) { const r = resolveRs(f, p.startsWith('::') ? p.slice(2) : local(p), 0, tst(ln)); if (r) addRs(i, r, ln); } }
    const masked = C.replace(/\buse\s+[^;]+;/g, (s) => s.replace(/[^\n]/g, ' '));
    let netCalled = false, netType = null;
    masked.split('\n').forEach((ln, li) => { const L = li + 1, orig = OL[li] || '';
      for (const m of ln.matchAll(/\b(crate|super|self|[a-z_][a-z0-9_]*)::((?:[A-Za-z_]\w*::)*[A-Za-z_]\w*)/g)) { if (m[1] !== 'crate' && m[1] !== 'super' && m[1] !== 'self' && !rsMod[m[1]] && !localMods.has(m[1])) continue; if (m.index > 0 && ln[m.index - 1] === ':') continue; const r = resolveRs(f, local(m[1] + '::' + m[2]), 0, tst(L)); if (r) addRs(i, r, L); }
      const c = /Command::new\(/.test(ln) && orig.match(/Command::new\(\s*"([^"]+)"/); if (c) add(i, procId(path.posix.basename(c[1])), 'spawn', `Command::new("${c[1]}")`, L); else if (/Command::new\(/.test(ln)) add(i, procId(''), 'spawn', 'Command::new(…)', L);
      // a call, constructor or macro (`ureq::get(`, `reqwest::Client::new()`) reaches the network; a type (`&ureq::Agent`,
      // `Result<ureq::Response, _>`) only names it, and counts once below if the file has no call
      for (const nm of ln.matchAll(/\b(reqwest|ureq|hyper|surf|isahc|tungstenite|tonic)::(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*(?:\s*::\s*<[^>]*>)?(\s*[({!])?/g)) { if (nm[2]) { net(i, L, nm[1]); netCalled = true; } else if (!netType) netType = [L, nm[1]]; }
      if (/\b(fs::(write|rename|remove_file|remove_dir_all|create_dir_all|copy)|File::create|OpenOptions::new|tokio::fs::write)\b/.test(ln)) write(i, L);
    });
    if (!netCalled && netType) net(i, netType[0], netType[1]); // works with a client it was handed
  } else if (f.lang === 'js') {
    for (const m of C.matchAll(/(?:^|[^\w$.])(?:import|export)\s+(type\s+)?(?:([\w$*{}\s,]+?)\s+from\s+)?['"]([^'"\n]+)['"]|(?:import|require)\(\s*['"]([^'"\n]+)['"]\s*\)|new\s+URL\(\s*['"](\.[^'"\n]+)['"]\s*,\s*import\.meta\.url/g)) {
      // the match may start on the character before `import` (the previous line's newline), so the line is taken after it
      const spec = m[3] || m[4] || m[5], L = at(m.index + (/^[\w$]/.test(m[0]) ? 0 : 1)); const to = resolveJs(f.rel, spec); if (to == null) { const svc = !spec.startsWith('.') && sdkOf(spec); if (svc && !typeOnlyImport(m[1], m[2])) add(i, svc, 'net', spec, L); continue; }
      // `code?: import('./fill-blank').FillBlankSpec` names a type: an import() in a type position followed by `.Name`, not `.then(`
      const typeExpr = m[4] != null && /(?:[:<|&,]|\btypeof)\s*$/.test(C.slice(Math.max(0, m.index - 12), m.index + (/^[\w$]/.test(m[0]) ? 0 : 1))) && /^\s*\.\s*[A-Za-z_$][\w$]*(?!\s*\()/.test(C.slice(m.index + m[0].length));
      const allType = m[1] || typeExpr ? 1 : 0;
      // [name, type-only]: `import type …` makes every name type-only, `{ type X }` only X
      const names = (m[2] || '').replace(/[{}]/g, ',').split(',').map((s) => s.trim().split(/\s+as\s+/)[0]).filter((s) => s && s !== '*' && s !== 'type').map((s) => /^type\s+/.test(s) ? [s.replace(/^type\s+/, ''), 1] : [s, allType]);
      (names.length ? names.slice(0, 6) : [[path.posix.basename(spec), allType]]).forEach(([nm, t]) => add(i, to, 'import', nm, L, t));
    }
    for (const m of C.matchAll(/\bimport\.meta\.glob(?:<[^>]*>)?\(\s*(\[[^\]]*\]|'[^'\n]*'|"[^"\n]*"|`[^`$]*`)/g)) {
      const pats = [...m[1].matchAll(/'([^'\n]*)'|"([^"\n]*)"|`([^`$]*)`/g)].map((x) => x[1] ?? x[2] ?? x[3]), L = at(m.index);
      for (const to of resolveGlob(f.rel, pats)) add(i, to, 'import', 'import.meta.glob', L);
    }
    if (usesSupabase && (C.includes('.from(') || C.includes('.rpc('))) for (const m of C.matchAll(/\.\s*(from|rpc)\(\s*(['"])([A-Za-z_]\w*)\2/g)) {
      if (m[1] === 'from' && NOT_TABLE.has((C.slice(Math.max(0, m.index - 40), m.index).match(/([\w$]+)\s*$/) || [])[1])) continue; if (sqlNames.size && !sqlNames.has(m[3].toLowerCase())) continue;
      const L = at(m.index), verb = (C.slice(m.index + m[0].length, m.index + m[0].length + 400).match(/\.\s*(select|insert|update|upsert|delete)\s*\(/) || [])[1], op = m[1] === 'rpc' ? 'call' : !verb ? 'other' : verb === 'select' ? 'read' : 'write';
      add(i, ext('x-svc-supabase', 'Supabase', 'service'), 'net', m[3], L); if (!CUR) tables.push([i, m[3], op, L, isTestLine(f, L) ? 1 : 0]);
    }
    const usesCp = /['"](node:)?child_process['"]|['"]execa['"]|@tauri-apps\/(plugin-shell|api\/shell)/.test(T), usesFs = /['"](node:)?fs(\/promises)?['"]|['"]fs-extra['"]/.test(T), tauri = /@tauri-apps\/api/.test(T), electron = /ipcRenderer/.test(T);
    eachLine((ln, L) => {
      if (usesCp) { const c = ln.match(/\b(?:spawn|spawnSync|exec|execSync|execFile|execFileSync|fork|execa|execaSync|execaCommand)\(\s*['"`]([^'"`\s)]+)/) || ln.match(/Command\.(?:create|sidecar)\(\s*['"]([^'"]+)/); if (c) add(i, procId(path.posix.basename(c[1])), 'spawn', c[0].slice(0, 40), L); else if (/\b(spawn|exec|execFile|fork|execa)\(/.test(ln)) add(i, procId(''), 'spawn', 'spawn(…)', L); }
      if (/(?:^|[^\w.])(fetch|axios|got|ky|ofetch|\$fetch)\s*[.(]|new (WebSocket|EventSource)\(|\bhttps?\.(request|get)\(/.test(netView(L) ?? ln) && !/function fetch|fetch:\s/.test(ln) && !methodDef(ln)) { /* the call itself must be code: `A["fetch() retries"]` in a prompt string is not a request */ const so = sameOrigin(f.rel, ln + ' ' + (OL[L] || ''), T); /* the URL is often on the line after fetch( */ if (!so) net(i, L, (ln.match(/(fetch|axios|got|ky|WebSocket|EventSource|http)/) || ['', 'network'])[1]); else if (so.to != null) add(i, so.to, 'ipc', so.sym, L); }
      if (usesFs && /\b(writeFile|writeFileSync|appendFile|appendFileSync|createWriteStream|rename|renameSync|unlink|unlinkSync|rm|rmSync|outputFile|writeJson)\(/.test(ln)) write(i, L);
      if (tauri) { const c = ln.match(/\binvoke(?:<[^>]*>)?\(\s*['"]([\w:./-]+)/); if (c && !/^[a-z_][a-z0-9_]*$/.test(c[1])) add(i, tauriEntry ?? ext('x-ipc', 'native backend', 'ipc'), 'ipc', `invoke("${c[1]}")`, L); }
      if (electron) { const c = ln.match(/ipcRenderer\.(invoke|send|sendSync)\(\s*['"]([\w:./-]+)/); if (c) add(i, electronMain >= 0 ? electronMain : ext('x-ipc', 'main process', 'ipc'), 'ipc', `${c[1]}("${c[2]}")`, L); }
    });
  } else if (f.lang === 'python') {
    const pkg = pyModOf(f).slice(0, -1); const isInit = /__init__\.py$/.test(f.rel); const here = isInit ? pyModOf(f).slice(0, -1).concat([]) : pkg;
    for (const m of C.matchAll(/^[ \t]*from[ \t]+(\.*)([\w.]*)[ \t]+import[ \t]+(\([^)]*\)|[^\n#]+)/gm)) {
      const L = at(m.index), dots = m[1].length, names = m[3].replace(/[()\n\\]/g, ' ').split(',').map((s) => s.trim().split(/\s+as\s+/)[0]).filter(Boolean);
      let baseMod; if (dots) { const up = here.slice(0, Math.max(0, here.length - (dots - 1))); baseMod = up.concat(m[2] ? m[2].split('.') : []).join('.'); } else baseMod = m[2];
      if (!dots && m[2] && resolvePy(m[2]) == null) { const svc = sdkOf(m[2].split('.')[0]) || sdkOf(m[2]); if (svc) add(i, svc, 'net', m[2], L); }
      // every submodule named counts (`from app.api import (a, b, …, z)` loads each); names from the module itself, the first 6
      names.forEach((nm, k) => { const sub = nm !== '*' ? pyMod.get(baseMod ? baseMod + '.' + nm : nm) : null; const to = sub ?? (k < 6 ? resolvePy(baseMod) : null); if (to != null) add(i, to, 'import', nm, L); });
    }
    for (const m of C.matchAll(/^[ \t]*import[ \t]+([\w., \t]+)/gm)) { const L = at(m.index); for (const part of m[1].split(',')) { const mod = part.trim().split(/\s+as\s+/)[0]; const to = mod && resolvePy(mod); if (to == null && mod) { const svc = sdkOf(mod.split('.')[0]) || sdkOf(mod); if (svc) add(i, svc, 'net', mod, L); } if (to != null) add(i, to, 'import', mod.split('.').pop(), L); } }
    eachLine((ln, L) => {
      const c = ln.match(/\bsubprocess\.(?:run|Popen|call|check_output|check_call)\(\s*\[?\s*f?['"]([^'"\s]+)/); if (c) add(i, procId(path.posix.basename(c[1])), 'spawn', 'subprocess: ' + c[1], L); else if (/\b(subprocess\.(run|Popen|call|check_output|check_call)|os\.(system|popen)|asyncio\.create_subprocess_\w+)\(/.test(ln)) add(i, procId(''), 'spawn', 'subprocess(…)', L);
      if (/\b(requests|httpx|aiohttp|urllib\.request|urllib3|grpc)\.\w+\(/.test(ln)) net(i, L, (ln.match(/\b(requests|httpx|aiohttp|urllib|grpc)/) || ['', 'http'])[1]);
      if (/\bopen\([^)]*,\s*['"][wax]b?\+?['"]|\.write_(text|bytes)\(|\bshutil\.(copy\w*|move|rmtree)\(|\bos\.(remove|unlink|rename|replace|makedirs)\(/.test(ln)) write(i, L);
    });
  } else if (f.lang === 'go') {
    const imports = []; for (const m of C.matchAll(/^import\s*\(([\s\S]*?)^\)/gm)) for (const x of m[1].matchAll(/^\s*(?:[\w.]+\s+)?"([^"]+)"/gm)) imports.push([x[1], at(m.index + x.index)]);
    for (const m of C.matchAll(/^import\s+(?:[\w.]+\s+)?"([^"]+)"/gm)) imports.push([m[1], at(m.index)]);
    for (const [imp, L] of imports) { const to = resolveGo(imp); if (to == null) { const svc = sdkOf(imp); if (svc) add(i, svc, 'net', imp, L); } if (to != null) add(i, to, 'import', imp.split('/').pop(), L); }
    eachLine((ln, L) => {
      const c = ln.match(/exec\.Command(?:Context)?\(\s*(?:\w+,\s*)?"([^"]+)"/); if (c) add(i, procId(path.posix.basename(c[1])), 'spawn', `exec.Command("${c[1]}")`, L); else if (/exec\.Command(Context)?\(/.test(ln)) add(i, procId(''), 'spawn', 'exec.Command(…)', L);
      if (/\bhttp\.(Get|Post|PostForm|Head|NewRequest\w*)\(|&http\.Client\{|\bgrpc\.(Dial|NewClient)\w*\(/.test(ln)) net(i, L, 'http');
      if (/\bos\.(WriteFile|Create|Rename|Remove|RemoveAll|MkdirAll|OpenFile)\(|ioutil\.WriteFile\(/.test(ln)) write(i, L);
    });
  }
}
F.forEach(scanFile);

mark("change");
// ── change: what moved since a base. Changed files are re-parsed at the base commit, so this
// costs one extra parse per changed file. Without --base, uncommitted changes are compared with HEAD.
let CHANGE = null;
{
  const baseRef = baseArg || (DIRTY ? 'HEAD' : null);
  const mb = !baseRef ? '' : baseArg ? (tryGit('merge-base', baseArg, 'HEAD') || tryGit('rev-parse', '--verify', baseArg + '^{commit}')) : tryGit('rev-parse', 'HEAD');
  if (baseArg && !mb) warnings.push(`--base ${baseArg}: not a commit this repository knows.`);
  if (mb) {
    const raw = (...a) => { try { return execFileSync('git', ['-C', ROOT, ...a], { encoding: 'utf8', maxBuffer: 1 << 30 }); } catch { return null; } };
    const isCode = (p) => CODE.test(p) && !SKIP.test(p), entries2 = [];
    const status = new Map(), z = (raw('diff', '--name-status', '-M', '-z', mb) || '').split('\0'); for (let k = 0; k < z.length - 1;) { const st = z[k++]; if (!st) continue; if (st[0] === 'R' || st[0] === 'C') { const from = z[k++], to = z[k++]; status.set(to, ['R', from]); } else status.set(z[k++], [st[0], null]); }
    const nz = (raw('diff', '--numstat', '-M', '-z', mb) || '').split('\0'); for (let k = 0; k < nz.length - 1;) { const head = nz[k++]; if (!head) continue; const [a, d, p] = head.split('\t'); let pth = p; if (!p) { k++; pth = nz[k++]; } const s = status.get(pth); if (s) s.push(a === '-' ? 0 : +a, d === '-' ? 0 : +d); }
    for (const p of (raw('ls-files', '--others', '--exclude-standard', '-z') || '').split('\0').filter(Boolean)) if (!status.has(p)) { const i = fileSet.get(p); status.set(p, ['A', null, i != null ? F[i].lines - (F[i].text.endsWith('\n') ? 1 : 0) : 0, 0]); }
    const deps = [];
    for (const [p, [st, from, add = 0, del = 0]] of status) {
      if (!isCode(p) && !(from && isCode(from))) continue;
      const i = fileSet.get(p); entries2.push([i ?? -1, p, st, add, del, from]);
      if (i == null) continue;
      const cur = new Map(); for (const e of E.values()) if (e.i === i) cur.set(`${e.to}|${e.kind}|${e.nf}`, e);
      let bas = new Map();
      if (st !== 'A') {
        const text = raw('show', `${mb}:${from || p}`);
        if (text != null) {
          const fb = Object.assign({}, F[i], { text, lines: text.split('\n').length, modsAt: null, testAt: null });
          fb.code = codeOnly(text, fb.lang, fb.lang === 'rust' || fb.lang === 'python'); innerMods(fb);
          CUR = new Map(); const keep = F[i]; F[i] = fb; try { scanFile(fb, i); } finally { F[i] = keep; } bas = CUR; CUR = null;
          bas = new Map([...bas.values()].map((e) => [`${e.to}|${e.kind}|${e.nf}`, e]));
        }
      }
      for (const k of new Set([...cur.keys(), ...bas.keys()])) {
        const a = cur.get(k), b = bas.get(k), d = (a ? a.w : 0) - (b ? b.w : 0); if (!d) continue;
        // the symbols whose count moved, so a new table read or import shows by name, with its delta
        const e = a || b, sd = new Map(a ? a.s : []); if (b) for (const [s, c] of b.s) sd.set(s, (sd.get(s) || 0) - c);
        deps.push([i, e.to, e.kind, e.nf, d, [...sd.entries()].filter((x) => x[1]).sort((x, y) => Math.abs(y[1]) - Math.abs(x[1]) || (x[0] < y[0] ? -1 : 1)).slice(0, 3)]);
      }
    }
    if (entries2.length) CHANGE = { base: baseArg || 'HEAD', mergeBase: mb, files: entries2, deps };
  }
}

mark("IPC");
// ── IPC from a web UI to a Tauri backend: a string in the UI that names a #[tauri::command]
{
  const cmds = new Map();
  F.forEach((f, i) => { if (f.lang !== 'rust') return; for (const m of f.code.matchAll(/#\[(?:tauri::)?command[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z_][a-z0-9_]*)/g)) if (!cmds.has(m[1])) cmds.set(m[1], i); });
  // Who makes the call: a name passed to invoke() is called by that file; a name passed to a wrapper (`app.cmd("x")`,
  // a local `controlReviewFlow("x")`) is called by the file whose function calls invoke() with its parameter; a name
  // passed to anything else (a logger, a label) calls nothing, nor does a member of an array, Set or object literal. A
  // name assigned outside any call (`const command = c ? "a" : "b"`) is called by its own file when that file calls
  // invoke() with a variable.
  const wrapCache = new Map();
  const wrappers = (k) => {
    if (wrapCache.has(k)) return wrapCache.get(k); const C = F[k].code || '', names = new Map();
    for (const m of C.matchAll(/(?:function\s+([A-Za-z_$][\w$]*)|([A-Za-z_$][\w$]*)\s*(?:=\s*(?:async\s*)?(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*(?::[^=]{0,80})?=>|\((?=[^)]*\)\s*(?::[^{]{0,80})?\{)))/g)) {
      const name = m[1] || m[2]; if (!name || ['if', 'for', 'while', 'switch', 'catch', 'return', 'function'].includes(name)) continue;
      let k2 = C.indexOf('{', m.index + m[0].length - 1), d = 0, e = k2; if (k2 < 0 || k2 - m.index > 300) continue;
      for (; e < C.length; e++) { if (C[e] === '{') d++; else if (C[e] === '}' && --d === 0) break; }
      const body = C.slice(k2, e), call = /\binvoke\s*(?:<[^>]*>)?\s*\(\s*[A-Za-z_$]/.exec(body);
      if (call && !names.has(name)) names.set(name, lineAt(lineIndex(F[k].text), k2 + call.index));
    }
    wrapCache.set(k, names); return names;
  };
  const enclosingCall = (C, at) => { let d = 0; for (let k = at - 1; k >= 0 && at - k < 400; k--) { const c = C[k]; if (c === ')' || c === ']' || c === '}') d++; else if (c === '[' || c === '{') { if (d === 0) return c === '{' && /(?:=>|\)|\belse|\btry|\bdo)\s*$/.test(C.slice(Math.max(0, k - 8), k)) ? null : '[]'; d--; } else if (c === '(') { if (d === 0) { const h = /([A-Za-z_$][\w$]*(?:\s*\.\s*[A-Za-z_$][\w$]*)*)\s*(?:<[^>]*>)?\s*$/.exec(C.slice(Math.max(0, k - 80), k)); return h ? h[1].replace(/\s+/g, '') : ''; } d--; } else if (c === ';' && d === 0) return null; } return null; };
  if (cmds.size) F.forEach((f, i) => {
    if (f.lang !== 'js') return; // a file that never mentions invoke can still pass a command name to a wrapper
    const LI = lineIndex(f.text), selfInvokes = /\binvoke\s*(?:<[^>]*>)?\s*\(\s*[A-Za-z_$]/.test(f.code);
    const imported = new Map(); for (const m of f.code.matchAll(/\bimport\s+(?:type\s+)?(?:([A-Za-z_$][\w$]*)\s*,?\s*)?(?:\{([^}]*)\})?\s*from\s*['"]([^'"]+)['"]/g)) { const to = resolveJs(f.rel, m[3]); if (to == null) continue; if (m[1]) imported.set(m[1], to); for (const n of (m[2] || '').split(',')) { const p = n.trim().replace(/^type\s+/, '').split(/\s+as\s+/); if (p[0]) imported.set((p[1] || p[0]).trim(), to); } }
    // a command name compared (`command === "mark_reviewed"`) or listed in a type union (`"a" | "b"`) calls nothing
    const notCall = (at, len) => /(?:[=!]==?|(?<!\|)\|)\s*$/.test(f.code.slice(Math.max(0, at - 6), at)) || /^\s*(?:[=!]==?|\|(?!\|))/.test(f.code.slice(at + len, at + len + 6));
    for (const m of f.code.matchAll(/['"`]([a-z_][a-z0-9_]*)['"`]/g)) {
      const to = cmds.get(m[1]); if (to == null || notCall(m.index, m[0].length)) continue;
      const L = lineAt(LI, m.index), sym = `command "${m[1]}"`, callee = enclosingCall(f.code, m.index);
      if (callee === '[]') continue; // a member of an array, Set or object literal names a command, it does not send it
      if (callee === null) { if (selfInvokes) add(i, to, 'ipc', sym, L); continue; }
      const parts = callee.split('.'), last = parts[parts.length - 1];
      if (last === 'invoke') { add(i, to, 'ipc', sym, L); continue; }
      if (parts.length === 1 && wrappers(i).has(last)) { add(i, to, 'ipc', sym, L); continue; }
      const src = imported.get(parts[0]); if (src == null || F[src].lang !== 'js') continue;
      const wl = wrappers(src).get(last); if (wl != null) add(src, to, 'ipc', sym, wl);
    }
  });
}

mark("events");
// ── events pushed from a Rust backend to a web UI (Tauri emit → listen), matched by event name
{
  const consts = new Map();
  F.forEach((f) => { const rx = f.lang === 'rust' ? /const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]+)"/g : f.lang === 'js' ? /const\s+([A-Z_][A-Z0-9_]*)\s*=\s*['"`]([^'"`]+)['"`]/g : null; if (rx) for (const m of f.text.matchAll(rx)) consts.set(m[1], m[2]); });
  const emits = new Map(), listens = new Map(), push = (M, k, v) => { if (!M.has(k)) M.set(k, []); M.get(k).push(v); };
  F.forEach((f, i) => {
    if (f.lang === 'rust') { const LI = lineIndex(f.text); for (const m of f.text.matchAll(/\.emit(?:_to|_all|_filter)?\(\s*(?:[\w.&]+\s*,\s*)?(?:"([\w:./-]+)"|([A-Z_][A-Z0-9_]*))/g)) { if (f.code[m.index] === ' ') continue; const nm = m[1] || consts.get(m[2]); if (nm) push(emits, nm, [i, lineAt(LI, m.index)]); } }
    else if (f.lang === 'js' && /@tauri-apps\/api/.test(f.text)) { const LI = lineIndex(f.text); for (const m of f.code.matchAll(/\b(?:listen|once)(?:<[^>]*>)?\(\s*(?:['"`]([\w:./-]+)['"`]|([A-Z_][A-Z0-9_]*))/g)) { const nm = m[1] || consts.get(m[2]); if (nm) push(listens, nm, [i, lineAt(LI, m.index)]); } }
  });
  for (const [nm, ls] of listens) for (const [ei, eL] of (emits.get(nm) || [])) for (const [li] of ls) add(ei, li, 'event', `emit("${nm}")`, eL);
}

mark("decisions");
// ── ADRs that name an emitted event in a code span, so a recorded upward event can be told apart from a loop
const adrs = [];
{
  const names = new Set(); for (const e of E.values()) if (e.kind === 'event') for (const s of e.s.keys()) { const m = /^emit\("(.+)"\)$/.exec(s); if (m) names.add(m[1]); }
  if (names.size) for (const p of all.filter((p) => /(^|\/)(adr|adrs|decisions)\/[^/]+\.md$/i.test(p)).sort()) {
    const text = read(p);
    const lines = text.split('\n'), hits = new Map(), title = (lines.find((l) => l.startsWith('# ')) || '').slice(2).trim() || path.basename(p, '.md');
    lines.forEach((l, k) => { const sp = l.split('`'); for (let q = 1; q < sp.length - 1; q += 2) if (names.has(sp[q]) && !hits.has(sp[q])) hits.set(sp[q], k + 1); });
    if (hits.size) adrs.push([p, title, [...hits.entries()].sort((a, b) => a[1] - b[1] || a[0].localeCompare(b[0]))]);
  }
}

mark("fold");
// ── fold rarely used processes into one, so test-only commands don't crowd the map
{
  const use = new Map(); for (const e of E.values()) if (typeof e.to === 'string' && e.to.startsWith('x-proc-')) use.set(e.to, (use.get(e.to) || 0) + (e.nf ? 0 : e.w));
  const keep = new Set([...use.entries()].filter((x) => x[1] > 0 && x[0] !== 'x-proc-dynamic').sort((a, b) => b[1] - a[1]).slice(0, 6).map((x) => x[0]));
  const folded = [...use.keys()].filter((k) => !keep.has(k));
  if (folded.length) {
    const other = ext('x-proc-other', 'other processes', 'subprocess'); EXT.get(other).note = 'Folded: ' + folded.map((k) => EXT.get(k).name).join(', ');
    for (const [k, e] of [...E.entries()]) { if (!folded.includes(e.to)) continue; E.delete(k); const k2 = `${e.i}|${other}|${e.kind}|${e.nf}`, t = E.get(k2); if (t) { t.w += e.w; t.typeRefs += e.typeRefs; e.s.forEach((v, s) => t.s.set(s, (t.s.get(s) || 0) + v)); t.l = t.l.concat(e.l).slice(0, 3); } else E.set(k2, Object.assign(e, { to: other })); }
    folded.forEach((k) => { if (k !== other) EXT.delete(k); });
    if (CHANGE) CHANGE.deps.forEach((d) => { if (folded.includes(d[1])) d[1] = other; });
  }
}

mark("reachability");
// ── reachability facts: entry points, undeclared Rust files, name mentions
const entries = new Set();
{
  const tryJs = (dir, spec) => { if (!spec || typeof spec !== 'string') return; const i = findFile(path.posix.join(dir, spec.replace(/^\.\//, ''))); if (i != null) entries.add(i); };
  F.forEach((f, i) => {
    const b = path.posix.basename(f.rel);
    if (f.lang === 'rust' && (/(^|\/)src\/(main|lib)\.rs$/.test(f.rel) || /(^|\/)(build\.rs|src\/bin\/[^/]+\.rs)$/.test(f.rel) || /(^|\/)(tests|benches|examples)\/[^/]+\.rs$/.test(f.rel))) entries.add(i);
    if (f.lang === 'go' && /^\s*package\s+main\b/m.test(f.code)) entries.add(i);
    if (f.lang === 'python' && (b === '__main__.py' || /^if\s+__name__\s*==\s*['"]__main__['"]/m.test(f.text) || b === 'manage.py' || b === 'wsgi.py' || b === 'asgi.py')) entries.add(i);
    if (f.lang === 'js' && (/(^|\/)(routes|pages|app)\/.*(\+(page|layout|server|error)(@[^/.]*)?|page|layout|route|loading|error)(\.[\w]+)*\.(svelte|tsx?|jsx?|vue)$/.test(f.rel) || /(^|\/)(hooks(\.(server|client))?|instrumentation\.server|service-worker|sw)\.(ts|js)$/.test(f.rel) || /(^|\/)src\/params\/[^/]+\.(ts|js)$/.test(f.rel) || /(^|\/)supabase\/functions\/[^/_][^/]*\/index\.(ts|js|tsx)$/.test(f.rel))) entries.add(i); // SvelteKit hooks and param matchers, Supabase edge functions
  });
  for (const [rel] of scriptRuns) entries.add(fileSet.get(rel));
  // knip's entry globs, per workspace: what the project itself declares as entry points
  for (const p of all.filter((x) => !SKIP.test(x) && /(^|\/)(knip\.jsonc?|\.knip\.jsonc?|package\.json)$/.test(x))) {
    const j = readJson(path.join(ROOT, p)), k = j && (/package\.json$/.test(p) ? j.knip : j); if (!k || typeof k !== 'object') continue;
    const sets = [['.', k.entry], ...Object.entries(k.workspaces || {}).map(([w, c]) => [w, c && c.entry])];
    for (const [w, ent] of sets) {
      const globs = (Array.isArray(ent) ? ent : ent ? [ent] : []).filter((x) => typeof x === 'string').map((x) => x.replace(/!$/, '')); if (!globs.length) continue;
      const base = path.posix.join(dirOf(p), w === '.' ? '' : w), at = (g) => path.posix.normalize(path.posix.join(base, g)).replace(/^\.\//, '');
      const pos = globs.filter((x) => !x.startsWith('!')).flatMap((x) => expandBraces(at(x))).map((x) => globRe(x, true)), neg = globs.filter((x) => x.startsWith('!')).flatMap((x) => expandBraces(at(x.slice(1)))).map((x) => globRe(x, true));
      if (pos.length) rels.forEach((r, i) => { if (pos.some((x) => x.test(r)) && !neg.some((x) => x.test(r))) entries.add(i); });
    }
  }
  // bun's test preload (bunfig.toml `preload = ["./src/test-preload.ts"]`), and scripts served as-is from a web app's
  // static/ or public/ folder (msw's mockServiceWorker.js), which nothing imports
  for (const p of all.filter((x) => /(^|\/)bunfig\.toml$/.test(x) && !SKIP.test(x))) for (const m of (read(p) || '').matchAll(/^\s*preload\s*=\s*\[([^\]]*)\]/gm)) for (const s of m[1].matchAll(/["']([^"']+)["']/g)) tryJs(dirOf(p), s[1]);
  F.forEach((f, i) => { if (f.lang === 'js' && /(^|\/)(static|public)\/[^]*\.(js|mjs)$/.test(f.rel) && manifests.some((m) => /package\.json$/.test(m) && f.rel.startsWith((dirOf(m) ? dirOf(m) + '/' : '') + (f.rel.includes('/static/') || f.rel.startsWith('static/') ? 'static/' : 'public/')))) entries.add(i); });
  // a Dockerfile's CMD or ENTRYPOINT: a script it runs (`bun /app/svc/src/main.ts`), `python -m pkg.mod`, or `uvicorn pkg.mod:app`
  for (const p of all.filter((x) => /(^|\/)Dockerfile[\w.-]*$/.test(x) && !SKIP.test(x))) {
    const d = dirOf(p), up = dirOf(d);
    for (const m of read(p).matchAll(/^\s*(?:CMD|ENTRYPOINT)\s+(.+)$/gm)) {
      const toks = m[1].trim().startsWith('[') ? [...m[1].matchAll(/"([^"]*)"/g)].map((x) => x[1]) : m[1].trim().split(/\s+/);
      toks.forEach((t, k) => {
        if (/\.(ts|tsx|js|mjs|cjs|py)$/.test(t)) { const tail = t.replace(/^\/?(app|usr\/src\/app|srv|code)\//, '').replace(/^\.\//, ''); for (const c of [path.posix.join(d, tail), path.posix.join(up, tail), tail]) { const i = fileSet.get(path.posix.normalize(c)); if (i != null) { entries.add(i); break; } } }
        const mod = toks[k - 1] === '-m' ? t : /^[a-z_][\w.]*:[A-Za-z_]\w*$/.test(t) ? t.split(':')[0] : null; if (mod) { const i = resolvePy(mod); if (i != null) entries.add(i); }
      });
    }
  }
  for (const p of all.filter((x) => /\.html$/.test(x) && !SKIP.test(x))) { const t = read(p); for (const m of t.matchAll(/<script[^>]*\bsrc=["']([^"']+)["']/g)) tryJs(dirOf(p), m[1].startsWith('/') ? m[1].slice(1) : m[1]); }
  for (const m of manifests.filter((x) => /package\.json$/.test(x))) { const j = readJson(path.join(ROOT, m)) || {}, d = dirOf(m); [j.main, j.module, j.source, j.browser, typeof j.bin === 'string' ? j.bin : null, ...(j.bin && typeof j.bin === 'object' ? Object.values(j.bin) : [])].forEach((s) => tryJs(d, s)); if (j.exports) JSON.stringify(j.exports).replace(/"(\.\/[^"]+)"/g, (_, s) => { tryJs(d, s); return ''; }); }
  for (const p of all.filter((x) => /(^|\/)(vite|vitest|svelte|astro|nuxt|next|webpack|rollup)\.config\.(js|ts|mjs|cjs)$/.test(x))) { const t = read(p); for (const m of t.matchAll(/['"](\.?\/?[\w./-]+\.(ts|tsx|js|jsx|svelte|vue))['"]/g)) tryJs(dirOf(p), m[1]); }
}
// A JS/TS file named by a path string in non-test code is an entry point, as a deploy script naming an edge
// function is. Config files are skipped (a lint config naming a file does not run it), and so are import
// specifiers, glob patterns and non-JS targets (a Rust file must still be declared by a mod).
const pathRefs = []; // [from, to, line]
{
  const CFG = /(^|\/)[\w.-]+\.config\.(js|ts|mjs|cjs|mts)$/;
  F.forEach((f, i) => {
    if (f.lang !== 'js' || f.cat === 'test' || RX.test.test(f.rel) || CFG.test(f.rel) || !f.code.includes('/')) return; let LI = null;
    for (const m of f.code.matchAll(/(['"`])((?:\.{1,2}\/|\/)?[\w@$.()[\]+-]+(?:\/[\w@$.()[\]+-]+)+\.(?:ts|tsx|mts|cts|js|jsx|mjs|cjs|svelte|vue))\1/g)) {
      if (/(\bfrom|\bimport|\brequire|\bimport\.meta\.glob)\s*\(?\s*$/.test(f.code.slice(Math.max(0, m.index - 24), m.index))) continue;
      const s = m[2], cands = s.startsWith('.') ? [path.posix.join(dirOf(f.rel), s)] : [s.replace(/^\//, ''), path.posix.join(near([...pkgDirs.keys()], f.rel) ?? '', s.replace(/^\//, ''))];
      const to = cands.map((c) => fileSet.get(path.posix.normalize(c))).find((x) => x != null);
      if (to == null || to === i || F[to].lang !== 'js') continue;
      LI = LI || lineIndex(f.text); pathRefs.push([i, to, lineAt(LI, m.index)]); entries.add(to);
    }
  });
}
// Files a framework loads by where they sit, not by an import, per package that depends on it:
// Next.js app/ and pages/ routes, middleware and instrumentation; Nuxt pages, layouts, middleware, plugins, server and the
// root app.vue; Astro src/pages, middleware and content config; Remix root, entry files and app/routes.
{
  for (const m of manifests.filter((x) => /package\.json$/.test(x) && !SKIP.test(x))) {
    const j = readJson(path.join(ROOT, m)) || {}, deps = Object.assign({}, j.dependencies, j.devDependencies, j.peerDependencies), base = dirOf(m) ? dirOf(m) + '/' : '';
    const under = (re) => F.forEach((f, i) => { if (f.lang === 'js' && f.rel.startsWith(base) && re.test(f.rel.slice(base.length)) && !RX.test.test(f.rel)) entries.add(i); });
    if (deps.next) under(/^(src\/)?(app\/(.*\/)?(page|layout|route|loading|error|global-error|not-found|template|default|opengraph-image|twitter-image|icon|apple-icon|sitemap|robots|manifest)\.(tsx?|jsx?|mdx?)|pages\/.+\.(tsx?|jsx?|mdx?)|(middleware|instrumentation(-client)?)\.(ts|js))$/);
    if (deps.nuxt) under(/^(app\.vue|error\.vue|app\.config\.(ts|js)|(pages|layouts|middleware|plugins|server)\/.+)$/);
    if (deps.astro) under(/^src\/(pages\/.+|middleware\.(ts|js)|content\/config\.(ts|js)|content\.config\.(ts|js))$/);
    if (deps['expo-router']) under(/^(src\/)?app\/.+\.(tsx?|jsx?)$/);
    if (deps['@remix-run/react'] || deps['@remix-run/node'] || deps['@react-router/dev']) under(/^app\/((root|entry\.(server|client))\.(tsx?|jsx?)|routes\/.+\.(tsx?|jsx?|mdx?))$/);
    // Nuxt auto-imports: a component by its tag (<MyButton>, <my-button>), a composable or util by an exported name
    if (deps.nuxt) {
      const files = F.map((f, i) => [f, i]).filter(([f]) => f.lang === 'js' && f.rel.startsWith(base) && !RX.test.test(f.rel));
      const names = [];
      for (const [f, i] of files) {
        const r = f.rel.slice(base.length);
        const c = /^components\/(.+)\.vue$/.exec(r); if (c) { const pascal = c[1].split('/').map((s) => s.replace(/(^|[-_])(\w)/g, (_, __, ch) => ch.toUpperCase())).join(''); const own = pascal.replace(/^.*?([A-Z][a-z0-9]*[^A-Z]*)$/, '$1'); for (const n of new Set([pascal, path.posix.basename(c[1]).replace(/(^|[-_])(\w)/g, (_, __, ch) => ch.toUpperCase())])) names.push([i, n, new RegExp('<(?:' + n + '|' + n.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase() + ')[\\s/>]')]); void own; }
        if (/^(composables|utils)\/[^/]+\.(ts|js)$/.test(r)) for (const m2 of f.code.matchAll(/\bexport\s+(?:const|function|async\s+function|let)\s+([A-Za-z_$][\w$]*)/g)) names.push([i, m2[1], new RegExp('\\b' + m2[1].replace(/\$/g, '\\$') + '\\s*[(<]')]);
      }
      for (const [f, i] of files) for (const [to, n, re] of names) { if (to === i) continue; const mm = re.exec(f.text); if (mm) add(i, to, 'import', n + ' (auto-import)', lineAt(lineIndex(f.text), mm.index)); }
    }
  }
  const tryJs2 = (dir, spec) => { if (!spec || typeof spec !== 'string') return; const i = findFile(path.posix.join(dir, spec.replace(/^\.\//, ''))); if (i != null) entries.add(i); };
  // Serverless and edge configs name their handlers: serverless.yml `handler: src/x.handler`, an AWS SAM template's
  // CodeUri + Handler, wrangler.toml `main`, Vercel's api/ folder, Netlify's functions folder
  const handlerFile = (dir, h) => { const stem = h.replace(/\.[A-Za-z_$][\w$]*$/, ''); for (const ext of ['.ts', '.js', '.mjs', '.cjs', '.py', '']) { const i = fileSet.get(path.posix.normalize(path.posix.join(dir, stem + ext))); if (i != null) return i; } return null; };
  for (const p of all.filter((x) => /(^|\/)serverless\.ya?ml$/.test(x) && !SKIP.test(x))) for (const m of (read(p) || '').matchAll(/^\s*handler:\s*["']?([\w./-]+)["']?\s*$/gm)) { const i = handlerFile(dirOf(p), m[1]); if (i != null) entries.add(i); }
  for (const p of all.filter((x) => /(^|\/)(template|samconfig)[\w.-]*\.ya?ml$/.test(x) && !SKIP.test(x))) { const t = read(p) || ''; if (!/AWS::Serverless::Function/.test(t)) continue; for (const blk of t.split(/AWS::Serverless::Function/).slice(1)) { const cu = (/CodeUri:\s*["']?([\w./-]+)/.exec(blk) || [])[1] || '', h = (/Handler:\s*["']?([\w./-]+)/.exec(blk) || [])[1]; if (h) { const i = handlerFile(path.posix.join(dirOf(p), cu), h); if (i != null) entries.add(i); } } }
  for (const p of all.filter((x) => /(^|\/)wrangler\.(toml|jsonc?)$/.test(x) && !SKIP.test(x))) { const m = /["']?main["']?\s*[=:]\s*["']([^"']+)["']/.exec(read(p) || ''); if (m) tryJs2(dirOf(p), m[1]); }
  for (const p of all.filter((x) => /(^|\/)vercel\.json$/.test(x) && !SKIP.test(x))) { const base = dirOf(p) ? dirOf(p) + '/' : ''; F.forEach((f, i) => { if (f.lang === 'js' && f.rel.startsWith(base + 'api/') && !RX.test.test(f.rel)) entries.add(i); }); }
  for (const p of all.filter((x) => /(^|\/)netlify\.toml$/.test(x) && !SKIP.test(x))) { const d2 = (/^\s*directory\s*=\s*["']([^"']+)["']/m.exec(read(p) || '') || [])[1] || 'netlify/functions', base = path.posix.join(dirOf(p), d2) + '/'; F.forEach((f, i) => { if (f.rel.startsWith(base) && !RX.test.test(f.rel)) entries.add(i); }); }
  // Deno tasks run scripts as package.json scripts do
  for (const p of all.filter((x) => /(^|\/)deno\.jsonc?$/.test(x) && !SKIP.test(x))) { const j2 = readJson(path.join(ROOT, p)) || {}; for (const cmd of Object.values(j2.tasks || {})) for (const tok of String(cmd).split(/\s+/)) if (/\.(ts|tsx|js|mjs)$/.test(tok)) tryJs2(dirOf(p), tok); if (typeof j2.main === 'string') tryJs2(dirOf(p), j2.main); }
  // Python: console scripts a pyproject or setup.py declares (`mytool = "pkg.cli:main"`), Celery's autodiscovered tasks.py,
  // and Alembic's env.py and migration versions under its script_location
  for (const p of all.filter((x) => /(^|\/)(pyproject\.toml|setup\.py|setup\.cfg)$/.test(x) && !SKIP.test(x))) { const t = read(p) || ''; for (const m of t.matchAll(/["']?[\w.-]+["']?\s*=\s*["']([a-z_][\w.]*):[\w.]+["']|["'][\w.-]+\s*=\s*([a-z_][\w.]*):[\w.]+["']/g)) { const i = resolvePy(m[1] || m[2]); if (i != null) entries.add(i); } }
  if (all.some((p) => /(^|\/)(pyproject\.toml|requirements[\w.-]*\.txt)$/.test(p) && /\bcelery\b/i.test(read(p) || ''))) F.forEach((f, i) => { if (f.lang === 'python' && /(^|\/)tasks\.py$/.test(f.rel) && !RX.test.test(f.rel)) entries.add(i); });
  for (const p of all.filter((x) => /(^|\/)alembic\.ini$/.test(x) && !SKIP.test(x))) { const loc = (/^\s*script_location\s*=\s*(\S+)/m.exec(read(p) || '') || [])[1]; if (!loc) continue; const base = path.posix.join(dirOf(p), loc.replace(/^%\(here\)s\/?/, '')) + '/'; F.forEach((f, i) => { if (f.lang === 'python' && f.rel.startsWith(base) && (/\/env\.py$/.test(f.rel) || f.rel.startsWith(base + 'versions/'))) entries.add(i); }); }
  // Django loads each installed app's models, admin and apps modules, its management commands, migrations and template
  // tags by where they sit
  if (all.some((p) => /(^|\/)manage\.py$/.test(p)) || all.some((p) => /(^|\/)(pyproject\.toml|requirements[\w.-]*\.txt)$/.test(p) && /\bdjango\b/i.test(read(p) || ''))) {
    const appDirs = new Set(all.filter((p) => /(^|\/)apps\.py$/.test(p)).map(dirOf));
    F.forEach((f, i) => { if (f.lang !== 'python' || RX.test.test(f.rel)) return; const d = dirOf(f.rel), b = path.posix.basename(f.rel);
      if ((appDirs.has(d) && ['models.py', 'admin.py', 'apps.py'].includes(b)) || /(^|\/)(management\/commands|migrations|templatetags)\/[^/]+\.py$/.test(f.rel)) entries.add(i); });
  }
}
// Python reachability the import graph does not show:
// - a string naming a module by its dotted path (logging dictConfig's "pkg.log_filters.Filter", a settings entry) loads it
// - a package a pyproject builds as a library (poetry `packages = [{ include = "x" }]`, hatch wheel `packages = ["src/x"]`)
//   is public: anything outside the repo may import any of its modules
// - a package's __init__.py runs whenever a module under it is imported or run
{
  F.forEach((f, i) => {
    if (f.lang !== 'python' || f.cat === 'test' || RX.test.test(f.rel)) return; let LI = null; const CL = f.code.split('\n');
    // the code view blanks strings, so read the text and skip lines the code view shows as comment only
    for (const m of f.text.matchAll(/(['"])([a-z_][\w]*(?:\.[A-Za-z_]\w*)+)\1/g)) {
      LI = LI || lineIndex(f.text); if (!(CL[lineAt(LI, m.index) - 1] || '').trim()) continue;
      const segs = m[2].split('.'); let to = null; for (let k = segs.length; k >= 2 && to == null; k--) to = pyMod.get(segs.slice(0, k).join('.')) ?? null;
      if (to == null || to === i) continue; LI = LI || lineIndex(f.text); pathRefs.push([i, to, lineAt(LI, m.index)]); entries.add(to);
    }
  });
  // the same in config files (uvicorn's log config JSON, a YAML dictConfig, setup.cfg)
  for (const p of all.filter((x) => /\.(json|ya?ml|toml|ini|cfg)$/.test(x) && !SKIP.test(x) && !/(^|\/)(package(-lock)?\.json|tsconfig[\w.-]*\.json|[\w.-]*\.lock)$/.test(x) && !RX.test.test(x))) {
    const t = read(p) || ''; if (t.length > 200000) continue;
    for (const m of t.matchAll(/(['"]|:\s+)([a-z_][\w]*(?:\.[A-Za-z_]\w*)+)(?=['"]|\s*$)/gm)) { const segs = m[2].split('.'); let to = null; for (let k = segs.length; k >= 2 && to == null; k--) to = pyMod.get(segs.slice(0, k).join('.')) ?? null; if (to != null) entries.add(to); }
  }
  for (const p of all.filter((x) => /(^|\/)pyproject\.toml$/.test(x) && !SKIP.test(x))) {
    const t = read(p) || '', d = dirOf(p), pk = [];
    for (const m of t.matchAll(/^\s*packages\s*=\s*\[([\s\S]*?)\]/gm)) { for (const x of m[1].matchAll(/include\s*=\s*"([^"]+)"/g)) pk.push(x[1]); if (!/include\s*=/.test(m[1])) for (const x of m[1].matchAll(/"([^"]+)"/g)) pk.push(x[1]); }
    for (const q of pk) { const base = path.posix.join(d, q).replace(/\/$/, '') + '/'; F.forEach((f, i) => { if (f.lang === 'python' && f.rel.startsWith(base) && !RX.test.test(f.rel)) entries.add(i); }); }
  }
  const runs = new Set(entries); for (const e of E.values()) if (typeof e.to === 'number' && (F[e.to].lang === 'python' || F[e.to].lang === 'go')) runs.add(e.to);
  // Go compiles every file of a package together: one used file keeps its package's other files alive
  const goDirs = new Set([...runs].filter((i) => F[i].lang === 'go').map((i) => dirOf(F[i].rel))); F.forEach((f, i) => { if (f.lang === 'go' && goDirs.has(dirOf(f.rel)) && !/_test\.go$/.test(f.rel)) entries.add(i); });
  for (const i of runs) { if (F[i].lang !== 'python') continue; let d = dirOf(F[i].rel); while (d) { const k = fileSet.get(d + '/__init__.py'); if (k == null) break; entries.add(k); d = dirOf(d); } }
}
const orphans = []; F.forEach((f, i) => { if (f.lang === 'rust' && f.crate && f.mod && f.mod.length && !entries.has(i) && !declaredFiles.has(i) && !declared.has(f.crate + '::' + f.mod.join('::'))) orphans.push(i); });
const referenced = new Set(); for (const e of E.values()) if (typeof e.to === 'number' && e.to !== e.i) referenced.add(e.to);
const mentions = [];
{
  const esc = (s) => s.replace(/[.*+?^$|()[\]{}\\]/g, '\\$&');
  const cand = F.map((f, i) => i).filter((i) => !referenced.has(i) && !entries.has(i) && F[i].lang !== 'rust' && !F[i].cat && F[i].nf < F[i].lines);
  const stems = cand.map((i) => [i, path.posix.basename(F[i].rel).replace(/\.(svelte\.ts|svelte\.js|d\.ts|[a-z]+)$/, '')]).filter(([, s]) => s.length >= 4);
  if (stems.length) {
    const hay = all.filter((p) => !SKIP.test(p) && /\.(rs|ts|tsx|mts|cts|js|jsx|mjs|cjs|svelte|vue|py|go|html|json|toml|ya?ml|css)$/.test(p));
    // Split each file into words once and look them up in a set. A name counts only as a whole word
    // ([\w$-] on neither side). This avoids one pattern with hundreds of alternatives, whose speed
    // depends heavily on the JavaScript engine (V8 and JavaScriptCore each choke on it in different cases).
    const words = new Set(), dotted = [], where = new Map(), hit = (s, p) => { let z = where.get(s); if (!z) where.set(s, (z = new Set())); z.add(p); };
    for (const [, s] of stems) (/^[\w$-]+$/.test(s) ? words.add(s) : dotted.push(s));
    const dottedRe = dotted.map((s) => [s, new RegExp('(^|[^\\w$-])' + esc(s) + '([^\\w$-]|$)')]);
    for (const p of hay) {
      if (/(^|\/)(package-lock\.json|pnpm-lock\.yaml|yarn\.lock|Cargo\.lock|poetry\.lock|composer\.lock)$/.test(p)) continue;
      let t; if (fileSet.has(p)) t = F[fileSet.get(p)].text; else { t = readCapped(path.join(ROOT, p), 2_000_000); if (t == null) continue; }
      if (words.size) for (const w of t.split(/[^\w$-]+/)) if (words.has(w)) hit(w, p);
      for (const [s, re] of dottedRe) if (t.includes(s) && re.test(t)) hit(s, p);
    }
    for (const [i, s] of stems) { const hits = [...(where.get(s) || [])].filter((p) => p !== F[i].rel).sort(); mentions.push([i, hits.length, hits.slice(0, 3)]); }
  }
}

mark("draft");
// ── draft model: inferred parts with layers from import direction ───────────
function inferLayers(ids, edges) {
  const adj = new Map(ids.map((k) => [k, new Set()])); for (const [a, b] of edges) if (a !== b && adj.has(a) && adj.has(b)) adj.get(a).add(b);
  let ix = 0; const idx = new Map(), low = new Map(), st = [], on = new Set(), comp = new Map(); let cn = 0;
  const go = (v) => { idx.set(v, ix); low.set(v, ix); ix++; st.push(v); on.add(v); for (const x of adj.get(v)) { if (!idx.has(x)) { go(x); low.set(v, Math.min(low.get(v), low.get(x))); } else if (on.has(x)) low.set(v, Math.min(low.get(v), idx.get(x))); } if (low.get(v) === idx.get(v)) { let x; do { x = st.pop(); on.delete(x); comp.set(x, cn); } while (x !== v); cn++; } };
  for (const k of ids) if (!idx.has(k)) go(k);
  const pred = new Map(); for (const [a, s] of adj) for (const b of s) { const ca = comp.get(a), cb = comp.get(b); if (ca !== cb) { if (!pred.has(cb)) pred.set(cb, new Set()); pred.get(cb).add(ca); } }
  const memo = new Map(), depth = (c) => { if (memo.has(c)) return memo.get(c); memo.set(c, 0); let d = 0; for (const p of (pred.get(c) || [])) d = Math.max(d, 1 + depth(p)); memo.set(c, d); return d; };
  const out = new Map(); let mx = 0; ids.forEach((k) => { const d = depth(comp.get(k)); out.set(k, d); mx = Math.max(mx, d); });
  if (mx > 5) ids.forEach((k) => out.set(k, Math.round(out.get(k) * 5 / mx)));
  return out;
}
const partEdges = []; for (const e of E.values()) { if (typeof e.to !== 'number' || e.nf) continue; const a = F[e.i].part, b = F[e.to].part; if (a !== b) partEdges.push([a, b]); }
const pIds = partsMeta.map((p) => p.id), inferred = inferLayers(pIds, partEdges);
const mxL = Math.max(0, ...inferred.values());
const autoLayerNames = Array.from({ length: mxL + 1 }, (_, k) => mxL === 0 ? 'All parts' : k === 0 ? 'Entry points' : k === mxL ? 'Foundation' : `Layer ${k + 1}`);

mark("write");
// ── write ───────────────────────────────────────────────────────────────────
const tooling = new Set(partsMeta.filter((p) => { const fs2 = F.filter((f) => f.part === p.id); const t = fs2.reduce((s, f) => s + f.lines, 0); return t && fs2.filter((f) => f.cat === 'tooling').reduce((s, f) => s + f.lines, 0) / t > 0.9; }).map((p) => p.id));
const out = {
  format: 'er-arch/1',
  extractor: { name: 'er-arch-extract', version: VERSION, sha: SELF, features: FEATURES },
  repo: { name: (MODEL && MODEL.name) || NAME, commit: COMMIT, branch: BRANCH, detached: HEAD_REF === 'HEAD', pushed: ON_REMOTE.length > 0, remoteBranches: ON_REMOTE.slice(0, 5), dirty: DIRTY, generatedAt: new Date().toISOString() },
  model: {
    source: MODEL && Array.isArray(MODEL.layers) && MODEL.layers.length ? 'declared' : 'inferred',
    file: modelPath ? path.relative(ROOT, modelPath) : null,
    layers: MODEL && Array.isArray(MODEL.layers) && MODEL.layers.length ? MODEL.layers : null,
    rules: (MODEL && MODEL.rules) || {},
    decisions: (MODEL && MODEL.decisions) || [],
    flows: (MODEL && MODEL.flows) || [],
    groups: ((MODEL && MODEL.groups) || []).map((g) => ({ id: slug(g.id || g.name), name: g.name || g.id, layer: g.layer, group: g.group ? slug(g.group) : '', layers: g.layers || [], description: g.description || '' })),
    description: (MODEL && MODEL.description) || '',
    nonFunctional: NF,
    autoTooling: AUTO_TOOLING,
  },
  // unit: the part's root folder ships on its own (its own manifest or Dockerfile), so folding it into another part is not a code move
  parts: partsMeta.map((p) => { const root = (p.paths || []).length === 1 && /\/\*\*$/.test(p.paths[0]) ? p.paths[0].slice(0, -3) : null; const unit = root != null && ['package.json', 'pyproject.toml', 'Cargo.toml', 'go.mod', 'Dockerfile', 'setup.py'].some((m) => fs.existsSync(path.join(ROOT, root, m))); return Object.assign({ id: p.id, name: p.name, layer: p.layer ?? null, group: p.group || '', inferredLayer: inferred.get(p.id) ?? 0, description: p.desc || '', kind: p.kind || (tooling.has(p.id) ? 'tool' : ''), paths: p.paths || [] }, unit ? { unit: true } : {}); }),
  inferredLayers: autoLayerNames,
  files: F.map((f) => [f.rel, f.part, f.lines, f.nf, f.cat, f.lang]),
  externals: [...EXT.values()],
  edges: [...E.values()].map((e) => [e.i, e.to, e.kind, e.nf, e.w, [...e.s.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5), e.l, e.typeRefs]),
  writers: [...writers.entries()].map(([i, w]) => [i, w[0], w[1]]),
  tables,
  entries: [...entries].sort((a, b) => a - b),
  pathRefs,
  adrs,
  reexports: [...reexports.entries()].map(([k, n]) => k.split('|').map(Number).concat([n])).sort((a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2]),
  orphans,
  mentions,
  change: CHANGE,
  warnings,
};
const outPath = path.resolve(outArg || `${NAME}.er-arch.json`);
const draftPath = !MODEL && !outPath.startsWith('/dev/') ? outPath.replace(/\.er-arch\.json$|\.json$/, '') + '.architecture.draft.json' : null;
for (const p of [outPath, draftPath]) { if (!p || p.startsWith('/dev/')) continue; let isLink = false; try { isLink = fs.lstatSync(p).isSymbolicLink(); } catch {} if (isLink) { console.error(`Refusing to write through a symlink: ${p}`); process.exit(1); } }
const writeOut = (p, data) => { if (p.startsWith('/dev/')) return fs.writeFileSync(p, data); const fd = fs.openSync(p, fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_TRUNC | NOFOLLOW, 0o666); try { fs.writeFileSync(fd, data); } finally { fs.closeSync(fd); } };
writeOut(outPath, JSON.stringify(out));
if (draftPath) {
  const draft = {
    name: NAME,
    description: 'Draft written by er-arch-extract. Rename the layers, move parts between them, add rules, then save as architecture.json in the repo root and run the script again.',
    layers: autoLayerNames,
    // deepest paths first: the first part that matches a file takes it, so pkgs/a/** must come before pkgs/**
    parts: partsMeta.map((p, k) => [p, k, Math.min(...(p.paths.length ? p.paths : ['']).map((x) => x.split('/').filter((s) => !/[*?]/.test(s)).length))]).sort((a, b) => b[2] - a[2] || a[1] - b[1]).map(([p]) => ({ id: p.id, name: p.name, layer: autoLayerNames[inferred.get(p.id) ?? 0], paths: p.paths })),
    rules: { allowed: {}, ports: {}, exceptions: [] },
    nonFunctional: { test: [], generated: [], dev: [], tooling: [] },
    decisions: [],
    flows: [],
  };
  writeOut(draftPath, JSON.stringify(draft, null, 2) + '\n');
}
const lines = F.reduce((s, f) => s + f.lines, 0), nfl = F.reduce((s, f) => s + f.nf, 0), langs = {}; F.forEach((f) => { langs[f.lang] = (langs[f.lang] || 0) + f.lines; });
console.log(`er-arch-extract ${VERSION} (${SELF}) · ${NAME} @ ${COMMIT.slice(0, 10)}${DIRTY ? ' (with local changes)' : ''}`);
console.log(`  ${F.length} code files, ${lines.toLocaleString()} lines (${Object.entries(langs).map(([k, v]) => `${k} ${Math.round(v / lines * 100)}%`).join(', ')})`);
console.log(`  ${Math.round(nfl / (lines || 1) * 100)}% non-functional (tests, generated, stories, tooling)`);
if (AUTO_TOOLING) console.log(`  ${AUTO_TOOLING} file${AUTO_TOOLING > 1 ? 's' : ''} recognised as build tooling (code generators, xtask, package.json build scripts)`);
if (CHANGE) { const fa = CHANGE.files.reduce((s, x) => s + x[3], 0), fd = CHANGE.files.reduce((s, x) => s + x[4], 0), up = CHANGE.deps.filter((d) => d[4] > 0 && !d[3]).length, dn = CHANGE.deps.filter((d) => d[4] < 0 && !d[3]).length; console.log(`  change since ${CHANGE.base === 'HEAD' ? 'HEAD (uncommitted)' : CHANGE.base} @ ${CHANGE.mergeBase.slice(0, 10)}: ${CHANGE.files.length} code files, +${fa} −${fd}; ${up} dependencies added, ${dn} removed`); }
console.log(`  ${partsMeta.length} parts (${partSource}), ${E.size} file-level dependencies, ${EXT.size} outside systems`);
for (const w of warnings) console.log(`  warning: ${w}`);
console.log(`  wrote ${outPath} (${Math.round(fs.statSync(outPath).size / 1024)} KB) in ${((Date.now() - t0) / 1000).toFixed(1)}s`);
if (draftPath) console.log(`  wrote ${draftPath}\n  No architecture.json found: parts and layers were inferred. Edit the draft and save it as architecture.json in the repo root to declare them.`);
if (TIMINGS) { mark('end'); console.log('\n  timings (' + (typeof Bun !== 'undefined' ? 'bun ' + Bun.version : 'node ' + process.versions.node) + ')'); for (const [s, ms] of __times) if (ms >= 1) console.log(`  ${String(Math.round(ms)).padStart(7)} ms  ${s}`); }
console.log('\nNext: open er Map, choose Import, and pick the .er-arch.json file.');
