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

const FAKE_ELK = `window.ELK = class { layout(g) { window.__elk = (window.__elk || []).concat([g.children.length]); let y = 0; const children = g.children.map((c, i) => Object.assign({}, c, { x: (i % 8) * 220, y: Math.floor(i / 8) * 120 })); y = Math.ceil(g.children.length / 8) * 120; const at = new Map(children.map(c => [c.id, c])); const edges = g.edges.map(e => { const a = at.get(e.sources[0]), b = at.get(e.targets[0]); return Object.assign({}, e, { sections: [{ startPoint: { x: a.x + 10, y: a.y + 10 }, endPoint: { x: b.x + 10, y: b.y + 10 } }], labels: (e.labels || []).map(l => Object.assign({}, l, { x: a.x, y: a.y })) }); }); return Promise.resolve(Object.assign({}, g, { children, edges, width: 8 * 220, height: y })); } };`;

async function inPage(json, probe, arg) {
  const page = await browser.newPage(), errors = [];
  if (process.env.ER_DEBUG) page.on('console', (m) => console.log('page:', m.text()));
  page.on('pageerror', (e) => errors.push(String(e && e.stack || e)));
  try {
    await page.addInitScript(FAKE_ELK);
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.route(/^https?:/, (r) => r.abort());
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    if (json) await page.evaluate((text) => { const k = useImport(text, false); state.mode = 'map'; state.view = 'map'; loadSnap(k); state.path = ''; }, typeof json === 'string' ? json : JSON.stringify(json));
    const out = await page.evaluate(probe, arg);
    return { out, errors };
  } finally { await page.close(); }
}

const PWN = '<img src=x onerror=window.__x=(window.__x||0)+1>';
const QPWN = `" onmouseover="window.__x=(window.__x||0)+1" x="`;
const SQPWN = `' onmouseover='window.__x=(window.__x||0)+1' x='`;
function base(name) {
  return {
    format: 'er-arch/1', extractor: { name: 'er-arch-extract', version: 'test', sha: 'test', features: [] },
    repo: { name, commit: '0000000000000000000000000000000000000000', branch: 'main', dirty: false },
    model: { source: 'inferred', layers: [], decisions: [], flows: [], groups: [], rules: {} },
    inferredLayers: ['Top', 'Bottom'], writers: [], tables: [], entries: [], pathRefs: [], adrs: [], reexports: [], orphans: [], mentions: [], change: null, warnings: [],
  };
}
function hostile() {
  const evil = `web/a"b',${PWN}.ts`, odd = `web/q${QPWN}.js`, sq = `web/s${SQPWN}.js`;
  const files = [evil, odd, sq, 'web/main.ts', `core${SQPWN}/lib.ts`, `core${SQPWN}/more.ts`, 'store/db.ts', 'store/x,y>z.ts'];
  const F = (f) => files.indexOf(f), part = (f) => f.split('/')[0];
  const edges = [
    [F('web/main.ts'), F(evil), 'import', 0, 3, [[`sym${PWN}`, 3]], [1, 2], 0],
    [F(evil), F(odd), 'import', 0, 2, [['x', 2]], [3], 0],
    [F(odd), F(sq), 'import', 0, 2, [['y', 2]], [4], 0],
    [F(sq), F(evil), 'import', 0, 1, [['z', 1]], [5], 0],
    [F(evil), F(`core${SQPWN}/lib.ts`), PWN, 0, 4, [['k', 4]], [6], 0],
    [F('web/main.ts'), F(`core${SQPWN}/lib.ts`), 'import', 0, 2, [['k', 2]], [7], 0],
    [F(`core${SQPWN}/lib.ts`), F('web/main.ts'), 'import', 0, 2, [['back', 2]], [8], 0],
    [F(`core${SQPWN}/more.ts`), F('store/db.ts'), 'import', 0, 2, [['db', 2]], [9], 0],
    [F('store/db.ts'), F('store/x,y>z.ts'), 'import', 0, 1, [['q', 1]], [10], 0],
    [F('store/db.ts'), 'x-proc-evil', 'spawn', 0, 1, [[`Command::new("${PWN}")`, 1]], [11], 0],
    [F('web/main.ts'), 'x-net', 'net', 0, 1, [['fetch', 1]], [12], 0],
  ];
  return Object.assign(base(`repo${PWN}`), {
    parts: [['web', 0], [`core${SQPWN}`, 1], ['store', 1]].map(([id, l]) => ({ id, name: id, layer: '', group: '', inferredLayer: l, description: '', kind: '', paths: [id + '/**'] })),
    files: files.map((f) => [f, part(f), 40, 0, '', 'js']),
    externals: [{ id: 'x-proc-evil', name: PWN, ext: 'subprocess' }, { id: 'x-net', name: 'network', ext: 'network' }],
    edges,
    change: { base: 'main', mergeBase: '0000000000000000000000000000000000000000', files: [[F(evil), evil, 'M', PWN, 0]], deps: [] },
  });
}

