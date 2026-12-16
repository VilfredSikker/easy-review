// er Map: declared rules that should keep legitimate references out of the findings.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
// Shares the page driver with er-map.test.mjs; the import here is a small hand-made one.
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
async function inMap(json, probe) {
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    await page.evaluate((text) => { const k = useImport(text, false); state.mode = 'map'; loadSnap(k); state.path = ''; }, JSON.stringify(json));
    return await page.evaluate(probe);
  } finally { await page.close(); }
}

// fe (front end) uses svc and the wire types in core; lint is a tool part; store is the disk port.
function arch({ other = false, many = false, mixed = false, fan = false, noAllowed = false, request = false } = {}) {
  const files = (fan ? ['svc2/src/lib.rs', 'cache/src/lib.rs', 'queue/src/lib.rs'] : []).concat(['fe/src/main.rs', 'fe/src/update.rs', 'fe/src/other.rs', 'svc/src/lib.rs', 'core/src/lib.rs', 'lint/src/main.rs', 'store/src/lib.rs']);
  const part = (f) => f.split('/')[0], F = (f) => files.indexOf(f);
  const edges = [
    [F('fe/src/main.rs'), F('svc/src/lib.rs'), 'import', 0, 20, [['svc::run', 20]], [1], 0],
    [F('fe/src/main.rs'), F('core/src/lib.rs'), 'import', 0, 10, [['core::Wire', 10]], [2], 0],
    [F('svc/src/lib.rs'), F('store/src/lib.rs'), 'import', 0, 5, [['store::put', 5]], [3], 0],
    [F('svc/src/lib.rs'), F('core/src/lib.rs'), 'import', 0, 5, [['core::Wire', 5]], [4], 0],
    [F('store/src/lib.rs'), 'x-disk', 'fs', 0, 3, [['file write', 3]], [5], 0],
    [F('fe/src/update.rs'), 'x-disk', 'fs', 0, 2, [['file write', 2]], [6], 0],
    [F('lint/src/main.rs'), 'x-disk', 'fs', 0, 4, [['file write', 4]], [7], 0],
  ];
  if (other) edges.push([F('fe/src/other.rs'), 'x-disk', 'fs', 0, 1, [['file write', 1]], [8], 0]);
  // svc reaches five parts (a hub, as er-service is), and both services use store and cache
  if (fan) for (const [s, t] of [['svc', 'store'], ['svc', 'cache'], ['svc', 'queue'], ['svc', 'svc2'], ['svc2', 'store'], ['svc2', 'cache']]) edges.push([F(s + '/src/lib.rs'), F(t + '/src/lib.rs'), 'import', 0, 2, [['x', 2]], [12], 0]);
  if (request) edges.push([F('core/src/lib.rs'), F('store/src/lib.rs'), 'ipc', 0, 3, [['fetch /store', 3]], [13], 0]);
  if (mixed) { edges.push([F('fe/src/main.rs'), 'x-proc-other', 'spawn', 0, 1, [['Command::new("tar")', 1]], [10], 0]); edges.push([F('svc/src/lib.rs'), 'x-proc-other', 'spawn', 0, 1, [['Command::new(…)', 1]], [11], 0]); }
  if (many) for (let k = 0; k < 10; k++) { files.push('fe/src/w' + k + '.rs'); edges.push([files.length - 1, 'x-disk', 'fs', 0, 1, [['file write', 1]], [9], 0]); }
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'rules', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'declared', file: 'architecture.json', layers: ['Front ends', 'Service', 'Adapters', 'Core'], decisions: [], flows: [], groups: [],
      rules: { allowed: noAllowed ? {} : { fe: ['svc', 'core'] }, ports: { disk: 'store' }, exceptions: [{ from: 'fe', to: 'disk', kind: 'fs', path: 'fe/src/update.rs', why: 'ADR 0073: the self-update replaces its own binary.' }] } },
    parts: [['fe', 'Front ends'], ['lint', 'Front ends', 'tool'], ['svc', 'Service'], ['store', 'Adapters'], ['core', 'Core']].concat(fan ? [['svc2', 'Service'], ['cache', 'Adapters'], ['queue', 'Adapters']] : []).map(([id, layer, kind]) => ({ id, name: id, layer, group: '', inferredLayer: 0, description: '', kind: kind || '', paths: [id + '/**'] })),
    inferredLayers: ['All parts'], files: files.map((f) => [f, part(f), 10, 0, '', 'rust']),
    externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }].concat(mixed ? [{ id: 'x-proc-other', name: 'other processes', ext: 'subprocess', note: 'Folded: tar, sleep' }] : []), edges, writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('references a declared allowed list permits do not count as reaching past the service', async () => {
  const ev = await inMap(arch(), () => patterns(view('', null)).list.find((x) => x.id === 'service'));
  assert.equal(ev.st, 'holds');
  assert.match(ev.ev, /^100% of what the front ends ask for goes through svc/);
});

