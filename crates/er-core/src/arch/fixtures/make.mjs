import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { repo } from '../../../../../tools/er-arch-map/test/fixture.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, '../../../../../tools/er-arch-map');

function playwright() {
  const roots = [process.env.ER_PLAYWRIGHT_FROM, path.join(tool, '../../desktop-ui')];
  try { roots.push(path.join(path.dirname(execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], { cwd: tool, encoding: 'utf8' }).trim()), 'desktop-ui')); } catch {}
  for (const r of roots.filter(Boolean)) { try { return createRequire(path.join(r, 'package.json'))('playwright'); } catch {} }
  throw new Error('Playwright not found: install desktop-ui, or set ER_PLAYWRIGHT_FROM to a folder that has it');
}

const call = (from, names) => names.map((n) => `import { ${n.name} } from '${from(n)}';`).join('\n');
const uses = (...pairs) => pairs.map(([spec, name]) => `import { ${name} } from '${spec}';`).join('\n');
const fn = (name, body = 'return 1;') => `export function ${name}() {\n  ${body}\n}\n`;

const DECLARED = {
  name: 'northwind/ledger',
  layers: ['Front', 'Service', 'Adapters', 'Core'],
  groups: [{ id: 'billing', name: 'Billing', layer: 'Service', layers: ['Main'] }],
  parts: [
    { id: 'web', layer: 'Front', paths: ['src/web/**'] },
    { id: 'cli', layer: 'Front', paths: ['src/cli/**'] },
    { id: 'gate', layer: 'Front', kind: 'tool', paths: ['src/gate/**'] },
    { id: 'ledger', layer: 'Service', paths: ['src/ledger/**'] },
    { id: 'invoices', group: 'billing', layer: 'Main', paths: ['src/invoices/**'] },
    { id: 'tax', group: 'billing', layer: 'Main', paths: ['src/tax/**'] },
    { id: 'git', layer: 'Adapters', paths: ['src/git/**'] },
    { id: 'store', layer: 'Adapters', paths: ['src/store/**'] },
    { id: 'pay', layer: 'Adapters', paths: ['src/pay/**'] },
    { id: 'core', layer: 'Core', paths: ['src/core/**'] },
  ],
  rules: {
    ports: { disk: 'store', 'process:git': 'git', 'service:stripe': 'pay' },
    exceptions: [
      { from: 'cli', to: 'disk', path: 'src/cli/update*.ts', why: 'The updater replaces its own binary.' },
      { from: 'core', to: 'ledger', why: 'A recorded callback.' },
    ],
  },
};

const DECLARED_FILES = {
  'package.json': JSON.stringify({ name: 'ledger', main: 'src/web/main.ts', scripts: { cli: 'node src/cli/run.ts', gate: 'node src/gate/check.ts' }, dependencies: { stripe: '1.0.0' } }),
  'src/web/main.ts': uses(['../ledger/post', 'post'], ['../ledger/query', 'query'], ['../invoices/issue', 'issue'], ['../core/money', 'money'], ['./view', 'view'], ['./routes/home', 'home']) + "\nimport Stripe from 'stripe';\n" + fn('main', 'return post() + query() + issue() + money() + view() + home() + Stripe;'),
  'src/web/view.ts': uses(['../ledger/query', 'query'], ['../core/money', 'money']) + '\n' + fn('view', 'return query() + money();'),
  'src/web/routes/home.ts': fn('home'),
  'src/web/routes/orphan.ts': fn('lostRoute'),
  'src/web/legacy/old.ts': fn('oldScreen'),
  'src/web/index.ts': fn('webIndex'),
  'src/cli/run.ts': uses(['../ledger/post', 'post'], ['../store/save', 'save'], ['./update', 'update']) + "\nimport fs from 'node:fs';\n" + fn('run', "fs.writeFileSync('ledger.json', String(post() + save() + update()));"),
  'src/cli/update.ts': "import fs from 'node:fs';\n" + fn('update', "fs.writeFileSync('er.bin', 'x');"),
  'src/gate/check.ts': uses(['../ledger/post', 'post']) + "\nimport fs from 'node:fs';\n" + fn('check', "fs.writeFileSync('gate.txt', String(post()));"),
  'src/ledger/post.ts': uses(['../store/save', 'save'], ['../git/log', 'log'], ['../invoices/issue', 'issue'], ['../tax/rate', 'rate'], ['../pay/charge', 'charge'], ['../core/money', 'money'], ['../core/clock', 'clock'], ['./query', 'query']) + "\nimport fs from 'node:fs';\nimport { execFileSync } from 'node:child_process';\n" + fn('post', "fs.writeFileSync('post.log', ''); execFileSync('git', ['status']); return save() + log() + issue() + rate() + charge() + money() + clock() + query();"),
  'src/ledger/query.ts': uses(['../store/save', 'save'], ['../core/money', 'money'], ['../tax/rate', 'rate'], ['../core/clock', 'clock']) + '\n' + fn('query', 'return save() + money() + rate() + clock();'),
  'src/ledger/orphan.ts': fn('forgotten'),
  'src/invoices/issue.ts': uses(['../tax/rate', 'rate'], ['../core/money', 'money']) + '\n' + fn('issue', 'return rate() + money();'),
  'src/invoices/issue.test.ts': uses(['./draft', 'draft']) + '\ndraft();\n',
  'src/invoices/draft.ts': fn('draft'),
  'src/tax/rate.ts': uses(['../core/money', 'money']) + '\n' + fn('rate', 'return money();'),
  'src/git/log.ts': uses(['../store/save', 'save']) + "\nimport { execFileSync } from 'node:child_process';\n" + fn('log', "execFileSync('git', ['log']); return save();"),
  'src/store/save.ts': uses(['../core/money', 'money']) + "\nimport fs from 'node:fs';\n" + fn('save', "fs.writeFileSync('db', String(money())); return 1;"),
  'src/pay/charge.ts': uses(['../core/money', 'money']) + "\nimport Stripe from 'stripe';\n" + fn('charge', 'return money() + Stripe;'),
  'src/core/money.ts': fn('money'),
  'src/core/clock.ts': uses(['../ledger/query', 'query'], ['../web/view', 'view']) + '\n' + fn('clock', 'return query() + view();'),
  'src/core/round_a.ts': fn('roundA'),
  'src/core/round_b.ts': fn('roundB'),
};