test('hostile file, part, outside-system, repo and kind names run no script and throw nothing in any mode or view', async () => {
  const { out, errors } = await inPage(hostile(), async ({ PWN, SQPWN }) => {
    const wait = () => new Promise((r) => setTimeout(r, 30)), poke = () => document.querySelectorAll('*').forEach((el) => { el.dispatchEvent(new MouseEvent('mouseover', { bubbles: false })); el.dispatchEvent(new FocusEvent('focus')); });
    const injected = () => document.querySelectorAll('img[onerror], [onmouseover]').length;
    const seen = [];
    const look = async (what) => { await wait(); poke(); seen.push([what, injected()]); };
    const levels = ['', 'web', Object.keys(byId).find((k) => k.startsWith('core')), 'store'];
    for (const l of levels) {
      for (const v of ['map', 'dgm', 'drw']) { state.mode = 'map'; state.view = v; state.path = l; state.sel = null; render(); await look(v + ':' + l); }
      state.view = 'map'; state.path = l; render();
      for (const k of [...VW.items.keys()]) { state.sel = { type: 'edge', key: k }; renderChrome(); }
      for (const id of [...VW.V.children.map((c) => c.id)]) { state.sel = { type: 'node', id }; renderChrome(); }
      await look('insp:' + l);
    }
    state.pr = S.prs.find((p) => p.real) || null; state.path = ''; state.view = 'map'; render(); await look('pr');
    state.pr = null;
    for (const m of ['arch', 'plan', 'rec', 'pat']) { state.mode = m; state.path = ''; render(); await look(m); }
    state.mode = 'map'; state.view = 'map'; render();
    const web = byId.web.children.map((c) => c.id), core = Object.keys(byId).find((k) => k.startsWith('core'));
    CHT.open = true; CHT.tab = 'chat';
    CHT.msgs = [{ role: 'user', content: PWN }, { role: 'assistant', content: 'x', cards: [{ type: 'show', level: 'web', parts: web, label: `the cache's owner ${PWN}` }, { type: 'rule', from: core, to: 'web', kind: '', why: `It's on purpose ${PWN}` }] }];
    CHT.tasks = [{ id: `t${SQPWN}`, title: `Don't ${PWN}`, why: '', steps: [], done: '', size: 'S', status: 'todo', level: 'web', parts: web }];
    chRender(); await look('chat');
    document.querySelector('[data-chshow]').click(); await look('chat-show');
    CHT.tab = 'tasks'; chRender(); await look('tasks');
    document.querySelector('[data-chshow]').click(); await look('task-show');
    CHT.tab = 'chat'; chRender(); document.querySelector('[data-prjrule]').click(); await look('rule');
    return { x: window.__x || 0, seen: seen.filter((s) => s[1]), rule: prjRules().map((r) => r.why), hl: DR.hl && DR.hl.ids.length };
  }, { PWN, SQPWN });
  assert.deepEqual(errors, []);
  assert.deepEqual(out.seen, []);
  assert.equal(out.x, 0);
  assert.deepEqual(out.rule, [`It's on purpose ${PWN}`]);
  assert.ok(out.hl > 0);
});

