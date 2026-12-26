#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const VERSION = '2026.12.25.1';
const SELF = (() => { try { return createHash('sha256').update(fs.readFileSync(fileURLToPath(import.meta.url))).digest('hex').slice(0, 10); } catch { return 'unknown'; } })();
const FEATURES = ['imports', 'processes', 'network', 'files', 'service-sdks', 'tauri-commands', 'tauri-events', 'tests-inline', 'generated-headers', 'entry-points', 'undeclared-modules', 'name-mentions', 'auto-tooling', 'model-validation', 'change', 'script-entries', 'import-meta-glob', 'framework-parts', 'knip-entries', 'tables', 'type-only-refs', 'path-string-entries', 'test-support-names', 'adr-event-names', 'test-feature-gates', 'reexports-by-path', 'run-identity', 'sdk-type-imports', 'rust-local-mods', 'ipc-call-position', 'ipc-wrappers', 'rust-net-calls', 'framework-entries', 'python-reachability', 'recipe-runs', 'generated-dirs', 'framework-conventions', 'deploy-configs', 'same-origin-helpers', 'specific-part-paths', 'type-position-import', 'untrusted-repo', 'cargo-targets', 'js-aliases', 'change-every-pass', 'model-shape', 'read-commit'];

const argv = process.argv.slice(2);
const opt = (name) => { const i = argv.indexOf(name); if (i < 0) return null; const v = argv[i + 1]; argv.splice(i, 2); return v; };
const TIMINGS = argv.includes('--timings') || !!process.env.ER_TIMINGS; if (argv.includes('--timings')) argv.splice(argv.indexOf('--timings'), 1);
const outArg = opt('-o') || opt('--out'), modelArg = opt('--model'), baseArg = opt('--base'), revArg = opt('--rev');
const __times = []; let __t = performance.now(), __sec = 'start';
const mark = (name) => { const t = performance.now(); __times.push([__sec, t - __t]); __t = t; __sec = name; };
const repoArg = argv[0] || '.';
const tty = (x) => String(x).replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g, (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'));
const GIT = (() => {
  const env = Object.assign({}, process.env, { GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' });
  const stop = (msg, e) => { console.error(msg + (e && e.stderr ? '\n' + tty(String(e.stderr).trim().slice(0, 400)) : '')); process.exit(1); };
  let listed = '';
  try { listed = execFileSync('git', ['-C', repoArg, 'config', '--null', '--get-regexp', '^filter\\.'], { encoding: 'utf8', env, maxBuffer: 1 << 30, stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { if (!(e.status === 1 && !e.stdout)) stop("Could not read the repository's git config, so its filter commands could not be turned off. Nothing was scanned.", e); }
  const drivers = new Set(listed.split('\0').map((r) => /^filter\.(.+)\.[^.\n]+(?:\n|$)/.exec(r)).filter(Boolean).map((m) => m[1]));
  const pairs = [['core.fsmonitor', 'false'], ['core.hooksPath', '/dev/null'], ...[...drivers].flatMap((d) => ['clean', 'smudge', 'process'].map((k) => [`filter.${d}.${k}`, '']).concat([[`filter.${d}.required`, 'false']]))];
  let ver = ''; try { ver = execFileSync('git', ['version'], { encoding: 'utf8', env, stdio: ['ignore', 'pipe', 'ignore'] }); } catch {}
  const v = /(\d+)\.(\d+)/.exec(ver), modern = !!v && (+v[1] > 2 || (+v[1] === 2 && +v[2] >= 31));
  if (modern) { pairs.forEach(([k, val], n) => { env['GIT_CONFIG_KEY_' + n] = k; env['GIT_CONFIG_VALUE_' + n] = val; }); env.GIT_CONFIG_COUNT = String(pairs.length); return { env, args: [] }; }
  const bad = pairs.find(([k]) => k.includes('='));
  if (bad) stop(`The repository's git config names a filter driver (${tty(bad[0].slice(0, 80))}) that git older than 2.31 cannot be told to turn off. Nothing was scanned; run with git 2.31 or later.`);
  return { env, args: pairs.flatMap(([k, val]) => ['-c', `${k}=${val}`]) };
})();
const gitRun = (cwd, a, maxBuffer = 1 << 30) => execFileSync('git', [...GIT.args, '-C', cwd, ...a], { encoding: 'utf8', env: GIT.env, maxBuffer, stdio: ['ignore', 'pipe', 'pipe'] });
const git = (...a) => gitRun(repoArg, a).trim();
const catBlobs = (rev, paths, max = MAX_CODE) => {
  const out = paths.map(() => null), ask = [], spec = (p) => rev == null ? p : `${rev}:${p}`;
  paths.forEach((p, k) => { if (p != null && !/[\n\r]/.test(p)) ask.push(k); });
  if (!ask.length) return out;
  const batch = (args, input, maxBuffer, encoding) => execFileSync('git', [...GIT.args, '-C', ROOT, 'cat-file', ...args], { input, encoding, env: GIT.env, maxBuffer, stdio: ['pipe', 'pipe', 'pipe'] });
  let info; try { info = batch(['--batch-check'], ask.map((k) => spec(paths[k]) + '\n').join(''), 1 << 30, 'utf8').split('\n'); } catch { return out; }
  const want = []; ask.forEach((k, n) => { const m = /^([0-9a-f]{40,64}) blob (\d+)$/.exec(info[n] || ''); if (m && +m[2] <= max) want.push([k, m[1], +m[2]]); });
  for (let a = 0; a < want.length;) {
    let b = a, size = 0; while (b < want.length && (b === a || size + want[b][2] <= BLOB_CHUNK)) size += want[b++][2] + 100;
    const part = want.slice(a, b); a = b;
    let buf; try { buf = batch(['--batch'], part.map((w) => w[1] + '\n').join(''), size + 4096); } catch { continue; }
    let pos = 0;
    for (const [k, sha] of part) { const nl = buf.indexOf(10, pos), m = nl < 0 ? null : /^(\S+) blob (\d+)$/.exec(buf.toString('latin1', pos, nl)); if (!m || m[1] !== sha) break; out[k] = buf.toString('utf8', nl + 1, nl + 1 + +m[2]); pos = nl + 2 + +m[2]; }
  }
  return out;
};
const BLOB_CHUNK = 256 * 1024 * 1024;
const tryGit = (...a) => { try { return git(...a); } catch { return ''; } };

let ROOT;
try { ROOT = git('rev-parse', '--show-toplevel'); } catch { console.error(`Not a git repository: ${tty(path.resolve(repoArg))}`); process.exit(1); }
const NAME = path.basename(ROOT);
const REV = revArg === null ? null : (() => {
  const oid = revArg && !revArg.startsWith('-') && !/[\u0000-\u001f]/.test(revArg) ? tryGit('rev-parse', '--verify', '--quiet', revArg + '^{commit}') : '';
  if (!/^[0-9a-f]{40,64}$/.test(oid)) { console.error(`--rev ${tty(revArg)}: not a commit this repository knows. Nothing was scanned.`); process.exit(1); }
  return oid;
})();
const AT = REV || 'HEAD', AT_HEAD = !REV || revArg === 'HEAD';
const COMMIT = REV || tryGit('rev-parse', 'HEAD') || 'uncommitted';
const HEAD_REF = AT_HEAD ? tryGit('rev-parse', '--abbrev-ref', 'HEAD') || '' : (/^refs\/heads\/(.+)$/.exec(tryGit('rev-parse', '--symbolic-full-name', revArg)) || [, 'HEAD'])[1];
const FIRST_COMMIT = COMMIT === 'uncommitted' ? '' : ((tryGit('rev-list', '--max-parents=0', AT) || '').split('\n').map((s) => s.trim()).filter((s) => /^[0-9a-f]{40,64}$/.test(s)).sort()[0] || '');
const ON_REMOTE = COMMIT === 'uncommitted' ? [] : (tryGit('branch', '-r', '--contains', AT, '--format=%(refname:short)') || '').split('\n').map((s) => s.trim()).filter((s) => s && !s.endsWith('/HEAD') && s.includes('/')).sort();
const BRANCH = HEAD_REF !== 'HEAD' || !ON_REMOTE.length ? HEAD_REF : (() => {
  const at = new Set((tryGit('branch', '-r', '--points-at', AT, '--format=%(refname:short)') || '').split('\n').map((x) => x.trim()));
  const moved = AT_HEAD && /checkout: moving from .+ to (\S+)$/.exec(tryGit('reflog', '-1', '--format=%gs', 'HEAD') || ''), pick = (xs) => xs.find((x) => x.startsWith('origin/')) || xs[0];
  const best = (moved && ON_REMOTE.find((b) => b === moved[1])) || pick(ON_REMOTE.filter((b) => at.has(b))) || (() => { let top = null, n = Infinity; for (const b of ON_REMOTE.slice(0, 50)) { const k = +(tryGit('rev-list', '--count', AT + '..' + b) || Infinity); if (k < n) { n = k; top = b; } } return top || ON_REMOTE[0]; })();
  return best.slice(best.indexOf('/') + 1);
})();
const OWN_OUTPUT = /(^|\/)[^/]*\.(er-arch|architecture\.draft)\.json$/;
const DIRTY = REV ? false : (() => { let z; try { z = gitRun(repoArg, ['status', '--porcelain', '-z', '--ignore-submodules=all']).split('\0'); } catch { return false; } for (let k = 0; k < z.length; k++) { const e = z[k]; if (!e) continue; if (/^[RC]|^.[RC]/.test(e)) k++; if (!OWN_OUTPUT.test(e.slice(3))) return true; } return false; })();
const t0 = Date.now();

mark("files");
const MAX_CODE = 1_499_999, MAX_READ = 2_000_000;
const NOFOLLOW = fs.constants.O_NOFOLLOW || 0, NONBLOCK = fs.constants.O_NONBLOCK || 0;
const readCapped = (p, max = MAX_READ) => {
  let fd = null;
  try {
    const st = fs.lstatSync(p); if (!st.isFile() || st.size > max) return null;
    fd = fs.openSync(p, fs.constants.O_RDONLY | NOFOLLOW | NONBLOCK); const st2 = fs.fstatSync(fd); if (!st2.isFile() || st2.size > max) return null;
    return fs.readFileSync(fd, 'utf8');
  } catch { return null; } finally { if (fd != null) try { fs.closeSync(fd); } catch {} }
};
const TREE = REV == null ? null : (() => {
  const m = new Map();
  for (const row of gitRun(ROOT, ['ls-tree', '-r', '-z', '-l', '--full-tree', REV]).split('\0')) { const t = row.indexOf('\t'); if (t < 0) continue; const [mode, type, oid, size] = row.slice(0, t).split(/ +/); m.set(row.slice(t + 1), { mode, type, oid, size: size === '-' ? -1 : +size }); }
  return m;
})();
const BLOBS = new Map();
const isBlob = (e) => !!e && e.type === 'blob' && e.mode !== '120000';
const loadBlobs = (rels) => { const want = rels.filter((p) => !BLOBS.has(p) && isBlob(TREE.get(p)) && TREE.get(p).size <= MAX_READ); const got = catBlobs(null, want.map((p) => TREE.get(p).oid), MAX_READ); want.forEach((p, k) => BLOBS.set(p, got[k])); };
const readRel = (rel, max = MAX_READ) => {
  if (!TREE) return readCapped(path.join(ROOT, rel), max);
  const e = TREE.get(rel); if (!isBlob(e) || e.size > max) return null;
  if (!BLOBS.has(rel)) loadBlobs([rel]);
  return BLOBS.get(rel) ?? null;
};
const sizeRel = (rel) => { if (TREE) { const e = TREE.get(rel); return isBlob(e) ? e.size : -1; } try { return fs.lstatSync(path.join(ROOT, rel)).size; } catch { return -1; } };
const isFileRel = (rel) => { if (TREE) return isBlob(TREE.get(rel)); try { return fs.lstatSync(path.join(ROOT, rel)).isFile(); } catch { return false; } };
let TREE_DIRS = null;
const existsRel = (rel) => { if (!TREE) return fs.existsSync(path.join(ROOT, rel)); if (TREE.has(rel)) return true; if (!TREE_DIRS) { TREE_DIRS = new Set(); for (const p of TREE.keys()) for (let k = p.indexOf('/'); k > 0; k = p.indexOf('/', k + 1)) TREE_DIRS.add(p.slice(0, k)); } return TREE_DIRS.has(rel); };
const read = (p) => readRel(p) ?? '';
const lineIndex = (text) => { const a = [0]; for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) a.push(i + 1); return a; };
const lineCount = (text) => { if (!text) return 0; let n = 0, k = -1; while ((k = text.indexOf('\n', k + 1)) >= 0) n++; return text.endsWith('\n') ? n : n + 1; };
const lineAt = (idx, pos) => { let lo = 0, hi = idx.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; if (idx[m] <= pos) lo = m; else hi = m - 1; } return lo + 1; };
const REAL_ROOT = (() => { try { return fs.realpathSync(ROOT); } catch { return ROOT; } })(), ROOT_PREFIX = REAL_ROOT.endsWith(path.sep) ? REAL_ROOT : REAL_ROOT + path.sep;
const inTree = TREE ? (p) => TREE.get(p)?.mode !== '120000' : (p) => { try { const abs = path.join(ROOT, p); return !fs.lstatSync(abs).isSymbolicLink() && fs.realpathSync(abs).startsWith(ROOT_PREFIX); } catch { return false; } };
const CODE = /\.(rs|ts|tsx|mts|cts|js|jsx|mjs|cjs|svelte|vue|astro|py|go)$/;
const MINIFIED = /\.min\.(js|mjs)$|\.bundle\.js$/;
const listedRaw = TREE ? [...TREE.keys()] : gitRun(ROOT, ['ls-files', '-z', '--cached', '--others', '--exclude-standard']).split('\0').filter(Boolean);
const listed = listedRaw.filter((p) => !p.includes('\uFFFD') && !OWN_OUTPUT.test(p)), badNames = listedRaw.filter((p) => p.includes('\uFFFD')).length;
const SKIP = (() => {
  const hard = new Set(['node_modules', '.next', '.nuxt', '.svelte-kit', '.output', 'coverage', '__pycache__', '.venv', 'site-packages', '.git', 'bower_components', 'jspm_packages', 'web_modules', '.yarn', '.pnpm-store', 'Pods', 'Carthage', '.terraform', '.turbo', '.vercel', '.netlify', '.angular', '.parcel-cache', '.docusaurus', '.expo', 'storybook-static', '.tox', '.nox', '.mypy_cache', '.pytest_cache', '.ruff_cache', '.eggs', 'third_party', 'third-party', '.gradle', '.dart_tool', 'elm-stuff']);
  const outDirs = new Set(['vendor', 'dist', 'build', 'out', 'target']), envDirs = new Set(['env', 'venv']);
  const roots = new Set(['']), venvs = new Set(), memo = new Map();
  const dirSkip = (s, k) => { const nm = s[k]; if (hard.has(nm) || nm.endsWith('.egg-info')) return true; const pre = s.slice(0, k).join('/'); return (outDirs.has(nm) && roots.has(pre)) || (envDirs.has(nm) && venvs.has(pre ? pre + '/' + nm : nm)); };
  for (const p of listed) {
    const s = p.split('/'), b = s[s.length - 1], d = s.slice(0, -1).join('/');
    if (b === 'pyvenv.cfg') venvs.add(d);
    else if (/^(Cargo\.toml|package\.json|go\.mod|pyproject\.toml|setup\.py|composer\.json|Gemfile|deno\.jsonc?)$/.test(b) && !s.slice(0, -1).some((x) => hard.has(x) || outDirs.has(x))) roots.add(d);
  }
  return { test: (p) => { let v = memo.get(p); if (v === undefined) { const s = p.split('/'); v = MINIFIED.test(p); for (let k = 0; !v && k < s.length - 1; k++) v = dirSkip(s, k); memo.set(p, v); } return v; } };
})();
const all = listed.filter(inTree);
const rels = all.filter((p) => CODE.test(p) && !SKIP.test(p) && isFileRel(p));
const fileSet = new Map(rels.map((p, i) => [p, i]));
const langOf = (p) => /\.rs$/.test(p) ? 'rust' : /\.py$/.test(p) ? 'python' : /\.go$/.test(p) ? 'go' : 'js';
const unscanned = { big: [], min: all.filter((p) => MINIFIED.test(p) && !SKIP.test(p.replace(MINIFIED, '.js'))) };
const TEXTY = /\.(json|jsonc|json5|toml|ya?ml|ini|cfg|sh|bash|zsh|html?|css|sql|just)$|(^|\/)(adr|adrs|decisions)\/[^/]+\.md$|(^|\/)(justfile|\.justfile|GNUmakefile|Makefile|makefile|go\.mod|setup\.py|requirements[\w.-]*\.txt|Dockerfile[\w.-]*)$|(^|\/)(vite|vitest|svelte|astro|nuxt|next|webpack|rollup)\.config\.(js|ts|mjs|cjs|mts)$/i;
if (TREE) loadBlobs(all.filter((p) => fileSet.has(p) || TEXTY.test(p)));
const F = rels.map((rel) => {
  const text = readRel(rel, MAX_CODE) ?? '';
  if (!text) { const size = sizeRel(rel); if (size > MAX_CODE) unscanned.big.push([rel, size]); }
  return { rel, lang: langOf(rel), text, lines: lineCount(text) };
});
if (TREE) for (const rel of rels) if (!TEXTY.test(rel)) BLOBS.delete(rel);

mark("model");
const stripJsonc = (s) => { const o = []; let q = null, comma = -1; for (let i = 0; i < s.length; i++) { const c = s[i], d = s[i + 1]; if (q) { o.push(c); if (c === '\\') { if (d !== undefined) o.push(d); i++; } else if (c === q) q = null; continue; } if (c === '"' || c === "'") { q = c; o.push(c); continue; } if (c === '/' && d === '/') { while (i < s.length && s[i] !== '\n') i++; o.push('\n'); continue; } if (c === '/' && d === '*') { i += 2; while (i < s.length && !(s[i] === '*' && s[i + 1] === '/')) i++; i++; continue; } if (c === '}' || c === ']') { let k = o.length - 1; while (k > comma && /\s/.test(o[k])) k--; if (k === comma && k >= 0) { o.splice(k, 1); comma = -1; } } if (c === ',') comma = o.length; o.push(c); } return o.join(''); };
const readJson = (rel) => { const t = readRel(rel); if (t == null) return null; try { return JSON.parse(stripJsonc(t)); } catch { return null; } };
const modelRel = modelArg ? null : ['architecture.json', '.architecture.json'].find(isFileRel);
const modelPath = modelArg ? path.resolve(modelArg) : modelRel ? path.join(ROOT, modelRel) : undefined;
const RAW_MODEL = !modelPath ? null : modelArg ? (() => { try { return JSON.parse(stripJsonc(fs.readFileSync(modelPath, 'utf8'))); } catch { return null; } })() : readJson(modelRel);
if (modelPath && !RAW_MODEL) { console.error(`Could not parse ${tty(modelPath)}. It must be JSON (comments allowed).`); process.exit(1); }
const isObj = (x) => !!x && typeof x === 'object' && !Array.isArray(x);
if (modelPath && !isObj(RAW_MODEL)) { console.error(`${tty(modelPath)} must hold a JSON object ({ "parts": [...], ... }); it holds ${Array.isArray(RAW_MODEL) ? 'a list' : typeof RAW_MODEL}.`); process.exit(1); }
const warnings = [];
const MODEL = !RAW_MODEL ? null : (() => {
  const m = RAW_MODEL, mf = path.basename(modelPath), o = {}, bad = (where, what) => warnings.push(`${mf}: ${where} ${what}; it was skipped.`);
  const str = (x) => typeof x === 'string';
  const strs = (x, where) => { if (x == null) return []; if (str(x)) return [x]; if (!Array.isArray(x)) { bad(where, 'is not a list of strings'); return []; } return x.filter((v, k) => str(v) || (bad(`${where}[${k}]`, 'is not a string'), false)); };
  const list = (x, where) => { if (x == null) return []; if (Array.isArray(x)) return x; bad(where, 'is not a list'); return []; };
  const own = (x, where) => Object.entries(x).filter(([k]) => k !== '__proto__' || (bad(`${where}["__proto__"]`, 'is a reserved key'), false));
  const named = (x, where) => { if (!isObj(x)) { bad(where, 'is not an object'); return null; } if (!(str(x.id) && x.id) && !(str(x.name) && x.name)) { bad(where, 'has no id or name'); return null; } return x; };
  for (const k of ['name', 'description']) if (str(m[k])) o[k] = m[k];
  if (m.layers != null) { if (Array.isArray(m.layers)) o.layers = strs(m.layers, 'layers'); else bad('layers', 'is not a list of strings'); }
  if (m.parts != null) o.parts = list(m.parts, 'parts').map((p, k) => { const x = named(p, `parts[${k}]`); if (!x) return null; const y = { id: str(x.id) && x.id ? x.id : undefined, name: str(x.name) && x.name ? x.name : undefined, paths: strs(x.paths, `parts[${k}].paths`), globs: strs(x.globs, `parts[${k}].globs`) }; for (const f of ['layer', 'group', 'description', 'kind']) if (str(x[f])) y[f] = x[f]; return y; }).filter(Boolean);
  if (m.groups != null) o.groups = list(m.groups, 'groups').map((g, k) => { const x = named(g, `groups[${k}]`); if (!x) return null; const y = { id: str(x.id) && x.id ? x.id : undefined, name: str(x.name) && x.name ? x.name : undefined, layers: strs(x.layers, `groups[${k}].layers`) }; for (const f of ['layer', 'group', 'description']) if (str(x[f])) y[f] = x[f]; return y; }).filter(Boolean);
  if (m.nonFunctional != null) { if (isObj(m.nonFunctional)) { o.nonFunctional = {}; for (const k of ['test', 'generated', 'dev', 'tooling']) if (m.nonFunctional[k] != null) o.nonFunctional[k] = strs(m.nonFunctional[k], `nonFunctional.${k}`); } else bad('nonFunctional', 'is not an object'); }
  if (m.rules != null) {
    if (!isObj(m.rules)) bad('rules', 'is not an object');
    else {
      const r = m.rules, y = {};
      if (r.allowed != null) { if (isObj(r.allowed)) { y.allowed = {}; for (const [k, v] of own(r.allowed, 'rules.allowed')) y.allowed[k] = strs(v, `rules.allowed.${k}`); } else bad('rules.allowed', 'is not an object'); }
      if (r.independent != null) y.independent = strs(r.independent, 'rules.independent');
      if (r.exceptions != null) y.exceptions = list(r.exceptions, 'rules.exceptions').map((x, k) => { if (!isObj(x)) { bad(`rules.exceptions[${k}]`, 'is not an object'); return null; } const e = {}; for (const f of ['from', 'to', 'path', 'why', 'kind', 'reason']) if (x[f] != null) { if (str(x[f])) e[f] = x[f]; else bad(`rules.exceptions[${k}].${f}`, 'is not a string'); } return e; }).filter(Boolean);
      if (r.ports != null) { if (isObj(r.ports)) { y.ports = {}; for (const [k, v] of own(r.ports, 'rules.ports')) if (str(v)) y.ports[k] = v; else bad(`rules.ports["${k}"]`, 'is not a string'); } else bad('rules.ports', 'is not an object'); }
      for (const [k, v] of own(r, 'rules')) if (!(k in y) && !['allowed', 'independent', 'exceptions', 'ports'].includes(k)) y[k] = v;
      o.rules = y;
    }
  }
  if (m.flows != null) o.flows = list(m.flows, 'flows').map((fl, k) => { if (!isObj(fl)) { bad(`flows[${k}]`, 'is not an object'); return null; } if (!Array.isArray(fl.steps)) { bad(`flows[${k}].steps`, 'is not a list'); return null; } const y = { steps: fl.steps.filter((st, n) => (Array.isArray(st) && st.length >= 2 && str(st[0]) && str(st[1])) || (bad(`flows[${k}].steps[${n}]`, 'is not a [from, to] pair'), false)).map((st) => st.slice(0, 4).map((v) => (str(v) ? v : ''))) }; for (const f of ['name', 'description']) if (str(fl[f])) y[f] = fl[f]; return y; }).filter(Boolean);
  if (m.decisions != null) o.decisions = list(m.decisions, 'decisions').map((d, k) => { if (!isObj(d)) { bad(`decisions[${k}]`, 'is not an object'); return null; } const y = {}; for (const f of ['ref', 'title', 'door', 'why']) if (d[f] != null) { if (!str(d[f])) { bad(`decisions[${k}].${f}`, 'is not a string'); return null; } y[f] = d[f]; } if (!y.ref && !y.title) { bad(`decisions[${k}]`, 'has no ref or title'); return null; } return y; }).filter(Boolean);
  return o;
})();

const reEsc = (x) => String(x).replace(/[.*+?^$|()[\]{}\\/]/g, '\\$&');
const NONE = Object.freeze(Object.create(null));
const warnOnce = (w) => { if (!warnings.includes(w)) warnings.push(w); };
const clip = (s, n = 120) => (s.length > n ? s.slice(0, n) + '…' : s);
const GLOB_MAX = 500, BRACE_MAX = 256;
const globRe = (g, exact) => {
  g = String(g);
  if (g.length > GLOB_MAX) { warnOnce(`Glob "${clip(g)}" is longer than ${GLOB_MAX} characters; it was skipped.`); return { test: () => false }; }
  const T = [];
  for (let i = 0; i < g.length; i++) { const c = g[i]; if (c === '*' && g[i + 1] === '*') { if (g[i + 2] === '/') { T.push(['skip'], ['any'], ['ch', '/']); i += 2; } else { T.push(['any']); i++; } } else if (c === '*') { if (T.length && T[T.length - 1][0] === 'star') continue; T.push(['star']); } else if (c === '?') T.push(['one']); else T.push(['ch', c]); }
  const m = T.length;
  const close = (S) => { for (let k = 0; k < m; k++) { if (!S[k]) continue; const t = T[k][0]; if (t === 'star' || t === 'any') S[k + 1] = 1; else if (t === 'skip') { S[k + 1] = 1; S[k + 3] = 1; } } return S; };
  return { test(p) {
    let S = new Uint8Array(m + 1); S[0] = 1; close(S);
    for (let i = 0; i < p.length; i++) {
      if (!exact && S[m] && p[i] === '/') return true;
      const c = p[i], N = new Uint8Array(m + 1); let any = false;
      for (let k = 0; k < m; k++) { if (!S[k]) continue; const [t, v] = T[k]; if (t === 'ch') { if (c === v) { N[k + 1] = 1; any = true; } } else if (t === 'one') { if (c !== '/') { N[k + 1] = 1; any = true; } } else if (t === 'star') { if (c !== '/') { N[k] = 1; any = true; } } else if (t === 'any') { N[k] = 1; any = true; } }
      if (!any) return false; S = close(N);
    }
    return !!S[m];
  } };
};
const expandBraces = (g) => {
  if (g.length > GLOB_MAX) { warnOnce(`Glob "${clip(g)}" is longer than ${GLOB_MAX} characters; it was skipped.`); return []; }
  let out = [g];
  for (;;) {
    const next = []; let more = false;
    for (const s of out) { const m = s.match(/\{([^{}]*)\}/); if (!m) { next.push(s); continue; } more = true; for (const x of m[1].split(',')) next.push(s.slice(0, m.index) + x + s.slice(m.index + m[0].length)); if (next.length > BRACE_MAX) { warnOnce(`Glob "${clip(g)}" expands to more than ${BRACE_MAX} patterns; it was skipped.`); return []; } }
    if (!more) return next; out = next;
  }
};
const anyGlob = (globs) => { const rs = (Array.isArray(globs) ? globs : []).filter((x) => typeof x === 'string').flatMap((x) => expandBraces(x)).map((x) => globRe(x)); return (p) => rs.some((r) => r.test(p)); };

mark("non-functional");
const NF = MODEL && MODEL.nonFunctional ? MODEL.nonFunctional : {};
const userNf = { test: anyGlob(NF.test), generated: anyGlob(NF.generated), dev: anyGlob(NF.dev), tooling: anyGlob(NF.tooling) };
const RX = {
  test: /(^|\/)(tests?|__tests__|spec|specs|e2e|__mocks__|fixtures?|testdata|test[-_]data|test[-_]utils|test[-_]support|testing)(\/|$)|\.(test|spec)\.[a-z]+$|[-.]fixtures\.[\w.]+$|-test-utils\.[\w.]+$|\.types\.svelte$|_test\.(go|py|ts|tsx|js|mjs)$|(^|\/)test_[^/]*\.py$|(^|\/)conftest\.py$|_tests?\.rs$|(^|\/)tests?\.rs$|golden/,
  generated: /(^|\/)(generated|__generated__|gen|autogen)(\/|$)|\.(gen|generated|pb)\.[a-z]+$|_pb2(_grpc)?\.py$|\.pb\.go$|\.d\.ts$/,
  dev: /\.stories\.[a-z]+$|-story-data\.[\w.]+$|(^|\/)(stories|storybook|\.storybook|playgrounds?|examples?|demos?|benches|benchmarks?|sandbox)(\/|$)/,
  tooling: /(^|\/)\.github(\/|$)|(^|\/)(?!app\.config\.)[\w.-]+\.config\.(js|ts|mjs|cjs)$|(^|\/)(gulpfile|gruntfile|webpack\.[\w.]+|rollup\.[\w.]+|babel\.config)\.(js|ts|mjs|cjs)$|(^|\/)(setup|noxfile|fabfile)\.py$|(^|\/)build\.rs$/,
};
const TOOL_DIRS = new Set(['scripts', 'tools', 'tooling', 'ci', 'docs']);
const toolingDir = (rel) => { const s = rel.split('/'); for (let k = 0; k < s.length - 1; k++) { if (s[k] === 'src') return false; if (TOOL_DIRS.has(s[k])) return true; } return false; };
const TEST_SUPPORT = /(^|\/|-)test-(data|helpers|utils)\.[\w.]+$|[-.]mocks\.[\w.]+$|(^|\/)mocks\.[\w.]+$|\.mock\.[\w.]+$|[-.](test-)?harness\.[\w.]+$|Test(Harness|Wrapper|Helpers?)?\.svelte$|TestHelpers?\.[\w.]+$|Story\.svelte$|[-.]fixture\.[\w.]+$|\.cases\.[\w.]+$|(^|\/)mock[-_][\w.-]+\.[\w.]+$|(^|\/)(__fixtures__|test-setup|mock-data)\//;
const GEN_DIRS = [], ALL_DIRS = new Set(), ALL_FILES = new Set(all); for (const p of all) for (let k = p.indexOf('/'); k >= 0; k = p.indexOf('/', k + 1)) ALL_DIRS.add(p.slice(0, k + 1));
const shCwds = (p, t) => { const m = /^[ \t]*cd[ \t]+["']?\$\([ \t]*dirname[ \t]+["']?(?:\$0|\$\{0\}|\$\{BASH_SOURCE(?:\[0\])?\}|\$BASH_SOURCE)["']?[ \t]*\)((?:\/\.\.)*)\/?["']?[ \t]*(?:[;&#]|$)/m.exec(t), own = p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : ''; if (!m) return [...new Set(['', own])]; const d = path.posix.normalize(path.posix.join(own || '.', '.' + m[1])); return [d === '.' || d.startsWith('..') ? '' : d]; };
for (const p of all.filter((x) => /\.sh$/.test(x) && !SKIP.test(x))) {
  const t = read(p);
  const vars = Object.create(null), cwds = shCwds(p, t);
  for (const m of t.matchAll(/^[ \t]*([A-Za-z_]\w*)=["']?([\w./-]+)["']?[ \t]*$/gm)) vars[m[1]] = m[2];
  const mk = [...t.matchAll(/mkdir\s+-p\s+["']?([\w./${}-]+)/g)].map((x) => x[1]).sort(), made = (a) => { let lo = 0, hi = mk.length; while (lo < hi) { const mid = (lo + hi) >> 1; if (mk[mid] < a) lo = mid + 1; else hi = mid; } return lo < mk.length && mk[lo].startsWith(a); };
  for (const m of t.matchAll(/\brm\s+-r[f]?\s+["']?((?:\$\{?\w+\}?|[\w.-])[\w./${}-]*)["']?/g)) { const raw = /\$\{?(\w+)\}?/.test(m[1]) && m[1].match(/\$\{?(\w+)\}?/g).some((x) => !vars[x.replace(/[${}]/g, '')]) ? '' : m[1].replace(/\$\{?(\w+)\}?/g, (_, v) => vars[v]); if (raw && !raw.startsWith('/') && raw !== '.' && made(m[1])) { const hit = cwds.map((c) => path.posix.normalize(path.posix.join(c, raw)).replace(/\/$/, '') + '/').find((g) => ALL_DIRS.has(g)); if (hit) GEN_DIRS.push(hit); } }
}
const category = (f) => {
  if (GEN_DIRS.some((g) => f.rel.startsWith(g))) { f.catBy = 'a build script'; return 'generated'; }
  for (const k of ['test', 'generated', 'dev', 'tooling']) if (userNf[k](f.rel)) { f.catBy = 'architecture.json'; return k; }
  if (/^\s*(\/\/|#|\/\*)[^\n]*(@generated|Code generated|DO NOT EDIT|this file (?:was|is) (?:auto-?)?generated|auto-?generated (?:file|code|by))/im.test(f.text.slice(0, 600)) || /^\s*(\/\/|#|\/\*)\s*generated by\b/im.test(f.text.slice(0, 300))) { f.catBy = 'a header comment'; return 'generated'; }
  for (const k of ['test', 'generated', 'dev', 'tooling']) if (RX[k].test(f.rel)) return k;
  if (/(^|\/)tasks\.py$/.test(f.rel) && /^[ \t]*(?:from[ \t]+invoke[ \t]+import|import[ \t]+invoke\b)/m.test(f.text)) return 'tooling';
  if (toolingDir(f.rel)) return 'tooling';
  return TEST_SUPPORT.test(f.rel) ? 'test' : '';
};
F.forEach((f) => {
  f.cat = category(f);
  f.t0 = f.cat ? 0 : -1;
  if (!f.cat && f.lang === 'rust') { let pend = false; const ls = f.text.split('\n'); for (let i = 0; i < ls.length; i++) { const ln = ls[i]; if (/^#\[cfg\(test\)\]/.test(ln)) pend = true; else if (pend && /^(pub(\([a-z]+\))?\s+)?mod\s+\w+/.test(ln)) { f.t0 = i; break; } else if (pend && ln.trim() && !/^#\[/.test(ln)) pend = false; } }
  f.nf = f.t0 < 0 ? 0 : Math.max(0, f.lines - f.t0);
});

mark("packages");
const dirOf = (p) => { const d = path.posix.dirname(p); return d === '.' ? '' : d; };
const manifests = all.filter((p) => !SKIP.test(p) && /(^|\/)(Cargo\.toml|package\.json|go\.mod|pyproject\.toml|setup\.py)$/.test(p));
const TYPE_KEYS = new Set(['types', 'typings']);
const condLeaves = (v, types, inTypes) => typeof v === 'string' ? (inTypes === types ? [v] : []) : Array.isArray(v) ? v.flatMap((x) => condLeaves(x, types, inTypes)) : v && typeof v === 'object' ? Object.entries(v).flatMap(([k, x]) => condLeaves(x, types, inTypes || TYPE_KEYS.has(k))) : [];
const exportLeaves = (v) => [...condLeaves(v, false, false), ...condLeaves(v, true, false)];
const crates = new Map(), libNames = Object.create(null);
const npm = new Map();
const gomods = [];
const pkgDirs = new Map();
let tauriCrate = null;
for (const m of manifests) {
  const dir = dirOf(m), base = path.posix.basename(m), t = read(m);
  if (base === 'Cargo.toml') {
    const secs = t.split(/^\[/m), sec = secs.find((s) => s.startsWith('package]')), nm = sec && (sec.match(/^[ \t]*name[ \t]*=[ \t]*"([^"\n]+)"/m) || [])[1];
    if (nm) {
      const key = nm.replace(/-/g, '_'), val = (body, k) => (new RegExp('^[ \\t]*' + k + '[ \\t]*=[ \\t]*"([^"\\n]+)"', 'm').exec(body) || [])[1], at = (p) => path.posix.normalize(path.posix.join(dir, p));
      const c = { dir, src: (dir ? dir + '/' : '') + 'src', lib: null, roots: [], deps: Object.create(null) };
      for (const s of secs) {
        const head = s.slice(0, s.indexOf('\n') < 0 ? s.length : s.indexOf('\n')).trim();
        if (head === 'lib]') { const ln = val(s, 'name'), lp = val(s, 'path'); if (ln && ln.replace(/-/g, '_') !== key) libNames[ln.replace(/-/g, '_')] = key; if (lp) { c.lib = at(lp); c.roots.push(c.lib); } }
        else if (/^\[(bin|example|test|bench)\]\]$/.test(head)) { const bp = val(s, 'path'); if (bp) c.roots.push(at(bp)); }
        else if (/(^|\.)(dev-|build-)?dependencies\]$/.test(head)) { for (const m of s.matchAll(/^[ \t]*([A-Za-z_][\w-]*)[ \t]*=[ \t]*\{[^}\n]*\bpackage[ \t]*=[ \t]*"([^"\n]+)"/gm)) c.deps[m[1].replace(/-/g, '_')] = m[2].replace(/-/g, '_'); }
        else { const dm = /(?:^|\.)(?:dev-|build-)?dependencies\.([A-Za-z_][\w-]*)\]$/.exec(head), pk = dm && val(s, 'package'); if (pk) c.deps[dm[1].replace(/-/g, '_')] = pk.replace(/-/g, '_'); }
      }
      crates.set(key, c); pkgDirs.set(dir, nm); if (/^[ \t]*tauri[ \t]*=/m.test(t)) tauriCrate = key;
    }
  }
  else if (base === 'package.json') { const j = readJson(m); if (j && j.name) { const ex = j.exports, subMap = ex && typeof ex === 'object' && !Array.isArray(ex) && Object.keys(ex).some((k) => k.startsWith('.')) ? ex : null; const root = subMap ? subMap['.'] : ex; npm.set(j.name, { dir, entries: [j.source, j.module, ...condLeaves(root, false, false), j.main, ...condLeaves(root, true, false)].filter((x) => typeof x === 'string' && x), subpaths: subMap || {} }); if (!j.workspaces || dir) pkgDirs.set(dir, j.name); } }
  else if (base === 'go.mod') { const mm = t.match(/^module\s+(\S+)/m); if (mm) { gomods.push({ mod: mm[1], dir }); pkgDirs.set(dir, mm[1].split('/').pop()); } }
  else { const nm = (t.match(/^[ \t]*name[ \t]*=[ \t]*["']([^"'\n]+)/m) || [])[1]; pkgDirs.set(dir, nm || path.posix.basename(dir) || NAME); }
}

mark("build");
const TOOL_STEPS = new Set(['gen', 'codegen', 'generate', 'build', 'lint', 'format', 'fmt', 'check', 'typecheck', 'migrate', 'seed', 'release', 'deploy', 'prepare', 'postinstall']);
const RUNNERS = new Set(['node', 'tsx', 'ts-node', 'bun', 'deno', 'python', 'python3', 'vite-node', 'esno', 'jiti']);
const scriptRuns = [];
for (const m of manifests.filter((x) => /package\.json$/.test(x))) {
  const j = readJson(m) || {}, d = dirOf(m);
  for (const [name, cmd] of Object.entries(j.scripts || {})) for (const seg of String(cmd).split(/&&|\|\||[;|]/)) {
    let runner = false, ran = false;
    for (const w of seg.split(/\s+/)) {
      const tok = w.replace(/^['"]|['"]$/g, ''); if (RUNNERS.has(tok)) runner = true; if (!CODE.test(tok)) continue;
      const rel = path.posix.normalize(path.posix.join(d, tok)); if (!fileSet.has(rel)) continue;
      scriptRuns.push([rel, name, runner && !ran]); if (runner) ran = true;
    }
  }
}
for (const jf of all.filter((p) => /(^|\/)(justfile|Justfile|\.justfile|[\w.-]+\.just|Makefile|makefile|GNUmakefile)$|\.sh$/.test(p) && !SKIP.test(p))) {
  const sh = /\.sh$/.test(jf), text = read(jf) || '', starts = sh ? shCwds(jf, text) : [dirOf(jf)]; let recipe = sh ? path.posix.basename(jf, '.sh') : '', wd = '', setWd = '', recipeWd = '';
  for (const line of text.split('\n')) {
    const sw = /^set\s+working-directory\s*:=\s*['"]([^'"]+)['"]/.exec(line); if (sw) { setWd = sw[1]; continue; }
    const at = /^\[working-directory\(\s*['"]([^'"]+)['"]\s*\)\]/.exec(line); if (at) { wd = at[1]; continue; }
    if (!sh && /^[A-Za-z_]/.test(line)) { const h = /^([A-Za-z_][\w-]*)[^:=]*:(?!=)/.exec(line); recipe = h ? h[1] : ''; recipeWd = wd || setWd; wd = ''; continue; }
    if (!recipe || (!sh && !/^\s/.test(line))) continue;
    let cwds = starts.map((d) => path.posix.join(d, recipeWd));
    for (const seg of line.split(/&&|\|\||[;|]/)) {
      const cd = /^\s*cd\s+(\S+)\s*$/.exec(seg); if (cd) { cwds = cwds.map((c) => path.posix.join(c, cd[1])); continue; }
      let runner = false, ran = false;
      for (const w of seg.trim().split(/\s+/)) {
        const tok = w.replace(/^['"]|['"]$/g, ''); if (RUNNERS.has(tok)) runner = true; if (!CODE.test(tok)) continue;
        const rel = cwds.map((c) => path.posix.normalize(path.posix.join(c, tok))).find((x) => fileSet.has(x)); if (rel == null) continue;
        scriptRuns.push([rel, recipe, runner && !ran]); if (runner) ran = true;
      }
    }
  }
}
let AUTO_TOOLING = 0;
const GEN_WORDS = new Set(['gen', 'codegen', 'generate', 'generator', 'export', 'exporter', 'schema', 'schemas', 'bindings', 'bindgen', 'xtask']);
{
  const auto = new Set();
  for (const [, c] of crates) {
    const hasLib = fileSet.has(c.src + '/lib.rs') || (c.lib != null && fileSet.has(c.lib));
    for (const f of F) { if (hasLib && f.rel.startsWith(c.src + '/bin/') && f.rel.slice(c.src.length + 5).split('/')[0].replace(/\.rs$/, '').split(/[^a-z0-9]+/i).some((w) => GEN_WORDS.has(w.toLowerCase()))) auto.add(f.rel); if (/(^|\/)xtask$/.test(c.dir) && f.rel.startsWith(c.dir + '/')) auto.add(f.rel); }
  }
  for (const [rel, name, run] of scriptRuns) if (run && name.split(/[^a-z0-9]+/i).some((w) => TOOL_STEPS.has(w.toLowerCase()))) auto.add(rel);
  const QUALITY_STEPS = new Set([...TOOL_STEPS, 'clippy', 'crap', 'coverage', 'mutants', 'bench', 'audit']);
  const runtimeDeps = new Set();
  for (const [, c] of crates) { const t = read(path.posix.join(c.dir, 'Cargo.toml')); for (const sec of t.split(/^\[/m)) { const head = sec.slice(0, sec.indexOf(']')); if (!/(^|\.)dependencies$/.test(head) || /dev-dependencies$/.test(head)) continue; for (const m of sec.matchAll(/^[ \t]*([A-Za-z_][\w-]*)[ \t]*=/gm)) runtimeDeps.add(m[1].replace(/-/g, '_')); } }
  for (const jf of all.filter((p) => /^(justfile|Justfile|\.justfile|Makefile|makefile|GNUmakefile)$/.test(p))) {
    let recipe = ''; const text = read(jf);
    for (const line of text.split('\n')) {
      if (/^[A-Za-z_]/.test(line)) { const h = /^([A-Za-z_][\w-]*)[^:=]*:(?!=)/.exec(line); recipe = h ? h[1] : ''; continue; }
      const m = /\bcargo\s+run\b.{0,400}?(?:-p|--package)\s+([\w-]+)/.exec(line); if (!m || !recipe || !recipe.split(/[^a-z0-9]+/i).some((w) => QUALITY_STEPS.has(w.toLowerCase()))) continue;
      const name = m[1].replace(/-/g, '_'), c = crates.get(name), bin = (/--bin\s+([\w-]+)/.exec(line) || [])[1]; if (!c) continue;
      if (bin) { for (const f of [c.src + '/bin/' + bin + '.rs', c.src + '/bin/' + bin + '/main.rs']) if (fileSet.has(f)) auto.add(f); }
      else if (!runtimeDeps.has(name)) F.forEach((f) => { if (f.rel.startsWith((c.dir ? c.dir + '/' : '') + 'src/')) auto.add(f.rel); });
    }
  }
  F.forEach((f) => { if (!f.cat && auto.has(f.rel)) { f.cat = 'tooling'; f.nf = f.lines; f.t0 = 0; AUTO_TOOLING++; } });
}

mark("parts");
const slug = (s) => s.replace(/\/\(([^/()]*)\)/g, '/$1-group').replace(/^\(|\)$/g, '').replace(/[^\w.-]+/g, '·').replace(/^·|·$/g, '') || 'root';
let partOf, partsMeta = [], partSource;
const memoPart = (fn) => { const M = new Map(); return (rel) => { let v = M.get(rel); if (v === undefined) { v = fn(rel); M.set(rel, v); } return v; }; };
if (MODEL && Array.isArray(MODEL.parts) && MODEL.parts.length) {
  partSource = 'declared';
  const ms = MODEL.parts.map((p) => { const pats = [...p.paths, ...p.globs]; return { id: slug(p.id || p.name), name: p.name || p.id, layer: p.layer, group: p.group ? slug(p.group) : '', desc: p.description || '', kind: p.kind || '', m: anyGlob(pats), paths: pats }; });
  const spec = (g) => (/[*?{]/.test(g) ? g.replace(/[*?{].*$/, '').length : 1000 + g.length);
  ms.forEach((p) => { p.each = p.paths.map((g) => [anyGlob([g]), spec(g)]); });
  partOf = (rel) => { let best = null, score = -1; for (const p of ms) for (const [m, s] of p.each) if (s > score && m(rel)) { best = p; score = s; } return best ? best.id : 'unassigned'; };
  partsMeta = ms.map(({ id, name, layer, group, desc, kind, paths }) => ({ id, name, layer, group, desc, kind, paths }));
  ms.forEach((p) => { if (!rels.some((r) => p.m(r))) warnings.push(`Part "${p.name}" matches no files: ${JSON.stringify(p.paths)}`); });
} else {
  partSource = 'inferred';
  const dirs = [...pkgDirs.keys()].filter((d) => d !== '' || pkgDirs.size === 1).sort((a, b) => b.length - a.length);
  const dirSet = new Set(dirs), inPkg = (rel) => { for (let d = dirOf(rel); ; d = dirOf(d)) { if (dirSet.has(d)) return d; if (!d) return undefined; } };
  const code = F.filter((f) => !f.cat);
  const lines = (pred) => code.filter((f) => pred(f.rel)).reduce((s, f) => s + f.lines, 0) || 0;
  const total = lines(() => true) || 1;
  if (dirs.filter((d) => d !== '').length >= 2) {
    partOf = memoPart((rel) => { const d = inPkg(rel); if (d != null && d !== '') return d; const s = rel.split('/'); return s.length > 1 ? s[0] : '(root files)'; });
  } else {
    const roots = ['src', 'lib', 'app', 'pkg', 'internal', 'cmd', 'source', 'packages', 'apps', 'services'].filter((r) => lines((p) => p.startsWith(r + '/')) / total >= 0.12);
    partOf = memoPart((rel) => { const r = roots.find((x) => rel.startsWith(x + '/')); if (r) { const rest = rel.slice(r.length + 1).split('/'); return rest.length > 1 ? `${r}/${rest[0]}` : `${r} (files)`; } const s = rel.split('/'); return s.length > 1 ? s[0] : '(root files)'; });
  }
  for (let round = 0; round < 3; round++) {
    const sizes = new Map(); code.forEach((f) => { const p = partOf(f.rel); sizes.set(p, (sizes.get(p) || 0) + f.lines); });
    const [big, n] = [...sizes.entries()].sort((a, b) => b[1] - a[1])[0] || [];
    if (!big || n / total < 0.6 || big.endsWith('(files)') || big.startsWith('(')) break;
    const sub = new Set(code.filter((f) => partOf(f.rel) === big).map((f) => f.rel.slice(big.length + 1).split('/')).filter((s) => s.length > 1).map((s) => s[0]));
    if (sub.size < 2) break;
    const prev = partOf; partOf = memoPart((rel) => { const p = prev(rel); if (p !== big) return p; const rest = rel.slice(big.length + 1).split('/'); return rest.length > 1 ? `${big}/${rest[0]}` : `${big} (files)`; });
  }
  for (const d of all.filter((p) => /(^|\/)svelte\.config\.(js|ts|mjs|cjs)$/.test(p)).map(dirOf)) {
    const pre = d ? d + '/' : '', routes = pre + 'src/routes', server = pre + 'src/lib/server';
    if (!rels.some((r) => r.startsWith(routes + '/'))) continue;
    const nIn = new Map(); for (const r of rels) if (r.startsWith(server + '/')) { const s = r.slice(server.length + 1).split('/'); if (s.length > 1) nIn.set(s[0], (nIn.get(s[0]) || 0) + 1); }
    const own = (r, seg) => r === routes ? seg.startsWith('(') || seg === 'api' : (nIn.get(seg) || 0) >= 10;
    const prev = partOf; partOf = memoPart((rel) => { for (const r of [routes, server]) if (rel.startsWith(r + '/')) { const rest = rel.slice(r.length + 1).split('/'); return rest.length > 1 && own(r, rest[0]) ? `${r}/${rest[0]}` : `${r} (other)`; } return prev(rel); });
  }
  const ids = new Set(F.map((f) => partOf(f.rel)));
  let preCap = null;
  if (ids.size > 28) { const sizes = new Map(); F.forEach((f) => { const p = partOf(f.rel); sizes.set(p, (sizes.get(p) || 0) + f.lines); }); const fn = new Map(); F.forEach((f) => { const p = partOf(f.rel); fn.set(p, (fn.get(p) || 0) + f.lines - f.nf); });
    const keep = new Set([...sizes.entries()].sort((a, b) => fn.get(b[0]) - fn.get(a[0]) || b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).slice(0, 27).map((x) => x[0])); const prev = partOf; preCap = prev; partOf = memoPart((rel) => { const p = prev(rel); return keep.has(p) ? p : '(small folders)'; }); }
  const raw = [...new Set(F.map((f) => partOf(f.rel)))];
  const members = new Map(); F.forEach((f) => { const p = partOf(f.rel); if (!members.has(p)) members.set(p, []); members.get(p).push(f.rel); });
  const pathsFor = (p, rs) => {
    if (p === '(small folders)') { const by = new Map(); rs.forEach((r) => { const q = preCap(r); if (!by.has(q)) by.set(q, []); by.get(q).push(r); }); return [...new Set([...by].flatMap(([q, qs]) => pathsFor(q, qs)))].sort(); }
    const m = p.match(/^(.*) \((files|other)\)$/), b = p === '(root files)' ? '' : m ? m[1] : null;
    if (b == null) return [p + '/**'];
    return [...new Set(rs.map((r) => { const s = (b ? r.slice(b.length + 1) : r).split('/'), pre = b ? b + '/' : ''; return s.length > 1 ? `${pre}${s[0]}/**` : `${pre}*${path.posix.extname(r)}`; }))].sort();
  };
  const idOf = new Map(), taken = new Set(), pseudo = (p) => (/^\(|\((files|other)\)$/.test(p) ? 1 : 0);
  for (const p of [...raw].sort((a, b) => pseudo(a) - pseudo(b))) { let id = slug(p); for (let n = 1; taken.has(id); n++) id = slug(p) + '-loose' + (n > 1 ? n : ''); taken.add(id); idOf.set(p, id); }
  partsMeta = raw.map((p) => ({ id: idOf.get(p), name: pkgDirs.get(p) || p, paths: pathsFor(p, members.get(p)) }));
  const prev = partOf; partOf = (rel) => idOf.get(prev(rel));
}
F.forEach((f) => { f.part = partOf(f.rel); });
if (partSource === 'declared') { const un = F.filter((f) => f.part === 'unassigned' && !f.cat).length; if (un) { warnings.push(`${un} code files match no part in architecture.json; they are grouped as "unassigned".`); partsMeta.push({ id: 'unassigned', name: 'unassigned', desc: 'Files that match no part in architecture.json.' }); } }

mark("model");
if (MODEL) {
  const gidOf = (g) => slug(g.id || g.name), gids = new Set((MODEL.groups || []).map(gidOf)), pids = new Set(partsMeta.map((p) => p.id)), known = (x) => pids.has(slug(x)) || gids.has(slug(x)) || /^x-/.test(String(x));
  const rootL = Array.isArray(MODEL.layers) ? MODEL.layers : [], gLayers = new Map((MODEL.groups || []).map((g) => [gidOf(g), g.layers || []]));
  const layersFor = (grp) => (grp && gLayers.has(slug(grp)) ? gLayers.get(slug(grp)) : rootL);
  for (const g of (MODEL.groups || [])) { if (g.group && !gids.has(slug(g.group))) warnings.push(`Group "${g.id || g.name}" sits in group "${g.group}", which is not declared.`); const ls = layersFor(g.group); if (g.layer && ls.length && !ls.includes(g.layer)) warnings.push(`Group "${g.id || g.name}" is in layer "${g.layer}", which ${g.group ? `group "${g.group}"` : 'the model'} does not declare.`); }
  for (const p of (MODEL.parts || [])) { if (p.group && !gids.has(slug(p.group))) warnings.push(`Part "${p.id || p.name}" sits in group "${p.group}", which is not declared.`); const ls = layersFor(p.group); if (p.layer && ls.length && !ls.includes(p.layer)) warnings.push(`Part "${p.id || p.name}" is in layer "${p.layer}", which ${p.group ? `group "${p.group}"` : 'the model'} does not declare.`); }
  const r = MODEL.rules || {}, chk = (x, where) => { if (x && !known(x)) warnings.push(`${where} names "${x}", which is not a part or group.`); };
  for (const [k, v] of Object.entries(r.allowed || {})) { chk(k, 'rules.allowed'); (v || []).forEach((x) => chk(x, `rules.allowed.${k}`)); }
  (r.independent || []).forEach((x) => chk(x, 'rules.independent'));
  (r.exceptions || []).forEach((x, n) => { chk(x.from, `rules.exceptions[${n}].from`); if (!/^(network|disk|ipc|process:.+|service:.+)$/.test(x.to || '')) chk(x.to, `rules.exceptions[${n}].to`); if (x.path) { const re = globRe(x.path, true); if (!all.some((p) => re.test(p))) warnings.push(`rules.exceptions[${n}].path "${x.path}" matches no file.`); } });
  for (const [k, v] of Object.entries(r.ports || {})) { chk(v, `rules.ports["${k}"]`); if (!/^(network|disk|ipc|process:.+|service:.+)$/.test(k)) warnings.push(`rules.ports key "${k}" should be network, disk, ipc, process:<command> or service:<name>.`); }
  (MODEL.flows || []).forEach((fl) => (fl.steps || []).forEach((s) => { chk(s[0], `flow "${fl.name}"`); chk(s[1], `flow "${fl.name}"`); }));
}

mark("resolution");
const crateOfFile = (rel) => { let best = null; for (const [nm, c] of crates) if (rel.startsWith(c.src + '/') && (!best || c.src.length > crates.get(best).src.length)) best = nm; return best; };
const rsMod = Object.create(null);
const rsPlace = (rel) => {
  const c = crateOfFile(rel); if (!c) return null; const cr = crates.get(c), sub = rel.slice(cr.src.length + 1), segs = sub.replace(/\.rs$/, '').split('/');
  if (['mod', 'lib', 'main'].includes(segs[segs.length - 1])) segs.pop();
  return { crate: c, mod: segs, rootMod: /^(lib|main)\.rs$|^bin\/[^/]+\.rs$|^bin\/[^/]+\/main\.rs$/.test(sub) || cr.roots.includes(rel) ? (dirOf(sub) ? dirOf(sub).split('/') : []) : undefined };
};
F.forEach((f, i) => { if (f.lang !== 'rust') return; const at = rsPlace(f.rel); if (!at) return; Object.assign(f, at); (rsMod[at.crate] = rsMod[at.crate] || Object.create(null))[at.mod.join('::')] = i; });
for (const [c, cr] of crates) { const lib = cr.lib != null && fileSet.has(cr.lib) ? cr.lib : cr.src + '/lib.rs'; if (fileSet.has(lib) && F[fileSet.get(lib)].crate === c) (rsMod[c] = rsMod[c] || Object.create(null))[''] = fileSet.get(lib); }
const rsCrate = (f, head) => { const d = f && f.crate ? crates.get(f.crate).deps[head] : null; if (d && rsMod[d]) return d; if (rsMod[head]) return head; const l = libNames[head]; return l && rsMod[l] ? l : null; };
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
  let i = 0, run = 0; const tpl = [];
  const flush = () => { if (run < i) out.push(t.slice(run, i)); };
  const tplSeg = (from) => {
    let j = from; while (j < n) { const x = t[j]; if (x === '\\') { j += 2; continue; } if (x === '`' || (x === '$' && t[j + 1] === '{')) break; j++; }
    j = Math.min(j, n); if (blankStrings) { if (run < from) out.push(t.slice(run, from)); out.push(blank(t.slice(from, j))); run = j; }
    if (j >= n) i = n; else if (t[j] === '`') i = j + 1; else { tpl.push(0); i = j + 2; }
  };
  while (i < n) {
    const c = t.charCodeAt(i);
    if (tpl.length && (c === 123 || c === 125)) { if (c === 123) tpl[tpl.length - 1]++; else if (tpl[tpl.length - 1]) tpl[tpl.length - 1]--; else { tpl.pop(); tplSeg(i + 1); continue; } i++; continue; }
    if (c !== 47 && c !== 35 && c !== 34 && c !== 39 && c !== 96 && c !== 114) { i++; continue; }
    const ch = t[i], d = t[i + 1];
    if (lang === 'js' && ch === '`') { tplSeg(i + 1); continue; }
    if (lang !== 'python' && ch === '/' && d === '/') { flush(); let j = t.indexOf('\n', i); if (j < 0) j = n; out.push(' '.repeat(j - i)); i = run = j; continue; }
    if (lang !== 'python' && ch === '/' && d === '*') { flush(); let j; if (lang === 'rust') { let dep = 1; j = i + 2; while (j < n && dep) { if (t[j] === '/' && t[j + 1] === '*') { dep++; j += 2; } else if (t[j] === '*' && t[j + 1] === '/') { dep--; j += 2; } else j++; } j = Math.min(j, n); } else { j = t.indexOf('*/', i + 2); j = j < 0 ? n : j + 2; } out.push(blank(t.slice(i, j))); i = run = j; continue; }
    if (lang === 'js' && ch === '/') { const j = regexEnd(t, i, rx); if (j > 0) { flush(); out.push(blankStrings ? '/' + blank(t.slice(i + 1, j - 1)) + '/' : t.slice(i, j)); i = run = j; continue; } }
    if (lang === 'python' && ch === '#') { flush(); let j = t.indexOf('\n', i); if (j < 0) j = n; out.push(' '.repeat(j - i)); i = run = j; continue; }
    if (lang === 'rust' && ch === 'r' && /^r#*"/.test(t.slice(i, i + 12)) && (!/\w/.test(t[i - 1] || '') || (/^[bc]$/.test(t[i - 1]) && !/\w/.test(t[i - 2] || '')))) {
      flush(); const hs = t.slice(i + 1).match(/^#*/)[0], end = '"' + hs, j0 = i + 2 + hs.length;
      let j = t.indexOf(end, j0); j = j < 0 ? n : j + end.length;
      out.push(blankStrings ? t.slice(i, j0) + blank(t.slice(j0, Math.max(j0, j - end.length))) + t.slice(Math.max(j0, j - end.length), j) : t.slice(i, j)); i = run = j; continue;
    }
    const rustChar = lang === 'rust' && ch === "'" && /^'(\\.|[^\\'\n])'/.test(t.slice(i, i + 4));
    if (ch === '"' || rustChar || (lang !== 'rust' && (ch === "'" || ch === '`'))) {
      flush(); const triple = lang === 'python' && t.startsWith(ch.repeat(3), i), q = triple ? ch.repeat(3) : ch;
      let j = i + q.length;
      const raw = lang === 'go' && ch === '`';
      while (j < n) { if (t[j] === '\\' && !raw) { j += 2; continue; } if (t.startsWith(q, j)) { j += q.length; break; } if (!triple && ch !== '`' && lang !== 'rust' && t[j] === '\n') break; j++; }
      const a = i + q.length, b = Math.max(a, j - q.length);
      out.push(blankStrings ? t.slice(i, a) + blank(t.slice(a, b)) + t.slice(b, j) : t.slice(i, j)); i = run = j; continue;
    }
    i++;
  }
  flush();
  return out.join('');
}
F.forEach((f) => { f.code = f.lang === 'rust' || f.lang === 'python' ? codeOnly(f.text, f.lang, true) : codeOnly(f.text, f.lang, false); });
const TEST_WORDS = new Set(['test', 'tests', 'testing']);
const splitTop = (s) => { const out = []; let d = 0, q = false, a = 0; for (let i = 0; i < s.length; i++) { const c = s[i]; if (c === '"') q = !q; else if (!q && c === '(') d++; else if (!q && c === ')') d--; else if (!q && c === ',' && d === 0) { out.push(s.slice(a, i)); a = i + 1; } } out.push(s.slice(a)); return out.map((x) => x.trim()).filter(Boolean); };
function cfgTestOnly(e) {
  e = e.trim(); if (e === 'test') return true;
  const fm = /^feature\s*=\s*"([^"]+)"$/.exec(e); if (fm) return fm[1].split(/[-_]/).some((w) => TEST_WORDS.has(w));
  const m = /^(any|all)\s*\(([\s\S]*)\)$/.exec(e); if (!m) return false;
  const args = splitTop(m[2]); return m[1] === 'any' ? args.length > 0 && args.every(cfgTestOnly) : args.some(cfgTestOnly);
}
const testGated = (attrs) => { for (const m of attrs.matchAll(/#\[cfg\(/g)) { let d = 1, i = m.index + m[0].length; const a = i; for (; i < attrs.length && d; i++) { if (attrs[i] === '(') d++; else if (attrs[i] === ')') d--; } if (cfgTestOnly(attrs.slice(a, i - 1))) return true; } return false; };
const pairsOf = (C, o, c) => { const M = new Map(), st = []; for (let i = 0; i < C.length; i++) { const x = C.charCodeAt(i); if (x === o) st.push(i); else if (x === c && st.length) M.set(st.pop(), i); } return M; };
const nextOf = (C, ch) => { let from = -1, at = -1; return (k) => { if (from >= 0 && k >= from && (at < 0 || k <= at)) return at; from = k; at = C.indexOf(ch, k); return at; }; };
const upTo = (t, re, open, close, rest = null) => { const out = [], closeAt = nextOf(t, close); re.lastIndex = 0; let m; while ((m = re.exec(t))) { const a = m.index + m[0].length; let end = -1; if (t[a] === open) { const b = closeAt(a); if (b >= 0) end = b + 1; } if (end < 0 && rest) { rest.lastIndex = a; const r = rest.exec(t); if (r) end = a + r[0].length; } if (end < 0) { re.lastIndex = a + 1; continue; } out.push(Object.assign([m[0], m[1], m[2], t.slice(a, end)], { index: m.index })); re.lastIndex = end; } return out; };
const MOD_DEPTH = 64;
function innerMods(f) {
  if (f.lang !== 'rust') return;
  const C = f.code, mods = [[]], test = [0]; let depth = 0, line = 0, names = [], tests = 0; const stack = [];
  for (let i = 0; i < C.length; i++) {
    const c = C[i];
    if (c === '\n') { line++; mods[line] = names; test[line] = tests ? 1 : 0; continue; }
    if (c === '{') { depth++; if (stack.length >= MOD_DEPTH) continue; const pre = C.slice(Math.max(0, i - 160), i), m = pre.match(/\bmod\s+([A-Za-z_]\w*)\s*$/); if (m) { const attr = f.text.slice(Math.max(0, i - 160), i), t = m[1] === 'tests' || testGated((attr.match(/((?:#\[[^\]]{0,400}\]\s*)+)(?:pub(?:\([^)\n]{0,40}\))?\s*)?mod\s+\w+\s*$/) || [])[1] || ''); stack.push({ name: m[1], depth, test: t }); names = names.concat([m[1]]); if (t) tests++; } }
    else if (c === '}') { if (stack.length && stack[stack.length - 1].depth === depth) { if (stack.pop().test) tests--; names = names.slice(0, -1); } depth--; }
  }
  const T = f.text, LS = lineIndex(T), lineOf = (p) => lineAt(LS, p) - 1;
  let parens = null, braces = null; const semiAt = nextOf(C, ';'), braceAt = nextOf(C, '{'), marks = new Int32Array(line + 2), walked = new Map();
  for (const m of C.matchAll(/#\[cfg\(/g)) {
    const j = (parens || (parens = pairsOf(C, 40, 41))).get(m.index + m[0].length - 1); if (j == null) continue;
    if (!cfgTestOnly(T.slice(m.index + m[0].length, j))) continue;
    let k = j + 1; while (k < C.length && /[\s\]]/.test(C[k])) k++;
    const seen = []; while (C.startsWith('#[', k)) { const done = walked.get(k); if (done != null) { k = done; break; } seen.push(k); const e = C.indexOf(']', k); if (e < 0) { k = C.length; break; } k = e + 1; while (k < C.length && /\s/.test(C[k])) k++; }
    for (const x of seen) walked.set(x, k);
    if (/^(pub(\([^)]*\))?\s+)?mod\s/.test(C.slice(k, k + 40))) continue;
    const semi = semiAt(k), brace = braceAt(k); let end;
    if (semi >= 0 && (brace < 0 || semi < brace)) end = semi; else if (brace >= 0) { const close = (braces || (braces = pairsOf(C, 123, 125))).get(brace); end = close == null ? C.length : close + 1; } else continue;
    marks[lineOf(m.index)]++; marks[lineOf(end) + 1]--;
  }
  for (let L = 0, run = 0; L <= line; L++) { run += marks[L]; if (run > 0) test[L] = 1; }
  f.modsAt = mods; f.testAt = test;
  if (!f.cat) f.nf = Math.min(f.lines, test.reduce((s, x) => s + x, 0));
}
F.forEach(innerMods);
const isTestLine = (f, line) => (f.cat ? true : f.testAt ? !!f.testAt[line - 1] : false);

const stmts = (C, re) => { const out = []; re.lastIndex = 0; let m; while ((m = re.exec(C))) { const a = m.index + m[0].length, b = C.indexOf(';', a); if (b < 0) break; if (b > a) out.push({ index: m.index, end: b + 1, 1: C.slice(a, b) }); re.lastIndex = b + 1; } return out; };
const rsReexp = Object.create(null);
F.forEach((f) => { if (f.lang !== 'rust' || !f.crate) return; for (const m of stmts(f.code, /\bpub(?:\([^)\n]{0,40}\))?\s+use\s+/g)) for (const p of expandUse(m[1])) { const nm = p.split('::').pop(); if (!nm || nm === '*') continue; const k = f.mod.join('::'); ((rsReexp[f.crate] = rsReexp[f.crate] || Object.create(null))[k] = rsReexp[f.crate][k] || Object.create(null))[nm] = { f, p }; } });
const resolveRs = (f, full, depth = 0, inner = null) => {
  const segs = full.split('::'); let head = segs.shift(), crate = f.crate, base = [];
  const here = (f.rootMod || f.mod || []).concat(inner || []);
  if (head === 'crate') { if (!crate) return null; } else if (head === 'self') { base = here.slice(); } else if (head === 'super') { base = here.slice(0, -1); while (segs[0] === 'super') { segs.shift(); base.pop(); } } else { crate = rsCrate(f, head); if (!crate) return null; }
  const idx = rsMod[crate]; if (!idx) return null; const all2 = base.concat(segs);
  for (let k = all2.length; k >= 0; k--) { const hit = idx[all2.slice(0, k).join('::')]; if (hit != null && k < all2.length && depth < 4) { const rx = ((rsReexp[crate] || NONE)[all2.slice(0, k).join('::')] || NONE)[all2[k]]; if (rx) { const p2 = rx.p.replace(/^::/, ''), r2 = resolveRs(rx.f, /^(crate|self|super)\b/.test(p2) || rsCrate(rx.f, p2.split('::')[0]) ? p2 : 'self::' + p2, depth + 1); if (r2) {
        if (depth === 0 && f.crate !== crate && F[r2.i].crate !== crate) return { i: hit, sym: all2.slice(Math.max(0, k - 1)).slice(-2).join('::') || '(module)', def: r2.i }; return r2; } } } if (hit != null) return { i: hit, sym: all2.slice(Math.max(0, k - 1)).slice(-2).join('::') || '(module)' }; }
  return null;
};
function expandUse(s) { s = s.replace(/\s+as\s+[A-Za-z_]\w*/g, '').replace(/\s+/g, ''); const out = []; (function go(pre, str) { let depth = 0, cur = ''; const parts = []; for (const ch of str) { if (ch === '{') depth++; if (ch === '}') depth--; if (ch === ',' && depth === 0) { parts.push(cur); cur = ''; } else cur += ch; } if (cur) parts.push(cur); for (const p of parts) { const i = p.indexOf('{'); if (i < 0) { let q = p; if (q === 'self' || q === '*') q = ''; out.push(pre + (q ? (pre ? '::' : '') + q : '')); } else { const head = p.slice(0, i).replace(/::$/, ''), inner = p.slice(i + 1, p.lastIndexOf('}')); go(pre + (pre && head ? '::' : '') + head, inner); } } })('', s); return out.map((x) => x.replace(/::\*$/, '')); };

const tsconfigs = all.filter((p) => !SKIP.test(p) && /(^|\/)(tsconfig|jsconfig)(\.[\w-]+)?\.json$/.test(p)).map((p) => { const j = readJson(p) || {}; const co = isObj(j.compilerOptions) ? j.compilerOptions : {}; const paths = isObj(co.paths) ? Object.fromEntries(Object.entries(co.paths).map(([k, v]) => [k, (Array.isArray(v) ? v : [v]).filter((x) => typeof x === 'string')]).filter(([, v]) => v.length)) : {}; return { dir: dirOf(p), base: typeof co.baseUrl === 'string' ? co.baseUrl : '.', hasBase: typeof co.baseUrl === 'string', paths }; }).filter((t) => t.hasBase || Object.keys(t.paths).length);
const tcMemo = new Map(), tcsFor = (rel) => { const d = dirOf(rel); let v = tcMemo.get(d); if (!v) { v = tsconfigs.filter((t) => t.dir === '' || d === t.dir || d.startsWith(t.dir + '/')).sort((a, b) => b.dir.length - a.dir.length); tcMemo.set(d, v); } return v; };
const nuxtRoots = manifests.filter((m) => /package\.json$/.test(m)).map((m) => { const j = readJson(m) || {}; if (![j.dependencies, j.devDependencies, j.peerDependencies].some((x) => isObj(x) && Object.hasOwn(x, 'nuxt'))) return null; const dir = dirOf(m), pre = dir ? dir + '/' : '';
  const cfg = ['ts', 'js', 'mjs', 'mts'].map((e) => pre + 'nuxt.config.' + e).find((p) => ALL_FILES.has(p)), set = cfg && /\bsrcDir\s*:\s*['"`]([^'"`\n]+)['"`]/.exec(read(cfg) || '');
  const src = set ? path.posix.normalize(set[1]).replace(/^\.\/?|\/$/g, '') : ALL_FILES.has(pre + 'app/app.vue') || ['pages/', 'components/', 'layouts/', 'composables/'].some((d) => ALL_DIRS.has(pre + 'app/' + d)) ? 'app' : '';
  return { dir, src: path.posix.join(dir, src).replace(/^\.$/, '') }; }).filter(Boolean);
const pkgImports = manifests.filter((m) => /package\.json$/.test(m)).map((m) => { const j = readJson(m) || {}; return isObj(j.imports) ? { dir: dirOf(m), map: j.imports } : null; }).filter(Boolean);
const nearOf = (list, rel, key) => list.filter((x) => x[key] === '' || rel.startsWith(x[key] + '/')).sort((a, b) => b[key].length - a[key].length)[0];
const svelteDirs = [...new Set(all.filter((p) => /(^|\/)svelte\.config\.(js|ts|mjs|cjs)$/.test(p)).map(dirOf).concat(all.filter((p) => /(^|\/)package\.json$/.test(p) && !SKIP.test(p) && /"@sveltejs\/kit"/.test(read(p) || '')).map(dirOf)))];
const viteDirs = all.filter((p) => /(^|\/)(vite|vitest|svelte)\.config\.(js|ts|mjs|cjs|mts)$/.test(p)).map(dirOf);
const globHits = new Map();
const resolveGlob = (rel, pats) => {
  const key = dirOf(rel) + '\0' + pats.join('\0'); if (globHits.has(key)) return globHits.get(key);
  const alias = (p) => {
    if (p === '$lib' || p.startsWith('$lib/')) { const d = near(svelteDirs, rel); if (d != null) return path.posix.join(d, 'src/lib', p.slice(4)); }
    for (const t of tcsFor(rel)) for (const [pat, targets] of Object.entries(t.paths)) {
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
const subTargets = (map, sub) => mapTargets(map, './' + sub);
const mapTargets = (map, key) => {
  if (Object.hasOwn(map, key)) return map[key] === null ? null : exportLeaves(map[key]);
  let best = null;
  for (const [k, v] of Object.entries(map)) { const star = k.indexOf('*'); if (star < 0 || k.indexOf('*', star + 1) >= 0) continue; const pre = k.slice(0, star), post = k.slice(star + 1); if (key.length >= k.length && key.startsWith(pre) && key.endsWith(post) && (!best || pre.length > best[0].length || (pre.length === best[0].length && k.length > best[2]))) best = [pre, v, k.length, key.slice(pre.length, key.length - post.length)]; }
  if (!best) return []; if (best[1] === null) return null;
  return exportLeaves(best[1]).map((x) => x.split('*').join(best[3]));
};
const nearMemo = new WeakMap(), near = (list, rel) => { let M = nearMemo.get(list); if (!M) nearMemo.set(list, (M = new Map())); const d = dirOf(rel); if (!M.has(d)) M.set(d, list.filter((x) => x === '' || d === x || d.startsWith(x + '/')).sort((a, b) => b.length - a.length)[0]); return M.get(d); };
const pkgDirList = [...pkgDirs.keys()];
const resolveJs = (rel, spec) => {
  if (spec.startsWith('.')) return findFile(path.posix.join(dirOf(rel), spec));
  if (spec.startsWith('/')) return findFile(spec.slice(1));
  const tcs = tcsFor(rel);
  for (const t of tcs) for (const [pat, targets] of Object.entries(t.paths)) { const star = pat.indexOf('*'); const pre = star < 0 ? pat : pat.slice(0, star); if (star < 0 ? spec !== pat : !spec.startsWith(pre)) continue; const rest = star < 0 ? '' : spec.slice(pre.length); for (const tg of targets) { const hit = findFile(path.posix.join(t.dir, t.base, tg.replace('*', rest))); if (hit != null) return hit; } }
  if (spec === '$lib' || spec.startsWith('$lib/')) { const d = near(svelteDirs, rel); if (d != null) return findFile(path.posix.join(d, 'src/lib', spec.slice(4))); }
  const nx = /^(~~|@@|~|@)\//.exec(spec); if (nx) { const N = nearOf(nuxtRoots, rel, 'dir'); if (N) return findFile(path.posix.join(nx[1].length === 2 ? N.dir : N.src, spec.slice(nx[0].length))); }
  if (spec.startsWith('#')) { const P = nearOf(pkgImports, rel, 'dir'); if (P) { const st = mapTargets(P.map, spec); return st && st.length ? pkgFile(P.dir, st) : null; } }
  for (const t of tcs) if (t.hasBase) { const hit = findFile(path.posix.join(t.dir, t.base, spec)); if (hit != null) return hit; }
  const p = npm.get(spec.startsWith('@') ? spec.split('/').slice(0, 2).join('/') : spec.split('/')[0]);
  if (p) { const nm = spec.startsWith('@') ? spec.split('/').slice(0, 2).join('/') : spec.split('/')[0], sub = spec.slice(nm.length + 1); if (sub) { const st = subTargets(p.subpaths, sub); return st === null ? null : pkgFile(p.dir, [...st, sub]); } return pkgFile(p.dir, [...p.entries, 'src/index', 'index']); }
  return null;
};

const pyRoots = new Set(['']); for (const [d] of pkgDirs) { pyRoots.add(d); pyRoots.add(d ? d + '/src' : 'src'); }
{ const inits = new Set(all.filter((p) => /(^|\/)__init__\.py$/.test(p) && !SKIP.test(p)).map(dirOf)); for (const d of inits) { const up = dirOf(d); if (!inits.has(up)) pyRoots.add(up); } for (const p of all) if (/(^|\/)(manage\.py|requirements[\w.-]*\.txt|setup\.cfg)$/.test(p) && !SKIP.test(p)) pyRoots.add(dirOf(p)); }
const pyRootsOf = (rel) => { const out = []; for (let d = dirOf(rel); ; d = dirOf(d)) { if (pyRoots.has(d)) out.push(d); if (!d) break; } return out; };
const pyMod = new Map();
F.forEach((f, i) => { if (f.lang !== 'python') return; for (const r of pyRootsOf(f.rel)) { const m = f.rel.slice(r ? r.length + 1 : 0).replace(/\.py$/, '').replace(/\/__init__$/, '').split('/').join('.'); if (!pyMod.has(m)) pyMod.set(m, i); } });
const pyModOf = (f) => { const r = pyRootsOf(f.rel)[0]; return f.rel.slice(r ? r.length + 1 : 0).replace(/\.py$/, '').split('/'); };
const resolvePy = (mod) => { const s = mod.split('.'); for (let k = s.length; k > 0; k--) { const hit = pyMod.get(s.slice(0, k).join('.')); if (hit != null) return hit; } return null; };

const goPkg = new Map();
F.forEach((f, i) => { if (f.lang !== 'go' || /_test\.go$/.test(f.rel)) return; const d = dirOf(f.rel); if (!goPkg.has(d)) goPkg.set(d, []); goPkg.get(d).push(i); });
const resolveGo = (imp) => { const m = gomods.filter((g) => imp === g.mod || imp.startsWith(g.mod + '/')).sort((a, b) => b.mod.length - a.mod.length)[0]; if (!m) return null; const d = path.posix.join(m.dir, imp.slice(m.mod.length + 1)).replace(/^\.\/?/, ''); const fs2 = goPkg.get(d === '.' ? '' : d); if (!fs2) return null; const base = path.posix.basename(d); return fs2.find((i) => path.posix.basename(F[i].rel) === base + '.go') ?? fs2.find((i) => /\/doc\.go$/.test(F[i].rel)) ?? fs2.slice().sort((a, b) => F[a].rel.localeCompare(F[b].rel))[0]; };

const tauriEntry = !tauriCrate || !rsMod[tauriCrate] ? null : (() => { const h = F.findIndex((f) => f.crate === tauriCrate && /\bgenerate_handler!/.test(f.code)); return h >= 0 ? h : rsMod[tauriCrate]['']; })();
const electronMain = F.findIndex((f) => f.lang === 'js' && /\bipcMain\.(handle|on)\(/.test(f.text));

mark("Rust");
const declared = new Set(), declaredFiles = new Set();
{
  const decls = [];
  F.forEach((f, i) => {
    if (f.lang !== 'rust' || !f.crate) return; let LIm = null;
    for (const m of f.code.matchAll(/(?:^|[;{}\s])(?:pub(?:\([^)\n]{0,40}\))?\s+)?mod\s+([A-Za-z_]\w*)\s*;/g)) {
      const ln = lineAt(LIm || (LIm = lineIndex(f.code)), m.index + m[0].length - 1), inner = (f.modsAt && f.modsAt[ln - 1]) || [], key = (f.rootMod || f.mod || []).concat(inner, [m[1]]).join('::');
      declared.add(f.crate + '::' + key);
      const attr = f.text.slice(Math.max(0, m.index - 240), m.index + 1).match(/#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]{0,400}\]\s*)*(?:pub(?:\([^)\n]{0,40}\))?\s+)?$/);
      let to = null;
      if (attr) { to = fileSet.get(path.posix.normalize(path.posix.join(dirOf(f.rel), attr[1]))); if (to != null) declaredFiles.add(to); }
      else to = (rsMod[f.crate] || NONE)[key];
      const attrs = (f.text.slice(Math.max(0, m.index - 240), m.index + 1).match(/((?:#\[[^\]]{0,400}\]\s*)+)(?:pub(?:\([^)\n]{0,40}\))?\s+)?$/) || [])[1] || '';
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
const EXT = new Map();
const ext = (id, name, kind) => { if (!EXT.has(id)) EXT.set(id, { id, name, ext: kind }); return id; };
const OPENER = /^(open|xdg-open|explorer(\.exe)?|start|gio|wslview|rundll32(\.exe)?)$/;
const KILLER = /^(kill|pkill|killall|taskkill(\.exe)?)$/;
const procId = (cmd) => { cmd = cmd || ''; const bare = !/[\\/]/.test(cmd); return bare && OPENER.test(cmd) ? ext('x-proc-os-open', 'OS opener', 'subprocess') : bare && KILLER.test(cmd) ? ext('x-proc-os-kill', 'OS process control', 'subprocess') : ext('x-proc-' + (cmd || 'dynamic').replace(/[^\w.-]/g, '_').slice(0, 40), cmd ? clip(cmd, 80) : 'other processes', 'subprocess'); };
const E = new Map();
let CUR = null;
const add = (i, to, kind, sym, line, typeOnly = 0) => {
  if (to == null || to === i) return; const f = F[i], nf = isTestLine(f, line) ? 1 : 0, M = CUR || E;
  const k = `${i}|${to}|${kind}|${nf}`; let e = M.get(k); if (!e) { e = { i, to, kind, nf, w: 0, typeRefs: 0, s: new Map(), l: [] }; M.set(k, e); }
  e.w++; if (typeOnly) e.typeRefs++; e.s.set(sym, (e.s.get(sym) || 0) + 1); if (e.l.length < 3) e.l.push(line);
};
const writers = new Map();
const write = (i, line) => { const f = F[i], nf = isTestLine(f, line); if (!CUR) { const w = writers.get(i) || [0, 0]; w[nf ? 1 : 0]++; writers.set(i, w); } add(i, ext('x-disk', 'files on disk', 'on disk'), 'fs', 'file write', line); };
const net = (i, line, sym) => add(i, ext('x-net', 'network', 'network'), 'net', sym, line);
const SDK = [
  [/^@supabase\/|^supabase$/, 'supabase', 'Supabase'], [/^stripe$|^@stripe\//, 'stripe', 'Stripe'], [/^firebase(-admin)?$|^@firebase\//, 'firebase', 'Firebase'],
  [/^@aws-sdk\/|^aws-sdk$|^boto3$|^botocore$|^aws_sdk_|^github\.com\/aws\//, 'aws', 'AWS'], [/^@google-cloud\/|^google\.cloud|^cloud\.google\.com\//, 'gcp', 'Google Cloud'],
  [/^@prisma\/client$|^drizzle-orm|^pg$|^postgres$|^mysql2?$|^mongodb$|^mongoose$|^better-sqlite3$|^kysely$|^typeorm$|^sequelize$|^knex$|^psycopg2?$|^sqlalchemy$|^asyncpg$|^pymongo$|^sqlx$|^diesel$|^tokio_postgres$|^rusqlite$|^sea_orm$|^database\/sql$|^gorm\.io\/|^github\.com\/jackc\/pgx/, 'database', 'database'],
  [/^redis$|^ioredis$|^@upstash\/redis$/, 'redis', 'Redis'], [/^openai$|^@anthropic-ai\/|^anthropic$|^@google\/generative-ai$|^async_openai$/, 'llm', 'AI model APIs'],
  [/^resend$|^@sendgrid\/|^nodemailer$|^postmark$|^mailgun|^lettre$/, 'email', 'email'], [/^twilio$/, 'sms', 'Twilio'],
  [/^@sentry\/|^sentry_sdk$|^sentry$/, 'sentry', 'Sentry'], [/^posthog|^@posthog\/|^mixpanel|^@segment\//, 'analytics', 'analytics'], [/^@octokit\/|^octokit$/, 'github-api', 'GitHub API'],
];
const usesSupabase = manifests.some((m) => /package\.json$/.test(m) && /"@supabase\/(supabase-js|ssr)"/.test(read(m)));
const sqlNames = new Set();
if (usesSupabase) for (const p of all.filter((x) => /\.sql$/.test(x) && !SKIP.test(x))) for (const m of read(p).matchAll(/\bcreate\s+(?:or\s+replace\s+)?(?:table|view|materialized\s+view|function)\s+(?:if\s+not\s+exists\s+)?(?:"?\w+"?\.)?"?(\w+)"?/gi)) sqlNames.add(m[1].toLowerCase());
const NOT_TABLE = new Set(['storage', 'Array', 'Buffer', 'Uint8Array', 'Uint16Array', 'Uint32Array', 'Int8Array', 'Int16Array', 'Int32Array', 'Float32Array', 'Float64Array', 'Set', 'Map', 'Object', 'String', 'Readable', 'Observable', 'Iterator']);
const tables = [];
const typeOnlyImport = (allType, names) => !!allType || (!!names && /^\s*\{/.test(names) && names.replace(/[{}]/g, '').split(',').map((s) => s.trim()).filter(Boolean).every((s) => /^type\s/.test(s)));
const sdkOf = (spec) => { for (const [re, id, name] of SDK) if (re.test(spec)) return ext('x-svc-' + id, name, 'service'); return null; };

const reexports = new Map();
const addRs = (i, r, line) => { add(i, r.i, 'import', r.sym, line); if (r.def != null) { const k = i + '|' + r.i + '|' + r.def; reexports.set(k, (reexports.get(k) || 0) + 1); } };
const svRoutes = svelteDirs.map((d) => { const base = (d ? d + '/' : '') + 'src/routes/'; return { base, list: rels.filter((p) => p.startsWith(base) && /(^|\/)\+server\.(ts|js)$/.test(p)).map((p) => ({ file: p, segs: p.slice(base.length).split('/').slice(0, -1).filter((s) => !/^\(.*\)$/.test(s)) })) }; });
const routeMatch = (rs, us) => { let k = 0; for (; k < rs.length; k++) { const r = rs[k]; if (/^\[\.\.\./.test(r)) return 1; if (/^\[\[/.test(r)) { if (k >= us.length) continue; } else if (k >= us.length) return 0; if (/^\[/.test(r)) continue; if (us[k] !== r) return 0; } return k === us.length ? 2 : 0; };
const SAME_ORIGIN = Symbol('same origin, route unknown');
const findDef = (rel, text, name) => {
  const esc = name.replace(/\$/g, '\\$'), re = new RegExp('(?:function\\s+' + esc + '\\b|(?:const|let)\\s+' + esc + '\\s*[:=])');
  const at = re.exec(text || ''); if (at) return { rel, text, body: text.slice(at.index, at.index + 900) };
  const im = new RegExp('import\\s*\\{[^}]*\\b' + esc + '\\b[^}]*\\}\\s*from\\s*[\'"]([^\'"]+)[\'"]').exec(text || ''); if (!im) return null;
  const to = resolveJs(rel, im[1]); if (to == null) return null; const t2 = F[to].text || '', at2 = re.exec(t2); return at2 ? { rel: F[to].rel, text: t2, body: t2.slice(at2.index, at2.index + 900) } : null;
};
const literalOf = (rel, text, name, depth = 0) => {
  const d = findDef(rel, text, name); if (!d || depth > 2) return null;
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
const propMemo = new Map(); let tagFiles = null;
const traceName = (rel, text, name, depth = 0) => {
  if (depth > 3 || !text) return null; const esc = name.replace(/\$/g, '\\$');
  const lit = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([\'"`])([^\'"`]*)\\1').exec(text); if (lit) return lit[2];
  const call = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*\\(\\s*(?:([\'"`])([^\'"`]*)\\2)?').exec(text); if (call) return fnReturnsPath(rel, text, call[1], call[3] ?? null);
  const alias = new RegExp('\\b(?:const|let|var)\\s+' + esc + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*;').exec(text); if (alias && alias[1] !== name) return traceName(rel, text, alias[1], depth + 1);
  const fn = new RegExp('function\\s+([A-Za-z_$][\\w$]*)\\s*\\(\\s*' + esc + '\\b').exec(text);
  if (fn) { const vals = [...text.matchAll(new RegExp('\\b' + fn[1].replace(/\$/g, '\\$') + '\\(\\s*([A-Za-z_$][\\w$]*)\\s*\\)', 'g'))].filter((m) => m.index !== fn.index + fn[0].indexOf(fn[1])).map((m) => (m[1] === name ? null : traceName(rel, text, m[1], depth + 1))); return vals.length && vals.every((v) => typeof v === 'string' && v.startsWith('/')) ? vals[0] : null; }
  if (/\.svelte$/.test(rel) && new RegExp('\\$props\\(\\)').test(text) && new RegExp('[{,\\s]' + esc + '\\s*[=,}:]').test(text.slice(0, text.indexOf('$props()')))) {
    const key = rel + '\0' + name + '\0' + depth; if (propMemo.has(key)) return propMemo.get(key); propMemo.set(key, null);
    const comp = path.posix.basename(rel, '.svelte'), vals = [];
    if (!tagFiles) { tagFiles = new Map(); F.forEach((g, k) => { if (g.lang !== 'js' || !g.text || !g.text.includes('<')) return; for (const m of g.text.matchAll(/<([A-Za-z_$][\w$.-]*)/g)) { let z = tagFiles.get(m[1]); if (!z) tagFiles.set(m[1], (z = new Set())); z.add(k); } }); }
    for (const k of tagFiles.get(comp) || []) {
      const g = F[k]; if (g.rel === rel) continue;
      for (const m of g.text.matchAll(new RegExp('\\b' + esc + '=\\{\\s*([A-Za-z_$][\\w$]*)\\s*\\(\\s*(?:([\'"`])([^\'"`]*)\\2)?', 'g'))) vals.push(fnReturnsPath(g.rel, g.text, m[1], m[3] ?? null));
      for (const m of g.text.matchAll(new RegExp('<' + reEsc(comp) + '\\b[^>]*?(?:\\{\\s*' + esc + '\\s*\\}|\\b' + esc + '=\\{\\s*([A-Za-z_$][\\w$]*)\\s*\\})', 'g'))) vals.push(traceName(g.rel, g.text, m[1] || name, depth + 1));
    }
    const res = vals.length && vals.every((v) => typeof v === 'string' && v.startsWith('/')) ? vals[0] : null; propMemo.set(key, res); return res;
  }
  return null;
};
const sameOrigin = (rel, ln, text) => {
  const m = /\b\$?fetch\s*\(\s*(?:(['"`])([^'"`]*)|([A-Za-z_$][\w$]*)\s*([,)(]))/.exec(ln); if (!m) return null;
  let url = m[2];
  if (m[3]) {
    if (m[4] === '(') { const a = /^\s*(['"`])([^'"`]*)\1/.exec(ln.slice(m.index + m[0].length)); url = fnReturnsPath(rel, text, m[3], a ? a[2] : null); }
    else { const nm = m[3].replace(/\$/g, '\\$'), d = new RegExp('\\b(?:const|let|var)\\s+' + nm + '\\s*(?::[^=]+)?=\\s*([\'"`])([^\'"`]*)').exec(text || ''); if (d) url = d[2]; else { const c = new RegExp('\\b(?:const|let|var)\\s+' + nm + '\\s*(?::[^=]+)?=\\s*([A-Za-z_$][\\w$]*)\\s*\\(').exec(text || ''); url = c ? fnReturnsPath(rel, text, c[1]) : (literalOf(rel, text, m[3]) ?? traceName(rel, text, m[3])); } }
    if (url == null) return null;
  }
  if (url === SAME_ORIGIN) return { to: null };
  if (/^\$\{[^}]*\}\?\//.test(url)) url = url.replace(/^\$\{[^}]*\}/, '');
  if (url.startsWith('?/') || url.startsWith('?')) { const d = dirOf(rel); for (const ext of ['ts', 'js']) { const t = fileSet.get(d + '/+page.server.' + ext); if (t != null) return { to: t, sym: 'action ' + url }; } return { to: null }; }
  if (!url.startsWith('/') || url.startsWith('//')) return url.startsWith('./') || url.startsWith('../') ? { to: null } : null;
  const us = url.split(/[?#]/)[0].split('/').filter(Boolean).map((s) => (s.includes('${') ? '*' : s));
  const R = svRoutes.find((r) => rel.startsWith(r.base.slice(0, -'src/routes/'.length)));
  if (R) { let best = null, score = 0; for (const r of R.list) { const s = routeMatch(r.segs, us); if (s > score || (s === score && s && best && r.segs.filter((x) => !x.startsWith('[')).length > best.segs.filter((x) => !x.startsWith('[')).length)) { best = r; score = s; } } if (best) return { to: fileSet.get(best.file), sym: 'fetch ' + url.split(/[?#]/)[0] }; }
  return { to: null };
};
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
  const eachLine = (fn) => OL.forEach((ln, li) => { if (!(CL[li] || '').trim()) return; fn(ln, li + 1, CL[li]); });
  let SBL; const netView = (L) => { if (SBL === undefined) SBL = /\b(fetch|axios|got|ky|ofetch|WebSocket|EventSource|https?\.)/.test(T) ? codeOnly(T, f.lang, true).split('\n') : null; return SBL ? SBL[L - 1] : null; };
  if (f.lang === 'rust') {
    const tst = (L) => (f.modsAt && f.modsAt[L - 1]) || [];
    const localMods = new Set([...C.matchAll(/^[ \t]*(?:pub(?:\([^)\n]{0,40}\))?[ \t]+)?mod[ \t]+([a-z_][a-z0-9_]*)[ \t]*;/gm)].map((x) => x[1]));
    const local = (p) => (localMods.has(p.split('::')[0]) ? 'self::' + p : p);
    const useAt = stmts(C, /\buse\s+/g);
    for (const m of useAt) { const ln = at(m.index); { const head = m[1].trim().split('::')[0]; if (!rsCrate(f, head) && !['crate', 'self', 'super', 'std', 'core', 'alloc'].includes(head)) { const svc = sdkOf(head); if (svc) add(i, svc, 'net', head, ln); } } for (const p of expandUse(m[1])) { const r = resolveRs(f, p.startsWith('::') ? p.slice(2) : local(p), 0, tst(ln)); if (r) addRs(i, r, ln); } }
    let masked = '', mp = 0; for (const u of useAt) { masked += C.slice(mp, u.index) + C.slice(u.index, u.end).replace(/[^\n]/g, ' '); mp = u.end; } masked += C.slice(mp);
    let netCalled = false, netType = null;
    masked.split('\n').forEach((ln, li) => { const L = li + 1, orig = OL[li] || '';
      for (const m of ln.matchAll(/\b(crate|super|self|[a-z_][a-z0-9_]*)::((?:[A-Za-z_]\w*::)*[A-Za-z_]\w*)/g)) { if (m[1] !== 'crate' && m[1] !== 'super' && m[1] !== 'self' && !rsCrate(f, m[1]) && !localMods.has(m[1])) continue; if (m.index > 0 && ln[m.index - 1] === ':') continue; const r = resolveRs(f, local(m[1] + '::' + m[2]), 0, tst(L)); if (r) addRs(i, r, L); }
      const c = /Command::new\(/.test(ln) && orig.match(/Command::new\(\s*"([^"]+)"/); if (c) add(i, procId(c[1]), 'spawn', `Command::new("${c[1]}")`, L); else if (/Command::new\(/.test(ln)) add(i, procId(''), 'spawn', 'Command::new(…)', L);
      for (const nm of ln.matchAll(/\b(reqwest|ureq|hyper|surf|isahc|tungstenite|tonic)::(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*(?:\s*::\s*<[^>]*>)?(\s*[({!])?/g)) { if (nm[2]) { net(i, L, nm[1]); netCalled = true; } else if (!netType) netType = [L, nm[1]]; }
      if (/\b(fs::(write|rename|remove_file|remove_dir_all|create_dir_all|copy)|File::create|OpenOptions::new|tokio::fs::write)\b/.test(ln)) write(i, L);
    });
    if (!netCalled && netType) net(i, netType[0], netType[1]);
  } else if (f.lang === 'js') {
    for (const m of C.matchAll(/(?:^|[^\w$.])(?:import|export)\s+(type\s+)?(?:([\w$*{}\s,]{1,2000}?)\s+from\s+)?['"]([^'"\n]+)['"]|(?:import|require)\(\s*['"]([^'"\n]+)['"]\s*\)|new\s+URL\(\s*['"](\.[^'"\n]+)['"]\s*,\s*import\.meta\.url/g)) {
      const spec = m[3] || m[4] || m[5], L = at(m.index + (/^[\w$]/.test(m[0]) ? 0 : 1)); const to = resolveJs(f.rel, spec); if (to == null) { const svc = !spec.startsWith('.') && sdkOf(spec); if (svc && !typeOnlyImport(m[1], m[2])) add(i, svc, 'net', spec, L); continue; }
      const typeExpr = m[4] != null && /(?:[:<|&,]|\btypeof)\s*$/.test(C.slice(Math.max(0, m.index - 12), m.index + (/^[\w$]/.test(m[0]) ? 0 : 1))) && /^\s*\.\s*[A-Za-z_$][\w$]*(?!\s*\()/.test(C.slice(m.index + m[0].length));
      const allType = m[1] || typeExpr ? 1 : 0;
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
    const pkgNames = [...C.matchAll(/\bimport\s+([A-Za-z_$][\w$]*)\s*(?:,\s*\{[^}]{0,2000}\})?\s*from\s*['"](?:got|ky)['"]|\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*require\(\s*['"](?:got|ky)['"]\s*\)/g)].map((m) => m[1] || m[2]);
    const pkgNet = pkgNames.length ? new RegExp('(?:^|[^\\w.$])(' + [...new Set(pkgNames)].map(reEsc).join('|') + ')\\s*[.(]') : null;
    const usesCp = /['"](node:)?child_process['"]|['"]execa['"]|@tauri-apps\/(plugin-shell|api\/shell)/.test(T), usesFs = /['"](node:)?fs(\/promises)?['"]|['"]fs-extra['"]/.test(T), tauri = /@tauri-apps\/api/.test(T), electron = /ipcRenderer/.test(T);
    eachLine((ln, L) => {
      if (usesCp) { const c = ln.match(/\b(?:spawn|spawnSync|exec|execSync|execFile|execFileSync|fork|execa|execaSync|execaCommand)\(\s*['"`]([^'"`\s)]+)/) || ln.match(/Command\.(?:create|sidecar)\(\s*['"]([^'"]+)/); if (c) add(i, procId(c[1]), 'spawn', c[0].slice(0, 40), L); else if (/\b(spawn|exec|execFile|fork|execa)\(/.test(ln)) add(i, procId(''), 'spawn', 'spawn(…)', L); }
      const view = netView(L) ?? ln, viaPkg = pkgNet && pkgNet.exec(view);
      if ((viaPkg || /(?:^|[^\w.])(fetch|axios|ofetch|\$fetch)\s*[.(]|new (WebSocket|EventSource)\(|\bhttps?\.(request|get)\(/.test(view)) && !/function fetch|fetch:\s/.test(ln) && !methodDef(ln)) { const so = viaPkg ? null : sameOrigin(f.rel, ln + ' ' + (OL[L] || ''), T); if (!so) net(i, L, viaPkg ? viaPkg[1] : (ln.match(/(fetch|axios|got|ky|WebSocket|EventSource|http)/) || ['', 'network'])[1]); else if (so.to != null) add(i, so.to, 'ipc', so.sym, L); }
      if (usesFs && /\b(writeFile|writeFileSync|appendFile|appendFileSync|createWriteStream|rename|renameSync|unlink|unlinkSync|rm|rmSync|outputFile|writeJson)\(/.test(ln)) write(i, L);
      if (tauri) { const c = ln.match(/\binvoke(?:<[^>]*>)?\(\s*['"]([\w:./-]+)/); if (c && !/^[a-z_][a-z0-9_]*$/.test(c[1])) add(i, tauriEntry ?? ext('x-ipc', 'native backend', 'ipc'), 'ipc', `invoke("${c[1]}")`, L); }
      if (electron) { const c = ln.match(/ipcRenderer\.(invoke|send|sendSync)\(\s*['"]([\w:./-]+)/); if (c) add(i, electronMain >= 0 ? electronMain : ext('x-ipc', 'main process', 'ipc'), 'ipc', `${c[1]}("${c[2]}")`, L); }
    });
  } else if (f.lang === 'python') {
    const pkg = pyModOf(f).slice(0, -1); const isInit = /__init__\.py$/.test(f.rel); const here = isInit ? pyModOf(f).slice(0, -1).concat([]) : pkg;
    for (const m of upTo(C, /^[ \t]*from[ \t]+(\.*)(\w[\w.]*|)[ \t]+import[ \t]+(?=[^\s#])/gm, '(', ')', /[^\n#]+/y)) {
      const L = at(m.index), dots = m[1].length, names = m[3].replace(/[()\n\\]/g, ' ').split(',').map((s) => s.trim().split(/\s+as\s+/)[0]).filter(Boolean);
      let baseMod; if (dots) { const up = here.slice(0, Math.max(0, here.length - (dots - 1))); baseMod = up.concat(m[2] ? m[2].split('.') : []).join('.'); } else baseMod = m[2];
      if (!dots && m[2] && resolvePy(m[2]) == null) { const svc = sdkOf(m[2].split('.')[0]) || sdkOf(m[2]); if (svc) add(i, svc, 'net', m[2], L); }
      names.forEach((nm, k) => { const sub = nm !== '*' ? pyMod.get(baseMod ? baseMod + '.' + nm : nm) : null; const to = sub ?? (k < 6 ? resolvePy(baseMod) : null); if (to != null) add(i, to, 'import', nm, L); });
    }
    for (const m of C.matchAll(/^[ \t]*import[ \t]+([\w., \t]+)/gm)) { const L = at(m.index); for (const part of m[1].split(',')) { const mod = part.trim().split(/\s+as\s+/)[0]; const to = mod && resolvePy(mod); if (to == null && mod) { const svc = sdkOf(mod.split('.')[0]) || sdkOf(mod); if (svc) add(i, svc, 'net', mod, L); } if (to != null) add(i, to, 'import', mod.split('.').pop(), L); } }
    eachLine((ln, L) => {
      const c = ln.match(/\bsubprocess\.(?:run|Popen|call|check_output|check_call)\(\s*\[?\s*f?['"]([^'"\s]+)/); if (c) add(i, procId(c[1]), 'spawn', 'subprocess: ' + c[1], L); else if (/\b(subprocess\.(run|Popen|call|check_output|check_call)|os\.(system|popen)|asyncio\.create_subprocess_\w+)\(/.test(ln)) add(i, procId(''), 'spawn', 'subprocess(…)', L);
      if (/\b(requests|httpx|aiohttp|urllib\.request|urllib3|grpc)\.\w+\(/.test(ln)) net(i, L, (ln.match(/\b(requests|httpx|aiohttp|urllib|grpc)/) || ['', 'http'])[1]);
      if (/\bopen\([^)\n]{0,400},\s*['"][wax]b?\+?['"]|\.write_(text|bytes)\(|\bshutil\.(copy\w*|move|rmtree)\(|\bos\.(remove|unlink|rename|replace|makedirs)\(/.test(ln)) write(i, L);
    });
  } else if (f.lang === 'go') {
    const imports = []; let goNext = 0;
    for (const m of C.matchAll(/^import[ \t]*\(/gm)) { if (m.index < goNext) continue; const a = m.index + m[0].length, b = C.indexOf('\n)', a); if (b < 0) break; goNext = b + 2; for (const x of C.slice(a, b + 1).matchAll(/^[ \t]*(?:[\w.]+[ \t]+)?"([^"\n]+)"/gm)) imports.push([x[1], at(a + x.index)]); }
    for (const m of C.matchAll(/^import[ \t]+(?:[\w.]+[ \t]+)?"([^"\n]+)"/gm)) imports.push([m[1], at(m.index)]);
    for (const [imp, L] of imports) { const to = resolveGo(imp); if (to == null) { const svc = sdkOf(imp); if (svc) add(i, svc, 'net', imp, L); } if (to != null) add(i, to, 'import', imp.split('/').pop(), L); }
    eachLine((ln, L) => {
      const c = ln.match(/exec\.Command(?:Context)?\(\s*(?:\w+,\s*)?"([^"]+)"/); if (c) add(i, procId(c[1]), 'spawn', `exec.Command("${c[1]}")`, L); else if (/exec\.Command(Context)?\(/.test(ln)) add(i, procId(''), 'spawn', 'exec.Command(…)', L);
      if (/\bhttp\.(Get|Post|PostForm|Head|NewRequest\w*)\(|&http\.Client\{|\bgrpc\.(Dial|NewClient)\w*\(/.test(ln)) net(i, L, 'http');
      if (/\bos\.(WriteFile|Create|Rename|Remove|RemoveAll|MkdirAll|OpenFile)\(|ioutil\.WriteFile\(/.test(ln)) write(i, L);
    });
  }
}
F.forEach(scanFile);

mark("IPC");
const cmds = new Map();
  F.forEach((f, i) => { if (f.lang !== 'rust') return; for (const m of f.code.matchAll(/#\[(?:tauri::)?command[^\]]{0,400}\]\s*(?:#\[[^\]]{0,400}\]\s*)*(?:pub(?:\([^)\n]{0,40}\))?\s+)?(?:async\s+)?fn\s+([a-z_][a-z0-9_]*)/g)) if (!cmds.has(m[1])) cmds.set(m[1], i); });
  const wrapCache = new Map();
  const wrappers = (k) => {
    if (wrapCache.has(k)) return wrapCache.get(k); const C = F[k].code || '', names = new Map(), braces = pairsOf(C, 123, 125), braceAt = nextOf(C, '{'), calls = [...C.matchAll(/\binvoke\s*(?:<[^>]{0,200}>)?\s*\(\s*[A-Za-z_$]/g)].map((x) => x.index); let LI = null;
    for (const m of C.matchAll(/(?:function\s+([A-Za-z_$][\w$]*)|([A-Za-z_$][\w$]*)\s*(?:=\s*(?:async\s*)?(?:\([^)]{0,300}\)|[A-Za-z_$][\w$]*)\s*(?::[^=]{0,80})?=>|\((?=[^)]{0,300}\)\s*(?::[^{]{0,80})?\{)))/g)) {
      const name = m[1] || m[2]; if (!name || ['if', 'for', 'while', 'switch', 'catch', 'return', 'function'].includes(name)) continue;
      const k2 = braceAt(m.index + m[0].length - 1); if (k2 < 0 || k2 - m.index > 300) continue;
      const close = braces.get(k2), e = close == null ? C.length : close; let lo = 0, hi = calls.length; while (lo < hi) { const mid = (lo + hi) >> 1; if (calls[mid] < k2) lo = mid + 1; else hi = mid; }
      if (lo < calls.length && calls[lo] < e && !names.has(name)) names.set(name, lineAt(LI || (LI = lineIndex(F[k].text)), calls[lo]));
    }
    wrapCache.set(k, names); return names;
  };
  const enclosingCall = (C, at) => { let d = 0; for (let k = at - 1; k >= 0 && at - k < 400; k--) { const c = C[k]; if (c === ')' || c === ']' || c === '}') d++; else if (c === '[' || c === '{') { if (d === 0) return c === '{' && /(?:=>|\)|\belse|\btry|\bdo)\s*$/.test(C.slice(Math.max(0, k - 8), k)) ? null : '[]'; d--; } else if (c === '(') { if (d === 0) { const h = /([A-Za-z_$][\w$]*(?:\s*\.\s*[A-Za-z_$][\w$]*)*)\s*(?:<[^>]*>)?\s*$/.exec(C.slice(Math.max(0, k - 80), k)); return h ? h[1].replace(/\s+/g, '') : ''; } d--; } else if (c === ';' && d === 0) return null; } return null; };
const ipcScan = (f, i) => {
    if (f.lang !== 'js' || !cmds.size) return;
    const LI = lineIndex(f.text), selfInvokes = /\binvoke\s*(?:<[^>]*>)?\s*\(\s*[A-Za-z_$]/.test(f.code);
    const imported = new Map(); for (const m of f.code.matchAll(/\bimport\s+(?:type\s+)?(?:([A-Za-z_$][\w$]*)\s*,?\s*)?(?:\{([^}]{0,4000})\})?\s*from\s*['"]([^'"\n]+)['"]/g)) { const to = resolveJs(f.rel, m[3]); if (to == null) continue; if (m[1]) imported.set(m[1], to); for (const n of (m[2] || '').split(',')) { const p = n.trim().replace(/^type\s+/, '').split(/\s+as\s+/); if (p[0]) imported.set((p[1] || p[0]).trim(), to); } }
    const notCall = (at, len) => /(?:[=!]==?|(?<!\|)\|)\s*$/.test(f.code.slice(Math.max(0, at - 6), at)) || /^\s*(?:[=!]==?|\|(?!\|))/.test(f.code.slice(at + len, at + len + 6));
    for (const m of f.code.matchAll(/['"`]([a-z_][a-z0-9_]*)['"`]/g)) {
      const to = cmds.get(m[1]); if (to == null || notCall(m.index, m[0].length)) continue;
      const L = lineAt(LI, m.index), sym = `command "${m[1]}"`, callee = enclosingCall(f.code, m.index);
      if (callee === '[]') continue;
      if (callee === null) { if (selfInvokes) add(i, to, 'ipc', sym, L); continue; }
      const parts = callee.split('.'), last = parts[parts.length - 1];
      if (last === 'invoke') { add(i, to, 'ipc', sym, L); continue; }
      if (parts.length === 1 && wrappers(i).has(last)) { add(i, to, 'ipc', sym, L); continue; }
      const src = imported.get(parts[0]); if (src == null || F[src].lang !== 'js') continue;
      const wl = wrappers(src).get(last); if (wl != null) add(src, to, 'ipc', sym, wl);
    }
};
F.forEach(ipcScan);

mark("events");
const eventScan = (list) => {
  const consts = new Map();
  list.forEach(([f]) => { const rx = f.lang === 'rust' ? /const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]+)"/g : f.lang === 'js' ? /const\s+([A-Z_][A-Z0-9_]*)\s*=\s*['"`]([^'"`]+)['"`]/g : null; if (rx) for (const m of f.text.matchAll(rx)) consts.set(m[1], m[2]); });
  const emits = new Map(), listens = new Map(), push = (M, k, v) => { if (!M.has(k)) M.set(k, []); M.get(k).push(v); };
  list.forEach(([f, i]) => {
    if (f.lang === 'rust') { const LI = lineIndex(f.text); for (const m of f.text.matchAll(/\.emit(?:_to|_all|_filter)?\(\s*(?:[\w.&]+\s*,\s*)?(?:"([\w:./-]+)"|([A-Z_][A-Z0-9_]*))/g)) { if (f.code[m.index] === ' ') continue; const nm = m[1] || consts.get(m[2]); if (nm) push(emits, nm, [i, lineAt(LI, m.index)]); } }
    else if (f.lang === 'js' && /@tauri-apps\/api/.test(f.text)) { const LI = lineIndex(f.text); for (const m of f.code.matchAll(/\b(?:listen|once)(?:<[^>]*>)?\(\s*(?:['"`]([\w:./-]+)['"`]|([A-Z_][A-Z0-9_]*))/g)) { const nm = m[1] || consts.get(m[2]); if (nm) push(listens, nm, [i, lineAt(LI, m.index)]); } }
  });
  for (const [nm, ls] of listens) for (const [ei, eL] of (emits.get(nm) || [])) for (const [li] of ls) add(ei, li, 'event', `emit("${nm}")`, eL);
};
eventScan(F.map((f, i) => [f, i]));

mark("Nuxt");
const nuxtSets = [];
for (const R of nuxtRoots) {
  const base = R.dir ? R.dir + '/' : '', src = R.src ? R.src + '/' : '', tags = new Map(), calls = new Map(), names = [], put = (M, k, v) => { if (!M.has(k)) M.set(k, []); M.get(k).push(v); };
  const pascal = (s) => s.replace(/(^|[-_])(\w)/g, (_, __, ch) => ch.toUpperCase());
  F.forEach((f, i) => {
    if (f.lang !== 'js' || !f.rel.startsWith(src) || RX.test.test(f.rel)) return; const r = f.rel.slice(src.length);
    const c = /^components\/(.+?)(?:\.(?:client|server))?\.vue$/.exec(r);
    if (c) for (const n of new Set([c[1].split('/').map(pascal).join(''), pascal(path.posix.basename(c[1]))])) { const k = names.length; names.push([i, n]); put(tags, n, k); const kebab = n.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase(); if (kebab !== n) put(tags, kebab, k); }
    if (/^(composables|utils)\/[^/]+\.(ts|js)$/.test(r)) for (const m2 of f.code.matchAll(/\bexport\s+(?:const|function|async\s+function|let)\s+([A-Za-z_$][\w$]*)/g)) { put(calls, m2[1], names.length); names.push([i, m2[1]]); }
  });
  if (names.length) nuxtSets.push({ base, tags, calls, names });
}
const nuxtScan = (f, i) => {
  if (f.lang !== 'js' || !f.text || RX.test.test(f.rel)) return;
  for (const N of nuxtSets) {
    if (!f.rel.startsWith(N.base)) continue; const first = new Map(), see = (ks, at) => { if (ks) for (const k of ks) if (!first.has(k) && N.names[k][0] !== i) first.set(k, at); };
    for (const m of f.text.matchAll(/<([A-Za-z][^\s/>]*)(?=[\s/>])/g)) see(N.tags.get(m[1]), m.index);
    for (const m of f.text.matchAll(/\b([A-Za-z_$][\w$]*)\s*[(<]/g)) see(N.calls.get(m[1]), m.index);
    if (!first.size) continue; const LI = lineIndex(f.text);
    for (const [k, at] of [...first].sort((a, b) => a[0] - b[0])) add(i, N.names[k][0], 'import', N.names[k][1] + ' (auto-import)', lineAt(LI, at));
  }
};
F.forEach(nuxtScan);

mark("change");
let CHANGE = null;
const CHANGE_COUNT = { added: new Set(), removed: new Set() };
{
  const baseRef = baseArg || (DIRTY ? 'HEAD' : null);
  const mb = !baseRef ? '' : baseArg ? tryGit('merge-base', baseArg, AT) : tryGit('rev-parse', 'HEAD');
  if (baseArg && !mb) warnings.push(tryGit('rev-parse', '--verify', '--quiet', baseArg + '^{commit}') ? `--base ${tty(baseArg)}: it has no merge base with ${REV ? tty(revArg) : 'HEAD'} here (a shallow clone has too little history; fetch more with git fetch --deepen or --unshallow), so no change was computed.` : `--base ${tty(baseArg)}: not a commit this repository knows.`);
  if (mb) {
    const raw = (...a) => { try { return gitRun(ROOT, a); } catch { return null; } };
    const isCode = (p) => CODE.test(p) && !SKIP.test(p), entries2 = [];
    const status = new Map(), z = (raw('diff', '--no-ext-diff', '--no-textconv', '--ignore-submodules=all', '--name-status', '-M', '-z', mb, ...(REV ? [REV] : [])) || '').split('\0'); for (let k = 0; k < z.length - 1;) { const st = z[k++]; if (!st) continue; if (st[0] === 'R' || st[0] === 'C') { const from = z[k++], to = z[k++]; status.set(to, ['R', from]); } else status.set(z[k++], [st[0], null]); }
    const nz = (raw('diff', '--no-ext-diff', '--no-textconv', '--ignore-submodules=all', '--numstat', '-M', '-z', mb, ...(REV ? [REV] : [])) || '').split('\0'); for (let k = 0; k < nz.length - 1;) { const head = nz[k++]; if (!head) continue; const [a, d, p] = head.split('\t'); let pth = p; if (!p) { k++; pth = nz[k++]; } const s = status.get(pth); if (s) s.push(a === '-' ? 0 : +a, d === '-' ? 0 : +d); }
    for (const p of (REV ? '' : raw('ls-files', '--others', '--exclude-standard', '-z') || '').split('\0').filter(Boolean)) if (!status.has(p) && !OWN_OUTPUT.test(p)) { const i = fileSet.get(p); status.set(p, ['A', null, i != null ? F[i].lines : 0, 0]); }
    const deps = [], gone = [], nHead = F.length, aliased = [];
    const extHead = new Map(EXT), reexportsHead = new Map(reexports);
    for (const [p, [st, from]] of status) {
      if (st === 'R' && from && !fileSet.has(from) && fileSet.has(p)) { fileSet.set(from, fileSet.get(p)); aliased.push(from); }
      else if (st === 'D' && isCode(p) && !fileSet.has(p)) { fileSet.set(p, F.length); F.push({ rel: p, lang: langOf(p), text: '', code: '', lines: 0 }); aliased.push(p); }
    }
    const todo = [];
    for (const [p, [st, from, add = 0, del = 0]] of status) {
      if (!isCode(p) && !(from && isCode(from))) continue;
      const i = fileSet.get(p); entries2.push([i == null || i >= nHead ? -1 : i, p, st, add, del, from]);
      if (i != null) todo.push([i, st === 'A' ? null : from || p]);
    }
    const blobs = catBlobs(mb, todo.map((t) => t[1]));
    const baseFile = new Map(), unread = [];
    todo.forEach(([i, bp], k) => {
      const text = bp == null ? '' : blobs[k]; if (text == null) { unread.push(bp); return; }
      const at = F[i].lang === 'rust' && bp != null ? rsPlace(bp) : null;
      const fb = Object.assign({}, F[i], { rel: bp || F[i].rel, text, lines: lineCount(text), modsAt: null, testAt: null }, F[i].lang === 'rust' ? { crate: at ? at.crate : undefined, mod: at ? at.mod : undefined, rootMod: at ? at.rootMod : undefined } : {});
      fb.code = codeOnly(text, fb.lang, fb.lang === 'rust' || fb.lang === 'python'); innerMods(fb); baseFile.set(i, fb);
    });
    if (unread.length) warnings.push(`${unread.length} ${unread.length === 1 ? 'file' : 'files'} changed since the base could not be read at the base (over 1.5 MB, or git failed), so ${unread.length === 1 ? 'its' : 'their'} dependency changes are not reported: ${unread.slice(0, 5).join(', ')}${unread.length > 5 ? `, and ${unread.length - 5} more` : ''}.`);
    const keyOf = (e) => `${e.to}|${e.kind}|${e.nf}`, byFrom = new Map(); for (const e of E.values()) { if (!byFrom.has(e.i)) byFrom.set(e.i, []); byFrom.get(e.i).push(e); }
    const changed = new Set(todo.map((t) => t[0]));
    CUR = new Map(); eventScan(F.map((f, i) => [baseFile.get(i) || f, i])); const baseEvents = CUR; CUR = null; const baseFrom = new Map(); for (const e of baseEvents.values()) { if (!baseFrom.has(e.i)) baseFrom.set(e.i, []); baseFrom.get(e.i).push(e); }
    const rowOf = (i, a, b) => {
      const d = (a ? a.w : 0) - (b ? b.w : 0); if (!d) return;
      const e = a || b, sd = new Map(a ? a.s : []); if (b) for (const [s, c] of b.s) sd.set(s, (sd.get(s) || 0) - c);
      const row = [i, e.to, e.kind, e.nf, d, [...sd.entries()].filter((x) => x[1]).sort((x, y) => Math.abs(y[1]) - Math.abs(x[1]) || (x[0] < y[0] ? -1 : 1)).slice(0, 3)];
      const baseOnlyExt = typeof e.to === 'string' && !extHead.has(e.to);
      if (i >= nHead || (typeof e.to === 'number' && e.to >= nHead) || baseOnlyExt) { const g = [F[i].rel, typeof e.to === 'number' ? F[e.to].rel : baseOnlyExt ? EXT.get(e.to).name : e.to, ...row.slice(2)]; gone.push(g); if (!a) CHANGE_COUNT.removed.add(g); }
      else { deps.push(row); if (!b) CHANGE_COUNT.added.add(row); else if (!a) CHANGE_COUNT.removed.add(row); }
    };
    for (const [i] of todo) {
      const cur = new Map((byFrom.get(i) || []).map((e) => [keyOf(e), e]));
      let bas = new Map(); const fb = baseFile.get(i);
      if (fb && fb.text) {
        CUR = new Map(); const keep = F[i]; F[i] = fb; wrapCache.delete(i);
        try { scanFile(fb, i); ipcScan(fb, i); nuxtScan(fb, i); } finally { F[i] = keep; wrapCache.delete(i); }
        for (const e of CUR.values()) if (e.i === i) bas.set(keyOf(e), e); CUR = null;
      }
      for (const e of baseFrom.get(i) || []) bas.set(keyOf(e), e);
      if (!fb) continue;
      for (const k of new Set([...cur.keys(), ...bas.keys()])) rowOf(i, cur.get(k), bas.get(k));
    }
    const headIn = new Map(), baseIn = new Map(), inKey = (e) => `${e.i}|${e.to}|${e.nf}`;
    for (const e of E.values()) if (e.kind === 'event' && !changed.has(e.i) && changed.has(e.to)) headIn.set(inKey(e), e);
    for (const e of baseEvents.values()) if (!changed.has(e.i) && changed.has(e.to)) baseIn.set(inKey(e), e);
    for (const k of new Set([...headIn.keys(), ...baseIn.keys()])) { const e = headIn.get(k) || baseIn.get(k); rowOf(e.i, headIn.get(k), baseIn.get(k)); }
    F.length = nHead; for (const p of aliased) fileSet.delete(p);
    EXT.clear(); extHead.forEach((v, k) => EXT.set(k, v)); reexports.clear(); reexportsHead.forEach((v, k) => reexports.set(k, v));
    if (entries2.length) CHANGE = Object.assign({ base: baseArg || 'HEAD', mergeBase: mb, files: entries2, deps }, gone.length ? { gone } : {});
  }
}

mark("decisions");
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

{
  const n = (k, one, many) => (k === 1 ? one : many), list = (xs) => xs.slice(0, 5).join(', ') + (xs.length > 5 ? `, and ${xs.length - 5} more` : '');
  if (badNames) warnings.push(`${badNames} ${n(badNames, 'file has a name', 'files have names')} that ${n(badNames, 'is', 'are')} not valid UTF-8 and ${n(badNames, 'was', 'were')} not scanned, so nothing in ${n(badNames, 'it', 'them')} shows on the map.`);
  if (unscanned.big.length) warnings.push(`${unscanned.big.length} code ${n(unscanned.big.length, 'file is', 'files are')} over 1.5 MB and ${n(unscanned.big.length, 'was', 'were')} not scanned, so nothing in ${n(unscanned.big.length, 'it', 'them')} shows on the map: ${list(unscanned.big.map(([p, b]) => `${p} (${(b / 1e6).toFixed(1)} MB)`))}.`);
  if (unscanned.min.length) warnings.push(`${unscanned.min.length} minified or bundled ${n(unscanned.min.length, 'file was', 'files were')} not scanned, so nothing in ${n(unscanned.min.length, 'it', 'them')} shows on the map: ${list(unscanned.min)}.`);
  const declaredCat = (i) => !!F[i].catBy, live = new Set(), queue = [];
  for (const e of E.values()) if (typeof e.to === 'number' && !e.nf && declaredCat(e.to) && !live.has(e.to)) { live.add(e.to); queue.push(e.to); }
  const out = new Map(); for (const e of E.values()) if (typeof e.to === 'number' && declaredCat(e.i)) { if (!out.has(e.i)) out.set(e.i, []); out.get(e.i).push(e.to); }
  while (queue.length) for (const t of out.get(queue.pop()) || []) if (declaredCat(t) && !live.has(t)) { live.add(t); queue.push(t); }
  const lifted = new Set();
  for (const [k, e] of [...E.entries()]) { if (!live.has(e.i) || typeof e.to !== 'string' || !e.nf) continue; E.delete(k); const k2 = `${e.i}|${e.to}|${e.kind}|0`, t = E.get(k2); if (t) { t.w += e.w; t.typeRefs += e.typeRefs; e.s.forEach((v, x) => t.s.set(x, (t.s.get(x) || 0) + v)); t.l = t.l.concat(e.l).slice(0, 3); } else E.set(k2, Object.assign(e, { nf: 0 })); lifted.add(e.i); }
  for (const i of lifted) { const w = writers.get(i); if (w) writers.set(i, [w[0] + w[1], 0]); }
  if (CHANGE) { for (const d of CHANGE.deps) if (lifted.has(d[0]) && typeof d[1] === 'string') d[3] = 0; for (const g of CHANGE.gone || []) if (!fileSet.has(g[1]) && [...lifted].some((i) => F[i].rel === g[0])) g[3] = 0; }
  if (lifted.size) { const xs = [...lifted].sort((a, b) => a - b).map((i) => `${F[i].rel} (${F[i].cat}, by ${F[i].catBy})`); warnings.push(`${xs.length} ${n(xs.length, 'file', 'files')} the repo itself marks as generated, test or tooling ${n(xs.length, 'reaches', 'reach')} outside systems, and production code imports ${n(xs.length, 'it', 'them')}. Those references count as production: ${list(xs)}.`); }
}

mark("fold");
{
  const use = new Map(); for (const e of E.values()) if (typeof e.to === 'string' && e.to.startsWith('x-proc-')) use.set(e.to, (use.get(e.to) || 0) + (e.nf ? 0 : e.w));
  const keep = new Set([...use.entries()].filter((x) => x[1] > 0 && x[0] !== 'x-proc-dynamic').sort((a, b) => b[1] - a[1]).slice(0, 6).map((x) => x[0]));
  const folded = [...use.keys()].filter((k) => !keep.has(k));
  if (folded.length) {
    const other = ext('x-proc-other', 'other processes', 'subprocess'); EXT.get(other).note = 'Folded: ' + folded.map((k) => EXT.get(k).name).join(', ');
    for (const [k, e] of [...E.entries()]) { if (!folded.includes(e.to)) continue; E.delete(k); const k2 = `${e.i}|${other}|${e.kind}|${e.nf}`, t = E.get(k2); if (t) { t.w += e.w; t.typeRefs += e.typeRefs; e.s.forEach((v, s) => t.s.set(s, (t.s.get(s) || 0) + v)); t.l = t.l.concat(e.l).slice(0, 3); } else E.set(k2, Object.assign(e, { to: other })); }
    folded.forEach((k) => { if (k !== other) EXT.delete(k); });
    if (CHANGE) for (const d of CHANGE.deps) if (folded.includes(d[1])) d[1] = other;
    if (CHANGE && CHANGE.gone) for (const g of CHANGE.gone) if (folded.includes(g[1])) g[1] = other;
  }
}

mark("reachability");
const entries = new Set();
{
  const tryJs = (dir, spec) => { if (!spec || typeof spec !== 'string') return; const i = findFile(path.posix.join(dir, spec.replace(/^\.\//, ''))); if (i != null) entries.add(i); };
  F.forEach((f, i) => {
    const b = path.posix.basename(f.rel);
    if (f.lang === 'rust' && (/(^|\/)src\/(main|lib)\.rs$/.test(f.rel) || /(^|\/)(build\.rs|src\/bin\/[^/]+\.rs|src\/bin\/[^/]+\/main\.rs)$/.test(f.rel) || (f.rootMod && f.crate && crates.get(f.crate).roots.includes(f.rel)) || /(^|\/)(tests|benches|examples)\/[^/]+\.rs$/.test(f.rel))) entries.add(i);
    if (f.lang === 'go' && /^[ \t]*package[ \t]+main\b/m.test(f.code)) entries.add(i);
    if (f.lang === 'python' && (b === '__main__.py' || /^if\s+__name__\s*==\s*['"]__main__['"]/m.test(f.text) || b === 'manage.py' || b === 'wsgi.py' || b === 'asgi.py')) entries.add(i);
    if (f.lang === 'js' && (/(^|\/)(routes|pages|app)\/(?:.*\/)?(\+(page|layout|server|error)(@[^/.]*)?|page|layout|route|loading|error)(\.[\w]+)*\.(svelte|tsx?|jsx?|vue)$/.test(f.rel) || /(^|\/)(hooks(\.(server|client))?|instrumentation\.server|service-worker|sw)\.(ts|js)$/.test(f.rel) || /(^|\/)src\/params\/[^/]+\.(ts|js)$/.test(f.rel) || /(^|\/)supabase\/functions\/[^/_][^/]*\/index\.(ts|js|tsx)$/.test(f.rel))) entries.add(i);
  });
  for (const [rel] of scriptRuns) entries.add(fileSet.get(rel));
  for (const p of all.filter((x) => !SKIP.test(x) && /(^|\/)(knip\.jsonc?|\.knip\.jsonc?|package\.json)$/.test(x))) {
    const j = readJson(p), k = j && (/package\.json$/.test(p) ? j.knip : j); if (!k || typeof k !== 'object') continue;
    const sets = [['.', k.entry], ...Object.entries(k.workspaces || {}).map(([w, c]) => [w, c && c.entry])];
    for (const [w, ent] of sets) {
      const globs = (Array.isArray(ent) ? ent : ent ? [ent] : []).filter((x) => typeof x === 'string').map((x) => x.replace(/!$/, '')); if (!globs.length) continue;
      const base = path.posix.join(dirOf(p), w === '.' ? '' : w), at = (g) => path.posix.normalize(path.posix.join(base, g)).replace(/^\.\//, '');
      const pos = globs.filter((x) => !x.startsWith('!')).flatMap((x) => expandBraces(at(x))).map((x) => globRe(x, true)), neg = globs.filter((x) => x.startsWith('!')).flatMap((x) => expandBraces(at(x.slice(1)))).map((x) => globRe(x, true));
      if (pos.length) rels.forEach((r, i) => { if (pos.some((x) => x.test(r)) && !neg.some((x) => x.test(r))) entries.add(i); });
    }
  }
  for (const p of all.filter((x) => /(^|\/)bunfig\.toml$/.test(x) && !SKIP.test(x))) for (const m of upTo(read(p) || '', /^[ \t]*preload[ \t]*=[ \t]*(?=\[)/gm, '[', ']')) for (const s of m[3].matchAll(/["']([^"']+)["']/g)) tryJs(dirOf(p), s[1]);
  F.forEach((f, i) => { if (f.lang === 'js' && /(^|\/)(static|public)\/[^]*\.(js|mjs)$/.test(f.rel) && manifests.some((m) => /package\.json$/.test(m) && f.rel.startsWith((dirOf(m) ? dirOf(m) + '/' : '') + (f.rel.includes('/static/') || f.rel.startsWith('static/') ? 'static/' : 'public/')))) entries.add(i); });
  for (const p of all.filter((x) => /(^|\/)Dockerfile[\w.-]*$/.test(x) && !SKIP.test(x))) {
    const d = dirOf(p), up = dirOf(d);
    for (const m of read(p).matchAll(/^[ \t]*(?:CMD|ENTRYPOINT)[ \t]+(.+)$/gm)) {
      const toks = m[1].trim().startsWith('[') ? [...m[1].matchAll(/"([^"]*)"/g)].map((x) => x[1]) : m[1].trim().split(/\s+/);
      toks.forEach((t, k) => {
        if (/\.(ts|tsx|js|mjs|cjs|py)$/.test(t)) { const tail = t.replace(/^\/?(app|usr\/src\/app|srv|code)\//, '').replace(/^\.\//, ''); for (const c of [path.posix.join(d, tail), path.posix.join(up, tail), tail]) { const i = fileSet.get(path.posix.normalize(c)); if (i != null) { entries.add(i); break; } } }
        const mod = toks[k - 1] === '-m' ? t : /^[a-z_][\w.]*:[A-Za-z_]\w*$/.test(t) ? t.split(':')[0] : null; if (mod) { const i = resolvePy(mod); if (i != null) entries.add(i); }
      });
    }
  }
  for (const p of all.filter((x) => /\.html$/.test(x) && !SKIP.test(x))) { const t = read(p); for (const m of t.matchAll(/<script[^>]*\bsrc=["']([^"']+)["']/g)) tryJs(dirOf(p), m[1].startsWith('/') ? m[1].slice(1) : m[1]); }
  for (const m of manifests.filter((x) => /package\.json$/.test(x))) { const j = readJson(m) || {}, d = dirOf(m); [j.main, j.module, j.source, j.browser, typeof j.bin === 'string' ? j.bin : null, ...(j.bin && typeof j.bin === 'object' ? Object.values(j.bin) : [])].forEach((s) => tryJs(d, s)); if (j.exports) JSON.stringify(j.exports).replace(/"(\.\/[^"]+)"/g, (_, s) => { tryJs(d, s); return ''; }); }
  for (const p of all.filter((x) => /(^|\/)(vite|vitest|svelte|astro|nuxt|next|webpack|rollup)\.config\.(js|ts|mjs|cjs)$/.test(x))) { const t = read(p); for (const m of t.matchAll(/['"](\.?\/?[\w./-]+\.(ts|tsx|js|jsx|svelte|vue))['"]/g)) tryJs(dirOf(p), m[1]); }
}
const pathRefs = [];
{
  const CFG = /(^|\/)[\w.-]+\.config\.(js|ts|mjs|cjs|mts)$/;
  F.forEach((f, i) => {
    if (f.lang !== 'js' || f.cat === 'test' || RX.test.test(f.rel) || CFG.test(f.rel) || !f.code.includes('/')) return; let LI = null;
    for (const m of f.code.matchAll(/(['"`])((?:\.{1,2}\/|\/)?[\w@$.()[\]+-]+(?:\/[\w@$.()[\]+-]+)+\.(?:ts|tsx|mts|cts|js|jsx|mjs|cjs|svelte|vue))\1/g)) {
      if (/(\bfrom|\bimport|\brequire|\bimport\.meta\.glob)\s*\(?\s*$/.test(f.code.slice(Math.max(0, m.index - 24), m.index))) continue;
      const s = m[2], cands = s.startsWith('.') ? [path.posix.join(dirOf(f.rel), s)] : [s.replace(/^\//, ''), path.posix.join(near(pkgDirList, f.rel) ?? '', s.replace(/^\//, ''))];
      const to = cands.map((c) => fileSet.get(path.posix.normalize(c))).find((x) => x != null);
      if (to == null || to === i || F[to].lang !== 'js') continue;
      LI = LI || lineIndex(f.text); pathRefs.push([i, to, lineAt(LI, m.index)]); entries.add(to);
    }
  });
}
{
  for (const m of manifests.filter((x) => /package\.json$/.test(x) && !SKIP.test(x))) {
    const j = readJson(m) || {}, deps = Object.assign(Object.create(null), j.dependencies, j.devDependencies, j.peerDependencies), base = dirOf(m) ? dirOf(m) + '/' : '';
    const under = (re) => F.forEach((f, i) => { if (f.lang === 'js' && f.rel.startsWith(base) && re.test(f.rel.slice(base.length)) && !RX.test.test(f.rel)) entries.add(i); });
    if (deps.next) under(/^(src\/)?(app\/(.*\/)?(page|layout|route|loading|error|global-error|not-found|template|default|opengraph-image|twitter-image|icon|apple-icon|sitemap|robots|manifest)\.(tsx?|jsx?|mdx?)|pages\/.+\.(tsx?|jsx?|mdx?)|(middleware|instrumentation(-client)?)\.(ts|js))$/);
    if (deps.nuxt) under(/^(app\.vue|error\.vue|app\.config\.(ts|js)|(pages|layouts|middleware|plugins|server)\/.+)$/);
    if (deps.astro) under(/^src\/(pages\/.+|middleware\.(ts|js)|content\/config\.(ts|js)|content\.config\.(ts|js))$/);
    if (deps['expo-router']) under(/^(src\/)?app\/.+\.(tsx?|jsx?)$/);
    if (deps['@remix-run/react'] || deps['@remix-run/node'] || deps['@react-router/dev']) under(/^app\/((root|entry\.(server|client))\.(tsx?|jsx?)|routes\/.+\.(tsx?|jsx?|mdx?))$/);
  }
  const tryJs2 = (dir, spec) => { if (!spec || typeof spec !== 'string') return; const i = findFile(path.posix.join(dir, spec.replace(/^\.\//, ''))); if (i != null) entries.add(i); };
  const handlerFile = (dir, h) => { const stem = h.replace(/\.[A-Za-z_$][\w$]*$/, ''); for (const ext of ['.ts', '.js', '.mjs', '.cjs', '.py', '']) { const i = fileSet.get(path.posix.normalize(path.posix.join(dir, stem + ext))); if (i != null) return i; } return null; };
  for (const p of all.filter((x) => /(^|\/)serverless\.ya?ml$/.test(x) && !SKIP.test(x))) for (const m of (read(p) || '').matchAll(/^[ \t]*handler:[ \t]*["']?([\w./-]+)["']?[ \t]*$/gm)) { const i = handlerFile(dirOf(p), m[1]); if (i != null) entries.add(i); }
  for (const p of all.filter((x) => /(^|\/)(template|samconfig)[\w.-]*\.ya?ml$/.test(x) && !SKIP.test(x))) { const t = read(p) || ''; if (!/AWS::Serverless::Function/.test(t)) continue; for (const blk of t.split(/AWS::Serverless::Function/).slice(1)) { const cu = (/CodeUri:\s*["']?([\w./-]+)/.exec(blk) || [])[1] || '', h = (/Handler:\s*["']?([\w./-]+)/.exec(blk) || [])[1]; if (h) { const i = handlerFile(path.posix.join(dirOf(p), cu), h); if (i != null) entries.add(i); } } }
  for (const p of all.filter((x) => /(^|\/)wrangler\.(toml|jsonc?)$/.test(x) && !SKIP.test(x))) { const m = /["']?main["']?\s*[=:]\s*["']([^"'\n]{1,1000})["']/.exec(read(p) || ''); if (m) tryJs2(dirOf(p), m[1]); }
  for (const p of all.filter((x) => /(^|\/)vercel\.json$/.test(x) && !SKIP.test(x))) { const base = dirOf(p) ? dirOf(p) + '/' : ''; F.forEach((f, i) => { if (f.lang === 'js' && f.rel.startsWith(base + 'api/') && !RX.test.test(f.rel)) entries.add(i); }); }
  for (const p of all.filter((x) => /(^|\/)netlify\.toml$/.test(x) && !SKIP.test(x))) { const d2 = (/^[ \t]*directory[ \t]*=[ \t]*["']([^"'\n]+)["']/m.exec(read(p) || '') || [])[1] || 'netlify/functions', base = path.posix.join(dirOf(p), d2) + '/'; F.forEach((f, i) => { if (f.rel.startsWith(base) && !RX.test.test(f.rel)) entries.add(i); }); }
  for (const p of all.filter((x) => /(^|\/)deno\.jsonc?$/.test(x) && !SKIP.test(x))) { const j2 = readJson(p) || {}; for (const cmd of Object.values(j2.tasks || {})) for (const tok of String(cmd).split(/\s+/)) if (/\.(ts|tsx|js|mjs)$/.test(tok)) tryJs2(dirOf(p), tok); if (typeof j2.main === 'string') tryJs2(dirOf(p), j2.main); }
  for (const p of all.filter((x) => /(^|\/)(pyproject\.toml|setup\.py|setup\.cfg)$/.test(x) && !SKIP.test(x))) { const t = read(p) || ''; for (const m of t.matchAll(/(?<![\w.-])["']?[\w.-]+["']?[ \t]*=[ \t]*["']([a-z_][\w.]*):[\w.]+["']|["'][\w.-]+[ \t]*=[ \t]*([a-z_][\w.]*):[\w.]+["']/g)) { const i = resolvePy(m[1] || m[2]); if (i != null) entries.add(i); } }
  if (all.some((p) => /(^|\/)(pyproject\.toml|requirements[\w.-]*\.txt)$/.test(p) && /\bcelery\b/i.test(read(p) || ''))) F.forEach((f, i) => { if (f.lang === 'python' && /(^|\/)tasks\.py$/.test(f.rel) && !RX.test.test(f.rel)) entries.add(i); });
  for (const p of all.filter((x) => /(^|\/)alembic\.ini$/.test(x) && !SKIP.test(x))) { const loc = (/^[ \t]*script_location[ \t]*=[ \t]*(\S+)/m.exec(read(p) || '') || [])[1]; if (!loc) continue; const base = path.posix.join(dirOf(p), loc.replace(/^%\(here\)s\/?/, '')) + '/'; F.forEach((f, i) => { if (f.lang === 'python' && f.rel.startsWith(base) && (/\/env\.py$/.test(f.rel) || f.rel.startsWith(base + 'versions/'))) entries.add(i); }); }
  if (all.some((p) => /(^|\/)manage\.py$/.test(p)) || all.some((p) => /(^|\/)(pyproject\.toml|requirements[\w.-]*\.txt)$/.test(p) && /\bdjango\b/i.test(read(p) || ''))) {
    const appDirs = new Set(all.filter((p) => /(^|\/)apps\.py$/.test(p)).map(dirOf));
    F.forEach((f, i) => { if (f.lang !== 'python' || RX.test.test(f.rel)) return; const d = dirOf(f.rel), b = path.posix.basename(f.rel);
      if ((appDirs.has(d) && ['models.py', 'admin.py', 'apps.py'].includes(b)) || /(^|\/)(management\/commands|migrations|templatetags)\/[^/]+\.py$/.test(f.rel)) entries.add(i); });
  }
}
{
  F.forEach((f, i) => {
    if (f.lang !== 'python' || f.cat === 'test' || RX.test.test(f.rel)) return; let LI = null; const CL = f.code.split('\n');
    for (const m of f.text.matchAll(/(['"])([a-z_][\w]*(?:\.[A-Za-z_]\w*)+)\1/g)) {
      LI = LI || lineIndex(f.text); if (!(CL[lineAt(LI, m.index) - 1] || '').trim()) continue;
      const segs = m[2].split('.'); let to = null; for (let k = segs.length; k >= 2 && to == null; k--) to = pyMod.get(segs.slice(0, k).join('.')) ?? null;
      if (to == null || to === i) continue; LI = LI || lineIndex(f.text); pathRefs.push([i, to, lineAt(LI, m.index)]); entries.add(to);
    }
  });
  if (pyMod.size) for (const p of all.filter((x) => /\.(json|ya?ml|toml|ini|cfg)$/.test(x) && !SKIP.test(x) && !/(^|\/)(package(-lock)?\.json|tsconfig[\w.-]*\.json|[\w.-]*\.lock)$/.test(x) && !RX.test.test(x))) {
    const t = readRel(p, 200000); if (t == null) continue;
    for (const m of t.matchAll(/(['"]|:\s+)([a-z_][\w]*(?:\.[A-Za-z_]\w*)+)(?=['"]|\s*$)/gm)) { const segs = m[2].split('.'); let to = null; for (let k = segs.length; k >= 2 && to == null; k--) to = pyMod.get(segs.slice(0, k).join('.')) ?? null; if (to != null) entries.add(to); }
  }
  for (const p of all.filter((x) => /(^|\/)pyproject\.toml$/.test(x) && !SKIP.test(x))) {
    const t = read(p) || '', d = dirOf(p), pk = [];
    for (const m of upTo(t, /^[ \t]*packages[ \t]*=[ \t]*(?=\[)/gm, '[', ']').map((x) => ({ 1: x[3].slice(1, -1) }))) { for (const x of m[1].matchAll(/include\s*=\s*"([^"]+)"/g)) pk.push(x[1]); if (!/include\s*=/.test(m[1])) for (const x of m[1].matchAll(/"([^"]+)"/g)) pk.push(x[1]); }
    for (const q of pk) { const base = path.posix.join(d, q).replace(/\/$/, '') + '/'; F.forEach((f, i) => { if (f.lang === 'python' && f.rel.startsWith(base) && !RX.test.test(f.rel)) entries.add(i); }); }
  }
  const runs = new Set(entries); for (const e of E.values()) if (typeof e.to === 'number' && (F[e.to].lang === 'python' || F[e.to].lang === 'go')) runs.add(e.to);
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
    const words = new Set(), dotted = [], where = new Map(), hit = (s, p) => { let z = where.get(s); if (!z) where.set(s, (z = new Set())); z.add(p); };
    for (const [, s] of stems) (/^[\w$-]+$/.test(s) ? words.add(s) : dotted.push(s));
    const dotSet = new Set(dotted.filter((s) => /^[\w$.-]+$/.test(s) && s.split('.').length <= 6)), dotK = Math.max(0, ...[...dotSet].map((s) => s.split('.').length));
    const dottedRe = dotted.filter((s) => !dotSet.has(s)).map((s) => [s, new RegExp('(^|[^\\w$-])' + esc(s) + '([^\\w$-]|$)')]);
    for (const p of hay) {
      if (/(^|\/)(package-lock\.json|pnpm-lock\.yaml|yarn\.lock|Cargo\.lock|poetry\.lock|composer\.lock)$/.test(p)) continue;
      let t; if (fileSet.has(p)) t = F[fileSet.get(p)].text; else { t = readRel(p); if (t == null) continue; }
      if (words.size) for (const w of t.split(/[^\w$-]+/)) if (words.has(w)) hit(w, p);
      if (dotSet.size) for (const tok of t.split(/[^\w$.-]+/)) { if (!tok.includes('.')) continue; const ps = tok.split('.'); for (let a = 0; a < ps.length; a++) { let w = ps[a]; for (let b = a + 1; b < ps.length && b - a < dotK; b++) { w += '.' + ps[b]; if (dotSet.has(w)) hit(w, p); } } }
      for (const [s, re] of dottedRe) if (t.includes(s) && re.test(t)) hit(s, p);
    }
    for (const [i, s] of stems) { const hits = [...(where.get(s) || [])].filter((p) => p !== F[i].rel).sort(); mentions.push([i, hits.length, hits.slice(0, 3)]); }
  }
}

mark("draft");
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
const tooling = new Set(partsMeta.filter((p) => { const fs2 = F.filter((f) => f.part === p.id); const t = fs2.reduce((s, f) => s + f.lines, 0); return t && fs2.filter((f) => f.cat === 'tooling').reduce((s, f) => s + f.lines, 0) / t > 0.9; }).map((p) => p.id));
const out = {
  format: 'er-arch/1',
  extractor: { name: 'er-arch-extract', version: VERSION, sha: SELF, features: FEATURES },
  repo: { name: (MODEL && MODEL.name) || NAME, commit: COMMIT, root: FIRST_COMMIT, branch: BRANCH, detached: HEAD_REF === 'HEAD', pushed: ON_REMOTE.length > 0, remoteBranches: ON_REMOTE.slice(0, 5), dirty: DIRTY, generatedAt: new Date().toISOString() },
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
  parts: partsMeta.map((p) => { const root = (p.paths || []).length === 1 && /\/\*\*$/.test(p.paths[0]) ? p.paths[0].slice(0, -3) : null; const unit = root != null && ['package.json', 'pyproject.toml', 'Cargo.toml', 'go.mod', 'Dockerfile', 'setup.py'].some((m) => existsRel(path.posix.join(root, m))); return Object.assign({ id: p.id, name: p.name, layer: p.layer ?? null, group: p.group || '', inferredLayer: inferred.get(p.id) ?? 0, description: p.desc || '', kind: p.kind || (tooling.has(p.id) ? 'tool' : ''), paths: p.paths || [] }, unit ? { unit: true } : {}); }),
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
for (const p of [outPath, draftPath]) { if (!p || p.startsWith('/dev/')) continue; let isLink = false; try { isLink = fs.lstatSync(p).isSymbolicLink(); } catch {} if (isLink) { console.error(`Refusing to write through a symlink: ${tty(p)}`); process.exit(1); } }
const writeOut = (p, data) => { if (p.startsWith('/dev/')) return fs.writeFileSync(p, data); const fd = fs.openSync(p, fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_TRUNC | NOFOLLOW, 0o666); try { fs.writeFileSync(fd, data); } finally { fs.closeSync(fd); } };
writeOut(outPath, JSON.stringify(out));
if (draftPath) {
  const draft = {
    name: NAME,
    description: 'Draft written by er-arch-extract. Rename the layers, move parts between them, add rules, then save as architecture.json in the repo root and run the script again.',
    layers: autoLayerNames,
    parts: partsMeta.map((p, k) => [p, k, Math.min(...(p.paths.length ? p.paths : ['']).map((x) => x.split('/').filter((s) => !/[*?]/.test(s)).length))]).sort((a, b) => b[2] - a[2] || a[1] - b[1]).map(([p]) => ({ id: p.id, name: p.name, layer: autoLayerNames[inferred.get(p.id) ?? 0], paths: p.paths })),
    rules: { allowed: {}, ports: {}, exceptions: [] },
    nonFunctional: { test: [], generated: [], dev: [], tooling: [] },
    decisions: [],
    flows: [],
  };
  writeOut(draftPath, JSON.stringify(draft, null, 2) + '\n');
}
const lines = F.reduce((s, f) => s + f.lines, 0), nfl = F.reduce((s, f) => s + f.nf, 0), langs = {}; F.forEach((f) => { langs[f.lang] = (langs[f.lang] || 0) + f.lines; });
console.log(`er-arch-extract ${VERSION} (${SELF}) · ${tty(NAME)} @ ${COMMIT.slice(0, 10)}${DIRTY ? ' (with local changes)' : ''}`);
console.log(`  ${F.length} code files, ${lines.toLocaleString()} lines (${Object.entries(langs).map(([k, v]) => `${k} ${Math.round(v / lines * 100)}%`).join(', ')})`);
console.log(`  ${Math.round(nfl / (lines || 1) * 100)}% non-functional (tests, generated, stories, tooling)`);
if (AUTO_TOOLING) console.log(`  ${AUTO_TOOLING} file${AUTO_TOOLING > 1 ? 's' : ''} recognised as build tooling (code generators, xtask, package.json build scripts)`);
if (CHANGE) { const fa = CHANGE.files.reduce((s, x) => s + x[3], 0), fd = CHANGE.files.reduce((s, x) => s + x[4], 0), up = [...CHANGE_COUNT.added].filter((d) => !d[3]).length, dn = [...CHANGE_COUNT.removed].filter((d) => !d[3]).length; console.log(`  change since ${CHANGE.base === 'HEAD' ? 'HEAD (uncommitted)' : tty(CHANGE.base)} @ ${CHANGE.mergeBase.slice(0, 10)}: ${CHANGE.files.length} code files, +${fa} −${fd}; ${up} dependencies added, ${dn} removed`); }
console.log(`  ${partsMeta.length} parts (${partSource}), ${E.size} file-level dependencies, ${EXT.size} outside systems`);
for (const w of warnings) console.log(`  warning: ${tty(w)}`);
console.log(`  wrote ${tty(outPath)} (${Math.round(fs.statSync(outPath).size / 1024)} KB) in ${((Date.now() - t0) / 1000).toFixed(1)}s`);
if (draftPath) console.log(`  wrote ${tty(draftPath)}\n  No architecture.json found: parts and layers were inferred. Edit the draft and save it as architecture.json in the repo root to declare them.`);
if (TIMINGS) { mark('end'); console.log('\n  timings (' + (typeof Bun !== 'undefined' ? 'bun ' + Bun.version : 'node ' + process.versions.node) + ')'); for (const [s, ms] of __times) console.log(`  ${String(Math.round(ms)).padStart(7)} ms  ${s}`); }
console.log('\nNext: open er Map, choose Import, and pick the .er-arch.json file.');