test('a tool part is not a door to an outside system', async () => {
  const r = await inMap(arch({ other: true }), () => ({ ports: patterns(view('', null)).list.find((x) => x.id === 'ports').ev, doors: bCheck(bFromMap('')).doors.map((d) => [d.id, d.from.slice().sort()]) }));
  assert.match(r.ports, /files on disk from 2 parts/);
  assert.deepEqual(r.doors, [['p:x-disk', ['p:fe', 'p:store']]]);
});

test('an exception with a path, naming the outside system as rules.ports does, covers only references from the files it names', async () => {
  const only = await inMap(arch(), () => { const it = view('', null).items.get('fe>x-disk'); return { cat: it.cat, reason: it.cls.reason }; });
  assert.deepEqual(only, { cat: 'sanc', reason: 'ADR 0073: the self-update replaces its own binary.' });
  const both = await inMap(arch({ other: true }), () => { const it = view('', null).items.get('fe>x-disk'); return { cat: it.cat, leaves: it.leaves.map((l) => [l.w, !!l.sanc]).sort() }; });
  assert.deepEqual(both, { cat: 'bend', leaves: [[1, false], [2, true]] });
});

test('the advice to send calls through their port gives the ports evidence as its reason', async () => {
  const r = await inMap(arch({ other: true }), () => buildRecs().intro.filter((x) => x.title.startsWith('Send outside calls through their port')).map((x) => x.why));
  assert.equal(r.length, 1);
  assert.match(r[0], /files on disk from 2 parts/);
  assert.doesNotMatch(r[0], /front ends ask for/);
});

test('counts say they are production references, and how many files they sit in', async () => {
  const r = await inMap(arch({ many: true }), () => { const s = buildPlan().phases.flatMap((p) => p.steps).find((x) => /fe → files on disk/.test(x.title)); return { md: issueMd(s), box: evidenceBox(view('', null).items.get('fe>x-disk')), layers: patterns(view('', null)).list.find((x) => x.id === 'layers').ev, chat: tEvidence({ from: 'fe', to: 'x-disk' }) }; });
  assert.match(r.md, /12 production references in 11 files/);
  assert.match(r.md, /…and 3 more files/);
  assert.match(r.box, /Where exactly <b>12 production references<\/b>/);
  assert.match(r.layers, /production references point down/);
  assert.deepEqual([r.chat.references, r.chat.filesInAll], [12, 11]);
  assert.match(r.chat.unit, /^production references/);
});

test('a door an exception fully allows is on record, so it is not an extra door', async () => {
  const r = await inMap(arch(), () => ({ ports: patterns(view('', null)).list.find((x) => x.id === 'ports').ev, doors: bCheck(bFromMap('')).doors.length, fits: bFits(dsApply(bFromMap(''), dsDoc().levels[''])).map((f) => f.id) }));
  assert.match(r.ports, /One door each: files on disk via store/);
  assert.equal(r.doors, 0);
  assert.deepEqual(r.fits.filter((id) => /x-disk/.test(id)), []);
});

test('a bucket of unrelated programs is not one outside system with doors', async () => {
  const r = await inMap(arch({ mixed: true }), () => ({ ports: patterns(view('', null)).list.find((x) => x.id === 'ports').ev, doors: bCheck(bFromMap('')).doors.map((d) => d.id) }));
  assert.doesNotMatch(r.ports, /other processes/);
  assert.ok(!r.doors.includes('p:x-proc-other'));
});

test('callers that use lower parts the way the declared layers allow are not offered a front door', async () => {
  const fits = await inMap(arch({ fan: true }), () => bFits(dsApply(bFromMap(''), dsDoc().levels[''])).map((f) => f.id));
  assert.deepEqual(fits.filter((id) => id.startsWith('fa:')), []);
});

test('a front end that reaches an outside system past its declared port goes around the service', async () => {
  const ev = await inMap(arch({ other: true }), () => patterns(view('', null)).list.find((x) => x.id === 'service').ev);
  assert.match(ev, /The other 1 reference reaches past it\./);
});