test('an unknown edge kind is read as an import, and numeric fields that are not numbers are read as zero', async () => {
  const j = hostile();
  j.files[3][2] = '<b>12</b>';
  j.edges[0][4] = 'many';
  const { out, errors } = await inPage(j, () => ({ kinds: [...new Set(S.rawEdges.map((e) => e.kind))].sort(), loc: byId['web/main.ts'] ? byId['web/main.ts'].loc : null, w: S.fedges.every((e) => Number.isFinite(e.w)) }));
  assert.deepEqual(errors, []);
  assert.deepEqual(out.kinds, ['import', 'net', 'spawn']);
  assert.equal(out.loc, 0);
  assert.equal(out.w, true);
});

test('a rule card in the chat, then another message, leaves the chat ready, and a card stored before still loads', async () => {
  const j = hostile();
  const { out, errors } = await inPage(j, async () => {
    const core = Object.keys(byId).find((k) => k.startsWith('core'));
    localStorage.setItem('er-chat:' + state.snap, JSON.stringify([{ role: 'user', content: 'old' }, { role: 'assistant', content: 'old', cards: [{ type: 'rule', from: core, to: 'web', kind: 'import', why: 'stored' }, { type: 'show', level: '', parts: ['web'], label: 'stored show' }] }]));
    CHT.msgs = null; CHT.snap = null; CHT.ready = true; let calls = 0; const seen = [];
    CHT.sample = async (msgs, { tools }) => { calls++; seen.push(msgs.map((m) => m.content).join('\n')); if (calls === 1) await tools.find((t) => t.name === 'suggest_rule').execute({ from: 'web', to: core, why: "It's fine" }, { signal: { aborted: false } }); return { text: 'ok ' + calls }; };
    CHT.open = true; chRender();
    await chAsk('first'); await chAsk('second');
    chRender(); document.querySelector('[data-prjrule]').click();
    return { busy: CHT.busy, calls, n: CHT.msgs.length, last: CHT.msgs[CHT.msgs.length - 1].content, mentions: /suggested rule web/.test(seen[1]), stored: JSON.parse(localStorage.getItem('er-chat:' + state.snap)).length, rules: prjRules().map((r) => r.why), clear: !!document.querySelector('[data-chclear]') };
  });
  assert.deepEqual(errors, []);
  assert.equal(out.busy, false);
  assert.equal(out.calls, 2);
  assert.equal(out.n, 6);
  assert.equal(out.last, 'ok 2');
  assert.equal(out.mentions, true);
  assert.equal(out.stored, 6);
  assert.deepEqual(out.rules, ['stored']);
  assert.equal(out.clear, true);
});

test('a chat turn that throws before Claude answers still frees the chat', async () => {
  const { out, errors } = await inPage(hostile(), async () => {
    CHT.ready = true; CHT.sample = async () => ({ text: 'ok' }); chLoad();
    CHT.msgs.push({ role: 'assistant', content: 'x', cards: [{ type: 'mystery' }, { type: 'proposal', id: 'gone' }] });
    const keep = window.sgGet; window.sgGet = () => { throw new Error('boom'); };
    await chAsk('hello'); window.sgGet = keep;
    return { busy: CHT.busy, last: CHT.msgs[CHT.msgs.length - 1].role };
  });
  assert.deepEqual(errors, []);
  assert.deepEqual(out, { busy: false, last: 'assistant' });
});

