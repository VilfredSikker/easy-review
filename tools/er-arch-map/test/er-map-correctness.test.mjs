import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url)), tool = path.dirname(here);
function playwright() {
  const roots = [process.env.ER_PLAYWRIGHT_FROM, path.join(tool, '../../desktop-ui')];
  try { roots.push(path.join(path.dirname(execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], { cwd: tool, encoding: 'utf8' }).trim()), 'desktop-ui')); } catch {}
  for (const r of roots.filter(Boolean)) { try { return createRequire(path.join(r, 'package.json'))('playwright'); } catch {} }
  throw new Error('Playwright not found: install desktop-ui, or set ER_PLAYWRIGHT_FROM to a folder that has it');
}
let browser;
before(async () => { browser = await playwright().chromium.launch({ channel: 'chrome', headless: true }); });
after(async () => { await browser?.close(); });

async function inMap(json, probe, arg) {
  const page = await browser.newPage(), errors = [];
  page.on('pageerror', (e) => errors.push(String(e && e.message || e)));
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.route(/^https?:/, (r) => r.abort());
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    if (json) await page.evaluate((text) => { const k = useImport(text, false); state.mode = 'map'; state.view = 'map'; loadSnap(k); state.path = ''; }, JSON.stringify(json));
    const out = await page.evaluate(probe, arg);
    return { out, errors };
  } finally { await page.close(); }
}

function mk({ parts, files, edges = [], model = {}, externals = [], entries = [], change = null, repo = {}, inferredLayers = ['Top', 'Middle', 'Bottom'] }) {
  const rows = files.map((f) => (Array.isArray(f) ? f : [f, null, 10, 0, '', 'js'])).map(([p, part, loc, nf, cat, lang]) => [p, part || p.split('/')[0], loc ?? 10, nf ?? 0, cat || '', lang || 'js']);
  const F = (p) => { const i = rows.findIndex((r) => r[0] === p); return i < 0 ? p : i; };
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: Object.assign({ name: 'fix', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false }, repo),
    model: Object.assign({ source: 'inferred', layers: [], decisions: [], flows: [], groups: [], rules: {} }, model),
    parts: parts.map(([id, layer, extra]) => Object.assign({ id, name: id, layer: typeof layer === 'string' ? layer : '', group: '', inferredLayer: typeof layer === 'number' ? layer : 0, description: '', kind: '', paths: [id + '/**'] }, extra || {})),
    inferredLayers, files: rows, externals,
    edges: edges.map(([a, b, kind, w, nf]) => [F(a), F(b), kind || 'import', nf ? 1 : 0, w ?? 1, [['sym', w ?? 1]], [1], 0]),
    writers: [], tables: [], entries: entries.map(F), pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: change && Object.assign({ base: 'main', mergeBase: '0'.repeat(40) }, change, { files: (change.files || []).map(([p, st]) => [F(p), p, st || 'M', 1, 0]), deps: (change.deps || []).map(([a, b, kind, delta]) => [F(a), F(b), kind || 'import', 0, delta]) }), warnings: [],
  };
}

test('groups that sit inside each other in a circle import without overflowing the stack', async () => {
  const j = mk({ parts: [['a', 'L1', { group: 'g1' }], ['b', 'L1', { group: 'g2' }]], files: ['a/x.ts', 'b/y.ts'], edges: [['a/x.ts', 'b/y.ts']],
    model: { source: 'declared', layers: ['L1'], groups: [{ id: 'g1', name: 'G1', group: 'g2', layer: 'L1', layers: ['L1'] }, { id: 'g2', name: 'G2', group: 'g1', layer: 'L1', layers: ['L1'] }] } });
  const { out, errors } = await inMap(j, () => ({ kids: byId[''].children.map((c) => c.id), warn: S.warnings.filter((w) => /inside itself/.test(w)).length }));
  assert.deepEqual(errors, []);
  assert.ok(out.kids.length >= 1, JSON.stringify(out));
  assert.ok(out.warn >= 1);
});