test('with declared layers and no allowed list, a front end using foundation code does not go around the service', async () => {
  const ev = await inMap(arch({ noAllowed: true }), () => patterns(view('', null)).list.find((x) => x.id === 'service'));
  assert.equal(ev.st, 'holds');
  assert.match(ev.ev, /^100% of what the front ends ask for goes through svc/);
});

// a subsystem (group) of three parts that each call a hosted service through its SDK
function sdkArch() {
  const files = ['app/src/main.ts', 'srv/a/index.ts', 'srv/b/index.ts', 'srv/c/index.ts'], F = (f) => files.indexOf(f);
  const edges = [[F('app/src/main.ts'), F('srv/a/index.ts'), 'import', 0, 5, [['a', 5]], [1], 0]];
  for (const f of files.slice(1)) edges.push([F(f), 'x-svc-db', 'net', 0, 5, [['db.from', 5]], [2], 0]);
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'sdk', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'declared', file: 'architecture.json', layers: ['App', 'Server'], decisions: [], flows: [], rules: {},
      groups: [{ id: 'srv', name: 'srv', layer: 'Server', group: '', layers: ['Top', 'Bottom'], description: '' }] },
    parts: [['app', 'App', ''], ['a', 'Top', 'srv'], ['b', 'Top', 'srv'], ['c', 'Bottom', 'srv']].map(([id, layer, group]) => ({ id, name: id, layer, group, inferredLayer: 0, description: '', kind: '', paths: [] })),
    inferredLayers: ['All parts'], files: files.map((f) => [f, f.startsWith('app') ? 'app' : f.split('/')[1], 10, 0, '', 'js']),
    externals: [{ id: 'x-svc-db', name: 'db', ext: 'service' }], edges, writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}
test('calls to a hosted service through its SDK are not raw network access', async () => {
  const ids = await inMap(sdkArch(), () => patterns(view('srv', null)).list.map((x) => x.id));
  assert.ok(!ids.includes('bridge:net'), ids.join(', '));
});

test('a request to a server in a higher layer is not a reference pointing up', async () => {
  const it = await inMap(arch({ request: true }), () => { const i = view('', null).items.get('core>store'); return { cat: i.cat, short: i.cls.short, up: bCheck(bFromMap('')).up.map((e) => e.id), fits: bFits(dsApply(bFromMap(''), dsDoc().levels[''])).map((f) => f.id) }; });
  assert.deepEqual([it.cat, it.short], ['follow', 'A request, not an import']);
  assert.deepEqual(it.up, []);
  assert.deepEqual(it.fits.filter((id) => id.includes('p:core>')), []);
});

// an inferred model: two callers each use three foundation modules, and the first caller reaches five parts (a hub)
function baseArch() {
  const ps = ['app', 'jobs', 'utils', 'types', 'consts', 'mail'], files = ps.map((p) => p + '/index.ts'), F = (p) => ps.indexOf(p);
  const edges = [];
  for (const [a, b] of [['app', 'utils'], ['app', 'types'], ['app', 'consts'], ['app', 'jobs'], ['app', 'mail'], ['jobs', 'utils'], ['jobs', 'types'], ['jobs', 'consts'], ['mail', 'utils']]) edges.push([F(a), F(b), 'import', 0, 3, [['x', 3]], [1], 0]);
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'base', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ps.map((p) => ({ id: p, name: p, layer: null, group: '', inferredLayer: { app: 0, jobs: 1, mail: 1, utils: 2, types: 2, consts: 2 }[p], description: '', kind: '', paths: [] })),
    inferredLayers: ['Entry points', 'Layer 2', 'Foundation'], files: files.map((f, k) => [f, ps[k], 10, 0, '', 'js']),
    externals: [], edges, writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}
test('parts most of the system uses (the shared base) are not offered a front door', async () => {
  const fits = await inMap(baseArch(), () => bFits(dsApply(bFromMap(''), dsDoc().levels[''])).map((f) => f.id));
  assert.deepEqual(fits.filter((id) => id.startsWith('fa:')), []);
});

