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

async function inPage(jsons, probe, { elk = true } = {}) {
  const page = await browser.newPage(), errors = [];
  page.on('pageerror', (e) => errors.push(String(e && e.message || e)));
  try {
    if (elk) await page.addInitScript(`window.ELK = class { layout(g) { return Promise.resolve(Object.assign({}, g, { children: g.children.map((c, i) => Object.assign({}, c, { x: i * 200, y: 0 })), edges: g.edges.map((e) => Object.assign({}, e, { sections: [] })), width: 800, height: 200 })); } };`);
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.route(/^https?:/, (r) => r.abort());
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    const out = await page.evaluate(async ([texts, src]) => { const keys = texts.map((t) => useImport(t, false)); state.mode = 'map'; state.view = 'map'; loadSnap(keys[0]); state.path = ''; return await (0, eval)('(' + src + ')')(keys); }, [jsons.map((j) => JSON.stringify(j)), probe.toString()]);
    return { out, errors };
  } finally { await page.close(); }
}

function mk({ name = 'dgm', parts, files, edges = [], model = {}, root }) {
  const rows = files.map((p) => [p, p.split('/')[0], 10, 0, '', 'js']), F = (p) => rows.findIndex((r) => r[0] === p);
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: Object.assign({ name, commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false }, root ? { root } : {}),
    model: Object.assign({ source: 'declared', layers: ['Top', 'Bottom'], decisions: [], flows: [], groups: [], rules: {} }, model),
    parts: parts.map(([id, layer, group]) => ({ id, name: id, layer, group: group || '', inferredLayer: 0, description: '', kind: '', paths: [id + '/**'] })),
    inferredLayers: [], files: rows, externals: [], edges: edges.map(([a, b, kind, w]) => [F(a), F(b), kind || 'import', 0, w || 1, [['s', w || 1]], [1], 0]),
    writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}
const two = (o = {}) => mk(Object.assign({ parts: [['a', 'Top'], ['b', 'Bottom']], files: ['a/x.ts', 'b/x.ts'], edges: [['b/x.ts', 'a/x.ts', 'import', 2], ['a/x.ts', 'b/x.ts', 'import', 5]] }, o));
const grouped = (o = {}) => mk(Object.assign({ parts: [['a', 'Top'], ['b', 'Bottom'], ['c', 'Top', 'g'], ['d', 'Bottom', 'g']], files: ['a/x.ts', 'b/x.ts', 'c/x.ts', 'd/x.ts'], edges: [['a/x.ts', 'b/x.ts'], ['c/x.ts', 'd/x.ts']],
  model: { layers: ['Top', 'Bottom'], groups: [{ id: 'g', name: 'G', layer: 'Bottom', layers: ['Top', 'Bottom'] }] } }, o));

test('the Drawing keeps an exception apart from the healthy arrow that runs the other way', async () => {
  const { out } = await inPage([two()], () => drModel('').arrows.map((a) => [a.bad, a.both]));
  assert.deepEqual(out.sort(), [[false, false], [true, false]]);
});

test('Diagram checks leave out allowed references and requests, as the Map does', async () => {
  const { out } = await inPage([two()], () => { const m = { layers: [{ id: 'l0', name: 'Top' }, { id: 'l1', name: 'Bottom' }], nodes: [['a', 0], ['b', 1], ['c', 0], ['d', 1]].map(([id, layer]) => ({ id, name: id, layer, x: 0, kind: 'part' })), edges: [{ id: 'e1', a: 'a', b: 'b', kind: 'c' }, { id: 'e2', a: 'b', b: 'a', kind: 'm' }, { id: 'e3', a: 'd', b: 'c', kind: 'c', sanc: true }], inst: [] }; const ck = bCheck(m); return { up: ck.up.length, loops: ck.loops.length }; });
  assert.deepEqual(out, { up: 0, loops: 0 });
});

test('notes, kind changes, horizontal moves and label edits on as-built parts are saved', async () => {
  const { out } = await inPage([two()], () => [{ note: { 'p:a': 'n' } }, { kind: { 'p:a': 'store' } }, { pos: { 'p:a': 300 } }, { lab: { 'p:a>p:b:c': 'x' } }].map((x) => !!dsHasChanges(x)));
  assert.deepEqual(out, [true, true, true, true]);
});