test('an exception whose path glob has ** in the middle covers the file it names', async () => {
  const j = mk({ parts: [['fe', 'Top'], ['store', 'Bottom']], files: ['fe/src/deep/x.rs', 'store/src/lib.rs'], edges: [['store/src/lib.rs', 'fe/src/deep/x.rs', 'import', 3]],
    model: { source: 'declared', layers: ['Top', 'Bottom'], rules: { exceptions: [{ from: 'store', to: 'fe', path: 'store/**/lib.rs', why: 'on record' }] } } });
  const { out } = await inMap(j, () => [...view('', null).items.values()].map((i) => i.cat));
  assert.deepEqual(out, ['sanc']);
});

test('applied merge specs keep their own ids, so each shows as its own card with a title', async () => {
  const j = mk({ parts: [['app', 0], ['h1', 1], ['h2', 1]], files: [['app/main.ts', null, 500], 'h1/a.ts', 'h2/b.ts'], edges: [['app/main.ts', 'h1/a.ts', 'import', 3], ['app/main.ts', 'h2/b.ts', 'import', 3]] });
  const { out } = await inMap(j, () => { S.applied.push({ level: '', type: 'merge', from: 'h1', into: 'app', id: '|merge|h1>app' }, { level: '', type: 'merge', from: 'h2', into: 'app', id: '|merge|h2>app' }); rebuildSim(); render(); return proposals().map((p) => [p.sp && p.sp.id, p.title]); });
  assert.deepEqual(out.filter((p) => /merge/.test(p[0])), [['|merge|h1>app', 'Fold h1 into app'], ['|merge|h2>app', 'Fold h2 into app']]);
});

function migration({ up = false } = {}) {
  return mk({ parts: [['fe', 'Front'], ['cli', 'Front'], ['svc', 'Service'], ['store', 'Adapters'], ['core', 'Core']], files: ['fe/a.ts', 'cli/a.ts', 'svc/a.ts', 'store/a.ts', 'core/a.ts'],
    edges: [['fe/a.ts', 'svc/a.ts', 'import', 20], ['svc/a.ts', 'store/a.ts', 'import', 5], ['store/a.ts', 'core/a.ts', 'import', 5]].concat(up ? [['core/a.ts', 'cli/a.ts', 'import', 2]] : []),
    model: { source: 'declared', layers: ['Front', 'Service', 'Adapters', 'Core'] } });
}

test('the migration summary says what points up instead of claiming nothing does', async () => {
  const { out } = await inMap(migration({ up: true }), () => reading());
  assert.match(out.head, /^A migration/);
  assert.match(out.body, /^1 dependency points up and nothing loops\./);
  assert.doesNotMatch(out.body, /front ends reaching past the service/);
  const clean = (await inMap(migration(), () => reading())).out;
  assert.match(clean.body, /nothing points up and nothing loops/);
});

test('declared allowed lists apply between parts inside a group', async () => {
  const j = mk({ parts: [['a', 'Top', { group: 'g' }], ['b', 'Bottom', { group: 'g' }], ['c', 'Bottom', { group: 'g' }]], files: ['a/x.ts', 'b/y.ts', 'c/z.ts'], edges: [['a/x.ts', 'b/y.ts', 'import', 2], ['a/x.ts', 'c/z.ts', 'import', 2]],
    model: { source: 'declared', layers: ['Main'], groups: [{ id: 'g', name: 'G', layer: 'Main', layers: ['Top', 'Bottom'] }], rules: { allowed: { a: ['b'] } } } });
  const { out } = await inMap(j, () => Object.fromEntries([...view('g', null).items.values()].map((i) => [i.key, i.cls.short])));
  assert.equal(out['g/a>g/c'], 'Not on the allowed list');
  assert.notEqual(out['g/a>g/b'], 'Not on the allowed list');
});

test('the Layered pattern does not count requests across a process boundary as pointing up', async () => {
  const j = mk({ parts: [['ui', 0], ['api', 1], ['db', 2]], files: ['ui/a.ts', 'api/a.ts', 'db/a.ts'], edges: [['ui/a.ts', 'api/a.ts', 'import', 20], ['api/a.ts', 'db/a.ts', 'import', 20], ['db/a.ts', 'ui/a.ts', 'ipc', 10]] });
  const { out } = await inMap(j, () => patterns(view('', null)).list.find((p) => p.id === 'layers'));
  assert.equal(out.st, 'holds', out.ev);
  assert.match(out.ev, /none point up/);
});

