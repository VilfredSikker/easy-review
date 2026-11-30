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
function arch({ other = false } = {}) {
  const files = ['fe/src/main.rs', 'fe/src/update.rs', 'fe/src/other.rs', 'svc/src/lib.rs', 'core/src/lib.rs', 'lint/src/main.rs', 'store/src/lib.rs'];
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
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name: 'rules', commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'declared', file: 'architecture.json', layers: ['Front ends', 'Service', 'Adapters', 'Core'], decisions: [], flows: [], groups: [],
      rules: { allowed: { fe: ['svc', 'core'] }, ports: { disk: 'store' }, exceptions: [{ from: 'fe', to: 'disk', kind: 'fs', path: 'fe/src/update.rs', why: 'ADR 0073: the self-update replaces its own binary.' }] } },
    parts: [['fe', 'Front ends'], ['lint', 'Front ends', 'tool'], ['svc', 'Service'], ['store', 'Adapters'], ['core', 'Core']].map(([id, layer, kind]) => ({ id, name: id, layer, group: '', inferredLayer: 0, description: '', kind: kind || '', paths: [id + '/**'] })),
    inferredLayers: ['All parts'], files: files.map((f) => [f, part(f), 10, 0, '', 'rust']),
    externals: [{ id: 'x-disk', name: 'files on disk', ext: 'on disk' }], edges, writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}

test('references a declared allowed list permits do not count as reaching past the service', async () => {
  const ev = await inMap(arch(), () => patterns(view('', null)).list.find((x) => x.id === 'service'));
  assert.equal(ev.st, 'holds');
  assert.match(ev.ev, /^100% of what the front ends ask for goes through svc/);
});

test('a tool part is not a door to an outside system', async () => {
  const r = await inMap(arch(), () => ({ ports: patterns(view('', null)).list.find((x) => x.id === 'ports').ev, doors: bCheck(bFromMap('')).doors.map((d) => [d.id, d.from.slice().sort()]) }));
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