const INFERRED_FILES = {
  'package.json': JSON.stringify({ name: 'ledger', main: 'src/app/main.ts' }),
  'src/app/main.ts': uses(['../books/open', 'open'], ['../books/close', 'close'], ['../forms/entry', 'entry']) + '\n' + fn('main', 'return open() + close() + entry();'),
  'src/forms/entry.ts': uses(['../books/open', 'open']) + '\n' + fn('entry', 'return open();'),
  'src/books/open.ts': uses(['../base/money', 'money']) + '\n' + fn('open', 'return money();'),
  'src/books/close.ts': uses(['../base/money', 'money']) + '\n' + fn('close', 'return money();'),
  'src/books/spare.ts': fn('spare'),
  'src/base/money.ts': fn('money'),
};

async function labels(browser, json) {
  const page = await browser.newPage();
  try {
    await page.route('**/data.js', (r) => r.fulfill({ contentType: 'text/javascript', body: 'var SNAPS = {};' }));
    await page.route(/^https?:/, (r) => r.abort());
    await page.goto('file://' + path.join(tool, 'er-map.html'));
    await page.evaluate((text) => { const k = useImport(text, false); state.mode = 'map'; state.view = 'map'; loadSnap(k); state.path = ''; }, json);
    return await page.evaluate(() => {
      const v = view('', null), P = patterns(v).list, items = [...v.items.values()].filter((i) => i.w > 0 && !i.boundary);
      const layers = P.find((p) => p.id === 'layers');
      const paths = (title) => { const r = buildRecs().remove.find((x) => x.pattern === title && /import|uses/.test(x.title)); return r ? r.files.map((f) => f.path).sort() : []; };
      return {
        layering: layers ? layers.st : null,
        central: P.filter((p) => p.id.startsWith('hub:')).map((p) => ({ part: p.id.slice(4), tooBig: p.st === 'against' })).sort((a, b) => a.part.localeCompare(b.part)),
        references: items.map((i) => ({ from: i.from, to: i.to, weight: i.w, direction: i.cls.dir, onPurpose: i.cls.verdict === 'sanc', request: !!i.cls.req })).sort((a, b) => (a.from + a.to).localeCompare(b.from + b.to)),
        bypasses: items.filter((i) => i.cls.short === 'No port in between' && /^x-(proc-git$|disk$|svc-)/.test(i.to)).map((i) => ({ from: i.from, to: i.to })).sort((a, b) => (a.from + a.to).localeCompare(b.from + b.to)),
        dead: paths('Dead code'),
        checkFirst: paths('Unreferenced folder'),
      };
    });
  } finally { await page.close(); }
}

const browser = await playwright().chromium.launch({ headless: true });
try {
  for (const [name, files, model] of [['declared', DECLARED_FILES, DECLARED], ['inferred', INFERRED_FILES, null]]) {
    const r = repo('er-arch-parity-');
    for (const [rel, text] of Object.entries(files)) r.put(rel, text);
    if (model) r.put('architecture.json', JSON.stringify(model, null, 2));
    r.commit('ledger');
    const json = r.extract('--rev', 'HEAD');
    json.repo.name = 'northwind/ledger';
    json.repo.generatedAt = '2026-01-01T00:00:00.000Z';
    fs.writeFileSync(path.join(here, `${name}.er-arch.json`), JSON.stringify(json) + '\n');
    fs.writeFileSync(path.join(here, `${name}.labels.json`), JSON.stringify(await labels(browser, JSON.stringify(json)), null, 1) + '\n');
    r.cleanup();
  }
} finally { await browser.close(); }
