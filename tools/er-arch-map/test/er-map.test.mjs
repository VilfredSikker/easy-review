import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { repo } from './fixture.mjs';

const here = path.dirname(fileURLToPath(import.meta.url)), tool = path.dirname(here);
const EMIT = JSON.parse(fs.readFileSync(path.join(here, 'fixtures/release-v1.0.0-emit.er-arch.json'), 'utf8'));
const INK = fs.readFileSync(path.join(tool, 'baselines/ink-booking.2b0fb0bca1.er-arch.json'), 'utf8');
const UP = 'crates·er-desktop>desktop-ui', TERM = 'crates/er-desktop/src/direct/terminal.rs';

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
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    await page.evaluate((text) => { const k = useImport(text, false); state.mode = 'map'; loadSnap(k); state.path = ''; }, typeof json === 'string' ? json : JSON.stringify(json));
    return await page.evaluate(probe, arg);
  } finally { await page.close(); }
}
const variant = (f) => { const j = structuredClone(EMIT); f(j); return j; };
const noAdr = (j) => { j.adrs = []; };
const declared = (j) => {
  j.model = Object.assign({}, j.model, { source: 'declared', layers: ['Front end', 'Backend'], rules: { exceptions: [{ from: 'crates·er-desktop', to: 'desktop-ui', kind: 'event', why: 'Terminal output streams over events (ADR 0019).' }] } });
  j.parts.forEach((p) => { p.layer = p.id === 'desktop-ui' ? 'Front end' : 'Backend'; });
  j.adrs = [];
};
const root = (up) => {
  const v = view('', null), p = patterns(v).list, it = v.items.get(up);
  return { tangles: v.tangles.length, cat: it && it.cat, reason: it && it.cls.reason, cmd: p.filter((x) => x.id === 'cmd').map((x) => ({ st: x.st, ev: x.ev })), loops: p.filter((x) => x.id.startsWith('tangle')).map((x) => ({ st: x.st, sites: x.sites })), ev: p.filter((x) => x.id.startsWith('evloop:')).map((x) => ({ st: x.st, label: x.label, sites: x.sites })), chat: tLevel({ level: '' }).tangles, chatEv: tLevel({ level: '' }).intentionalLoops };
};

test('emit() named by an ADR: the events are allowed, close no loop, and the fit cites that ADR', async () => {
  const r = await inMap(EMIT, root, UP);
  assert.equal(r.tangles, 0);
  assert.equal(r.loops.length, 0);
  assert.equal(r.cat, 'sanc');
  assert.match(r.reason, /docs\/adr\/0019-terminal-output-out-of-band\.md:3/);
  assert.equal(r.cmd.length, 1);
  assert.equal(r.cmd[0].st, 'holds');
  assert.match(r.cmd[0].ev, /0019/);
  assert.doesNotMatch(r.cmd[0].ev, /0011/);
});

test('the same emit() with no ADR is logged as an intentional loop and left out of the loop counts', async () => {
  const r = await inMap(variant(noAdr), root, UP);
  assert.equal(r.tangles, 0);
  assert.equal(r.loops.length, 0);
  assert.equal(r.cat, 'sanc');
  assert.match(r.reason, /No ADR names these events/);
  assert.deepEqual(r.ev, [{ st: 'neutral', label: 'Intentional', sites: [{ from: 'crates·er-desktop', to: 'desktop-ui', w: 3, files: [[TERM, [64, 76, 85], 3]] }] }]);
  assert.deepEqual(r.chatEv.map((x) => [x.label, x.files]), [['Intentional, not on record', [TERM + ':64,76,85 ×3']]]);
  assert.equal(r.cmd[0].st, 'holds');
  assert.match(r.cmd[0].ev, /Not on record yet/);
  assert.doesNotMatch(r.cmd[0].ev, /0011|0019/);
});

test('a real import loop is flagged even when an ADR names the same names, and its evidence names the file and lines', async () => {
  const r = await inMap(variant((j) => { j.edges.filter((e) => e[2] === 'event' || e[2] === 'ipc').forEach((e) => { e[2] = 'import'; }); }), root, UP);
  assert.equal(r.tangles, 1);
  assert.equal(r.cat, 'break');
  assert.equal(r.loops.length, 1);
  assert.equal(r.cmd.length, 0);
  assert.deepEqual(r.loops[0].sites, [{ from: 'crates·er-desktop', to: 'desktop-ui', w: 3, files: [[TERM, [64, 76, 85], 3]] }]);
  assert.deepEqual(r.chat[0].backReferenceSites[0].files, [TERM + ':64,76,85 ×3']);
});