test('the page opens with no built-in snapshots and offers an import', async () => {
  const page = await browser.newPage(), errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  try {
    await page.route('**/data.js', (r) => r.fulfill({ status: 404, body: '' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    await page.waitForFunction(() => !document.getElementById('impDlg').hidden, null, { timeout: 5000 });
    assert.deepEqual(errors, []);
    const name = await page.evaluate((text) => { const k = useImport(text, false); loadSnap(k); return S.repo.name; }, JSON.stringify(arch()));
    assert.equal(name, 'rules');
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

// A server group (services over server modules and billing) that the front end enters in three places, as the declared
// layers allow, and whose parts reference each other both ways. With inferred layers the same shape has a leftover
// "srv (other)" bucket, plus two ordinary folders a and b that are entangled.
function split(declared) {
  const ids = declared ? ['fe', 'svc', 'mods', 'bill', 'base'] : ['fe', 'srv·svc', 'srv·other', 'a', 'b', 'base'];
  const files = ids.map((id) => id.replace(/·/g, '/') + '/index.ts'), F = (id) => ids.indexOf(id);
  const pairs = declared
    ? [['fe', 'svc', 20], ['fe', 'mods', 10], ['fe', 'bill', 6], ['svc', 'mods', 20], ['mods', 'svc', 8], ['svc', 'bill', 5], ['bill', 'mods', 6], ['mods', 'bill', 5], ['svc', 'base', 3], ['mods', 'base', 3], ['fe', 'base', 3]]
    : [['fe', 'srv·svc', 20], ['srv·svc', 'srv·other', 20], ['srv·other', 'srv·svc', 8], ['fe', 'a', 10], ['a', 'b', 20], ['b', 'a', 8], ['a', 'base', 3], ['srv·svc', 'base', 3]];
  const edges = pairs.map(([s, t, w], k) => [F(s), F(t), 'import', 0, w, [['x', w]], [k + 1], 0]);
  const layerOf = { fe: 'Front ends', svc: 'Services', mods: 'Server modules', bill: 'Server modules', base: 'Foundation' };
  const names = { 'srv·svc': 'srv/services', 'srv·other': 'srv (other)' };
  const inf = { fe: 0, 'srv·svc': 1, a: 1, 'srv·other': 2, b: 2, base: 3 };
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'split', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: declared
      ? { source: 'declared', file: 'architecture.json', layers: ['Front ends', 'Server', 'Foundation'], decisions: [], flows: [], rules: {},
        groups: [{ id: 'server', name: 'server', layer: 'Server', layers: ['Services', 'Server modules'] }] }
      : { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ids.map((id) => ({ id, name: names[id] || id, layer: declared ? layerOf[id] : null, group: declared && ['svc', 'mods', 'bill'].includes(id) ? 'server' : '', inferredLayer: inf[id] ?? 0, description: '', kind: '', paths: [id.replace(/·/g, '/') + '/**'] })),
    inferredLayers: ['Entry points', 'Layer 2', 'Layer 3', 'Foundation'], files: files.map((f, k) => [f, ids[k], 400, 0, '', 'js']),
    externals: [], edges, writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}
const recTitles = () => buildRecs().remove.concat(buildRecs().intro).map((r) => r.title);

test('outside code entering a declared group the way its layers allow is not a missing front door', async () => {
  const r = await inMap(split(true), () => { const v = view('server', null); return { door: patterns(v).list.filter((p) => p.id === 'door').map((p) => p.name + ' ' + p.st), recs: buildRecs().intro.map((x) => x.title) }; });
  assert.deepEqual(r.door, []);
  assert.ok(!r.recs.some((t) => /front door/.test(t)), r.recs.join(' | '));
});

test('parts the model declares apart are not offered a merge', async () => {
  const titles = await inMap(split(true), recTitles);
  assert.ok(!titles.some((t) => t.startsWith('Merge ')), titles.join(' | '));
});

test('a leftover (other) bucket is not offered a merge; two entangled folders still are', async () => {
  const titles = await inMap(split(false), recTitles);
  assert.ok(!titles.some((t) => /^Merge .*\(other\)|^Merge srv\/services/.test(t)), titles.join(' | '));
  assert.ok(titles.some((t) => /^Merge (a into b|b into a)$/.test(t)), titles.join(' | '));
});

// Inferred layers: a and b reference each other heavily, but they sit in a loop with c; d and the "(small folders)"
// bucket form a heavy two-way pair of their own.
function loop3() {
  const ids = ['fe', 'a', 'b', 'c', 'd', 'small·folders'], names = { 'small·folders': '(small folders)' };
  const files = ids.map((id) => id.replace(/·/g, '-') + '/index.ts'), F = (id) => ids.indexOf(id);
  const pairs = [['fe', 'a', 10], ['a', 'b', 20], ['b', 'a', 8], ['b', 'c', 5], ['c', 'a', 5], ['fe', 'd', 5], ['d', 'small·folders', 20], ['small·folders', 'd', 8]];
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'loop3', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ids.map((id, k) => ({ id, name: names[id] || id, layer: null, group: '', inferredLayer: k === 0 ? 0 : 1, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: ['Entry points', 'Layer 2'], files: files.map((f, k) => [f, ids[k], 400, 0, '', 'js']),
    externals: [], edges: pairs.map(([s, t, w], k) => [F(s), F(t), 'import', 0, w, [['x', w]], [k + 1], 0]), writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('two parts inside a larger loop, or a pair with a "(small folders)" bucket, are not offered a merge', async () => {
  const titles = await inMap(loop3(), recTitles);
  assert.ok(!titles.some((t) => t.startsWith('Merge ')), titles.join(' | '));
});

// A seed script (tooling) imports scenarios.ts; a test imports helpers.ts; nothing imports orphan.ts.
function seeded() {
  const files = [['app/widget.ts', 'app', 12, 0, '', 'js'], ['app/widget.stories.ts', 'app', 8, 8, 'dev', 'js'], ['app/main.ts', 'app', 10, 0, '', 'js'], ['seed/index.ts', 'seed', 10, 10, 'tooling', 'js'], ['seed/scenarios.ts', 'seed', 50, 0, '', 'js'], ['app/helpers.ts', 'app', 20, 0, '', 'js'], ['app/helpers.test.ts', 'app', 15, 15, 'test', 'js'], ['app/orphan.ts', 'app', 5, 0, '', 'js']];
  const F = (rel) => files.findIndex((f) => f[0] === rel);
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'seeded', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: [['app', 0], ['seed', 0]].map(([id, l]) => ({ id, name: id, layer: null, group: '', inferredLayer: l, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: ['All parts'], files,
    externals: [], edges: [[F('seed/index.ts'), F('seed/scenarios.ts'), 'import', 1, 1, [['run', 1]], [1], 0], [F('app/helpers.test.ts'), F('app/helpers.ts'), 'import', 1, 1, [['h', 1]], [1], 0], [F('app/widget.stories.ts'), F('app/widget.ts'), 'import', 1, 1, [['w', 1]], [1], 0]],
    writers: [], tables: [], entries: [F('app/main.ts'), F('seed/index.ts')], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('a file only a seed or codegen script imports is neither unused nor test-only; one only a story imports is test-only', async () => {
  const r = await inMap(seeded(), () => Object.fromEntries(buildRecs().remove.filter((x) => x.files).map((x) => [x.pattern, x.files.map((f) => f.path)])));
  assert.deepEqual(r['Test-only code'].sort(), ['app/helpers.ts', 'app/widget.ts']); // a story keeps a file alive as a test does
  assert.deepEqual(r['Dead code'], ['app/orphan.ts']);
});

// worker calls two small parts nothing else uses; lambda ships on its own (unit), helpers does not.
function lazy() {
  const ids = ['worker', 'lambda', 'helpers'], files = [['worker/main.py', 'worker', 2000, 0, '', 'python'], ['lambda/main.py', 'lambda', 100, 0, '', 'python'], ['helpers/util.py', 'helpers', 100, 0, '', 'python']];
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'lazy', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ids.map((id, k) => Object.assign({ id, name: id, layer: null, group: '', inferredLayer: k ? 1 : 0, description: '', kind: '', paths: [id + '/**'] }, id === 'lambda' ? { unit: true } : {})),
    inferredLayers: ['Entry points', 'Layer 2'], files,
    externals: [], edges: [[0, 1, 'import', 0, 3, [['handle', 3]], [1], 0], [0, 2, 'import', 0, 3, [['util', 3]], [2], 0]],
    writers: [], tables: [], entries: [0], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('a part that ships on its own is not offered a fold into its only caller; a plain folder still is', async () => {
  const titles = await inMap(lazy(), recTitles);
  assert.ok(!titles.includes('Fold lambda into worker'), titles.join(' | '));
  assert.ok(titles.includes('Fold helpers into worker'), titles.join(' | '));
});

// a/main.ts is an entry and a/dead.ts sits beside it; nothing imports anything in plugins/.
function folders() {
  const files = [['a/main.ts', 'a', 10, 0, '', 'js'], ['a/dead.ts', 'a', 5, 0, '', 'js'], ['plugins/x.ts', 'plugins', 5, 0, '', 'js'], ['plugins/y.ts', 'plugins', 5, 0, '', 'js']];
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'folders', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ['a', 'plugins'].map((id) => ({ id, name: id, layer: null, group: '', inferredLayer: 0, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: ['All parts'], files, externals: [], edges: [], writers: [], tables: [], entries: [0], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('an unused file beside live ones is dead; files in a folder where nothing is used are listed apart, to check', async () => {
  const r = await inMap(folders(), () => Object.fromEntries(buildRecs().remove.filter((x) => x.files).map((x) => [x.pattern, x.files.map((f) => f.path)])));
  assert.deepEqual(r['Dead code'], ['a/dead.ts']);
  assert.deepEqual(r['Unreferenced folder'].sort(), ['plugins/x.ts', 'plugins/y.ts']);
});

// pages import ui; ui fetches the app's own /api route, which sits in pages
function fetchBack() {
  const files = [['pages/+page.svelte', 'pages', 20, 0, '', 'js'], ['pages/api/x/+server.ts', 'pages', 10, 0, '', 'js'], ['ui/Widget.svelte', 'ui', 30, 0, '', 'js']];
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'fetchback', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'declared', file: 'architecture.json', layers: ['Front ends', 'UI'], decisions: [], flows: [], groups: [], rules: {} },
    parts: [['pages', 'Front ends'], ['ui', 'UI']].map(([id, layer]) => ({ id, name: id, layer, group: '', inferredLayer: 0, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: ['All parts'], files, externals: [],
    edges: [[0, 2, 'import', 0, 5, [['Widget', 5]], [1], 0], [2, 1, 'ipc', 0, 2, [['fetch /api/x', 2]], [9], 0]],
    writers: [], tables: [], entries: [0, 1], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('a component fetching its own app\'s API route does not close a loop with the page that imports it', async () => {
  const r = await inMap(fetchBack(), () => { const v = view('', null); return { tangles: v.tangles.length, pats: patterns(v).list.filter((p) => /loop|Tangle/i.test(p.name)).map((p) => p.name + ' ' + p.st) }; });
  assert.equal(r.tangles, 0);
  assert.ok(!r.pats.some((p) => /against/.test(p)), r.pats.join(' | '));
});

// lib-api calls the app's own routes-api (requests); routes-api imports lib-api's helpers
function reqPair() {
  const files = [['lib-api/client.ts', 'lib-api', 300, 0, '', 'js'], ['routes-api/x/+server.ts', 'routes-api', 300, 0, '', 'js'], ['app/main.ts', 'app', 50, 0, '', 'js']];
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'reqpair', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', file: null, layers: null, rules: {}, decisions: [], flows: [], groups: [] },
    parts: ['app', 'lib-api', 'routes-api'].map((id, k) => ({ id, name: id, layer: null, group: '', inferredLayer: k ? 1 : 0, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: ['Entry points', 'Layer 2'], files, externals: [],
    edges: [[2, 0, 'import', 0, 5, [['c', 5]], [1], 0], [0, 1, 'ipc', 0, 10, [['fetch /x', 10]], [2], 0], [1, 0, 'import', 0, 10, [['helper', 10]], [1], 0]],
    writers: [], tables: [], entries: [2, 1], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('a client and the API routes it calls are not offered a merge when only requests go one way', async () => {
  const titles = await inMap(reqPair(), recTitles);
  assert.ok(!titles.some((t) => t.startsWith('Merge ')), titles.join(' | '));
});

test('dropping an architecture.json or another JSON file says which file to import', async () => {
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    const tryImport = (text) => page.evaluate((t) => { try { useImport(t, false); return 'imported'; } catch (e) { return e.message; } }, text);
    const commented = '{\n  // the intended structure\n  "name": "x",\n  "layers": ["Top"],\n  "parts": [{ "id": "a", "paths": ["a/**"] }]\n}';
    const plain = JSON.stringify({ name: 'x', layers: ['Top'], parts: [{ id: 'a', paths: ['a/**'] }] });
    for (const model of [commented, plain]) {
      const msg = await tryImport(model);
      assert.match(msg, /architecture\.json/, msg);
      assert.match(msg, /er-arch-extract/, msg);
    }
    const other = await tryImport('{"hello": 1}');
    assert.match(other, /not an \.er-arch\.json/, other);
  } finally { await page.close(); }
});