test('a save still pending when the user switches imports lands in the import it was made in', async () => {
  const { out } = await inPage([two({ name: 'one' }), two({ name: 'two' })], async (keys) => {
    state.view = 'dgm'; render(); const n = B.m.nodes.find((x) => x.id === 'p:a'); n.note = 'mine'; bSave();
    loadSnap(keys[1]); state.view = 'dgm'; render();
    await new Promise((r) => setTimeout(r, 500));
    const read = (k) => JSON.parse(localStorage.getItem('er-design:' + k) || 'null');
    return { one: ((read(keys[0]) || {}).levels || {})[''], two: ((read(keys[1]) || {}).levels || {})[''] || null };
  });
  assert.equal(out.one.note['p:a'], 'mine');
  assert.equal(out.two, null);
});

test('Claude\'s Diagram edits land on the level its turn started on', async () => {
  const { out } = await inPage([grouped()], async () => {
    window.claude = { use: async () => async (input, opts) => { await new Promise((r) => setTimeout(r, 120)); await opts.tools[0].execute({ ops: [{ op: 'set_note', id: 'p:a', text: 'from claude' }] }, { signal: opts.signal }); return { text: 'done' }; } };
    state.view = 'dgm'; render(); const turn = bAsk('note a'); await new Promise((r) => setTimeout(r, 30)); bGoLevel('g'); await turn; await new Promise((r) => setTimeout(r, 400));
    const d = dsDoc(); return { root: ((d.levels[''] || {}).note || {})['p:a'], g: d.levels.g || null, here: state.path };
  });
  assert.deepEqual(out, { root: 'from claude', g: null, here: 'g' });
});

test('a Claude turn that throws outside its request still releases the held design and clears busy', async () => {
  const { out } = await inPage([grouped()], async () => {
    window.claude = { use: async () => async () => ({ text: 'never' }) };
    let during = null; window.bRules = () => { during = { busy: B.busy, held: DS_HELD.size }; throw new Error('boom'); };
    state.view = 'dgm'; render(); let threw = false; try { await bAsk('note a'); } catch (_) { threw = true; }
    return { threw, during, busy: B.busy, held: DS_HELD.size };
  });
  assert.deepEqual(out, { threw: true, during: { busy: true, held: 1 }, busy: false, held: 0 });
});

test('the facade fit leaves alone callers that reach only one of the parts behind it', async () => {
  const { out } = await inPage([two()], () => {
    window.fitPreview = () => ({ worse: 0, removed: 1 });
    const L = [{ id: 'l0', name: 'Top' }, { id: 'l1', name: 'Bottom' }], nodes = ['c1', 'c2', 'c3'].map((id) => ({ id, name: id, layer: 0, x: 0, kind: 'part' })).concat(['t1', 't2', 't3', 'u1', 'u2', 'u3', 'u4'].map((id) => ({ id, name: id, layer: 1, x: 0, kind: 'part' })));
    const edges = [['c1', 't1'], ['c1', 't2'], ['c2', 't1'], ['c2', 't2'], ['c3', 't1'], ['c3', 't3']].map(([a, b], i) => ({ id: 'e' + i, a, b, kind: 'c' })), m = { layers: L, nodes, edges, inst: [] }; m.base = JSON.parse(JSON.stringify(m));
    const f = bFits(m).find((x) => x.pat === 'facade'); f.apply(m, 'you'); return { why: f.why, c3t1: m.edges.some((e) => e.a === 'c3' && e.b === 't1') };
  });
  assert.deepEqual(out, { why: '2 callers each reach two or more of them directly.', c3t1: true });
});

test('deleting an empty as-built layer stays deleted on reopen', async () => {
  const j = two({ model: { layers: ['Top', 'Empty', 'Bottom'] } });
  const { out } = await inPage([j], () => { state.view = 'dgm'; render(); const i = B.m.layers.findIndex((l) => l.name === 'Empty'); B.selLayer = i; B.m.layers.splice(i, 1); B.m.nodes.forEach((n) => { if (n.layer > i) n.layer--; }); bSaveNow(); B.ctxKey = ''; render(); return B.m.layers.map((l) => l.name); });
  assert.ok(!out.includes('Empty'), out.join(','));
});

test('the evidence tool takes "(root)" or an unknown level and falls back to where the two parts meet', async () => {
  const { out, errors } = await inPage([two()], () => [tEvidence({ from: 'a', to: 'b', level: '(root)' }).references, tEvidence({ from: 'a', to: 'b', level: 'nowhere' }).references, tEvidence({ from: 'a', to: 'b' }).references]);
  assert.deepEqual(errors, []);
  assert.deepEqual(out, [5, 5, 5]);
});

