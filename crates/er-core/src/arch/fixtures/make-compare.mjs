import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { repo } from '../../../../../tools/er-arch-map/test/fixture.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const fn = (name, body = 'return 1;') => `export function ${name}() {\n  ${body}\n}\n`;
const uses = (...pairs) => pairs.map(([spec, name]) => `import { ${name} } from '${spec}';`).join('\n');

const model = (parts) => JSON.stringify({
  name: 'northwind/ledger',
  layers: ['Front', 'Service', 'Adapters', 'Core'],
  parts,
  rules: { ports: { disk: 'store' } },
}, null, 2);

const r = repo('er-arch-compare-');
r.put('package.json', JSON.stringify({ name: 'ledger', main: 'src/web/main.ts' }));
r.put('architecture.json', model([
  { id: 'web', layer: 'Front', paths: ['src/web/**'] },
  { id: 'ledger', layer: 'Service', paths: ['src/ledger/**'] },
  { id: 'reports', layer: 'Service', paths: ['src/reports/**'] },
  { id: 'store', layer: 'Adapters', paths: ['src/store/**'] },
  { id: 'core', layer: 'Core', paths: ['src/core/**'] },
]));
r.put('src/web/main.ts', uses(['../ledger/post', 'post'], ['../reports/month', 'month']) + '\n' + fn('main', 'return post() + month();'));
r.put('src/reports/month.ts', uses(['../core/money', 'money']) + '\n' + fn('month', 'return money();'));
r.put('src/ledger/post.ts', uses(['../store/save', 'save'], ['../core/money', 'money']) + "\nimport fs from 'node:fs';\n" + fn('post', "fs.writeFileSync('post.log', ''); return save() + money();"));
r.put('src/store/save.ts', uses(['../core/money', 'money']) + "\nimport fs from 'node:fs';\n" + fn('save', "fs.writeFileSync('db', String(money())); return 1;"));
r.put('src/core/money.ts', fn('money'));
r.commit('release');

r.put('architecture.json', model([
  { id: 'web', layer: 'Front', paths: ['src/web/**'] },
  { id: 'ledger', layer: 'Service', paths: ['src/ledger/**'] },
  { id: 'audit', layer: 'Service', paths: ['src/audit/**'] },
  { id: 'store', layer: 'Adapters', paths: ['src/store/**'] },
  { id: 'core', layer: 'Adapters', paths: ['src/core/**'] },
]));
fs.rmSync(path.join(r.dir, 'src/reports'), { recursive: true });
r.put('src/web/main.ts', uses(['../ledger/post', 'post'], ['../audit/trail', 'trail']) + "\nimport fs from 'node:fs';\n" + fn('main', "fs.writeFileSync('web.log', ''); return post() + trail();"));
r.put('src/audit/trail.ts', uses(['../store/save', 'save']) + '\n' + fn('trail', 'return save();'));
r.put('src/ledger/post.ts', uses(['../store/save', 'save'], ['../core/money', 'money']) + '\n' + fn('post', 'return save() + money();'));
r.commit('main');

for (const [rev, file] of [['HEAD~1', 'release.er-arch.json'], ['HEAD', 'main.er-arch.json']]) {
  const json = r.extract('--rev', rev);
  json.repo.name = 'northwind/ledger';
  json.repo.generatedAt = '2026-01-01T00:00:00.000Z';
  fs.writeFileSync(path.join(here, file), JSON.stringify(json) + '\n');
}
r.cleanup();