test('the library\'s Found here list follows what-ifs and re-imports', async () => {
  const j = mk({ parts: [['a', 0], ['b', 1]], files: ['a/x.ts', 'b/y.ts'], edges: [['a/x.ts', 'b/y.ts', 'import', 3], ['b/y.ts', 'a/x.ts', 'import', 3]] });
  const { out } = await inMap(j, (text) => {
    const has = () => !!(plFound().acyclic || []).some((f) => /Loop|Tangle/.test(f.name));
    const before = has(); S.applied.push({ level: '', type: 'cut', key: 'b>a', id: '|cut|b>a' }); rebuildSim(); const afterCut = has();
    S.applied = []; rebuildSim(); const k = useImport(text, false); loadSnap(k); const reimport = S;
    return { before, afterCut, fresh: LIB.foundS !== reimport };
  }, JSON.stringify(j));
  assert.deepEqual(out, { before: true, afterCut: false, fresh: true });
});

test('files a framework loads by place are listed to check, not to delete, even beside an imported helper', async () => {
  const j = mk({ parts: [['web', 0]], files: ['web/main.ts', 'web/routes/helper.ts', 'web/routes/+page.ts', 'web/routes/+layout.ts', 'web/lib/dead.ts', 'web/lib/live.ts'],
    edges: [['web/main.ts', 'web/routes/helper.ts'], ['web/main.ts', 'web/lib/live.ts']], entries: ['web/main.ts'] });
  const { out } = await inMap(j, () => Object.fromEntries(buildRecs().remove.filter((x) => x.files).map((x) => [x.pattern, x.files.map((f) => f.path).sort()])));
  assert.deepEqual(out['Dead code'], ['web/lib/dead.ts']);
  assert.deepEqual(out['Unreferenced folder'], ['web/routes/+layout.ts', 'web/routes/+page.ts']);
});

test('Fold is not proposed when the only link to a part is an HTTP request', async () => {
  const j = mk({ parts: [['app', 0], ['api', 1], ['lib', 1]], files: [['app/main.ts', null, 400], 'api/route.ts', 'lib/x.ts'], edges: [['app/main.ts', 'api/route.ts', 'ipc', 4], ['app/main.ts', 'lib/x.ts', 'import', 2]] });
  const { out } = await inMap(j, () => buildRecs().remove.map((r) => r.title));
  assert.ok(!out.includes('Fold api into app'), out.join(' | '));
  assert.ok(out.includes('Fold lib into app'), out.join(' | '));
});

test('project rules copy out as the part ids and paths architecture.json names', async () => {
  const j = mk({ parts: [['web', 'Top', { group: 'apps' }], ['core', 'Bottom']], files: ['web/src/a.ts', 'web/src/b.ts', 'web/other.ts', 'core/x.ts'], edges: [['web/src/a.ts', 'core/x.ts']],
    externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }], model: { source: 'declared', layers: ['Main', 'Bottom'], groups: [{ id: 'apps', name: 'Apps', layer: 'Main', layers: ['Top'] }] } });
  const { out } = await inMap(j, () => { const dir = byId['apps/web'].children.find((c) => c.dir); prjAdd('apps/web', 'core', '', 'a'); prjAdd(dir.id, 'x-disk', 'fs', 'b'); return JSON.parse(prjJson()).rules.exceptions; });
  assert.deepEqual(out, [{ from: 'web', to: 'core', why: 'a' }, { from: 'web', to: 'disk', kind: 'fs', path: 'web/src/**', why: 'b' }]);
});

