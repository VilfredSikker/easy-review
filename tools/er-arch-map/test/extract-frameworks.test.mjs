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

// one fixture per convention: every listed file is live, and `dead` is the one file nothing uses
const cases = {
  'Python console scripts': [{ 'pyproject.toml': '[project]\nname = "tool"\n[project.scripts]\nmytool = "tool.cli:main"\n', 'tool/__init__.py': '', 'tool/cli.py': 'from tool.core import run\ndef main(): run()\n', 'tool/core.py': 'def run(): ...\n', 'tool/dead.py': 'x = 1\n' }, ['tool/cli.py', 'tool/core.py'], 'tool/dead.py'],
  'Celery tasks': [{ 'pyproject.toml': '[project]\nname = "w"\ndependencies = ["celery"]\n', 'billing/__init__.py': '', 'billing/tasks.py': 'def charge(): ...\n', 'billing/dead.py': 'y = 2\n' }, ['billing/tasks.py'], 'billing/dead.py'],
  'Alembic migrations': [{ 'alembic.ini': '[alembic]\nscript_location = migrations\n', 'migrations/env.py': 'x = 1\n', 'migrations/versions/0001_init.py': 'revision = "0001"\n', 'app/main.py': 'if __name__ == "__main__":\n    pass\n', 'app/dead.py': 'z = 3\n' }, ['migrations/env.py', 'migrations/versions/0001_init.py'], 'app/dead.py'],
  'serverless.yml and SAM handlers': [{ 'package.json': '{"name":"s"}', 'serverless.yml': 'functions:\n  hello:\n    handler: src/handlers/hello.handler\n', 'template.yaml': 'Resources:\n  Fn:\n    Type: AWS::Serverless::Function\n    Properties:\n      CodeUri: sam/\n      Handler: app.lambdaHandler\n', 'src/handlers/hello.ts': 'export const handler = async () => ({});\n', 'sam/app.js': 'exports.lambdaHandler = async () => ({});\n', 'src/handlers/dead.ts': 'export const d = 1;\n' }, ['src/handlers/hello.ts', 'sam/app.js'], 'src/handlers/dead.ts'],
  'Cloudflare, Vercel and Netlify functions': [{ 'package.json': '{"name":"c"}', 'wrangler.toml': 'name = "w"\nmain = "worker/index.ts"\n', 'worker/index.ts': 'export default {};\n', 'worker/dead.ts': 'export const d = 1;\n', 'vercel.json': '{}', 'api/hello.ts': 'export default function h(){}\n', 'netlify.toml': '[functions]\ndirectory = "netlify/functions"\n', 'netlify/functions/ping.ts': 'export default async () => 1;\n' }, ['worker/index.ts', 'api/hello.ts', 'netlify/functions/ping.ts'], 'worker/dead.ts'],
  'Expo Router': [{ 'package.json': '{"name":"e","main":"expo-router/entry","dependencies":{"expo-router":"3"}}', 'app/_layout.tsx': 'export default function L(){return null}\n', 'app/index.tsx': 'export default function I(){return null}\n', 'app/(tabs)/settings.tsx': 'export default function S(){return null}\n', 'components/Dead.tsx': 'export const Dead = () => null;\n' }, ['app/_layout.tsx', 'app/index.tsx', 'app/(tabs)/settings.tsx'], 'components/Dead.tsx'],
  'Deno tasks': [{ 'deno.json': '{"tasks":{"start":"deno run -A main.ts","jobs":"deno run jobs/nightly.ts"}}', 'main.ts': 'import { a } from "./lib/a.ts";\nconsole.log(a);\n', 'lib/a.ts': 'export const a = 1;\n', 'lib/dead.ts': 'export const d = 1;\n', 'jobs/nightly.ts': 'console.log(1);\n' }, ['main.ts', 'jobs/nightly.ts', 'lib/a.ts'], 'lib/dead.ts'],
};
for (const [name, [files, liveFiles, dead]] of Object.entries(cases)) {
  test(name + ': the files the config or convention runs are live; an unused one is not', () => {
    const { live } = extract(files);
    for (const f of liveFiles) assert.ok(live(f), f);
    assert.ok(!live(dead), dead);
  });
}
