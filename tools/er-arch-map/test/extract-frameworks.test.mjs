// er-arch-extract: files frameworks load by where they sit (routes, middleware, Django app modules, Go package siblings,
// Nuxt auto-imports) are live; one truly unused file per framework is still found.
//   node --test 'tools/er-arch-map/test/*.test.mjs'
import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const script = path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), 'er-arch-extract.mjs');
const dirs = [];
after(() => { for (const d of dirs) fs.rmSync(d, { recursive: true, force: true }); });
function extract(files) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'er-arch-fw-')); dirs.push(dir);
  for (const [rel, text] of Object.entries(files)) { fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true }); fs.writeFileSync(path.join(dir, rel), text); }
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...a], { cwd: dir, stdio: 'pipe' });
  git('init', '-q'); git('add', '.'); git('commit', '-q', '-m', 'fixture');
  const out = path.join(dir, 'out.er-arch.json'); execFileSync(process.execPath, [script, dir, '-o', out], { stdio: 'pipe' });
  const j = JSON.parse(fs.readFileSync(out, 'utf8')), idx = (rel) => j.files.findIndex((f) => f[0] === rel);
  // live: an entry point, or the target of a reference from another file
  const live = (rel) => j.entries.includes(idx(rel)) || j.edges.some((e) => e[1] === idx(rel) && e[0] !== idx(rel));
  return { j, live };
}

test('Next.js: app and pages routes, middleware and instrumentation are live; an unused component is not', () => {
  const { live } = extract({
    'package.json': '{"name":"n","dependencies":{"next":"15"}}',
    'app/page.tsx': 'import { Hero } from "../components/Hero";\nexport default function P(){return <Hero/>}\n',
    'app/not-found.tsx': 'export default function N(){return null}\n', 'app/sitemap.ts': 'export default function s(){return []}\n',
    'app/opengraph-image.tsx': 'export default function I(){return null}\n', 'middleware.ts': 'export function middleware(){}\n',
    'instrumentation.ts': 'export function register(){}\n', 'pages/api/legacy.ts': 'export default function h(){}\n',
    'components/Hero.tsx': 'export const Hero = () => null;\n', 'components/Unused.tsx': 'export const Unused = () => null;\n',
  });
  for (const f of ['app/not-found.tsx', 'app/sitemap.ts', 'app/opengraph-image.tsx', 'middleware.ts', 'instrumentation.ts', 'pages/api/legacy.ts']) assert.ok(live(f), f);
  assert.ok(!live('components/Unused.tsx'));
});

test('Nuxt: convention folders are live, and auto-imported components and composables are referenced by name', () => {
  const { live } = extract({
    'package.json': '{"name":"x","dependencies":{"nuxt":"3"}}', 'app.vue': '<template><NuxtPage/></template>\n',
    'pages/index.vue': '<template><MyButton/></template>\n<script setup>const c = useCounter();</script>\n',
    'components/MyButton.vue': '<template><button/></template>\n', 'composables/useCounter.ts': 'export const useCounter = () => 1;\n',
    'server/api/items.get.ts': 'export default defineEventHandler(() => []);\n', 'plugins/a.client.ts': 'export default defineNuxtPlugin(() => {});\n',
    'layouts/default.vue': '<template><slot/></template>\n', 'middleware/auth.ts': 'export default defineNuxtRouteMiddleware(() => {});\n',
    'utils/format.ts': 'export const fmt = (x) => x;\n',
  });
  for (const f of ['app.vue', 'pages/index.vue', 'components/MyButton.vue', 'composables/useCounter.ts', 'server/api/items.get.ts', 'plugins/a.client.ts', 'layouts/default.vue', 'middleware/auth.ts']) assert.ok(live(f), f);
  assert.ok(!live('utils/format.ts'));
});

test('Django: app models, admin, commands, migrations and template tags are live; an unconnected module is not', () => {
  const { live } = extract({
    'manage.py': 'if __name__ == "__main__":\n    pass\n', 'pyproject.toml': '[project]\nname = "s"\ndependencies = ["django"]\n',
    'shop/__init__.py': '', 'shop/apps.py': 'class ShopConfig: ...\n', 'shop/models.py': 'class Item: ...\n', 'shop/admin.py': 'from .models import Item\n',
    'shop/management/__init__.py': '', 'shop/management/commands/__init__.py': '', 'shop/management/commands/reindex.py': 'class Command: ...\n',
    'shop/migrations/__init__.py': '', 'shop/migrations/0001_initial.py': 'class Migration: ...\n',
    'shop/templatetags/__init__.py': '', 'shop/templatetags/money.py': 'register = 1\n', 'shop/signals.py': 'def on_save(): ...\n',
  });
  for (const f of ['shop/models.py', 'shop/admin.py', 'shop/management/commands/reindex.py', 'shop/migrations/0001_initial.py', 'shop/templatetags/money.py']) assert.ok(live(f), f);
  assert.ok(!live('shop/signals.py'));
});

test('Go: every file of an imported package is live; a package nothing imports is not', () => {
  const { live } = extract({
    'go.mod': 'module example.com/svc\n\ngo 1.22\n',
    'cmd/api/main.go': 'package main\n\nimport "example.com/svc/internal/store"\n\nfunc main() { store.Open() }\n',
    'internal/store/store.go': 'package store\n\nfunc Open() {}\n', 'internal/store/helpers.go': 'package store\n\nfunc helper() {}\n',
    'internal/unused/unused.go': 'package unused\n\nfunc X() {}\n',
  });
  assert.ok(live('internal/store/helpers.go'));
  assert.ok(!live('internal/unused/unused.go'));
});

test('Astro and Remix: pages, routes, middleware, content config, root and entry files are live; .astro files are read', () => {
  const a = extract({
    'package.json': '{"name":"a","dependencies":{"astro":"4"}}',
    'src/pages/index.astro': '---\nimport Card from "../components/Card.astro";\n---\n<Card/>\n', 'src/components/Card.astro': '<div/>\n',
    'src/pages/api/feed.ts': 'export const GET = () => new Response("");\n', 'src/middleware.ts': 'export const onRequest = (c, n) => n();\n',
    'src/content/config.ts': 'export const collections = {};\n',
  });
  for (const f of ['src/pages/index.astro', 'src/components/Card.astro', 'src/pages/api/feed.ts', 'src/middleware.ts', 'src/content/config.ts']) assert.ok(a.live(f), f);
  const r = extract({
    'package.json': '{"name":"r","dependencies":{"@remix-run/react":"2"}}', 'app/root.tsx': 'export default function App(){return null}\n',
    'app/entry.server.tsx': 'export default function h(){}\n', 'app/entry.client.tsx': 'console.log(1);\n', 'app/routes/_index.tsx': 'export default function I(){return null}\n',
  });
  for (const f of ['app/root.tsx', 'app/entry.server.tsx', 'app/entry.client.tsx', 'app/routes/_index.tsx']) assert.ok(r.live(f), f);
});