function pair() {
  const files = ['pkgs/a/x.ts', 'pkgs/a/y.ts', 'pkgs/b/x.ts', 'pkgs/b/y.ts', 'pkgs/c/x.ts', 'pkgs/c/y.ts'], F = (f) => files.indexOf(f);
  const edges = [];
  for (let i = 0; i < 4; i++) { edges.push([F('pkgs/a/x.ts'), F('pkgs/b/y.ts'), 'import', 0, 2, [['b' + i, 2]], [i + 1], 0]); edges.push([F('pkgs/b/x.ts'), F('pkgs/a/y.ts'), 'import', 0, 2, [['a' + i, 2]], [i + 1], 0]); }
  edges.push([F('pkgs/a/x.ts'), F('pkgs/a/y.ts'), 'import', 0, 1, [['ay', 1]], [9], 0], [F('pkgs/b/x.ts'), F('pkgs/b/y.ts'), 'import', 0, 1, [['by', 1]], [9], 0]);
  edges.push([F('pkgs/a/y.ts'), F('pkgs/c/x.ts'), 'import', 0, 3, [['c', 3]], [10], 0], [F('pkgs/c/x.ts'), F('pkgs/c/y.ts'), 'import', 0, 1, [['cy', 1]], [11], 0]);
  return Object.assign(base('pair'), {
    parts: [['pkgs·a', 0], ['pkgs·b', 0], ['pkgs·c', 1]].map(([id, l]) => ({ id, name: id.replace('·', '/'), layer: '', group: '', inferredLayer: l, description: '', kind: '', paths: [] })),
    files: files.map((f) => [f, 'pkgs·' + f.split('/')[1], f.startsWith('pkgs/c') ? 40 : 500, 0, '', 'js']),
    externals: [], edges,
  });
}

for (const kind of ['Merge', 'Fold']) {
  test(`trying a ${kind} recommendation redraws the map, and undoing it restores the files`, async () => {
    const { out, errors } = await inPage(pair(), async (kind) => {
      state.mode = 'rec'; render();
      const all = RECS.intro.concat(RECS.remove), i = all.findIndex((x) => x.title.startsWith(kind));
      if (i < 0) return { missing: all.map((x) => x.title) };
      const before = S.fcur.length;
      document.querySelector(`[data-rectry="${i}"]`).click();
      const tiles = document.querySelectorAll('#svg [data-node]').length, into = all[i].spec.into;
      state.path = into; render();
      const inside = document.querySelectorAll('#svg [data-node]').length;
      resetAll();
      return { tiles, inside, mode: state.mode, applied: S.applied.length, restored: S.fcur.length === before };
    }, kind);
    assert.deepEqual(errors, []);
    assert.equal(out.missing, undefined, JSON.stringify(out.missing));
    assert.equal(out.mode, 'map');
    assert.ok(out.tiles > 0);
    assert.ok(out.inside > 0);
    assert.equal(out.applied, 0);
    assert.equal(out.restored, true);
  });
}

function big(n, parts) {
  const files = [], edges = [];
  let seed = 7; const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  for (let i = 0; i < n; i++) { const p = i % parts; files.push([`packages/pkg${p}/src/m${Math.floor(rnd() * 12)}/s${Math.floor(rnd() * 8)}/t${Math.floor(rnd() * 5)}/f${i}.ts`, 'pkg' + p, 40 + Math.floor(rnd() * 200), 0, '', 'ts']); }
  for (let i = 0; i < n; i++) for (let k = 0; k < 4; k++) { const t = rnd() < .8 ? (i + parts * (1 + Math.floor(rnd() * 50))) % n : Math.floor(rnd() * n); if (t !== i) edges.push([i, t, 'import', 0, 1 + Math.floor(rnd() * 3), [['sym' + (t % 97), 1], ['Type' + (t % 13), 1]], [1 + k], 0]); }
  return Object.assign(base('big'), {
    parts: Array.from({ length: parts }, (_, i) => ({ id: 'pkg' + i, name: 'pkg' + i, layer: '', group: '', inferredLayer: i % 5, description: '', kind: '', paths: [] })),
    inferredLayers: ['Entry points', 'Depth 1', 'Depth 2', 'Depth 3', 'Leaves'], files, externals: [], edges,
  });
}