test('a rule naming a SvelteKit route-group part matches the part the extractor wrote', async () => {
  const j = mk({ parts: [['routes·app-group', 'Top'], ['lib', 'Bottom']], files: [['src/routes/(app)/+page.ts', 'routes·app-group'], ['src/lib/x.ts', 'lib']], edges: [['src/lib/x.ts', 'src/routes/(app)/+page.ts', 'import', 2]],
    model: { source: 'declared', layers: ['Top', 'Bottom'], rules: { exceptions: [{ from: 'lib', to: 'routes/(app)', why: 'on record' }] } } });
  const { out } = await inMap(j, () => [...view('', null).items.values()].map((i) => i.cat));
  assert.deepEqual(out, ['sanc']);
});

test('Show on map from the Architecture tab works on an import with no desktop part', async () => {
  const j = mk({ parts: [['ui', 0], ['be', 1]], files: ['ui/a.ts', 'be/a.ts'], edges: [['be/a.ts', 'ui/a.ts', 'event', 3], ['ui/a.ts', 'be/a.ts', 'ipc', 3]] });
  const { out, errors } = await inMap(j, () => { state.mode = 'arch'; render(); const b = [...document.querySelectorAll('[data-archjump]')]; b.forEach((x) => { state.mode = 'arch'; render(); document.querySelector(`[data-archjump="${CSS.escape(x.dataset.archjump)}"][data-pid="${CSS.escape(x.dataset.pid)}"]`).click(); }); return { n: b.length, levels: b.map((x) => x.dataset.archjump), path: state.path }; });
  assert.deepEqual(errors, []);
  assert.ok(!out.levels.includes('desktop'), JSON.stringify(out));
});

test('the change overlay keeps a reference\'s kind and the path exception that covers it', async () => {
  const j = mk({ parts: [['fe', 'Top'], ['core', 'Bottom'], ['store', 'Bottom']], files: ['fe/a.ts', 'core/self.ts', 'core/other.ts', 'store/a.ts'], externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }],
    edges: [['core/other.ts', 'x-disk', 'fs', 1], ['core/self.ts', 'x-disk', 'fs', 3], ['store/a.ts', 'x-disk', 'fs', 1]],
    model: { source: 'declared', layers: ['Top', 'Bottom'], rules: { ports: { disk: 'store' }, exceptions: [{ from: 'core', to: 'disk', kind: 'fs', path: 'core/self.ts', why: 'self-update' }] } },
    change: { base: 'main', files: [['core/self.ts'], ['core/other.ts']], deps: [['core/self.ts', 'x-disk', 'fs', 2], ['core/other.ts', 'fe/a.ts', 'ipc', -1]] } });
  const { out } = await inMap(j, () => { state.pr = S.prs[0]; return prFacts(state.pr).list.map((f) => f.kind); });
  assert.deepEqual(out, ['ok']);
});

test('two repositories with one name and branch keep separate imports', async () => {
  const a = mk({ parts: [['a', 0]], files: ['a/x.ts'], repo: { name: 'same', root: 'a'.repeat(40) } }), b = mk({ parts: [['b', 0]], files: ['b/x.ts'], repo: { name: 'same', root: 'b'.repeat(40) } });
  const { out } = await inMap(null, ([x, y]) => [useImport(x, false), useImport(y, false)], [JSON.stringify(a), JSON.stringify(b)]);
  assert.notEqual(out[0], out[1]);
});

test('a shared base is found at the root even when many outside systems sit there too', async () => {
  const users = ['u1', 'u2', 'u3', 'u4', 'u5'], ext = Array.from({ length: 8 }, (_, i) => ({ id: 'x-svc-s' + i, name: 's' + i, ext: 'service' }));
  const j = mk({ parts: users.map((u) => [u, 0]).concat([['base', 1]]), files: users.map((u) => u + '/a.ts').concat(['base/a.ts']), externals: ext,
    edges: users.map((u) => [u + '/a.ts', 'base/a.ts', 'import', 3]).concat(users.map((u, i) => [u + '/a.ts', 'x-svc-s' + i, 'net', 1])) });
  const { out } = await inMap(j, () => patterns(view('', null)).list.map((p) => p.id));
  assert.ok(out.includes('base'), out.join(','));
});