test('a declared exception still allows the events, and the fit cites it', async () => {
  const r = await inMap(variant(declared), root, UP);
  assert.equal(r.tangles, 0);
  assert.equal(r.cat, 'sanc');
  assert.equal(r.reason, 'Terminal output streams over events (ADR 0019).');
  assert.equal(r.cmd[0].st, 'holds');
  assert.match(r.cmd[0].ev, /Terminal output streams over events \(ADR 0019\)/);
});

const layerProbe = () => ({ overview: tOverview().layersAtRoot, level: tLevel({ level: '' }).layers, pattern: patterns(view('', null)).list.find((x) => x.id === 'layers').layerSource });
test('each layer says whether it was inferred or declared, and the counts carry it', async () => {
  const inf = await inMap(EMIT, layerProbe);
  const want = [{ name: 'Entry points', source: 'inferred' }, { name: 'Foundation', source: 'inferred' }, { name: 'Out of process', source: 'map' }];
  assert.deepEqual(inf.overview, want);
  assert.deepEqual(inf.level, want);
  assert.deepEqual(inf.pattern, { declared: 0, inferred: 2, map: 1 });
  const dec = await inMap(variant(declared), layerProbe);
  assert.deepEqual(dec.overview, [{ name: 'Front end', source: 'declared' }, { name: 'Backend', source: 'declared' }, { name: 'Out of process', source: 'map' }]);
  assert.deepEqual(dec.pattern, { declared: 2, inferred: 0, map: 1 });
});

test('a fit and the task made from it give the same "adds N parts", counted from the current design', async () => {
  const r = await inMap(INK, () => {
    const fitsNow = () => tLevel({ level: '' }).fits.map((f) => ({ id: f.fit, ledger: f.ledger }));
    const first = fitsNow()[0];
    const s0 = sgGet(tPropose({ level: '', title: 'first', why: 'why', ops: [{ op: 'apply_fit', fit: first.id }] }).proposal); sgAccept(s0.id);
    return fitsNow().map((f) => { const g = sgGet(tPropose({ level: '', title: f.id, why: 'why', ops: [{ op: 'apply_fit', fit: f.id }] }).proposal); tTask({ title: g.title, why: g.why + ' ' + g.ledger, level: '', proposal: g.id }); return Object.assign(f, { proposal: g.ledger, task: CHT.tasks[CHT.tasks.length - 1].why }); });
  });
  assert.ok(r.length >= 2);
  for (const f of r) {
    assert.match(f.ledger, /^Adds 1 part;/, f.id);
    assert.equal(f.proposal, f.ledger, f.id);
    assert.ok(f.task.endsWith(f.ledger), f.id);
  }
});

test('the output of the current extractor loads in the page and shows its parts and dependencies', async () => {
  const r = repo('er-arch-page-');
  try {
    r.put('web/package.json', '{"name":"web","dependencies":{"lib":"*"}}');
    r.put('web/src/index.ts', "import { greet } from 'lib';\nimport { local } from './local';\nexport const x = greet() + local;\n");
    r.put('web/src/local.ts', 'export const local = "l";\n');
    r.put('lib/package.json', '{"name":"lib","main":"src/index.ts"}');
    r.put('lib/src/index.ts', 'export const greet = () => "hi";\n');
    r.commit('fixture');
    const model = r.extract();
    assert.deepEqual(model.parts.map((p) => p.id).sort(), ['lib', 'web']);
    const page = await browser.newPage(), errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    try {
      await page.route('**/data.js', (x) => x.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
      await page.goto('file://' + path.join(tool, 'er-map.html'));
      const seen = await page.evaluate((text) => {
        const k = useImport(text, false); state.mode = 'map'; loadSnap(k); state.path = '';
        const v = view('', null);
        return { msg: importMsg, nodes: v.V.children.map((c) => c.id).sort(), edges: [...v.items.values()].filter((it) => it.w > 0).map((it) => it.from + '>' + it.to), drawn: document.querySelector('svg') ? document.querySelector('svg').textContent : '', status: ($('impStatus') || {}).textContent || '' };
      }, JSON.stringify(model));
      assert.deepEqual(errors, []);
      assert.match(seen.msg, /^Imported .*: 3 files, 2 parts, 2 dependencies\./);
      assert.deepEqual(seen.nodes, ['lib', 'web']);
      assert.deepEqual(seen.edges, ['web>lib']);
      assert.match(seen.drawn, /web/);
      assert.match(seen.drawn, /lib/);
      assert.doesNotMatch(seen.status, /not an er-arch|Could not|error/i);
    } finally { await page.close(); }
  } finally { r.cleanup(); }
});
