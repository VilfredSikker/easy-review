import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { repo, fileIndex } from './fixture.mjs';

let r, j;
before(() => {
  r = repo('er-arch-jsres-');
  r.put('base/tsconfig.json', '{ "compilerOptions": { "baseUrl": "src", }, }');
  r.put('base/src/lib/util.ts', 'export const util = 1;\n');
  r.put('base/src/main.ts', "import { util } from 'lib/util';\nexport const m = util;\n");

  r.put('nx/package.json', JSON.stringify({ name: 'nx', dependencies: { nuxt: '3' } }));
  r.put('nx/utils/fmt.ts', 'export const fmt = 1;\n');
  r.put('nx/stores/cart.ts', 'export const cart = 1;\n');
  r.put('nx/pages/index.vue', "<template><div><ChartPanel /><MapView /></div></template>\n<script setup>\nimport { fmt } from '~/utils/fmt';\nimport { cart } from '@/stores/cart';\nimport { ref } from '#imports';\n</script>\n");
  r.put('nx/components/ChartPanel.client.vue', '<template><p>chart</p></template>\n');
  r.put('nx/components/MapView.server.vue', '<template><p>map</p></template>\n');

  r.put('n4/package.json', JSON.stringify({ name: 'n4', dependencies: { nuxt: '4' } }));
  r.put('n4/app/app.vue', "<template><NuxtPage /></template>\n<script setup>\nimport { a } from '~/utils/a';\nimport { b } from '~~/shared/b';\n</script>\n");
  r.put('n4/app/utils/a.ts', 'export const a = 1;\n');
  r.put('n4/shared/b.ts', 'export const b = 1;\n');

  r.put('sub/package.json', JSON.stringify({ name: 'sub', imports: { '#lib/*': './src/lib/*.js', '#db': { node: './src/db.js', default: './src/db.js' } } }));
  r.put('sub/src/lib/x.ts', 'export const x = 1;\n');
  r.put('sub/src/db.ts', 'export const db = 1;\n');
  r.put('sub/src/main.ts', "import { x } from '#lib/x';\nimport { db } from '#db';\nexport const m = x + db;\n");
  r.commit('fixture');
  j = r.extract();
});
after(() => r?.cleanup());

const targets = (from) => j.edges.filter((e) => e[0] === fileIndex(j, from) && e[2] === 'import').map((e) => j.files[e[1]][0]).sort();

test('a tsconfig with baseUrl and no paths resolves baseUrl-relative imports', () => {
  assert.deepEqual(targets('base/src/main.ts'), ['base/src/lib/util.ts']);
});

test('Nuxt ~/ and @/ resolve to the source folder, ~~/ to the project root, and .client/.server components auto-import', () => {
  assert.deepEqual(targets('nx/pages/index.vue'), ['nx/components/ChartPanel.client.vue', 'nx/components/MapView.server.vue', 'nx/stores/cart.ts', 'nx/utils/fmt.ts']);
  assert.deepEqual(targets('n4/app/app.vue'), ['n4/app/utils/a.ts', 'n4/shared/b.ts']);
});

test('package.json imports resolve #subpath specifiers', () => {
  assert.deepEqual(targets('sub/src/main.ts'), ['sub/src/db.ts', 'sub/src/lib/x.ts']);
});