test('a hub that holds a quarter of the code is a god module, not a composition root', async () => {
  const kids = Array.from({ length: 6 }, (_, i) => 'p' + i), sub = Array.from({ length: 7 }, (_, i) => `hub/s${i}/f.ts`);
  const j = mk({ parts: [['hub', 0]].concat(kids.map((k) => [k, 1])), files: sub.map((f) => [f, 'hub', 200]).concat(kids.map((k) => [k + '/a.ts', k, 100])), edges: sub.slice(0, 6).map((f, i) => [f, kids[i] + '/a.ts', 'import', 5]) });
  const { out } = await inMap(j, () => patterns(view('', null)).list.filter((p) => p.id.startsWith('hub:')).map((p) => p.name));
  assert.deepEqual(out, ['Hub (god module)']);
});

test('Doors to the outside is not reported as holding when no product code reaches an outside system', async () => {
  const j = mk({ parts: [['a', 0], ['t', 0, { kind: 'tool' }]], files: ['a/x.ts', 't/x.ts'], externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }], edges: [['t/x.ts', 'x-disk', 'fs', 3], ['t/x.ts', 'a/x.ts', 'import', 1]] });
  const { out } = await inMap(j, () => patterns(view('', null)).list.find((p) => p.id === 'ports') || null);
  assert.equal(out, null);
});

test('the library credits a single core to no pattern, a composition root only to itself, and a ball of mud only to a big tangle', async () => {
  const ring = ['a', 'b', 'c', 'd'], rest = ['e', 'f', 'g', 'h', 'i', 'j'];
  const j = mk({ parts: ring.concat(rest).map((p) => [p, 0]), files: ring.concat(rest).map((p) => p + '/x.ts'), edges: ring.map((p, i) => [p + '/x.ts', ring[(i + 1) % 4] + '/x.ts', 'import', 2]).concat(rest.map((p) => [p + '/x.ts', 'a/x.ts', 'import', 1])) });
  const { out } = await inMap(j, () => ({ mud: (plFound()['big-ball-of-mud'] || []).length, credit: [plCredits('ports-adapters', { id: 'core:x', name: 'Single core' }, view('', null)), plCredits('composition-root', { id: 'hub:x', name: 'Orchestrator' }, view('', null)), plCredits('composition-root', { id: 'hub:x', name: 'Composition root' }, view('', null))] }));
  assert.equal(out.mud, 0);
  assert.deepEqual(out.credit, [false, false, true]);
});

test('a project rule written before the model was renamed still applies', async () => {
  const root = 'c'.repeat(40), j = mk({ parts: [['lo', 1], ['hi', 0]], files: ['lo/a.ts', 'hi/a.ts'], edges: [['hi/a.ts', 'lo/a.ts', 'import', 5], ['lo/a.ts', 'hi/a.ts', 'import', 1]], repo: { name: 'renamed', root } });
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    const out = await page.evaluate(([text, root]) => { localStorage.setItem('er-rules:old@' + root, JSON.stringify([{ id: 'r1', from: 'lo', to: 'hi', fromName: 'lo', toName: 'hi', kind: '', why: 'kept', by: 'you', at: '2026-01-01' }])); const k = useImport(text, false); loadSnap(k); return { rules: prjRules().length, cat: view('', null).items.get('lo>hi').cat, old: localStorage.getItem('er-rules:old@' + root) }; }, [JSON.stringify(j), root]);
    assert.deepEqual(out, { rules: 1, cat: 'sanc', old: null });
  } finally { await page.close(); }
});

test('stale-exception advice names the model entry and its path, not internal ids', async () => {
  const j = mk({ parts: [['fe', 'Top', { group: 'apps' }], ['core', 'Bottom']], files: ['fe/a.ts', 'core/a.ts'], edges: [['fe/a.ts', 'core/a.ts']], externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }],
    model: { source: 'declared', layers: ['Main', 'Bottom'], groups: [{ id: 'apps', name: 'Apps', layer: 'Main', layers: ['Top'] }], rules: { exceptions: [{ from: 'fe', to: 'disk', kind: 'fs', path: 'fe/update.rs', why: 'x' }] } } });
  const { out } = await inMap(j, () => S.rot.map((r) => r.title));
  assert.deepEqual(out, ['Remove the exception fe → disk (fs) for fe/update.rs']);
});

