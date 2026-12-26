import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { repo } from '../../../../../tools/er-arch-map/test/fixture.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const fn = (name, body = 'return 1;') => `export function ${name}() {\n  ${body}\n}\n`;
const uses = (...pairs) => pairs.map(([spec, name]) => `import { ${name} } from '${spec}';`).join('\n');

const MODEL = {
  name: 'northwind/ledger',
  layers: ['Front', 'Service', 'Adapters', 'Core'],
  parts: [
    { id: 'web', layer: 'Front', paths: ['src/web/**'] },
    { id: 'ledger', layer: 'Service', paths: ['src/ledger/**'] },
    { id: 'store', layer: 'Adapters', paths: ['src/store/**'] },
    { id: 'core', layer: 'Core', paths: ['src/core/**'] },
  ],
  rules: { ports: { disk: 'store' } },
};

const r = repo('er-arch-change-');
r.put('package.json', JSON.stringify({ name: 'ledger', main: 'src/web/main.ts' }));
r.put('architecture.json', JSON.stringify(MODEL, null, 2));
r.put('src/web/main.ts', uses(['../ledger/post', 'post']) + '\n' + fn('main', 'return post();'));
r.put('src/ledger/post.ts', uses(['../store/save', 'save'], ['../core/money', 'money']) + '\n' + fn('post', 'return save() + money();'));
r.put('src/store/save.ts', uses(['../core/money', 'money']) + "\nimport fs from 'node:fs';\n" + fn('save', "fs.writeFileSync('db', String(money())); return 1;"));
r.put('src/core/money.ts', fn('money'));
r.commit('ledger');
r.git('checkout', '-q', '-b', 'pr');
r.put('src/ledger/post.ts', uses(['../store/save', 'save'], ['../core/money', 'money'], ['../core/clock', 'clock']) + "\nimport fs from 'node:fs';\n" + fn('post', "fs.writeFileSync('post.log', ''); return save() + money() + clock();"));
r.put('src/core/clock.ts', fn('clock'));
r.commit('post writes its own log');
const json = r.extract('--rev', 'pr', '--base', 'main');
json.repo.name = 'northwind/ledger';
json.repo.generatedAt = '2026-01-01T00:00:00.000Z';
fs.writeFileSync(path.join(here, 'change.er-arch.json'), JSON.stringify(json) + '\n');
r.cleanup();