test('a reroute that fails puts the edge back', async () => {
  const { out } = await inPage([two()], () => { state.view = 'dgm'; render(); const before = B.m.edges.length; const res = bApply([{ op: 'reroute_edge', from: 'p:a', to: 'p:b', via: 'p:a' }], 'ai'); return { res, same: B.m.edges.length === before && B.m.edges.some((e) => e.a === 'p:a' && e.b === 'p:b') }; });
  assert.match(out.res[0], /^Error/);
  assert.equal(out.same, true);
});

test('the Drawing still lays out when its layout library cannot load', async () => {
  const { out } = await inPage([two()], async () => { state.view = 'drw'; render(); await new Promise((r) => setTimeout(r, 600)); return { svg: !!document.querySelector('#drStage svg'), text: document.querySelector('#drStage').textContent.slice(0, 80) }; }, { elk: false });
  assert.equal(out.svg, true, out.text);
});

test('the level tool leaves the Drawing\'s own parts alone', async () => {
  const { out } = await inPage([grouped()], async () => { state.view = 'drw'; render(); await new Promise((r) => setTimeout(r, 200)); const before = Object.keys(DR.nodes).sort().join(); tLevel({ level: 'g' }); return Object.keys(DR.nodes).sort().join() === before; });
  assert.equal(out, true);
});

test('part lookup prefers the exact id, so case-different files bind correctly', async () => {
  const { out } = await inPage([two()], () => { state.view = 'dgm'; render(); B.m.nodes.push({ id: 'n:Foo', name: 'Foo.ts', layer: 0, x: 0, kind: 'part' }, { id: 'n:foo', name: 'foo.ts', layer: 0, x: 0, kind: 'part' }); return [bFindNode('n:foo').name, bFindNode('foo.ts').name, bFindNode('FOO.TS')]; });
  assert.deepEqual(out, ['foo.ts', 'foo.ts', null]);
});

test('undo history keeps the model\'s changes, not another copy of the code as built', async () => {
  const { out } = await inPage([two()], () => { state.view = 'dgm'; render(); bPush(); const snap = JSON.parse(B.hist[B.hist.length - 1]); B.m.nodes[0].name = 'renamed'; bUndo(); return { base: 'base' in snap, back: B.m.nodes[0].name, hasBase: !!B.m.base }; });
  assert.deepEqual(out, { base: false, back: 'a', hasBase: true });
});

test('the level tool caps what it returns on a level with many parts', async () => {
  const ids = Array.from({ length: 200 }, (_, i) => 'p' + i), j = mk({ parts: ids.map((id, i) => [id, i % 2 ? 'Bottom' : 'Top']), files: ids.map((id) => id + '/x.ts'), edges: ids.slice(1).map((id, i) => [ids[i] + '/x.ts', id + '/x.ts']) });
  const { out } = await inPage([j], () => { const r = tLevel({ level: '' }); return { parts: r.parts.length, more: r.moreParts }; });
  assert.deepEqual(out, { parts: 80, more: 120 });
});

test('a Claude turn keeps its chat when the user switches imports twice while it runs', async () => {
  const { out } = await inPage([two({ name: 'one' }), two({ name: 'two' }), two({ name: 'three' })], async (keys) => {
    let open; const gate = new Promise((r) => { open = r; });
    window.claude = { use: async () => async (input, opts) => { await gate; await opts.tools[0].execute({ ops: [{ op: 'set_note', id: 'p:a', text: 'from claude' }] }, { signal: opts.signal }); return { text: 'done' }; } };
    state.view = 'dgm'; render(); const turn = bAsk('note a'); await new Promise((r) => setTimeout(r, 30));
    loadSnap(keys[1]); render(); loadSnap(keys[2]); render(); open(); await turn; await new Promise((r) => setTimeout(r, 400));
    const d = JSON.parse(localStorage.getItem('er-design:' + keys[0]) || 'null');
    return { chat: d.chat.map((c) => c.role), note: d.levels[''].note['p:a'], others: keys.slice(1).map((k) => localStorage.getItem('er-design:' + k)) };
  });
  assert.deepEqual(out, { chat: ['user', 'assistant'], note: 'from claude', others: [null, null] });
});

test('Diagram fits are worked out again after a layer is renamed', async () => {
  const { out } = await inPage([two()], () => { state.view = 'dgm'; render(); const f1 = bFits(B.m); B.m.layers[0].name = 'Renamed'; return bFits(B.m) !== f1; });
  assert.equal(out, true);
});

test('Diagram fits are worked out once while the model stays the same', async () => {
  const { out } = await inPage([two()], () => { state.view = 'dgm'; render(); return bFits(B.m) === bFits(B.m); });
  assert.equal(out, true);
});