test('the network-client what-if leaves SDK calls to a named service alone', async () => {
  const j = mk({ parts: [['a', 0, { group: 'g' }], ['b', 0, { group: 'g' }], ['c', 0, { group: 'g' }]], files: ['a/x.ts', 'b/x.ts', 'c/x.ts'], externals: [{ id: 'x-net', name: 'network', ext: 'network' }, { id: 'x-svc-stripe', name: 'Stripe', ext: 'service' }],
    edges: [['a/x.ts', 'x-net', 'net', 6], ['b/x.ts', 'x-net', 'net', 6], ['c/x.ts', 'x-svc-stripe', 'net', 6]], model: { source: 'declared', layers: ['Main'], groups: [{ id: 'g', name: 'G', layer: 'Main', layers: ['Parts'] }] } });
  const { out } = await inMap(j, () => { S.applied.push({ level: 'g', type: 'port', kd: 'net', id: 'g|port|net' }); rebuildSim(); return S.edges.filter((e) => e.b === 'x-svc-stripe').map((e) => e.a); });
  assert.deepEqual(out, ['g/c']);
});

test('every god-module hub gets its own split proposal', async () => {
  const mkHub = (h, off) => Array.from({ length: 5 }, (_, i) => [`${h}/s${i}.ts`, `p${off + i}/a.ts`]);
  const leaves = Array.from({ length: 10 }, (_, i) => 'p' + i), files = [[`h1/a.ts`, 'h1', 1000], [`h2/a.ts`, 'h2', 1000]].concat(leaves.map((l) => [l + '/a.ts', l, 10]));
  const edges = leaves.map((l) => ['h1/a.ts', l + '/a.ts', 'import', 3]).concat(leaves.map((l) => ['h2/a.ts', l + '/a.ts', 'import', 3]));
  const j = mk({ parts: [['h1', 0], ['h2', 0]].concat(leaves.map((l) => [l, 1])), files, edges });
  const { out } = await inMap(j, () => proposals().filter((p) => p.nosim).map((p) => p.title).sort());
  assert.deepEqual(out, ['Split h1 in two', 'Split h2 in two']);
});

test('tangle detection and inferred layering handle a 20,000-file import chain without overflowing the stack', async () => {
  const n = 20000, files = Array.from({ length: n }, (_, i) => [`big/f${i}.ts`, 'big', 1]), edges = Array.from({ length: n - 1 }, (_, i) => [`big/f${i}.ts`, `big/f${i + 1}.ts`]).concat([[`big/f${n - 1}.ts`, 'big/f0.ts']]);
  const { out, errors } = await inMap(mk({ parts: [['big', 0]], files, edges }), () => ({ layers: byId.big.layers.length, tangles: view('big', null).tangles.map((t) => t.nodes.length) }));
  assert.deepEqual(errors, []);
  assert.deepEqual(out.tangles, [20000]);
});

test('switching to the Drawing view lays it out once', async () => {
  const page = await browser.newPage();
  try {
    await page.addInitScript(`window.ELK = class { layout(g) { window.__n = (window.__n || 0) + 1; return Promise.resolve(Object.assign({}, g, { children: g.children.map((c, i) => Object.assign({}, c, { x: i * 200, y: 0 })), edges: [], width: 800, height: 200 })); } };`);
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    const j = mk({ parts: [['a', 0], ['b', 1]], files: ['a/x.ts', 'b/x.ts'], edges: [['a/x.ts', 'b/x.ts']] });
    const n = await page.evaluate(async (text) => { const k = useImport(text, false); state.view = 'map'; state.mode = 'map'; loadSnap(k); await new Promise((r) => setTimeout(r, 200)); let draws = 0; const real = window.renderDrawing; window.renderDrawing = function () { draws++; return real.apply(this, arguments); }; window.__n = 0; document.querySelector('[data-view="drw"]').click(); await new Promise((r) => setTimeout(r, 500)); return [draws, window.__n]; }, JSON.stringify(j));
    assert.deepEqual(n, [1, 1]);
  } finally { await page.close(); }
});