test('importing a 10,000-file repo with deep folders takes well under the seconds it used to', async () => {
  const j = JSON.stringify(big(10000, 30));
  const { out, errors } = await inPage(null, (text) => { const t0 = performance.now(); const k = useImport(text, false); const t1 = performance.now(); state.mode = 'map'; loadSnap(k); return { imp: t1 - t0, total: performance.now() - t0, files: Object.values(byId).filter((n) => n.file).length }; }, j);
  assert.deepEqual(errors, []);
  assert.equal(out.files, 10000);
  assert.ok(out.imp < 2500, `import took ${Math.round(out.imp)} ms`);
  assert.ok(out.total < 6000, `import and first render took ${Math.round(out.total)} ms`);
});

test('selecting on the map reuses the what-if previews, and the plan is built once per state', async () => {
  const { out, errors } = await inPage(big(600, 6), () => {
    let n = 0, p = 0; const pv = previewSpec, bp = buildPlan;
    window.previewSpec = (sp) => { n++; return pv(sp); };
    S.preCache = null; render(); const first = n;
    const keys = [...VW.items.keys()].slice(0, 5);
    for (const k of keys) { state.sel = { type: 'edge', key: k }; renderChrome(); }
    state.sel = null; renderChrome();
    const clicks = n - first;
    window.buildPlan = () => { p++; return bp(); };
    state.mode = 'plan'; render(); const a = PLAN; render(); const b = PLAN;
    state.mode = 'map'; render();
    return { first, clicks, plans: p, same: a === b, cache: cache.size > 0 };
  });
  assert.deepEqual(errors, []);
  assert.ok(out.first > 0, 'the level offers at least one simulable proposal');
  assert.equal(out.clicks, 0);
  assert.equal(out.same, true);
  assert.equal(out.cache, true);
});

test('the plan replays its cuts with the same result as one spec at a time', async () => {
  const { out, errors } = await inPage(big(600, 6), () => {
    const P = buildPlan(), specs = P.flat.filter((s) => s.spec).map((s) => s.spec);
    S.applied = specs.slice(); rebuildSim(); const fast = S.edges.map((e) => e.a + '>' + e.b + ':' + e.w).sort().join('|');
    S.edges = S.baseEdges.map((e) => Object.assign({}, e)); index(S); S.edges = S.edges.filter((e) => byId[e.a] && byId[e.b]);
    for (const sp of specs) { applySpec(sp); index(S); cache = new Map(); }
    const slow = S.edges.map((e) => e.a + '>' + e.b + ':' + e.w).sort().join('|');
    S.applied = []; rebuildSim();
    return { n: specs.length, same: fast === slow };
  });
  assert.deepEqual(errors, []);
  assert.ok(out.n > 0);
  assert.equal(out.same, true);
});

test('the drawing caps how many boxes it lays out and says how many it folded', async () => {
  const files = Array.from({ length: 320 }, (_, i) => ['m' + i + '/a.ts', 'm' + i, 10 + i, 0, '', 'js']);
  const edges = Array.from({ length: 319 }, (_, i) => [i, i + 1, 'import', 0, 1, [['x', 1]], [1], 0]);
  const j = Object.assign(base('wide'), { parts: files.map((f) => ({ id: f[1], name: f[1], layer: '', group: '', inferredLayer: 0, description: '', kind: '', paths: [] })), files, externals: [], edges });
  const { out, errors } = await inPage(j, async () => {
    state.view = 'drw'; render(); render();
    await new Promise((r) => setTimeout(r, 100));
    return { laid: window.__elk, bar: document.querySelector('.dr-bar').textContent, boxes: document.querySelectorAll('.dr-box').length };
  });
  assert.deepEqual(errors, []);
  assert.ok(out.laid.length >= 1 && out.laid.every((n) => n <= 200), JSON.stringify(out.laid));
  assert.match(out.bar, /120 smaller parts folded/);
  assert.ok(out.boxes > 0 && out.boxes <= 200);
});