async function reopened(seed, probe, { failPut = false } = {}) {
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.route(/^https?:/, (r) => r.abort());
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    await page.evaluate(async ([imports, ls]) => {
      localStorage.clear();
      const db = await new Promise((res, rej) => { const r = indexedDB.open('er-map', 1); r.onupgradeneeded = () => r.result.createObjectStore('imports'); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      await new Promise((res) => { const t = db.transaction('imports', 'readwrite'), st = t.objectStore('imports'); st.clear(); for (const [k, v] of imports) st.put(v, k); t.oncomplete = res; });
      db.close(); for (const [k, v] of Object.entries(ls)) localStorage.setItem(k, v);
    }, seed);
    if (failPut) await page.addInitScript('IDBObjectStore.prototype.put = function () { throw new DOMException("full", "QuotaExceededError"); };');
    await page.reload();
    await page.waitForTimeout(500);
    return await page.evaluate(probe);
  } finally { await page.close(); }
}
const repoRule = (why) => JSON.stringify([{ id: 'r1', from: 'lo', to: 'hi', fromName: 'lo', toName: 'hi', kind: '', why, by: 'you', at: '2026-01-01' }]);
const named = (name, root) => JSON.stringify(mk({ parts: [['lo', 1], ['hi', 0]], files: ['lo/a.ts', 'hi/a.ts'], edges: [['lo/a.ts', 'hi/a.ts', 'import', 1]], repo: { name, root } }));

test('a second repo with the same root does not take the rules of one still remembered', async () => {
  const root = 'd'.repeat(40);
  const out = await reopened([[['imp:fix2@main', named('fix2', root)], ['imp:fix@main', named('fix', root)]], { 'er-map-snap': 'imp:fix2@main', ['er-rules:fix@' + root]: repoRule('fix rule') }],
    () => { const k = state.snap, mine = prjRules().length; return { snap: k, mine, kept: Object.keys(localStorage).filter((x) => x.startsWith('er-rules:')).sort() }; });
  assert.equal(out.mine, 0);
  assert.deepEqual(out.kept, ['er-rules:fix@' + 'd'.repeat(40)]);
});

const branched = (name, branch, root) => JSON.stringify(mk({ parts: [['lo', 1], ['hi', 0]], files: ['lo/a.ts', 'hi/a.ts'], edges: [['lo/a.ts', 'hi/a.ts', 'import', 1]], repo: { name, branch, root } }));

test('a remembered import on a branch with @ in its name still guards its rules', async () => {
  const root = 'd'.repeat(40);
  const out = await reopened([[['imp:fix2@main', named('fix2', root)], ['imp:fix@feat@x', branched('fix', 'feat@x', root)]], { 'er-map-snap': 'imp:fix2@main', ['er-rules:fix@' + root]: repoRule('fix rule') }],
    () => ({ mine: prjRules().length, kept: Object.keys(localStorage).filter((x) => x.startsWith('er-rules:')).sort() }));
  assert.equal(out.mine, 0);
  assert.deepEqual(out.kept, ['er-rules:fix@' + 'd'.repeat(40)]);
});

test('an old import key whose name holds @ or a valid %XX still guards its rules before it loads', async () => {
  const root = 'd'.repeat(40);
  for (const name of ['a@b', 'a%20b']) {
    const out = await reopened([[['imp:fix2@main', named('fix2', root)], [`imp:${name}@main`, named(name, root)]], { 'er-map-snap': 'imp:fix2@main', ['er-rules:' + name + '@' + root]: repoRule('their rule') }],
      () => ({ mine: prjRules().length, kept: Object.keys(localStorage).filter((x) => x.startsWith('er-rules:')).sort() }));
    assert.equal(out.mine, 0, name);
    assert.deepEqual(out.kept, ['er-rules:' + name + '@' + root]);
  }
});

test('an old import does not overwrite the one already stored under its new key', async () => {
  const root = 'e'.repeat(40), next = 'imp:two@main#' + root.slice(0, 12);
  const kept = branched('two', 'main', root), old = JSON.stringify({ ...JSON.parse(kept), files: [...JSON.parse(kept).files] });
  const out = await reopened([[[next, kept], ['imp:two@main', old + ' ']], { 'er-map-snap': 'imp:two@main' }],
    async () => { await new Promise((r) => setTimeout(r, 300)); const db = await new Promise((res) => { const r = indexedDB.open('er-map', 1); r.onsuccess = () => res(r.result); }); return await new Promise((res) => { const st = db.transaction('imports').objectStore('imports'), ks = st.getAllKeys(), vs = st.getAll(); vs.onsuccess = () => res({ snap: state.snap, sizes: Object.fromEntries(ks.result.map((k, i) => [k, vs.result[i].length])) }); }); });
  assert.equal(out.snap, next);
  assert.deepEqual(out.sizes, { [next]: kept.length, 'imp:two@main': kept.length + 1 });
});

test('an import key reads back the repo name when the name or the branch holds @', async () => {
  const { out } = await inMap(null, () => [['@scope/app', 'feat@x'], ['a@b', 'main'], ['plain', 'rel@1@2']].map(([name, branch]) => impName(importKey({ name, branch, root: 'c'.repeat(40) }))));
  assert.deepEqual(out, ['@scope/app', 'a@b', 'plain']);
});

test('deleting an import forgets its repo name once no other remembered import carries it', async () => {
  const { out } = await inMap(null, ([a, b, c]) => { const ka = useImport(a, false), kb = useImport(b, false), kc = useImport(c, false), seen = [];
    deleteImport(ka); seen.push(IMP_NAMES.has('fix')); deleteImport(kb); seen.push(IMP_NAMES.has('fix'), IMP_NAMES.has('other')); return seen; },
  [branched('fix', 'main'), branched('fix', 'dev'), branched('other', 'main')]);
  assert.deepEqual(out, [true, false, true]);
});

test('moving stores to a new import key keeps the old data when the new key already holds something else', async () => {
  const { out } = await inMap(null, () => { localStorage.setItem('er-design:old', 'A'); localStorage.setItem('er-design:new', 'B'); localStorage.setItem('er-chat:old', 'C'); moveSnapStores('old', 'new'); return ['er-design:old', 'er-design:new', 'er-chat:old', 'er-chat:new'].map((k) => localStorage.getItem(k)); });
  assert.deepEqual(out, ['A', 'B', null, 'C']);
});

test('a remembered import is not deleted when writing it under its new key fails', async () => {
  const out = await reopened([[['imp:keep@main', named('keep', 'e'.repeat(40))]], { 'er-map-snap': 'imp:keep@main' }],
    async () => { await new Promise((r) => setTimeout(r, 300)); const db = await new Promise((res) => { const r = indexedDB.open('er-map', 1); r.onsuccess = () => res(r.result); }); return await new Promise((res) => { const q = db.transaction('imports').objectStore('imports').getAllKeys(); q.onsuccess = () => res(q.result); }); }, { failPut: true });
  assert.deepEqual(out, ['imp:keep@main']);
});

test('the change overlay says a reference shrinks when it loses references', async () => {
  const j = mk({ parts: [['top', 'Top'], ['low', 'Bottom']], files: ['top/a.ts', 'top/b.ts', 'low/a.ts', 'low/b.ts'], edges: [['top/a.ts', 'low/a.ts', 'import', 6], ['top/b.ts', 'low/b.ts', 'import', 0]],
    model: { source: 'declared', layers: ['Top', 'Bottom'] }, change: { base: 'main', files: [['top/a.ts'], ['top/b.ts']], deps: [['top/a.ts', 'low/a.ts', 'import', 1], ['top/b.ts', 'low/b.ts', 'import', -3]] } });
  const { out } = await inMap(j, () => { state.pr = S.prs[0]; return prFacts(state.pr).list.map((f) => f.text.replace(/<[^>]+>/g, '')); });
  assert.ok(out.some((t) => / shrinks 8 → 6 /.test(t)), out.join(' | '));
});
